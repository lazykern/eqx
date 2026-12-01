use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use eqx_dsp::{BandParams, Coeffs, EffectSpec, EqSettings, FilterType};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CLine};
use ratatui::widgets::{Block, Borders, Cell, Clear, Gauge, Paragraph, Row, Sparkline, Table, Wrap};

use crate::presets;
use crate::proto::{AppInfo, AuItem, Client, Request, Status};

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
}

impl App {
    pub fn new(settings: EqSettings) -> Self {
        Self { focus: Focus::Bands, eff_sel: 0, param_sel: 0, apps: Vec::new(), app_sel: 0, au_menu: None, settings, selected: 0, status: None, message: String::new(), prompt: None, preset_names: Vec::new(), preset_idx: 0, sample_rate: 48_000.0 }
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

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(4),
            Constraint::Length(app.settings.bands.len().min(12) as u16 + 3),
            Constraint::Length(app.settings.effects.len().max(1) as u16 + 3),
            Constraint::Length(app.apps.len().clamp(1, 6) as u16 + 2),
            Constraint::Length(4),
            Constraint::Length(3),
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

    let help = if let Some(p) = &app.prompt {
        format!(" save preset as: {p}_  (Enter save, Esc cancel)")
    } else {
        if app.focus == Focus::Bands {
            " Tab→effects  ←→ band  ↑↓ gain  PgUp/Dn ±3  f/F freq  q/Q Q  t type  space on/off  a add  d del  p/P preamp  </> balance  b bypass  n/N preset  s save  r reset  Esc quit".to_string()
        } else if app.focus == Focus::Apps {
            " Tab→bands  ←→ app  ↑↓ volume ±5%  m mute/unmute  0 reset to 100%  d stop controlling  Esc quit".to_string()
        } else {
            " Tab→apps  ←→ effect  [ ] param  ↑↓ value  space on/off  1 comp 2 bass 3 crossfeed 4 widener 5 room  u AudioUnit (add)  p room preset  d del  { } move  b bypass  Esc quit".to_string()
        }
    };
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
    f.render_widget(table, area);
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
    f.render_widget(table, area);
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
    f.render_widget(table, area);
}

pub fn handle_apps_key(app: &mut App, code: KeyCode) -> Option<Request> {
    let n = app.apps.len();
    if n == 0 {
        return None;
    }
    let sel = app.app_sel.min(n - 1);
    let a = app.apps[sel].clone();
    match code {
        KeyCode::Left => {
            app.app_sel = sel.saturating_sub(1);
            None
        }
        KeyCode::Right => {
            app.app_sel = (sel + 1).min(n - 1);
            None
        }
        KeyCode::Up | KeyCode::Down => {
            let g = (a.gain + if code == KeyCode::Up { 0.05 } else { -0.05 }).clamp(0.0, 2.0);
            let g = (g * 100.0).round() / 100.0;
            app.apps[sel].gain = g;
            app.apps[sel].controlled = true;
            Some(Request::SetAppVolume { key: a.key, gain: g })
        }
        KeyCode::Char('m') => {
            let g = if a.controlled && a.gain == 0.0 { 1.0 } else { 0.0 };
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
    let parts = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(2), Constraint::Length(2)]).split(area);
    let gauge = |label: &str, db: f64| Gauge::default().label(format!("{label} {db:.1} dB")).ratio(((db + 60.0) / 60.0).clamp(0.0, 1.0)).gauge_style(Style::default().fg(if db > -3.0 { Color::Red } else { Color::Green }));
    f.render_widget(gauge("in ", i), parts[0]);
    f.render_widget(gauge("out", o), parts[1]);
}

fn push(client: &mut Client, app: &mut App) {
    match client.call(&Request::Set { settings: app.settings.clone() }) {
        Ok(r) if r.ok => {
            if let Some(s) = r.settings {
                app.settings = s;
            }
        }
        Ok(r) => app.message = r.error.unwrap_or_default(),
        Err(e) => app.message = e,
    }
}

pub fn handle_au_menu_key(app: &mut App, code: KeyCode) -> Option<Request> {
    let (items, sel) = app.au_menu.as_mut()?;
    match code {
        KeyCode::Up => *sel = sel.saturating_sub(1),
        KeyCode::Down => *sel = (*sel + 1).min(items.len().saturating_sub(1)),
        KeyCode::Esc => app.au_menu = None,
        KeyCode::Enter => {
            let it = items[*sel].clone();
            app.au_menu = None;
            return Some(Request::AddAudioUnit { subtype: it.subtype, manufacturer: it.manufacturer });
        }
        _ => {}
    }
    None
}

pub fn handle_effects_key(app: &mut App, code: KeyCode) -> bool {
    let n = app.settings.effects.len();
    let sel = app.eff_sel.min(n.saturating_sub(1));
    match code {
        KeyCode::Left => app.eff_sel = sel.saturating_sub(1),
        KeyCode::Right => app.eff_sel = (sel + 1).min(n.saturating_sub(1)),
        KeyCode::Char('[') => app.param_sel = app.param_sel.saturating_sub(1),
        KeyCode::Char(']') => app.param_sel += 1,
        KeyCode::Up | KeyCode::Down if n > 0 => {
            let e = &mut app.settings.effects[sel];
            let params = e.params();
            let idx = app.param_sel.min(params.len() - 1);
            let step = params[idx].step * if code == KeyCode::Up { 1.0 } else { -1.0 };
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
            app.settings.effects.remove(sel);
            app.eff_sel = sel.saturating_sub(1);
            return true;
        }
        KeyCode::Char('{') if sel > 0 => {
            app.settings.effects.swap(sel, sel - 1);
            app.eff_sel = sel - 1;
            return true;
        }
        KeyCode::Char('}') if sel + 1 < n => {
            app.settings.effects.swap(sel, sel + 1);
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

fn handle_key(app: &mut App, client: &mut Client, code: KeyCode, mods: KeyModifiers) -> bool {
    if app.au_menu.is_some() {
        if let Some(req) = handle_au_menu_key(app, code) {
            match client.call(&req) {
                Ok(r) if r.ok => {
                    if let Some(st) = r.settings {
                        app.settings = st;
                        app.eff_sel = app.settings.effects.len().saturating_sub(1);
                        app.param_sel = 0;
                    }
                }
                Ok(r) => app.message = r.error.unwrap_or_default(),
                Err(e) => app.message = e,
            }
        }
        return false;
    }
    if app.focus == Focus::Effects && code == KeyCode::Char('u') {
        match client.call(&Request::ListAudioUnits) {
            Ok(r) => {
                let items = r.audio_units.unwrap_or_default();
                if items.is_empty() {
                    app.message = "no effect AudioUnits found".into();
                } else {
                    app.au_menu = Some((items, 0));
                }
            }
            Err(e) => app.message = e,
        }
        return false;
    }
    if let Some(buf) = app.prompt.as_mut() {
        match code {
            KeyCode::Esc => app.prompt = None,
            KeyCode::Enter => {
                let name = app.prompt.take().unwrap_or_default();
                match client.call(&Request::SavePreset { name: name.clone() }) {
                    Ok(r) if r.ok => app.message = format!("saved preset {name}"),
                    Ok(r) => app.message = r.error.unwrap_or_default(),
                    Err(e) => app.message = e,
                }
            }
            KeyCode::Backspace => {
                buf.pop();
            }
            KeyCode::Char(c) => buf.push(c),
            _ => {}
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
    if app.focus == Focus::Apps {
        if code == KeyCode::Esc || (code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL)) {
            return true;
        }
        if let Some(req) = handle_apps_key(app, code) {
            match client.call(&req) {
                Ok(r) if !r.ok => app.message = r.error.unwrap_or_default(),
                Err(e) => app.message = e,
                _ => {}
            }
        }
        return false;
    }
    if app.focus == Focus::Effects {
        let changed = handle_effects_key(app, code);
        if code == KeyCode::Esc || (code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL)) {
            return true;
        }
        if changed {
            push(client, app);
        }
        return false;
    }
    let n = app.settings.bands.len();
    let sel = app.selected.min(n.saturating_sub(1));
    let mut changed = true;
    match code {
        KeyCode::Esc => return true,
        KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => return true,
        KeyCode::Left => {
            app.selected = sel.saturating_sub(1);
            changed = false;
        }
        KeyCode::Right => {
            app.selected = (sel + 1).min(n.saturating_sub(1));
            changed = false;
        }
        KeyCode::Up if n > 0 => app.settings.bands[sel].gain_db += 0.5,
        KeyCode::Down if n > 0 => app.settings.bands[sel].gain_db -= 0.5,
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
            app.settings.bands.remove(sel);
            app.selected = sel.saturating_sub(1);
        }
        KeyCode::Char('p') => app.settings.preamp_db += 0.5,
        KeyCode::Char('P') => app.settings.preamp_db -= 0.5,
        KeyCode::Char('>') | KeyCode::Char('.') => app.settings.balance += 0.05,
        KeyCode::Char('<') | KeyCode::Char(',') => app.settings.balance -= 0.05,
        KeyCode::Char('b') => app.settings.bypass = !app.settings.bypass,
        KeyCode::Char('r') => app.settings = presets::graphic_10_flat(),
        KeyCode::Char('s') => {
            app.prompt = Some(String::new());
            changed = false;
        }
        KeyCode::Char('n') | KeyCode::Char('N') => {
            if let Ok(r) = client.call(&Request::ListPresets) {
                app.preset_names = r.presets.unwrap_or_default();
            }
            if app.preset_names.is_empty() {
                app.message = "no presets saved yet (press s to save one)".into();
            } else {
                let len = app.preset_names.len();
                app.preset_idx = if code == KeyCode::Char('n') { (app.preset_idx + 1) % len } else { (app.preset_idx + len - 1) % len };
                let name = app.preset_names[app.preset_idx].clone();
                match client.call(&Request::LoadPreset { name: name.clone() }) {
                    Ok(r) if r.ok => {
                        if let Some(s) = r.settings {
                            app.settings = s;
                        }
                        app.message = format!("loaded {name}");
                    }
                    Ok(r) => app.message = r.error.unwrap_or_default(),
                    Err(e) => app.message = e,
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
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    let mut last_apps = Instant::now() - Duration::from_secs(5);
    let exit = loop {
        if last_poll.elapsed() >= Duration::from_millis(100) {
            last_poll = Instant::now();
            app.status = client.call(&Request::Status).ok().and_then(|r| r.status);
            if let Some(s) = &app.status
                && s.sample_rate > 0.0 {
                    app.sample_rate = s.sample_rate;
                }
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
        if event::poll(Duration::from_millis(50)).unwrap_or(false)
            && let Ok(Event::Key(k)) = event::read()
                && k.kind == KeyEventKind::Press && handle_key(&mut app, &mut client, k.code, k.modifiers) {
                    break 0;
                }
    };
    ratatui::restore();
    exit
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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
        assert!(handle_effects_key(&mut app, KeyCode::Up));
        assert!(app.settings.effects[1].params()[0].value > before);
        assert!(handle_effects_key(&mut app, KeyCode::Char('{')));
        assert_eq!(app.settings.effects[0].name(), "Widener");
        assert!(handle_effects_key(&mut app, KeyCode::Char(' ')));
        assert!(!app.settings.effects[0].enabled());
        let out = render(&app);
        assert!(out.contains("Widener") && out.contains("Compressor") && out.contains("effects (focused)"));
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
        assert!(handle_apps_key(&mut app, KeyCode::Up).is_none());
        app.apps = vec![
            AppInfo { key: "com.spotify.client".into(), pid: 1, running: true, controlled: false, gain: 1.0 },
            AppInfo { key: "org.mozilla.firefox".into(), pid: 2, running: false, controlled: true, gain: 0.5 },
        ];
        app.focus = Focus::Apps;
        let r = handle_apps_key(&mut app, KeyCode::Down).unwrap();
        match r {
            Request::SetAppVolume { key, gain } => assert_eq!((key.as_str(), gain), ("com.spotify.client", 0.95)),
            other => panic!("{other:?}"),
        }
        assert!(app.apps[0].controlled);
        assert!(handle_apps_key(&mut app, KeyCode::Right).is_none());
        let r = handle_apps_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(r, Request::SetAppVolume { gain, .. } if gain == 0.0));
        let r = handle_apps_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(r, Request::SetAppVolume { gain, .. } if gain == 1.0));
        for _ in 0..60 {
            handle_apps_key(&mut app, KeyCode::Up);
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
}
