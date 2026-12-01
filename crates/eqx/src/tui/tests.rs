use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use eqx_dsp::{ChannelMode, EqSettings, FilterType};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::presets;
use crate::proto::{AppInfo, AuItem, AutoEqHit, LoadScope, OutputItem, Request, Response, Status};
use crate::tui::input::{handle_apps_key, handle_effects_key, handle_key, handle_mouse, parse_value};
use crate::tui::state::{Api, App, EditKind, EqViewMode, Modal, SpectrumMode, Tab};
use crate::tui::theme::ThemeKind;
use crate::tui::views::draw;
use crate::tui::widgets::curve;

struct Fake {
    sent: Vec<Request>,
    fail: bool,
    remote: Option<EqSettings>,
}

impl Fake {
    fn new() -> Self {
        Self { sent: vec![], fail: false, remote: None }
    }
}

impl Api for Fake {
    fn call(&mut self, req: &Request) -> Result<Response, String> {
        self.sent.push(req.clone());
        if self.fail {
            return Err("daemon gone".into());
        }
        let mut r = Response::ok();
        match req {
            Request::Set { settings, .. } => r.settings = serde_json::from_value(settings.clone()).ok(),
            Request::Get => r.settings = self.remote.clone(),
            Request::ListPresets => r.presets = Some(vec!["Flat".into(), "Bass boost".into()]),
            Request::LoadPreset { name, .. } => {
                if let Ok(s) = presets::load(name) {
                    r.settings = Some(s);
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
            }
            Request::SetDeviceProfile { uid, preset } => {
                let mut m = BTreeMap::new();
                if let Some(p) = preset {
                    m.insert(uid.clone(), p.clone());
                }
                r.device_profiles = Some(m);
            }
            Request::AutoEqSearch { .. } => {
                r.autoeq_hits = Some(vec![AutoEqHit { name: "Sennheiser HD 650".into(), source: "oratory1990".into(), path: "oratory1990/HD650".into() }]);
            }
            Request::ListAudioUnits => {
                r.audio_units = Some(vec![AuItem { name: "Apple: AUDelay".into(), subtype: "dely".into(), manufacturer: "appl".into() }]);
            }
            _ => {}
        }
        Ok(r)
    }

    fn call_slow(&mut self, req: &Request) -> Result<Response, String> {
        self.call(req)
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

#[test]
fn esc_never_quits_while_ctrl_q_quits_and_tabs_work_everywhere() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    assert!(!key(&mut app, &mut c, KeyCode::Esc));
    assert!(!key(&mut app, &mut c, KeyCode::Char('2')));
    assert_eq!(app.tab, Tab::Effects);
    assert!(!key(&mut app, &mut c, KeyCode::Char('1')));
    assert_eq!(app.tab, Tab::Eq);
    assert!(handle_key(&mut app, &mut c, KeyCode::Char('q'), KeyModifiers::CONTROL));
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
fn graphic_mode_arrows_and_hjkl_match_and_scrolls_many_bands() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('v'));
    assert_eq!(app.eq_view, EqViewMode::Graphic);
    key(&mut app, &mut c, KeyCode::Char('k'));
    assert_eq!(app.settings.bands[0].gain_db, 0.5);
    key(&mut app, &mut c, KeyCode::Char('l'));
    assert_eq!(app.selected, 1);
    key(&mut app, &mut c, KeyCode::Up);
    assert_eq!(app.settings.bands[1].gain_db, 0.5);
    key(&mut app, &mut c, KeyCode::Char('h'));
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
    handle_key(&mut app, &mut c, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert_eq!(app.settings.bands[0].gain_db, 2.5);

    key(&mut app, &mut c, KeyCode::Char('A'));
    assert!(app.ab_is_b);
    assert_eq!(app.settings.bands[0].gain_db, 2.5);
    key(&mut app, &mut c, KeyCode::Left);
    assert_eq!(app.settings.bands[0].gain_db, 2.0);
    key(&mut app, &mut c, KeyCode::Char('A'));
    assert_eq!(app.settings.bands[0].gain_db, 2.5);
}

#[test]
fn effects_add_modal_edit_reorder_delete_and_global_keys_work() {
    let mut app = App::new(EqSettings::default());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char('2'));
    assert_eq!(app.tab, Tab::Effects);

    key(&mut app, &mut c, KeyCode::Char('a'));
    assert!(matches!(app.modal, Some(Modal::AddEffect { .. })));
    for ch in "Exciter".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.settings.effects.len(), 1);
    assert_eq!(app.settings.effects[0].name(), "Exciter");

    key(&mut app, &mut c, KeyCode::Char('u'));
    assert!(app.settings.effects.is_empty());

    key(&mut app, &mut c, KeyCode::Char('a'));
    for ch in "Room".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Enter);
    let rt_before = app.settings.effects[0].params()[1].value;
    key(&mut app, &mut c, KeyCode::Char('e'));
    assert!(app.settings.effects[0].params()[1].value > rt_before);

    assert!(!handle_effects_key(&mut app, KeyCode::Char('d')));
    assert!(handle_effects_key(&mut app, KeyCode::Char('d')));
    assert!(app.settings.effects.is_empty());
}

#[test]
fn apps_tab_keys_and_confirm_clear() {
    let mut app = App::new(EqSettings::default());
    app.tab = Tab::Apps;
    app.apps = vec![
        AppInfo { key: "com.spotify.client".into(), display_name: "Spotify".into(), pid: 1, running: true, controlled: false, gain: 1.0 },
    ];
    let r = handle_apps_key(&mut app, KeyCode::Left).unwrap();
    assert!(matches!(r, Request::SetAppVolume { key, gain } if key == "com.spotify.client" && gain == 0.95));
    assert!(handle_apps_key(&mut app, KeyCode::Char('d')).is_none());
    assert!(matches!(handle_apps_key(&mut app, KeyCode::Char('d')), Some(Request::ClearApp { .. })));
}

#[test]
fn modals_help_presets_outputs_bind_and_autoeq() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();

    key(&mut app, &mut c, KeyCode::Char('?'));
    assert!(matches!(app.modal, Some(Modal::Help)));
    key(&mut app, &mut c, KeyCode::Esc);
    assert!(app.modal.is_none());

    key(&mut app, &mut c, KeyCode::Char('p'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { scope: LoadScope::All, .. })));
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(app.modal, Some(Modal::QuickPreset { scope: LoadScope::EqOnly, .. })));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char('5'));
    assert_eq!(app.tab, Tab::Outputs);
    key(&mut app, &mut c, KeyCode::Char('a'));
    assert!(matches!(app.modal, Some(Modal::BindDevice { .. })));
    key(&mut app, &mut c, KeyCode::Down);
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(matches!(c.sent.last(), Some(Request::SetDeviceProfile { preset: Some(_), .. })));

    key(&mut app, &mut c, KeyCode::Char('4'));
    key(&mut app, &mut c, KeyCode::Char('/'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { .. })));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char('l'));
    key(&mut app, &mut c, KeyCode::Char('/'));
    for ch in "hd 650".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.autoeq_hits.len(), 1);
}

#[test]
fn theme_spectrum_zoom_and_parametric_enter_opens_gain_first() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    assert_eq!(app.theme.kind, ThemeKind::StudioDark);
    key(&mut app, &mut c, KeyCode::Char('T'));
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
    for ch in "-4.5".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Tab);
    for ch in "3.2k".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Tab);
    for ch in "2".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Enter);
    let b = &app.settings.bands[1];
    assert_eq!((b.freq, b.gain_db, b.q), (3200.0, -4.5, 2.0));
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
fn vim_motions_yank_paste_coarse_steps_and_command_mode() {
    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();

    key(&mut app, &mut c, KeyCode::Char('g'));
    key(&mut app, &mut c, KeyCode::Char('t'));
    assert_eq!(app.tab, Tab::Effects);
    key(&mut app, &mut c, KeyCode::Char('g'));
    key(&mut app, &mut c, KeyCode::Char('T'));
    assert_eq!(app.tab, Tab::Eq);

    key(&mut app, &mut c, KeyCode::Char('G'));
    assert_eq!(app.selected, 9);
    key(&mut app, &mut c, KeyCode::Char('g'));
    key(&mut app, &mut c, KeyCode::Char('g'));
    assert_eq!(app.selected, 0);

    key(&mut app, &mut c, KeyCode::Char('L'));
    assert_eq!(app.settings.bands[0].gain_db, 2.0);
    handle_key(&mut app, &mut c, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!(app.settings.bands[0].gain_db, 5.0);
    handle_key(&mut app, &mut c, KeyCode::Char('d'), KeyModifiers::CONTROL);
    assert_eq!(app.settings.bands[0].gain_db, 2.0);
    key(&mut app, &mut c, KeyCode::Char('0'));
    assert_eq!(app.settings.bands[0].gain_db, 0.0);

    key(&mut app, &mut c, KeyCode::Char('L'));
    key(&mut app, &mut c, KeyCode::Char('y'));
    key(&mut app, &mut c, KeyCode::Char('y'));
    assert!(app.yanked_band.is_some());
    let count_before = app.settings.bands.len();
    key(&mut app, &mut c, KeyCode::Char('Y'));
    assert_eq!(app.settings.bands.len(), count_before + 1);
    assert_eq!(app.settings.bands[1].gain_db, 2.0);

    key(&mut app, &mut c, KeyCode::Char('p'));
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 0, .. })));
    handle_key(&mut app, &mut c, KeyCode::Char('n'), KeyModifiers::CONTROL);
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 1, .. })));
    handle_key(&mut app, &mut c, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(matches!(app.modal, Some(Modal::QuickPreset { sel: 0, .. })));
    key(&mut app, &mut c, KeyCode::Esc);

    key(&mut app, &mut c, KeyCode::Char(':'));
    assert!(matches!(app.modal, Some(Modal::Command(_))));
    for ch in "bypass".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    assert!(!key(&mut app, &mut c, KeyCode::Enter));
    assert!(app.settings.bypass);

    key(&mut app, &mut c, KeyCode::Char(':'));
    for ch in "preamp -3".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Enter);
    assert!(!app.settings.auto_preamp);
    assert_eq!(app.settings.preamp_db, -3.0);

    key(&mut app, &mut c, KeyCode::Char(':'));
    for ch in "q".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    assert!(key(&mut app, &mut c, KeyCode::Enter));
}

#[test]
fn accent_parses_names_and_hex() {
    use crate::tui::theme::parse_accent;
    use ratatui::style::Color;
    assert_eq!(parse_accent("blue"), Some(Color::Rgb(47, 107, 255)));
    assert_eq!(parse_accent("Orange"), Some(Color::Rgb(255, 107, 61)));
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
    use crate::tui::input::palette_matches;
    let names = |b: &str| palette_matches(b).iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names("").len(), crate::tui::input::COMMANDS.len());
    assert_eq!(names("pre")[..2], ["preset", "preamp"]);
    assert!(names("acc").contains(&"accent"));
    assert!(names("lmt").contains(&"limiter"));
    assert_eq!(names("accent bl"), ["accent"]);

    let mut app = App::new(presets::graphic_10_flat());
    let mut c = Fake::new();
    key(&mut app, &mut c, KeyCode::Char(':'));
    for ch in "acc".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Tab);
    assert!(matches!(&app.modal, Some(Modal::Command(b)) if b == "accent "));

    key(&mut app, &mut c, KeyCode::Esc);
    key(&mut app, &mut c, KeyCode::Char(':'));
    for ch in "bypa".chars() {
        key(&mut app, &mut c, KeyCode::Char(ch));
    }
    key(&mut app, &mut c, KeyCode::Down);
    let before = app.settings.bypass;
    key(&mut app, &mut c, KeyCode::Enter);
    assert_eq!(app.settings.bypass, !before);
    assert!(app.modal.is_none());
}
