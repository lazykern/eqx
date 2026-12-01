import AppKit
import Carbon.HIToolbox
import SwiftUI

/// System-wide shortcuts. Each key gets a press handler and an optional release handler.
final class GlobalHotKeys {
    struct Key {
        let keyCode: UInt32
        let modifiers: UInt32
        let pressed: () -> Void
        var released: (() -> Void)? = nil
    }

    nonisolated(unsafe) static var keys: [UInt32: Key] = [:]
    private var refs: [EventHotKeyRef?] = []
    private var handler: EventHandlerRef?

    init(_ keys: [Key]) {
        var specs = [
            EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)),
            EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased)),
        ]
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var hk = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &hk)
            let pressed = GetEventKind(event) == UInt32(kEventHotKeyPressed)
            let id = hk.id
            DispatchQueue.main.async {
                guard let key = GlobalHotKeys.keys[id] else { return }
                if pressed { key.pressed() } else { key.released?() }
            }
            return noErr
        }, 2, &specs, nil, &handler)
        for (i, key) in keys.enumerated() {
            let id = UInt32(i + 1)
            GlobalHotKeys.keys[id] = key
            var ref: EventHotKeyRef?
            RegisterEventHotKey(key.keyCode, key.modifiers, EventHotKeyID(signature: OSType(0x4551_5858), id: id), GetApplicationEventTarget(), 0, &ref)
            refs.append(ref)
        }
    }
}

@main
@MainActor
final class EqxUiApp: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let store = EqxStore()
    var window: NSWindow?
    var statusItem: NSStatusItem?
    var statusMenu: StatusMenuController?
    var isAgent = false
    var managed = false
    var hotKeys: GlobalHotKeys?
    var iconTimer: Timer?

    static func main() {
        if let i = CommandLine.arguments.firstIndex(of: "--write-iconset"), i + 1 < CommandLine.arguments.count {
            exit(PixelArt.writeIconset(to: URL(fileURLWithPath: CommandLine.arguments[i + 1])) ? 0 : 1)
        }
        if let i = CommandLine.arguments.firstIndex(of: "--ui"), i + 1 < CommandLine.arguments.count,
           let style = UiStyle(rawValue: CommandLine.arguments[i + 1].lowercased()) {
            UiPrefs.shared.overrideUiStyle(style)
        } else if let arg = CommandLine.arguments.first(where: { $0.hasPrefix("--ui=") }),
                  let style = UiStyle(rawValue: String(arg.dropFirst("--ui=".count)).lowercased()) {
            UiPrefs.shared.overrideUiStyle(style)
        }
        let app = NSApplication.shared
        let delegate = EqxUiApp()
        delegate.isAgent = CommandLine.arguments.contains("--agent")
        delegate.managed = CommandLine.arguments.contains("--managed")
        app.delegate = delegate
        app.setActivationPolicy(delegate.isAgent ? .accessory : .regular)
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        syncAppearance()
        PixelFont.register()
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            UiPrefs.shared.reload()
            MainActor.assumeIsolated { self?.syncAppearance() }
        }
        NotificationCenter.default.addObserver(forName: .eqxUiStyleChanged, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.syncAppearance() }
        }
        installMainMenu()
        NSApp.applicationIconImage = PixelArt.appIcon(size: 512)
        if isAgent { store.connect() } else { store.start() }
        if isAgent {
            DaemonLauncher.ownsMenuBar = true
            installStatusItem()
            let mods = UInt32(cmdKey | optionKey | controlKey)
            hotKeys = GlobalHotKeys([
                .init(keyCode: UInt32(kVK_ANSI_E), modifiers: mods, pressed: { [weak self] in self?.store.toggleEnabled() }),
                .init(keyCode: UInt32(kVK_ANSI_H), modifiers: mods, pressed: { [weak self] in self?.store.setHoldBypass(true) },
                      released: { [weak self] in self?.store.setHoldBypass(false) }),
                .init(keyCode: UInt32(kVK_ANSI_B), modifiers: mods, pressed: { [weak self] in self?.store.toggleCompareSlot() }),
            ])
            if managed {
                Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { _ in
                    if getppid() == 1 { DispatchQueue.main.async { NSApp.terminate(nil) } }
                }
            }
            if !UserDefaults.standard.bool(forKey: "onboarded") { openWindow() }
        } else {
            openWindow()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        store.endTransientModes(sync: true)
        store.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !isAgent
    }

    func windowWillClose(_ notification: Notification) {
        store.endTransientModes(sync: !isAgent)
        if isAgent {
            NSApp.setActivationPolicy(.accessory)
            store.stop()
        }
    }

    @objc private func performUndo(_ sender: Any?) { store.undo() }
    @objc private func performRedo(_ sender: Any?) { store.redo() }
    @objc private func showSetup(_ sender: Any?) {
        openWindow()
        NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
    }
    @objc private func savePreset(_ sender: Any?) {
        openWindow()
        NotificationCenter.default.post(name: .eqxSavePreset, object: nil)
    }
    @objc private func showPalette(_ sender: Any?) {
        openWindow()
        NotificationCenter.default.post(name: .eqxCommandPalette, object: nil)
    }
    @objc private func toggleEnabled(_ sender: Any?) { store.setEnabled(store.settings.bypass) }
    @objc private func quitAll(_ sender: Any?) { store.confirmQuitAll() }

    private func installMainMenu() {
        let main = NSMenu()

        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: "eqx")
        appMenu.addItem(withTitle: "About eqx", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        let setup = NSMenuItem(title: "Setup Assistant…", action: #selector(showSetup(_:)), keyEquivalent: "")
        setup.target = self
        appMenu.addItem(setup)
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Hide eqx", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        appMenu.addItem(.separator())
        if isAgent {
            let quit = NSMenuItem(title: "Quit eqx…", action: #selector(quitAll(_:)), keyEquivalent: "q")
            quit.target = self
            appMenu.addItem(quit)
        } else {
            appMenu.addItem(withTitle: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        }
        appItem.submenu = appMenu
        main.addItem(appItem)

        let fileItem = NSMenuItem()
        let fileMenu = NSMenu(title: "File")
        let save = NSMenuItem(title: "Save Preset…", action: #selector(savePreset(_:)), keyEquivalent: "s")
        save.target = self
        fileMenu.addItem(save)
        fileMenu.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        fileItem.submenu = fileMenu
        main.addItem(fileItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        let undo = NSMenuItem(title: "Undo", action: #selector(performUndo(_:)), keyEquivalent: "z")
        undo.target = self
        editMenu.addItem(undo)
        let redo = NSMenuItem(title: "Redo", action: #selector(performRedo(_:)), keyEquivalent: "Z")
        redo.target = self
        editMenu.addItem(redo)
        editMenu.addItem(.separator())
        editMenu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu
        main.addItem(editItem)

        let ctlItem = NSMenuItem()
        let ctlMenu = NSMenu(title: "Controls")
        let toggle = NSMenuItem(title: "Turn eqx On/Off", action: #selector(toggleEnabled(_:)), keyEquivalent: "e")
        toggle.keyEquivalentModifierMask = [.command, .option, .control]
        toggle.target = self
        ctlMenu.addItem(toggle)
        let palette = NSMenuItem(title: "Command Palette…", action: #selector(showPalette(_:)), keyEquivalent: "k")
        palette.target = self
        ctlMenu.addItem(palette)
        ctlItem.submenu = ctlMenu
        main.addItem(ctlItem)

        let winItem = NSMenuItem()
        let winMenu = NSMenu(title: "Window")
        winMenu.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        winItem.submenu = winMenu
        main.addItem(winItem)
        NSApp.windowsMenu = winMenu

        NSApp.mainMenu = main
    }

    private func installStatusItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        statusItem = item
        updateIcon()
        iconTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.updateIcon() }
        }
        let controller = StatusMenuController(store: store)
        controller.onOpenEditor = { [weak self] page in
            if let page {
                UserDefaults.standard.set(page.rawValue, forKey: "page")
                NotificationCenter.default.post(name: .eqxSelectPage, object: page)
            }
            DispatchQueue.main.async { self?.openWindow() }
        }
        controller.onClose = { [weak self] in
            DispatchQueue.main.async {
                guard let self, self.window?.isVisible != true else { return }
                self.store.message = ""
                self.store.stop()
            }
        }
        item.menu = controller.menu
        statusMenu = controller
    }

    private var lastIconState = ""

    private func updateIcon() {
        let state = store.menuBarIcon
        guard state.description != lastIconState, let btn = statusItem?.button else { return }
        lastIconState = state.description
        let img = PixelArt.menuBarIcon()
        img.accessibilityDescription = state.description
        btn.image = img
        btn.appearsDisabled = state.dimmed
    }

    private func syncAppearance() {
        let isNative = UiPrefs.shared.uiStyle == .native
        NSApp.appearance = isNative ? nil : NSAppearance(named: .darkAqua)
        window?.backgroundColor = isNative ? .windowBackgroundColor : .black
    }

    private func openWindow() {
        store.start()
        if isAgent { NSApp.setActivationPolicy(.regular) }
        if let w = window {
            syncAppearance()
            w.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let host = NSHostingController(rootView: EqxRootView(store: store))
        host.sceneBridgingOptions = []
        let w = NSWindow(contentViewController: host)
        w.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.backgroundColor = (UiPrefs.shared.uiStyle == .native) ? .windowBackgroundColor : .black
        w.setContentSize(NSSize(width: 1120, height: 760))
        w.minSize = NSSize(width: 820, height: 560)
        w.title = "eqx"
        w.setFrameAutosaveName("eqxMainWindow")
        w.isReleasedWhenClosed = false
        w.delegate = self
        if w.frame.origin == .zero { w.center() }
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        window = w
    }
}

extension Notification.Name {
    static let eqxSelectPage = Notification.Name("eqxSelectPage")
    static let eqxAbout = Notification.Name("eqxAbout")
    static let eqxImportPreset = Notification.Name("eqxImportPreset")
    static let eqxCopyParametric = Notification.Name("eqxCopyParametric")
    static let eqxOpenSettings = Notification.Name("eqxOpenSettings")
    static let eqxUiStyleChanged = Notification.Name("eqxUiStyleChanged")
}
