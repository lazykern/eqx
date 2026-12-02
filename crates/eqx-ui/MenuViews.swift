import SwiftUI

struct MenuHeaderView: View {
    @Bindable var store: EqxStore

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .top, spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("eqx").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.primary)
                    if store.connected {
                        if store.holdBypass {
                            Text("Hearing original").font(.caption.weight(.medium)).foregroundStyle(Palette.accent).lineLimit(1)
                        } else if store.comparing {
                            HStack(spacing: 6) {
                                Text("Compare").font(.caption).foregroundStyle(.secondary)
                                Button { store.selectCompareSlot(b: false) } label: {
                                    Text("A").font(.system(size: 11, weight: !store.compareIsB ? .semibold : .regular))
                                        .padding(.horizontal, 6).padding(.vertical, 1)
                                        .background(!store.compareIsB ? Palette.accent.opacity(0.22) : Color.primary.opacity(0.07))
                                        .clipShape(RoundedRectangle(cornerRadius: 4))
                                }.buttonStyle(.plain)
                                Button { store.selectCompareSlot(b: true) } label: {
                                    Text("B").font(.system(size: 11, weight: store.compareIsB ? .semibold : .regular))
                                        .padding(.horizontal, 6).padding(.vertical, 1)
                                        .background(store.compareIsB ? Palette.accent.opacity(0.22) : Color.primary.opacity(0.07))
                                        .clipShape(RoundedRectangle(cornerRadius: 4))
                                }.buttonStyle(.plain)
                                Button("Stop") { store.stopComparing() }
                                    .font(.caption)
                                    .buttonStyle(.plain)
                                    .foregroundStyle(.secondary)
                                    .help("End compare and keep the slot you're hearing")
                            }
                            if let trim = store.compareTrimLabel {
                                Text(trim).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                            }
                        } else {
                            let eq = store.eqPresetLabel
                            let fx = store.fxPresetLabel
                            if eq == fx {
                                Text(eq).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            } else {
                                Text("EQ: \(eq)").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                Text("Effects: \(fx)").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                    }
                }
                Spacer()
                if store.connected && !store.settings.bypass { OutputMeter(store: store) }
                Toggle("Enabled", isOn: Binding(get: { !store.settings.bypass }, set: { store.setEnabled($0) }))
                    .toggleStyle(MenuSwitchStyle())
                    .labelsHidden()
                    .disabled(!store.connected)
                    .help("Turn eqx on or off")
            }
            ForEach(store.notices) { NoticeLine(notice: $0) }
        }
        .padding(.leading, 24).padding(.trailing, 16)
        .padding(.vertical, 4)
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
            .background(Circle().fill(selected ? Palette.accent : Color.primary.opacity(0.1)))
    }
}

struct MenuAppRow: View {
    @Bindable var store: EqxStore
    var app: AppInfo

    var body: some View {
        let inCall = store.callsBypass && store.calls.contains { $0.key == app.key }
        let muted = !inCall && app.controlled && app.gain == 0
        HStack(spacing: 8) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: 18, height: 18)
                .opacity(muted || inCall ? 0.4 : 1)
                .onTapGesture {
                    if !inCall { store.toggleAppMute(app) }
                }
                .help(inCall ? "In a call, unprocessed" : (muted ? "Click to unmute" : "Click to mute"))
            Text(app.display_name).lineLimit(1).frame(width: 78, alignment: .leading)
            Slider(value: Binding(get: { app.gain }, set: { v in
                store.setAppVolume(key: app.key, gain: abs(v - 1) < 0.04 ? 1 : (v * 100).rounded() / 100)
            }), in: 0...2)
            .controlSize(.mini)
            .disabled(inCall)
            .accessibilityLabel("\(app.display_name) volume")
            Text("\(Int((app.gain * 100).rounded()))%")
                .font(.pixel(11))
                .foregroundStyle(!inCall && app.gain > 1 ? Palette.warning : .secondary)
                .opacity(inCall ? 0.5 : 1)
                .frame(width: 36, alignment: .trailing)
        }
        .padding(.leading, 24).padding(.trailing, 16)
        .frame(minHeight: 26)
        .contextMenu {
            Button(muted ? "Unmute" : "Mute") { store.toggleAppMute(app) }.disabled(inCall)
            Button("Reset to 100%") { store.clearApp(key: app.key) }.disabled(inCall || !app.controlled)
        }
    }
}

struct MenuSwitchStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Capsule()
            .fill(configuration.isOn ? Palette.accent : Color.primary.opacity(0.18))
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
