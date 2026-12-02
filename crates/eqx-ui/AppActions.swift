import AppKit
import SwiftUI

/// Presets shown directly in the menu bar menu. Stored per kind (EQ vs Effects).
enum PinnedPresets {
    static let key = "pinnedPresets"
    static let fxKey = "pinnedFxPresets"
    static let defaults: [String] = []

    static func decode(_ raw: String?) -> [String] {
        guard let raw else { return defaults }
        return raw.split(separator: "\n").map(String.init)
    }

    static func encode(_ names: [String]) -> String { names.joined(separator: "\n") }

    static var current: [String] { pinned(kind: .eq) }

    static func pinned(kind: PresetKind) -> [String] {
        decode(UserDefaults.standard.string(forKey: kind == .fx ? fxKey : key))
    }

    static func isPinned(_ name: String, kind: PresetKind = .eq) -> Bool {
        pinned(kind: kind).contains(name)
    }

    static func toggle(_ name: String, kind: PresetKind = .eq) {
        var names = pinned(kind: kind)
        if let i = names.firstIndex(of: name) { names.remove(at: i) } else { names.append(name) }
        set(names, kind: kind)
    }

    static func set(_ names: [String], kind: PresetKind) {
        let k = kind == .fx ? fxKey : key
        UserDefaults.standard.set(encode(names), forKey: k)
    }
}

enum DaemonLauncher {
    /// True when this process already shows the menu bar icon, so the daemon must not spawn another one.
    @MainActor static var ownsMenuBar = false
    /// Kept true when the user explicitly stops the engine from Settings so the managed UI stays open.
    @MainActor static var keepAliveOnDaemonStop = false
    @MainActor private static var lastLaunch = Date.distantPast

    /// Starts this bundle's `eqx run`. A daemon from an older protocol already running is asked to
    /// quit by the new one, which takes over. When this app is the old daemon's managed menu bar
    /// app it goes away with it, so the new daemon brings its own.
    @MainActor static func restart(store: EqxStore) {
        lastLaunch = .distantPast
        store.message = "Restarting eqx…"
        start(store: store, menuBar: CommandLine.arguments.contains("--managed") || !ownsMenuBar)
    }

    @MainActor static func start(store: EqxStore) {
        start(store: store, menuBar: !ownsMenuBar)
    }

    @MainActor private static func start(store: EqxStore, menuBar: Bool) {
        guard Date().timeIntervalSince(lastLaunch) > 3 else { return }
        lastLaunch = Date()
        let args = menuBar ? ["run"] : ["run", "--no-menubar"]
        let bundle = Bundle.main.bundleURL
        if bundle.pathExtension == "app" {
            let config = NSWorkspace.OpenConfiguration()
            config.createsNewApplicationInstance = true
            config.activates = false
            config.arguments = args
            NSWorkspace.shared.openApplication(at: bundle, configuration: config) { _, error in
                DispatchQueue.main.async {
                    if let error { store.message = "Could not start eqx: \(error.localizedDescription)" } else { store.refreshAll() }
                }
            }
            return
        }
        let exe = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("eqx")
        guard let exe, FileManager.default.isExecutableFile(atPath: exe.path) else {
            store.message = "Could not find the eqx binary. Run `eqx run` in Terminal."
            return
        }
        let p = Process()
        p.executableURL = exe
        p.arguments = args
        do {
            try p.run()
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { store.refreshAll() }
        } catch {
            store.message = "Could not start eqx: \(error.localizedDescription)"
        }
    }
}

extension EqxStore {
    func setEffectEnabled(at idx: Int, on: Bool) {
        mutate { s in if idx < s.effects.count { s.effects[idx].isEnabled = on } }
    }

    /// Asks whether to stop audio processing too or only close the menu bar app.
    func confirmQuitAll() {
        guard connected else { NSApp.terminate(nil); return }
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = "Quit eqx?"
        alert.informativeText = "Quit Everything stops EQ for all audio. To only close the window, press ⌘W."
        alert.addButton(withTitle: "Quit Everything")
        alert.addButton(withTitle: "Keep EQ Running")
        alert.addButton(withTitle: "Cancel")
        alert.buttons[2].keyEquivalent = "\u{1b}"
        switch alert.runModal() {
        case .alertFirstButtonReturn: quitAll()
        case .alertSecondButtonReturn: NSApp.terminate(nil)
        default: return
        }
    }
}

/// Non-modal error banner. Auto-dismisses; the same message repeated while visible does not restart it.
struct MessageBanner: View {
    @Bindable var store: EqxStore

    var body: some View {
        if !store.message.isEmpty {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Palette.warning)
                Text(store.message)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                Spacer(minLength: 8)
                Button { store.message = "" } label: { Image(systemName: "xmark") }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Dismiss")
            }
            .font(.callout)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: 520)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Color(nsColor: .separatorColor)))
            .shadow(color: .black.opacity(0.12), radius: 6, y: 2)
            .padding(.top, 16)
            .transition(.move(edge: .top).combined(with: .opacity))
            .task(id: store.message) {
                try? await Task.sleep(for: .seconds(6))
                if !Task.isCancelled { store.message = "" }
            }
            .accessibilityElement(children: .combine)
        }
    }
}
