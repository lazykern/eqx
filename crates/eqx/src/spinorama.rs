use std::sync::LazyLock;
use std::time::Duration;

use eqx_dsp::BandParams;
use serde::{Deserialize, Serialize};

const INDEX_API_URL: &str = "https://api.github.com/repos/spinorama-org/spinorama/contents/datas/eq";
const RAW_BASE: &str = "https://raw.githubusercontent.com/spinorama-org/spinorama/main/datas/eq";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const GLOBAL_TIMEOUT: Duration = Duration::from_secs(12);

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(GLOBAL_TIMEOUT))
        .build()
        .into()
});

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub source: String,
    pub path: String,
}

#[derive(Deserialize)]
struct GhItem {
    name: String,
    #[serde(default)]
    path: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    download_url: Option<String>,
}

fn fetch_text(url: &str) -> Result<String, String> {
    AGENT
        .get(url)
        .header("User-Agent", "eqx")
        .call()
        .map_err(|e| format!("fetch {url}: {e}"))?
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("fetch {url}: {e}"))
}

pub fn parse_github_index(json: &str) -> Result<Vec<Entry>, String> {
    let items: Vec<GhItem> = serde_json::from_str(json).map_err(|e| format!("spinorama index JSON: {e}"))?;
    let entries = items
        .into_iter()
        .filter(|it| it.kind == "dir" && !it.name.is_empty())
        .map(|it| Entry {
            path: if it.path.is_empty() { format!("datas/eq/{}", it.name) } else { it.path },
            name: it.name,
            source: "Spinorama".into(),
        })
        .collect();
    Ok(entries)
}

pub fn fetch_index(force_refresh: bool) -> Result<Vec<Entry>, String> {
    let cache = crate::proto::config_dir().join("spinorama_index.json");
    let max_age = Duration::from_secs(7 * 24 * 3600);
    if !force_refresh
        && let Ok(meta) = std::fs::metadata(&cache)
        && let Ok(mod_t) = meta.modified()
        && mod_t.elapsed().map(|d| d < max_age).unwrap_or(false)
        && let Ok(text) = std::fs::read_to_string(&cache)
        && let Ok(parsed) = serde_json::from_str::<Vec<Entry>>(&text)
        && !parsed.is_empty()
    {
        return Ok(parsed);
    }

    match fetch_text(INDEX_API_URL).and_then(|raw| parse_github_index(&raw)) {
        Ok(entries) => {
            if !entries.is_empty()
                && let Ok(json) = serde_json::to_string(&entries)
            {
                let _ = std::fs::create_dir_all(crate::proto::config_dir());
                let tmp = cache.with_extension(format!("json.{}.tmp", std::process::id()));
                if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, &cache).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
            Ok(entries)
        }
        Err(err) => {
            if let Ok(text) = std::fs::read_to_string(&cache)
                && let Ok(parsed) = serde_json::from_str::<Vec<Entry>>(&text)
                && !parsed.is_empty()
            {
                return Ok(parsed);
            }
            Err(err)
        }
    }
}

pub fn search<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let q_lower = query.trim().to_lowercase();
    let words: Vec<&str> = q_lower.split_whitespace().collect();
    let mut hits: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            if words.is_empty() {
                return true;
            }
            let hay = e.name.to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect();
    hits.sort_by_key(|e| {
        let nl = e.name.to_lowercase();
        (nl != q_lower, !q_lower.is_empty() && !nl.starts_with(&q_lower), e.name.len())
    });
    hits
}

fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn parse_peq(text: &str) -> Result<(f64, Vec<BandParams>), String> {
    let mut cfg = crate::apo::parse(text)?;
    cfg.bands.truncate(eqx_dsp::MAX_BANDS);
    Ok((cfg.preamp_db, cfg.bands))
}

pub fn fetch_eq(speaker_or_path: &str) -> Result<(f64, Vec<BandParams>), String> {
    let name = speaker_or_path.strip_prefix("datas/eq/").unwrap_or(speaker_or_path).trim();
    if name.is_empty() {
        return Err("missing speaker name".into());
    }
    let enc = encode_segment(name);
    let autoeq_url = format!("{RAW_BASE}/{enc}/iir-autoeq.txt");
    if let Ok(text) = fetch_text(&autoeq_url)
        && let Ok(parsed) = parse_peq(&text)
    {
        return Ok(parsed);
    }
    // Fallback: inspect directory contents for any iir-*.txt file
    let dir_url = format!("{INDEX_API_URL}/{enc}");
    let listing = fetch_text(&dir_url)?;
    let items: Vec<GhItem> = serde_json::from_str(&listing).map_err(|e| format!("spinorama dir JSON: {e}"))?;
    let iir = items
        .into_iter()
        .find(|it| it.name.starts_with("iir") && it.name.ends_with(".txt"))
        .ok_or_else(|| format!("no IIR EQ file found for {name}"))?;
    let url = iir.download_url.unwrap_or_else(|| format!("{RAW_BASE}/{enc}/{}", encode_segment(&iir.name)));
    parse_peq(&fetch_text(&url)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eqx_dsp::FilterType;

    #[test]
    fn parses_github_index_and_searches() {
        let json = r#"[
            {"name":"Genelec 8030C","path":"datas/eq/Genelec 8030C","type":"dir"},
            {"name":"KEF LS50 Meta","path":"datas/eq/KEF LS50 Meta","type":"dir"},
            {"name":"README.md","path":"datas/eq/README.md","type":"file"}
        ]"#;
        let entries = parse_github_index(json).unwrap();
        assert_eq!(entries.len(), 2);
        let hits = search(&entries, "genelec 8030");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Genelec 8030C");
    }

    #[test]
    fn parses_spinorama_iir_text() {
        let txt = "EQ for Genelec 8030C computed from ASR data\nPreference Score 6.26 with EQ 6.81\nGenerated from http://github.com/spinorama-org/spinorama/blob/develop/scripts/generate_peqs.py v0.24\nDated: 2023-08-05-00:56:52\n\nPreamp: -2.9 dB\n\nFilter  1: ON LS Fc    68 Hz Gain +2.93 dB Q 0.30\nFilter  2: ON PK Fc   125 Hz Gain -1.20 dB Q 0.70\n";
        let (pre, bands) = parse_peq(txt).unwrap();
        assert_eq!(pre, -2.9);
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[0].kind, FilterType::LowShelf);
        assert_eq!(bands[1].kind, FilterType::Peak);
    }
}
