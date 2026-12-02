use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use eqx_dsp::{BandParams, Correction, CorrectionAdjust, EffectSpec, EqSettings, FilterType};
use ratatui::layout::Rect;

use crate::eqmodel::PreampSlot;
use crate::{apo, autoeq, presets};
use crate::proto::{AutoEqHit, EqPreamps, EqSlots, EqType, OutputItem, PresetKind, Request, ResetScope, Response, Slot, StateEvent, Status};
use crate::tui::keymap::{self, Action, Bind, Cmd, Ctx, Key, Lookup, key_of, lookup, show_seq};
use crate::tui::state::{Api, App, AsyncReq, CHANNELS, Drag, EQ_TYPES, Edit, EditKind, EqViewMode, Modal, Snap, TYPES, Tab, x_to_freq};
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

fn adopt_resp(app: &mut App, r: &Response) {
    if let Some(s) = r.settings.clone() {
        adopt(app, s);
        if let Some(rev) = r.rev {
            app.rev = app.rev.max(rev);
        }
    }
}

pub fn push(client: &mut impl Api, app: &mut App) {
    push_with(client, app, None);
}

fn push_with(client: &mut impl Api, app: &mut App, eq: Option<serde_json::Value>) {
    app.last_edit = Instant::now();
    let mut req = Request::set(&app.settings);
    if let Request::Set { base_rev, settings, .. } = &mut req {
        *base_rev = (app.rev > 0).then_some(app.rev);
        if let (Some(serde_json::Value::Object(eq)), Some(obj)) = (eq, settings.as_object_mut()) {
            obj.extend(eq);
        }
    }
    match client.call(&req) {
        Ok(r) if r.ok => {
            if r.settings.is_some() {
                adopt_resp(app, &r);
            } else {
                app.confirmed = app.settings.clone();
            }
        }
        Ok(r) if r.code.as_deref() == Some("stale") => {
            app.settings = app.confirmed.clone();
            if let Ok(g) = client.call(&Request::Get)
                && g.ok
            {
                adopt_resp(app, &g);
            }
            app.message = "changed elsewhere meanwhile; showing the latest, try again".into();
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

/// Undo and redo restore the whole EQ model: settings, type, slots, preamps, and preset names.
fn restore(client: &mut impl Api, app: &mut App, snap: Snap) {
    app.settings = snap.settings;
    app.eq_type = snap.eq_type;
    app.eq_slots = snap.eq_slots;
    app.eq_preamps = snap.eq_preamps;
    app.eq_preset = snap.eq_preset.clone();
    app.fx_preset = snap.fx_preset.clone();
    let eq = serde_json::json!({
        "eq_type": app.eq_type,
        "eq_slots": app.eq_slots,
        "eq_preamps": app.eq_preamps,
        "eq_preset": app.eq_preset,
        "fx_preset": app.fx_preset,
    });
    push_with(client, app, Some(eq));
}

fn switch_eq(app: &mut App, client: &mut impl Api, req: Request) {
    let prev = app.snap();
    let Some(r) = report(app, client.call(&req)) else { return };
    app.undo.push(prev.clone());
    *app.eq_slots.get_mut(app.eq_type) = prev.settings.bands;
    *app.eq_preamps.get_mut(app.eq_type) = PreampSlot { preamp_db: prev.settings.preamp_db, auto_preamp: prev.settings.auto_preamp };
    app.eq_type = match req {
        Request::SetEqType { eq_type } => eq_type,
        _ => EqType::Parametric,
    };
    adopt_resp(app, &r);
    *app.eq_slots.get_mut(app.eq_type) = app.settings.bands.clone();
    *app.eq_preamps.get_mut(app.eq_type) = PreampSlot { preamp_db: app.settings.preamp_db, auto_preamp: app.settings.auto_preamp };
    if app.eq_type != prev.eq_type {
        app.eq_preset = None;
    }
    app.selected = 0;
    app.eq_view = if app.eq_type.graphic_count().is_some() { EqViewMode::Graphic } else { EqViewMode::Parametric };
    app.message = format!("EQ: {}", app.eq_type.label());
}

fn adopt_eq(app: &mut App, proto: u32, eq_type: EqType, eq_slots: Option<EqSlots>, eq_preamps: Option<EqPreamps>) {
    app.proto = proto;
    if proto > 0 {
        app.eq_type = eq_type;
        if let Some(s) = eq_slots {
            app.eq_slots = s;
        }
        if let Some(p) = eq_preamps {
            app.eq_preamps = p;
        }
    }
}

pub fn apply_state(app: &mut App, ev: StateEvent) {
    app.events_live = true;
    if ev.rev >= app.rev {
        app.rev = ev.rev;
        if !same(&ev.settings, &app.confirmed) {
            adopt(app, ev.settings);
        }
        adopt_eq(app, ev.proto, ev.eq_type, Some(ev.eq_slots), Some(ev.eq_preamps));
        app.eq_preset = ev.eq_preset.clone().or_else(|| (!ev.active_preset.is_empty()).then(|| ev.active_preset.clone()));
        app.fx_preset = ev.fx_preset.clone();
    }
    app.hold = ev.hold;
    app.compare = ev.compare;
    app.match_loudness = ev.match_loudness;
    app.compare_trim_db = ev.compare_trim_db;
    app.stored_slots = ev.stored_slots;
    app.engine = ev.engine;
    app.calls_bypass = ev.calls_bypass;
    app.calls = ev.calls;
    if let Some(st) = app.status.as_mut() {
        st.active_preset = ev.active_preset;
        st.eq_preset = ev.eq_preset;
        st.fx_preset = ev.fx_preset;
    }
    if let Some(p) = ev.eq_presets.or(ev.presets) {
        app.eq_presets = sort_eq_presets(p);
        app.preset_sel = app.preset_sel.min(app.eq_presets.len().saturating_sub(1));
    }
    if let Some(p) = ev.fx_presets {
        app.fx_presets = p;
        app.fx_preset_sel = app.fx_preset_sel.min(app.fx_presets.len().saturating_sub(1));
    }
    if let Some(c) = ev.corrections {
        app.corrections = c;
    }
    if let Some(l) = ev.library {
        app.library = l;
    }
    if let Some(d) = ev.device_profiles {
        app.device_profiles = d;
    }
    if let Some(d) = ev.device_fx_profiles {
        app.device_fx_profiles = d;
    }
    app.device_bypass = ev.device_bypass;
    app.device_off = ev.device_off;
    app.fallback_preset = ev.fallback_preset;
    app.fallback_fx_preset = ev.fallback_fx_preset;
    if let Some(v) = ev.app_volumes {
        for a in &mut app.apps {
            a.controlled = v.contains_key(&a.key);
            a.gain = v.get(&a.key).copied().unwrap_or(1.0);
        }
    }
}

pub fn apply_status(app: &mut App, st: Status) {
    if st.sample_rate > 0.0 {
        app.sample_rate = st.sample_rate;
    }
    app.peaks.update(&st);
    if st.rev >= app.rev {
        adopt_eq(app, st.proto, st.eq_type, st.eq_slots.clone(), st.eq_preamps.clone());
        app.eq_preset = st.eq_preset.clone().or_else(|| (!st.active_preset.is_empty()).then(|| st.active_preset.clone()));
        app.fx_preset = st.fx_preset.clone();
    } else {
        app.proto = st.proto;
    }
    app.hold = st.hold;
    app.compare = st.compare;
    app.engine = st.engine.clone();
    app.calls_bypass = st.calls_bypass;
    app.calls = st.calls.clone();
    app.device_bypass = st.device_bypass;
    app.status = Some(st);
}

pub fn disconnected(app: &mut App) {
    app.status = None;
    app.events_live = false;
    app.rev = 0;
}

pub fn refresh(client: &mut impl Api, app: &mut App) {
    if app.events_live || app.modal.is_some() || app.last_edit.elapsed() < Duration::from_millis(800) {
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
            app.undo.push(app.snap());
            let Some(b) = app.settings.bands.get_mut(sel) else { return };
            match kind {
                EditKind::Freq => b.freq = value.clamp(20.0, 20_000.0),
                EditKind::Gain => b.gain_db = value.clamp(-24.0, 24.0),
                _ => b.q = value.clamp(0.1, 18.0),
            }
            push(client, app);
        }
        EditKind::Param => {
            app.undo.push(app.snap());
            let esel = app.eff_sel.min(app.settings.effects.len().saturating_sub(1));
            let idx = app.param_sel.min(max_param(app, esel));
            if let Some(e) = app.settings.effects.get_mut(esel) {
                e.set_param(idx, value);
                push(client, app);
            }
        }
        EditKind::Preamp => {
            app.undo.push(app.snap());
            app.settings.auto_preamp = false;
            app.settings.preamp_db = value.clamp(-24.0, 24.0);
            push(client, app);
        }
        EditKind::Limiter => {
            app.undo.push(app.snap());
            app.settings.limiter_ceiling_db = value.clamp(-12.0, 6.0);
            push(client, app);
        }
        EditKind::Vol => {
            let asel = app.app_sel.min(app.apps.len().saturating_sub(1));
            set_app_gain(app, client, asel, (value / 100.0).clamp(0.0, 2.0));
        }
    }
}

pub const BAND_FIELDS: [EditKind; 3] = [EditKind::Freq, EditKind::Gain, EditKind::Q];

pub fn tab_chain(app: &App) -> Vec<Ctx> {
    match app.tab {
        Tab::Eq if app.eq_view == EqViewMode::Graphic => vec![Ctx::Graphic, Ctx::Eq, Ctx::Global],
        Tab::Eq => vec![Ctx::Eq, Ctx::Global],
        Tab::Effects => vec![Ctx::Effects, Ctx::Global],
        Tab::Apps => vec![Ctx::Apps, Ctx::Global],
        Tab::Presets => vec![Ctx::Presets, Ctx::Global],
        Tab::Outputs => vec![Ctx::Outputs, Ctx::Global],
    }
}

pub fn chain(app: &App) -> Vec<Ctx> {
    match app.modal {
        Some(Modal::Help) => vec![Ctx::Help],
        Some(_) => vec![Ctx::Prompt],
        None => tab_chain(app),
    }
}

pub fn help_chain(app: &App) -> Vec<Ctx> {
    let mut c = tab_chain(app);
    c.push(Ctx::Prompt);
    c
}

pub fn handle_key(app: &mut App, client: &mut impl Api, code: KeyCode, mods: KeyModifiers) -> bool {
    app.message.clear();
    let Some(k) = key_of(code, mods) else { return false };
    if k.code == KeyCode::Esc && !app.pending.is_empty() {
        app.pending.clear();
        return false;
    }
    let mut seq = std::mem::take(&mut app.pending);
    seq.push(k);
    match lookup(&chain(app), &seq) {
        Lookup::Run(bind) => run(app, client, bind.action, "", k),
        Lookup::Prefix(binds) => {
            let shown: Vec<String> = binds
                .iter()
                .filter_map(|b| {
                    let alt = b.keys.iter().find(|s| keymap::parse_seq(s).is_some_and(|p| p.starts_with(&seq)))?;
                    Some(format!("{} {}", show_seq(alt), b.label))
                })
                .collect();
            app.message = shown.join(" · ");
            app.pending = seq;
            false
        }
        Lookup::None => {
            if seq.len() > 1 {
                app.message = "no such key sequence".into();
            } else if app.modal.is_some() {
                type_key(app, k);
            }
            false
        }
    }
}

fn type_key(app: &mut App, k: Key) {
    let ch = match k.code {
        KeyCode::Char(c) if !k.ctrl && !c.is_control() => Some(c),
        KeyCode::Backspace => None,
        _ => return,
    };
    let any: fn(char) -> bool = |_| true;
    let is_cmd = matches!(app.modal, Some(Modal::Command(_)));
    let Some(modal) = app.modal.as_mut() else { return };
    if let Modal::EqTypePicker { sel } = modal {
        match ch {
            Some('j') => *sel = (*sel + 1).min(EQ_TYPES.len().saturating_sub(1)),
            Some('k') => *sel = sel.saturating_sub(1),
            Some('q') => app.modal = None,
            _ => {}
        }
        return;
    }
    let (buf, max, ok): (&mut String, usize, fn(char) -> bool) = match modal {
        Modal::Help | Modal::EqTypePicker { .. } => return,
        Modal::SavePreset { buf, .. } => (buf, 64, |c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-')),
        Modal::Command(b) => (b, 96, any),
        Modal::Edit(e) => (&mut e.buf, 16, |c| c.is_ascii_digit() || ".-+kKhHzZdbB%".contains(c)),
        Modal::AddEffect { filter, sel, .. }
        | Modal::QuickPreset { filter, sel, .. }
        | Modal::QuickOutput { filter, sel, .. }
        | Modal::BindDevice { filter, sel, .. }
        | Modal::Library { filter, sel } => {
            *sel = 0;
            (filter, 64, any)
        }
        Modal::Import(b) => (b, 512, any),
        Modal::AutoEq { query, sel } => {
            *sel = 0;
            (query, 64, any)
        }
    };
    match ch {
        None => {
            buf.pop();
        }
        Some(c) if ok(c) && buf.len() < max => buf.push(c),
        Some(_) => {}
    }
    if is_cmd {
        app.cmd_sel = None;
    }
}

fn run(app: &mut App, client: &mut impl Api, action: Action, arg: &str, key: Key) -> bool {
    if let Some(modal) = app.modal.clone() {
        return run_modal(app, client, modal, action);
    }
    match action {
        Action::Quit => return true,
        Action::NextTab | Action::PrevTab | Action::GoTab => {
            app.tab = match (action, key.code) {
                (Action::NextTab, _) => app.tab.next(),
                (Action::PrevTab, _) => app.tab.prev(),
                (_, KeyCode::Char(c @ '1'..='5')) => Tab::ALL[(c as usize) - ('1' as usize)],
                _ => app.tab,
            };
            refresh_tab_data(app, client);
        }
        Action::Top => move_sel(app, isize::MIN / 2),
        Action::Bottom => move_sel(app, isize::MAX / 2),
        Action::PageDown => move_sel(app, page(app)),
        Action::PageUp => move_sel(app, -page(app)),
        Action::Next => move_sel(app, 1),
        Action::Prev => move_sel(app, -1),
        Action::NextFar => move_sel(app, 3),
        Action::PrevFar => move_sel(app, -3),
        Action::Help => {
            app.help_scroll = 0;
            app.modal = Some(Modal::Help);
        }
        Action::Palette => {
            app.cmd_sel = None;
            app.modal = Some(Modal::Command(String::new()));
        }
        Action::ClearSolo => {
            if app.settings.solo_band.take().is_some() {
                push(client, app);
                app.message = "solo cleared".into();
            }
        }
        Action::Bypass | Action::On | Action::Off => {
            app.undo.push(app.snap());
            app.settings.bypass = match action {
                Action::On => false,
                Action::Off => true,
                _ => !app.settings.bypass,
            };
            push(client, app);
            app.message = if app.settings.bypass { "eqx off".into() } else { "eqx on".into() };
        }
        Action::Flat => {
            let scope = match arg.to_ascii_lowercase().as_str() {
                "" | "all" => ResetScope::All,
                "eq" => ResetScope::Eq,
                "fx" | "effects" => ResetScope::Effects,
                _ => {
                    app.message = "usage: :flat [eq|fx|all]".into();
                    return false;
                }
            };
            let prev = app.snap();
            if let Some(r) = report(app, client.call(&Request::Reset { scope })) {
                app.undo.push(prev);
                adopt_resp(app, &r);
                app.selected = 0;
                app.message = match scope {
                    ResetScope::Eq => format!("{} reset", app.eq_type_label()),
                    ResetScope::Effects => "effects cleared".into(),
                    ResetScope::All => format!("reset ({} back to its default)", app.eq_type_label()),
                };
            }
        }
        Action::Undo => match app.undo.undo(app.snap()) {
            Some(prev) => {
                restore(client, app, prev);
                app.message = "undo".into();
            }
            None => app.message = "nothing to undo".into(),
        },
        Action::Redo => match app.undo.redo(app.snap()) {
            Some(next) => {
                restore(client, app, next);
                app.message = "redo".into();
            }
            None => app.message = "nothing to redo".into(),
        },
        Action::EqType => {
            if arg.trim().is_empty() {
                let sel = EQ_TYPES.iter().position(|&t| t == app.eq_type).unwrap_or(0);
                app.modal = Some(Modal::EqTypePicker { sel });
                return false;
            }
            let graphic = if app.eq_type.graphic_count().is_some() { app.eq_type } else { EqType::Graphic10 };
            if let Some(t) = EqType::parse(arg, graphic) {
                switch_eq(app, client, Request::SetEqType { eq_type: t });
            } else {
                app.message = "usage: :eq simple|graphic|parametric".into();
            }
        }
        Action::GraphicBands => match arg.trim().parse().ok().and_then(EqType::graphic) {
            Some(t) => switch_eq(app, client, Request::SetEqType { eq_type: t }),
            None => app.message = "usage: :bands 10|15|31".into(),
        },
        Action::CopyToParametric => switch_eq(app, client, Request::CopyToParametric),
        Action::AbSwap => {
            if let Some(q) = arg.strip_prefix("with ").map(str::trim) {
                let find = |list: &[String]| {
                    let ql = q.to_lowercase();
                    list.iter().find(|n| n.to_lowercase() == ql).or_else(|| list.iter().find(|n| n.to_lowercase().contains(&ql))).cloned()
                };
                let req = match (find(&app.eq_presets), find(&app.fx_presets)) {
                    (Some(eq), _) => Request::CompareWith { eq: Some(eq), fx: None },
                    (None, Some(fx)) => Request::CompareWith { eq: None, fx: Some(fx) },
                    (None, None) => {
                        app.message = format!("no preset matches {q:?}");
                        return false;
                    }
                };
                if let Some(r) = report(app, client.call(&req)) {
                    adopt_resp(app, &r);
                    app.compare = Some(app.compare.map_or(Slot::B, Slot::other));
                    app.message = format!("compare: slot {:?} plays {q}", app.compare.unwrap_or(Slot::B));
                }
                return false;
            }
            let slot = match arg.to_ascii_lowercase().as_str() {
                "" => Some(app.compare.map_or(Slot::B, Slot::other)),
                "a" => Some(Slot::A),
                "b" => Some(Slot::B),
                "off" => None,
                _ => {
                    app.message = "usage: :compare [a|b|off|with <preset>]".into();
                    return false;
                }
            };
            if let Some(r) = report(app, client.call(&Request::Compare { slot, match_loudness: None })) {
                adopt_resp(app, &r);
                app.compare = slot;
                app.message = match slot {
                    Some(s) => format!("compare: slot {s:?}{}", if app.match_loudness { ", level-matched" } else { "" }),
                    None => "compare off".into(),
                };
            }
        }
        Action::AbCopy => {
            let slot = app.compare.map_or(Slot::B, Slot::other);
            if report(app, client.call(&Request::CompareStore { slot })).is_some() {
                if !app.stored_slots.contains(&slot) {
                    app.stored_slots.push(slot);
                }
                app.message = format!("copied the current sound to slot {slot:?}");
            }
        }
        Action::MatchLoudness => {
            if app.compare.is_none() {
                app.message = "start compare first (A)".into();
            } else {
                let on = !app.match_loudness;
                if report(app, client.call(&Request::Compare { slot: app.compare, match_loudness: Some(on) })).is_some() {
                    app.match_loudness = on;
                    app.message = format!("level matching {}", if on { "on" } else { "off" });
                }
            }
        }
        Action::Calls => {
            let on = match arg.to_ascii_lowercase().as_str() {
                "" => !app.calls_bypass,
                "on" => true,
                "off" => false,
                _ => {
                    app.message = "usage: :calls on|off".into();
                    return false;
                }
            };
            if let Some(r) = report(app, client.call(&Request::Calls { bypass: Some(on) })) {
                app.calls_bypass = r.calls_bypass.unwrap_or(on);
                if let Some(c) = r.calls {
                    app.calls = c;
                }
                app.message = if app.calls_bypass { "calls stay unprocessed".into() } else { "calls go through eqx".into() };
            }
        }
        Action::Hold => {
            let on = !app.hold;
            if report(app, client.call(&Request::Hold { on })).is_some() {
                app.hold = on;
                app.message = if on { "playing the original; press O again to hear eqx".into() } else { "eqx back on".into() };
            }
        }
        Action::Preset => {
            let kind = default_kind(app);
            if arg.is_empty() {
                refresh_presets(app, client);
                app.modal = Some(Modal::QuickPreset { filter: String::new(), sel: 0, kind });
            } else {
                let list = preset_list(app, kind);
                let low = arg.to_ascii_lowercase();
                let chosen = list
                    .iter()
                    .find(|p| p.to_ascii_lowercase() == low)
                    .or_else(|| list.iter().find(|p| p.to_ascii_lowercase().starts_with(&low)))
                    .or_else(|| list.iter().find(|p| p.to_ascii_lowercase().contains(&low)))
                    .cloned()
                    .unwrap_or_else(|| arg.to_string());
                load_preset(app, client, chosen, kind);
            }
        }
        Action::Save => {
            let kind = default_kind(app);
            if arg.is_empty() {
                app.modal = Some(Modal::SavePreset { buf: String::new(), kind });
            } else {
                save_preset(app, client, arg, kind);
            }
        }
        Action::NextPreset | Action::PrevPreset => {
            refresh_presets(app, client);
            let len = app.eq_presets.len();
            if len > 0 {
                app.preset_sel = if action == Action::NextPreset { (app.preset_sel + 1) % len } else { (app.preset_sel + len - 1) % len };
                let name = app.eq_presets[app.preset_sel].clone();
                load_preset(app, client, name, PresetKind::Eq);
            }
        }
        Action::Output => {
            if let Some(r) = report(app, client.call(&Request::ListOutputs)) {
                let items: Vec<OutputItem> = r.outputs.unwrap_or_default();
                let sel = items.iter().position(|o| o.is_default).unwrap_or(0);
                app.outputs = items.clone();
                app.modal = Some(Modal::QuickOutput { items, sel, filter: String::new() });
            }
        }
        Action::Preamp => {
            if arg.is_empty() {
                start_edit(app, EditKind::Preamp);
            } else if arg.eq_ignore_ascii_case("auto") {
                app.undo.push(app.snap());
                app.settings.auto_preamp = true;
                push(client, app);
                app.message = "auto preamp on".into();
            } else if let Some(v) = parse_value(arg, EditKind::Preamp) {
                apply_edit(app, client, EditKind::Preamp, v);
                app.message = format!("preamp {:+.1} dB", app.settings.preamp_db);
            } else {
                app.message = "usage: :preamp <dB|auto>".into();
            }
        }
        Action::PreampUp | Action::PreampDown => {
            app.undo.push_coalesced(app.snap(), "preamp");
            app.settings.auto_preamp = false;
            let d = if action == Action::PreampUp { 0.5 } else { -0.5 };
            app.settings.preamp_db = (app.settings.preamp_db + d).clamp(-24.0, 24.0);
            push(client, app);
        }
        Action::AutoPreamp => {
            app.undo.push(app.snap());
            app.settings.auto_preamp = !app.settings.auto_preamp;
            push(client, app);
        }
        Action::Limiter => {
            if arg.is_empty() {
                start_edit(app, EditKind::Limiter);
            } else if let Some(v) = parse_value(arg, EditKind::Limiter) {
                apply_edit(app, client, EditKind::Limiter, v);
                app.message = format!("limiter {:+.1} dB", app.settings.limiter_ceiling_db);
            } else {
                app.message = "usage: :limiter <dB>".into();
            }
        }
        Action::LimiterUp | Action::LimiterDown => {
            app.undo.push_coalesced(app.snap(), "limiter");
            let d = if action == Action::LimiterUp { 0.5 } else { -0.5 };
            app.settings.limiter_ceiling_db = (app.settings.limiter_ceiling_db + d).clamp(-12.0, 6.0);
            push(client, app);
        }
        Action::BalanceLeft | Action::BalanceRight => {
            app.undo.push_coalesced(app.snap(), "balance");
            let d = if action == Action::BalanceRight { 0.05 } else { -0.05 };
            app.settings.balance = (app.settings.balance + d).clamp(-1.0, 1.0);
            push(client, app);
        }
        Action::Zoom => {
            app.db_range = match app.db_range as u32 {
                6 => 12.0,
                12 => 18.0,
                18 => 24.0,
                _ => 6.0,
            };
        }
        Action::AutoEq => {
            if app.tab != Tab::Outputs { app.tab = Tab::Outputs; refresh_tab_data(app, client); }
            app.autoeq_source = "autoeq".into();
            app.modal = Some(Modal::AutoEq { query: arg.to_string(), sel: 0 });
            if !arg.is_empty() { autoeq_search(app, client, arg, false); }
        }
        Action::AutoEqRefresh => {
            if app.tab != Tab::Outputs { app.tab = Tab::Outputs; refresh_tab_data(app, client); }
            let q = if arg.is_empty() { app.autoeq_query.clone() } else { arg.to_string() };
            app.autoeq_source = "autoeq".into();
            app.modal = Some(Modal::AutoEq { query: q.clone(), sel: 0 });
            if !q.is_empty() {
                autoeq_search(app, client, &q, true);
            } else {
                app.message = "type a headphone model to refresh & search".into();
            }
        }
        Action::SpeakerSearch => {
            if app.tab != Tab::Outputs { app.tab = Tab::Outputs; refresh_tab_data(app, client); }
            app.autoeq_source = "spinorama".into();
            app.autoeq_hits.clear();
            app.autoeq_query.clear();
            app.modal = Some(Modal::AutoEq { query: arg.to_string(), sel: 0 });
            if !arg.is_empty() { autoeq_search(app, client, arg, false); }
        }
        Action::Spectrum => app.spectrum_mode = app.spectrum_mode.next(),
        Action::ClearClip => app.peaks.clear_clip(),
        Action::Import => {
            if arg.is_empty() {
                app.modal = Some(Modal::Import(String::new()));
            } else {
                import_file(app, client, arg);
            }
        }
        Action::ImportPreset => import_preset_file(app, client, arg),
        Action::ImportIr => import_ir_file(app, client, arg),
        Action::ExportEq => export_eq_file(app, client, arg),
        Action::ExportFx => export_fx_file(app, client, arg),
        Action::ExportCorrection => export_correction_file(app, client, arg),
        Action::Theme => {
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
        Action::Accent => {
            use crate::tui::theme::{ACCENT_NAMES, Theme, ThemeKind, parse_accent, save_accent};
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
        Action::Inc => adjust(app, client, 1.0, false),
        Action::Dec => adjust(app, client, -1.0, false),
        Action::IncCoarse => adjust(app, client, 1.0, true),
        Action::DecCoarse => adjust(app, client, -1.0, true),
        Action::FieldNext | Action::FieldPrev => {
            let d: isize = if action == Action::FieldNext { 1 } else { -1 };
            match app.tab {
                Tab::Eq => {
                    let i = BAND_FIELDS.iter().position(|k| *k == app.band_field).unwrap_or(1) as isize;
                    app.band_field = BAND_FIELDS[(i + d).clamp(0, BAND_FIELDS.len() as isize - 1) as usize];
                }
                Tab::Effects => {
                    let max = max_param(app, app.eff_sel) as isize;
                    app.param_sel = (app.param_sel.min(max as usize) as isize + d).clamp(0, max) as usize;
                }
                Tab::Presets => {
                    app.preset_kind = if app.preset_kind == PresetKind::Eq { PresetKind::Fx } else { PresetKind::Eq };
                }
                _ => {}
            }
        }
        Action::Edit => match app.tab {
            Tab::Eq if !app.settings.bands.is_empty() => start_edit(app, band_field(app)),
            Tab::Effects if app.settings.effects.get(app.eff_sel).is_some_and(|e| !e.params().is_empty()) => start_edit(app, EditKind::Param),
            Tab::Apps if !app.apps.is_empty() => start_edit(app, EditKind::Vol),
            _ => {}
        },
        Action::Toggle => match app.tab {
            Tab::Eq => edit_band(app, client, false, |b| b.enabled = !b.enabled),
            Tab::Effects => {
                if let Some(sel) = clamp_sel(app.eff_sel, app.settings.effects.len()) {
                    app.undo.push(app.snap());
                    let e = &mut app.settings.effects[sel];
                    e.set_enabled(!e.enabled());
                    push(client, app);
                }
            }
            Tab::Outputs => toggle_correction(app, client),
            _ => {}
        },
        Action::Add => match app.tab {
            Tab::Eq if app.settings.bands.len() < eqx_dsp::MAX_BANDS => {
                app.undo.push(app.snap());
                app.settings.bands.push(BandParams::new(FilterType::Peak, 1000.0, 0.0, 1.0));
                app.selected = app.settings.bands.len() - 1;
                push(client, app);
            }
            Tab::Effects => {
                if let Some(tx) = &app.async_tx {
                    app.modal = Some(Modal::AddEffect { au_items: Vec::new(), sel: 0, filter: String::new(), loading: true });
                    let _ = tx.send(AsyncReq::ListAudioUnits);
                } else {
                    let au_items = match client.call_slow(&Request::ListAudioUnits) {
                        Ok(r) if r.ok => r.audio_units.unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    app.modal = Some(Modal::AddEffect { au_items, sel: 0, filter: String::new(), loading: false });
                }
            }
            _ => {}
        },
        Action::Delete => delete(app, client),
        Action::Yank => match app.tab {
            Tab::Eq => {
                if let Some(sel) = clamp_sel(app.selected, app.settings.bands.len()) {
                    app.yanked_band = Some(app.settings.bands[sel]);
                    app.message = format!("yanked band {}", sel + 1);
                }
            }
            Tab::Effects => {
                if let Some(sel) = clamp_sel(app.eff_sel, app.settings.effects.len()) {
                    app.yanked_effect = Some(app.settings.effects[sel].clone());
                    app.message = format!("yanked {}", app.settings.effects[sel].name());
                }
            }
            _ => {}
        },
        Action::Paste => paste(app, client),
        Action::Zero => match app.tab {
            Tab::Eq => edit_band(app, client, false, |b| b.gain_db = 0.0),
            Tab::Apps => {
                if let Some(sel) = clamp_sel(app.app_sel, app.apps.len()) {
                    set_app_gain(app, client, sel, 1.0);
                }
            }
            _ => {}
        },
        Action::CycleType => edit_band(app, client, false, |b| {
            let i = TYPES.iter().position(|t| *t == b.kind).unwrap_or(0);
            b.kind = TYPES[(i + 1) % TYPES.len()];
        }),
        Action::CycleChannel => edit_band(app, client, false, |b| {
            let i = CHANNELS.iter().position(|c| *c == b.channel).unwrap_or(0);
            b.channel = CHANNELS[(i + 1) % CHANNELS.len()];
        }),
        Action::Solo => {
            if let Some(sel) = clamp_sel(app.selected, app.settings.bands.len()) {
                app.settings.solo_band = if app.settings.solo_band == Some(sel) { None } else { Some(sel) };
                push(client, app);
            }
        }
        Action::View => {
            app.eq_view = if app.eq_view == EqViewMode::Graphic { EqViewMode::Parametric } else { EqViewMode::Graphic };
        }
        Action::MoveUp | Action::MoveDown => {
            let n = app.settings.effects.len();
            let sel = app.eff_sel.min(n.saturating_sub(1));
            let to = if action == Action::MoveUp { sel.checked_sub(1) } else { (sel + 1 < n).then_some(sel + 1) };
            if let Some(to) = to {
                app.undo.push(app.snap());
                app.settings.effects.swap(sel, to);
                app.eff_sel = to;
                app.param_sel = 0;
                push(client, app);
            }
        }
        Action::Mute => {
            if let Some(sel) = clamp_sel(app.app_sel, app.apps.len()) {
                let a = app.apps[sel].clone();
                let g = if a.controlled && a.gain == 0.0 {
                    app.prev_gain.remove(&a.key).filter(|g| *g > 0.0).unwrap_or(1.0)
                } else {
                    if a.gain > 0.0 {
                        app.prev_gain.insert(a.key.clone(), a.gain);
                    }
                    0.0
                };
                set_app_gain(app, client, sel, g);
            }
        }
        Action::Apply => match app.tab {
            Tab::Presets => {
                let kind = app.preset_kind;
                let (names, sel) = match kind {
                    PresetKind::Eq => (&app.eq_presets, app.preset_sel),
                    PresetKind::Fx => (&app.fx_presets, app.fx_preset_sel),
                };
                if let Some(name) = names.get(sel).cloned() {
                    load_preset(app, client, name, kind);
                }
            }
            Tab::Outputs => {
                if let Some(o) = app.outputs.get(app.out_sel).cloned() {
                    use_output(app, client, &o);
                }
            }
            _ => {}
        },
        Action::Pick => {
            refresh_corrections(app, client);
            let cur = app.settings.correction.as_ref().map(|c| c.name.clone());
            let sel = cur.and_then(|n| app.library.keys().position(|k| *k == n)).map_or(0, |i| i + 1);
            app.modal = Some(Modal::Library { sel, filter: String::new() });
        }
        Action::Bind => {
            if let Some(o) = app.outputs.get(app.out_sel).cloned() {
                refresh_presets(app, client);
                let sel = app.device_profiles.get(&o.uid).and_then(|bound| app.eq_presets.iter().position(|p| p == bound)).map_or(0, |i| i + 1);
                app.modal = Some(Modal::BindDevice { uid: o.uid, name: o.name, kind: PresetKind::Eq, sel, filter: String::new() });
            }
        }
        Action::Strength => set_adjust_value(app, client, arg, ":strength <0-100>", |a, v| a.strength = v),
        Action::BassShelf => set_adjust_value(app, client, arg, ":bass <dB>", |a, v| a.bass_db = v),
        Action::Tilt => set_adjust_value(app, client, arg, ":tilt <dB>", |a, v| a.tilt_db = v),
        Action::BassUp => adjust_correction(app, client, |a| a.bass_db += 1.0),
        Action::BassDown => adjust_correction(app, client, |a| a.bass_db -= 1.0),
        Action::TiltUp => adjust_correction(app, client, |a| a.tilt_db += 0.5),
        Action::TiltDown => adjust_correction(app, client, |a| a.tilt_db -= 0.5),
        Action::KeepBass => {
            let on = match arg.to_ascii_lowercase().as_str() {
                "" => None,
                "on" => Some(true),
                "off" => Some(false),
                _ => {
                    app.message = "usage: :keepbass [on|off]".into();
                    return false;
                }
            };
            adjust_correction(app, client, |a| a.keep_bass = on.unwrap_or(!a.keep_bass));
        }
        Action::OutputOff => output_off(app, client, arg),
        Action::Fallback => fallback(app, client, arg),
        Action::Cancel | Action::Complete => {}
    }
    false
}

fn adopt_device_options(app: &mut App, r: Response) {
    if let Some(d) = r.device_profiles {
        app.device_profiles = d;
    }
    if let Some(d) = r.device_fx_profiles {
        app.device_fx_profiles = d;
    }
    if let Some(off) = r.device_off {
        app.device_off = off;
    }
    app.fallback_preset = r.fallback_preset;
    app.fallback_fx_preset = r.fallback_fx_preset;
}

/// On the Headphones tab this acts on the selected output, elsewhere (the palette) on the current one.
fn output_off(app: &mut App, client: &mut impl Api, arg: &str) {
    let selected = (app.tab == Tab::Outputs).then(|| app.outputs.get(app.out_sel)).flatten().map(|o| (o.uid.clone(), o.name.clone()));
    let current = app.status.as_ref().filter(|s| !s.output_uid.is_empty()).map(|s| (s.output_uid.clone(), current_output_name(app)));
    let Some((uid, name)) = selected.or(current) else {
        app.message = "no output".into();
        return;
    };
    let off = match arg.to_ascii_lowercase().as_str() {
        "" => !app.device_off.contains(&uid),
        "off" => true,
        "on" => false,
        _ => {
            app.message = "usage: :outputoff [on|off]".into();
            return;
        }
    };
    if let Some(r) = report(app, client.call(&Request::SetDeviceOff { uid, off })) {
        adopt_device_options(app, r);
        app.message = if off { format!("eqx off for {name}") } else { format!("eqx processes {name}") };
    }
}

fn fallback(app: &mut App, client: &mut impl Api, arg: &str) {
    if arg.is_empty() {
        app.message = format!(
            "fallback EQ: {}, FX: {} (:fallback [fx] <preset|none>)",
            app.fallback_preset.as_deref().unwrap_or("none"),
            app.fallback_fx_preset.as_deref().unwrap_or("none")
        );
        return;
    }
    let (kind, rest) = if let Some(r) = arg.strip_prefix("fx").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
        (PresetKind::Fx, r.trim())
    } else if let Some(r) = arg.strip_prefix("eq").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
        (PresetKind::Eq, r.trim())
    } else {
        (PresetKind::Eq, arg)
    };
    if rest.is_empty() {
        app.message = "usage: :fallback [fx] <preset|none>".into();
        return;
    }
    let preset = if rest.eq_ignore_ascii_case("none") {
        None
    } else {
        refresh_presets(app, client);
        let list = preset_list(app, kind);
        let low = rest.to_ascii_lowercase();
        Some(list.iter().find(|p| p.to_ascii_lowercase() == low).or_else(|| list.iter().find(|p| p.to_ascii_lowercase().starts_with(&low))).cloned().unwrap_or_else(|| rest.to_string()))
    };
    let kind_lbl = if kind == PresetKind::Fx { "FX" } else { "EQ" };
    if let Some(r) = report(app, client.call(&Request::SetFallbackPreset { preset: preset.clone(), kind })) {
        adopt_device_options(app, r);
        app.message = match preset {
            Some(p) => format!("outputs without a bound {kind_lbl} preset load {p}"),
            None => format!("no fallback {kind_lbl} preset"),
        };
    }
}

fn clamp_sel(sel: usize, len: usize) -> Option<usize> {
    (len > 0).then(|| sel.min(len - 1))
}

fn move_sel(app: &mut App, delta: isize) {
    let (sel, len) = match app.tab {
        Tab::Eq => (&mut app.selected, app.settings.bands.len()),
        Tab::Effects => {
            app.param_sel = 0;
            (&mut app.eff_sel, app.settings.effects.len())
        }
        Tab::Apps => (&mut app.app_sel, app.apps.len()),
        Tab::Presets => match app.preset_kind {
            PresetKind::Eq => (&mut app.preset_sel, app.eq_presets.len()),
            PresetKind::Fx => (&mut app.fx_preset_sel, app.fx_presets.len()),
        },
        Tab::Outputs => (&mut app.out_sel, app.outputs.len()),
    };
    let max = len.saturating_sub(1) as isize;
    *sel = (*sel as isize).saturating_add(delta).clamp(0, max) as usize;
}

fn page(app: &App) -> isize {
    let h = app.hit.get();
    let r = match app.tab {
        Tab::Eq if app.eq_view == EqViewMode::Graphic => Rect::default(),
        Tab::Eq => h.bands,
        Tab::Effects => h.effects,
        Tab::Apps => h.apps,
        Tab::Presets => if app.preset_kind == PresetKind::Eq { h.presets_rect } else { h.fx_presets_rect },
        Tab::Outputs => h.outputs_rect,
    };
    if r.height < 4 { 5 } else { (r.height.saturating_sub(3) / 2).max(1) as isize }
}

fn band_field(app: &App) -> EditKind {
    if app.eq_view == EqViewMode::Graphic { EditKind::Gain } else { app.band_field }
}

fn edit_band(app: &mut App, client: &mut impl Api, coalesce: bool, f: impl FnOnce(&mut BandParams)) {
    let Some(sel) = clamp_sel(app.selected, app.settings.bands.len()) else { return };
    if coalesce {
        let tag = match band_field(app) {
            EditKind::Freq => "freq",
            EditKind::Q => "q",
            _ => "gain",
        };
        app.undo.push_coalesced(app.snap(), tag);
    } else {
        app.undo.push(app.snap());
    }
    f(&mut app.settings.bands[sel]);
    push(client, app);
}

fn adjust(app: &mut App, client: &mut impl Api, dir: f64, coarse: bool) {
    match app.tab {
        Tab::Eq => {
            let field = band_field(app);
            edit_band(app, client, true, |b| match field {
                EditKind::Freq => b.freq = (b.freq * 2f64.powf(dir / if coarse { 3.0 } else { 12.0 })).clamp(20.0, 20_000.0),
                EditKind::Q => b.q = (b.q * (if coarse { 1.5f64 } else { 1.1 }).powf(dir)).clamp(0.1, 18.0),
                _ => b.gain_db = (b.gain_db + dir * if coarse { 2.0 } else { 0.5 }).clamp(-24.0, 24.0),
            });
        }
        Tab::Effects => {
            let Some(sel) = clamp_sel(app.eff_sel, app.settings.effects.len()) else { return };
            let params = app.settings.effects[sel].params();
            if params.is_empty() {
                app.message = "this effect has no adjustable parameters".into();
                return;
            }
            let idx = app.param_sel.min(params.len() - 1);
            let step = params[idx].step * dir * if coarse { 5.0 } else { 1.0 };
            app.undo.push_coalesced(app.snap(), "fx");
            app.settings.effects[sel].set_param(idx, params[idx].value + step);
            push(client, app);
        }
        Tab::Apps => {
            let Some(sel) = clamp_sel(app.app_sel, app.apps.len()) else { return };
            let g = (app.apps[sel].gain + dir * if coarse { 0.20 } else { 0.05 }).clamp(0.0, 2.0);
            set_app_gain(app, client, sel, (g * 100.0).round() / 100.0);
        }
        Tab::Outputs => adjust_correction(app, client, |a| a.strength += dir * if coarse { 25.0 } else { 5.0 }),
        _ => {}
    }
}

fn set_app_gain(app: &mut App, client: &mut impl Api, sel: usize, gain: f64) {
    let Some(a) = app.apps.get_mut(sel) else { return };
    a.gain = gain;
    a.controlled = true;
    let req = Request::SetAppVolume { key: a.key.clone(), gain };
    let r = client.call(&req);
    report(app, r);
}

fn delete(app: &mut App, client: &mut impl Api) {
    match app.tab {
        Tab::Eq => {
            if let Some(sel) = clamp_sel(app.selected, app.settings.bands.len()) {
                app.undo.push(app.snap());
                app.settings.bands.remove(sel);
                app.selected = sel.saturating_sub(1);
                app.settings.solo_band = None;
                push(client, app);
                app.message = format!("deleted band {} (u undoes)", sel + 1);
            }
        }
        Tab::Effects => {
            if let Some(sel) = clamp_sel(app.eff_sel, app.settings.effects.len()) {
                app.undo.push(app.snap());
                let e = app.settings.effects.remove(sel);
                app.eff_sel = sel.saturating_sub(1);
                app.param_sel = 0;
                push(client, app);
                app.message = format!("deleted {} (u undoes)", e.name());
            }
        }
        Tab::Apps => {
            if let Some(sel) = clamp_sel(app.app_sel, app.apps.len()) {
                let key = app.apps[sel].key.clone();
                app.apps[sel].controlled = false;
                app.apps[sel].gain = 1.0;
                if report(app, client.call(&Request::ClearApp { key: key.clone() })).is_some() {
                    app.message = format!("forgot the volume for {key}");
                }
            }
        }
        Tab::Presets => {
            let kind = app.preset_kind;
            let name = match kind {
                PresetKind::Eq => app.eq_presets.get(app.preset_sel).cloned(),
                PresetKind::Fx => app.fx_presets.get(app.fx_preset_sel).cloned(),
            };
            if let Some(name) = name
                && report(app, client.call(&Request::DeletePreset { name: name.clone(), kind })).is_some()
            {
                app.message = format!("deleted preset {name}");
                refresh_tab_data(app, client);
            }
        }
        Tab::Outputs => match app.settings.correction.clone() {
            Some(c) => set_correction(app, client, None, format!("removed {} from {} (c picks it again)", c.name, current_output_name(app))),
            None => app.message = "no correction on this output".into(),
        },
    }
}

fn paste(app: &mut App, client: &mut impl Api) {
    match app.tab {
        Tab::Eq => {
            let n = app.settings.bands.len();
            match app.yanked_band {
                Some(b) if n < eqx_dsp::MAX_BANDS => {
                    app.undo.push(app.snap());
                    let pos = if n == 0 { 0 } else { (app.selected.min(n - 1) + 1).min(n) };
                    app.settings.bands.insert(pos, b);
                    app.selected = pos;
                    push(client, app);
                    app.message = "pasted band".into();
                }
                Some(_) => app.message = "band limit reached".into(),
                None => app.message = "nothing yanked (yy copies a band)".into(),
            }
        }
        Tab::Effects => {
            let n = app.settings.effects.len();
            match app.yanked_effect.clone() {
                Some(e) if n < eqx_dsp::MAX_EFFECTS => {
                    app.undo.push(app.snap());
                    let pos = if n == 0 { 0 } else { (app.eff_sel.min(n - 1) + 1).min(n) };
                    app.settings.effects.insert(pos, e);
                    app.eff_sel = pos;
                    app.param_sel = 0;
                    push(client, app);
                    app.message = "pasted effect".into();
                }
                Some(_) => app.message = "effect limit reached".into(),
                None => app.message = "nothing yanked (yy copies an effect)".into(),
            }
        }
        _ => {}
    }
}

fn default_kind(app: &App) -> PresetKind {
    match app.tab {
        Tab::Effects => PresetKind::Fx,
        Tab::Presets => app.preset_kind,
        _ => PresetKind::Eq,
    }
}

pub fn sort_eq_presets(names: Vec<String>) -> Vec<String> {
    let builtins: std::collections::HashSet<&'static str> = presets::builtin_eq().into_iter().map(|(n, _)| n).collect();
    let rank = |name: &str| match presets::eq_preset_type(name) {
        Some(EqType::Simple) => 0,
        Some(EqType::Graphic10) => 1,
        Some(EqType::Graphic15) => 2,
        Some(EqType::Graphic31) => 3,
        Some(EqType::Parametric) => 4,
        None => 5,
    };
    let mut yours: Vec<String> = names.iter().filter(|n| !builtins.contains(n.as_str())).cloned().collect();
    let mut built_in: Vec<String> = names.into_iter().filter(|n| builtins.contains(n.as_str())).collect();
    built_in.sort_by_key(|n| rank(n));
    let mut out = Vec::with_capacity(yours.len() + built_in.len());
    out.append(&mut yours);
    out.extend(built_in);
    out
}

fn preset_list(app: &App, kind: PresetKind) -> Vec<String> {
    match kind {
        PresetKind::Eq => sort_eq_presets(if app.eq_presets.is_empty() { presets::list_eq() } else { app.eq_presets.clone() }),
        PresetKind::Fx => if app.fx_presets.is_empty() { presets::list_fx() } else { app.fx_presets.clone() },
    }
}

fn refresh_presets(app: &mut App, client: &mut impl Api) {
    if app.events_live {
        return;
    }
    if let Ok(r) = client.call(&Request::ListPresets) {
        if let Some(list) = r.eq_presets.or(r.presets) {
            app.eq_presets = sort_eq_presets(list);
            app.preset_sel = app.preset_sel.min(app.eq_presets.len().saturating_sub(1));
        }
        if let Some(list) = r.fx_presets {
            app.fx_presets = list;
            app.fx_preset_sel = app.fx_preset_sel.min(app.fx_presets.len().saturating_sub(1));
        }
    }
}

fn load_preset(app: &mut App, client: &mut impl Api, name: String, kind: PresetKind) {
    let prev = app.snap();
    if let Some(r) = report(app, client.call(&Request::LoadPreset { name: name.clone(), kind })) {
        app.undo.push(prev);
        adopt_resp(app, &r);
        match kind {
            PresetKind::Eq => {
                if let Some(t) = crate::eqmodel::classify(&app.settings.bands) {
                    app.eq_type = t;
                    *app.eq_slots.get_mut(t) = app.settings.bands.clone();
                    *app.eq_preamps.get_mut(t) = PreampSlot { preamp_db: app.settings.preamp_db, auto_preamp: app.settings.auto_preamp };
                }
                app.eq_preset = Some(name.clone());
                app.message = format!("loaded {name} (EQ)");
            }
            PresetKind::Fx => {
                app.fx_preset = Some(name.clone());
                app.message = format!("loaded {name} (FX)");
            }
        }
    }
}

fn save_preset(app: &mut App, client: &mut impl Api, name: &str, kind: PresetKind) {
    if report(app, client.call(&Request::SavePreset { name: name.to_string(), kind })).is_some() {
        match kind {
            PresetKind::Eq => app.eq_preset = Some(name.to_string()),
            PresetKind::Fx => app.fx_preset = Some(name.to_string()),
        }
        app.message = format!("saved {} preset {name}", if kind == PresetKind::Fx { "effect" } else { "EQ" });
        refresh_presets(app, client);
    }
}

fn use_output(app: &mut App, client: &mut impl Api, o: &OutputItem) {
    if report(app, client.call(&Request::SetOutput { uid: o.uid.clone() })).is_some() {
        app.message = format!("output: {}", o.name);
        refresh_tab_data(app, client);
    }
}

pub fn current_output_name(app: &App) -> String {
    if let Some(s) = &app.status
        && !s.output_uid.is_empty()
    {
        return if s.output_name.is_empty() { s.output_uid.clone() } else { s.output_name.clone() };
    }
    app.outputs.iter().find(|o| o.is_default).map(|o| o.name.clone()).unwrap_or_else(|| "this output".into())
}

fn autoeq_search(app: &mut App, client: &mut impl Api, query: &str, refresh: bool) {
    let q = query.trim().to_string();
    app.autoeq_query = q.clone();
    app.autoeq_hits.clear();
    let source = if app.autoeq_source.is_empty() { "autoeq".to_string() } else { app.autoeq_source.clone() };
    let label = if source == "spinorama" { "Spinorama" } else { "AutoEq" };
    if q.is_empty() { app.message = format!("type a {} model", if source == "spinorama" { "speaker" } else { "headphone" }); }
    else if let Some(tx) = &app.async_tx {
        app.message = format!("searching {label} for '{q}'…");
        let _ = tx.send(AsyncReq::AutoEqSearch { source, query: q, refresh });
    } else if let Some(r) = report(app, client.call_slow(&Request::OnlineSearch { source, query: q, refresh })) {
        autoeq_results(app, r.autoeq_hits.unwrap_or_default());
    }
}

pub fn autoeq_results(app: &mut App, hits: Vec<AutoEqHit>) {
    app.autoeq_hits = hits;
    if let Some(Modal::AutoEq { sel, .. }) = app.modal.as_mut() { *sel = 0; }
    app.message = if app.autoeq_hits.is_empty() { "no matching profiles".into() } else { format!("{} matches · Enter applies", app.autoeq_hits.len()) };
}

fn autoeq_apply(app: &mut App, client: &mut impl Api, hit: AutoEqHit) {
    app.modal = None;
    let source = if hit.source.eq_ignore_ascii_case("spinorama") || app.autoeq_source == "spinorama" {
        "spinorama".to_string()
    } else {
        "autoeq".to_string()
    };
    if let Some(tx) = &app.async_tx {
        app.message = format!("applying {}…", hit.name);
        let _ = tx.send(AsyncReq::AutoEqApply { source, path: hit.path, name: hit.name.clone() });
    } else if let Some(r) = report(app, client.call_slow(&Request::OnlineApply { source, path: hit.path, name: hit.name.clone(), kind: "correction".into() })) {
        adopt_correction(app, r);
        app.message = format!("correction: {}", hit.name);
    }
}

pub fn adopt_correction(app: &mut App, r: Response) {
    if let Some(c) = r.corrections {
        app.corrections = c;
    }
    if let Some(l) = r.library {
        app.library = l;
    }
    if let Some(s) = r.settings {
        app.settings.correction = s.correction.clone();
        app.confirmed.correction = s.correction;
    }
}

fn set_correction(app: &mut App, client: &mut impl Api, correction: Option<Correction>, msg: String) {
    if let Some(r) = report(app, client.call(&Request::SetCorrection { correction })) {
        adopt_correction(app, r);
        app.message = msg;
    }
}

fn refresh_corrections(app: &mut App, client: &mut impl Api) {
    if app.events_live {
        return;
    }
    if let Ok(r) = client.call(&Request::ListCorrections)
        && r.ok
    {
        adopt_correction(app, Response { settings: None, ..r });
    }
}

fn toggle_correction(app: &mut App, client: &mut impl Api) {
    match app.settings.correction.clone() {
        Some(c) => {
            let on = !c.enabled;
            let msg = format!("correction {} {}", c.name, if on { "on" } else { "off" });
            set_correction(app, client, Some(Correction { enabled: on, ..c }), msg);
        }
        None => app.message = format!("no correction: {}", keymap::hint_for(Ctx::Outputs, &[Action::AutoEq, Action::Pick, Action::Import])),
    }
}

pub fn adjust_label(a: &CorrectionAdjust) -> String {
    format!("strength {}% · bass {:+.1} dB · tilt {:+.1} dB · keep bass {}", a.strength, a.bass_db, a.tilt_db, if a.keep_bass { "on" } else { "off" })
}

fn adjust_correction(app: &mut App, client: &mut impl Api, f: impl FnOnce(&mut CorrectionAdjust)) {
    let Some(c) = app.settings.correction.as_ref() else {
        app.message = format!("no correction: {}", keymap::hint_for(Ctx::Outputs, &[Action::AutoEq, Action::Pick, Action::Import]));
        return;
    };
    let was = c.adjust;
    let mut a = was;
    f(&mut a);
    let a = a.clamped();
    let changed = |x: f64, y: f64| (x != y).then_some(x);
    let req = Request::CorrectionAdjust {
        strength: changed(a.strength, was.strength),
        bass_db: changed(a.bass_db, was.bass_db),
        tilt_db: changed(a.tilt_db, was.tilt_db),
        keep_bass: (a.keep_bass != was.keep_bass).then_some(a.keep_bass),
    };
    if a != was
        && let Some(r) = report(app, client.call(&req))
    {
        adopt_correction(app, r);
    }
    if let Some(c) = &app.settings.correction {
        app.message = adjust_label(&c.adjust);
    }
}

fn set_adjust_value(app: &mut App, client: &mut impl Api, arg: &str, usage: &str, f: impl FnOnce(&mut CorrectionAdjust, f64)) {
    if arg.is_empty() {
        return adjust_correction(app, client, |_| {});
    }
    match arg.trim_end_matches(['%', ' ']).trim_end_matches("dB").trim().parse::<f64>() {
        Ok(v) if v.is_finite() => adjust_correction(app, client, |a| f(a, v)),
        _ => app.message = format!("usage: {usage}"),
    }
}

fn expand_path(raw: &str) -> String {
    let t = raw.trim().trim_matches(|c| c == '"' || c == '\'').replace("\\ ", " ");
    match t.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", std::env::var("HOME").unwrap_or_default()),
        _ => t,
    }
}

fn import_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :import <ParametricEQ.txt>".into();
        return;
    }
    let raw_text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            app.message = format!("{path}: {e}");
            return;
        }
    };
    let p = std::path::Path::new(&path);
    let name = p.file_stem().map(|s| s.to_string_lossy().trim_end_matches(" ParametricEQ").to_string()).unwrap_or_default();
    let text = if raw_text.lines().any(|l| l.trim_start().to_ascii_lowercase().starts_with("include:")) {
        match apo::parse_with_base_dir(&raw_text, p.parent()) {
            Ok(cfg) => apo::export_correction(&cfg.into_correction(name.clone()).0),
            Err(e) => { app.message = e; return; }
        }
    } else {
        raw_text
    };
    if let Some(r) = report(app, client.call(&Request::ImportCorrection { name: name.clone(), text })) {
        adopt_correction(app, r);
        app.message = format!("correction: {name} on {}", current_output_name(app));
    }
}

fn import_preset_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :import-preset <file.txt|.json>".into();
        return;
    }
    let raw_text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => { app.message = format!("{path}: {e}"); return; }
    };
    let p = std::path::Path::new(&path);
    let is_json = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let kind = if is_json { PresetKind::Fx } else { PresetKind::Eq };
    let stem = p.file_stem().map(|s| s.to_string_lossy().trim_end_matches(" ParametricEQ").trim_end_matches(" GraphicEQ").to_string()).unwrap_or_default();
    let name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        app.message = "cannot derive preset name from file".into();
        return;
    }
    let text = if !is_json && raw_text.lines().any(|l| l.trim_start().to_ascii_lowercase().starts_with("include:")) {
        match apo::parse_with_base_dir(&raw_text, p.parent()) {
            Ok(cfg) => apo::export_settings(&cfg.into_settings(&EqSettings::default()).0),
            Err(e) => { app.message = e; return; }
        }
    } else {
        raw_text
    };
    if let Some(r) = report(app, client.call(&Request::ImportPreset { name: name.clone(), text, overwrite: false, kind })) {
        adopt_resp(app, &r);
        app.message = format!("imported {} preset '{name}'", if kind == PresetKind::Fx { "FX" } else { "EQ" });
    }
}

fn import_ir_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :import-ir <file.wav|.aiff|.irs>".into();
        return;
    }
    if let Some(r) = report(app, client.call(&Request::ImportIr { path, name: None, overwrite: false })) {
        let name = r.ir_name.unwrap_or_default();
        app.message = format!("imported IR '{name}'");
    }
}

fn export_eq_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :export <file.txt|.apo>".into();
        return;
    }
    let is_apo = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("apo"));
    let format = if is_apo { "apo" } else { "parametric" }.to_string();
    let text = match client.call(&Request::ExportPreset { name: None, kind: PresetKind::Eq, format }) {
        Ok(r) if r.ok => r.exported_text.unwrap_or_else(|| autoeq::export_parametric(&app.settings)),
        _ => if is_apo { apo::export_settings(&app.settings) } else { autoeq::export_parametric(&app.settings) },
    };
    match std::fs::write(&path, text) {
        Ok(()) => app.message = format!("exported EQ to {path}"),
        Err(e) => app.message = format!("{path}: {e}"),
    }
}

fn export_fx_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :export-fx <file.json>".into();
        return;
    }
    let text = match client.call(&Request::ExportPreset { name: None, kind: PresetKind::Fx, format: "json".into() }) {
        Ok(r) if r.ok => match r.exported_text {
            Some(t) => t,
            None => match presets::export_fx_json(&presets::FxPreset { effects: app.settings.effects.clone() }) {
                Ok(t) => t,
                Err(e) => { app.message = e; return; }
            },
        },
        _ => match presets::export_fx_json(&presets::FxPreset { effects: app.settings.effects.clone() }) {
            Ok(t) => t,
            Err(e) => { app.message = e; return; }
        },
    };
    match std::fs::write(&path, text) {
        Ok(()) => app.message = format!("exported FX to {path}"),
        Err(e) => app.message = format!("{path}: {e}"),
    }
}

fn export_correction_file(app: &mut App, client: &mut impl Api, raw: &str) {
    let path = expand_path(raw);
    if path.is_empty() {
        app.message = "usage: :export-correction <file.txt>".into();
        return;
    }
    let text = match client.call(&Request::ExportCorrection { output: None }) {
        Ok(r) if r.ok => match r.exported_text {
            Some(t) => t,
            None => match app.settings.correction.as_ref() {
                Some(c) => apo::export_correction(c),
                None => { app.message = "this output has no correction".into(); return; }
            },
        },
        _ => match app.settings.correction.as_ref() {
            Some(c) => apo::export_correction(c),
            None => { app.message = "this output has no correction".into(); return; }
        },
    };
    match std::fs::write(&path, text) {
        Ok(()) => app.message = format!("exported correction to {path}"),
        Err(e) => app.message = format!("{path}: {e}"),
    }
}

pub struct Picker {
    pub title: String,
    pub prompt: &'static str,
    pub filter: String,
    pub items: Vec<(String, String)>,
    pub sel: usize,
}

fn hit(filter: &str, name: &str) -> bool {
    filter.is_empty() || name.to_ascii_lowercase().contains(&filter.to_ascii_lowercase())
}

pub fn picker(app: &App) -> Option<Picker> {
    let named = |names: Vec<String>, filter: &str| -> Vec<(String, String)> { names.into_iter().filter(|n| hit(filter, n)).map(|n| (n.clone(), n)).collect() };
    let with_none = |none: &str, mut rest: Vec<(String, String)>, filter: &str| {
        if filter.is_empty() {
            rest.insert(0, (none.to_string(), String::new()));
        }
        rest
    };
    let (title, prompt, filter, items, sel) = match app.modal.as_ref()? {
        Modal::AddEffect { au_items, sel, filter, loading } => {
            let mut list: Vec<(String, String)> = EffectSpec::KINDS.iter().map(|s| (format!("Built-in: {s}"), format!("builtin:{s}"))).collect();
            for u in au_items {
                list.push((format!("AU: {}", u.name), format!("au:{}:{}", u.subtype, u.manufacturer)));
            }
            let filtered = list.into_iter().filter(|(label, _)| hit(filter, label)).collect();
            let title = if *loading { " Add effect / AU (scanning…) ".to_string() } else { " Add effect / AU ".to_string() };
            (title, "Filter", filter, filtered, *sel)
        }
        Modal::QuickPreset { filter, sel, kind } => {
            let s = match kind {
                PresetKind::Eq => "EQ",
                PresetKind::Fx => "FX",
            };
            let list = preset_list(app, *kind)
                .into_iter()
                .filter(|n| hit(filter, n))
                .map(|n| {
                    let label = if *kind == PresetKind::Eq {
                        if let Some(t) = presets::eq_preset_type(&n) {
                            format!("{n}  [{}]", t.label())
                        } else {
                            n.clone()
                        }
                    } else {
                        n.clone()
                    };
                    (label, n)
                })
                .collect();
            (format!(" Load {s} preset · Tab switches "), "Filter", filter, list, *sel)
        }
        Modal::QuickOutput { items, sel, filter } => (
            " Output ".to_string(),
            "Filter",
            filter,
            items.iter().filter(|o| hit(filter, &o.name)).map(|o| (format!("{} {}", if o.is_default { "●" } else { " " }, o.name), o.uid.clone())).collect(),
            *sel,
        ),
        Modal::BindDevice { name, kind, sel, filter, .. } => {
            let s = if *kind == PresetKind::Fx { "FX" } else { "EQ" };
            (format!(" {s} preset for {name} · Tab switches "), "Filter", filter, with_none("None (unbind)", named(preset_list(app, *kind), filter), filter), *sel)
        }
        Modal::Library { sel, filter } => (
            format!(" Saved corrections → {} ", current_output_name(app)),
            "Filter",
            filter,
            with_none("(none)", named(app.library.keys().cloned().collect(), filter), filter),
            *sel,
        ),
        Modal::AutoEq { query, sel } => (
            format!(
                " {} → {} · Enter searches, then applies ",
                if app.autoeq_source == "spinorama" { "Spinorama Speakers" } else { "AutoEq" },
                current_output_name(app)
            ),
            "Search",
            query,
            app.autoeq_hits.iter().enumerate().map(|(i, h)| (format!("{}  · {}", h.name, h.source), i.to_string())).collect(),
            *sel,
        ),
        _ => return None,
    };
    let sel = sel.min(items.len().saturating_sub(1));
    Some(Picker { title, prompt, filter: filter.clone(), items, sel })
}

fn run_modal(app: &mut App, client: &mut impl Api, modal: Modal, action: Action) -> bool {
    match action {
        Action::Cancel => app.modal = None,
        Action::Next | Action::Prev | Action::PageDown | Action::PageUp => {
            let d: isize = match action {
                Action::Next => 1,
                Action::Prev => -1,
                Action::PageDown => 10,
                _ => -10,
            };
            modal_move(app, d);
        }
        Action::Apply => return accept(app, client, modal),
        Action::Complete => complete(app, client, modal),
        _ => {}
    }
    false
}

fn modal_move(app: &mut App, d: isize) {
    if matches!(app.modal, Some(Modal::Help)) {
        let max = keymap::help_lines(&help_chain(app)).len().saturating_sub(app.hit.get().help_rows) as isize;
        app.help_scroll = (app.help_scroll as isize + d).clamp(0, max) as usize;
        return;
    }
    if let Some(Modal::Command(buf)) = &app.modal {
        let len = palette_matches(buf).len();
        app.cmd_sel = Some(match app.cmd_sel {
            None if d < 0 => len.saturating_sub(1),
            None => 0,
            Some(i) => (i as isize + d).clamp(0, len.saturating_sub(1) as isize) as usize,
        });
        return;
    }
    if let Some(Modal::EqTypePicker { sel }) = app.modal.as_mut() {
        *sel = (*sel as isize + d).clamp(0, EQ_TYPES.len().saturating_sub(1) as isize) as usize;
        return;
    }
    let Some(p) = picker(app) else { return };
    let new = (p.sel as isize + d).clamp(0, p.items.len().saturating_sub(1) as isize) as usize;
    if let Some(
        Modal::AddEffect { sel, .. }
        | Modal::QuickPreset { sel, .. }
        | Modal::QuickOutput { sel, .. }
        | Modal::BindDevice { sel, .. }
        | Modal::Library { sel, .. }
        | Modal::AutoEq { sel, .. },
    ) = app.modal.as_mut()
    {
        *sel = new;
    }
}

fn complete(app: &mut App, client: &mut impl Api, modal: Modal) {
    match modal {
        Modal::Command(buf) => {
            let matches = palette_matches(&buf);
            let buf = matches.get(app.cmd_sel.unwrap_or(0)).map_or(buf, |(_, c)| format!("{} ", c.name));
            app.cmd_sel = None;
            app.modal = Some(Modal::Command(buf));
        }
        Modal::QuickPreset { filter, kind, .. } => {
            let kind = match kind {
                PresetKind::Eq => PresetKind::Fx,
                PresetKind::Fx => PresetKind::Eq,
            };
            app.modal = Some(Modal::QuickPreset { filter, sel: 0, kind });
        }
        Modal::BindDevice { uid, name, kind, filter, .. } => {
            let kind = if kind == PresetKind::Eq { PresetKind::Fx } else { PresetKind::Eq };
            let list = preset_list(app, kind);
            let map = if kind == PresetKind::Eq { &app.device_profiles } else { &app.device_fx_profiles };
            let sel = map.get(&uid).and_then(|bound| list.iter().position(|p| p == bound)).map_or(0, |i| i + 1);
            app.modal = Some(Modal::BindDevice { uid, name, kind, sel, filter });
        }
        Modal::Edit(edit) if app.tab == Tab::Eq && BAND_FIELDS.contains(&edit.kind) => {
            if !edit.buf.trim().is_empty() {
                match parse_value(&edit.buf, edit.kind) {
                    Some(v) => apply_edit(app, client, edit.kind, v),
                    None => {
                        app.message = format!("'{}' is not a number", edit.buf);
                        return;
                    }
                }
            }
            let i = BAND_FIELDS.iter().position(|k| *k == edit.kind).unwrap_or(0);
            let next = BAND_FIELDS[(i + 1) % BAND_FIELDS.len()];
            app.band_field = next;
            app.modal = Some(Modal::Edit(Edit { kind: next, buf: String::new() }));
        }
        _ => {}
    }
}

fn accept(app: &mut App, client: &mut impl Api, modal: Modal) -> bool {
    match modal {
        Modal::Help => app.modal = None,
        Modal::SavePreset { buf, kind } => {
            if buf.trim().is_empty() {
                app.message = "type a preset name first (Esc cancels)".into();
                return false;
            }
            app.modal = None;
            save_preset(app, client, buf.trim(), kind);
        }
        Modal::Command(buf) => {
            let matches = palette_matches(&buf);
            let exact = buf.split_whitespace().next().is_some_and(|w| keymap::find_cmd(w).is_some());
            app.modal = None;
            if buf.trim().is_empty() && app.cmd_sel.is_none() {
                return false;
            }
            if !exact && let Some((_, c)) = matches.get(app.cmd_sel.unwrap_or(0)) {
                app.cmd_sel = None;
                if c.args.is_empty() {
                    return execute_command(app, client, c.name);
                }
                app.modal = Some(Modal::Command(format!("{} ", c.name)));
                return false;
            }
            app.cmd_sel = None;
            return execute_command(app, client, &buf);
        }
        Modal::Edit(edit) => {
            if !edit.buf.trim().is_empty() {
                match parse_value(&edit.buf, edit.kind) {
                    Some(v) => apply_edit(app, client, edit.kind, v),
                    None => {
                        app.message = format!("'{}' is not a number", edit.buf);
                        return false;
                    }
                }
            }
            app.modal = None;
        }
        Modal::EqTypePicker { sel } => {
            app.modal = None;
            if let Some(&t) = EQ_TYPES.get(sel) {
                switch_eq(app, client, Request::SetEqType { eq_type: t });
            }
        }
        Modal::Import(buf) => {
            app.modal = None;
            import_file(app, client, &buf);
        }
        Modal::AutoEq { query, .. } if query.trim() != app.autoeq_query || app.autoeq_hits.is_empty() => {
            autoeq_search(app, client, &query, false);
        }
        _ => {
            let Some(p) = picker(app) else { return false };
            let Some((_, value)) = p.items.get(p.sel).cloned() else {
                app.message = "nothing matches".into();
                return false;
            };
            app.modal = None;
            match modal {
                Modal::AddEffect { .. } => {
                    if let Some(kind) = value.strip_prefix("builtin:") {
                        if app.settings.effects.len() < eqx_dsp::MAX_EFFECTS
                            && let Some(e) = EffectSpec::default_for(kind)
                        {
                            app.undo.push(app.snap());
                            app.settings.effects.push(e);
                            app.eff_sel = app.settings.effects.len() - 1;
                            app.param_sel = 0;
                            push(client, app);
                        }
                    } else if let Some(rest) = value.strip_prefix("au:")
                        && let Some((subtype, manufacturer)) = rest.split_once(':')
                    {
                        let req = Request::AddAudioUnit { subtype: subtype.to_string(), manufacturer: manufacturer.to_string() };
                        if let Some(r) = report(app, client.call(&req))
                            && let Some(st) = r.settings
                        {
                            app.undo.push(app.snap());
                            adopt(app, st);
                            app.eff_sel = app.settings.effects.len().saturating_sub(1);
                            app.param_sel = 0;
                        }
                    }
                }
                Modal::QuickPreset { kind, .. } => load_preset(app, client, value, kind),
                Modal::QuickOutput { items, .. } => {
                    if let Some(o) = items.iter().find(|o| o.uid == value) {
                        use_output(app, client, o);
                    }
                }
                Modal::BindDevice { uid, name, kind, .. } => {
                    let preset = (!value.is_empty()).then_some(value);
                    if let Some(r) = report(app, client.call(&Request::SetDeviceProfile { uid, preset: preset.clone(), kind })) {
                        adopt_device_options(app, r);
                        let lbl = if kind == PresetKind::Fx { "FX" } else { "EQ" };
                        app.message = match preset {
                            Some(p) => format!("{name} loads {p} ({lbl})"),
                            None => format!("{name} loads no {lbl} preset"),
                        };
                    }
                }
                Modal::AutoEq { .. } => {
                    if let Some(h) = value.parse::<usize>().ok().and_then(|i| app.autoeq_hits.get(i).cloned()) {
                        autoeq_apply(app, client, h);
                    }
                }
                Modal::Library { .. } => {
                    let out = current_output_name(app);
                    match app.library.get(&value).cloned() {
                        Some(c) => set_correction(app, client, Some(Correction { enabled: true, ..c }), format!("correction: {value} on {out}")),
                        None => set_correction(app, client, None, format!("no correction on {out}")),
                    }
                }
                _ => {}
            }
        }
    }
    false
}

fn subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|n| it.any(|h| h == n))
}

pub fn palette_matches(buf: &str) -> Vec<(&'static Bind, Cmd)> {
    let word = buf.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if buf.contains(char::is_whitespace)
        && let Some(found) = keymap::find_cmd(&word)
    {
        return vec![found];
    }
    let prefix = |c: &Cmd| c.name.starts_with(&word) || c.aliases.contains(&word.as_str());
    keymap::palette().filter(|(_, c)| prefix(c)).chain(keymap::palette().filter(|(_, c)| !prefix(c) && subsequence(&word, c.name))).collect()
}

fn execute_command(app: &mut App, client: &mut impl Api, raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let word = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim();
    match keymap::find_cmd(word) {
        Some((bind, _)) => run(app, client, bind.action, arg, Key { code: KeyCode::Null, ctrl: false }),
        None => {
            app.message = format!("unknown command :{trimmed}");
            false
        }
    }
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
        Tab::Presets => refresh_presets(app, client),
        Tab::Outputs => {
            if let Ok(r) = client.call(&Request::ListOutputs)
                && let Some(list) = r.outputs
            {
                app.outputs = list;
                app.out_sel = app.out_sel.min(app.outputs.len().saturating_sub(1));
            }
            if !app.events_live
                && let Ok(r) = client.call(&Request::ListDeviceProfiles)
                && r.ok
            {
                adopt_device_options(app, r);
            }
            refresh_corrections(app, client);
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
    app.pending.clear();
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
                    app.undo.push(app.snap());
                    app.drag = Some(Drag::CanvasNode { idx });
                } else {
                    let now = Instant::now();
                    let is_dbl = app.last_canvas_click.is_some_and(|(t, c, r)| {
                        now.duration_since(t) < Duration::from_millis(400) && c.abs_diff(ev.column) <= 2 && r.abs_diff(ev.row) <= 1
                    });
                    if is_dbl && app.settings.bands.len() < eqx_dsp::MAX_BANDS {
                        app.last_canvas_click = None;
                        app.tab = Tab::Eq;
                        app.undo.push(app.snap());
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
                    app.undo.push_coalesced(app.snap(), "q");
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
                    app.undo.push(app.snap());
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
                        app.undo.push(app.snap());
                        app.settings.bands[idx].enabled = !app.settings.bands[idx].enabled;
                        push(client, app);
                    }
                    Some(2) => {
                        app.undo.push(app.snap());
                        let b = &mut app.settings.bands[idx];
                        let i = CHANNELS.iter().position(|c| *c == b.channel).unwrap_or(0);
                        b.channel = CHANNELS[(i + 1) % CHANNELS.len()];
                        push(client, app);
                    }
                    Some(3) => {
                        app.undo.push(app.snap());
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
                    app.undo.push(app.snap());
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
                app.preset_kind = PresetKind::Eq;
                if let Some(idx) = row_index(ev.row, h.presets_rect, 1, h.presets_off, app.eq_presets.len()) {
                    app.preset_sel = idx;
                }
            } else if app.tab == Tab::Presets && inside(h.fx_presets_rect, ev.column, ev.row) {
                app.preset_kind = PresetKind::Fx;
                if let Some(idx) = row_index(ev.row, h.fx_presets_rect, 1, h.fx_presets_off, app.fx_presets.len()) {
                    app.fx_preset_sel = idx;
                }
            } else if app.tab == Tab::Outputs
                && inside(h.outputs_rect, ev.column, ev.row)
                && let Some(idx) = row_index(ev.row, h.outputs_rect, 1, h.outputs_off, app.outputs.len())
            {
                app.out_sel = idx;
            } else if app.tab == Tab::Outputs && inside(h.correction_rect, ev.column, ev.row) && ev.row == h.correction_rect.y {
                toggle_correction(app, client);
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => match app.drag {
            Some(Drag::BandCell { kind, idx, start_row, start_val, moved }) => {
                let steps = start_row as i32 - ev.row as i32;
                if steps == 0 && !moved {
                    return;
                }
                if !moved {
                    app.undo.push(app.snap());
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
