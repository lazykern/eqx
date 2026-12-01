use std::fs;
use std::path::PathBuf;

use eqx_dsp::{BandParams, BassParams, CompressorParams, CrossfeedParams, EffectSpec, EqSettings, FilterType, RoomParams, WidenerParams, ROOM_PRESETS};

use crate::proto::config_dir;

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
    fs::create_dir_all(presets_dir()).map_err(|e| e.to_string())?;
    let mut clean = s.clone();
    clean.solo_band = None;
    clean.correction = None;
    let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    fs::write(presets_dir().join(format!("{name}.json")), text).map_err(|e| e.to_string())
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

pub fn load_device_profiles() -> std::collections::BTreeMap<String, String> {
    fs::read_to_string(config_dir().join("device_profiles.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_device_profiles(m: &std::collections::BTreeMap<String, String>) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(t) = serde_json::to_string_pretty(m) {
        let _ = fs::write(config_dir().join("device_profiles.json"), t);
    }
}

pub fn load_corrections() -> std::collections::BTreeMap<String, eqx_dsp::Correction> {
    fs::read_to_string(config_dir().join("corrections.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn load_library() -> std::collections::BTreeMap<String, eqx_dsp::Correction> {
    fs::read_to_string(config_dir().join("correction_library.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_library(m: &std::collections::BTreeMap<String, eqx_dsp::Correction>) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(t) = serde_json::to_string_pretty(m) {
        let _ = fs::write(config_dir().join("correction_library.json"), t);
    }
}

pub fn save_corrections(m: &std::collections::BTreeMap<String, eqx_dsp::Correction>) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(t) = serde_json::to_string_pretty(m) {
        let _ = fs::write(config_dir().join("corrections.json"), t);
    }
}

pub fn load_current() -> EqSettings {
    fs::read_to_string(config_dir().join("current.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(graphic_10_flat)
}

pub fn save_current(s: &EqSettings) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = fs::write(config_dir().join("current.json"), t);
    }
}

fn band(kind: FilterType, freq: f64, gain: f64, q: f64) -> BandParams {
    BandParams::new(kind, freq, gain, q)
}

pub fn builtin() -> Vec<(&'static str, EqSettings)> {
    let graphic = |gains: [f64; 10], preamp: f64| {
        let mut s = graphic_10_flat();
        for (b, g) in s.bands.iter_mut().zip(gains) {
            b.gain_db = g;
        }
        s.preamp_db = preamp;
        s
    };
    vec![
        ("Flat", graphic_10_flat()),
        (
            "Basic - bass mids treble",
            EqSettings { bands: vec![band(FilterType::LowShelf, 100.0, 0.0, 0.71), band(FilterType::Peak, 1000.0, 0.0, 0.71), band(FilterType::HighShelf, 8000.0, 0.0, 0.71)], ..Default::default() },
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
        (
            "Spatial - widen and room",
            EqSettings {
                effects: vec![EffectSpec::Widener(WidenerParams { width: 1.3, ..Default::default() }), EffectSpec::Room(RoomParams { mix: 0.18, ..ROOM_PRESETS[1].1 })],
                ..graphic_10_flat()
            },
        ),
        (
            "Headphones - room",
            EqSettings {
                effects: vec![EffectSpec::Crossfeed(Default::default()), EffectSpec::Room(RoomParams { mix: 0.15, ..ROOM_PRESETS[1].1 })],
                ..Default::default()
            },
        ),
    ]
}

pub fn load_apps() -> std::collections::BTreeMap<String, f64> {
    fs::read_to_string(config_dir().join("apps.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_apps(m: &std::collections::BTreeMap<String, f64>) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(t) = serde_json::to_string_pretty(m) {
        let _ = fs::write(config_dir().join("apps.json"), t);
    }
}

pub fn graphic_10_flat() -> EqSettings {
    let freqs = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
    EqSettings { bands: freqs.iter().map(|f| BandParams::new(FilterType::Peak, *f, 0.0, 1.41)).collect(), ..Default::default() }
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
}
