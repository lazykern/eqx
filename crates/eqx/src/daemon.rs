use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eqx_dsp::{AuParamValue, AuSpec, EffectSpec, EqSettings, MAX_AUS};
use eqx_dsp::spectrum::Analyzer;
use eqx_engine::au::{AuHandle, create_au, list_effect_units};
use eqx_engine::{AudioProcess, list_output_devices, set_default_output, Engine, MAX_APPS, MeterSnapshot, default_output_uid, is_virtual_loopback, list_audio_processes};

use crate::presets;
use crate::proto::{AppInfo, AuItem, OutputItem, Request, Response, Status, config_dir, socket_path};

type Job = (Request, Sender<Response>);

fn serve(stream: UnixStream, jobs: Sender<Job>) {
    let Ok(writer) = stream.try_clone() else { return };
    let mut writer = writer;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let resp = match serde_json::from_str::<Request>(&line) {
            Ok(req) => {
                let (tx, rx) = mpsc::channel();
                if jobs.send((req, tx)).is_err() {
                    break;
                }
                rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Response::err("daemon busy"))
            }
            Err(e) => Response::err(format!("bad request: {e}")),
        };
        let mut out = serde_json::to_string(&resp).unwrap_or_else(|_| "{\"ok\":false}".into());
        out.push('\n');
        if writer.write_all(out.as_bytes()).is_err() {
            break;
        }
    }
}

type Pending = Receiver<Option<Engine>>;

type Layout = Vec<(String, Vec<u32>)>;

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

pub struct AuSlot {
    subtype: String,
    manufacturer: String,
    handle: AuHandle,
    last: Vec<(u32, f64)>,
}

pub type AuSlots = Vec<Option<AuSlot>>;

pub fn sync_audio_units(engine: &mut Engine, settings: &EqSettings, slots: &mut AuSlots) {
    let specs: Vec<&AuSpec> = settings.effects.iter().filter_map(|e| if let EffectSpec::AudioUnit(a) = e { Some(a) } else { None }).take(MAX_AUS).collect();
    slots.resize_with(MAX_AUS, || None);
    for k in 0..MAX_AUS {
        match specs.get(k) {
            None => {
                if slots[k].take().is_some() {
                    let _ = engine.install_processor(k, None);
                }
            }
            Some(spec) => {
                let same = slots[k].as_ref().map(|s| s.subtype == spec.subtype && s.manufacturer == spec.manufacturer).unwrap_or(false);
                if !same {
                    if slots[k].take().is_some() {
                        let _ = engine.install_processor(k, None);
                    }
                    match create_au(&spec.subtype, &spec.manufacturer, engine.sample_rate()) {
                        Ok((handle, proc)) => {
                            if engine.install_processor(k, Some(proc)).is_ok() {
                                slots[k] = Some(AuSlot { subtype: spec.subtype.clone(), manufacturer: spec.manufacturer.clone(), handle, last: Vec::new() });
                            }
                        }
                        Err(e) => eprintln!("audio unit {}/{}: {e}", spec.subtype, spec.manufacturer),
                    }
                }
                if let Some(slot) = slots[k].as_mut() {
                    for p in &spec.params {
                        if slot.last.iter().find(|(id, _)| *id == p.id).map(|(_, v)| *v) != Some(p.value) {
                            slot.handle.set_param(p.id, p.value as f32);
                            slot.last.retain(|(id, _)| *id != p.id);
                            slot.last.push((p.id, p.value));
                        }
                    }
                }
            }
        }
    }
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

fn start_engine(uid: Option<String>, settings: EqSettings, layout: &Layout) -> Pending {
    let apps: Vec<Vec<u32>> = layout.iter().map(|(_, ids)| ids.clone()).collect();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = match Engine::start(uid, &settings, &apps) {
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
    rx
}

pub fn run(no_menubar: bool) -> i32 {
    let worker = std::thread::spawn(|| std::process::exit(run_loop()));
    if !no_menubar {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            crate::menubar::run_main(mtm);
        }
    }
    let _ = worker.join();
    0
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

    let mut settings = presets::sanitize(presets::load_current());
    let mut engine: Option<Engine> = None;
    let mut au_slots: AuSlots = Vec::new();
    let mut volumes: BTreeMap<String, f64> = presets::load_apps();
    let mut layout: Layout = desired_layout(&volumes, &list_audio_processes());
    let mut active_layout: Layout = layout.clone();
    let mut last_apps_check = Instant::now();
    let mut watchdog = Watchdog::new(Instant::now());
    let mut wd_last_energy = 0f64;
    let mut wd_last_check = Instant::now();
    let mut pending: Option<Pending> = Some(start_engine(None, settings.clone(), &layout));
    let mut last_check = Instant::now();
    let mut last_snap = MeterSnapshot::default();
    let mut last_tick = Instant::now();
    let (mut in_rms, mut out_rms) = (0.0, 0.0);
    let mut analyzer: Option<Analyzer> = None;
    let mut spectrum: Vec<f32> = Vec::new();
    let mut spec_buf: Vec<f32> = Vec::new();

    loop {
        if let Some(rx) = &pending {
            match rx.try_recv() {
                Ok(e) => {
                    pending = None;
                    engine = e;
                    analyzer = engine.as_ref().map(|e| Analyzer::new(e.sample_rate));
                    if let Some(e) = engine.as_mut() {
                        let _ = e.set_settings(settings.clone());
                        au_slots.clear();
                        sync_audio_units(e, &settings, &mut au_slots);
                        apply_gains(e, &active_layout, &volumes);
                        last_snap = e.meters();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => pending = None,
            }
        }

        match jobs_rx.recv_timeout(Duration::from_millis(100)) {
            Ok((req, reply)) => {
                let resp = handle(req, &mut settings, &mut engine, in_rms, out_rms, &spectrum, &mut volumes, &active_layout, &mut au_slots);
                let _ = reply.send(resp);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return 0,
        }

        if last_tick.elapsed() >= Duration::from_millis(100) {
            last_tick = Instant::now();
            if let (Some(e), Some(a)) = (engine.as_mut(), analyzer.as_mut()) {
                e.drain_spectrum_samples(&mut spec_buf);
                a.push(&spec_buf);
                spectrum = a.compute(3.0).iter().map(|v| (v * 10.0).round() / 10.0).collect();
            }
            if let Some(e) = &engine {
                let snap: MeterSnapshot = e.meters();
                if let Some((i, o)) = snap.window_since(&last_snap) {
                    in_rms = i;
                    out_rms = o;
                } else {
                    in_rms = 0.0;
                    out_rms = 0.0;
                }
                last_snap = snap;
            }
        }

        if wd_last_check.elapsed() >= Duration::from_millis(500) && pending.is_none() {
            wd_last_check = Instant::now();
            if let Some(e) = &engine {
                let energy: f64 = e.meters().tap_sumsq.iter().sum();
                let own = std::process::id() as i32;
                let outputting = list_audio_processes().iter().any(|p| p.pid != own && p.running_output);
                let delta = energy - wd_last_energy;
                wd_last_energy = energy;
                if watchdog.tick(Instant::now(), outputting, delta) {
                    println!("tap delivered silence while an app is outputting; rebuilding");
                    let uid = e.output_uid.clone();
                    drop(engine.take());
                    analyzer = None;
                    wd_last_energy = 0.0;
                    layout = desired_layout(&volumes, &list_audio_processes());
                    active_layout = layout.clone();
                    pending = Some(start_engine(Some(uid), settings.clone(), &layout));
                }
            } else {
                wd_last_energy = 0.0;
            }
        }

        if last_apps_check.elapsed() >= Duration::from_millis(1000) && pending.is_none() && engine.is_some() {
            last_apps_check = Instant::now();
            let procs = list_audio_processes();
            if prune_stale_pid_keys(&mut volumes, &procs) {
                presets::save_apps(&volumes);
            }
            let want = desired_layout(&volumes, &procs);
            if want != active_layout {
                println!("app taps changed: {:?}; rebuilding", want.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>());
                let uid = engine.as_ref().map(|e| e.output_uid.clone());
                drop(engine.take());
                analyzer = None;
                active_layout = want.clone();
                layout = want;
                pending = Some(start_engine(uid, settings.clone(), &layout));
            }
        }

        if last_check.elapsed() >= Duration::from_millis(750) {
            last_check = Instant::now();
            let current = default_output_uid().ok();
            let want_restart = pending.is_none()
                && match (&engine, &current) {
                    (Some(e), Some(u)) => *u != e.output_uid && !is_virtual_loopback(u),
                    (None, Some(u)) => !is_virtual_loopback(u),
                    _ => false,
                };
            if want_restart {
                println!("output changed to {current:?}; rebuilding");
                drop(engine.take());
                analyzer = None;
                layout = desired_layout(&volumes, &list_audio_processes());
                active_layout = layout.clone();
                pending = Some(start_engine(current, settings.clone(), &layout));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle(req: Request, settings: &mut EqSettings, engine: &mut Option<Engine>, in_rms: f64, out_rms: f64, spectrum: &[f32], volumes: &mut BTreeMap<String, f64>, active: &Layout, au_slots: &mut AuSlots) -> Response {
    let mut apply = |s: EqSettings, settings: &mut EqSettings, engine: &mut Option<Engine>| -> Response {
        let s = presets::sanitize(s);
        if let Some(e) = engine.as_mut() {
            sync_audio_units(e, &s, au_slots);
            if let Err(err) = e.set_settings(s.clone()) {
                return Response::err(err);
            }
        }
        presets::save_current(&s);
        *settings = s.clone();
        Response { ok: true, settings: Some(s), ..Default::default() }
    };
    match req {
        Request::Get => Response { ok: true, settings: Some(settings.clone()), ..Default::default() },
        Request::Set { settings: s } => apply(s, settings, engine),
        Request::Status => {
            let snap = engine.as_ref().map(|e| e.meters()).unwrap_or_default();
            Response {
                ok: true,
                status: Some(Status {
                    output_uid: engine.as_ref().map(|e| e.output_uid.clone()).unwrap_or_default(),
                    sample_rate: engine.as_ref().map(|e| e.sample_rate).unwrap_or(0.0),
                    in_rms,
                    out_rms,
                    callbacks: snap.callbacks,
                    unsupported: snap.unsupported,
                    spectrum: spectrum.to_vec(),
                }),
                ..Default::default()
            }
        }
        Request::ListOutputs => {
            let items = list_output_devices().into_iter().filter(|d| !is_virtual_loopback(&d.uid)).map(|d| OutputItem { uid: d.uid, name: d.name, is_default: d.is_default }).collect();
            Response { ok: true, outputs: Some(items), ..Default::default() }
        }
        Request::SetOutput { uid } => match set_default_output(&uid) {
            Ok(()) => Response::ok(),
            Err(e) => Response::err(e),
        },
        Request::ListAudioUnits => {
            let items = list_effect_units().into_iter().map(|u| AuItem { name: u.name, subtype: u.subtype, manufacturer: u.manufacturer }).collect();
            Response { ok: true, audio_units: Some(items), ..Default::default() }
        }
        Request::AddAudioUnit { subtype, manufacturer } => {
            let n = settings.effects.iter().filter(|e| matches!(e, EffectSpec::AudioUnit(_))).count();
            if n >= MAX_AUS {
                return Response::err(format!("at most {MAX_AUS} AudioUnits"));
            }
            let Some(info) = list_effect_units().into_iter().find(|u| u.subtype == subtype && u.manufacturer == manufacturer) else {
                return Response::err(format!("no effect AudioUnit {subtype}/{manufacturer}"));
            };
            let sr = engine.as_ref().map(|e| e.sample_rate()).unwrap_or(48_000.0);
            let params: Vec<AuParamValue> = match create_au(&subtype, &manufacturer, sr) {
                Ok((h, _)) => h.parameters(),
                Err(e) => return Response::err(e),
            };
            let mut s = settings.clone();
            s.effects.push(EffectSpec::AudioUnit(AuSpec { enabled: true, name: info.name, subtype, manufacturer, params }));
            apply(s, settings, engine)
        }
        Request::ListApps => {
            let own = std::process::id() as i32;
            let mut apps: Vec<AppInfo> = list_audio_processes()
                .into_iter()
                .filter(|p| p.pid != own && (p.running_output || volumes.contains_key(&p.key())))
                .map(|p| AppInfo { key: p.key(), pid: p.pid, running: p.running_output, controlled: volumes.contains_key(&p.key()), gain: volumes.get(&p.key()).copied().unwrap_or(1.0) })
                .collect();
            for (k, g) in volumes.iter() {
                if !apps.iter().any(|a| a.key == *k) {
                    apps.push(AppInfo { key: k.clone(), pid: 0, running: false, controlled: true, gain: *g });
                }
            }
            apps.sort_by(|a, b| a.key.cmp(&b.key));
            apps.dedup_by(|a, b| a.key == b.key);
            Response { ok: true, apps: Some(apps), ..Default::default() }
        }
        Request::SetAppVolume { key, gain } => {
            if key.is_empty() || key.len() > 200 {
                return Response::err("invalid app key");
            }
            if !volumes.contains_key(&key) && volumes.len() >= MAX_APPS {
                return Response::err(format!("at most {MAX_APPS} apps can have a volume"));
            }
            let gain = if gain.is_finite() { gain.clamp(0.0, 2.0) } else { 1.0 };
            volumes.insert(key.clone(), gain);
            presets::save_apps(volumes);
            if let (Some(e), Some(i)) = (engine.as_ref(), active.iter().position(|(k, _)| *k == key)) {
                e.set_app_gain(i, gain as f32);
            }
            Response::ok()
        }
        Request::ClearApp { key } => {
            volumes.remove(&key);
            presets::save_apps(volumes);
            Response::ok()
        }
        Request::ListPresets => Response { ok: true, presets: Some(presets::list()), ..Default::default() },
        Request::LoadPreset { name } => match presets::load(&name) {
            Ok(s) => apply(s, settings, engine),
            Err(e) => Response::err(e),
        },
        Request::SavePreset { name } => match presets::save(&name, settings) {
            Ok(()) => Response::ok(),
            Err(e) => Response::err(e),
        },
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
}
