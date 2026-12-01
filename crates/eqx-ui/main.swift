import AppKit
import Carbon.HIToolbox
import SwiftUI

final class GlobalHotKey {
    nonisolated(unsafe) static var action: (() -> Void)?
    private var ref: EventHotKeyRef?
    private var handler: EventHandlerRef?

    init(keyCode: UInt32, modifiers: UInt32) {
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, _ in
            DispatchQueue.main.async { GlobalHotKey.action?() }
            return noErr
        }, 1, &spec, nil, &handler)
        let id = EventHotKeyID(signature: OSType(0x4551_5858), id: 1)
        RegisterEventHotKey(keyCode, modifiers, id, GetApplicationEventTarget(), 0, &ref)
    }
}

@main
@MainActor
final class EqxUiApp: NSObject, NSApplicationDelegate, NSWindowDelegate, NSPopoverDelegate {
    let store = EqxStore()
    var window: NSWindow?
    var statusItem: NSStatusItem?
    var popover: NSPopover?
    var isAgent = false
    var managed = false
    var hotKey: GlobalHotKey?
    var iconTimer: Timer?

    static func main() {
        let app = NSApplication.shared
        let delegate = EqxUiApp()
        delegate.isAgent = CommandLine.arguments.contains("--popover")
        delegate.managed = CommandLine.arguments.contains("--managed")
        app.delegate = delegate
        app.setActivationPolicy(delegate.isAgent ? .accessory : .regular)
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        installMainMenu()
        if isAgent { store.refreshAll() } else { store.start() }
        if isAgent {
            installStatusItem()
            GlobalHotKey.action = { [weak self] in self?.store.toggleEnabledFromDaemon() }
            hotKey = GlobalHotKey(keyCode: UInt32(kVK_ANSI_E), modifiers: UInt32(cmdKey | optionKey | controlKey))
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
        store.stop()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !isAgent
    }

    func windowWillClose(_ notification: Notification) {
        store.endTransientModes(sync: false)
        if isAgent {
            NSApp.setActivationPolicy(.accessory)
            if popover?.isShown != true { store.stop() }
        }
    }

    func popoverDidClose(_ notification: Notification) {
        if window?.isVisible != true { store.stop() }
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
    @objc private func toggleEnabled(_ sender: Any?) { store.setEnabled(store.settings.bypass) }
    @objc private func quitAll(_ sender: Any?) { store.quitAll() }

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
            let close = NSMenuItem(title: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "q")
            appMenu.addItem(close)
            let quit = NSMenuItem(title: "Quit eqx Completely", action: #selector(quitAll(_:)), keyEquivalent: "")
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
        item.button?.action = #selector(togglePopover(_:))
        item.button?.target = self
        statusItem = item
        updateIcon()
        iconTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.updateIcon() }
        }
        let pop = NSPopover()
        pop.behavior = .transient
        pop.delegate = self
        pop.contentViewController = NSHostingController(rootView: PopoverView(store: store, onOpenEditor: { [weak self] in
            pop.performClose(nil)
            self?.openWindow()
        }))
        popover = pop
    }

    private var lastIconState: Int = -1

    private func updateIcon() {
        let state = store.isLive && !store.connected ? 2 : (store.settings.bypass ? 1 : 0)
        guard state != lastIconState, let btn = statusItem?.button else { return }
        lastIconState = state
        let img = NSImage(systemSymbolName: "slider.vertical.3", accessibilityDescription: state == 0 ? "eqx on" : (state == 1 ? "eqx off" : "eqx not running"))
        img?.isTemplate = true
        btn.image = img
        btn.appearsDisabled = state != 0
    }

    @objc private func togglePopover(_ sender: Any?) {
        guard let button = statusItem?.button, let popover else { return }
        if popover.isShown {
            popover.performClose(sender)
        } else {
            store.start()
            store.refreshAll()
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
    }

    private func openWindow() {
        store.start()
        if isAgent { NSApp.setActivationPolicy(.regular) }
        if let w = window {
            w.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let host = NSHostingController(rootView: StudioView(store: store))
        host.sceneBridgingOptions = []
        let w = NSWindow(contentViewController: host)
        w.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
        w.titlebarAppearsTransparent = true
        w.titleVisibility = .hidden
        w.setContentSize(NSSize(width: 1040, height: 720))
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
