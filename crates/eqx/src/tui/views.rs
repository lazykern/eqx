use eqx_dsp::EffectSpec;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap};

use crate::presets;
use crate::proto::LoadScope;
use crate::tui::input::palette_matches;
use crate::tui::state::{App, EditKind, EqViewMode, Modal, PresetFocus, Tab, channel_short, type_name};
use crate::tui::widgets::{draw_chain_bar, draw_graphic_eq, draw_hero_canvas, draw_stereo_meters};

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    if area.width < 36 || area.height < 10 {
        f.render_widget(
            Paragraph::new(format!("terminal too small ({}x{}); enlarge to at least 36x10", area.width, area.height)).wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    if area.width < 64 || area.height < 20 {
        draw_compact(f, area, app);
        draw_modal(f, area, app);
        return;
    }

    let wide = area.width >= 105;
    let hero_h = ((area.height as f32 * 0.42).round() as u16).clamp(7, 18);
    let bottom_fixed = if wide { 2 } else { 5 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(hero_h),
            Constraint::Min(7),
            Constraint::Length(bottom_fixed),
        ])
        .split(area);

    draw_header(f, rows[0], app);
    draw_hero_canvas(f, rows[1], app);

    if wide {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
            .split(rows[2]);
        draw_active_tab(f, cols[0], app);
        draw_master_inspector(f, cols[1], app);
        draw_footer(f, rows[3], app);
    } else {
        draw_active_tab(f, rows[2], app);
        let bot = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Length(2)])
            .split(rows[3]);
        draw_compact_master(f, bot[0], app);
        draw_footer(f, bot[1], app);
    }

    draw_modal(f, area, app);
}

fn draw_compact(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(2), Constraint::Min(3), Constraint::Length(1)])
        .split(area);
    draw_header(f, rows[0], app);
    let preset = app
        .status
        .as_ref()
        .map(|s| s.active_preset.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Custom");
    let info = Line::from(vec![
        Span::styled(format!(" {preset} "), Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("preamp {:+.1} dB  {}", app.settings.effective_preamp_db(app.sample_rate), if app.settings.bypass { "[BYPASS]" } else { "[ON]" }),
            Style::default().fg(if app.settings.bypass { th.warn } else { th.fg }),
        ),
    ]);
    f.render_widget(Paragraph::new(info), rows[1]);
    draw_stereo_meters(f, rows[2], app, true);
    f.render_widget(Paragraph::new(" b bypass · p preset · o out · ? help · ^q quit").style(Style::default().fg(th.muted)), rows[3]);
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let mut spans: Vec<Span> = vec![Span::styled(" eqx ", Style::default().fg(th.accent).add_modifier(Modifier::BOLD))];
    let mut x = area.x + 5;
    let mut tab_rects = [Rect::default(); 5];

    for (i, t) in Tab::ALL.iter().enumerate() {
        let lbl = format!(" {} ", t.label());
        let w = lbl.chars().count() as u16;
        tab_rects[i] = Rect { x, y: area.y, width: w, height: 1 };
        x += w + 1;
        let style = if *t == app.tab {
            Style::default().fg(th.accent).add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(th.muted)
        };
        spans.push(Span::styled(lbl, style));
        spans.push(Span::raw(" "));
    }

    let mut h = app.hit.get();
    h.tabs = tab_rects;
    app.hit.set(h);

    let ab = if !app.comparing() {
        ""
    } else if app.ab_is_b {
        " · B"
    } else {
        " · A"
    };
    match &app.status {
        Some(s) if !s.output_uid.is_empty() => {
            let dev = if s.output_name.is_empty() { &s.output_uid } else { &s.output_name };
            let used = (x - area.x) as usize;
            let max_dev = (area.width as usize).saturating_sub(used + 26).max(8);
            let short_dev: String = if dev.chars().count() > max_dev {
                format!("{}…", dev.chars().take(max_dev.saturating_sub(1)).collect::<String>())
            } else {
                dev.to_string()
            };
            spans.push(Span::styled(format!(" ● {short_dev} · {:.0}k{ab}", s.sample_rate / 1000.0), Style::default().fg(th.fg)));
            if let Some(c) = app.settings.active_correction() {
                spans.push(Span::styled(format!(" + {}", c.name), Style::default().fg(th.muted)));
            }
            if app.settings.bypass {
                spans.push(Span::styled(" · OFF", Style::default().fg(th.warn).add_modifier(Modifier::BOLD)));
            }
        }
        Some(_) => {
            spans.push(Span::styled(" ○ engine stopped", Style::default().fg(th.warn)));
        }
        None => {
            spans.push(Span::styled(" ✕ daemon offline", Style::default().fg(th.clip)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_active_tab(f: &mut Frame, area: Rect, app: &App) {
    match app.tab {
        Tab::Eq => draw_eq_tab(f, area, app),
        Tab::Effects => draw_effects_tab(f, area, app),
        Tab::Apps => draw_apps_tab(f, area, app),
        Tab::Presets => draw_presets_tab(f, area, app),
        Tab::Outputs => draw_outputs_tab(f, area, app),
    }
}

fn draw_eq_tab(f: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(1)])
        .split(area);
    match app.eq_view {
        EqViewMode::Graphic => draw_graphic_eq(f, chunks[0], app),
        EqViewMode::Parametric => draw_bands_table(f, chunks[0], app),
    }
    draw_chain_bar(f, chunks[1], app);
}

fn gain_bar(gain_db: f64, range: f64) -> String {
    let half = 4usize;
    let frac = (gain_db / range).clamp(-1.0, 1.0);
    let cells = (frac.abs() * half as f64).round() as usize;
    if frac < -0.02 {
        format!("{}{}│{}", " ".repeat(half - cells), "█".repeat(cells), " ".repeat(half))
    } else if frac > 0.02 {
        format!("{}│{}{}", " ".repeat(half), "█".repeat(cells), " ".repeat(half - cells))
    } else {
        format!("{}│{}", " ".repeat(half), " ".repeat(half))
    }
}

fn draw_bands_table(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let header = Row::new(["#", "On", "Ch", "Type", "Freq", "Gain", "Bar", "Q"]).style(Style::default().fg(th.muted).add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = app
        .settings
        .bands
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let is_sel = i == app.selected;
            let row_style = if is_sel {
                Style::default().bg(th.sel_bg).fg(th.sel_fg)
            } else if !b.enabled {
                Style::default().fg(th.muted)
            } else {
                Style::default().fg(th.fg)
            };
            let freq_s = if b.freq >= 1000.0 { format!("{:.2}k", b.freq / 1000.0) } else { format!("{:.0}", b.freq) };
            Row::new([
                Cell::from(format!("{}", i + 1)),
                Cell::from(if b.enabled { "●" } else { "○" }),
                Cell::from(channel_short(b.channel)),
                Cell::from(Span::styled(type_name(b.kind), Style::default().fg(if is_sel { th.sel_fg } else { th.filter_color(b.kind) }))),
                Cell::from(freq_s),
                Cell::from(format!("{:+.1}", b.gain_db)),
                Cell::from(gain_bar(b.gain_db, app.db_range)),
                Cell::from(format!("{:.2}", b.q)),
            ])
            .style(row_style)
        })
        .collect();
    let title = format!(" Parametric EQ · {} bands ", app.settings.bands.len());
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(10),
            Constraint::Length(8),
            Constraint::Length(7),
            Constraint::Length(10),
            Constraint::Length(6),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(th.border_type)
            .border_style(Style::default().fg(th.border_active))
            .title(title),
    );
    let mut state = TableState::default().with_selected(Some(app.selected.min(app.settings.bands.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    let mut h = app.hit.get();
    h.bands = area;
    h.bands_off = state.offset();
    app.hit.set(h);
}

fn draw_effects_tab(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let rows: Vec<Row> = app
        .settings
        .effects
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let sel = i == app.eff_sel;
            let style = if sel {
                Style::default().bg(th.sel_bg).fg(th.sel_fg)
            } else if !e.enabled() {
                Style::default().fg(th.muted)
            } else {
                Style::default().fg(th.fg)
            };
            Row::new([Cell::from(format!("{}", i + 1)), Cell::from(if e.enabled() { "●" } else { "○" }), Cell::from(e.name())]).style(style)
        })
        .collect();
    let left = Table::new(rows, [Constraint::Length(3), Constraint::Length(3), Constraint::Min(12)]).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(th.border_type)
            .border_style(Style::default().fg(th.border_active))
            .title(" Effects "),
    );
    let mut state = TableState::default().with_selected(Some(app.eff_sel.min(app.settings.effects.len().saturating_sub(1))));
    f.render_stateful_widget(left, cols[0], &mut state);
    let mut h = app.hit.get();
    h.effects = cols[0];
    h.effects_off = state.offset();
    app.hit.set(h);

    let right_block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_idle))
        .title(" Parameters ");
    let inner = right_block.inner(cols[1]);
    f.render_widget(right_block, cols[1]);

    if let Some(eff) = app.settings.effects.get(app.eff_sel) {
        let params = eff.params();
        if params.is_empty() {
            f.render_widget(Paragraph::new("This effect has no adjustable parameters.").style(Style::default().fg(th.muted)), inner);
            return;
        }
        let cur = app.param_sel.min(params.len() - 1);
        let vis = inner.height.max(1) as usize;
        let start = cur.saturating_sub(vis.saturating_sub(1)).min(params.len().saturating_sub(vis));
        let bar_w = (inner.width as usize).saturating_sub(28).clamp(6, 24);
        let lines: Vec<Line> = params
            .iter()
            .enumerate()
            .skip(start)
            .take(vis)
            .map(|(k, p)| {
                let frac = if p.max > p.min { ((p.value - p.min) / (p.max - p.min)).clamp(0.0, 1.0) } else { 0.0 };
                let fill = (frac * bar_w as f64).round() as usize;
                let bar = format!("{}{}", "█".repeat(fill), "░".repeat(bar_w.saturating_sub(fill)));
                let sel = k == cur;
                let style = if sel {
                    Style::default().fg(th.band_highlight).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(th.fg)
                };
                let name: String = p.name.chars().take(14).collect();
                Line::from(vec![
                    Span::styled(if sel { "▶ " } else { "  " }, style),
                    Span::styled(format!("{:<14} ", name), style),
                    Span::styled(bar, Style::default().fg(if sel { th.accent } else { th.curve })),
                    Span::styled(format!(" {:>7.2}", p.value), style),
                ])
            })
            .collect();
        f.render_widget(Paragraph::new(lines), inner);
    } else {
        f.render_widget(
            Paragraph::new("No effects active.\nPress 'a' to add Compressor, Bass, Crossfeed, Widener, Room, Exciter, Tube, Loudness, MagicBoost, or AudioUnits.")
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(th.muted)),
            inner,
        );
    }
}

fn draw_apps_tab(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let bar_w = (area.width as usize).saturating_sub(42).clamp(8, 24);
    let rows: Vec<Row> = app
        .apps
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let sel = i == app.app_sel;
            let style = if sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
            let name = if a.display_name.is_empty() { a.key.as_str() } else { a.display_name.as_str() };
            let state = if a.running { "● play" } else { "○ idle" };
            let frac = (a.gain / 2.0).clamp(0.0, 1.0);
            let fill = (frac * bar_w as f64).round() as usize;
            let bar = format!("{}{}", "█".repeat(fill), "░".repeat(bar_w.saturating_sub(fill)));
            let vol = if a.controlled { format!("{:>3.0}%", a.gain * 100.0) } else { "  – ".to_string() };
            Row::new([Cell::from(name.to_string()), Cell::from(state), Cell::from(bar), Cell::from(vol)]).style(style)
        })
        .collect();
    let table = Table::new(
        rows,
        [Constraint::Min(20), Constraint::Length(8), Constraint::Length(bar_w as u16 + 2), Constraint::Length(6)],
    )
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(th.border_type)
            .border_style(Style::default().fg(th.border_active))
            .title(" App Volume "),
    );
    let mut state = TableState::default().with_selected(Some(app.app_sel.min(app.apps.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    let mut h = app.hit.get();
    h.apps = area;
    h.apps_off = state.offset();
    app.hit.set(h);
}

fn draw_presets_tab(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(area);

    let p_active = app.preset_focus == PresetFocus::Presets;
    let p_rows: Vec<Row> = app
        .preset_names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let sel = i == app.preset_sel;
            let is_cur = app.status.as_ref().is_some_and(|s| s.active_preset == *name);
            let style = if sel && p_active {
                Style::default().bg(th.sel_bg).fg(th.sel_fg)
            } else if is_cur {
                Style::default().fg(th.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(th.fg)
            };
            Row::new([Cell::from(if is_cur { "▶" } else { " " }), Cell::from(name.clone())]).style(style)
        })
        .collect();
    let lock_tag = if app.lock_fx { " [FX LOCKED]" } else { "" };
    let p_table = Table::new(p_rows, [Constraint::Length(2), Constraint::Min(15)]).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(th.border_type)
            .border_style(Style::default().fg(if p_active { th.border_active } else { th.border_idle }))
            .title(format!(" Presets{lock_tag} ")),
    );
    let mut p_state = TableState::default().with_selected(Some(app.preset_sel.min(app.preset_names.len().saturating_sub(1))));
    f.render_stateful_widget(p_table, cols[0], &mut p_state);

    let a_active = app.preset_focus == PresetFocus::AutoEq;
    let a_block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(if a_active { th.border_active } else { th.border_idle }))
        .title(" Headphone Correction ");
    let a_inner = a_block.inner(cols[1]);
    f.render_widget(a_block, cols[1]);

    let a_chunks = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(1), Constraint::Min(2)]).split(a_inner);
    let q_line = if app.autoeq_typing {
        format!(" Search: {}_  (Enter search, Esc stop)", app.autoeq_query)
    } else if app.autoeq_query.is_empty() {
        " Press / to search 5,000+ headphones (e.g. hd 650)".into()
    } else {
        format!(" Query: {}  (/ edit)", app.autoeq_query)
    };
    f.render_widget(Paragraph::new(q_line).style(Style::default().fg(if app.autoeq_typing { th.band_highlight } else { th.muted })), a_chunks[0]);

    let hit_rows: Vec<Row> = app
        .autoeq_hits
        .iter()
        .enumerate()
        .map(|(i, hit)| {
            let sel = i == app.autoeq_sel && a_active && !app.autoeq_typing;
            let style = if sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
            Row::new([Cell::from(hit.name.clone()), Cell::from(hit.source.clone())]).style(style)
        })
        .collect();
    let hit_table = Table::new(hit_rows, [Constraint::Min(18), Constraint::Length(14)]);
    let mut h_state = TableState::default().with_selected(Some(app.autoeq_sel.min(app.autoeq_hits.len().saturating_sub(1))));
    f.render_stateful_widget(hit_table, a_chunks[1], &mut h_state);

    let mut h = app.hit.get();
    h.presets_rect = cols[0];
    h.presets_off = p_state.offset();
    h.autoeq_rect = a_chunks[1];
    h.autoeq_off = h_state.offset();
    app.hit.set(h);
}

fn draw_outputs_tab(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    let rows: Vec<Row> = app
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let sel = i == app.out_sel;
            let bound = app.device_profiles.get(&o.uid).cloned().unwrap_or_default();
            let style = if sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
            Row::new([
                Cell::from(if o.is_default { "●" } else { " " }),
                Cell::from(o.name.clone()),
                Cell::from(if bound.is_empty() { "–".into() } else { format!("⇄ {bound}") }),
            ])
            .style(style)
        })
        .collect();
    let table = Table::new(rows, [Constraint::Length(2), Constraint::Min(18), Constraint::Length(20)]).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(th.border_type)
            .border_style(Style::default().fg(th.border_active))
            .title(" Outputs "),
    );
    let mut state = TableState::default().with_selected(Some(app.out_sel.min(app.outputs.len().saturating_sub(1))));
    f.render_stateful_widget(table, cols[0], &mut state);

    let mut h = app.hit.get();
    h.outputs_rect = cols[0];
    h.outputs_off = state.offset();
    app.hit.set(h);

    let diag_block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_idle))
        .title(" Engine & UI ");
    let inner = diag_block.inner(cols[1]);
    f.render_widget(diag_block, cols[1]);
    let (uid, sr, cb, unsup) = app
        .status
        .as_ref()
        .map(|s| (s.output_uid.as_str(), s.sample_rate, s.callbacks, s.unsupported))
        .unwrap_or(("–", 0.0, 0, 0));
    let lines = vec![
        Line::from(format!("UID: {uid}")),
        Line::from(format!("Sample rate: {:.0} Hz", sr)),
        Line::from(format!("Callbacks: {cb} (skip {unsup})")),
        Line::from(format!("Theme: {} (T cycle)", app.theme.kind.name())),
        Line::from(format!("Auto-Preamp: {}", if app.settings.auto_preamp { "ON" } else { "OFF" })),
        Line::from(format!("Device bindings: {}", app.device_profiles.len())),
        Line::from(format!("Undo stack: {}", app.undo.len())),
    ];
    f.render_widget(Paragraph::new(lines).style(Style::default().fg(th.fg)), inner);
}

fn draw_master_inspector(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_idle))
        .title(" Master ");
    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(5)])
        .split(inner);

    let eff_pre = app.settings.effective_preamp_db(app.sample_rate);
    let pre_tag = if app.settings.auto_preamp { format!("{eff_pre:+.1} dB [AUTO]") } else { format!("{:+.1} dB", app.settings.preamp_db) };
    let mut lines = vec![
        Line::from(vec![
            Span::styled("Preamp  ", Style::default().fg(th.muted)),
            Span::styled(pre_tag, Style::default().fg(th.fg).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("Balance ", Style::default().fg(th.muted)),
            Span::styled(format!("{:+.2}", app.settings.balance), Style::default().fg(th.fg)),
        ]),
        Line::from(vec![
            Span::styled("Limiter ", Style::default().fg(th.muted)),
            Span::styled(format!("{:+.1} dB", app.settings.limiter_ceiling_db), Style::default().fg(th.gr)),
        ]),
        Line::from(vec![
            Span::styled("eqx     ", Style::default().fg(th.muted)),
            Span::styled(
                if app.settings.bypass { "OFF" } else { "ON" },
                Style::default().fg(if app.settings.bypass { th.warn } else { th.accent }).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    if app.comparing() {
        lines.push(Line::from(vec![
            Span::styled("Compare ", Style::default().fg(th.muted)),
            Span::styled(if app.ab_is_b { "B" } else { "A" }, Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
        ]));
    }
    let mut h = app.hit.get();
    h.master_preamp = Rect { x: chunks[0].x, y: chunks[0].y, width: chunks[0].width, height: 1 };
    h.master_limiter = Rect { x: chunks[0].x, y: chunks[0].y + 2, width: chunks[0].width, height: 1 };
    app.hit.set(h);
    f.render_widget(Paragraph::new(lines), chunks[0]);
    draw_stereo_meters(f, chunks[1], app, false);
}

fn draw_compact_master(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let chunks = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(1), Constraint::Length(2)]).split(area);
    let eff_pre = app.settings.effective_preamp_db(app.sample_rate);
    let line = Line::from(vec![
        Span::styled(format!(" Pre {:+.1}dB{} ", eff_pre, if app.settings.auto_preamp { "[A]" } else { "" }), Style::default().fg(th.fg)),
        Span::styled(format!("Bal {:+.2} ", app.settings.balance), Style::default().fg(th.muted)),
        Span::styled(format!("Lim {:+.1}dB ", app.settings.limiter_ceiling_db), Style::default().fg(th.gr)),
        Span::styled(format!("GR {:+.1}dB", app.status.as_ref().map(|s| s.limiter_gr_db).unwrap_or(0.0)), Style::default().fg(th.warn)),
    ]);
    f.render_widget(Paragraph::new(line), chunks[0]);
    draw_stereo_meters(f, chunks[1], app, true);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let left_hint = match app.tab {
        Tab::Eq => " ↑↓ band · Enter edit · Space on/off · a add · v view",
        Tab::Effects => " ↑↓ effect · ←→ adjust · Space on/off · a add",
        Tab::Apps => " ↑↓ app · ←→ volume · m mute · 0 reset",
        Tab::Presets => " ↑↓ preset · Enter load · s save · / headphones",
        Tab::Outputs => " ↑↓ output · Enter use · a auto-preset",
    };
    let right_hint = " : commands · ? help ";
    let max_left = (area.width as usize).saturating_sub(right_hint.chars().count());
    let truncated_left: String = if left_hint.chars().count() > max_left {
        format!("{}…", left_hint.chars().take(max_left.saturating_sub(1)).collect::<String>())
    } else {
        format!("{:<w$}", left_hint, w = max_left)
    };

    let msg = Line::from(vec![Span::styled(format!(" {}", app.message), Style::default().fg(th.warn))]);
    let help = Line::from(vec![
        Span::styled(truncated_left, Style::default().fg(th.muted)),
        Span::styled(right_hint, Style::default().fg(th.accent)),
    ]);
    f.render_widget(Paragraph::new(vec![msg, help]), area);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = area.width.min(w);
    let h = area.height.min(h);
    Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h }
}

pub fn edit_label(app: &App, kind: EditKind) -> String {
    let b = app.settings.bands.get(app.selected);
    match kind {
        EditKind::Freq => format!("freq Hz (now {:.0}; 2k = 2000)", b.map(|b| b.freq).unwrap_or(0.0)),
        EditKind::Gain => format!("gain dB (now {:+.1})", b.map(|b| b.gain_db).unwrap_or(0.0)),
        EditKind::Q => format!("Q (now {:.2})", b.map(|b| b.q).unwrap_or(0.0)),
        EditKind::Param => app
            .settings
            .effects
            .get(app.eff_sel)
            .and_then(|e| e.params().get(app.param_sel.min(e.params().len().saturating_sub(1))).map(|p| format!("{} (now {:.2})", p.name, p.value)))
            .unwrap_or_default(),
        EditKind::Preamp => format!("preamp dB (now {:+.1})", app.settings.preamp_db),
        EditKind::Limiter => format!("limiter ceiling dB (now {:+.1})", app.settings.limiter_ceiling_db),
        EditKind::Vol => format!("volume % (now {:.0})", app.apps.get(app.app_sel).map(|a| a.gain * 100.0).unwrap_or(100.0)),
    }
}

fn draw_modal(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let Some(modal) = &app.modal else { return };
    match modal {
        Modal::Help => {
            let r = centered(area, 78, 25);
            f.render_widget(Clear, r);
            let lines = vec![
                Line::styled(" Global & Vim Motions (All Tabs)", Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                Line::from("  1-5 / gt gT Tab Switch tab · Ctrl+q / Ctrl+c / :q quit (Esc cancels)"),
                Line::from("  gg / G / ^d ^u  Jump top/bottom · Half-page jump or ±3 dB EQ gain"),
                Line::from("  :               Commands: type to filter, ↑↓ pick, Tab complete, Enter run"),
                Line::from("  b / A / C       Bypass / Toggle A-B / Copy current to other A-B slot"),
                Line::from("  u / Ctrl+r      Undo / Redo (500ms coalesced, 50 steps)"),
                Line::from("  p / s / o / T   Quick Preset / Save / Quick Output / Cycle Theme"),
                Line::from("  +/- P x <> () M Master: Preamp / AutoPre / Balance / Limiter"),
                Line::from("  z / w / Ctrl+l  Zoom dB range / Cycle FFT / Clear CLIP"),
                Line::styled(" Tab 1 — EQ", Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                Line::from("  hjkl H/L / 0    Select & ±0.5/±2.0 dB · 0 zeros band gain"),
                Line::from("  f/F q/Q t c S   Freq / Q / Type / Channel / Real DSP Solo"),
                Line::from("  Enter / E / Spc Edit Gain→Freq→Q (E = Freq) / Toggle band"),
                Line::from("  a yy Y dd v n/N Add / Yank / Paste / Delete / Graphic / Preset / R Reset"),
                Line::styled(" Tab 2 — FX · Tab 3 — Apps · Tab 4 — Presets · Tab 5 — Outputs", Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                Line::from("  FX: a / add FX/AU · H/L 5× · yy/Y yank/paste · [/] J/K param · {/} move"),
                Line::from("  Presets: / filter/AutoEq · Enter load · e EQ · f FX · L lock FX"),
                Line::from("  Modals: Ctrl+n/p or Ctrl+j/k navigate filtered lists"),
                Line::styled(" Press Esc or ? to close", Style::default().fg(th.muted)),
            ];
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" eqx Keybindings ")),
                r,
            );
        }
        Modal::Command(buf) => {
            let matches = palette_matches(buf);
            let shown = matches.len().min(8);
            let h = (shown as u16 + 3).min(area.height);
            let w = area.width.min(76);
            let r = Rect { x: area.x, y: area.y + area.height.saturating_sub(h), width: w, height: h };
            let sel = app.cmd_sel.map(|i| i.min(matches.len().saturating_sub(1)));
            let mut lines = vec![Line::from(vec![
                Span::styled(":", Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                Span::styled(format!("{buf}_"), Style::default().fg(th.fg)),
            ])];
            let start = sel.map_or(0, |i| i.saturating_sub(shown.saturating_sub(1)));
            for (i, c) in matches.iter().enumerate().skip(start).take(shown) {
                let on = Some(i) == sel;
                let base = if on { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                lines.push(Line::from(vec![
                    Span::styled(format!(" {:<8}", c.name), base.fg(if on { th.accent } else { th.fg }).add_modifier(Modifier::BOLD)),
                    Span::styled(format!(" {:<26}", c.args), base.fg(th.muted)),
                    Span::styled(format!(" {}", c.about), base),
                ]));
            }
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Commands · ↑↓ pick · Tab complete · Enter run ")),
                r,
            );
        }
        Modal::SavePreset(buf) => {
            let r = centered(area, 48, 5);
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(vec![
                    Line::from(format!(" Name: {buf}_")),
                    Line::styled(" Enter save · Esc cancel", Style::default().fg(th.muted)),
                ])
                .block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Save Preset ")),
                r,
            );
        }
        Modal::Edit(e) => {
            let r = centered(area, 54, 5);
            f.render_widget(Clear, r);
            let tab_hint = if app.tab == Tab::Eq { " · Tab next field" } else { "" };
            f.render_widget(
                Paragraph::new(vec![
                    Line::from(format!(" {}: {}_", edit_label(app, e.kind), e.buf)),
                    Line::styled(format!(" Enter apply · Esc cancel{tab_hint}"), Style::default().fg(th.muted)),
                ])
                .block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Edit Value ")),
                r,
            );
        }
        Modal::AddEffect { au_items, sel, filter, loading } => {
            let mut entries: Vec<(String, bool)> = EffectSpec::KINDS.iter().map(|k| (format!("Built-in: {k}"), true)).collect();
            for u in au_items {
                entries.push((format!("AU: {}", u.name), false));
            }
            let filtered: Vec<&String> = entries
                .iter()
                .map(|(n, _)| n)
                .filter(|n| filter.is_empty() || n.to_ascii_lowercase().contains(&filter.to_ascii_lowercase()))
                .collect();
            let r = centered(area, 64, 19);
            f.render_widget(Clear, r);
            let vis = r.height.saturating_sub(3) as usize;
            let s = (*sel).min(filtered.len().saturating_sub(1));
            let start = s.saturating_sub(vis.saturating_sub(1)).min(filtered.len().saturating_sub(vis));
            let status_txt = if *loading { " (scanning AudioUnits…)" } else { "" };
            let mut lines = vec![Line::styled(format!(" Filter: {filter}_{status_txt}"), Style::default().fg(th.accent))];
            for (i, n) in filtered.iter().enumerate().skip(start).take(vis) {
                let st = if i == s { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                lines.push(Line::styled(format!(" {n} "), st));
            }
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Add Effect / AudioUnit (type filter · Enter add) ")),
                r,
            );
        }
        Modal::QuickPreset { filter, sel, scope } => {
            let all = if app.preset_names.is_empty() { presets::list() } else { app.preset_names.clone() };
            let filtered: Vec<String> = all
                .into_iter()
                .filter(|n| filter.is_empty() || n.to_ascii_lowercase().contains(&filter.to_ascii_lowercase()))
                .collect();
            let r = centered(area, 56, 18);
            f.render_widget(Clear, r);
            let vis = r.height.saturating_sub(3) as usize;
            let s = (*sel).min(filtered.len().saturating_sub(1));
            let start = s.saturating_sub(vis.saturating_sub(1)).min(filtered.len().saturating_sub(vis));
            let mut lines = vec![Line::styled(format!(" Filter: {filter}_"), Style::default().fg(th.accent))];
            for (i, n) in filtered.iter().enumerate().skip(start).take(vis) {
                let st = if i == s { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                lines.push(Line::styled(format!(" {n} "), st));
            }
            let scope_lbl = match scope {
                LoadScope::All => "All",
                LoadScope::EqOnly => "EQ Only",
                LoadScope::FxOnly => "FX Only",
            };
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(format!(" Quick Preset [{scope_lbl}] (Tab scope · Enter load) "))),
                r,
            );
        }
        Modal::QuickOutput { items, sel } => {
            let r = centered(area, 58, 14);
            f.render_widget(Clear, r);
            let vis = r.height.saturating_sub(2) as usize;
            let s = (*sel).min(items.len().saturating_sub(1));
            let start = s.saturating_sub(vis.saturating_sub(1)).min(items.len().saturating_sub(vis));
            let lines: Vec<Line> = items
                .iter()
                .enumerate()
                .skip(start)
                .take(vis)
                .map(|(i, o)| {
                    let st = if i == s { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                    Line::styled(format!(" {} {}", if o.is_default { "●" } else { " " }, o.name), st)
                })
                .collect();
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Switch Output Device (↑↓/kj · Enter · Esc) ")),
                r,
            );
        }
        Modal::BindDevice { name, sel, .. } => {
            let mut choices = vec!["None (unbind)".to_string()];
            let all = if app.preset_names.is_empty() { presets::list() } else { app.preset_names.clone() };
            choices.extend(all);
            let r = centered(area, 56, 16);
            f.render_widget(Clear, r);
            let vis = r.height.saturating_sub(2) as usize;
            let s = (*sel).min(choices.len().saturating_sub(1));
            let start = s.saturating_sub(vis.saturating_sub(1)).min(choices.len().saturating_sub(vis));
            let lines: Vec<Line> = choices
                .iter()
                .enumerate()
                .skip(start)
                .take(vis)
                .map(|(i, c)| {
                    let st = if i == s { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                    Line::styled(format!(" {c} "), st)
                })
                .collect();
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(format!(" Bind Preset to {name} (↑↓/kj · Enter) "))),
                r,
            );
        }
    }
}
