import AppKit
import SwiftUI

struct NativeRootView: View {
    @Bindable var store: EqxStore
    @State private var ui = NativeUiState()
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var columnVisibility: NavigationSplitViewVisibility = .all
    @State private var keyMonitor: Any? = nil
    @State private var spaceKeyDown = false

    private var page: Page { Page(rawValue: pageRaw) ?? .sound }
    private func setPage(_ p: Page) { pageRaw = p.rawValue }

    private var pageBinding: Binding<Page?> {
        Binding(
            get: { page },
            set: { if let next = $0 { setPage(next) } }
        )
    }

    private var inspectorBinding: Binding<Bool> {
        Binding(
            get: { page == .sound && store.eqType == .parametric && ui.inspectorOpen && store.connected },
            set: { ui.inspectorOpen = $0 }
        )
    }

    var body: some View {
        ZStack(alignment: .top) {
            NavigationSplitView(columnVisibility: $columnVisibility) {
                sidebar
                    .navigationSplitViewColumnWidth(min: 185, ideal: 210, max: 250)
            } detail: {
                detailArea
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color(nsColor: .windowBackgroundColor))
                    .navigationTitle(page == .headphones ? "Headphones" : page.short)
                    .navigationSubtitle(store.deviceBypass && store.connected ? "Off for this output" : "")
                    .toolbar { toolbarContent }
            }
            .inspector(isPresented: inspectorBinding) {
                NativeBandInspector(store: store, ui: ui)
                    .inspectorColumnWidth(min: 240, ideal: 262, max: 320)
            }
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: columnVisibility)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: ui.inspectorOpen)

            if let hud = ui.hudText {
                HStack(spacing: 8) {
                    Image(systemName: ui.hudIcon)
                        .foregroundStyle(NativeColors.accent())
                    Text(hud)
                        .font(.system(size: 12, weight: .medium))
                }
                .padding(.horizontal, 14)
                .frame(height: 30)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .shadow(color: .black.opacity(0.14), radius: 8, y: 2)
                .padding(.top, 12)
                .transition(reduceMotion ? .identity : .opacity)
                .allowsHitTesting(false)
            }
        }
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: ui.hudText != nil)
        .tint(NativeColors.accent())
        .sheet(item: $ui.sheet) { sheet in
            NativeSheetHost(store: store, ui: ui, sheet: sheet)
        }
        .onAppear {
            if !onboarded {
                onboarded = true
                ui.sheet = .setup
            }
            installKeyMonitor()
        }
        .onDisappear { removeKeyMonitor() }
        .onReceive(NotificationCenter.default.publisher(for: .eqxSavePreset)) { _ in
            guard store.connected else { return }
            ui.sheet = .save(page == .effects ? .fx : .eq)
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxShowOnboarding)) { _ in
            ui.sheet = .setup
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxSelectPage)) { note in
            if let p = note.object as? Page { setPage(p) }
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxAbout)) { _ in
            ui.sheet = .about
        }
        .modifier(ImportExportReceivers(
            store: store,
            onImportFile: { openImportPicker() },
            onImportPreview: { preview in
                ui.importPreview = preview
                ui.sheet = .import
            },
            onFeedback: { msg in ui.showHud(msg) }
        ))
        .onReceive(NotificationCenter.default.publisher(for: .eqxCopyParametric)) { _ in
            let n = store.copyParametricToClipboard()
            ui.showHud("Copied \(n) filters as ParametricEQ.txt", icon: "doc.on.doc")
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxOpenSettings)) { _ in
            setPage(.settings)
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxOpenTypePicker)) { _ in
            guard store.connected else { return }
            setPage(.sound)
            DispatchQueue.main.async {
                ui.openTypePickerTrigger &+= 1
            }
        }
    }

    // MARK: - Sidebar

    private var sidebar: some View {
        List(Page.allCases, selection: pageBinding) { p in
            Label(p == .headphones ? "Headphones" : p.short, systemImage: p.symbol)
                .tag(p)
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(alignment: .leading, spacing: 5) {
                Divider()
                VStack(alignment: .leading, spacing: 5) {
                    if store.callsBypass && store.connected, let callApp = store.calls.first {
                        HStack(spacing: 6) {
                            Image(systemName: "phone.fill").font(.system(size: 11))
                            Text("\(callApp.name.isEmpty ? callApp.key : callApp.name) is in a call")
                                .lineLimit(1)
                        }
                    }
                    HStack(spacing: 6) {
                        Circle()
                            .fill(statusDotColor)
                            .frame(width: 7, height: 7)
                        Text(statusDotLabel)
                            .lineLimit(1)
                    }
                    if store.connected {
                        Text(store.currentOutputName)
                            .padding(.leading, 13)
                            .lineLimit(1)
                    }
                }
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
            }
        }
    }

    private var statusDotColor: Color {
        if !store.connected || store.settings.bypass { return Color.secondary.opacity(0.45) }
        if store.engine.state == .no_permission || store.engine.state == .error { return Color.orange }
        return Color.green
    }

    private var statusDotLabel: String {
        if !store.connected { return "eqx isn't running" }
        if store.engine.state == .error { return "Stopped with an error" }
        if store.engine.state == .no_permission { return "Waiting for permission" }
        return store.settings.bypass ? "Off" : "Running"
    }

    // MARK: - Native Toolbar

    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        let offline = !store.connected
        let pkind: PresetKind = page == .effects ? .fx : .eq
        let activeName = pkind == .fx ? store.fxPresetLabel : store.eqPresetLabel

        ToolbarItemGroup(placement: .principal) {
            if page == .sound || page == .effects {
                HStack(spacing: 2) {
                    Button {
                        if let next = store.nextPresetName(delta: -1, kind: pkind) {
                            ui.requestLoadPreset(next, kind: pkind, store: store)
                        }
                    } label: {
                        Image(systemName: "chevron.left")
                    }
                    .disabled(offline || store.nextPresetName(delta: -1, kind: pkind) == nil)
                    .accessibilityLabel("Previous \(pkind == .fx ? "effect" : "EQ") preset")
                    .help("Previous \(pkind == .fx ? "effect" : "EQ") preset")

                    Menu {
                        let cur = store.currentPresetName(for: pkind)
                        ForEach(store.presetLoadGroups(for: pkind)) { group in
                            Section(group.id) {
                                ForEach(group.names, id: \.self) { p in
                                    Button {
                                        ui.requestLoadPreset(p, kind: pkind, store: store)
                                    } label: {
                                        HStack {
                                            if let note = store.presetLoadNote(p, kind: pkind) {
                                                Text(p) + Text(" · \(note)").foregroundColor(.secondary)
                                            } else {
                                                Text(p)
                                            }
                                            if cur == p { Image(systemName: "checkmark") }
                                        }
                                    }
                                    .help(pkind == .eq ? "Replaces that mode’s working EQ. You can undo the load." : "Loads this effect preset.")
                                }
                            }
                        }
                        Divider()
                        Button(pkind == .fx ? "Manage Effect Presets…" : "Manage EQ Presets…") {
                            ui.sheet = .manage(pkind)
                        }
                        if pkind == .eq {
                            Button(store.resetActiveEqLabel) { store.resetActiveEq() }
                            Button("Import EQ Preset…") { openImportPicker() }
                        }
                    } label: {
                        HStack(spacing: 5) {
                            Text(activeName)
                                .lineLimit(1)
                                .truncationMode(.tail)
                            if pkind == .eq && !offline {
                                Text(store.eqType.label)
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    .frame(maxWidth: 210)
                    .disabled(offline)

                    Button {
                        if let next = store.nextPresetName(delta: 1, kind: pkind) {
                            ui.requestLoadPreset(next, kind: pkind, store: store)
                        }
                    } label: {
                        Image(systemName: "chevron.right")
                    }
                    .disabled(offline || store.nextPresetName(delta: 1, kind: pkind) == nil)
                    .accessibilityLabel("Next \(pkind == .fx ? "effect" : "EQ") preset")
                    .help("Next \(pkind == .fx ? "effect" : "EQ") preset")

                    Button("Save…") {
                        ui.sheet = .save(pkind)
                    }
                    .disabled(offline)
                    .help("Save preset (⌘S)")
                }
            } else {
                HStack(spacing: 8) {
                    Button { setPage(.sound) } label: {
                        Text("EQ: \(offline ? "None" : store.eqPresetLabel)")
                            .font(.system(size: 12))
                    }
                    .help("Open EQ")

                    Button { setPage(.effects) } label: {
                        Text("FX: \(offline ? "None" : store.fxPresetLabel)")
                            .font(.system(size: 12))
                    }
                    .help("Open Effects")
                }
                .disabled(offline)
            }
        }

        ToolbarItemGroup(placement: .primaryAction) {
            if store.comparing {
                Picker("Compare", selection: Binding(
                    get: { store.compareIsB },
                    set: { store.selectCompareSlot(b: $0) }
                )) {
                    Text("A").tag(false)
                    Text("B").tag(true)
                }
                .pickerStyle(.segmented)
                .frame(width: 72)
                .disabled(offline)

                Button { store.setLevelMatch(!store.levelMatch) } label: {
                    Image(systemName: "equal.circle")
                        .symbolVariant(store.levelMatch ? .fill : .none)
                        .foregroundStyle(store.levelMatch ? NativeColors.accent() : .secondary)
                }
                .disabled(offline)
                .accessibilityLabel("Match loudness")
                .accessibilityValue(store.levelMatch ? "On" : "Off")
                .help("Match loudness")

                Menu {
                    let slot = store.compareIsB ? "B" : "A"
                    let other = store.compareIsB ? "A" : "B"
                    Button("Copy \(slot) to \(other)") {
                        store.copyCurrentToOtherSlot()
                        ui.showHud("Copied \(slot) to \(other)")
                    }
                    Divider()
                    Button("Keep A and Stop Comparing") {
                        store.stopComparing(keepB: false)
                    }
                    Button("Keep B and Stop Comparing") {
                        store.stopComparing(keepB: true)
                    }
                } label: {
                    Image(systemName: "chevron.down")
                }
                .disabled(offline)
                .accessibilityLabel("Compare options")
                .help("Compare options")
            }

            let holdDisabled = offline || store.settings.bypass || store.deviceBypass
            Image(systemName: store.holdBypass ? "ear.fill" : "ear")
                .foregroundStyle(store.holdBypass ? NativeColors.accent() : (holdDisabled ? Color.secondary.opacity(0.4) : Color.primary))
                .frame(width: 28, height: 24)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { _ in
                            guard !holdDisabled else { return }
                            store.setHoldBypass(true)
                        }
                        .onEnded { _ in store.setHoldBypass(false) }
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Hold for original")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction {
                    guard !holdDisabled else { return }
                    store.setHoldBypass(!store.holdBypass)
                }
                .help(holdDisabled ? "eqx is off" : "Hold for original (Space)")

            Button { store.toggleEnabled() } label: {
                Image(systemName: "power")
                    .foregroundStyle(!store.settings.bypass && !offline ? NativeColors.accent() : .secondary)
            }
            .disabled(offline)
            .accessibilityLabel(!store.settings.bypass ? "Turn eqx Off" : "Turn eqx On")
            .help(!store.settings.bypass ? "Turn eqx Off" : "Turn eqx On")

            if page == .sound {
                Menu {
                    Picker("Graph Range", selection: $ui.dbRange) {
                        Text("±6 dB").tag(6.0)
                        Text("±12 dB").tag(12.0)
                        Text("±24 dB").tag(24.0)
                    }
                    Divider()
                    Button(store.comparing ? "Stop Comparing A/B" : "Compare A/B") {
                        if store.comparing { store.stopComparing() } else { store.setComparing(true) }
                    }
                    if store.eqType != .parametric {
                        Button("Copy to Parametric") {
                            store.copyToParametric()
                            ui.showHud("Copied to Parametric")
                        }
                    }
                    Button(store.resetActiveEqLabel) {
                        store.resetActiveEq()
                        ui.showHud("\(store.eqType.label) reset")
                    }
                    Divider()
                    Button("Import Preset…") { openImportPicker() }
                    Button("Import from Clipboard…") {
                        NotificationCenter.default.post(name: .eqxImportClipboard, object: nil)
                    }
                    Button("Copy as ParametricEQ.txt") {
                        let n = store.copyParametricToClipboard()
                        ui.showHud("Copied \(n) filters as ParametricEQ.txt", icon: "doc.on.doc")
                    }
                    Menu("Export…") {
                        Button("Export EQ Preset (.txt)…") {
                            NotificationCenter.default.post(name: .eqxExportEq, object: nil)
                        }
                        Button("Export EQ as FIR (.wav)…") {
                            NotificationCenter.default.post(name: .eqxExportFir, object: nil)
                        }
                        Button("Export Effects Preset (.json)…") {
                            NotificationCenter.default.post(name: .eqxExportFx, object: nil)
                        }
                        if store.settings.correction != nil {
                            Button("Export Headphone Correction…") {
                                NotificationCenter.default.post(name: .eqxExportCorrection, object: nil)
                            }
                        }
                    }
                    Button("Manage Presets…") { ui.sheet = .manage(page == .effects ? .fx : .eq) }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .disabled(offline)
                .accessibilityLabel("More EQ options")
                .help("More EQ options")

                if store.eqType == .parametric {
                    Button {
                        if reduceMotion {
                            ui.inspectorOpen.toggle()
                        } else {
                            withAnimation(.easeInOut(duration: 0.2)) { ui.inspectorOpen.toggle() }
                        }
                    } label: {
                        Image(systemName: "sidebar.right")
                            .foregroundStyle(ui.inspectorOpen ? NativeColors.accent() : .primary)
                    }
                    .disabled(offline)
                    .accessibilityLabel(ui.inspectorOpen ? "Hide Inspector" : "Show Inspector")
                    .help(ui.inspectorOpen ? "Hide Inspector (⌥⌘I)" : "Show Inspector (⌥⌘I)")
                }
            }
        }
    }

    @ViewBuilder
    private var detailArea: some View {
        if !store.connected && page != .settings {
            ContentUnavailableView {
                Label("eqx isn't running", systemImage: "power")
            } description: {
                Text("The audio engine is stopped, so sound goes straight to your output with no EQ or effects.")
            } actions: {
                Button("Start eqx") { store.perform(.startDaemon) }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            switch page {
            case .sound:
                NativeSoundPage(store: store, ui: ui)
            case .effects:
                ScrollView {
                    NativeEffectsPage(store: store, ui: ui)
                        .padding(.horizontal, 20)
                        .padding(.top, 14)
                        .padding(.bottom, 24)
                }
            case .headphones:
                ScrollView {
                    NativeHeadphonesPage(store: store, ui: ui)
                        .padding(.horizontal, 20)
                        .padding(.top, 14)
                        .padding(.bottom, 24)
                }
            case .apps:
                ScrollView {
                    NativeAppsPage(store: store, ui: ui)
                        .padding(.horizontal, 20)
                        .padding(.top, 14)
                        .padding(.bottom, 24)
                }
            case .settings:
                ScrollView {
                    NativeSettingsPage(store: store, ui: ui)
                        .padding(.horizontal, 20)
                        .padding(.top, 14)
                        .padding(.bottom, 24)
                }
            }
        }
    }

    private func openImportPicker() {
        let p = NSOpenPanel()
        p.allowedContentTypes = EqxStore.importPresetAllowedTypes
        p.allowsMultipleSelection = false
        p.begin { resp in
            guard resp == .OK, let url = p.url else { return }
            if let preview = store.parseParametricPreview(url: url) {
                ui.importPreview = preview
                ui.sheet = .import
            }
        }
    }

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { ev in
            let typing = (NSApp.keyWindow?.firstResponder is NSTextView)
            if ev.type == .keyUp {
                if ev.keyCode == 49 && spaceKeyDown {
                    spaceKeyDown = false
                    store.setHoldBypass(false)
                    return nil
                }
                return ev
            }
            let cmd = ev.modifierFlags.contains(.command)
            let opt = ev.modifierFlags.contains(.option)
            let shift = ev.modifierFlags.contains(.shift)
            let chars = ev.charactersIgnoringModifiers?.lowercased() ?? ""

            if ev.keyCode == 53 && ui.sheet != nil { ui.sheet = nil; return nil }
            if typing { return ev }
            if cmd && opt && chars == "i" {
                if reduceMotion {
                    ui.inspectorOpen.toggle()
                } else {
                    withAnimation(.easeInOut(duration: 0.2)) { ui.inspectorOpen.toggle() }
                }
                return nil
            }
            if cmd && shift && chars == "b" { store.stopComparing(); return nil }
            if cmd && chars == "b" { store.toggleCompareSlot(); return nil }
            if cmd && chars == "," { setPage(.settings); return nil }
            if cmd && shift && chars == "c" { NotificationCenter.default.post(name: .eqxCopyParametric, object: nil); return nil }
            if cmd && !shift && !opt && chars == "i" { openImportPicker(); return nil }
            if cmd && ev.modifierFlags.contains(.shift) && ev.keyCode == 51 && ui.sheet == nil {
                if page == .effects {
                    store.resetEffects()
                    ui.showHud("Effects reset", icon: "arrow.counterclockwise")
                } else {
                    store.resetActiveEq()
                    ui.showHud("\(store.eqType.label) reset", icon: "arrow.counterclockwise")
                }
                return nil
            }
            if cmd && ["1", "2", "3", "4", "5"].contains(chars), let i = Int(chars), i <= Page.allCases.count {
                setPage(Page.allCases[i - 1])
                return nil
            }
            if ev.keyCode == 49 && !cmd && ui.sheet == nil {
                if !ev.isARepeat && store.connected && !store.settings.bypass {
                    spaceKeyDown = true
                    store.setHoldBypass(true)
                }
                return nil
            }
            return ev
        }
    }

    private func removeKeyMonitor() {
        if let m = keyMonitor { NSEvent.removeMonitor(m); keyMonitor = nil }
    }
}

// MARK: - Right-Hand Parametric Inspector (262px)

struct NativeBandInspector: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState

    private var selectedIndex: Int? {
        guard let i = store.selectedBandIndex, i >= 0, i < store.settings.bands.count else { return nil }
        return i
    }

    var body: some View {
        if let idx = selectedIndex {
            let b = store.settings.bands[idx]
            let isSolo = store.settings.solo_band == idx
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Text("Band \(idx + 1)")
                            .font(.system(size: 13, weight: .bold))
                        if b.role != .none {
                            Text(b.role == .mid ? "Mids tone" : "\(b.role.rawValue.capitalized) tone")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        Toggle("", isOn: Binding(get: { b.enabled }, set: { v in
                            store.mutate { s in if idx < s.bands.count { s.bands[idx].enabled = v } }
                        }))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .controlSize(.mini)
                        .accessibilityLabel("Enable Band \(idx + 1)")
                    }
                    .padding(.horizontal, 4)

                    NativeCard {
                        NativeRow {
                            Text("Type").frame(width: 72, alignment: .leading)
                            if b.role != .none {
                                Text(b.kind.shortLabel).font(.system(size: 12)).foregroundStyle(.secondary)
                                Spacer()
                            } else {
                                Menu {
                                    ForEach(FilterType.common + FilterType.advanced, id: \.self) { t in
                                        Button(t.shortLabel) {
                                            store.mutate { s in if idx < s.bands.count { s.bands[idx].setKind(t) } }
                                        }
                                    }
                                } label: {
                                    HStack {
                                        Text(b.kind.shortLabel)
                                        Spacer()
                                        Image(systemName: "chevron.up.chevron.down").font(.system(size: 10)).foregroundStyle(.secondary)
                                    }
                                }
                                .menuStyle(.borderlessButton)
                            }
                        }
                        NativeRowDivider()
                        NativeRow {
                            Text("Frequency").frame(width: 72, alignment: .leading)
                            Spacer()
                            NativeEditableValue(
                                displayText: "\(Int(b.freq.rounded())) Hz",
                                editInitialText: String(Int(b.freq.rounded())),
                                color: .primary,
                                width: 88,
                                onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].freq = v.clamped(to: 20...20000) } } },
                                onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].freq = 1000 } } }
                            )
                        }
                        NativeRowDivider()
                        NativeRow {
                            Text("Gain").frame(width: 72, alignment: .leading)
                            Spacer()
                            if b.kind.hasGain {
                                NativeEditableValue(
                                    displayText: String(format: "%+.1f dB", b.gain_db),
                                    editInitialText: String(format: "%.1f", b.gain_db),
                                    color: .primary,
                                    width: 88,
                                    onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = v.clamped(to: -ui.dbRange...ui.dbRange) } } },
                                    onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = 0 } } }
                                )
                            } else {
                                Text("None").font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                        }
                        NativeRowDivider()
                        NativeRow {
                            Text("Q").frame(width: 72, alignment: .leading)
                            Spacer()
                            NativeEditableValue(
                                displayText: String(format: "%.2f", b.q),
                                editInitialText: String(format: "%.2f", b.q),
                                color: .primary,
                                width: 88,
                                onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].q = v.clamped(to: 0.1...18) } } },
                                onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].q = 0.71 } } }
                            )
                        }
                        NativeRowDivider()
                        NativeRow {
                            Text("Channels").frame(width: 72, alignment: .leading)
                            Menu {
                                ForEach(ChannelMode.allCases, id: \.self) { ch in
                                    Button(ch.label) {
                                        store.mutate { s in if idx < s.bands.count { s.bands[idx].channel = ch } }
                                    }
                                }
                            } label: {
                                HStack {
                                    Text(b.channel == .Stereo ? "Both" : b.channel.rawValue)
                                    Spacer()
                                    Image(systemName: "chevron.up.chevron.down").font(.system(size: 10)).foregroundStyle(.secondary)
                                }
                            }
                            .menuStyle(.borderlessButton)
                        }
                    }

                    HStack(spacing: 8) {
                        Button {
                            store.mutate { s in s.solo_band = isSolo ? nil : idx }
                        } label: {
                            Label("Solo", systemImage: "headphones")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        .tint(isSolo ? NativeColors.accent() : nil)

                        if b.role == .none {
                            Button(role: .destructive) {
                                store.removeBand(at: idx)
                            } label: {
                                Label("Delete", systemImage: "trash")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.bordered)
                        }
                    }

                    Text(isSolo
                         ? "Solo: you hear only this band."
                         : (b.role != .none
                            ? "A tone control. Its type is fixed; Simple shows it as a slider."
                            : "Click a value to type, or double-click to reset."))
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 4)
                }
                .padding(14)
            }
        } else {
            Text("No band selected")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .padding(20)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }
}

// MARK: - Native Sheets & Command Palette

struct NativeSheetHost: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    var sheet: NativeSheet

    var body: some View {
        switch sheet {
        case .save(let kind, let thenLoad):
            NativeSavePresetSheet(store: store, ui: ui, kind: kind, thenLoad: thenLoad) { ui.sheet = nil }
        case .unsavedPreset(let nextName, let kind):
            NativeUnsavedPresetSheet(store: store, ui: ui, nextName: nextName, kind: kind) { ui.sheet = nil }
        case .import:
            NativeImportPresetSheet(store: store, ui: ui) { ui.sheet = nil }
        case .manage(let kind):
            NativeManagePresetsSheet(store: store, ui: ui, kind: kind) { ui.sheet = nil }
        case .delete(let name, let kind):
            VStack(alignment: .leading, spacing: 14) {
                Text("Delete \(name)?").font(.headline)
                Text("The \(kind == .fx ? "effect" : "EQ") preset is removed from your list, the menu bar and any output that loads it.")
                    .font(.callout).foregroundStyle(.secondary)
                HStack {
                    Spacer()
                    Button("Cancel") { ui.sheet = nil }
                    Button("Delete", role: .destructive) {
                        store.deletePreset(name, kind: kind)
                        ui.sheet = nil
                        ui.showHud("\(name) deleted")
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(20)
            .frame(width: 420)
        case .setup:
            OnboardingView(store: store) { ui.sheet = nil }
        case .about:
            let version = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.1"
            VStack(alignment: .leading, spacing: 12) {
                Text("eqx").font(.title2.bold())
                Text("Version \(version) · System-wide equalizer for macOS.")
                    .foregroundStyle(.secondary)
                HStack {
                    Spacer()
                    Button("OK") { ui.sheet = nil }.buttonStyle(.borderedProminent)
                }
            }
            .padding(20)
            .frame(width: 340)
        }
    }
}

private struct NativeSavePresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    var kind: PresetKind
    var thenLoad: String? = nil
    var onClose: () -> Void
    @State private var name = ""

    var body: some View {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        let list = store.presetsList(for: kind)
        let collision = !trimmed.isEmpty && list.contains(trimmed)
        let collisionOwn = collision && store.isUserPreset(trimmed, kind: kind)

        VStack(alignment: .leading, spacing: 12) {
            Text(kind == .fx ? "Save Effect Preset" : "Save EQ Preset").font(.headline)
            Text(kind == .fx
                 ? "Saves the current effects chain. The EQ and headphone correction aren't included."
                 : "Saves the \(store.eqType.label) EQ and its preamp. Effects and headphone correction aren't included.")
                .font(.callout).foregroundStyle(.secondary)

            HStack {
                Text("Name:").frame(width: 50, alignment: .trailing)
                TextField("Preset name", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { if !trimmed.isEmpty && !collision { save(trimmed) } }
            }

            if collision {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    Text(collisionOwn
                         ? "You already have a preset called \(trimmed). Replace it, or keep both?"
                         : "\(trimmed) is built-in and can't be replaced. Keep both?")
                        .font(.callout)
                }
            }

            HStack {
                Spacer()
                Button("Cancel", action: onClose)
                if collision {
                    Button("Keep Both") { save(store.uniquePresetName(base: trimmed, kind: kind)) }
                    if collisionOwn {
                        Button("Replace") { save(trimmed) }.buttonStyle(.borderedProminent)
                    }
                } else {
                    Button("Save") { save(trimmed) }
                        .buttonStyle(.borderedProminent)
                        .disabled(trimmed.isEmpty)
                }
            }
        }
        .padding(20)
        .frame(width: 440)
        .onAppear {
            let root = store.currentPresetName(for: kind) ?? "My preset"
            name = store.uniquePresetName(base: root, kind: kind)
        }
    }

    private func save(_ finalName: String) {
        store.savePreset(finalName, kind: kind)
        onClose()
        if let thenLoad {
            store.loadPreset(thenLoad, kind: kind)
            ui.showHud("Saved \(finalName) and loaded \(thenLoad)")
        } else {
            ui.showHud("Saved \(finalName)")
        }
    }
}

private struct NativeUnsavedPresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    var nextName: String
    var kind: PresetKind
    var onClose: () -> Void

    private var currentName: String {
        (kind == .fx ? store.fxPreset : store.eqPreset) ?? "current preset"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Unsaved changes to \(currentName)")
                .font(.headline)
            Text("You modified \"\(currentName)\". Switching to \"\(nextName)\" will discard your changes unless you save them first.")
                .font(.callout)
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: onClose)
                Button("Discard & Switch", role: .destructive) {
                    store.loadPreset(nextName, kind: kind)
                    onClose()
                }
                Button("Save & Switch…") {
                    ui.sheet = .save(kind, thenLoad: nextName)
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}

private struct NativeImportPresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    var onClose: () -> Void
    @State private var name = ""

    var body: some View {
        let preview = ui.importPreview
        let kind = preview?.kind ?? .eq
        let isFx = kind == .fx
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        let collision = !trimmed.isEmpty && store.presetsList(for: kind).contains(trimmed)
        let collisionOwn = collision && store.isUserPreset(trimmed, kind: kind)

        VStack(alignment: .leading, spacing: 12) {
            Text(isFx ? "Import Effect Preset" : "Import EQ Preset").font(.headline)
            if let preview {
                Text(isFx
                     ? "\(preview.fileName): creates an effect preset from an eqx JSON export."
                     : "\(preview.fileName): creates an EQ preset from Equalizer APO, ParametricEQ.txt, Peace, or REW.")
                    .font(.callout).foregroundStyle(.secondary)
                HStack {
                    Text("Name:").frame(width: 50, alignment: .trailing)
                    TextField("Preset name", text: $name).textFieldStyle(.roundedBorder)
                }
                Text(isFx
                     ? "\(preview.effectCount) effect\(preview.effectCount == 1 ? "" : "s")"
                     : "\(preview.filterCount) filter\(preview.filterCount == 1 ? "" : "s"), preamp \(NormalFormat.db(preview.preampDb))")
                    .font(.callout).foregroundStyle(.secondary)
                ForEach(preview.warnings, id: \.self) { w in
                    Label(w, systemImage: "exclamationmark.triangle.fill")
                        .font(.callout).foregroundStyle(.orange)
                }
            }
            HStack {
                Spacer()
                Button("Cancel", action: onClose)
                if let preview {
                    if collision {
                        Button("Keep Both") { doImport(name: store.uniquePresetName(base: trimmed, kind: kind), text: preview.text, kind: kind, overwrite: false) }
                        if collisionOwn {
                            Button("Replace") { doImport(name: trimmed, text: preview.text, kind: kind, overwrite: true) }.buttonStyle(.borderedProminent)
                        }
                    } else {
                        Button("Import") { doImport(name: trimmed, text: preview.text, kind: kind, overwrite: false) }
                            .buttonStyle(.borderedProminent)
                            .disabled(trimmed.isEmpty)
                    }
                }
            }
        }
        .padding(20)
        .frame(width: 440)
        .onAppear { name = ui.importPreview?.name ?? "" }
    }

    private func doImport(name finalName: String, text: String, kind: PresetKind, overwrite: Bool) {
        store.importPreset(name: finalName, text: text, kind: kind, overwrite: overwrite) { r in
            if let r, r.ok {
                store.loadPreset(finalName, kind: kind)
                ui.importPreview = nil
                onClose()
                ui.showHud("Imported \(finalName)")
            }
        }
    }
}

private struct NativeManagePresetsSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @State var kind: PresetKind
    var onClose: () -> Void

    @State private var focusedRowId: String? = nil
    @State private var keyMonitor: Any? = nil
    @State private var filterText = ""

    var body: some View {
        let cur = store.currentPresetName(for: kind)
        let fq = filterText.trimmingCharacters(in: .whitespaces).lowercased()
        let matchesFilter: (String) -> Bool = { fq.isEmpty || $0.lowercased().contains(fq) }
        let menubar = store.menubarPresets(for: kind).filter(matchesFilter)
        let yours = store.userPresetsList(for: kind).filter(matchesFilter)
        let builtins = store.builtinPresetsList(for: kind).filter(matchesFilter)
        let _ = store.pinRevision

        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(kind == .fx ? "Effect Presets" : "EQ Presets").font(.headline)
                Spacer()
                TextField("Filter presets…", text: $filterText)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 160)
                Picker("", selection: $kind) {
                    Text("EQ").tag(PresetKind.eq)
                    Text("Effects").tag(PresetKind.fx)
                }
                .pickerStyle(.segmented)
                .frame(width: 150)
            }

            Text(kind == .fx
                 ? "An effect preset sets the effects chain. Loading one never changes the EQ. Presets in the menu bar show there in the order below."
                 : "An EQ preset sets one EQ type and its bands. Loading one switches to that type. The other types keep their settings. Presets in the menu bar show there in the order below.")
                .font(.caption)
                .foregroundStyle(.secondary)

            List {
                Section("In the menu bar") {
                    if menubar.isEmpty {
                        Text("Presets you show in the menu bar appear here. Drag to change their order.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(menubar, id: \.self) { p in
                            manageRow(p, isOwn: false, isPlaying: cur == p, showGrip: true, scope: "mb", allowDelete: false)
                        }
                        .onMove { src, dst in
                            guard let from = src.first else { return }
                            let target = dst > from ? dst - 1 : dst
                            let movedName = menubar[from]
                            store.moveMenubarPresets(kind: kind, fromOffsets: src, toOffset: dst)
                            announceMove(name: movedName, toIndex: target, total: menubar.count)
                        }
                    }
                }

                Section("Yours") {
                    if yours.isEmpty {
                        Text("None yet.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(yours, id: \.self) { p in
                            manageRow(p, isOwn: true, isPlaying: cur == p, showGrip: true, scope: "own", allowDelete: true)
                        }
                        .onMove { src, dst in
                            guard let from = src.first else { return }
                            let target = dst > from ? dst - 1 : dst
                            let movedName = yours[from]
                            store.moveUserPresets(kind: kind, fromOffsets: src, toOffset: dst)
                            announceMove(name: movedName, toIndex: target, total: yours.count)
                        }
                    }
                }

                Section("Built In") {
                    ForEach(builtins, id: \.self) { p in
                        manageRow(p, isOwn: false, isPlaying: cur == p, showGrip: false, scope: "bi", allowDelete: false)
                    }
                }
            }
            .frame(minHeight: 340, idealHeight: 440)

            HStack {
                Button("Import…") {
                    onClose()
                    NotificationCenter.default.post(name: .eqxImportPreset, object: nil)
                }
                Button("From Clipboard…") {
                    onClose()
                    NotificationCenter.default.post(name: .eqxImportClipboard, object: nil)
                }
                Button("Export…") {
                    onClose()
                    NotificationCenter.default.post(name: kind == .fx ? .eqxExportFx : .eqxExportEq, object: nil)
                }
                Spacer()
                Button("Done", action: onClose).buttonStyle(.borderedProminent)
            }
        }
        .padding(20)
        .frame(minWidth: 520, idealWidth: 580)
        .onAppear { installKeyboardMonitor() }
        .onDisappear {
            if let m = keyMonitor { NSEvent.removeMonitor(m); keyMonitor = nil }
        }
    }

    private func manageRow(
        _ name: String,
        isOwn: Bool,
        isPlaying: Bool,
        showGrip: Bool,
        scope: String,
        allowDelete: Bool
    ) -> some View {
        let inMb = store.isInMenubar(name, kind: kind)
        let rowKey = "\(scope)|\(name)"
        return HStack(spacing: 8) {
            if showGrip {
                Image(systemName: "line.3.horizontal")
                    .font(.system(size: 11))
                    .foregroundStyle(.tertiary)
                    .help("Drag or press Option+Up/Down to reorder \(name)")
            }
            Button {
                focusedRowId = rowKey
                ui.requestLoadPreset(name, kind: kind, store: store) {
                    onClose()
                }
            } label: {
                HStack(spacing: 6) {
                    if isPlaying { Image(systemName: "checkmark") }
                    Text(name)
                }
            }
            .buttonStyle(.plain)
            Spacer()
            Text(store.presetLoadNote(name, kind: kind) ?? store.presetNote(name, kind: kind))
                .font(.caption)
                .foregroundStyle(.secondary)
            Toggle("Menu bar", isOn: Binding(get: { inMb }, set: { _ in
                focusedRowId = rowKey
                store.toggleMenubarPreset(name, kind: kind)
                ui.showHud(inMb ? "\(name) removed from the menu bar" : "\(name) added to the menu bar")
            }))
            .toggleStyle(.checkbox)
            .controlSize(.small)
            .help("Option+Up or Option+Down reorders rows")
            if allowDelete && isOwn {
                Button("Delete", role: .destructive) {
                    ui.sheet = .delete(name, kind)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            } else if isOwn || allowDelete {
                Color.clear.frame(width: 62, height: 1)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            if showGrip { focusedRowId = rowKey }
        }
    }

    private func installKeyboardMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            if NSApp.keyWindow?.firstResponder is NSTextView { return ev }
            guard ev.modifierFlags.contains(.option),
                  let key = focusedRowId else { return ev }
            let parts = key.split(separator: "|", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { return ev }
            let scope = parts[0], name = parts[1]
            let delta: Int?
            switch ev.keyCode {
            case 126: delta = -1
            case 125: delta = 1
            default: delta = nil
            }
            guard let delta else { return ev }
            let list = scope == "mb" ? store.menubarPresets(for: kind) : store.userPresetsList(for: kind)
            guard let idx = list.firstIndex(of: name) else { return ev }
            let target = idx + delta
            guard list.indices.contains(target) else {
                announce("\(name) is already \(delta < 0 ? "first" : "last")")
                return nil
            }
            if scope == "mb" {
                store.moveMenubarPreset(kind: kind, from: idx, to: target)
            } else {
                store.moveUserPreset(kind: kind, from: idx, to: target)
            }
            announceMove(name: name, toIndex: target, total: list.count)
            return nil
        }
    }

    private func announceMove(name: String, toIndex: Int, total: Int) {
        announce("Moved \(name) to position \(toIndex + 1) of \(total)")
    }

    private func announce(_ message: String) {
        NSAccessibility.post(
            element: NSApp as Any,
            notification: .announcementRequested,
            userInfo: [
                .announcement: message,
                .priority: NSAccessibilityPriorityLevel.high.rawValue,
            ]
        )
    }
}
