import AppKit
import SwiftUI

struct NativeRootView: View {
    @Bindable var store: EqxStore
    @State private var ui = NativeUiState()
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @Environment(\.colorScheme) private var colorScheme
    @State private var windowWidth: CGFloat = 1120
    @State private var isFullScreen = false
    @State private var keyMonitor: Any? = nil
    @State private var spaceKeyDown = false

    private var page: Page { Page(rawValue: pageRaw) ?? .sound }
    private func setPage(_ p: Page) { pageRaw = p.rawValue }

    private var showInspector: Bool {
        page == .sound && store.eqType == .parametric && ui.inspectorOpen && store.connected && windowWidth >= 1000
    }

    var body: some View {
        ZStack(alignment: .top) {
            Color(nsColor: .windowBackgroundColor).ignoresSafeArea()

            HStack(spacing: 0) {
                if !ui.sidebarCollapsed {
                    sidebar
                        .padding(8)
                        .transition(.move(edge: .leading).combined(with: .opacity))
                }

                VStack(spacing: 0) {
                    toolbar
                    Divider()

                    HStack(spacing: 0) {
                        detailArea
                            .frame(maxWidth: .infinity, maxHeight: .infinity)

                        if showInspector {
                            Divider()
                            NativeBandInspector(store: store, ui: ui)
                                .frame(width: 262)
                                .frame(maxHeight: .infinity)
                                .background(.regularMaterial)
                        }
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }

            if let hud = ui.hudText {
                HStack(spacing: 8) {
                    Image(systemName: ui.hudIcon)
                        .foregroundStyle(NativeColors.accent())
                    Text(hud)
                        .font(.system(size: 12, weight: .medium))
                }
                .padding(.horizontal, 14)
                .frame(height: 32)
                .background(.regularMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .shadow(color: .black.opacity(0.14), radius: 10, y: 3)
                .padding(.top, 60)
                .transition(.opacity)
                .allowsHitTesting(false)
            }
        }
        .background(GeometryReader { g in
            Color.clear
                .onAppear { windowWidth = g.size.width }
                .onChange(of: g.size.width) { _, w in windowWidth = w }
        })
        .background(WindowFullScreenReader(isFullScreen: $isFullScreen))
        .sheet(item: $ui.sheet) { sheet in
            NativeSheetHost(store: store, ui: ui, sheet: sheet)
        }
        .ignoresSafeArea(.container, edges: .top)
        .toolbar(.hidden, for: .windowToolbar)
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

    // MARK: - Sidebar (220px)

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Spacer()
                Button {
                    withAnimation(.easeInOut(duration: 0.2)) { ui.sidebarCollapsed = true }
                } label: {
                    Image(systemName: "sidebar.left")
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .frame(width: 28, height: 24)
                }
                .buttonStyle(.borderless)
                .help("Hide Sidebar")
            }
            .padding(.trailing, 10)
            .frame(height: 52)
            .background(WindowDragArea())

            VStack(spacing: 2) {
                ForEach(Page.allCases) { p in
                    let active = page == p
                    Button { setPage(p) } label: {
                        HStack(spacing: 9) {
                            Image(systemName: p.symbol)
                                .font(.system(size: 14))
                                .foregroundStyle(NativeColors.accent())
                                .frame(width: 18)
                            Text(p == .headphones ? "Headphones" : p.short)
                                .font(.system(size: 13))
                                .foregroundStyle(.primary)
                            Spacer()
                        }
                        .padding(.horizontal, 9)
                        .frame(height: 30)
                        .background(active ? NativeColors.selectedBg(for: colorScheme) : Color.clear)
                        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 10)
            .padding(.top, 12)

            Spacer()

            VStack(alignment: .leading, spacing: 6) {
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
            .padding(.bottom, 14)
        }
        .frame(width: 220)
        .frame(maxHeight: .infinity)
        .background(.regularMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5)
        )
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

    // MARK: - Toolbar (52px)

    private var toolbar: some View {
        let offline = !store.connected
        let pkind: PresetKind = page == .effects ? .fx : .eq
        let activeName = pkind == .fx ? store.fxPresetLabel : store.eqPresetLabel

        return HStack(spacing: 8) {
            if ui.sidebarCollapsed {
                if !isFullScreen {
                    Color.clear.frame(width: 74, height: 1)
                }
                Button {
                    withAnimation(.easeInOut(duration: 0.2)) { ui.sidebarCollapsed = false }
                } label: {
                    Image(systemName: "sidebar.left")
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .frame(width: 28, height: 24)
                }
                .buttonStyle(.borderless)
                .help("Show Sidebar")
            }

            VStack(alignment: .leading, spacing: 1) {
                Text(page == .headphones ? "Headphones" : page.short)
                    .font(.system(size: 15, weight: .bold))
                if store.deviceBypass && !offline {
                    Text("Off for this output")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }
            .fixedSize()

            Spacer(minLength: 8)

            // Preset pill group (editable on EQ / Effects; read-only active summary on other tabs)
            if page == .sound || page == .effects {
                HStack(spacing: 2) {
                    Button { store.stepPreset(delta: -1, kind: pkind) } label: {
                        Image(systemName: "chevron.left").font(.system(size: 12))
                            .frame(width: 28, height: 30)
                    }
                    .buttonStyle(.plain)
                    .disabled(offline || store.nextPresetName(delta: -1, kind: pkind) == nil)
                    .help("Previous \(pkind == .fx ? "effect" : "EQ") preset")

                    HStack(spacing: 4) {
                        Text(pkind == .fx ? "Effects" : "EQ preset")
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: true, vertical: false)
                        Menu {
                            let cur = store.currentPresetName(for: pkind)
                            ForEach(store.presetLoadGroups(for: pkind)) { group in
                                Section(group.id) {
                                    ForEach(group.names, id: \.self) { p in
                                        Button {
                                            store.loadPreset(p, kind: pkind)
                                        } label: {
                                            HStack {
                                                if let note = store.presetLoadNote(p, kind: pkind) {
                                                    Text(p) + Text(" — \(note)").foregroundColor(.secondary)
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
                            Text(activeName)
                                .font(.system(size: 13))
                                .lineLimit(1)
                                .truncationMode(.tail)
                        }
                        .menuStyle(.borderlessButton)
                        .frame(maxWidth: 145)
                        if pkind == .eq && !offline {
                            Text(store.eqType.label)
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(NativeColors.fillBg(for: colorScheme), in: RoundedRectangle(cornerRadius: 4))
                                .fixedSize(horizontal: true, vertical: false)
                        }
                    }
                    .padding(.horizontal, 8)
                    .frame(height: 30)

                    Button { store.stepPreset(delta: 1, kind: pkind) } label: {
                        Image(systemName: "chevron.right").font(.system(size: 12))
                            .frame(width: 28, height: 30)
                    }
                    .buttonStyle(.plain)
                    .disabled(offline || store.nextPresetName(delta: 1, kind: pkind) == nil)
                    .help("Next \(pkind == .fx ? "effect" : "EQ") preset")

                    Divider().frame(height: 18)

                    Button {
                        ui.sheet = .save(pkind)
                    } label: {
                        Text("Save…")
                            .font(.system(size: 12, weight: .semibold))
                            .padding(.horizontal, 8)
                            .frame(height: 30)
                            .fixedSize(horizontal: true, vertical: false)
                    }
                    .buttonStyle(.plain)
                    .fixedSize(horizontal: true, vertical: false)
                    .help("Save preset (⌘S)")
                }
                .padding(.horizontal, 4)
                .frame(height: 36)
                .fixedSize(horizontal: true, vertical: false)
                .background(.ultraThinMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .disabled(offline)
                .opacity(offline ? 0.4 : 1)
            } else {
                HStack(spacing: 8) {
                    Button { setPage(.sound) } label: {
                        HStack(spacing: 4) {
                            Text("EQ").font(.system(size: 12)).foregroundStyle(.secondary)
                            Text(offline ? "None" : store.eqPresetLabel)
                                .font(.system(size: 12, weight: .medium))
                                .lineLimit(1)
                        }
                    }
                    .buttonStyle(.plain)
                    .help("Open EQ")

                    Divider().frame(height: 16)

                    Button { setPage(.effects) } label: {
                        HStack(spacing: 4) {
                            Text("FX").font(.system(size: 12)).foregroundStyle(.secondary)
                            Text(offline ? "None" : store.fxPresetLabel)
                                .font(.system(size: 12, weight: .medium))
                                .lineLimit(1)
                        }
                    }
                    .buttonStyle(.plain)
                    .help("Open Effects")
                }
                .padding(.horizontal, 12)
                .frame(height: 36)
                .fixedSize(horizontal: true, vertical: false)
                .background(.ultraThinMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .disabled(offline)
                .opacity(offline ? 0.4 : 1)
            }

            // Power button
            Button { store.toggleEnabled() } label: {
                Image(systemName: "power")
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(!store.settings.bypass ? NativeColors.accent() : .secondary)
                    .frame(width: 32, height: 30)
            }
            .buttonStyle(.plain)
            .frame(height: 36)
            .padding(.horizontal, 3)
            .background(.ultraThinMaterial, in: Capsule())
            .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
            .disabled(offline)
            .opacity(offline ? 0.4 : 1)
            .help(!store.settings.bypass ? "Turn eqx Off" : "Turn eqx On")

            if store.comparing {
                HStack(spacing: 2) {
                    Button { store.selectCompareSlot(b: false) } label: {
                        Text("A").font(.system(size: 12, weight: !store.compareIsB ? .semibold : .regular))
                            .padding(.horizontal, 10).frame(height: 30)
                            .background(!store.compareIsB ? NativeColors.selectedBg(for: colorScheme) : Color.clear)
                            .clipShape(Capsule())
                    }.buttonStyle(.plain)

                    Button { store.selectCompareSlot(b: true) } label: {
                        Text("B").font(.system(size: 12, weight: store.compareIsB ? .semibold : .regular))
                            .padding(.horizontal, 10).frame(height: 30)
                            .background(store.compareIsB ? NativeColors.selectedBg(for: colorScheme) : Color.clear)
                            .clipShape(Capsule())
                    }.buttonStyle(.plain)

                    Button { store.setLevelMatch(!store.levelMatch) } label: {
                        Image(systemName: "equal.circle")
                            .foregroundStyle(store.levelMatch ? NativeColors.accent() : .secondary)
                            .frame(width: 28, height: 30)
                    }
                    .buttonStyle(.plain)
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
                        Image(systemName: "chevron.down").font(.system(size: 10))
                            .frame(width: 22, height: 30)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
                .padding(.horizontal, 4)
                .frame(height: 36)
                .background(.ultraThinMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .disabled(offline)
            }

            // Global Hold-for-original pill
            let holdDisabled = offline || store.settings.bypass || store.deviceBypass
            Image(systemName: store.holdBypass ? "ear.fill" : "ear")
                .font(.system(size: 14))
                .foregroundStyle(store.holdBypass ? NativeColors.accent() : .primary)
                .frame(width: 34, height: 30)
                .background(store.holdBypass ? NativeColors.selectedBg(for: colorScheme) : Color.clear)
                .clipShape(Capsule())
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { _ in
                            guard !holdDisabled else { return }
                            store.setHoldBypass(true)
                        }
                        .onEnded { _ in store.setHoldBypass(false) }
                )
                .padding(.horizontal, 3)
                .frame(height: 36)
                .background(.ultraThinMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .opacity(holdDisabled ? 0.4 : 1)
                .help(holdDisabled ? "eqx is off" : "Hold for original (Space)")

            if page == .sound {
                // Inspector / More pill
                HStack(spacing: 2) {
                    if store.eqType == .parametric {
                        Button { ui.inspectorOpen.toggle() } label: {
                            Image(systemName: "sidebar.right")
                                .font(.system(size: 14))
                                .foregroundStyle(ui.inspectorOpen ? NativeColors.accent() : .primary)
                                .frame(width: 32, height: 30)
                        }
                        .buttonStyle(.plain)
                        .help(ui.inspectorOpen ? "Hide Inspector (⌥⌘I)" : "Show Inspector (⌥⌘I)")
                    }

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
                        Divider()
                    } label: {
                        Image(systemName: "ellipsis.circle")
                            .font(.system(size: 15))
                            .frame(width: 32, height: 30)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help("More")
                }
                .padding(.horizontal, 4)
                .frame(height: 36)
                .background(.ultraThinMaterial, in: Capsule())
                .overlay(Capsule().strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                .disabled(offline)
                .opacity(offline ? 0.4 : 1)
            }
        }
        .padding(.leading, ui.sidebarCollapsed ? 14 : 14)
        .padding(.trailing, 12)
        .frame(height: 52)
        .background(WindowDragArea())
    }

    @ViewBuilder
    private var detailArea: some View {
        if !store.connected && page != .settings {
            VStack(spacing: 10) {
                Image(systemName: "power").font(.system(size: 38)).foregroundStyle(.tertiary)
                Text("eqx isn't running").font(.system(size: 20, weight: .bold))
                Text("The audio engine is stopped, so sound goes straight to your output with no EQ or effects.")
                    .font(.system(size: 13)).foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 380)
                Button("Start eqx") { store.perform(.startDaemon) }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .padding(.top, 6)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    switch page {
                    case .sound:
                        NativeSoundPage(store: store, ui: ui)
                    case .effects:
                        NativeEffectsPage(store: store, ui: ui)
                    case .headphones:
                        NativeHeadphonesPage(store: store, ui: ui)
                    case .apps:
                        NativeAppsPage(store: store, ui: ui)
                    case .settings:
                        NativeSettingsPage(store: store, ui: ui)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 14)
                .padding(.bottom, 24)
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
            if cmd && opt && chars == "i" { ui.inspectorOpen.toggle(); return nil }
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
                                    Text(b.channel == .Stereo ? "Stereo" : b.channel.rawValue)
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
        case .save(let kind):
            NativeSavePresetSheet(store: store, ui: ui, kind: kind) { ui.sheet = nil }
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
                Text("Version \(version) — System-wide equalizer for macOS.")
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
        ui.showHud("Saved \(finalName)")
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
                     ? "\(preview.fileName) — creates an effect preset from an eqx JSON export."
                     : "\(preview.fileName) — creates an EQ preset from Equalizer APO, ParametricEQ.txt, Peace, or REW.")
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
            .frame(height: 360)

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
        .frame(width: 540)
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
                store.loadPreset(name, kind: kind)
                onClose()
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

private struct NativeCommandPalette: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    var onClose: () -> Void
    @State private var q = ""

    private struct Item: Identifiable {
        var id: String { "\(cat):\(label)" }
        var cat: String
        var label: String
        var run: () -> Void
    }

    private var allItems: [Item] {
        var items: [Item] = []
        for p in Page.allCases {
            items.append(Item(cat: "Go to", label: p == .headphones ? "Headphones" : p.short) {
                NotificationCenter.default.post(name: .eqxSelectPage, object: p)
            })
        }
        if store.connected {
            items.append(Item(cat: "EQ", label: "Change EQ type… (Now \(store.eqType.label))") {
                NotificationCenter.default.post(name: .eqxOpenTypePicker, object: nil)
            })
        }
        items.append(Item(cat: "eqx", label: store.settings.bypass ? "Turn eqx on" : "Turn eqx off") { store.toggleEnabled() })
        items.append(Item(cat: "Preset", label: "Import preset from file…") {
            NotificationCenter.default.post(name: .eqxImportPreset, object: nil)
        })
        items.append(Item(cat: "Preset", label: "Import preset from clipboard…") {
            NotificationCenter.default.post(name: .eqxImportClipboard, object: nil)
        })
        items.append(Item(cat: "Export", label: "Export EQ preset (.txt)…") {
            NotificationCenter.default.post(name: .eqxExportEq, object: nil)
        })
        items.append(Item(cat: "Export", label: "Export EQ as FIR impulse (.wav)…") {
            NotificationCenter.default.post(name: .eqxExportFir, object: nil)
        })
        items.append(Item(cat: "Export", label: "Export effects preset (.json)…") {
            NotificationCenter.default.post(name: .eqxExportFx, object: nil)
        })
        if store.settings.correction != nil {
            items.append(Item(cat: "Export", label: "Export headphone correction…") {
                NotificationCenter.default.post(name: .eqxExportCorrection, object: nil)
            })
        }
        items.append(Item(cat: "Backup", label: "Export configuration backup…") {
            NotificationCenter.default.post(name: .eqxExportBackup, object: nil)
        })
        items.append(Item(cat: "Backup", label: "Import configuration backup…") {
            NotificationCenter.default.post(name: .eqxImportBackup, object: nil)
        })
        for p in (store.userPresetsList(for: .eq) + store.builtinPresetsList(for: .eq)) {
            items.append(Item(cat: "EQ preset", label: "Load EQ preset \(p)") { store.loadPreset(p, kind: .eq) })
            let inMb = store.isInMenubar(p, kind: .eq)
            items.append(Item(cat: "EQ preset", label: inMb ? "Remove EQ preset \(p) from the menu bar" : "Show EQ preset \(p) in the menu bar") {
                store.toggleMenubarPreset(p, kind: .eq)
            })
        }
        for p in (store.userPresetsList(for: .fx) + store.builtinPresetsList(for: .fx)) {
            items.append(Item(cat: "Effect preset", label: "Load effect preset \(p)") { store.loadPreset(p, kind: .fx) })
            let inMb = store.isInMenubar(p, kind: .fx)
            items.append(Item(cat: "Effect preset", label: inMb ? "Remove effect preset \(p) from the menu bar" : "Show effect preset \(p) in the menu bar") {
                store.toggleMenubarPreset(p, kind: .fx)
            })
        }
        for o in store.outputs {
            items.append(Item(cat: "Output", label: "Play through \(o.name)") { store.setOutput(o.uid) })
        }
        return items
    }

    var body: some View {
        let query = q.trimmingCharacters(in: .whitespaces).lowercased()
        let hits = query.isEmpty ? allItems : allItems.filter {
            $0.label.lowercased().contains(query) || $0.cat.lowercased().contains(query)
        }
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search actions, presets, outputs…", text: $q)
                    .textFieldStyle(.plain)
                    .font(.system(size: 16))
                    .onSubmit {
                        if let first = hits.first { onClose(); first.run() }
                    }
                Button("Close", action: onClose).controlSize(.small)
            }
            .padding(14)
            Divider()
            List(hits.prefix(40)) { item in
                Button {
                    onClose()
                    item.run()
                } label: {
                    HStack {
                        Text(item.cat).font(.caption).foregroundStyle(.secondary).frame(width: 90, alignment: .leading)
                        Text(item.label)
                        Spacer()
                    }
                }
                .buttonStyle(.plain)
            }
            .frame(height: 320)
        }
        .frame(width: 560)
    }
}
