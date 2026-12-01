import SwiftUI

struct MenuHeaderView: View {
    @Bindable var store: EqxStore

    var body: some View {
        HStack(spacing: 8) {
            Text("eqx").font(.system(size: 13, weight: .bold))
            Spacer()
            if store.connected && !store.settings.bypass { OutputMeter(store: store) }
            Toggle("Enabled", isOn: Binding(get: { !store.settings.bypass }, set: { store.setEnabled($0) }))
                .toggleStyle(MenuSwitchStyle())
                .labelsHidden()
                .disabled(!store.connected)
                .help("Turn eqx on or off (⌃⌥⌘E)")
        }
        .padding(.leading, 24).padding(.trailing, 16)
        .frame(height: 30)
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
                .toggleStyle(MenuSwitchStyle())
                .labelsHidden()
        }
        .padding(.leading, 24).padding(.trailing, 16)
        .frame(minHeight: 28)
        .accessibilityElement(children: .combine)
    }
}

struct DeviceIcon: View {
    var symbol: String
    var selected: Bool

    static func symbol(for name: String) -> String {
        let n = name.lowercased()
        if n.contains("airpods") { return "airpods" }
        if n.contains("headphone") || n.contains("headset") || n.contains("buds") { return "headphones" }
        if n.contains("macbook") || n.contains("built-in") { return "laptopcomputer" }
        if n.contains("display") || n.contains("hdmi") || n.contains("tv") { return "tv" }
        return "hifispeaker"
    }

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
        .padding(.leading, 24).padding(.trailing, 16)
        .frame(minHeight: 26)
        .contextMenu {
            Button(muted ? "Unmute" : "Mute") { store.toggleAppMute(app) }
            Button("Reset to 100%") { store.clearApp(key: app.key) }.disabled(!app.controlled)
        }
    }
}

struct MenuSwitchStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Capsule()
            .fill(configuration.isOn ? Color.accentColor : Color.primary.opacity(0.18))
            .frame(width: 30, height: 18)
            .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                Circle().fill(.white).shadow(color: .black.opacity(0.2), radius: 1, y: 0.5).padding(2)
            }
            .animation(.easeOut(duration: 0.12), value: configuration.isOn)
            .contentShape(Capsule())
            .onTapGesture { configuration.isOn.toggle() }
            .accessibilityElement()
            .accessibilityAddTraits(.isButton)
            .accessibilityValue(configuration.isOn ? "On" : "Off")
            .accessibilityAction { configuration.isOn.toggle() }
    }
}
