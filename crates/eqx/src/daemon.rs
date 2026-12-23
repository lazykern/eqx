use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use eqx_dsp::loudness::LoudnessMeter;
use eqx_dsp::spectrum::Analyzer;
use eqx_dsp::{AuParamValue, AuSpec, ConvolverParams, Correction, CorrectionAdjust, EffectSpec, EqSettings, MAX_AUS, MAX_EFFECTS, db_to_lin};
use serde::{Deserialize, Serialize};
use eqx_engine::au::{AuHandle, create_au, list_effect_units};
use eqx_engine::{
    AudioProcess, CallTracker, Debouncer, Engine, HalEvent, HalEvents, HalWatcher, LiveEngine, MAX_APPS, MeterSnapshot, Permission, Phase, PowerEvent, Rebuild, WakeGate, allow_idle_sleep, bypass_stale,
    capture_permission, default_output_device, default_output_uid, device_has_volume, friendly_app_name, in_call_keys, is_virtual_loopback, layout_stale, list_audio_processes, list_output_devices, nominal_sample_rate, plan_rebuild,
    set_default_output, watch_power,
};

use crate::{apo, autoeq, backup, presets, spinorama};
use crate::eqmodel::{EqModel, EqPresetSlots, EqType};
use crate::proto::EqPresetInfo;
use crate::proto::{
    AppInfo, AppSound, AuItem, AutoEqHit, CallApp, EngineHealth, EngineState, NO_PERMISSION_HINT, OutputItem, PROTO_VERSION, PresetKind, Request, ResetScope, Response, AppSoundTrigger, Slot, StateEvent, Status, config_dir,
    socket_path,
};

enum Job {
    Rpc(Request, Sender<Response>),
    Subscribe(SyncSender<String>, bool, bool, bool),
    Power(PowerEvent),
}

fn serve(stream: UnixStream, jobs: Sender<Job>) {
    let Ok(writer) = stream.try_clone() else { return };
    let mut writer = writer;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Request>(&line) {
            Ok(Request::Subscribe { events, meters, spectrum_pre }) => {
                let (sub_tx, sub_rx) = mpsc::sync_channel::<String>(2);
                if jobs.send(Job::Subscribe(sub_tx, events, meters, spectrum_pre)).is_err() {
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

fn sanitize_ir_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let trimmed = s.trim();
    if trimmed.is_empty() { "autoeq".into() } else { trimmed.chars().take(80).collect() }
}

fn run_network_part(req: Request) -> Result<Request, Box<Response>> {
    match req {
        Request::AutoEqSearch { query, refresh } => Err(Box::new(match autoeq::fetch_index(refresh) {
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
        Request::AutoEqApply { path, name, source } => autoeq::fetch_entry_by_path(&path)
            .map(|(preamp_db, bands)| apply_request(name, source, path, preamp_db, bands))
            .map_err(|e| Box::new(Response::err(e))),
        Request::AutoEqDownloadIr { path, name, linear_phase, sample_rate, apply } => {
            let sr = sample_rate.unwrap_or(48_000);
            let bytes = autoeq::fetch_ir_wav(&path, linear_phase, sr).map_err(|e| Box::new(Response::err(e)))?;
            let phase = if linear_phase { "linear" } else { "minphase" };
            let filename = format!("{}-{phase}-{sr}.wav", sanitize_ir_stem(&name));
            let stored = presets::import_ir_bytes(&filename, &bytes, true).map_err(|e| Box::new(Response::err(e)))?;
            if !apply {
                return Err(Box::new(Response {
                    ok: true,
                    ir_name: Some(stored),
                    irs: Some(presets::list_irs()),
                    ..Default::default()
                }));
            }
            Ok(Request::AutoEqDownloadIr { path, name: stored, linear_phase, sample_rate: Some(sr), apply: true })
        }
        Request::OnlineSearch { source, query, refresh } => Err(Box::new(if source.eq_ignore_ascii_case("spinorama") {
            match spinorama::fetch_index(refresh) {
                Ok(entries) => {
                    let hits: Vec<AutoEqHit> = spinorama::search(&entries, &query)
                        .into_iter()
                        .take(50)
                        .map(|e| AutoEqHit { name: e.name.clone(), source: e.source.clone(), path: e.path.clone() })
                        .collect();
                    Response { ok: true, autoeq_hits: Some(hits), ..Default::default() }
                }
                Err(e) => Response::err(e),
            }
        } else {
            match autoeq::fetch_index(refresh) {
                Ok(entries) => {
                    let hits: Vec<AutoEqHit> = autoeq::search(&entries, &query)
                        .into_iter()
                        .take(50)
                        .map(|e| AutoEqHit { name: e.name.clone(), source: e.source.clone(), path: e.path.clone() })
                        .collect();
                    Response { ok: true, autoeq_hits: Some(hits), ..Default::default() }
                }
                Err(e) => Response::err(e),
            }
        })),
        Request::OnlineApply { source, path, name, .. } => {
            if source.eq_ignore_ascii_case("spinorama") {
                let target = if path.is_empty() { name.clone() } else { path.clone() };
                spinorama::fetch_eq(&target)
                    .map(|(preamp_db, bands)| apply_request(name, "Spinorama".into(), target, preamp_db, bands))
                    .map_err(|e| Box::new(Response::err(e)))
            } else {
                autoeq::fetch_entry_by_path(&path)
                    .map(|(preamp_db, bands)| apply_request(name, "AutoEq".into(), path, preamp_db, bands))
                    .map_err(|e| Box::new(Response::err(e)))
            }
        }
        req => Ok(req),
    }
}

fn apply_request(name: String, source: String, path: String, preamp_db: f64, bands: Vec<eqx_dsp::BandParams>) -> Request {
    Request::SetCorrection { correction: Some(Correction { name, enabled: true, preamp_db, bands, source, path, ..Default::default() }) }
}

type Layout = Vec<(String, Vec<u32>)>;

const WARMUP_TIMEOUT: Duration = Duration::from_millis(500);

/// A replacement engine being built while the current one keeps playing. It starts gated
/// (taps already muting their sources, output silent); once it has run a callback the old
/// engine is dropped and the new one is opened with a short fade-in.
struct Build {
    rx: Receiver<Result<Engine, String>>,
    engine: Option<Engine>,
    uid: Option<String>,
    layout: Layout,
    bypass: Layout,
    since: Instant,
}

enum BuildStep {
    Waiting,
    Ready(Box<Engine>, Layout, Layout),
    Failed(Option<String>, String),
}

impl Build {
    fn poll(&mut self) -> BuildStep {
        if self.engine.is_none() {
            match self.rx.try_recv() {
                Ok(Ok(e)) => {
                    self.engine = Some(e);
                    self.since = Instant::now();
                }
                Ok(Err(e)) => return BuildStep::Failed(self.uid.take(), e),
                Err(mpsc::TryRecvError::Disconnected) => return BuildStep::Failed(self.uid.take(), "engine thread exited".into()),
                Err(mpsc::TryRecvError::Empty) => return BuildStep::Waiting,
            }
        }
        let warm = self.engine.as_ref().is_some_and(|e| e.meters().callbacks > 0);
        if warm || self.since.elapsed() >= WARMUP_TIMEOUT {
            return BuildStep::Ready(Box::new(self.engine.take().unwrap()), std::mem::take(&mut self.layout), std::mem::take(&mut self.bypass));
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

fn desired_layout(volumes: &BTreeMap<String, f64>, procs: &[AudioProcess], bypassed: &BTreeSet<String>) -> Layout {
    let own = std::process::id() as i32;
    volumes
        .keys()
        .filter(|k| !bypassed.contains(*k))
        .filter_map(|k| {
            let ids: Vec<u32> = procs.iter().filter(|p| p.pid != own && p.key() == *k).map(|p| p.object_id).collect();
            (!ids.is_empty()).then(|| (k.clone(), ids))
        })
        .take(MAX_APPS)
        .collect()
}

fn bypass_layout(keys: &BTreeSet<String>, procs: &[AudioProcess]) -> Layout {
    let own = std::process::id() as i32;
    keys.iter()
        .filter_map(|k| {
            let ids: Vec<u32> = procs.iter().filter(|p| p.pid != own && p.key() == *k).map(|p| p.object_id).collect();
            (!ids.is_empty()).then(|| (k.clone(), ids))
        })
        .collect()
}

fn layouts(state: &DaemonState, procs: &[AudioProcess]) -> (Layout, Layout) {
    let bypassed = state.calls.active();
    (desired_layout(&state.volumes, procs, &bypassed), bypass_layout(&bypassed, procs))
}

fn call_apps(keys: &BTreeSet<String>, procs: &[AudioProcess]) -> Vec<CallApp> {
    keys.iter()
        .map(|k| {
            let name = procs.iter().find(|p| p.key() == *k).map(|p| friendly_app_name(p.pid, &p.bundle_id)).unwrap_or_else(|| friendly_app_name(-1, k));
            CallApp { key: k.clone(), name }
        })
        .collect()
}

/// Folds what the daemon knows into one state. A denied permission wins; with an unknown
/// permission, a tap that stays silent while other apps play is taken as a denial too.
pub fn engine_health(has_engine: bool, building: bool, last_error: Option<&str>, perm: Permission, silent_while_playing: bool) -> EngineHealth {
    let health = |state, message: Option<&str>| EngineHealth { state, message: message.map(str::to_string) };
    if perm == Permission::Denied || (has_engine && silent_while_playing && perm != Permission::Granted) {
        return health(EngineState::NoPermission, Some(NO_PERMISSION_HINT));
    }
    match (has_engine, last_error, building) {
        (true, _, _) => health(EngineState::Running, None),
        (false, Some(e), _) => health(EngineState::Error, Some(e)),
        (false, None, true) => health(EngineState::Starting, None),
        (false, None, false) => health(EngineState::Idle, None),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct DaemonPrefs {
    pub calls_bypass: bool,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub off_outputs: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_fx_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eq_menubar_presets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx_menubar_presets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eq_user_order: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx_user_order: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub master_volumes: BTreeMap<String, f64>,
}

impl Default for DaemonPrefs {
    fn default() -> Self {
        Self {
            calls_bypass: true,
            off_outputs: BTreeSet::new(),
            fallback_preset: None,
            fallback_fx_preset: None,
            eq_menubar_presets: Vec::new(),
            fx_menubar_presets: Vec::new(),
            eq_user_order: Vec::new(),
            fx_user_order: Vec::new(),
            master_volumes: BTreeMap::new(),
        }
    }
}

impl DaemonPrefs {
    fn menubar(&self, kind: PresetKind) -> &[String] {
        match kind {
            PresetKind::Eq => &self.eq_menubar_presets,
            PresetKind::Fx => &self.fx_menubar_presets,
        }
    }

    fn menubar_mut(&mut self, kind: PresetKind) -> &mut Vec<String> {
        match kind {
            PresetKind::Eq => &mut self.eq_menubar_presets,
            PresetKind::Fx => &mut self.fx_menubar_presets,
        }
    }

    fn user_order(&self, kind: PresetKind) -> &[String] {
        match kind {
            PresetKind::Eq => &self.eq_user_order,
            PresetKind::Fx => &self.fx_user_order,
        }
    }

    fn user_order_mut(&mut self, kind: PresetKind) -> &mut Vec<String> {
        match kind {
            PresetKind::Eq => &mut self.eq_user_order,
            PresetKind::Fx => &mut self.fx_user_order,
        }
    }
}

fn eq_type_rank(t: EqType) -> usize {
    match t {
        EqType::Simple => 0,
        EqType::Graphic10 => 1,
        EqType::Graphic15 => 2,
        EqType::Graphic31 => 3,
        EqType::Parametric => 4,
    }
}

fn is_builtin_preset(kind: PresetKind, name: &str) -> bool {
    match kind {
        PresetKind::Eq => presets::builtin_eq().iter().any(|(n, _)| *n == name),
        PresetKind::Fx => presets::builtin_fx().iter().any(|(n, _)| *n == name),
    }
}

fn dedup_preserve(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    items.into_iter().filter(|s| seen.insert(s.clone())).collect()
}

fn cleaned_menubar(kind: PresetKind, raw: &[String]) -> Vec<String> {
    let existing: BTreeSet<String> = presets::list(kind).into_iter().collect();
    dedup_preserve(raw.iter().filter(|n| existing.contains(n.as_str())).cloned().collect())
}

fn cleaned_user_order(kind: PresetKind, raw: &[String]) -> Vec<String> {
    let all = presets::list(kind);
    let user_existing: BTreeSet<String> = all.iter().filter(|n| !is_builtin_preset(kind, n)).cloned().collect();
    let mut out: Vec<String> = raw.iter().filter(|n| user_existing.contains(n.as_str())).cloned().collect();
    for n in all {
        if user_existing.contains(&n) && !out.contains(&n) {
            out.push(n);
        }
    }
    dedup_preserve(out)
}

fn ordered_presets(kind: PresetKind, prefs: &DaemonPrefs) -> Vec<String> {
    let mut out = cleaned_user_order(kind, prefs.user_order(kind));
    let all: BTreeSet<String> = presets::list(kind).into_iter().collect();
    let mut built_in: Vec<String> = match kind {
        PresetKind::Eq => presets::builtin_eq().into_iter().map(|(n, _)| n.to_string()).collect(),
        PresetKind::Fx => presets::builtin_fx().into_iter().map(|(n, _)| n.to_string()).collect(),
    };
    built_in.retain(|n| all.contains(n));
    if kind == PresetKind::Eq {
        built_in.sort_by_key(|n| presets::eq_preset_type(n).map_or(99, eq_type_rank));
    }
    out.extend(built_in);
    out
}

fn eq_preset_info(names: &[String]) -> BTreeMap<String, EqPresetInfo> {
    names.iter().map(|name| {
        let description = presets::builtin_eq_description(name).map(str::to_owned);
        let info = EqPresetInfo { builtin: is_builtin_preset(PresetKind::Eq, name), eq_type: presets::eq_preset_type(name), description };
        (name.clone(), info)
    }).collect()
}

fn presets_response(state: &DaemonState, warnings: Vec<String>) -> Response {
    let eq = ordered_presets(PresetKind::Eq, &state.prefs);
    let fx = ordered_presets(PresetKind::Fx, &state.prefs);
    Response {
        ok: true,
        presets: Some(eq.clone()),
        eq_preset_info: Some(eq_preset_info(&eq)),
        eq_presets: Some(eq),
        fx_presets: Some(fx),
        eq_menubar_presets: Some(cleaned_menubar(PresetKind::Eq, state.prefs.menubar(PresetKind::Eq))),
        fx_menubar_presets: Some(cleaned_menubar(PresetKind::Fx, state.prefs.menubar(PresetKind::Fx))),
        eq_user_order: Some(cleaned_user_order(PresetKind::Eq, state.prefs.user_order(PresetKind::Eq))),
        fx_user_order: Some(cleaned_user_order(PresetKind::Fx, state.prefs.user_order(PresetKind::Fx))),
        warnings,
        ..Default::default()
    }
}

/// eqx is off on an output the user turned off; the decision follows the output the settings
/// were resolved for, not the engine's, which lags behind during a rebuild.
pub fn output_is_off(off_outputs: &BTreeSet<String>, uid: Option<&str>) -> bool {
    uid.is_some_and(|u| off_outputs.contains(u))
}

fn prefs_path() -> std::path::PathBuf {
    config_dir().join("daemon.json")
}

fn load_prefs(path: &std::path::Path) -> DaemonPrefs {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_prefs(path: &std::path::Path, prefs: &DaemonPrefs) -> Result<(), String> {
    let text = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

fn app_sounds_path() -> std::path::PathBuf {
    config_dir().join("app_sounds.json")
}

fn load_app_sounds(path: &std::path::Path) -> Vec<AppSound> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_app_sounds(path: &std::path::Path, sounds: &[AppSound]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(sounds).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

fn master_volume_for(prefs: &DaemonPrefs, uid: Option<&str>) -> f64 {
    uid.and_then(|u| prefs.master_volumes.get(u).copied()).unwrap_or(0.0).clamp(-60.0, 6.0)
}

fn apply_master_volume(state: &mut DaemonState) {
    let uid = state.engine.as_ref().map(|e| e.output_uid.as_str()).or(state.settings_uid.as_deref());
    let db = master_volume_for(&state.prefs, uid);
    let lin = if db <= -60.0 { 0.0 } else { db_to_lin(db) as f32 };
    if let Some(e) = state.engine.as_ref() {
        e.set_master_gain(lin);
    }
    state.status.master_volume_db = db;
    state.status.hw_volume = state.hw_volume;
}

fn evaluate_app_sounds(state: &mut DaemonState, now: Instant, procs: &[AudioProcess]) {
    if device_bypass(state) || (state.prefs.calls_bypass && !state.calls.active().is_empty()) {
        return;
    }
    let matched = state.app_sounds.iter().find(|r| match r.trigger {
        AppSoundTrigger::Playing => procs.iter().any(|p| {
            p.running_output && (p.bundle_id.eq_ignore_ascii_case(&r.bundle_id) || p.key().eq_ignore_ascii_case(&r.bundle_id))
        }),
        AppSoundTrigger::Frontmost => state.front_app.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&r.bundle_id)),
    }).cloned();
    let target = matched.as_ref().map(|r| r.bundle_id.clone());
    if target == state.active_app_sound {
        state.app_sound_pending = None;
        return;
    }
    match &state.app_sound_pending {
        Some((pending_target, since)) if *pending_target == target => {
            if now.duration_since(*since) < Duration::from_secs(2) {
                return;
            }
        }
        _ => {
            state.app_sound_pending = Some((target, now));
            return;
        }
    }
    state.app_sound_pending = None;
    state.active_app_sound = target;
    if let Some(sound) = matched {
        if let Some(eq_name) = sound.preset {
            let _ = handle(Request::LoadPreset { name: eq_name, kind: PresetKind::Eq }, state);
        }
        if let Some(fx_name) = sound.fx_preset {
            let _ = handle(Request::LoadPreset { name: fx_name, kind: PresetKind::Fx }, state);
        }
    } else if let Some(uid) = state.settings_uid.clone() {
        let eq_target = state.device_profiles.get(&uid).cloned().or_else(|| state.prefs.fallback_preset.clone());
        let fx_target = state.device_fx_profiles.get(&uid).cloned().or_else(|| state.prefs.fallback_fx_preset.clone());
        if let Some(eq_name) = eq_target {
            let _ = handle(Request::LoadPreset { name: eq_name, kind: PresetKind::Eq }, state);
        }
        if let Some(fx_name) = fx_target {
            let _ = handle(Request::LoadPreset { name: fx_name, kind: PresetKind::Fx }, state);
        }
    }
    bump(state, Section::Engine);
}

fn apply_gains(engine: &Engine, layout: &Layout, volumes: &BTreeMap<String, f64>) {
    for (i, (k, _)) in layout.iter().enumerate() {
        engine.set_app_gain(i, volumes.get(k).copied().unwrap_or(1.0) as f32);
    }
}

fn start_engine(uid: Option<String>, settings: EqSettings, (layout, bypass): (Layout, Layout)) -> Build {
    let apps: Vec<Vec<u32>> = layout.iter().map(|(_, ids)| ids.clone()).collect();
    let bypass_ids: Vec<u32> = bypass.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
    let (tx, rx) = mpsc::channel();
    let target = uid.clone();
    std::thread::spawn(move || {
        let prepare = |sr: f64| {
            let mut eng = settings.for_engine(sr);
            presets::prepare_convolvers(&mut eng, sr);
            eng
        };
        let r = Engine::start_gated(target, &prepare, &apps, &bypass_ids);
        match &r {
            Ok(e) => println!("engine on {} @ {} Hz", e.output_uid, e.sample_rate),
            Err(e) => eprintln!("engine not running: {e}"),
        }
        let _ = tx.send(r);
    });
    Build { rx, engine: None, uid, layout, bypass, since: Instant::now() }
}

pub fn run(no_menubar: bool) -> i32 {
    let open_window = std::env::var_os("EQX_OPEN_WINDOW").is_some();
    run_impl(no_menubar, open_window)
}

fn spawn_daemon_process(no_menubar: bool, open_window: bool) -> Result<std::process::Child, String> {
    let exe = std::env::current_exe().map_err(|e| format!("failed to resolve eqx binary: {e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("run");
    if no_menubar {
        cmd.arg("--no-menubar");
    }
    if open_window {
        cmd.env("EQX_OPEN_WINDOW", "1");
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("failed to start eqx daemon: {e}"))
}

/// Starts the daemon detached in the background and waits until its socket accepts connections.
/// Returns `Ok(true)` if started, or `Ok(false)` if a current daemon was already running.
pub fn start_background(no_menubar: bool) -> Result<bool, String> {
    if UnixStream::connect(socket_path()).is_ok() && !replace_outdated_daemon() {
        return Ok(false);
    }
    let mut child = spawn_daemon_process(no_menubar, false)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if UnixStream::connect(socket_path()).is_ok() {
            return Ok(true);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Err(format!("daemon exited immediately ({status})")),
            Ok(None) => {}
            Err(e) => return Err(format!("failed checking daemon process: {e}")),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("timed out waiting for daemon to start".into())
}

/// Sends a quit request to the running daemon and waits until its socket closes.
/// Returns `Ok(true)` if stopped, or `Ok(false)` if no daemon was running.
pub fn stop_and_wait() -> Result<bool, String> {
    if UnixStream::connect(socket_path()).is_err() {
        return Ok(false);
    }
    let mut client = crate::proto::Client::connect()?;
    let resp = client.call_with_timeout(&Request::Quit, Duration::from_secs(2))?;
    if !resp.ok {
        return Err(resp.error.unwrap_or_else(|| "daemon refused quit".into()));
    }
    drop(client);
    wait_until_stopped().map(|()| true)
}

/// Waits until the daemon socket stops accepting connections.
pub fn wait_until_stopped() -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if UnixStream::connect(socket_path()).is_err() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("timed out waiting for daemon to stop".into())
}

fn run_impl(no_menubar: bool, open_window: bool) -> i32 {
    if UnixStream::connect(socket_path()).is_ok() && !replace_outdated_daemon() {
        if !no_menubar && open_window {
            return crate::launch_ui(&[]);
        }
        eprintln!("another eqx daemon is already running");
        return 0;
    }
    let worker = std::thread::spawn(|| std::process::exit(run_loop()));
    if !no_menubar {
        match crate::ui_binary() {
            Some(bin) => supervise_menubar_ui(&bin, open_window),
            None => eprintln!("eqx-ui not found; running without a menu bar"),
        }
    }
    let _ = worker.join();
    0
}

fn is_outdated(status: &Response) -> bool {
    status.ok && (status.rev.is_none() || status.status.as_ref().is_some_and(|s| s.proto < PROTO_VERSION))
}

/// A daemon from before revisions replaces whole settings on partial sets, so newer clients would
/// wipe the EQ, and one from an older protocol misreads newer clients.
/// Asks it to quit and reports whether the socket is free afterwards.
fn replace_outdated_daemon() -> bool {
    let Ok(mut c) = crate::proto::Client::connect() else { return true };
    let outdated = c.call_with_timeout(&Request::Status, Duration::from_secs(2)).map(|r| is_outdated(&r)).unwrap_or(false);
    if !outdated {
        return false;
    }
    eprintln!("replacing an older eqx daemon");
    let _ = c.call_with_timeout(&Request::Quit, Duration::from_secs(2));
    drop(c);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if UnixStream::connect(socket_path()).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("the older eqx daemon did not quit");
    false
}

/// Runs the SwiftUI menu bar app as a child and restarts it if it crashes.
/// A clean exit (the user quit it) is respected.
fn supervise_menubar_ui(bin: &std::path::Path, open_on_first_start: bool) {
    let mut recent: Vec<Instant> = Vec::new();
    let mut first = true;
    loop {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(["--agent", "--managed"]);
        if first && open_on_first_start {
            cmd.arg("--open");
        }
        first = false;
        let status = cmd.status();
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
    for (k, slot_opt) in slots.iter_mut().enumerate().take(MAX_AUS) {
        match specs.get(k) {
            None => {
                if slot_opt.take().is_some() {
                    let _ = engine.install_processor(k, None);
                }
            }
            Some(spec) => {
                let same = slot_opt.as_ref().map(|s| s.subtype == spec.subtype && s.manufacturer == spec.manufacturer).unwrap_or(false);
                if !same {
                    if slot_opt.take().is_some() {
                        let _ = engine.install_processor(k, None);
                    }
                    match create_au(&spec.subtype, &spec.manufacturer, engine.sample_rate) {
                        Ok((handle, proc)) => {
                            if engine.install_processor(k, Some(proc)).is_ok() {
                                *slot_opt = Some(AuSlot { subtype: spec.subtype.clone(), manufacturer: spec.manufacturer.clone(), handle, last: Vec::new() });
                            }
                        }
                        Err(e) => eprintln!("audio unit {}/{}: {e}", spec.subtype, spec.manufacturer),
                    }
                }
                if let Some(slot) = slot_opt.as_mut() {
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

struct DaemonState {
    settings: EqSettings,
    persisted: EqSettings,
    /// Every EQ type's bands and preamps; `persisted` mirrors the active slot.
    eq: EqModel,
    eq_preset_slots: EqPresetSlots,
    eq_preset: Option<String>,
    fx_preset: Option<String>,
    engine: Option<Engine>,
    au_slots: AuSlots,
    output_name: String,
    settings_uid: Option<String>,
    volumes: BTreeMap<String, f64>,
    device_profiles: BTreeMap<String, String>,
    device_fx_profiles: BTreeMap<String, String>,
    corrections: BTreeMap<String, Correction>,
    library: BTreeMap<String, Correction>,
    active_layout: Layout,
    active_bypass: Layout,
    calls: CallTracker,
    prefs: DaemonPrefs,
    prefs_path: Option<std::path::PathBuf>,
    engine_error: Option<String>,
    status: Status,
    last_ui_activity: Instant,
    current_dirty: bool,
    sync: SyncState,
    hw_volume: bool,
    front_app: Option<String>,
    active_app_sound: Option<String>,
    app_sounds: Vec<AppSound>,
    app_sound_pending: Option<(Option<String>, Instant)>,
    reset_loudness_requested: bool,
}

#[derive(Default)]
struct SectionRevs {
    presets: u64,
    corrections: u64,
    device_profiles: u64,
    app_volumes: u64,
}

enum Section {
    Settings,
    Engine,
    Presets,
    Corrections,
    DeviceProfiles,
    AppVolumes,
}

#[derive(Serialize, Clone)]
struct CompareSnap {
    settings: EqSettings,
    eq_preset: Option<String>,
    fx_preset: Option<String>,
    eq: EqModel,
    eq_preset_slots: EqPresetSlots,
}

struct SyncState {
    rev: u64,
    key_revs: BTreeMap<String, u64>,
    sections: SectionRevs,
    hold: bool,
    compare: Option<Slot>,
    match_loudness: bool,
    slots: [Option<CompareSnap>; 2],
}

impl Default for SyncState {
    fn default() -> Self {
        Self { rev: 0, key_revs: BTreeMap::new(), sections: SectionRevs::default(), hold: false, compare: None, match_loudness: true, slots: [None, None] }
    }
}

fn bump(state: &mut DaemonState, section: Section) -> u64 {
    let sync = &mut state.sync;
    sync.rev += 1;
    let rev = sync.rev;
    match section {
        Section::Settings | Section::Engine => {}
        Section::Presets => sync.sections.presets = rev,
        Section::Corrections => sync.sections.corrections = rev,
        Section::DeviceProfiles => sync.sections.device_profiles = rev,
        Section::AppVolumes => sync.sections.app_volumes = rev,
    }
    state.status.rev = rev;
    state.status.hold = sync.hold;
    state.status.compare = sync.compare;
    rev
}

struct Before {
    persisted: serde_json::Value,
    live: serde_json::Value,
    eq_preset: Option<String>,
    fx_preset: Option<String>,
    modes: serde_json::Value,
    eq: EqModel,
}

fn modes_value(sync: &SyncState) -> serde_json::Value {
    serde_json::json!([sync.hold, sync.compare, sync.match_loudness, sync.slots])
}

fn before(state: &DaemonState) -> Before {
    Before {
        persisted: serde_json::to_value(&state.persisted).unwrap_or_default(),
        live: serde_json::to_value(&state.settings).unwrap_or_default(),
        eq_preset: state.eq_preset.clone(),
        fx_preset: state.fx_preset.clone(),
        modes: modes_value(&state.sync),
        eq: state.eq.clone(),
    }
}

fn changed_keys(a: &serde_json::Value, b: &serde_json::Value) -> Vec<String> {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else { return Vec::new() };
    let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).collect();
    keys.into_iter().cloned().collect()
}

/// Bumps the revision if anything observable changed since `b`, recording which persisted
/// settings keys changed so a stale `base_rev` set can be detected per key.
fn commit(state: &mut DaemonState, b: Before) {
    let changed = changed_keys(&b.persisted, &serde_json::to_value(&state.persisted).unwrap_or_default());
    let live_changed = serde_json::to_value(&state.settings).unwrap_or_default() != b.live;
    if changed.is_empty() && !live_changed && b.eq_preset == state.eq_preset && b.fx_preset == state.fx_preset && b.modes == modes_value(&state.sync) && b.eq == state.eq {
        return;
    }
    let rev = bump(state, Section::Settings);
    for k in changed {
        state.sync.key_revs.insert(k, rev);
    }
}

fn sample_rate(state: &DaemonState) -> f64 {
    state.engine.as_ref().map(|e| e.sample_rate).filter(|r| *r > 0.0).unwrap_or(48_000.0)
}

/// Loudness of the whole chain for `s` at `sr`, rendered once per distinct settings and cached.
fn loudness_estimate(s: &EqSettings, sr: f64) -> f64 {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Vec<(String, f64)>>> = OnceLock::new();
    let sr = sr.min(48_000.0);
    let probe = EqSettings { trim_db: 0.0, solo_band: None, ab_loudness_match: false, ..s.clone() };
    let key = format!("{sr}{}", serde_json::to_string(&probe).unwrap_or_default());
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut c) = cache.lock()
        && let Some(i) = c.iter().position(|(k, _)| *k == key)
    {
        let hit = c.remove(i);
        let v = hit.1;
        c.push(hit);
        return v;
    }
    let mut eng = probe.for_engine(sr);
    presets::prepare_convolvers(&mut eng, sr);
    let v = eqx_dsp::loudness::rendered_gain_db(&eng, sr);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= 32 {
            c.remove(0);
        }
        c.push((key, v));
    }
    v
}

/// Turns `s` down to the quieter of the two with a live-only output trim.
fn level_match(s: &mut EqSettings, other: &EqSettings, sr: f64) {
    if s.bypass || other.bypass {
        return;
    }
    let mine = loudness_estimate(s, sr);
    let offset = (mine.min(loudness_estimate(other, sr)) - mine).max(-24.0);
    if offset < -0.05 {
        s.trim_db = offset;
    }
}

fn compare_trim_db(state: &DaemonState) -> Option<f64> {
    (state.sync.compare.is_some() && state.sync.match_loudness && !state.sync.hold).then_some(state.settings.trim_db)
}

/// Whether the playing bands are graphic-compensated, and their gains at the engine rate if so.
fn graphic_info(state: &DaemonState) -> (bool, Vec<f64>) {
    let gains = state.settings.graphic_gains(sample_rate(state)).unwrap_or_default();
    (!gains.is_empty(), gains)
}

fn device_bypass(state: &DaemonState) -> bool {
    output_is_off(&state.prefs.off_outputs, state.settings_uid.as_deref())
}

pub fn should_suspend_engine(device_bypass: bool, persisted_bypass: bool, hold: bool, calls_bypass: bool, active_calls: bool) -> bool {
    device_bypass || (persisted_bypass && !hold) || (calls_bypass && active_calls)
}

fn engine_suspended(state: &DaemonState) -> bool {
    should_suspend_engine(
        device_bypass(state),
        state.persisted.bypass,
        state.sync.hold,
        state.prefs.calls_bypass,
        !state.calls.active().is_empty(),
    )
}

fn stop_engine(
    state: &mut DaemonState,
    analyzer: &mut Option<Analyzer>,
    analyzer_pre: &mut Option<Analyzer>,
    loudness_meter: &mut Option<LoudnessMeter>,
    watcher: &mut Option<HalWatcher>,
    silent_since: &mut Option<Instant>,
) {
    if state.engine.take().is_some() {
        state.au_slots.clear();
        state.active_layout.clear();
        state.active_bypass.clear();
        state.output_name.clear();
        *analyzer = None;
        *analyzer_pre = None;
        *loudness_meter = None;
        if let Some(w) = watcher.as_mut() {
            w.watch_device(None);
        }
    }
    *silent_since = None;
}

fn live_for(state: &DaemonState, persisted: &EqSettings) -> EqSettings {
    let mut s = persisted.clone();
    if state.sync.hold || device_bypass(state) {
        s.bypass = true;
        if state.sync.hold && state.sync.match_loudness {
            s.ab_loudness_match = true;
        }
        return s;
    }
    if let Some(sel) = state.sync.compare
        && state.sync.match_loudness
        && let Some(other) = &state.sync.slots[sel.other().index()]
    {
        let other = EqSettings { correction: s.correction.clone(), ..other.settings.clone() };
        level_match(&mut s, &other, sample_rate(state));
    }
    s
}

fn play(state: &mut DaemonState) -> Result<(), String> {
    let live = live_for(state, &state.persisted);
    if let Some(e) = state.engine.as_mut() {
        sync_audio_units(e, &live, &mut state.au_slots);
        let mut eng = live.for_engine(e.sample_rate);
        presets::prepare_convolvers(&mut eng, e.sample_rate);
        e.set_settings(eng)?;
    }
    state.settings = live;
    state.status.compare_trim_db = compare_trim_db(state);
    Ok(())
}

fn finish_mode_change(state: &mut DaemonState, b: Before) -> Response {
    let r = play(state);
    commit(state, b);
    match r {
        Ok(()) => Response { ok: true, settings: Some(state.persisted.clone()), ..Default::default() },
        Err(e) => Response::err(e),
    }
}

fn set_hold(state: &mut DaemonState, on: bool) -> Response {
    let b = before(state);
    state.sync.hold = on;
    finish_mode_change(state, b)
}

fn set_preset_names(state: &mut DaemonState, eq_preset: Option<String>, fx_preset: Option<String>) {
    state.eq_preset = eq_preset.filter(|s| !s.is_empty());
    state.fx_preset = fx_preset.filter(|s| !s.is_empty());
    state.status.eq_preset = state.eq_preset.clone();
    state.status.fx_preset = state.fx_preset.clone();
    state.status.active_preset = state.eq_preset.clone().unwrap_or_default();
}

/// A/B compare. The selected slot is always the persisted settings, so edits go to (and are heard
/// on) the selected slot; the other slot is a stored snapshot. Switching stores the persisted
/// settings into the slot being left and loads the other one, keeping the device correction.
/// Selecting a slot from off first stores the current settings into the other slot if it is empty.
/// `slot: null` ends compare, keeps whatever is playing and drops both snapshots.
fn compare(state: &mut DaemonState, slot: Option<Slot>, match_loudness: Option<bool>) -> Response {
    let b = before(state);
    if let Some(m) = match_loudness {
        state.sync.match_loudness = m;
    }
    let snapshot = compare_snap(state);
    let mut load = None;
    match (state.sync.compare, slot) {
        (_, None) => {
            state.sync.compare = None;
            state.sync.slots = [None, None];
        }
        (Some(cur), Some(x)) if cur == x => {}
        (cur, Some(x)) => {
            match cur {
                Some(c) => state.sync.slots[c.index()] = Some(snapshot),
                None => {
                    let o = x.other().index();
                    if state.sync.slots[o].is_none() {
                        state.sync.slots[o] = Some(snapshot);
                    }
                }
            }
            state.sync.compare = Some(x);
            load = state.sync.slots[x.index()].take();
        }
    }
    if let Some(snap) = load {
        state.persisted = presets::sanitize(EqSettings { correction: state.persisted.correction.clone(), ..snap.settings });
        set_eq(state, snap.eq);
        state.eq_preset_slots = snap.eq_preset_slots;
        set_preset_names(state, snap.eq_preset, snap.fx_preset);
        state.current_dirty = true;
    }
    finish_mode_change(state, b)
}

fn compare_snap(state: &DaemonState) -> CompareSnap {
    CompareSnap {
        settings: state.persisted.clone(),
        eq_preset: state.eq_preset.clone(),
        fx_preset: state.fx_preset.clone(),
        eq: state.eq.clone(),
        eq_preset_slots: state.eq_preset_slots.clone(),
    }
}

/// From off: keeps the current sound in A as the reference, switches to B as a copy of it and loads
/// the presets there. While comparing: loads the presets into the playing slot, so the other slot
/// stays the reference.
fn compare_with(state: &mut DaemonState, eq: Option<String>, fx: Option<String>) -> Response {
    if eq.is_none() && fx.is_none() {
        return Response::err("compare with: name an EQ or effect preset");
    }
    if let Some(Err(e)) = eq.as_deref().map(presets::load_eq_preset) {
        return Response::err(e);
    }
    if let Some(Err(e)) = fx.as_deref().map(presets::load_fx_preset) {
        return Response::err(e);
    }
    if state.sync.compare.is_none() {
        let b = before(state);
        state.sync.slots = [Some(compare_snap(state)), None];
        state.sync.compare = Some(Slot::B);
        commit(state, b);
    }
    let loads = eq.map(|name| (name, PresetKind::Eq)).into_iter().chain(fx.map(|name| (name, PresetKind::Fx)));
    let mut r = Response::ok();
    for (name, kind) in loads {
        r = handle(Request::LoadPreset { name, kind }, state);
        if !r.ok {
            break;
        }
    }
    r
}

fn compare_store(state: &mut DaemonState, slot: Slot) -> Response {
    if state.sync.compare == Some(slot) {
        return Response { ok: true, settings: Some(state.persisted.clone()), ..Default::default() };
    }
    let b = before(state);
    state.sync.slots[slot.index()] = Some(compare_snap(state));
    finish_mode_change(state, b)
}

/// Resetting the EQ resets the active type's slot only, and the type stays.
fn reset(state: &mut DaemonState, scope: ResetScope) -> Response {
    let p = state.persisted.clone();
    let mut eq = state.eq.clone();
    if scope != ResetScope::Effects {
        eq.reset_active();
        *state.eq_preset_slots.get_mut(eq.active) = None;
    }
    let bands = eq.bands().clone();
    let pre = eq.preamp();
    let s = match scope {
        ResetScope::Eq => EqSettings { bands, preamp_db: pre.preamp_db, auto_preamp: pre.auto_preamp, solo_band: None, ..p.clone() },
        ResetScope::Effects => EqSettings { effects: Vec::new(), ..p.clone() },
        ResetScope::All => EqSettings { bands, preamp_db: pre.preamp_db, auto_preamp: pre.auto_preamp, correction: p.correction.clone(), ..presets::graphic_10_flat() },
    };
    let eq_preset = if scope == ResetScope::Effects { state.eq_preset.clone() } else { None };
    let fx_preset = if scope == ResetScope::Eq { state.fx_preset.clone() } else { None };
    apply_settings_eq(state, s, eq_preset, fx_preset, true, Some(eq))
}

fn set_eq(state: &mut DaemonState, eq: EqModel) {
    state.status.eq_type = eq.active;
    state.eq = eq;
}

fn sanitize_eq(mut eq: EqModel) -> EqModel {
    for t in EqType::ALL {
        let slot = eq.slots.get_mut(t);
        *slot = presets::sanitize(EqSettings { bands: std::mem::take(slot), ..Default::default() }).bands;
        let p = eq.preamps.get_mut(t);
        p.preamp_db = if p.preamp_db.is_finite() { p.preamp_db.clamp(-30.0, 24.0) } else { 0.0 };
    }
    eq
}

/// The model a saved settings file comes back with: the saved slots, with the saved bands and
/// preamp as the active slot (they win if the files disagree). Settings from before EQ types
/// have only bands, which go to the slot they classify as.
fn restore_eq(settings: &EqSettings) -> EqModel {
    let mut eq = presets::load_eq().map(sanitize_eq).unwrap_or_else(|| EqModel::from_settings(&settings.bands, settings.preamp_db, settings.auto_preamp));
    eq.adopt_settings(&settings.bands, settings.preamp_db, settings.auto_preamp);
    eq
}

/// Applies a change of the EQ model alone: the bands and preamp become its active slot.
fn change_eq(state: &mut DaemonState, f: impl FnOnce(&mut EqModel)) -> Response {
    let mut eq = state.eq.clone();
    f(&mut eq);
    let p = &state.persisted;
    let solo_band = if eq.bands() == &p.bands { p.solo_band } else { None };
    let pre = eq.preamp();
    let s = EqSettings { bands: eq.bands().clone(), preamp_db: pre.preamp_db, auto_preamp: pre.auto_preamp, solo_band, ..p.clone() };
    let eq_preset = state.eq_preset_slots.get(eq.active).map(str::to_string);
    let fx_preset = state.fx_preset.clone();
    apply_settings_eq(state, s, eq_preset, fx_preset, true, Some(eq))
}

fn full_status(state: &DaemonState) -> Status {
    let (graphic_compensated, graphic_gains) = graphic_info(state);
    Status { graphic_compensated, graphic_gains, eq_slots: Some(state.eq.slots.clone()), eq_preamps: Some(state.eq.preamps.clone()), ..state.status.clone() }
}

fn stale_keys(state: &DaemonState, patch: &serde_json::Value, base_rev: u64) -> bool {
    let Some(obj) = patch.as_object() else { return false };
    let newer = |k: &str| state.sync.key_revs.get(k).is_some_and(|r| *r > base_rev);
    obj.keys().any(|k| k != "correction" && newer(k)) || (obj.contains_key("bands") && !obj.contains_key("solo_band") && newer("solo_band"))
}

fn state_event(state: &DaemonState, since: Option<u64>) -> StateEvent {
    let newer = |r: u64| since.is_none_or(|s| r > s);
    let sync = &state.sync;
    let live = serde_json::to_value(&state.settings).ok() != serde_json::to_value(&state.persisted).ok();
    let (graphic_compensated, graphic_gains) = graphic_info(state);
    let presets_dirty = newer(sync.sections.presets);
    let eq_list = presets_dirty.then(|| ordered_presets(PresetKind::Eq, &state.prefs));
    let fx_list = presets_dirty.then(|| ordered_presets(PresetKind::Fx, &state.prefs));
    StateEvent {
        event: "state".into(),
        rev: sync.rev,
        settings: state.persisted.clone(),
        live: live.then(|| state.settings.clone()),
        active_preset: state.eq_preset.clone().unwrap_or_default(),
        eq_preset: state.eq_preset.clone(),
        fx_preset: state.fx_preset.clone(),
        hold: sync.hold,
        compare: sync.compare,
        match_loudness: sync.match_loudness,
        stored_slots: [Slot::A, Slot::B].into_iter().filter(|s| sync.compare == Some(*s) || sync.slots[s.index()].is_some()).collect(),
        compare_trim_db: compare_trim_db(state),
        engine: state.status.engine.clone(),
        calls_bypass: state.prefs.calls_bypass,
        calls: state.status.calls.clone(),
        device_bypass: state.status.device_bypass,
        device_off: state.prefs.off_outputs.iter().cloned().collect(),
        fallback_preset: state.prefs.fallback_preset.clone(),
        fallback_fx_preset: state.prefs.fallback_fx_preset.clone(),
        graphic_compensated,
        graphic_gains,
        proto: PROTO_VERSION,
        eq_type: state.eq.active,
        eq_slots: state.eq.slots.clone(),
        eq_preamps: state.eq.preamps.clone(),
        presets: eq_list.clone(),
        eq_preset_info: eq_list.as_deref().map(eq_preset_info),
        eq_preset_edited: state.eq_preset.as_deref().is_some_and(|name| {
            presets::load_eq_preset(name).is_ok_and(|preset| !preset.matches(&state.eq))
        }),
        fx_preset_edited: state.fx_preset.as_deref().is_some_and(|name| {
            presets::load_fx_preset(name).is_ok_and(|preset| !preset.matches(&state.persisted.effects))
        }),
        eq_presets: eq_list,
        fx_presets: fx_list,
        eq_menubar_presets: presets_dirty.then(|| cleaned_menubar(PresetKind::Eq, &state.prefs.eq_menubar_presets)),
        fx_menubar_presets: presets_dirty.then(|| cleaned_menubar(PresetKind::Fx, &state.prefs.fx_menubar_presets)),
        eq_user_order: presets_dirty.then(|| cleaned_user_order(PresetKind::Eq, &state.prefs.eq_user_order)),
        fx_user_order: presets_dirty.then(|| cleaned_user_order(PresetKind::Fx, &state.prefs.fx_user_order)),
        corrections: newer(sync.sections.corrections).then(|| state.corrections.clone()),
        library: newer(sync.sections.corrections).then(|| state.library.clone()),
        device_profiles: newer(sync.sections.device_profiles).then(|| state.device_profiles.clone()),
        device_fx_profiles: newer(sync.sections.device_profiles).then(|| state.device_fx_profiles.clone()),
        app_volumes: newer(sync.sections.app_volumes).then(|| state.volumes.clone()),
        master_volume_db: state.status.master_volume_db,
        hw_volume: state.hw_volume,
        active_app_sound: state.active_app_sound.clone(),
        app_sounds: Some(state.app_sounds.clone()),
    }
}

struct MeterSub {
    tx: SyncSender<String>,
    spectrum_pre: bool,
}

/// Meter subscribers keep the daemon in its fast UI tick; an events-only (`meters: false`)
/// subscriber gets the initial status frame and state frames only.
fn add_subscriber(status: &Status, tx: SyncSender<String>, events: bool, meters: bool, spectrum_pre: bool, subscribers: &mut Vec<MeterSub>, event_subs: &mut Vec<EventSub>) {
    let Ok(mut line) = serde_json::to_string(status) else { return };
    line.push('\n');
    if tx.try_send(line).is_err() {
        return;
    }
    if events {
        event_subs.push(EventSub { tx: tx.clone(), sent: None });
    }
    if meters {
        subscribers.push(MeterSub { tx, spectrum_pre });
    }
}

struct EventSub {
    tx: SyncSender<String>,
    sent: Option<u64>,
}

/// Sends a state frame to every event subscriber that has not seen the current revision. A full
/// channel is retried on the next loop pass, so bursts coalesce and no revision is lost.
fn push_state_events(state: &DaemonState, subs: &mut Vec<EventSub>) {
    subs.retain_mut(|sub| {
        if sub.sent == Some(state.sync.rev) {
            return true;
        }
        let Ok(mut line) = serde_json::to_string(&state_event(state, sub.sent)) else { return true };
        line.push('\n');
        match sub.tx.try_send(line) {
            Ok(()) => {
                sub.sent = Some(state.sync.rev);
                true
            }
            Err(TrySendError::Full(_)) => true,
            Err(TrySendError::Disconnected(_)) => false,
        }
    });
}

fn resolve_output_name(uid: &str) -> String {
    if uid.is_empty() {
        return String::new();
    }
    list_output_devices().into_iter().find(|d| d.uid == uid).map(|d| d.name).unwrap_or_else(|| uid.to_string())
}

fn apply_settings(state: &mut DaemonState, s: EqSettings, eq_preset: Option<String>, fx_preset: Option<String>) -> Response {
    apply_settings_eq(state, s, eq_preset, fx_preset, true, None)
}

/// Applies settings, persisting them with `eq` as the EQ model (if given, its active slot
/// replaces the bands and preamp). Without a model, changed bands/preamp update the active slot.
fn apply_settings_eq(state: &mut DaemonState, s: EqSettings, eq_preset: Option<String>, fx_preset: Option<String>, persist: bool, eq: Option<EqModel>) -> Response {
    let mut s = presets::sanitize(s);
    let eq = persist.then(|| match eq {
        Some(eq) => sanitize_eq(eq),
        None => {
            let mut eq = state.eq.clone();
            if eq.bands() != &s.bands {
                eq.edit(s.bands.clone());
            }
            eq.edit_preamp(s.preamp_db, s.auto_preamp);
            eq
        }
    });
    if let Some(eq) = eq.as_ref() {
        if eq.bands() != &s.bands {
            s = presets::sanitize(EqSettings { bands: eq.bands().clone(), ..s });
        }
        let pre = eq.preamp();
        s.preamp_db = pre.preamp_db;
        s.auto_preamp = pre.auto_preamp;
    }
    let live = if persist { live_for(state, &s) } else { EqSettings { bypass: s.bypass || device_bypass(state), ..s.clone() } };
    if let Some(e) = state.engine.as_mut() {
        sync_audio_units(e, &live, &mut state.au_slots);
        let mut eng = live.for_engine(e.sample_rate);
        presets::prepare_convolvers(&mut eng, e.sample_rate);
        if let Err(err) = e.set_settings(eng) {
            return Response::err(err);
        }
    }
    let b = before(state);
    let prev_active = state.eq.active;
    let mut next_eq_preset = eq_preset;
    if let Some(eq) = eq {
        if eq.active != prev_active && next_eq_preset == state.eq_preset && eq_preset_unassigned(&state.eq_preset_slots, eq.active) {
            next_eq_preset = None;
        }
        state.persisted = s.clone();
        set_eq(state, eq);
        state.current_dirty = true;
    }
    if persist {
        *state.eq_preset_slots.get_mut(state.eq.active) = next_eq_preset.clone();
    }
    state.settings = live;
    set_preset_names(state, next_eq_preset, fx_preset);
    commit(state, b);
    Response { ok: true, settings: Some(s), ..Default::default() }
}

fn eq_preset_unassigned(slots: &EqPresetSlots, t: EqType) -> bool {
    slots.get(t).is_none()
}

fn flush_current(state: &mut DaemonState) {
    if state.current_dirty {
        state.current_dirty = false;
        presets::save_current(&state.persisted);
        presets::save_eq(&state.eq);
        presets::save_eq_preset_slots(&state.eq_preset_slots);
        presets::save_current_preset(state.eq_preset.as_deref().unwrap_or(""));
        presets::save_current_fx_preset(state.fx_preset.as_deref().unwrap_or(""));
    }
}

#[cfg(test)]
thread_local! {
    static TEST_OUTPUT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn current_output_uid(state: &DaemonState) -> Option<String> {
    #[cfg(test)]
    if let Some(uid) = TEST_OUTPUT.with(|o| o.borrow().clone()) {
        return Some(uid);
    }
    state.engine.as_ref().map(|e| e.output_uid.clone()).or_else(|| default_output_uid().ok())
}

/// The bound EQ and effect presets of the output, else the fallbacks, else the current settings;
/// the output's correction always comes along.
#[allow(clippy::too_many_arguments)]
fn settings_for_output(
    base: &EqSettings,
    eq: &EqModel,
    uid: &str,
    device_profiles: &BTreeMap<String, String>,
    device_fx_profiles: &BTreeMap<String, String>,
    fallback_eq: Option<&str>,
    fallback_fx: Option<&str>,
    corrections: &BTreeMap<String, Correction>,
) -> (EqSettings, Option<String>, Option<String>, EqModel) {
    let mut s = EqSettings { correction: corrections.get(uid).cloned(), ..base.clone() };
    let mut eq = eq.clone();
    let mut eq_preset = None;
    let mut fx_preset = None;
    if let Some(name) = device_profiles.get(uid).map(String::as_str).or(fallback_eq)
        && let Ok(loaded) = presets::load_eq_preset(name)
    {
        eq.load_eq_preset(loaded.eq_type, loaded.bands, loaded.preamp_db, loaded.auto_preamp);
        let pre = eq.preamp();
        s.bands = eq.bands().clone();
        s.preamp_db = pre.preamp_db;
        s.auto_preamp = pre.auto_preamp;
        s.solo_band = None;
        eq_preset = Some(name.to_string());
    }
    if let Some(name) = device_fx_profiles.get(uid).map(String::as_str).or(fallback_fx)
        && let Ok(loaded) = presets::load_fx_preset(name)
    {
        s.effects = loaded.effects;
        fx_preset = Some(name.to_string());
    }
    (s, eq_preset, fx_preset, eq)
}

/// Loads the output's layers once per output change. Rebuilding on the same output (a wake,
/// a failed start, a rate change) keeps the user's edits.
fn switch_output_layers(state: &mut DaemonState, uid: &str) {
    if state.settings_uid.as_deref() == Some(uid) {
        return;
    }
    let was_off = device_bypass(state);
    state.settings_uid = Some(uid.to_string());
    let (s, eq_p, fx_p, eq) = settings_for_output(
        &state.persisted,
        &state.eq,
        uid,
        &state.device_profiles,
        &state.device_fx_profiles,
        state.prefs.fallback_preset.as_deref(),
        state.prefs.fallback_fx_preset.as_deref(),
        &state.corrections,
    );
    let eq_name = eq_p.or_else(|| state.eq_preset.clone());
    let fx_name = fx_p.or_else(|| state.fx_preset.clone());
    let _ = apply_settings_eq(state, s, eq_name, fx_name, true, Some(eq));
    note_device_bypass(state, was_off);
}

fn note_device_bypass(state: &mut DaemonState, was_off: bool) {
    let off = device_bypass(state);
    state.status.device_bypass = off;
    if off != was_off {
        bump(state, Section::Engine);
    }
}

fn device_options(state: &DaemonState) -> Response {
    Response {
        ok: true,
        device_profiles: Some(state.device_profiles.clone()),
        device_fx_profiles: Some(state.device_fx_profiles.clone()),
        device_off: Some(state.prefs.off_outputs.iter().cloned().collect()),
        fallback_preset: state.prefs.fallback_preset.clone(),
        fallback_fx_preset: state.prefs.fallback_fx_preset.clone(),
        ..Default::default()
    }
}

fn store_prefs(state: &mut DaemonState, prefs: DaemonPrefs) -> Result<(), String> {
    if let Some(path) = &state.prefs_path {
        save_prefs(path, &prefs)?;
    }
    state.prefs = prefs;
    Ok(())
}

fn set_device_off(state: &mut DaemonState, uid: String, off: bool) -> Response {
    if uid.is_empty() {
        return Response::err("no output");
    }
    if state.prefs.off_outputs.contains(&uid) == off {
        return device_options(state);
    }
    let was_off = device_bypass(state);
    let mut prefs = state.prefs.clone();
    if off {
        prefs.off_outputs.insert(uid);
    } else {
        prefs.off_outputs.remove(&uid);
    }
    if let Err(e) = store_prefs(state, prefs) {
        return Response::err(e);
    }
    bump(state, Section::DeviceProfiles);
    let b = before(state);
    let r = play(state);
    commit(state, b);
    note_device_bypass(state, was_off);
    match r {
        Ok(()) => device_options(state),
        Err(e) => Response::err(e),
    }
}

fn set_fallback_preset(state: &mut DaemonState, preset: Option<String>, kind: PresetKind) -> Response {
    let preset = preset.filter(|p| !p.is_empty());
    if let Some(p) = &preset {
        let check = match kind {
            PresetKind::Eq => presets::load_eq_preset(p).map(|_| ()),
            PresetKind::Fx => presets::load_fx_preset(p).map(|_| ()),
        };
        if let Err(e) = check {
            return Response::err(e);
        }
    }
    let cur = match kind {
        PresetKind::Eq => &state.prefs.fallback_preset,
        PresetKind::Fx => &state.prefs.fallback_fx_preset,
    };
    if *cur != preset {
        let mut prefs = state.prefs.clone();
        match kind {
            PresetKind::Eq => prefs.fallback_preset = preset,
            PresetKind::Fx => prefs.fallback_fx_preset = preset,
        }
        if let Err(e) = store_prefs(state, prefs) {
            return Response::err(e);
        }
        bump(state, Section::DeviceProfiles);
    }
    device_options(state)
}

/// The library keeps the measurement as imported; listening adjustments belong to the output.
fn library_entry(c: &Correction) -> Correction {
    Correction { enabled: true, adjust: CorrectionAdjust::default(), ..c.clone() }
}

/// A correction sent without adjustments (picked from the library, AutoEq, an import, or a
/// client that does not know the fields) keeps the output's current adjustments.
fn set_correction(state: &mut DaemonState, correction: Option<Correction>) -> Response {
    let Some(uid) = current_output_uid(state) else {
        return Response::err("no output device");
    };
    let correction = correction.map(|mut c| {
        c.adjust = c.adjust.clamped();
        if c.adjust.is_default()
            && let Some(prev) = state.corrections.get(&uid)
        {
            c.adjust = prev.adjust;
        }
        state.library.insert(c.name.clone(), library_entry(&c));
        presets::save_library(&state.library);
        c
    });
    store_correction(state, uid, correction)
}

fn adjust_correction(state: &mut DaemonState, strength: Option<f64>, bass_db: Option<f64>, tilt_db: Option<f64>, keep_bass: Option<bool>) -> Response {
    let Some(uid) = current_output_uid(state) else {
        return Response::err("no output device");
    };
    let Some(mut c) = state.corrections.get(&uid).cloned() else {
        return Response::err("this output has no correction");
    };
    let a = &mut c.adjust;
    a.strength = strength.unwrap_or(a.strength);
    a.bass_db = bass_db.unwrap_or(a.bass_db);
    a.tilt_db = tilt_db.unwrap_or(a.tilt_db);
    a.keep_bass = keep_bass.unwrap_or(a.keep_bass);
    if ![a.strength, a.bass_db, a.tilt_db].iter().all(|v| v.is_finite()) {
        return Response::err("adjustments must be finite numbers");
    }
    *a = a.clamped();
    store_correction(state, uid, Some(c))
}

fn store_correction(state: &mut DaemonState, uid: String, correction: Option<Correction>) -> Response {
    match &correction {
        Some(c) => state.corrections.insert(uid, c.clone()),
        None => state.corrections.remove(&uid),
    };
    presets::save_corrections(&state.corrections);
    bump(state, Section::Corrections);
    let s = EqSettings { correction, ..state.persisted.clone() };
    let eq_p = state.eq_preset.clone();
    let fx_p = state.fx_preset.clone();
    let mut r = apply_settings(state, s, eq_p, fx_p);
    r.corrections = Some(state.corrections.clone());
    r.library = Some(state.library.clone());
    r
}

fn run_loop() -> i32 {
    let sock = socket_path();
    let _ = std::fs::create_dir_all(config_dir());
    if UnixStream::connect(&sock).is_ok() {
        eprintln!("another eqx daemon is already running");
        return 0;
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
    let power_tx = jobs_tx.clone();
    if let Err(e) = watch_power(move |ev| {
        let _ = power_tx.send(Job::Power(ev));
    }) {
        eprintln!("sleep and wake notifications unavailable ({e})");
    }
    if let Err(e) = allow_idle_sleep() {
        eprintln!("cannot let the Mac idle-sleep while eqx runs ({e})");
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = jobs_tx.clone();
            std::thread::spawn(move || serve(stream, tx));
        }
    });

    let migration = presets::migrate_legacy_presets();
    if migration.migrated > 0 {
        println!("migrated {} legacy presets ({} EQ, {} FX)", migration.migrated, migration.eq_created, migration.fx_created);
    }
    let volumes: BTreeMap<String, f64> = presets::load_apps();
    let device_profiles = presets::load_device_profiles();
    let device_fx_profiles = presets::load_device_fx_profiles();
    let corrections = presets::load_corrections();
    let mut library = presets::load_library();
    for c in corrections.values() {
        library.entry(c.name.clone()).or_insert_with(|| library_entry(c));
    }
    let prefs_file = prefs_path();
    let prefs = load_prefs(&prefs_file);
    let mut settings = presets::sanitize(presets::load_current());
    let mut eq = restore_eq(&settings);
    let mut eq_preset = std::fs::read_to_string(config_dir().join("current_preset")).ok().map(|t| t.trim().to_string()).filter(|s| !s.is_empty());
    let mut fx_preset = std::fs::read_to_string(config_dir().join("current_fx_preset")).ok().map(|t| t.trim().to_string()).filter(|s| !s.is_empty());
    let settings_uid = default_output_uid().ok();
    let mut eq_preset_slots = presets::load_eq_preset_slots();
    if let Some(uid) = &settings_uid {
        let (s, eq_p, fx_p, e) = settings_for_output(
            &settings,
            &eq,
            uid,
            &device_profiles,
            &device_fx_profiles,
            prefs.fallback_preset.as_deref(),
            prefs.fallback_fx_preset.as_deref(),
            &corrections,
        );
        eq = sanitize_eq(e);
        settings = presets::sanitize(EqSettings { bands: eq.bands().clone(), ..s });
        if eq_p.is_some() {
            eq_preset = eq_p;
        }
        if fx_p.is_some() {
            fx_preset = fx_p;
        }
    }
    if eq_preset_slots.get(eq.active).is_none() && eq_preset.is_some() {
        *eq_preset_slots.get_mut(eq.active) = eq_preset.clone();
    } else if let Some(slot_name) = eq_preset_slots.get(eq.active) {
        eq_preset = Some(slot_name.to_string());
    }
    let rev_seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut state = DaemonState {
        settings: settings.clone(),
        persisted: settings.clone(),
        eq_preset_slots,
        eq_preset: eq_preset.clone(),
        fx_preset: fx_preset.clone(),
        eq: eq.clone(),
        engine: None,
        au_slots: Vec::new(),
        output_name: String::new(),
        settings_uid,
        volumes,
        device_profiles,
        device_fx_profiles,
        corrections,
        library,
        active_layout: Vec::new(),
        active_bypass: Vec::new(),
        calls: CallTracker::default(),
        status: Status {
            rev: rev_seed,
            active_preset: eq_preset.clone().unwrap_or_default(),
            eq_preset,
            fx_preset,
            calls_bypass: prefs.calls_bypass,
            engine: EngineHealth { state: EngineState::Starting, message: None },
            proto: PROTO_VERSION,
            eq_type: eq.active,
            ..Default::default()
        },
        prefs,
        prefs_path: Some(prefs_file),
        engine_error: None,
        last_ui_activity: Instant::now() - Duration::from_secs(10),
        current_dirty: false,
        sync: SyncState { rev: rev_seed, ..Default::default() },
        hw_volume: default_output_device().map(device_has_volume).unwrap_or(true),
        front_app: None,
        active_app_sound: None,
        app_sounds: load_app_sounds(&app_sounds_path()),
        app_sound_pending: None,
        reset_loudness_requested: false,
    };
    state.settings = live_for(&state, &state.persisted);
    state.status.device_bypass = device_bypass(&state);
    apply_master_volume(&mut state);
    if state.status.device_bypass {
        println!("eqx is off for this output");
    }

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
    let mut gate = WakeGate::default();
    let startup_procs = list_audio_processes();
    seed_calls(&mut state, Instant::now(), &startup_procs);
    let mut build: Option<Build> = if engine_suspended(&state) {
        None
    } else {
        Some(start_engine(None, state.settings.clone(), layouts(&state, &startup_procs)))
    };
    let mut perm = capture_permission();
    let mut last_perm_check = Instant::now();
    let mut silent_since: Option<Instant> = None;
    let mut audio_seen = false;
    let mut last_fallback = Instant::now();
    let mut last_snap = MeterSnapshot::default();
    let mut last_tick = Instant::now();
    let mut last_silent_push = Instant::now();
    let mut analyzer: Option<Analyzer> = None;
    let mut analyzer_pre: Option<Analyzer> = None;
    let mut loudness_meter: Option<LoudnessMeter> = None;
    let mut spec_buf: Vec<f32> = Vec::new();
    let mut spec_pre_buf: Vec<f32> = Vec::new();
    let mut lufs_buf: Vec<f32> = Vec::new();
    let mut subscribers: Vec<MeterSub> = Vec::new();
    let mut event_subs: Vec<EventSub> = Vec::new();
    let mut last_current_save = Instant::now() - Duration::from_secs(1);

    loop {
        if let Some(b) = build.as_mut() {
            match b.poll() {
                BuildStep::Waiting => {}
                BuildStep::Ready(mut new, layout, bypass) => {
                    build = None;
                    start_failed = false;
                    if gate.phase() != Phase::Awake {
                        watchdog = Watchdog::new(Instant::now());
                        silent_since = None;
                    }
                    gate.finished(Instant::now(), true);
                    state.engine_error = None;
                    if engine_suspended(&state) {
                        drop(new);
                        stop_engine(&mut state, &mut analyzer, &mut analyzer_pre, &mut loudness_meter, &mut watcher, &mut silent_since);
                        refresh_health(&mut state, false, effective_permission(perm, audio_seen), false);
                        continue;
                    }
                    let mut eng = state.settings.for_engine(new.sample_rate);
                    presets::prepare_convolvers(&mut eng, new.sample_rate);
                    let _ = new.set_settings(eng);
                    apply_gains(&new, &layout, &state.volumes);
                    state.active_layout = layout;
                    state.active_bypass = bypass;
                    drop(state.engine.replace(*new));
                    state.au_slots.clear();
                    let e = state.engine.as_mut().unwrap();
                    sync_audio_units(e, &state.settings, &mut state.au_slots);
                    e.activate();
                    state.output_name = resolve_output_name(&e.output_uid);
                    state.hw_volume = e.output_device.map(device_has_volume).unwrap_or(true);
                    analyzer = Some(Analyzer::new(e.sample_rate));
                    analyzer_pre = Some(Analyzer::new(e.sample_rate));
                    loudness_meter = Some(LoudnessMeter::new(e.sample_rate));
                    last_snap = e.meters();
                    wd_last_energy = last_snap.tap_sumsq.iter().sum();
                    if let Some(w) = watcher.as_mut() {
                        w.watch_device(e.output_device);
                    }
                    apply_master_volume(&mut state);
                }
                BuildStep::Failed(target, err) => {
                    build = None;
                    start_failed = true;
                    gate.finished(Instant::now(), false);
                    state.engine_error = Some(err);
                    if state.engine.as_ref().is_some_and(|e| target.as_ref().is_some_and(|t| *t != e.output_uid)) {
                        drop(state.engine.take());
                        analyzer = None;
                        analyzer_pre = None;
                        loudness_meter = None;
                        state.output_name.clear();
                        if let Some(w) = watcher.as_mut() {
                            w.watch_device(None);
                        }
                    }
                }
            }
            refresh_health(&mut state, build.is_some(), effective_permission(perm, audio_seen), silent_long(silent_since));
        }

        let ui_active = !subscribers.is_empty() || state.last_ui_activity.elapsed() < Duration::from_secs(2);
        let mut recv_timeout = if ui_active { Duration::from_millis(25) } else { Duration::from_millis(120) };
        if build.is_some() {
            recv_timeout = recv_timeout.min(Duration::from_millis(10));
        }
        if let Some(d) = debounce.deadline().into_iter().chain(gate.deadline()).min() {
            recv_timeout = recv_timeout.min(d.saturating_duration_since(Instant::now()));
        }
        match jobs_rx.recv_timeout(recv_timeout) {
            Ok(Job::Rpc(req, reply)) => {
                let touches_apps = matches!(req, Request::SetAppVolume { .. } | Request::ClearApp { .. });
                let touches_calls = matches!(req, Request::Calls { bypass: Some(_) });
                let was_suspended = engine_suspended(&state);
                let resp = handle(req, &mut state);
                let _ = reply.send(resp);
                let now_suspended = engine_suspended(&state);
                if now_suspended {
                    build = None;
                    stop_engine(&mut state, &mut analyzer, &mut analyzer_pre, &mut loudness_meter, &mut watcher, &mut silent_since);
                    refresh_health(&mut state, false, effective_permission(perm, audio_seen), false);
                } else if was_suspended {
                    deferred.output = true;
                }
                if touches_apps && !now_suspended {
                    if let Some(e) = state.engine.as_ref() {
                        apply_gains(e, &state.active_layout, &state.volumes);
                    }
                    debounce.note(Instant::now(), HalEvent::Processes);
                }
                if touches_calls {
                    deferred.processes = true;
                }
            }
            Ok(Job::Subscribe(tx, events, meters, spectrum_pre)) => add_subscriber(&full_status(&state), tx, events, meters, spectrum_pre, &mut subscribers, &mut event_subs),
            Ok(Job::Power(PowerEvent::WillSleep(ack))) => {
                println!("system is going to sleep; stopping the engine");
                gate.sleep();
                build = None;
                deferred = HalEvents::default();
                stop_engine(&mut state, &mut analyzer, &mut analyzer_pre, &mut loudness_meter, &mut watcher, &mut silent_since);
                drop(ack);
                refresh_health(&mut state, false, effective_permission(perm, audio_seen), false);
            }
            Ok(Job::Power(PowerEvent::Woke)) => {
                println!("system woke; starting the engine in {} ms", eqx_engine::WAKE_SETTLE.as_millis());
                gate.wake(Instant::now());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                flush_current(&mut state);
                return 0;
            }
        }
        push_state_events(&state, &mut event_subs);

        if state.current_dirty && last_current_save.elapsed() >= Duration::from_millis(500) {
            last_current_save = Instant::now();
            flush_current(&mut state);
        }

        let ui_active = !subscribers.is_empty() || state.last_ui_activity.elapsed() < Duration::from_secs(2);
        let pre_active = subscribers.iter().any(|s| s.spectrum_pre);
        let tick_interval = if ui_active { Duration::from_millis(33) } else { Duration::from_millis(200) };
        if last_tick.elapsed() >= tick_interval {
            last_tick = Instant::now();
            if let Some(e) = state.engine.as_ref() {
                e.set_spectrum_enabled(ui_active);
                e.set_spectrum_pre_enabled(pre_active);
                e.set_lufs_enabled(ui_active);
            }
            if state.reset_loudness_requested {
                state.reset_loudness_requested = false;
                if let Some(lm) = loudness_meter.as_mut() {
                    lm.reset();
                }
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
                state.status.active_preset = state.eq_preset.clone().unwrap_or_default();
                state.status.eq_preset = state.eq_preset.clone();
                state.status.fx_preset = state.fx_preset.clone();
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
                    if pre_active {
                        if let Some(ap) = analyzer_pre.as_mut() {
                            e.drain_spectrum_pre_samples(&mut spec_pre_buf);
                            if !spec_pre_buf.is_empty() || state.status.spectrum_pre.iter().any(|v| *v > -98.0) {
                                ap.push(&spec_pre_buf);
                                state.status.spectrum_pre = ap.compute(3.0).iter().map(|v| (v * 10.0).round() / 10.0).collect();
                            }
                        }
                    } else {
                        e.drain_spectrum_pre_samples(&mut spec_pre_buf);
                        spec_pre_buf.clear();
                        state.status.spectrum_pre.clear();
                    }
                    if let Some(lm) = loudness_meter.as_mut() {
                        e.drain_lufs_samples(&mut lufs_buf);
                        if !lufs_buf.is_empty() {
                            lm.push_interleaved(&lufs_buf);
                        }
                        state.status.loudness = Some(lm.reading());
                    }
                } else {
                    e.drain_spectrum_samples(&mut spec_buf);
                    e.drain_spectrum_pre_samples(&mut spec_pre_buf);
                    e.drain_lufs_samples(&mut lufs_buf);
                    spec_buf.clear();
                    spec_pre_buf.clear();
                    lufs_buf.clear();
                    state.status.spectrum.clear();
                    state.status.spectrum_pre.clear();
                    state.status.loudness = None;
                }
            } else {
                state.status.output_uid.clear();
                state.status.output_name.clear();
                state.status.active_preset = state.eq_preset.clone().unwrap_or_default();
                state.status.eq_preset = state.eq_preset.clone();
                state.status.fx_preset = state.fx_preset.clone();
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
                state.status.spectrum_pre.clear();
                state.status.loudness = None;
            }
            state.status.active_app_sound = state.active_app_sound.clone();

            if !subscribers.is_empty() && (active_audio || last_silent_push.elapsed() >= Duration::from_millis(450)) {
                last_silent_push = Instant::now();
                let frame_no_pre = if pre_active {
                    let mut s = state.status.clone();
                    s.spectrum_pre.clear();
                    serde_json::to_string(&s).ok()
                } else {
                    serde_json::to_string(&state.status).ok()
                }.map(|mut f| { f.push('\n'); f });
                let frame_with_pre = if pre_active {
                    serde_json::to_string(&state.status).ok().map(|mut f| { f.push('\n'); f })
                } else {
                    None
                };
                subscribers.retain(|sub| {
                    let frame = if sub.spectrum_pre { frame_with_pre.as_ref() } else { frame_no_pre.as_ref() };
                    let Some(frame) = frame else { return true };
                    match sub.tx.try_send(frame.clone()) {
                        Ok(()) | Err(TrySendError::Full(_)) => true,
                        Err(TrySendError::Disconnected(_)) => false,
                    }
                });
            }
        }

        if wd_last_check.elapsed() >= Duration::from_millis(500) {
            let now = Instant::now();
            wd_last_check = now;
            let delta = match (&state.engine, &build) {
                (Some(e), None) => {
                    let energy: f64 = e.meters().tap_sumsq.iter().sum();
                    let d = energy - wd_last_energy;
                    wd_last_energy = energy;
                    Some(d)
                }
                _ => None,
            };
            let need_procs = delta.is_some_and(|d| d <= 0.0)
                || ((state.prefs.calls_bypass || !state.calls.active().is_empty()) && (!device_bypass(&state) || state.engine.is_some()))
                || !state.app_sounds.is_empty();
            let procs = if need_procs { list_audio_processes() } else { Vec::new() };
            if update_calls(&mut state, now, &procs) {
                deferred.processes = true;
            }
            if !state.app_sounds.is_empty() {
                evaluate_app_sounds(&mut state, now, &procs);
            }
            let prev_perm = perm;
            let poll_perm = if perm == Permission::Granted { Duration::from_secs(10) } else { Duration::from_secs(2) };
            if last_perm_check.elapsed() >= poll_perm {
                last_perm_check = now;
                perm = capture_permission();
            }
            if perm != prev_perm {
                audio_seen = false;
            }
            audio_seen |= delta.is_some_and(|d| d > 0.0);
            let eff_perm = effective_permission(perm, audio_seen);
            if let (Some(delta), Some(e)) = (delta, &state.engine) {
                let outputting = delta <= 0.0 && others_outputting(&procs, &state.active_bypass);
                if outputting {
                    silent_since.get_or_insert(now);
                } else {
                    silent_since = None;
                }
                let rebuild = if perm == Permission::Granted && prev_perm != Permission::Granted {
                    println!("audio recording permission granted; rebuilding");
                    true
                } else if eff_perm != Permission::Denied && !gate.holds_rebuilds() && watchdog.tick(now, outputting, delta) {
                    println!("tap delivered silence while an app is outputting; rebuilding");
                    true
                } else {
                    false
                };
                if rebuild && !gate.holds_rebuilds() {
                    let uid = e.output_uid.clone();
                    let procs = if procs.is_empty() { list_audio_processes() } else { procs };
                    build = Some(start_engine(Some(uid), state.settings.clone(), layouts(&state, &procs)));
                }
            } else if state.engine.is_none() {
                silent_since = None;
            }
            refresh_health(&mut state, build.is_some(), eff_perm, silent_long(silent_since));
        }

        let now = Instant::now();
        while let Ok(ev) = hal_rx.try_recv() {
            debounce.note(now, ev);
        }
        let mut due = debounce.take_due(now).unwrap_or_default();
        let suspended = engine_suspended(&state);
        let fallback_every = if watcher.is_none() || (state.engine.is_none() && !suspended) || start_failed { Duration::from_secs(1) } else { Duration::from_secs(5) };
        if last_fallback.elapsed() >= fallback_every {
            last_fallback = now;
            due = HalEvents::ALL;
        }
        due.merge(std::mem::take(&mut deferred));
        if gate.take_due(now) {
            build = build.or_else(|| wake_build(&mut state));
            if build.is_none() {
                gate.nothing_to_start();
            }
        } else if due.any() && !gate.holds_rebuilds() {
            if build.is_some() {
                deferred = due;
            } else {
                build = react(&mut state, due);
                if engine_suspended(&state) {
                    stop_engine(&mut state, &mut analyzer, &mut analyzer_pre, &mut loudness_meter, &mut watcher, &mut silent_since);
                    refresh_health(&mut state, false, effective_permission(perm, audio_seen), false);
                }
            }
        }
    }
}

/// The TCC preflight is private and its codes are undocumented, so real audio from the tap
/// since the permission last changed outranks it.
fn effective_permission(perm: Permission, audio_seen: bool) -> Permission {
    if audio_seen { Permission::Granted } else { perm }
}

const SILENCE_FOR_PERMISSION: Duration = Duration::from_secs(2);

fn silent_long(since: Option<Instant>) -> bool {
    since.is_some_and(|t| t.elapsed() >= SILENCE_FOR_PERMISSION)
}

fn others_outputting(procs: &[AudioProcess], bypass: &Layout) -> bool {
    let own = std::process::id() as i32;
    procs.iter().any(|p| p.pid != own && p.running_output && !bypass.iter().any(|(_, ids)| ids.contains(&p.object_id)))
}

fn refresh_health(state: &mut DaemonState, building: bool, perm: Permission, silent: bool) {
    let h = engine_health(state.engine.is_some(), building, state.engine_error.as_deref(), perm, silent);
    if h != state.status.engine {
        state.status.engine = h;
        bump(state, Section::Engine);
    }
}

/// Feeds the current process states to the call tracker. Returns true when the set of apps in a
/// call changed, so the caller re-plans the taps.
fn update_calls(state: &mut DaemonState, now: Instant, procs: &[AudioProcess]) -> bool {
    let changed = if state.prefs.calls_bypass {
        let own = std::process::id() as i32;
        let present: BTreeSet<String> = procs.iter().map(|p| p.key()).collect();
        state.calls.update(now, &in_call_keys(procs, own), &present)
    } else {
        state.calls.clear()
    };
    if changed {
        let active = state.calls.active();
        state.status.calls = call_apps(&active, procs);
        let names: Vec<&str> = state.status.calls.iter().map(|c| c.name.as_str()).collect();
        println!("apps in a call: {}", if names.is_empty() { "none".into() } else { names.join(", ") });
        bump(state, Section::Engine);
    }
    changed
}

/// Immediately marks any currently in-call apps as active without waiting for `CALL_START`.
fn seed_calls(state: &mut DaemonState, now: Instant, procs: &[AudioProcess]) -> bool {
    if !state.prefs.calls_bypass {
        return false;
    }
    let own = std::process::id() as i32;
    let changed = state.calls.seed(now, &in_call_keys(procs, own));
    if changed {
        let active = state.calls.active();
        state.status.calls = call_apps(&active, procs);
        let names: Vec<&str> = state.status.calls.iter().map(|c| c.name.as_str()).collect();
        println!("apps in a call: {}", if names.is_empty() { "none".into() } else { names.join(", ") });
        bump(state, Section::Engine);
    }
    changed
}

fn react(state: &mut DaemonState, due: HalEvents) -> Option<Build> {
    let mut procs = None;
    let mut stale = false;
    if due.processes {
        let p = list_audio_processes();
        if prune_stale_pid_keys(&mut state.volumes, &p) {
            presets::save_apps(&state.volumes);
            bump(state, Section::AppVolumes);
        }
        let (want_layout, want_bypass) = layouts(state, &p);
        let live_ids: Vec<u32> = p.iter().map(|x| x.object_id).collect();
        stale = state.engine.is_some() && (layout_stale(&state.active_layout, &want_layout) || bypass_stale(&state.active_bypass, &want_bypass, &live_ids));
        procs = Some(p);
    }
    let default_uid = default_output_uid().ok();
    if let Some(u) = default_uid.as_deref()
        && !is_virtual_loopback(u)
        && state.settings_uid.as_deref() != Some(u)
    {
        switch_output_layers(state, u);
    }
    if engine_suspended(state) {
        return None;
    }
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
            println!("app taps or calls changed; rebuilding");
            state.engine.as_ref()?.output_uid.clone()
        }
    };
    let procs = procs.unwrap_or_else(list_audio_processes);
    Some(start_engine(Some(uid), state.settings.clone(), layouts(state, &procs)))
}

/// After a wake the engine is normally gone (stopped on sleep), so this is a plain start on the
/// default output. If sleep was missed and the old engine is still there, it is rebuilt make-before-break.
fn wake_build(state: &mut DaemonState) -> Option<Build> {
    let procs = list_audio_processes();
    update_calls(state, Instant::now(), &procs);
    if let Some(b) = react(state, HalEvents::ALL) {
        return Some(b);
    }
    if engine_suspended(state) {
        return None;
    }
    let uid = state.engine.as_ref()?.output_uid.clone();
    println!("rebuilding on {uid} after wake");
    Some(start_engine(Some(uid), state.settings.clone(), layouts(state, &procs)))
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

/// The model a `set` carrying `eq_type`, `eq_slots` and/or `eq_preamps` restores (an undo step
/// or A/B snapshot): `eq_slots`/`eq_preamps` merge over the current ones, `eq_type` picks the
/// active one as is.
fn restore_snapshot(
    current: &EqModel,
    eq_type: Option<serde_json::Value>,
    eq_slots: Option<serde_json::Value>,
    eq_preamps: Option<serde_json::Value>,
) -> Result<EqModel, String> {
    let mut eq = current.clone();
    if let Some(v) = eq_slots {
        if !v.is_object() {
            return Err("eq_slots must be a JSON object".into());
        }
        let mut slots = serde_json::to_value(&eq.slots).map_err(|e| e.to_string())?;
        merge_patch(&mut slots, v);
        eq.slots = serde_json::from_value(slots).map_err(|e| format!("bad eq_slots: {e}"))?;
    }
    if let Some(v) = eq_preamps {
        if !v.is_object() {
            return Err("eq_preamps must be a JSON object".into());
        }
        let mut preamps = serde_json::to_value(&eq.preamps).map_err(|e| e.to_string())?;
        merge_patch(&mut preamps, v);
        eq.preamps = serde_json::from_value(preamps).map_err(|e| format!("bad eq_preamps: {e}"))?;
    }
    if let Some(v) = eq_type {
        eq.active = serde_json::from_value(v).map_err(|e| format!("bad eq_type: {e}"))?;
    }
    Ok(eq)
}

fn handle(req: Request, state: &mut DaemonState) -> Response {
    let mut r = handle_request(req, state);
    r.rev = Some(state.sync.rev);
    r
}

fn parse_opt_preset_name(v: serde_json::Value) -> Result<Option<String>, String> {
    match v {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(s) => Ok((!s.is_empty()).then_some(s)),
        _ => Err("preset name must be a string or null".into()),
    }
}

fn handle_request(req: Request, state: &mut DaemonState) -> Response {
    match req {
        Request::Get => Response { ok: true, settings: Some(state.persisted.clone()), ..Default::default() },
        Request::Set { settings: patch, transient, base_rev } => {
            if let Some(base) = base_rev
                && stale_keys(state, &patch, base)
            {
                return Response { code: Some("stale".into()), ..Response::err(format!("stale: the settings changed since rev {base} (now rev {})", state.sync.rev)) };
            }
            let mut patch = patch;
            let (eq_type, eq_slots, eq_preamps, req_eq_preset, req_fx_preset) = match patch.as_object_mut() {
                Some(o) => (o.remove("eq_type"), o.remove("eq_slots"), o.remove("eq_preamps"), o.remove("eq_preset"), o.remove("fx_preset")),
                None => (None, None, None, None, None),
            };
            let has_bands = patch.get("bands").is_some();
            let has_preamp = patch.get("preamp_db").is_some() || patch.get("auto_preamp").is_some();
            let base = if transient { &state.settings } else { &state.persisted };
            let mut s = match patch_settings(base, patch) {
                Ok(s) => s,
                Err(e) => return Response::err(e),
            };
            let eq = if transient || (eq_type.is_none() && eq_slots.is_none() && eq_preamps.is_none()) {
                None
            } else {
                match restore_snapshot(&state.eq, eq_type, eq_slots, eq_preamps) {
                    Ok(mut eq) => {
                        if has_bands {
                            *eq.slots.get_mut(eq.active) = s.bands.clone();
                        } else if eq.bands() != &s.bands {
                            s.solo_band = None;
                        }
                        if has_preamp {
                            eq.edit_preamp(s.preamp_db, s.auto_preamp);
                        } else {
                            let pre = eq.preamp();
                            s.preamp_db = pre.preamp_db;
                            s.auto_preamp = pre.auto_preamp;
                        }
                        s.bands = eq.bands().clone();
                        Some(eq)
                    }
                    Err(e) => return Response::err(e),
                }
            };
            let target_active = eq.as_ref().map_or(state.eq.active, |e| e.active);
            let next_eq_preset = match req_eq_preset {
                Some(v) => match parse_opt_preset_name(v) {
                    Ok(p) => p,
                    Err(e) => return Response::err(e),
                },
                None if transient => state.eq_preset.clone(),
                None if target_active != state.eq.active => state.eq_preset_slots.get(target_active).map(str::to_string),
                None => state.eq_preset.clone(),
            };
            let next_fx_preset = match req_fx_preset {
                Some(v) => match parse_opt_preset_name(v) {
                    Ok(p) => p,
                    Err(e) => return Response::err(e),
                },
                None => state.fx_preset.clone(),
            };
            apply_settings_eq(state, s, next_eq_preset, next_fx_preset, !transient, eq)
        }
        Request::SetEqType { eq_type } => change_eq(state, |eq| eq.switch(eq_type)),
        Request::CopyToParametric => {
            state.eq_preset_slots.parametric = None;
            change_eq(state, EqModel::copy_to_parametric)
        }
        Request::ListIrs => Response { ok: true, irs: Some(presets::list_irs()), ..Default::default() },
        Request::ListAudioUnits => {
            let items = list_effect_units().into_iter().map(|u| AuItem { name: u.name, subtype: u.subtype, manufacturer: u.manufacturer }).collect();
            Response { ok: true, audio_units: Some(items), ..Default::default() }
        }
        Request::AddAudioUnit { subtype, manufacturer } => {
            let n = state.persisted.effects.iter().filter(|e| matches!(e, EffectSpec::AudioUnit(_))).count();
            if n >= MAX_AUS {
                return Response::err(format!("at most {MAX_AUS} AudioUnits"));
            }
            if state.persisted.effects.len() >= MAX_EFFECTS {
                return Response::err(format!("effect chain is full ({MAX_EFFECTS} max)"));
            }
            let Some(info) = list_effect_units().into_iter().find(|u| u.subtype == subtype && u.manufacturer == manufacturer) else {
                return Response::err(format!("no effect AudioUnit {subtype}/{manufacturer}"));
            };
            let sr = state.engine.as_ref().map(|e| e.sample_rate).unwrap_or(48_000.0);
            let params: Vec<AuParamValue> = match create_au(&subtype, &manufacturer, sr) {
                Ok((h, _)) => h.parameters(),
                Err(e) => return Response::err(e),
            };
            let mut s = state.persisted.clone();
            s.effects.push(EffectSpec::AudioUnit(AuSpec { enabled: true, name: info.name, subtype, manufacturer, params }));
            let eq_preset = state.eq_preset.clone();
            apply_settings_eq(state, s, eq_preset, None, true, None)
        }
        Request::SetMasterVolume { db, delta_db } => {
            let uid = state.engine.as_ref().map(|e| e.output_uid.clone()).or_else(|| state.settings_uid.clone());
            let Some(uid) = uid else {
                return Response::err("no active output");
            };
            let cur = master_volume_for(&state.prefs, Some(&uid));
            let next = if let Some(d) = db {
                d.clamp(-60.0, 6.0)
            } else if let Some(dd) = delta_db {
                (cur + dd).clamp(-60.0, 6.0)
            } else {
                cur
            };
            if (next - 0.0).abs() < 0.05 {
                state.prefs.master_volumes.remove(&uid);
            } else {
                state.prefs.master_volumes.insert(uid, (next * 10.0).round() / 10.0);
            }
            if let Some(p) = &state.prefs_path {
                let _ = save_prefs(p, &state.prefs);
            }
            apply_master_volume(state);
            bump(state, Section::Engine);
            Response { ok: true, rev: Some(state.sync.rev), ..Default::default() }
        }
        Request::ResetLoudness => {
            state.reset_loudness_requested = true;
            Response::ok()
        }
        Request::FrontApp { bundle_id } => {
            state.front_app = if bundle_id.trim().is_empty() { None } else { Some(bundle_id) };
            Response::ok()
        }
        Request::ListAppSounds => Response { ok: true, app_sounds: Some(state.app_sounds.clone()), ..Default::default() },
        Request::AddAppSound { sound } => {
            if sound.bundle_id.trim().is_empty() {
                return Response::err("bundle_id cannot be empty");
            }
            if let Some(p) = &sound.preset
                && presets::load_eq_preset(p).is_err()
            {
                return Response::err(format!("unknown EQ preset '{p}'"));
            }
            if let Some(p) = &sound.fx_preset
                && presets::load_fx_preset(p).is_err()
            {
                return Response::err(format!("unknown FX preset '{p}'"));
            }
            if sound.preset.is_none() && sound.fx_preset.is_none() {
                return Response::err("per-app sound needs an EQ or effect preset");
            }
            if let Some(existing) = state.app_sounds.iter_mut().find(|r| r.bundle_id.eq_ignore_ascii_case(&sound.bundle_id)) {
                *existing = sound;
            } else {
                state.app_sounds.push(sound);
            }
            if let Err(e) = save_app_sounds(&app_sounds_path(), &state.app_sounds) {
                return Response::err(e);
            }
            bump(state, Section::DeviceProfiles);
            Response { ok: true, app_sounds: Some(state.app_sounds.clone()), rev: Some(state.sync.rev), ..Default::default() }
        }
        Request::RemoveAppSound { bundle_id } => {
            let before = state.app_sounds.len();
            state.app_sounds.retain(|r| !r.bundle_id.eq_ignore_ascii_case(&bundle_id));
            if state.app_sounds.len() == before {
                return Response::err(format!("no per-app sound for '{bundle_id}'"));
            }
            if let Err(e) = save_app_sounds(&app_sounds_path(), &state.app_sounds) {
                return Response::err(e);
            }
            if state.active_app_sound.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&bundle_id)) {
                state.active_app_sound = None;
            }
            bump(state, Section::DeviceProfiles);
            Response { ok: true, app_sounds: Some(state.app_sounds.clone()), rev: Some(state.sync.rev), ..Default::default() }
        }
        Request::Hold { on } => set_hold(state, on),
        Request::Compare { slot, match_loudness } => compare(state, slot, match_loudness),
        Request::CompareStore { slot } => compare_store(state, slot),
        Request::CompareWith { eq, fx } => compare_with(state, eq, fx),
        Request::Reset { scope } => reset(state, scope),
        Request::Status => {
            state.last_ui_activity = Instant::now();
            Response { ok: true, status: Some(full_status(state)), ..Default::default() }
        }
        Request::Subscribe { .. } => Response::ok(),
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
            if state.volumes.insert(key.clone(), gain) != Some(gain) {
                bump(state, Section::AppVolumes);
            }
            presets::save_apps(&state.volumes);
            if let (Some(e), Some(i)) = (state.engine.as_ref(), state.active_layout.iter().position(|(k, _)| *k == key)) {
                e.set_app_gain(i, gain as f32);
            }
            Response::ok()
        }
        Request::ClearApp { key } => {
            if state.volumes.remove(&key).is_some() {
                bump(state, Section::AppVolumes);
            }
            presets::save_apps(&state.volumes);
            Response::ok()
        }
        Request::ListPresets => presets_response(state, Vec::new()),
        Request::LoadPreset { name, kind } => match kind {
            PresetKind::Eq => match presets::load_eq_preset(&name) {
                Ok(p) => {
                    let mut eq = state.eq.clone();
                    eq.load_eq_preset(p.eq_type, p.bands, p.preamp_db, p.auto_preamp);
                    let pre = eq.preamp();
                    let s = EqSettings {
                        bands: eq.bands().clone(),
                        preamp_db: pre.preamp_db,
                        auto_preamp: pre.auto_preamp,
                        solo_band: None,
                        ..state.persisted.clone()
                    };
                    apply_settings_eq(state, s, Some(name), state.fx_preset.clone(), true, Some(eq))
                }
                Err(e) => Response::err(e),
            },
            PresetKind::Fx => match presets::load_fx_preset(&name) {
                Ok(p) => {
                    let s = EqSettings { effects: p.effects, ..state.persisted.clone() };
                    apply_settings_eq(state, s, state.eq_preset.clone(), Some(name), true, None)
                }
                Err(e) => Response::err(e),
            },
        },
        Request::SavePreset { name, kind } => {
            let mut order = cleaned_user_order(kind, state.prefs.user_order(kind));
            let r = match kind {
                PresetKind::Eq => presets::save_eq_preset(
                    &name,
                    &presets::EqPreset {
                        eq_type: state.eq.active,
                        bands: state.persisted.bands.clone(),
                        preamp_db: state.persisted.preamp_db,
                        auto_preamp: state.persisted.auto_preamp,
                    },
                ),
                PresetKind::Fx => presets::save_fx_preset(&name, &presets::FxPreset { effects: state.persisted.effects.clone() }),
            };
            match r {
                Ok(()) => {
                    if !is_builtin_preset(kind, &name) && !order.contains(&name) {
                        order.push(name.clone());
                    }
                    let mut prefs = state.prefs.clone();
                    *prefs.user_order_mut(kind) = order;
                    if let Err(e) = store_prefs(state, prefs) {
                        return Response::err(e);
                    }
                    let b = before(state);
                    match kind {
                        PresetKind::Eq => {
                            *state.eq_preset_slots.get_mut(state.eq.active) = Some(name.clone());
                            set_preset_names(state, Some(name), state.fx_preset.clone());
                            presets::save_eq_preset_slots(&state.eq_preset_slots);
                            presets::save_current_preset(state.eq_preset.as_deref().unwrap_or(""));
                        }
                        PresetKind::Fx => {
                            set_preset_names(state, state.eq_preset.clone(), Some(name));
                            presets::save_current_fx_preset(state.fx_preset.as_deref().unwrap_or(""));
                        }
                    }
                    commit(state, b);
                    bump(state, Section::Presets);
                    presets_response(state, Vec::new())
                }
                Err(e) => Response::err(e),
            }
        }
        Request::DeletePreset { name, kind } => match presets::delete(kind, &name) {
            Ok(()) => {
                let mut prefs = state.prefs.clone();
                prefs.user_order_mut(kind).retain(|n| n != &name);
                prefs.menubar_mut(kind).retain(|n| n != &name);
                if let Err(e) = store_prefs(state, prefs) {
                    return Response::err(e);
                }
                let b = before(state);
                match kind {
                    PresetKind::Eq => {
                        state.eq_preset_slots.clear_named(&name);
                        let eq_p = state.eq_preset_slots.get(state.eq.active).map(str::to_string);
                        set_preset_names(state, eq_p, state.fx_preset.clone());
                        presets::save_eq_preset_slots(&state.eq_preset_slots);
                        presets::save_current_preset(state.eq_preset.as_deref().unwrap_or(""));
                    }
                    PresetKind::Fx => {
                        if state.fx_preset.as_deref() == Some(name.as_str()) {
                            set_preset_names(state, state.eq_preset.clone(), None);
                            presets::save_current_fx_preset("");
                        }
                    }
                }
                commit(state, b);
                bump(state, Section::Presets);
                presets_response(state, Vec::new())
            }
            Err(e) => Response::err(e),
        },
        Request::SetPresetOrder { kind, menubar, user_order } => {
            let mut prefs = state.prefs.clone();
            if let Some(mb) = menubar {
                *prefs.menubar_mut(kind) = cleaned_menubar(kind, &mb);
            }
            if let Some(uo) = user_order {
                *prefs.user_order_mut(kind) = cleaned_user_order(kind, &uo);
            }
            if prefs != state.prefs {
                if let Err(e) = store_prefs(state, prefs) {
                    return Response::err(e);
                }
                bump(state, Section::Presets);
            }
            presets_response(state, Vec::new())
        }
        Request::ListDeviceProfiles => device_options(state),
        Request::SetDeviceOff { uid, off } => set_device_off(state, uid, off),
        Request::SetFallbackPreset { preset, kind } => set_fallback_preset(state, preset, kind),
        Request::SetDeviceProfile { uid, preset, kind } => {
            let (prev_eq, prev_fx) = (state.device_profiles.clone(), state.device_fx_profiles.clone());
            let target = match kind {
                PresetKind::Eq => &mut state.device_profiles,
                PresetKind::Fx => &mut state.device_fx_profiles,
            };
            match preset {
                Some(p) if !p.is_empty() => {
                    let check = match kind {
                        PresetKind::Eq => presets::load_eq_preset(&p).map(|_| ()),
                        PresetKind::Fx => presets::load_fx_preset(&p).map(|_| ()),
                    };
                    if let Err(e) = check {
                        return Response::err(e);
                    }
                    target.insert(uid, p);
                }
                _ => {
                    target.remove(&uid);
                }
            }
            match kind {
                PresetKind::Eq => presets::save_device_profiles(&state.device_profiles),
                PresetKind::Fx => presets::save_device_fx_profiles(&state.device_fx_profiles),
            }
            if prev_eq != state.device_profiles || prev_fx != state.device_fx_profiles {
                bump(state, Section::DeviceProfiles);
            }
            device_options(state)
        }
        Request::SetCorrection { correction } => set_correction(state, correction),
        Request::ImportCorrection { name, text } => match crate::apo::parse(&text) {
            Ok(cfg) => {
                let (c, warnings) = cfg.into_correction(name);
                Response { warnings, ..set_correction(state, Some(c)) }
            }
            Err(e) => Response::err(e),
        },
        Request::ListCorrections => Response { ok: true, corrections: Some(state.corrections.clone()), library: Some(state.library.clone()), ..Default::default() },
        Request::CorrectionAdjust { strength, bass_db, tilt_db, keep_bass } => adjust_correction(state, strength, bass_db, tilt_db, keep_bass),
        Request::ImportPreset { name, text, overwrite, kind } => {
            let mut order = cleaned_user_order(kind, state.prefs.user_order(kind));
            let res: Result<Vec<String>, String> = match kind {
                PresetKind::Eq => presets::import_apo(&name, &text, overwrite).map(|(_, w)| w),
                PresetKind::Fx => presets::import_fx_json(&name, &text, overwrite).map(|_| Vec::new()),
            };
            let already = match kind {
                PresetKind::Eq => presets::exists_eq(&name),
                PresetKind::Fx => presets::exists_fx(&name),
            };
            match res {
                Ok(warnings) => {
                    if !is_builtin_preset(kind, &name) && !order.contains(&name) {
                        order.push(name);
                    }
                    let mut prefs = state.prefs.clone();
                    *prefs.user_order_mut(kind) = order;
                    if let Err(e) = store_prefs(state, prefs) {
                        return Response::err(e);
                    }
                    bump(state, Section::Presets);
                    presets_response(state, warnings)
                }
                Err(e) if !overwrite && already => Response { code: Some("exists".into()), ..Response::err(e) },
                Err(e) => Response::err(e),
            }
        }
        Request::ForgetCorrection { name } => {
            if state.library.remove(&name).is_some() {
                bump(state, Section::Corrections);
            }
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
        Request::Calls { bypass } => {
            if let Some(on) = bypass
                && on != state.prefs.calls_bypass
            {
                if let Err(e) = store_prefs(state, DaemonPrefs { calls_bypass: on, ..state.prefs.clone() }) {
                    return Response::err(e);
                }
                state.status.calls_bypass = on;
                if on {
                    seed_calls(state, Instant::now(), &list_audio_processes());
                } else if state.calls.clear() {
                    state.status.calls.clear();
                }
                bump(state, Section::Engine);
            }
            Response { ok: true, calls_bypass: Some(state.prefs.calls_bypass), calls: Some(state.status.calls.clone()), ..Default::default() }
        }
        Request::AutoEqDownloadIr { name, apply: true, .. } => {
            let mut s = state.persisted.clone();
            if let Some(EffectSpec::Convolver(c)) = s.effects.iter_mut().find(|e| matches!(e, EffectSpec::Convolver(_))) {
                c.ir_path = name.clone();
                c.enabled = true;
            } else {
                if s.effects.len() >= MAX_EFFECTS {
                    return Response::err(format!("effect chain is full ({MAX_EFFECTS} max)"));
                }
                s.effects.push(EffectSpec::Convolver(ConvolverParams { ir_path: name.clone(), ..Default::default() }));
            }
            let eq_preset = state.eq_preset.clone();
            let mut resp = apply_settings_eq(state, s, eq_preset, None, true, None);
            resp.ir_name = Some(name);
            resp.irs = Some(presets::list_irs());
            resp
        }
        Request::ExportPreset { name, kind, format } => match kind {
            PresetKind::Fx => {
                let fx = match name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(n) => match presets::load_fx_preset(n) {
                        Ok(p) => p,
                        Err(e) => return Response::err(e),
                    },
                    None => presets::FxPreset { effects: state.persisted.effects.clone() },
                };
                match presets::export_fx_json(&fx) {
                    Ok(text) => Response { ok: true, exported_text: Some(text), ..Default::default() },
                    Err(e) => Response::err(e),
                }
            }
            PresetKind::Eq => {
                let s = match name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(n) => match presets::load_eq_preset(n) {
                        Ok(p) => p.to_settings(),
                        Err(e) => return Response::err(e),
                    },
                    None => state.persisted.clone(),
                };
                let text = if format.eq_ignore_ascii_case("apo") {
                    apo::export_settings(&s)
                } else {
                    autoeq::export_parametric(&s)
                };
                Response { ok: true, exported_text: Some(text), ..Default::default() }
            }
        },
        Request::ExportCorrection { output } => {
            let target_uid = match output.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(q) => {
                    let ql = q.to_lowercase();
                    if state.corrections.contains_key(q) {
                        Some(q.to_string())
                    } else {
                        list_output_devices()
                            .into_iter()
                            .find(|d| d.uid == q || d.name.to_lowercase().contains(&ql))
                            .map(|d| d.uid)
                    }
                }
                None => current_output_uid(state),
            };
            let corr = target_uid
                .as_deref()
                .and_then(|u| state.corrections.get(u))
                .or(state.persisted.correction.as_ref());
            let Some(c) = corr else {
                return Response::err("this output has no correction");
            };
            Response { ok: true, exported_text: Some(apo::export_correction(c)), ..Default::default() }
        }
        Request::ExportIrWav { path, include_correction, sample_rate, frames } => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                return Response::err("output path cannot be empty");
            }
            let sr = sample_rate.unwrap_or_else(|| state.engine.as_ref().map(|e| e.sample_rate.round() as u32).unwrap_or(48_000));
            let samples = eqx_dsp::convolver::render_eq_ir(&state.persisted, include_correction, sr as f64, frames.unwrap_or(4096));
            let bytes = eqx_dsp::convolver::encode_wav_f32(&samples, sr);
            match std::fs::write(trimmed, bytes) {
                Ok(()) => Response::ok(),
                Err(e) => Response::err(format!("write {trimmed}: {e}")),
            }
        }
        Request::ImportIr { path, name, overwrite } => match presets::import_ir(std::path::Path::new(&path), name.as_deref(), overwrite) {
            Ok(stored) => Response { ok: true, ir_name: Some(stored), irs: Some(presets::list_irs()), ..Default::default() },
            Err(e) => Response::err(e),
        },
        Request::DeleteIr { name } => match presets::delete_ir(&name) {
            Ok(()) => Response { ok: true, irs: Some(presets::list_irs()), ..Default::default() },
            Err(e) => Response::err(e),
        },
        Request::ExportBackup { include_irs } => match backup::export_backup(include_irs) {
            Ok(json) => Response { ok: true, exported_text: Some(json), ..Default::default() },
            Err(e) => Response::err(e),
        },
        Request::ImportBackup { data, overwrite } => match backup::import_backup(&data, overwrite) {
            Ok(sum) => {
                state.corrections = presets::load_corrections();
                state.library = presets::load_library();
                state.device_profiles = presets::load_device_profiles();
                state.device_fx_profiles = presets::load_device_fx_profiles();
                state.volumes = presets::load_apps();
                if let Some(p) = &state.prefs_path {
                    state.prefs = load_prefs(p);
                }
                bump(state, Section::Presets);
                bump(state, Section::Corrections);
                bump(state, Section::DeviceProfiles);
                bump(state, Section::AppVolumes);
                let mut resp = presets_response(state, Vec::new());
                resp.backup_summary = Some(sum.to_string());
                resp.irs = Some(presets::list_irs());
                resp.corrections = Some(state.corrections.clone());
                resp.library = Some(state.library.clone());
                resp
            }
            Err(e) => Response::err(e),
        },
        Request::AutoEqSearch { .. }
        | Request::AutoEqApply { .. }
        | Request::AutoEqDownloadIr { apply: false, .. }
        | Request::OnlineSearch { .. }
        | Request::OnlineApply { .. } => Response::err("Online requests are fetched on the connection thread"),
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
        AudioProcess { object_id: pid as u32 + 100, pid, bundle_id: bundle.into(), running_output: true, running_input: false }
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
        let l = desired_layout(&v, &procs, &BTreeSet::new());
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, "com.a");
        assert_eq!(l[0].1.len(), 2);
        let mut many: BTreeMap<String, f64> = BTreeMap::new();
        let mut ps = Vec::new();
        for i in 0..20 {
            many.insert(format!("com.app{i}"), 1.0);
            ps.push(proc(1000 + i, &format!("com.app{i}")));
        }
        assert_eq!(desired_layout(&many, &ps, &BTreeSet::new()).len(), MAX_APPS);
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
    fn loading_a_preset_never_touches_the_correction_or_compensation() {
        let _sb = Sandbox::new("preset-corr");
        let mut state = state_with(EqSettings { correction: Some(corr("HD 650")), balance: 0.2, graphic_compensation: true, ..Default::default() });
        let bass = presets::load_eq_preset("Bass boost").unwrap();
        assert!(handle(Request::LoadPreset { name: "Bass boost".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert_eq!(state.persisted.correction.as_ref().unwrap().name, "HD 650");
        assert_eq!(state.persisted.balance, 0.2);
        assert!(state.persisted.graphic_compensation, "graphic compensation is a setting, never overwritten by presets");
        assert_eq!(state.persisted.bands, bass.bands);
        assert!(handle(Request::LoadPreset { name: "Warm analog".into(), kind: PresetKind::Fx }, &mut state).ok);
        assert_eq!(state.persisted.correction.as_ref().unwrap().name, "HD 650");
        assert_eq!(state.persisted.balance, 0.2);
        assert_eq!(state.persisted.bands, bass.bands);
        assert_eq!(state.persisted.effects.len(), 2);
    }

    #[test]
    fn output_switch_picks_that_devices_correction_and_keeps_sound() {
        let _sb = Sandbox::new("out-corr");
        let base = EqSettings { bands: presets::load_eq_preset("Vocal").unwrap().bands, correction: Some(corr("old")), ..Default::default() };
        let mut corrections = BTreeMap::new();
        corrections.insert("hp".to_string(), corr("HD 650"));
        let none = BTreeMap::new();
        let (s, eq_p, fx_p, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "hp", &none, &none, None, None, &corrections);
        assert_eq!(s.correction.unwrap().name, "HD 650");
        assert_eq!(s.bands, base.bands);
        assert!(eq_p.is_none() && fx_p.is_none());
        let (s, _, _, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "speakers", &none, &none, None, None, &corrections);
        assert!(s.correction.is_none());
        let profiles = BTreeMap::from([("hp".to_string(), "Bass boost".to_string())]);
        let fx_profiles = BTreeMap::from([("hp".to_string(), "Warm analog".to_string())]);
        let (s, eq_p, fx_p, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "hp", &profiles, &fx_profiles, None, None, &corrections);
        assert_eq!(eq_p.as_deref(), Some("Bass boost"));
        assert_eq!(fx_p.as_deref(), Some("Warm analog"));
        assert_eq!(s.effects.len(), 2);
        assert_eq!(s.correction.unwrap().name, "HD 650");
    }

    #[test]
    fn fallback_preset_covers_only_outputs_without_a_binding() {
        let _sb = Sandbox::new("fallback");
        let base = EqSettings { bands: presets::load_eq_preset("Vocal").unwrap().bands, balance: 0.2, ..Default::default() };
        let corrections = BTreeMap::from([("hp".to_string(), corr("HD 650"))]);
        let profiles = BTreeMap::from([("hp".to_string(), "Bass boost".to_string())]);
        let fx_profiles = BTreeMap::from([("hp".to_string(), "Warm analog".to_string())]);
        let (s, eq_p, fx_p, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "hp", &profiles, &fx_profiles, Some("Flat"), Some("Late night"), &corrections);
        assert_eq!(eq_p.as_deref(), Some("Bass boost"), "a binding wins over the fallback");
        assert_eq!(fx_p.as_deref(), Some("Warm analog"));
        assert_eq!(s.correction.unwrap().name, "HD 650");
        let (s, eq_p, fx_p, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "tv", &profiles, &fx_profiles, Some("Flat"), Some("Late night"), &corrections);
        assert_eq!(eq_p.as_deref(), Some("Flat"));
        assert_eq!(fx_p.as_deref(), Some("Late night"));
        assert_eq!(s.bands, presets::load_eq_preset("Flat").unwrap().bands);
        assert_eq!(s.effects.len(), 2);
        assert_eq!(s.balance, 0.2, "balance stays with the listener");
        assert!(s.correction.is_none());
        let (s, eq_p, fx_p, _) = settings_for_output(&base, &EqModel::from_bands(&base.bands), "tv", &profiles, &fx_profiles, Some("no such preset"), Some("no such fx"), &corrections);
        assert!(eq_p.is_none() && fx_p.is_none(), "a missing fallback keeps the current sound");
        assert_eq!(s.bands, base.bands);
    }

    fn wire_set(line: &str) -> (serde_json::Value, bool) {
        match serde_json::from_str(line).unwrap() {
            Request::Set { settings, transient, .. } => (settings, transient),
            r => panic!("{r:?}"),
        }
    }

    fn current() -> EqSettings {
        EqSettings { bands: presets::load_eq_preset("Vocal").unwrap().bands, correction: Some(corr("HD 650")), preamp_db: -2.0, balance: 0.3, limiter_ceiling_db: -1.0, solo_band: Some(1), ..Default::default() }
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
        let mut sent = EqSettings { bands: presets::load_eq_preset("Bass boost").unwrap().bands, preamp_db: 1.5, bypass: true, correction: Some(corr("other")), ..Default::default() };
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
        let eq = EqModel::from_settings(&settings.bands, settings.preamp_db, settings.auto_preamp);
        DaemonState {
            status: Status { calls_bypass: true, proto: PROTO_VERSION, eq_type: eq.active, ..Default::default() },
            eq,
            settings: settings.clone(),
            persisted: settings,
            eq_preset_slots: EqPresetSlots::default(),
            eq_preset: None,
            fx_preset: None,
            engine: None,
            au_slots: Vec::new(),
            output_name: String::new(),
            settings_uid: Some("hp-uid".into()),
            volumes: BTreeMap::new(),
            device_profiles: BTreeMap::new(),
            device_fx_profiles: BTreeMap::new(),
            corrections: BTreeMap::new(),
            library: BTreeMap::new(),
            active_layout: Vec::new(),
            active_bypass: Vec::new(),
            calls: CallTracker::default(),
            prefs: DaemonPrefs::default(),
            prefs_path: None,
            engine_error: None,
            last_ui_activity: Instant::now(),
            current_dirty: false,
            sync: SyncState::default(),
            hw_volume: true,
            front_app: None,
            active_app_sound: None,
            app_sounds: Vec::new(),
            app_sound_pending: None,
            reset_loudness_requested: false,
        }
    }

    fn set(state: &mut DaemonState, line: &str) {
        let r = handle(serde_json::from_str(line).unwrap(), state);
        assert!(r.ok, "{:?}", r.error);
    }

    #[test]
    fn stage_switches_persist_without_replacing_presets_or_each_other() {
        let _sb = Sandbox::new("stage-switches");
        let mut state = state_with(current());
        assert!(!state.persisted.eq_bypass && !state.persisted.effects_bypass);
        set(&mut state, r#"{"cmd":"load_preset","kind":"eq","name":"Bass boost"}"#);
        set(&mut state, r#"{"cmd":"load_preset","kind":"fx","name":"Warm analog"}"#);
        let before = state.persisted.clone();
        set(&mut state, r#"{"cmd":"set","settings":{"eq_bypass":true}}"#);
        assert!(state.settings.eq_bypass && !state.settings.effects_bypass);
        set(&mut state, r#"{"cmd":"set","settings":{"effects_bypass":true}}"#);
        assert!(state.settings.eq_bypass && state.settings.effects_bypass && !state.settings.bypass);
        let got = handle(Request::Get, &mut state).settings.unwrap();
        assert_eq!(got.bands, before.bands);
        assert_eq!(got.effects, before.effects);
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.fx_preset.as_deref(), Some("Warm analog"));
        flush_current(&mut state);
        let saved = presets::load_current();
        assert!(saved.eq_bypass && saved.effects_bypass);
        set(&mut state, r#"{"cmd":"load_preset","kind":"fx","name":"Room space"}"#);
        assert!(state.persisted.eq_bypass && state.persisted.effects_bypass);
    }

    #[test]
    fn transient_sets_play_but_never_reach_the_persisted_copy() {
        let _sb = Sandbox::new("transient");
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

        let r = handle(Request::LoadPreset { name: "Bass boost".into(), kind: PresetKind::Eq }, &mut state);
        assert!(r.ok);
        assert!(!state.persisted.bypass, "other edits build on the persisted settings, not the transient ones");
        assert!(!state.settings.bypass);

        set(&mut state, r#"{"cmd":"set","settings":{"bypass":true},"transient":true}"#);
        set(&mut state, r#"{"cmd":"set","settings":{"balance":0.1}}"#);
        assert!(!state.persisted.bypass, "a partial non-transient set patches the persisted settings");
        assert_eq!(state.persisted.balance, 0.1);
        assert!(state.current_dirty);
    }

    fn call(state: &mut DaemonState, req: serde_json::Value) -> Response {
        handle(serde_json::from_value(req).unwrap(), state)
    }

    fn json(s: &EqSettings) -> serde_json::Value {
        serde_json::to_value(s).unwrap()
    }

    fn boosted() -> EqSettings {
        let mut s = presets::graphic_10_flat();
        for b in &mut s.bands {
            b.gain_db = 6.0;
        }
        s
    }

    #[test]
    fn graphic_compensation_shows_in_status_and_state_and_keeps_the_sliders() {
        let mut s = presets::graphic_10_flat();
        s.bands[5].gain_db = 6.0;
        s.bands[6].gain_db = 6.0;
        let mut state = state_with(s.clone());
        let st = handle(Request::Status, &mut state).status.unwrap();
        assert!(st.graphic_compensated);
        assert_eq!(st.graphic_gains, s.graphic_gains(48_000.0).unwrap());
        assert!(st.graphic_gains[5] < 6.0);
        let ev = state_event(&state, None);
        assert!(ev.graphic_compensated && ev.graphic_gains == st.graphic_gains);
        assert_eq!(ev.settings.bands[5].gain_db, 6.0, "stored settings keep the slider values");
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["settings"]["graphic_compensation"], true);
        assert_eq!(v["graphic_gains"].as_array().unwrap().len(), 10);

        call(&mut state, serde_json::json!({"cmd":"set","settings":{"graphic_compensation":false}}));
        let st = handle(Request::Status, &mut state).status.unwrap();
        assert!(!st.graphic_compensated && st.graphic_gains.is_empty());
        assert!(serde_json::to_value(&st).unwrap().get("graphic_gains").is_none());
        assert_eq!(state.persisted.bands[5].gain_db, 6.0);
    }

    #[test]
    fn loudness_estimate_uses_compensated_gains_and_counts_effects() {
        let on = boosted();
        let off = EqSettings { graphic_compensation: false, ..on.clone() };
        assert!(loudness_estimate(&on, 48_000.0) < loudness_estimate(&off, 48_000.0) - 1.0);
        let flat = presets::graphic_10_flat();
        let bass = EqSettings { effects: vec![eqx_dsp::EffectSpec::default_for("Loudness").unwrap()], ..flat.clone() };
        assert!(loudness_estimate(&bass, 48_000.0) > loudness_estimate(&flat, 48_000.0) + 0.5);
    }

    #[test]
    fn rev_bumps_on_real_changes_only_and_rides_on_every_response() {
        let mut state = state_with(current());
        let r0 = handle(Request::Get, &mut state).rev.unwrap();
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-4}}));
        let r1 = r.rev.unwrap();
        assert!(r1 > r0);
        assert_eq!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-4}})).rev, Some(r1), "an identical set is not a change");
        let full = serde_json::to_value(Request::set(&state.persisted)).unwrap();
        assert_eq!(call(&mut state, full).rev, Some(r1));
        assert_eq!(handle(Request::Status, &mut state).status.unwrap().rev, r1);
        let r2 = call(&mut state, serde_json::json!({"cmd":"set","settings":{"bypass":true},"transient":true})).rev.unwrap();
        assert!(r2 > r1, "a transient change is audible, so it is a change too");
        let r3 = call(&mut state, serde_json::json!({"cmd":"hold","on":true})).rev.unwrap();
        assert!(r3 > r2);
        assert_eq!(call(&mut state, serde_json::json!({"cmd":"hold","on":true})).rev, Some(r3));
    }

    #[test]
    fn stale_base_rev_is_rejected_only_for_keys_changed_since() {
        let mut state = state_with(current());
        let base = handle(Request::Get, &mut state).rev.unwrap();
        call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-4}}));
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":2},"base_rev":base}));
        assert!(!r.ok);
        assert_eq!(r.code.as_deref(), Some("stale"));
        assert_eq!(r.rev, Some(state.sync.rev));
        assert_eq!(state.persisted.preamp_db, -4.0, "a rejected set changes nothing");
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"balance":-0.2},"base_rev":base}));
        assert!(r.ok, "an edit to a key nobody else touched still applies");
        let full = serde_json::json!({"cmd":"set","settings":json(&current()),"base_rev":base});
        assert_eq!(call(&mut state, full).code.as_deref(), Some("stale"), "a full-object set overlaps every changed key");
        let now = state.sync.rev;
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":2},"base_rev":now})).ok);
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":3}})).ok, "sets without base_rev are never rejected");
    }

    #[test]
    fn a_correction_change_never_makes_a_full_object_set_stale() {
        let mut state = state_with(current());
        let base = state.sync.rev;
        let s = EqSettings { correction: Some(corr("HD 800")), ..state.persisted.clone() };
        assert!(apply_settings(&mut state, s, None, None).ok);
        assert!(state.sync.rev > base);
        let full = serde_json::json!({"cmd":"set","settings":json(&current()),"base_rev":base});
        assert!(call(&mut state, full).ok, "set never changes the correction, so it cannot conflict with one");
    }

    #[test]
    fn solo_cleared_by_a_bands_set_counts_as_touching_solo() {
        let mut state = state_with(current());
        let base = state.sync.rev;
        call(&mut state, serde_json::json!({"cmd":"set","settings":{"solo_band":2}}));
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"bands":json(&current())["bands"]},"base_rev":base}));
        assert_eq!(r.code.as_deref(), Some("stale"));
    }

    #[test]
    fn hold_plays_bypass_but_is_never_persisted() {
        let mut state = state_with(current());
        let r = call(&mut state, serde_json::json!({"cmd":"hold","on":true}));
        assert!(r.ok);
        assert!(state.settings.bypass);
        assert!(!state.persisted.bypass);
        assert!(!state.current_dirty);
        assert!(handle(Request::Status, &mut state).status.unwrap().hold);
        call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-5}}));
        assert!(state.settings.bypass, "edits during hold keep holding");
        assert!(!state.persisted.bypass);
        assert!(!handle(Request::Get, &mut state).settings.unwrap().bypass);
        call(&mut state, serde_json::json!({"cmd":"hold","on":false}));
        assert_eq!(json(&state.settings), json(&state.persisted));
        assert_eq!(state.settings.preamp_db, -5.0);
    }

    #[test]
    fn level_matched_compare_lowers_only_the_louder_slot_and_never_persists_the_offset() {
        let flat = presets::graphic_10_flat();
        let mut state = state_with(flat.clone());
        assert!(call(&mut state, serde_json::json!({"cmd":"compare_store","slot":"b"})).ok);
        call(&mut state, serde_json::json!({"cmd":"set","settings":json(&boosted())}));
        let r = call(&mut state, serde_json::json!({"cmd":"compare","slot":"a","match_loudness":true}));
        assert!(r.ok);
        assert_eq!(handle(Request::Status, &mut state).status.unwrap().compare, Some(Slot::A));
        assert_eq!(json(&state.persisted), json(&presets::sanitize(boosted())), "the selected slot is the persisted settings, without the offset");
        let offset = loudness_estimate(&flat, 48_000.0) - loudness_estimate(&boosted(), 48_000.0);
        assert!(offset < -3.0, "{offset}");
        assert!((state.settings.trim_db - offset).abs() < 1e-9, "{} vs {offset}", state.settings.trim_db);
        assert_eq!(state.settings.preamp_db, state.persisted.preamp_db, "the trim leaves the preamp alone");
        assert_eq!(handle(Request::Status, &mut state).status.unwrap().compare_trim_db, Some(offset));
        assert_eq!(state_event(&state, None).compare_trim_db, Some(offset));
        assert!(serde_json::to_value(&state.persisted).unwrap().get("trim_db").is_none());

        call(&mut state, serde_json::json!({"cmd":"compare","slot":"b"}));
        assert_eq!(json(&state.persisted), json(&flat), "switching loads slot B");
        assert_eq!(json(&state.settings), json(&flat), "the quieter slot plays unchanged");
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"a"}));
        assert_eq!(state.persisted.bands, presets::sanitize(boosted()).bands, "slot A was kept when switching away");

        call(&mut state, serde_json::json!({"cmd":"compare","slot":"a","match_loudness":false}));
        assert_eq!(json(&state.settings), json(&state.persisted));

        call(&mut state, serde_json::json!({"cmd":"compare","slot":null}));
        assert_eq!(state.sync.compare, None);
        assert!(state.sync.slots.iter().all(Option::is_none));
        assert_eq!(state.persisted.bands, presets::sanitize(boosted()).bands, "ending compare keeps what was playing");
        assert_eq!(json(&state.settings), json(&state.persisted));
    }

    #[test]
    fn compare_with_loads_the_preset_into_the_other_slot_and_plays_it() {
        let flat = presets::graphic_10_flat();
        let mut state = state_with(flat.clone());
        assert!(!call(&mut state, serde_json::json!({"cmd":"compare_with"})).ok);
        assert!(!call(&mut state, serde_json::json!({"cmd":"compare_with","eq":"No such preset"})).ok);
        assert_eq!(state.sync.compare, None, "a bad name changes nothing");

        assert!(call(&mut state, serde_json::json!({"cmd":"compare_with","eq":"Bass boost"})).ok);
        assert_eq!(state.sync.compare, Some(Slot::B));
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.sync.slots[0].as_ref().unwrap().settings.bands, flat.bands, "the old sound waits in A");

        assert!(call(&mut state, serde_json::json!({"cmd":"compare_with","eq":"Vocal"})).ok);
        assert_eq!(state.sync.compare, Some(Slot::B), "while comparing, the playing slot takes the preset");
        assert_eq!(state.eq_preset.as_deref(), Some("Vocal"));
        assert_eq!(state.sync.slots[0].as_ref().unwrap().settings.bands, flat.bands, "A stays the original");
    }

    #[test]
    fn compare_switch_keeps_the_device_correction() {
        let mut state = state_with(EqSettings { correction: Some(corr("HD 650")), ..presets::graphic_10_flat() });
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"a"}));
        state.persisted.correction = Some(corr("HD 800"));
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"b"}));
        assert_eq!(state.persisted.correction.unwrap().name, "HD 800");
    }

    #[test]
    fn reset_scopes() {
        let start = EqSettings { effects: vec![eqx_dsp::EffectSpec::default_for("Compressor").unwrap()], ..current() };
        let flat_bands = presets::graphic_10_flat().bands;

        let mut state = state_with(start.clone());
        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"eq"})).ok);
        assert_eq!(state.persisted.bands, flat_bands);
        assert_eq!(state.persisted.preamp_db, 0.0);
        assert!(state.persisted.auto_preamp);
        assert_eq!(state.persisted.solo_band, None);
        assert_eq!(state.persisted.effects.len(), 1);
        assert_eq!(state.persisted.balance, 0.3);
        assert_eq!(state.persisted.correction, start.correction);

        let mut state = state_with(start.clone());
        call(&mut state, serde_json::json!({"cmd":"reset","scope":"effects"}));
        assert!(state.persisted.effects.is_empty());
        assert_eq!(state.persisted.bands, start.bands);
        assert_eq!(state.persisted.preamp_db, -2.0);

        let mut state = state_with(EqSettings { bypass: true, ..start.clone() });
        call(&mut state, serde_json::json!({"cmd":"reset"}));
        assert_eq!(state.persisted.bands, flat_bands);
        assert!(state.persisted.effects.is_empty());
        assert!(!state.persisted.bypass);
        assert_eq!(state.persisted.balance, 0.0);
        assert_eq!(state.persisted.correction, start.correction);
        assert!(state.current_dirty);
    }

    fn recv_event(rx: &mpsc::Receiver<String>) -> StateEvent {
        serde_json::from_str(&rx.try_recv().expect("a state frame")).unwrap()
    }

    #[test]
    fn subscribers_get_a_full_frame_then_one_per_revision_with_only_changed_sections() {
        let mut state = state_with(current());
        state.volumes.insert("com.spotify.client".into(), 0.5);
        let (tx, rx) = mpsc::sync_channel::<String>(2);
        let mut subs = vec![EventSub { tx, sent: None }];

        push_state_events(&state, &mut subs);
        let ev = recv_event(&rx);
        assert_eq!(ev.event, "state");
        assert!(ev.corrections.is_some() && ev.app_volumes.is_some() && ev.device_profiles.is_some(), "the first frame carries everything");
        assert!(ev.live.is_none());
        push_state_events(&state, &mut subs);
        assert!(rx.try_recv().is_err(), "nothing new, nothing sent");

        call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-7}}));
        call(&mut state, serde_json::json!({"cmd":"hold","on":true}));
        push_state_events(&state, &mut subs);
        let ev = recv_event(&rx);
        assert_eq!(ev.rev, state.sync.rev, "a burst coalesces into one frame at the latest rev");
        assert_eq!(ev.settings.preamp_db, -7.0);
        assert!(ev.hold);
        assert!(ev.live.unwrap().bypass);
        assert!(!ev.settings.bypass);
        assert!(ev.corrections.is_none() && ev.app_volumes.is_none());

        state.volumes.insert("com.apple.Music".into(), 0.7);
        bump(&mut state, Section::AppVolumes);
        let (full_tx, full_rx) = mpsc::sync_channel::<String>(1);
        full_tx.try_send("status\n".into()).unwrap();
        subs.push(EventSub { tx: full_tx, sent: Some(ev.rev) });
        push_state_events(&state, &mut subs);
        assert_eq!(recv_event(&rx).app_volumes.unwrap().len(), 2);
        assert_eq!(full_rx.try_recv().unwrap(), "status\n");
        push_state_events(&state, &mut subs);
        assert!(recv_event(&full_rx).app_volumes.is_some(), "a frame dropped on a full channel is retried");

        drop(rx);
        call(&mut state, serde_json::json!({"cmd":"hold","on":false}));
        push_state_events(&state, &mut subs);
        assert_eq!(subs.len(), 1, "disconnected subscribers are dropped");
    }

    #[test]
    fn events_only_subscribers_do_not_count_as_meter_subscribers() {
        let status = Status::default();
        let (mut subs, mut events) = (Vec::new(), Vec::new());
        let (tx, rx) = mpsc::sync_channel::<String>(2);
        add_subscriber(&status, tx, true, false, false, &mut subs, &mut events);
        assert!(subs.is_empty());
        assert_eq!(events.len(), 1);
        assert!(rx.try_recv().unwrap().contains("output_uid"), "the initial status frame is still sent");
        let (tx, _rx) = mpsc::sync_channel::<String>(2);
        add_subscriber(&status, tx, false, true, false, &mut subs, &mut events);
        assert_eq!((subs.len(), events.len()), (1, 1));
    }

    #[test]
    fn engine_health_prefers_a_denial_then_engine_then_error() {
        use EngineState::*;
        let st = |h: EngineHealth| h.state;
        assert_eq!(st(engine_health(true, false, None, Permission::Granted, false)), Running);
        assert_eq!(st(engine_health(true, true, Some("old"), Permission::Granted, false)), Running, "a rebuild with a live engine stays running");
        assert_eq!(st(engine_health(false, true, None, Permission::NotDetermined, false)), Starting);
        assert_eq!(st(engine_health(false, true, Some("boom"), Permission::Granted, false)), Error, "retries after a failure never flap to starting");
        assert_eq!(engine_health(false, false, Some("boom"), Permission::Granted, false).message.as_deref(), Some("boom"));
        assert_eq!(st(engine_health(false, false, None, Permission::Granted, false)), Idle);
        let denied = engine_health(true, false, None, Permission::Denied, false);
        assert_eq!(denied.state, NoPermission);
        assert_eq!(denied.message.as_deref(), Some(NO_PERMISSION_HINT));
        assert_eq!(st(engine_health(false, false, Some("x"), Permission::Denied, false)), NoPermission);
        assert_eq!(st(engine_health(true, false, None, Permission::Granted, true)), Running, "silence with permission granted is the watchdog's business");
        assert_eq!(st(engine_health(true, false, None, Permission::Unavailable, true)), NoPermission);
        assert_eq!(st(engine_health(true, false, None, Permission::NotDetermined, true)), NoPermission);
        assert_eq!(st(engine_health(false, false, None, Permission::Unavailable, true)), Idle);
        assert_eq!(st(engine_health(true, false, None, effective_permission(Permission::Denied, true), false)), Running, "audio from the tap outranks the preflight");
        assert_eq!(effective_permission(Permission::Denied, false), Permission::Denied);
        assert_eq!(effective_permission(Permission::NotDetermined, true), Permission::Granted);
    }

    #[test]
    fn health_changes_bump_rev_once_and_reach_status_and_state_frames() {
        let mut state = state_with(current());
        let r0 = state.sync.rev;
        refresh_health(&mut state, true, Permission::Granted, false);
        assert_eq!(state.status.engine.state, EngineState::Starting);
        let r1 = state.sync.rev;
        assert!(r1 > r0);
        refresh_health(&mut state, true, Permission::Granted, false);
        assert_eq!(state.sync.rev, r1, "no change, no bump");
        refresh_health(&mut state, false, Permission::Denied, false);
        assert!(state.sync.rev > r1);
        let st = handle(Request::Status, &mut state).status.unwrap();
        assert_eq!(st.engine.state, EngineState::NoPermission);
        assert_eq!(st.rev, state.sync.rev);
        let ev = state_event(&state, None);
        assert_eq!(ev.engine.state, EngineState::NoPermission);
        assert!(ev.calls_bypass);
    }

    fn proc_io(pid: i32, bundle: &str, input: bool, output: bool) -> AudioProcess {
        AudioProcess { running_input: input, running_output: output, ..proc(pid, bundle) }
    }

    #[test]
    fn calls_are_tracked_bypassed_and_released_with_the_layouts() {
        let mut state = state_with(current());
        state.volumes.insert("us.zoom.xos".into(), 0.5);
        state.volumes.insert("com.spotify.client".into(), 0.8);
        let t0 = Instant::now();
        let in_call = vec![proc_io(10, "us.zoom.xos", true, true), proc_io(11, "us.zoom.xos", false, false), proc_io(20, "com.spotify.client", false, true)];
        let idle = vec![proc_io(10, "us.zoom.xos", false, false), proc_io(11, "us.zoom.xos", false, false), proc_io(20, "com.spotify.client", false, true)];

        assert!(!update_calls(&mut state, t0, &in_call));
        let rev = state.sync.rev;
        assert!(update_calls(&mut state, t0 + Duration::from_millis(1000), &in_call));
        assert!(state.sync.rev > rev);
        assert_eq!(state.status.calls.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), vec!["us.zoom.xos"]);
        let (layout, bypass) = layouts(&state, &in_call);
        assert_eq!(layout.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec!["com.spotify.client"], "a call app leaves its volume tap too");
        assert_eq!(bypass, vec![("us.zoom.xos".to_string(), vec![110, 111])]);
        assert!(others_outputting(&in_call, &bypass), "spotify still counts");
        assert!(!others_outputting(&in_call[..2], &bypass), "the bypassed call app never trips the watchdog");

        assert!(!update_calls(&mut state, t0 + Duration::from_millis(2000), &idle));
        assert!(update_calls(&mut state, t0 + Duration::from_millis(5000), &idle));
        assert!(state.status.calls.is_empty());
        let (layout, bypass) = layouts(&state, &idle);
        assert_eq!(layout.len(), 2);
        assert!(bypass.is_empty());
    }

    #[test]
    fn calls_request_toggles_the_pref_without_touching_presets() {
        let mut state = state_with(current());
        let t0 = Instant::now();
        let procs = vec![proc_io(10, "us.zoom.xos", true, true)];
        update_calls(&mut state, t0, &procs);
        update_calls(&mut state, t0 + Duration::from_secs(1), &procs);
        assert_eq!(state.status.calls.len(), 1);

        let r = call(&mut state, serde_json::json!({"cmd":"calls"}));
        assert_eq!((r.calls_bypass, r.calls.map(|c| c.len())), (Some(true), Some(1)));
        let rev = state.sync.rev;
        let before = json(&state.persisted);
        let r = call(&mut state, serde_json::json!({"cmd":"calls","bypass":false}));
        assert_eq!(r.calls_bypass, Some(false));
        assert_eq!(r.calls, Some(Vec::new()), "turning it off releases calls in progress");
        assert!(r.rev.unwrap() > rev);
        assert!(!state.status.calls_bypass);
        assert_eq!(json(&state.persisted), before);
        assert!(!state.current_dirty);
        assert!(!update_calls(&mut state, t0 + Duration::from_secs(3), &procs), "off means no tracking");
        let rev = state.sync.rev;
        assert_eq!(call(&mut state, serde_json::json!({"cmd":"calls","bypass":false})).rev, Some(rev));
    }

    #[test]
    fn prefs_default_to_bypass_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("eqx-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("daemon.json");
        let _ = std::fs::remove_file(&path);
        assert!(load_prefs(&path).calls_bypass, "missing file");
        std::fs::write(&path, "{}").unwrap();
        assert!(load_prefs(&path).calls_bypass, "missing key");
        std::fs::write(&path, "garbage").unwrap();
        assert!(load_prefs(&path).calls_bypass, "unreadable file");
        save_prefs(&path, &DaemonPrefs { calls_bypass: false, ..Default::default() }).unwrap();
        assert!(!load_prefs(&path).calls_bypass);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&path).unwrap()).unwrap(), serde_json::json!({"calls_bypass": false}));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prefs_from_older_versions_parse_and_new_fields_round_trip() {
        let old: DaemonPrefs = serde_json::from_str(r#"{"calls_bypass":false}"#).unwrap();
        assert_eq!(old, DaemonPrefs { calls_bypass: false, ..Default::default() });
        let unknown: DaemonPrefs = serde_json::from_str(r#"{"calls_bypass":true,"from_the_future":1}"#).unwrap();
        assert!(unknown.off_outputs.is_empty());
        let p = DaemonPrefs { calls_bypass: true, off_outputs: BTreeSet::from(["hdmi".to_string()]), fallback_preset: Some("Flat".into()), fallback_fx_preset: Some("Late night".into()), ..Default::default() };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v, serde_json::json!({"calls_bypass": true, "off_outputs": ["hdmi"], "fallback_preset": "Flat", "fallback_fx_preset": "Late night"}));
        assert_eq!(serde_json::from_value::<DaemonPrefs>(v).unwrap(), p);
    }

    #[test]
    fn output_off_follows_the_resolved_output() {
        let off = BTreeSet::from(["hdmi".to_string()]);
        assert!(output_is_off(&off, Some("hdmi")));
        assert!(!output_is_off(&off, Some("hp")));
        assert!(!output_is_off(&off, None));
        assert!(!output_is_off(&BTreeSet::new(), Some("hdmi")));
    }

    #[test]
    fn calls_toggle_keeps_the_device_prefs() {
        let mut state = state_with(current());
        state.prefs.off_outputs.insert("hdmi".into());
        state.prefs.fallback_preset = Some("Flat".into());
        assert!(call(&mut state, serde_json::json!({"cmd":"calls","bypass":false})).ok);
        assert!(!state.prefs.calls_bypass);
        assert!(state.prefs.off_outputs.contains("hdmi"));
        assert_eq!(state.prefs.fallback_preset.as_deref(), Some("Flat"));
    }

    #[test]
    fn off_for_the_current_output_bypasses_live_only_and_is_reported() {
        let mut state = state_with(current());
        let persisted = json(&state.persisted);
        let rev = state.sync.rev;
        let r = call(&mut state, serde_json::json!({"cmd":"set_device_off","uid":"hp-uid","off":true}));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.device_off, Some(vec!["hp-uid".to_string()]));
        assert!(state.settings.bypass, "the engine plays unprocessed");
        assert!(!state.persisted.bypass, "the user's own bypass is untouched");
        assert_eq!(json(&state.persisted), persisted);
        assert!(!state.current_dirty, "nothing to save");
        assert!(state.status.device_bypass);
        assert!(state.sync.rev > rev && state.sync.sections.device_profiles > rev);
        let ev = state_event(&state, Some(rev));
        assert!(ev.device_bypass && !ev.settings.bypass && ev.live.as_ref().is_some_and(|l| l.bypass));
        assert_eq!(ev.device_off, vec!["hp-uid".to_string()]);

        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":-6},"transient":true}"#);
        assert!(state.settings.bypass, "a transient drag does not switch an off output back on");
        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":-5}}"#);
        assert!(state.settings.bypass && !state.persisted.bypass);
        set(&mut state, r#"{"cmd":"hold","on":true}"#);
        set(&mut state, r#"{"cmd":"hold","on":false}"#);
        assert!(state.settings.bypass, "ending hold keeps the output off");

        let rev = state.sync.rev;
        let r = call(&mut state, serde_json::json!({"cmd":"set_device_off","uid":"hp-uid","off":false}));
        assert_eq!(r.device_off, Some(Vec::new()));
        assert!(!state.settings.bypass && !state.status.device_bypass);
        assert!(state.sync.rev > rev);
        let rev = state.sync.rev;
        assert!(call(&mut state, serde_json::json!({"cmd":"set_device_off","uid":"hp-uid","off":false})).ok);
        assert_eq!(state.sync.rev, rev, "no change, no revision");
    }

    #[test]
    fn off_for_another_output_applies_when_it_becomes_active() {
        let _sb = Sandbox::new("devoff");
        let mut state = state_with(current());
        assert!(call(&mut state, serde_json::json!({"cmd":"set_device_off","uid":"hdmi","off":true})).ok);
        assert!(!state.settings.bypass && !state.status.device_bypass);
        let rev = state.sync.rev;
        switch_output_layers(&mut state, "hdmi");
        assert!(state.settings.bypass && !state.persisted.bypass && state.status.device_bypass);
        assert!(state.sync.rev > rev);
        switch_output_layers(&mut state, "hp-uid");
        assert!(!state.settings.bypass && !state.status.device_bypass);
        assert!(call(&mut state, serde_json::json!({"cmd":"set_device_off","uid":"","off":true})).error.is_some());
    }

    #[test]
    fn fallback_preset_is_validated_and_used_for_unbound_outputs() {
        let _sb = Sandbox::new("fallback-req");
        let mut state = state_with(current());
        assert!(call(&mut state, serde_json::json!({"cmd":"set_fallback_preset","preset":"no such preset"})).error.is_some());
        assert!(state.prefs.fallback_preset.is_none());
        let rev = state.sync.rev;
        let r = call(&mut state, serde_json::json!({"cmd":"set_fallback_preset","preset":"Flat"}));
        assert_eq!(r.fallback_preset.as_deref(), Some("Flat"));
        assert!(state.sync.sections.device_profiles > rev);
        assert_eq!(state_event(&state, None).fallback_preset.as_deref(), Some("Flat"));
        assert!(state.eq_preset.is_none(), "setting a fallback does not load it");

        let r = call(&mut state, serde_json::json!({"cmd":"set_fallback_preset","preset":"Warm analog","kind":"fx"}));
        assert_eq!(r.fallback_fx_preset.as_deref(), Some("Warm analog"));

        switch_output_layers(&mut state, "tv");
        assert_eq!(state.eq_preset.as_deref(), Some("Flat"));
        assert_eq!(state.fx_preset.as_deref(), Some("Warm analog"));
        assert_eq!(state.persisted.bands, presets::load_eq_preset("Flat").unwrap().bands);
        assert_eq!(state.persisted.effects.len(), 2);
        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":-3}}"#);
        switch_output_layers(&mut state, "tv");
        assert_eq!(state.persisted.preamp_db, -3.0, "rebuilding on the same output keeps edits");

        let r = call(&mut state, serde_json::json!({"cmd":"set_fallback_preset","preset":null}));
        assert!(r.ok && r.fallback_preset.is_none() && state.prefs.fallback_preset.is_none());
        let r = call(&mut state, serde_json::json!({"cmd":"list_device_profiles"}));
        assert!(r.device_profiles.is_some() && r.device_fx_profiles.is_some() && r.device_off.is_some() && r.fallback_preset.is_none());
    }

    struct Sandbox(std::path::PathBuf);

    impl Sandbox {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let d = std::env::temp_dir().join(format!("eqx-daemon-{tag}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            crate::proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = Some(d.clone()));
            TEST_OUTPUT.with(|o| *o.borrow_mut() = Some("hp-uid".into()));
            Self(d)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            crate::proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = None);
            TEST_OUTPUT.with(|o| *o.borrow_mut() = None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn with_correction() -> DaemonState {
        let mut state = state_with(EqSettings { correction: Some(corr("HD 650")), ..Default::default() });
        state.corrections.insert("hp-uid".into(), corr("HD 650"));
        state.library.insert("HD 650".into(), corr("HD 650"));
        state
    }

    #[test]
    fn correction_adjust_changes_only_the_named_fields_and_saves_per_output() {
        let sb = Sandbox::new("adjust");
        let mut state = with_correction();
        let rev = state.sync.rev;
        let r = call(&mut state, serde_json::json!({"cmd":"correction_adjust","strength":70,"bass_db":3}));
        assert!(r.ok, "{:?}", r.error);
        let want = CorrectionAdjust { strength: 70.0, bass_db: 3.0, ..Default::default() };
        assert_eq!(state.corrections["hp-uid"].adjust, want);
        assert_eq!(r.corrections.unwrap()["hp-uid"].adjust, want);
        assert_eq!(r.settings.unwrap().correction.unwrap().adjust, want);
        assert_eq!(state.settings.correction.as_ref().unwrap().adjust, want, "the engine gets the adjusted correction");
        assert!(r.library.unwrap()["HD 650"].adjust.is_default(), "the library keeps the plain measurement");
        assert!(state.sync.sections.corrections > rev);
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(sb.0.join("corrections.json")).unwrap()).unwrap();
        assert_eq!(saved["hp-uid"]["strength"], 70.0);
        assert_eq!(saved["hp-uid"]["bass_db"], 3.0);
        assert!(saved["hp-uid"].get("tilt_db").is_none());

        let r = call(&mut state, serde_json::json!({"cmd":"correction_adjust","tilt_db":-1,"keep_bass":true}));
        assert!(r.ok);
        assert_eq!(state.corrections["hp-uid"].adjust, CorrectionAdjust { strength: 70.0, bass_db: 3.0, tilt_db: -1.0, keep_bass: true });

        let r = call(&mut state, serde_json::json!({"cmd":"correction_adjust","strength":150,"bass_db":20,"tilt_db":-9}));
        assert!(r.ok);
        let a = state.corrections["hp-uid"].adjust;
        assert_eq!((a.strength, a.bass_db, a.tilt_db), (100.0, 12.0, -6.0));

        let plain = serde_json::to_value(corr("HD 650")).unwrap();
        set(&mut state, &serde_json::json!({"cmd":"set","settings":{"preamp_db":-1,"correction":plain}}).to_string());
        assert_eq!(state.settings.correction.as_ref().unwrap().adjust, a, "set never touches the correction");


        state.corrections.clear();
        let r = call(&mut state, serde_json::json!({"cmd":"correction_adjust","strength":50}));
        assert!(!r.ok);
        assert_eq!(r.error.as_deref(), Some("this output has no correction"));
    }

    #[test]
    fn set_correction_without_adjustments_keeps_the_outputs_adjustments() {
        let _sb = Sandbox::new("carry");
        let mut state = with_correction();
        assert!(call(&mut state, serde_json::json!({"cmd":"correction_adjust","strength":60})).ok);
        let off = Correction { enabled: false, ..corr("HD 650") };
        let r = handle(Request::SetCorrection { correction: Some(off) }, &mut state);
        assert!(r.ok);
        let c = &state.corrections["hp-uid"];
        assert!(!c.enabled);
        assert_eq!(c.adjust.strength, 60.0, "an old client toggling the correction must not reset the adjustments");
        let other = Correction { adjust: CorrectionAdjust { bass_db: 2.0, ..Default::default() }, ..corr("HD 600") };
        assert!(handle(Request::SetCorrection { correction: Some(other) }, &mut state).ok);
        assert_eq!(state.corrections["hp-uid"].adjust, CorrectionAdjust { bass_db: 2.0, ..Default::default() });
        assert!(state.library["HD 600"].adjust.is_default());
        assert!(handle(Request::SetCorrection { correction: None }, &mut state).ok);
        assert!(!state.corrections.contains_key("hp-uid"));
    }

    #[test]
    fn eq_preset_catalog_and_edited_state_follow_the_daemon() {
        let _sb = Sandbox::new("eq-preset-catalog");
        let mut state = with_correction();
        let catalog = presets_response(&state, vec![]).eq_preset_info.unwrap();
        for name in ["Rumble cut", "Less boxy", "Softer highs"] {
            assert!(catalog[name].builtin);
            assert_eq!(catalog[name].eq_type, Some(EqType::Parametric));
            assert!(catalog[name].description.is_some());
        }
        let correction = state.persisted.correction.clone();
        assert!(call(&mut state, serde_json::json!({"cmd":"load_preset","name":"Rumble cut"})).ok);
        let loaded = state_event(&state, None);
        assert_eq!(loaded.eq_type, EqType::Parametric);
        assert!(!loaded.eq_preset_edited);
        assert!(loaded.eq_preset_info.is_some());
        assert!(state_event(&state, Some(loaded.rev)).eq_preset_info.is_none());

        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":-2.0}}"#);
        let edited = state_event(&state, None);
        assert_eq!(edited.eq_preset.as_deref(), Some("Rumble cut"));
        assert!(edited.eq_preset_edited);
        set(&mut state, r#"{"cmd":"set","settings":{"preamp_db":0.0}}"#);
        assert!(!state_event(&state, None).eq_preset_edited);

        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"eq"})).ok);
        let reset = state_event(&state, None);
        assert_eq!(reset.eq_type, EqType::Parametric);
        assert!(reset.settings.bands.is_empty());
        assert!(reset.eq_preset.is_none());
        assert!(!reset.eq_preset_edited);
        assert_eq!(reset.settings.correction, correction);

        assert!(call(&mut state, serde_json::json!({"cmd":"load_preset","name":"Warm analog","kind":"fx"})).ok);
        let fx_loaded = state_event(&state, None);
        assert_eq!(fx_loaded.fx_preset.as_deref(), Some("Warm analog"));
        assert!(!fx_loaded.fx_preset_edited);

        let mut edited_fx = fx_loaded.settings.effects.clone();
        edited_fx[0].set_enabled(false);
        set(&mut state, &serde_json::json!({"cmd":"set","settings":{"effects": edited_fx}}).to_string());
        let fx_edited = state_event(&state, None);
        assert_eq!(fx_edited.fx_preset.as_deref(), Some("Warm analog"));
        assert!(fx_edited.fx_preset_edited);

        set(&mut state, &serde_json::json!({"cmd":"set","settings":{"effects": fx_loaded.settings.effects}}).to_string());
        assert!(!state_event(&state, None).fx_preset_edited);

        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"effects"})).ok);
        let fx_reset = state_event(&state, None);
        assert!(fx_reset.fx_preset.is_none());
        assert!(!fx_reset.fx_preset_edited);
    }

    #[test]
    fn import_preset_saves_announces_and_refuses_to_overwrite() {
        let sb = Sandbox::new("import");
        let mut state = state_with(EqSettings::default());
        let text = "Preamp: -2 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1\nConvolution: room.wav\n";
        let rev = state.sync.sections.presets;
        let r = call(&mut state, serde_json::json!({"cmd":"import_preset","name":"Room","text":text}));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.presets.unwrap().contains(&"Room".to_string()));
        let info = &r.eq_preset_info.as_ref().unwrap()["Room"];
        assert_eq!(info.eq_type, Some(EqType::Parametric));
        assert!(!info.builtin);
        assert!(state.sync.sections.presets > rev, "the presets list is pushed to subscribers");
        assert!(sb.0.join("presets/eq/Room.json").exists());
        let saved = presets::load_eq_preset("Room").unwrap();
        assert_eq!((saved.preamp_db, saved.bands.len()), (-2.0, 1));
        assert!(state.persisted.bands.is_empty(), "importing does not load the preset");

        for name in ["Room", "room", "Bass boost"] {
            let r = call(&mut state, serde_json::json!({"cmd":"import_preset","name":name,"text":"Preamp: -5 dB"}));
            assert!(!r.ok, "{name}");
            assert_eq!(r.code.as_deref(), Some("exists"), "{name}");
        }
        assert_eq!(presets::load_eq_preset("Room").unwrap().preamp_db, -2.0);
        let r = call(&mut state, serde_json::json!({"cmd":"import_preset","name":"Room","text":"Preamp: -5 dB\nFilter 1: ON PK Fc 100 Hz Gain 2 dB Q 1","overwrite":true}));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(presets::load_eq_preset("Room").unwrap().preamp_db, -5.0);

        let r = call(&mut state, serde_json::json!({"cmd":"import_preset","name":"Junk","text":"hello"}));
        assert!(!r.ok && r.code.is_none());
        assert!(!sb.0.join("presets/eq/Junk.json").exists());
        let r = call(&mut state, serde_json::json!({"cmd":"import_preset","name":"a/b","text":text}));
        assert!(!r.ok);
    }

    #[test]
    fn a_daemon_without_revisions_is_outdated() {
        let old: Response = serde_json::from_str(r#"{"ok":true,"status":null}"#).unwrap();
        assert!(is_outdated(&old));
        assert!(!is_outdated(&Response { rev: Some(5), ..Response::ok() }));
        assert!(!is_outdated(&Response::err("busy")), "an error reply is not proof of an old daemon");
        let pre_types: Response = serde_json::from_str(r#"{"ok":true,"rev":3,"status":{"output_uid":"x","sample_rate":48000,"in_rms":0,"out_rms":0,"callbacks":1,"unsupported":0}}"#).unwrap();
        assert!(is_outdated(&pre_types));
        let current = Response { rev: Some(3), status: Some(Status { proto: PROTO_VERSION, ..Default::default() }), ..Response::ok() };
        assert!(!is_outdated(&current));
    }

    use crate::eqmodel::default_bands;

    fn gains(t: EqType, g: f64) -> Vec<eqx_dsp::BandParams> {
        default_bands(t).into_iter().map(|b| eqx_dsp::BandParams { gain_db: g, ..b }).collect()
    }

    fn eq_set(state: &mut DaemonState, bands: &[eqx_dsp::BandParams]) {
        assert!(call(state, serde_json::json!({"cmd":"set","settings":{"bands":bands}})).ok);
    }

    fn switch(state: &mut DaemonState, t: &str) {
        let r = call(state, serde_json::json!({"cmd":"set_eq_type","type":t}));
        assert!(r.ok, "{:?}", r.error);
    }

    fn peq(freq: f64) -> eqx_dsp::BandParams {
        eqx_dsp::BandParams::new(eqx_dsp::FilterType::Peak, freq, 2.0, 1.0)
    }

    #[test]
    fn switching_types_plays_each_slot_and_keeps_the_others() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 3.0), solo_band: Some(2), ..current() });
        assert_eq!(state.eq.active, EqType::Graphic10);
        let rev = state.sync.rev;
        switch(&mut state, "simple");
        assert!(state.sync.rev > rev);
        assert_eq!(state.persisted.bands, default_bands(EqType::Simple));
        assert_eq!(state.settings.bands, default_bands(EqType::Simple), "the engine gets the active slot");
        assert_eq!(state.persisted.solo_band, None);
        eq_set(&mut state, &gains(EqType::Simple, -2.0));
        switch(&mut state, "parametric");
        assert!(state.persisted.bands.is_empty());
        eq_set(&mut state, &[peq(300.0)]);
        switch(&mut state, "graphic10");
        assert_eq!(state.persisted.bands, gains(EqType::Graphic10, 3.0));
        switch(&mut state, "simple");
        assert_eq!(state.persisted.bands, gains(EqType::Simple, -2.0));
        switch(&mut state, "parametric");
        assert_eq!(state.persisted.bands, vec![peq(300.0)]);
        assert!(state.current_dirty);
        assert!(serde_json::from_str::<Request>(r#"{"cmd":"set_eq_type","type":"graphic12"}"#).is_err());
    }

    #[test]
    fn copy_to_parametric_takes_the_active_bands() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic15, 1.0), ..Default::default() });
        let rev = state.sync.rev;
        assert!(call(&mut state, serde_json::json!({"cmd":"copy_to_parametric"})).ok);
        assert!(state.sync.rev > rev, "a type change alone is a new revision");
        assert_eq!(state.eq.active, EqType::Parametric);
        assert_eq!(state.eq.slots.parametric, gains(EqType::Graphic15, 1.0));
        assert_eq!(state.persisted.bands, gains(EqType::Graphic15, 1.0));
        eq_set(&mut state, &gains(EqType::Graphic15, 4.0));
        assert_eq!(state.eq.active, EqType::Parametric);
        assert_eq!(state.eq.slots.graphic15, gains(EqType::Graphic15, 1.0));
    }

    #[test]
    fn off_grid_edit_in_graphic_moves_to_parametric() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 2.0), ..Default::default() });
        let mut moved = gains(EqType::Graphic10, 2.0);
        moved[4].freq = 700.0;
        eq_set(&mut state, &moved);
        assert_eq!(state.eq.active, EqType::Parametric);
        assert_eq!(state.persisted.bands, moved);
        assert_eq!(state.eq.slots.graphic10, gains(EqType::Graphic10, 2.0));
        assert_eq!(handle(Request::Status, &mut state).status.unwrap().eq_type, EqType::Parametric);
    }

    #[test]
    fn eq_presets_always_switch_to_their_type_and_never_touch_effects() {
        let _sb = Sandbox::new("eq-presets");
        let mut state = state_with(EqSettings {
            bands: default_bands(EqType::Simple),
            effects: vec![eqx_dsp::EffectSpec::default_for("Compressor").unwrap()],
            graphic_compensation: true,
            ..Default::default()
        });
        state.fx_preset = Some("Late night".into());
        let bass = presets::load_eq_preset("Bass boost").unwrap();
        assert!(handle(Request::LoadPreset { name: "Bass boost".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert_eq!((state.eq.active, &state.persisted.bands), (EqType::Graphic10, &bass.bands));
        assert_eq!(state.persisted.preamp_db, bass.preamp_db);
        assert_eq!(state.eq.slots.simple, default_bands(EqType::Simple));
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.fx_preset.as_deref(), Some("Late night"));
        assert_eq!(state.persisted.effects.len(), 1);
        assert!(state.persisted.graphic_compensation);

        switch(&mut state, "parametric");
        eq_set(&mut state, &[peq(90.0)]);
        assert!(handle(Request::LoadPreset { name: "Vocal".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert_eq!(state.eq.active, EqType::Graphic10, "loading a Graphic preset from Parametric switches to Graphic");
        assert_eq!(state.persisted.bands, presets::load_eq_preset("Vocal").unwrap().bands);
        assert_eq!(state.eq.slots.parametric, vec![peq(90.0)]);
        assert_eq!(state.eq_preset.as_deref(), Some("Vocal"));
    }

    #[test]
    fn fx_presets_replace_effects_and_never_touch_eq() {
        let _sb = Sandbox::new("fx-presets");
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic31, 1.5), preamp_db: -3.0, graphic_compensation: true, ..Default::default() });
        state.eq_preset = Some("CustomEQ".into());
        let before_eq = state.eq.clone();
        assert!(handle(Request::LoadPreset { name: "Warm analog".into(), kind: PresetKind::Fx }, &mut state).ok);
        assert_eq!(state.eq, before_eq);
        assert_eq!(state.persisted.bands, gains(EqType::Graphic31, 1.5));
        assert_eq!(state.persisted.preamp_db, -3.0);
        assert!(state.persisted.graphic_compensation);
        assert_eq!(state.persisted.effects.len(), 2);
        assert_eq!(state.eq_preset.as_deref(), Some("CustomEQ"));
        assert_eq!(state.fx_preset.as_deref(), Some("Warm analog"));
    }

    #[test]
    fn save_list_delete_and_undo_two_preset_kinds() {
        let _sb = Sandbox::new("save-undo");
        let mut state = state_with(EqSettings {
            bands: gains(EqType::Simple, 2.0),
            preamp_db: -1.5,
            effects: vec![eqx_dsp::EffectSpec::default_for("Widener").unwrap()],
            ..Default::default()
        });
        assert!(handle(Request::SavePreset { name: "My Tone".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert!(handle(Request::SavePreset { name: "My Wide".into(), kind: PresetKind::Fx }, &mut state).ok);
        let listed = handle(Request::ListPresets, &mut state);
        assert!(listed.eq_presets.as_ref().unwrap().contains(&"My Tone".to_string()));
        assert!(!listed.eq_presets.as_ref().unwrap().contains(&"My Wide".to_string()));
        assert!(listed.fx_presets.as_ref().unwrap().contains(&"My Wide".to_string()));
        assert!(!listed.fx_presets.as_ref().unwrap().contains(&"My Tone".to_string()));

        // Capture full undo snapshot before loading an EQ preset and an FX preset
        let snap_settings = state.persisted.clone();
        let snap_eq = state.eq.clone();
        let snap_eq_preset = state.eq_preset.clone();
        let snap_fx_preset = state.fx_preset.clone();

        assert!(handle(Request::LoadPreset { name: "Bass boost".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert_eq!(state.eq.active, EqType::Graphic10);
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.fx_preset.as_deref(), Some("My Wide"));

        // One-step undo restores type, slots, preamps, effects, eq_preset, fx_preset
        let undo = serde_json::json!({
            "cmd": "set",
            "settings": {
                "bands": snap_settings.bands,
                "preamp_db": snap_settings.preamp_db,
                "auto_preamp": snap_settings.auto_preamp,
                "effects": snap_settings.effects,
                "eq_type": snap_eq.active,
                "eq_slots": snap_eq.slots,
                "eq_preamps": snap_eq.preamps,
                "eq_preset": snap_eq_preset,
                "fx_preset": snap_fx_preset,
            }
        });
        assert!(call(&mut state, undo).ok);
        assert_eq!(state.eq, snap_eq);
        assert_eq!(state.persisted.bands, snap_settings.bands);
        assert_eq!(state.persisted.preamp_db, -1.5);
        assert_eq!(state.persisted.effects, snap_settings.effects);
        assert_eq!(state.eq_preset.as_deref(), Some("My Tone"));
        assert_eq!(state.fx_preset.as_deref(), Some("My Wide"));

        assert!(handle(Request::DeletePreset { name: "My Tone".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert!(handle(Request::DeletePreset { name: "My Wide".into(), kind: PresetKind::Fx }, &mut state).ok);
        let listed = handle(Request::ListPresets, &mut state);
        assert!(!listed.eq_presets.unwrap().contains(&"My Tone".to_string()));
        assert!(!listed.fx_presets.unwrap().contains(&"My Wide".to_string()));
    }

    #[test]
    fn preset_order_and_menubar_lists_persist_and_overwrite_keeps_position() {
        let _sb = Sandbox::new("preset-order");
        let mut state = state_with(EqSettings { bands: gains(EqType::Simple, 1.5), ..Default::default() });
        state.prefs_path = Some(prefs_path());

        assert!(handle(Request::SavePreset { name: "Zed".into(), kind: PresetKind::Eq }, &mut state).ok);
        let r1 = handle(Request::SavePreset { name: "Alpha".into(), kind: PresetKind::Eq }, &mut state);
        assert_eq!(r1.eq_user_order.unwrap(), ["Zed", "Alpha"]);

        // Reorder Yours and menu bar list, persisted via daemon.json
        let r2 = handle(
            Request::SetPresetOrder {
                kind: PresetKind::Eq,
                menubar: Some(vec!["Bass boost".into(), "Alpha".into(), "Zed".into()]),
                user_order: Some(vec!["Alpha".into(), "Zed".into()]),
            },
            &mut state,
        );
        assert!(r2.ok);
        assert_eq!(r2.eq_menubar_presets.as_deref(), Some(["Bass boost".to_string(), "Alpha".to_string(), "Zed".to_string()].as_slice()));
        assert_eq!(r2.eq_user_order.as_deref(), Some(["Alpha".to_string(), "Zed".to_string()].as_slice()));
        let loaded_prefs = load_prefs(&prefs_path());
        assert_eq!(loaded_prefs.eq_user_order, ["Alpha", "Zed"]);
        assert_eq!(loaded_prefs.eq_menubar_presets, ["Bass boost", "Alpha", "Zed"]);

        // Overwriting Alpha keeps position and menu bar membership
        assert!(handle(Request::SavePreset { name: "Alpha".into(), kind: PresetKind::Eq }, &mut state).ok);
        let r3 = handle(Request::ListPresets, &mut state);
        assert_eq!(r3.eq_user_order.as_deref(), Some(["Alpha".to_string(), "Zed".to_string()].as_slice()));
        assert_eq!(r3.eq_menubar_presets.as_deref(), Some(["Bass boost".to_string(), "Alpha".to_string(), "Zed".to_string()].as_slice()));

        // Built-ins in eq_presets come after Yours and are sorted by type
        let eq = r3.eq_presets.unwrap();
        assert_eq!(&eq[0..3], ["Alpha", "Zed", "Flat"]);

        // Deleting removes from both lists
        let r4 = handle(Request::DeletePreset { name: "Alpha".into(), kind: PresetKind::Eq }, &mut state);
        assert_eq!(r4.eq_user_order.as_deref(), Some(["Zed".to_string()].as_slice()));
        assert_eq!(r4.eq_menubar_presets.as_deref(), Some(["Bass boost".to_string(), "Zed".to_string()].as_slice()));
    }

    #[test]
    fn per_type_preamp_persists_across_switches_and_copy() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 2.0), preamp_db: -2.5, auto_preamp: false, ..Default::default() });
        switch(&mut state, "simple");
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-1.0,"auto_preamp":true}})).ok);
        switch(&mut state, "graphic10");
        assert_eq!((state.persisted.preamp_db, state.persisted.auto_preamp), (-2.5, false));
        assert!(call(&mut state, serde_json::json!({"cmd":"copy_to_parametric"})).ok);
        assert_eq!((state.eq.active, state.persisted.preamp_db, state.persisted.auto_preamp), (EqType::Parametric, -2.5, false));
        switch(&mut state, "simple");
        assert_eq!((state.persisted.preamp_db, state.persisted.auto_preamp), (-1.0, true));
    }

    #[test]
    fn reset_touches_only_the_active_slot() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic15, 2.0), ..Default::default() });
        switch(&mut state, "simple");
        eq_set(&mut state, &gains(EqType::Simple, 5.0));
        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"eq"})).ok);
        assert_eq!((state.eq.active, &state.persisted.bands), (EqType::Simple, &default_bands(EqType::Simple)));
        assert_eq!(state.eq.slots.graphic15, gains(EqType::Graphic15, 2.0));
        switch(&mut state, "parametric");
        eq_set(&mut state, &[peq(1000.0)]);
        assert!(call(&mut state, serde_json::json!({"cmd":"reset"})).ok);
        assert_eq!(state.eq.active, EqType::Parametric);
        assert!(state.persisted.bands.is_empty());
        assert_eq!(state.eq.slots.graphic15, gains(EqType::Graphic15, 2.0));
        switch(&mut state, "graphic15");
        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"eq"})).ok);
        assert_eq!(state.persisted.bands, default_bands(EqType::Graphic15));
    }

    #[test]
    fn a_set_with_eq_type_and_slots_restores_a_snapshot_exactly() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 2.0), ..Default::default() });
        let snap = state.eq.clone();
        switch(&mut state, "simple");
        eq_set(&mut state, &gains(EqType::Simple, 3.0));
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"eq_type":snap.active,"eq_slots":snap.slots}}));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(state.eq, snap);
        assert_eq!(state.persisted.bands, gains(EqType::Graphic10, 2.0));
        let r = call(&mut state, serde_json::json!({"cmd":"set","settings":{"eq_type":"parametric","eq_slots":{"parametric":[peq(50.0)]}}}));
        assert!(r.ok);
        assert_eq!(state.persisted.bands, vec![peq(50.0)]);
        assert_eq!(state.eq.slots.graphic10, gains(EqType::Graphic10, 2.0), "slots not named keep their bands");
        assert!(!call(&mut state, serde_json::json!({"cmd":"set","settings":{"eq_type":"loud"}})).ok);
        assert!(!call(&mut state, serde_json::json!({"cmd":"set","settings":{"eq_slots":[1]}})).ok);
        assert_eq!(state.persisted.bands, vec![peq(50.0)]);
    }

    #[test]
    fn transient_sets_never_touch_the_model() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 0.0), ..Default::default() });
        let mut moved = gains(EqType::Graphic10, 0.0);
        moved[0].freq = 45.0;
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"bands":moved,"eq_type":"parametric"},"transient":true})).ok);
        assert_eq!(state.settings.bands, moved);
        assert_eq!(state.eq.active, EqType::Graphic10);
        assert_eq!(state.persisted.bands, gains(EqType::Graphic10, 0.0));
    }

    #[test]
    fn compare_slots_carry_the_type_slots_preamps_effects_and_presets() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 2.0), preamp_db: -2.0, ..Default::default() });
        state.eq_preset = Some("Bass boost".into());
        state.fx_preset = Some("Night".into());
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"a"}));
        switch(&mut state, "simple");
        eq_set(&mut state, &gains(EqType::Simple, 4.0));
        let a = state.eq.clone();
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"b"}));
        assert_eq!(state.eq.active, EqType::Graphic10);
        assert_eq!(state.persisted.bands, gains(EqType::Graphic10, 2.0));
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.fx_preset.as_deref(), Some("Night"));
        assert_eq!(state.eq.slots.simple, default_bands(EqType::Simple));
        call(&mut state, serde_json::json!({"cmd":"compare","slot":"a"}));
        assert_eq!(state.eq, a);
        assert_eq!(state.persisted.bands, gains(EqType::Simple, 4.0));
        assert!(state.eq_preset.is_none());
        assert_eq!(state.fx_preset.as_deref(), Some("Night"));
        assert_eq!(state.status.eq_type, EqType::Simple);
    }

    #[test]
    fn eq_type_slots_and_proto_reach_status_and_state_frames() {
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic31, 1.0), ..Default::default() });
        let st = handle(Request::Status, &mut state).status.unwrap();
        assert_eq!((st.proto, st.eq_type), (PROTO_VERSION, EqType::Graphic31));
        assert_eq!(st.eq_slots.unwrap().graphic31, gains(EqType::Graphic31, 1.0));
        let meter = serde_json::to_value(&state.status).unwrap();
        assert_eq!(meter["proto"], PROTO_VERSION);
        assert_eq!(meter["eq_type"], "graphic31");
        assert!(meter.get("eq_slots").is_none(), "meter frames stay small");
        let v = serde_json::to_value(state_event(&state, None)).unwrap();
        assert_eq!((&v["proto"], &v["eq_type"]), (&serde_json::json!(PROTO_VERSION), &serde_json::json!("graphic31")));
        assert_eq!(v["eq_slots"]["simple"].as_array().unwrap().len(), 3);
        let (tx, rx) = mpsc::sync_channel(4);
        let (mut subs, mut events) = (Vec::new(), Vec::new());
        add_subscriber(&full_status(&state), tx, true, false, false, &mut subs, &mut events);
        let first: Status = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert!(first.eq_slots.is_some());
    }

    #[test]
    fn slots_persist_and_bands_only_state_migrates() {
        let _sb = Sandbox::new("eq-persist");
        let mut mixed = gains(EqType::Graphic10, 1.0);
        mixed.extend(gains(EqType::Simple, 2.0));
        let old = EqSettings { bands: mixed.clone(), ..Default::default() };
        presets::save_current(&old);
        let eq = restore_eq(&presets::sanitize(presets::load_current()));
        assert_eq!((eq.active, eq.bands()), (EqType::Parametric, &mixed), "mixed tone and graphic bands migrate losslessly");

        presets::save_current(&EqSettings { bands: gains(EqType::Graphic15, 3.0), ..Default::default() });
        assert_eq!(restore_eq(&presets::load_current()).active, EqType::Graphic15);

        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic15, 3.0), ..Default::default() });
        switch(&mut state, "simple");
        eq_set(&mut state, &gains(EqType::Simple, -1.0));
        switch(&mut state, "parametric");
        eq_set(&mut state, &[peq(120.0)]);
        flush_current(&mut state);
        let back = restore_eq(&presets::load_current());
        assert_eq!(back, state.eq);

        presets::save_current(&EqSettings { bands: gains(EqType::Graphic10, 6.0), ..Default::default() });
        let back = restore_eq(&presets::load_current());
        assert_eq!((back.active, back.bands()), (EqType::Graphic10, &gains(EqType::Graphic10, 6.0)), "the settings file wins when an older eqx rewrote it");
        assert_eq!(back.slots.parametric, vec![peq(120.0)]);
    }

    #[test]
    fn editing_keeps_preset_names_while_reset_and_copy_to_parametric_clear_them() {
        let _sb = Sandbox::new("keep-preset-names");
        let mut state = state_with(EqSettings { bands: gains(EqType::Graphic10, 0.0), ..Default::default() });
        assert!(handle(Request::LoadPreset { name: "Bass boost".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert!(handle(Request::LoadPreset { name: "Late night".into(), kind: PresetKind::Fx }, &mut state).ok);
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));
        assert_eq!(state.fx_preset.as_deref(), Some("Late night"));

        // Editing EQ bands & preamp keeps the loaded EQ preset name.
        eq_set(&mut state, &gains(EqType::Graphic10, 3.0));
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"preamp_db":-4.0}})).ok);
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));

        // Editing effects keeps the loaded FX preset name.
        assert!(call(&mut state, serde_json::json!({"cmd":"set","settings":{"effects":[]}})).ok);
        assert_eq!(state.fx_preset.as_deref(), Some("Late night"));

        // Switching EQ types tracks each slot's preset name independently.
        switch(&mut state, "parametric");
        assert!(state.eq_preset.is_none());
        assert!(handle(Request::LoadPreset { name: "Podcast - speech".into(), kind: PresetKind::Eq }, &mut state).ok);
        assert_eq!(state.eq_preset.as_deref(), Some("Podcast - speech"));
        switch(&mut state, "graphic10");
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));

        // Copy to Parametric clears parametric's preset name while leaving Graphic 10's intact.
        assert!(call(&mut state, serde_json::json!({"cmd":"copy_to_parametric"})).ok);
        assert_eq!(state.eq.active, EqType::Parametric);
        assert!(state.eq_preset.is_none());
        switch(&mut state, "graphic10");
        assert_eq!(state.eq_preset.as_deref(), Some("Bass boost"));

        // Reset EQ clears the active slot's preset name, keeping effects preset.
        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"eq"})).ok);
        assert!(state.eq_preset.is_none());
        assert_eq!(state.fx_preset.as_deref(), Some("Late night"));

        // Reset Effects clears fx_preset.
        assert!(call(&mut state, serde_json::json!({"cmd":"reset","scope":"effects"})).ok);
        assert!(state.fx_preset.is_none());
    }

    #[test]
    fn engine_suspends_for_off_outputs_manual_off_and_active_calls_only() {
        assert!(!should_suspend_engine(false, false, false, true, false));
        assert!(should_suspend_engine(true, false, false, false, false), "off output suspends");
        assert!(should_suspend_engine(false, true, false, false, false), "manual eqx off suspends");
        assert!(!should_suspend_engine(false, false, true, false, false), "momentary A/B hold stays warm");
        assert!(!should_suspend_engine(false, true, true, false, false), "hold keeps warm for instant A/B toggle");
        assert!(should_suspend_engine(false, false, false, true, true), "active call with calls_bypass suspends");
        assert!(!should_suspend_engine(false, false, false, false, true), "active call without calls_bypass keeps running");
    }
}
