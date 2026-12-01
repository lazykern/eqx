import SwiftUI

struct StudioView: View {
    @Bindable var store: EqxStore
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @State private var saving = false
    @State private var showOnboarding = false

    private var page: Page { Page(rawValue: pageRaw) ?? .sound }

    var body: some View {
        NavigationSplitView {
            List(selection: Binding(get: { Optional(pageRaw) }, set: { if let v = $0 { pageRaw = v } })) {
                ForEach(Page.allCases) { p in
                    Label(p.title, systemImage: p.symbol).tag(p.rawValue)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Palette.panel)
            .navigationSplitViewColumnWidth(min: 170, ideal: 190, max: 240)
            .safeAreaInset(edge: .top) { Color.clear.frame(height: 12) }
            .safeAreaInset(edge: .bottom) {
                SidebarFooter(store: store)
            }
        } detail: {
            VStack(spacing: 0) {
                HeaderBar(store: store, title: page.title, onSave: { saving = true }) {
                    if page == .effects { AddEffectMenu(store: store).menuStyle(.borderlessButton).fixedSize() }
                }
                Divider()
                Group {
                if !store.connected {
                    OfflineView(store: store)
                } else {
                    switch page {
                    case .sound: SoundPage(store: store)
                    case .effects: EffectsPage(store: store)
                    case .headphones: HeadphonesPage(store: store)
                    case .apps: AppsPage(store: store)
                    case .settings: SettingsPage(store: store)
                    }
                }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .background(Palette.canvas)
            .ignoresSafeArea(.container, edges: .top)
            .overlay(alignment: .top) { MessageBanner(store: store).padding(.horizontal, 20) }
            .animation(.easeOut(duration: 0.15), value: store.message.isEmpty)
        }
        .toolbar(.hidden, for: .windowToolbar)
        .tint(Palette.accent)
        .sheet(isPresented: $saving) { SavePresetSheet(store: store, isPresented: $saving) }
        .sheet(isPresented: $showOnboarding) { OnboardingView(store: store) { onboarded = true; showOnboarding = false } }
        .onAppear { if !onboarded { showOnboarding = true } }
        .onReceive(NotificationCenter.default.publisher(for: .eqxShowOnboarding)) { _ in showOnboarding = true }
        .onReceive(NotificationCenter.default.publisher(for: .eqxSavePreset)) { _ in saving = true }
    }
}

struct HeaderBar<Extra: View>: View {
    @Bindable var store: EqxStore
    var title: String
    var onSave: () -> Void
    @ViewBuilder var extra: () -> Extra

    var body: some View {
        HStack(spacing: 18) {
            Text(title).font(.title3.weight(.semibold))
            Spacer()
            extra()
            PresetMenu(store: store, onSave: onSave)
                .menuStyle(.borderlessButton)
                .fixedSize()
            OutputMenu(store: store)
                .menuStyle(.borderlessButton)
                .fixedSize()
            HStack(spacing: 6) {
                Text(store.settings.bypass ? "Off" : "On")
                    .foregroundStyle(store.settings.bypass ? Palette.warning : .secondary)
                    .monospacedDigit()
                Toggle("eqx", isOn: Binding(get: { !store.settings.bypass }, set: { store.setEnabled($0) }))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
            }
            .help("Turn eqx on or off (⌃⌥⌘E)")
        }
        .padding(.horizontal, 20)
        .frame(height: 52)
    }
}

struct SidebarFooter: View {
    @Bindable var store: EqxStore

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let c = store.settings.activeCorrection {
                Label(c.name, systemImage: "headphones")
                    .font(.caption)
                    .lineLimit(1)
                    .help("Headphone correction for this output")
            }
            HStack(spacing: 8) {
                Text(store.connected ? store.currentOutputName : "Not connected")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if store.connected { OutputMeter(store: store) }
            }
            if store.settings.bypass && store.connected {
                Text("eqx is off").font(.caption.weight(.semibold)).foregroundStyle(Palette.warning)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
    }
}

struct OfflineView: View {
    @Bindable var store: EqxStore

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "speaker.slash").font(.system(size: 40)).foregroundStyle(.secondary)
            Text("eqx isn't running").font(.title2.weight(.semibold))
            Text("EQ and effects are not being applied. This window reconnects automatically once eqx is running.")
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 360)
            Button("Start eqx") { DaemonLauncher.start(store: store) }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct PresetMenu: View {
    @Bindable var store: EqxStore
    var onSave: () -> Void
    @AppStorage(PinnedPresets.key) private var pinnedRaw: String?

    var body: some View {
        Menu {
            Section("Sound") {
                ForEach(BuiltinPresets.sounds.filter { store.presets.contains($0) }, id: \.self) { p in
                    Button(p) { store.loadPreset(p) }
                }
            }
            Section("Sound and effects") {
                ForEach(BuiltinPresets.withEffects.filter { store.presets.contains($0) }, id: \.self) { p in
                    Button(p) { store.loadPreset(p) }
                }
            }
            if !store.userPresets.isEmpty {
                Section("Saved") {
                    ForEach(store.userPresets, id: \.self) { p in
                        Button(p) { store.loadPreset(p) }
                    }
                }
            }
            Divider()
            Button("Save As…") { onSave() }
            if store.presets.contains(store.activePreset) {
                let pinned = PinnedPresets.decode(pinnedRaw)
                Toggle("Show “\(store.activePreset)” in Menu Bar", isOn: Binding(get: { pinned.contains(store.activePreset) }, set: { on in
                    var names = pinned.filter { $0 != store.activePreset }
                    if on { names.append(store.activePreset) }
                    pinnedRaw = PinnedPresets.encode(names)
                }))
            }
            if store.userPresets.contains(store.activePreset) {
                Button("Delete “\(store.activePreset)”", role: .destructive) { store.deletePreset(store.activePreset) }
            }
        } label: {
            Label(store.activePreset, systemImage: "slider.vertical.3").lineLimit(1)
        }
        .help("Sound preset. Presets never change your headphone correction.")
    }
}

struct CompareControls: View {
    @Bindable var store: EqxStore

    var body: some View {
        if store.comparing {
            Picker("Compare", selection: Binding(get: { store.compareIsB }, set: { store.selectCompareSlot(b: $0) })) {
                Text("A").tag(false)
                Text("B").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .help("Switch between two versions. Edits apply to the one you hear.")
            Menu {
                Toggle("Match Loudness", isOn: Binding(get: { store.levelMatch }, set: { store.setLevelMatch($0) }))
                Button("Copy This Version to the Other") { store.copyCurrentToOtherSlot() }
                Divider()
                Button("Keep \(store.compareIsB ? "B" : "A") and Stop Comparing") { store.setComparing(false) }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Compare options")
        } else {
            Button { store.setComparing(true) } label: { Label("Compare A/B", systemImage: "square.split.2x1") }
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
                .help("Keep a copy of the current settings as A, change B, and switch between them at matched loudness")
        }
    }
}

struct HoldToBypassButton: View {
    @Bindable var store: EqxStore

    var body: some View {
        Label(store.holdBypass ? "Hearing original" : "Hold to hear original", systemImage: store.holdBypass ? "ear.fill" : "ear")
            .foregroundStyle(store.holdBypass ? Palette.accent : .secondary)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { _ in store.setHoldBypass(true) }
                .onEnded { _ in store.setHoldBypass(false) })
            .help("Press and hold to hear the original sound")
            .accessibilityElement()
            .accessibilityLabel("Hear original")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { store.setHoldBypass(!store.holdBypass) }
    }
}

struct OutputMenu: View {
    @Bindable var store: EqxStore

    var body: some View {
        Menu {
            ForEach(store.outputs) { o in
                Button {
                    store.setOutput(o.uid)
                } label: {
                    if o.is_default { Label(o.name, systemImage: "checkmark") } else { Text(o.name) }
                }
            }
        } label: {
            Label(store.currentOutputName, systemImage: "headphones")
                .labelStyle(.titleAndIcon)
                .lineLimit(1)
        }
        .help("Output device")
    }
}

struct SavePresetSheet: View {
    @Bindable var store: EqxStore
    @Binding var isPresented: Bool
    @State private var name = ""

    private var valid: Bool {
        let t = name.trimmingCharacters(in: .whitespaces)
        return !t.isEmpty && t.count <= 60 && t.allSatisfy { $0.isLetter || $0.isNumber || " -_".contains($0) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Save Sound Preset").font(.headline)
            Text("Saves the EQ and effects. Your headphone correction is not included, so the preset works on any output.")
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            TextField("Name", text: $name)
                .textFieldStyle(.roundedBorder)
                .onSubmit(save)
            if !name.isEmpty && !valid {
                Text("Use letters, numbers, spaces, - and _.").font(.caption).foregroundStyle(Palette.warning)
            }
            if BuiltinPresets.all.contains(name.trimmingCharacters(in: .whitespaces)) || store.userPresets.contains(name.trimmingCharacters(in: .whitespaces)) {
                Text("A preset with this name exists and will be replaced.").font(.caption).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel") { isPresented = false }.keyboardShortcut(.cancelAction)
                Button("Save", action: save).keyboardShortcut(.defaultAction).disabled(!valid)
            }
        }
        .padding(20)
        .frame(width: 380)
        .onAppear { name = store.activePreset == "Custom" ? "" : store.activePreset }
    }

    private func save() {
        guard valid else { return }
        store.savePreset(name.trimmingCharacters(in: .whitespaces))
        isPresented = false
    }
}

extension Notification.Name {
    static let eqxShowOnboarding = Notification.Name("eqxShowOnboarding")
    static let eqxSavePreset = Notification.Name("eqxSavePreset")
}
