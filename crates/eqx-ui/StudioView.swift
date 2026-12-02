import SwiftUI

struct StudioView: View {
    @Bindable var store: EqxStore
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @State private var saving = false
    @State private var showOnboarding = false

    private var page: Page { Page(rawValue: pageRaw) ?? .sound }

    var body: some View {
        HStack(spacing: 0) {
            Sidebar(store: store, pageRaw: $pageRaw)
                .frame(width: 200)
            Rectangle().fill(Palette.hairline).frame(width: 1)
            Group {
                if !store.connected {
                    OfflineView(store: store)
                } else {
                    VStack(spacing: 0) {
                        EngineBanner(store: store)
                        switch page {
                        case .sound: SoundPage(store: store)
                        case .effects: EffectsPage(store: store)
                        case .headphones: HeadphonesPage(store: store)
                        case .apps: AppsPage(store: store)
                        case .settings: SettingsPage(store: store)
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .top) { WindowDragArea().frame(height: 16) }
            .background(Palette.canvas)
            .overlay(alignment: .top) { MessageBanner(store: store).padding(.horizontal, 20) }
            .animation(.easeOut(duration: 0.15), value: store.message.isEmpty)
        }
        .ignoresSafeArea(.container, edges: .top)
        .background(Palette.canvas)
        .toolbar(.hidden, for: .windowToolbar)
        .tint(Palette.accent)
        .sheet(isPresented: $saving) { SavePresetSheet(store: store, isPresented: $saving) }
        .sheet(isPresented: $showOnboarding) { OnboardingView(store: store) { onboarded = true; showOnboarding = false } }
        .onAppear { if !onboarded { showOnboarding = true } }
        .onReceive(NotificationCenter.default.publisher(for: .eqxShowOnboarding)) { _ in showOnboarding = true }
        .onReceive(NotificationCenter.default.publisher(for: .eqxSavePreset)) { _ in saving = true }
        .modifier(ImportExportReceivers(
            store: store,
            onImportFile: {
                let p = NSOpenPanel()
                p.allowedContentTypes = EqxStore.importPresetAllowedTypes
                p.allowsMultipleSelection = false
                p.message = "Choose an Equalizer APO, ParametricEQ.txt, Peace, REW, or FX .json file"
                p.begin { response in
                    guard response == .OK, let url = p.url else { return }
                    if let preview = store.parseParametricPreview(url: url) {
                        store.importPreset(name: preview.name, text: preview.text, kind: preview.kind, overwrite: false) { r in
                            store.message = (r?.ok ?? false) ? "Imported \(preview.name)" : (r?.error ?? "Import failed")
                        }
                    } else {
                        store.message = "Could not read file \(url.lastPathComponent)"
                    }
                }
            },
            onImportPreview: { preview in
                store.importPreset(name: preview.name, text: preview.text, kind: preview.kind, overwrite: false) { r in
                    store.message = (r?.ok ?? false) ? "Imported \(preview.name)" : (r?.error ?? "Import failed")
                }
            },
            onFeedback: { msg in store.message = msg }
        ))
    }
}

struct Sidebar: View {
    @Bindable var store: EqxStore
    @Binding var pageRaw: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("eqx")
                .font(.pixel(22))
                .foregroundStyle(Palette.ink)
                .padding(.leading, 20)
                .padding(.top, 46)
                .padding(.bottom, 22)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(WindowDragArea())
            ForEach(Array(Page.allCases.enumerated()), id: \.element) { i, p in
                SidebarItem(page: p, selected: p.rawValue == pageRaw) { pageRaw = p.rawValue }
                    .keyboardShortcut(KeyEquivalent(Character("\(i + 1)")), modifiers: .command)
            }
            Spacer()
            SidebarFooter(store: store)
        }
        .background(Palette.panel)
    }
}

struct SidebarItem: View {
    var page: Page
    var selected: Bool
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Rectangle().fill(selected ? Palette.accent : .clear).frame(width: 2, height: 18)
                Image(systemName: page.symbol)
                    .frame(width: 16)
                    .foregroundStyle(selected ? Palette.accent : Palette.ink.opacity(0.45))
                Text(page.short.uppercased())
                    .font(.pixel(11))
                    .foregroundStyle(selected ? Palette.ink : Palette.ink.opacity(0.55))
                Spacer()
            }
            .padding(.vertical, 9)
            .background(selected ? Palette.raised : .clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(page.title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct SidebarFooter: View {
    @Bindable var store: EqxStore

    var body: some View {
        let off = store.settings.bypass
        VStack(alignment: .leading, spacing: 12) {
            Rectangle().fill(Palette.hairline).frame(height: 1).padding(.horizontal, -16)
            HStack {
                PixelLabel(text: store.powerLabel, color: off || !store.connected ? Palette.ink.opacity(0.5) : Palette.accent)
                    .frame(width: 64, alignment: .leading)
                Spacer()
                Toggle("eqx", isOn: Binding(get: { !off }, set: { store.setEnabled($0) }))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
                    .disabled(!store.connected)
            }
            .help("Turn eqx on or off")
            if store.connected {
                VStack(alignment: .leading, spacing: 3) {
                    OutputMenu(store: store)
                        .menuStyle(.borderlessButton)
                        .tint(Palette.ink)
                    Text(store.settings.activeCorrection?.name ?? "No correction")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                OutputMeter(store: store)
            }
            ForEach(store.sidebarNotes) { NoticeLine(notice: $0) }
        }
        .padding(16)
    }
}

struct EngineBanner: View {
    @Bindable var store: EqxStore

    var body: some View {
        ForEach(store.editorBanners) { n in
            NoticeLine(notice: n) { store.perform($0) }
                .padding(12)
                .background(Palette.raised, in: RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Palette.hairline))
                .padding(.horizontal, 24)
                .padding(.top, 22)
        }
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
    var onSave: () -> Void = { NotificationCenter.default.post(name: .eqxSavePreset, object: nil) }

    var body: some View {
        Menu {
            Section("Sound") {
                ForEach(store.builtinPresetsList(for: .eq), id: \.self) { p in
                    Button(p) { store.loadPreset(p) }
                }
            }
            Section("Effects") {
                ForEach(BuiltinPresets.fxBuiltins.filter { store.fxPresets.contains($0) }, id: \.self) { p in
                    Button(p) { store.loadPreset(p, kind: .fx) }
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
                Toggle("Show “\(store.activePreset)” in Menu Bar", isOn: Binding(
                    get: { store.isInMenubar(store.activePreset, kind: .eq) },
                    set: { _ in store.toggleMenubarPreset(store.activePreset, kind: .eq) }
                ))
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
                Button("Keep A and Stop Comparing") { store.stopComparing(keepB: false) }
                Button("Keep B and Stop Comparing") { store.stopComparing(keepB: true) }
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
            Text(store.currentOutputName).font(.callout).lineLimit(1)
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
            if store.eqPresets.contains(name.trimmingCharacters(in: .whitespaces)) {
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
