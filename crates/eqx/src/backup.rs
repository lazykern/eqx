use std::collections::BTreeMap;
use std::fs;

use eqx_dsp::Correction;
use serde::{Deserialize, Serialize};

use crate::presets::{
    self, EqPreset, FxPreset, load_corrections, load_device_fx_profiles, load_device_profiles, load_library, save_corrections,
    save_device_fx_profiles, save_device_profiles, save_eq_preset, save_fx_preset, save_json, save_library,
};
use crate::proto::config_dir;

pub const BACKUP_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct BackupBundle {
    pub version: u32,
    pub eq_presets: BTreeMap<String, EqPreset>,
    pub fx_presets: BTreeMap<String, FxPreset>,
    pub corrections: BTreeMap<String, Correction>,
    pub correction_library: BTreeMap<String, Correction>,
    pub device_profiles: BTreeMap<String, String>,
    pub device_fx_profiles: BTreeMap<String, String>,
    pub apps: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daemon: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub irs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupSummary {
    pub eq_presets: usize,
    pub fx_presets: usize,
    pub corrections: usize,
    pub library_corrections: usize,
    pub irs: usize,
    pub skipped: usize,
}

impl std::fmt::Display for BackupSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "imported {} EQ presets, {} FX presets, {} output corrections, {} saved headphones, {} IRs ({} skipped)",
            self.eq_presets, self.fx_presets, self.corrections, self.library_corrections, self.irs, self.skipped
        )
    }
}

pub fn export_backup(include_irs: bool) -> Result<String, String> {
    let mut bundle = BackupBundle {
        version: BACKUP_VERSION,
        corrections: load_corrections(),
        correction_library: load_library(),
        device_profiles: load_device_profiles(),
        device_fx_profiles: load_device_fx_profiles(),
        apps: presets::load_apps(),
        daemon: presets::load_json::<serde_json::Value>(&config_dir().join("daemon.json")),
        ..Default::default()
    };

    for name in presets::list_user_eq() {
        if let Ok(p) = presets::load_eq_preset(&name) {
            bundle.eq_presets.insert(name, p);
        }
    }
    for name in presets::list_user_fx() {
        if let Ok(p) = presets::load_fx_preset(&name) {
            bundle.fx_presets.insert(name, p);
        }
    }
    if include_irs {
        let dir = presets::irs_dir();
        for name in presets::list_irs() {
            if let Ok(bytes) = fs::read(dir.join(&name)) {
                bundle.irs.insert(name, b64_encode(&bytes));
            }
        }
    }

    serde_json::to_string_pretty(&bundle).map_err(|e| format!("serialize backup: {e}"))
}

pub fn import_backup(json: &str, overwrite: bool) -> Result<BackupSummary, String> {
    let bundle: BackupBundle = serde_json::from_str(json).map_err(|e| format!("invalid backup JSON: {e}"))?;
    if bundle.version != BACKUP_VERSION {
        return Err(format!("unsupported backup version {} (expected {BACKUP_VERSION})", bundle.version));
    }

    let mut sum = BackupSummary::default();

    for (name, preset) in bundle.eq_presets {
        if !presets::valid_name(&name) {
            sum.skipped += 1;
            continue;
        }
        if !overwrite && presets::exists_eq(&name) {
            sum.skipped += 1;
            continue;
        }
        save_eq_preset(&name, &preset)?;
        sum.eq_presets += 1;
    }

    for (name, preset) in bundle.fx_presets {
        if !presets::valid_name(&name) {
            sum.skipped += 1;
            continue;
        }
        if !overwrite && presets::exists_fx(&name) {
            sum.skipped += 1;
            continue;
        }
        save_fx_preset(&name, &preset)?;
        sum.fx_presets += 1;
    }

    for (name, encoded) in bundle.irs {
        let Ok(bytes) = b64_decode(&encoded) else {
            sum.skipped += 1;
            continue;
        };
        match presets::import_ir_bytes(&name, &bytes, overwrite) {
            Ok(_) => sum.irs += 1,
            Err(_) => sum.skipped += 1,
        }
    }

    let mut cur_corr = load_corrections();
    for (uid, corr) in bundle.corrections {
        if overwrite || !cur_corr.contains_key(&uid) {
            cur_corr.insert(uid, corr);
            sum.corrections += 1;
        } else {
            sum.skipped += 1;
        }
    }
    save_corrections(&cur_corr);

    let mut cur_lib = load_library();
    for (name, corr) in bundle.correction_library {
        if overwrite || !cur_lib.contains_key(&name) {
            cur_lib.insert(name, corr);
            sum.library_corrections += 1;
        } else {
            sum.skipped += 1;
        }
    }
    save_library(&cur_lib);

    merge_string_map(load_device_profiles(), bundle.device_profiles, overwrite, save_device_profiles);
    merge_string_map(load_device_fx_profiles(), bundle.device_fx_profiles, overwrite, save_device_fx_profiles);

    let mut apps = presets::load_apps();
    for (k, v) in bundle.apps {
        if overwrite || !apps.contains_key(&k) {
            apps.insert(k, v.clamp(0.0, 2.0));
        }
    }
    presets::save_apps(&apps);

    if let Some(daemon_val) = bundle.daemon
        && daemon_val.is_object()
    {
        let daemon_path = config_dir().join("daemon.json");
        if overwrite || !daemon_path.exists() {
            save_json(&daemon_path, &daemon_val)?;
        }
    }

    Ok(sum)
}

fn merge_string_map(
    mut current: BTreeMap<String, String>,
    incoming: BTreeMap<String, String>,
    overwrite: bool,
    save: fn(&BTreeMap<String, String>),
) {
    for (k, v) in incoming {
        if overwrite || !current.contains_key(&k) {
            current.insert(k, v);
        }
    }
    save(&current);
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { B64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64_ALPHABET[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn b64_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a' + 26) as u32),
        b'0'..=b'9' => Some((b - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let a = b64_val(chunk[0]).ok_or("invalid base64 byte")?;
        let b = b64_val(chunk[1]).ok_or("invalid base64 byte")?;
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        let c = if c_pad { 0 } else { b64_val(chunk[2]).ok_or("invalid base64 byte")? };
        let d = if d_pad { 0 } else { b64_val(chunk[3]).ok_or("invalid base64 byte")? };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !c_pad {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !d_pad {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eqmodel::EqType;
    use eqx_dsp::{BandParams, EffectSpec, FilterType, WidenerParams};
    use std::path::PathBuf;

    struct ConfigGuard(PathBuf);
    impl ConfigGuard {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("eqx-backup-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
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
    fn backup_export_and_import_roundtrip() {
        let g1 = ConfigGuard::new("export");
        let eq = EqPreset { eq_type: EqType::Parametric, bands: vec![BandParams::new(FilterType::Peak, 1000.0, 2.5, 1.0)], preamp_db: -2.5, auto_preamp: false };
        save_eq_preset("My EQ", &eq).unwrap();
        let fx = FxPreset { effects: vec![EffectSpec::Widener(WidenerParams { width: 1.4, ..Default::default() })] };
        save_fx_preset("My FX", &fx).unwrap();
        let wav = eqx_dsp::convolver::encode_wav_f32(&[[0.5, 0.5]; 64], 48_000);
        presets::import_ir_bytes("Hall.wav", &wav, true).unwrap();
        let mut lib = BTreeMap::new();
        lib.insert("HD 650".into(), Correction { name: "HD 650".into(), preamp_db: -6.0, ..Default::default() });
        save_library(&lib);

        let json = export_backup(true).unwrap();
        drop(g1);

        let _g2 = ConfigGuard::new("import");
        let sum = import_backup(&json, false).unwrap();
        assert_eq!(sum.eq_presets, 1);
        assert_eq!(sum.fx_presets, 1);
        assert_eq!(sum.library_corrections, 1);
        assert_eq!(sum.irs, 1);
        assert_eq!(presets::load_eq_preset("My EQ").unwrap(), eq);
        assert_eq!(presets::load_fx_preset("My FX").unwrap(), fx);
        assert_eq!(presets::list_irs(), vec!["Hall.wav".to_string()]);
        assert!(load_library().contains_key("HD 650"));

        // Second import without overwrite skips existing entries
        let sum2 = import_backup(&json, false).unwrap();
        assert_eq!(sum2.eq_presets, 0);
        assert!(sum2.skipped >= 4);
    }
}
