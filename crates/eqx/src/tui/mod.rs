pub mod input;
pub mod keymap;
pub mod state;
pub mod theme;
pub mod views;
pub mod widgets;

#[cfg(test)]
mod tests;

use std::io::BufRead;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use eqx_dsp::EqSettings;

use crate::proto::{Client, Request, StateEvent, Status, socket_path};
use crate::tui::input::{adopt_correction, apply_state, apply_status, autoeq_results, disconnected, handle_key, handle_mouse, refresh, refresh_tab_data};
use crate::tui::state::{App, AsyncReq, AsyncRes, Modal};
use crate::tui::theme::load_theme;
use crate::tui::views::draw;

enum SubEvent {
    Status(Box<Status>),
    State(Box<StateEvent>),
    Disconnected,
}

fn spawn_subscriber() -> mpsc::Receiver<SubEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let path = socket_path();
        loop {
            match Client::subscribe_events(&path) {
                Ok(mut reader) => {
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match reader.read_line(&mut line) {
                            Ok(0) => {
                                let _ = tx.send(SubEvent::Disconnected);
                                break;
                            }
                            Ok(_) => {
                                let ev = if let Ok(ev) = serde_json::from_str::<StateEvent>(&line) {
                                    Some(SubEvent::State(Box::new(ev)))
                                } else {
                                    serde_json::from_str::<Status>(&line).ok().map(|st| SubEvent::Status(Box::new(st)))
                                };
                                if let Some(ev) = ev
                                    && tx.send(ev).is_err()
                                {
                                    return;
                                }
                            }
                            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                            Err(_) => {
                                let _ = tx.send(SubEvent::Disconnected);
                                break;
                            }
                        }
                    }
                }
                Err(_) => {
                    if tx.send(SubEvent::Disconnected).is_err() {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
    rx
}

fn spawn_async_worker() -> (mpsc::Sender<AsyncReq>, mpsc::Receiver<AsyncRes>) {
    let (req_tx, req_rx) = mpsc::channel::<AsyncReq>();
    let (res_tx, res_rx) = mpsc::channel::<AsyncRes>();
    std::thread::spawn(move || {
        let mut client = Client::connect().ok();
        while let Ok(req) = req_rx.recv() {
            if client.is_none() {
                client = Client::connect().ok();
            }
            let Some(c) = client.as_mut() else {
                let err = "daemon not reachable".to_string();
                let res = match req {
                    AsyncReq::ListAudioUnits => AsyncRes::AudioUnits(Err(err)),
                    AsyncReq::AutoEqSearch { .. } => AsyncRes::AutoEqSearch(Err(err)),
                    AsyncReq::AutoEqApply { name, .. } => AsyncRes::AutoEqApply { name, res: Err(err) },
                };
                if res_tx.send(res).is_err() {
                    return;
                }
                continue;
            };
            let res = match req {
                AsyncReq::ListAudioUnits => match c.call_with_timeout(&Request::ListAudioUnits, Duration::from_secs(8)) {
                    Ok(r) if r.ok => AsyncRes::AudioUnits(Ok(r.audio_units.unwrap_or_default())),
                    Ok(r) => AsyncRes::AudioUnits(Err(r.error.unwrap_or_else(|| "failed".into()))),
                    Err(e) => AsyncRes::AudioUnits(Err(e)),
                },
                AsyncReq::AutoEqSearch { source, query, refresh } => {
                    match c.call_with_timeout(&Request::OnlineSearch { source, query, refresh }, Duration::from_secs(12)) {
                        Ok(r) if r.ok => AsyncRes::AutoEqSearch(Ok(r.autoeq_hits.unwrap_or_default())),
                        Ok(r) => AsyncRes::AutoEqSearch(Err(r.error.unwrap_or_else(|| "search failed".into()))),
                        Err(e) => AsyncRes::AutoEqSearch(Err(e)),
                    }
                }
                AsyncReq::AutoEqApply { source, path, name, .. } => {
                    match c.call_with_timeout(&Request::OnlineApply { source, path, name: name.clone(), kind: "correction".into() }, Duration::from_secs(12)) {
                        Ok(r) if r.ok => AsyncRes::AutoEqApply { name, res: Ok(Box::new(r)) },
                        Ok(r) => AsyncRes::AutoEqApply { name, res: Err(r.error.unwrap_or_else(|| "apply failed".into())) },
                        Err(e) => AsyncRes::AutoEqApply { name, res: Err(e) },
                    }
                }
            };
            if res_tx.send(res).is_err() {
                return;
            }
        }
    });
    (req_tx, res_rx)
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
    app.theme = load_theme();
    if let Ok(r) = client.call(&Request::ListPresets) {
        app.eq_presets = input::sort_eq_presets(r.eq_presets.or(r.presets).unwrap_or_default());
        app.fx_presets = r.fx_presets.unwrap_or_default();
    }

    let sub_rx = spawn_subscriber();
    let (async_tx, async_rx) = spawn_async_worker();
    app.async_tx = Some(async_tx);

    let mut terminal = ratatui::init();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = crossterm::execute!(std::io::stdout(), DisableMouseCapture);
        prev_hook(info);
    }));
    let _ = crossterm::execute!(std::io::stdout(), EnableMouseCapture);

    let mut last_tab_poll = Instant::now() - Duration::from_secs(5);
    let mut last_refresh = Instant::now();
    let mut was_up = true;

    let exit = loop {
        while let Ok(ev) = sub_rx.try_recv() {
            match ev {
                SubEvent::State(ev) => apply_state(&mut app, *ev),
                SubEvent::Status(st) => {
                    app.update_spectrum_peak(&st.spectrum);
                    apply_status(&mut app, *st);
                    if !was_up {
                        app.last_edit = Instant::now() - Duration::from_secs(10);
                        last_refresh = Instant::now() - Duration::from_secs(10);
                        app.message = "reconnected to daemon".into();
                    }
                    was_up = true;
                }
                SubEvent::Disconnected => {
                    disconnected(&mut app);
                    was_up = false;
                }
            }
        }

        while let Ok(res) = async_rx.try_recv() {
            match res {
                AsyncRes::AudioUnits(Ok(items)) => {
                    if let Some(Modal::AddEffect { au_items, loading, .. }) = &mut app.modal {
                        *au_items = items;
                        *loading = false;
                    }
                }
                AsyncRes::AudioUnits(Err(e)) => {
                    if let Some(Modal::AddEffect { loading, .. }) = &mut app.modal {
                        *loading = false;
                    }
                    app.message = e;
                }
                AsyncRes::AutoEqSearch(Ok(hits)) => autoeq_results(&mut app, hits),
                AsyncRes::AutoEqSearch(Err(e)) => app.message = e,
                AsyncRes::AutoEqApply { name, res: Ok(r) } => {
                    adopt_correction(&mut app, *r);
                    app.message = format!("correction: {name}");
                }
                AsyncRes::AutoEqApply { res: Err(e), .. } => app.message = e,
            }
        }

        if app.status.is_some() && last_refresh.elapsed() >= Duration::from_millis(600) {
            last_refresh = Instant::now();
            refresh(&mut client, &mut app);
        }
        if last_tab_poll.elapsed() >= Duration::from_secs(1) {
            last_tab_poll = Instant::now();
            refresh_tab_data(&mut app, &mut client);
        }

        if terminal.draw(|f| draw(f, &app)).is_err() {
            break 1;
        }
        if event::poll(Duration::from_millis(33)).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(k)) if k.kind == KeyEventKind::Press && handle_key(&mut app, &mut client, k.code, k.modifiers) => break 0,
                Ok(Event::Mouse(m)) => handle_mouse(&mut app, &mut client, m),
                _ => {}
            }
        }
    };

    if app.hold {
        let _ = client.call(&Request::Hold { on: false });
    }
    let _ = crossterm::execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    exit
}
