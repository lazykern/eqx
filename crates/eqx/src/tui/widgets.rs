use eqx_dsp::spectrum::Analyzer;
use eqx_dsp::{Coeffs, EqSettings};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CLine};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::tui::state::{App, Drag, SpectrumMode, freq_to_x, rms_db};

pub fn curve(settings: &EqSettings, sr: f64, points: usize) -> Vec<(f64, f64)> {
    let eff_pre = settings.effective_preamp_db(sr);
    let bands = settings.effective_sound_bands(sr);
    let solo = settings.solo_band.filter(|&i| i < bands.len());
    let coeffs: Vec<Coeffs> = bands
        .iter()
        .enumerate()
        .filter(|(i, _)| solo.map(|s| *i == s).unwrap_or(true))
        .map(|(_, b)| Coeffs::design(b, sr))
        .collect();
    (0..points)
        .map(|i| {
            let t = i as f64 / (points.saturating_sub(1).max(1)) as f64;
            let f = 20.0 * (20_000.0f64 / 20.0).powf(t);
            let g = if settings.bypass {
                0.0
            } else {
                coeffs.iter().map(|c| c.magnitude_db(f, sr)).sum::<f64>() + eff_pre
            };
            (t, g)
        })
        .collect()
}

pub fn draw_hero_canvas(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let range = app.db_range;
    let eq_label = app
        .eq_preset
        .as_deref()
        .or_else(|| app.status.as_ref().map(|s| s.active_preset.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or("Custom");
    let fx_label = app.fx_preset.as_deref().filter(|s| !s.is_empty()).map(|s| format!(" + FX: {s}")).unwrap_or_default();
    let auto_tag = if app.settings.auto_preamp { " · AutoPre" } else { "" };
    let solo_tag = match app.settings.solo_band {
        Some(i) if i < app.settings.bands.len() => format!(" · [SOLO #{}]", i + 1),
        _ => String::new(),
    };
    let drag_hud = match app.drag {
        Some(Drag::CanvasNode { idx }) => app
            .settings
            .bands
            .get(idx)
            .map(|b| format!(" · #{} {:.0} Hz {:+.1} dB Q{:.2}", idx + 1, b.freq, b.gain_db, b.q))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let fft_tag = if app.spectrum_mode == SpectrumMode::PinkTilt { String::new() } else { format!(" · {}", app.spectrum_mode.label()) };
    let title = format!(" {eq_label}{fx_label} · {} · ±{:.0} dB{fft_tag}{auto_tag}{solo_tag}{drag_hud} ", app.eq_type_label(), range);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_idle))
        .title(title);
    let inner = block.inner(area);

    let mut h = app.hit.get();
    h.canvas = area;
    h.canvas_inner = inner;
    app.hit.set(h);

    let total_pts = curve(&app.settings, app.sample_rate, 180);
    let sel_pts: Option<Vec<(f64, f64)>> = app
        .settings
        .effective_sound_bands(app.sample_rate)
        .get(app.selected)
        .filter(|b| b.enabled && !app.settings.bypass && app.settings.solo_band.is_none())
        .map(|b| {
            let c = Coeffs::design(b, app.sample_rate);
            (0..120)
                .map(|i| {
                    let t = i as f64 / 119.0;
                    let hz = 20.0 * (20_000.0f64 / 20.0).powf(t);
                    (t, c.magnitude_db(hz, app.sample_rate))
                })
                .collect()
        });

    let spectrum_bars: Vec<(f64, f64)> = if app.spectrum_mode == SpectrumMode::Off {
        Vec::new()
    } else if let Some(st) = app.status.as_ref().filter(|s| !s.spectrum.is_empty()) {
        let len = st.spectrum.len() as f64;
        st.spectrum
            .iter()
            .enumerate()
            .filter_map(|(i, &db)| {
                let mut val = db as f64;
                if app.spectrum_mode == SpectrumMode::PinkTilt {
                    let hz = Analyzer::band_center_hz(i);
                    val += 4.5 * (hz / 1000.0).log2();
                }
                let norm = ((val + 78.0) / 78.0).clamp(0.0, 1.0);
                if norm <= 0.02 {
                    return None;
                }
                let x = (i as f64 + 0.5) / len;
                let y = -range + norm * (range * 1.85);
                Some((x, y.clamp(-range, range)))
            })
            .collect()
    } else {
        Vec::new()
    };

    let spectrum_peak_pts: Vec<(f64, f64)> = if app.spectrum_mode == SpectrumMode::Off || app.spectrum_peak.is_empty() {
        Vec::new()
    } else {
        let len = app.spectrum_peak.len() as f64;
        app.spectrum_peak
            .iter()
            .enumerate()
            .filter_map(|(i, &db)| {
                let mut val = db as f64;
                if app.spectrum_mode == SpectrumMode::PinkTilt {
                    let hz = Analyzer::band_center_hz(i);
                    val += 4.5 * (hz / 1000.0).log2();
                }
                let norm = ((val + 78.0) / 78.0).clamp(0.0, 1.0);
                if norm <= 0.02 {
                    return None;
                }
                let x = (i as f64 + 0.5) / len;
                let y = -range + norm * (range * 1.85);
                Some((x, y.clamp(-range, range)))
            })
            .collect()
    };

    let nodes: Vec<(usize, f64, f64, bool, bool)> = app
        .settings
        .bands
        .iter()
        .enumerate()
        .map(|(i, b)| (i, freq_to_x(b.freq), b.gain_db.clamp(-range, range), i == app.selected, b.enabled))
        .collect();

    let curve_color = if app.settings.bypass { th.muted } else { th.curve };

    let canvas = Canvas::default()
        .block(block)
        .marker(Marker::Braille)
        .x_bounds([0.0, 1.0])
        .y_bounds([-range, range])
        .paint(move |ctx| {
            for f_hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
                let x = freq_to_x(f_hz);
                ctx.draw(&CLine { x1: x, y1: -range, x2: x, y2: range, color: th.border_idle });
            }
            ctx.draw(&CLine { x1: 0.0, y1: range * 0.5, x2: 1.0, y2: range * 0.5, color: th.border_idle });
            ctx.draw(&CLine { x1: 0.0, y1: -range * 0.5, x2: 1.0, y2: -range * 0.5, color: th.border_idle });
            ctx.draw(&CLine { x1: 0.0, y1: 0.0, x2: 1.0, y2: 0.0, color: th.muted });

            for &(x, y) in &spectrum_bars {
                ctx.draw(&CLine { x1: x, y1: -range, x2: x, y2: y, color: th.fft });
            }
            for w in spectrum_peak_pts.windows(2) {
                ctx.draw(&CLine { x1: w[0].0, y1: w[0].1, x2: w[1].0, y2: w[1].1, color: th.muted });
            }

            if let Some(pts) = &sel_pts {
                for w in pts.windows(2) {
                    if w[0].1.abs() > 0.15 || w[1].1.abs() > 0.15 {
                        ctx.draw(&CLine {
                            x1: w[0].0,
                            y1: w[0].1.clamp(-range, range),
                            x2: w[1].0,
                            y2: w[1].1.clamp(-range, range),
                            color: th.band_highlight,
                        });
                    }
                }
            }

            for w in total_pts.windows(2) {
                ctx.draw(&CLine {
                    x1: w[0].0,
                    y1: w[0].1.clamp(-range, range),
                    x2: w[1].0,
                    y2: w[1].1.clamp(-range, range),
                    color: curve_color,
                });
            }

            ctx.print(0.01, range * 0.85, Span::styled(format!("+{:.0}", range), Style::default().fg(th.muted)));
            ctx.print(0.01, -range * 0.62, Span::styled(format!("-{:.0}", range), Style::default().fg(th.muted)));
            for (hz, lbl) in [(30.0, "30"), (100.0, "100"), (1000.0, "1k"), (5000.0, "5k"), (10_000.0, "10k"), (18_500.0, "20k")] {
                ctx.print(freq_to_x(hz), -range * 0.92, Span::styled(lbl, Style::default().fg(th.muted)));
            }

            for &(idx, nx, ny, is_sel, enabled) in &nodes {
                let tag = if idx < 9 { format!("{}", idx + 1) } else { "•".to_string() };
                let style = if is_sel {
                    Style::default().fg(th.band_highlight).add_modifier(Modifier::BOLD)
                } else if enabled {
                    Style::default().fg(th.fg)
                } else {
                    Style::default().fg(th.muted)
                };
                ctx.print(nx.clamp(0.01, 0.97), ny.clamp(-range * 0.85, range * 0.85), Span::styled(tag, style));
            }
        });
    f.render_widget(canvas, area);
}

pub fn draw_graphic_eq(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let total = app.settings.bands.len();
    let max_vis = (area.width.saturating_sub(2) as usize / 5).clamp(1, 16);
    let sel = app.selected.min(total.saturating_sub(1));
    let start = if total > max_vis {
        sel.saturating_sub(max_vis.saturating_sub(1)).min(total - max_vis)
    } else {
        0
    };
    let end = (start + max_vis).min(total);
    let scroll_tag = if total > max_vis { format!(" [{}-{} of {}]", start + 1, end, total) } else { String::new() };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(th.border_type)
        .border_style(Style::default().fg(th.border_active))
        .title(format!(" Graphic EQ{scroll_tag} "));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut h = app.hit.get();
    h.graphic_area = inner;
    app.hit.set(h);

    if total == 0 || inner.height < 4 || inner.width < 8 {
        f.render_widget(Paragraph::new("No bands (press 'a' to add)"), inner);
        return;
    }

    let n = end - start;
    let constraints: Vec<Constraint> = (0..n).map(|_| Constraint::Ratio(1, n as u32)).collect();
    let cols = Layout::default().direction(Direction::Horizontal).constraints(constraints).split(inner);
    let range = app.db_range;
    let glyphs = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

    for (vis_idx, col) in cols.iter().enumerate() {
        let i = start + vis_idx;
        let b = &app.settings.bands[i];
        let is_sel = i == app.selected;
        let top_lbl = format!("{:+.0}", b.gain_db);
        let freq_lbl = if b.freq >= 1000.0 { format!("{:.0}k", b.freq / 1000.0) } else { format!("{:.0}", b.freq) };
        let bar_h = col.height.saturating_sub(2) as usize;
        let mut lines: Vec<Line> = Vec::with_capacity(col.height as usize);
        lines.push(Line::styled(
            format!("{:^w$}", top_lbl, w = col.width as usize),
            Style::default().fg(if is_sel { th.band_highlight } else { th.muted }),
        ));
        if bar_h > 0 {
            let mid = bar_h / 2;
            let norm = (b.gain_db / range).clamp(-1.0, 1.0);
            let fill_rows = (norm.abs() * (bar_h as f64 / 2.0)).clamp(0.0, bar_h as f64 / 2.0);
            for r in 0..bar_h {
                let ch = if norm >= 0.0 && r <= mid {
                    let dist = (mid - r) as f64;
                    if fill_rows >= dist + 1.0 {
                        glyphs[8]
                    } else if fill_rows > dist {
                        let frac = ((fill_rows - dist) * 8.0).round() as usize;
                        glyphs[frac.clamp(1, 8)]
                    } else if r == mid {
                        '─'
                    } else {
                        '│'
                    }
                } else if norm < 0.0 && r >= mid {
                    let dist = (r - mid) as f64;
                    if fill_rows >= dist + 1.0 {
                        glyphs[8]
                    } else if fill_rows > dist {
                        '▀'
                    } else if r == mid {
                        '─'
                    } else {
                        '│'
                    }
                } else if r == mid {
                    '─'
                } else {
                    '│'
                };
                let color = if !b.enabled {
                    th.muted
                } else if is_sel {
                    th.band_highlight
                } else if ch == '│' || ch == '─' {
                    th.border_idle
                } else {
                    th.curve
                };
                let pad = (col.width as usize).saturating_sub(1) / 2;
                lines.push(Line::styled(format!("{}{ch}", " ".repeat(pad)), Style::default().fg(color)));
            }
        }
        lines.push(Line::styled(
            format!("{:^w$}", freq_lbl, w = col.width as usize),
            Style::default().fg(if is_sel { th.accent } else { th.muted }).add_modifier(if is_sel { Modifier::BOLD } else { Modifier::empty() }),
        ));
        f.render_widget(Paragraph::new(lines), *col);
    }
}

pub fn draw_stereo_meters(f: &mut Frame, area: Rect, app: &App, compact: bool) {
    let th = app.theme;
    let st = app.status.as_ref();
    let in_l = st.map(|s| rms_db(s.in_l_rms.max(s.in_rms * 0.707))).unwrap_or(-90.0);
    let in_r = st.map(|s| rms_db(s.in_r_rms.max(s.in_rms * 0.707))).unwrap_or(-90.0);
    let out_l = st.map(|s| rms_db(s.out_l_rms.max(s.out_rms * 0.707))).unwrap_or(-90.0);
    let out_r = st.map(|s| rms_db(s.out_r_rms.max(s.out_rms * 0.707))).unwrap_or(-90.0);
    let gr = st.map(|s| s.limiter_gr_db).unwrap_or(0.0);

    let bar_line = |label: &str, db: f64, hold_db: f64, clip: bool, width: usize| -> Line {
        let prefix = format!("{label} ");
        let suffix = if clip { format!(" {:>5.1} [CLIP]", db) } else { format!(" {:>5.1} dB", db) };
        let bar_w = width.saturating_sub(prefix.len() + suffix.len()).max(4);
        let fill = (((db + 60.0) / 60.0).clamp(0.0, 1.0) * bar_w as f64).round() as usize;
        let hold = (((hold_db + 60.0) / 60.0).clamp(0.0, 1.0) * (bar_w.saturating_sub(1)) as f64).round() as usize;
        let mut spans = vec![Span::styled(prefix, Style::default().fg(th.muted))];
        for x in 0..bar_w {
            let frac = x as f64 / bar_w as f64;
            let color = if frac > 0.92 {
                th.meter_high
            } else if frac > 0.75 {
                th.meter_mid
            } else {
                th.meter_low
            };
            if x == hold && hold_db > -58.0 {
                spans.push(Span::styled("┃", Style::default().fg(th.fg)));
            } else if x < fill {
                spans.push(Span::styled("█", Style::default().fg(color)));
            } else {
                spans.push(Span::styled("░", Style::default().fg(th.border_idle)));
            }
        }
        spans.push(Span::styled(suffix, Style::default().fg(if clip { th.clip } else { th.fg })));
        Line::from(spans)
    };

    let w = area.width as usize;
    if compact {
        let lines = vec![
            bar_line("IN ", in_l.max(in_r), app.peaks.in_l.max(app.peaks.in_r), false, w),
            bar_line("OUT", out_l.max(out_r), app.peaks.out_l.max(app.peaks.out_r), app.peaks.clip_l || app.peaks.clip_r, w),
        ];
        f.render_widget(Paragraph::new(lines), area);
        return;
    }

    let mut lines = vec![
        bar_line("IN  L", in_l, app.peaks.in_l, false, w),
        bar_line("IN  R", in_r, app.peaks.in_r, false, w),
        bar_line("OUT L", out_l, app.peaks.out_l, app.peaks.clip_l, w),
        bar_line("OUT R", out_r, app.peaks.out_r, app.peaks.clip_r, w),
    ];
    let gr_w = w.saturating_sub(16).max(4);
    let gr_fill = ((-gr / 18.0).clamp(0.0, 1.0) * gr_w as f64).round() as usize;
    let mut gr_spans = vec![Span::styled("LIM  ", Style::default().fg(th.muted))];
    for x in 0..gr_w {
        if x >= gr_w.saturating_sub(gr_fill) {
            gr_spans.push(Span::styled("█", Style::default().fg(th.gr)));
        } else {
            gr_spans.push(Span::styled("░", Style::default().fg(th.border_idle)));
        }
    }
    gr_spans.push(Span::styled(format!(" {:>5.1} GR", gr), Style::default().fg(if gr < -0.5 { th.gr } else { th.muted })));
    lines.push(Line::from(gr_spans));
    f.render_widget(Paragraph::new(lines), area);
}

pub fn draw_chain_bar(f: &mut Frame, area: Rect, app: &App) {
    let th = app.theme;
    let mut spans = vec![Span::styled(" Chain: ", Style::default().fg(th.muted))];
    spans.push(Span::styled("Pre", Style::default().fg(th.fg)));
    spans.push(Span::styled(" → ", Style::default().fg(th.muted)));
    let eq_style = if app.settings.bypass { Style::default().fg(th.muted) } else { Style::default().fg(th.curve).add_modifier(Modifier::BOLD) };
    spans.push(Span::styled(format!("[EQ:{}]", app.settings.bands.iter().filter(|b| b.enabled).count()), eq_style));
    for e in &app.settings.effects {
        spans.push(Span::styled(" → ", Style::default().fg(th.muted)));
        let st = if e.enabled() && !app.settings.bypass { Style::default().fg(th.accent) } else { Style::default().fg(th.muted) };
        spans.push(Span::styled(format!("[{}]", e.name()), st));
    }
    spans.push(Span::styled(" → ", Style::default().fg(th.muted)));
    spans.push(Span::styled("Lim", Style::default().fg(th.gr)));
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}
