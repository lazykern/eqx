import SwiftUI

struct PopoverView: View {
    @Bindable var store: EqxStore
    var onOpenEditor: () -> Void

    private let favorites = ["Flat", "Bass boost", "Vocal", "Warm", "Podcast - speech"]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            if store.connected {
                MenuSeparator()
                outputs
                MenuSeparator()
                sound
                MenuSeparator()
                effects
                if !store.apps.isEmpty {
                    MenuSeparator()
                    apps
                }
            } else {
                Text("eqx isn't running.")
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 6)
            }
            MenuSeparator()
            footer
        }
        .padding(.vertical, 6)
        .frame(width: 300)
        .onAppear { store.refreshLogin() }
    }

    private var header: some View {
        HStack(spacing: 8) {
            Text("eqx").font(.system(size: 13, weight: .bold))
            Spacer()
            if store.connected && !store.settings.bypass { OutputMeter(store: store) }
            Toggle("Enabled", isOn: Binding(get: { !store.settings.bypass }, set: { store.setEnabled($0) }))
                .toggleStyle(.switch)
                .controlSize(.small)
                .labelsHidden()
                .disabled(!store.connected)
                .help("Turn eqx on or off (⌃⌥⌘E)")
        }
        .padding(.horizontal, 14)
        .frame(height: 30)
    }

    private var outputs: some View {
        VStack(alignment: .leading, spacing: 0) {
            MenuHeading("Output")
            ForEach(store.outputs) { o in
                MenuRow(height: 34, action: { store.setOutput(o.uid) }) {
                    DeviceIcon(symbol: Self.symbol(for: o.name), selected: o.is_default)
                    Text(o.name).lineLimit(1)
                    Spacer(minLength: 0)
                }
            }
            if store.settings.correction != nil || !store.library.isEmpty {
                correctionRow
            } else if let s = store.suggestion {
                MenuRow(action: { store.applyAutoEq(s.hit) }) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Tune for your headphones")
                        Text(s.hit.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .help("Evens out the built-in tuning of \(s.hit.name) using a lab measurement. Optional; turn it off any time.")
                .disabled(store.autoEqApplying != nil)
            }
        }
    }

    private var correctionRow: some View {
        let c = store.settings.correction
        return HStack(spacing: 0) {
            Menu {
                ForEach(store.savedCorrections, id: \.name) { saved in
                    Toggle(saved.name, isOn: Binding(get: { c?.name == saved.name }, set: { _ in store.useSavedCorrection(saved.name) }))
                }
                Toggle("None", isOn: Binding(get: { c == nil }, set: { _ in store.setCorrection(nil) }))
                Divider()
                Button("Find Your Headphones…") { openEditor(on: .headphones) }
            } label: {
                MenuRowLabel(height: 40) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Headphone correction")
                        Text(c?.name ?? "None").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).foregroundStyle(.secondary)
                }
            }
            .menuStyle(.button)
            .buttonStyle(MenuRowStyle())
            .menuIndicator(.hidden)
            .help("Pick the headphones plugged into \(store.currentOutputName). Evens out that model's built-in tuning using a lab measurement.")
            if let c {
                Toggle("Headphone correction", isOn: Binding(get: { c.enabled }, set: { store.setCorrectionEnabled($0) }))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
                    .padding(.leading, 6)
                    .padding(.trailing, 14)
            }
        }
        .padding(.top, 4)
    }

    private func openEditor(on page: Page) {
        UserDefaults.standard.set(page.rawValue, forKey: "page")
        onOpenEditor()
    }

    private var sound: some View {
        VStack(alignment: .leading, spacing: 0) {
            MenuHeading("Sound")
            ForEach(favorites.filter { store.presets.contains($0) }, id: \.self) { p in
                MenuRow(action: { store.loadPreset(p) }) {
                    Image(systemName: "checkmark")
                        .font(.system(size: 11, weight: .semibold))
                        .opacity(store.activePreset == p ? 1 : 0)
                        .frame(width: 14)
                    Text(p == "Podcast - speech" ? "Speech" : p)
                    Spacer(minLength: 0)
                }
                .accessibilityAddTraits(store.activePreset == p ? .isSelected : [])
            }
            Menu {
                ForEach(store.presets.filter { !favorites.contains($0) }, id: \.self) { p in
                    Toggle(p, isOn: Binding(get: { store.activePreset == p }, set: { _ in store.loadPreset(p) }))
                }
            } label: {
                MenuRowLabel {
                    Image(systemName: "checkmark")
                        .font(.system(size: 11, weight: .semibold))
                        .opacity(favorites.contains(store.activePreset) ? 0 : 1)
                        .frame(width: 14)
                    Text(favorites.contains(store.activePreset) ? "More" : store.activePreset).lineLimit(1)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).foregroundStyle(.secondary)
                }
            }
            .menuStyle(.button)
            .buttonStyle(MenuRowStyle())
            .menuIndicator(.hidden)
        }
    }

    private var effects: some View {
        VStack(alignment: .leading, spacing: 0) {
            MenuHeading("Effects")
            ForEach(EffectKind.quick) { k in
                MenuToggleRow(title: k.title, detail: nil, isOn: Binding(get: { store.isEffectOn(k) }, set: { store.setEffect(k, on: $0) }))
                    .help(k.blurb)
            }
        }
    }

    private var apps: some View {
        VStack(alignment: .leading, spacing: 0) {
            MenuHeading("Apps")
            ForEach(store.apps.prefix(5)) { app in
                PanelAppRow(store: store, app: app)
            }
        }
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 0) {
            MenuRow(action: onOpenEditor) {
                Text("Open eqx…")
                Spacer(minLength: 0)
            }
            Menu {
                Toggle("Start at Login", isOn: Binding(get: { store.startAtLogin }, set: { store.setStartAtLogin($0) }))
                Button("Open Editor in Terminal") { store.openTerminalEditor() }
            } label: {
                MenuRowLabel {
                    Text("Options")
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).foregroundStyle(.secondary)
                }
            }
            .menuStyle(.button)
            .buttonStyle(MenuRowStyle())
            .menuIndicator(.hidden)
            MenuRow(action: { store.quitAll() }) {
                Text("Quit eqx")
                Spacer(minLength: 0)
            }
        }
    }

    static func symbol(for name: String) -> String {
        let n = name.lowercased()
        if n.contains("airpods") { return "airpods" }
        if n.contains("headphone") || n.contains("headset") || n.contains("buds") { return "headphones" }
        if n.contains("macbook") || n.contains("built-in") { return "laptopcomputer" }
        if n.contains("display") || n.contains("hdmi") || n.contains("tv") { return "tv" }
        return "hifispeaker"
    }
}

struct MenuSeparator: View {
    var body: some View {
        Divider().padding(.horizontal, 14).padding(.vertical, 5)
    }
}

struct MenuHeading: View {
    var text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.system(size: 13, weight: .semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14)
            .frame(height: 24, alignment: .center)
    }
}

struct MenuRowLabel<Content: View>: View {
    var height: CGFloat = 24
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 8) { content() }
            .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
    }
}

struct MenuRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        MenuRowBody(pressed: configuration.isPressed) { configuration.label }
    }
}

private struct MenuRowBody<Content: View>: View {
    var pressed: Bool
    @ViewBuilder var content: () -> Content
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        content()
            .padding(.horizontal, 9)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(Color.primary.opacity(enabled && (hovering || pressed) ? (pressed ? 0.16 : 0.1) : 0))
            )
            .padding(.horizontal, 5)
            .contentShape(Rectangle())
            .opacity(enabled ? 1 : 0.5)
            .onHover { hovering = $0 }
    }
}

struct MenuRow<Content: View>: View {
    var height: CGFloat = 24
    var action: () -> Void
    @ViewBuilder var content: () -> Content

    var body: some View {
        Button(action: action) { MenuRowLabel(height: height, content: content) }
            .buttonStyle(MenuRowStyle())
    }
}

struct MenuToggleRow: View {
    var title: String
    var detail: String?
    @Binding var isOn: Bool

    var body: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                Text(title)
                if let detail {
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            Toggle(title, isOn: $isOn)
                .toggleStyle(.switch)
                .controlSize(.mini)
                .labelsHidden()
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 28)
        .accessibilityElement(children: .combine)
    }
}

struct DeviceIcon: View {
    var symbol: String
    var selected: Bool

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(selected ? Color.white : Color.primary)
            .frame(width: 24, height: 24)
            .background(Circle().fill(selected ? Color.accentColor : Color.primary.opacity(0.1)))
    }
}

struct PanelAppRow: View {
    @Bindable var store: EqxStore
    var app: AppInfo

    var body: some View {
        let muted = app.controlled && app.gain == 0
        HStack(spacing: 8) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: 18, height: 18)
                .opacity(muted ? 0.4 : 1)
                .onTapGesture { store.toggleAppMute(app) }
                .help(muted ? "Click to unmute" : "Click to mute")
            Text(app.display_name).lineLimit(1).frame(width: 78, alignment: .leading)
            Slider(value: Binding(get: { app.gain }, set: { v in
                store.setAppVolume(key: app.key, gain: abs(v - 1) < 0.04 ? 1 : (v * 100).rounded() / 100)
            }), in: 0...2)
            .controlSize(.mini)
            .accessibilityLabel("\(app.display_name) volume")
            Text("\(Int((app.gain * 100).rounded()))%")
                .font(.caption)
                .monospacedDigit()
                .foregroundStyle(app.gain > 1 ? Palette.warning : .secondary)
                .frame(width: 36, alignment: .trailing)
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 26)
        .contextMenu {
            Button(muted ? "Unmute" : "Mute") { store.toggleAppMute(app) }
            Button("Reset to 100%") { store.clearApp(key: app.key) }.disabled(!app.controlled)
        }
    }
}
