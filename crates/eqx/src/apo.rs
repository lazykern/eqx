use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{FRAC_1_SQRT_2, LN_2};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use eqx_dsp::{BandParams, ChannelMode, Coeffs, ConvolverParams, Correction, EffectSpec, EqSettings, FilterType, MAX_BANDS, MAX_CORRECTION_BANDS, MAX_EFFECTS};

use crate::presets;

const MAX_INCLUDE_DEPTH: usize = 8;

const NOTCH_DEFAULT_Q: f64 = 30.0;
const SHELF_DEFAULT_S: f64 = 0.9;
const GRAPHIC_MAX_BANDS: usize = 31;
const FIT_RATE: f64 = 48_000.0;
const GRAPHIC_FIT_TOP: f64 = 16_000.0;
const GRAPHIC_FIT_RATES: [f64; 3] = [44_100.0, 48_000.0, 96_000.0];

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Config {
    pub preamp_db: f64,
    pub bands: Vec<BandParams>,
    pub convolutions: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn parse(text: &str) -> Result<Config, String> {
    parse_with_base_dir(text, None)
}

pub fn parse_with_base_dir(text: &str, base_dir: Option<&Path>) -> Result<Config, String> {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<plist") {
        return parse_aupreset_xml(trimmed);
    }
    if looks_like_peace(trimmed) {
        return parse_peace(trimmed);
    }
    let mut visited = HashSet::new();
    let mut cfg = Config::default();
    parse_apo_inner(text, base_dir, 0, &mut visited, &mut cfg)?;
    if cfg.bands.is_empty() && cfg.convolutions.is_empty() {
        let mut msg = "no filters found; expected an Equalizer APO config or AutoEq ParametricEQ.txt".to_string();
        if !cfg.warnings.is_empty() {
            let shown: Vec<&str> = cfg.warnings.iter().take(3).map(String::as_str).collect();
            msg.push_str(&format!(" ({})", shown.join("; ")));
        }
        return Err(msg);
    }
    Ok(cfg)
}

fn is_rew_or_spinorama_header(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower == "filter settings file"
        || lower == "no measurement"
        || lower.starts_with("dated:")
        || lower.starts_with("notes:")
        || lower.starts_with("equaliser:")
        || lower.starts_with("equalizer:")
        || lower.starts_with("eq for ")
        || lower.starts_with("preference score ")
        || lower.starts_with("generated from ")
}

fn parse_apo_inner(text: &str, base_dir: Option<&Path>, depth: usize, visited: &mut HashSet<PathBuf>, cfg: &mut Config) -> Result<(), String> {
    let mut channel = ChannelMode::Stereo;
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || is_rew_or_spinorama_header(line) {
            continue;
        }
        let Some((cmd, params)) = line.split_once(':') else {
            cfg.warnings.push(format!("line {n}: not an Equalizer APO command, ignored"));
            continue;
        };
        let cmd = cmd.trim();
        let params = params.trim();
        let lower = cmd.to_ascii_lowercase();
        if params.contains('`') {
            cfg.warnings.push(format!("line {n}: inline expressions are not supported, {cmd} ignored"));
            continue;
        }
        if lower.starts_with("filter") {
            match parse_filter(params) {
                Ok(Some(mut b)) => {
                    b.channel = channel;
                    cfg.bands.push(b);
                }
                Ok(None) => {}
                Err(e) => cfg.warnings.push(format!("line {n}: {e}, filter ignored")),
            }
            continue;
        }
        match lower.as_str() {
            "preamp" => {
                cfg.preamp_db += parse_preamp(params)?;
                if channel != ChannelMode::Stereo {
                    cfg.warnings.push(format!("line {n}: eqx has one preamp for both channels, this preamp applies to both"));
                }
            }
            "graphiceq" => match parse_graphic(params) {
                Ok(points) => {
                    let mut bands = graphic_to_peaks(&points);
                    for b in &mut bands {
                        b.channel = channel;
                    }
                    let mut msg = format!("line {n}: GraphicEQ with {} points approximated by {} peak filters", points.len(), bands.len());
                    if points[points.len() - 1].0 > GRAPHIC_FIT_TOP {
                        msg.push_str(&format!(" up to {GRAPHIC_FIT_TOP} Hz"));
                    }
                    cfg.warnings.push(msg);
                    cfg.bands.extend(bands);
                }
                Err(e) => cfg.warnings.push(format!("line {n}: {e}, GraphicEQ ignored")),
            },
            "channel" => {
                let (c, ok) = parse_channel(params);
                channel = c;
                if !ok {
                    cfg.warnings.push(format!("line {n}: Channel {params} is not supported, the filters after it apply to both channels"));
                }
            }
            "convolution" => {
                if params.is_empty() {
                    cfg.warnings.push(format!("line {n}: Convolution is missing an IR path"));
                } else {
                    cfg.convolutions.push(params.to_string());
                }
            }
            "include" => {
                let Some(dir) = base_dir else {
                    cfg.warnings.push(format!("line {n}: Include is not supported without a file path"));
                    continue;
                };
                if params.is_empty() {
                    cfg.warnings.push(format!("line {n}: Include is missing a path"));
                    continue;
                }
                if depth >= MAX_INCLUDE_DEPTH {
                    cfg.warnings.push(format!("line {n}: Include depth limit ({MAX_INCLUDE_DEPTH}) reached for {params}"));
                    continue;
                }
                let raw_path = Path::new(params.trim_matches('"'));
                let target = if raw_path.is_absolute() { raw_path.to_path_buf() } else { dir.join(raw_path) };
                let Ok(canon) = std::fs::canonicalize(&target) else {
                    cfg.warnings.push(format!("line {n}: could not open included file {}", target.display()));
                    continue;
                };
                if !visited.insert(canon.clone()) {
                    cfg.warnings.push(format!("line {n}: cyclic Include {} skipped", target.display()));
                    continue;
                }
                match std::fs::read_to_string(&canon) {
                    Ok(inc_text) => {
                        parse_apo_inner(&inc_text, canon.parent(), depth + 1, visited, cfg)?;
                    }
                    Err(e) => cfg.warnings.push(format!("line {n}: failed to read {}: {e}", target.display())),
                }
            }
            "device" | "stage" | "if" | "elseif" | "else" | "endif" => {
                cfg.warnings.push(format!("line {n}: {cmd} is not supported, the filters after it are imported unconditionally"));
            }
            _ => cfg.warnings.push(format!("line {n}: {cmd} is not supported")),
        }
    }
    Ok(())
}

fn looks_like_peace(text: &str) -> bool {
    let has_section = text.lines().any(|l| matches!(l.trim(), "[General]" | "[Filter]" | "[Sliders]"));
    let has_peace_key = text.lines().any(|l| {
        let t = l.trim();
        t.starts_with("PreAmp=") || t.starts_with("Frequency1=") || t.starts_with("Gain1=")
    });
    has_section && has_peace_key
}

fn parse_peace_filter_type(raw: &str) -> FilterType {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "lp" | "lpq" | "lowpass" | "low pass" => FilterType::LowPass,
        "2" | "hp" | "hpq" | "highpass" | "high pass" => FilterType::HighPass,
        "3" | "bp" | "bandpass" | "band pass" => FilterType::BandPass,
        "4" | "ls" | "lsc" | "lowshelf" | "low shelf" => FilterType::LowShelf,
        "5" | "hs" | "hsc" | "highshelf" | "high shelf" => FilterType::HighShelf,
        "6" | "no" | "notch" => FilterType::Notch,
        "7" | "ap" | "allpass" | "all pass" => FilterType::AllPass,
        _ => FilterType::Peak,
    }
}

fn parse_peace(text: &str) -> Result<Config, String> {
    #[derive(Default)]
    struct PeaceBand {
        freq: Option<f64>,
        gain: Option<f64>,
        q: Option<f64>,
        kind: Option<FilterType>,
        enabled: Option<bool>,
    }
    let mut cfg = Config::default();
    let mut section = String::new();
    let mut map: BTreeMap<usize, PeaceBand> = BTreeMap::new();

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim();
        let val = v.trim();
        if section == "general" && key.eq_ignore_ascii_case("PreAmp") {
            if let Some(p) = num(&val.replace(',', ".")) {
                cfg.preamp_db = p;
            }
            continue;
        }
        if section == "general" && key.eq_ignore_ascii_case("Convolution") && !val.is_empty() {
            cfg.convolutions.push(val.to_string());
            continue;
        }
        if let Some((prefix, idx_str)) = split_key_index(key)
            && let Ok(idx) = idx_str.parse::<usize>()
        {
            let entry = map.entry(idx).or_default();
            match prefix.to_ascii_lowercase().as_str() {
                "frequency" | "freq" => entry.freq = num(&val.replace(',', ".")),
                "gain" => entry.gain = num(&val.replace(',', ".")),
                "quality" | "q" => entry.q = num(&val.replace(',', ".")),
                "filtertype" | "filter" | "type" => entry.kind = Some(parse_peace_filter_type(val)),
                "active" | "enabled" => entry.enabled = Some(val != "0" && !val.eq_ignore_ascii_case("false")),
                _ => {}
            }
        }
    }

    for (_idx, pb) in map {
        let Some(freq) = pb.freq.filter(|f| *f > 0.0) else { continue };
        let kind = pb.kind.unwrap_or(FilterType::Peak);
        let gain = pb.gain.unwrap_or(0.0);
        let q = pb.q.filter(|q| *q > 0.0).unwrap_or(1.414);
        let enabled = pb.enabled.unwrap_or(gain != 0.0 || !matches!(kind, FilterType::Peak | FilterType::LowShelf | FilterType::HighShelf));
        if !enabled && gain == 0.0 {
            continue;
        }
        let mut b = BandParams::new(kind, freq, gain, q);
        b.enabled = enabled;
        cfg.bands.push(b);
    }
    if cfg.bands.is_empty() && cfg.convolutions.is_empty() {
        return Err("no EQ bands found in Peace preset".into());
    }
    Ok(cfg)
}

fn split_key_index(k: &str) -> Option<(&str, &str)> {
    let pos = k.rfind(|c: char| !c.is_ascii_digit())? + 1;
    (pos < k.len()).then(|| (&k[..pos], &k[pos..]))
}

fn extract_xml_tag_value<'a>(chunk: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("<key>{key}</key>");
    let pos = chunk.find(&needle)?;
    let rest = chunk[pos + needle.len()..].trim_start();
    if let Some(after) = rest.strip_prefix("<real>") {
        return after.split("</real>").next();
    }
    if let Some(after) = rest.strip_prefix("<integer>") {
        return after.split("</integer>").next();
    }
    if let Some(after) = rest.strip_prefix("<string>") {
        return after.split("</string>").next();
    }
    if rest.starts_with("<true/>") {
        return Some("true");
    }
    if rest.starts_with("<false/>") {
        return Some("false");
    }
    None
}

fn parse_aupreset_xml(text: &str) -> Result<Config, String> {
    let mut cfg = Config::default();
    for part in text.split("<dict>").skip(1) {
        let block = part.split("</dict>").next().unwrap_or("");
        let freq = extract_xml_tag_value(block, "frequency")
            .or_else(|| extract_xml_tag_value(block, "Frequency"))
            .and_then(num);
        let gain = extract_xml_tag_value(block, "gain")
            .or_else(|| extract_xml_tag_value(block, "Gain"))
            .and_then(num);
        if let (Some(freq), Some(gain)) = (freq, gain)
            && freq > 0.0
        {
            let q = extract_xml_tag_value(block, "q")
                .or_else(|| extract_xml_tag_value(block, "Q"))
                .or_else(|| extract_xml_tag_value(block, "bandwidth"))
                .and_then(num)
                .filter(|q| *q > 0.0)
                .unwrap_or(1.0);
            let kind = match extract_xml_tag_value(block, "type").or_else(|| extract_xml_tag_value(block, "Type")).unwrap_or("") {
                "lowshelf" | "LowShelf" | "4" => FilterType::LowShelf,
                "highshelf" | "HighShelf" | "5" => FilterType::HighShelf,
                "lowpass" | "LowPass" | "1" => FilterType::LowPass,
                "highpass" | "HighPass" | "2" => FilterType::HighPass,
                _ => FilterType::Peak,
            };
            let enabled = extract_xml_tag_value(block, "enabled").map(|v| v != "false" && v != "0").unwrap_or(true);
            let mut b = BandParams::new(kind, freq, gain, q);
            b.enabled = enabled;
            cfg.bands.push(b);
        }
    }
    if !cfg.bands.is_empty() {
        return Ok(cfg);
    }
    if text.contains("<key>data</key>") && text.contains("<data>") {
        return Err("macOS .aupreset contains an opaque binary AudioUnit state blob; export as ParametricEQ.txt or Equalizer APO format instead".into());
    }
    Err("no readable EQ bands found in .aupreset XML plist".into())
}

impl Config {
    pub fn into_settings(self, base: &EqSettings) -> (EqSettings, Vec<String>) {
        let mut warnings = self.warnings;
        if self.bands.len() > MAX_BANDS {
            warnings.push(format!("{} filters found, only the first {MAX_BANDS} are kept", self.bands.len()));
        }
        let mut effects = base.effects.clone();
        for ir_path in self.convolutions {
            if effects.len() < MAX_EFFECTS {
                effects.push(EffectSpec::Convolver(ConvolverParams { ir_path, ..Default::default() }));
            } else {
                warnings.push("effect chain full, extra Convolution ignored".into());
            }
        }
        let raw = EqSettings { bands: self.bands, preamp_db: self.preamp_db, auto_preamp: false, solo_band: None, graphic_compensation: false, effects, ..base.clone() };
        let s = presets::sanitize(raw.clone());
        warn_clamped(&raw.bands, &s.bands, raw.preamp_db, s.preamp_db, &mut warnings);
        (s, warnings)
    }

    pub fn into_correction(self, name: String) -> (Correction, Vec<String>) {
        let mut warnings = self.warnings;
        if self.bands.len() > MAX_CORRECTION_BANDS {
            warnings.push(format!("{} filters found, a correction keeps only the first {MAX_CORRECTION_BANDS}", self.bands.len()));
        }
        let raw = Correction { name, enabled: true, preamp_db: self.preamp_db, bands: self.bands, ..Default::default() };
        let s = presets::sanitize(EqSettings { correction: Some(raw.clone()), ..Default::default() });
        let c = s.correction.unwrap_or_default();
        warn_clamped(&raw.bands, &c.bands, raw.preamp_db, c.preamp_db, &mut warnings);
        (c, warnings)
    }
}

fn warn_clamped(before: &[BandParams], after: &[BandParams], pre_before: f64, pre_after: f64, warnings: &mut Vec<String>) {
    for (i, (a, b)) in before.iter().zip(after).enumerate() {
        if a != b {
            warnings.push(format!("filter {}: clamped to eqx limits (10 Hz..24 kHz, ±24 dB, Q 0.1..20)", i + 1));
        }
    }
    if pre_before != pre_after {
        warnings.push(format!("preamp {pre_before} dB clamped to {pre_after} dB"));
    }
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let cut = s.len().checked_sub(suffix.len())?;
    (s.is_char_boundary(cut) && s[cut..].eq_ignore_ascii_case(suffix)).then(|| &s[..cut])
}

fn parse_preamp(params: &str) -> Result<f64, String> {
    let v = strip_suffix_ci(params, "dB").unwrap_or(params).trim();
    v.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("bad preamp {params:?}"))
}

fn num(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_filter(params: &str) -> Result<Option<BandParams>, String> {
    let p = params.replace(',', ".");
    let toks: Vec<&str> = p.split_whitespace().collect();
    let enabled = match toks.first() {
        Some(t) if t.eq_ignore_ascii_case("ON") => true,
        Some(t) if t.eq_ignore_ascii_case("OFF") => false,
        _ => return Err("expected ON or OFF".into()),
    };
    let type_tok = *toks.get(1).ok_or("missing filter type")?;
    let ty = type_tok.to_ascii_uppercase();
    let kind = match ty.as_str() {
        "NONE" => return Ok(None),
        "PK" | "PEQ" | "MODAL" => FilterType::Peak,
        "LP" | "LPQ" => FilterType::LowPass,
        "HP" | "HPQ" => FilterType::HighPass,
        "BP" => FilterType::BandPass,
        "LS" | "LSC" => FilterType::LowShelf,
        "HS" | "HSC" => FilterType::HighShelf,
        "NO" => FilterType::Notch,
        "AP" => FilterType::AllPass,
        "IIR" => return Err("custom IIR coefficients are not supported".into()),
        _ => return Err(format!("filter type {type_tok} is not supported")),
    };
    let mut rest = &toks[2..];
    let mut slope = None;
    if let Some(t) = rest.first() {
        if let Some(v) = strip_suffix_ci(t, "dB").filter(|v| !v.is_empty()).and_then(num) {
            slope = Some(v);
            rest = &rest[1..];
        } else if let (Some(v), Some(unit)) = (num(t), rest.get(1))
            && unit.eq_ignore_ascii_case("dB")
        {
            slope = Some(v);
            rest = &rest[2..];
        }
    }
    let token = |key: &str, unit: &str| -> Result<Option<&str>, String> {
        let Some(i) = rest.iter().position(|t| t.eq_ignore_ascii_case(key)) else { return Ok(None) };
        let tok = rest.get(i + 1).ok_or_else(|| format!("missing {key} value"))?;
        Ok(Some(strip_suffix_ci(tok, unit).unwrap_or(tok)))
    };
    let value = |key: &str, unit: &str| -> Result<Option<f64>, String> {
        let Some(tok) = token(key, unit)? else { return Ok(None) };
        num(tok).map(Some).ok_or_else(|| format!("bad {key} value {tok:?}"))
    };
    let freq = value("Fc", "Hz")?.ok_or("missing Fc")?;
    let freq = match token("Fc", "Hz")? {
        Some(t) if t.len() >= 5 && !t.contains(['e', 'E']) && t.as_bytes()[t.len() - 4] == b'.' => freq * 1000.0,
        _ => freq,
    };
    if freq <= 0.0 {
        return Err(format!("bad Fc value {freq}"));
    }
    let gain = value("Gain", "dB")?;
    let q = value("Q", "")?.filter(|q| *q != 0.0);
    let bw = match rest.iter().position(|t| t.eq_ignore_ascii_case("BW")) {
        Some(i) if rest.get(i + 1).is_some_and(|t| t.eq_ignore_ascii_case("Oct")) => {
            let tok = rest.get(i + 2).ok_or("missing BW Oct value")?;
            Some(num(tok).filter(|v| *v > 0.0).ok_or_else(|| format!("bad BW Oct value {tok:?}"))?)
        }
        Some(_) => return Err("expected BW Oct".into()),
        None => None,
    };
    if q.is_some_and(|q| q < 0.0) {
        return Err("bad Q value".into());
    }
    let q_or_bw = q.or(bw.map(bw_to_q));
    let band = |kind, freq, gain, q| {
        let mut b = BandParams::new(kind, freq, gain, q);
        b.enabled = enabled;
        Ok(Some(b))
    };
    match kind {
        FilterType::Peak => {
            let gain = gain.ok_or("missing Gain")?;
            band(kind, freq, gain, q_or_bw.ok_or("missing Q or BW Oct")?)
        }
        FilterType::AllPass => band(kind, freq, 0.0, q_or_bw.ok_or("missing Q or BW Oct")?),
        FilterType::LowPass | FilterType::HighPass | FilterType::BandPass => band(kind, freq, 0.0, q_or_bw.unwrap_or(FRAC_1_SQRT_2)),
        FilterType::Notch => band(kind, freq, 0.0, q_or_bw.unwrap_or(NOTCH_DEFAULT_Q)),
        _ => {
            let gain = gain.ok_or("missing Gain")?;
            let center = ty.ends_with('C');
            let (q, s) = match (slope, q) {
                (Some(dbo), _) if dbo > 0.0 => (s_to_q(dbo / 12.0, gain), Some(dbo / 12.0)),
                (Some(_), _) => return Err("bad shelf slope".into()),
                (None, Some(q)) => (q, Some(q_to_s(q, gain))),
                (None, None) => (s_to_q(SHELF_DEFAULT_S, gain), None),
            };
            let freq = match s {
                Some(s) if !center && s > 0.0 => {
                    let factor = 10f64.powf(gain.abs() / 80.0 / s);
                    if kind == FilterType::LowShelf { freq * factor } else { freq / factor }
                }
                _ => freq,
            };
            band(kind, freq, gain, q)
        }
    }
}

pub fn bw_to_q(bw_oct: f64) -> f64 {
    1.0 / (2.0 * (LN_2 / 2.0 * bw_oct).sinh())
}

fn shelf_a(gain_db: f64) -> f64 {
    let a = 10f64.powf(gain_db / 40.0);
    a + 1.0 / a
}

fn s_to_q(s: f64, gain_db: f64) -> f64 {
    let arg = shelf_a(gain_db) * (1.0 / s - 1.0) + 2.0;
    if arg <= 0.0 { 20.0 } else { 1.0 / arg.sqrt() }
}

fn q_to_s(q: f64, gain_db: f64) -> f64 {
    1.0 / ((1.0 / (q * q) - 2.0) / shelf_a(gain_db) + 1.0)
}

fn parse_channel(params: &str) -> (ChannelMode, bool) {
    let toks: Vec<String> = params.split_whitespace().map(|t| t.to_ascii_uppercase()).collect();
    let set = |names: &[&str]| toks.iter().all(|t| names.contains(&t.as_str()));
    let has_l = toks.iter().any(|t| t == "L" || t == "1");
    let has_r = toks.iter().any(|t| t == "R" || t == "2");
    if toks.iter().any(|t| t == "ALL") || (set(&["L", "R", "1", "2"]) && has_l && has_r) {
        return (ChannelMode::Stereo, true);
    }
    if set(&["L", "1"]) && has_l {
        return (ChannelMode::Left, true);
    }
    if set(&["R", "2"]) && has_r {
        return (ChannelMode::Right, true);
    }
    (ChannelMode::Stereo, false)
}

fn parse_graphic(params: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut points = Vec::new();
    for pair in params.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let mut it = pair.split_whitespace();
        let (Some(f), Some(g), None) = (it.next().and_then(num), it.next().and_then(num), it.next()) else {
            return Err(format!("bad point {pair:?}"));
        };
        if f <= 0.0 {
            return Err(format!("bad frequency {f}"));
        }
        points.push((f, g));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| a.0 == b.0);
    if points.is_empty() {
        return Err("no points".into());
    }
    Ok(points)
}

pub fn graphic_target(points: &[(f64, f64)], f: f64) -> f64 {
    let (first, last) = (points[0], points[points.len() - 1]);
    if f <= first.0 {
        return first.1;
    }
    if f >= last.0 {
        return last.1;
    }
    let i = points.partition_point(|p| p.0 <= f);
    let (a, b) = (points[i - 1], points[i]);
    let t = (f / a.0).ln() / (b.0 / a.0).ln();
    a.1 + t * (b.1 - a.1)
}

/// Fits peak filters spaced at most 1/3 octave apart across the GraphicEQ's range, up to
/// GRAPHIC_FIT_TOP, with a damped least-squares solve on a dense log grid evaluated jointly at
/// 44.1, 48 and 96 kHz (biquads near Nyquist differ per rate), refined against the true response.
pub fn graphic_to_peaks(points: &[(f64, f64)]) -> Vec<BandParams> {
    let lo = points[0].0.clamp(20.0, GRAPHIC_FIT_TOP);
    let hi = points[points.len() - 1].0.clamp(20.0, GRAPHIC_FIT_TOP);
    let octaves = (hi / lo).log2();
    if octaves <= 0.0 {
        return vec![BandParams::new(FilterType::Peak, lo, points[0].1.clamp(-24.0, 24.0), 1.0)];
    }
    let n = ((octaves * 3.0).ceil() as usize + 1).clamp(2, GRAPHIC_MAX_BANDS);
    let step = octaves / (n - 1) as f64;
    let q = bw_to_q(step * 2.0);
    let mut bands: Vec<BandParams> = (0..n).map(|i| BandParams::new(FilterType::Peak, lo * 2f64.powf(step * i as f64), 0.0, q)).collect();
    let freqs: Vec<f64> = (0..n * 8).map(|i| lo * 2f64.powf(octaves * i as f64 / (n * 8 - 1) as f64)).collect();
    let grid: Vec<(f64, f64)> = GRAPHIC_FIT_RATES.iter().flat_map(|&r| freqs.iter().map(move |&f| (f, r))).collect();
    let target: Vec<f64> = grid.iter().map(|&(f, _)| graphic_target(points, f)).collect();
    let response = |b: &BandParams, &(f, r): &(f64, f64)| Coeffs::design(b, r).magnitude_db(f, r);
    let basis: Vec<Vec<f64>> = bands.iter().map(|b| grid.iter().map(|p| response(&BandParams { gain_db: 1.0, ..*b }, p)).collect()).collect();
    for _ in 0..6 {
        let resid: Vec<f64> = grid.iter().zip(&target).map(|(p, &t)| t - bands.iter().map(|b| response(b, p)).sum::<f64>()).collect();
        let delta = least_squares(&basis, &resid, 1e-3);
        for (b, d) in bands.iter_mut().zip(delta) {
            b.gain_db = (b.gain_db + d).clamp(-24.0, 24.0);
        }
    }
    for b in &mut bands {
        b.gain_db = (b.gain_db * 100.0).round() / 100.0;
    }
    bands
}

fn least_squares(basis: &[Vec<f64>], y: &[f64], ridge: f64) -> Vec<f64> {
    let n = basis.len();
    let mut m: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let mut row: Vec<f64> = (0..n).map(|j| basis[i].iter().zip(&basis[j]).map(|(a, b)| a * b).sum()).collect();
            row[i] += ridge;
            row.push(basis[i].iter().zip(y).map(|(a, b)| a * b).sum());
            row
        })
        .collect();
    for col in 0..n {
        let pivot = (col..n).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs())).unwrap_or(col);
        m.swap(col, pivot);
        let p = m[col][col];
        if p.abs() < 1e-12 {
            continue;
        }
        for row in 0..n {
            if row != col {
                let k = m[row][col] / p;
                for c in col..=n {
                    m[row][c] -= k * m[col][c];
                }
            }
        }
    }
    (0..n).map(|i| if m[i][i].abs() < 1e-12 { 0.0 } else { m[i][n] / m[i][i] }).collect()
}

fn fmt_num(v: f64) -> String {
    if v == 0.0 { "0".into() } else { format!("{v}") }
}

/// APO multiplies a frequency written with exactly three decimals by 1000 (Room EQ Wizard's
/// thousands separator), so pad such values with a trailing zero.
fn fmt_freq(v: f64) -> String {
    let s = fmt_num(v);
    match s.split_once('.') {
        Some((_, frac)) if frac.len() == 3 && !s.contains(['e', 'E']) => format!("{s}0"),
        _ => s,
    }
}

pub fn export_settings(s: &EqSettings) -> String {
    let mut out = String::new();
    let preamp = if s.auto_preamp {
        out.push_str("# auto preamp, value computed at 48 kHz\n");
        EqSettings { correction: None, bypass: false, eq_bypass: false, ..s.clone() }.effective_preamp_db(FIT_RATE)
    } else {
        s.preamp_db
    };
    if s.graphic_gains(FIT_RATE).is_some() {
        out.push_str("# graphic EQ with compensation: filter gains solved at 48 kHz so the response meets each slider value\n");
    }
    write_body(&mut out, preamp, &s.effective_sound_bands(FIT_RATE));
    out
}

pub fn export_correction(c: &Correction) -> String {
    let mut out = format!("# {}\n", c.name);
    if !c.source.is_empty() {
        let _ = writeln!(out, "# source: {}", c.source);
    }
    if !c.enabled {
        out.push_str("# this correction is turned off in eqx\n");
    }
    if c.adjust.is_default() {
        write_body(&mut out, c.preamp_db, &c.bands);
        return out;
    }
    let a = c.adjust;
    let _ = writeln!(out, "# adjusted in eqx: strength {}%, bass {} dB, tilt {} dB, keep bass {}", fmt_num(a.strength), fmt_num(a.bass_db), fmt_num(a.tilt_db), if a.keep_bass { "on" } else { "off" });
    let neutral = |b: &BandParams| !b.enabled || (matches!(b.kind, FilterType::Peak | FilterType::LowShelf | FilterType::HighShelf | FilterType::TiltShelf) && b.gain_db == 0.0);
    let bands: Vec<BandParams> = c.effective_bands().filter(|b| !neutral(b)).collect();
    write_body(&mut out, c.effective_preamp_db(), &bands);
    out
}

fn write_body(out: &mut String, preamp: f64, bands: &[BandParams]) {
    let tilt: f64 = bands.iter().filter(|b| b.enabled && b.kind == FilterType::TiltShelf).map(|b| -b.gain_db / 2.0).sum();
    let _ = writeln!(out, "Preamp: {} dB", fmt_num(preamp + tilt));
    let mut channel = ChannelMode::Stereo;
    for (i, b) in bands.iter().enumerate() {
        let n = i + 1;
        let ch = match b.channel {
            ChannelMode::Mid | ChannelMode::Side => {
                let _ = writeln!(out, "# Filter {n}: {:?} band has no APO equivalent, exported for both channels", b.channel);
                ChannelMode::Stereo
            }
            c => c,
        };
        if ch != channel {
            out.push_str(match ch {
                ChannelMode::Left => "Channel: L\n",
                ChannelMode::Right => "Channel: R\n",
                _ => "Channel: all\n",
            });
            channel = ch;
        }
        let on = if b.enabled { "ON" } else { "OFF" };
        let (f, g, q) = (fmt_freq(b.freq), fmt_num(b.gain_db), fmt_num(b.q));
        let body = match b.kind {
            FilterType::Peak => format!("PK Fc {f} Hz Gain {g} dB Q {q}"),
            FilterType::LowShelf => format!("LSC Fc {f} Hz Gain {g} dB Q {q}"),
            FilterType::HighShelf => format!("HSC Fc {f} Hz Gain {g} dB Q {q}"),
            FilterType::LowPass => format!("LPQ Fc {f} Hz Q {q}"),
            FilterType::HighPass => format!("HPQ Fc {f} Hz Q {q}"),
            FilterType::BandPass => format!("BP Fc {f} Hz Q {q}"),
            FilterType::Notch => format!("NO Fc {f} Hz Q {q}"),
            FilterType::AllPass => format!("AP Fc {f} Hz Q {q}"),
            FilterType::TiltShelf => {
                let _ = writeln!(out, "# Filter {n}: tilt exported as a 6 dB/oct high shelf with half its gain taken off the preamp (approximate)");
                format!("HSC 6 dB Fc {f} Hz Gain {g} dB")
            }
        };
        let _ = writeln!(out, "Filter {n}: {on} {body}");
    }
    if channel != ChannelMode::Stereo {
        out.push_str("Channel: all\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> BandParams {
        let c = parse(line).unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.bands.len(), 1);
        c.bands[0]
    }

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() < eps
    }

    const HD650: &str = "Preamp: -6.1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70\nFilter 2: ON PK Fc 8800 Hz Gain 5.1 dB Q 1.42\nFilter 3: ON PK Fc 118 Hz Gain -3.1 dB Q 0.50\nFilter 4: ON PK Fc 37 Hz Gain 0.7 dB Q 3.96\nFilter 5: ON PK Fc 3169 Hz Gain -1.7 dB Q 3.89\nFilter 6: ON HSC Fc 10000 Hz Gain -2.1 dB Q 0.70\nFilter 7: ON PK Fc 1227 Hz Gain -1.2 dB Q 2.53\nFilter 8: ON PK Fc 2055 Hz Gain 1.2 dB Q 3.23\nFilter 9: ON PK Fc 587 Hz Gain 0.4 dB Q 1.19\nFilter 10: ON PK Fc 5332 Hz Gain -1.1 dB Q 5.75\n";

    #[test]
    fn real_autoeq_parametric_parses_exactly() {
        let c = parse(HD650).unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.preamp_db, -6.1);
        let expect = [
            (FilterType::LowShelf, 105.0, 6.4, 0.70),
            (FilterType::Peak, 8800.0, 5.1, 1.42),
            (FilterType::Peak, 118.0, -3.1, 0.50),
            (FilterType::Peak, 37.0, 0.7, 3.96),
            (FilterType::Peak, 3169.0, -1.7, 3.89),
            (FilterType::HighShelf, 10000.0, -2.1, 0.70),
            (FilterType::Peak, 1227.0, -1.2, 2.53),
            (FilterType::Peak, 2055.0, 1.2, 3.23),
            (FilterType::Peak, 587.0, 0.4, 1.19),
            (FilterType::Peak, 5332.0, -1.1, 5.75),
        ];
        let got: Vec<_> = c.bands.iter().map(|b| (b.kind, b.freq, b.gain_db, b.q)).collect();
        assert_eq!(got, expect);
        assert!(c.bands.iter().all(|b| b.enabled && b.channel == ChannelMode::Stereo));
        assert_eq!(crate::autoeq::parse_parametric(HD650).unwrap(), (c.preamp_db, c.bands));
    }

    #[test]
    fn every_filter_type() {
        let pk = one("Filter 1: ON PK Fc 50 Hz Gain -10 dB Q 2.5");
        assert_eq!((pk.kind, pk.freq, pk.gain_db, pk.q), (FilterType::Peak, 50.0, -10.0, 2.5));
        assert_eq!(one("Filter: ON PEQ Fc 100 Hz Gain 1 dB Q 3").kind, FilterType::Peak);
        assert_eq!(one("Filter: ON Modal Fc 100 Hz Gain 3.0 dB Q 5.41 T60 target 100 ms").q, 5.41);
        let lp = one("Filter: ON LP Fc 8000 Hz");
        assert_eq!((lp.kind, lp.q), (FilterType::LowPass, FRAC_1_SQRT_2));
        assert_eq!(one("Filter: ON LPQ Fc 10000 Hz Q 0.4").q, 0.4);
        assert_eq!(one("Filter: ON HP Fc 30 Hz").kind, FilterType::HighPass);
        let hpq = one("Filter: ON HPQ Fc 20 Hz Q 0.5");
        assert_eq!((hpq.kind, hpq.q), (FilterType::HighPass, 0.5));
        let bp = one("Filter: ON BP Fc 1000 Hz Q 0.1");
        assert_eq!((bp.kind, bp.q, bp.gain_db), (FilterType::BandPass, 0.1, 0.0));
        let no = one("Filter: ON NO Fc 50 Hz");
        assert_eq!((no.kind, no.q), (FilterType::Notch, 30.0));
        let ap = one("Filter: ON AP Fc 900 Hz Q 0.707");
        assert_eq!((ap.kind, ap.q), (FilterType::AllPass, 0.707));
        let lsc = one("Filter: ON LSC Fc 300 Hz Gain 5 dB Q 0.6473");
        assert_eq!((lsc.kind, lsc.freq, lsc.gain_db, lsc.q), (FilterType::LowShelf, 300.0, 5.0, 0.6473));
        let hsc = one("Filter: ON HSC Fc 100 Hz Gain -6 dB Q 0.4272");
        assert_eq!((hsc.kind, hsc.freq, hsc.q), (FilterType::HighShelf, 100.0, 0.4272));
        assert!(parse("Filter: ON AP Fc 900 Hz").unwrap_err().contains("missing Q"));
    }

    #[test]
    fn shelf_slopes_and_corner_frequencies_follow_apo() {
        let s12 = one("Filter: ON LSC 12 dB Fc 300 Hz Gain 5 dB");
        assert_eq!(s12.freq, 300.0);
        assert!(close(s12.q, FRAC_1_SQRT_2, 1e-12), "{}", s12.q);
        let s108 = one("Filter: ON LSC 10.8 dB Fc 300 Hz Gain 5 dB");
        assert!(close(s108.q, s_to_q(0.9, 5.0), 1e-12));
        assert!(close(q_to_s(s108.q, 5.0), 0.9, 1e-9));
        let hs6 = one("Filter: ON HSC 6 dB Fc 100 Hz Gain -6 dB");
        assert!(close(q_to_s(hs6.q, -6.0), 0.5, 1e-9));
        let plain = one("Filter: ON LS Fc 300 Hz Gain 5 dB");
        assert_eq!(plain.freq, 300.0);
        assert!(close(plain.q, s_to_q(0.9, 5.0), 1e-12));
        let corner = one("Filter: ON LS 6dB Fc 50 Hz Gain 7.2 dB");
        assert!(close(corner.freq, 50.0 * 10f64.powf(7.2 / 80.0 / 0.5), 1e-9), "{}", corner.freq);
        let hcorner = one("Filter: ON HS 12dB Fc 500 Hz Gain 5 dB");
        assert!(close(hcorner.freq, 500.0 / 10f64.powf(5.0 / 80.0), 1e-9));
        let lsq = one("Filter: ON LS Fc 105 Hz Gain 0.8 dB Q 0.70");
        assert!(lsq.freq > 105.0 && lsq.freq < 110.0, "{}", lsq.freq);
        assert_eq!(lsq.q, 0.70);
    }

    #[test]
    fn three_decimal_frequencies_are_thousands_like_apo() {
        assert_eq!(one("Filter: ON PK Fc 1,000 Hz Gain 1 dB Q 1").freq, 1000.0);
        assert_eq!(one("Filter: ON PK Fc 1.000 Hz Gain 1 dB Q 1").freq, 1000.0);
        assert_eq!(one("Filter: ON PK Fc 12.500 Hz Gain 1 dB Q 1").freq, 12500.0);
        assert_eq!(one("Filter: ON PK Fc 31.1250 Hz Gain 1 dB Q 1").freq, 31.125);
        assert_eq!(one("Filter: ON PK Fc 100.5 Hz Gain 1 dB Q 1").freq, 100.5);
        assert_eq!(one("Filter: ON PK Fc 1.5e3 Hz Gain 1 dB Q 1").freq, 1500.0);
    }

    #[test]
    fn bandwidth_in_octaves_becomes_q() {
        let b = one("Filter 2: ON PEQ Fc 100 Hz Gain 1.0 dB BW Oct 0.167");
        assert!(close(b.q, 8.634, 1e-3), "{}", b.q);
        assert!(close(bw_to_q(1.0), 1.41, 0.01));
        assert!(close(bw_to_q(2.0), 0.6667, 1e-3));
    }

    #[test]
    fn apo_spelling_variants() {
        let c = parse("preamp: -6 db\nFilter: OFF PK Fc 1000,5 Hz Gain -3,25 dB Q 1,5\nFilter 3: ON PK Fc 2000Hz Gain 1dB Q 2\nFilter: ON None Fc 1 Hz\n").unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.preamp_db, -6.0);
        assert_eq!(c.bands.len(), 2);
        assert!(!c.bands[0].enabled);
        assert_eq!((c.bands[0].freq, c.bands[0].gain_db, c.bands[0].q), (1000.5, -3.25, 1.5));
        assert_eq!((c.bands[1].freq, c.bands[1].gain_db), (2000.0, 1.0));
        assert_eq!(parse("Preamp: -3 dB\nPreamp: -2.5 dB\nFilter: ON HP Fc 20 Hz").unwrap().preamp_db, -5.5);
    }

    #[test]
    fn unsupported_lines_warn_with_line_numbers() {
        let text = "# headphones\n\nDevice: Speakers\nInclude: other.txt\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1\nConvolution: room.wav\nCopy: L=R\nDelay: 10 ms\nStage: pre-mix\nIf: sampleRate == 44100\nEval: x = 1\nFilter 2: ON PK Fc 1000 Hz Gain `x` dB Q 1\nFilter 3: ON IIR Order 2 Coefficients 1 0 0 1 0 0\nFilter 4: ON XX Fc 1 Hz Gain 1 dB Q 1\nFilter 5: ON PK Fc abc Hz Gain 1 dB Q 1\nEndIf:\nhello\nFilter 6: ON PK Gain 1 dB Q 1\n";
        let c = parse(text).unwrap();
        assert_eq!(c.bands.len(), 1);
        assert_eq!(c.convolutions, vec!["room.wav"]);
        let w = c.warnings.join("\n");
        for expect in [
            "line 3: Device is not supported, the filters after it are imported unconditionally",
            "line 4: Include is not supported",
            "line 7: Copy is not supported",
            "line 8: Delay is not supported",
            "line 9: Stage is not supported",
            "line 10: If is not supported",
            "line 11: Eval is not supported",
            "line 12: inline expressions are not supported",
            "line 13: custom IIR coefficients are not supported",
            "line 14: filter type XX is not supported",
            "line 15: bad Fc value",
            "line 16: EndIf is not supported",
            "line 17: not an Equalizer APO command",
            "line 18: missing Fc",
        ] {
            assert!(w.contains(expect), "missing {expect:?} in\n{w}");
        }
        assert_eq!(c.warnings.len(), 14, "{w}");
    }

    #[test]
    fn nothing_usable_is_an_error_that_says_why() {
        let ok = parse("Convolution: room.wav\n").unwrap();
        assert_eq!(ok.convolutions, vec!["room.wav"]);
        let e = parse("Copy: L=R\n").unwrap_err();
        assert!(e.contains("no filters found") && e.contains("line 1: Copy is not supported"), "{e}");
        assert!(parse("Preamp: abc dB\nFilter: ON PK Fc 1 Hz Gain 1 dB Q 1").is_err());
    }

    #[test]
    fn channels_map_to_band_channels() {
        let c = parse("Channel: L\nFilter: ON PK Fc 100 Hz Gain 1 dB Q 1\nChannel: 2\nFilter: ON PK Fc 200 Hz Gain 1 dB Q 1\nChannel: L R\nFilter: ON PK Fc 300 Hz Gain 1 dB Q 1\nChannel: C\nFilter: ON PK Fc 400 Hz Gain 1 dB Q 1\nChannel: all\nPreamp: -1 dB\n").unwrap();
        let ch: Vec<_> = c.bands.iter().map(|b| b.channel).collect();
        assert_eq!(ch, [ChannelMode::Left, ChannelMode::Right, ChannelMode::Stereo, ChannelMode::Stereo]);
        assert_eq!(c.warnings.len(), 1, "{:?}", c.warnings);
        assert!(c.warnings[0].starts_with("line 7: Channel C is not supported"));
        let w = parse("Channel: R\nPreamp: -2 dB\nFilter: ON HP Fc 20 Hz").unwrap().warnings;
        assert!(w[0].contains("one preamp"), "{w:?}");
    }

    #[test]
    fn graphic_eq_is_fitted_with_peaks() {
        let text = include_str!("../testdata/hd650_graphic_eq.txt");
        let points = parse_graphic(text.trim().strip_prefix("GraphicEQ:").unwrap()).unwrap();
        let c = parse(text).unwrap();
        assert_eq!(c.warnings, ["line 1: GraphicEQ with 127 points approximated by 30 peak filters up to 16000 Hz"]);
        assert_eq!(c.bands.len(), 30);
        assert!(c.bands.iter().all(|b| b.kind == FilterType::Peak && (20.0..=16_001.0).contains(&b.freq)));
        for rate in GRAPHIC_FIT_RATES {
            let (mut low, mut high): (f64, f64) = (0.0, 0.0);
            for i in 0..400 {
                let f = 20.0 * 1000f64.powf(i as f64 / 399.0);
                let got: f64 = c.bands.iter().map(|b| Coeffs::design(b, rate).magnitude_db(f, rate)).sum();
                let e = (got - graphic_target(&points, f)).abs();
                if f <= 10_000.0 { low = low.max(e) } else if f <= GRAPHIC_FIT_TOP { high = high.max(e) }
            }
            assert!(low < 1.0, "{rate} Hz: worst error up to 10 kHz {low} dB");
            assert!(high < 2.5, "{rate} Hz: worst error 10..16 kHz {high} dB");
        }
        assert!(c.bands.iter().all(|b| b.gain_db.abs() < 20.0));
    }

    #[test]
    fn small_graphic_eq_and_bad_points() {
        let c = parse("GraphicEQ: 25 6; 40 4.5; 63 3; 100 1.5; 160 0; 250 0; 400 0; 630 0; 1000 0; 1600 0; 2500 0; 4000 0; 6300 1.5; 10000 3; 16000 3").unwrap();
        let at = |f: f64| c.bands.iter().map(|b| Coeffs::design(b, FIT_RATE).magnitude_db(f, FIT_RATE)).sum::<f64>();
        assert!(close(at(25.0), 6.0, 0.5) && close(at(1000.0), 0.0, 0.5) && close(at(10_000.0), 3.0, 0.5), "{} {} {}", at(25.0), at(1000.0), at(10_000.0));
        let w = parse("GraphicEQ: 20 1; x y\nFilter: ON HP Fc 20 Hz").unwrap().warnings;
        assert!(w[0].contains("line 1: bad point"), "{w:?}");
    }

    #[test]
    fn compensated_graphic_exports_the_running_filters() {
        let mut s = crate::presets::graphic_10_flat();
        s.bands[5].gain_db = 6.0;
        s.bands[6].gain_db = 6.0;
        let text = export_settings(&s);
        assert!(text.contains("# graphic EQ with compensation"), "{text}");
        let (imported, _) = parse(&text).unwrap().into_settings(&crate::presets::graphic_10_flat());
        assert!(!imported.graphic_compensation, "imported filters are literal");
        let want = s.effective_sound_bands(FIT_RATE);
        for (a, b) in imported.bands.iter().zip(&want) {
            assert!(close(a.gain_db, b.gain_db, 1e-9) && close(a.freq, b.freq, 1e-9), "{a:?} {b:?}");
        }
        let at = |s: &EqSettings, f: f64| s.processing_bands(FIT_RATE).map(|b| Coeffs::design(&b, FIT_RATE).magnitude_db(f, FIT_RATE)).sum::<f64>();
        assert!(close(at(&imported, 1000.0), 6.0, 1e-3) && close(at(&imported, 1000.0), at(&s, 1000.0), 1e-9), "{} {}", at(&imported, 1000.0), at(&s, 1000.0));
        let (_, pbands) = crate::autoeq::parse_parametric(&crate::autoeq::export_parametric(&s)).unwrap();
        assert!(pbands.iter().zip(&want).all(|(a, b)| (a.gain_db - b.gain_db).abs() < 0.006), "ParametricEQ.txt also gets the running filters");
        let plain = EqSettings { graphic_compensation: false, ..s };
        assert!(!export_settings(&plain).contains("compensation"));
        assert!(!crate::autoeq::export_parametric(&plain).contains("compensation"));
    }

    #[test]
    fn settings_round_trip_through_apo_text() {
        let mut left = BandParams::new(FilterType::Peak, 1234.567, -3.21, 1.414);
        left.channel = ChannelMode::Left;
        let mut right = BandParams::new(FilterType::HighShelf, 8000.0, 2.5, 0.6180339887498949);
        right.channel = ChannelMode::Right;
        let mut off = BandParams::new(FilterType::Peak, 31.125, 4.0, 2.0);
        off.enabled = false;
        let s = EqSettings {
            preamp_db: -4.75,
            bands: vec![
                BandParams::new(FilterType::LowShelf, 105.0, 6.4, 0.7),
                left,
                right,
                off,
                BandParams::new(FilterType::LowPass, 18000.0, 0.0, 0.5),
                BandParams::new(FilterType::HighPass, 25.0, 0.0, 0.707),
                BandParams::new(FilterType::BandPass, 1000.0, 0.0, 0.3),
                BandParams::new(FilterType::Notch, 50.0, 0.0, 20.0),
                BandParams::new(FilterType::AllPass, 900.0, 0.0, 0.707),
            ],
            ..Default::default()
        };
        let text = export_settings(&s);
        assert!(text.contains("Fc 31.1250 Hz"), "{text}");
        let back = parse(&text).unwrap();
        assert!(back.warnings.is_empty(), "{:?}\n{text}", back.warnings);
        assert_eq!(back.preamp_db, s.preamp_db);
        assert_eq!(back.bands, s.bands, "{text}");
        let (imported, w) = back.into_settings(&EqSettings::default());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(imported.bands, s.bands);
    }

    #[test]
    fn correction_round_trip_and_limits() {
        let c = Correction { name: "HD 650".into(), source: "oratory1990".into(), preamp_db: -6.1, bands: parse(HD650).unwrap().bands, ..Default::default() };
        let text = export_correction(&c);
        assert!(text.starts_with("# HD 650\n# source: oratory1990\nPreamp: -6.1 dB\n"), "{text}");
        let (back, w) = parse(&text).unwrap().into_correction("HD 650".into());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!((back.preamp_db, &back.bands), (c.preamp_db, &c.bands));
        let many: String = (0..40).map(|i| format!("Filter: ON PK Fc {} Hz Gain 30 dB Q 1\n", 100 + i)).collect();
        let (c, w) = parse(&many).unwrap().into_correction("x".into());
        assert_eq!(c.bands.len(), MAX_CORRECTION_BANDS);
        assert!(c.bands.iter().all(|b| b.gain_db == 24.0));
        assert!(w[0].contains("only the first 32"), "{w:?}");
        assert!(w.iter().filter(|w| w.contains("clamped")).count() == 32);
    }

    #[test]
    fn adjusted_correction_exports_the_effective_filters() {
        let bands = vec![BandParams::new(FilterType::Peak, 60.0, 6.0, 2.0), BandParams::new(FilterType::Peak, 3000.0, -4.0, 2.0)];
        let c = Correction { name: "HP".into(), preamp_db: -6.0, bands, adjust: eqx_dsp::CorrectionAdjust { strength: 50.0, bass_db: 2.0, tilt_db: 0.0, keep_bass: true }, ..Default::default() };
        let text = export_correction(&c);
        assert!(text.contains("# adjusted in eqx: strength 50%, bass 2 dB, tilt 0 dB, keep bass on"), "{text}");
        let back = parse(&text).unwrap();
        assert_eq!(back.bands.len(), 2, "the 60 Hz band is dropped by keep bass, the bass shelf and its tilt partner at 0 dB are left out:\n{text}");
        assert_eq!(back.bands[0], BandParams::new(FilterType::Peak, 3000.0, -2.0, 2.0));
        assert_eq!(back.bands[1], BandParams::new(FilterType::LowShelf, 105.0, 2.0, 0.7));
        assert_eq!(back.preamp_db, -5.0);
        let plain = Correction { adjust: Default::default(), ..c };
        assert!(!export_correction(&plain).contains("adjusted"));
    }

    #[test]
    fn auto_preamp_and_tilt_export() {
        let mut s = EqSettings { auto_preamp: true, bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)], ..Default::default() };
        let text = export_settings(&s);
        let pre = parse(&text).unwrap().preamp_db;
        assert!(pre < -5.0, "{text}");
        s.auto_preamp = false;
        s.bands = vec![BandParams::new(FilterType::TiltShelf, 1000.0, 6.0, 0.7)];
        let text = export_settings(&s);
        let c = parse(&text).unwrap();
        assert_eq!(c.preamp_db, -3.0);
        assert_eq!(c.bands[0].kind, FilterType::HighShelf);
        assert!(text.contains("# Filter 1: tilt"), "{text}");
    }

    #[test]
    fn include_resolves_nested_and_detects_cycles() {
        let dir = std::env::temp_dir().join(format!("eqx-apo-inc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, "Preamp: -2 dB\nInclude: b.txt\nFilter 1: ON PK Fc 100 Hz Gain 2 dB Q 1\n").unwrap();
        std::fs::write(&b, "Include: a.txt\nFilter 1: ON PK Fc 200 Hz Gain -1 dB Q 1\n").unwrap();
        let main = "Include: a.txt\nFilter 2: ON PK Fc 1000 Hz Gain 3 dB Q 1\n";
        let cfg = parse_with_base_dir(main, Some(&dir)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(cfg.preamp_db, -2.0);
        assert_eq!(cfg.bands.len(), 3);
        assert!(cfg.warnings.iter().any(|w| w.contains("cyclic Include")), "{:?}", cfg.warnings);
    }

    #[test]
    fn parses_peace_rew_and_aupreset() {
        let peace = "[General]\nPreAmp=-4.5\n[Filter]\nFrequency1=100\nGain1=3.5\nQuality1=1.41\nFilterType1=4\nFrequency2=2000\nGain2=-2\nQuality2=2.0\nFilterType2=0\n";
        let p = parse(peace).unwrap();
        assert_eq!(p.preamp_db, -4.5);
        assert_eq!(p.bands.len(), 2);
        assert_eq!(p.bands[0].kind, FilterType::LowShelf);
        assert_eq!(p.bands[1].kind, FilterType::Peak);

        let rew = "Filter Settings file\nDated: 02-Dec-2026\nNotes: Room\nEqualiser: Generic\nNo Measurement\nFilter  1: ON  PK       Fc    80.0 Hz  Gain  -5.00 dB  Q  4.00\nFilter  2: ON  None\n";
        let r = parse(rew).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.bands.len(), 1);
        assert_eq!((r.bands[0].freq, r.bands[0].gain_db, r.bands[0].q), (80.0, -5.0, 4.0));

        let au_opaque = "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>data</key><data>AAAA</data></dict></plist>";
        let err = parse(au_opaque).unwrap_err();
        assert!(err.contains("opaque binary"), "{err}");

        let au_readable = "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>bands</key><array><dict><key>frequency</key><real>1000</real><key>gain</key><real>-3.5</real><key>q</key><real>2.0</real></dict></array></dict></plist>";
        let au = parse(au_readable).unwrap();
        assert_eq!(au.bands.len(), 1);
        assert_eq!((au.bands[0].freq, au.bands[0].gain_db, au.bands[0].q), (1000.0, -3.5, 2.0));
    }
}
