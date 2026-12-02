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
final class EqxUiApp: NSObject, NSApplicationDelegate, NSWindowDelegate, NSMenuItemValidation {
    let store = EqxStore()
    var window: NSWindow?
    var statusItem: NSStatusItem?
    var statusMenu: StatusMenuController?
    var isAgent = false
    var managed = false
    var hotKeys: GlobalHotKeys?
    var iconTimer: Timer?
    private var undoMenuItem: NSMenuItem?
    private var redoMenuItem: NSMenuItem?
    private var changeTypeMenuItem: NSMenuItem?
    nonisolated(unsafe) private static var instanceLockFd: Int32 = -1
    private static var instanceLockPath: String = ""

    private static func acquireSingleInstanceLock(isAgent: Bool) {
        let home = ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()
        let dir = URL(fileURLWithPath: home).appendingPathComponent(".config/eqx", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let lockPath = dir.appendingPathComponent("ui.lock").path
        instanceLockPath = lockPath
        let fd = open(lockPath, O_CREAT | O_RDWR, 0o644)
        guard fd >= 0 else { return }
        if flock(fd, LOCK_EX | LOCK_NB) != 0 {
            close(fd)
            if !isAgent {
                DistributedNotificationCenter.default().postNotificationName(
                    .eqxOpenWindowDistributed,
                    object: lockPath,
                    userInfo: nil,
                    deliverImmediately: true
                )
            }
            exit(0)
        }
        instanceLockFd = fd
    }

    static func main() {
        if let i = CommandLine.arguments.firstIndex(of: "--write-iconset"), i + 1 < CommandLine.arguments.count {
            exit(PixelArt.writeIconset(to: URL(fileURLWithPath: CommandLine.arguments[i + 1])) ? 0 : 1)
        }
        let isAgent = CommandLine.arguments.contains("--agent")
        acquireSingleInstanceLock(isAgent: isAgent)
        if let i = CommandLine.arguments.firstIndex(of: "--ui"), i + 1 < CommandLine.arguments.count,
           let style = UiStyle.parse(CommandLine.arguments[i + 1]) {
            UiPrefs.shared.overrideUiStyle(style)
        } else if let arg = CommandLine.arguments.first(where: { $0.hasPrefix("--ui=") }),
                  let style = UiStyle.parse(String(arg.dropFirst("--ui=".count))) {
            UiPrefs.shared.overrideUiStyle(style)
        }
        let app = NSApplication.shared
        let delegate = EqxUiApp()
        delegate.isAgent = isAgent
        delegate.managed = CommandLine.arguments.contains("--managed")
        app.delegate = delegate
        app.setActivationPolicy(delegate.isAgent ? .accessory : .regular)
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        syncAppearance()
        PixelFont.register()
        if !Self.instanceLockPath.isEmpty {
            DistributedNotificationCenter.default().addObserver(
                forName: .eqxOpenWindowDistributed,
                object: Self.instanceLockPath,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.openWindow() }
            }
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            UiPrefs.shared.reload()
            MainActor.assumeIsolated { self?.syncAppearance() }
        }
        NotificationCenter.default.addObserver(forName: .eqxUiStyleChanged, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.syncAppearance() }
        }
        installMainMenu()
        if Bundle.main.bundleURL.pathExtension != "app" {
            NSApp.applicationIconImage = PixelArt.appIcon(size: 512)
        }
        store.connect()
        DaemonLauncher.ownsMenuBar = true
        if !managed {
            DaemonLauncher.startIfNeeded(store: store)
        }
        installStatusItem()
        let mods = UInt32(cmdKey | optionKey | controlKey)
        hotKeys = GlobalHotKeys([
            .init(keyCode: UInt32(kVK_ANSI_E), modifiers: mods, pressed: { [weak self] in
                guard let s = self?.store else { return }
                s.setEnabled(s.settings.bypass)
            }),
            .init(keyCode: UInt32(kVK_ANSI_H), modifiers: mods, pressed: { [weak self] in self?.store.setHoldBypass(true) },
                  released: { [weak self] in self?.store.setHoldBypass(false) }),
            .init(keyCode: UInt32(kVK_ANSI_B), modifiers: mods, pressed: { [weak self] in self?.store.toggleCompareSlot() }),
            .init(keyCode: UInt32(kVK_UpArrow), modifiers: mods, pressed: { [weak self] in self?.store.stepMasterVolume(delta: 2.0) }),
            .init(keyCode: UInt32(kVK_DownArrow), modifiers: mods, pressed: { [weak self] in self?.store.stepMasterVolume(delta: -2.0) }),
        ])
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            guard let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
                  let bid = app.bundleIdentifier else { return }
            MainActor.assumeIsolated { self?.store.reportFrontApp(bundleId: bid) }
        }
        if let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier {
            store.reportFrontApp(bundleId: front)
        }
        if managed {
            Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { _ in
                if getppid() == 1 {
                    DispatchQueue.main.async {
                        if !DaemonLauncher.keepAliveOnDaemonStop { NSApp.terminate(nil) }
                    }
                }
            }
        }
        if !isAgent || !UserDefaults.standard.bool(forKey: "onboarded") || CommandLine.arguments.contains("--open") {
            openWindow()
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls {
            handleUrl(url)
        }
    }

    private func handleUrl(_ url: URL) {
        guard url.scheme?.lowercased() == "eqx" else { return }
        let host = (url.host ?? "").lowercased()
        let parts = url.pathComponents.filter { $0 != "/" }
        let query = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let param = { (k: String) -> String? in query.first(where: { $0.name == k })?.value }

        switch host {
        case "open":
            openWindow()
        case "toggle":
            store.toggleEnabled()
        case "bypass":
            if let on = param("on") {
                store.setEnabled(!(on == "1" || on.lowercased() == "true"))
            } else {
                store.toggleEnabled()
            }
        case "preset":
            if let name = parts.first, !name.isEmpty {
                let kind = param("kind") == "fx" ? "fx" : "eq"
                DispatchQueue.global(qos: .userInitiated).async {
                    _ = SocketClient.call(["cmd": "load_preset", "name": name, "kind": kind])
                }
            }
        case "volume":
            if let dbStr = param("db"), let db = Double(dbStr) {
                store.setMasterVolume(db: db)
            } else if let deltaStr = param("delta"), let delta = Double(deltaStr) {
                store.stepMasterVolume(delta: delta)
            }
        case "compare":
            let slot = parts.first?.lowercased()
            DispatchQueue.global(qos: .userInitiated).async {
                if slot == "a" || slot == "b" {
                    _ = SocketClient.call(["cmd": "compare", "slot": slot!])
                } else if slot == "off" {
                    _ = SocketClient.call(["cmd": "compare"])
                }
            }
        default:
            break
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        store.endTransientModes(sync: true)
        store.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        openWindow()
        return true
    }

    func windowWillClose(_ notification: Notification) {
        store.endTransientModes(sync: false)
        NSApp.setActivationPolicy(.accessory)
        store.stop()
    }

    func windowDidResize(_ notification: Notification) { layoutTrafficLightsSoon() }
    func windowDidEndLiveResize(_ notification: Notification) { layoutTrafficLightsSoon() }
    func windowDidBecomeKey(_ notification: Notification) { layoutTrafficLightsSoon() }
    func windowDidExitFullScreen(_ notification: Notification) { layoutTrafficLightsSoon() }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item === undoMenuItem {
            if let tv = NSApp.keyWindow?.firstResponder as? NSTextView {
                item.title = "Undo"
                return tv.undoManager?.canUndo ?? false
            }
            item.title = store.undoActionName.map { "Undo \($0)" } ?? "Undo"
            return store.canUndo
        }
        if item === redoMenuItem {
            if let tv = NSApp.keyWindow?.firstResponder as? NSTextView {
                item.title = "Redo"
                return tv.undoManager?.canRedo ?? false
            }
            item.title = store.redoActionName.map { "Redo \($0)" } ?? "Redo"
            return store.canRedo
        }
        if item === changeTypeMenuItem {
            return store.connected
        }
        return true
    }

    @objc private func performUndo(_ sender: Any?) {
        if let tv = NSApp.keyWindow?.firstResponder as? NSTextView {
            tv.undoManager?.undo()
            return
        }
        store.undo()
    }
    @objc private func performRedo(_ sender: Any?) {
        if let tv = NSApp.keyWindow?.firstResponder as? NSTextView {
            tv.undoManager?.redo()
            return
        }
        store.redo()
    }
    @objc private func changeEqType(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .eqxOpenTypePicker, object: nil)
        }
    }
    @objc private func showAbout(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .eqxAbout, object: nil)
        }
    }
    @objc private func showSetup(_ sender: Any?) {
        openWindow()
        NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
    }
    @objc private func savePreset(_ sender: Any?) {
        openWindow()
        NotificationCenter.default.post(name: .eqxSavePreset, object: nil)
    }
    @objc private func importPresetFile(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxImportPreset, object: nil) }
    }
    @objc private func importPresetClipboard(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxImportClipboard, object: nil) }
    }
    @objc private func exportEqPreset(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxExportEq, object: nil) }
    }
    @objc private func exportFirWav(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxExportFir, object: nil) }
    }
    @objc private func exportFxPreset(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxExportFx, object: nil) }
    }
    @objc private func exportCorrectionFile(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxExportCorrection, object: nil) }
    }
    @objc private func exportBackupFile(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxExportBackup, object: nil) }
    }
    @objc private func importBackupFile(_ sender: Any?) {
        openWindow()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .eqxImportBackup, object: nil) }
    }
    @objc private func toggleEnabled(_ sender: Any?) { store.setEnabled(store.settings.bypass) }
    @objc private func quitAll(_ sender: Any?) { store.confirmQuitAll() }

    private func installMainMenu() {
        let main = NSMenu()

        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: "eqx")
        let about = NSMenuItem(title: "About eqx", action: #selector(showAbout(_:)), keyEquivalent: "")
        about.target = self
        appMenu.addItem(about)
        appMenu.addItem(.separator())
        let setup = NSMenuItem(title: "Setup Assistant…", action: #selector(showSetup(_:)), keyEquivalent: "")
        setup.target = self
        appMenu.addItem(setup)
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Hide eqx", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        appMenu.addItem(.separator())
        let quit = NSMenuItem(title: "Quit eqx…", action: #selector(quitAll(_:)), keyEquivalent: "q")
        quit.target = self
        appMenu.addItem(quit)
        appItem.submenu = appMenu
        main.addItem(appItem)

        let fileItem = NSMenuItem()
        let fileMenu = NSMenu(title: "File")
        let save = NSMenuItem(title: "Save Preset…", action: #selector(savePreset(_:)), keyEquivalent: "s")
        save.target = self
        fileMenu.addItem(save)
        fileMenu.addItem(.separator())
        let impFile = NSMenuItem(title: "Import Preset…", action: #selector(importPresetFile(_:)), keyEquivalent: "i")
        impFile.target = self
        fileMenu.addItem(impFile)
        let impClip = NSMenuItem(title: "Import Preset from Clipboard…", action: #selector(importPresetClipboard(_:)), keyEquivalent: "")
        impClip.target = self
        fileMenu.addItem(impClip)
        fileMenu.addItem(.separator())
        let expEq = NSMenuItem(title: "Export EQ Preset…", action: #selector(exportEqPreset(_:)), keyEquivalent: "")
        expEq.target = self
        fileMenu.addItem(expEq)
        let expFir = NSMenuItem(title: "Export EQ as FIR Impulse (.wav)…", action: #selector(exportFirWav(_:)), keyEquivalent: "")
        expFir.target = self
        fileMenu.addItem(expFir)
        let expFx = NSMenuItem(title: "Export Effects Preset…", action: #selector(exportFxPreset(_:)), keyEquivalent: "")
        expFx.target = self
        fileMenu.addItem(expFx)
        let expCorr = NSMenuItem(title: "Export Headphone Correction…", action: #selector(exportCorrectionFile(_:)), keyEquivalent: "")
        expCorr.target = self
        fileMenu.addItem(expCorr)
        fileMenu.addItem(.separator())
        let expBak = NSMenuItem(title: "Export Backup…", action: #selector(exportBackupFile(_:)), keyEquivalent: "")
        expBak.target = self
        fileMenu.addItem(expBak)
        let impBak = NSMenuItem(title: "Import Backup…", action: #selector(importBackupFile(_:)), keyEquivalent: "")
        impBak.target = self
        fileMenu.addItem(impBak)
        fileMenu.addItem(.separator())
        fileMenu.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        fileItem.submenu = fileMenu
        main.addItem(fileItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        let undo = NSMenuItem(title: "Undo", action: #selector(performUndo(_:)), keyEquivalent: "z")
        undo.target = self
        undoMenuItem = undo
        editMenu.addItem(undo)
        let redo = NSMenuItem(title: "Redo", action: #selector(performRedo(_:)), keyEquivalent: "Z")
        redo.target = self
        redoMenuItem = redo
        editMenu.addItem(redo)
        editMenu.addItem(.separator())
        editMenu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu
        main.addItem(editItem)

        let viewItem = NSMenuItem()
        let viewMenu = NSMenu(title: "View")
        let changeType = NSMenuItem(title: "Change EQ Type…", action: #selector(changeEqType(_:)), keyEquivalent: "")
        changeType.target = self
        changeTypeMenuItem = changeType
        viewMenu.addItem(changeType)
        viewMenu.addItem(.separator())
        viewItem.submenu = viewMenu
        main.addItem(viewItem)

        let ctlItem = NSMenuItem()
        let ctlMenu = NSMenu(title: "Controls")
        let toggle = NSMenuItem(title: "Turn eqx On/Off", action: #selector(toggleEnabled(_:)), keyEquivalent: "e")
        toggle.keyEquivalentModifierMask = [.command, .option, .control]
        toggle.target = self
        ctlMenu.addItem(toggle)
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
        controller.onClose = { [weak self, weak controller] in
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
                guard let self, controller?.openingEditor != true, self.window?.isVisible != true else { return }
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
        window?.titlebarAppearsTransparent = !isNative
        window?.titleVisibility = isNative ? .visible : .hidden
        layoutTrafficLightsSoon()
    }

    private func layoutTrafficLightsSoon() {
        DispatchQueue.main.async { [weak self] in
            self?.layoutTrafficLights()
        }
    }

    private func layoutTrafficLights() {
        guard let w = window, !w.styleMask.contains(.fullScreen), UiPrefs.shared.uiStyle != .native else { return }
        let style = UiPrefs.shared.uiStyle
        let headerH: CGFloat = style == .native ? 52 : 44
        guard let close = w.standardWindowButton(.closeButton),
              let mini = w.standardWindowButton(.miniaturizeButton),
              let zoom = w.standardWindowButton(.zoomButton),
              let titlebarView = close.superview else { return }
        if let container = titlebarView.superview {
            var cf = container.frame
            cf.size.height = headerH
            cf.origin.y = w.frame.height - headerH
            container.frame = cf
            titlebarView.frame = container.bounds
        }
        let xs: [CGFloat] = style == .native ? [18, 38, 58] : [16, 36, 56]
        for (idx, btn) in [close, mini, zoom].enumerated() {
            let y = ((headerH - btn.frame.height) / 2.0).rounded()
            btn.setFrameOrigin(NSPoint(x: xs[idx], y: y))
        }
    }

    private func openWindow() {
        store.start()
        NSApp.setActivationPolicy(.regular)
        if let w = window {
            syncAppearance()
            if w.isMiniaturized { w.deminiaturize(nil) }
            if !NSScreen.screens.contains(where: { $0.visibleFrame.intersects(w.frame) }) {
                w.center()
            }
            w.orderFrontRegardless()
            w.makeKeyAndOrderFront(nil)
            activateWindow(w)
            return
        }
        let host = NSHostingController(rootView: EqxRootView(store: store))
        host.sceneBridgingOptions = []
        let w = NSWindow(contentViewController: host)
        let isNative = UiPrefs.shared.uiStyle == .native
        w.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
        w.titlebarAppearsTransparent = !isNative
        w.titleVisibility = isNative ? .visible : .hidden
        w.backgroundColor = isNative ? .windowBackgroundColor : .black
        w.setContentSize(NSSize(width: 1120, height: 760))
        w.minSize = NSSize(width: 820, height: 560)
        w.title = "eqx"
        w.setFrameAutosaveName("eqxMainWindow")
        w.isReleasedWhenClosed = false
        w.delegate = self
        if w.frame.origin == .zero || !NSScreen.screens.contains(where: { $0.visibleFrame.intersects(w.frame) }) {
            w.center()
        }
        w.orderFrontRegardless()
        w.makeKeyAndOrderFront(nil)
        activateWindow(w)
        window = w
        layoutTrafficLights()
        layoutTrafficLightsSoon()
    }

    private func activateWindow(_ w: NSWindow) {
        NSRunningApplication.current.activate(options: [.activateAllWindows])
        NSApp.activate(ignoringOtherApps: true)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self, weak w] in
            w?.makeKeyAndOrderFront(nil)
            self?.layoutTrafficLights()
            NSRunningApplication.current.activate(options: [.activateAllWindows])
            NSApp.activate(ignoringOtherApps: true)
        }
    }
}

extension Notification.Name {
    static let eqxSelectPage = Notification.Name("eqxSelectPage")
    static let eqxAbout = Notification.Name("eqxAbout")
    static let eqxImportPreset = Notification.Name("eqxImportPreset")
    static let eqxImportClipboard = Notification.Name("eqxImportClipboard")
    static let eqxExportEq = Notification.Name("eqxExportEq")
    static let eqxExportFir = Notification.Name("eqxExportFir")
    static let eqxExportFx = Notification.Name("eqxExportFx")
    static let eqxExportCorrection = Notification.Name("eqxExportCorrection")
    static let eqxExportBackup = Notification.Name("eqxExportBackup")
    static let eqxImportBackup = Notification.Name("eqxImportBackup")
    static let eqxCopyParametric = Notification.Name("eqxCopyParametric")
    static let eqxOpenSettings = Notification.Name("eqxOpenSettings")
    static let eqxUiStyleChanged = Notification.Name("eqxUiStyleChanged")
    static let eqxShowOnboarding = Notification.Name("eqxShowOnboarding")
    static let eqxSavePreset = Notification.Name("eqxSavePreset")
    static let eqxOpenTypePicker = Notification.Name("eqxOpenTypePicker")
    static let eqxOpenWindowDistributed = Notification.Name("com.eqx.openWindow")
}
