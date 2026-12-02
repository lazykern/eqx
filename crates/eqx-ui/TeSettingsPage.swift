import AppKit
import SwiftUI

struct TeSettingsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool

    @State private var prefs = UiPrefs.shared
    @AppStorage("teShowGrid") private var showGrid = true

    private let customPresets = ["#FF6B3D", "#FAB413", "#4A95FF", "#3FD486", "#F2F1EC", "#FF4D6A"]
    private let shortcuts: [(String, String)] = [
        ("Search every action", "⌘ K"),
        ("Turn eqx on or off, from any app", "⌃ ⌥ ⌘ E"),
        ("Go to a page", "⌘ 1–5"),
        ("Settings", "⌘ ,"),
        ("Hold to hear the original", "Space"),
        ("Reset a value to its default", "Double-click"),
        ("Type a value", "Click"),
        ("Undo", "⌘ Z"),
        ("Redo", "⇧ ⌘ Z"),
        ("Start or stop A/B compare", "⌘ B"),
        ("Save EQ preset, or effect preset on Effects", "⌘ S"),
        ("Import EQ preset", "⌘ I"),
        ("Copy as ParametricEQ.txt", "⇧ ⌘ C"),
        ("Reset the selected EQ", "⌘ ⌫"),
        ("Add a band", "Double-click"),
        ("Move selected band", "Drag"),
        ("Open eqx in Terminal, in the menu", "⌥"),
    ]

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        let version = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.1"

        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Text("Settings").font(TeFont.body).foregroundStyle(TeColor.text)
                Text("eqx \(version)").font(TeFont.body).foregroundStyle(TeColor.mid)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(TeColor.line).frame(height: 1)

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
            TeSectionHeader("Accent colour")

            TeDropdownButton(
                title: "Accent colour",
                items: {
                    [
                        TeDropdownItem(label: "Use the macOS accent", value: "system", isSelected: !prefs.isCustom),
                        TeDropdownItem(label: "Pick a colour", value: "custom", isSelected: prefs.isCustom),
                    ]
                },
                width: 220,
                menuWidth: 220
            ) { val in
                if val == "system" { prefs.setAccent("system") }
                else if !prefs.isCustom { prefs.setAccent("#ff6b3d") }
            } label: {
                Text(prefs.isCustom ? "Pick a colour" : "Use the macOS accent")
                    .font(TeFont.body).foregroundStyle(TeColor.text)
                Spacer()
            }

            if prefs.isCustom {
                Text("Custom colour \(prefs.accent.uppercased()).")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                HStack(spacing: 10) {
                    ForEach(customPresets, id: \.self) { hex in
                        let sel = prefs.accent.caseInsensitiveCompare(hex) == .orderedSame
                        Button { prefs.setAccent(hex) } label: {
                            Rectangle()
                                .fill(Color(hexString: hex) ?? TeColor.over)
                                .frame(width: 22, height: 22)
                                .overlay(sel ? Rectangle().strokeBorder(TeColor.text, lineWidth: 2) : nil)
                        }
                        .buttonStyle(.plain)
                    }
                    hueStrip
                }
                .frame(height: 24)
            } else {
                Text("Uses your macOS system accent colour.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
            }

            TeSectionHeader("Colour coding")
                .padding(.top, 6)

            HStack(spacing: 8) {
                ForEach(ColourCoding.allCases, id: \.self) { coding in
                    let sel = prefs.colourCoding == coding
                    TeButton(title: coding.label, isOn: sel, hasLed: true, ledOn: sel) {
                        prefs.setColourCoding(coding)
                    }
                }
            }
            Text(prefs.colourCoding == .param
                 ? "Each control links to its value with its parameter colour."
                 : "Every parameter uses your accent colour.")
                .font(TeFont.body).foregroundStyle(TeColor.mid)

            TeSectionHeader("Outputs")
                .padding(.top, 6)
            Text("Outputs without their own presets use")
                .font(TeFont.body).foregroundStyle(TeColor.mid)
            HStack(spacing: 12) {
                fallbackPick(kind: .eq, current: store.fallbackPreset)
                fallbackPick(kind: .fx, current: store.fallbackFxPreset)
            }

            TeSectionHeader("Graphic EQ")
                .padding(.top, 6)
            HStack(spacing: 12) {
                TeButton(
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
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
            }

            HStack(spacing: 12) {
                TeButton(title: "Graph grid", isOn: showGrid, hasLed: true, ledOn: showGrid) {
                    showGrid.toggle()
                }
                Text(showGrid ? "Grid lines are shown behind the EQ curve." : "Grid lines are hidden.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
            }

            TeSectionHeader("Startup")
                .padding(.top, 6)
            HStack(spacing: 12) {
                TeButton(title: "Start at login", isOn: store.startAtLogin, hasLed: true, ledOn: store.startAtLogin) {
                    store.setStartAtLogin(!store.startAtLogin)
                }
                Text("eqx waits in the menu bar.").font(TeFont.body).foregroundStyle(TeColor.mid)
            }

            TeSectionHeader("Calls")
                .padding(.top, 6)
            HStack(spacing: 12) {
                TeButton(title: "Calls play unprocessed", isOn: store.callsBypass, hasLed: true, ledOn: store.callsBypass) {
                    store.setCallsBypass(!store.callsBypass)
                }
                Text("Voices stay natural in Zoom, FaceTime and Teams.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
            }

            TeSectionHeader("Global shortcut")
                .padding(.top, 6)
            HStack(spacing: 6) {
                ForEach(["⌃", "⌥", "⌘", "E"], id: \.self) { k in
                    Text(k)
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.text)
                        .frame(width: 30, height: 30)
                        .overlay(Rectangle().strokeBorder(Color(hex: 0x55555B), lineWidth: 1))
                }
                Text("Turns eqx on or off from any app.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                    .padding(.leading, 8)
            }

            TeSectionHeader("Audio engine")
                .padding(.top, 6)
            HStack(spacing: 10) {
                TeLed(on: store.connected)
                Text(store.connected ? "Running at \(store.sampleRateKhzLabel)." : "Stopped.")
                    .font(TeFont.body).foregroundStyle(TeColor.text)
                Spacer()
                TeButton(title: store.connected ? "Stop engine" : "Start engine") {
                    if store.connected { store.stopEngine() } else { store.perform(.startDaemon) }
                }
            }

            TeSectionHeader("Setup assistant")
                .padding(.top, 6)
            HStack(spacing: 10) {
                Text("Permission, headphones and start at login, in three steps.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                    .frame(maxWidth: .infinity, alignment: .leading)
                TeButton(title: "Show again") { ui.overlay = .setup }
                TeButton(title: "About eqx") { ui.overlay = .about }
            }
        }
    }

    private var rightColumn: some View {
        VStack(alignment: .leading, spacing: 0) {
            TeSectionHeader("Keyboard shortcuts")
            ForEach(Array(shortcuts.enumerated()), id: \.offset) { _, row in
                HStack(spacing: 8) {
                    Text(row.0).font(TeFont.body).foregroundStyle(TeColor.mid)
                    Spacer()
                    let keys = row.1.contains(" ") && !row.1.hasPrefix("Double")
                        ? row.1.split(separator: " ").map(String.init)
                        : [row.1]
                    HStack(spacing: 3) {
                        ForEach(keys, id: \.self) { k in
                            TeKeycap(symbol: k)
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
            Text(kind == .fx ? "Effects" : "EQ").font(TeFont.body).foregroundStyle(TeColor.dim)
            TeDropdownButton(
                title: "\(kind == .fx ? "Effect" : "EQ") preset for other outputs",
                items: {
                    let yours = store.userPresetsList(for: kind)
                    let builtIn = store.builtinPresetsList(for: kind)
                    var items = [TeDropdownItem(label: "Keep current", value: "", isSelected: current == nil)]
                    if !yours.isEmpty {
                        items.append(.group(kind == .fx ? "Your effect presets" : "Your EQ presets"))
                        items.append(contentsOf: yours.map {
                            TeDropdownItem(label: $0, value: $0, note: store.presetNote($0, kind: kind), isSelected: $0 == current)
                        })
                    }
                    if !builtIn.isEmpty {
                        items.append(.group("Built in"))
                        items.append(contentsOf: builtIn.map {
                            TeDropdownItem(label: $0, value: $0, note: store.presetNote($0, kind: kind), isSelected: $0 == current)
                        })
                    }
                    return items
                },
                width: 170,
                small: true,
                menuWidth: 280
            ) { val in
                let chosen = val.isEmpty ? nil : val
                store.setFallbackPreset(chosen, kind: kind)
                ui.showToast(chosen != nil
                             ? "Other outputs load \(kind == .fx ? "effects" : "EQ") \(chosen!)"
                             : "Other outputs keep the current \(kind == .fx ? "effects" : "EQ")")
            } label: {
                TeMarquee(text: current ?? "Keep current", font: TeFont.body, color: TeColor.text)
            }
        }
    }

    private var hueStrip: some View {
        GeometryReader { geo in
            LinearGradient(
                colors: [.red, .yellow, .green, .cyan, .blue, .purple, .red],
                startPoint: .leading,
                endPoint: .trailing
            )
            .frame(height: 22)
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
        }
        .frame(height: 22)
    }
}
