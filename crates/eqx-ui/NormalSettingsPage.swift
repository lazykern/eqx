import AppKit
import SwiftUI

struct NormalSettingsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var narrow: Bool
    var wide: Bool

    @State private var prefs = UiPrefs.shared
    @AppStorage("teShowGrid") private var showGrid = true
    @State private var hoveredPresetHex: String? = nil

    private let customPresets = ["#FF6B3D", "#FAB413", "#4A95FF", "#3FD486", "#F2F1EC", "#FF4D6A"]
    private let shortcuts: [(String, String)] = [
        ("Turn eqx on or off, from any app", "⌃ ⌥ ⌘ E"),
        ("Hold to hear the original, from any app", "⌃ ⌥ ⌘ H"),
        ("Compare A/B, from any app", "⌃ ⌥ ⌘ B"),
        ("Master volume ±2 dB, from any app", "⌃ ⌥ ⌘ ↑/↓"),
        ("Go to a page", "⌘ 1–5"),
        ("Settings", "⌘ ,"),
        ("Hold to hear the original", "Space"),
        ("Reset a value to its default", "Double-click"),
        ("Type a value", "Click"),
        ("Undo", "⌘ Z"),
        ("Redo", "⇧ ⌘ Z"),
        ("Compare A/B (switch A ↔ B)", "⌘ B"),
        ("Stop A/B compare", "⇧ ⌘ B"),
        ("Save EQ preset, or effect preset on Effects", "⌘ S"),
        ("Import EQ preset", "⌘ I"),
        ("Copy as ParametricEQ.txt", "⇧ ⌘ C"),
        ("Reset the selected EQ or effects", "⇧ ⌘ ⌫"),
        ("Add a band", "Double-click"),
        ("Move selected band", "Drag"),
        ("Open eqx in Terminal, in the menu", "⌥"),
    ]

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        let version = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.1"

        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Text("Settings").font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text("eqx \(version)").font(NormalFont.body).foregroundStyle(NormalColor.mid)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollView {
                HStack(alignment: .top, spacing: 40) {
                    leftColumn
                        .frame(maxWidth: .infinity, alignment: .topLeading)

                    rightColumn
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                }
                .padding(.horizontal, inset)
                .padding(.vertical, 18)
            }
        }
    }

    private var leftColumn: some View {
        VStack(alignment: .leading, spacing: 10) {
            NormalSectionHeader("Interface")

            NormalMenuButton(width: 220) {
                NormalMenuOption(title: "Normal", isSelected: prefs.uiStyle == .normal) {
                    prefs.setUiStyle(.normal)
                }
                NormalMenuOption(title: "Native macOS", isSelected: prefs.uiStyle == .native) {
                    prefs.setUiStyle(.native)
                }
                NormalMenuOption(title: "Classic", isSelected: prefs.uiStyle == .classic) {
                    prefs.setUiStyle(.classic)
                }
            } label: {
                Text(prefs.uiStyle == .native ? "Native macOS" : (prefs.uiStyle == .classic ? "Classic" : "Normal"))
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Spacer()
            }
            Text("\(prefs.uiStyle.summary) Stored in ~/.config/eqx/ui.toml.")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)

            NormalSectionHeader("Accent colour")
                .padding(.top, 6)

            NormalMenuButton(width: 220) {
                NormalMenuOption(title: "Use the macOS accent", isSelected: !prefs.isCustom) {
                    prefs.setAccent("system")
                }
                NormalMenuOption(title: "Pick a colour", isSelected: prefs.isCustom) {
                    if !prefs.isCustom { prefs.setAccent("#ff6b3d") }
                }
            } label: {
                Text(prefs.isCustom ? "Pick a colour" : "Use the macOS accent")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Spacer()
            }

            if prefs.isCustom {
                Text("Custom colour \(prefs.accent.uppercased()).")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                HStack(spacing: 10) {
                    ForEach(customPresets, id: \.self) { hex in
                        let sel = prefs.accent.caseInsensitiveCompare(hex) == .orderedSame
                        let hov = hoveredPresetHex == hex
                        Button { prefs.setAccent(hex) } label: {
                            Rectangle()
                                .fill(Color(hexString: hex) ?? NormalColor.over)
                                .frame(width: 22, height: 22)
                                .overlay(Rectangle().strokeBorder(sel ? NormalColor.text : (hov ? NormalColor.dim : NormalColor.faint), lineWidth: sel ? 2 : 1))
                        }
                        .buttonStyle(.plain)
                        .onHover { hoveredPresetHex = $0 ? hex : (hoveredPresetHex == hex ? nil : hoveredPresetHex) }
                        .help("Select \(hex)")
                    }
                    hueStrip
                }
                .frame(height: 24)
            } else {
                Text("Uses your macOS system accent colour.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }

            NormalSectionHeader("Colour coding")
                .padding(.top, 6)

            HStack(spacing: 8) {
                ForEach(ColourCoding.allCases, id: \.self) { coding in
                    let sel = prefs.colourCoding == coding
                    NormalButton(title: coding.label, isOn: sel, hasLed: true, ledOn: sel) {
                        prefs.setColourCoding(coding)
                    }
                }
            }
            Text(prefs.colourCoding == .param
                 ? "Each control links to its value with its parameter colour."
                 : "Every parameter uses your accent colour.")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)

            NormalSectionHeader("Outputs")
                .padding(.top, 6)
            Text("Outputs without their own presets use")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            HStack(spacing: 12) {
                fallbackPick(kind: .eq, current: store.fallbackPreset)
                fallbackPick(kind: .fx, current: store.fallbackFxPreset)
            }

            NormalSectionHeader("Graphic EQ")
                .padding(.top, 6)
            HStack(spacing: 12) {
                NormalButton(
                    title: "Match sliders exactly",
                    isOn: store.settings.graphic_compensation,
                    hasLed: true,
                    ledOn: store.settings.graphic_compensation
                ) {
                    store.setGraphicCompensation(!store.settings.graphic_compensation)
                }
                Text(store.settings.graphic_compensation
                     ? "The curve meets each slider."
                     : "Neighbouring bands add up, so the curve can go past a slider.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }

            HStack(spacing: 12) {
                NormalButton(title: "Graph grid", isOn: showGrid, hasLed: true, ledOn: showGrid) {
                    showGrid.toggle()
                }
                Text(showGrid ? "Grid lines are shown behind the EQ curve." : "Grid lines are hidden.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }

            NormalSectionHeader("Startup")
                .padding(.top, 6)
            HStack(spacing: 12) {
                NormalButton(title: "Start at login", isOn: store.startAtLogin, hasLed: true, ledOn: store.startAtLogin) {
                    store.setStartAtLogin(!store.startAtLogin)
                }
                Text("eqx waits in the menu bar.").font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }

            NormalSectionHeader("Calls")
                .padding(.top, 6)
            HStack(spacing: 12) {
                NormalButton(title: "Calls play unprocessed", isOn: store.callsBypass, hasLed: true, ledOn: store.callsBypass) {
                    store.setCallsBypass(!store.callsBypass)
                }
                Text("Voices stay natural in Zoom, FaceTime and Teams.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }

            NormalSectionHeader("Audio engine")
                .padding(.top, 6)
            HStack(spacing: 10) {
                NormalLed(on: store.connected)
                Text(store.connected ? "Running at \(store.sampleRateKhzLabel)." : "Stopped.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Spacer()
                NormalButton(title: store.connected ? "Stop engine" : "Start engine") {
                    if store.connected { store.stopEngine() } else { store.perform(.startDaemon) }
                }
            }

            NormalSectionHeader("Setup assistant")
                .padding(.top, 6)
            HStack(spacing: 10) {
                Text("Interface, permission, headphones and start at login, in four steps.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    .frame(maxWidth: .infinity, alignment: .leading)
                NormalButton(title: "Show again") { ui.overlay = .setup }
                NormalButton(title: "About eqx") { ui.overlay = .about }
            }

            NormalSectionHeader("Backup & restore")
                .padding(.top, 6)
            HStack(spacing: 10) {
                Text("Export or restore presets, corrections, output bindings, and IRs.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    .frame(maxWidth: .infinity, alignment: .leading)
                NormalButton(title: "Export backup…") {
                    store.presentExportBackupPanel { msg in ui.showToast(msg) }
                }
                NormalButton(title: "Import backup…") {
                    store.presentImportBackupPanel { msg in ui.showToast(msg) }
                }
            }
        }
    }

    private var rightColumn: some View {
        VStack(alignment: .leading, spacing: 0) {
            NormalSectionHeader("Keyboard shortcuts")
            ForEach(Array(shortcuts.enumerated()), id: \.offset) { _, row in
                HStack(spacing: 8) {
                    Text(row.0).font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    Spacer()
                    let keys = row.1.contains(" ") && !row.1.hasPrefix("Double")
                        ? row.1.split(separator: " ").map(String.init)
                        : [row.1]
                    HStack(spacing: 3) {
                        ForEach(keys, id: \.self) { k in
                            NormalKeycap(symbol: k)
                        }
                    }
                }
                .frame(height: 30)
                .overlay(alignment: .bottom) { Rectangle().fill(Color(hex: 0x111114)).frame(height: 1) }
            }
        }
    }

    private func fallbackPick(kind: PresetKind, current: String?) -> some View {
        HStack(spacing: 8) {
            Text(kind == .fx ? "Effects" : "EQ").font(NormalFont.body).foregroundStyle(NormalColor.dim)
            NormalMenuButton(width: 170, small: true) {
                let yours = store.userPresetsList(for: kind)
                let builtIn = store.builtinPresetsList(for: kind)
                NormalMenuOption(title: "Keep current", isSelected: current == nil) {
                    store.setFallbackPreset(nil, kind: kind)
                    ui.showToast("Other outputs keep the current \(kind == .fx ? "effects" : "EQ")")
                }
                if !yours.isEmpty {
                    Section(kind == .fx ? "Your effect presets" : "Your EQ presets") {
                        ForEach(yours, id: \.self) { name in
                            NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                                store.setFallbackPreset(name, kind: kind)
                                ui.showToast("Other outputs load \(kind == .fx ? "effects" : "EQ") \(name)")
                            }
                        }
                    }
                }
                if !builtIn.isEmpty {
                    Section("Built in") {
                        ForEach(builtIn, id: \.self) { name in
                            NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                                store.setFallbackPreset(name, kind: kind)
                                ui.showToast("Other outputs load \(kind == .fx ? "effects" : "EQ") \(name)")
                            }
                        }
                    }
                }
            } label: {
                NormalMarquee(text: current ?? "Keep current", font: NormalFont.body, color: NormalColor.text)
            }
        }
    }

    private var hueStrip: some View {
        GeometryReader { geo in
            let currentHue: CGFloat? = {
                guard let ns = NSColor(prefs.accentColor).usingColorSpace(.sRGB) else { return nil }
                var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
                ns.getHue(&h, saturation: &s, brightness: &b, alpha: &a)
                return s > 0.05 ? h : nil
            }()
            ZStack(alignment: .leading) {
                LinearGradient(
                    colors: [.red, .yellow, .green, .cyan, .blue, .purple, .red],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .frame(height: 22)
                if let hue = currentHue {
                    Rectangle()
                        .fill(NormalColor.text)
                        .frame(width: 3, height: 22)
                        .overlay(Rectangle().strokeBorder(NormalColor.canvas, lineWidth: 0.5))
                        .offset(x: min(max(hue * max(geo.size.width - 3, 0), 0), max(geo.size.width - 3, 0)))
                }
            }
            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { v in
                        let hue = min(max(v.location.x / max(geo.size.width, 1), 0), 1)
                        let ns = NSColor(hue: hue, saturation: 0.85, brightness: 0.92, alpha: 1.0).usingColorSpace(.sRGB) ?? .orange
                        let hex = String(format: "#%02x%02x%02x", Int(ns.redComponent * 255), Int(ns.greenComponent * 255), Int(ns.blueComponent * 255))
                        prefs.setAccent(hex)
                    }
            )
            .help("Drag or click to pick any colour")
        }
        .frame(height: 22)
    }
}
