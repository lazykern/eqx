use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use eqx_dsp::{BandParams, ChannelMode, Correction, EqSettings, FilterType};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::presets;
use crate::eqmodel::default_bands;
use crate::proto::{AppInfo, AuItem, AutoEqHit, CallApp, EngineHealth, EngineState, EqType, OutputItem, PROTO_VERSION, PresetKind, Request, ResetScope, Response, Slot, StateEvent, Status};
use crate::tui::input::{apply_state, apply_status, disconnected, handle_key, handle_mouse, help_chain, palette_matches, parse_value, picker, refresh, refresh_tab_data, tab_chain};
use crate::tui::keymap::{self, BINDINGS, Ctx, HelpLine, parse_seq};
use crate::tui::state::{Api, App, EditKind, EqViewMode, Modal, SpectrumMode, Tab};
use crate::tui::theme::ThemeKind;
use crate::tui::views::draw;
use crate::tui::widgets::curve;

struct Fake {
    sent: Vec<Request>,
    fail: bool,
    remote: Option<EqSettings>,
    corr: Option<Correction>,
    library: BTreeMap<String, Correction>,
    rev: u64,
    stale: bool,
    off: Vec<String>,
    fallback: Option<String>,
    fallback_fx: Option<String>,
}

impl Fake {
    fn new() -> Self {
        Self { sent: vec![], fail: false, remote: None, corr: None, library: BTreeMap::new(), rev: 0, stale: false, off: vec![], fallback: None, fallback_fx: None }
    }

    fn corrections(&self) -> BTreeMap<String, Correction> {
        self.corr.iter().map(|c| ("spk".to_string(), c.clone())).collect()
    }

    fn set_corr(&mut self, c: Option<Correction>) -> Response {
        if let Some(c) = &c {
            self.library.insert(c.name.clone(), Correction { enabled: true, ..c.clone() });
        }
        self.corr = c;
        let mut r = Response::ok();
        r.settings = Some(EqSettings { correction: self.corr.clone(), ..presets::graphic_10_flat() });
        r.corrections = Some(self.corrections());
        r.library = Some(self.library.clone());
        r
    }
}

fn corr(name: &str, n: usize) -> Correction {
    Correction { name: name.into(), enabled: true, preamp_db: -3.0, bands: vec![BandParams::new(FilterType::Peak, 1000.0, -2.0, 1.0); n], ..Default::default() }
}

impl Api for Fake {
    fn call(&mut self, req: &Request) -> Result<Response, String> {
        self.sent.push(req.clone());
        if self.fail {
            return Err("daemon gone".into());
        }
        if self.stale && matches!(req, Request::Set { base_rev: Some(_), .. }) {
            self.stale = false;
            return Ok(Response { code: Some("stale".into()), rev: Some(self.rev), ..Response::err("stale") });
        }
        if !matches!(req, Request::Get | Request::Status | Request::ListPresets | Request::ListOutputs | Request::ListApps | Request::ListCorrections | Request::ListDeviceProfiles) {
            self.rev += 1;
        }
        let mut r = self.answer(req)?;
        r.rev = Some(self.rev);
        Ok(r)
    }

    fn call_slow(&mut self, req: &Request) -> Result<Response, String> {
        self.call(req)
    }
}

impl Fake {
    fn answer(&mut self, req: &Request) -> Result<Response, String> {
        let mut r = Response::ok();
        match req {
            Request::Set { settings, .. } => r.settings = serde_json::from_value(settings.clone()).ok(),
            Request::Get => r.settings = self.remote.clone(),
            Request::Calls { bypass } => {
                r.calls_bypass = *bypass;
                r.calls = Some(vec![]);
            }
            Request::Reset { scope } => {
                let flat = EqSettings { auto_preamp: true, ..presets::graphic_10_flat() };
                r.settings = Some(if *scope == ResetScope::Effects { EqSettings { effects: vec![], ..presets::graphic_10_flat() } } else { flat });
            }
            Request::ListPresets => {
                let eq = vec!["Flat".into(), "Bass boost".into()];
                r.presets = Some(eq.clone());
                r.eq_presets = Some(eq);
                r.fx_presets = Some(vec!["Warm analog".into(), "Late night".into()]);
            }
            Request::LoadPreset { name, kind } => {
                match kind {
                    PresetKind::Eq => {
                        if let Ok(p) = presets::load_eq_preset(name) {
                            r.settings = Some(p.to_settings());
                        }
                    }
                    PresetKind::Fx => {
                        if let Ok(p) = presets::load_fx_preset(name) {
                            r.settings = Some(EqSettings { effects: p.effects, ..presets::graphic_10_flat() });
                        }
                    }
                }
            }
            Request::ListOutputs => {
                r.outputs = Some(vec![
                    OutputItem { uid: "spk".into(), name: "MacBook Pro Speakers".into(), is_default: true },
                    OutputItem { uid: "hp".into(), name: "Headphones".into(), is_default: false },
                ]);
            }
            Request::ListDeviceProfiles => {
                r.device_profiles = Some(BTreeMap::from([("hp".into(), "Bass boost".into())]));
                r.device_fx_profiles = Some(BTreeMap::new());
                r.device_off = Some(self.off.clone());
                r.fallback_preset = self.fallback.clone();
                r.fallback_fx_preset = self.fallback_fx.clone();
            }
            Request::SetDeviceOff { uid, off } => {
                self.off.retain(|u| u != uid);
                if *off {
                    self.off.push(uid.clone());
                }
                r.device_profiles = Some(BTreeMap::new());
                r.device_fx_profiles = Some(BTreeMap::new());
                r.device_off = Some(self.off.clone());
                r.fallback_preset = self.fallback.clone();
                r.fallback_fx_preset = self.fallback_fx.clone();
            }
            Request::SetFallbackPreset { preset, kind } => {
                let err = match kind {
                    PresetKind::Eq => preset.as_deref().is_some_and(|p| presets::load_eq_preset(p).is_err()),
                    PresetKind::Fx => preset.as_deref().is_some_and(|p| presets::load_fx_preset(p).is_err()),
                };
                if err {
                    return Ok(Response::err("no such preset"));
                }
                match kind {
                    PresetKind::Eq => self.fallback = preset.clone(),
                    PresetKind::Fx => self.fallback_fx = preset.clone(),
                }
                r.device_profiles = Some(BTreeMap::new());
                r.device_fx_profiles = Some(BTreeMap::new());
                r.device_off = Some(self.off.clone());
                r.fallback_preset = self.fallback.clone();
                r.fallback_fx_preset = self.fallback_fx.clone();
            }
            Request::SetDeviceProfile { uid, preset, kind } => {
                let mut m = BTreeMap::new();
                if let Some(p) = preset {
                    m.insert(uid.clone(), p.clone());
                }
                match kind {
                    PresetKind::Eq => r.device_profiles = Some(m),
                    PresetKind::Fx => r.device_fx_profiles = Some(m),
                }
            }
            Request::ListAudioUnits => {
                r.audio_units = Some(vec![AuItem { name: "Apple: AUDelay".into(), subtype: "dely".into(), manufacturer: "appl".into() }]);
            }
            Request::AutoEqSearch { .. } | Request::OnlineSearch { .. } => {
                let src = match req {
                    Request::OnlineSearch { source, .. } if source == "spinorama" => "Spinorama",
                    _ => "oratory1990",
                };
                let name = if src == "Spinorama" { "Genelec 8030C" } else { "Sennheiser HD 650" };
                r.autoeq_hits = Some(vec![AutoEqHit { name: name.into(), source: src.into(), path: format!("{src}/{name}") }]);
            }
            Request::AutoEqApply { name, .. } | Request::OnlineApply { name, .. } => return Ok(self.set_corr(Some(corr(name, 10)))),
            Request::ExportPreset { kind, .. } => {
                r.exported_text = Some(if *kind == PresetKind::Fx { "{\"effects\":[]}".into() } else { "Preamp: 0.0 dB\n".into() });
            }
            Request::ExportCorrection { .. } => {
                r.exported_text = Some("Preamp: -3.0 dB\nFilter 1: ON PK Fc 1000 Hz Gain -2 dB Q 1\n".into());
            }
            Request::ImportPreset { name, .. } => {
                r.eq_presets = Some(vec!["Flat".into(), name.clone()]);
            }
            Request::ImportIr { path, .. } => {
                let fname = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or("ir.wav").to_string();
                r.ir_name = Some(fname.clone());
                r.irs = Some(vec![fname]);
            }
            Request::SetEqType { eq_type } => r.settings = Some(EqSettings { bands: crate::eqmodel::default_bands(*eq_type), ..presets::graphic_10_flat() }),
            Request::SetCorrection { correction } => return Ok(self.set_corr(correction.clone())),
            Request::ImportCorrection { name, text } => {
                let n = text.lines().filter(|l| l.starts_with("Filter")).count();
                return Ok(self.set_corr(Some(corr(name, n))));
            }
            Request::ListCorrections => {
                r.corrections = Some(self.corrections());
                r.library = Some(self.library.clone());
            }
            Request::CorrectionAdjust { strength, bass_db, tilt_db, keep_bass } => {
                let Some(c) = self.corr.as_mut() else { return Ok(Response::err("this output has no correction")) };
                let a = &mut c.adjust;
                a.strength = strength.unwrap_or(a.strength);
                a.bass_db = bass_db.unwrap_or(a.bass_db);
                a.tilt_db = tilt_db.unwrap_or(a.tilt_db);
                a.keep_bass = keep_bass.unwrap_or(a.keep_bass);
                *a = a.clamped();
                r.settings = Some(EqSettings { correction: self.corr.clone(), ..presets::graphic_10_flat() });
                r.corrections = Some(self.corrections());
                r.library = Some(self.library.clone());
            }
            _ => {}
        }
        Ok(r)
    }
}

fn render_sized(app: &App, w: u16, h: u16) -> String {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| draw(f, app)).unwrap();
    let buf = t.backend().buffer().clone();
    (0..buf.area.height).map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

fn render(app: &App) -> String {
    render_sized(app, 140, 42)
}

fn key(app: &mut App, c: &mut Fake, code: KeyCode) -> bool {
    handle_key(app, c, code, KeyModifiers::NONE)
}

fn keys(app: &mut App, c: &mut Fake, s: &str) {
    for ch in s.chars() {
        key(app, c, KeyCode::Char(ch));
    }
}

fn ctrl(app: &mut App, c: &mut Fake, ch: char) -> bool {
    handle_key(app, c, KeyCode::Char(ch), KeyModifiers::CONTROL)
}

#[test]
fn esc_never_quits_while_ctrl_q_quits_and_tabs_work_everywhere() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    assert!(!key(&mut app, &mut c, KeyCode::Esc));
    assert!(!key(&mut app, &mut c, KeyCode::Char('2')));
    assert_eq!(app.tab, Tab::Effects);
    assert!(!key(&mut app, &mut c, KeyCode::Char('1')));
    assert_eq!(app.tab, Tab::Eq);
    assert!(ctrl(&mut app, &mut c, 'q'));
}

#[test]
fn renders_wide_standard_and_compact_layouts_cleanly() {
    let mut app = App::new(presets::graphic_10_flat());
    app.settings.bands[5].gain_db = 6.0;
    app.status = Some(Status {
        output_uid: "BuiltInSpeakerDevice".into(),
        output_name: "MacBook Pro Speakers".into(),
        active_preset: "Flat".into(),
        sample_rate: 48000.0,
        in_rms: 0.1,
        out_rms: 0.2,
        in_l_rms: 0.1,
        in_r_rms: 0.1,
        out_l_rms: 0.2,
        out_r_rms: 0.2,
        limiter_gr_db: -1.5,
        spectrum: (0..96).map(|i| if i == 40 { -12.0 } else { -85.0 }).collect(),
        ..Default::default()
    });
    let wide = render_sized(&app, 140, 42);
    assert!(wide.contains("MacBook Pro Speakers"));
    assert!(wide.contains("+6.0"));
    assert!(wide.contains(" Master "));
    assert!(!wide.contains("FFT:Pink") && !wide.contains("[A]"));
    assert!(wide.contains("Chain:"));
    assert!(wide.contains("? help"));

    let std_view = render_sized(&app, 80, 30);
    assert!(std_view.contains("? help"), "help hint must stay visible on 80-col");

    let compact = render_sized(&app, 55, 18);
    assert!(compact.contains("Flat"));
    assert!(compact.contains("OUT"));

    let tiny = render_sized(&app, 30, 8);
    assert!(tiny.contains("terminal too small"));
}

#[test]
fn renders_without_daemon() {
    let app = App::new(EqSettings::default());
    assert!(render(&app).contains("daemon offline"));
}

#[test]
fn curve_reflects_gain_auto_preamp_solo_and_bypass() {
    let mut s = presets::graphic_10_flat();
    s.bands[5].gain_db = 9.0;
    let c = curve(&s, 48_000.0, 200);
    let peak = c.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    assert!(peak > 7.0 && peak < 11.0, "peak {peak}");

    s.auto_preamp = true;
    let auto_c = curve(&s, 48_000.0, 200);
    let auto_peak = auto_c.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    assert!(auto_peak.abs() < 0.3, "auto preamp should keep peak near 0 dB, got {auto_peak}");

    s.bypass = true;
    assert!(curve(&s, 48_000.0, 50).iter().all(|p| p.1 == 0.0));
}

#[test]
fn curve_meets_the_sliders_with_graphic_compensation() {
    let mut s = presets::graphic_10_flat();
    s.bands[5].gain_db = 6.0;
    s.bands[6].gain_db = 6.0;
    let top = |s: &EqSettings| curve(s, 48_000.0, 2000).iter().map(|p| p.1).fold(f64::MIN, f64::max);
    assert!((top(&s) - 6.0).abs() < 0.1, "{}", top(&s));
    s.graphic_compensation = false;
    assert!(top(&s) > 6.5, "{}", top(&s));
}

#[test]
fn graphic_mode_arrows_and_hjkl_match_and_scrolls_many_bands() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('v'));
    assert_eq!(app.eq_view, EqViewMode::Graphic);
    key(&mut app, &mut c, KeyCode::Char('k'));
    assert_eq!(app.settings.bands[0].gain_db, 0.5);
    key(&mut app, &mut c, KeyCode::Char('K'));
    assert_eq!(app.settings.bands[0].gain_db, 2.5);
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert_eq!(app.selected, 1);
    key(&mut app, &mut c, KeyCode::Up);
    assert_eq!(app.settings.bands[1].gain_db, 0.5);
    key(&mut app, &mut c, KeyCode::Char('h'));
    assert_eq!(app.selected, 0);
    key(&mut app, &mut c, KeyCode::Char('L'));
    assert_eq!(app.selected, 3);
    key(&mut app, &mut c, KeyCode::Char('H'));
    assert_eq!(app.selected, 0);

    key(&mut app, &mut c, KeyCode::Char('v'));
    key(&mut app, &mut c, KeyCode::Char('c'));
    assert_eq!(app.settings.bands[0].channel, ChannelMode::Left);
    key(&mut app, &mut c, KeyCode::Char('t'));
    assert_eq!(app.settings.bands[0].kind, FilterType::LowShelf);
    key(&mut app, &mut c, KeyCode::Char('S'));
    assert_eq!(app.settings.solo_band, Some(0));
}

#[test]
fn field_focus_moves_hl_between_gain_freq_and_q() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    let f0 = app.settings.bands[0].freq;
    key(&mut app, &mut c, KeyCode::Char('['));
    assert_eq!(app.band_field, EditKind::Freq);
    key(&mut app, &mut c, KeyCode::Char('L'));
    assert!((app.settings.bands[0].freq / f0 - 2f64.powf(1.0 / 3.0)).abs() < 1e-9);
    assert_eq!(app.settings.bands[0].gain_db, 0.0);
    keys(&mut app, &mut c, "]]");
    assert_eq!(app.band_field, EditKind::Q);
    let q0 = app.settings.bands[0].q;
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert!((app.settings.bands[0].q - q0 * 1.1).abs() < 1e-9);
    key(&mut app, &mut c, KeyCode::Char(']'));
    assert_eq!(app.band_field, EditKind::Q, "field focus stops at the last field");
}

#[test]
fn graphic_view_always_adjusts_gain_and_mouse_cancels_pending_keys() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    let f0 = app.settings.bands[0].freq;
    keys(&mut app, &mut c, "[vk");
    assert_eq!(app.settings.bands[0].gain_db, 0.5);
    assert_eq!(app.settings.bands[0].freq, f0);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(app.modal, Some(Modal::Edit(ref e)) if e.kind == EditKind::Gain));
    key(&mut app, &mut c, KeyCode::Esc);

    let n = app.settings.bands.len();
    key(&mut app, &mut c, KeyCode::Char('d'));
    handle_mouse(&mut app, &mut c, MouseEvent { kind: MouseEventKind::ScrollDown, column: 0, row: 0, modifiers: KeyModifiers::NONE });
    key(&mut app, &mut c, KeyCode::Char('d'));
    assert_eq!(app.settings.bands.len(), n);
    key(&mut app, &mut c, KeyCode::Esc);
    assert!(app.pending.is_empty());

    key(&mut app, &mut c, KeyCode::Char(':'));
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(app.modal.is_none(), "Enter on an empty palette just closes it");
}

#[test]
fn undo_coalescing_and_ab_compare_preserve_settings() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    for _ in 0..5 {
        key(&mut app, &mut c, KeyCode::Right);
    }
    assert_eq!(app.settings.bands[0].gain_db, 2.5);
    assert_eq!(app.undo.len(), 1, "rapid steps coalesce into 1 undo entry");
    key(&mut app, &mut c, KeyCode::Char('u'));
    assert_eq!(app.settings.bands[0].gain_db, 0.0);
    ctrl(&mut app, &mut c, 'r');
    assert_eq!(app.settings.bands[0].gain_db, 2.5);
}

fn frame(rev: u64, settings: EqSettings) -> StateEvent {
    StateEvent { event: "state".into(), rev, settings, match_loudness: true, ..Default::default() }
}

#[test]
fn state_frames_replace_polling_and_stale_frames_are_ignored() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    app.apps = vec![AppInfo { key: "com.spotify.client".into(), display_name: "Spotify".into(), pid: 1, running: true, controlled: false, gain: 1.0 }];
    let mut s = presets::graphic_10_flat();
    s.bands[0].gain_db = 3.0;
    let mut ev = frame(5, s);
    ev.presets = Some(vec!["Mine".into()]);
    ev.library = Some(BTreeMap::from([("HD 650".into(), corr("HD 650", 4))]));
    ev.corrections = Some(BTreeMap::new());
    ev.device_profiles = Some(BTreeMap::from([("hp".into(), "Mine".into())]));
    ev.app_volumes = Some(BTreeMap::from([("com.spotify.client".into(), 0.5)]));
    ev.hold = true;
    ev.compare = Some(Slot::B);
    apply_state(&mut app, ev);
    assert!(app.events_live);
    assert_eq!(app.rev, 5);
    assert_eq!(app.settings.bands[0].gain_db, 3.0);
    assert_eq!(app.eq_presets, ["Mine"]);
    assert!(app.library.contains_key("HD 650"));
    assert_eq!(app.device_profiles.get("hp").map(String::as_str), Some("Mine"));
    assert!(app.apps[0].controlled && app.apps[0].gain == 0.5);

    let mut old = presets::graphic_10_flat();
    old.bands[0].gain_db = -9.0;
    apply_state(&mut app, frame(4, old));
    assert_eq!(app.settings.bands[0].gain_db, 3.0, "an older frame never rolls settings back");

    app.last_edit = std::time::Instant::now() - std::time::Duration::from_secs(10);
    refresh(&mut c, &mut app);
    app.tab = Tab::Presets;
    refresh_tab_data(&mut app, &mut c);
    app.tab = Tab::Outputs;
    refresh_tab_data(&mut app, &mut c);
    assert!(c.sent.iter().all(|r| !matches!(r, Request::Get | Request::ListPresets | Request::ListCorrections | Request::ListDeviceProfiles)), "{:?}", c.sent);
    assert!(c.sent.iter().any(|r| matches!(r, Request::ListOutputs)), "outputs are not in frames, keep polling them");

    app.status = Some(Status { output_uid: "spk".into(), output_name: "Speakers".into(), sample_rate: 48000.0, ..Default::default() });
    let ev = StateEvent { hold: true, compare: Some(Slot::B), ..frame(6, app.settings.clone()) };
    apply_state(&mut app, ev);
    let out = render(&app);
    assert!(out.contains("HOLD: original"), "{out}");
    assert!(out.contains("A/B: B matched"));

    disconnected(&mut app);
    assert!(!app.events_live && app.rev == 0, "a restarted daemon starts counting again");
}

#[test]
fn sets_carry_base_rev_and_a_stale_set_adopts_daemon_state() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    c.rev = 7;
    apply_state(&mut app, frame(7, presets::graphic_10_flat()));
    key(&mut app, &mut c, KeyCode::Right);
    assert!(matches!(c.sent.last(), Some(Request::Set { base_rev: Some(7), .. })));
    assert_eq!(app.rev, 8);

    let mut theirs = presets::graphic_10_flat();
    theirs.bands[0].gain_db = -5.0;
    c.remote = Some(theirs);
    c.stale = true;
    key(&mut app, &mut c, KeyCode::Right);
    assert_eq!(app.settings.bands[0].gain_db, -5.0);
    assert!(app.message.contains("changed elsewhere"), "{}", app.message);
    key(&mut app, &mut c, KeyCode::Right);
    assert_eq!(app.settings.bands[0].gain_db, -4.5);
}

#[test]
fn compare_hold_and_reset_go_through_the_daemon() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('C'));
    assert!(matches!(c.sent.last(), Some(Request::CompareStore { slot: Slot::B })));
    key(&mut app, &mut c, KeyCode::Char('A'));
    assert!(matches!(c.sent.last(), Some(Request::Compare { slot: Some(Slot::B), match_loudness: None })));
    assert_eq!(app.compare, Some(Slot::B));
    key(&mut app, &mut c, KeyCode::Char('A'));
    assert!(matches!(c.sent.last(), Some(Request::Compare { slot: Some(Slot::A), .. })));
    key(&mut app, &mut c, KeyCode::Char('C'));
    assert!(matches!(c.sent.last(), Some(Request::CompareStore { slot: Slot::B })));

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "match");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Compare { slot: Some(Slot::A), match_loudness: Some(false) })));
    assert!(!app.match_loudness);

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "compare off");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Compare { slot: None, .. })));
    assert_eq!(app.compare, None);

    key(&mut app, &mut c, KeyCode::Char('O'));
    assert!(matches!(c.sent.last(), Some(Request::Hold { on: true })));
    assert!(app.hold);
    key(&mut app, &mut c, KeyCode::Char('O'));
    assert!(matches!(c.sent.last(), Some(Request::Hold { on: false })));
    assert!(!app.hold);

    app.settings.bands[0].gain_db = 4.0;
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "flat eq");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Reset { scope: ResetScope::Eq })));
    assert_eq!(app.settings.bands[0].gain_db, 0.0);
    key(&mut app, &mut c, KeyCode::Char('u'));
    assert_eq!(app.settings.bands[0].gain_db, 4.0, "reset is undoable");
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "flat");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Reset { scope: ResetScope::All })));
}

#[test]
fn effects_add_modal_edit_reorder_delete_and_global_keys_work() {
    let mut app = App::new(EqSettings::default());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('2'));
    assert_eq!(app.tab, Tab::Effects);

    key(&mut app, &mut c, KeyCode::Char('a'));
    assert!(matches!(app.modal, Some(Modal::AddEffect { .. })));
    keys(&mut app, &mut c, "Exciter");
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.settings.effects.len(), 1);
    assert_eq!(app.settings.effects[0].name(), "Exciter");

    key(&mut app, &mut c, KeyCode::Char('u'));
    assert!(app.settings.effects.is_empty());

    key(&mut app, &mut c, KeyCode::Char('/'));
    keys(&mut app, &mut c, "Tube");
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.settings.effects[0].name(), "Tube");

    let before = app.settings.effects[0].params()[0].value;
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert!(app.settings.effects[0].params()[0].value > before);

    key(&mut app, &mut c, KeyCode::Char('d'));
    assert_eq!(app.settings.effects.len(), 1, "a single d waits for the second key");
    key(&mut app, &mut c, KeyCode::Char('d'));
    assert!(app.settings.effects.is_empty());
}

#[test]
fn apps_tab_keys_and_dd_forgets_the_override() {
    let mut app = App::new(EqSettings::default());
    let mut c = Fake::new();
    app.tab = Tab::Apps;
    app.apps = vec![AppInfo { key: "com.spotify.client".into(), display_name: "Spotify".into(), pid: 1, running: true, controlled: false, gain: 1.0 }];
    key(&mut app, &mut c, KeyCode::Left);
    assert!(matches!(c.sent.last(), Some(Request::SetAppVolume { key, gain }) if key == "com.spotify.client" && *gain == 0.95));
    key(&mut app, &mut c, KeyCode::Char('H'));
    assert!(matches!(c.sent.last(), Some(Request::SetAppVolume { gain, .. }) if *gain == 0.75));
    let n = c.sent.len();
    key(&mut app, &mut c, KeyCode::Char('d'));
    assert_eq!(c.sent.len(), n);
    key(&mut app, &mut c, KeyCode::Char('d'));
    assert!(matches!(c.sent.last(), Some(Request::ClearApp { .. })));
}

#[test]
fn modals_help_presets_outputs_and_bind() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();

    key(&mut app, &mut c, KeyCode::Char('?'));
    assert!(matches!(app.modal, Some(Modal::Help)));
    key(&mut app, &mut c, KeyCode::Esc);
    assert!(app.modal.is_none());

    key(&mut app, &mut c, KeyCode::Char('p'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { kind: PresetKind::Eq, .. })));
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(app.modal, Some(Modal::QuickPreset { kind: PresetKind::Fx, .. })));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char('5'));
    assert_eq!(app.tab, Tab::Outputs);
    key(&mut app, &mut c, KeyCode::Char('B'));
    assert!(matches!(app.modal, Some(Modal::BindDevice { .. })));
    key(&mut app, &mut c, KeyCode::Down);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceProfile { preset: Some(_), .. })));

    key(&mut app, &mut c, KeyCode::Char('o'));
    assert!(matches!(app.modal, Some(Modal::QuickOutput { .. })));
    keys(&mut app, &mut c, "head");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.iter().rev().find(|r| matches!(r, Request::SetOutput { .. })), Some(Request::SetOutput { uid }) if uid == "hp"));

    key(&mut app, &mut c, KeyCode::Char('4'));
    key(&mut app, &mut c, KeyCode::Char('/'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { .. })));
    key(&mut app, &mut c, KeyCode::Esc);
    assert_eq!(app.preset_kind, PresetKind::Eq);
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert_eq!(app.preset_kind, PresetKind::Fx);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::LoadPreset { kind: PresetKind::Fx, .. })));
    key(&mut app, &mut c, KeyCode::Char('h'));
    assert_eq!(app.preset_kind, PresetKind::Eq);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::LoadPreset { kind: PresetKind::Eq, .. })));
}

#[test]
fn devices_tab_toggles_picks_clears_and_imports_corrections() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('5'));
    assert!(c.sent.iter().any(|r| matches!(r, Request::ListCorrections)));

    key(&mut app, &mut c, KeyCode::Char(' '));
    assert!(app.message.contains("no correction"), "{}", app.message);

    key(&mut app, &mut c, KeyCode::Char('/'));
    assert!(matches!(app.modal, Some(Modal::AutoEq { .. })));
    keys(&mut app, &mut c, "hd 650");
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.autoeq_hits.len(), 1);
    assert!(app.modal.is_some(), "first Enter searches");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(app.modal.is_none());
    assert_eq!(app.settings.correction.as_ref().map(|c| c.name.as_str()), Some("Sennheiser HD 650"));
    assert!(app.library.contains_key("Sennheiser HD 650"));
    assert_eq!(app.undo.len(), 0, "corrections are not part of sound undo");

    key(&mut app, &mut c, KeyCode::Char(' '));
    assert_eq!(app.settings.correction.as_ref().map(|c| c.enabled), Some(false));
    key(&mut app, &mut c, KeyCode::Char(' '));
    assert_eq!(app.settings.correction.as_ref().map(|c| c.enabled), Some(true));

    let out = render(&app);
    assert!(out.contains("Correction: MacBook Pro Speakers"), "{out}");
    assert!(out.contains("[x] Sennheiser HD 650"));
    assert!(out.contains("Library: Sennheiser HD 650"));

    keys(&mut app, &mut c, "dd");
    assert!(matches!(c.sent.last(), Some(Request::SetCorrection { correction: None })));
    assert!(app.settings.correction.is_none());

    key(&mut app, &mut c, KeyCode::Char('c'));
    assert!(matches!(app.modal, Some(Modal::Library { sel: 0, .. })));
    key(&mut app, &mut c, KeyCode::Down);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetCorrection { correction: Some(c) }) if c.name == "Sennheiser HD 650" && c.enabled));

    let dir = std::env::temp_dir().join(format!("eqx-tui-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Tin HiFi P2 ParametricEQ.txt");
    std::fs::write(&file, "Preamp: -6 dB\nFilter 1: ON PK Fc 100 Hz Gain 3 dB Q 1\nFilter 2: ON PK Fc 2000 Hz Gain -2 dB Q 2\n").unwrap();
    key(&mut app, &mut c, KeyCode::Char('i'));
    assert!(matches!(app.modal, Some(Modal::Import(_))));
    keys(&mut app, &mut c, file.to_str().unwrap());
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::ImportCorrection { name, .. }) if name == "Tin HiFi P2"));
    assert_eq!(app.settings.correction.as_ref().map(|c| c.bands.len()), Some(2));
    let _ = std::fs::remove_dir_all(&dir);

    key(&mut app, &mut c, KeyCode::Char('i'));
    keys(&mut app, &mut c, "/nonexistent/x.txt");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(app.message.contains("/nonexistent/x.txt"));
}

#[test]
fn spectrum_zoom_theme_and_parametric_enter_edits_the_focused_field() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    assert_eq!(app.theme.kind, ThemeKind::StudioDark);
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "theme");
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.theme.kind, ThemeKind::Catppuccin);
    assert_eq!(app.spectrum_mode, SpectrumMode::PinkTilt);
    key(&mut app, &mut c, KeyCode::Char('w'));
    assert_eq!(app.spectrum_mode, SpectrumMode::Flat);
    key(&mut app, &mut c, KeyCode::Char('z'));
    assert_eq!(app.db_range, 24.0);

    assert_eq!(parse_value("2k", EditKind::Freq), Some(2000.0));
    key(&mut app, &mut c, KeyCode::Down);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(app.modal, Some(Modal::Edit(ref e)) if e.kind == EditKind::Gain));
    keys(&mut app, &mut c, "-4.5");
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(app.modal, Some(Modal::Edit(ref e)) if e.kind == EditKind::Q));
    keys(&mut app, &mut c, "2");
    key(&mut app, &mut c, KeyCode::Tab);
    keys(&mut app, &mut c, "3.2k");
    key(&mut app, &mut c, KeyCode::Enter);
    let b = &app.settings.bands[1];
    assert_eq!((b.freq, b.gain_db, b.q), (3200.0, -4.5, 2.0));
    assert_eq!(app.band_field, EditKind::Freq);
}

#[test]
fn failed_push_rolls_back_and_double_click_canvas_adds_band() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    c.fail = true;
    key(&mut app, &mut c, KeyCode::Right);
    assert_eq!(app.settings.bands[0].gain_db, 0.0);
    assert!(app.message.contains("not applied"));

    c.fail = false;
    render(&app);
    let h = app.hit.get();
    let inner = h.canvas_inner;
    let before = app.settings.bands.len();
    let x = inner.x + inner.width / 2;
    let y = inner.y + 1;
    handle_mouse(&mut app, &mut c, MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
    assert_eq!(app.settings.bands.len(), before);
    handle_mouse(&mut app, &mut c, MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
    assert_eq!(app.settings.bands.len(), before + 1);
}

#[test]
fn vim_motions_sequences_yank_paste_and_command_mode() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();

    keys(&mut app, &mut c, "gt");
    assert_eq!(app.tab, Tab::Effects);
    keys(&mut app, &mut c, "gT");
    assert_eq!(app.tab, Tab::Eq);

    key(&mut app, &mut c, KeyCode::Char('G'));
    assert_eq!(app.selected, 9);
    key(&mut app, &mut c, KeyCode::Char('g'));
    assert!(app.message.contains("gg top") && app.message.contains("gt next tab"), "{}", app.message);
    key(&mut app, &mut c, KeyCode::Char('g'));
    assert_eq!(app.selected, 0);
    keys(&mut app, &mut c, "gx");
    assert_eq!(app.tab, Tab::Eq);

    key(&mut app, &mut c, KeyCode::Char('L'));
    assert_eq!(app.settings.bands[0].gain_db, 2.0);
    key(&mut app, &mut c, KeyCode::Char('0'));
    assert_eq!(app.settings.bands[0].gain_db, 0.0);

    key(&mut app, &mut c, KeyCode::Char('L'));
    key(&mut app, &mut c, KeyCode::Char('y'));
    assert!(!app.message.contains("again"), "{}", app.message);
    key(&mut app, &mut c, KeyCode::Char('y'));
    assert!(app.yanked_band.is_some());
    let count_before = app.settings.bands.len();
    key(&mut app, &mut c, KeyCode::Char('Y'));
    assert_eq!(app.settings.bands.len(), count_before + 1);
    assert_eq!(app.settings.bands[1].gain_db, 2.0);

    key(&mut app, &mut c, KeyCode::Char('p'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 0, .. })));
    ctrl(&mut app, &mut c, 'n');
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 1, .. })));
    ctrl(&mut app, &mut c, 'p');
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 0, .. })));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char(':'));
    assert!(matches!(app.modal, Some(Modal::Command(_))));
    keys(&mut app, &mut c, "bypass");
    assert!(!key(&mut app, &mut c, KeyCode::Enter));
    assert!(app.settings.bypass);

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "preamp -3");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(!app.settings.auto_preamp);
    assert_eq!(app.settings.preamp_db, -3.0);

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "q");
    assert!(key(&mut app, &mut c, KeyCode::Enter));
}

#[test]
fn ctrl_d_and_ctrl_u_only_scroll() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    let before = app.settings.clone();
    ctrl(&mut app, &mut c, 'd');
    assert!(app.selected > 0);
    ctrl(&mut app, &mut c, 'u');
    assert_eq!(app.selected, 0);
    key(&mut app, &mut c, KeyCode::PageDown);
    assert!(app.selected > 0);
    assert_eq!(serde_json::to_string(&app.settings).unwrap(), serde_json::to_string(&before).unwrap());
    key(&mut app, &mut c, KeyCode::Char('v'));
    ctrl(&mut app, &mut c, 'u');
    assert_eq!(serde_json::to_string(&app.settings).unwrap(), serde_json::to_string(&before).unwrap());
}

#[test]
fn shifted_letters_from_real_terminals_match_the_table() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    handle_key(&mut app, &mut c, KeyCode::Char('L'), KeyModifiers::SHIFT);
    assert_eq!(app.settings.bands[0].gain_db, 2.0);
    handle_key(&mut app, &mut c, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(app.tab, Tab::Outputs);
    handle_key(&mut app, &mut c, KeyCode::Char('?'), KeyModifiers::SHIFT);
    assert!(matches!(app.modal, Some(Modal::Help)));
}

#[test]
fn accent_parses_names_and_hex() {
    use crate::tui::theme::parse_accent;
    use ratatui::style::Color;
    assert!(parse_accent("System").is_some());
    assert_eq!(parse_accent("blue"), None);
    assert_eq!(parse_accent("#00ff80"), Some(Color::Rgb(0, 255, 128)));
    assert_eq!(parse_accent("#12345"), None);
    assert_eq!(parse_accent("teal"), None);
}

#[test]
fn ui_prefs_toml_keeps_unknown_keys() {
    let t = "theme = \"Eqx\"\naccent = \"blue\"\nfuture = 3\n";
    let back = crate::tui::theme::roundtrip_prefs(t);
    assert!(back.contains("theme = \"Eqx\"") && back.contains("accent = \"blue\"") && back.contains("future = 3"), "{back}");
}

#[test]
fn command_palette_filters_and_completes() {
    let names = |b: &str| palette_matches(b).iter().map(|(_, c)| c.name).collect::<Vec<_>>();
    assert_eq!(names("").len(), keymap::palette().count());
    assert_eq!(names("pre")[..2], ["preset", "preamp"]);
    assert!(names("acc").contains(&"accent"));
    assert!(names("lmt").contains(&"limiter"));
    assert_eq!(names("accent bl"), ["accent"]);

    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "acc");
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(&app.modal, Some(Modal::Command(b)) if b == "accent "));

    key(&mut app, &mut c, KeyCode::Esc);
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "bypa");
    key(&mut app, &mut c, KeyCode::Down);
    let before = app.settings.bypass;
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.settings.bypass, !before);
    assert!(app.modal.is_none());
}

fn all_chains() -> Vec<Vec<Ctx>> {
    let mut app = App::new(presets::graphic_10_flat());
    let mut out = vec![vec![Ctx::Prompt], vec![Ctx::Help]];
    for t in Tab::ALL {
        app.tab = t;
        app.eq_view = EqViewMode::Parametric;
        out.push(tab_chain(&app));
        app.eq_view = EqViewMode::Graphic;
        out.push(tab_chain(&app));
    }
    out
}

#[test]
fn every_binding_has_a_label_help_and_parsable_keys() {
    for b in BINDINGS {
        assert!(!b.label.trim().is_empty(), "{:?} has no label", b.action);
        assert!(!b.help.trim().is_empty(), "{:?} has no help", b.action);
        assert!(!b.keys.is_empty() || b.cmd.is_some(), "{:?} is unreachable", b.action);
        for k in b.keys {
            assert!(parse_seq(k).is_some(), "bad key {k:?} for {:?}", b.action);
        }
    }
    for (_, c) in keymap::palette() {
        assert_eq!(keymap::palette().filter(|(_, o)| o.name == c.name || o.aliases.contains(&c.name)).count(), 1, "palette name {} is ambiguous", c.name);
    }
}

#[test]
fn no_duplicate_bindings_in_a_context_and_no_prefix_shadowing_in_a_chain() {
    for ctx in Ctx::ALL {
        let mut seen = Vec::new();
        for b in keymap::in_ctx(ctx) {
            for k in b.keys {
                let seq = parse_seq(k).unwrap();
                assert!(!seen.contains(&seq), "{k:?} is bound twice in {ctx:?}");
                seen.push(seq);
            }
        }
    }
    for chain in all_chains() {
        let seqs: Vec<(String, Vec<keymap::Key>)> = chain.iter().flat_map(|c| keymap::in_ctx(*c)).flat_map(|b| b.keys.iter().map(|k| (k.to_string(), parse_seq(k).unwrap()))).collect();
        for (a, sa) in &seqs {
            for (b, sb) in &seqs {
                assert!(!(sb.len() > sa.len() && sb.starts_with(sa)), "{a:?} hides {b:?} in {chain:?}");
            }
        }
    }
}

#[test]
fn help_footer_and_palette_are_derived_from_the_table() {
    let mut app = App::new(presets::graphic_10_flat());
    for chain in all_chains().into_iter().filter(|c| !c.contains(&Ctx::Prompt) && !c.contains(&Ctx::Help)) {
        let foot = keymap::footer_hint(&chain);
        for b in keymap::footer_binds(&chain) {
            assert!(foot.contains(b.label), "footer for {chain:?} misses {}", b.label);
            assert!(foot.contains(&keymap::show_seq(b.keys[0])), "footer for {chain:?} misses key of {}", b.label);
        }
        let rows: Vec<String> = keymap::help_lines(&chain)
            .into_iter()
            .filter_map(|l| match l {
                HelpLine::Row(_, h) => Some(h.to_string()),
                HelpLine::Header(_) => None,
            })
            .collect();
        let expected: Vec<String> = chain.iter().flat_map(|c| keymap::in_ctx(*c)).map(|b| b.help.to_string()).collect();
        assert_eq!(rows, expected);
    }
    assert!(keymap::footer_hint(&[Ctx::Eq, Ctx::Global]).starts_with("j/k band · h/l adjust"));
    assert!(keymap::footer_hint(&[Ctx::Graphic, Ctx::Eq, Ctx::Global]).starts_with("h/l band · j/k adjust"));

    for t in Tab::ALL {
        app.tab = t;
        let screen = render(&app);
        let foot = keymap::footer_hint(&tab_chain(&app));
        let shown: String = foot.chars().take(40).collect();
        assert!(screen.contains(&shown), "footer for {t:?} not rendered: {shown}");
    }

    app.tab = Tab::Outputs;
    app.modal = Some(Modal::Help);
    let screen = render_sized(&app, 140, 60);
    for b in keymap::in_ctx(Ctx::Outputs) {
        assert!(screen.contains(b.help), "help overlay misses {:?}", b.help);
    }
    assert!(keymap::help_lines(&help_chain(&app)).len() > 30);

    let palette: Vec<&str> = palette_matches("").iter().map(|(b, _)| b.help).collect();
    let table: Vec<&str> = BINDINGS.iter().filter(|b| b.cmd.is_some()).map(|b| b.help).collect();
    assert_eq!(palette, table);
}

#[test]
fn header_shows_engine_health_and_calls_and_calls_command_toggles_bypass() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    let old: Status = serde_json::from_str(r#"{"output_uid":"spk","output_name":"Speakers","sample_rate":48000,"in_rms":0,"out_rms":0,"callbacks":0,"unsupported":0}"#).unwrap();
    apply_status(&mut app, old);
    assert_eq!(app.engine.state, EngineState::Idle, "an old daemon without the field reads as idle");
    let out = render(&app);
    assert!(out.contains("· idle") && !out.contains("error"), "{out}");

    let st = Status {
        output_uid: "spk".into(),
        output_name: "Speakers".into(),
        sample_rate: 48000.0,
        engine: EngineHealth { state: EngineState::NoPermission, message: Some(crate::proto::NO_PERMISSION_HINT.into()) },
        calls_bypass: true,
        calls: vec![CallApp { key: "us.zoom.xos".into(), name: "zoom.us".into() }],
        ..Default::default()
    };
    apply_status(&mut app, st.clone());
    let out = render(&app);
    assert!(out.contains("no permission: allow System Audio Recording"), "{out}");
    assert!(out.contains("zoom.us in call · unprocessed"), "{out}");

    apply_status(&mut app, Status { engine: EngineHealth { state: EngineState::Error, message: Some("aggregate device could not be created because of reasons".into()) }, calls: vec![], ..st.clone() });
    let out = render(&app);
    assert!(out.contains("error: aggregate device could not be created b…"), "{out}");
    assert!(!out.contains("in call"));

    let ev = StateEvent { engine: EngineHealth { state: EngineState::Running, message: None }, calls_bypass: false, calls: vec![CallApp { key: "k".into(), name: "FaceTime".into() }], ..frame(1, app.settings.clone()) };
    apply_state(&mut app, ev);
    let out = render(&app);
    assert!(!out.contains("idle") && !out.contains("error"), "{out}");
    assert!(out.contains("FaceTime in call") && !out.contains("unprocessed"));

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "calls on");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Calls { bypass: Some(true) })));
    assert!(app.calls_bypass);
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "calls off");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::Calls { bypass: Some(false) })));
    assert!(!app.calls_bypass);
}

#[test]
fn headphones_tab_adjusts_the_correction() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('5'));
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert!(app.message.contains("no correction"), "{}", app.message);
    assert!(!c.sent.iter().any(|r| matches!(r, Request::CorrectionAdjust { .. })));

    c.corr = Some(corr("HD 650", 3));
    app.settings.correction = c.corr.clone();
    let adj = |app: &App| app.settings.correction.as_ref().unwrap().adjust;

    key(&mut app, &mut c, KeyCode::Char('h'));
    assert!(matches!(c.sent.last(), Some(Request::CorrectionAdjust { strength: Some(95.0), bass_db: None, tilt_db: None, keep_bass: None })));
    assert_eq!(adj(&app).strength, 95.0);
    key(&mut app, &mut c, KeyCode::Char('H'));
    assert_eq!(adj(&app).strength, 70.0);
    assert!(app.message.contains("strength 70%"), "{}", app.message);
    let n = c.sent.len();
    for _ in 0..3 {
        key(&mut app, &mut c, KeyCode::Char('L'));
    }
    assert_eq!(adj(&app).strength, 100.0, "clamped at 100%");
    assert_eq!(c.sent.len(), n + 2, "no request once at the limit");

    key(&mut app, &mut c, KeyCode::Char(']'));
    key(&mut app, &mut c, KeyCode::Char(']'));
    assert_eq!(adj(&app).bass_db, 2.0);
    key(&mut app, &mut c, KeyCode::Char('{'));
    assert!(matches!(c.sent.last(), Some(Request::CorrectionAdjust { tilt_db: Some(-0.5), strength: None, .. })));
    key(&mut app, &mut c, KeyCode::Char('K'));
    assert!(adj(&app).keep_bass);

    let out = render(&app);
    assert!(out.contains("strength 100% · bass +2.0 dB · tilt -0.5 dB · keep bass on"), "{out}");
    assert!(out.contains("h/l strength"), "{out}");

    for (cmd, check) in [
        ("strength 40", (|a: eqx_dsp::CorrectionAdjust| a.strength == 40.0) as fn(eqx_dsp::CorrectionAdjust) -> bool),
        ("bass -3", |a| a.bass_db == -3.0),
        ("tilt 1.5dB", |a| a.tilt_db == 1.5),
        ("keepbass off", |a| !a.keep_bass),
        ("bass 50", |a| a.bass_db == 12.0),
    ] {
        key(&mut app, &mut c, KeyCode::Char(':'));
        keys(&mut app, &mut c, cmd);
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(check(adj(&app)), "{cmd}: {:?}", adj(&app));
    }
    let n = c.sent.len();
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "tilt loud");
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.message, "usage: :tilt <dB>");
    assert_eq!(c.sent.len(), n);
}

#[test]
fn headphones_tab_turns_eqx_off_for_an_output_and_sets_the_fallback() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('5'));
    assert_eq!(app.outputs.len(), 2);
    key(&mut app, &mut c, KeyCode::Char('j'));
    key(&mut app, &mut c, KeyCode::Char('X'));
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceOff { uid, off: true }) if uid == "hp"), "{:?}", c.sent.last());
    assert_eq!(app.device_off, vec!["hp".to_string()]);
    assert!(app.message.contains("off for Headphones"), "{}", app.message);
    let out = render_sized(&app, 140, 40);
    assert!(out.contains("eqx off"), "{out}");
    assert!(!app.device_bypass, "only the daemon decides whether the current output is off");
    key(&mut app, &mut c, KeyCode::Char('X'));
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceOff { off: false, .. })));
    assert!(app.device_off.is_empty());

    apply_status(&mut app, Status { output_uid: "spk".into(), output_name: "Speakers".into(), sample_rate: 48000.0, ..Default::default() });
    key(&mut app, &mut c, KeyCode::Char('1'));
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "outputoff off");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceOff { uid, off: true }) if uid == "spk"), "the palette acts on the current output");

    let ev = StateEvent { device_bypass: true, device_off: vec!["spk".into()], fallback_preset: Some("Flat".into()), presets: Some(vec!["Flat".into(), "Bass boost".into()]), ..frame(1, app.settings.clone()) };
    apply_state(&mut app, ev);
    assert!(app.device_bypass && !app.settings.bypass);
    assert_eq!(app.fallback_preset.as_deref(), Some("Flat"));
    let out = render(&app);
    assert!(out.contains("OFF FOR THIS OUTPUT"), "{out}");
    apply_status(&mut app, Status { output_uid: "spk".into(), sample_rate: 48000.0, device_bypass: false, ..Default::default() });
    assert!(!render(&app).contains("OFF FOR THIS OUTPUT"));

    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "fallback bass");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetFallbackPreset { preset: Some(p), .. }) if p == "Bass boost"));
    assert_eq!(app.fallback_preset.as_deref(), Some("Bass boost"));
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "fallback none");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetFallbackPreset { preset: None, .. })));
    assert!(app.fallback_preset.is_none());
    key(&mut app, &mut c, KeyCode::Char(':'));
    keys(&mut app, &mut c, "fallback nope");
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(app.message.contains("no such preset"), "{}", app.message);
}

fn palette(app: &mut App, c: &mut Fake, line: &str) {
    key(app, c, KeyCode::Char(':'));
    keys(app, c, line);
    key(app, c, KeyCode::Enter);
}

fn sent_types(c: &Fake) -> Vec<EqType> {
    c.sent.iter().filter_map(|r| if let Request::SetEqType { eq_type } = r { Some(*eq_type) } else { None }).collect()
}

#[test]
fn eq_type_shows_and_switches_by_picker_and_palette() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    assert!(render(&app).contains("Custom · Graphic 10 · ±18 dB"), "{}", render(&app));
    palette(&mut app, &mut c, "eq simple");
    assert_eq!(app.eq_type, EqType::Simple);
    assert_eq!(app.settings.bands, default_bands(EqType::Simple));
    assert!(render(&app).contains("· Simple ·"));
    palette(&mut app, &mut c, "bands 31");
    assert_eq!(app.eq_type, EqType::Graphic31);
    assert_eq!(app.eq_view, EqViewMode::Graphic);
    palette(&mut app, &mut c, "eq graphic");
    palette(&mut app, &mut c, "eq parametric");
    assert_eq!(app.eq_view, EqViewMode::Parametric);

    // T opens the explicit EQ type picker instead of cycling.
    let before = sent_types(&c).len();
    key(&mut app, &mut c, KeyCode::Char('T'));
    assert!(matches!(app.modal, Some(Modal::EqTypePicker { sel: 4 })));
    assert_eq!(sent_types(&c).len(), before);
    let out = render(&app);
    assert!(out.contains("Simple") && out.contains("Bass, mids and treble") && out.contains("flat"), "{out}");

    // Esc cancels without switching.
    key(&mut app, &mut c, KeyCode::Esc);
    assert!(app.modal.is_none());
    assert_eq!(sent_types(&c).len(), before);

    // Selecting Graphic 10 in the picker switches immediately.
    key(&mut app, &mut c, KeyCode::Char('T'));
    key(&mut app, &mut c, KeyCode::Up);
    key(&mut app, &mut c, KeyCode::Up);
    key(&mut app, &mut c, KeyCode::Up);
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.eq_type, EqType::Graphic10);
    assert_eq!(sent_types(&c), [EqType::Simple, EqType::Graphic31, EqType::Graphic31, EqType::Parametric, EqType::Graphic10]);

    palette(&mut app, &mut c, "bands 12");
    assert!(app.message.contains("usage: :bands"), "{}", app.message);
    palette(&mut app, &mut c, "eq loud");
    assert!(app.message.contains("usage: :eq"), "{}", app.message);
    palette(&mut app, &mut c, "toparametric");
    assert!(matches!(c.sent.last(), Some(Request::CopyToParametric)));
    assert_eq!(presets::eq_preset_type("Bass boost"), Some(EqType::Graphic10));
    let sorted = crate::tui::input::sort_eq_presets(vec![
        "Zed custom".into(),
        "Alpha custom".into(),
        "Podcast - speech".into(),
        "Bass boost".into(),
        "Vocal".into(),
    ]);
    assert_eq!(sorted, ["Zed custom", "Alpha custom", "Bass boost", "Vocal", "Podcast - speech"]);
}

#[test]
fn undo_after_a_type_switch_restores_the_type_with_its_bands() {
    let mut app = App::new(presets::load_eq_preset("Vocal").unwrap().to_settings());
    let mut c = Fake::new();
    let vocal = app.settings.bands.clone();
    palette(&mut app, &mut c, "eq simple");
    assert_eq!(app.eq_slots.graphic10, vocal);
    key(&mut app, &mut c, KeyCode::Char('u'));
    assert_eq!((app.eq_type, &app.settings.bands), (EqType::Graphic10, &vocal));
    let Some(Request::Set { settings, .. }) = c.sent.last() else { panic!("{:?}", c.sent.last()) };
    assert_eq!(settings["eq_type"], "graphic10");
    assert_eq!(settings["eq_slots"]["graphic10"], serde_json::to_value(&vocal).unwrap());
    assert_eq!(settings["eq_slots"]["simple"], serde_json::to_value(default_bands(EqType::Simple)).unwrap());
    ctrl(&mut app, &mut c, 'r');
    assert_eq!(app.eq_type, EqType::Simple);
}

#[test]
fn eq_type_follows_the_daemon_and_an_old_daemon_is_classified_locally() {
    let mut app = App::new(presets::graphic_10_flat());
    let ev = StateEvent { proto: PROTO_VERSION, eq_type: EqType::Parametric, ..frame(3, presets::graphic_10_flat()) };
    apply_state(&mut app, ev);
    assert_eq!(app.eq_type_label(), "Parametric");
    apply_status(&mut app, Status { proto: PROTO_VERSION, eq_type: EqType::Graphic15, rev: 2, ..Default::default() });
    assert_eq!(app.eq_type, EqType::Parametric, "a meter frame older than the state is ignored");
    apply_status(&mut app, Status { proto: PROTO_VERSION, eq_type: EqType::Graphic15, rev: 3, ..Default::default() });
    assert_eq!(app.eq_type, EqType::Graphic15);
    app.rev = 0;
    apply_status(&mut app, Status::default());
    assert_eq!(app.proto, 0);
    assert_eq!(app.eq_type_label(), "Graphic 10", "no proto: the bands decide");
}

#[test]
fn dual_preset_pickers_save_kinds_and_fx_fallback() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();

    // Presets tab shows both EQ and Effect presets panes
    key(&mut app, &mut c, KeyCode::Char('4'));
    let out = render(&app);
    assert!(out.contains("EQ Presets") && out.contains("Effect Presets"), "{out}");

    // Save on FX tab saves an FX preset; save on EQ tab saves an EQ preset
    key(&mut app, &mut c, KeyCode::Char('2'));
    key(&mut app, &mut c, KeyCode::Char('s'));
    assert!(matches!(app.modal, Some(Modal::SavePreset { kind: PresetKind::Fx, .. })));
    assert!(render(&app).contains("Save effect preset"));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char('1'));
    key(&mut app, &mut c, KeyCode::Char('s'));
    assert!(matches!(app.modal, Some(Modal::SavePreset { kind: PresetKind::Eq, .. })));
    assert!(render(&app).contains("Save EQ preset"));
    key(&mut app, &mut c, KeyCode::Esc);

    // QuickPreset Tab switches between EQ and FX lists
    key(&mut app, &mut c, KeyCode::Char('p'));
    assert_eq!(picker(&app).unwrap().items.len(), 2);
    assert!(picker(&app).unwrap().items.iter().any(|(l, v)| v == "Bass boost" && l == "Bass boost  [Graphic 10]"));
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(app.modal, Some(Modal::QuickPreset { kind: PresetKind::Fx, .. })));
    assert!(picker(&app).unwrap().items.iter().any(|(l, _)| l == "Warm analog"));
    key(&mut app, &mut c, KeyCode::Esc);

    // Outputs tab BindDevice Tab toggles EQ/FX binding, and :fallback fx works
    key(&mut app, &mut c, KeyCode::Char('5'));
    key(&mut app, &mut c, KeyCode::Char('B'));
    assert!(matches!(app.modal, Some(Modal::BindDevice { kind: PresetKind::Eq, .. })));
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(app.modal, Some(Modal::BindDevice { kind: PresetKind::Fx, .. })));
    key(&mut app, &mut c, KeyCode::Down);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceProfile { kind: PresetKind::Fx, preset: Some(_), .. })));

    palette(&mut app, &mut c, "fallback fx Warm");
    assert!(matches!(c.sent.last(), Some(Request::SetFallbackPreset { kind: PresetKind::Fx, preset: Some(p) }) if p == "Warm analog"));
    assert_eq!(app.fallback_fx_preset.as_deref(), Some("Warm analog"));
    palette(&mut app, &mut c, "fallback fx none");
    assert!(matches!(c.sent.last(), Some(Request::SetFallbackPreset { kind: PresetKind::Fx, preset: None })));
    assert!(app.fallback_fx_preset.is_none());
}

#[test]
fn undo_after_preset_load_restores_preamps_and_preset_names() {
    let mut app = App::new(EqSettings { preamp_db: -1.5, auto_preamp: false, ..presets::load_eq_preset("Vocal").unwrap().to_settings() });
    app.eq_preset = Some("Vocal".into());
    app.fx_preset = Some("Late night".into());
    let mut c = Fake::new();

    key(&mut app, &mut c, KeyCode::Char('4'));
    key(&mut app, &mut c, KeyCode::Down); // Bass boost
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.eq_preset.as_deref(), Some("Bass boost"));
    assert_eq!(app.fx_preset.as_deref(), Some("Late night"));

    key(&mut app, &mut c, KeyCode::Char('u'));
    assert_eq!(app.eq_preset.as_deref(), Some("Vocal"));
    assert_eq!(app.fx_preset.as_deref(), Some("Late night"));
    assert_eq!(app.settings.preamp_db, -1.5);
    let Some(Request::Set { settings, .. }) = c.sent.last() else { panic!("{:?}", c.sent.last()) };
    assert_eq!(settings["eq_preset"], "Vocal");
    assert_eq!(settings["fx_preset"], "Late night");
    assert_eq!(settings["eq_preamps"]["graphic10"]["preamp_db"], -1.5);
}

#[test]
fn palette_speaker_autoeq_refresh_import_and_export_commands() {
    let mut app = App::new(presets::graphic_10_flat());
    app.settings.correction = Some(corr("HD 650", 2));
    let mut c = Fake::new();

    palette(&mut app, &mut c, "speaker genelec");
    assert_eq!(app.autoeq_source, "spinorama");
    assert!(matches!(c.sent.last(), Some(Request::OnlineSearch { source, refresh: false, .. }) if source == "spinorama"));
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::OnlineApply { source, .. }) if source == "spinorama"));

    palette(&mut app, &mut c, "autoeq-refresh hd 650");
    assert!(matches!(c.sent.last(), Some(Request::OnlineSearch { source, refresh: true, .. }) if source == "autoeq"));
    key(&mut app, &mut c, KeyCode::Esc);

    let dir = std::env::temp_dir().join(format!("eqx-tui-impexp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let eq_in = dir.join("MyRoom.txt");
    let fx_in = dir.join("MyFx.json");
    let eq_out = dir.join("out.txt");
    let fx_out = dir.join("out.json");
    let corr_out = dir.join("corr.txt");
    std::fs::write(&eq_in, "Preamp: -1 dB\nFilter 1: ON PK Fc 100 Hz Gain 2 dB Q 1\n").unwrap();
    std::fs::write(&fx_in, "{\"effects\":[]}").unwrap();

    palette(&mut app, &mut c, &format!("import-preset {}", eq_in.display()));
    assert!(matches!(c.sent.last(), Some(Request::ImportPreset { kind: PresetKind::Eq, .. })));
    palette(&mut app, &mut c, &format!("import-preset {}", fx_in.display()));
    assert!(matches!(c.sent.last(), Some(Request::ImportPreset { kind: PresetKind::Fx, .. })));

    palette(&mut app, &mut c, &format!("export {}", eq_out.display()));
    assert!(eq_out.exists());
    palette(&mut app, &mut c, &format!("export-fx {}", fx_out.display()));
    assert!(fx_out.exists());
    palette(&mut app, &mut c, &format!("export-correction {}", corr_out.display()));
    assert!(corr_out.exists());

    palette(&mut app, &mut c, "import-ir /tmp/room.wav");
    assert!(matches!(c.sent.last(), Some(Request::ImportIr { .. })));

    let _ = std::fs::remove_dir_all(&dir);
}
