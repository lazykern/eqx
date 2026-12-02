use std::sync::LazyLock;
use std::time::Duration;

use eqx_dsp::{BandParams, EqSettings, FilterType, MAX_BANDS};

const BASE: &str = "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results";
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const GLOBAL_TIMEOUT: Duration = Duration::from_secs(12);
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| agent(CONNECT_TIMEOUT, GLOBAL_TIMEOUT));

fn agent(connect: Duration, global: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_connect(Some(connect)).timeout_global(Some(global)).build().into()
}

pub struct Entry {
    pub name: String,
    pub source: String,
    pub path: String,
}

pub fn parse_parametric(text: &str) -> Result<(f64, Vec<BandParams>), String> {
    let mut cfg = crate::apo::parse(text)?;
    cfg.bands.truncate(MAX_BANDS);
    Ok((cfg.preamp_db, cfg.bands))
}

pub fn parse_index(text: &str) -> Vec<Entry> {
    text.lines().filter_map(|l| {
        let l = l.strip_prefix("- [")?;
        let (name, rest) = l.split_once("](./")?;
        let (path, rest) = rest.split_once(')')?;
        let source = rest.trim().strip_prefix("by ")?.to_string();
        Some(Entry { name: name.to_string(), source, path: path.to_string() })
    }).collect()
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
            let hay = format!("{} {}", e.name, e.source).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect();
    hits.sort_by_key(|e| {
        let nl = e.name.to_lowercase();
        let exact = nl != q_lower;
        let prefix = !q_lower.is_empty() && !nl.starts_with(&q_lower);
        (exact, prefix, e.name.len(), !e.source.starts_with("oratory1990"))
    });
    hits
}

pub fn entry_url(e: &Entry) -> Option<String> {
    let last = e.path.rsplit('/').next()?;
    Some(format!("{BASE}/{}/{last}%20ParametricEQ.txt", e.path))
}

fn fetch_with(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    agent.get(url).call().map_err(|e| format!("fetch {url}: {e}"))?.body_mut().read_to_string().map_err(|e| format!("fetch {url}: {e}"))
}

fn fetch(url: &str) -> Result<String, String> {
    fetch_with(&AGENT, url)
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    AGENT
        .get(url)
        .call()
        .map_err(|e| format!("fetch {url}: {e}"))?
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("fetch {url}: {e}"))
}

pub fn fetch_index_cached() -> Result<Vec<Entry>, String> {
    fetch_index(false)
}

pub fn fetch_index(force_refresh: bool) -> Result<Vec<Entry>, String> {
    let cache = crate::proto::config_dir().join("autoeq_index.md");
    let max_age = Duration::from_secs(7 * 24 * 3600);
    if !force_refresh
        && let Ok(meta) = std::fs::metadata(&cache)
        && let Ok(mod_t) = meta.modified()
        && mod_t.elapsed().map(|d| d < max_age).unwrap_or(false)
        && let Ok(text) = std::fs::read_to_string(&cache)
    {
        let parsed = parse_index(&text);
        if !parsed.is_empty() {
            return Ok(parsed);
        }
    }
    match fetch(&format!("{BASE}/INDEX.md")) {
        Ok(text) => {
            let _ = std::fs::create_dir_all(crate::proto::config_dir());
            let tmp = cache.with_extension(format!("md.{}.tmp", std::process::id()));
            if std::fs::write(&tmp, &text).is_ok() && std::fs::rename(&tmp, &cache).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            Ok(parse_index(&text))
        }
        Err(err) => {
            if let Ok(text) = std::fs::read_to_string(&cache) {
                let parsed = parse_index(&text);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }
            Err(err)
        }
    }
}

pub fn fetch_entry_by_path(path: &str) -> Result<(f64, Vec<BandParams>), String> {
    let last = path.rsplit('/').next().ok_or("bad entry path")?;
    let url = format!("{BASE}/{path}/{last}%20ParametricEQ.txt");
    parse_parametric(&fetch(&url)?)
}

pub fn fetch_ir_wav(path: &str, linear_phase: bool, sample_rate: u32) -> Result<Vec<u8>, String> {
    let sr = if sample_rate == 44_100 { 44_100 } else { 48_000 };
    let last = path.rsplit('/').next().ok_or("bad entry path")?;
    let phase = if linear_phase { "linear%20phase" } else { "minimum%20phase" };
    let url = format!("{BASE}/{path}/{last}%20{phase}%20{sr}Hz.wav");
    fetch_bytes(&url)
}

#[cfg(test)]
pub fn to_settings(preamp: f64, bands: Vec<BandParams>, base: &EqSettings) -> EqSettings {
    EqSettings { bands, preamp_db: preamp, auto_preamp: false, ..base.clone() }
}

pub fn fetch_entry(e: &Entry) -> Result<(f64, Vec<BandParams>), String> {
    parse_parametric(&fetch(&entry_url(e).ok_or("bad entry")?)?)
}

pub fn export_parametric(s: &EqSettings) -> String {
    let mut out = String::new();
    if s.graphic_gains(48_000.0).is_some() {
        out.push_str("# graphic EQ with compensation: filter gains solved at 48 kHz so the response meets each slider value\n");
    }
    out.push_str(&format!("Preamp: {:+.1} dB\n", s.preamp_db));
    for (i, b) in s.effective_sound_bands(48_000.0).iter().enumerate() {
        let on = if b.enabled { "ON" } else { "OFF" };
        let kind = match b.kind {
            FilterType::Peak => "PK",
            FilterType::LowShelf => "LSC",
            FilterType::HighShelf | FilterType::TiltShelf => "HSC",
            FilterType::LowPass => "LP",
            FilterType::HighPass => "HP",
            FilterType::BandPass => "BP",
            FilterType::Notch => "NO",
            FilterType::AllPass => "AP",
        };
        out.push_str(&format!("Filter {}: {} {} Fc {:.1} Hz Gain {:+.2} dB Q {:.2}\n", i + 1, on, kind, b.freq, b.gain_db, b.q));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eqx_dsp::Coeffs;

    const SAMPLE: &str = "Preamp: -6.7 dB\nFilter 1: ON LSC Fc 105 Hz Gain 0.8 dB Q 0.70\nFilter 2: ON PK Fc 193 Hz Gain -6.3 dB Q 0.42\nFilter 3: ON PK Fc 1179 Hz Gain 7.1 dB Q 1.04\nFilter 4: OFF PK Fc 4125 Hz Gain 6.1 dB Q 3.17\nFilter 5: ON HSC Fc 10000 Hz Gain 4.7 dB Q 0.70\nFilter 6: ON XX Fc 1 Hz Gain 1 dB Q 1\n";

    #[test]
    fn parses_real_autoeq_format() {
        let (pre, b) = parse_parametric(SAMPLE).unwrap();
        assert_eq!(pre, -6.7);
        assert_eq!(b.len(), 5);
        assert_eq!(b[0].kind, FilterType::LowShelf);
        assert_eq!((b[2].freq, b[2].gain_db, b[2].q), (1179.0, 7.1, 1.04));
        assert!(!b[3].enabled);
        assert_eq!(b[4].kind, FilterType::HighShelf);
    }

    #[test]
    fn rejects_non_autoeq_text() {
        assert!(parse_parametric("hello\nworld").is_err());
        assert!(parse_parametric("Preamp: abc dB\nFilter 1: ON PK Fc 1 Hz Gain 1 dB Q 1").is_err());
    }

    #[test]
    fn imported_curve_peaks_where_the_file_says() {
        let (pre, bands) = parse_parametric(SAMPLE).unwrap();
        let s = to_settings(pre, bands, &EqSettings::default());
        let total = |f: f64| s.bands.iter().map(|b| Coeffs::design(b, 48_000.0).magnitude_db(f, 48_000.0)).sum::<f64>();
        assert!(total(1179.0) > 5.0, "{}", total(1179.0));
        assert!(total(193.0) < -4.0);
        assert!(total(16_000.0) > 3.0);
        assert_eq!(s.preamp_db, -6.7);
    }


    #[test]
    fn search_matches_source_and_ranks_exact_and_oratory() {
        let entries = vec![
            Entry { name: "Sennheiser HD 650".into(), source: "crinacle".into(), path: "crinacle/over-ear/Sennheiser%20HD%20650".into() },
            Entry { name: "Sennheiser HD 650".into(), source: "oratory1990".into(), path: "oratory1990/over-ear/Sennheiser%20HD%20650".into() },
            Entry { name: "Sennheiser HD 650S".into(), source: "oratory1990".into(), path: "oratory1990/over-ear/Sennheiser%20HD%20650S".into() },
        ];
        let hits = search(&entries, "hd 650");
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].source, "oratory1990");
        assert_eq!(hits[0].name, "Sennheiser HD 650");
        let crin = search(&entries, "650 crinacle");
        assert_eq!(crin.len(), 1);
        assert_eq!(crin[0].source, "crinacle");
    }

    #[test]
    fn stalled_server_times_out_instead_of_hanging() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hold = std::thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(3));
            drop(conn);
        });
        let a = agent(Duration::from_millis(300), Duration::from_millis(300));
        let start = std::time::Instant::now();
        let err = fetch_with(&a, &format!("http://{addr}/INDEX.md")).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        assert!(err.contains("timeout"), "{err}");
        hold.join().unwrap();
    }
}
