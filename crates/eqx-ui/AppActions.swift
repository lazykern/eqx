import AppKit
import SwiftUI

/// Presets shown directly in the menu bar menu. Stored as one newline-joined string so `@AppStorage` can bind to it.
enum PinnedPresets {
    static let key = "pinnedPresets"
    static let defaults = ["Flat", "Bass boost", "Vocal", "Warm", "Podcast - speech"]

    static func decode(_ raw: String?) -> [String] {
        guard let raw else { return defaults }
        return raw.split(separator: "\n").map(String.init)
    }

    static func encode(_ names: [String]) -> String { names.joined(separator: "\n") }

    static var current: [String] { decode(UserDefaults.standard.string(forKey: key)) }

    static func toggle(_ name: String) {
        var names = current
        if let i = names.firstIndex(of: name) { names.remove(at: i) } else { names.append(name) }
        UserDefaults.standard.set(encode(names), forKey: key)
    }

    static func menuTitle(_ name: String) -> String { name == "Podcast - speech" ? "Speech" : name }
}

enum DaemonLauncher {
    /// True when this process already shows the menu bar icon, so the daemon must not spawn another one.
    @MainActor static var ownsMenuBar = false
    @MainActor private static var lastLaunch = Date.distantPast

    @MainActor static func start(store: EqxStore) {
        guard Date().timeIntervalSince(lastLaunch) > 3 else { return }
        lastLaunch = Date()
        let args = ownsMenuBar ? ["run", "--no-menubar"] : ["run"]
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
    /// Only `status` (active preset) is fetched on the main thread, with a short timeout; the rest loads in the background.
    func refreshForMenu() {
        if let st = SocketClient.call(["cmd": "status"], timeoutMs: 50)?.status { status = st }
        refreshAll()
    }

    var otherEffectsOnCount: Int {
        settings.effects.filter { $0.isEnabled && !EffectKind.quick.contains($0.kind) }.count
    }

    /// Asks whether to stop audio processing too or only close the menu bar app, unless a choice was remembered.
    func confirmQuitAll() {
        let key = "quitChoice"
        guard connected else { NSApp.terminate(nil); return }
        let askAnyway = NSEvent.modifierFlags.contains(.option)
        switch askAnyway ? nil : UserDefaults.standard.string(forKey: key) {
        case "all": quitAll(); return
        case "ui": NSApp.terminate(nil); return
        default: break
        }
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = "Quit eqx?"
        alert.informativeText = "Quit Everything stops EQ, effects and app volume, and audio plays unprocessed.\n\nKeep EQ Running closes only the menu bar app. Your sound stays processed; open eqx again to get the menu back."
        alert.addButton(withTitle: "Quit Everything")
        alert.addButton(withTitle: "Keep EQ Running")
        alert.addButton(withTitle: "Cancel")
        alert.buttons[2].keyEquivalent = "\u{1b}"
        alert.showsSuppressionButton = true
        alert.suppressionButton?.title = "Remember my choice (hold ⌥ while quitting to be asked again)"
        let r = alert.runModal()
        let remember = alert.suppressionButton?.state == .on
        switch r {
        case .alertFirstButtonReturn:
            if remember { UserDefaults.standard.set("all", forKey: key) }
            quitAll()
        case .alertSecondButtonReturn:
            if remember { UserDefaults.standard.set("ui", forKey: key) }
            NSApp.terminate(nil)
        default:
            return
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
            .padding(.top, 60)
            .transition(.move(edge: .top).combined(with: .opacity))
            .task(id: store.message) {
                try? await Task.sleep(for: .seconds(6))
                if !Task.isCancelled { store.message = "" }
            }
            .accessibilityElement(children: .combine)
        }
    }
}
