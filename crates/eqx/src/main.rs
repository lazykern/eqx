mod apo;
mod autoeq;
mod backup;
mod cli;
mod daemon;
mod eqmodel;
mod presets;
mod proto;
mod spinorama;
mod tui;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use eqx_dsp::{BandParams, EqSettings, FilterType};
use eqx_engine::{Engine, default_output_uid, is_virtual_loopback};

fn write_tone_wav(path: &std::path::Path, freq: f64, amp: f64, secs: f64) {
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
        eprintln!("eqx {cmd} starts its own audio engine, which would capture the running daemon's output (feedback). Stop the daemon first: eqx autostart off && eqx daemon stop");
        return true;
    }
    false
}

fn selftest() -> i32 {
    if refuse_if_daemon("selftest") {
        return 2;
    }
    let tone = std::env::temp_dir().join("eqx-tone-1k.wav");
    write_tone_wav(&tone, 1000.0, 0.15, 16.0);

    let flat = EqSettings { limiter_ceiling_db: 6.0, ..Default::default() };
    let mut engine = match Engine::start(None, &flat, &[]) {
        Ok(e) => e,
        Err(e) => {
            let _ = std::fs::remove_file(&tone);
            println!("FAIL start: {e}");
            return 1;
        }
    };
    println!("engine on {} @ {} Hz", engine.output_uid, engine.sample_rate);

    let mut player = Command::new("afplay").arg(&tone).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("afplay");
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
    let _ = std::fs::remove_file(&tone);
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
    let tone_a = std::env::temp_dir().join("eqx-a.wav");
    let tone_b = std::env::temp_dir().join("eqx-b.wav");
    write_tone_wav(&tone_a, fa, 0.1, 20.0);
    write_tone_wav(&tone_b, fb, 0.1, 20.0);
    let spawn = |f: &std::path::Path| Command::new("afplay").arg(f).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("afplay");
    let mut pa = spawn(&tone_a);
    let mut pb = spawn(&tone_b);
    std::thread::sleep(Duration::from_millis(1500));
    let procs = eqx_engine::list_audio_processes();
    let find = |pid: u32| procs.iter().find(|p| p.pid == pid as i32).cloned();
    let (Some(a), Some(b)) = (find(pa.id()), find(pb.id())) else {
        println!("FAIL: afplay processes not in the audio process list ({} processes listed)", procs.len());
        let _ = pa.kill();
        let _ = pb.kill();
        let _ = pa.wait();
        let _ = pb.wait();
        let _ = std::fs::remove_file(&tone_a);
        let _ = std::fs::remove_file(&tone_b);
        return 1;
    };
    println!("process A obj={} key={} running_output={}; B obj={} key={}", a.object_id, a.key(), a.running_output, b.object_id, b.key());
    let flat = EqSettings { limiter_ceiling_db: 6.0, ..Default::default() };
    let mut engine = match Engine::start(None, &flat, &[vec![a.object_id]]) {
        Ok(e) => e,
        Err(e) => {
            let _ = pa.kill();
            let _ = pb.kill();
            let _ = pa.wait();
            let _ = pb.wait();
            let _ = std::fs::remove_file(&tone_a);
            let _ = std::fs::remove_file(&tone_b);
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
    let _ = std::fs::remove_file(&tone_a);
    let _ = std::fs::remove_file(&tone_b);
    drop(engine);
    println!("{}", if failed == 0 { "APPTEST PASS" } else { "APPTEST FAIL" });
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

const AGENT_LABEL: &str = "dev.lazykern.eqx";

fn agent_plist_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist"))
}

fn launchctl(args: &[&str]) -> bool {
    Command::new("launchctl").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn find_app_bundle(explicit: Option<String>) -> Option<String> {
    if let Some(app) = explicit {
        return Some(app);
    }
    if let Ok(p) = std::env::current_exe() {
        let s = p.to_string_lossy();
        if let Some(i) = s.find(".app/Contents/MacOS/") {
            return Some(s[..i + 4].to_string());
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let user_app = format!("{home}/Applications/eqx.app");
    if std::path::Path::new(&format!("{user_app}/Contents/MacOS/eqx")).exists() {
        return Some(user_app);
    }
    let sys_app = "/Applications/eqx.app".to_string();
    if std::path::Path::new(&format!("{sys_app}/Contents/MacOS/eqx")).exists() {
        return Some(sys_app);
    }
    None
}

fn write_agent_plist(exe: &str) -> Result<(), String> {
    if !std::path::Path::new(exe).exists() {
        return Err(format!("{exe} not found; run `just install` first"));
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let plist = agent_plist_path();
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{AGENT_LABEL}</string>\n<key>ProgramArguments</key><array><string>{exe}</string><string>run</string></array>\n<key>RunAtLoad</key><true/>\n<key>KeepAlive</key><false/>\n<key>StandardOutPath</key><string>{home}/.config/eqx/daemon.log</string>\n<key>StandardErrorPath</key><string>{home}/.config/eqx/daemon.log</string>\n</dict></plist>\n"
    );
    if let Some(dir) = plist.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::create_dir_all(proto::config_dir());
    std::fs::write(&plist, body).map_err(|e| format!("cannot write {}: {e}", plist.display()))
}

pub(crate) fn login_item_enabled() -> bool {
    agent_plist_path().exists()
}

pub(crate) fn set_login_item(on: bool) -> Result<String, String> {
    if on {
        let app = find_app_bundle(None).ok_or_else(|| "eqx.app not found; run `just install` first".to_string())?;
        let exe = format!("{app}/Contents/MacOS/eqx");
        write_agent_plist(&exe)?;
        Ok("start at login: on".into())
    } else {
        match std::fs::remove_file(agent_plist_path()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok("start at login: off".into())
    }
}

pub(crate) fn autostart(cmd: cli::AutostartCmd) -> i32 {
    let uid = Command::new("id").arg("-u").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| s.trim().to_string()).unwrap_or_default();
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{AGENT_LABEL}");
    let plist = agent_plist_path();
    match cmd {
        cli::AutostartCmd::On { app } => {
            let home = std::env::var("HOME").unwrap_or_default();
            let app = find_app_bundle(app).unwrap_or_else(|| format!("{home}/Applications/eqx.app"));
            let exe = format!("{app}/Contents/MacOS/eqx");
            if let Err(e) = write_agent_plist(&exe) {
                eprintln!("{e}");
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
        cli::AutostartCmd::Off => {
            let _ = launchctl(&["bootout", &target]);
            let _ = std::fs::remove_file(&plist);
            println!("autostart off");
            0
        }
        cli::AutostartCmd::Status => {
            let loaded = launchctl(&["print", &target]);
            println!("plist: {}  loaded: {}", if plist.exists() { "yes" } else { "no" }, if loaded { "yes" } else { "no" });
            0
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
        eprintln!("eqx-ui binary not found; build with `just build` or `just install`");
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

const MAX_DAEMON_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Rotates `daemon.log` to `daemon.log.1` when it exceeds 5 MB so launchd logs stay bounded.
fn rotate_daemon_log(config_dir: &std::path::Path) {
    let log = config_dir.join("daemon.log");
    let Ok(meta) = std::fs::metadata(&log) else {
        return;
    };
    if meta.len() > MAX_DAEMON_LOG_BYTES {
        let backup = config_dir.join("daemon.log.1");
        let _ = std::fs::rename(&log, &backup);
    }
}

fn main() {
    use clap::{CommandFactory, Parser};
    if std::env::args_os().nth(1).is_none() {
        let _ = cli::Cli::command().print_help();
        std::process::exit(0);
    }
    let parsed = cli::Cli::parse();
    if matches!(parsed.cmd, cli::Cmd::Run { .. } | cli::Cmd::Daemon(cli::DaemonCmd::Run { .. })) {
        rotate_daemon_log(&proto::config_dir());
    }
    std::process::exit(cli::run(parsed));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestConfigDirGuard(std::path::PathBuf);

    impl TestConfigDirGuard {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("eqx-main-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = Some(dir.clone()));
            Self(dir)
        }
    }

    impl Drop for TestConfigDirGuard {
        fn drop(&mut self) {
            proto::TEST_CONFIG_DIR.with(|c| *c.borrow_mut() = None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rotate_daemon_log_keeps_small_and_rotates_oversized_log() {
        let guard = TestConfigDirGuard::new("rotate-daemon-log");
        let cfg = proto::config_dir();
        assert_eq!(cfg, guard.0);

        let log = cfg.join("daemon.log");
        let backup = cfg.join("daemon.log.1");

        // Missing file is a no-op.
        rotate_daemon_log(&cfg);
        assert!(!log.exists());
        assert!(!backup.exists());

        // Exactly 5 MB does not rotate.
        std::fs::write(&log, vec![b'a'; MAX_DAEMON_LOG_BYTES as usize]).unwrap();
        rotate_daemon_log(&cfg);
        assert!(log.exists());
        assert!(!backup.exists());

        // Over 5 MB rotates to daemon.log.1, overwriting any previous backup.
        std::fs::write(&backup, b"old-backup").unwrap();
        std::fs::write(&log, vec![b'b'; MAX_DAEMON_LOG_BYTES as usize + 1]).unwrap();
        rotate_daemon_log(&cfg);
        assert!(!log.exists());
        assert_eq!(std::fs::metadata(&backup).unwrap().len(), MAX_DAEMON_LOG_BYTES + 1);
    }
}
