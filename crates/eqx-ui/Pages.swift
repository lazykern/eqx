import SwiftUI
import UniformTypeIdentifiers

// MARK: Effects

struct EffectsPage: View {
    @Bindable var store: EqxStore

    var body: some View {
        let chain = store.settings.effects
        VStack(spacing: 0) {
            PageTopBar {
                PixelLabel(text: store.settings.effects_bypass ? "Effects bypassed" : chain.isEmpty ? "No effects" : "\(chain.count) in chain · after the EQ")
            } trailing: {
                Toggle("Effects", isOn: Binding(get: { !store.settings.effects_bypass }, set: store.setEffectsEnabled))
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .disabled(!store.canToggleProcessingStages)
                PresetMenu(store: store).menuStyle(.borderlessButton).fixedSize()
                AddEffectMenu(store: store).menuStyle(.borderlessButton).fixedSize()
            }
            PageScroll {
                if chain.isEmpty {
                    Text("Effects shape the sound after the EQ, in the order shown here. Add one with Add Effect.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                ForEach(Array(chain.enumerated()), id: \.offset) { idx, eff in
                    PanelStack {
                        HStack(spacing: 10) {
                            Image(systemName: eff.kind.symbol)
                                .frame(width: 18)
                                .foregroundStyle(eff.isEnabled ? Palette.accent : .secondary)
                            Text(eff.title).font(.system(size: 13, weight: .semibold))
                            PixelLabel(text: "\(idx + 1)")
                            Spacer()
                            Menu {
                                Button("Move Up") { store.moveEffect(from: idx, by: -1) }.disabled(idx == 0)
                                Button("Move Down") { store.moveEffect(from: idx, by: 1) }.disabled(idx == chain.count - 1)
                                Divider()
                                Button("Remove", role: .destructive) { store.removeEffect(at: idx) }
                            } label: { Image(systemName: "ellipsis") }
                            .menuStyle(.borderlessButton)
                            .menuIndicator(.hidden)
                            .fixedSize()
                            .accessibilityLabel("Options for \(eff.title)")
                            Toggle(eff.title, isOn: Binding(get: { eff.isEnabled }, set: { store.setEffectEnabled(at: idx, on: $0) }))
                                .toggleStyle(.switch)
                                .controlSize(.small)
                                .labelsHidden()
                        }
                        .panelRow()
                        .help(eff.kind.blurb)
                        if eff.isEnabled {
                            ForEach(eff.params) { p in
                                HairlineDivider()
                                ParamRow(store: store, effectIndex: idx, param: p).panelRow()
                            }
                        }
                    }
                }
            }
        }
    }
}

struct AddEffectMenu: View {
    @Bindable var store: EqxStore

    var body: some View {
        Menu {
            ForEach(EffectKind.builtins) { k in
                Button { store.addEffect(k) } label: { Label(k.title, systemImage: k.symbol) }
            }
        } label: {
            Label("Add Effect", systemImage: "plus")
        }
        .disabled(store.settings.effects.count >= 16)
        .help("Add an effect")
    }
}

struct ParamRow: View {
    @Bindable var store: EqxStore
    var effectIndex: Int
    var param: EffectParam

    var body: some View {
        HStack(spacing: 12) {
            Text(param.label).foregroundStyle(.secondary).frame(width: 110, alignment: .leading)
            if param.isToggle {
                Spacer()
                Toggle(param.label, isOn: Binding(get: { param.value >= 0.5 }, set: { v in
                    store.mutate({ s in if effectIndex < s.effects.count { param.apply(&s.effects[effectIndex], v ? 1.0 : 0.0) } })
                }))
                .labelsHidden()
                .toggleStyle(.switch)
                .controlSize(.small)
            } else {
                Slider(value: Binding(get: { param.value }, set: { v in
                    store.mutate({ s in if effectIndex < s.effects.count { param.apply(&s.effects[effectIndex], v) } }, recordUndo: false)
                }), in: param.range, onEditingChanged: { if $0 { store.beginUndoGroup() } })
                Text(param.display(param.value)).font(.pixel(11)).foregroundStyle(Palette.ink).frame(width: 80, alignment: .trailing)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

// MARK: Headphones & outputs

struct HeadphonesPage: View {
    @Bindable var store: EqxStore
    @State private var query = ""
    @State private var importing = false
    @State private var dropTargeted = false

    var body: some View {
        VStack(spacing: 0) {
            PageTopBar {
                PixelLabel(text: "Output · \(store.currentOutputName)")
            } trailing: {
                Button { importing = true } label: { Label("Import File…", systemImage: "square.and.arrow.down") }
                    .buttonStyle(.borderless)
                    .help("Import an Equalizer APO / ParametricEQ.txt file")
            }
            PageScroll {
                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Headphone correction") {
                        InfoButton(text: "Every headphone model has its own tuning: some are bassy, some are sharp. A correction uses a lab measurement of your model to even that out, so your headphones sound closer to a neutral reference and sound presets behave the same on any pair.\n\nIt's optional. Results depend on fit (especially for in-ears) and unit-to-unit variation. Hold “Hold for original” in the toolbar to compare. Corrections are saved per output and are never changed by loading a preset.")
                    }
                    if let c = store.settings.correction {
                        PanelStack {
                            HStack(alignment: .top, spacing: 16) {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(c.name).font(.system(size: 15, weight: .semibold))
                                    PixelLabel(text: "\(c.bands.count) filters · before your sound")
                                }
                                Spacer()
                                Toggle("On", isOn: Binding(get: { c.enabled }, set: { store.setCorrectionEnabled($0) }))
                                    .toggleStyle(.switch)
                                    .labelsHidden()
                                    .accessibilityLabel("Correction on")
                            }
                            .panelRow()
                            MiniCurve(bands: c.bands)
                                .frame(height: 70)
                                .opacity(c.enabled ? 1 : 0.4)
                                .padding(.horizontal, 14)
                            HairlineDivider().padding(.top, 10)
                            HStack {
                                Button("Remove Correction", role: .destructive) { store.setCorrection(nil) }
                                    .buttonStyle(.borderless)
                                Spacer()
                            }
                            .panelRow()
                        }
                    } else {
                        Text("Off for this output. Import a ParametricEQ.txt file or choose a saved correction.")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }

                if !store.savedCorrections.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionHeader(title: "Your headphones") {
                            InfoButton(text: "macOS can't tell which wired headphones are plugged in, so when you swap pairs on the same jack or adapter, pick them here or from the menu bar.")
                        }
                        PanelStack {
                            ForEach(Array(store.savedCorrections.enumerated()), id: \.element.name) { i, saved in
                                if i > 0 { HairlineDivider() }
                                HStack {
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(saved.name)
                                        if !saved.source.isEmpty {
                                            Text("Measured by \(saved.source)").font(.caption).foregroundStyle(.secondary)
                                        }
                                    }
                                    Spacer()
                                    if store.settings.correction?.name == saved.name {
                                        PixelLabel(text: "In use", color: Palette.accent)
                                    } else {
                                        Button("Use") { store.useSavedCorrection(saved.name) }.buttonStyle(.borderless)
                                    }
                                }
                                .panelRow()
                                .contextMenu {
                                    Button("Remove from List", role: .destructive) { store.forgetCorrection(saved.name) }
                                }
                            }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Find in AutoEq") {
                        InfoButton(text: "Search ~5,000 headphone measurements from AutoEq.")
                    }
                    PanelStack {
                        HStack(spacing: 8) {
                            TextField("Search headphones (e.g. HD 650)", text: $query)
                                .textFieldStyle(.roundedBorder)
                                .onSubmit { store.searchAutoEq(query) }
                            Button("Search") { store.searchAutoEq(query) }
                            if store.autoEqSearching { ProgressView().controlSize(.small) }
                        }
                        .panelRow()
                        ForEach(store.autoEqHits.prefix(12)) { hit in
                            HairlineDivider()
                            HStack {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(hit.name)
                                    Text(hit.source).font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                Button(store.autoEqApplying == hit.path ? "Applying…" : "Use") {
                                    store.applyAutoEq(hit)
                                }
                                .disabled(store.autoEqApplying != nil)
                            }
                            .panelRow()
                        }
                    }
                }


                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Outputs") {
                        InfoButton(text: "Click an output to play through it. The menu next to each one picks a sound preset to load whenever that output becomes active.")
                    }
                    PanelStack {
                        ForEach(Array(store.outputs.enumerated()), id: \.element.id) { i, out in
                            if i > 0 { HairlineDivider() }
                            OutputRow(store: store, output: out).panelRow()
                        }
                    }
                }
            }
        }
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
                RoundedRectangle(cornerRadius: 6)
                    .strokeBorder(Palette.accent, style: StrokeStyle(lineWidth: 2, dash: [6]))
                    .overlay(Text("Drop a ParametricEQ.txt file").font(.headline).padding(8).background(Palette.panel, in: RoundedRectangle(cornerRadius: 4)))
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
        VStack(spacing: 0) {
            PageTopBar {
                PixelLabel(text: "Playing now")
            } trailing: {
                InfoButton(text: "Volume is relative to the system volume. Up to 8 apps can be adjusted; above 100% is boosted and protected by the limiter.")
            }
            PageScroll {
                if store.apps.isEmpty {
                    Text("Apps appear here while they play sound.").font(.callout).foregroundStyle(.secondary)
                } else {
                    PanelStack {
                        ForEach(Array(store.apps.enumerated()), id: \.element.id) { i, app in
                            if i > 0 { HairlineDivider() }
                            AppVolumeRow(store: store, app: app, compact: false).panelRow()
                        }
                    }
                }
            }
        }
    }
}

struct AppVolumeRow: View {
    @Bindable var store: EqxStore
    var app: AppInfo
    var compact: Bool

    var body: some View {
        let inCall = store.callsBypass && store.calls.contains { $0.key == app.key }
        let muted = !inCall && app.controlled && app.gain == 0
        HStack(spacing: 10) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: compact ? 18 : 24, height: compact ? 18 : 24)
                .opacity(muted || inCall ? 0.45 : 1)
            VStack(alignment: .leading, spacing: 0) {
                Text(app.display_name).lineLimit(1)
                if !compact {
                    Text(inCall ? "In a call, unprocessed" : (app.running ? "Playing" : "Not playing")).font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(width: compact ? 90 : 150, alignment: .leading)
            Button {
                store.toggleAppMute(app)
            } label: {
                Image(systemName: muted ? "speaker.slash.fill" : "speaker.wave.2.fill").frame(width: 18)
            }
            .buttonStyle(.borderless)
            .disabled(inCall)
            .help(inCall ? "Unavailable while in a call (unprocessed)" : (muted ? "Unmute" : "Mute"))
            .accessibilityLabel(muted ? "Unmute \(app.display_name)" : "Mute \(app.display_name)")
            Slider(value: Binding(get: { app.gain }, set: { v in
                store.setAppVolume(key: app.key, gain: abs(v - 1) < 0.04 ? 1 : (v * 100).rounded() / 100)
            }), in: 0...2)
            .disabled(inCall)
            .accessibilityLabel("\(app.display_name) volume")
            Text("\(Int((app.gain * 100).rounded()))%")
                .font(.pixel(11))
                .foregroundStyle(!inCall && app.gain > 1 ? Palette.warning : .secondary)
                .opacity(inCall ? 0.5 : 1)
                .frame(width: 44, alignment: .trailing)
        }
        .contextMenu {
            Button("Reset to 100%") { store.clearApp(key: app.key) }.disabled(inCall || !app.controlled)
        }
    }
}

// MARK: Settings

struct SettingsPage: View {
    @Bindable var store: EqxStore
    @State private var custom = UiPrefs.shared.isCustom ? Palette.accent : Color(hex: 0x2F6BFF)

    var body: some View {
        let prefs = UiPrefs.shared
        VStack(spacing: 0) {
            PageTopBar {
                PixelLabel(text: "Settings")
            } trailing: {
                EmptyView()
            }
            PageScroll {
                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Accent") {
                        InfoButton(text: "Used only for what is live: the EQ curve, switches, the selected band and meter peaks. Follows your macOS accent unless you pick a custom colour. The terminal UI shares it (:accent).")
                    }
                    HStack(alignment: .top, spacing: 16) {
                        AccentSwatch(label: "macOS accent", color: Color(nsColor: .controlAccentColor), selected: !prefs.isCustom) {
                            prefs.setAccent("system")
                        }
                        AccentSwatch(label: "Custom", color: custom, selected: prefs.isCustom) {
                            prefs.setAccent(custom.hexString)
                            ColorPanelBridge.shared.open(initial: custom) { c in
                                custom = c
                                prefs.setAccent(c.hexString)
                            }
                        }
                        .help("Pick a custom colour")
                    }
                }
                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader("General")
                    PanelStack {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Interface")
                                Text("Stored in ~/.config/eqx/ui.toml").font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Picker("", selection: Binding(get: { prefs.uiStyle }, set: { prefs.setUiStyle($0) })) {
                                Text("Normal").tag(UiStyle.normal)
                                Text("Native macOS").tag(UiStyle.native)
                                Text("Classic").tag(UiStyle.classic)
                            }
                            .labelsHidden()
                            .frame(width: 170)
                        }
                        .panelRow()
                        HairlineDivider()
                        SwitchRow(isOn: Binding(get: { store.startAtLogin }, set: { store.setStartAtLogin($0) })) {
                            Text("Start at Login")
                        }
                        .panelRow()
                        HairlineDivider()
                        Button("Show Setup Assistant…") {
                            NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
                        }
                        .buttonStyle(.borderless)
                        .panelRow()
                    }
                }
            }
        }
        .onAppear { store.refreshLogin() }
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
