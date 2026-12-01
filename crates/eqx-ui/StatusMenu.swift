import AppKit
import SwiftUI

@MainActor
final class StatusMenuController: NSObject, NSMenuDelegate {
    let store: EqxStore
    let menu = NSMenu()
    var onOpenEditor: (Page?) -> Void = { _ in }
    var onClose: () -> Void = {}
    private var watchTimer: Timer?
    private var signature = ""
    private let width: CGFloat = 300

    init(store: EqxStore) {
        self.store = store
        super.init()
        menu.delegate = self
        menu.autoenablesItems = false
    }

    func menuWillOpen(_ menu: NSMenu) {
        store.refreshNow()
        store.start()
        store.refreshLogin()
        rebuild()
        let t = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.currentSignature() != self.signature else { return }
                self.rebuild()
            }
        }
        RunLoop.main.add(t, forMode: .common)
        watchTimer = t
    }

    func menuDidClose(_ menu: NSMenu) {
        watchTimer?.invalidate()
        watchTimer = nil
        store.message = ""
        onClose()
    }

    private func currentSignature() -> String {
        let outs = store.outputs.map { "\($0.uid)\($0.is_default)" }.joined()
        let c = store.settings.correction.map { "\($0.name)\($0.enabled)" } ?? "-"
        let apps = store.apps.prefix(5).map(\.key).joined()
        return [outs, c, store.library.keys.joined(), store.activePreset, store.presets.joined(), apps,
                "\(store.connected)", "\(store.startAtLogin)", store.suggestion?.hit.name ?? "",
                PinnedPresets.current.joined(separator: ","), "\(store.otherEffectsOnCount)", store.message].joined(separator: "|")
    }

    private func rebuild() {
        signature = currentSignature()
        menu.removeAllItems()
        menu.addItem(hosted(MenuHeaderView(store: store)))
        if !store.message.isEmpty {
            let text = store.message.count > 70 ? String(store.message.prefix(69)) + "…" : store.message
            let err = NSMenuItem(title: text, action: nil, keyEquivalent: "")
            err.toolTip = store.message
            err.image = NSImage(systemSymbolName: "exclamationmark.triangle", accessibilityDescription: "Error")
            err.isEnabled = false
            menu.addItem(err)
        }
        menu.addItem(.separator())

        if store.connected {
            addOutputs()
            menu.addItem(.separator())
            addSound()
            menu.addItem(.separator())
            menu.addItem(.sectionHeader(title: "Effects"))
            for k in EffectKind.quick {
                let row = MenuToggleRow(title: k.title, detail: nil, isOn: Binding(get: { [store] in store.isEffectOn(k) }, set: { [store] in store.setEffect(k, on: $0) }))
                    .help(k.blurb)
                menu.addItem(hosted(row))
            }
            let others = store.otherEffectsOnCount
            if others > 0 {
                menu.addItem(item("\(others) other effect\(others == 1 ? "" : "s") on…") { [weak self] in self?.onOpenEditor(.effects) })
            }
            if !store.apps.isEmpty {
                menu.addItem(.separator())
                menu.addItem(.sectionHeader(title: "Apps"))
                for app in store.apps.prefix(5) {
                    menu.addItem(hosted(MenuAppRow(store: store, app: app)))
                }
            }
        } else {
            let off = NSMenuItem(title: "eqx isn't running", action: nil, keyEquivalent: "")
            off.isEnabled = false
            menu.addItem(off)
            menu.addItem(item("Start eqx") { [weak self] in
                guard let self else { return }
                DaemonLauncher.start(store: self.store)
            })
        }

        menu.addItem(.separator())
        menu.addItem(item("Open eqx…", key: "o") { [weak self] in self?.onOpenEditor(nil) })
        let login = item("Start at Login") { [weak self] in
            guard let self else { return }
            self.store.setStartAtLogin(!self.store.startAtLogin)
        }
        login.state = store.startAtLogin ? .on : .off
        menu.addItem(login)
        menu.addItem(item("Open Editor in Terminal") { [weak self] in self?.store.openTerminalEditor() })
        menu.addItem(.separator())
        menu.addItem(item("Quit eqx…", key: "q") { [weak self] in self?.store.confirmQuitAll() })
    }

    private func addOutputs() {
        menu.addItem(.sectionHeader(title: "Output"))
        for o in store.outputs {
            let it = item(o.name) { [weak self] in self?.store.setOutput(o.uid) }
            it.state = o.is_default ? .on : .off
            menu.addItem(it)
        }

        let c = store.settings.correction
        if c != nil || !store.library.isEmpty {
            let sub = NSMenu()
            sub.autoenablesItems = false
            if let c {
                let on = item("Correction On") { [weak self] in self?.store.setCorrectionEnabled(!c.enabled) }
                on.state = c.enabled ? .on : .off
                sub.addItem(on)
                sub.addItem(.separator())
            }
            sub.addItem(.sectionHeader(title: "Headphones on this output"))
            for saved in store.savedCorrections {
                let it = item(saved.name) { [weak self] in self?.store.useSavedCorrection(saved.name) }
                it.state = c?.name == saved.name ? .on : .off
                sub.addItem(it)
            }
            let none = item("None") { [weak self] in self?.store.setCorrection(nil) }
            none.state = c == nil ? .on : .off
            sub.addItem(none)
            sub.addItem(.separator())
            sub.addItem(item("Find Your Headphones…") { [weak self] in self?.onOpenEditor(.headphones) })

            let parent = NSMenuItem(title: "Headphone Correction", action: nil, keyEquivalent: "")
            let detail = c.map { $0.enabled ? $0.name : "\($0.name) (off)" } ?? "None"
            if #available(macOS 14.4, *) { parent.subtitle = detail } else { parent.title = "Headphone Correction: \(detail)" }
            parent.submenu = sub
            menu.addItem(parent)
        } else if let s = store.suggestion {
            let it = item("Correct for \(s.hit.name)…") { [weak self] in self?.store.applyAutoEq(s.hit) }
            it.toolTip = "Evens out the built-in tuning of \(s.hit.name) using a lab measurement. Optional; turn it off any time."
            it.isEnabled = store.autoEqApplying == nil
            menu.addItem(it)
        }
    }

    private func addSound() {
        menu.addItem(.sectionHeader(title: "Sound"))
        let pinned = PinnedPresets.current.filter { store.presets.contains($0) }
        for p in pinned {
            let it = item(PinnedPresets.menuTitle(p)) { [weak self] in self?.store.loadPreset(p) }
            it.state = store.activePreset == p ? .on : .off
            menu.addItem(it)
        }
        guard !store.presets.isEmpty else { return }
        let sub = NSMenu()
        sub.autoenablesItems = false
        for p in store.presets where !pinned.contains(p) {
            let it = item(p) { [weak self] in self?.store.loadPreset(p) }
            it.state = store.activePreset == p ? .on : .off
            sub.addItem(it)
        }
        if sub.numberOfItems > 0 { sub.addItem(.separator()) }
        let pins = NSMenu()
        pins.autoenablesItems = false
        for p in store.presets {
            let it = item(p) { PinnedPresets.toggle(p) }
            it.state = pinned.contains(p) ? .on : .off
            pins.addItem(it)
        }
        let pinsItem = NSMenuItem(title: "Show in Menu", action: nil, keyEquivalent: "")
        pinsItem.submenu = pins
        sub.addItem(pinsItem)

        let more = NSMenuItem(title: "Presets", action: nil, keyEquivalent: "")
        let active = store.activePreset
        if !active.isEmpty, !pinned.contains(active) {
            if #available(macOS 14.4, *) { more.subtitle = active } else { more.title = "Presets: \(active)" }
        }
        more.submenu = sub
        menu.addItem(more)
    }

    private func item(_ title: String, key: String = "", action: @escaping () -> Void) -> NSMenuItem {
        let it = ClosureMenuItem(title: title, action: #selector(ClosureMenuItem.fire), keyEquivalent: key)
        it.handler = action
        it.target = it
        return it
    }

    private func hosted(_ view: some View) -> NSMenuItem {
        let host = NSHostingView(rootView: view.frame(width: width).environment(\.controlActiveState, .key))
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        let it = NSMenuItem()
        it.view = host
        return it
    }
}

final class ClosureMenuItem: NSMenuItem {
    var handler: (() -> Void)?
    @objc func fire() { handler?() }
}
