use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap};

use crate::proto::{EngineState, EqType, PresetKind};
use crate::tui::input::{adjust_label, current_output_name, help_chain, palette_matches, picker, tab_chain};
use crate::tui::keymap::{self, Action, Ctx, HelpLine};
use crate::tui::state::{App, EQ_TYPES, EditKind, EqViewMode, Modal, Tab, channel_short, type_name};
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
        .eq_preset
        .as_deref()
        .or_else(|| app.status.as_ref().map(|s| s.active_preset.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or("Custom");
    let fx_tag = app.fx_preset.as_deref().filter(|s| !s.is_empty()).map(|s| format!("+ {s}  ")).unwrap_or_default();
    let info = Line::from(vec![
        Span::styled(format!(" {preset} "), Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
        Span::styled(fx_tag, Style::default().fg(th.muted)),
        Span::styled(format!("{}  ", app.eq_type_label()), Style::default().fg(th.accent)),
        Span::styled(
            format!("preamp {:+.1} dB  {}", app.settings.effective_preamp_db(app.sample_rate), if app.device_bypass { "[OFF FOR THIS OUTPUT]" } else if app.settings.bypass { "[BYPASS]" } else { "[ON]" }),
            Style::default().fg(if app.settings.bypass || app.device_bypass { th.warn } else { th.fg }),
        ),
    ]);
    f.render_widget(Paragraph::new(info), rows[1]);
    draw_stereo_meters(f, rows[2], app, true);
    let hint = keymap::hint_for(Ctx::Global, &[Action::Bypass, Action::Preset, Action::Output, Action::Help, Action::Quit]);
    f.render_widget(Paragraph::new(format!(" {hint}")).style(Style::default().fg(th.muted)), rows[3]);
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
            spans.push(Span::styled(format!(" ● {short_dev} · {:.0}k", s.sample_rate / 1000.0), Style::default().fg(th.fg)));
            if let Some(c) = app.settings.active_correction() {
                spans.push(Span::styled(format!(" + {}", c.name), Style::default().fg(th.muted)));
            }
            if app.device_bypass {
                spans.push(Span::styled(" · OFF FOR THIS OUTPUT", Style::default().fg(th.warn).add_modifier(Modifier::BOLD)));
            } else if app.settings.bypass {
                spans.push(Span::styled(" · OFF", Style::default().fg(th.warn).add_modifier(Modifier::BOLD)));
            }
            if let Some(slot) = app.compare {
                let m = match app.compare_trim_db {
                    Some(t) if app.match_loudness && t < -0.05 => format!(" matched {t:+.1} dB"),
                    _ if app.match_loudness => " matched".into(),
                    _ => String::new(),
                };
                spans.push(Span::styled(format!(" · A/B: {slot:?}{m}"), Style::default().fg(th.accent).add_modifier(Modifier::BOLD)));
            }
            if app.hold {
                spans.push(Span::styled(" · HOLD: original", Style::default().fg(th.warn).add_modifier(Modifier::BOLD | Modifier::REVERSED)));
            }
        }
        Some(_) => {}
        None => {
            spans.push(Span::styled(" ✕ daemon offline", Style::default().fg(th.clip)));
        }
    }
    if app.status.is_some() {
        if let Some((text, bad)) = engine_label(app) {
            spans.push(Span::styled(format!(" · {text}"), if bad { Style::default().fg(th.clip).add_modifier(Modifier::BOLD) } else if app.engine.state == EngineState::Idle { Style::default().fg(th.muted) } else { Style::default().fg(th.warn) }));
        }
        if let Some(text) = calls_label(app) {
            spans.push(Span::styled(format!(" · {text}"), Style::default().fg(th.warn)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn engine_label(app: &App) -> Option<(String, bool)> {
    let short = |m: &Option<String>, n: usize| {
        let m = m.as_deref().unwrap_or("").trim();
        if m.chars().count() > n { format!("{}…", m.chars().take(n - 1).collect::<String>()) } else { m.to_string() }
    };
    match app.engine.state {
        EngineState::Running => None,
        EngineState::Starting => Some(("starting…".into(), false)),
        EngineState::Idle => Some(("idle".into(), false)),
        EngineState::NoPermission => Some(("no permission: allow System Audio Recording".into(), true)),
        EngineState::Error => {
            let m = short(&app.engine.message, 40);
            Some((if m.is_empty() { "engine error".into() } else { format!("error: {m}") }, true))
        }
    }
}

pub fn calls_label(app: &App) -> Option<String> {
    let first = app.calls.first()?;
    let name = if first.name.is_empty() { &first.key } else { &first.name };
    let more = if app.calls.len() > 1 { format!(" +{}", app.calls.len() - 1) } else { String::new() };
    Some(if app.calls_bypass { format!("{name}{more} in call · unprocessed") } else { format!("{name}{more} in call") })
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
    let focus = |k: EditKind| if app.band_field == k { Style::default().fg(th.accent).add_modifier(Modifier::BOLD | Modifier::UNDERLINED) } else { Style::default() };
    let header = Row::new([
        Cell::from("#"),
        Cell::from("On"),
        Cell::from("Ch"),
        Cell::from("Type"),
        Cell::from("Freq").style(focus(EditKind::Freq)),
        Cell::from("Gain").style(focus(EditKind::Gain)),
        Cell::from("Bar"),
        Cell::from("Q").style(focus(EditKind::Q)),
    ])
    .style(Style::default().fg(th.muted).add_modifier(Modifier::BOLD));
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
                Cell::from(freq_s).style(if is_sel { focus(EditKind::Freq) } else { Style::default() }),
                Cell::from(format!("{:+.1}", b.gain_db)).style(if is_sel { focus(EditKind::Gain) } else { Style::default() }),
                Cell::from(gain_bar(b.gain_db, app.db_range)),
                Cell::from(format!("{:.2}", b.q)).style(if is_sel { focus(EditKind::Q) } else { Style::default() }),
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
            Paragraph::new("No effects active.\nPress 'a' to add Compressor, Bass, Crossfeed, Widener, Exciter, Tube, Loudness, MagicBoost, DeEsser, Reverb, AutoGain, StereoUtil, Convolver or AudioUnits.")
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

fn draw_preset_list(f: &mut Frame, area: Rect, app: &App, kind: PresetKind) -> usize {
    let th = app.theme;
    let (names, sel_idx, active_name, title) = match kind {
        PresetKind::Eq => (
            &app.eq_presets,
            app.preset_sel,
            app.eq_preset.as_deref().or_else(|| app.status.as_ref().map(|s| s.active_preset.as_str())).filter(|s| !s.is_empty()),
            " EQ Presets ",
        ),
        PresetKind::Fx => (&app.fx_presets, app.fx_preset_sel, app.fx_preset.as_deref().filter(|s| !s.is_empty()), " Effect Presets "),
    };
    let focused = app.preset_kind == kind;
    let rows: Vec<Row> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let sel = focused && i == sel_idx;
            let is_cur = active_name == Some(name.as_str());
            let style = if sel {
                Style::default().bg(th.sel_bg).fg(th.sel_fg)
            } else if is_cur {
                Style::default().fg(th.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(th.fg)
            };
            let tag = if kind == PresetKind::Eq {
                crate::presets::eq_preset_type(name).map_or("", EqType::label)
            } else {
                ""
            };
            let tag_style = if sel { style } else { Style::default().fg(th.muted) };
            Row::new([
                Cell::from(if is_cur { "▶" } else { " " }),
                Cell::from(name.clone()),
                Cell::from(Span::styled(tag, tag_style)),
            ])
            .style(style)
        })
        .collect();
    let border = if focused { th.border_active } else { th.border_idle };
    let tag_w = if kind == PresetKind::Eq { Constraint::Length(12) } else { Constraint::Length(0) };
    let table = Table::new(rows, [Constraint::Length(2), Constraint::Min(15), tag_w]).block(
        Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(border)).title(title),
    );
    let mut state = TableState::default().with_selected(Some(sel_idx.min(names.len().saturating_sub(1))));
    f.render_stateful_widget(table, area, &mut state);
    state.offset()
}

fn draw_presets_tab(f: &mut Frame, area: Rect, app: &App) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);
    let eq_off = draw_preset_list(f, cols[0], app, PresetKind::Eq);
    let fx_off = draw_preset_list(f, cols[1], app, PresetKind::Fx);
    let mut h = app.hit.get();
    h.presets_rect = cols[0];
    h.presets_off = eq_off;
    h.fx_presets_rect = cols[1];
    h.fx_presets_off = fx_off;
    app.hit.set(h);
}

fn draw_outputs_tab(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    let rows: Vec<Row> = app
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let sel = i == app.out_sel;
            let corr = match app.corrections.get(&o.uid) {
                Some(c) if c.enabled => c.name.clone(),
                Some(c) => format!("{} (off)", c.name),
                None => "–".into(),
            };
            let bound = if app.device_off.contains(&o.uid) {
                "eqx off".to_string()
            } else {
                match (app.device_profiles.get(&o.uid), app.device_fx_profiles.get(&o.uid)) {
                    (Some(eq), Some(fx)) => format!("⇄ {eq} / {fx}"),
                    (Some(eq), None) => format!("⇄ {eq}"),
                    (None, Some(fx)) => format!("⇄ FX: {fx}"),
                    (None, None) => String::new(),
                }
            };
            let style = if sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
            Row::new([Cell::from(if o.is_default { "●" } else { " " }), Cell::from(o.name.clone()), Cell::from(corr), Cell::from(bound)]).style(style)
        })
        .collect();
    let widths = if app.device_profiles.is_empty() && app.device_fx_profiles.is_empty() && app.device_off.is_empty() {
        vec![Constraint::Length(2), Constraint::Fill(3), Constraint::Fill(2)]
    } else {
        vec![Constraint::Length(2), Constraint::Fill(3), Constraint::Fill(2), Constraint::Fill(2)]
    };
    let table = Table::new(rows, widths).block(
        Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(" Outputs "),
    );
    let mut state = TableState::default().with_selected(Some(app.out_sel.min(app.outputs.len().saturating_sub(1))));
    f.render_stateful_widget(table, cols[0], &mut state);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_idle))
        .title(format!(" Correction: {} ", current_output_name(app)));
    let inner = block.inner(cols[1]);
    f.render_widget(block, cols[1]);

    let cur = app.settings.correction.as_ref();
    let first = match cur {
        Some(c) => Line::from(vec![
            Span::styled(if c.enabled { "[x] " } else { "[ ] " }, Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
            Span::styled(c.name.clone(), Style::default().fg(if c.enabled { th.fg } else { th.muted }).add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {} filters", c.bands.len()), Style::default().fg(th.muted)),
        ]),
        None => Line::styled("No correction", Style::default().fg(th.muted)),
    };
    let mut lib: Vec<Span> = vec![Span::styled("Library: ", Style::default().fg(th.muted))];
    for name in app.library.keys() {
        let on = cur.is_some_and(|c| c.name == *name);
        lib.push(Span::styled(name.clone(), if on { Style::default().fg(th.accent).add_modifier(Modifier::BOLD) } else { Style::default().fg(th.fg) }));
        lib.push(Span::styled(" · ", Style::default().fg(th.muted)));
    }
    lib.push(Span::styled("(none)", if cur.is_none() { Style::default().fg(th.accent).add_modifier(Modifier::BOLD) } else { Style::default().fg(th.fg) }));
    let hint = keymap::hint_for(Ctx::Outputs, &[Action::Toggle, Action::Pick, Action::AutoEq, Action::Import, Action::Delete]);
    let mut lines = vec![first, Line::from(lib), Line::raw("")];
    if let Some(c) = cur {
        let style = Style::default().fg(if c.adjust.is_default() { th.muted } else { th.fg });
        lines.push(Line::styled(adjust_label(&c.adjust), style));
        let keys = keymap::hint_for(Ctx::Outputs, &[Action::Dec, Action::Inc, Action::BassDown, Action::BassUp, Action::TiltDown, Action::TiltUp, Action::KeepBass]);
        lines.push(Line::styled(keys, Style::default().fg(th.muted)));
    }
    lines.push(Line::styled(hint, Style::default().fg(th.muted)));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);

    let mut h = app.hit.get();
    h.outputs_rect = cols[0];
    h.outputs_off = state.offset();
    h.correction_rect = inner;
    app.hit.set(h);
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
                if app.device_bypass { "OFF for this output" } else if app.settings.bypass { "OFF" } else { "ON" },
                Style::default().fg(if app.settings.bypass || app.device_bypass { th.warn } else { th.accent }).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    if app.comparing() {
        lines.push(Line::from(vec![
            Span::styled("Compare ", Style::default().fg(th.muted)),
            Span::styled(
                format!("{:?}{}", app.compare.unwrap_or(crate::proto::Slot::A), if app.match_loudness { " (level-matched)" } else { "" }),
                Style::default().fg(th.accent).add_modifier(Modifier::BOLD),
            ),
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
    let lufs_str = app
        .status
        .as_ref()
        .and_then(|s| s.loudness.as_ref())
        .map(|l| format!(" M{:.0}/I{:.0}", l.momentary_lufs, l.integrated_lufs))
        .unwrap_or_default();
    let vol_str = app
        .status
        .as_ref()
        .filter(|s| s.master_volume_db.abs() >= 0.05 || !s.hw_volume)
        .map(|s| format!(" Vol{:+.1}", s.master_volume_db))
        .unwrap_or_default();
    let line = Line::from(vec![
        Span::styled(format!(" Pre {:+.1}dB{} ", eff_pre, if app.settings.auto_preamp { "[A]" } else { "" }), Style::default().fg(th.fg)),
        Span::styled(format!("Bal {:+.2} ", app.settings.balance), Style::default().fg(th.muted)),
        Span::styled(format!("Lim {:+.1}dB ", app.settings.limiter_ceiling_db), Style::default().fg(th.gr)),
        Span::styled(format!("GR {:+.1}dB", app.status.as_ref().map(|s| s.limiter_gr_db).unwrap_or(0.0)), Style::default().fg(th.warn)),
        Span::styled(lufs_str, Style::default().fg(th.muted)),
        Span::styled(vol_str, Style::default().fg(th.accent)),
    ]);
    f.render_widget(Paragraph::new(line), chunks[0]);
    draw_stereo_meters(f, chunks[1], app, true);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let left_hint = format!(" {}", keymap::footer_hint(&tab_chain(app)));
    let right_hint = format!(" {} ", keymap::hint_for(Ctx::Global, &[Action::Palette, Action::Help]));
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

fn prompt_box(f: &mut Frame, area: Rect, app: &App, title: &str, text: String, hint: &str) {
    let th = app.theme;
    let r = centered(area, 64, 5);
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(vec![Line::from(text), Line::styled(format!(" {hint}"), Style::default().fg(th.muted))])
            .block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(title.to_string())),
        r,
    );
}

fn draw_modal(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let Some(modal) = &app.modal else { return };
    let ok_cancel = keymap::hint_for(Ctx::Prompt, &[Action::Apply, Action::Cancel]);
    match modal {
        Modal::Help => {
            let r = centered(area, 86, area.height.saturating_sub(2));
            f.render_widget(Clear, r);
            let all: Vec<Line> = keymap::help_lines(&help_chain(app))
                .into_iter()
                .map(|l| match l {
                    HelpLine::Header(t) => Line::styled(format!(" {t}"), Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                    HelpLine::Row(k, h) => Line::from(vec![Span::styled(format!("  {k:<20}"), Style::default().fg(th.fg).add_modifier(Modifier::BOLD)), Span::styled(h, Style::default().fg(th.fg))]),
                })
                .collect();
            let vis = r.height.saturating_sub(2) as usize;
            let start = app.help_scroll.min(all.len().saturating_sub(vis));
            let mut hit = app.hit.get();
            hit.help_rows = vis;
            app.hit.set(hit);
            let lines: Vec<Line> = all.into_iter().skip(start).take(vis).collect();
            let title = format!(" Keys · {} ", keymap::hint_for(Ctx::Help, &[Action::Next, Action::Prev, Action::Cancel]));
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(title)),
                r,
            );
        }
        Modal::Command(buf) => {
            let matches = palette_matches(buf);
            let shown = matches.len().min(8);
            let h = (shown as u16 + 3).min(area.height);
            let w = area.width.min(80);
            let r = Rect { x: area.x, y: area.y + area.height.saturating_sub(h), width: w, height: h };
            let sel = app.cmd_sel.map(|i| i.min(matches.len().saturating_sub(1)));
            let mut lines = vec![Line::from(vec![
                Span::styled(":", Style::default().fg(th.accent).add_modifier(Modifier::BOLD)),
                Span::styled(format!("{buf}_"), Style::default().fg(th.fg)),
            ])];
            let start = sel.map_or(0, |i| i.saturating_sub(shown.saturating_sub(1)));
            for (i, (bind, c)) in matches.iter().enumerate().skip(start).take(shown) {
                let on = Some(i) == sel;
                let base = if on { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                let keys = keymap::show_keys(bind);
                lines.push(Line::from(vec![
                    Span::styled(format!(" {:<8}", c.name), base.fg(if on { th.accent } else { th.fg }).add_modifier(Modifier::BOLD)),
                    Span::styled(format!(" {:<15}", c.args), base.fg(th.muted)),
                    Span::styled(format!(" {:<6}", keys), base.fg(th.muted)),
                    Span::styled(format!(" {}", bind.help), base),
                ]));
            }
            let title = format!(" Commands · {} ", keymap::hint_for(Ctx::Prompt, &[Action::Next, Action::Prev, Action::Complete, Action::Apply]));
            f.render_widget(Clear, r);
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(title)),
                r,
            );
        }
        Modal::SavePreset { buf, kind } => {
            let title = if *kind == PresetKind::Fx { " Save effect preset " } else { " Save EQ preset " };
            prompt_box(f, area, app, title, format!(" Name: {buf}_"), &ok_cancel);
        }
        Modal::Import(buf) => prompt_box(f, area, app, format!(" Import ParametricEQ.txt → {} ", current_output_name(app)).as_str(), format!(" Path: {buf}_"), &ok_cancel),
        Modal::Edit(e) => {
            let hint = if app.tab == Tab::Eq && matches!(e.kind, EditKind::Freq | EditKind::Gain | EditKind::Q) {
                keymap::hint_for(Ctx::Prompt, &[Action::Apply, Action::Cancel, Action::Complete])
            } else {
                ok_cancel.clone()
            };
            prompt_box(f, area, app, " Edit value ", format!(" {}: {}_", edit_label(app, e.kind), e.buf), &hint);
        }
        Modal::EqTypePicker { sel } => {
            let r = centered(area, 64, 10);
            f.render_widget(Clear, r);
            let mut lines = Vec::with_capacity(7);
            for (i, &t) in EQ_TYPES.iter().enumerate() {
                let is_cur = t == app.eq_type;
                let is_sel = i == *sel;
                let desc = match t {
                    EqType::Simple => "Bass, mids and treble",
                    EqType::Parametric => "Free bands",
                    _ => "Fixed sliders",
                };
                let flat = if app.is_eq_type_flat(t) { "flat" } else { "" };
                let row_text = format!(" {} {:<12} {:<24} {:>5} ", if is_cur { "✓" } else { " " }, t.label(), desc, flat);
                let style = if is_sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                lines.push(Line::styled(row_text, style));
            }
            lines.push(Line::from(""));
            lines.push(Line::styled(
                " Each type keeps its own settings. Only the selected one plays.",
                Style::default().fg(th.muted),
            ));
            let title = format!(" EQ type · {} ", keymap::hint_for(Ctx::Prompt, &[Action::Next, Action::Prev, Action::Apply, Action::Cancel]));
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(title)),
                r,
            );
        }
        _ => {
            let Some(p) = picker(app) else { return };
            let r = centered(area, 64, 18);
            f.render_widget(Clear, r);
            let vis = r.height.saturating_sub(3) as usize;
            let start = p.sel.saturating_sub(vis.saturating_sub(1)).min(p.items.len().saturating_sub(vis));
            let mut lines = vec![Line::styled(format!(" {}: {}_", p.prompt, p.filter), Style::default().fg(th.accent))];
            for (i, (label, _)) in p.items.iter().enumerate().skip(start).take(vis) {
                let st = if i == p.sel { Style::default().bg(th.sel_bg).fg(th.sel_fg) } else { Style::default().fg(th.fg) };
                lines.push(Line::styled(format!(" {label} "), st));
            }
            if p.items.is_empty() {
                lines.push(Line::styled(" nothing here yet", Style::default().fg(th.muted)));
            }
            f.render_widget(
                Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_type(th.border_type).border_style(Style::default().fg(th.border_active)).title(p.title)),
                r,
            );
        }
    }
}
