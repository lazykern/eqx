use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use eqx_dsp::{Correction, EqSettings};
use eqx_dsp::spectrum::Analyzer;
use eqx_engine::{
    AudioProcess, Debouncer, Engine, HalEvent, HalEvents, HalWatcher, LiveEngine, MAX_APPS, MeterSnapshot, Rebuild, default_output_uid, friendly_app_name, is_virtual_loopback, layout_stale,
    list_audio_processes, list_output_devices, nominal_sample_rate, plan_rebuild, set_default_output,
};

use crate::autoeq;
use crate::presets;
use crate::proto::{AppInfo, AutoEqHit, LoadScope, OutputItem, Request, Response, Status, config_dir, socket_path};

enum Job {
    Rpc(Request, Sender<Response>),
    Subscribe(SyncSender<String>),
}

fn serve(stream: UnixStream, jobs: Sender<Job>) {
    let Ok(writer) = stream.try_clone() else { return };
    let mut writer = writer;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Request>(&line) {
            Ok(Request::Subscribe) => {
                let (sub_tx, sub_rx) = mpsc::sync_channel::<String>(2);
                if jobs.send(Job::Subscribe(sub_tx)).is_err() {
                    break;
                }
                while let Ok(frame) = sub_rx.recv() {
                    if writer.write_all(frame.as_bytes()).is_err() {
                        break;
                    }
                }
                break;
            }
            Ok(req) => {
                let req = match run_network_part(req) {
                    Ok(req) => req,
                    Err(resp) => {
                        if !write_resp(&mut writer, &resp) {
                            break;
                        }
                        continue;
                    }
                };
                let (tx, rx) = mpsc::channel();
                if jobs.send(Job::Rpc(req, tx)).is_err() {
                    break;
                }
                let resp = rx.recv_timeout(Duration::from_secs(8)).unwrap_or_else(|_| Response::err("daemon busy"));
                if !write_resp(&mut writer, &resp) {
                    break;
                }
            }
            Err(e) => {
                if !write_resp(&mut writer, &Response::err(format!("bad request: {e}"))) {
                    break;
                }
            }
        }
    }
}

fn write_resp(writer: &mut UnixStream, resp: &Response) -> bool {
    let mut out = serde_json::to_string(resp).unwrap_or_else(|_| "{\"ok\":false}".into());
    out.push('\n');
    writer.write_all(out.as_bytes()).is_ok()
}

fn run_network_part(req: Request) -> Result<Request, Box<Response>> {
    match req {
        Request::AutoEqSearch { query } => Err(Box::new(match autoeq::fetch_index_cached() {
            Ok(entries) => {
                let hits: Vec<AutoEqHit> = autoeq::search(&entries, &query)
                    .into_iter()
                    .take(50)
                    .map(|e| AutoEqHit { name: e.name.clone(), source: e.source.clone(), path: e.path.clone() })
                    .collect();
                Response { ok: true, autoeq_hits: Some(hits), ..Default::default() }
            }
            Err(e) => Response::err(e),
        })),
        Request::AutoEqApply { path, name, source } => autoeq::fetch_entry_by_path(&path).map(|(preamp_db, bands)| apply_request(name, source, path, preamp_db, bands)).map_err(|e| Box::new(Response::err(e))),
        req => Ok(req),
    }
}

fn apply_request(name: String, source: String, path: String, preamp_db: f64, bands: Vec<eqx_dsp::BandParams>) -> Request {
    Request::SetCorrection { correction: Some(Correction { name, enabled: true, preamp_db, bands, source, path }) }
}

type Layout = Vec<(String, Vec<u32>)>;

const WARMUP_TIMEOUT: Duration = Duration::from_millis(500);

/// A replacement engine being built while the current one keeps playing. It starts gated
/// (taps already muting their sources, output silent); once it has run a callback the old
/// engine is dropped and the new one is opened with a short fade-in.
struct Build {
    rx: Receiver<Option<Engine>>,
    engine: Option<Engine>,
    uid: Option<String>,
    layout: Layout,
    since: Instant,
}

enum BuildStep {
    Waiting,
    Ready(Box<Engine>, Layout),
    Failed(Option<String>),
}

impl Build {
    fn poll(&mut self) -> BuildStep {
        if self.engine.is_none() {
            match self.rx.try_recv() {
                Ok(Some(e)) => {
                    self.engine = Some(e);
                    self.since = Instant::now();
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => return BuildStep::Failed(self.uid.take()),
                Err(mpsc::TryRecvError::Empty) => return BuildStep::Waiting,
            }
        }
        let warm = self.engine.as_ref().is_some_and(|e| e.meters().callbacks > 0);
        if warm || self.since.elapsed() >= WARMUP_TIMEOUT {
            return BuildStep::Ready(Box::new(self.engine.take().unwrap()), std::mem::take(&mut self.layout));
        }
        BuildStep::Waiting
    }
}

pub struct Watchdog {
    zero_since: Option<Instant>,
    backoff: Duration,
    next_allowed: Instant,
}

impl Watchdog {
    pub fn new(now: Instant) -> Self {
        Self { zero_since: None, backoff: Duration::from_secs(30), next_allowed: now }
    }

    pub fn tick(&mut self, now: Instant, other_process_outputting: bool, input_energy_delta: f64) -> bool {
        if input_energy_delta > 0.0 {
            self.zero_since = None;
            self.backoff = Duration::from_secs(30);
            return false;
        }
        if !other_process_outputting {
            self.zero_since = None;
            return false;
        }
        let since = *self.zero_since.get_or_insert(now);
        if now.duration_since(since) >= Duration::from_secs(2) && now >= self.next_allowed {
            self.zero_since = None;
            self.next_allowed = now + self.backoff;
            self.backoff = (self.backoff * 2).min(Duration::from_secs(600));
            return true;
        }
        false
    }
}

pub fn prune_stale_pid_keys(volumes: &mut BTreeMap<String, f64>, procs: &[AudioProcess]) -> bool {
    let before = volumes.len();
    volumes.retain(|k, _| match k.strip_prefix("pid:").and_then(|p| p.parse::<i32>().ok()) {
        Some(pid) => procs.iter().any(|p| p.pid == pid),
        None => true,
    });
    volumes.len() != before
}

fn desired_layout(volumes: &BTreeMap<String, f64>, procs: &[AudioProcess]) -> Layout {
    let own = std::process::id() as i32;
    volumes
        .keys()
        .filter_map(|k| {
            let ids: Vec<u32> = procs.iter().filter(|p| p.pid != own && p.key() == *k).map(|p| p.object_id).collect();
            (!ids.is_empty()).then(|| (k.clone(), ids))
        })
        .take(MAX_APPS)
        .collect()
}

fn apply_gains(engine: &Engine, layout: &Layout, volumes: &BTreeMap<String, f64>) {
    for (i, (k, _)) in layout.iter().enumerate() {
        engine.set_app_gain(i, volumes.get(k).copied().unwrap_or(1.0) as f32);
    }
}

fn start_engine(uid: Option<String>, settings: EqSettings, layout: Layout) -> Build {
    let apps: Vec<Vec<u32>> = layout.iter().map(|(_, ids)| ids.clone()).collect();
    let (tx, rx) = mpsc::channel();
    let target = uid.clone();
    std::thread::spawn(move || {
        let r = match Engine::start_gated(target, &settings, &apps) {
            Ok(e) => {
                println!("engine on {} @ {} Hz", e.output_uid, e.sample_rate);
                Some(e)
            }
            Err(e) => {
                eprintln!("engine not running: {e}");
                None
            }
        };
        let _ = tx.send(r);
    });
    Build { rx, engine: None, uid, layout, since: Instant::now() }
}

pub fn run(no_menubar: bool) -> i32 {
    if UnixStream::connect(socket_path()).is_ok() {
        if no_menubar {
            eprintln!("another eqx daemon is already running");
            return 1;
        }
        return match crate::ui_binary() {
            Some(bin) => {
                supervise_menubar_ui(&bin);
                0
            }
            None => 1,
        };
    }
    let worker = std::thread::spawn(|| std::process::exit(run_loop()));
    if !no_menubar {
        match crate::ui_binary() {
            Some(bin) => supervise_menubar_ui(&bin),
            None => eprintln!("eqx-ui not found; running without a menu bar"),
        }
    }
    let _ = worker.join();
    0
}

/// Runs the SwiftUI menu bar app as a child and restarts it if it crashes.
/// A clean exit (the user quit it) is respected.
fn supervise_menubar_ui(bin: &std::path::Path) {
    let mut recent: Vec<Instant> = Vec::new();
    loop {
        let status = std::process::Command::new(bin).args(["--agent", "--managed"]).status();
        match status {
            Ok(s) if s.success() => return,
            Ok(s) => eprintln!("menu bar app exited ({s}); restarting"),
            Err(e) => {
                eprintln!("cannot start menu bar app {}: {e}", bin.display());
                return;
            }
        }
        let now = Instant::now();
        recent.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        recent.push(now);
        if recent.len() >= 5 {
            eprintln!("menu bar app keeps crashing; giving up");
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

struct DaemonState {
    settings: EqSettings,
    persisted: EqSettings,
    active_preset: String,
    engine: Option<Engine>,
    output_name: String,
    volumes: BTreeMap<String, f64>,
    device_profiles: BTreeMap<String, String>,
    corrections: BTreeMap<String, Correction>,
    library: BTreeMap<String, Correction>,
    active_layout: Layout,
    status: Status,
    last_ui_activity: Instant,
    current_dirty: bool,
}

fn resolve_output_name(uid: &str) -> String {
    if uid.is_empty() {
        return String::new();
    }
    list_output_devices().into_iter().find(|d| d.uid == uid).map(|d| d.name).unwrap_or_else(|| uid.to_string())
}

fn apply_settings(state: &mut DaemonState, s: EqSettings, preset_name: Option<String>) -> Response {
    apply_settings_with(state, s, preset_name, true)
}

fn apply_settings_with(state: &mut DaemonState, s: EqSettings, preset_name: Option<String>, persist: bool) -> Response {
    let s = presets::sanitize(s);
    if let Some(e) = state.engine.as_mut()
        && let Err(err) = e.set_settings(s.clone())
    {
        return Response::err(err);
    }
    if persist {
        state.persisted = s.clone();
        state.current_dirty = true;
    }
    state.settings = s.clone();
    state.active_preset = preset_name.unwrap_or_else(|| "Custom".into());
    state.status.active_preset = state.active_preset.clone();
    Response { ok: true, settings: Some(s), ..Default::default() }
}

fn flush_current(state: &mut DaemonState) {
    if state.current_dirty {
        state.current_dirty = false;
        presets::save_current(&state.persisted);
        presets::save_current_preset(&state.active_preset);
    }
}

fn current_output_uid(state: &DaemonState) -> Option<String> {
    state.engine.as_ref().map(|e| e.output_uid.clone()).or_else(|| default_output_uid().ok())
}

fn settings_for_output(base: &EqSettings, uid: &str, device_profiles: &BTreeMap<String, String>, corrections: &BTreeMap<String, Correction>) -> (EqSettings, Option<String>) {
    let correction = corrections.get(uid).cloned();
    if let Some(preset) = device_profiles.get(uid)
        && let Ok(loaded) = presets::load(preset)
    {
        let s = EqSettings { balance: base.balance, limiter_ceiling_db: base.limiter_ceiling_db, correction, ..loaded };
        return (s, Some(preset.clone()));
    }
    (EqSettings { correction, ..base.clone() }, None)
}

fn switch_output_layers(state: &mut DaemonState, uid: &str) {
    let (s, preset) = settings_for_output(&state.persisted, uid, &state.device_profiles, &state.corrections);
    let name = preset.unwrap_or_else(|| state.active_preset.clone());
    let _ = apply_settings(state, s, Some(name));
}

fn set_correction(state: &mut DaemonState, correction: Option<Correction>) -> Response {
    let Some(uid) = current_output_uid(state) else {
        return Response::err("no output device");
    };
    match &correction {
        Some(c) => {
            state.corrections.insert(uid, c.clone());
            state.library.insert(c.name.clone(), Correction { enabled: true, ..c.clone() });
            presets::save_library(&state.library);
        }
        None => {
            state.corrections.remove(&uid);
        }
    };
    presets::save_corrections(&state.corrections);
    let s = EqSettings { correction, ..state.persisted.clone() };
    let name = state.active_preset.clone();
    let mut r = apply_settings(state, s, Some(name));
    r.corrections = Some(state.corrections.clone());
    r.library = Some(state.library.clone());
    r
}

fn run_loop() -> i32 {
    let sock = socket_path();
    let _ = std::fs::create_dir_all(config_dir());
    if UnixStream::connect(&sock).is_ok() {
        eprintln!("another eqx daemon is already running");
        return 1;
    }
    let _ = std::fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {}: {e}", sock.display());
            return 1;
        }
    };
    let _ = std::fs::set_permissions(&sock, std::os::unix::fs::PermissionsExt::from_mode(0o600));

    let (jobs_tx, jobs_rx): (Sender<Job>, Receiver<Job>) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = jobs_tx.clone();
            std::thread::spawn(move || serve(stream, tx));
        }
    });

    let volumes: BTreeMap<String, f64> = presets::load_apps();
    let device_profiles = presets::load_device_profiles();
    let corrections = presets::load_corrections();
    let mut library = presets::load_library();
    for c in corrections.values() {
        library.entry(c.name.clone()).or_insert_with(|| Correction { enabled: true, ..c.clone() });
    }
    let mut settings = presets::sanitize(presets::load_current());
    let mut active_preset = std::fs::read_to_string(config_dir().join("current_preset")).map(|t| t.trim().to_string()).unwrap_or_default();
    if let Ok(uid) = default_output_uid() {
        let (s, preset) = settings_for_output(&settings, &uid, &device_profiles, &corrections);
        settings = presets::sanitize(s);
        if let Some(p) = preset {
            active_preset = p;
        }
    }

    let layout: Layout = desired_layout(&volumes, &list_audio_processes());
    let mut state = DaemonState {
        settings: settings.clone(),
        persisted: settings.clone(),
        active_preset,
        engine: None,
        output_name: String::new(),
        volumes,
        device_profiles,
        corrections,
        library,
        active_layout: Vec::new(),
        status: Status::default(),
        last_ui_activity: Instant::now() - Duration::from_secs(10),
        current_dirty: false,
    };

    let mut watchdog = Watchdog::new(Instant::now());
    let mut wd_last_energy = 0f64;
    let mut wd_last_check = Instant::now();
    let (hal_tx, hal_rx) = mpsc::channel::<HalEvent>();
    let mut watcher = match HalWatcher::new(hal_tx) {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("HAL listeners unavailable ({e}); polling only");
            None
        }
    };
    let mut debounce = Debouncer::default();
    let mut deferred = HalEvents::default();
    let mut start_failed = false;
    let mut build: Option<Build> = Some(start_engine(None, settings, layout));
    let mut last_fallback = Instant::now();
    let mut last_snap = MeterSnapshot::default();
    let mut last_tick = Instant::now();
    let mut last_silent_push = Instant::now();
    let mut analyzer: Option<Analyzer> = None;
    let mut spec_buf: Vec<f32> = Vec::new();
    let mut subscribers: Vec<SyncSender<String>> = Vec::new();
    let mut last_current_save = Instant::now() - Duration::from_secs(1);

    loop {
        if let Some(b) = build.as_mut() {
            match b.poll() {
                BuildStep::Waiting => {}
                BuildStep::Ready(mut new, layout) => {
                    build = None;
                    start_failed = false;
                    let _ = new.set_settings(state.settings.clone());
                    apply_gains(&new, &layout, &state.volumes);
                    state.active_layout = layout;
                    drop(state.engine.replace(*new));
                    let e = state.engine.as_ref().unwrap();
                    e.activate();
                    state.output_name = resolve_output_name(&e.output_uid);
                    analyzer = Some(Analyzer::new(e.sample_rate));
                    last_snap = e.meters();
                    wd_last_energy = last_snap.tap_sumsq.iter().sum();
                    if let Some(w) = watcher.as_mut() {
                        w.watch_device(e.output_device);
                    }
                }
                BuildStep::Failed(target) => {
                    build = None;
                    start_failed = true;
                    if state.engine.as_ref().is_some_and(|e| target.as_ref().is_some_and(|t| *t != e.output_uid)) {
                        drop(state.engine.take());
                        analyzer = None;
                        state.output_name.clear();
                        if let Some(w) = watcher.as_mut() {
                            w.watch_device(None);
                        }
                    }
                }
            }
        }

        let ui_active = !subscribers.is_empty() || state.last_ui_activity.elapsed() < Duration::from_secs(2);
        let mut recv_timeout = if ui_active { Duration::from_millis(25) } else { Duration::from_millis(120) };
        if build.is_some() {
            recv_timeout = recv_timeout.min(Duration::from_millis(10));
        }
        if let Some(d) = debounce.deadline() {
            recv_timeout = recv_timeout.min(d.saturating_duration_since(Instant::now()));
        }
        match jobs_rx.recv_timeout(recv_timeout) {
            Ok(Job::Rpc(req, reply)) => {
                let touches_apps = matches!(req, Request::SetAppVolume { .. } | Request::ClearApp { .. });
                let resp = handle(req, &mut state);
                let _ = reply.send(resp);
                if touches_apps {
                    if let Some(e) = state.engine.as_ref() {
                        apply_gains(e, &state.active_layout, &state.volumes);
                    }
                    debounce.note(Instant::now(), HalEvent::Processes);
                }
            }
            Ok(Job::Subscribe(tx)) => {
                if let Ok(mut line) = serde_json::to_string(&state.status) {
                    line.push('\n');
                    if tx.try_send(line).is_ok() {
                        subscribers.push(tx);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                flush_current(&mut state);
                return 0;
            }
        }

        if state.current_dirty && last_current_save.elapsed() >= Duration::from_millis(500) {
            last_current_save = Instant::now();
            flush_current(&mut state);
        }

        let tick_interval = if ui_active { Duration::from_millis(33) } else { Duration::from_millis(200) };
        if last_tick.elapsed() >= tick_interval {
            last_tick = Instant::now();
            let ui_active = !subscribers.is_empty() || state.last_ui_activity.elapsed() < Duration::from_secs(2);
            if let Some(e) = state.engine.as_ref() {
                e.set_spectrum_enabled(ui_active);
            }
            let mut active_audio = false;
            if let Some(e) = state.engine.as_mut() {
                let snap = e.meters();
                let (peaks, gr_db) = e.take_peaks_and_gr();
                if let Some((i, o)) = snap.window_since(&last_snap) {
                    state.status.in_rms = i;
                    state.status.out_rms = o;
                    active_audio = i > 1e-6 || o > 1e-6;
                } else {
                    state.status.in_rms = 0.0;
                    state.status.out_rms = 0.0;
                }
                if let Some(st) = snap.window_stereo_since(&last_snap) {
                    state.status.in_l_rms = st.in_l_rms;
                    state.status.in_r_rms = st.in_r_rms;
                    state.status.out_l_rms = st.out_l_rms;
                    state.status.out_r_rms = st.out_r_rms;
                } else {
                    state.status.in_l_rms = 0.0;
                    state.status.in_r_rms = 0.0;
                    state.status.out_l_rms = 0.0;
                    state.status.out_r_rms = 0.0;
                }
                state.status.in_l_peak = peaks[0] as f64;
                state.status.in_r_peak = peaks[1] as f64;
                state.status.out_l_peak = peaks[2] as f64;
                state.status.out_r_peak = peaks[3] as f64;
                state.status.limiter_gr_db = gr_db as f64;
                state.status.output_uid = e.output_uid.clone();
                state.status.output_name = state.output_name.clone();
                state.status.active_preset = state.active_preset.clone();
                state.status.sample_rate = e.sample_rate;
                state.status.callbacks = snap.callbacks;
                state.status.unsupported = snap.unsupported;
                last_snap = snap;
                if ui_active {
                    if let Some(a) = analyzer.as_mut() {
                        e.drain_spectrum_samples(&mut spec_buf);
                        if !spec_buf.is_empty() || state.status.spectrum.iter().any(|v| *v > -98.0) {
                            a.push(&spec_buf);
                            state.status.spectrum = a.compute(3.0).iter().map(|v| (v * 10.0).round() / 10.0).collect();
                        }
                    }
                } else {
                    e.drain_spectrum_samples(&mut spec_buf);
                    spec_buf.clear();
                    state.status.spectrum.clear();
                }
            } else {
                state.status.output_uid.clear();
                state.status.output_name.clear();
                state.status.active_preset = state.active_preset.clone();
                state.status.sample_rate = 0.0;
                state.status.in_rms = 0.0;
                state.status.out_rms = 0.0;
                state.status.in_l_rms = 0.0;
                state.status.in_r_rms = 0.0;
                state.status.out_l_rms = 0.0;
                state.status.out_r_rms = 0.0;
                state.status.in_l_peak = 0.0;
                state.status.in_r_peak = 0.0;
                state.status.out_l_peak = 0.0;
                state.status.out_r_peak = 0.0;
                state.status.limiter_gr_db = 0.0;
                state.status.spectrum.clear();
            }

            if !subscribers.is_empty() && (active_audio || last_silent_push.elapsed() >= Duration::from_millis(450)) {
                last_silent_push = Instant::now();
                if let Ok(mut frame) = serde_json::to_string(&state.status) {
                    frame.push('\n');
                    subscribers.retain(|tx| match tx.try_send(frame.clone()) {
                        Ok(()) | Err(TrySendError::Full(_)) => true,
                        Err(TrySendError::Disconnected(_)) => false,
                    });
                }
            }
        }

        if wd_last_check.elapsed() >= Duration::from_millis(500) && build.is_none() {
            wd_last_check = Instant::now();
            if let Some(e) = &state.engine {
                let energy: f64 = e.meters().tap_sumsq.iter().sum();
                let delta = energy - wd_last_energy;
                wd_last_energy = energy;
                let own = std::process::id() as i32;
                let outputting = delta <= 0.0 && list_audio_processes().iter().any(|p| p.pid != own && p.running_output);
                if watchdog.tick(Instant::now(), outputting, delta) {
                    println!("tap delivered silence while an app is outputting; rebuilding");
                    let uid = e.output_uid.clone();
                    build = Some(start_engine(Some(uid), state.settings.clone(), desired_layout(&state.volumes, &list_audio_processes())));
                }
            }
        }

        let now = Instant::now();
        while let Ok(ev) = hal_rx.try_recv() {
            debounce.note(now, ev);
        }
        let mut due = debounce.take_due(now).unwrap_or_default();
        let fallback_every = if watcher.is_none() || state.engine.is_none() || start_failed { Duration::from_secs(1) } else { Duration::from_secs(5) };
        if last_fallback.elapsed() >= fallback_every {
            last_fallback = now;
            due = HalEvents::ALL;
        }
        due.merge(std::mem::take(&mut deferred));
        if due.any() {
            if build.is_some() {
                deferred = due;
            } else {
                build = react(&mut state, due);
            }
        }
    }
}

fn react(state: &mut DaemonState, due: HalEvents) -> Option<Build> {
    let mut procs = None;
    let mut stale = false;
    if due.processes {
        let p = list_audio_processes();
        if prune_stale_pid_keys(&mut state.volumes, &p) {
            presets::save_apps(&state.volumes);
        }
        stale = state.engine.is_some() && layout_stale(&state.active_layout, &desired_layout(&state.volumes, &p));
        procs = Some(p);
    }
    let default_uid = default_output_uid().ok();
    let live = state.engine.as_ref().map(|e| LiveEngine { uid: &e.output_uid, device_rate: e.device_rate });
    let device_rate = state.engine.as_ref().and_then(|e| e.output_device).and_then(nominal_sample_rate);
    let plan = plan_rebuild(live, default_uid.as_deref(), device_rate, stale)?;
    let uid = match &plan {
        Rebuild::Start(u) | Rebuild::Output(u) => {
            println!("output is {u}; building engine");
            switch_output_layers(state, u);
            u.clone()
        }
        Rebuild::SampleRate(r) => {
            println!("output sample rate changed to {r} Hz; rebuilding");
            state.engine.as_ref()?.output_uid.clone()
        }
        Rebuild::Apps => {
            println!("app taps changed; rebuilding");
            state.engine.as_ref()?.output_uid.clone()
        }
    };
    let procs = procs.unwrap_or_else(list_audio_processes);
    Some(start_engine(Some(uid), state.settings.clone(), desired_layout(&state.volumes, &procs)))
}

fn merge_preset(current: &EqSettings, loaded: EqSettings, scope: LoadScope) -> EqSettings {
    match scope {
        LoadScope::All => EqSettings {
            balance: current.balance,
            limiter_ceiling_db: current.limiter_ceiling_db,
            correction: current.correction.clone(),
            ..loaded
        },
        LoadScope::EqOnly => EqSettings { bands: loaded.bands, preamp_db: loaded.preamp_db, auto_preamp: loaded.auto_preamp, solo_band: None, ..current.clone() },
        LoadScope::FxOnly => EqSettings { effects: loaded.effects, ..current.clone() },
    }
}

fn merge_patch(target: &mut serde_json::Value, patch: serde_json::Value) {
    let serde_json::Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = serde_json::Value::Object(Default::default());
    }
    let obj = target.as_object_mut().unwrap();
    for (k, v) in patch {
        if v.is_null() {
            obj.remove(&k);
        } else {
            merge_patch(obj.entry(k).or_insert(serde_json::Value::Null), v);
        }
    }
}

/// Applies a `Set` payload over the current settings. A payload that replaces `bands` without
/// naming `solo_band` clears the solo, which is what full-object clients (that omit a `None`
/// solo) have always meant. The correction is never changed by `Set`.
fn patch_settings(current: &EqSettings, patch: serde_json::Value) -> Result<EqSettings, String> {
    if !patch.is_object() {
        return Err("settings must be a JSON object".into());
    }
    let clears_solo = patch.get("bands").is_some() && patch.get("solo_band").is_none();
    let mut v = serde_json::to_value(current).map_err(|e| e.to_string())?;
    merge_patch(&mut v, patch);
    let mut s: EqSettings = serde_json::from_value(v).map_err(|e| format!("bad settings: {e}"))?;
    if clears_solo {
        s.solo_band = None;
    }
    s.correction = current.correction.clone();
    Ok(s)
}

fn handle(req: Request, state: &mut DaemonState) -> Response {
    match req {
        Request::Get => Response { ok: true, settings: Some(state.persisted.clone()), ..Default::default() },
        Request::Set { settings: patch, transient } => {
            let base = if transient { &state.settings } else { &state.persisted };
            let s = match patch_settings(base, patch) {
                Ok(s) => s,
                Err(e) => return Response::err(e),
            };
            let same_sound = serde_json::to_value((&s.bands, &s.effects)).ok() == serde_json::to_value((&state.settings.bands, &state.settings.effects)).ok();
            let name = same_sound.then(|| state.active_preset.clone());
            apply_settings_with(state, s, name, !transient)
        }
        Request::Status => {
            state.last_ui_activity = Instant::now();
            Response { ok: true, status: Some(state.status.clone()), ..Default::default() }
        }
        Request::Subscribe => Response::ok(),
        Request::ListOutputs => {
            let items = list_output_devices().into_iter().filter(|d| !is_virtual_loopback(&d.uid)).map(|d| OutputItem { uid: d.uid, name: d.name, is_default: d.is_default }).collect();
            Response { ok: true, outputs: Some(items), ..Default::default() }
        }
        Request::SetOutput { uid } => match set_default_output(&uid) {
            Ok(()) => Response::ok(),
            Err(e) => Response::err(e),
        },
        Request::ListApps => {
            let own = std::process::id() as i32;
            let mut apps: Vec<AppInfo> = list_audio_processes()
                .into_iter()
                .filter(|p| p.pid != own && (p.running_output || state.volumes.contains_key(&p.key())))
                .map(|p| {
                    let key = p.key();
                    let display_name = friendly_app_name(p.pid, &p.bundle_id);
                    let controlled = state.volumes.contains_key(&key);
                    let gain = state.volumes.get(&key).copied().unwrap_or(1.0);
                    AppInfo { key, display_name, pid: p.pid, running: p.running_output, controlled, gain }
                })
                .collect();
            for (k, g) in state.volumes.iter() {
                if !apps.iter().any(|a| a.key == *k) {
                    apps.push(AppInfo { key: k.clone(), display_name: friendly_app_name(-1, k), pid: 0, running: false, controlled: true, gain: *g });
                }
            }
            apps.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()).then(a.key.cmp(&b.key)));
            apps.dedup_by(|a, b| a.key == b.key);
            Response { ok: true, apps: Some(apps), ..Default::default() }
        }
        Request::SetAppVolume { key, gain } => {
            if key.is_empty() || key.len() > 200 {
                return Response::err("invalid app key");
            }
            if !state.volumes.contains_key(&key) && state.volumes.len() >= MAX_APPS {
                return Response::err(format!("at most {MAX_APPS} apps can have a volume"));
            }
            let gain = if gain.is_finite() { gain.clamp(0.0, 2.0) } else { 1.0 };
            state.volumes.insert(key.clone(), gain);
            presets::save_apps(&state.volumes);
            if let (Some(e), Some(i)) = (state.engine.as_ref(), state.active_layout.iter().position(|(k, _)| *k == key)) {
                e.set_app_gain(i, gain as f32);
            }
            Response::ok()
        }
        Request::ClearApp { key } => {
            state.volumes.remove(&key);
            presets::save_apps(&state.volumes);
            Response::ok()
        }
        Request::ListPresets => Response { ok: true, presets: Some(presets::list()), ..Default::default() },
        Request::LoadPreset { name, scope } => match presets::load(&name) {
            Ok(loaded) => {
                let merged = merge_preset(&state.persisted, loaded, scope);
                apply_settings(state, merged, Some(name))
            }
            Err(e) => Response::err(e),
        },
        Request::SavePreset { name } => match presets::save(&name, &state.persisted) {
            Ok(()) => {
                state.active_preset = name;
                state.status.active_preset = state.active_preset.clone();
                presets::save_current_preset(&state.active_preset);
                Response::ok()
            }
            Err(e) => Response::err(e),
        },
        Request::DeletePreset { name } => match presets::delete(&name) {
            Ok(()) => Response::ok(),
            Err(e) => Response::err(e),
        },
        Request::ListDeviceProfiles => Response { ok: true, device_profiles: Some(state.device_profiles.clone()), ..Default::default() },
        Request::SetDeviceProfile { uid, preset } => {
            match preset {
                Some(p) if !p.is_empty() => {
                    if let Err(e) = presets::load(&p) {
                        return Response::err(e);
                    }
                    state.device_profiles.insert(uid, p);
                }
                _ => {
                    state.device_profiles.remove(&uid);
                }
            }
            presets::save_device_profiles(&state.device_profiles);
            Response { ok: true, device_profiles: Some(state.device_profiles.clone()), ..Default::default() }
        }
        Request::AutoEqSearch { .. } | Request::AutoEqApply { .. } => Response::err("AutoEq requests are fetched on the connection thread"),
        Request::SetCorrection { correction } => set_correction(state, correction),
        Request::ImportCorrection { name, text } => match autoeq::parse_parametric(&text) {
            Ok((_, bands)) if bands.is_empty() => Response::err("no filters found in file"),
            Ok((preamp_db, bands)) => set_correction(state, Some(Correction { name, enabled: true, preamp_db, bands, ..Default::default() })),
            Err(e) => Response::err(e),
        },
        Request::ListCorrections => Response { ok: true, corrections: Some(state.corrections.clone()), library: Some(state.library.clone()), ..Default::default() },
        Request::ForgetCorrection { name } => {
            state.library.remove(&name);
            presets::save_library(&state.library);
            Response { ok: true, corrections: Some(state.corrections.clone()), library: Some(state.library.clone()), ..Default::default() }
        }
        Request::LoginItem { on } => {
            if let Some(on) = on
                && let Err(e) = crate::set_login_item(on)
            {
                return Response::err(e);
            }
            Response { ok: true, login: Some(crate::login_item_enabled()), ..Default::default() }
        }
        Request::Quit => {
            println!("quit requested");
            flush_current(state);
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                std::process::exit(0);
            });
            Response::ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: i32, bundle: &str) -> AudioProcess {
        AudioProcess { object_id: pid as u32 + 100, pid, bundle_id: bundle.into(), running_output: true }
    }

    #[test]
    fn watchdog_triggers_only_after_sustained_silence_with_an_outputting_app() {
        let t0 = Instant::now();
        let mut w = Watchdog::new(t0);
        assert!(!w.tick(t0, false, 0.0));
        assert!(!w.tick(t0 + Duration::from_secs(5), false, 0.0));
        let t = t0 + Duration::from_secs(10);
        assert!(!w.tick(t, true, 0.0));
        assert!(!w.tick(t + Duration::from_millis(1500), true, 0.0));
        assert!(w.tick(t + Duration::from_millis(2100), true, 0.0));
    }

    #[test]
    fn watchdog_resets_on_signal_and_backs_off_when_silence_persists() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut w = Watchdog::new(t0);
        assert!(!w.tick(at(0.0), true, 0.0));
        assert!(!w.tick(at(1.9), true, 0.5), "signal resets the silence timer");
        assert!(!w.tick(at(2.5), true, 0.0));
        assert!(w.tick(at(4.6), true, 0.0), "fires after 2 s of silence");
        assert!(!w.tick(at(5.0), true, 0.0));
        assert!(!w.tick(at(34.0), true, 0.0), "held back by the 30 s back-off");
        assert!(w.tick(at(35.0), true, 0.0), "fires again once the back-off ends");
        assert!(!w.tick(at(36.0), true, 0.0));
        assert!(!w.tick(at(90.0), true, 0.0), "second back-off is 60 s");
        assert!(w.tick(at(96.0), true, 0.0));
        assert!(!w.tick(at(100.0), true, 1.0), "real signal clears the state");
        assert!(!w.tick(at(101.0), true, 0.0));
        assert!(!w.tick(at(104.0), true, 0.0), "previous back-off window still applies");
    }

    #[test]
    fn stale_pid_keys_are_pruned_but_bundle_ids_kept() {
        let mut v: BTreeMap<String, f64> = BTreeMap::new();
        v.insert("pid:10".into(), 0.5);
        v.insert("pid:99".into(), 0.5);
        v.insert("com.spotify.client".into(), 0.8);
        assert!(prune_stale_pid_keys(&mut v, &[proc(10, ""), proc(11, "com.x")]));
        assert_eq!(v.keys().cloned().collect::<Vec<_>>(), vec!["com.spotify.client".to_string(), "pid:10".to_string()]);
        assert!(!prune_stale_pid_keys(&mut v, &[proc(10, "")]));
    }

    #[test]
    fn desired_layout_skips_own_pid_missing_apps_and_caps_at_max() {
        let mut v: BTreeMap<String, f64> = BTreeMap::new();
        v.insert("com.a".into(), 1.0);
        v.insert("com.gone".into(), 1.0);
        let me = std::process::id() as i32;
        let procs = vec![proc(1, "com.a"), proc(2, "com.a"), proc(me, "com.gone")];
        let l = desired_layout(&v, &procs);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, "com.a");
        assert_eq!(l[0].1.len(), 2);
        let mut many: BTreeMap<String, f64> = BTreeMap::new();
        let mut ps = Vec::new();
        for i in 0..20 {
            many.insert(format!("com.app{i}"), 1.0);
            ps.push(proc(1000 + i, &format!("com.app{i}")));
        }
        assert_eq!(desired_layout(&many, &ps).len(), MAX_APPS);
    }

    fn corr(name: &str) -> Correction {
        Correction { name: name.into(), enabled: true, preamp_db: -3.0, bands: vec![eqx_dsp::BandParams::new(eqx_dsp::FilterType::Peak, 3000.0, -4.0, 2.0)], ..Default::default() }
    }

    #[test]
    fn non_network_requests_pass_through_untouched() {
        assert!(matches!(run_network_part(Request::Status), Ok(Request::Status)));
    }

    #[test]
    fn fetched_autoeq_profile_becomes_a_set_correction_for_the_loop() {
        let (pre, bands) = autoeq::parse_parametric("Preamp: -4.5 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1.4\n").unwrap();
        match apply_request("HD 650".into(), "oratory1990".into(), "oratory1990/over-ear/HD%20650".into(), pre, bands) {
            Request::SetCorrection { correction: Some(c) } => {
                assert_eq!(c.name, "HD 650");
                assert!(c.enabled);
                assert_eq!(c.preamp_db, -4.5);
                assert_eq!(c.bands.len(), 1);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn loading_a_preset_never_touches_the_correction() {
        let current = EqSettings { correction: Some(corr("HD 650")), balance: 0.2, ..Default::default() };
        let loaded = presets::load("Bass boost").unwrap();
        for scope in [LoadScope::All, LoadScope::EqOnly, LoadScope::FxOnly] {
            let m = merge_preset(&current, loaded.clone(), scope);
            assert_eq!(m.correction, current.correction, "{scope:?}");
            assert_eq!(m.balance, 0.2);
        }
        assert_eq!(merge_preset(&current, loaded.clone(), LoadScope::All).bands, loaded.bands);
    }

    #[test]
    fn output_switch_picks_that_devices_correction_and_keeps_sound() {
        let base = EqSettings { bands: presets::load("Vocal").unwrap().bands, correction: Some(corr("old")), ..Default::default() };
        let mut corrections = BTreeMap::new();
        corrections.insert("hp".to_string(), corr("HD 650"));
        let none = BTreeMap::new();
        let (s, preset) = settings_for_output(&base, "hp", &none, &corrections);
        assert_eq!(s.correction.unwrap().name, "HD 650");
        assert_eq!(s.bands, base.bands);
        assert!(preset.is_none());
        let (s, _) = settings_for_output(&base, "speakers", &none, &corrections);
        assert!(s.correction.is_none());
        let mut profiles = BTreeMap::new();
        profiles.insert("hp".to_string(), "Bass boost".to_string());
        let (s, preset) = settings_for_output(&base, "hp", &profiles, &corrections);
        assert_eq!(preset.as_deref(), Some("Bass boost"));
        assert_eq!(s.correction.unwrap().name, "HD 650");
    }

    fn wire_set(line: &str) -> (serde_json::Value, bool) {
        match serde_json::from_str(line).unwrap() {
            Request::Set { settings, transient } => (settings, transient),
            r => panic!("{r:?}"),
        }
    }

    fn current() -> EqSettings {
        EqSettings { bands: presets::load("Vocal").unwrap().bands, correction: Some(corr("HD 650")), preamp_db: -2.0, balance: 0.3, limiter_ceiling_db: -1.0, solo_band: Some(1), ..Default::default() }
    }

    #[test]
    fn partial_set_only_changes_the_named_fields() {
        let cur = current();
        let (patch, transient) = wire_set(r#"{"cmd":"set","settings":{"preamp_db":3}}"#);
        assert!(!transient);
        let s = patch_settings(&cur, patch).unwrap();
        assert_eq!(s.preamp_db, 3.0);
        assert_eq!(s.bands, cur.bands);
        assert_eq!(s.balance, 0.3);
        assert_eq!(s.limiter_ceiling_db, -1.0);
        assert_eq!(s.solo_band, Some(1));
        assert_eq!(s.correction, cur.correction);
    }

    #[test]
    fn full_object_set_behaves_like_a_replace() {
        let cur = current();
        let mut sent = EqSettings { bands: presets::load("Bass boost").unwrap().bands, preamp_db: 1.5, bypass: true, correction: Some(corr("other")), ..Default::default() };
        let line = serde_json::to_string(&Request::set(&sent)).unwrap();
        assert!(!line.contains("transient"));
        let (patch, _) = wire_set(&line);
        let s = patch_settings(&cur, patch).unwrap();
        sent.correction = cur.correction.clone();
        assert_eq!(serde_json::to_value(&s).unwrap(), serde_json::to_value(&sent).unwrap());
        assert_eq!(s.solo_band, None, "an omitted solo_band alongside bands still clears the solo");
    }

    #[test]
    fn merge_patch_follows_rfc7396() {
        let mut v = serde_json::json!({"a": {"b": 1, "c": 2}, "d": [1, 2], "e": 1});
        merge_patch(&mut v, serde_json::json!({"a": {"b": 5, "c": null}, "d": [3], "f": {"g": 1}}));
        assert_eq!(v, serde_json::json!({"a": {"b": 5}, "d": [3], "e": 1, "f": {"g": 1}}));
    }

    #[test]
    fn set_rejects_non_objects_and_reads_transient() {
        assert!(patch_settings(&current(), serde_json::json!([1])).is_err());
        assert!(patch_settings(&current(), serde_json::json!({"preamp_db": "loud"})).is_err());
        let (_, transient) = wire_set(r#"{"cmd":"set","settings":{"bypass":true},"transient":true}"#);
        assert!(transient);
    }

    fn state_with(settings: EqSettings) -> DaemonState {
        DaemonState {
            settings: settings.clone(),
            persisted: settings,
            active_preset: "Custom".into(),
            engine: None,
            output_name: String::new(),
            volumes: BTreeMap::new(),
            device_profiles: BTreeMap::new(),
            corrections: BTreeMap::new(),
            library: BTreeMap::new(),
            active_layout: Vec::new(),
            status: Status::default(),
            last_ui_activity: Instant::now(),
            current_dirty: false,
        }
    }

    fn set(state: &mut DaemonState, line: &str) {
        let r = handle(serde_json::from_str(line).unwrap(), state);
        assert!(r.ok, "{:?}", r.error);
    }

    #[test]
    fn transient_sets_play_but_never_reach_the_persisted_copy() {
        let mut state = state_with(current());
        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":-4}}"#);
        assert!(state.current_dirty);
        state.current_dirty = false;
        set(&mut state, r#"{"cmd":"set","settings":{"bypass":true},"transient":true}"#);
        assert!(state.settings.bypass);
        assert!(!state.persisted.bypass);
        assert_eq!(state.persisted.preamp_db, -4.0);
        assert!(!state.current_dirty);
        let got = handle(Request::Get, &mut state).settings.unwrap();
        assert!(!got.bypass, "get returns the persisted settings so other clients never adopt a transient state");

        let r = handle(Request::LoadPreset { name: "Bass boost".into(), scope: LoadScope::FxOnly }, &mut state);
        assert!(r.ok);
        assert!(!state.persisted.bypass, "other edits build on the persisted settings, not the transient ones");
        assert!(!state.settings.bypass);

        set(&mut state, r#"{"cmd":"set","settings":{"bypass":true},"transient":true}"#);
        set(&mut state, r#"{"cmd":"set","settings":{"balance":0.1}}"#);
        assert!(!state.persisted.bypass, "a partial non-transient set patches the persisted settings");
        assert_eq!(state.persisted.balance, 0.1);
        assert!(state.current_dirty);
    }
}
