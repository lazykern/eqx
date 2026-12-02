import AppKit
import SwiftUI

@MainActor
final class StatusMenuController: NSObject, NSMenuDelegate {
    let store: EqxStore
    let menu = NSMenu()
    var onOpenEditor: (Page?) -> Void = { _ in }
    var onClose: () -> Void = {}
    private(set) var openingEditor = false
    private let width: CGFloat = 300

    init(store: EqxStore) {
        self.store = store
        super.init()
        menu.delegate = self
        menu.autoenablesItems = false
    }

    func menuWillOpen(_ menu: NSMenu) {
        openingEditor = false
        store.start()
        UiPrefs.shared.reload()
        rebuild()
    }

    func menuDidClose(_ menu: NSMenu) {
        onClose()
    }

    private func rebuild() {
        menu.removeAllItems()
        menu.addItem(hosted(MenuHeaderView(store: store)))
        for n in store.notices {
            guard let a = n.action, let t = n.actionTitle else { continue }
            menu.addItem(item(t) { [weak self] in self?.store.perform(a) })
        }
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
            addPresetSection(kind: .eq, heading: "EQ Preset", allTitle: "All EQ Presets", activeSubtitle: store.eqType.label)
            addPresetSection(kind: .fx, heading: "Effects", allTitle: "All Effect Presets", activeSubtitle: effectsSubtitle())
            addEffects()
            if !store.apps.isEmpty {
                menu.addItem(.separator())
                menu.addItem(.sectionHeader(title: "Apps"))
                if let callNote = StatusNotice.callsNote(store.calls), store.callsBypass {
                    let it = NSMenuItem(title: callNote, action: nil, keyEquivalent: "")
                    it.isEnabled = false
                    menu.addItem(it)
                }
                for app in store.apps.prefix(5) {
                    menu.addItem(hosted(MenuAppRow(store: store, app: app)))
                }
            }
        }

        menu.addItem(.separator())
        menu.addItem(item("Open eqx…", key: "o") { [weak self] in
            self?.openingEditor = true
            self?.onOpenEditor(nil)
        })
        let terminal = item("Open eqx in Terminal", key: "o") { [weak self] in self?.store.openTerminalEditor() }
        terminal.keyEquivalentModifierMask = [.command, .option]
        terminal.isAlternate = true
        menu.addItem(terminal)
        menu.addItem(item("Quit eqx…", key: "q") { [weak self] in self?.store.confirmQuitAll() })
    }

    private func effectsSubtitle() -> String {
        let total = store.settings.effects.count
        guard total > 0 else { return "No effects" }
        let active = store.settings.effects.filter(\.isEnabled).count
        return "\(active) of \(total) on"
    }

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
        sub.addItem(item("Find Your Headphones…") { [weak self] in
            self?.openingEditor = true
            self?.onOpenEditor(.headphones)
        })

        let parent = NSMenuItem(title: store.currentOutputName, action: nil, keyEquivalent: "")
        parent.image = NSImage(systemSymbolName: DeviceIcon.symbol(for: store.currentOutputName), accessibilityDescription: "Output")
        let detail: String
        if store.deviceBypass {
            detail = "eqx is off for this output"
        } else if let c {
            detail = c.enabled ? "Corrected for \(c.name)" : "\(c.name) (off)"
        } else {
            detail = "No correction"
        }
        if #available(macOS 14.4, *) { parent.subtitle = detail }
        parent.submenu = sub
        menu.addItem(parent)

        if store.deviceBypass {
            let uid = store.currentOutputUid
            if !uid.isEmpty {
                menu.addItem(item("Process This Output") { [weak self] in self?.store.setDeviceOff(uid: uid, off: false) })
            }
        }
    }

    private func addPresetSection(kind: PresetKind, heading: String, allTitle: String, activeSubtitle: String) {
        let yours = store.userPresetsList(for: kind)
        let builtins = store.builtinPresetsList(for: kind)
        let orderedAll = yours + builtins
        guard !orderedAll.isEmpty else { return }
        let activeName = store.presetLabel(for: kind)
        let currentRaw = store.currentPresetName(for: kind)
        let menubarShown = store.menubarPresets(for: kind).filter { $0 != currentRaw }

        menu.addItem(.separator())
        menu.addItem(.sectionHeader(title: heading))

        if kind == .eq {
            let offSuffix = store.isEqPlaying ? "" : " (\(store.eqOffReason))"
            let typeLine = NSMenuItem(title: "EQ type: \(store.eqType.label)\(offSuffix)", action: nil, keyEquivalent: "")
            typeLine.isEnabled = false
            menu.addItem(typeLine)
        }

        let activeItem = NSMenuItem(title: activeName, action: nil, keyEquivalent: "")
        activeItem.state = currentRaw != nil ? .on : .off
        if kind == .eq {
            activeItem.attributedTitle = taggedTitle(activeName, tag: activeSubtitle)
        } else if #available(macOS 14.4, *) {
            activeItem.subtitle = activeSubtitle
        }
        menu.addItem(activeItem)

        for p in menubarShown {
            let it = presetItem(p, kind: kind)
            if kind == .fx, #available(macOS 14.4, *) { it.subtitle = store.presetNote(p, kind: kind) }
            menu.addItem(it)
        }

        let sub = NSMenu()
        sub.autoenablesItems = false
        for group in store.presetLoadGroups(for: kind) {
            sub.addItem(.sectionHeader(title: group.id))
            for p in group.names { sub.addItem(presetItem(p, kind: kind)) }
            sub.addItem(.separator())
        }
        if kind == .eq {
            sub.addItem(item(store.resetActiveEqLabel) { [weak self] in self?.store.resetActiveEq() })
        }
        let showMenu = NSMenu()
        showMenu.autoenablesItems = false
        for p in orderedAll {
            let it = item(p) { [weak self] in self?.store.toggleMenubarPreset(p, kind: kind) }
            it.state = store.isInMenubar(p, kind: kind) ? .on : .off
            showMenu.addItem(it)
        }
        let showItem = NSMenuItem(title: "Show in Menu Bar", action: nil, keyEquivalent: "")
        showItem.submenu = showMenu
        sub.addItem(showItem)

        let allItem = NSMenuItem(title: allTitle, action: nil, keyEquivalent: "")
        allItem.submenu = sub
        menu.addItem(allItem)
    }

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
        add.addItem(item("Edit Effects…") { [weak self] in
            self?.openingEditor = true
            self?.onOpenEditor(.effects)
        })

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

    private func presetItem(_ p: String, kind: PresetKind) -> NSMenuItem {
        let it = item(p) { [weak self] in self?.store.loadPreset(p, kind: kind) }
        it.state = store.currentPresetName(for: kind) == p ? .on : .off
        if kind == .eq {
            it.attributedTitle = taggedTitle(p, tag: store.presetLoadNote(p, kind: .eq) ?? store.presetNote(p, kind: .eq))
        }
        return it
    }

    private func taggedTitle(_ title: String, tag: String) -> NSAttributedString {
        let s = NSMutableAttributedString(string: title, attributes: [
            .font: NSFont.menuFont(ofSize: 0),
        ])
        if !tag.isEmpty {
            s.append(NSAttributedString(string: "   \(tag)", attributes: [
                .font: NSFont.systemFont(ofSize: 11),
                .foregroundColor: NSColor.secondaryLabelColor,
            ]))
        }
        return s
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
