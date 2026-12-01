import SwiftUI
import UniformTypeIdentifiers

// MARK: Effects

struct EffectsPage: View {
    @Bindable var store: EqxStore

    var body: some View {
        Form {
            if store.settings.effects.isEmpty {
                Section {
                    HStack {
                        Text("No effects yet. Effects run after the EQ, in the order shown here.")
                            .foregroundStyle(.secondary)
                        Spacer()
                        AddEffectMenu(store: store).fixedSize()
                    }
                }
            }
            ForEach(Array(store.settings.effects.enumerated()), id: \.element.id) { idx, eff in
                Section {
                    if eff.isEnabled {
                        if case .Room(let r) = eff {
                            Picker("Space", selection: Binding(get: { RoomParams.presets.first(where: { $0.1.size == r.size && $0.1.rt60_s == r.rt60_s })?.0 ?? "Custom" }, set: { name in
                                guard let p = RoomParams.presets.first(where: { $0.0 == name })?.1 else { return }
                                store.mutate { s in if idx < s.effects.count { var n = p; n.mix = r.mix; s.effects[idx] = .Room(n) } }
                            })) {
                                ForEach(RoomParams.presets, id: \.0) { Text($0.0).tag($0.0) }
                                Text("Custom").tag("Custom")
                            }
                        }
                        ForEach(eff.params) { p in
                            ParamRow(store: store, effectIndex: idx, param: p)
                        }
                    }
                } header: {
                    HStack {
                        Toggle(isOn: Binding(get: { eff.isEnabled }, set: { v in store.mutate { s in if idx < s.effects.count { s.effects[idx].isEnabled = v } } })) {
                            Label(eff.title, systemImage: eff.kind.symbol)
                                .font(.headline)
                                .foregroundStyle(.primary)
                        }
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        Spacer()
                        Menu {
                            Button("Move Up") { store.moveEffect(from: idx, by: -1) }.disabled(idx == 0)
                            Button("Move Down") { store.moveEffect(from: idx, by: 1) }.disabled(idx == store.settings.effects.count - 1)
                            Divider()
                            Button("Remove", role: .destructive) { store.removeEffect(at: idx) }
                        } label: { Image(systemName: "ellipsis.circle") }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .accessibilityLabel("Options for \(eff.title)")
                    }
                } footer: {
                    Text(eff.kind.blurb).font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
    }
}

struct AddEffectMenu: View {
    @Bindable var store: EqxStore

    var body: some View {
        Menu {
            ForEach(EffectKind.builtins.filter { store.effectIndex($0) == nil }) { k in
                Button { store.setEffect(k, on: true) } label: { Label(k.title, systemImage: k.symbol) }
            }
            Divider()
            Menu("Audio Units") {
                if store.audioUnitsLoading {
                    Text("Loading…")
                } else if store.audioUnits.isEmpty {
                    Text("None found")
                } else {
                    ForEach(store.audioUnits) { au in
                        Button(au.name) { store.addAudioUnit(au) }
                    }
                }
            }
        } label: {
            Label("Add Effect", systemImage: "plus")
        }
        .onAppear { store.loadAudioUnits() }
        .help("Add an effect")
    }
}

struct ParamRow: View {
    @Bindable var store: EqxStore
    var effectIndex: Int
    var param: EffectParam

    var body: some View {
        LabeledContent(param.label) {
            HStack {
                Slider(value: Binding(get: { param.value }, set: { v in
                    store.mutate({ s in if effectIndex < s.effects.count { param.apply(&s.effects[effectIndex], v) } }, recordUndo: false)
                }), in: param.range, onEditingChanged: { if $0 { store.beginUndoGroup() } })
                .frame(minWidth: 160, maxWidth: 280)
                Text(param.display(param.value)).monospacedDigit().foregroundStyle(.secondary).frame(width: 76, alignment: .trailing)
            }
        }
    }
}

// MARK: Headphones & outputs

struct HeadphonesPage: View {
    @Bindable var store: EqxStore
    @State private var query = ""
    @State private var importing = false
    @State private var dropTargeted = false

    var body: some View {
        Form {
            Section {
                if let c = store.settings.correction {
                    HStack(alignment: .top, spacing: 16) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(c.name).font(.title3.weight(.semibold))
                            Text("\(c.bands.count) filters · applied before your sound settings")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Toggle("On", isOn: Binding(get: { c.enabled }, set: { store.setCorrectionEnabled($0) }))
                            .toggleStyle(.switch)
                            .labelsHidden()
                            .accessibilityLabel("Correction on")
                    }
                    MiniCurve(bands: c.bands)
                        .frame(height: 70)
                        .opacity(c.enabled ? 1 : 0.4)
                    HStack {
                        Button("Remove Correction", role: .destructive) { store.setCorrection(nil) }
                        Spacer()
                        Button("Import File…") { importing = true }
                    }
                } else {
                    if let s = store.suggestion {
                        SuggestionBanner(store: store, suggestion: s)
                    }
                    Text("Off for this output. To use one, search for your headphone model below or import an EqualizerAPO / AutoEq ParametricEQ.txt file.")
                        .foregroundStyle(.secondary)
                    HStack {
                        Spacer()
                        Button("Import File…") { importing = true }
                    }
                }
            } header: {
                Text("Headphone Correction · \(store.currentOutputName)")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Every headphone model has its own tuning: some are bassy, some are sharp. A correction uses a lab measurement of your model to even that out, so your headphones sound closer to a neutral reference and sound presets behave the same on any pair.")
                    Text("It's optional. Results depend on fit (especially for in-ears) and unit-to-unit variation, and you may simply prefer your headphones as they are. Hold “Hold to hear original” on the Sound page to compare. Corrections are saved per output and are never changed by loading a preset.")
                }
                .font(.caption).foregroundStyle(.secondary)
            }

            if !store.savedCorrections.isEmpty {
                Section {
                    ForEach(store.savedCorrections, id: \.name) { saved in
                        HStack {
                            Text(saved.name)
                            Spacer()
                            if store.settings.correction?.name == saved.name {
                                Label("In use", systemImage: "checkmark").foregroundStyle(.secondary)
                            } else {
                                Button("Use") { store.useSavedCorrection(saved.name) }
                            }
                        }
                        .contextMenu {
                            Button("Remove from List", role: .destructive) { store.forgetCorrection(saved.name) }
                        }
                    }
                } header: {
                    Text("Your Headphones")
                } footer: {
                    Text("macOS can't tell which wired headphones are plugged in, so when you swap pairs on the same jack or adapter, pick them here or from the menu bar.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }

            Section("Find a Correction") {
                HStack {
                    TextField("Search", text: $query, prompt: Text("Model, e.g. HD 650 or AirPods Pro 2"))
                        .textFieldStyle(.roundedBorder)
                        .labelsHidden()
                        .onSubmit { store.searchAutoEq(query) }
                    Button("Search") { store.searchAutoEq(query) }
                        .disabled(query.trimmingCharacters(in: .whitespaces).isEmpty)
                    if store.autoEqSearching { ProgressView().controlSize(.small) }
                }
                ForEach(store.autoEqHits.prefix(30)) { hit in
                    HStack {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(hit.name)
                            Text("Measured by \(hit.source)").font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        if store.autoEqApplying == hit.path {
                            ProgressView().controlSize(.small)
                        } else if store.settings.correction?.name == hit.name {
                            Label("In use", systemImage: "checkmark").foregroundStyle(.secondary)
                        } else {
                            Button("Use") { store.applyAutoEq(hit) }
                                .disabled(store.autoEqApplying != nil)
                        }
                    }
                }
                if !store.autoEqSearching && store.autoEqHits.isEmpty && !query.isEmpty {
                    Text("Press Return to search the AutoEq database (about 5,000 headphones).").font(.caption).foregroundStyle(.secondary)
                }
            }

            Section {
                ForEach(store.outputs) { out in
                    OutputRow(store: store, output: out)
                }
            } header: {
                Text("Outputs")
            } footer: {
                Text("Click an output to play through it. The menu next to each one picks a sound preset to load whenever that output becomes active.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.plainText, .text]) { result in
            if case .success(let url) = result {
                let ok = url.startAccessingSecurityScopedResource()
                store.importCorrection(from: url)
                if ok { url.stopAccessingSecurityScopedResource() }
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first else { return false }
            store.importCorrection(from: url)
            return true
        } isTargeted: { dropTargeted = $0 }
        .overlay {
            if dropTargeted {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(Palette.accent, style: StrokeStyle(lineWidth: 2, dash: [6]))
                    .overlay(Text("Drop a ParametricEQ.txt file").font(.headline).padding(8).background(.regularMaterial, in: Capsule()))
                    .padding(8)
                    .allowsHitTesting(false)
            }
        }
    }
}

struct OutputRow: View {
    @Bindable var store: EqxStore
    var output: OutputItem

    var body: some View {
        HStack(spacing: 12) {
            HStack(spacing: 12) {
                DeviceIcon(symbol: DeviceIcon.symbol(for: output.name), selected: output.is_default)
                VStack(alignment: .leading, spacing: 1) {
                    Text(output.name).lineLimit(1)
                    Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
            }
            .contentShape(Rectangle())
            .onTapGesture { if !output.is_default { store.setOutput(output.uid) } }
            .help(output.is_default ? "Playing through this output" : "Click to play through this output")
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(output.is_default ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { store.setOutput(output.uid) }
            Picker("Sound on connect", selection: Binding(get: { store.deviceProfiles[output.uid] ?? "" }, set: { v in
                store.setDeviceProfile(uid: output.uid, preset: v.isEmpty ? nil : v)
            })) {
                Text("Keep current sound").tag("")
                Divider()
                ForEach(store.presets, id: \.self) { Text($0).tag($0) }
            }
            .labelsHidden()
            .frame(width: 190)
            .help("Sound preset to load when this output becomes active")
        }
    }

    private var subtitle: String {
        let c = store.corrections[output.uid].map { "Correction: \($0.name)" } ?? "No correction"
        return output.is_default ? "In use · \(c)" : c
    }
}

// MARK: Apps

struct AppsPage: View {
    @Bindable var store: EqxStore

    var body: some View {
        Form {
            Section {
                if store.apps.isEmpty {
                    Text("Apps appear here while they play sound.").foregroundStyle(.secondary)
                }
                ForEach(store.apps) { app in
                    AppVolumeRow(store: store, app: app, compact: false)
                }
            } footer: {
                Text("Volume is relative to the system volume. Up to 8 apps can be adjusted; above 100% is boosted and protected by the limiter.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
    }
}

struct AppVolumeRow: View {
    @Bindable var store: EqxStore
    var app: AppInfo
    var compact: Bool

    var body: some View {
        let muted = app.controlled && app.gain == 0
        HStack(spacing: 10) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: compact ? 18 : 24, height: compact ? 18 : 24)
            VStack(alignment: .leading, spacing: 0) {
                Text(app.display_name).lineLimit(1)
                if !compact {
                    Text(app.running ? "Playing" : "Not playing").font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(width: compact ? 90 : 150, alignment: .leading)
            Button {
                store.toggleAppMute(app)
            } label: {
                Image(systemName: muted ? "speaker.slash.fill" : "speaker.wave.2.fill").frame(width: 18)
            }
            .buttonStyle(.borderless)
            .help(muted ? "Unmute" : "Mute")
            .accessibilityLabel(muted ? "Unmute \(app.display_name)" : "Mute \(app.display_name)")
            Slider(value: Binding(get: { app.gain }, set: { v in
                store.setAppVolume(key: app.key, gain: abs(v - 1) < 0.04 ? 1 : (v * 100).rounded() / 100)
            }), in: 0...2)
            .accessibilityLabel("\(app.display_name) volume")
            Text("\(Int((app.gain * 100).rounded()))%")
                .monospacedDigit()
                .foregroundStyle(app.gain > 1 ? Palette.warning : .secondary)
                .frame(width: 44, alignment: .trailing)
        }
        .contextMenu {
            Button("Reset to 100%") { store.clearApp(key: app.key) }.disabled(!app.controlled)
        }
    }
}

// MARK: Settings

struct SettingsPage: View {
    @Bindable var store: EqxStore
    @State private var custom = Palette.accent

    var body: some View {
        let prefs = UiPrefs.shared
        Form {
            Section {
                HStack(spacing: 10) {
                    ForEach(UiPrefs.choices, id: \.id) { choice in
                        AccentSwatch(label: choice.label, color: color(for: choice.id), selected: prefs.accent == choice.id) {
                            prefs.setAccent(choice.id)
                        }
                    }
                    ColorPicker(selection: Binding(get: { custom }, set: { c in
                        custom = c
                        prefs.setAccent(c.hexString)
                    }), supportsOpacity: false) {
                        Text("Custom").font(.caption).foregroundStyle(prefs.isCustom ? Palette.ink : .secondary)
                    }
                    .fixedSize()
                }
            } header: {
                Text("Accent")
            } footer: {
                Text("Used for the parts that are live: the EQ curve, switches, the selected band and meter peaks. The terminal UI uses it too (:accent).")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("General") {
                SwitchRow(isOn: Binding(get: { store.startAtLogin }, set: { store.setStartAtLogin($0) })) {
                    Text("Start at Login")
                }
                Button("Show Setup Assistant…") {
                    NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .onAppear { store.refreshLogin() }
    }

    private func color(for id: String) -> Color {
        switch id {
        case "blue": return Color(hex: 0x2F6BFF)
        case "system": return Color(nsColor: .controlAccentColor)
        default: return Color(hex: 0xFF6B3D)
        }
    }
}

struct AccentSwatch: View {
    var label: String
    var color: Color
    var selected: Bool
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                RoundedRectangle(cornerRadius: 4)
                    .fill(color)
                    .frame(width: 44, height: 26)
                    .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(selected ? Palette.ink : Palette.hairline, lineWidth: selected ? 2 : 1))
                Text(label).font(.caption).foregroundStyle(selected ? Palette.ink : .secondary)
            }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
