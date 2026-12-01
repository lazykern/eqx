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
    let mut preamp = 0.0;
    let mut bands = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Preamp:") {
            preamp = rest.trim().trim_end_matches("dB").trim().parse::<f64>().map_err(|e| format!("bad preamp {rest:?}: {e}"))?;
            continue;
        }
        if !line.starts_with("Filter") {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some(on_idx) = toks.iter().position(|t| *t == "ON" || *t == "OFF") else { continue };
        let enabled = toks[on_idx] == "ON";
        let Some(kind_tok) = toks.get(on_idx + 1) else { continue };
        let kind = match *kind_tok {
            "PK" | "PEQ" | "MODAL" => FilterType::Peak,
            "LSC" | "LS" => FilterType::LowShelf,
            "HSC" | "HS" => FilterType::HighShelf,
            "LP" | "LPQ" => FilterType::LowPass,
            "HP" | "HPQ" => FilterType::HighPass,
            "BP" => FilterType::BandPass,
            "NO" => FilterType::Notch,
            "AP" => FilterType::AllPass,
            _ => continue,
        };
        let num_after = |key: &str| -> Option<f64> { toks.iter().position(|t| *t == key).and_then(|i| toks.get(i + 1)).and_then(|v| v.parse().ok()) };
        let Some(freq) = num_after("Fc") else { continue };
        let gain = num_after("Gain").unwrap_or(0.0);
        let q = num_after("Q").unwrap_or(std::f64::consts::FRAC_1_SQRT_2);
        let mut b = BandParams::new(kind, freq, gain, q);
        b.enabled = enabled;
        bands.push(b);
    }
    if bands.is_empty() {
        return Err("no filters found; expected AutoEq ParametricEQ.txt format".into());
    }
    bands.truncate(MAX_BANDS);
    Ok((preamp, bands))
}

pub fn to_settings(preamp: f64, bands: Vec<BandParams>, base: &EqSettings) -> EqSettings {
    EqSettings { bands, preamp_db: preamp, auto_preamp: false, ..base.clone() }
}

pub fn parse_index(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|l| {
            let l = l.strip_prefix("- [")?;
            let (name, rest) = l.split_once("](./")?;
            let (path, rest) = rest.split_once(')')?;
            let source = rest.trim().strip_prefix("by ")?.to_string();
            Some(Entry { name: name.to_string(), source, path: path.to_string() })
        })
        .collect()
}

pub fn search<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    let mut hits: Vec<&Entry> = entries.iter().filter(|e| words.iter().all(|w| e.name.to_lowercase().contains(w))).collect();
    hits.sort_by_key(|e| (e.name.len(), !e.source.starts_with("oratory1990")));
    hits
}

pub fn entry_url(e: &Entry) -> Option<String> {
    let last = e.path.rsplit('/').next()?;
    Some(format!("{BASE}/{}/{last}%20ParametricEQ.txt", e.path))
}

fn fetch(url: &str) -> Result<String, String> {
    fetch_with(&AGENT, url)
}

fn fetch_with(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    agent.get(url).call().map_err(|e| format!("fetch {url}: {e}"))?.body_mut().read_to_string().map_err(|e| format!("fetch {url}: {e}"))
}

pub fn fetch_index() -> Result<Vec<Entry>, String> {
    Ok(parse_index(&fetch(&format!("{BASE}/INDEX.md"))?))
}

pub fn fetch_index_cached() -> Result<Vec<Entry>, String> {
    let cache = crate::proto::config_dir().join("autoeq_index.md");
    let max_age = std::time::Duration::from_secs(7 * 24 * 3600);
    if let Ok(meta) = std::fs::metadata(&cache)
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

pub fn export_parametric(s: &EqSettings) -> String {
    let mut out = format!("Preamp: {:+.1} dB\n", s.preamp_db);
    for (i, b) in s.bands.iter().enumerate() {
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

pub fn fetch_entry(e: &Entry) -> Result<(f64, Vec<BandParams>), String> {
    parse_parametric(&fetch(&entry_url(e).ok_or("bad entry")?)?)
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
    fn index_search_and_urls() {
        let idx = "# Index\n- [Sennheiser HD 650](./oratory1990/over-ear/Sennheiser%20HD%20650) by oratory1990\n- [Sennheiser HD 650](./crinacle/GRAS%2043AG-7%20over-ear/Sennheiser%20HD%20650) by crinacle on GRAS 43AG-7\n- [Sony WH-1000XM4](./oratory1990/over-ear/Sony%20WH-1000XM4) by oratory1990\n";
        let entries = parse_index(idx);
        assert_eq!(entries.len(), 3);
        let hits = search(&entries, "hd 650");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].source, "oratory1990");
        assert_eq!(
            entry_url(hits[0]).unwrap(),
            "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results/oratory1990/over-ear/Sennheiser%20HD%20650/Sennheiser%20HD%20650%20ParametricEQ.txt"
        );
        assert!(search(&entries, "nonexistent").is_empty());
    }

    #[test]
    fn shared_agent_has_bounded_timeouts() {
        let t = AGENT.config().timeouts();
        assert_eq!(t.connect, Some(CONNECT_TIMEOUT));
        assert_eq!(t.global, Some(GLOBAL_TIMEOUT));
        assert!(GLOBAL_TIMEOUT < Duration::from_secs(15), "must finish before the UI's 15 s client timeout");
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
