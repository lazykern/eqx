import SwiftUI

struct PopoverView: View {
    @Bindable var store: EqxStore
    var onOpenEditor: () -> Void

    private let favorites = ["Flat", "Bass boost", "Vocal", "Warm", "Treble boost", "Podcast - speech"]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            if store.connected {
                VStack(alignment: .leading, spacing: 16) {
                    output
                    sound
                    effects
                    if !store.apps.isEmpty { apps }
                }
                .padding(14)
                .fixedSize(horizontal: false, vertical: true)
            } else {
                Text("eqx isn't running.").foregroundStyle(.secondary).padding(14)
            }
            Divider()
            footer
        }
        .frame(width: 340)
        .onAppear { store.refreshLogin() }
    }

    private var header: some View {
        HStack {
            Text("eqx").font(.headline)
            if store.settings.bypass {
                Text("Off").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            OutputMeter(store: store)
            Toggle("Enabled", isOn: Binding(get: { !store.settings.bypass }, set: { store.setEnabled($0) }))
                .toggleStyle(.switch)
                .labelsHidden()
                .help("Turn eqx on or off (⌃⌥⌘E)")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func title(_ s: String) -> some View {
        Text(s).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
    }

    private var output: some View {
        VStack(alignment: .leading, spacing: 6) {
            title("Output")
            Menu {
                ForEach(store.outputs) { o in
                    Button {
                        store.setOutput(o.uid)
                    } label: {
                        if o.is_default { Label(o.name, systemImage: "checkmark") } else { Text(o.name) }
                    }
                }
            } label: {
                Text(store.currentOutputName).lineLimit(1)
            }
            if let c = store.settings.correction {
                SwitchRow(isOn: Binding(get: { c.enabled }, set: { store.setCorrectionEnabled($0) }), small: true) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Headphone tuning")
                        Text(c.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            } else if let s = store.suggestion {
                HStack {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Tune for your headphones?").font(.callout)
                        Text(s.hit.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer()
                    Button("Try") { store.applyAutoEq(s.hit) }
                        .controlSize(.small)
                        .help("Evens out the built-in tuning of \(s.hit.name) using a lab measurement. Optional; turn it off any time.")
                        .disabled(store.autoEqApplying != nil)
                }
            }
        }
    }

    private var sound: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                title("Sound")
                Spacer()
                Menu {
                    ForEach(store.presets, id: \.self) { p in Button(p) { store.loadPreset(p) } }
                } label: {
                    Text(store.activePreset).lineLimit(1)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6)], spacing: 6) {
                ForEach(favorites.filter { store.presets.contains($0) }, id: \.self) { p in
                    let active = store.activePreset == p
                    Button {
                        store.loadPreset(p)
                    } label: {
                        Text(p == "Podcast - speech" ? "Speech" : p)
                            .font(.callout)
                            .lineLimit(1)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 5)
                            .background(active ? Color.accentColor.opacity(0.18) : Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 6))
                            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(active ? Color.accentColor : .clear))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
            }
        }
    }

    private var effects: some View {
        VStack(alignment: .leading, spacing: 6) {
            title("Effects")
            ForEach(EffectKind.quick) { k in
                SwitchRow(isOn: Binding(get: { store.isEffectOn(k) }, set: { store.setEffect(k, on: $0) }), small: true) {
                    Text(k.title)
                }
                .help(k.blurb)
            }
        }
    }

    private var apps: some View {
        VStack(alignment: .leading, spacing: 6) {
            title("Apps")
            ForEach(store.apps.prefix(6)) { app in
                AppVolumeRow(store: store, app: app, compact: true)
            }
        }
    }

    private var footer: some View {
        HStack {
            Button("Open eqx…", action: onOpenEditor)
            Spacer()
            Menu {
                Toggle("Start at Login", isOn: Binding(get: { store.startAtLogin }, set: { store.setStartAtLogin($0) }))
                Button("Open Editor in Terminal") { store.openTerminalEditor() }
                Divider()
                Button("Quit eqx") { store.quitAll() }
            } label: {
                Image(systemName: "power")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Quit")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }
}
