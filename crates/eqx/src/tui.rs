use std::collections::HashMap;
use std::time::{Duration, Instant};

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use eqx_dsp::{BandParams, Coeffs, EffectSpec, EqSettings, FilterType};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CLine};
use ratatui::widgets::{Block, Borders, Cell, Clear, Gauge, Paragraph, Row, Sparkline, Table, TableState, Wrap};

use crate::presets;
use crate::proto::{AppInfo, AuItem, Client, Request, Response, Status};

pub trait Api {
    fn call(&mut self, req: &Request) -> Result<Response, String>;
    fn call_slow(&mut self, req: &Request) -> Result<Response, String>;
}

impl Api for Client {
    fn call(&mut self, req: &Request) -> Result<Response, String> {
        Client::call(self, req)
    }
    fn call_slow(&mut self, req: &Request) -> Result<Response, String> {
        self.call_with_timeout(req, Duration::from_secs(8))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EditKind {
    Freq,
    Gain,
    Q,
    Param,
    Vol,
    Preamp,
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub kind: EditKind,
    pub buf: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub kind: EditKind,
    pub idx: usize,
    pub start_row: u16,
    pub start_val: f64,
    pub moved: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Hit {
    pub bands: Rect,
    pub effects: Rect,
    pub apps: Rect,
    pub bands_off: usize,
    pub effects_off: usize,
    pub apps_off: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    Bands,
    Effects,
    Apps,
}

pub struct App {
    pub focus: Focus,
    pub eff_sel: usize,
    pub param_sel: usize,
    pub apps: Vec<AppInfo>,
    pub app_sel: usize,
    pub au_menu: Option<(Vec<AuItem>, usize)>,
    pub settings: EqSettings,
    pub selected: usize,
    pub status: Option<Status>,
    pub message: String,
    pub prompt: Option<String>,
    pub preset_names: Vec<String>,
    pub preset_idx: usize,
    pub sample_rate: f64,
    pub confirmed: EqSettings,
    pub confirm: Option<char>,
    pub prev_gain: HashMap<String, f64>,
    pub last_edit: Instant,
    pub edit: Option<Edit>,
    pub drag: Option<Drag>,
    pub hit: std::cell::Cell<Hit>,
}

impl App {
    pub fn new(settings: EqSettings) -> Self {
        let settings_copy = settings.clone();
        Self { focus: Focus::Bands, eff_sel: 0, param_sel: 0, apps: Vec::new(), app_sel: 0, au_menu: None, settings, selected: 0, status: None, message: String::new(), prompt: None, preset_names: Vec::new(), preset_idx: 0, sample_rate: 48_000.0, confirmed: settings_copy, confirm: None, prev_gain: HashMap::new(), last_edit: Instant::now() - Duration::from_secs(10), edit: None, drag: None, hit: std::cell::Cell::new(Hit::default()) }
    }
}

const TYPES: [FilterType; 8] = [
    FilterType::Peak,
    FilterType::LowShelf,
    FilterType::HighShelf,
    FilterType::LowPass,
    FilterType::HighPass,
    FilterType::BandPass,
    FilterType::Notch,
    FilterType::AllPass,
];

fn type_name(t: FilterType) -> &'static str {
    match t {
        FilterType::Peak => "Peak",
        FilterType::LowShelf => "LowShelf",
        FilterType::HighShelf => "HighShelf",
        FilterType::LowPass => "LowPass",
        FilterType::HighPass => "HighPass",
        FilterType::BandPass => "BandPass",
        FilterType::Notch => "Notch",
        FilterType::AllPass => "AllPass",
    }
}

fn rms_db(v: f64) -> f64 {
    if v <= 1e-7 { -90.0 } else { 20.0 * v.log10() }
}

pub fn curve(settings: &EqSettings, sr: f64, points: usize) -> Vec<(f64, f64)> {
    let coeffs: Vec<Coeffs> = settings.bands.iter().map(|b| Coeffs::design(b, sr)).collect();
    (0..points)
        .map(|i| {
            let t = i as f64 / (points - 1) as f64;
            let f = 20.0 * (20_000.0f64 / 20.0).powf(t);
            let g = if settings.bypass { 0.0 } else { coeffs.iter().map(|c| c.magnitude_db(f, sr)).sum::<f64>() + settings.preamp_db };
            (t, g)
        })
        .collect()
}

const MIN_W: u16 = 60;

fn help_text(app: &App) -> String {
    if let Some(p) = &app.prompt {
        return format!(" save preset as: {p}_  (Enter save, Esc cancel)");
    }
    if let Some(e) = &app.edit {
        let tab = if app.focus == Focus::Bands { "  Tab next field" } else { "" };
        return format!(" set {}: {}_   Enter apply  Esc cancel{tab}", edit_label(app, e.kind), e.buf);
    }
    match app.focus {
        Focus::Bands => " Esc quit  Tab→effects  ↑↓ band  ←→ gain  Enter type value  click/scroll  PgUp/Dn ±3  f/F freq  q/Q Q  t type  space on/off  a add  d del  p/P preamp  g type preamp  </> balance  b bypass  n/N preset  s save  r reset".to_string(),
        Focus::Apps => " Esc quit  Tab→bands  ↑↓ app  ←→ volume ±5%  Enter type %  m mute/unmute  0 reset to 100%  d stop controlling".to_string(),
        Focus::Effects => " Esc quit  Tab→apps  ↑↓ effect  [ ] param  ←→ value  Enter type value  space on/off  1 comp 2 bass 3 crossfeed 4 widener 5 room  u AudioUnit  p room preset  d del  { } move  b bypass".to_string(),
    }
}

fn edit_label(app: &App, kind: EditKind) -> String {
    let b = app.settings.bands.get(app.selected);
    match kind {
        EditKind::Freq => format!("freq Hz (now {:.0}; 2k = 2000)", b.map(|b| b.freq).unwrap_or(0.0)),
        EditKind::Gain => format!("gain dB (now {:+.1})", b.map(|b| b.gain_db).unwrap_or(0.0)),
        EditKind::Q => format!("Q (now {:.2})", b.map(|b| b.q).unwrap_or(0.0)),
        EditKind::Param => app
            .settings
            .effects
            .get(app.eff_sel)
            .and_then(|e| e.params().get(app.param_sel.min(max_param(app, app.eff_sel))).map(|p| format!("{} (now {:.2}, {}..{})", p.name, p.value, p.min, p.max)))
            .unwrap_or_default(),
        EditKind::Preamp => format!("preamp dB (now {:+.1})", app.settings.preamp_db),
        EditKind::Vol => format!("volume % (now {:.0})", app.apps.get(app.app_sel).map(|a| a.gain * 100.0).unwrap_or(100.0)),
    }
}

fn help_height(app: &App, width: u16) -> u16 {
    let w = width.max(1) as usize;
    let lines = help_text(app).chars().count().div_ceil(w).max(1);
    (1 + lines).min(5) as u16
}

pub struct Heights {
    pub bands: u16,
    pub effects: u16,
    pub apps: u16,
}

pub fn heights(app: &App, total: u16, help_h: u16) -> Option<Heights> {
    const HEADER: u16 = 1;
    const SPECTRUM: u16 = 3;
    const METERS: u16 = 2;
    const CURVE_MIN: u16 = 4;
    let fixed = HEADER + SPECTRUM + METERS + CURVE_MIN + help_h;
    let mut want = [
        (app.settings.bands.len().min(12) as u16 + 3, 5u16),
        (app.settings.effects.len().clamp(1, 8) as u16 + 3, 4),
        (app.apps.len().clamp(1, 6) as u16 + 2, 3),
    ];
    let min_sum: u16 = want.iter().map(|w| w.1).sum();
    if total < fixed + min_sum {
        return None;
    }
    let budget = total - fixed;
    while want.iter().map(|w| w.0).sum::<u16>() > budget {
        let Some(i) = (0..3).filter(|i| want[*i].0 > want[*i].1).max_by_key(|i| want[*i].0 - want[*i].1) else { break };
        want[i].0 -= 1;
    }
    Some(Heights { bands: want[0].0, effects: want[1].0, apps: want[2].0 })
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let help_h = help_height(app, area.width);
    let hs = match heights(app, area.height, help_h) {
        Some(h) if area.width >= MIN_W => h,
        _ => {
            f.render_widget(Paragraph::new(format!("terminal too small ({}x{}); enlarge the window to at least {MIN_W}x26", area.width, area.height)).wrap(Wrap { trim: true }), area);
            return;
        }
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(3),
            Constraint::Length(hs.bands),
            Constraint::Length(hs.effects),
            Constraint::Length(hs.apps),
            Constraint::Length(2),
            Constraint::Length(help_h),
        ])
        .split(area);

    let header = match &app.status {
        Some(s) if !s.output_uid.is_empty() => format!(
            " eqx  out: {}  {} Hz  {}{}",
            s.output_uid,
            s.sample_rate,
            if app.settings.bypass { "[BYPASS] " } else { "" },
            if s.unsupported > 0 { format!("(skipped {} unsupported callbacks)", s.unsupported) } else { String::new() }
        ),
        Some(_) => " eqx  engine not running (output is a virtual device or capture failed)".to_string(),
        None => " eqx  daemon not reachable".to_string(),
    };
    f.render_widget(Paragraph::new(header).style(Style::default().add_modifier(Modifier::BOLD)), rows[0]);

    draw_curve(f, rows[1], app);
    draw_spectrum(f, rows[2], app);
    draw_bands(f, rows[3], app);
    draw_effects(f, rows[4], app);
    draw_apps(f, rows[5], app);
    draw_meters(f, rows[6], app);

    let help = help_text(app);
    let msg = Line::from(vec![Span::styled(format!(" {}", app.message), Style::default().fg(Color::Yellow))]);
    let menu_area = area;
    f.render_widget(Paragraph::new(vec![msg, Line::from(help)]).wrap(Wrap { trim: true }), rows[7]);
    if let Some((items, sel)) = &app.au_menu {
        draw_au_menu(f, menu_area, items, *sel);
    }
}

fn draw_au_menu(f: &mut Frame, area: Rect, items: &[AuItem], sel: usize) {
    let w = area.width.min(60);
    let h = area.height.min(18);
    let r = Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h };
    f.render_widget(Clear, r);
    let visible = h.saturating_sub(2) as usize;
    let start = sel.saturating_sub(visible.saturating_sub(1)).min(items.len().saturating_sub(visible));
    let lines: Vec<Line> = items
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, u)| Line::styled(format!(" {} ", u.name), if i == sel { Style::default().bg(Color::Blue).fg(Color::White) } else { Style::default() }))
        .collect();
    f.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL).title("add AudioUnit (↑↓ Enter, Esc cancel)")), r);
}

fn draw_curve(f: &mut Frame, area: Rect, app: &App) {
    let pts = curve(&app.settings, app.sample_rate, 200);
    let canvas = Canvas::default()
        .block(Block::default().borders(Borders::ALL).title("response (20 Hz – 20 kHz, ±18 dB)"))
        .marker(Marker::Braille)
        .x_bounds([0.0, 1.0])
        .y_bounds([-18.0, 18.0])
        .paint(move |ctx| {
            ctx.draw(&CLine { x1: 0.0, y1: 0.0, x2: 1.0, y2: 0.0, color: Color::DarkGray });
            for w in pts.windows(2) {
                ctx.draw(&CLine { x1: w[0].0, y1: w[0].1.clamp(-18.0, 18.0), x2: w[1].0, y2: w[1].1.clamp(-18.0, 18.0), color: Color::Cyan });
            }
        });
    f.render_widget(canvas, area);
}

fn draw_bands(f: &mut Frame, area: Rect, app: &App) {
    let header = Row::new(["#", "on", "type", "freq Hz", "gain dB", "Q"]).style(Style::default().add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = app
        .settings
        .bands
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let style = if i == app.selected { Style::default().bg(Color::Blue).fg(Color::White) } else { Style::default() };
            Row::new([
                Cell::from(format!("{}", i + 1)),
                Cell::from(if b.enabled { "●" } else { "○" }),
                Cell::from(type_name(b.kind)),
                Cell::from(format!("{:.0}", b.freq)),
                Cell::from(format!("{:+.1}", b.gain_db)),
                Cell::from(format!("{:.2}", b.q)),
            ])
            .style(style)
        })
        .collect();
    let title = format!("bands  preamp {:+.1} dB  balance {:+.2}  limiter {:.1} dB", app.settings.preamp_db, app.settings.balance, app.settings.limiter_ceiling_db);
    let table = Table::new(rows, [Constraint::Length(3), Constraint::Length(3), Constraint::Length(10), Constraint::Length(9), Constraint::Length(9), Constraint::Length(6)])
        .header(header)
        .block(Block::default().borders(Borders::ALL).title(title));
    let mut state = TableState::default().with_selected(Some(app.selected.min(app.settings.bands.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    let mut h = app.hit.get();
    h.bands = area;
    h.bands_off = state.offset();
    app.hit.set(h);
}

fn draw_spectrum(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default().borders(Borders::ALL).title("spectrum (output)");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let Some(st) = app.status.as_ref().filter(|s| !s.spectrum.is_empty()) else { return };
    let w = inner.width as usize;
    if w == 0 {
        return;
    }
    let data: Vec<u64> = (0..w)
        .map(|x| {
            let lo = x * st.spectrum.len() / w;
            let hi = (((x + 1) * st.spectrum.len()).div_ceil(w)).clamp(lo + 1, st.spectrum.len());
            let m = st.spectrum[lo..hi].iter().cloned().fold(f32::MIN, f32::max);
            (m + 90.0).clamp(0.0, 90.0) as u64
        })
        .collect();
    f.render_widget(Sparkline::default().data(&data).max(90).style(Style::default().fg(Color::Magenta)), inner);
}

fn draw_effects(f: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Effects;
    let rows: Vec<Row> = app
        .settings
        .effects
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let style = if focused && i == app.eff_sel { Style::default().bg(Color::Blue).fg(Color::White) } else { Style::default() };
            let params = e.params();
            let cur = app.param_sel.min(params.len().saturating_sub(1));
            let text = params
                .iter()
                .enumerate()
                .map(|(k, p)| if focused && i == app.eff_sel && k == cur { format!("[{} {:.1}]", p.name, p.value) } else { format!("{} {:.1}", p.name, p.value) })
                .collect::<Vec<_>>()
                .join("   ");
            Row::new([Cell::from(format!("{}", i + 1)), Cell::from(if e.enabled() { "●" } else { "○" }), Cell::from(e.name()), Cell::from(text)]).style(style)
        })
        .collect();
    let title = if focused { "effects (focused)" } else { "effects (Tab to focus)" };
    let table = Table::new(rows, [Constraint::Length(3), Constraint::Length(3), Constraint::Length(26), Constraint::Min(20)]).block(Block::default().borders(Borders::ALL).title(title));
    let mut state = TableState::default().with_selected(Some(app.eff_sel.min(app.settings.effects.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    let mut h = app.hit.get();
    h.effects = area;
    h.effects_off = state.offset();
    app.hit.set(h);
}

fn draw_apps(f: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Apps;
    let rows: Vec<Row> = app
        .apps
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let style = if focused && i == app.app_sel { Style::default().bg(Color::Blue).fg(Color::White) } else { Style::default() };
            let state = if a.running { "playing" } else { "idle" };
            let vol = if a.controlled { format!("{:>3.0}%", a.gain * 100.0) } else { "  – ".to_string() };
            Row::new([Cell::from(a.key.clone()), Cell::from(state), Cell::from(vol)]).style(style)
        })
        .collect();
    let title = if focused { "app volumes (focused)" } else { "app volumes (Tab to focus; apps that play audio appear here)" };
    let table = Table::new(rows, [Constraint::Min(30), Constraint::Length(8), Constraint::Length(6)]).block(Block::default().borders(Borders::ALL).title(title));
    let mut state = TableState::default().with_selected(Some(app.app_sel.min(app.apps.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    let mut h = app.hit.get();
    h.apps = area;
    h.apps_off = state.offset();
    app.hit.set(h);
}

pub fn handle_apps_key(app: &mut App, code: KeyCode) -> Option<Request> {
    let n = app.apps.len();
    if n == 0 {
        return None;
    }
    let sel = app.app_sel.min(n - 1);
    let a = app.apps[sel].clone();
    match code {
        KeyCode::Up => {
            app.app_sel = sel.saturating_sub(1);
            None
        }
        KeyCode::Down => {
            app.app_sel = (sel + 1).min(n - 1);
            None
        }
        KeyCode::Left | KeyCode::Right => {
            let g = (a.gain + if code == KeyCode::Right { 0.05 } else { -0.05 }).clamp(0.0, 2.0);
            let g = (g * 100.0).round() / 100.0;
            app.apps[sel].gain = g;
            app.apps[sel].controlled = true;
            Some(Request::SetAppVolume { key: a.key, gain: g })
        }
        KeyCode::Char('m') => {
            let muted = a.controlled && a.gain == 0.0;
            let g = if muted {
                app.prev_gain.remove(&a.key).filter(|g| *g > 0.0).unwrap_or(1.0)
            } else {
                if a.gain > 0.0 {
                    app.prev_gain.insert(a.key.clone(), a.gain);
                }
                0.0
            };
            app.apps[sel].gain = g;
            app.apps[sel].controlled = true;
            Some(Request::SetAppVolume { key: a.key, gain: g })
        }
        KeyCode::Char('0') => {
            app.apps[sel].gain = 1.0;
            app.apps[sel].controlled = true;
            Some(Request::SetAppVolume { key: a.key, gain: 1.0 })
        }
        KeyCode::Char('d') => {
            app.apps[sel].controlled = false;
            app.apps[sel].gain = 1.0;
            Some(Request::ClearApp { key: a.key })
        }
        _ => None,
    }
}

fn draw_meters(f: &mut Frame, area: Rect, app: &App) {
    let (i, o) = app.status.as_ref().map(|s| (rms_db(s.in_rms), rms_db(s.out_rms))).unwrap_or((-90.0, -90.0));
    let parts = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(1), Constraint::Length(1)]).split(area);
    let gauge = |label: &str, db: f64| Gauge::default().label(format!("{label} {db:.1} dB")).ratio(((db + 60.0) / 60.0).clamp(0.0, 1.0)).gauge_style(Style::default().fg(if db > -3.0 { Color::Red } else { Color::Green }));
    f.render_widget(gauge("in ", i), parts[0]);
    f.render_widget(gauge("out", o), parts[1]);
}

fn same(a: &EqSettings, b: &EqSettings) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

fn adopt(app: &mut App, settings: EqSettings) {
    app.confirmed = settings.clone();
    app.settings = settings;
    app.selected = app.selected.min(app.settings.bands.len().saturating_sub(1));
    app.eff_sel = app.eff_sel.min(app.settings.effects.len().saturating_sub(1));
}

fn push(client: &mut impl Api, app: &mut App) {
    app.last_edit = Instant::now();
    match client.call(&Request::Set { settings: app.settings.clone() }) {
        Ok(r) if r.ok => {
            if let Some(s) = r.settings {
                adopt(app, s);
            } else {
                app.confirmed = app.settings.clone();
            }
        }
        Ok(r) => {
            app.message = r.error.unwrap_or_else(|| "daemon rejected the change".into());
            app.settings = app.confirmed.clone();
        }
        Err(e) => {
            app.message = format!("not applied: {e}");
            app.settings = app.confirmed.clone();
        }
    }
}

pub fn refresh(client: &mut impl Api, app: &mut App) {
    if app.prompt.is_some() || app.au_menu.is_some() || app.last_edit.elapsed() < Duration::from_millis(800) {
        return;
    }
    if let Ok(r) = client.call(&Request::Get)
        && r.ok
        && let Some(s) = r.settings
        && !same(&s, &app.confirmed) {
            adopt(app, s);
        }
}

pub fn handle_au_menu_key(app: &mut App, code: KeyCode) -> Option<Request> {
    let (items, sel) = app.au_menu.as_mut()?;
    match code {
        KeyCode::Up => *sel = sel.saturating_sub(1),
        KeyCode::Down => *sel = (*sel + 1).min(items.len().saturating_sub(1)),
        KeyCode::Esc => app.au_menu = None,
        KeyCode::Enter => {
            let it = items.get(*sel)?.clone();
            app.au_menu = None;
            return Some(Request::AddAudioUnit { subtype: it.subtype, manufacturer: it.manufacturer });
        }
        _ => {}
    }
    None
}

fn max_param(app: &App, sel: usize) -> usize {
    app.settings.effects.get(sel).map(|e| e.params().len().saturating_sub(1)).unwrap_or(0)
}

pub fn handle_effects_key(app: &mut App, code: KeyCode) -> bool {
    let n = app.settings.effects.len();
    let sel = app.eff_sel.min(n.saturating_sub(1));
    match code {
        KeyCode::Up => {
            app.eff_sel = sel.saturating_sub(1);
            app.param_sel = 0;
        }
        KeyCode::Down => {
            app.eff_sel = (sel + 1).min(n.saturating_sub(1));
            app.param_sel = 0;
        }
        KeyCode::Char('[') => app.param_sel = app.param_sel.min(max_param(app, sel)).saturating_sub(1),
        KeyCode::Char(']') => app.param_sel = (app.param_sel + 1).min(max_param(app, sel)),
        KeyCode::Left | KeyCode::Right if n > 0 => {
            let e = &mut app.settings.effects[sel];
            let params = e.params();
            if params.is_empty() {
                app.message = "this effect has no adjustable parameters".into();
                return false;
            }
            let idx = app.param_sel.min(params.len() - 1);
            let step = params[idx].step * if code == KeyCode::Right { 1.0 } else { -1.0 };
            e.set_param(idx, params[idx].value + step);
            return true;
        }
        KeyCode::Char(' ') if n > 0 => {
            let e = &mut app.settings.effects[sel];
            e.set_enabled(!e.enabled());
            return true;
        }
        KeyCode::Char(c @ '1'..='5') => {
            if n < eqx_dsp::MAX_EFFECTS
                && let Some(e) = EffectSpec::default_for(EffectSpec::KINDS[c as usize - '1' as usize]) {
                    app.settings.effects.push(e);
                    app.eff_sel = app.settings.effects.len() - 1;
                    app.param_sel = 0;
                    return true;
                }
        }
        KeyCode::Char('p') if n > 0 => {
            if let EffectSpec::Room(r) = &mut app.settings.effects[sel] {
                let cur = eqx_dsp::ROOM_PRESETS.iter().position(|(_, p)| p.size == r.size && p.rt60_s == r.rt60_s).map(|i| i + 1).unwrap_or(0);
                let (_, next) = eqx_dsp::ROOM_PRESETS[cur % eqx_dsp::ROOM_PRESETS.len()];
                *r = eqx_dsp::RoomParams { enabled: r.enabled, ..next };
                return true;
            }
        }
        KeyCode::Char('d') if n > 0 => {
            if app.confirm != Some('d') {
                app.confirm = Some('d');
                app.message = format!("press d again to delete {}", app.settings.effects[sel].name());
                return false;
            }
            app.confirm = None;
            app.settings.effects.remove(sel);
            app.eff_sel = sel.saturating_sub(1);
            app.param_sel = 0;
            return true;
        }
        KeyCode::Char('{') if sel > 0 => {
            app.settings.effects.swap(sel, sel - 1);
            app.param_sel = 0;
            app.eff_sel = sel - 1;
            return true;
        }
        KeyCode::Char('}') if sel + 1 < n => {
            app.settings.effects.swap(sel, sel + 1);
            app.param_sel = 0;
            app.eff_sel = sel + 1;
            return true;
        }
        KeyCode::Char('b') => {
            app.settings.bypass = !app.settings.bypass;
            return true;
        }
        _ => {}
    }
    false
}

pub fn parse_value(text: &str, kind: EditKind) -> Option<f64> {
    let t = text.trim().to_ascii_lowercase();
    let t = t.trim_end_matches("hz").trim_end_matches("db").trim_end_matches('%').trim();
    let (num, mult) = match t.strip_suffix('k') {
        Some(n) => (n.trim(), 1000.0),
        None => (t, 1.0),
    };
    let v: f64 = num.parse().ok()?;
    let v = if kind == EditKind::Freq { v * mult } else if mult != 1.0 { return None } else { v };
    v.is_finite().then_some(v)
}

fn start_edit(app: &mut App, kind: EditKind) {
    app.edit = Some(Edit { kind, buf: String::new() });
}

fn apply_edit(app: &mut App, client: &mut impl Api, kind: EditKind, value: f64) {
    let sel = app.selected.min(app.settings.bands.len().saturating_sub(1));
    match kind {
        EditKind::Freq | EditKind::Gain | EditKind::Q => {
            let Some(b) = app.settings.bands.get_mut(sel) else { return };
            match kind {
                EditKind::Freq => b.freq = value.clamp(20.0, 20_000.0),
                EditKind::Gain => b.gain_db = value.clamp(-24.0, 24.0),
                _ => b.q = value.clamp(0.1, 18.0),
            }
            push(client, app);
        }
        EditKind::Param => {
            let esel = app.eff_sel.min(app.settings.effects.len().saturating_sub(1));
            let idx = app.param_sel.min(max_param(app, esel));
            if let Some(e) = app.settings.effects.get_mut(esel) {
                e.set_param(idx, value);
                push(client, app);
            }
        }
        EditKind::Preamp => {
            app.settings.preamp_db = value.clamp(-24.0, 12.0);
            push(client, app);
        }
        EditKind::Vol => {
            let asel = app.app_sel.min(app.apps.len().saturating_sub(1));
            if let Some(a) = app.apps.get_mut(asel) {
                a.gain = (value / 100.0).clamp(0.0, 2.0);
                a.controlled = true;
                let req = Request::SetAppVolume { key: a.key.clone(), gain: a.gain };
                let r = client.call(&req);
                report(app, r);
            }
        }
    }
}

fn handle_edit_key(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) {
    let Some(edit) = app.edit.clone() else { return };
    match code {
        KeyCode::Esc => app.edit = None,
        KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => app.edit = None,
        KeyCode::Backspace => {
            if let Some(e) = app.edit.as_mut() {
                e.buf.pop();
            }
        }
        KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) && (c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'k' | 'K' | 'h' | 'z' | 'H' | 'Z' | 'd' | 'b' | 'B' | '%')) => {
            if let Some(e) = app.edit.as_mut()
                && e.buf.len() < 16 {
                    e.buf.push(c);
            }
        }
        KeyCode::Enter | KeyCode::Tab => {
            let next = match (app.focus, edit.kind, code) {
                (Focus::Bands, EditKind::Freq, KeyCode::Tab) => Some(EditKind::Gain),
                (Focus::Bands, EditKind::Gain, KeyCode::Tab) => Some(EditKind::Q),
                (Focus::Bands, EditKind::Q, KeyCode::Tab) => Some(EditKind::Freq),
                _ => None,
            };
            if !edit.buf.trim().is_empty() {
                match parse_value(&edit.buf, edit.kind) {
                    Some(v) => apply_edit(app, client, edit.kind, v),
                    None => {
                        app.message = format!("'{}' is not a number", edit.buf);
                        return;
                    }
                }
            }
            app.edit = next.map(|kind| Edit { kind, buf: String::new() });
        }
        _ => {}
    }
}

const BAND_COLS: [(u16, u16); 6] = [(0, 3), (4, 7), (8, 18), (19, 28), (29, 38), (39, 45)];

pub fn handle_mouse(app: &mut App, client: &mut impl Api, ev: MouseEvent) {
    if app.prompt.is_some() || app.au_menu.is_some() || app.edit.is_some() {
        return;
    }
    app.message.clear();
    if matches!(ev.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_)) && app.drag.is_none() {
        return;
    }
    let h = app.hit.get();
    let inside = |r: Rect| ev.column >= r.x && ev.column < r.x + r.width && ev.row >= r.y && ev.row < r.y + r.height;
    let panel = if inside(h.bands) {
        Focus::Bands
    } else if inside(h.effects) {
        Focus::Effects
    } else if inside(h.apps) {
        Focus::Apps
    } else if app.drag.is_some() {
        Focus::Bands
    } else {
        return;
    };
    match ev.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            app.focus = panel;
            let code = if ev.kind == MouseEventKind::ScrollUp { KeyCode::Up } else { KeyCode::Down };
            handle_key(app, client, code, KeyModifiers::NONE);
        }
        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
            app.focus = panel;
            let code = if ev.kind == MouseEventKind::ScrollLeft { KeyCode::Left } else { KeyCode::Right };
            handle_key(app, client, code, KeyModifiers::NONE);
        }
        MouseEventKind::Down(MouseButton::Left) => {
            app.focus = panel;
            let rel_x = ev.column.saturating_sub(h.bands.x + 1);
            match panel {
                Focus::Bands if ev.row == h.bands.y => start_edit(app, EditKind::Preamp),
                Focus::Bands => {
                    let Some(idx) = row_index(ev.row, h.bands, 2, h.bands_off, app.settings.bands.len()) else { return };
                    app.selected = idx;
                    let col = BAND_COLS.iter().position(|(a, b)| rel_x >= *a && rel_x <= *b);
                    match col {
                        Some(1) => {
                            app.settings.bands[idx].enabled = !app.settings.bands[idx].enabled;
                            push(client, app);
                        }
                        Some(2) => {
                            let b = &mut app.settings.bands[idx];
                            let i = TYPES.iter().position(|t| *t == b.kind).unwrap_or(0);
                            b.kind = TYPES[(i + 1) % TYPES.len()];
                            push(client, app);
                        }
                        Some(c @ 3..=5) => {
                            let b = &app.settings.bands[idx];
                            let (kind, start_val) = match c {
                                3 => (EditKind::Freq, b.freq),
                                4 => (EditKind::Gain, b.gain_db),
                                _ => (EditKind::Q, b.q),
                            };
                            app.drag = Some(Drag { kind, idx, start_row: ev.row, start_val, moved: false });
                        }
                        _ => {}
                    }
                }
                Focus::Effects => {
                    let Some(idx) = row_index(ev.row, h.effects, 1, h.effects_off, app.settings.effects.len()) else { return };
                    app.eff_sel = idx;
                    app.param_sel = 0;
                    if (4..7).contains(&rel_x) {
                        let e = &mut app.settings.effects[idx];
                        e.set_enabled(!e.enabled());
                        push(client, app);
                    }
                }
                Focus::Apps => {
                    if let Some(idx) = row_index(ev.row, h.apps, 1, h.apps_off, app.apps.len()) {
                        app.app_sel = idx;
                    }
                }
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            let Some(mut d) = app.drag else { return };
            let steps = d.start_row as i32 - ev.row as i32;
            if steps == 0 && !d.moved {
                return;
            }
            d.moved = true;
            app.drag = Some(d);
            let Some(b) = app.settings.bands.get_mut(d.idx) else { return };
            match d.kind {
                EditKind::Freq => b.freq = (d.start_val * 1.03f64.powi(steps)).clamp(20.0, 20_000.0),
                EditKind::Gain => b.gain_db = (d.start_val + 0.5 * steps as f64).clamp(-24.0, 24.0),
                _ => b.q = (d.start_val * 1.05f64.powi(steps)).clamp(0.1, 18.0),
            }
            push(client, app);
        }
        MouseEventKind::Up(MouseButton::Left) => {
            if let Some(d) = app.drag.take()
                && !d.moved {
                    start_edit(app, d.kind);
            }
        }
        _ => {}
    }
}

fn row_index(row: u16, rect: Rect, top: u16, offset: usize, len: usize) -> Option<usize> {
    let rel = row.checked_sub(rect.y + top)? as usize;
    let idx = rel + offset;
    (row + 1 < rect.y + rect.height && idx < len).then_some(idx)
}

fn is_quit(code: KeyCode, mods: KeyModifiers) -> bool {
    code == KeyCode::Esc || (code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL))
}

fn report(app: &mut App, r: Result<Response, String>) -> Option<Response> {
    match r {
        Ok(r) if r.ok => Some(r),
        Ok(r) => {
            app.message = r.error.unwrap_or_else(|| "daemon rejected the request".into());
            None
        }
        Err(e) => {
            app.message = e;
            None
        }
    }
}

fn confirm_armed(app: &mut App, key: char, what: &str) -> bool {
    if app.confirm == Some(key) {
        app.confirm = None;
        return true;
    }
    app.confirm = Some(key);
    app.message = format!("press {key} again to {what}");
    false
}

fn handle_prompt_key(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) {
    match code {
        KeyCode::Esc => app.prompt = None,
        KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => app.prompt = None,
        KeyCode::Enter => {
            let name = app.prompt.clone().unwrap_or_default();
            if name.trim().is_empty() {
                app.message = "type a preset name first (Esc cancels)".into();
                return;
            }
            app.prompt = None;
            let r = client.call(&Request::SavePreset { name: name.clone() });
            if report(app, r).is_some() {
                app.message = format!("saved preset {name}");
            }
        }
        KeyCode::Backspace => {
            if let Some(buf) = app.prompt.as_mut() {
                buf.pop();
            }
        }
        KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => {
            if let Some(buf) = app.prompt.as_mut()
                && (c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
                && buf.len() < 64 {
                    buf.push(c);
            }
        }
        _ => {}
    }
}

pub fn handle_key(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) -> bool {
    app.message.clear();
    let armed = app.confirm;
    let quit = handle_key_inner(app, client, code, mods);
    if armed.is_some() && app.confirm == armed {
        app.confirm = None;
    }
    quit
}

fn handle_key_inner(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) -> bool {
    if app.au_menu.is_some() {
        if let Some(req) = handle_au_menu_key(app, code) {
            let r = client.call(&req);
            if let Some(r) = report(app, r)
                && let Some(st) = r.settings {
                    adopt(app, st);
                    app.eff_sel = app.settings.effects.len().saturating_sub(1);
                    app.param_sel = 0;
            }
        }
        return false;
    }
    if app.prompt.is_some() {
        handle_prompt_key(app, client, code, mods);
        return false;
    }
    if app.edit.is_some() {
        handle_edit_key(app, client, code, mods);
        return false;
    }
    if code == KeyCode::Enter {
        match app.focus {
            Focus::Bands if !app.settings.bands.is_empty() => start_edit(app, EditKind::Freq),
            Focus::Effects if app.settings.effects.get(app.eff_sel).is_some_and(|e| !e.params().is_empty()) => start_edit(app, EditKind::Param),
            Focus::Apps if !app.apps.is_empty() => start_edit(app, EditKind::Vol),
            _ => {}
        }
        return false;
    }
    if app.focus == Focus::Effects && code == KeyCode::Char('u') {
        let r = client.call_slow(&Request::ListAudioUnits);
        if let Some(r) = report(app, r) {
            let items = r.audio_units.unwrap_or_default();
            if items.is_empty() {
                app.message = "no effect AudioUnits found".into();
            } else {
                app.au_menu = Some((items, 0));
            }
        }
        return false;
    }
    if code == KeyCode::Tab {
        app.focus = match app.focus {
            Focus::Bands => Focus::Effects,
            Focus::Effects => Focus::Apps,
            Focus::Apps => Focus::Bands,
        };
        return false;
    }
    if is_quit(code, mods) {
        return true;
    }
    if app.focus == Focus::Apps {
        if let Some(req) = handle_apps_key(app, code) {
            let r = client.call(&req);
            report(app, r);
        }
        return false;
    }
    if app.focus == Focus::Effects {
        if handle_effects_key(app, code) {
            push(client, app);
        }
        return false;
    }
    let n = app.settings.bands.len();
    let sel = app.selected.min(n.saturating_sub(1));
    let mut changed = true;
    match code {
        KeyCode::Up => {
            app.selected = sel.saturating_sub(1);
            changed = false;
        }
        KeyCode::Down => {
            app.selected = (sel + 1).min(n.saturating_sub(1));
            changed = false;
        }
        KeyCode::Right if n > 0 => app.settings.bands[sel].gain_db += 0.5,
        KeyCode::Left if n > 0 => app.settings.bands[sel].gain_db -= 0.5,
        KeyCode::PageUp if n > 0 => app.settings.bands[sel].gain_db += 3.0,
        KeyCode::PageDown if n > 0 => app.settings.bands[sel].gain_db -= 3.0,
        KeyCode::Char('f') if n > 0 => app.settings.bands[sel].freq *= 1.06,
        KeyCode::Char('F') if n > 0 => app.settings.bands[sel].freq /= 1.06,
        KeyCode::Char('q') if n > 0 => app.settings.bands[sel].q *= 1.1,
        KeyCode::Char('Q') if n > 0 => app.settings.bands[sel].q /= 1.1,
        KeyCode::Char('t') if n > 0 => {
            let b = &mut app.settings.bands[sel];
            let i = TYPES.iter().position(|t| *t == b.kind).unwrap_or(0);
            b.kind = TYPES[(i + 1) % TYPES.len()];
        }
        KeyCode::Char(' ') if n > 0 => app.settings.bands[sel].enabled = !app.settings.bands[sel].enabled,
        KeyCode::Char('a') if n < eqx_dsp::MAX_BANDS => {
            app.settings.bands.push(BandParams::new(FilterType::Peak, 1000.0, 0.0, 1.0));
            app.selected = app.settings.bands.len() - 1;
        }
        KeyCode::Char('d') if n > 0 => {
            if confirm_armed(app, 'd', &format!("delete band {}", sel + 1)) {
                app.settings.bands.remove(sel);
                app.selected = sel.saturating_sub(1);
            } else {
                changed = false;
            }
        }
        KeyCode::Char('g') => {
            start_edit(app, EditKind::Preamp);
            changed = false;
        }
        KeyCode::Char('p') => app.settings.preamp_db += 0.5,
        KeyCode::Char('P') => app.settings.preamp_db -= 0.5,
        KeyCode::Char('>') | KeyCode::Char('.') => app.settings.balance += 0.05,
        KeyCode::Char('<') | KeyCode::Char(',') => app.settings.balance -= 0.05,
        KeyCode::Char('b') => app.settings.bypass = !app.settings.bypass,
        KeyCode::Char('r') => {
            if confirm_armed(app, 'r', "reset ALL settings (bands, effects, preamp) to flat") {
                app.settings = presets::graphic_10_flat();
            } else {
                changed = false;
            }
        }
        KeyCode::Char('s') => {
            app.prompt = Some(String::new());
            changed = false;
        }
        KeyCode::Char('u') | KeyCode::Char('1'..='5') => {
            app.message = "that works in the effects panel: press Tab first".into();
            changed = false;
        }
        KeyCode::Char('n') | KeyCode::Char('N') => {
            let listed = client.call(&Request::ListPresets);
            if let Some(r) = report(app, listed) {
                app.preset_names = r.presets.unwrap_or_default();
                if app.preset_names.is_empty() {
                    app.message = "no presets saved yet (press s to save one)".into();
                } else {
                    let len = app.preset_names.len();
                    app.preset_idx = if code == KeyCode::Char('n') { (app.preset_idx + 1) % len } else { (app.preset_idx + len - 1) % len };
                    let name = app.preset_names[app.preset_idx].clone();
                    let loaded = client.call(&Request::LoadPreset { name: name.clone() });
                    if let Some(r) = report(app, loaded) {
                        if let Some(s) = r.settings {
                            adopt(app, s);
                        }
                        app.message = format!("loaded {name}");
                    }
                }
            }
            changed = false;
        }
        _ => changed = false,
    }
    if changed {
        push(client, app);
    }
    false
}

pub fn run() -> i32 {
    let mut client = match Client::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let settings = match client.call(&Request::Get) {
        Ok(r) if r.ok => r.settings.unwrap_or_default(),
        _ => EqSettings::default(),
    };
    let mut app = App::new(settings);
    let mut terminal = ratatui::init();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = crossterm::execute!(std::io::stdout(), DisableMouseCapture);
        prev_hook(info);
    }));
    let _ = crossterm::execute!(std::io::stdout(), EnableMouseCapture);
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    let mut last_apps = Instant::now() - Duration::from_secs(5);
    let mut last_refresh = Instant::now();
    let mut was_up = true;
    let exit = loop {
        if last_poll.elapsed() >= Duration::from_millis(100) {
            last_poll = Instant::now();
            app.status = client.call(&Request::Status).ok().and_then(|r| r.status);
            if let Some(s) = &app.status
                && s.sample_rate > 0.0 {
                    app.sample_rate = s.sample_rate;
                }
            let up = app.status.is_some();
            if up && !was_up {
                app.last_edit = Instant::now() - Duration::from_secs(10);
                last_refresh = Instant::now() - Duration::from_secs(10);
                app.message = "reconnected to daemon".into();
            }
            was_up = up;
        }
        if app.status.is_some() && last_refresh.elapsed() >= Duration::from_millis(500) {
            last_refresh = Instant::now();
            refresh(&mut client, &mut app);
        }
        if last_apps.elapsed() >= Duration::from_secs(1) {
            last_apps = Instant::now();
            if let Ok(r) = client.call(&Request::ListApps)
                && let Some(list) = r.apps {
                    app.apps = list;
                    app.app_sel = app.app_sel.min(app.apps.len().saturating_sub(1));
                }
        }
        if terminal.draw(|f| draw(f, &app)).is_err() {
            break 1;
        }
        if event::poll(Duration::from_millis(50)).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(k)) if k.kind == KeyEventKind::Press && handle_key(&mut app, &mut client, k.code, k.modifiers) => break 0,
                Ok(Event::Mouse(m)) => handle_mouse(&mut app, &mut client, m),
                _ => {}
            }
        }
    };
    let _ = crossterm::execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    exit
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

    fn render(app: &App) -> String {
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..buf.area.height).map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn renders_bands_help_and_status() {
        let mut app = App::new(presets::graphic_10_flat());
        app.settings.bands[5].gain_db = 6.0;
        app.status = Some(Status { output_uid: "BuiltInSpeakerDevice".into(), sample_rate: 48000.0, in_rms: 0.1, out_rms: 0.2, callbacks: 10, unsupported: 0, spectrum: vec![] });
        let out = render(&app);
        assert!(out.contains("BuiltInSpeakerDevice"));
        assert!(out.contains("+6.0"));
        assert!(out.contains("1000"));
        assert!(out.contains("preamp"));
        assert!(out.contains("bypass"));
    }

    #[test]
    fn effects_panel_keys_add_edit_move_delete() {
        let mut app = App::new(EqSettings::default());
        app.focus = Focus::Effects;
        assert!(handle_effects_key(&mut app, KeyCode::Char('1')));
        assert!(handle_effects_key(&mut app, KeyCode::Char('4')));
        assert_eq!(app.settings.effects.len(), 2);
        assert_eq!(app.settings.effects[1].name(), "Widener");
        let before = app.settings.effects[1].params()[0].value;
        assert!(handle_effects_key(&mut app, KeyCode::Right));
        assert!(app.settings.effects[1].params()[0].value > before);
        assert!(handle_effects_key(&mut app, KeyCode::Char('{')));
        assert_eq!(app.settings.effects[0].name(), "Widener");
        assert!(handle_effects_key(&mut app, KeyCode::Char(' ')));
        assert!(!app.settings.effects[0].enabled());
        let out = render(&app);
        assert!(out.contains("Widener") && out.contains("Compressor") && out.contains("effects (focused)"));
        assert!(!handle_effects_key(&mut app, KeyCode::Char('d')));
        assert!(handle_effects_key(&mut app, KeyCode::Char('d')));
        assert_eq!(app.settings.effects.len(), 1);
        for _ in 0..40 {
            handle_effects_key(&mut app, KeyCode::Char('2'));
        }
        assert_eq!(app.settings.effects.len(), eqx_dsp::MAX_EFFECTS);
    }

    #[test]
    fn room_effect_add_and_preset_cycle() {
        let mut app = App::new(EqSettings::default());
        app.focus = Focus::Effects;
        assert!(handle_effects_key(&mut app, KeyCode::Char('5')));
        assert_eq!(app.settings.effects[0].name(), "Room");
        let first = app.settings.effects[0].params()[1].value;
        assert!(handle_effects_key(&mut app, KeyCode::Char('p')));
        let second = app.settings.effects[0].params()[1].value;
        assert!(second > first, "{first} -> {second}");
        for _ in 0..10 {
            assert!(handle_effects_key(&mut app, KeyCode::Char('p')));
        }
        assert!(app.settings.effects[0].enabled());
        assert!(render(&app).contains("Room"));
    }

    #[test]
    fn spectrum_renders_when_present() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut st = Status::default();
        st.output_uid = "x".into();
        st.spectrum = (0..96).map(|i| if i == 40 { -10.0 } else { -90.0 }).collect();
        app.status = Some(st);
        assert!(render(&app).contains("spectrum"));
        assert!(render(&app).chars().any(|c| "▁▂▃▄▅▆▇█".contains(c)));
    }

    #[test]
    fn apps_panel_keys_and_render() {
        let mut app = App::new(EqSettings::default());
        assert!(handle_apps_key(&mut app, KeyCode::Left).is_none());
        app.apps = vec![
            AppInfo { key: "com.spotify.client".into(), pid: 1, running: true, controlled: false, gain: 1.0 },
            AppInfo { key: "org.mozilla.firefox".into(), pid: 2, running: false, controlled: true, gain: 0.5 },
        ];
        app.focus = Focus::Apps;
        let r = handle_apps_key(&mut app, KeyCode::Left).unwrap();
        match r {
            Request::SetAppVolume { key, gain } => assert_eq!((key.as_str(), gain), ("com.spotify.client", 0.95)),
            other => panic!("{other:?}"),
        }
        assert!(app.apps[0].controlled);
        assert!(handle_apps_key(&mut app, KeyCode::Down).is_none());
        let r = handle_apps_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(r, Request::SetAppVolume { gain, .. } if gain == 0.0));
        let r = handle_apps_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(r, Request::SetAppVolume { gain, .. } if gain == 0.5));
        for _ in 0..60 {
            handle_apps_key(&mut app, KeyCode::Right);
        }
        assert_eq!(app.apps[1].gain, 2.0);
        let out = render(&app);
        assert!(out.contains("com.spotify.client") && out.contains("org.mozilla.firefox") && out.contains("200%") && out.contains("app volumes (focused)"));
        assert!(matches!(handle_apps_key(&mut app, KeyCode::Char('d')), Some(Request::ClearApp { .. })));
    }

    #[test]
    fn au_menu_navigation_selection_and_render() {
        let mut app = App::new(EqSettings::default());
        let items: Vec<AuItem> = (0..30).map(|i| AuItem { name: format!("Apple: AU{i}"), subtype: format!("s{i:03}"), manufacturer: "appl".into() }).collect();
        app.au_menu = Some((items, 0));
        for _ in 0..3 {
            assert!(handle_au_menu_key(&mut app, KeyCode::Down).is_none());
        }
        let out = render(&app);
        assert!(out.contains("add AudioUnit") && out.contains("Apple: AU3"));
        for _ in 0..100 {
            handle_au_menu_key(&mut app, KeyCode::Down);
        }
        assert!(render(&app).contains("Apple: AU29"));
        for _ in 0..100 {
            handle_au_menu_key(&mut app, KeyCode::Up);
        }
        assert_eq!(app.au_menu.as_ref().unwrap().1, 0);
        handle_au_menu_key(&mut app, KeyCode::Down);
        match handle_au_menu_key(&mut app, KeyCode::Enter) {
            Some(Request::AddAudioUnit { subtype, manufacturer }) => assert_eq!((subtype.as_str(), manufacturer.as_str()), ("s001", "appl")),
            other => panic!("{other:?}"),
        }
        assert!(app.au_menu.is_none());
        app.au_menu = Some((vec![], 0));
        assert!(handle_au_menu_key(&mut app, KeyCode::Esc).is_none());
        assert!(app.au_menu.is_none());
        assert!(handle_au_menu_key(&mut app, KeyCode::Enter).is_none());
    }

    #[test]
    fn renders_without_daemon() {
        let app = App::new(EqSettings::default());
        assert!(render(&app).contains("daemon not reachable"));
    }

    #[test]
    fn curve_reflects_gain_and_bypass() {
        let mut s = presets::graphic_10_flat();
        s.bands[5].gain_db = 9.0;
        let c = curve(&s, 48_000.0, 200);
        let peak = c.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        assert!(peak > 7.0 && peak < 11.0, "peak {peak}");
        s.bypass = true;
        assert!(curve(&s, 48_000.0, 50).iter().all(|p| p.1 == 0.0));
    }

    struct Fake {
        sent: Vec<Request>,
        fail: bool,
        remote: Option<EqSettings>,
    }

    impl Fake {
        fn new() -> Self {
            Fake { sent: vec![], fail: false, remote: None }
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
                Request::Set { settings } => r.settings = Some(settings.clone()),
                Request::Get => r.settings = self.remote.clone(),
                _ => {}
            }
            Ok(r)
        }
        fn call_slow(&mut self, req: &Request) -> Result<Response, String> {
            self.call(req)
        }
    }

    fn key(app: &mut App, c: &mut Fake, code: KeyCode) -> bool {
        handle_key(app, c, code, KeyModifiers::NONE)
    }

    fn render_sized(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..buf.area.height).map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn effect_without_params_does_not_panic() {
        use eqx_dsp::AuSpec;
        let mut app = App::new(EqSettings::default());
        app.settings.effects.push(EffectSpec::AudioUnit(AuSpec { name: "x".into(), subtype: "abcd".into(), manufacturer: "appl".into(), enabled: true, params: vec![] }));
        app.focus = Focus::Effects;
        for code in [KeyCode::Left, KeyCode::Right, KeyCode::Char('['), KeyCode::Char(']')] {
            assert!(!handle_effects_key(&mut app, code));
        }
        assert!(render(&app).contains("effects"));
    }

    #[test]
    fn param_selection_is_bounded_and_resets_on_effect_change() {
        let mut app = App::new(EqSettings::default());
        app.focus = Focus::Effects;
        handle_effects_key(&mut app, KeyCode::Char('1'));
        handle_effects_key(&mut app, KeyCode::Char('2'));
        let last = app.settings.effects[1].params().len() - 1;
        for _ in 0..20 {
            handle_effects_key(&mut app, KeyCode::Char(']'));
        }
        assert_eq!(app.param_sel, last);
        handle_effects_key(&mut app, KeyCode::Char('['));
        assert_eq!(app.param_sel, last - 1);
        handle_effects_key(&mut app, KeyCode::Up);
        assert_eq!(app.param_sel, 0);
    }

    #[test]
    fn failed_push_rolls_back_to_confirmed_settings() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        c.fail = true;
        key(&mut app, &mut c, KeyCode::Right);
        assert_eq!(app.settings.bands[0].gain_db, 0.0);
        assert!(app.message.contains("not applied"));
        c.fail = false;
        key(&mut app, &mut c, KeyCode::Right);
        assert_eq!(app.settings.bands[0].gain_db, 0.5);
        assert_eq!(app.confirmed.bands[0].gain_db, 0.5);
    }

    #[test]
    fn refresh_adopts_changes_made_by_other_clients_but_not_while_editing() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        let mut other = presets::graphic_10_flat();
        other.bypass = true;
        c.remote = Some(other);
        app.last_edit = Instant::now();
        refresh(&mut c, &mut app);
        assert!(!app.settings.bypass && c.sent.is_empty());
        app.last_edit = Instant::now() - Duration::from_secs(5);
        refresh(&mut c, &mut app);
        assert!(app.settings.bypass);
        key(&mut app, &mut c, KeyCode::Right);
        match c.sent.last() {
            Some(Request::Set { settings }) => assert!(settings.bypass),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn destructive_keys_need_a_second_press() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Char('d'));
        assert_eq!(app.settings.bands.len(), 10);
        assert!(app.message.contains("again"));
        key(&mut app, &mut c, KeyCode::Down);
        key(&mut app, &mut c, KeyCode::Char('d'));
        assert_eq!(app.settings.bands.len(), 10);
        key(&mut app, &mut c, KeyCode::Char('d'));
        assert_eq!(app.settings.bands.len(), 9);

        app.settings.preamp_db = 4.0;
        key(&mut app, &mut c, KeyCode::Char('r'));
        assert_eq!(app.settings.preamp_db, 4.0);
        key(&mut app, &mut c, KeyCode::Char('r'));
        assert_eq!(app.settings.preamp_db, 0.0);
        assert_eq!(app.settings.bands.len(), 10);

        app.focus = Focus::Effects;
        handle_effects_key(&mut app, KeyCode::Char('1'));
        assert!(!handle_effects_key(&mut app, KeyCode::Char('d')));
        assert_eq!(app.settings.effects.len(), 1);
        assert!(handle_effects_key(&mut app, KeyCode::Char('d')));
        assert!(app.settings.effects.is_empty());
    }

    #[test]
    fn prompt_filters_input_cancels_on_ctrl_c_and_rejects_empty() {
        let mut app = App::new(EqSettings::default());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Char('s'));
        assert!(app.prompt.is_some());
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(app.prompt.is_some() && c.sent.is_empty());
        for ch in "a/b.c d".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        assert_eq!(app.prompt.as_deref(), Some("abc d"));
        assert!(!handle_key(&mut app, &mut c, KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.prompt.is_none());
        key(&mut app, &mut c, KeyCode::Char('s'));
        for ch in "mine".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(matches!(c.sent.last(), Some(Request::SavePreset { name }) if name == "mine"));
    }

    #[test]
    fn mute_restores_previous_volume() {
        let mut app = App::new(EqSettings::default());
        app.apps = vec![AppInfo { key: "x".into(), pid: 1, running: true, controlled: true, gain: 0.4 }];
        app.focus = Focus::Apps;
        handle_apps_key(&mut app, KeyCode::Char('m'));
        assert_eq!(app.apps[0].gain, 0.0);
        let r = handle_apps_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(r, Request::SetAppVolume { gain, .. } if (gain - 0.4).abs() < 1e-9));
    }

    #[test]
    fn hint_when_effect_keys_pressed_in_bands_and_message_clears() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Char('u'));
        assert!(app.message.contains("Tab"));
        key(&mut app, &mut c, KeyCode::Down);
        assert!(app.message.is_empty());
    }

    #[test]
    fn small_terminal_shows_notice_and_long_lists_keep_selection_visible() {
        let app = App::new(presets::graphic_10_flat());
        assert!(render_sized(&app, 50, 20).contains("terminal too small"));
        assert!(render_sized(&app, 80, 12).contains("terminal too small"));
        let mut app = App::new(presets::graphic_10_flat());
        for _ in 0..30 {
            app.settings.bands.push(BandParams::new(FilterType::Peak, 1000.0, 0.0, 1.0));
        }
        app.settings.bands.last_mut().unwrap().freq = 7777.0;
        app.selected = app.settings.bands.len() - 1;
        let out = render_sized(&app, 100, 40);
        assert!(out.contains("7777"), "selected band scrolled into view");
        let out = render_sized(&app, 70, 30);
        assert!(out.contains("Esc quit") && out.contains("7777"));
    }

    #[test]
    fn parse_value_accepts_units_and_rejects_junk() {
        assert_eq!(parse_value("2k", EditKind::Freq), Some(2000.0));
        assert_eq!(parse_value("2.5 kHz", EditKind::Freq), Some(2500.0));
        assert_eq!(parse_value("440hz", EditKind::Freq), Some(440.0));
        assert_eq!(parse_value("-3.5db", EditKind::Gain), Some(-3.5));
        assert_eq!(parse_value("50%", EditKind::Vol), Some(50.0));
        assert_eq!(parse_value("2k", EditKind::Gain), None);
        assert_eq!(parse_value("abc", EditKind::Freq), None);
        assert_eq!(parse_value("", EditKind::Freq), None);
        assert_eq!(parse_value("inf", EditKind::Gain), None);
    }

    #[test]
    fn enter_types_exact_band_values_with_tab_between_fields() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Down);
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(app.edit.is_some());
        assert!(render(&app).contains("set freq Hz"));
        for ch in "3.2k".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Tab);
        for ch in "-4.5".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Tab);
        for ch in "2".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(app.edit.is_none());
        let b = &app.settings.bands[1];
        assert_eq!((b.freq, b.gain_db, b.q), (3200.0, -4.5, 2.0));
    }

    #[test]
    fn edit_rejects_garbage_and_escape_cancels() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Enter);
        for ch in "1.2.3".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(app.edit.is_some() && app.message.contains("not a number"));
        key(&mut app, &mut c, KeyCode::Esc);
        assert!(app.edit.is_none());
        assert_eq!(app.settings.bands[0].freq, 31.0);
        assert!(c.sent.is_empty());
    }

    #[test]
    fn enter_edits_effect_param_and_app_volume() {
        let mut app = App::new(EqSettings::default());
        let mut c = Fake::new();
        app.focus = Focus::Effects;
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(app.edit.is_none());
        key(&mut app, &mut c, KeyCode::Char('2'));
        let before = app.settings.effects[0].params()[0].value;
        key(&mut app, &mut c, KeyCode::Enter);
        key(&mut app, &mut c, KeyCode::Char('5'));
        key(&mut app, &mut c, KeyCode::Enter);
        assert_ne!(app.settings.effects[0].params()[0].value, before);
        app.focus = Focus::Apps;
        app.apps = vec![AppInfo { key: "x".into(), pid: 1, running: true, controlled: false, gain: 1.0 }];
        key(&mut app, &mut c, KeyCode::Enter);
        for ch in "35".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Enter);
        assert!(matches!(c.sent.last(), Some(Request::SetAppVolume { gain, .. }) if (*gain - 0.35).abs() < 1e-9));
    }

    fn click(app: &mut App, c: &mut Fake, x: u16, y: u16) {
        handle_mouse(app, c, MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        handle_mouse(app, c, MouseEvent { kind: MouseEventKind::Up(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
    }

    #[test]
    fn dragging_a_cell_adjusts_value_and_does_not_open_editor() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        render(&app);
        let h = app.hit.get();
        let (x, y) = (h.bands.x + 1 + 32, h.bands.y + 2 + 2);
        let ev = |kind, row| MouseEvent { kind, column: x, row, modifiers: KeyModifiers::NONE };
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Down(MouseButton::Left), y));
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Drag(MouseButton::Left), y - 1));
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Drag(MouseButton::Left), y - 4));
        assert_eq!(app.settings.bands[2].gain_db, 2.0);
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Drag(MouseButton::Left), y + 2));
        assert_eq!(app.settings.bands[2].gain_db, -1.0);
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Up(MouseButton::Left), y + 2));
        assert!(app.edit.is_none() && app.drag.is_none());
        handle_mouse(&mut app, &mut c, ev(MouseEventKind::Drag(MouseButton::Left), y));
        assert_eq!(app.settings.bands[2].gain_db, -1.0);
    }

    fn scroll(app: &mut App, c: &mut Fake, kind: MouseEventKind, x: u16, y: u16) {
        handle_mouse(app, c, MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE });
    }

    #[test]
    fn mouse_click_selects_toggles_and_opens_editors() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        render(&app);
        let h = app.hit.get();
        let y = h.bands.y + 2 + 3;
        click(&mut app, &mut c, h.bands.x + 1 + 12, y);
        assert_eq!(app.selected, 3);
        assert_eq!(app.settings.bands[3].kind, FilterType::LowShelf);
        click(&mut app, &mut c, h.bands.x + 1 + 5, y);
        assert!(!app.settings.bands[3].enabled);
        click(&mut app, &mut c, h.bands.x + 1 + 30, y);
        assert!(matches!(app.edit, Some(Edit { kind: EditKind::Gain, .. })));
        key(&mut app, &mut c, KeyCode::Esc);
        click(&mut app, &mut c, h.bands.x + 1 + 20, y);
        assert!(matches!(app.edit, Some(Edit { kind: EditKind::Freq, .. })));
        key(&mut app, &mut c, KeyCode::Esc);
        click(&mut app, &mut c, h.bands.x + 1 + 12, h.bands.y + 100);
        assert_eq!(app.selected, 3);
        click(&mut app, &mut c, 0, 0);
        assert_eq!(app.focus, Focus::Bands);
    }

    #[test]
    fn mouse_focus_scroll_and_effect_toggle() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        app.focus = Focus::Effects;
        handle_effects_key(&mut app, KeyCode::Char('1'));
        handle_effects_key(&mut app, KeyCode::Char('2'));
        app.apps = vec![
            AppInfo { key: "a".into(), pid: 1, running: true, controlled: false, gain: 1.0 },
            AppInfo { key: "b".into(), pid: 2, running: true, controlled: false, gain: 1.0 },
        ];
        app.focus = Focus::Bands;
        render(&app);
        let h = app.hit.get();
        click(&mut app, &mut c, h.effects.x + 6, h.effects.y + 1);
        assert_eq!(app.focus, Focus::Effects);
        assert_eq!(app.eff_sel, 0);
        assert!(!app.settings.effects[0].enabled());
        scroll(&mut app, &mut c, MouseEventKind::ScrollDown, h.effects.x + 10, h.effects.y + 1);
        assert_eq!(app.eff_sel, 1);
        scroll(&mut app, &mut c, MouseEventKind::ScrollDown, h.apps.x + 10, h.apps.y + 1);
        assert_eq!((app.focus, app.app_sel), (Focus::Apps, 1));
        scroll(&mut app, &mut c, MouseEventKind::ScrollUp, h.bands.x + 10, h.bands.y + 3);
        assert_eq!(app.focus, Focus::Bands);
        let g = app.settings.bands[0].gain_db;
        scroll(&mut app, &mut c, MouseEventKind::ScrollRight, h.bands.x + 10, h.bands.y + 3);
        assert_eq!(app.settings.bands[0].gain_db, g + 0.5);
    }

    #[test]
    fn preamp_typed_via_key_and_title_click() {
        let mut app = App::new(presets::graphic_10_flat());
        let mut c = Fake::new();
        key(&mut app, &mut c, KeyCode::Char('g'));
        for ch in "-6.5".chars() {
            key(&mut app, &mut c, KeyCode::Char(ch));
        }
        key(&mut app, &mut c, KeyCode::Enter);
        assert_eq!(app.settings.preamp_db, -6.5);
        render(&app);
        let h = app.hit.get();
        click(&mut app, &mut c, h.bands.x + 10, h.bands.y);
        assert!(matches!(app.edit, Some(Edit { kind: EditKind::Preamp, .. })));
    }
}
