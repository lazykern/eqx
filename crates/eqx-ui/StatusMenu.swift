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
        store.refreshForMenu()
        store.start()
        UiPrefs.shared.reload()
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
        onClose()
    }

    private func currentSignature() -> String {
        let outs = store.outputs.map { "\($0.uid)\($0.is_default)" }.joined()
        let c = store.settings.correction.map { "\($0.name)\($0.enabled)" } ?? "-"
        let apps = store.apps.prefix(5).map(\.key).joined()
        let fx = store.settings.effects.map { "\($0.title)\($0.isEnabled)" }.joined()
        return [outs, c, store.library.keys.joined(), store.activePreset, store.presets.joined(), apps, fx,
                "\(store.connected)", store.suggestion?.hit.name ?? "", UiPrefs.shared.accent,
                PinnedPresets.current.joined(separator: ","), store.message].joined(separator: "|")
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
            addOutput()
            addSound()
            addEffects()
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
        let terminal = item("Open eqx in Terminal", key: "o") { [weak self] in self?.store.openTerminalEditor() }
        terminal.keyEquivalentModifierMask = [.command, .option]
        terminal.isAlternate = true
        menu.addItem(terminal)
        menu.addItem(item("Quit eqx…", key: "q") { [weak self] in self?.store.confirmQuitAll() })
    }

    /// One row: the current output, with the headphone correction as its subtitle. Everything else is in the submenu.
    private func addOutput() {
        let c = store.settings.correction
        let sub = NSMenu()
        sub.autoenablesItems = false
        sub.addItem(.sectionHeader(title: "Output"))
        for o in store.outputs {
            let it = item(o.name) { [weak self] in self?.store.setOutput(o.uid) }
            it.state = o.is_default ? .on : .off
            sub.addItem(it)
        }
        sub.addItem(.separator())
        sub.addItem(.sectionHeader(title: "Headphone Correction"))
        if let c {
            let on = item("Correction On") { [weak self] in self?.store.setCorrectionEnabled(!c.enabled) }
            on.state = c.enabled ? .on : .off
            sub.addItem(on)
        }
        for saved in store.savedCorrections {
            let it = item(saved.name) { [weak self] in self?.store.useSavedCorrection(saved.name) }
            it.state = c?.name == saved.name ? .on : .off
            sub.addItem(it)
        }
        if c != nil || !store.library.isEmpty {
            let none = item("None") { [weak self] in self?.store.setCorrection(nil) }
            none.state = c == nil ? .on : .off
            sub.addItem(none)
        }
        if c == nil, let s = store.suggestion {
            let it = item("Correct for \(s.hit.name)") { [weak self] in self?.store.applyAutoEq(s.hit) }
            it.toolTip = "Evens out the built-in tuning of \(s.hit.name) using a lab measurement. Optional; turn it off any time."
            it.isEnabled = store.autoEqApplying == nil
            sub.addItem(it)
        }
        sub.addItem(item("Find Your Headphones…") { [weak self] in self?.onOpenEditor(.headphones) })

        let parent = NSMenuItem(title: store.currentOutputName, action: nil, keyEquivalent: "")
        parent.image = NSImage(systemSymbolName: DeviceIcon.symbol(for: store.currentOutputName), accessibilityDescription: "Output")
        if let c {
            let detail = c.enabled ? c.name : "\(c.name) (off)"
            if #available(macOS 14.4, *) { parent.subtitle = detail } else { parent.title += " · \(detail)" }
        }
        parent.submenu = sub
        menu.addItem(parent)
    }

    /// The active preset as one row, then only the presets the user pinned.
    private func addSound() {
        guard !store.presets.isEmpty else { return }
        let active = store.activePreset
        let pinned = PinnedPresets.current.filter { store.presets.contains($0) }

        let sub = NSMenu()
        sub.autoenablesItems = false
        if !store.userPresets.isEmpty {
            sub.addItem(.sectionHeader(title: "Saved"))
            for p in store.userPresets { sub.addItem(presetItem(p)) }
            sub.addItem(.separator())
        }
        sub.addItem(.sectionHeader(title: "Built-in"))
        for p in BuiltinPresets.all where store.presets.contains(p) { sub.addItem(presetItem(p)) }
        sub.addItem(.separator())
        let pins = NSMenu()
        pins.autoenablesItems = false
        for p in store.presets {
            let it = item(p) { PinnedPresets.toggle(p) }
            it.state = pinned.contains(p) ? .on : .off
            pins.addItem(it)
        }
        let pinsItem = NSMenuItem(title: "Pin to Menu", action: nil, keyEquivalent: "")
        pinsItem.submenu = pins
        sub.addItem(pinsItem)

        let parent = NSMenuItem(title: active.isEmpty ? "Sound" : active, action: nil, keyEquivalent: "")
        parent.image = NSImage(systemSymbolName: "slider.vertical.3", accessibilityDescription: "Sound preset")
        parent.submenu = sub
        menu.addItem(parent)

        for p in pinned where p != active {
            let it = presetItem(p)
            it.indentationLevel = 1
            menu.addItem(it)
        }
    }

    /// Toggles only for effects in the chain; the rest stay in a submenu.
    private func addEffects() {
        let chain = store.settings.effects
        let inChain = Set(chain.map(\.kind))
        let add = NSMenu()
        add.autoenablesItems = false
        for k in EffectKind.builtins where !inChain.contains(k) {
            let it = item(k.title) { [weak self] in self?.store.setEffect(k, on: true) }
            it.toolTip = k.blurb
            add.addItem(it)
        }
        add.addItem(.separator())
        add.addItem(item("Edit Effects…") { [weak self] in self?.onOpenEditor(.effects) })

        menu.addItem(.separator())
        if chain.isEmpty {
            let parent = NSMenuItem(title: "Effects", action: nil, keyEquivalent: "")
            parent.image = NSImage(systemSymbolName: "wand.and.stars", accessibilityDescription: "Effects")
            parent.submenu = add
            menu.addItem(parent)
            return
        }
        menu.addItem(.sectionHeader(title: "Effects"))
        for (i, fx) in chain.enumerated() {
            let row = MenuToggleRow(title: fx.title, detail: nil, isOn: Binding(get: { [store] in
                i < store.settings.effects.count && store.settings.effects[i].isEnabled
            }, set: { [store] in store.setEffectEnabled(at: i, on: $0) }))
                .help(fx.kind.blurb)
            menu.addItem(hosted(row))
        }
        let parent = NSMenuItem(title: "Add Effect", action: nil, keyEquivalent: "")
        parent.submenu = add
        menu.addItem(parent)
    }

    private func presetItem(_ p: String) -> NSMenuItem {
        let it = item(p) { [weak self] in self?.store.loadPreset(p) }
        it.state = store.activePreset == p ? .on : .off
        return it
    }

    private func item(_ title: String, key: String = "", action: @escaping () -> Void) -> NSMenuItem {
        let it = ClosureMenuItem(title: title, action: #selector(ClosureMenuItem.fire), keyEquivalent: key)
        it.handler = action
        it.target = it
        return it
    }

    private func hosted(_ view: some View) -> NSMenuItem {
        let host = NSHostingView(rootView: view.frame(width: width).tint(Palette.accent).environment(\.controlActiveState, .key))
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
