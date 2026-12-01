use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSVariableStatusItemLength};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

use crate::proto::{Client, Request};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    ToggleEnabled,
    LoadPreset(String),
    SetOutput(String),
    ToggleLogin,
    OpenGui,
    OpenTui,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub checked: bool,
    pub action: Option<Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item(Item),
    Separator,
    Submenu(String, Vec<Item>),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub reachable: bool,
    pub bypass: bool,
    pub presets: Vec<String>,
    pub outputs: Vec<(String, String, bool)>,
    pub login: bool,
}

fn item(label: &str, checked: bool, action: Option<Action>) -> Item {
    Item { label: label.to_string(), checked, action }
}

pub fn model(s: &State) -> Vec<Entry> {
    if !s.reachable {
        return vec![
            Entry::Item(item("eqx: engine not reachable", false, None)),
            Entry::Separator,
            Entry::Item(item("Quit eqx", false, Some(Action::Quit))),
        ];
    }
    let mut v = vec![
        Entry::Item(item("Equalizer enabled", !s.bypass, Some(Action::ToggleEnabled))),
        Entry::Separator,
        Entry::Submenu("Presets".into(), s.presets.iter().map(|p| item(p, false, Some(Action::LoadPreset(p.clone())))).collect()),
        Entry::Submenu("Output device".into(), s.outputs.iter().map(|(uid, name, def)| item(name, *def, Some(Action::SetOutput(uid.clone())))).collect()),
        Entry::Separator,
        Entry::Item(item("Open Studio UI", false, Some(Action::OpenGui))),
        Entry::Item(item("Open editor in Terminal", false, Some(Action::OpenTui))),
        Entry::Item(item("Start at login", s.login, Some(Action::ToggleLogin))),
        Entry::Separator,
        Entry::Item(item("Quit eqx", false, Some(Action::Quit))),
    ];
    if s.outputs.is_empty() {
        v.retain(|e| !matches!(e, Entry::Submenu(n, _) if n == "Output device"));
    }
    v
}

pub fn fetch_state() -> State {
    let Ok(mut c) = Client::connect() else { return State::default() };
    let Some(settings) = c.call(&Request::Get).ok().and_then(|r| r.settings) else { return State::default() };
    State {
        reachable: true,
        bypass: settings.bypass,
        presets: c.call(&Request::ListPresets).ok().and_then(|r| r.presets).unwrap_or_default(),
        outputs: c.call(&Request::ListOutputs).ok().and_then(|r| r.outputs).unwrap_or_default().into_iter().map(|o| (o.uid, o.name, o.is_default)).collect(),
        login: crate::login_item_enabled(),
    }
}

pub fn perform(a: &Action) -> Result<String, String> {
    match a {
        Action::ToggleEnabled => {
            let mut c = Client::connect()?;
            let mut s = c.call(&Request::Get)?.settings.ok_or("no settings")?;
            s.bypass = !s.bypass;
            let r = c.call(&Request::Set { settings: s.clone() })?;
            if r.ok { Ok(format!("equalizer {}", if s.bypass { "off" } else { "on" })) } else { Err(r.error.unwrap_or_default()) }
        }
        Action::LoadPreset(name) => {
            let r = Client::connect()?.call(&Request::LoadPreset { name: name.clone(), scope: crate::proto::LoadScope::All })?;
            if r.ok { Ok(format!("loaded {name}")) } else { Err(r.error.unwrap_or_default()) }
        }
        Action::SetOutput(uid) => {
            let r = Client::connect()?.call(&Request::SetOutput { uid: uid.clone() })?;
            if r.ok { Ok("output changed".into()) } else { Err(r.error.unwrap_or_default()) }
        }
        Action::ToggleLogin => crate::set_login_item(!crate::login_item_enabled()),
        Action::OpenGui => {
            if crate::launch_ui(&[]) == 0 {
                Ok("opened".into())
            } else {
                Err("eqx-ui binary not found".into())
            }
        }
        Action::OpenTui => {
            let dir = crate::proto::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let exe = std::env::var("HOME").map(|h| format!("{h}/.local/bin/eqx")).unwrap_or_else(|_| "eqx".into());
            let script = dir.join("eqx-tui.command");
            std::fs::write(&script, format!("#!/bin/sh\nexec \"{exe}\" tui\n")).map_err(|e| e.to_string())?;
            let _ = std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755));
            std::process::Command::new("open").arg(&script).status().map_err(|e| e.to_string())?;
            Ok("opened".into())
        }
        Action::Quit => {
            let _ = Client::connect().and_then(|mut c| c.call(&Request::Quit));
            std::process::exit(0)
        }
    }
}

struct Ivars {
    actions: RefCell<Vec<Action>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EqxMenuTarget"]
    #[ivars = Ivars]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    unsafe impl NSMenuDelegate for MenuTarget {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            self.rebuild(menu);
        }
    }

    impl MenuTarget {
        #[unsafe(method(fire:))]
        fn fire(&self, sender: &NSMenuItem) {
            let idx = sender.tag();
            let action = usize::try_from(idx).ok().and_then(|i| self.ivars().actions.borrow().get(i).cloned());
            if let Some(a) = action
                && let Err(e) = perform(&a)
            {
                eprintln!("menu action {a:?} failed: {e}");
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<MenuTarget>().set_ivars(Ivars { actions: RefCell::new(Vec::new()) });
        unsafe { msg_send![super(this), init] }
    }

    fn make_item(&self, mtm: MainThreadMarker, it: &Item) -> Retained<NSMenuItem> {
        let title = NSString::from_str(&it.label);
        let mi = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc::<NSMenuItem>(), &title, if it.action.is_some() { Some(sel!(fire:)) } else { None }, &NSString::from_str("")) };
        if let Some(a) = &it.action {
            let mut acts = self.ivars().actions.borrow_mut();
            mi.setTag(acts.len() as isize);
            acts.push(a.clone());
            unsafe { mi.setTarget(Some(self.as_ref())) };
        } else {
            mi.setEnabled(false);
        }
        mi.setState(if it.checked { 1 } else { 0 });
        mi
    }

    fn rebuild(&self, menu: &NSMenu) {
        let mtm = MainThreadMarker::new().expect("menu update on main thread");
        self.ivars().actions.borrow_mut().clear();
        menu.removeAllItems();
        for e in model(&fetch_state()) {
            match e {
                Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                Entry::Item(it) => menu.addItem(&self.make_item(mtm, &it)),
                Entry::Submenu(name, items) => {
                    let parent = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc::<NSMenuItem>(), &NSString::from_str(&name), None, &NSString::from_str("")) };
                    let sub = NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &NSString::from_str(&name));
                    for it in &items {
                        sub.addItem(&self.make_item(mtm, it));
                    }
                    parent.setSubmenu(Some(&sub));
                    menu.addItem(&parent);
                }
            }
        }
    }
}

pub struct MenuBar {
    pub menu: Retained<NSMenu>,
    target: Retained<MenuTarget>,
    _status: Retained<objc2_app_kit::NSStatusItem>,
}

impl MenuBar {
    pub fn titles(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..self.menu.numberOfItems() {
            if let Some(it) = self.menu.itemAtIndex(i) {
                out.push(it.title().to_string());
            }
        }
        out
    }

    pub fn refresh(&self) {
        self.target.rebuild(&self.menu);
    }
}

pub fn install(mtm: MainThreadMarker) -> MenuBar {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let target = MenuTarget::new(mtm);
    let menu = NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &NSString::from_str("eqx"));
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        let img = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("slider.vertical.3"), Some(&NSString::from_str("eqx equalizer")));
        match img {
            Some(i) => button.setImage(Some(&i)),
            None => button.setTitle(&NSString::from_str("EQ")),
        }
    }
    status.setMenu(Some(&menu));
    target.rebuild(&menu);
    MenuBar { menu, target, _status: status }
}

pub fn run_main(mtm: MainThreadMarker) -> ! {
    let _bar = install(mtm);
    NSApplication::sharedApplication(mtm).run();
    std::process::exit(0);
}

#[allow(dead_code)]
fn _assert_any(_: &AnyObject) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            reachable: true,
            bypass: false,
            presets: vec!["Flat".into(), "Bass boost".into()],
            outputs: vec![("BuiltInSpeakerDevice".into(), "MacBook Pro Speakers".into(), false), ("A0:output".into(), "Headset".into(), true)],
            login: true,
        }
    }

    #[test]
    fn model_reflects_state() {
        let m = model(&state());
        let Entry::Item(first) = &m[0] else { panic!() };
        assert_eq!((first.label.as_str(), first.checked), ("Equalizer enabled", true));
        let Some(Entry::Submenu(_, presets)) = m.iter().find(|e| matches!(e, Entry::Submenu(n, _) if n == "Presets")) else { panic!() };
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1].action, Some(Action::LoadPreset("Bass boost".into())));
        let Some(Entry::Submenu(_, outs)) = m.iter().find(|e| matches!(e, Entry::Submenu(n, _) if n == "Output device")) else { panic!() };
        assert_eq!(outs.iter().filter(|o| o.checked).map(|o| o.label.as_str()).collect::<Vec<_>>(), vec!["Headset"]);
        assert!(m.iter().any(|e| matches!(e, Entry::Item(i) if i.label == "Start at login" && i.checked)));
        let mut bypassed = state();
        bypassed.bypass = true;
        assert!(matches!(&model(&bypassed)[0], Entry::Item(i) if !i.checked));
    }

    #[test]
    fn model_when_daemon_unreachable_only_offers_quit() {
        let m = model(&State::default());
        assert_eq!(m.len(), 3);
        assert!(matches!(&m[2], Entry::Item(i) if i.action == Some(Action::Quit)));
        assert!(matches!(&m[0], Entry::Item(i) if i.action.is_none()));
    }

    #[test]
    fn output_submenu_omitted_without_outputs_and_every_action_item_has_a_label() {
        let mut s = state();
        s.outputs.clear();
        assert!(!model(&s).iter().any(|e| matches!(e, Entry::Submenu(n, _) if n == "Output device")));
        for e in model(&state()) {
            match e {
                Entry::Item(i) => assert!(!i.label.is_empty()),
                Entry::Submenu(n, items) => assert!(!n.is_empty() && items.iter().all(|i| !i.label.is_empty())),
                Entry::Separator => {}
            }
        }
    }
}
