import AppKit
import SwiftUI

@main
@MainActor
final class EqxUiApp: NSObject, NSApplicationDelegate {
    let store = EqxStore()
    var studioWindow: NSWindow?
    var statusItem: NSStatusItem?
    var popover: NSPopover?
    var isPopoverMode = false

    static func main() {
        let app = NSApplication.shared
        let delegate = EqxUiApp()
        delegate.isPopoverMode = CommandLine.arguments.contains("--popover")
        app.delegate = delegate
        app.setActivationPolicy(delegate.isPopoverMode ? .accessory : .regular)
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        installMainMenu()
        store.start()
        if isPopoverMode {
            installPopover()
        } else {
            openStudioWindow()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        store.stop()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !isPopoverMode
    }

    @objc private func performUndo(_ sender: Any?) {
        store.undo()
    }

    @objc private func performRedo(_ sender: Any?) {
        store.redo()
    }

    private func installMainMenu() {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: "eqx")
        appMenu.addItem(withTitle: "Quit eqx Studio", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu
        mainMenu.addItem(appItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        let undoItem = NSMenuItem(title: "Undo", action: #selector(performUndo(_:)), keyEquivalent: "z")
        undoItem.target = self
        editMenu.addItem(undoItem)
        let redoItem = NSMenuItem(title: "Redo", action: #selector(performRedo(_:)), keyEquivalent: "Z")
        redoItem.target = self
        editMenu.addItem(redoItem)
        editMenu.addItem(.separator())
        editMenu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu
        mainMenu.addItem(editItem)

        let winItem = NSMenuItem()
        let winMenu = NSMenu(title: "Window")
        winMenu.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        winItem.submenu = winMenu
        mainMenu.addItem(winItem)

        NSApp.mainMenu = mainMenu
    }

    @objc private func togglePopover(_ sender: Any?) {
        guard let button = statusItem?.button, let popover else { return }
        if popover.isShown {
            popover.performClose(sender)
        } else {
            store.refreshAll()
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
    }

    private func installPopover() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let btn = item.button {
            btn.image = NSImage(systemSymbolName: "slider.vertical.3", accessibilityDescription: "eqx")
            btn.action = #selector(togglePopover(_:))
            btn.target = self
        }
        let pop = NSPopover()
        pop.behavior = .transient
        pop.appearance = NSAppearance(named: .darkAqua)
        pop.contentViewController = NSHostingController(rootView: PopoverView(store: store, onOpenStudio: { [weak self] in
            pop.performClose(nil)
            self?.openStudioWindow()
        }))
        statusItem = item
        popover = pop
    }

    private func openStudioWindow() {
        if isPopoverMode {
            NSApp.setActivationPolicy(.regular)
        }
        if let win = studioWindow {
            win.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 720),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        win.title = "eqx Studio"
        win.minSize = NSSize(width: 960, height: 640)
        win.appearance = NSAppearance(named: .darkAqua)
        win.titlebarAppearsTransparent = true
        win.titleVisibility = .hidden
        win.backgroundColor = NSColor(red: 0.043, green: 0.051, blue: 0.071, alpha: 1.0)
        win.center()
        win.isReleasedWhenClosed = false
        win.contentView = NSHostingView(rootView: StudioView(store: store))
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        studioWindow = win
    }
}
