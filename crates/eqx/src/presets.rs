use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde::de::DeserializeOwned;

use eqx_dsp::{BandParams, BandRole, BassParams, CompressorParams, CrossfeedParams, EffectSpec, EqSettings, FilterType, WidenerParams};

use crate::proto::config_dir;
use eqx_dsp::graphic::{GRAPHIC_10_FREQS, GRAPHIC_10_Q};

fn presets_dir() -> PathBuf {
    config_dir().join("presets")
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ')
}

pub fn list() -> Vec<String> {
    let mut v: Vec<String> = builtin().into_iter().map(|(n, _)| n.to_string()).collect();
    let user: Vec<String> = fs::read_dir(presets_dir())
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

pub fn load(name: &str) -> Result<EqSettings, String> {
    if !valid_name(name) {
        return Err("invalid preset name".into());
    }
    let text = match fs::read_to_string(presets_dir().join(format!("{name}.json"))) {
        Ok(t) => t,
        Err(e) => {
            return builtin().into_iter().find(|(n, _)| *n == name).map(|(_, s)| s).ok_or_else(|| format!("preset {name}: {e}"));
        }
    };
    serde_json::from_str(&text).map_err(|e| format!("preset {name}: {e}"))
}

pub fn save(name: &str, s: &EqSettings) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    let mut clean = s.clone();
    clean.solo_band = None;
    clean.correction = None;
    save_json(&presets_dir().join(format!("{name}.json")), &clean)
}

/// True for a saved or built-in preset of this name, ignoring case like the file system does.
pub fn exists(name: &str) -> bool {
    presets_dir().join(format!("{name}.json")).exists() || list().iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Parses an Equalizer APO config or ParametricEQ.txt and saves it as a sound preset.
pub fn import_apo(name: &str, text: &str, overwrite: bool) -> Result<(EqSettings, Vec<String>), String> {
    if !valid_name(name) {
        return Err("invalid preset name (letters, digits, space, - _ only)".into());
    }
    if !overwrite && exists(name) {
        return Err(format!("preset {name:?} already exists"));
    }
    let (s, warnings) = crate::apo::parse(text)?.into_settings(&EqSettings::default());
    save(name, &s)?;
    Ok((s, warnings))
}

pub fn delete(name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid preset name".into());
    }
    let path = presets_dir().join(format!("{name}.json"));
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())
    } else if builtin().iter().any(|(n, _)| *n == name) {
        Err(format!("cannot delete built-in preset {name:?}"))
    } else {
        Err(format!("preset {name:?} not found"))
    }
}

pub fn load_device_profiles() -> BTreeMap<String, String> {
    load_json(&config_dir().join("device_profiles.json")).unwrap_or_default()
}

pub fn save_device_profiles(m: &BTreeMap<String, String>) {
    persist(&config_dir().join("device_profiles.json"), m);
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

pub fn save_current_preset(name: &str) {
    if let Err(e) = write_atomic(&config_dir().join("current_preset"), name.as_bytes()) {
        eprintln!("cannot save current_preset: {e}");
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

fn save_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())
}

fn persist<T: Serialize + ?Sized>(path: &Path, value: &T) {
    if let Err(e) = save_json(path, value) {
        eprintln!("cannot save {}: {e}", path.display());
    }
}

fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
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

fn role(role: BandRole, b: BandParams) -> BandParams {
    BandParams { role, ..b }
}

pub fn builtin() -> Vec<(&'static str, EqSettings)> {
    let graphic = |gains: [f64; 10], preamp: f64| {
        let mut s = graphic_10_flat();
        for (b, g) in s.bands.iter_mut().zip(gains) {
            b.gain_db = g;
        }
        s.preamp_db = preamp;
        s.graphic_compensation = false;
        s
    };
    vec![
        ("Flat", graphic_10_flat()),
        (
            "Basic - bass mids treble",
            EqSettings { bands: vec![role(BandRole::Bass, band(FilterType::LowShelf, 100.0, 0.0, 0.71)), role(BandRole::Mid, band(FilterType::Peak, 1000.0, 0.0, 0.71)), role(BandRole::Treble, band(FilterType::HighShelf, 8000.0, 0.0, 0.71))], ..Default::default() },
        ),
        ("Bass boost", graphic([6.0, 5.5, 4.5, 2.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], -6.0)),
        ("Treble boost", graphic([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.5, 5.0, 5.5], -5.0)),
        ("Vocal", graphic([-3.0, -2.0, -1.0, 0.0, 1.0, 2.5, 4.0, 3.0, 0.0, -1.0], -4.0)),
        ("Loudness", graphic([6.0, 5.0, 3.0, 0.0, -1.0, -1.0, 0.0, 2.0, 4.0, 5.0], -6.0)),
        (
            "Laptop speakers",
            EqSettings {
                bands: vec![band(FilterType::HighPass, 110.0, 0.0, 0.71), band(FilterType::Peak, 3500.0, 2.0, 1.0)],
                effects: vec![EffectSpec::BassEnhancer(BassParams { freq: 110.0, amount: 0.6, ..Default::default() }), EffectSpec::Compressor(Default::default())],
                ..Default::default()
            },
        ),
        (
            "Headphones - crossfeed",
            EqSettings { effects: vec![EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() })], ..Default::default() },
        ),
        ("V-shape", graphic([5.0, 4.0, 2.0, -1.0, -3.0, -2.0, 0.0, 3.0, 4.5, 5.0], -6.0)),
        ("Warm", graphic([3.0, 3.0, 2.0, 1.0, 0.0, -0.5, -1.5, -2.5, -3.5, -4.0], -3.5)),
        ("Electronic", graphic([5.0, 4.5, 2.0, 0.0, -2.0, 0.0, 1.0, 3.0, 4.0, 4.5], -5.5)),
        ("Acoustic", graphic([3.0, 2.5, 1.5, 1.0, 1.5, 1.5, 2.5, 3.0, 3.0, 2.0], -3.5)),
        (
            "Podcast - speech",
            EqSettings {
                bands: vec![band(FilterType::HighPass, 80.0, 0.0, 0.71), band(FilterType::Peak, 200.0, -2.0, 1.0), band(FilterType::Peak, 3000.0, 3.0, 1.0), band(FilterType::HighShelf, 9000.0, -2.0, 0.71)],
                effects: vec![EffectSpec::Compressor(CompressorParams { threshold_db: -24.0, ratio: 3.0, makeup_db: 3.0, ..Default::default() })],
                ..Default::default()
            },
        ),
        (
            "Night - quiet loud parts",
            EqSettings { effects: vec![EffectSpec::Compressor(CompressorParams { threshold_db: -30.0, ratio: 4.0, makeup_db: 6.0, ..Default::default() })], ..Default::default() },
        ),
        (
            "Bass enhancer",
            EqSettings { preamp_db: -1.0, effects: vec![EffectSpec::BassEnhancer(BassParams { freq: 80.0, amount: 0.6, ..Default::default() })], ..graphic_10_flat() },
        ),
        (
            "Bass boost with enhancer",
            EqSettings {
                effects: vec![EffectSpec::BassEnhancer(BassParams { freq: 90.0, amount: 0.5, ..Default::default() })],
                ..graphic([4.0, 3.5, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], -4.5)
            },
        ),
        (
            "Spatial - widen",
            EqSettings { effects: vec![EffectSpec::Widener(WidenerParams { width: 1.4, ..Default::default() })], ..graphic_10_flat() },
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

    #[test]
    fn basic_preset_bands_are_the_tone_bands() {
        let (_, s) = builtin().into_iter().find(|(n, _)| *n == "Basic - bass mids treble").unwrap();
        let roles: Vec<_> = s.bands.iter().map(|b| (b.role, b.kind, b.freq, b.gain_db, b.q)).collect();
        assert_eq!(
            roles,
            vec![
                (BandRole::Bass, FilterType::LowShelf, 100.0, 0.0, 0.71),
                (BandRole::Mid, FilterType::Peak, 1000.0, 0.0, 0.71),
                (BandRole::Treble, FilterType::HighShelf, 8000.0, 0.0, 0.71),
            ]
        );
    }

    #[test]
    fn builtin_presets_are_valid_unique_and_loadable() {
        let b = builtin();
        let mut names: Vec<&str> = b.iter().map(|(n, _)| *n).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), b.len());
        for (name, s) in &b {
            assert!(valid_name(name), "{name}");
            assert_eq!(&sanitize(s.clone()).bands, &s.bands, "{name} has out-of-range values");
            let mut chain = eqx_dsp::Chain::new(48_000.0);
            chain.apply(s);
            let mut buf: Vec<f32> = (0..4800).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
            chain.process_interleaved(&mut buf);
            assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name}");
            assert!(list().contains(&name.to_string()));
        }
        assert!(load("Bass boost").unwrap().preamp_db < 0.0);
    }

    #[test]
    fn preset_names_reject_path_tricks() {
        assert!(!valid_name("../evil"));
        assert!(!valid_name(""));
        assert!(!valid_name("a/b"));
        assert!(valid_name("Bass boost_2"));
        assert!(load("../../etc/passwd").is_err());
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
        assert_eq!(s.effects, vec![known_compressor()]);
    }

    #[test]
    fn graphic_compensation_defaults() {
        assert!(graphic_10_flat().graphic_compensation, "new graphic sounds get accurate sliders");
        let tuned: Vec<&str> = builtin().into_iter().filter(|(_, s)| s.graphic_compensation && s.bands.iter().any(|b| b.gain_db != 0.0)).map(|(n, _)| n).collect();
        assert!(tuned.is_empty(), "built-in curves keep the sound they were tuned with: {tuned:?}");
        let old: EqSettings = serde_json::from_str(OLD_PRESET).unwrap();
        assert!(!old.graphic_compensation, "saved files from before keep their sound");
        let back: EqSettings = serde_json::from_str(&serde_json::to_string(&graphic_10_flat()).unwrap()).unwrap();
        assert!(back.graphic_compensation);
    }

    #[test]
    fn old_preset_with_removed_effects_still_parses() {
        let s: EqSettings = serde_json::from_str(OLD_PRESET).unwrap();
        assert_eq!(s.bands.len(), 1);
        assert_eq!(s.preamp_db, -3.0);
        assert_eq!(s.effects, vec![EffectSpec::Crossfeed(CrossfeedParams { level_db: -6.0, cutoff: 700.0, ..Default::default() })]);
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
        let mut files = vec![dir.join("current.json")];
        if let Ok(rd) = fs::read_dir(dir.join("presets")) {
            files.extend(rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")));
        }
        for p in files.iter().filter(|p| p.exists()) {
            let text = fs::read_to_string(p).unwrap();
            let s: EqSettings = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let raw: serde_json::Value = serde_json::from_str(&text).unwrap();
            let raw_effects = raw.get("effects").and_then(|v| v.as_array()).map_or(0, |a| a.len());
            println!("{}: ok, {} bands, preamp {} dB, {}/{} effects kept", p.display(), s.bands.len(), s.preamp_db, s.effects.len(), raw_effects);
        }
    }
}
