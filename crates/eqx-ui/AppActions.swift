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
    /// Kept true when the user explicitly stops or restarts the engine so the managed UI stays open.
    @MainActor static var keepAliveOnDaemonStop = false
    @MainActor private static var lastLaunch = Date.distantPast

    private static func eqxExecutable() -> URL? {
        var candidates: [URL] = []
        if let sibling = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("eqx") {
            candidates.append(sibling)
        }
        let home = ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()
        candidates.append(URL(fileURLWithPath: home).appendingPathComponent("Applications/eqx.app/Contents/MacOS/eqx"))
        candidates.append(URL(fileURLWithPath: "/Applications/eqx.app/Contents/MacOS/eqx"))
        candidates.append(URL(fileURLWithPath: home).appendingPathComponent(".local/bin/eqx"))
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    @MainActor static func startIfNeeded(store: EqxStore) {
        let home = ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()
        let sock = URL(fileURLWithPath: home).appendingPathComponent(".config/eqx/eqx.sock").path
        if FileManager.default.fileExists(atPath: sock) {
            // Let store.connect() attach; if stale, user or daemon start handles it.
            return
        }
        start(store: store)
    }

    /// Restarts the daemon without spawning a duplicate menu bar icon.
    @MainActor static func restart(store: EqxStore) {
        lastLaunch = .distantPast
        keepAliveOnDaemonStop = true
        store.message = "Restarting eqx…"
        runDaemonCommand(["daemon", "restart", "--no-menubar"], store: store)
    }

    /// Quits this UI, then restarts the daemon and menu bar app from the installed binaries.
    @MainActor static func restartEverything(store: EqxStore) {
        guard let exe = eqxExecutable() else {
            store.message = "Could not find the eqx binary. Run `eqx daemon restart` in Terminal."
            return
        }
        let script = """
        while kill -0 "$1" 2>/dev/null; do sleep 0.1; done
        "$0" daemon restart >/dev/null 2>&1 || "$0" daemon start >/dev/null 2>&1
        """
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", script, exe.path, String(getpid())]
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        do {
            try p.run()
        } catch {
            store.message = "Could not restart eqx: \(error.localizedDescription)"
            return
        }
        NSApp.terminate(nil)
    }

    @MainActor static func start(store: EqxStore) {
        let args = ownsMenuBar ? ["daemon", "start", "--no-menubar"] : ["daemon", "start"]
        runDaemonCommand(args, store: store)
    }

    @MainActor private static func runDaemonCommand(_ args: [String], store: EqxStore) {
        guard Date().timeIntervalSince(lastLaunch) > 3 else { return }
        lastLaunch = Date()
        guard let exe = eqxExecutable() else {
            store.message = "Could not find the eqx binary. Run `eqx daemon start` in Terminal."
            return
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let p = Process()
            p.executableURL = exe
            p.arguments = args
            let errPipe = Pipe()
            p.standardOutput = FileHandle.nullDevice
            p.standardError = errPipe
            do {
                try p.run()
                p.waitUntilExit()
                let errText = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8)?
                    .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                DispatchQueue.main.async {
                    if p.terminationStatus != 0 {
                        store.message = errText.isEmpty ? "Could not start eqx (exit \(p.terminationStatus))" : errText
                    } else {
                        store.refreshAll()
                    }
                }
            } catch {
                DispatchQueue.main.async {
                    store.message = "Could not start eqx: \(error.localizedDescription)"
                }
            }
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
