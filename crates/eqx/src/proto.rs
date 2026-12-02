use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use eqx_dsp::loudness::LoudnessReading;
use eqx_dsp::{Correction, EqSettings};
use serde::{Deserialize, Serialize};

pub use crate::eqmodel::{EqPreamps, EqSlots, EqType};

/// The wire protocol a daemon speaks, sent as `proto` in status and state frames. Bump it when
/// a client of the previous number would misread the daemon or send it something wrong (a
/// changed meaning of a field or request), not for additions old clients can ignore. Clients
/// that see a different number (or none: an older daemon) ask for a restart.
/// 2: EQ types. `bands` is the active type's slot; `eq_type`, `eq_slots`, `set_eq_type`,
/// `copy_to_parametric`; Simple tone bands no longer stack on other bands.
/// 3: Two preset kinds (`eq`/`fx`), `eq_preset`/`fx_preset`, per-type preamps (`eq_preamps`),
/// per-output EQ+FX bindings and fallbacks.
/// 4: Reorderable menu bar and user preset orders persisted in daemon (`set_preset_order`,
/// `eq_menubar_presets`, `fx_menubar_presets`, `eq_user_order`, `fx_user_order`).
/// 5: Independent `eq_bypass` and `effects_bypass` settings.
pub const PROTO_VERSION: u32 = 5;

#[cfg(test)]
thread_local! {
    pub static TEST_CONFIG_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub fn config_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_CONFIG_DIR.with(|d| d.borrow().clone()) {
        return d;
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".config").join("eqx")
}

pub fn socket_path() -> PathBuf {
    config_dir().join("eqx.sock")
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum PresetKind {
    #[default]
    Eq,
    Fx,
}

impl PresetKind {
    fn is_eq(&self) -> bool {
        *self == PresetKind::Eq
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Status,
    Get,
    Set {
        settings: serde_json::Value,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        transient: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_rev: Option<u64>,
    },
    ListPresets,
    LoadPreset { name: String, #[serde(default)] kind: PresetKind },
    SavePreset { name: String, #[serde(default)] kind: PresetKind },
    DeletePreset { name: String, #[serde(default)] kind: PresetKind },
    ListApps,
    ListOutputs,
    SetOutput { uid: String },
    SetAppVolume { key: String, gain: f64 },
    ClearApp { key: String },
    ListDeviceProfiles,
    SetDeviceProfile { uid: String, preset: Option<String>, #[serde(default)] kind: PresetKind },
    SetDeviceOff { uid: String, off: bool },
    SetFallbackPreset { preset: Option<String>, #[serde(default)] kind: PresetKind },
    AutoEqSearch {
        query: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        refresh: bool,
    },
    AutoEqApply { path: String, name: String, #[serde(default)] source: String },
    AutoEqDownloadIr {
        path: String,
        name: String,
        #[serde(default)]
        linear_phase: bool,
        #[serde(default)]
        sample_rate: Option<u32>,
        #[serde(default)]
        apply: bool,
    },
    OnlineSearch {
        source: String,
        query: String,
        #[serde(default)]
        refresh: bool,
    },
    OnlineApply {
        source: String,
        path: String,
        name: String,
        #[serde(default)]
        kind: String,
    },
    SetCorrection { correction: Option<Correction> },
    ImportCorrection { name: String, text: String },
    ExportPreset {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        kind: PresetKind,
        #[serde(default)]
        format: String,
    },
    ExportCorrection {
        #[serde(default)]
        output: Option<String>,
    },
    ExportIrWav {
        path: String,
        #[serde(default)]
        include_correction: bool,
        #[serde(default)]
        sample_rate: Option<u32>,
        #[serde(default)]
        frames: Option<usize>,
    },
    ImportIr {
        path: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        overwrite: bool,
    },
    DeleteIr { name: String },
    ExportBackup {
        #[serde(default)]
        include_irs: bool,
    },
    ImportBackup {
        data: String,
        #[serde(default)]
        overwrite: bool,
    },
    ListCorrections,
    ForgetCorrection { name: String },
    CorrectionAdjust {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strength: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bass_db: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tilt_db: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_bass: Option<bool>,
    },
    ImportPreset {
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        overwrite: bool,
        #[serde(default, skip_serializing_if = "PresetKind::is_eq")]
        kind: PresetKind,
    },
    SetPresetOrder {
        #[serde(default)]
        kind: PresetKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        menubar: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user_order: Option<Vec<String>>,
    },
    Quit,
    LoginItem { #[serde(default)] on: Option<bool> },
    Subscribe {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        events: bool,
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        meters: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spectrum_pre: bool,
    },
    Hold { on: bool },
    Compare {
        slot: Option<Slot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_loudness: Option<bool>,
    },
    CompareStore { slot: Slot },
    CompareWith {
        #[serde(default)]
        eq: Option<String>,
        #[serde(default)]
        fx: Option<String>,
    },
    Reset {
        #[serde(default)]
        scope: ResetScope,
    },
    Calls {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bypass: Option<bool>,
    },
    SetEqType {
        #[serde(rename = "type")]
        eq_type: EqType,
    },
    CopyToParametric,
    ListIrs,
    ListAudioUnits,
    AddAudioUnit { subtype: String, manufacturer: String },
    SetMasterVolume {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        db: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delta_db: Option<f64>,
    },
    ResetLoudness,
    FrontApp { bundle_id: String },
    #[serde(alias = "list_app_rules")]
    ListAppSounds,
    #[serde(alias = "add_app_rule")]
    AddAppSound {
        #[serde(alias = "rule")]
        sound: AppSound,
    },
    #[serde(alias = "remove_app_rule")]
    RemoveAppSound { bundle_id: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppSoundTrigger {
    #[default]
    Playing,
    Frontmost,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct AppSound {
    pub bundle_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_preset: Option<String>,
    #[serde(default)]
    pub trigger: AppSoundTrigger,
}

pub const NO_PERMISSION_HINT: &str = "Allow eqx in System Settings › Privacy & Security › Screen & System Audio Recording";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EngineState {
    Running,
    Starting,
    #[default]
    Idle,
    NoPermission,
    Error,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct EngineHealth {
    pub state: EngineState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct CallApp {
    pub key: String,
    pub name: String,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub fn index(self) -> usize {
        match self {
            Slot::A => 0,
            Slot::B => 1,
        }
    }

    pub fn other(self) -> Slot {
        match self {
            Slot::A => Slot::B,
            Slot::B => Slot::A,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ResetScope {
    Eq,
    Effects,
    #[default]
    All,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct EqPresetInfo {
    pub builtin: bool,
    pub eq_type: Option<EqType>,
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Response {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_preset_info: Option<BTreeMap<String, EqPresetInfo>>,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub settings: Option<EqSettings>,
    #[serde(default)]
    pub presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_menubar_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_menubar_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_user_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_user_order: Option<Vec<String>>,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub apps: Option<Vec<AppInfo>>,
    #[serde(default)]
    pub outputs: Option<Vec<OutputItem>>,
    #[serde(default)]
    pub device_profiles: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_fx_profiles: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_off: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_fx_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoeq_hits: Option<Vec<AutoEqHit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrections: Option<BTreeMap<String, Correction>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<BTreeMap<String, Correction>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls_bypass: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<Vec<CallApp>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_units: Option<Vec<AuItem>>,
    #[serde(default, alias = "app_rules", skip_serializing_if = "Option::is_none")]
    pub app_sounds: Option<Vec<AppSound>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ir_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct StateEvent {
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_preset_info: Option<BTreeMap<String, EqPresetInfo>>,
    #[serde(default)]
    pub eq_preset_edited: bool,
    #[serde(default)]
    pub fx_preset_edited: bool,
    pub rev: u64,
    pub settings: EqSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<EqSettings>,
    pub active_preset: String,
    #[serde(default)]
    pub eq_preset: Option<String>,
    #[serde(default)]
    pub fx_preset: Option<String>,
    pub hold: bool,
    pub compare: Option<Slot>,
    pub match_loudness: bool,
    pub stored_slots: Vec<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_trim_db: Option<f64>,
    #[serde(default)]
    pub engine: EngineHealth,
    #[serde(default)]
    pub calls_bypass: bool,
    #[serde(default)]
    pub calls: Vec<CallApp>,
    #[serde(default)]
    pub device_bypass: bool,
    #[serde(default)]
    pub device_off: Vec<String>,
    #[serde(default)]
    pub fallback_preset: Option<String>,
    #[serde(default)]
    pub fallback_fx_preset: Option<String>,
    /// True when graphic compensation is on and the bands hold a standard graphic set.
    #[serde(default)]
    pub graphic_compensated: bool,
    /// When compensated, the gains the sound bands actually run with, index for index with
    /// `settings.bands`, at the engine's sample rate. Empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graphic_gains: Vec<f64>,
    #[serde(default)]
    pub proto: u32,
    /// The type whose slot `settings.bands` is.
    #[serde(default)]
    pub eq_type: EqType,
    #[serde(default)]
    pub eq_slots: EqSlots,
    #[serde(default)]
    pub eq_preamps: EqPreamps,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_menubar_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_menubar_presets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_user_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_user_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrections: Option<BTreeMap<String, Correction>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<BTreeMap<String, Correction>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_profiles: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_fx_profiles: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_volumes: Option<BTreeMap<String, f64>>,
    #[serde(default)]
    pub master_volume_db: f64,
    #[serde(default)]
    pub hw_volume: bool,
    #[serde(default, alias = "active_rule", skip_serializing_if = "Option::is_none")]
    pub active_app_sound: Option<String>,
    #[serde(default, alias = "app_rules", skip_serializing_if = "Option::is_none")]
    pub app_sounds: Option<Vec<AppSound>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AutoEqHit {
    pub name: String,
    pub source: String,
    pub path: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct OutputItem {
    pub uid: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AuItem {
    pub name: String,
    pub subtype: String,
    pub manufacturer: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AppInfo {
    pub key: String,
    #[serde(default)]
    pub display_name: String,
    pub pid: i32,
    pub running: bool,
    pub controlled: bool,
    pub gain: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Status {
    pub output_uid: String,
    #[serde(default)]
    pub output_name: String,
    #[serde(default)]
    pub active_preset: String,
    #[serde(default)]
    pub eq_preset: Option<String>,
    #[serde(default)]
    pub fx_preset: Option<String>,
    pub sample_rate: f64,
    pub in_rms: f64,
    pub out_rms: f64,
    #[serde(default)]
    pub in_l_rms: f64,
    #[serde(default)]
    pub in_r_rms: f64,
    #[serde(default)]
    pub out_l_rms: f64,
    #[serde(default)]
    pub out_r_rms: f64,
    #[serde(default)]
    pub in_l_peak: f64,
    #[serde(default)]
    pub in_r_peak: f64,
    #[serde(default)]
    pub out_l_peak: f64,
    #[serde(default)]
    pub out_r_peak: f64,
    #[serde(default)]
    pub limiter_gr_db: f64,
    pub callbacks: u64,
    pub unsupported: u64,
    #[serde(default)]
    pub spectrum: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_pre: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness: Option<LoudnessReading>,
    #[serde(default)]
    pub master_volume_db: f64,
    #[serde(default)]
    pub hw_volume: bool,
    #[serde(default, alias = "active_rule", skip_serializing_if = "Option::is_none")]
    pub active_app_sound: Option<String>,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub hold: bool,
    #[serde(default)]
    pub compare: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_trim_db: Option<f64>,
    #[serde(default)]
    pub engine: EngineHealth,
    #[serde(default)]
    pub calls_bypass: bool,
    #[serde(default)]
    pub calls: Vec<CallApp>,
    #[serde(default)]
    pub device_bypass: bool,
    /// True when graphic compensation is on and the bands hold a standard graphic set.
    #[serde(default)]
    pub graphic_compensated: bool,
    /// When compensated, the gains the sound bands actually run with, index for index with
    /// `settings.bands`, at the engine's sample rate. Empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graphic_gains: Vec<f64>,
    /// 0 from a daemon older than protocol numbers.
    #[serde(default)]
    pub proto: u32,
    #[serde(default)]
    pub eq_type: EqType,
    /// Every type's bands and preamps. Sent in `status` replies and the first subscription frame,
    /// not in meter frames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_slots: Option<EqSlots>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_preamps: Option<EqPreamps>,
}

impl Request {
    pub fn set(s: &EqSettings) -> Request {
        Request::Set { settings: serde_json::to_value(s).unwrap_or_default(), transient: false, base_rev: None }
    }
}

impl Response {
    pub fn ok() -> Self {
        Self { ok: true, ..Default::default() }
    }
    pub fn err(e: impl ToString) -> Self {
        Self { ok: false, error: Some(e.to_string()), ..Default::default() }
    }
}

pub struct Client {
    path: PathBuf,
    conn: Option<(BufReader<UnixStream>, UnixStream)>,
}

fn open(path: &std::path::Path) -> Result<(BufReader<UnixStream>, UnixStream), String> {
    let s = UnixStream::connect(path).map_err(|e| format!("daemon not running ({e}); start it with: eqx daemon start"))?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok();
    s.set_write_timeout(Some(Duration::from_millis(1500))).ok();
    let writer = s.try_clone().map_err(|e| e.to_string())?;
    Ok((BufReader::new(s), writer))
}

impl Client {
    pub fn connect() -> Result<Client, String> {
        Self::connect_to(socket_path())
    }

    pub fn connect_to(path: PathBuf) -> Result<Client, String> {
        let conn = open(&path)?;
        Ok(Client { path, conn: Some(conn) })
    }

    pub fn subscribe_events(path: &std::path::Path) -> Result<BufReader<UnixStream>, String> {
        Self::subscribe_with(path, true)
    }

    fn subscribe_with(path: &std::path::Path, events: bool) -> Result<BufReader<UnixStream>, String> {
        let (reader, mut writer) = open(path)?;
        let _ = reader.get_ref().set_read_timeout(Some(Duration::from_millis(500)));
        let mut line = serde_json::to_string(&Request::Subscribe { events, meters: true, spectrum_pre: false }).map_err(|e| e.to_string())?;
        line.push('\n');
        writer.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        Ok(reader)
    }

    #[cfg(test)]
    pub fn is_connected(&self) -> bool {
        self.conn.is_some()
    }

    pub fn call(&mut self, req: &Request) -> Result<Response, String> {
        self.call_with_timeout(req, Duration::from_millis(1500))
    }

    pub fn call_with_timeout(&mut self, req: &Request, timeout: Duration) -> Result<Response, String> {
        if self.conn.is_none() {
            self.conn = Some(open(&self.path)?);
        }
        let result = self.exchange(req, timeout);
        if result.is_err() {
            self.conn = None;
        }
        result
    }

    fn exchange(&mut self, req: &Request, timeout: Duration) -> Result<Response, String> {
        let (reader, writer) = self.conn.as_mut().ok_or("not connected")?;
        let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        line.push('\n');
        reader.get_ref().set_read_timeout(Some(timeout)).ok();
        writer.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        let mut resp = String::new();
        reader.read_line(&mut resp).map_err(|e| e.to_string())?;
        if resp.is_empty() {
            return Err("daemon closed connection".into());
        }
        serde_json::from_str(&resp).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_warnings_are_optional_on_the_wire() {
        let ok = serde_json::to_value(Response::ok()).unwrap();
        assert!(ok.get("warnings").is_none(), "{ok}");
        let old: Response = serde_json::from_str(r#"{"ok":true}"#).unwrap();
        assert!(old.warnings.is_empty());
        let r = Response { warnings: vec!["line 3: Convolution is not supported".into()], ..Response::ok() };
        let back: Response = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back.warnings, r.warnings);
    }
    use std::os::unix::net::UnixListener;

    fn sock(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("eqx-test-{name}-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn legacy_subscribe_and_set_lines_still_parse() {
        assert!(matches!(serde_json::from_str(r#"{"cmd":"subscribe"}"#).unwrap(), Request::Subscribe { events: false, meters: true, spectrum_pre: false }));
        assert_eq!(serde_json::to_string(&Request::Subscribe { events: false, meters: true, spectrum_pre: false }).unwrap(), r#"{"cmd":"subscribe"}"#);
        assert!(matches!(serde_json::from_str(r#"{"cmd":"subscribe","events":true}"#).unwrap(), Request::Subscribe { events: true, meters: true, spectrum_pre: false }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"subscribe","events":true,"meters":false}"#).unwrap(), Request::Subscribe { events: true, meters: false, spectrum_pre: false }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set","settings":{}}"#).unwrap(), Request::Set { base_rev: None, transient: false, .. }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"reset"}"#).unwrap(), Request::Reset { scope: ResetScope::All }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"compare","slot":null}"#).unwrap(), Request::Compare { slot: None, match_loudness: None }));
    }

    #[test]
    fn engine_health_and_calls_serialize_flat_and_old_frames_still_parse() {
        let h = EngineHealth { state: EngineState::NoPermission, message: Some(NO_PERMISSION_HINT.into()) };
        assert_eq!(serde_json::to_value(&h).unwrap(), serde_json::json!({"state":"no_permission","message":NO_PERMISSION_HINT}));
        assert_eq!(serde_json::to_string(&EngineHealth { state: EngineState::Running, message: None }).unwrap(), r#"{"state":"running"}"#);
        let st = Status { engine: h.clone(), calls_bypass: true, calls: vec![CallApp { key: "us.zoom.xos".into(), name: "zoom.us".into() }], ..Default::default() };
        let v = serde_json::to_value(&st).unwrap();
        assert_eq!(v["engine"]["state"], "no_permission");
        assert_eq!(v["calls_bypass"], true);
        assert_eq!(v["calls"], serde_json::json!([{"key":"us.zoom.xos","name":"zoom.us"}]));
        let old: Status = serde_json::from_str(r#"{"output_uid":"x","sample_rate":48000,"in_rms":0,"out_rms":0,"callbacks":1,"unsupported":0}"#).unwrap();
        assert_eq!(old.engine.state, EngineState::Idle);
        assert!(old.calls.is_empty());
        let ev = serde_json::to_value(StateEvent { event: "state".into(), engine: h, calls_bypass: true, ..Default::default() }).unwrap();
        assert_eq!(ev["engine"]["state"], "no_permission");
        assert_eq!(ev["calls_bypass"], true);
        for s in ["running", "starting", "idle", "no_permission", "error"] {
            let h: EngineHealth = serde_json::from_value(serde_json::json!({"state": s})).unwrap();
            assert_eq!(serde_json::to_value(h.state).unwrap(), s);
        }
    }

    #[test]
    fn per_app_sound_reads_the_old_rule_wire_names() {
        assert!(matches!(serde_json::from_str(r#"{"cmd":"list_app_rules"}"#).unwrap(), Request::ListAppSounds));
        let old: Request = serde_json::from_str(r#"{"cmd":"add_app_rule","rule":{"bundle_id":"com.x","preset":"Vocal"}}"#).unwrap();
        assert!(matches!(old, Request::AddAppSound { sound } if sound.bundle_id == "com.x"));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"remove_app_rule","bundle_id":"com.x"}"#).unwrap(), Request::RemoveAppSound { .. }));
        let r: Response = serde_json::from_str(r#"{"ok":true,"app_rules":[{"bundle_id":"com.x"}]}"#).unwrap();
        assert_eq!(r.app_sounds.unwrap()[0].bundle_id, "com.x");
        let v = serde_json::to_value(Request::AddAppSound { sound: AppSound { bundle_id: "com.x".into(), ..Default::default() } }).unwrap();
        assert_eq!(v["cmd"], "add_app_sound");
        assert!(v.get("sound").is_some());
    }

    #[test]
    fn device_off_and_fallback_wire_forms() {
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set_device_off","uid":"hdmi","off":true}"#).unwrap(), Request::SetDeviceOff { off: true, .. }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set_fallback_preset","preset":null}"#).unwrap(), Request::SetFallbackPreset { preset: None, kind: PresetKind::Eq }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set_fallback_preset","preset":"Flat","kind":"fx"}"#).unwrap(), Request::SetFallbackPreset { preset: Some(_), kind: PresetKind::Fx }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"load_preset","name":"Bass"}"#).unwrap(), Request::LoadPreset { kind: PresetKind::Eq, .. }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"save_preset","name":"Cross","kind":"fx"}"#).unwrap(), Request::SavePreset { kind: PresetKind::Fx, .. }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"delete_preset","name":"Cross","kind":"fx"}"#).unwrap(), Request::DeletePreset { kind: PresetKind::Fx, .. }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set_device_profile","uid":"hp","preset":"Cross","kind":"fx"}"#).unwrap(), Request::SetDeviceProfile { kind: PresetKind::Fx, .. }));
        let v = serde_json::to_value(Response::ok()).unwrap();
        assert!(v.get("device_off").is_none() && v.get("fallback_preset").is_none() && v.get("fallback_fx_preset").is_none(), "{v}");
        let v = serde_json::to_value(Status { device_bypass: true, ..Default::default() }).unwrap();
        assert_eq!(v["device_bypass"], true);
        let v = serde_json::to_value(StateEvent::default()).unwrap();
        assert_eq!((&v["device_bypass"], &v["device_off"], &v["fallback_preset"], &v["fallback_fx_preset"]), (&serde_json::json!(false), &serde_json::json!([]), &serde_json::Value::Null, &serde_json::Value::Null));
        let old: StateEvent = serde_json::from_str(r#"{"event":"state","rev":1,"settings":{},"active_preset":"","hold":false,"compare":null,"match_loudness":true,"stored_slots":[]}"#).unwrap();
        assert!(!old.device_bypass && old.device_off.is_empty() && old.fallback_preset.is_none() && old.fallback_fx_preset.is_none());
    }

    #[test]
    fn eq_type_and_two_preset_kinds_wire_forms() {
        assert!(matches!(serde_json::from_str(r#"{"cmd":"set_eq_type","type":"graphic31"}"#).unwrap(), Request::SetEqType { eq_type: EqType::Graphic31 }));
        assert_eq!(serde_json::to_string(&Request::SetEqType { eq_type: EqType::Simple }).unwrap(), r#"{"cmd":"set_eq_type","type":"simple"}"#);
        assert_eq!(serde_json::to_string(&Request::CopyToParametric).unwrap(), r#"{"cmd":"copy_to_parametric"}"#);
        let old: Status = serde_json::from_str(r#"{"output_uid":"x","sample_rate":48000,"in_rms":0,"out_rms":0,"callbacks":1,"unsupported":0}"#).unwrap();
        assert_eq!(old.proto, 0);
        assert!(old.eq_slots.is_none() && old.eq_preamps.is_none() && old.eq_preset.is_none() && old.fx_preset.is_none());
        let old: StateEvent = serde_json::from_str(r#"{"event":"state","rev":1,"settings":{},"active_preset":"","hold":false,"compare":null,"match_loudness":true,"stored_slots":[]}"#).unwrap();
        assert_eq!(old.proto, 0);
        assert_eq!(old.eq_slots, EqSlots::default());
        assert_eq!(old.eq_preamps, EqPreamps::default());
        let v = serde_json::to_value(Status { proto: PROTO_VERSION, eq_type: EqType::Parametric, eq_preset: Some("Warm".into()), fx_preset: Some("Night".into()), ..Default::default() }).unwrap();
        assert_eq!((&v["proto"], &v["eq_type"], &v["eq_preset"], &v["fx_preset"]), (&serde_json::json!(PROTO_VERSION), &serde_json::json!("parametric"), &serde_json::json!("Warm"), &serde_json::json!("Night")));
        assert!(matches!(
            serde_json::from_str(r#"{"cmd":"set_preset_order","kind":"fx","menubar":["Warm"]}"#).unwrap(),
            Request::SetPresetOrder { kind: PresetKind::Fx, menubar: Some(_), user_order: None }
        ));
    }

    #[test]
    fn calls_request_wire_forms() {
        assert!(matches!(serde_json::from_str(r#"{"cmd":"calls"}"#).unwrap(), Request::Calls { bypass: None }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"calls","bypass":false}"#).unwrap(), Request::Calls { bypass: Some(false) }));
        assert_eq!(serde_json::to_string(&Request::Calls { bypass: Some(true) }).unwrap(), r#"{"cmd":"calls","bypass":true}"#);
        let r = Response { ok: true, calls_bypass: Some(true), calls: Some(Vec::new()), ..Default::default() };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["calls_bypass"], true);
        assert_eq!(v["calls"], serde_json::json!([]));
        assert!(serde_json::to_value(Response::ok()).unwrap().get("calls").is_none());
    }

    #[test]
    fn state_events_are_not_mistaken_for_status_frames() {
        let ev = serde_json::to_string(&StateEvent { event: "state".into(), ..Default::default() }).unwrap();
        assert!(ev.starts_with(r#"{"event":"state""#), "older macOS clients expect the event key first");
        assert!(serde_json::from_str::<Status>(&ev).is_err());
    }

    #[test]
    fn timeout_drops_connection_so_late_reply_is_never_misread() {
        let path = sock("late");
        let l = UnixListener::bind(&path).unwrap();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let _ = w.write_all(b"{\"ok\":true,\"error\":\"late\"}\n");
            let (s2, _) = l.accept().unwrap();
            let mut r2 = BufReader::new(s2.try_clone().unwrap());
            let mut w2 = s2;
            line.clear();
            r2.read_line(&mut line).unwrap();
            w2.write_all(b"{\"ok\":true,\"error\":\"fresh\"}\n").unwrap();
        });
        let mut c = Client::connect_to(path.clone()).unwrap();
        assert!(c.call_with_timeout(&Request::Status, Duration::from_millis(50)).is_err());
        assert!(!c.is_connected());
        let r = c.call(&Request::Status).unwrap();
        assert_eq!(r.error.as_deref(), Some("fresh"));
        h.join().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reconnects_after_daemon_restart() {
        let path = sock("restart");
        let l = UnixListener::bind(&path).unwrap();
        let mut c = Client::connect_to(path.clone()).unwrap();
        drop(l.accept().unwrap());
        assert!(c.call(&Request::Status).is_err());
        assert!(!c.is_connected());
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            w.write_all(b"{\"ok\":true}\n").unwrap();
        });
        assert!(c.call(&Request::Status).unwrap().ok);
        assert!(c.is_connected());
        h.join().unwrap();
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod correction_source_tests {
    use super::*;

    #[test]
    fn old_clients_and_files_without_source_still_parse() {
        let c: Correction = serde_json::from_str(r#"{"name":"P2","enabled":true,"preamp_db":-1,"bands":[]}"#).unwrap();
        assert!(c.source.is_empty() && c.path.is_empty());
        assert!(!serde_json::to_string(&c).unwrap().contains("path"));
    }

    #[test]
    fn correction_adjust_and_import_preset_wire_format() {
        let r: Request = serde_json::from_str(r#"{"cmd":"correction_adjust","strength":70,"keep_bass":true}"#).unwrap();
        assert!(matches!(r, Request::CorrectionAdjust { strength: Some(70.0), bass_db: None, tilt_db: None, keep_bass: Some(true) }));
        let v = serde_json::to_value(Request::CorrectionAdjust { strength: None, bass_db: Some(3.0), tilt_db: Some(-1.0), keep_bass: None }).unwrap();
        assert_eq!(v, serde_json::json!({"cmd":"correction_adjust","bass_db":3.0,"tilt_db":-1.0}));
        let r: Request = serde_json::from_str(r#"{"cmd":"import_preset","name":"Room","text":"Preamp: -1 dB"}"#).unwrap();
        assert!(matches!(r, Request::ImportPreset { overwrite: false, .. }));
        let v = serde_json::to_value(Request::ImportPreset { name: "Room".into(), text: "x".into(), overwrite: true, kind: PresetKind::Eq }).unwrap();
        assert_eq!(v, serde_json::json!({"cmd":"import_preset","name":"Room","text":"x","overwrite":true}));
    }
}
