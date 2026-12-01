use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use eqx_dsp::{BandParams, EffectSpec, EqSettings, FilterType};
use ratatui::layout::Rect;

use crate::presets;
use crate::proto::{LoadScope, OutputItem, Request, Response};
use crate::tui::state::{Api, App, AsyncReq, CHANNELS, Drag, Edit, EditKind, EqViewMode, Modal, PresetFocus, TYPES, Tab, x_to_freq};
use crate::tui::theme::save_theme;

pub fn adopt(app: &mut App, settings: EqSettings) {
    app.confirmed = settings.clone();
    app.settings = settings;
    app.selected = app.selected.min(app.settings.bands.len().saturating_sub(1));
    app.eff_sel = app.eff_sel.min(app.settings.effects.len().saturating_sub(1));
}

fn same(a: &EqSettings, b: &EqSettings) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

pub fn push(client: &mut impl Api, app: &mut App) {
    app.last_edit = Instant::now();
    match client.call(&Request::set(&app.settings)) {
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
    if app.modal.is_some() || app.last_edit.elapsed() < Duration::from_millis(800) {
        return;
    }
    if let Ok(r) = client.call(&Request::Get)
        && r.ok
        && let Some(s) = r.settings
        && !same(&s, &app.confirmed)
    {
        adopt(app, s);
    }
}

pub fn report(app: &mut App, r: Result<Response, String>) -> Option<Response> {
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

pub fn parse_value(text: &str, kind: EditKind) -> Option<f64> {
    let t = text.trim().to_ascii_lowercase();
    let t = t.trim_end_matches("hz").trim_end_matches("db").trim_end_matches('%').trim();
    let (num, mult) = match t.strip_suffix('k') {
        Some(n) => (n.trim(), 1000.0),
        None => (t, 1.0),
    };
    let v: f64 = num.parse().ok()?;
    let v = if kind == EditKind::Freq {
        v * mult
    } else if mult != 1.0 {
        return None;
    } else {
        v
    };
    v.is_finite().then_some(v)
}

fn max_param(app: &App, sel: usize) -> usize {
    app.settings.effects.get(sel).map(|e| e.params().len().saturating_sub(1)).unwrap_or(0)
}

pub fn start_edit(app: &mut App, kind: EditKind) {
    app.modal = Some(Modal::Edit(Edit { kind, buf: String::new() }));
}

fn apply_edit(app: &mut App, client: &mut impl Api, kind: EditKind, value: f64) {
    let sel = app.selected.min(app.settings.bands.len().saturating_sub(1));
    match kind {
        EditKind::Freq | EditKind::Gain | EditKind::Q => {
            app.undo.push(app.settings.clone());
            let Some(b) = app.settings.bands.get_mut(sel) else { return };
            match kind {
                EditKind::Freq => b.freq = value.clamp(20.0, 20_000.0),
                EditKind::Gain => b.gain_db = value.clamp(-24.0, 24.0),
                _ => b.q = value.clamp(0.1, 18.0),
            }
            push(client, app);
        }
        EditKind::Param => {
            app.undo.push(app.settings.clone());
            let esel = app.eff_sel.min(app.settings.effects.len().saturating_sub(1));
            let idx = app.param_sel.min(max_param(app, esel));
            if let Some(e) = app.settings.effects.get_mut(esel) {
                e.set_param(idx, value);
                push(client, app);
            }
        }
        EditKind::Preamp => {
            app.undo.push(app.settings.clone());
            app.settings.auto_preamp = false;
            app.settings.preamp_db = value.clamp(-24.0, 24.0);
            push(client, app);
        }
        EditKind::Limiter => {
            app.undo.push(app.settings.clone());
            app.settings.limiter_ceiling_db = value.clamp(-12.0, 6.0);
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

fn jump_top(app: &mut App) {
    match app.tab {
        Tab::Eq => app.selected = 0,
        Tab::Effects => {
            app.eff_sel = 0;
            app.param_sel = 0;
        }
        Tab::Apps => app.app_sel = 0,
        Tab::Presets => match app.preset_focus {
            PresetFocus::Presets => app.preset_sel = 0,
            PresetFocus::AutoEq => app.autoeq_sel = 0,
        },
        Tab::Outputs => app.out_sel = 0,
    }
}

fn jump_bottom(app: &mut App) {
    match app.tab {
        Tab::Eq => app.selected = app.settings.bands.len().saturating_sub(1),
        Tab::Effects => {
            app.eff_sel = app.settings.effects.len().saturating_sub(1);
            app.param_sel = 0;
        }
        Tab::Apps => app.app_sel = app.apps.len().saturating_sub(1),
        Tab::Presets => match app.preset_focus {
            PresetFocus::Presets => app.preset_sel = app.preset_names.len().saturating_sub(1),
            PresetFocus::AutoEq => app.autoeq_sel = app.autoeq_hits.len().saturating_sub(1),
        },
        Tab::Outputs => app.out_sel = app.outputs.len().saturating_sub(1),
    }
}

pub struct PaletteCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub args: &'static str,
    pub about: &'static str,
}

pub const COMMANDS: &[PaletteCommand] = &[
    PaletteCommand { name: "preset", aliases: &["p"], args: "<name>", about: "Load a preset" },
    PaletteCommand { name: "save", aliases: &["w"], args: "<name>", about: "Save the current sound as a preset" },
    PaletteCommand { name: "flat", aliases: &["reset"], args: "", about: "Reset the EQ to 10-band flat" },
    PaletteCommand { name: "bypass", aliases: &[], args: "", about: "Turn eqx on or off" },
    PaletteCommand { name: "on", aliases: &[], args: "", about: "Turn eqx on" },
    PaletteCommand { name: "off", aliases: &[], args: "", about: "Turn eqx off" },
    PaletteCommand { name: "preamp", aliases: &[], args: "<dB|auto>", about: "Set the preamp or let eqx pick it" },
    PaletteCommand { name: "limiter", aliases: &[], args: "<dB>", about: "Set the limiter ceiling" },
    PaletteCommand { name: "autoeq", aliases: &[], args: "<headphones>", about: "Search headphone corrections" },
    PaletteCommand { name: "accent", aliases: &[], args: "<orange|blue|system|#hex>", about: "Set the accent colour" },
    PaletteCommand { name: "theme", aliases: &[], args: "<name|next>", about: "Switch the colour theme" },
    PaletteCommand { name: "help", aliases: &["h"], args: "", about: "Show all keys" },
    PaletteCommand { name: "quit", aliases: &["q"], args: "", about: "Quit the terminal UI" },
];

fn is_command(word: &str) -> bool {
    let w = word.to_ascii_lowercase();
    COMMANDS.iter().any(|c| c.name == w || c.aliases.contains(&w.as_str()))
}

fn subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|n| it.any(|h| h == n))
}

pub fn palette_matches(buf: &str) -> Vec<&'static PaletteCommand> {
    let word = buf.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if buf.contains(char::is_whitespace) && is_command(&word) {
        return COMMANDS.iter().filter(|c| c.name == word || c.aliases.contains(&word.as_str())).collect();
    }
    let prefix = |c: &PaletteCommand| c.name.starts_with(&word) || c.aliases.contains(&word.as_str());
    COMMANDS.iter().filter(|c| prefix(c)).chain(COMMANDS.iter().filter(|c| !prefix(c) && subsequence(&word, c.name))).collect()
}

fn execute_command(app: &mut App, client: &mut impl Api, raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
    let arg = parts.next().unwrap_or("").trim();

    match cmd.as_str() {
        "q" | "quit" => return true,
        "h" | "help" => {
            app.modal = Some(Modal::Help);
        }
        "flat" | "reset" => {
            app.undo.push(app.settings.clone());
            app.settings = presets::graphic_10_flat();
            app.selected = 0;
            push(client, app);
            app.message = "reset to 10-band Flat".into();
        }
        "bypass" => {
            app.undo.push(app.settings.clone());
            app.settings.bypass = !app.settings.bypass;
            push(client, app);
            app.message = if app.settings.bypass { "bypassed".into() } else { "active".into() };
        }
        "on" => {
            app.undo.push(app.settings.clone());
            app.settings.bypass = false;
            push(client, app);
            app.message = "active".into();
        }
        "off" => {
            app.undo.push(app.settings.clone());
            app.settings.bypass = true;
            push(client, app);
            app.message = "bypassed".into();
        }
        "p" | "preset" => {
            if arg.is_empty() {
                app.message = "usage: :preset <name>".into();
                return false;
            }
            let list = if app.preset_names.is_empty() { presets::list() } else { app.preset_names.clone() };
            let low = arg.to_ascii_lowercase();
            let chosen = list
                .iter()
                .find(|p| p.to_ascii_lowercase() == low)
                .or_else(|| list.iter().find(|p| p.to_ascii_lowercase().starts_with(&low)))
                .or_else(|| list.iter().find(|p| p.to_ascii_lowercase().contains(&low)))
                .cloned()
                .unwrap_or_else(|| arg.to_string());
            let scope = if app.lock_fx { LoadScope::EqOnly } else { LoadScope::All };
            if let Some(r) = report(app, client.call(&Request::LoadPreset { name: chosen.clone(), scope })) {
                app.undo.push(app.settings.clone());
                if let Some(s) = r.settings {
                    adopt(app, s);
                }
                app.message = format!("loaded {chosen}");
            }
        }
        "w" | "save" => {
            if arg.is_empty() {
                app.message = "usage: :save <name>".into();
                return false;
            }
            if report(app, client.call(&Request::SavePreset { name: arg.to_string() })).is_some() {
                app.message = format!("saved preset {arg}");
                if let Ok(lr) = client.call(&Request::ListPresets)
                    && let Some(p) = lr.presets
                {
                    app.preset_names = p;
                }
            }
        }
        "autoeq" => {
            if arg.is_empty() {
                app.message = "usage: :autoeq <headphone query>".into();
                return false;
            }
            app.tab = Tab::Presets;
            app.preset_focus = PresetFocus::AutoEq;
            app.autoeq_query = arg.to_string();
            if let Some(tx) = &app.async_tx {
                app.message = format!("Searching AutoEq for '{arg}'…");
                let _ = tx.send(AsyncReq::AutoEqSearch(arg.to_string()));
            } else if let Some(r) = report(app, client.call_slow(&Request::AutoEqSearch { query: arg.to_string() })) {
                app.autoeq_hits = r.autoeq_hits.unwrap_or_default();
                app.autoeq_sel = 0;
                if app.autoeq_hits.is_empty() {
                    app.message = "no matching AutoEq profiles".into();
                }
            }
        }
        "preamp" => {
            if arg.eq_ignore_ascii_case("auto") {
                app.undo.push(app.settings.clone());
                app.settings.auto_preamp = true;
                push(client, app);
                app.message = "auto-preamp enabled".into();
            } else if let Some(v) = parse_value(arg, EditKind::Preamp) {
                app.undo.push(app.settings.clone());
                app.settings.auto_preamp = false;
                app.settings.preamp_db = v.clamp(-24.0, 24.0);
                push(client, app);
                app.message = format!("preamp {:+.1} dB", app.settings.preamp_db);
            } else {
                app.message = "usage: :preamp <dB|auto>".into();
            }
        }
        "limiter" => {
            if let Some(v) = parse_value(arg, EditKind::Limiter) {
                app.undo.push(app.settings.clone());
                app.settings.limiter_ceiling_db = v.clamp(-12.0, 6.0);
                push(client, app);
                app.message = format!("limiter {:+.1} dB", app.settings.limiter_ceiling_db);
            } else {
                app.message = "usage: :limiter <dB>".into();
            }
        }
        "theme" => {
            let low = arg.to_ascii_lowercase();
            let next_kind = if low.is_empty() || low == "next" {
                app.theme.kind.next()
            } else if let Some(found) = crate::tui::theme::ThemeKind::ALL.iter().copied().find(|k| k.name().to_ascii_lowercase().contains(&low)) {
                found
            } else {
                app.message = format!("unknown theme '{arg}'");
                return false;
            };
            app.theme = crate::tui::theme::Theme::from_kind(next_kind);
            save_theme(next_kind);
            app.message = format!("theme: {}", next_kind.name());
        }
        "accent" => {
            use crate::tui::theme::{parse_accent, save_accent, Theme, ThemeKind, ACCENT_NAMES};
            match parse_accent(arg) {
                Some(color) if !arg.is_empty() => {
                    save_accent(arg);
                    app.theme = Theme::eqx(color);
                    save_theme(ThemeKind::Eqx);
                    app.message = format!("accent: {}", arg.to_ascii_lowercase());
                }
                _ => app.message = format!("usage: :accent <{}|#RRGGBB>", ACCENT_NAMES.join("|")),
            }
        }
        _ => {
            app.message = format!("unknown command :{trimmed}");
        }
    }
    false
}

fn is_cancel(code: KeyCode, mods: KeyModifiers) -> bool {
    code == KeyCode::Esc || (code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL))
}

fn handle_modal_key(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) -> bool {
    let Some(modal) = app.modal.clone() else { return false };
    if is_cancel(code, mods) {
        app.modal = None;
        return false;
    }
    match modal {
        Modal::Help => {
            if matches!(code, KeyCode::Char('?') | KeyCode::Enter) {
                app.modal = None;
            }
        }
        Modal::SavePreset(mut buf) => match code {
            KeyCode::Enter => {
                if buf.trim().is_empty() {
                    app.message = "type a preset name first (Esc cancels)".into();
                    return false;
                }
                app.modal = None;
                let r = client.call(&Request::SavePreset { name: buf.clone() });
                if report(app, r).is_some() {
                    app.message = format!("saved preset {buf}");
                    if let Ok(lr) = client.call(&Request::ListPresets)
                        && let Some(p) = lr.presets
                    {
                        app.preset_names = p;
                    }
                }
            }
            KeyCode::Backspace => {
                buf.pop();
                app.modal = Some(Modal::SavePreset(buf));
            }
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) && (c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-')) && buf.len() < 64 => {
                buf.push(c);
                app.modal = Some(Modal::SavePreset(buf));
            }
            _ => {}
        },
        Modal::Command(mut buf) => {
            let ctrl = mods.contains(KeyModifiers::CONTROL);
            let matches = palette_matches(&buf);
            match code {
                KeyCode::Enter => {
                    let exact = buf.split_whitespace().next().is_some_and(is_command);
                    if let Some(c) = matches.get(app.cmd_sel.unwrap_or(0)).filter(|_| !exact) {
                        app.cmd_sel = None;
                        if c.args.is_empty() {
                            app.modal = None;
                            return execute_command(app, client, c.name);
                        }
                        app.modal = Some(Modal::Command(format!("{} ", c.name)));
                        return false;
                    }
                    app.cmd_sel = None;
                    app.modal = None;
                    return execute_command(app, client, &buf);
                }
                KeyCode::Tab => {
                    if let Some(c) = matches.get(app.cmd_sel.unwrap_or(0)) {
                        buf = format!("{} ", c.name);
                    }
                    app.cmd_sel = None;
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Up => {
                    app.cmd_sel = Some(app.cmd_sel.map_or(matches.len().saturating_sub(1), |i| i.saturating_sub(1)));
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Char('p') if ctrl => {
                    app.cmd_sel = Some(app.cmd_sel.map_or(matches.len().saturating_sub(1), |i| i.saturating_sub(1)));
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Down => {
                    app.cmd_sel = Some(app.cmd_sel.map_or(0, |i| (i + 1).min(matches.len().saturating_sub(1))));
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Char('n') if ctrl => {
                    app.cmd_sel = Some(app.cmd_sel.map_or(0, |i| (i + 1).min(matches.len().saturating_sub(1))));
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Backspace => {
                    buf.pop();
                    app.cmd_sel = None;
                    app.modal = Some(Modal::Command(buf));
                }
                KeyCode::Char(c) if !ctrl && !c.is_control() && buf.len() < 96 => {
                    buf.push(c);
                    app.cmd_sel = None;
                    app.modal = Some(Modal::Command(buf));
                }
                _ => app.modal = Some(Modal::Command(buf)),
            }
        }
        Modal::Edit(mut edit) => match code {
            KeyCode::Backspace => {
                edit.buf.pop();
                app.modal = Some(Modal::Edit(edit));
            }
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) && (c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'k' | 'K' | 'h' | 'z' | 'H' | 'Z' | 'd' | 'b' | 'B' | '%')) => {
                if edit.buf.len() < 16 {
                    edit.buf.push(c);
                }
                app.modal = Some(Modal::Edit(edit));
            }
            KeyCode::Enter | KeyCode::Tab => {
                let next = match (app.tab, edit.kind, code) {
                    (Tab::Eq, EditKind::Gain, KeyCode::Tab) => Some(EditKind::Freq),
                    (Tab::Eq, EditKind::Freq, KeyCode::Tab) => Some(EditKind::Q),
                    (Tab::Eq, EditKind::Q, KeyCode::Tab) => Some(EditKind::Gain),
                    _ => None,
                };
                if !edit.buf.trim().is_empty() {
                    match parse_value(&edit.buf, edit.kind) {
                        Some(v) => apply_edit(app, client, edit.kind, v),
                        None => {
                            app.message = format!("'{}' is not a number", edit.buf);
                            return false;
                        }
                    }
                }
                app.modal = next.map(|kind| Modal::Edit(Edit { kind, buf: String::new() }));
            }
            _ => {}
        },
        Modal::AddEffect { au_items, mut sel, mut filter, loading } => {
            #[derive(Clone)]
            enum Entry {
                Builtin(&'static str),
                Au(crate::proto::AuItem),
            }
            let mut entries: Vec<(String, Entry)> = EffectSpec::KINDS.iter().map(|k| (format!("Built-in: {k}"), Entry::Builtin(k))).collect();
            for u in &au_items {
                entries.push((format!("AU: {}", u.name), Entry::Au(u.clone())));
            }
            let filtered: Vec<Entry> = entries
                .into_iter()
                .filter(|(label, _)| filter.is_empty() || label.to_ascii_lowercase().contains(&filter.to_ascii_lowercase()))
                .map(|(_, e)| e)
                .collect();
            let ctrl = mods.contains(KeyModifiers::CONTROL);
            if code == KeyCode::Up || (ctrl && matches!(code, KeyCode::Char('p') | KeyCode::Char('k'))) {
                sel = sel.saturating_sub(1);
                app.modal = Some(Modal::AddEffect { au_items, sel, filter, loading });
            } else if code == KeyCode::Down || (ctrl && matches!(code, KeyCode::Char('n') | KeyCode::Char('j'))) {
                sel = (sel + 1).min(filtered.len().saturating_sub(1));
                app.modal = Some(Modal::AddEffect { au_items, sel, filter, loading });
            } else {
                match code {
                    KeyCode::Backspace => {
                        filter.pop();
                        app.modal = Some(Modal::AddEffect { au_items, sel: 0, filter, loading });
                    }
                    KeyCode::Enter => {
                        if let Some(entry) = filtered.get(sel.min(filtered.len().saturating_sub(1))).cloned() {
                            app.modal = None;
                            match entry {
                                Entry::Builtin(kind) => {
                                    if app.settings.effects.len() < eqx_dsp::MAX_EFFECTS
                                        && let Some(e) = EffectSpec::default_for(kind)
                                    {
                                        app.undo.push(app.settings.clone());
                                        app.settings.effects.push(e);
                                        app.eff_sel = app.settings.effects.len() - 1;
                                        app.param_sel = 0;
                                        push(client, app);
                                    }
                                }
                                Entry::Au(it) => {
                                    let req = Request::AddAudioUnit { subtype: it.subtype, manufacturer: it.manufacturer };
                                    if let Some(r) = report(app, client.call(&req))
                                        && let Some(st) = r.settings
                                    {
                                        app.undo.push(app.settings.clone());
                                        adopt(app, st);
                                        app.eff_sel = app.settings.effects.len().saturating_sub(1);
                                        app.param_sel = 0;
                                    }
                                }
                            }
                        }
                    }
                    KeyCode::Char(c) if !ctrl && !c.is_control() => {
                        filter.push(c);
                        app.modal = Some(Modal::AddEffect { au_items, sel: 0, filter, loading });
                    }
                    _ => {}
                }
            }
        }
        Modal::QuickPreset { mut filter, mut sel, mut scope } => {
            let all = if app.preset_names.is_empty() { presets::list() } else { app.preset_names.clone() };
            let filtered: Vec<String> = all.into_iter().filter(|n| filter.is_empty() || n.to_ascii_lowercase().contains(&filter.to_ascii_lowercase())).collect();
            let ctrl = mods.contains(KeyModifiers::CONTROL);
            if code == KeyCode::Up || (ctrl && matches!(code, KeyCode::Char('p') | KeyCode::Char('k'))) {
                sel = sel.saturating_sub(1);
                app.modal = Some(Modal::QuickPreset { filter, sel, scope });
            } else if code == KeyCode::Down || (ctrl && matches!(code, KeyCode::Char('n') | KeyCode::Char('j'))) {
                sel = (sel + 1).min(filtered.len().saturating_sub(1));
                app.modal = Some(Modal::QuickPreset { filter, sel, scope });
            } else {
                match code {
                    KeyCode::Tab => {
                        scope = match scope {
                            LoadScope::All => LoadScope::EqOnly,
                            LoadScope::EqOnly => LoadScope::FxOnly,
                            LoadScope::FxOnly => LoadScope::All,
                        };
                        app.modal = Some(Modal::QuickPreset { filter, sel, scope });
                    }
                    KeyCode::Backspace => {
                        filter.pop();
                        app.modal = Some(Modal::QuickPreset { filter, sel: 0, scope });
                    }
                    KeyCode::Enter => {
                        if let Some(name) = filtered.get(sel.min(filtered.len().saturating_sub(1))).cloned() {
                            app.modal = None;
                            let r = client.call(&Request::LoadPreset { name: name.clone(), scope });
                            if let Some(r) = report(app, r) {
                                app.undo.push(app.settings.clone());
                                if let Some(s) = r.settings {
                                    adopt(app, s);
                                }
                                app.message = format!("loaded {name}");
                            }
                        }
                    }
                    KeyCode::Char(c) if !ctrl && !c.is_control() => {
                        filter.push(c);
                        app.modal = Some(Modal::QuickPreset { filter, sel: 0, scope });
                    }
                    _ => {}
                }
            }
        }
        Modal::QuickOutput { items, mut sel } => match code {
            KeyCode::Up | KeyCode::Char('k') => {
                sel = sel.saturating_sub(1);
                app.modal = Some(Modal::QuickOutput { items, sel });
            }
            KeyCode::Down | KeyCode::Char('j') => {
                sel = (sel + 1).min(items.len().saturating_sub(1));
                app.modal = Some(Modal::QuickOutput { items, sel });
            }
            KeyCode::Enter => {
                if let Some(o) = items.get(sel.min(items.len().saturating_sub(1))) {
                    app.modal = None;
                    let r = client.call(&Request::SetOutput { uid: o.uid.clone() });
                    if report(app, r).is_some() {
                        app.message = format!("output -> {}", o.name);
                    }
                }
            }
            _ => {}
        },
        Modal::BindDevice { uid, name, mut sel } => {
            let mut choices: Vec<Option<String>> = vec![None];
            let all = if app.preset_names.is_empty() { presets::list() } else { app.preset_names.clone() };
            choices.extend(all.into_iter().map(Some));
            match code {
                KeyCode::Up | KeyCode::Char('k') => {
                    sel = sel.saturating_sub(1);
                    app.modal = Some(Modal::BindDevice { uid, name, sel });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    sel = (sel + 1).min(choices.len().saturating_sub(1));
                    app.modal = Some(Modal::BindDevice { uid, name, sel });
                }
                KeyCode::Enter => {
                    if let Some(preset) = choices.get(sel.min(choices.len().saturating_sub(1))).cloned() {
                        app.modal = None;
                        if let Some(r) = report(app, client.call(&Request::SetDeviceProfile { uid, preset: preset.clone() })) {
                            app.device_profiles = r.device_profiles.unwrap_or_default();
                            app.message = match preset {
                                Some(p) => format!("bound {name} -> {p}"),
                                None => format!("unbound {name}"),
                            };
                        }
                    }
                }
                _ => {}
            }
        }
    }
    false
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
    if app.modal.is_some() {
        return handle_modal_key(app, client, code, mods);
    }

    if app.tab == Tab::Presets && app.autoeq_typing {
        return handle_autoeq_typing(app, client, code, mods);
    }

    if app.pending_g {
        app.pending_g = false;
        match code {
            KeyCode::Char('g') => jump_top(app),
            KeyCode::Char('t') => {
                app.tab = app.tab.next();
                refresh_tab_data(app, client);
            }
            KeyCode::Char('T') => {
                app.tab = app.tab.prev();
                refresh_tab_data(app, client);
            }
            _ => app.message = "cancelled g".into(),
        }
        return false;
    }

    if mods.contains(KeyModifiers::CONTROL) && matches!(code, KeyCode::Char('c') | KeyCode::Char('q')) {
        return true;
    }
    if code == KeyCode::Esc {
        if app.settings.solo_band.take().is_some() {
            push(client, app);
            app.message = "solo cleared".into();
        }
        return false;
    }

    if mods.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('r') => {
                if let Some(next) = app.undo.redo(app.settings.clone()) {
                    app.settings = next;
                    push(client, app);
                    app.message = "redo".into();
                } else {
                    app.message = "nothing to redo".into();
                }
                return false;
            }
            KeyCode::Char('l') => {
                app.peaks.clear_clip();
                return false;
            }
            KeyCode::Char('d') => {
                match app.tab {
                    Tab::Eq if !app.settings.bands.is_empty() => {
                        let sel = app.selected.min(app.settings.bands.len() - 1);
                        app.undo.push_coalesced(app.settings.clone(), "gain");
                        app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 3.0).clamp(-24.0, 24.0);
                        push(client, app);
                    }
                    Tab::Effects => {
                        app.eff_sel = (app.eff_sel + 5).min(app.settings.effects.len().saturating_sub(1));
                        app.param_sel = 0;
                    }
                    Tab::Apps => app.app_sel = (app.app_sel + 5).min(app.apps.len().saturating_sub(1)),
                    Tab::Presets => match app.preset_focus {
                        PresetFocus::Presets => app.preset_sel = (app.preset_sel + 5).min(app.preset_names.len().saturating_sub(1)),
                        PresetFocus::AutoEq => app.autoeq_sel = (app.autoeq_sel + 5).min(app.autoeq_hits.len().saturating_sub(1)),
                    },
                    Tab::Outputs => app.out_sel = (app.out_sel + 5).min(app.outputs.len().saturating_sub(1)),
                    Tab::Eq => {}
                }
                return false;
            }
            KeyCode::Char('u') => {
                match app.tab {
                    Tab::Eq if !app.settings.bands.is_empty() => {
                        let sel = app.selected.min(app.settings.bands.len() - 1);
                        app.undo.push_coalesced(app.settings.clone(), "gain");
                        app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 3.0).clamp(-24.0, 24.0);
                        push(client, app);
                    }
                    Tab::Effects => {
                        app.eff_sel = app.eff_sel.saturating_sub(5);
                        app.param_sel = 0;
                    }
                    Tab::Apps => app.app_sel = app.app_sel.saturating_sub(5),
                    Tab::Presets => match app.preset_focus {
                        PresetFocus::Presets => app.preset_sel = app.preset_sel.saturating_sub(5),
                        PresetFocus::AutoEq => app.autoeq_sel = app.autoeq_sel.saturating_sub(5),
                    },
                    Tab::Outputs => app.out_sel = app.out_sel.saturating_sub(5),
                    Tab::Eq => {}
                }
                return false;
            }
            _ => {}
        }
    }

    match code {
        KeyCode::Tab => {
            app.tab = app.tab.next();
            refresh_tab_data(app, client);
            return false;
        }
        KeyCode::BackTab => {
            app.tab = app.tab.prev();
            refresh_tab_data(app, client);
            return false;
        }
        KeyCode::Char(c @ '1'..='5') => {
            app.tab = Tab::ALL[(c as usize) - ('1' as usize)];
            refresh_tab_data(app, client);
            return false;
        }
        _ => {}
    }

    match code {
        KeyCode::Char('?') => {
            app.modal = Some(Modal::Help);
            return false;
        }
        KeyCode::Char(':') => {
            app.cmd_sel = None;
            app.modal = Some(Modal::Command(String::new()));
            return false;
        }
        KeyCode::Char('g') => {
            app.pending_g = true;
            app.message = "g… (gg top · gt/gT tab)".into();
            return false;
        }
        KeyCode::Char('G') => {
            jump_bottom(app);
            return false;
        }
        KeyCode::Char('b') => {
            app.undo.push(app.settings.clone());
            app.settings.bypass = !app.settings.bypass;
            push(client, app);
            return false;
        }
        KeyCode::Char('A') => {
            let other = app.ab_other.take().unwrap_or_else(|| app.settings.clone());
            app.ab_other = Some(app.settings.clone());
            app.settings = other;
            app.ab_is_b = !app.ab_is_b;
            push(client, app);
            app.message = format!("switched to slot [{}]", if app.ab_is_b { "B" } else { "A" });
            return false;
        }
        KeyCode::Char('C') => {
            app.ab_other = Some(app.settings.clone());
            app.message = format!("copied to slot [{}]", if app.ab_is_b { "A" } else { "B" });
            return false;
        }
        KeyCode::Char('u') => {
            if let Some(prev) = app.undo.undo(app.settings.clone()) {
                app.settings = prev;
                push(client, app);
                app.message = "undo".into();
            } else {
                app.message = "nothing to undo".into();
            }
            return false;
        }
        KeyCode::Char('T') => {
            let next_kind = app.theme.kind.next();
            app.theme = crate::tui::theme::Theme::from_kind(next_kind);
            save_theme(next_kind);
            app.message = format!("theme: {}", next_kind.name());
            return false;
        }
        KeyCode::Char('z') => {
            app.db_range = match app.db_range as u32 {
                6 => 12.0,
                12 => 18.0,
                18 => 24.0,
                _ => 6.0,
            };
            return false;
        }
        KeyCode::Char('w') => {
            app.spectrum_mode = app.spectrum_mode.next();
            return false;
        }
        KeyCode::Char('s') => {
            app.modal = Some(Modal::SavePreset(String::new()));
            return false;
        }
        KeyCode::Char('p') => {
            if let Ok(r) = client.call(&Request::ListPresets)
                && let Some(list) = r.presets
            {
                app.preset_names = list;
            }
            let scope = if app.lock_fx { LoadScope::EqOnly } else { LoadScope::All };
            app.modal = Some(Modal::QuickPreset { filter: String::new(), sel: 0, scope });
            return false;
        }
        KeyCode::Char('o') => {
            if let Some(r) = report(app, client.call(&Request::ListOutputs)) {
                let items: Vec<OutputItem> = r.outputs.unwrap_or_default();
                let sel = items.iter().position(|o| o.is_default).unwrap_or(0);
                app.outputs = items.clone();
                app.modal = Some(Modal::QuickOutput { items, sel });
            }
            return false;
        }
        KeyCode::Char('P') => {
            start_edit(app, EditKind::Preamp);
            return false;
        }
        KeyCode::Char('+') | KeyCode::Char('=') => {
            app.undo.push_coalesced(app.settings.clone(), "preamp");
            app.settings.auto_preamp = false;
            app.settings.preamp_db = (app.settings.preamp_db + 0.5).clamp(-24.0, 24.0);
            push(client, app);
            return false;
        }
        KeyCode::Char('-') => {
            app.undo.push_coalesced(app.settings.clone(), "preamp");
            app.settings.auto_preamp = false;
            app.settings.preamp_db = (app.settings.preamp_db - 0.5).clamp(-24.0, 24.0);
            push(client, app);
            return false;
        }
        KeyCode::Char('x') => {
            app.undo.push(app.settings.clone());
            app.settings.auto_preamp = !app.settings.auto_preamp;
            push(client, app);
            return false;
        }
        KeyCode::Char('M') => {
            start_edit(app, EditKind::Limiter);
            return false;
        }
        KeyCode::Char('(') => {
            app.undo.push_coalesced(app.settings.clone(), "limiter");
            app.settings.limiter_ceiling_db = (app.settings.limiter_ceiling_db - 0.5).clamp(-12.0, 6.0);
            push(client, app);
            return false;
        }
        KeyCode::Char(')') => {
            app.undo.push_coalesced(app.settings.clone(), "limiter");
            app.settings.limiter_ceiling_db = (app.settings.limiter_ceiling_db + 0.5).clamp(-12.0, 6.0);
            push(client, app);
            return false;
        }
        KeyCode::Char('>') | KeyCode::Char('.') => {
            app.undo.push_coalesced(app.settings.clone(), "balance");
            app.settings.balance = (app.settings.balance + 0.05).clamp(-1.0, 1.0);
            push(client, app);
            return false;
        }
        KeyCode::Char('<') | KeyCode::Char(',') => {
            app.undo.push_coalesced(app.settings.clone(), "balance");
            app.settings.balance = (app.settings.balance - 0.05).clamp(-1.0, 1.0);
            push(client, app);
            return false;
        }
        _ => {}
    }

    match app.tab {
        Tab::Eq => handle_eq_key(app, client, code),
        Tab::Effects => handle_effects_tab_key(app, client, code),
        Tab::Apps => handle_apps_tab_key(app, client, code),
        Tab::Presets => handle_presets_tab_key(app, client, code),
        Tab::Outputs => handle_outputs_tab_key(app, client, code),
    }
    false
}

pub fn refresh_tab_data(app: &mut App, client: &mut impl Api) {
    match app.tab {
        Tab::Apps => {
            if let Ok(r) = client.call(&Request::ListApps)
                && let Some(list) = r.apps
            {
                app.apps = list;
                app.app_sel = app.app_sel.min(app.apps.len().saturating_sub(1));
            }
        }
        Tab::Presets => {
            if let Ok(r) = client.call(&Request::ListPresets)
                && let Some(list) = r.presets
            {
                app.preset_names = list;
                app.preset_sel = app.preset_sel.min(app.preset_names.len().saturating_sub(1));
            }
        }
        Tab::Outputs => {
            if let Ok(r) = client.call(&Request::ListOutputs)
                && let Some(list) = r.outputs
            {
                app.outputs = list;
                app.out_sel = app.out_sel.min(app.outputs.len().saturating_sub(1));
            }
            if let Ok(r) = client.call(&Request::ListDeviceProfiles)
                && let Some(map) = r.device_profiles
            {
                app.device_profiles = map;
            }
        }
        _ => {}
    }
}

fn handle_eq_key(app: &mut App, client: &mut impl Api, code: KeyCode) {
    let n = app.settings.bands.len();
    let sel = app.selected.min(n.saturating_sub(1));
    let graphic = app.eq_view == EqViewMode::Graphic;
    let mut changed = true;
    match code {
        KeyCode::Enter if n > 0 => {
            start_edit(app, EditKind::Gain);
            changed = false;
        }
        KeyCode::Char('E') if n > 0 => {
            start_edit(app, EditKind::Freq);
            changed = false;
        }
        KeyCode::Char('v') => {
            app.eq_view = if graphic { EqViewMode::Parametric } else { EqViewMode::Graphic };
            changed = false;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if graphic && n > 0 {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 0.5).clamp(-24.0, 24.0);
            } else {
                app.selected = sel.saturating_sub(1);
                changed = false;
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if graphic && n > 0 {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 0.5).clamp(-24.0, 24.0);
            } else {
                app.selected = (sel + 1).min(n.saturating_sub(1));
                changed = false;
            }
        }
        KeyCode::Right | KeyCode::Char('l') if n > 0 => {
            if graphic {
                app.selected = (sel + 1).min(n.saturating_sub(1));
                changed = false;
            } else {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 0.5).clamp(-24.0, 24.0);
            }
        }
        KeyCode::Left | KeyCode::Char('h') if n > 0 => {
            if graphic {
                app.selected = sel.saturating_sub(1);
                changed = false;
            } else {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 0.5).clamp(-24.0, 24.0);
            }
        }
        KeyCode::PageUp if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "gain");
            app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 3.0).clamp(-24.0, 24.0);
        }
        KeyCode::PageDown if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "gain");
            app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 3.0).clamp(-24.0, 24.0);
        }
        KeyCode::Char('0') if n > 0 => {
            app.undo.push(app.settings.clone());
            app.settings.bands[sel].gain_db = 0.0;
        }
        KeyCode::Char('H') if n > 0 => {
            if graphic {
                app.selected = sel.saturating_sub(3);
                changed = false;
            } else {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 2.0).clamp(-24.0, 24.0);
            }
        }
        KeyCode::Char('L') if n > 0 => {
            if graphic {
                app.selected = (sel + 3).min(n.saturating_sub(1));
                changed = false;
            } else {
                app.undo.push_coalesced(app.settings.clone(), "gain");
                app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 2.0).clamp(-24.0, 24.0);
            }
        }
        KeyCode::Char('K') if graphic && n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "gain");
            app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db + 2.0).clamp(-24.0, 24.0);
        }
        KeyCode::Char('J') if graphic && n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "gain");
            app.settings.bands[sel].gain_db = (app.settings.bands[sel].gain_db - 2.0).clamp(-24.0, 24.0);
        }
        KeyCode::Char('y') if n > 0 => {
            if confirm_armed(app, 'y', &format!("yank band {}", sel + 1)) {
                app.yanked_band = Some(app.settings.bands[sel]);
                app.message = format!("yanked band #{}", sel + 1);
            }
            changed = false;
        }
        KeyCode::Char('Y') if n < eqx_dsp::MAX_BANDS => {
            if let Some(b) = app.yanked_band {
                app.undo.push(app.settings.clone());
                let pos = if n == 0 { 0 } else { (sel + 1).min(n) };
                app.settings.bands.insert(pos, b);
                app.selected = pos;
                app.message = "pasted band".into();
            } else {
                app.message = "nothing yanked (press yy on a band first)".into();
                changed = false;
            }
        }
        KeyCode::Char('f') if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "freq");
            app.settings.bands[sel].freq = (app.settings.bands[sel].freq * 1.06).clamp(20.0, 20_000.0);
        }
        KeyCode::Char('F') if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "freq");
            app.settings.bands[sel].freq = (app.settings.bands[sel].freq / 1.06).clamp(20.0, 20_000.0);
        }
        KeyCode::Char('q') if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "q");
            app.settings.bands[sel].q = (app.settings.bands[sel].q * 1.1).clamp(0.1, 18.0);
        }
        KeyCode::Char('Q') if n > 0 => {
            app.undo.push_coalesced(app.settings.clone(), "q");
            app.settings.bands[sel].q = (app.settings.bands[sel].q / 1.1).clamp(0.1, 18.0);
        }
        KeyCode::Char('t') if n > 0 => {
            app.undo.push(app.settings.clone());
            let b = &mut app.settings.bands[sel];
            let i = TYPES.iter().position(|t| *t == b.kind).unwrap_or(0);
            b.kind = TYPES[(i + 1) % TYPES.len()];
        }
        KeyCode::Char('c') if n > 0 => {
            app.undo.push(app.settings.clone());
            let b = &mut app.settings.bands[sel];
            let i = CHANNELS.iter().position(|c| *c == b.channel).unwrap_or(0);
            b.channel = CHANNELS[(i + 1) % CHANNELS.len()];
        }
        KeyCode::Char(' ') if n > 0 => {
            app.undo.push(app.settings.clone());
            app.settings.bands[sel].enabled = !app.settings.bands[sel].enabled;
        }
        KeyCode::Char('S') if n > 0 => {
            app.settings.solo_band = if app.settings.solo_band == Some(sel) { None } else { Some(sel) };
        }
        KeyCode::Char('a') if n < eqx_dsp::MAX_BANDS => {
            app.undo.push(app.settings.clone());
            app.settings.bands.push(BandParams::new(FilterType::Peak, 1000.0, 0.0, 1.0));
            app.selected = app.settings.bands.len() - 1;
        }
        KeyCode::Char('d') if n > 0 => {
            if confirm_armed(app, 'd', &format!("delete band {}", sel + 1)) {
                app.undo.push(app.settings.clone());
                app.settings.bands.remove(sel);
                app.selected = sel.saturating_sub(1);
                app.settings.solo_band = None;
            } else {
                changed = false;
            }
        }
        KeyCode::Char('R') => {
            if confirm_armed(app, 'R', "reset ALL settings (bands, effects, preamp) to flat") {
                app.undo.push(app.settings.clone());
                app.settings = presets::graphic_10_flat();
            } else {
                changed = false;
            }
        }
        KeyCode::Char('n') | KeyCode::Char('N') => {
            if let Some(r) = report(app, client.call(&Request::ListPresets)) {
                let list = r.presets.unwrap_or_default();
                if !list.is_empty() {
                    app.preset_names = list;
                    let len = app.preset_names.len();
                    app.preset_sel = if code == KeyCode::Char('n') { (app.preset_sel + 1) % len } else { (app.preset_sel + len - 1) % len };
                    let name = app.preset_names[app.preset_sel].clone();
                    let scope = if app.lock_fx { LoadScope::EqOnly } else { LoadScope::All };
                    if let Some(lr) = report(app, client.call(&Request::LoadPreset { name: name.clone(), scope })) {
                        app.undo.push(app.settings.clone());
                        if let Some(s) = lr.settings {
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
}

pub fn handle_effects_key(app: &mut App, code: KeyCode) -> bool {
    let n = app.settings.effects.len();
    let sel = app.eff_sel.min(n.saturating_sub(1));
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            app.eff_sel = sel.saturating_sub(1);
            app.param_sel = 0;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.eff_sel = (sel + 1).min(n.saturating_sub(1));
            app.param_sel = 0;
        }
        KeyCode::Char('[') | KeyCode::Char('K') => app.param_sel = app.param_sel.min(max_param(app, sel)).saturating_sub(1),
        KeyCode::Char(']') | KeyCode::Char('J') => app.param_sel = (app.param_sel + 1).min(max_param(app, sel)),
        KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') | KeyCode::Char('H') | KeyCode::Char('L') if n > 0 => {
            let e = &mut app.settings.effects[sel];
            let params = e.params();
            if params.is_empty() {
                app.message = "this effect has no adjustable parameters".into();
                return false;
            }
            let idx = app.param_sel.min(params.len() - 1);
            let dir = match code {
                KeyCode::Right | KeyCode::Char('l') => 1.0,
                KeyCode::Char('L') => 5.0,
                KeyCode::Char('H') => -5.0,
                _ => -1.0,
            };
            let step = params[idx].step * dir;
            e.set_param(idx, params[idx].value + step);
            return true;
        }
        KeyCode::Char('y') if n > 0 => {
            if confirm_armed(app, 'y', &format!("yank {}", app.settings.effects[sel].name())) {
                app.yanked_effect = Some(app.settings.effects[sel].clone());
                app.message = format!("yanked {}", app.settings.effects[sel].name());
            }
            return false;
        }
        KeyCode::Char('Y') if n < eqx_dsp::MAX_EFFECTS => {
            if let Some(ef) = app.yanked_effect.clone() {
                let pos = if n == 0 { 0 } else { (sel + 1).min(n) };
                app.settings.effects.insert(pos, ef);
                app.eff_sel = pos;
                app.param_sel = 0;
                app.message = "pasted effect".into();
                return true;
            }
            app.message = "nothing yanked (press yy on an effect first)".into();
            return false;
        }
        KeyCode::Char(' ') if n > 0 => {
            let e = &mut app.settings.effects[sel];
            e.set_enabled(!e.enabled());
            return true;
        }
        KeyCode::Char('e') if n > 0 => {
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
        _ => {}
    }
    false
}

fn handle_effects_tab_key(app: &mut App, client: &mut impl Api, code: KeyCode) {
    if code == KeyCode::Enter && app.settings.effects.get(app.eff_sel).is_some_and(|e| !e.params().is_empty()) {
        start_edit(app, EditKind::Param);
        return;
    }
    if matches!(code, KeyCode::Char('a') | KeyCode::Char('/')) {
        if let Some(tx) = &app.async_tx {
            app.modal = Some(Modal::AddEffect { au_items: Vec::new(), sel: 0, filter: String::new(), loading: true });
            let _ = tx.send(AsyncReq::ListAudioUnits);
        } else {
            let items = client.call_slow(&Request::ListAudioUnits).ok().and_then(|r| r.audio_units).unwrap_or_default();
            app.modal = Some(Modal::AddEffect { au_items: items, sel: 0, filter: String::new(), loading: false });
        }
        return;
    }
    let snapshot = app.settings.clone();
    if handle_effects_key(app, code) {
        app.undo.push_coalesced(snapshot, "fx");
        push(client, app);
    }
}

pub fn handle_apps_key(app: &mut App, code: KeyCode) -> Option<Request> {
    let n = app.apps.len();
    if n == 0 {
        return None;
    }
    let sel = app.app_sel.min(n - 1);
    let a = app.apps[sel].clone();
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            app.app_sel = sel.saturating_sub(1);
            None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.app_sel = (sel + 1).min(n - 1);
            None
        }
        KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') | KeyCode::Char('H') | KeyCode::Char('L') => {
            let delta = match code {
                KeyCode::Right | KeyCode::Char('l') => 0.05,
                KeyCode::Char('L') => 0.20,
                KeyCode::Char('H') => -0.20,
                _ => -0.05,
            };
            let g = (a.gain + delta).clamp(0.0, 2.0);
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
            if confirm_armed(app, 'd', &format!("clear volume override for {}", a.key)) {
                app.apps[sel].controlled = false;
                app.apps[sel].gain = 1.0;
                Some(Request::ClearApp { key: a.key })
            } else {
                None
            }
        }
        _ => None,
    }
}

fn handle_apps_tab_key(app: &mut App, client: &mut impl Api, code: KeyCode) {
    if code == KeyCode::Enter && !app.apps.is_empty() {
        start_edit(app, EditKind::Vol);
        return;
    }
    if let Some(req) = handle_apps_key(app, code) {
        let r = client.call(&req);
        report(app, r);
    }
}

fn handle_autoeq_typing(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) -> bool {
    if is_cancel(code, mods) {
        app.autoeq_typing = false;
        return false;
    }
    match code {
        KeyCode::Backspace => {
            app.autoeq_query.pop();
        }
        KeyCode::Enter => {
            app.autoeq_typing = false;
            let q = app.autoeq_query.clone();
            if let Some(tx) = &app.async_tx {
                app.message = "Searching AutoEq…".into();
                let _ = tx.send(AsyncReq::AutoEqSearch(q));
            } else if let Some(r) = report(app, client.call_slow(&Request::AutoEqSearch { query: q })) {
                app.autoeq_hits = r.autoeq_hits.unwrap_or_default();
                app.autoeq_sel = 0;
                if app.autoeq_hits.is_empty() {
                    app.message = "no matching AutoEq profiles".into();
                }
            }
        }
        KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) && !c.is_control() && app.autoeq_query.len() < 64 => {
            app.autoeq_query.push(c);
        }
        _ => {}
    }
    false
}

fn handle_presets_tab_key(app: &mut App, client: &mut impl Api, code: KeyCode) {
    match code {
        KeyCode::Left | KeyCode::Char('h') => app.preset_focus = PresetFocus::Presets,
        KeyCode::Right | KeyCode::Char('l') => app.preset_focus = PresetFocus::AutoEq,
        KeyCode::Char('/') => match app.preset_focus {
            PresetFocus::Presets => {
                if let Ok(r) = client.call(&Request::ListPresets)
                    && let Some(list) = r.presets
                {
                    app.preset_names = list;
                }
                let scope = if app.lock_fx { LoadScope::EqOnly } else { LoadScope::All };
                app.modal = Some(Modal::QuickPreset { filter: String::new(), sel: 0, scope });
            }
            PresetFocus::AutoEq => {
                app.autoeq_typing = true;
            }
        },
        KeyCode::Up | KeyCode::Char('k') => match app.preset_focus {
            PresetFocus::Presets => app.preset_sel = app.preset_sel.saturating_sub(1),
            PresetFocus::AutoEq => app.autoeq_sel = app.autoeq_sel.saturating_sub(1),
        },
        KeyCode::Down | KeyCode::Char('j') => match app.preset_focus {
            PresetFocus::Presets => app.preset_sel = (app.preset_sel + 1).min(app.preset_names.len().saturating_sub(1)),
            PresetFocus::AutoEq => app.autoeq_sel = (app.autoeq_sel + 1).min(app.autoeq_hits.len().saturating_sub(1)),
        },
        KeyCode::Char('L') if app.preset_focus == PresetFocus::Presets => {
            app.lock_fx = !app.lock_fx;
            app.message = if app.lock_fx { "FX locked: presets only replace EQ".into() } else { "FX unlocked: presets replace EQ + FX".into() };
        }
        KeyCode::Enter | KeyCode::Char('e') | KeyCode::Char('f') => match app.preset_focus {
            PresetFocus::Presets => {
                let scope = match code {
                    KeyCode::Char('e') => LoadScope::EqOnly,
                    KeyCode::Char('f') => LoadScope::FxOnly,
                    _ if app.lock_fx => LoadScope::EqOnly,
                    _ => LoadScope::All,
                };
                if let Some(name) = app.preset_names.get(app.preset_sel).cloned()
                    && let Some(r) = report(app, client.call(&Request::LoadPreset { name: name.clone(), scope }))
                {
                    app.undo.push(app.settings.clone());
                    if let Some(s) = r.settings {
                        adopt(app, s);
                    }
                    app.message = format!("loaded {name} ({scope:?})");
                }
            }
            PresetFocus::AutoEq if code == KeyCode::Enter => {
                if let Some(hit) = app.autoeq_hits.get(app.autoeq_sel).cloned() {
                    if let Some(tx) = &app.async_tx {
                        app.message = format!("Applying {}…", hit.name);
                        let _ = tx.send(AsyncReq::AutoEqApply { path: hit.path, name: hit.name });
                    } else if let Some(r) = report(app, client.call_slow(&Request::AutoEqApply { path: hit.path, name: hit.name.clone() })) {
                        app.undo.push(app.settings.clone());
                        if let Some(s) = r.settings {
                            adopt(app, s);
                        }
                        app.message = format!("applied AutoEq: {}", hit.name);
                    }
                }
            }
            PresetFocus::AutoEq => {}
        },
        KeyCode::Char('d') if app.preset_focus == PresetFocus::Presets => {
            if let Some(name) = app.preset_names.get(app.preset_sel).cloned()
                && confirm_armed(app, 'd', &format!("delete preset {name}"))
                && report(app, client.call(&Request::DeletePreset { name: name.clone() })).is_some()
            {
                app.message = format!("deleted {name}");
                refresh_tab_data(app, client);
            }
        }
        _ => {}
    }
}

fn handle_outputs_tab_key(app: &mut App, client: &mut impl Api, code: KeyCode) {
    match code {
        KeyCode::Up | KeyCode::Char('k') => app.out_sel = app.out_sel.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => app.out_sel = (app.out_sel + 1).min(app.outputs.len().saturating_sub(1)),
        KeyCode::Enter => {
            if let Some(o) = app.outputs.get(app.out_sel).cloned()
                && report(app, client.call(&Request::SetOutput { uid: o.uid })).is_some()
            {
                app.message = format!("switched output -> {}", o.name);
                refresh_tab_data(app, client);
            }
        }
        KeyCode::Char('a') => {
            if let Some(o) = app.outputs.get(app.out_sel).cloned() {
                if let Ok(r) = client.call(&Request::ListPresets)
                    && let Some(list) = r.presets
                {
                    app.preset_names = list;
                }
                let sel = app
                    .device_profiles
                    .get(&o.uid)
                    .and_then(|bound| app.preset_names.iter().position(|p| p == bound).map(|i| i + 1))
                    .unwrap_or(0);
                app.modal = Some(Modal::BindDevice { uid: o.uid, name: o.name, sel });
            }
        }
        _ => {}
    }
}

const BAND_COLS: [(u16, u16); 8] = [(0, 3), (4, 7), (8, 11), (12, 22), (23, 31), (32, 39), (40, 50), (51, 57)];

fn row_index(row: u16, rect: Rect, top: u16, offset: usize, len: usize) -> Option<usize> {
    let rel = row.checked_sub(rect.y + top)? as usize;
    let idx = rel + offset;
    (row + 1 < rect.y + rect.height && idx < len).then_some(idx)
}

fn inside(r: Rect, col: u16, row: u16) -> bool {
    r.width > 0 && r.height > 0 && col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
}

pub fn handle_mouse(app: &mut App, client: &mut impl Api, ev: MouseEvent) {
    if app.modal.is_some() {
        return;
    }
    app.message.clear();
    if matches!(ev.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_)) && app.drag.is_none() {
        return;
    }
    let h = app.hit.get();

    if ev.kind == MouseEventKind::Down(MouseButton::Left) {
        for (i, r) in h.tabs.iter().enumerate() {
            if inside(*r, ev.column, ev.row) {
                app.tab = Tab::ALL[i];
                refresh_tab_data(app, client);
                return;
            }
        }
    }

    if inside(h.canvas_inner, ev.column, ev.row) || matches!(app.drag, Some(Drag::CanvasNode { .. })) {
        let inner = h.canvas_inner;
        let norm_x = ((ev.column.saturating_sub(inner.x)) as f64 / inner.width.saturating_sub(1).max(1) as f64).clamp(0.0, 1.0);
        let norm_y = 1.0 - ((ev.row.saturating_sub(inner.y)) as f64 / inner.height.saturating_sub(1).max(1) as f64).clamp(0.0, 1.0);
        let freq = x_to_freq(norm_x).clamp(20.0, 20_000.0);
        let gain = ((norm_y * 2.0 - 1.0) * app.db_range).clamp(-24.0, 24.0);

        match ev.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let mut best: Option<(usize, f64)> = None;
                for (i, b) in app.settings.bands.iter().enumerate() {
                    let bx = crate::tui::state::freq_to_x(b.freq);
                    let by = (b.gain_db / app.db_range + 1.0) * 0.5;
                    let dist = ((bx - norm_x).powi(2) + (by - norm_y).powi(2)).sqrt();
                    if dist < 0.08 && best.map(|(_, d)| dist < d).unwrap_or(true) {
                        best = Some((i, dist));
                    }
                }
                if let Some((idx, _)) = best {
                    app.tab = Tab::Eq;
                    app.selected = idx;
                    app.undo.push(app.settings.clone());
                    app.drag = Some(Drag::CanvasNode { idx });
                } else {
                    let now = Instant::now();
                    let is_dbl = app.last_canvas_click.is_some_and(|(t, c, r)| {
                        now.duration_since(t) < Duration::from_millis(400) && c.abs_diff(ev.column) <= 2 && r.abs_diff(ev.row) <= 1
                    });
                    if is_dbl && app.settings.bands.len() < eqx_dsp::MAX_BANDS {
                        app.last_canvas_click = None;
                        app.tab = Tab::Eq;
                        app.undo.push(app.settings.clone());
                        app.settings.bands.push(BandParams::new(FilterType::Peak, freq.round(), (gain * 2.0).round() / 2.0, 1.0));
                        app.selected = app.settings.bands.len() - 1;
                        push(client, app);
                    } else {
                        app.last_canvas_click = Some((now, ev.column, ev.row));
                    }
                }
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(Drag::CanvasNode { idx }) = app.drag
                    && let Some(b) = app.settings.bands.get_mut(idx)
                {
                    b.freq = freq.round();
                    b.gain_db = (gain * 2.0).round() / 2.0;
                    push(client, app);
                }
                return;
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if matches!(app.drag, Some(Drag::CanvasNode { .. })) {
                    app.drag = None;
                    return;
                }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if app.selected < app.settings.bands.len() {
                    app.undo.push_coalesced(app.settings.clone(), "q");
                    let b = &mut app.settings.bands[app.selected];
                    if ev.kind == MouseEventKind::ScrollUp {
                        b.q = (b.q * 1.1).clamp(0.1, 18.0);
                    } else {
                        b.q = (b.q / 1.1).clamp(0.1, 18.0);
                    }
                    push(client, app);
                }
                return;
            }
            _ => {}
        }
    }

    if ev.kind == MouseEventKind::Down(MouseButton::Left) {
        if inside(h.master_preamp, ev.column, ev.row) {
            start_edit(app, EditKind::Preamp);
            return;
        }
        if inside(h.master_limiter, ev.column, ev.row) {
            start_edit(app, EditKind::Limiter);
            return;
        }
    }

    match ev.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            let code = if ev.kind == MouseEventKind::ScrollUp { KeyCode::Up } else { KeyCode::Down };
            handle_key(app, client, code, KeyModifiers::NONE);
        }
        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
            let code = if ev.kind == MouseEventKind::ScrollLeft { KeyCode::Left } else { KeyCode::Right };
            handle_key(app, client, code, KeyModifiers::NONE);
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if app.tab == Tab::Eq && app.eq_view == EqViewMode::Graphic && inside(h.graphic_area, ev.column, ev.row) {
                let n = app.settings.bands.len().min((h.graphic_area.width as usize / 5).clamp(1, 16));
                if let Some(col_w) = (h.graphic_area.width as usize).checked_div(n).map(|w| w.max(1)) {
                    let idx = ((ev.column - h.graphic_area.x) as usize / col_w).min(n - 1);
                    app.selected = idx;
                    app.undo.push(app.settings.clone());
                    app.drag = Some(Drag::GraphicFader { idx });
                }
                return;
            }
            if app.tab == Tab::Eq && inside(h.bands, ev.column, ev.row) {
                let Some(idx) = row_index(ev.row, h.bands, 2, h.bands_off, app.settings.bands.len()) else { return };
                app.selected = idx;
                let rel_x = ev.column.saturating_sub(h.bands.x + 1);
                let col = BAND_COLS.iter().position(|(a, b)| rel_x >= *a && rel_x <= *b);
                match col {
                    Some(1) => {
                        app.undo.push(app.settings.clone());
                        app.settings.bands[idx].enabled = !app.settings.bands[idx].enabled;
                        push(client, app);
                    }
                    Some(2) => {
                        app.undo.push(app.settings.clone());
                        let b = &mut app.settings.bands[idx];
                        let i = CHANNELS.iter().position(|c| *c == b.channel).unwrap_or(0);
                        b.channel = CHANNELS[(i + 1) % CHANNELS.len()];
                        push(client, app);
                    }
                    Some(3) => {
                        app.undo.push(app.settings.clone());
                        let b = &mut app.settings.bands[idx];
                        let i = TYPES.iter().position(|t| *t == b.kind).unwrap_or(0);
                        b.kind = TYPES[(i + 1) % TYPES.len()];
                        push(client, app);
                    }
                    Some(c @ (4 | 5 | 7)) => {
                        let b = &app.settings.bands[idx];
                        let (kind, start_val) = match c {
                            4 => (EditKind::Freq, b.freq),
                            5 => (EditKind::Gain, b.gain_db),
                            _ => (EditKind::Q, b.q),
                        };
                        app.drag = Some(Drag::BandCell { kind, idx, start_row: ev.row, start_val, moved: false });
                    }
                    _ => {}
                }
            } else if app.tab == Tab::Effects && inside(h.effects, ev.column, ev.row) {
                let Some(idx) = row_index(ev.row, h.effects, 1, h.effects_off, app.settings.effects.len()) else { return };
                app.eff_sel = idx;
                app.param_sel = 0;
                let rel_x = ev.column.saturating_sub(h.effects.x + 1);
                if (4..7).contains(&rel_x) {
                    app.undo.push(app.settings.clone());
                    let e = &mut app.settings.effects[idx];
                    e.set_enabled(!e.enabled());
                    push(client, app);
                }
            } else if app.tab == Tab::Apps
                && inside(h.apps, ev.column, ev.row)
                && let Some(idx) = row_index(ev.row, h.apps, 1, h.apps_off, app.apps.len())
            {
                app.app_sel = idx;
            } else if app.tab == Tab::Presets && inside(h.presets_rect, ev.column, ev.row) {
                app.preset_focus = PresetFocus::Presets;
                if let Some(idx) = row_index(ev.row, h.presets_rect, 1, h.presets_off, app.preset_names.len()) {
                    app.preset_sel = idx;
                }
            } else if app.tab == Tab::Presets && inside(h.autoeq_rect, ev.column, ev.row) {
                app.preset_focus = PresetFocus::AutoEq;
                if let Some(idx) = row_index(ev.row, h.autoeq_rect, 0, h.autoeq_off, app.autoeq_hits.len()) {
                    app.autoeq_sel = idx;
                }
            } else if app.tab == Tab::Outputs
                && inside(h.outputs_rect, ev.column, ev.row)
                && let Some(idx) = row_index(ev.row, h.outputs_rect, 1, h.outputs_off, app.outputs.len())
            {
                app.out_sel = idx;
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => match app.drag {
            Some(Drag::BandCell { kind, idx, start_row, start_val, moved }) => {
                let steps = start_row as i32 - ev.row as i32;
                if steps == 0 && !moved {
                    return;
                }
                if !moved {
                    app.undo.push(app.settings.clone());
                }
                app.drag = Some(Drag::BandCell { kind, idx, start_row, start_val, moved: true });
                let Some(b) = app.settings.bands.get_mut(idx) else { return };
                match kind {
                    EditKind::Freq => b.freq = (start_val * 1.03f64.powi(steps)).clamp(20.0, 20_000.0),
                    EditKind::Gain => b.gain_db = (start_val + 0.5 * steps as f64).clamp(-24.0, 24.0),
                    _ => b.q = (start_val * 1.05f64.powi(steps)).clamp(0.1, 18.0),
                }
                push(client, app);
            }
            Some(Drag::GraphicFader { idx }) => {
                let g_area = h.graphic_area;
                if g_area.height > 2 {
                    let norm_y = 1.0 - ((ev.row.saturating_sub(g_area.y + 1)) as f64 / g_area.height.saturating_sub(3).max(1) as f64).clamp(0.0, 1.0);
                    let gain = ((norm_y * 2.0 - 1.0) * app.db_range).clamp(-24.0, 24.0);
                    if let Some(b) = app.settings.bands.get_mut(idx) {
                        b.gain_db = (gain * 2.0).round() / 2.0;
                        push(client, app);
                    }
                }
            }
            _ => {}
        },
        MouseEventKind::Up(MouseButton::Left) => {
            if let Some(d) = app.drag.take()
                && let Drag::BandCell { kind, moved: false, .. } = d
            {
                start_edit(app, kind);
            }
        }
        _ => {}
    }
}
