import AppKit
import SwiftUI

struct PaletteCommand: Identifiable {
    var id: String
    var title: String
    var detail: String = ""
    var symbol: String
    var run: () -> Void
}

enum PaletteSearch {
    static func score(_ title: String, _ query: String) -> Int? {
        let t = title.lowercased()
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        if q.isEmpty { return 0 }
        if t.hasPrefix(q) { return 0 }
        if t.split(separator: " ").contains(where: { $0.hasPrefix(q) }) { return 1 }
        if t.contains(q) { return 2 }
        var it = t.makeIterator()
        for c in q where c != " " {
            var found = false
            while let n = it.next() { if n == c { found = true; break } }
            if !found { return nil }
        }
        return 3
    }

    static func filter(_ commands: [PaletteCommand], _ query: String) -> [PaletteCommand] {
        commands.enumerated()
            .compactMap { i, c in score(c.title, query).map { (c, $0, i) } }
            .sorted { ($0.1, $0.2) < ($1.1, $1.2) }
            .map(\.0)
    }
}

@MainActor
@Observable
final class PaletteModel {
    var query = ""
    var index = 0
}

struct CommandPalette: View {
    @Bindable var store: EqxStore
    var commands: [PaletteCommand]
    var close: () -> Void
    @State private var model = PaletteModel()
    @State private var monitor: Any?
    @FocusState private var focused: Bool

    private var results: [PaletteCommand] { Array(PaletteSearch.filter(commands, model.query).prefix(10)) }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "command").foregroundStyle(Palette.accent)
                TextField("Type a command", text: $model.query)
                    .textFieldStyle(.plain)
                    .font(.system(size: 15))
                    .focused($focused)
                    .onChange(of: model.query) { _, _ in model.index = 0 }
                PixelLabel(text: "esc")
            }
            .padding(14)
            HairlineDivider()
            if results.isEmpty {
                Text("No matching command").font(.callout).foregroundStyle(.secondary).panelRow()
            }
            ForEach(Array(results.enumerated()), id: \.element.id) { i, c in
                let sel = i == model.index
                HStack(spacing: 10) {
                    Image(systemName: c.symbol).frame(width: 18).foregroundStyle(sel ? Palette.accent : .secondary)
                    Text(c.title).foregroundStyle(Palette.ink).lineLimit(1)
                    Spacer()
                    if !c.detail.isEmpty { Text(c.detail).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(sel ? Palette.raised : .clear)
                .overlay(alignment: .leading) { Rectangle().fill(sel ? Palette.accent : .clear).frame(width: 2) }
                .contentShape(Rectangle())
                .onTapGesture { run(c) }
                .onHover { if $0 { model.index = i } }
            }
        }
        .frame(width: 540)
        .background(Palette.panel, in: RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Palette.hairline))
        .shadow(color: .black.opacity(0.6), radius: 24, y: 8)
        .onAppear {
            focused = true
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in handle(event) }
        }
        .onDisappear {
            if let m = monitor { NSEvent.removeMonitor(m) }
            monitor = nil
        }
    }

    private func handle(_ event: NSEvent) -> NSEvent? {
        switch event.keyCode {
        case 125:
            model.index = min(model.index + 1, max(results.count - 1, 0))
            return nil
        case 126:
            model.index = max(model.index - 1, 0)
            return nil
        case 36, 76:
            if model.index < results.count { run(results[model.index]) }
            return nil
        case 53:
            close()
            return nil
        default:
            return event
        }
    }

    private func run(_ c: PaletteCommand) {
        close()
        DispatchQueue.main.async { c.run() }
    }
}

extension EqxStore {
    func paletteCommands(go: @escaping (Page) -> Void) -> [PaletteCommand] {
        var out: [PaletteCommand] = []
        let off = settings.bypass
        out.append(PaletteCommand(id: "toggle", title: off ? "Turn eqx On" : "Turn eqx Off", detail: "⌃⌥⌘E", symbol: "power") { [self] in setEnabled(off) })
        for p in Page.allCases {
            out.append(PaletteCommand(id: "page.\(p.rawValue)", title: "Go to \(p.title)", detail: "Page", symbol: p.symbol) { go(p) })
        }
        for m in SoundMode.allCases {
            out.append(PaletteCommand(id: "mode.\(m.rawValue)", title: "\(m.rawValue) Editor", detail: "Sound", symbol: "slider.vertical.3") { [self] in
                UserDefaults.standard.set(m.rawValue, forKey: "soundMode")
                setSoundMode(m)
                go(.sound)
            })
        }
        for p in presets {
            out.append(PaletteCommand(id: "preset.\(p)", title: "Load \(p)", detail: activePreset == p ? "Active" : "Preset", symbol: "music.note.list") { [self] in loadPreset(p) })
        }
        out.append(PaletteCommand(id: "save", title: "Save Preset…", detail: "⌘S", symbol: "square.and.arrow.down") {
            NotificationCenter.default.post(name: .eqxSavePreset, object: nil)
        })
        out.append(PaletteCommand(id: "flat", title: "Reset to Flat", detail: "Keeps correction", symbol: "arrow.counterclockwise") { [self] in resetToFlat() })
        out.append(PaletteCommand(id: "compare", title: comparing ? "Stop Comparing" : "Compare A/B", symbol: "square.split.2x1") { [self, comparing] in setComparing(!comparing) })
        for o in outputs {
            out.append(PaletteCommand(id: "out.\(o.uid)", title: "Play Through \(o.name)", detail: o.is_default ? "Current" : "Output", symbol: DeviceIcon.symbol(for: o.name)) { [self] in setOutput(o.uid) })
        }
        for (i, fx) in settings.effects.enumerated() {
            out.append(PaletteCommand(id: "fx.\(i)", title: "\(fx.isEnabled ? "Turn Off" : "Turn On") \(fx.title)", detail: "Effect", symbol: fx.kind.symbol) { [self] in setEffectEnabled(at: i, on: !fx.isEnabled) })
        }
        for k in EffectKind.builtins where effectIndex(k) == nil {
            out.append(PaletteCommand(id: "add.\(k.rawValue)", title: "Add \(k.title)", detail: "Effect", symbol: k.symbol) { [self] in setEffect(k, on: true) })
        }
        if let c = settings.correction {
            out.append(PaletteCommand(id: "corr", title: c.enabled ? "Turn Off Correction" : "Turn On Correction", detail: c.name, symbol: "headphones") { [self] in setCorrectionEnabled(!c.enabled) })
        }
        for saved in savedCorrections {
            out.append(PaletteCommand(id: "corr.\(saved.name)", title: "Use Correction \(saved.name)", detail: "Headphones", symbol: "headphones") { [self] in useSavedCorrection(saved.name) })
        }
        out.append(PaletteCommand(id: "find", title: "Find Headphone Correction", detail: "AutoEq", symbol: "magnifyingglass") { go(.headphones) })
        out.append(PaletteCommand(id: "accent.system", title: "Accent: macOS", detail: "Appearance", symbol: "paintpalette") { UiPrefs.shared.setAccent("system") })
        out.append(PaletteCommand(id: "terminal", title: "Open eqx in Terminal", detail: "TUI", symbol: "terminal") { [self] in openTerminalEditor() })
        out.append(PaletteCommand(id: "login", title: startAtLogin ? "Don't Start at Login" : "Start at Login", detail: "General", symbol: "power.circle") { [self, startAtLogin] in setStartAtLogin(!startAtLogin) })
        return out
    }
}

extension Notification.Name {
    static let eqxCommandPalette = Notification.Name("eqxCommandPalette")
}
