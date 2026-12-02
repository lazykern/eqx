use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;

use eqx_dsp::convolver::PreparedIr;
use eqx_dsp::{
    AutoGainParams, BandParams, BassParams, CompressorParams, CrossfeedParams, DeEsserParams, EffectSpec, EqSettings, ExciterParams,
    FilterType, LoudnessParams, MagicBoostParams, ReverbParams, TubeParams, WidenerParams,
};

use crate::eqmodel::{EqType, classify};
use crate::proto::{PresetKind, config_dir};
use eqx_dsp::graphic::{GRAPHIC_10_FREQS, GRAPHIC_10_Q};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct EqPreset {
    pub eq_type: EqType,
    pub bands: Vec<BandParams>,
    #[serde(default)]
    pub preamp_db: f64,
    #[serde(default)]
    pub auto_preamp: bool,
}

impl EqPreset {
    pub fn sanitized(mut self) -> Self {
        let s = sanitize(EqSettings { bands: self.bands, preamp_db: self.preamp_db, auto_preamp: self.auto_preamp, ..Default::default() });
        self.bands = s.bands;
        self.preamp_db = s.preamp_db;
        self
    }

    pub fn adapted_for(&self, active: EqType) -> Self {
        if let Some(bands) = crate::eqmodel::adapt_graphic_bands(self.eq_type, &self.bands, active) {
            EqPreset { eq_type: active, bands, preamp_db: self.preamp_db, auto_preamp: self.auto_preamp }
        } else {
            self.clone()
        }
    }

    pub fn matches(&self, model: &crate::eqmodel::EqModel) -> bool {
        let preamp = model.preamp();
        let target = self.adapted_for(model.active);
        target.eq_type == model.active && target.bands == *model.bands()
            && target.preamp_db == preamp.preamp_db && target.auto_preamp == preamp.auto_preamp
    }

    pub fn to_settings(&self) -> EqSettings {
        EqSettings { bands: self.bands.clone(), preamp_db: self.preamp_db, auto_preamp: self.auto_preamp, ..Default::default() }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct FxPreset {
    #[serde(default, deserialize_with = "eqx_dsp::effects::deserialize_effects")]
    pub effects: Vec<EffectSpec>,
}

impl FxPreset {
    pub fn sanitized(mut self) -> Self {
        self.effects.truncate(eqx_dsp::MAX_EFFECTS);
        self.effects = self.effects.into_iter().map(|e| e.sanitized()).collect();
        self
    }

    pub fn matches(&self, effects: &[EffectSpec]) -> bool {
        self.effects == effects
    }
}

#[derive(Deserialize)]
struct RawEqPreset {
    eq_type: Option<EqType>,
    #[serde(default)]
    bands: Vec<BandParams>,
    #[serde(default)]
    preamp_db: f64,
    #[serde(default)]
    auto_preamp: bool,
}

pub(crate) fn presets_dir() -> PathBuf {
    config_dir().join("presets")
}

pub(crate) fn eq_presets_dir() -> PathBuf {
    presets_dir().join("eq")
}

pub(crate) fn fx_presets_dir() -> PathBuf {
    presets_dir().join("fx")
}

pub fn irs_dir() -> PathBuf {
    config_dir().join("irs")
}

fn is_ir_ext(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "wav" | "aiff" | "aif" | "irs"))
}

pub fn valid_ir_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
        && name != "."
        && is_ir_ext(Path::new(name))
}

pub fn list_irs() -> Vec<String> {
    let dir = irs_dir();
    let mut out: Vec<String> = fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| {
                let p = e.ok()?.path();
                if is_ir_ext(&p) {
                    p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string())
                } else {
                    None
                }
            })
            .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub fn import_ir_bytes(filename: &str, bytes: &[u8], overwrite: bool) -> Result<String, String> {
    let clean_name = filename.trim();
    if !valid_ir_filename(clean_name) {
        return Err("invalid IR filename (must end in .wav, .aiff, .aif, or .irs without path separators)".into());
    }
    eqx_dsp::convolver::parse_ir_bytes(bytes)?;
    let dir = irs_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create irs dir: {e}"))?;
    let dest = dir.join(clean_name);
    if !overwrite && dest.exists() {
        return Err(format!("IR {clean_name:?} already exists"));
    }
    let tmp = dest.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| format!("write IR: {e}"))?;
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("save IR: {e}"));
    }
    Ok(clean_name.to_string())
}

pub fn import_ir(src: &Path, name: Option<&str>, overwrite: bool) -> Result<String, String> {
    eqx_dsp::convolver::load_ir(src, 48_000.0)?;
    let src_ext = src.extension().and_then(|s| s.to_str()).unwrap_or("wav");
    let raw_name = match name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => {
            let p = Path::new(n);
            if is_ir_ext(p) {
                n.to_string()
            } else {
                format!("{n}.{src_ext}")
            }
        }
        None => src
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "invalid source IR filename".to_string())?
            .to_string(),
    };
    if !valid_ir_filename(&raw_name) {
        return Err("invalid IR filename (must end in .wav, .aiff, .aif, or .irs without path separators)".into());
    }
    let dir = irs_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create irs dir: {e}"))?;
    let dest = dir.join(&raw_name);
    if !overwrite && dest.exists() {
        return Err(format!("IR {raw_name:?} already exists"));
    }
    let bytes = fs::read(src).map_err(|e| format!("read {}: {e}", src.display()))?;
    let tmp = dest.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, &bytes).map_err(|e| format!("write IR: {e}"))?;
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("save IR: {e}"));
    }
    Ok(raw_name)
}

pub fn delete_ir(name: &str) -> Result<(), String> {
    if !valid_ir_filename(name) {
        return Err("invalid IR filename".into());
    }
    let path = irs_dir().join(name);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())
    } else {
        Err(format!("IR {name:?} not found"))
    }
}

pub fn resolve_ir(ir_path: &str, sr: f64) -> Option<Arc<PreparedIr>> {
    let trimmed = ir_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = PathBuf::from(trimmed);
    let full = if p.is_absolute() { p } else { irs_dir().join(p) };
    let key = (full.to_string_lossy().into_owned(), sr.round() as u32);
    type IrCache = Mutex<HashMap<(String, u32), Arc<PreparedIr>>>;
    static CACHE: OnceLock<IrCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(hit) = guard.get(&key)
    {
        return Some(Arc::clone(hit));
    }
    let loaded = eqx_dsp::convolver::load_ir(&full, sr).ok()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(key, Arc::clone(&loaded));
    }
    Some(loaded)
}

pub fn prepare_convolvers(s: &mut EqSettings, sr: f64) {
    for eff in s.effects.iter_mut() {
        if let EffectSpec::Convolver(c) = eff {
            c.prepared = resolve_ir(&c.ir_path, sr);
        }
    }
}

fn legacy_backup_dir() -> PathBuf {
    presets_dir().join("legacy-backup")
}

fn dir_for(kind: PresetKind) -> PathBuf {
    match kind {
        PresetKind::Eq => eq_presets_dir(),
        PresetKind::Fx => fx_presets_dir(),
    }
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ')
}

fn list_in(dir: &Path, builtins: Vec<String>) -> Vec<String> {
    let mut v = builtins;
    let user: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| {
                let p = e.ok()?.path();
                (p.extension()? == "json").then(|| p.file_stem()?.to_str().map(String::from))?
            })
            .collect()
        })
        .unwrap_or_default();
    for u in user {
        if !v.contains(&u) {
            v.push(u);
        }
    }
    v
}

pub fn list_user_eq() -> Vec<String> {
    list_in(&eq_presets_dir(), Vec::new())
}

pub fn list_user_fx() -> Vec<String> {
    list_in(&fx_presets_dir(), Vec::new())
}

pub fn list_eq() -> Vec<String> {
    list_in(&eq_presets_dir(), builtin_eq().into_iter().map(|(n, _)| n.to_string()).collect())
}

pub fn list_fx() -> Vec<String> {
    list_in(&fx_presets_dir(), builtin_fx().into_iter().map(|(n, _)| n.to_string()).collect())
}

pub fn list(kind: PresetKind) -> Vec<String> {
    match kind {
        PresetKind::Eq => list_eq(),
        PresetKind::Fx => list_fx(),
    }
}

pub fn eq_preset_type(name: &str) -> Option<EqType> {
    load_eq_preset(name).ok().map(|p| p.eq_type)
}

pub fn load_eq_preset(name: &str) -> Result<EqPreset, String> {
    if !valid_name(name) {
        return Err("invalid preset name".into());
    }
    let text = match fs::read_to_string(eq_presets_dir().join(format!("{name}.json"))) {
        Ok(t) => t,
        Err(e) => {
            return builtin_eq().into_iter().find(|(n, _)| *n == name).map(|(_, p)| p).ok_or_else(|| format!("EQ preset {name}: {e}"));
        }
    };
    let raw: RawEqPreset = serde_json::from_str(&text).map_err(|e| format!("EQ preset {name}: {e}"))?;
    let eq_type = raw.eq_type.unwrap_or_else(|| classify(&raw.bands).unwrap_or(EqType::Parametric));
    Ok(EqPreset { eq_type, bands: raw.bands, preamp_db: raw.preamp_db, auto_preamp: raw.auto_preamp }.sanitized())
}

pub fn load_fx_preset(name: &str) -> Result<FxPreset, String> {
    if !valid_name(name) {
        return Err("invalid preset name".into());
    }
    let text = match fs::read_to_string(fx_presets_dir().join(format!("{name}.json"))) {
        Ok(t) => t,
        Err(e) => {
            return builtin_fx().into_iter().find(|(n, _)| *n == name).map(|(_, p)| p).ok_or_else(|| format!("effect preset {name}: {e}"));
        }
    };
    serde_json::from_str::<FxPreset>(&text).map(FxPreset::sanitized).map_err(|e| format!("effect preset {name}: {e}"))
}

pub fn save_eq_preset(name: &str, p: &EqPreset) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    let clean = p.clone().sanitized();
    save_json(&eq_presets_dir().join(format!("{name}.json")), &clean)
}

pub fn save_fx_preset(name: &str, p: &FxPreset) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    let clean = p.clone().sanitized();
    save_json(&fx_presets_dir().join(format!("{name}.json")), &clean)
}

/// True for a saved or built-in preset of this kind and name, ignoring case like the file system does.
pub fn exists(kind: PresetKind, name: &str) -> bool {
    dir_for(kind).join(format!("{name}.json")).exists() || list(kind).iter().any(|n| n.eq_ignore_ascii_case(name))
}

pub fn exists_eq(name: &str) -> bool {
    exists(PresetKind::Eq, name)
}

pub fn exists_fx(name: &str) -> bool {
    exists(PresetKind::Fx, name)
}

pub fn import_fx_json(name: &str, text: &str, overwrite: bool) -> Result<FxPreset, String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    if !overwrite && exists_fx(name) {
        return Err(format!("preset {name:?} already exists"));
    }
    let parsed: FxPreset = serde_json::from_str(text).map_err(|e| format!("invalid FX preset JSON: {e}"))?;
    let clean = parsed.sanitized();
    save_fx_preset(name, &clean)?;
    Ok(clean)
}

pub fn export_fx_json(p: &FxPreset) -> Result<String, String> {
    serde_json::to_string_pretty(p).map_err(|e| e.to_string())
}

/// Parses an Equalizer APO config or ParametricEQ.txt and saves it as an EQ preset.
pub fn import_apo(name: &str, text: &str, overwrite: bool) -> Result<(EqPreset, Vec<String>), String> {
    import_apo_with_base(name, text, None, overwrite)
}

pub fn import_apo_with_base(name: &str, text: &str, base_dir: Option<&Path>, overwrite: bool) -> Result<(EqPreset, Vec<String>), String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    if !overwrite && exists_eq(name) {
        return Err(format!("preset {name:?} already exists"));
    }
    let (s, mut warnings) = crate::apo::parse_with_base_dir(text, base_dir)?.into_settings(&EqSettings::default());
    if !s.effects.is_empty() {
        warnings.push("Convolution IR is an effect and is not stored in EQ-only presets".into());
    }
    let eq_type = classify(&s.bands).unwrap_or(EqType::Parametric);
    let preset = EqPreset { eq_type, bands: s.bands, preamp_db: s.preamp_db, auto_preamp: s.auto_preamp }.sanitized();
    save_eq_preset(name, &preset)?;
    Ok((preset, warnings))
}

pub fn delete(kind: PresetKind, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid preset name".into());
    }
    let path = dir_for(kind).join(format!("{name}.json"));
    let is_builtin = match kind {
        PresetKind::Eq => builtin_eq().iter().any(|(n, _)| *n == name),
        PresetKind::Fx => builtin_fx().iter().any(|(n, _)| *n == name),
    };
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())
    } else if is_builtin {
        Err(format!("cannot delete built-in preset {name:?}"))
    } else {
        Err(format!("preset {name:?} not found"))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MigrationReport {
    pub migrated: usize,
    pub eq_created: usize,
    pub fx_created: usize,
}

fn backup_target(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.json"));
    if !first.exists() {
        return first;
    }
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut candidate = dir.join(format!("{stem}.{ts}.json"));
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}.{ts}.{n}.json"));
        n += 1;
    }
    candidate
}

/// Migrates legacy single-file presets (`presets/<name>.json`) into `presets/eq/` and
/// `presets/fx/`, keeping a backup of every migrated file under `presets/legacy-backup/`.
/// Never deletes an old file until the new preset file(s) have been written cleanly.
pub fn migrate_legacy_presets() -> MigrationReport {
    let mut report = MigrationReport::default();
    let dir = presets_dir();
    let Ok(rd) = fs::read_dir(&dir) else {
        return report;
    };
    let mut legacy_files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json"))
        .collect();
    legacy_files.sort();
    for path in legacy_files {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let s: EqSettings = match serde_json::from_str(&text) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("cannot migrate legacy preset {}: {e}; leaving untouched", path.display());
                continue;
            }
        };
        let wants_eq = !s.bands.is_empty();
        let wants_fx = !s.effects.is_empty() || s.bands.is_empty();
        let mut eq_created = false;
        let mut fx_created = false;
        if wants_eq {
            let eq_path = eq_presets_dir().join(format!("{stem}.json"));
            if !eq_path.exists() {
                let eq_type = classify(&s.bands).unwrap_or(EqType::Parametric);
                let ep = EqPreset { eq_type, bands: s.bands.clone(), preamp_db: s.preamp_db, auto_preamp: s.auto_preamp }.sanitized();
                if let Err(e) = save_json(&eq_path, &ep) {
                    eprintln!("cannot write migrated EQ preset {}: {e}", eq_path.display());
                    continue;
                }
                eq_created = true;
            }
        }
        if wants_fx {
            let fx_path = fx_presets_dir().join(format!("{stem}.json"));
            if !fx_path.exists() {
                let fp = FxPreset { effects: s.effects.clone() }.sanitized();
                if let Err(e) = save_json(&fx_path, &fp) {
                    eprintln!("cannot write migrated effect preset {}: {e}", fx_path.display());
                    continue;
                }
                fx_created = true;
            }
        }
        let backup_dir = legacy_backup_dir();
        if let Err(e) = fs::create_dir_all(&backup_dir) {
            eprintln!("cannot create backup dir {}: {e}", backup_dir.display());
            continue;
        }
        let backup = backup_target(&backup_dir, stem);
        if let Err(e) = fs::rename(&path, &backup) {
            eprintln!("cannot back up legacy preset {} to {}: {e}", path.display(), backup.display());
            continue;
        }
        report.migrated += 1;
        if eq_created {
            report.eq_created += 1;
        }
        if fx_created {
            report.fx_created += 1;
        }
    }
    report
}

pub fn load_device_profiles() -> BTreeMap<String, String> {
    load_json(&config_dir().join("device_profiles.json")).unwrap_or_default()
}

pub fn save_device_profiles(m: &BTreeMap<String, String>) {
    persist(&config_dir().join("device_profiles.json"), m);
}

pub fn load_device_fx_profiles() -> BTreeMap<String, String> {
    load_json(&config_dir().join("device_fx_profiles.json")).unwrap_or_default()
}

pub fn save_device_fx_profiles(m: &BTreeMap<String, String>) {
    persist(&config_dir().join("device_fx_profiles.json"), m);
}

pub fn load_corrections() -> BTreeMap<String, eqx_dsp::Correction> {
    load_json(&config_dir().join("corrections.json")).unwrap_or_default()
}

pub fn load_library() -> BTreeMap<String, eqx_dsp::Correction> {
    load_json(&config_dir().join("correction_library.json")).unwrap_or_default()
}

pub fn save_library(m: &BTreeMap<String, eqx_dsp::Correction>) {
    persist(&config_dir().join("correction_library.json"), m);
}

pub fn save_corrections(m: &BTreeMap<String, eqx_dsp::Correction>) {
    persist(&config_dir().join("corrections.json"), m);
}

pub fn load_current() -> EqSettings {
    load_json(&config_dir().join("current.json")).unwrap_or_else(graphic_10_flat)
}

pub fn save_current(s: &EqSettings) {
    persist(&config_dir().join("current.json"), s);
}

/// The EQ types' slots and the active type, kept next to `current.json`.
pub fn load_eq() -> Option<crate::eqmodel::EqModel> {
    load_json(&config_dir().join("eq_slots.json"))
}

pub fn save_eq(m: &crate::eqmodel::EqModel) {
    persist(&config_dir().join("eq_slots.json"), m);
}

pub fn load_eq_preset_slots() -> crate::eqmodel::EqPresetSlots {
    load_json(&config_dir().join("eq_preset_slots.json")).unwrap_or_default()
}

pub fn save_eq_preset_slots(s: &crate::eqmodel::EqPresetSlots) {
    persist(&config_dir().join("eq_preset_slots.json"), s);
}

pub fn save_current_preset(name: &str) {
    if let Err(e) = write_atomic(&config_dir().join("current_preset"), name.as_bytes()) {
        eprintln!("cannot save current_preset: {e}");
    }
}

pub fn save_current_fx_preset(name: &str) {
    if let Err(e) = write_atomic(&config_dir().join("current_fx_preset"), name.as_bytes()) {
        eprintln!("cannot save current_fx_preset: {e}");
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let resolved = fs::canonicalize(path).ok();
    let path = resolved.as_deref().unwrap_or(path);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file_name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?.to_string_lossy();
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{file_name}.tmp.{}", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    match result {
        Ok(()) => {
            if let Ok(d) = fs::File::open(dir) {
                let _ = d.sync_all();
            }
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub(crate) fn save_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())
}

fn persist<T: Serialize + ?Sized>(path: &Path, value: &T) {
    if let Err(e) = save_json(path, value) {
        eprintln!("cannot save {}: {e}", path.display());
    }
}

pub(crate) fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = match fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("cannot read {}: {e}", path.display());
            return None;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            match quarantine(path) {
                Ok(bad) => eprintln!("cannot parse {}: {e}; moved to {} and using defaults", path.display(), bad.display()),
                Err(qe) => eprintln!("cannot parse {}: {e}; could not move it aside: {qe}", path.display()),
            }
            None
        }
    }
}

fn quarantine(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?.to_string_lossy().into_owned();
    let mut bad = path.with_file_name(format!("{name}.bad"));
    if bad.exists() {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        bad = path.with_file_name(format!("{name}.bad.{ts}"));
        let mut n = 1;
        while bad.exists() {
            bad = path.with_file_name(format!("{name}.bad.{ts}.{n}"));
            n += 1;
        }
    }
    fs::rename(path, &bad)?;
    Ok(bad)
}

fn band(kind: FilterType, freq: f64, gain: f64, q: f64) -> BandParams {
    BandParams::new(kind, freq, gain, q)
}

pub fn builtin_eq_description(name: &str) -> Option<&'static str> {
    Some(match name {
        "Flat" => "No change",
        "Bass boost" => "More low end",
        "Bass reduction" => "Less boom without boosting the highs",
        "Treble boost" => "More detail and air",
        "Treble reduction" => "Softer top end without boosting the lows",
        "Vocal" => "Voices forward",
        "Warm" => "Softer, darker top",
        "V-shape" => "Bass and treble up",
        "Pop" => "Forward bass and crisp chorus shine",
        "Rock" => "Punchy drums and guitar bite",
        "Electronic" => "Punchy lows, crisp highs",
        "Hip-Hop" => "Deep sub-bass and vocal snap",
        "Jazz" => "Warm upright bass and clear brass",
        "Classical" => "Natural air and orchestral depth",
        "Acoustic" => "Natural mids",
        "Cinema - movie" => "Fuller bass and clearer dialogue",
        "Podcast - speech" => "Clear dialogue",
        "Late night" => "Less bass with dialogue brought forward",
        "Harman tilt" => "Balanced sub-bass warmth and gentle top-end polish",
        "Harman over-ear" => "Olive 2018 target: +5.5 dB 105 Hz shelf and relaxed 2.5 kHz upper-mids",
        "Harman in-ear" => "IE 2019 target: deeper 120 Hz sub-bass shelf and 3 kHz ear-gain lift",
        "Speaker room tilt" => "Toole / B&K 5128 downward room slope (-0.8 dB/oct via 500 Hz shelf)",
        "Diffuse field warm" => "Tames clinical diffuse-field headphones into a natural in-room balance",
        "3 kHz ear-gain tame" => "Softens shouty 3 kHz pinna glare and 5.5 kHz upper presence",
        "Sub-bass extension" => "Lifts deep sub-bass below 65 Hz with 22 Hz rumble protection",
        "BBC dip" => "Classic 2.8 kHz presence dip for relaxed long-session listening",
        "De-mud" => "Clears boxy low-mids with a touch of air",
        "Rumble cut" => "Rolls off the deepest bass below 30 Hz",
        "Less boxy" => "Gently cuts the low mids around 250 Hz",
        "Softer highs" => "Softens upper-mid and treble bite",
        _ => return None,
    })
}

pub fn builtin_eq() -> Vec<(&'static str, EqPreset)> {
    let graphic = |gains: [f64; 10], preamp_db: f64| -> EqPreset {
        let mut bands = crate::eqmodel::default_bands(EqType::Graphic10);
        for (b, g) in bands.iter_mut().zip(gains) {
            b.gain_db = g;
        }
        EqPreset { eq_type: EqType::Graphic10, bands, preamp_db, auto_preamp: false }
    };
    let parametric = |bands| EqPreset { eq_type: EqType::Parametric, bands, preamp_db: 0.0, auto_preamp: true };
    vec![
        ("Flat", EqPreset { eq_type: EqType::Graphic10, bands: crate::eqmodel::default_bands(EqType::Graphic10), preamp_db: 0.0, auto_preamp: false }),
        ("Bass boost", graphic([4.0, 5.5, 3.5, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], -5.5)),
        ("Bass reduction", graphic([-5.0, -4.5, -3.0, -1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0.0)),
        ("Treble boost", graphic([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.5, 5.0, 5.5], -5.0)),
        ("Treble reduction", graphic([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.5, -3.0, -4.5, -5.0], 0.0)),
        ("Vocal", graphic([-3.0, -2.0, -1.0, 0.0, 1.0, 2.5, 4.0, 3.0, 0.0, -1.0], -4.0)),
        ("Warm", graphic([3.0, 3.0, 2.0, 1.0, 0.0, -0.5, -1.5, -2.5, -3.5, -4.0], -3.5)),
        ("V-shape", graphic([5.0, 4.0, 2.0, -1.0, -3.0, -2.0, 0.0, 3.0, 4.5, 5.0], -5.0)),
        ("Pop", graphic([-1.0, 1.5, 3.0, 2.5, 1.0, -0.5, -1.0, 1.0, 2.0, 2.5], -3.0)),
        ("Rock", graphic([3.5, 2.5, 1.0, -1.0, -2.0, -0.5, 1.5, 3.0, 3.5, 2.5], -3.5)),
        ("Electronic", graphic([5.0, 4.5, 2.0, 0.0, -2.0, 0.0, 1.0, 3.0, 4.0, 4.5], -5.0)),
        ("Hip-Hop", graphic([5.5, 5.0, 3.0, 0.5, -1.5, -1.0, 1.0, 1.5, 2.5, 3.0], -5.5)),
        ("Jazz", graphic([2.5, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.0], -3.0)),
        ("Classical", graphic([3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 2.5, 3.5], -3.5)),
        ("Acoustic", graphic([1.5, 1.0, 0.0, -0.5, 0.0, 0.0, 1.0, 1.5, 1.5, 0.5], -1.5)),
        ("Cinema - movie", graphic([5.0, 4.0, 2.0, -1.0, 0.0, 1.5, 3.0, 2.0, 1.0, 1.5], -5.0)),
        (
            "Podcast - speech",
            parametric(vec![band(FilterType::HighPass, 80.0, 0.0, 0.71), band(FilterType::Peak, 200.0, -2.0, 1.0), band(FilterType::Peak, 3000.0, 3.0, 1.0), band(FilterType::HighShelf, 9000.0, -2.0, 0.71)]),
        ),
        (
            "Late night",
            parametric(vec![band(FilterType::HighPass, 110.0, 0.0, 0.71), band(FilterType::LowShelf, 160.0, -4.0, 0.71), band(FilterType::Peak, 2500.0, 2.0, 1.0)]),
        ),
        (
            "Harman tilt",
            parametric(vec![band(FilterType::HighPass, 25.0, 0.0, 0.71), band(FilterType::LowShelf, 105.0, 3.0, 0.71), band(FilterType::HighShelf, 10000.0, 1.5, 0.71)]),
        ),
        (
            "Harman over-ear",
            parametric(vec![
                band(FilterType::LowShelf, 105.0, 5.5, 0.71),
                band(FilterType::Peak, 200.0, -1.0, 1.0),
                band(FilterType::HighShelf, 2500.0, -1.5, 0.71),
            ]),
        ),
        (
            "Harman in-ear",
            parametric(vec![band(FilterType::LowShelf, 120.0, 6.5, 0.70), band(FilterType::Peak, 3000.0, 1.5, 1.4)]),
        ),
        (
            "Speaker room tilt",
            parametric(vec![band(FilterType::HighShelf, 500.0, -4.5, 0.40)]),
        ),
        (
            "Diffuse field warm",
            parametric(vec![band(FilterType::HighShelf, 500.0, -5.0, 0.40), band(FilterType::Peak, 3000.0, -2.0, 1.2)]),
        ),
        (
            "3 kHz ear-gain tame",
            parametric(vec![band(FilterType::Peak, 3000.0, -3.0, 1.4), band(FilterType::Peak, 5500.0, -1.5, 1.8)]),
        ),
        (
            "Sub-bass extension",
            parametric(vec![band(FilterType::HighPass, 22.0, 0.0, 0.71), band(FilterType::LowShelf, 65.0, 4.5, 0.71)]),
        ),
        (
            "BBC dip",
            parametric(vec![band(FilterType::Peak, 2800.0, -2.5, 1.1), band(FilterType::HighShelf, 10000.0, 1.0, 0.71)]),
        ),
        ("De-mud", parametric(vec![band(FilterType::Peak, 300.0, -2.5, 1.4), band(FilterType::HighShelf, 8000.0, 1.0, 0.71)])),
        ("Rumble cut", parametric(vec![band(FilterType::HighPass, 30.0, 0.0, 0.71)])),
        ("Less boxy", parametric(vec![band(FilterType::Peak, 250.0, -2.5, 1.0)])),
        ("Softer highs", parametric(vec![band(FilterType::Peak, 3500.0, -1.5, 1.2), band(FilterType::Peak, 6800.0, -2.0, 1.6)])),
    ]
}

pub fn builtin_fx() -> Vec<(&'static str, FxPreset)> {
    vec![
        ("None", FxPreset { effects: Vec::new() }),
        (
            "Small speakers",
            FxPreset {
                effects: vec![
                    EffectSpec::MagicBoost(MagicBoostParams { amount: 0.55, clarity: 0.40, low_xover: 280.0, high_xover: 3500.0, ..Default::default() }),
                    EffectSpec::BassEnhancer(BassParams { freq: 120.0, amount: 0.60, harmonics: 0.65, character: 0.70, floor_hz: 75.0, floor_active: true, ceiling_hz: 550.0, ..Default::default() }),
                ],
            },
        ),
        (
            "Podcast and voice",
            FxPreset {
                effects: vec![
                    EffectSpec::DeEsser(DeEsserParams { freq: 6000.0, threshold_db: -24.0, amount: 0.50, q: 1.8, ..Default::default() }),
                    EffectSpec::Compressor(CompressorParams { threshold_db: -24.0, ratio: 3.0, attack_ms: 20.0, release_ms: 120.0, makeup_db: 3.5, knee_db: 6.0, rms_mode: true, sc_hpf_hz: 100.0, sc_lpf_hz: 12000.0, ..Default::default() }),
                    EffectSpec::AutoGain(AutoGainParams { target_lufs: -16.0, max_boost_db: 9.0, silence_db: -50.0, speed: 0.65, ..Default::default() }),
                ],
            },
        ),
        (
            "Late night",
            FxPreset {
                effects: vec![
                    EffectSpec::Compressor(CompressorParams { threshold_db: -32.0, ratio: 5.0, attack_ms: 2.0, release_ms: 250.0, makeup_db: 7.0, knee_db: 8.0, sc_hpf_hz: 60.0, ..Default::default() }),
                    EffectSpec::Loudness(LoudnessParams { amount: 0.60, bass_bias: 0.55, treble_bias: 0.50, bass_freq: 90.0, output_db: -2.0, ..Default::default() }),
                ],
            },
        ),
        (
            "Warm analog",
            FxPreset {
                effects: vec![
                    EffectSpec::Tube(TubeParams { drive: 0.38, mix: 0.55, bias: 0.68, tone: 0.65, ..Default::default() }),
                    EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, delay_ms: 0.26, ..Default::default() }),
                ],
            },
        ),
        (
            "Room space",
            FxPreset {
                effects: vec![
                    EffectSpec::Reverb(ReverbParams { room_size: 0.40, damping: 0.55, width: 0.80, mix: 0.16, pre_delay_ms: 14.0, low_cut_hz: 200.0, high_cut_hz: 8500.0, ..Default::default() }),
                    EffectSpec::Crossfeed(CrossfeedParams { level_db: -4.5, cutoff: 700.0, delay_ms: 0.26, ..Default::default() }),
                ],
            },
        ),
        (
            "Cinema",
            FxPreset {
                effects: vec![
                    EffectSpec::Widener(WidenerParams { width: 1.45, bass_mono_hz: 120.0, ..Default::default() }),
                    EffectSpec::BassEnhancer(BassParams { freq: 70.0, amount: 0.50, harmonics: 0.45, character: 0.70, floor_hz: 28.0, floor_active: true, ceiling_hz: 360.0, ..Default::default() }),
                    EffectSpec::Reverb(ReverbParams { room_size: 0.55, damping: 0.50, width: 1.0, mix: 0.14, pre_delay_ms: 20.0, low_cut_hz: 140.0, high_cut_hz: 10000.0, ..Default::default() }),
                ],
            },
        ),
        (
            "Punch and sparkle",
            FxPreset {
                effects: vec![
                    EffectSpec::BassEnhancer(BassParams { freq: 65.0, amount: 0.50, harmonics: 0.50, character: 0.78, floor_hz: 28.0, floor_active: true, ceiling_hz: 360.0, ..Default::default() }),
                    EffectSpec::Exciter(ExciterParams { freq: 8000.0, amount: 0.25, harmonics: 0.35, blend: 0.80, ..Default::default() }),
                ],
            },
        ),
        (
            "Audiophile out of head",
            FxPreset {
                effects: vec![
                    EffectSpec::Crossfeed(CrossfeedParams { level_db: -9.5, cutoff: 650.0, delay_ms: 0.28, ..Default::default() }),
                    EffectSpec::Reverb(ReverbParams { room_size: 0.24, damping: 0.65, width: 0.70, mix: 0.10, pre_delay_ms: 8.0, low_cut_hz: 200.0, high_cut_hz: 8500.0, ..Default::default() }),
                    EffectSpec::Tube(TubeParams { drive: 0.18, mix: 0.40, bias: 0.55, tone: 1.0, ..Default::default() }),
                ],
            },
        ),
        (
            "Mastering glue",
            FxPreset {
                effects: vec![
                    EffectSpec::Compressor(CompressorParams { threshold_db: -14.0, ratio: 1.5, attack_ms: 30.0, release_ms: 200.0, makeup_db: 0.8, knee_db: 6.0, rms_mode: true, sc_hpf_hz: 100.0, ..Default::default() }),
                    EffectSpec::Widener(WidenerParams { width: 1.15, bass_mono_hz: 100.0, ..Default::default() }),
                    EffectSpec::Exciter(ExciterParams { freq: 8000.0, amount: 0.20, harmonics: 0.30, blend: 0.85, ..Default::default() }),
                ],
            },
        ),
        (
            "IEM fatigue relief",
            FxPreset {
                effects: vec![
                    EffectSpec::DeEsser(DeEsserParams { freq: 6200.0, threshold_db: -22.0, amount: 0.40, q: 0.9, ..Default::default() }),
                    EffectSpec::Crossfeed(CrossfeedParams { level_db: -9.5, cutoff: 650.0, delay_ms: 0.28, ..Default::default() }),
                    EffectSpec::Tube(TubeParams { drive: 0.30, mix: 0.45, bias: 0.65, tone: 0.60, ..Default::default() }),
                ],
            },
        ),
        (
            "Vinyl and tube",
            FxPreset {
                effects: vec![
                    EffectSpec::Tube(TubeParams { drive: 0.48, mix: 0.45, bias: 0.35, tone: 0.45, ..Default::default() }),
                    EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, delay_ms: 0.26, ..Default::default() }),
                    EffectSpec::Exciter(ExciterParams { freq: 6000.0, amount: 0.20, harmonics: 0.25, blend: 0.85, ..Default::default() }),
                ],
            },
        ),
    ]
}

pub fn load_apps() -> BTreeMap<String, f64> {
    load_json(&config_dir().join("apps.json")).unwrap_or_default()
}

pub fn save_apps(m: &BTreeMap<String, f64>) {
    persist(&config_dir().join("apps.json"), m);
}

pub fn graphic_10_flat() -> EqSettings {
    let bands = GRAPHIC_10_FREQS.iter().map(|f| BandParams::new(FilterType::Peak, *f, 0.0, GRAPHIC_10_Q)).collect();
    EqSettings { bands, graphic_compensation: true, ..Default::default() }
}

pub fn sanitize(mut s: EqSettings) -> EqSettings {
    s.bands.truncate(eqx_dsp::MAX_BANDS);
    for b in &mut s.bands {
        b.freq = b.freq.clamp(10.0, 24_000.0);
        b.gain_db = b.gain_db.clamp(-24.0, 24.0);
        b.q = b.q.clamp(0.1, 20.0);
    }
    if let Some(c) = s.correction.as_mut() {
        c.bands.truncate(eqx_dsp::MAX_CORRECTION_BANDS);
        for b in &mut c.bands {
            b.freq = b.freq.clamp(10.0, 24_000.0);
            b.gain_db = b.gain_db.clamp(-24.0, 24.0);
            b.q = b.q.clamp(0.1, 20.0);
        }
        c.preamp_db = c.preamp_db.clamp(-30.0, 24.0);
        c.name.truncate(120);
        c.adjust = c.adjust.clamped();
    }
    s.preamp_db = s.preamp_db.clamp(-30.0, 24.0);
    s.balance = s.balance.clamp(-1.0, 1.0);
    s.limiter_ceiling_db = s.limiter_ceiling_db.clamp(-12.0, 6.0);
    s.effects.truncate(eqx_dsp::MAX_EFFECTS);
    s.effects = s.effects.into_iter().map(|e| e.sanitized()).collect();
    if s.solo_band.is_some_and(|i| i >= s.bands.len()) {
        s.solo_band = None;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_hostile_values() {
        let s = sanitize(EqSettings {
            bands: vec![BandParams::new(FilterType::Peak, 1e12, 500.0, -3.0); 200],
            preamp_db: 999.0,
            balance: -7.0,
            limiter_ceiling_db: 100.0,
            bypass: false,
            effects: vec![],
            ..Default::default()
        });
        assert_eq!(s.bands.len(), eqx_dsp::MAX_BANDS);
        assert!(s.bands.iter().all(|b| b.freq <= 24_000.0 && b.gain_db <= 24.0 && b.q >= 0.1));
        assert_eq!((s.preamp_db, s.balance, s.limiter_ceiling_db), (24.0, -1.0, 6.0));
    }

    struct ConfigGuard(PathBuf);
    impl ConfigGuard {
        fn new(tag: &str) -> Self {
            let d = temp_dir(tag);
            crate::proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = Some(d.clone()));
            Self(d)
        }
    }
    impl Drop for ConfigGuard {
        fn drop(&mut self) {
            crate::proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = None);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn builtin_presets_are_valid_unique_and_loadable() {
        let _g = ConfigGuard::new("builtins");
        let eq = builtin_eq();
        let mut eq_names: Vec<&str> = eq.iter().map(|(n, _)| *n).collect();
        eq_names.sort();
        eq_names.dedup();
        assert_eq!(eq_names.len(), eq.len());
        for (name, p) in &eq {
            assert!(valid_name(name), "{name}");
            assert!(builtin_eq_description(name).is_some(), "{name} missing description");
            assert_eq!(p.clone().sanitized().bands, p.bands, "{name} has out-of-range values");
            let mut chain = eqx_dsp::Chain::new(48_000.0);
            chain.apply(&p.to_settings());
            let mut buf: Vec<f32> = (0..4800).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
            chain.process_interleaved(&mut buf);
            assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name}");
            assert!(list_eq().contains(&name.to_string()));
        }
        assert!(load_eq_preset("Bass boost").unwrap().preamp_db < 0.0);
        let bass_reduction = load_eq_preset("Bass reduction").unwrap();
        assert!(bass_reduction.bands[0].gain_db < 0.0);
        assert!(bass_reduction.bands.iter().all(|b| b.gain_db <= 0.0));
        let treble_reduction = load_eq_preset("Treble reduction").unwrap();
        assert_eq!(treble_reduction.eq_type, EqType::Graphic10);
        assert!(treble_reduction.bands[9].gain_db < 0.0 && treble_reduction.bands.iter().all(|b| b.gain_db <= 0.0));
        for p in ["Harman tilt", "De-mud", "Late night", "Rumble cut", "Less boxy", "Softer highs"] {
            let loaded = load_eq_preset(p).unwrap();
            assert_eq!(loaded.eq_type, EqType::Parametric, "{p}");
            assert!(loaded.auto_preamp, "{p} should use auto_preamp");
        }
        assert!(eq_names.contains(&"Pop"));
        for retired in [
            "Basic - bass mids treble",
            "Loudness",
            "Laptop speakers",
            "MacBook speakers",
            "Gaming - footsteps",
            "Lo-Fi",
            "Clean bass shelf",
            "Air",
            "Warm tilt",
        ] {
            assert!(!eq_names.contains(&retired), "{retired} should not be listed");
        }

        let fx = builtin_fx();
        let mut fx_names: Vec<&str> = fx.iter().map(|(n, _)| *n).collect();
        fx_names.sort();
        fx_names.dedup();
        assert_eq!(fx_names.len(), fx.len());
        for (name, p) in &fx {
            assert!(valid_name(name), "{name}");
            if *name == "None" {
                assert!(p.effects.is_empty(), "None should have no effects");
            } else {
                assert!((2..=3).contains(&p.effects.len()), "{name} should combine two or three effects");
            }
            assert_eq!(p.clone().sanitized(), *p, "{name} has out-of-range values");
            let mut chain = eqx_dsp::Chain::new(48_000.0);
            chain.apply(&EqSettings { effects: p.effects.clone(), ..Default::default() });
            let mut buf: Vec<f32> = (0..4800).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
            chain.process_interleaved(&mut buf);
            assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name}");
            assert!(list_fx().contains(&name.to_string()));
        }
        assert!(list_fx().contains(&"Small speakers".to_string()));
        assert!(!list_eq().contains(&"Small speakers".to_string()));
        assert!(eq_names.contains(&"Podcast - speech") && fx_names.contains(&"Podcast and voice"));
        assert!(!fx_names.contains(&"Headphones - crossfeed"));
    }

    #[test]
    fn preset_names_reject_path_tricks() {
        assert!(!valid_name("../evil"));
        assert!(!valid_name(""));
        assert!(!valid_name("a/b"));
        assert!(valid_name("Bass boost_2"));
        assert!(load_eq_preset("../../etc/passwd").is_err());
        assert!(load_fx_preset("../../etc/passwd").is_err());
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("eqx-test-{tag}-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn write_atomic_replaces_contents_and_leaves_no_temp_files() {
        let d = temp_dir("atomic");
        let p = d.join("sub").join("x.json");
        write_atomic(&p, b"first").unwrap();
        write_atomic(&p, b"second").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "second");
        let names: Vec<_> = fs::read_dir(p.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("x.json")]);
        assert!(write_atomic(&d.join("new-dir").join("y"), b"z").is_ok());
        fs::write(d.join("blocker"), "").unwrap();
        assert!(write_atomic(&d.join("blocker").join("y"), b"z").is_err());
        let link = d.join("link.json");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        write_atomic(&link, b"via link").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&p).unwrap(), "via link");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn corrupt_file_is_quarantined_before_falling_back() {
        let d = temp_dir("quarantine");
        let p = d.join("corrections.json");
        assert!(load_json::<BTreeMap<String, f64>>(&p).is_none());
        assert!(!d.join("corrections.json.bad").exists());

        fs::write(&p, "{\"a\": 1.0, \"b\"").unwrap();
        assert!(load_json::<BTreeMap<String, f64>>(&p).is_none());
        assert!(!p.exists());
        assert_eq!(fs::read_to_string(d.join("corrections.json.bad")).unwrap(), "{\"a\": 1.0, \"b\"");

        fs::write(&p, "garbage").unwrap();
        assert!(load_json::<BTreeMap<String, f64>>(&p).is_none());
        assert_eq!(fs::read_to_string(d.join("corrections.json.bad")).unwrap(), "{\"a\": 1.0, \"b\"");
        let stamped: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("corrections.json.bad.")).collect();
        assert_eq!(stamped.len(), 1);
        assert_eq!(fs::read_to_string(d.join(&stamped[0])).unwrap(), "garbage");

        fs::write(&p, b"{\"a\": \xff").unwrap();
        assert!(load_json::<BTreeMap<String, f64>>(&p).is_none());
        assert!(!p.exists());

        let m: BTreeMap<String, f64> = [("x".to_string(), 2.0)].into();
        save_json(&p, &m).unwrap();
        assert_eq!(load_json::<BTreeMap<String, f64>>(&p), Some(m));
        fs::remove_dir_all(&d).unwrap();
    }

    const OLD_CURRENT: &str = r#"{
      "bands": [
        {"kind": "LowShelf", "freq": 105.0, "gain_db": 4.5, "q": 0.71, "enabled": true, "channel": "Stereo"},
        {"kind": "Peak", "freq": 3000.0, "gain_db": -2.0, "q": 1.4, "enabled": true}
      ],
      "correction": {"name": "HD 600", "enabled": true, "preamp_db": -6.2, "bands": [{"kind": "Peak", "freq": 20.0, "gain_db": 5.5, "q": 0.5, "enabled": true}]},
      "preamp_db": -4.5,
      "auto_preamp": false,
      "balance": 0.1,
      "limiter_ceiling_db": -0.3,
      "bypass": false,
      "effects": [
        {"kind": "Room", "enabled": true, "size": 1.0, "rt60_s": 0.8, "damping": 0.45, "predelay_ms": 8.0, "mix": 0.2},
        {"kind": "Compressor", "enabled": true, "threshold_db": -24.0, "ratio": 3.0, "attack_ms": 5.0, "release_ms": 120.0, "makeup_db": 3.0},
        {"kind": "AudioUnit", "enabled": true, "name": "AUDelay", "subtype": "dely", "manufacturer": "appl", "params": [{"id": 0, "name": "dry/wet mix", "min": 0.0, "max": 100.0, "value": 50.0}]},
        {"kind": "Flanger", "enabled": true, "depth": 0.5}
      ]
    }"#;

    const OLD_PRESET: &str = r#"{
      "bands": [{"kind": "HighShelf", "freq": 8000.0, "gain_db": 3.0, "q": 0.71, "enabled": true}],
      "preamp_db": -3.0,
      "balance": 0.0,
      "limiter_ceiling_db": -0.3,
      "bypass": false,
      "effects": [
        {"kind": "Crossfeed", "enabled": true, "level_db": -6.0, "cutoff": 700.0},
        {"kind": "Room", "enabled": true, "size": 1.0, "rt60_s": 0.8, "damping": 0.45, "predelay_ms": 8.0, "mix": 0.15},
        {"kind": "AudioUnit", "subtype": "rvb2", "manufacturer": "appl"}
      ]
    }"#;

    fn known_compressor() -> EffectSpec {
        EffectSpec::Compressor(CompressorParams { threshold_db: -24.0, ratio: 3.0, attack_ms: 5.0, release_ms: 120.0, makeup_db: 3.0, ..Default::default() })
    }

    #[test]
    fn old_current_json_with_removed_effects_still_parses() {
        let s: EqSettings = serde_json::from_str(OLD_CURRENT).unwrap();
        assert_eq!(s.bands.len(), 2);
        assert_eq!((s.bands[0].kind, s.bands[0].freq, s.bands[0].gain_db), (FilterType::LowShelf, 105.0, 4.5));
        assert_eq!(s.preamp_db, -4.5);
        assert_eq!(s.balance, 0.1);
        let c = s.correction.as_ref().unwrap();
        assert_eq!((c.name.as_str(), c.preamp_db, c.bands.len()), ("HD 600", -6.2, 1));
        assert_eq!(s.effects, vec![known_compressor(), EffectSpec::AudioUnit(eqx_dsp::AuSpec {
            enabled: true,
            name: "AUDelay".into(),
            subtype: "dely".into(),
            manufacturer: "appl".into(),
            params: vec![eqx_dsp::AuParamValue { id: 0, name: "dry/wet mix".into(), min: 0.0, max: 100.0, value: 50.0 }],
        })]);
    }

    #[test]
    fn graphic_compensation_defaults() {
        assert!(EqSettings::default().graphic_compensation, "graphic compensation defaults on");
        assert!(graphic_10_flat().graphic_compensation, "new graphic sounds get accurate sliders");
        let back: EqSettings = serde_json::from_str(&serde_json::to_string(&graphic_10_flat()).unwrap()).unwrap();
        assert!(back.graphic_compensation);
        let off = EqSettings { graphic_compensation: false, ..graphic_10_flat() };
        let back_off: EqSettings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!back_off.graphic_compensation);
    }

    #[test]
    fn migrate_legacy_presets_splits_by_shape_and_backs_up() {
        let g = ConfigGuard::new("migrate");
        let dir = g.0.join("presets");
        fs::create_dir_all(&dir).unwrap();

        // 1. Graphic 15 preset
        let g15 = EqSettings { bands: crate::eqmodel::default_bands(EqType::Graphic15), preamp_db: -2.0, auto_preamp: true, ..Default::default() };
        save_json(&dir.join("My G15.json"), &g15).unwrap();

        // 2. Tone-only (Simple) preset
        let simple = EqSettings { bands: crate::eqmodel::default_bands(EqType::Simple), preamp_db: -1.0, ..Default::default() };
        save_json(&dir.join("Warm Simple.json"), &simple).unwrap();

        // 3. Parametric + effects (including removed effects like OLD_PRESET) -> both EQ and FX
        fs::write(dir.join("Combo.json"), OLD_PRESET).unwrap();

        // 4. Effects-only (no bands) -> FX only
        let fx_only = EqSettings { effects: vec![EffectSpec::Widener(WidenerParams { width: 1.3, ..Default::default() })], ..Default::default() };
        save_json(&dir.join("Wide Only.json"), &fx_only).unwrap();

        // 5. Invalid JSON -> left untouched
        fs::write(dir.join("Broken.json"), "{not json").unwrap();

        let rep = migrate_legacy_presets();
        assert_eq!(rep, MigrationReport { migrated: 4, eq_created: 3, fx_created: 2 });

        assert_eq!(load_eq_preset("My G15").unwrap().eq_type, EqType::Graphic15);
        assert_eq!(load_eq_preset("My G15").unwrap().preamp_db, -2.0);
        assert!(load_eq_preset("My G15").unwrap().auto_preamp);
        assert!(load_fx_preset("My G15").is_err());

        assert_eq!(load_eq_preset("Warm Simple").unwrap().eq_type, EqType::Simple);
        assert!(load_fx_preset("Warm Simple").is_err());

        let combo_eq = load_eq_preset("Combo").unwrap();
        assert_eq!(combo_eq.eq_type, EqType::Parametric);
        assert_eq!(combo_eq.preamp_db, -3.0);
        assert_eq!(load_fx_preset("Combo").unwrap().effects, vec![
            EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() }),
            EffectSpec::AudioUnit(eqx_dsp::AuSpec { enabled: true, name: String::new(), subtype: "rvb2".into(), manufacturer: "appl".into(), params: Vec::new() }),
        ]);

        assert!(load_eq_preset("Wide Only").is_err());
        assert_eq!(load_fx_preset("Wide Only").unwrap().effects.len(), 1);

        // Old migrated files moved to legacy-backup, invalid file untouched.
        for name in ["My G15.json", "Warm Simple.json", "Combo.json", "Wide Only.json"] {
            assert!(!dir.join(name).exists(), "{name} should be moved to backup");
            assert!(dir.join("legacy-backup").join(name).exists(), "{name} should be backed up");
        }
        assert!(dir.join("Broken.json").exists());

        // Idempotent on second run.
        assert_eq!(migrate_legacy_presets(), MigrationReport::default());
    }

    #[test]
    fn old_preset_with_removed_effects_still_parses() {
        let s: EqSettings = serde_json::from_str(OLD_PRESET).unwrap();
        assert_eq!(s.bands.len(), 1);
        assert_eq!(s.preamp_db, -3.0);
        assert_eq!(s.effects, vec![
            EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() }),
            EffectSpec::AudioUnit(eqx_dsp::AuSpec { enabled: true, name: String::new(), subtype: "rvb2".into(), manufacturer: "appl".into(), params: Vec::new() }),
        ]);
    }

    #[test]
    fn old_files_with_removed_effects_are_not_quarantined() {
        let d = temp_dir("compat");
        for (name, text) in [("current.json", OLD_CURRENT), ("old.json", OLD_PRESET)] {
            let p = d.join(name);
            fs::write(&p, text).unwrap();
            let s = load_json::<EqSettings>(&p).unwrap();
            assert!(!s.bands.is_empty() && !s.effects.is_empty());
            assert!(p.exists());
            assert!(!d.join(format!("{name}.bad")).exists());
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[ignore = "reads the real ~/.config/eqx without modifying it"]
    fn real_config_files_parse() {
        let dir = config_dir();
        let current = dir.join("current.json");
        if current.exists() {
            let text = fs::read_to_string(&current).unwrap();
            let s: EqSettings = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", current.display()));
            println!("{}: ok, {} bands, preamp {} dB", current.display(), s.bands.len(), s.preamp_db);
        }
        for sub in ["eq", "fx"] {
            if let Ok(rd) = fs::read_dir(dir.join("presets").join(sub)) {
                for p in rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")) {
                    let text = fs::read_to_string(&p).unwrap();
                    if sub == "eq" {
                        let _: RawEqPreset = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    } else {
                        let _: FxPreset = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    }
                }
            }
        }
    }

    #[test]
    fn fx_import_export_roundtrip() {
        let _g = ConfigGuard::new("fx_impexp");
        let fx = load_fx_preset("Warm analog").unwrap();
        let json = export_fx_json(&fx).unwrap();
        let imported = import_fx_json("My Warm", &json, false).unwrap();
        assert_eq!(imported, fx);
        assert!(import_fx_json("My Warm", &json, false).is_err());
        assert!(import_fx_json("My Warm", &json, true).is_ok());
    }

    #[test]
    fn adapted_graphic_preset_matches_until_edited() {
        let warm = load_eq_preset("Warm").unwrap();
        for target in [EqType::Graphic15, EqType::Graphic31] {
            let mut model = crate::eqmodel::EqModel::default();
            model.switch(target);
            model.load_eq_preset(warm.eq_type, warm.bands.clone(), warm.preamp_db, warm.auto_preamp);
            assert_eq!(model.active, target);
            assert!(warm.matches(&model), "{target:?} should match adapted Warm preset");

            let mut edited = model.bands().clone();
            edited[0].gain_db += 0.5;
            model.edit(edited);
            assert!(!warm.matches(&model), "{target:?} should report edited after tweak");
        }
    }

    #[test]
    fn ir_import_list_and_delete_works_and_rejects_traversal() {
        let _g = ConfigGuard::new("irs");
        let wav = eqx_dsp::convolver::encode_wav_f32(&[[0.5, 0.5]; 64], 48_000);
        assert!(import_ir_bytes("../bad.wav", &wav, false).is_err());
        assert!(import_ir_bytes("bad.txt", &wav, false).is_err());
        let name = import_ir_bytes("Room.wav", &wav, false).unwrap();
        assert_eq!(name, "Room.wav");
        assert!(import_ir_bytes("Room.wav", &wav, false).is_err());
        assert!(import_ir_bytes("Room.wav", &wav, true).is_ok());
        assert_eq!(list_irs(), vec!["Room.wav".to_string()]);
        assert!(delete_ir("../Room.wav").is_err());
        delete_ir("Room.wav").unwrap();
        assert!(list_irs().is_empty());
    }
}
