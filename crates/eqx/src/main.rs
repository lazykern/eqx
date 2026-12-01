mod autoeq;
mod daemon;
mod menubar;
mod presets;
mod proto;
mod tui;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use eqx_dsp::{BandParams, EqSettings, FilterType};
use eqx_engine::{Engine, default_output_uid, is_virtual_loopback};

fn write_tone_wav(path: &str, freq: f64, amp: f64, secs: f64) {
    let sr = 48_000u32;
    let n = (secs * sr as f64) as u32;
    let mut data = Vec::with_capacity(n as usize * 4);
    for i in 0..n {
        let s = (amp * (2.0 * std::f64::consts::PI * freq * i as f64 / sr as f64).sin() * 32767.0) as i16;
        data.extend_from_slice(&s.to_le_bytes());
        data.extend_from_slice(&s.to_le_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out).unwrap();
}

fn measure(engine: &Engine, window: Duration) -> Option<(f64, f64)> {
    let a = engine.meters();
    std::thread::sleep(window);
    engine.meters().window_since(&a)
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

fn daemon_running() -> bool {
    std::os::unix::net::UnixStream::connect(proto::socket_path()).is_ok()
}

fn refuse_if_daemon(cmd: &str) -> bool {
    if daemon_running() {
        eprintln!("eqx {cmd} starts its own audio engine, which would capture the running daemon's output (feedback). Stop the daemon first: eqx autostart off && pkill -f eqx.app/Contents/MacOS/eqx");
        return true;
    }
    false
}

fn selftest() -> i32 {
    if refuse_if_daemon("selftest") {
        return 2;
    }
    let tone = "/tmp/eqx-tone-1k.wav";
    write_tone_wav(tone, 1000.0, 0.15, 16.0);

    let flat = EqSettings { limiter_ceiling_db: 6.0, ..Default::default() };
    let mut engine = match Engine::start(None, &flat, &[]) {
        Ok(e) => e,
        Err(e) => {
            println!("FAIL start: {e}");
            return 1;
        }
    };
    println!("engine on {} @ {} Hz", engine.output_uid, engine.sample_rate);

    let mut player = Command::new("afplay").arg(tone).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("afplay");
    std::thread::sleep(Duration::from_millis(1500));

    let cases: Vec<(&str, EqSettings, f64)> = vec![
        ("flat", flat.clone(), 0.0),
        (
            "peak +6 dB @1k",
            EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)], limiter_ceiling_db: 6.0, ..Default::default() },
            6.0,
        ),
        (
            "peak -9 dB @1k",
            EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, -9.0, 1.0)], limiter_ceiling_db: 6.0, ..Default::default() },
            -9.0,
        ),
        ("preamp -6 dB", EqSettings { preamp_db: -6.0, limiter_ceiling_db: 6.0, ..Default::default() }, -6.0),
        ("flat again", flat.clone(), 0.0),
    ];

    let mut failed = 0;
    for (name, settings, expect) in cases {
        engine.set_settings(settings).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        match measure(&engine, Duration::from_millis(1800)) {
            Some((i, o)) if i > 1e-4 => {
                let g = db(o / i);
                let ok = (g - expect).abs() < 0.3;
                println!("{} {name}: in_rms={i:.4} gain={g:+.2} dB (expect {expect:+.1})", if ok { "PASS" } else { "FAIL" });
                if !ok {
                    failed += 1;
                }
            }
            Some((i, _)) => {
                println!("FAIL {name}: no signal captured (in_rms={i:.6}). Permission denied or tone not playing?");
                failed += 1;
            }
            None => {
                println!("FAIL {name}: no audio callbacks");
                failed += 1;
            }
        }
    }
    let _ = player.kill();
    let _ = player.wait();
    let snap = engine.meters();
    println!("callbacks={} samples={} unsupported={}", snap.callbacks, snap.samples, snap.unsupported);
    drop(engine);
    println!("{}", if failed == 0 { "SELFTEST PASS" } else { "SELFTEST FAIL" });
    failed
}

fn apptest() -> i32 {
    use eqx_dsp::spectrum::Analyzer;
    if refuse_if_daemon("apptest") {
        return 2;
    }
    let (fa, fb) = (1000.0, 3000.0);
    write_tone_wav("/tmp/eqx-a.wav", fa, 0.1, 20.0);
    write_tone_wav("/tmp/eqx-b.wav", fb, 0.1, 20.0);
    let spawn = |f: &str| Command::new("afplay").arg(f).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("afplay");
    let mut pa = spawn("/tmp/eqx-a.wav");
    let mut pb = spawn("/tmp/eqx-b.wav");
    std::thread::sleep(Duration::from_millis(1500));
    let procs = eqx_engine::list_audio_processes();
    let find = |pid: u32| procs.iter().find(|p| p.pid == pid as i32).cloned();
    let (Some(a), Some(b)) = (find(pa.id()), find(pb.id())) else {
        println!("FAIL: afplay processes not in the audio process list ({} processes listed)", procs.len());
        let _ = pa.kill();
        let _ = pb.kill();
        let _ = pa.wait();
        let _ = pb.wait();
        return 1;
    };
    println!("process A obj={} key={} running_output={}; B obj={} key={}", a.object_id, a.key(), a.running_output, b.object_id, b.key());
    let flat = EqSettings { limiter_ceiling_db: 6.0, ..Default::default() };
    let mut engine = match Engine::start(None, &flat, &[vec![a.object_id]]) {
        Ok(e) => e,
        Err(e) => {
            println!("FAIL start: {e}");
            return 1;
        }
    };
    let mut an = Analyzer::new(engine.sample_rate);
    let mut buf = Vec::new();
    let mut levels = |engine: &mut Engine| -> (f64, f64) {
        std::thread::sleep(Duration::from_millis(400));
        engine.drain_spectrum_samples(&mut buf);
        buf.clear();
        std::thread::sleep(Duration::from_millis(500));
        engine.drain_spectrum_samples(&mut buf);
        an.push(&buf);
        let bands = an.compute(300.0).to_vec();
        let at = |f: f64| (0..bands.len()).filter(|i| (Analyzer::band_center_hz(*i) / f).log2().abs() < 0.12).map(|i| bands[i]).fold(-120.0f32, f32::max) as f64;
        (at(fa), at(fb))
    };
    for (slot, g) in [(0usize, 0.0f32), (1, 0.0)] {
        engine.set_slot_gain(0, 1.0);
        engine.set_slot_gain(1, 1.0);
        engine.set_slot_gain(slot, g);
        let (la, lb) = levels(&mut engine);
        println!("DIAG slot {slot} muted: tone A(1k) {la:.1} dB, tone B(3k) {lb:.1} dB");
    }
    engine.set_slot_gain(0, 1.0);
    engine.set_slot_gain(1, 1.0);
    let mut failed = 0;
    let mut check = |name: &str, ok: bool, detail: String| {
        println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failed += 1;
        }
    };
    let s0 = engine.meters();
    let (a0, b0) = levels(&mut engine);
    let s1 = engine.meters();
    let n = (s1.samples - s0.samples) as f64 / 2.0 * 2.0;
    println!("input buffers per callback={} ; per-tap rms: {:?}", s1.input_buffers, (0..2).map(|t| ((s1.tap_sumsq[t] - s0.tap_sumsq[t]) / n).sqrt()).collect::<Vec<_>>());
    check("both apps audible, equal level", a0 > -26.0 && b0 > -26.0 && (a0 - b0).abs() < 1.5, format!("A {a0:.1} dB, B {b0:.1} dB (tone peak -20 dBFS)"));
    engine.set_app_gain(0, 0.5);
    let (a1, b1) = levels(&mut engine);
    check("app A at 0.5 gives -6 dB, B unchanged", (a1 - a0 + 6.02).abs() < 1.5 && (b1 - b0).abs() < 1.0, format!("A {a1:.1} ({:+.1}), B {b1:.1} ({:+.1})", a1 - a0, b1 - b0));
    engine.set_app_gain(0, 0.0);
    let (a2, b2) = levels(&mut engine);
    check("app A muted, B unchanged", a2 < a0 - 40.0 && (b2 - b0).abs() < 1.0, format!("A {a2:.1}, B {b2:.1}"));
    engine.set_app_gain(0, 1.0);
    let (a3, b3) = levels(&mut engine);
    check("app A restored", (a3 - a0).abs() < 1.5 && (b3 - b0).abs() < 1.0, format!("A {a3:.1}, B {b3:.1}"));
    let snap = engine.meters();
    println!("callbacks={} unsupported={}", snap.callbacks, snap.unsupported);
    let _ = pa.kill();
    let _ = pb.kill();
    let _ = pa.wait();
    let _ = pb.wait();
    drop(engine);
    println!("{}", if failed == 0 { "APPTEST PASS" } else { "APPTEST FAIL" });
    failed
}

fn menubar_test() -> i32 {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSMenuItem;
    use proto::{Client, Request};
    let Some(mtm) = MainThreadMarker::new() else {
        println!("FAIL: not on main thread");
        return 1;
    };
    if !daemon_running() {
        println!("FAIL: daemon must be running (the menu is a client of it)");
        return 1;
    }
    let bar = menubar::install(mtm);
    let titles = bar.titles();
    println!("menu: {titles:?}");
    let mut failed = 0;
    let mut check = |name: &str, ok: bool| {
        println!("{} {name}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failed += 1;
        }
    };
    check("menu has expected entries", ["Equalizer enabled", "Presets", "Start at login", "Quit eqx"].iter().all(|t| titles.iter().any(|x| x == t)));
    let bypass = || Client::connect().ok().and_then(|mut c| c.call(&Request::Get).ok()).and_then(|r| r.settings).map(|s| s.bypass);
    let before = bypass();
    let idx = titles.iter().position(|t| t == "Equalizer enabled").unwrap_or(0) as isize;
    bar.menu.performActionForItemAtIndex(idx);
    let toggled = bypass();
    check("clicking 'Equalizer enabled' toggles bypass in the daemon", before.is_some() && toggled == before.map(|b| !b));
    bar.refresh();
    let item: Option<objc2::rc::Retained<NSMenuItem>> = bar.menu.itemAtIndex(idx);
    check("checkmark follows state after refresh", item.map(|i| i.state() == if toggled == Some(true) { 0 } else { 1 }).unwrap_or(false));
    bar.menu.performActionForItemAtIndex(idx);
    check("clicking again restores", bypass() == before);
    let presets_idx = titles.iter().position(|t| t == "Presets").unwrap_or(0) as isize;
    let sub = bar.menu.itemAtIndex(presets_idx).and_then(|i| i.submenu());
    let names: Vec<String> = sub.as_ref().map(|m| (0..m.numberOfItems()).filter_map(|i| m.itemAtIndex(i).map(|x| x.title().to_string())).collect()).unwrap_or_default();
    println!("presets submenu: {} items", names.len());
    check("presets submenu lists built-in presets", names.iter().any(|n| n == "Bass boost") && names.iter().any(|n| n == "Flat"));
    if let Some(m) = &sub {
        let bi = names.iter().position(|n| n == "Bass boost").unwrap_or(0) as isize;
        m.performActionForItemAtIndex(bi);
        let pre = Client::connect().ok().and_then(|mut c| c.call(&Request::Get).ok()).and_then(|r| r.settings).map(|s| s.preamp_db);
        check("clicking a preset loads it in the daemon (Bass boost has -6 dB preamp)", pre == Some(-6.0));
        let fi = names.iter().position(|n| n == "Flat").unwrap_or(0) as isize;
        m.performActionForItemAtIndex(fi);
    }
    println!("{}", if failed == 0 { "MENUBAR PASS" } else { "MENUBAR FAIL" });
    failed
}

fn doctor_via_daemon() -> i32 {
    use proto::{Client, Request};
    let mut client = match Client::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let status = |c: &mut Client| c.call(&Request::Status).ok().and_then(|r| r.status);
    let Some(st) = status(&mut client) else {
        println!("! daemon did not answer");
        return 1;
    };
    println!("daemon running; output {:?} @ {} Hz", st.output_uid, st.sample_rate);
    if st.output_uid.is_empty() {
        println!("! daemon has no engine (virtual output selected, or capture failed to start)");
        return 1;
    }
    let mut player = Command::new("afplay").arg("/System/Library/Sounds/Glass.aiff").stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    let t = Instant::now();
    let mut peak = 0f64;
    while t.elapsed() < Duration::from_millis(2500) {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(s) = status(&mut client) {
            peak = peak.max(s.in_rms);
        }
    }
    if let Some(p) = player.as_mut() {
        let _ = p.kill();
        let _ = p.wait();
    }
    if peak > 1e-4 {
        println!("ok: daemon captured system audio (peak rms {peak:.4})");
        0
    } else {
        println!("! daemon captured no audio: grant System Audio Recording to eqx in System Settings > Privacy & Security, or nothing was playing");
        1
    }
}

fn doctor() -> i32 {
    if daemon_running() {
        return doctor_via_daemon();
    }
    println!("macOS output: {:?}", default_output_uid());
    if let Ok(u) = default_output_uid()
        && is_virtual_loopback(&u) {
            println!("! default output is a virtual loopback device; switch to real hardware");
            return 1;
        }
    let flat = EqSettings::default();
    match Engine::start(None, &flat, &[]) {
        Ok(e) => {
            let mut player = Command::new("afplay").arg("/System/Library/Sounds/Glass.aiff").stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
            let t = Instant::now();
            let mut peak = 0f64;
            let mut last = e.meters();
            while t.elapsed() < Duration::from_millis(2500) {
                std::thread::sleep(Duration::from_millis(100));
                let now = e.meters();
                if let Some((i, _)) = now.window_since(&last) {
                    peak = peak.max(i);
                }
                last = now;
            }
            if let Some(p) = player.as_mut() {
                let _ = p.kill();
                let _ = p.wait();
            }
            if peak > 1e-4 {
                println!("ok: captured system audio (peak rms {peak:.4})");
                0
            } else {
                println!("! no audio captured: grant System Audio Recording to eqx in System Settings > Privacy & Security, or nothing was playing");
                let _ = Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture").status();
                1
            }
        }
        Err(e) => {
            println!("! engine failed: {e}");
            1
        }
    }
}

fn autoeq_cmd(args: &[String]) -> i32 {
    use proto::{Client, Request};
    let send = |req: Request, done: &str| -> i32 {
        let mut client = match Client::connect() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        };
        match client.call(&req) {
            Ok(r) if r.ok => {
                println!("{done}");
                0
            }
            Ok(r) => {
                eprintln!("{}", r.error.unwrap_or_default());
                1
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    };
    let apply = |preamp_db: f64, bands: Vec<eqx_dsp::BandParams>, label: &str| -> i32 {
        let n = bands.len();
        let correction = eqx_dsp::Correction { name: label.to_string(), enabled: true, preamp_db, bands };
        send(Request::SetCorrection { correction: Some(correction) }, &format!("applied {label} as headphone correction for the current output: {n} filters, preamp {preamp_db:+.1} dB"))
    };
    match args.first().map(String::as_str) {
        Some("clear") => send(Request::SetCorrection { correction: None }, "removed headphone correction for the current output"),
        Some("file") if args.len() > 1 => match std::fs::read_to_string(&args[1]).map_err(|e| e.to_string()).and_then(|t| autoeq::parse_parametric(&t)) {
            Ok((pre, bands)) => apply(pre, bands, &args[1]),
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        Some("search") | Some("apply") | Some("save") if args.len() > 1 => {
            let apply_mode = args[0] == "apply";
            let save_mode = args[0] == "save";
            let mut rest: Vec<String> = args[1..].to_vec();
            let mut save_as: Option<String> = None;
            if let Some(i) = rest.iter().position(|a| a == "--as") {
                save_as = rest.get(i + 1).cloned();
                rest.truncate(i);
            }
            let (pick, query) = match rest.last().and_then(|a| a.parse::<usize>().ok()) {
                Some(n) if rest.len() > 1 => (n, rest[..rest.len() - 1].join(" ")),
                _ => (1, rest.join(" ")),
            };
            let entries = match autoeq::fetch_index() {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("{e}");
                    return 1;
                }
            };
            let hits = autoeq::search(&entries, &query);
            if hits.is_empty() {
                eprintln!("no AutoEq profile matches {query:?}");
                return 1;
            }
            if !apply_mode && !save_mode {
                for (i, h) in hits.iter().take(15).enumerate() {
                    println!("{:>2}. {}  (by {})", i + 1, h.name, h.source);
                }
                return 0;
            }
            let Some(entry) = hits.get(pick.saturating_sub(1)) else {
                eprintln!("only {} matches", hits.len());
                return 1;
            };
            match autoeq::fetch_entry(entry) {
                Ok((pre, bands)) if save_mode => {
                    let name = save_as.unwrap_or_else(|| entry.name.clone());
                    let n = bands.len();
                    match presets::save(&name, &autoeq::to_settings(pre, bands, &EqSettings::default())) {
                        Ok(()) => {
                            println!("saved preset {name:?} from {} (by {}): {n} filters, preamp {pre:+.1} dB", entry.name, entry.source);
                            0
                        }
                        Err(e) => {
                            eprintln!("{e}");
                            1
                        }
                    }
                }
                Ok((pre, bands)) => apply(pre, bands, &format!("{} (by {})", entry.name, entry.source)),
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        _ => {
            eprintln!("usage: eqx autoeq search <name> | apply <name> [n] | file <ParametricEQ.txt> | clear | save <name> [n] [--as <preset>]");
            2
        }
    }
}

const AGENT_LABEL: &str = "dev.lazykern.eqx";

fn agent_plist_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist"))
}

fn launchctl(args: &[&str]) -> bool {
    Command::new("launchctl").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

pub(crate) fn login_item_enabled() -> bool {
    agent_plist_path().exists()
}

pub(crate) fn set_login_item(on: bool) -> Result<String, String> {
    if on {
        let app = std::env::current_exe().ok().and_then(|p| {
            let s = p.to_string_lossy().to_string();
            s.find(".app/Contents/MacOS/").map(|i| s[..i + 4].to_string())
        });
        let args: Vec<String> = std::iter::once("on".to_string()).chain(app).collect();
        if autostart(&args) == 0 { Ok("start at login: on".into()) } else { Err("could not enable start at login".into()) }
    } else {
        std::fs::remove_file(agent_plist_path()).map_err(|e| e.to_string())?;
        Ok("start at login: off".into())
    }
}

fn autostart(args: &[String]) -> i32 {
    let uid = Command::new("id").arg("-u").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| s.trim().to_string()).unwrap_or_default();
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{AGENT_LABEL}");
    let plist = agent_plist_path();
    match args.first().map(String::as_str) {
        Some("on") => {
            let app = args.get(1).cloned().unwrap_or_else(|| format!("{}/Applications/eqx.app", std::env::var("HOME").unwrap_or_default()));
            let exe = format!("{app}/Contents/MacOS/eqx");
            if !std::path::Path::new(&exe).exists() {
                eprintln!("{exe} not found; run ./bundle.sh install first, or pass the path to eqx.app");
                return 1;
            }
            let home = std::env::var("HOME").unwrap_or_default();
            let body = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{AGENT_LABEL}</string>\n<key>ProgramArguments</key><array><string>{exe}</string><string>run</string></array>\n<key>RunAtLoad</key><true/>\n<key>KeepAlive</key><false/>\n<key>StandardOutPath</key><string>{home}/.config/eqx/daemon.log</string>\n<key>StandardErrorPath</key><string>{home}/.config/eqx/daemon.log</string>\n</dict></plist>\n"
            );
            if let Some(dir) = plist.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::create_dir_all(proto::config_dir());
            if let Err(e) = std::fs::write(&plist, body) {
                eprintln!("cannot write {}: {e}", plist.display());
                return 1;
            }
            let _ = launchctl(&["bootout", &target]);
            if launchctl(&["bootstrap", &domain, &plist.to_string_lossy()]) {
                println!("autostart on: {exe} starts at login (and now)");
                0
            } else {
                eprintln!("launchctl bootstrap failed; plist written to {}", plist.display());
                1
            }
        }
        Some("off") => {
            let _ = launchctl(&["bootout", &target]);
            let _ = std::fs::remove_file(&plist);
            println!("autostart off");
            0
        }
        Some("status") => {
            let loaded = launchctl(&["print", &target]);
            println!("plist: {}  loaded: {}", if plist.exists() { "yes" } else { "no" }, if loaded { "yes" } else { "no" });
            0
        }
        _ => {
            eprintln!("usage: eqx autostart on [path/to/eqx.app] | off | status");
            2
        }
    }
}

fn ctl(args: &[String]) -> i32 {
    use proto::{Client, Request};
    let req = match args.first().map(String::as_str) {
        Some("status") => Request::Status,
        Some("get") => Request::Get,
        Some("presets") => Request::ListPresets,
        Some("apps") => Request::ListApps,
        Some("outputs") => Request::ListOutputs,
        Some("corrections") => Request::ListCorrections,
        Some("quit") => Request::Quit,
        Some("output") if args.len() > 1 => Request::SetOutput { uid: args[1..].join(" ") },
        Some("au-list") => Request::ListAudioUnits,
        Some("au-add") if args.len() > 2 => Request::AddAudioUnit { subtype: args[1].clone(), manufacturer: args[2].clone() },
        Some("appvol") if args.len() > 2 => match args[2].parse::<f64>() {
            Ok(g) => Request::SetAppVolume { key: args[1].clone(), gain: g },
            Err(_) => {
                eprintln!("gain must be a number, 1.0 = 100%");
                return 2;
            }
        },
        Some("appclear") if args.len() > 1 => Request::ClearApp { key: args[1].clone() },
        Some("response") if args.len() > 1 => {
            let f: f64 = args[1].parse().unwrap_or(1000.0);
            let r = Client::connect().and_then(|mut c| {
                let s = c.call(&Request::Get)?.settings.unwrap_or_default();
                let sr = c.call(&Request::Status)?.status.map(|s| s.sample_rate).filter(|r| *r > 0.0).unwrap_or(48_000.0);
                Ok((s, sr))
            });
            return match r {
                Ok((s, sr)) => {
                    let db: f64 = if s.bypass { 0.0 } else { s.preamp_db + s.bands.iter().map(|b| eqx_dsp::Coeffs::design(b, sr).magnitude_db(f, sr)).sum::<f64>() };
                    println!("{db:.2}");
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            };
        }
        Some("load") if args.len() > 1 => {
            let mut scope = proto::LoadScope::All;
            let mut parts: Vec<&str> = Vec::new();
            for a in &args[1..] {
                match a.as_str() {
                    "--eq" => scope = proto::LoadScope::EqOnly,
                    "--fx" => scope = proto::LoadScope::FxOnly,
                    _ => parts.push(a.as_str()),
                }
            }
            Request::LoadPreset { name: parts.join(" "), scope }
        }
        Some("save") if args.len() > 1 => Request::SavePreset { name: args[1..].join(" ") },
        Some("delete-preset") if args.len() > 1 => Request::DeletePreset { name: args[1..].join(" ") },
        Some("device-profiles") => Request::ListDeviceProfiles,
        Some("bind-device") if args.len() > 2 => Request::SetDeviceProfile { uid: args[1].clone(), preset: Some(args[2..].join(" ")) },
        Some("unbind-device") if args.len() > 1 => Request::SetDeviceProfile { uid: args[1].clone(), preset: None },
        Some("export") => {
            return match Client::connect().and_then(|mut c| c.call(&Request::Get)) {
                Ok(r) if r.ok => {
                    if let Some(s) = r.settings {
                        print!("{}", autoeq::export_parametric(&s));
                    }
                    0
                }
                Ok(r) => {
                    eprintln!("{}", r.error.unwrap_or_default());
                    1
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            };
        }
        Some("set") if args.len() > 1 => match serde_json::from_str::<serde_json::Value>(&args[1]) {
            Ok(s) if s.is_object() => Request::Set { settings: s, transient: false },
            Ok(_) => {
                eprintln!("bad settings json: expected an object");
                return 2;
            }
            Err(e) => {
                eprintln!("bad settings json: {e}");
                return 2;
            }
        },
        _ => {
            eprintln!("usage: eqx ctl status|get|presets|apps|outputs|output <uid>|au-list|au-add <subtype> <manufacturer>|appvol <key> <gain>|appclear <key>|response <hz>|load <name> [--eq|--fx]|save <name>|delete-preset <name>|device-profiles|bind-device <uid> <preset>|unbind-device <uid>|export|set '<json>'");
            return 2;
        }
    };
    match Client::connect().and_then(|mut c| c.call(&req)) {
        Ok(r) => {
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            if r.ok { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

pub(crate) fn ui_binary() -> Option<std::path::PathBuf> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("eqx-ui"));
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(std::path::PathBuf::from(&home).join("Applications/eqx.app/Contents/MacOS/eqx-ui"));
    }
    candidates.push(std::path::PathBuf::from("/Applications/eqx.app/Contents/MacOS/eqx-ui"));
    candidates.into_iter().find(|p| p.exists())
}

pub(crate) fn launch_ui(args: &[String]) -> i32 {
    let Some(bin) = ui_binary() else {
        eprintln!("eqx-ui binary not found; build with ./bundle.sh or ./bundle.sh install");
        return 1;
    };
    let mut cmd = Command::new(&bin);
    if args.is_empty() {
        cmd.arg("--window");
    } else {
        cmd.args(args);
    }
    match cmd.spawn() {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("failed to launch {}: {e}", bin.display());
            1
        }
    }
}

fn main() {
    let code = match std::env::args().nth(1).as_deref() {
        Some("selftest") => selftest(),
        Some("doctor") => doctor(),
        Some("menubar-test") => menubar_test(),
        Some("apptest") => apptest(),
        Some("run") | None => daemon::run(std::env::args().any(|a| a == "--no-menubar")),
        Some("tui") => tui::run(),
        Some("ui") => launch_ui(&std::env::args().skip(2).collect::<Vec<_>>()),
        Some("autostart") => autostart(&std::env::args().skip(2).collect::<Vec<_>>()),
        Some("autoeq") => autoeq_cmd(&std::env::args().skip(2).collect::<Vec<_>>()),
        Some("ctl") => ctl(&std::env::args().skip(2).collect::<Vec<_>>()),
        Some(other) => {
            eprintln!("unknown command {other}; use: run | tui | ui | ctl | autoeq | autostart | doctor | selftest");
            2
        }
    };
    std::process::exit(code);
}
