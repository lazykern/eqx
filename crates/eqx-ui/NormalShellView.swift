import AppKit
import SwiftUI

struct NormalRootView: View {
    @Bindable var store: EqxStore
    @State private var ui = NormalUiState()
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @State private var windowWidth: CGFloat = 1120
    @State private var isFullScreen = false
    @State private var spaceKeyDown = false
    @State private var keyMonitor: Any? = nil
    @State private var hoveredTab: Page? = nil
    @State private var hoverPresetMenu = false
    @State private var hoverEqLink = false
    @State private var hoverFxLink = false
    @State private var hoverOutput = false
    @State private var showCommandPalette = false

    private var page: Page {
        get { Page(rawValue: pageRaw) ?? .sound }
    }

    private func setPage(_ next: Page) {
        pageRaw = next.rawValue
        ui.manageKind = nil
        if next != .headphones { ui.hpFindView = false }
    }

    private var narrow: Bool { windowWidth < 1000 }
    private var wide: Bool { windowWidth >= 1400 }

    private var engineReady: Bool {
        store.connected && store.engine.state != .no_permission && store.engine.state != .error
    }

    private var manageOpen: Bool {
        (ui.manageKind == .eq && page == .sound) || (ui.manageKind == .fx && page == .effects)
    }

    private var showStrip: Bool {
        engineReady && !manageOpen
    }

    var body: some View {
        ZStack {
            NormalColor.canvas.ignoresSafeArea()

            VStack(spacing: 0) {
                topBar
                Rectangle().fill(NormalColor.line).frame(height: 1)

                masterBar
                Rectangle().fill(NormalColor.line).frame(height: 1)

                if !engineReady && page != .settings {
                    NormalEngineScreen(store: store, ui: ui)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    if manageOpen, let kind = ui.manageKind {
                        NormalPresetsManagePage(store: store, ui: ui, kind: kind, onClose: { ui.manageKind = nil })
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        switch page {
                        case .sound:
                            NormalSoundPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .effects:
                            NormalEffectsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .headphones:
                            NormalHeadphonesPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .apps:
                            NormalAppsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .settings:
                            NormalSettingsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        }
                    }

                    if showStrip {
                        Rectangle().fill(NormalColor.line).frame(height: 1)
                        bottomStrip
                    }
                }
            }

            if let toast = ui.toastText {
                VStack {
                    Spacer()
                    HStack(spacing: 12) {
                        Text(toast)
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.text)
                        if let undoAct = ui.toastUndoAction {
                            NormalButton(title: "Undo", small: true) {
                                undoAct()
                                ui.dismissToast()
                            }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(NormalColor.canvas)
                    .overlay(Rectangle().strokeBorder(Color(hex: 0x34343A), lineWidth: 1))
                    .onHover { ui.toastHovering = $0 }
                    .padding(.bottom, 78)
                }
                .allowsHitTesting(ui.toastUndoAction != nil)
            }

            if let ov = ui.overlay {
                Color.black.opacity(0.70)
                    .ignoresSafeArea()
                    .onTapGesture { ui.overlay = nil }
                NormalOverlayHost(store: store, ui: ui, overlay: ov, onClose: { ui.overlay = nil })
            }

            if showCommandPalette {
                Color.black.opacity(0.70)
                    .ignoresSafeArea()
                    .onTapGesture { showCommandPalette = false }
                VStack {
                    NormalCommandPalette(store: store, ui: ui) {
                        showCommandPalette = false
                    }
                    .padding(.top, 44)
                    Spacer()
                }
            }
        }
        .background(GeometryReader { g in
            Color.clear
                .onAppear { windowWidth = g.size.width }
                .onChange(of: g.size.width) { _, w in windowWidth = w }
        })
        .background(WindowFullScreenReader(isFullScreen: $isFullScreen))
        .ignoresSafeArea(.container, edges: .top)
        .toolbar(.hidden, for: .windowToolbar)
        .preferredColorScheme(.dark)
        .onAppear {
            UiPrefs.shared.reload()
            if !onboarded {
                onboarded = true
                ui.overlay = .setup
            }
            installKeyMonitor()
        }
        .onDisappear { removeKeyMonitor() }
        .modifier(ImportExportReceivers(
            store: store,
            onImportFile: { openImportPresetPicker() },
            onImportPreview: { preview in
                ui.importPreview = preview
                ui.overlay = .import
            },
            onFeedback: { msg in ui.showToast(msg) }
        ))
        .onReceive(NotificationCenter.default.publisher(for: .eqxSavePreset)) { _ in
            guard engineReady else { return }
            ui.overlay = .save(page == .effects ? .fx : .eq)
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxShowOnboarding)) { _ in
            ui.overlay = .setup
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxSelectPage)) { note in
            if let target = note.object as? Page { setPage(target) }
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxAbout)) { _ in
            ui.overlay = .about
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxCopyParametric)) { _ in
            let count = store.copyParametricToClipboard()
            ui.showToast("Copied \(count) filters as ParametricEQ.txt")
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxOpenSettings)) { _ in
            setPage(.settings)
        }
        .onReceive(NotificationCenter.default.publisher(for: .eqxOpenTypePicker)) { _ in
            guard engineReady else { return }
            setPage(.sound)
            ui.manageKind = nil
            DispatchQueue.main.async {
                ui.openTypePickerTrigger &+= 1
            }
        }
        .onChange(of: store.typeFeedback?.id) { _, _ in
            if let fb = store.typeFeedback {
                ui.showToast(fb.message, undo: fb.canUndo ? { store.undo() } : nil)
            } else if ui.toastUndoAction != nil {
                ui.dismissToast()
            }
        }
        .onChange(of: store.eqType) { _, _ in
            if let n = store.eqType.graphicCount {
                ui.selectedGraphicIndex = min(max(ui.selectedGraphicIndex, 0), max(0, n - 1))
            }
        }
    }

    // MARK: - Top Bar (44px)

    private var topBar: some View {
        let inset: CGFloat = windowWidth < 1000 ? 18 : 24
        return HStack(spacing: 4) {
            Text("eqx")
                .font(NormalFont.big)
                .foregroundStyle(NormalColor.text)
                .padding(.trailing, 14)

            ForEach(Page.allCases) { p in
                let isSel = page == p
                let isHov = hoveredTab == p
                Button {
                    setPage(p)
                } label: {
                    HStack(spacing: 8) {
                        NormalPictogram(kind: tabIcon(p), color: isSel ? NormalColor.text : (isHov ? NormalColor.mid : NormalColor.dim))
                        if !narrow {
                            Text(p == .headphones ? "Headphones" : p.short)
                                .font(NormalFont.body)
                                .foregroundStyle(isSel ? NormalColor.text : (isHov ? NormalColor.mid : NormalColor.dim))
                                .lineLimit(1)
                        }
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 44)
                    .fixedSize(horizontal: true, vertical: false)
                    .overlay(alignment: .bottom) {
                        Rectangle()
                            .fill(isSel ? NormalColor.text : (isHov ? NormalColor.faint : Color.clear))
                            .frame(height: 2)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .fixedSize(horizontal: true, vertical: false)
                .onHover { hoveredTab = $0 ? p : (hoveredTab == p ? nil : hoveredTab) }
                .help("\(p == .headphones ? "Headphones" : p.short) (⌘\(tabShortcutNumber(p)))")
                .accessibilityLabel(p == .headphones ? "Headphones" : p.short)
                .accessibilityAddTraits(isSel ? .isSelected : [])
            }

            Spacer(minLength: 8)

            if store.callsBypass && engineReady, let note = StatusNotice.callsNote(store.calls) {
                Button { setPage(.apps) } label: {
                    HStack(spacing: 8) {
                        NormalPictogram(kind: .phone, color: NormalColor.mid)
                        NormalMarquee(text: note, font: NormalFont.body, color: NormalColor.mid)
                    }
                    .frame(minWidth: 40, maxWidth: narrow ? 120 : (wide ? 380 : 190))
                }
                .buttonStyle(.plain)
                .layoutPriority(-1)
                .padding(.trailing, 8)
                .help(note)
            }

            topPowerControl
                .fixedSize(horizontal: true, vertical: false)
                .padding(.leading, 8)
        }
        .padding(.leading, isFullScreen ? inset : 80)
        .animation(.easeInOut(duration: 0.32), value: isFullScreen)
        .padding(.trailing, inset)
        .frame(height: 44)
        .background(WindowDragArea())
    }

    @ViewBuilder
    private var topPowerControl: some View {
        if !store.connected {
            statusActionButton(label: "Not running", color: NormalColor.mid, borderColor: NormalColor.mid, help: "Click to start eqx") {
                store.perform(.startDaemon)
            }
        } else if store.engine.state == .no_permission {
            statusActionButton(label: "No access", color: NormalColor.amber, borderColor: NormalColor.amber, help: "eqx can't hear audio yet. Click to open System Settings.") {
                store.perform(.openPrivacySettings)
            }
        } else if store.engine.state == .error {
            statusActionButton(label: "Error", color: NormalColor.error, borderColor: NormalColor.error, help: "The audio engine stopped. Click to retry.") {
                store.perform(.restartDaemon)
            }
        } else if store.deviceBypass {
            NormalMenuButton(
                width: 132,
                helpText: "eqx is off for \(store.currentOutputName). Click for options."
            ) {
                Button("Process this output") {
                    let uid = store.currentOutputUid
                    if !uid.isEmpty {
                        store.setDeviceOff(uid: uid, off: false)
                        ui.showToast("Processing \(store.currentOutputName)")
                    }
                }
                Button("Open Headphones") {
                    setPage(.headphones)
                }
            } label: {
                HStack(spacing: 7) {
                    NormalLed(on: false)
                    NormalPictogram(kind: .power, color: NormalColor.mid)
                    Text("Off here")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.mid)
                    Spacer()
                }
            }
        } else {
            let on = !store.settings.bypass
            Button {
                store.toggleEnabled()
            } label: {
                HStack(spacing: 7) {
                    NormalLed(on: on)
                    NormalPictogram(kind: .power, color: on ? NormalColor.text : NormalColor.mid)
                    Text(on ? "eqx on" : "eqx off")
                        .font(NormalFont.body)
                        .foregroundStyle(on ? NormalColor.text : NormalColor.mid)
                    Spacer()
                }
                .padding(.horizontal, 10)
                .frame(width: 132, height: 26)
                .overlay(Rectangle().strokeBorder(on ? NormalColor.text : NormalColor.faint, lineWidth: 1))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Turn eqx on or off")
        }
    }

    private func statusActionButton(label: String, color: Color, borderColor: Color, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 7) {
                NormalLed(on: true, color: color)
                NormalPictogram(kind: .power, color: color)
                Text(label)
                    .font(NormalFont.body)
                    .foregroundStyle(color)
                    .lineLimit(1)
                Spacer()
            }
            .padding(.horizontal, 10)
            .frame(width: 132, height: 26)
            .overlay(Rectangle().strokeBorder(borderColor, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
    }

    private func tabIcon(_ p: Page) -> NormalIconKind {
        switch p {
        case .sound: return .sound
        case .effects: return .effects
        case .headphones: return .phones
        case .apps: return .apps
        case .settings: return .settings
        }
    }

    private func tabShortcutNumber(_ p: Page) -> Int {
        switch p {
        case .sound: return 1
        case .effects: return 2
        case .headphones: return 3
        case .apps: return 4
        case .settings: return 5
        }
    }

    // MARK: - Master Bar (62px)

    private var masterBar: some View {
        let off = !engineReady
        let inset: CGFloat = narrow ? 18 : 24
        let isPresetPage = page == .sound || page == .effects
        let fxMode = page == .effects
        let kind: PresetKind = fxMode ? .fx : .eq
        let activeLabel = fxMode ? store.fxPresetLabel : store.eqPresetLabel
        let corr = store.settings.correction

        return HStack(spacing: 0) {
            // Preset field (editable on EQ / Effects; read-only active summary on other tabs)
            VStack(alignment: .leading, spacing: 4) {
                if isPresetPage {
                    HStack(spacing: 6) {
                        Group {
                            if fxMode {
                                Text(store.comparing ? "Effects in slot \(store.compareIsB ? "B" : "A")" : "Effects")
                            } else if store.comparing {
                                Text("EQ preset in slot \(store.compareIsB ? "B" : "A")")
                            } else {
                                Text("EQ preset")
                            }
                        }
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .fixedSize(horizontal: true, vertical: false)

                        Spacer(minLength: 4)

                        miniStepBtn("Save…", disabled: off) {
                            ui.overlay = .save(kind)
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Save the current \(fxMode ? "effects" : "EQ") as a new \(fxMode ? "effect" : "EQ") preset (⌘S)")

                        miniStepBtn("‹", disabled: off || store.nextPresetName(delta: -1, kind: kind) == nil) {
                            if let next = store.nextPresetName(delta: -1, kind: kind) {
                                ui.requestLoadPreset(next, kind: kind, store: store)
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Previous \(fxMode ? "effect" : "EQ") preset")
                        .accessibilityLabel("Previous \(fxMode ? "effect" : "EQ") preset")

                        miniStepBtn("›", disabled: off || store.nextPresetName(delta: 1, kind: kind) == nil) {
                            if let next = store.nextPresetName(delta: 1, kind: kind) {
                                ui.requestLoadPreset(next, kind: kind, store: store)
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Next \(fxMode ? "effect" : "EQ") preset")
                        .accessibilityLabel("Next \(fxMode ? "effect" : "EQ") preset")
                    }

                    HStack(spacing: 8) {
                        NormalMarquee(text: off ? "None" : activeLabel, font: NormalFont.big, color: off ? NormalColor.dim : NormalColor.text)
                        if !fxMode && !off {
                            Text(store.eqType.label)
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.mid)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                                .fixedSize()
                        }
                        NormalPictogram(kind: .caret, color: hoverPresetMenu && !off ? NormalColor.mid : NormalColor.dim)
                    }
                    .padding(.horizontal, 4)
                    .padding(.vertical, 2)
                    .background(hoverPresetMenu && !off ? NormalColor.sel : Color.clear)
                    .overlay(Rectangle().strokeBorder(hoverPresetMenu && !off ? NormalColor.faint : Color.clear, lineWidth: 1))
                    .contentShape(Rectangle())
                    .overlay {
                        GeometryReader { geo in
                            let sz = CGSize(width: max(1, geo.size.width), height: max(1, geo.size.height))
                            Menu {
                                let cur = store.currentPresetName(for: kind)
                                ForEach(store.presetLoadGroups(for: kind)) { group in
                                    Section(group.id) {
                                        ForEach(group.names, id: \.self) { name in
                                            NormalMenuOption(
                                                title: name,
                                                note: group.showsNote ? store.presetNote(name, kind: kind) : nil,
                                                isSelected: name == cur
                                            ) {
                                                ui.requestLoadPreset(name, kind: kind, store: store)
                                            }
                                        }
                                    }
                                }
                                Divider()
                                Menu("Compare with") {
                                    ForEach(store.presetLoadGroups(for: kind)) { group in
                                        Section(group.id) {
                                            ForEach(group.names, id: \.self) { name in
                                                Button(name) {
                                                    store.compareWith(eq: kind == .eq ? name : nil, fx: kind == .fx ? name : nil)
                                                }
                                            }
                                        }
                                    }
                                }
                                if kind == .eq {
                                    Button(store.resetActiveEqLabel) {
                                        store.resetActiveEq()
                                    }
                                }
                                Button(kind == .fx ? "Manage effect presets…" : "Manage EQ presets…") {
                                    ui.manageKind = kind
                                }
                            } label: {
                                Image(size: sz) { _ in }
                            }
                            .menuStyle(.borderlessButton)
                            .menuIndicator(.hidden)
                            .frame(width: sz.width, height: sz.height)
                            .accessibilityLabel("Switch \(fxMode ? "effect" : "EQ") preset")
                        }
                    }
                    .fixedSize()
                    .disabled(off)
                    .onHover { hoverPresetMenu = $0 }
                    .help(off ? "" : "Switch \(fxMode ? "effect" : "EQ") preset")
                } else {
                    Text("Active sound")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .fixedSize(horizontal: true, vertical: false)

                    HStack(spacing: 8) {
                        Button { setPage(.sound) } label: {
                            HStack(spacing: 5) {
                                Text("EQ")
                                    .font(NormalFont.body)
                                    .foregroundStyle(hoverEqLink ? NormalColor.mid : NormalColor.dim)
                                NormalMarquee(text: off ? "None" : store.eqPresetLabel, font: NormalFont.body, color: off ? NormalColor.dim : NormalColor.text)
                            }
                            .padding(.horizontal, 4)
                            .padding(.vertical, 2)
                            .background(hoverEqLink ? NormalColor.sel : Color.clear)
                            .overlay(Rectangle().strokeBorder(hoverEqLink ? NormalColor.faint : Color.clear, lineWidth: 1))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .onHover { hoverEqLink = $0 }
                        .help("Open EQ")

                        Rectangle()
                            .fill(NormalColor.faint)
                            .frame(width: 1, height: 12)

                        Button { setPage(.effects) } label: {
                            HStack(spacing: 5) {
                                Text("FX")
                                    .font(NormalFont.body)
                                    .foregroundStyle(hoverFxLink ? NormalColor.mid : NormalColor.dim)
                                NormalMarquee(text: off ? "None" : store.fxPresetLabel, font: NormalFont.body, color: off ? NormalColor.dim : NormalColor.text)
                            }
                            .padding(.horizontal, 4)
                            .padding(.vertical, 2)
                            .background(hoverFxLink ? NormalColor.sel : Color.clear)
                            .overlay(Rectangle().strokeBorder(hoverFxLink ? NormalColor.faint : Color.clear, lineWidth: 1))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .onHover { hoverFxLink = $0 }
                        .help("Open Effects")
                    }
                    .frame(height: 22)
                }
            }
            .padding(.horizontal, 14)
            .frame(minWidth: narrow ? 210 : 250, maxWidth: .infinity, alignment: .leading)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }

            // Output field (flex ~1.0)
            Button {
                setPage(.headphones)
            } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        Text("Output")
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.dim)
                            .fixedSize(horizontal: true, vertical: false)
                        Spacer(minLength: 4)
                        HStack(spacing: 6) {
                            NormalLed(on: !off && !store.deviceBypass && (corr?.enabled ?? false))
                            if !narrow {
                                Text(store.deviceBypass ? "Not processed" : (corr != nil ? (corr!.enabled ? "Corrected" : "Correction off") : "No correction"))
                                    .font(NormalFont.body)
                                    .foregroundStyle(NormalColor.mid)
                                    .lineLimit(1)
                            }
                        }
                    }
                    NormalMarquee(text: store.currentOutputName, font: NormalFont.body, color: NormalColor.text)
                }
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                .background(hoverOutput ? NormalColor.sel : Color.clear)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .frame(width: narrow ? 140 : (wide ? 260 : 185))
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }
            .onHover { hoverOutput = $0 }
            .help("Change output or correction")

            // Preamp field
            let eqOff = off || store.settings.eq_bypass
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("Preamp")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                    Spacer()
                    Button {
                        store.mutate { s in s.auto_preamp.toggle() }
                    } label: {
                        HStack(spacing: 5) {
                            NormalLed(on: !eqOff && store.settings.auto_preamp)
                            Text("Auto")
                                .font(NormalFont.body)
                                .foregroundStyle(eqOff ? NormalColor.dim : NormalColor.text)
                        }
                        .padding(.horizontal, 6)
                        .frame(height: 18)
                        .overlay(Rectangle().strokeBorder(store.settings.auto_preamp && !eqOff ? NormalColor.text : NormalColor.faint, lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                    .disabled(eqOff)
                }
                HStack(spacing: 8) {
                    NormalTrackSlider(
                        fraction: (store.displayedPreampDb + 24.0) / 48.0,
                        disabled: eqOff,
                        width: narrow ? 44 : 62,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let snapped = ((t * 48.0 - 24.0) * 2.0).rounded() / 2.0
                            store.mutate({ $0.auto_preamp = false; $0.preamp_db = min(max(snapped, -24.0), 24.0) }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.auto_preamp = true; $0.preamp_db = 0.0 }, recordUndo: false)
                        }
                    )
                    Text(eqOff ? "–" : NormalFormat.db(store.displayedPreampDb))
                        .font(NormalFont.body)
                        .foregroundStyle(eqOff ? NormalColor.dim : NormalColor.param(.orange))
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 12)
            .frame(width: narrow ? 128 : 154)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }

            // Balance field
            VStack(alignment: .leading, spacing: 4) {
                Text("Balance")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                HStack(spacing: 8) {
                    NormalTrackSlider(
                        fraction: (store.settings.balance + 1.0) * 0.5,
                        centered: true,
                        disabled: off,
                        width: narrow ? 42 : 56,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let pct = ((t * 2.0 - 1.0) * 50.0).rounded() / 50.0
                            store.mutate({ $0.balance = abs(pct) < 0.02 ? 0.0 : pct }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.balance = 0.0 }, recordUndo: false)
                        }
                    )
                    Text(off ? "–" : NormalFormat.balance(store.settings.balance, compact: true))
                        .font(NormalFont.body)
                        .foregroundStyle(off ? NormalColor.dim : NormalColor.text)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 12)
            .frame(width: narrow ? 112 : 132)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }

            // Limiter ceiling field
            VStack(alignment: .leading, spacing: 4) {
                Text(narrow ? "Ceiling" : "Limiter ceiling")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                    .lineLimit(1)
                HStack(spacing: 8) {
                    NormalTrackSlider(
                        fraction: (store.settings.limiter_ceiling_db + 12.0) / 18.0,
                        disabled: off,
                        width: narrow ? 42 : 58,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let v = ((t * 18.0 - 12.0) * 10.0).rounded() / 10.0
                            store.mutate({ $0.limiter_ceiling_db = min(max(v, -12.0), 6.0) }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.limiter_ceiling_db = -0.3 }, recordUndo: false)
                        }
                    )
                    Text(off ? "–" : NormalFormat.db(store.settings.limiter_ceiling_db))
                        .font(NormalFont.body)
                        .foregroundStyle(off ? NormalColor.dim : NormalColor.text)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 12)
            .frame(width: narrow ? 124 : 148)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }

            // Master volume field
            VStack(alignment: .leading, spacing: 4) {
                Text(narrow ? "Vol" : (store.hwVolume ? "Trim" : "Volume"))
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                    .lineLimit(1)
                HStack(spacing: 8) {
                    NormalTrackSlider(
                        fraction: (store.masterVolumeDb + 60.0) / 66.0,
                        disabled: !store.connected,
                        width: narrow ? 40 : 54,
                        onBeginUndo: {},
                        onChangeFraction: { t in
                            let v = ((t * 66.0 - 60.0) * 2.0).rounded() / 2.0
                            store.setMasterVolume(db: v)
                        },
                        onReset: {
                            store.setMasterVolume(db: 0.0)
                        }
                    )
                    Text(!store.connected ? "–" : (store.masterVolumeDb <= -59.5 ? "Mute" : NormalFormat.db(store.masterVolumeDb)))
                        .font(NormalFont.body)
                        .foregroundStyle(!store.connected ? NormalColor.dim : NormalColor.text)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 12)
            .frame(width: narrow ? 112 : 136)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(NormalColor.line).frame(width: 1) }

            // Output level meters
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(narrow ? "Level" : "Output level")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                    if !narrow, let l = store.loudness, l.momentary_lufs > -110 {
                        Button {
                            store.resetLoudness()
                            ui.showToast("Integrated LUFS reset")
                        } label: {
                            Text(String(format: "%.0f LUFS", l.momentary_lufs))
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.dim)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help(String(format: "M: %.1f  S: %.1f  I: %.1f LUFS  TP: %.1f/%.1f dBTP (click to reset integrated LUFS)", l.momentary_lufs, l.short_term_lufs, l.integrated_lufs, l.true_peak_l_dbtp, l.true_peak_r_dbtp))
                        .accessibilityLabel("Reset integrated LUFS")
                    }
                }
                meterRow(channel: "L", levelDb: store.peakOutL, clipped: store.clipL, off: off) {
                    store.clearClip()
                }
                meterRow(channel: "R", levelDb: store.peakOutR, clipped: store.clipR, off: off) {
                    store.clearClip()
                }
            }
            .padding(.horizontal, 14)
            .frame(width: narrow ? 96 : 146)
            .frame(maxHeight: .infinity)
        }
        .padding(.horizontal, max(0, inset - 16))
        .frame(height: 62)
    }

    private func miniStepBtn(_ title: String, disabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(NormalFont.body)
                .foregroundStyle(disabled ? NormalColor.dim : NormalColor.text)
                .padding(.horizontal, 6)
                .frame(height: 18)
                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.45 : 1)
    }

    private func meterRow(channel: String, levelDb: Double, clipped: Bool, off: Bool, clear: @escaping () -> Void) -> some View {
        let norm = off ? 0.0 : min(max((levelDb + 60.0) / 60.0, 0.0), 1.0)
        let lit = Int((norm * 20.0).rounded())
        return HStack(spacing: 6) {
            Text(channel)
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.dim)
                .frame(width: 8, alignment: .leading)
            HStack(spacing: 1) {
                ForEach(0..<20, id: \.self) { i in
                    Rectangle()
                        .fill(i < lit ? (i >= 17 ? NormalColor.over : NormalColor.text) : NormalColor.line)
                        .frame(maxWidth: .infinity)
                        .frame(height: 7)
                }
            }
            Button(action: clear) {
                NormalLed(
                    on: clipped && !off,
                    color: NormalColor.over,
                    offFill: Color(hex: 0x33271A),
                    offStroke: Color(hex: 0x5A4426)
                )
            }
            .buttonStyle(.plain)
            .help("Clipped. Click to reset.")
            .accessibilityLabel("Reset \(channel) channel clip indicator")
        }
    }

    // MARK: - Bottom Strip (60px, global)

    private var bottomStrip: some View {
        let activeA = store.comparing && !store.compareIsB
        let activeB = store.comparing && store.compareIsB
        let slot = store.compareIsB ? "B" : "A"
        let other = store.compareIsB ? "A" : "B"
        return HStack(spacing: 10) {
            Text("Compare")
                .font(NormalFont.body)
                .foregroundStyle(store.comparing ? NormalColor.text : NormalColor.dim)

            NormalButton(title: "A", isOn: activeA, hasLed: true, ledOn: activeA, width: 48) {
                store.startComparing(slotB: false)
            }
            NormalButton(title: "B", isOn: activeB, hasLed: true, ledOn: activeB, width: 48) {
                store.startComparing(slotB: true)
            }

            NormalButton(title: narrow ? "Match" : "Match loudness", isOn: store.levelMatch, hasLed: true, ledOn: store.levelMatch, width: narrow ? 96 : 146,
                     helpText: "Plays A and B at the same loudness so the louder one doesn't win") {
                store.setLevelMatch(!store.levelMatch)
            }

            if store.comparing {
                NormalButton(title: "Copy \(slot)→\(other)") {
                    store.copyCurrentToOtherSlot()
                    ui.showToast("Copied \(slot) to \(other)")
                }
                .fixedSize(horizontal: true, vertical: false)

                NormalButton(title: "Keep A") {
                    store.stopComparing(keepB: false)
                    ui.showToast("Kept A")
                }
                .fixedSize(horizontal: true, vertical: false)

                NormalButton(title: "Keep B") {
                    store.stopComparing(keepB: true)
                    ui.showToast("Kept B")
                }
                .fixedSize(horizontal: true, vertical: false)
            }

            Spacer(minLength: 8)

            if !store.comparing && page == .sound {
                NormalButton(title: store.resetActiveEqLabel, width: 190) {
                    store.resetActiveEq()
                    ui.showToast("\(store.eqType.label) reset. ⌘Z undoes it.")
                }
            }

            Text("Hold for original")
                .font(NormalFont.body)
                .foregroundStyle(!engineReady || store.settings.bypass ? NormalColor.dim : (store.holdBypass ? NormalColor.canvas : NormalColor.text))
                .frame(width: 156, height: 26)
                .background(store.holdBypass ? NormalColor.text : Color.clear)
                .overlay(Rectangle().strokeBorder(store.holdBypass ? NormalColor.text : NormalColor.faint, lineWidth: 1))
                .opacity(!engineReady || store.settings.bypass ? 0.45 : 1)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { _ in
                            guard engineReady && !store.settings.bypass else { return }
                            store.setHoldBypass(true)
                        }
                        .onEnded { _ in
                            store.setHoldBypass(false)
                        }
                )
                .help("Press and hold, or hold Space")
        }
        .padding(.horizontal, narrow ? 18 : 24)
        .frame(height: 60)
    }

    // MARK: - Keyboard Shortcuts & Hold-Space Monitor

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { ev in
            let typing = (NSApp.keyWindow?.firstResponder is NSTextView)
            if ev.type == .keyUp {
                if ev.keyCode == 49 && spaceKeyDown { // Space released
                    spaceKeyDown = false
                    store.setHoldBypass(false)
                    return nil
                }
                return ev
            }
            let cmd = ev.modifierFlags.contains(.command)
            let shift = ev.modifierFlags.contains(.shift)
            let chars = ev.charactersIgnoringModifiers?.lowercased() ?? ""

            if ev.keyCode == 53 { // Esc
                if showCommandPalette { showCommandPalette = false; return nil }
                if ui.overlay != nil { ui.overlay = nil; return nil }
                if ui.manageKind != nil { ui.manageKind = nil; return nil }
                if ui.hpFindView { ui.hpFindView = false; return nil }
                return ev
            }
            if cmd && !shift && chars == "k" && showCommandPalette {
                showCommandPalette = false
                return nil
            }
            if typing {
                return ev
            }
            if cmd && !shift && chars == "k" && ui.overlay == nil {
                showCommandPalette = true
                return nil
            }
            if cmd && shift && chars == "b" {
                store.stopComparing()
                return nil
            }
            if cmd && chars == "b" {
                store.toggleCompareSlot()
                return nil
            }
            if cmd && chars == "," {
                setPage(.settings)
                return nil
            }
            if cmd && shift && chars == "c" {
                let count = store.copyParametricToClipboard()
                ui.showToast("Copied \(count) filters as ParametricEQ.txt")
                return nil
            }
            if cmd && !shift && chars == "i" {
                openImportPresetPicker()
                return nil
            }
            if cmd && shift && ev.keyCode == 51 && ui.overlay == nil && ui.manageKind == nil && !showCommandPalette { // ⇧⌘⌫ Reset active EQ or effects
                if page == .effects {
                    store.resetEffects()
                    ui.showToast("Effects reset. ⌘Z undoes it.")
                } else {
                    store.resetActiveEq()
                    ui.showToast("\(store.eqType.label) reset. ⌘Z undoes it.")
                }
                return nil
            }
            if cmd && ["1", "2", "3", "4", "5"].contains(chars), let idx = Int(chars), idx >= 1, idx <= Page.allCases.count {
                setPage(Page.allCases[idx - 1])
                return nil
            }
            if ev.keyCode == 49 && !cmd && ui.overlay == nil && !showCommandPalette { // Space hold-for-original
                if !ev.isARepeat && engineReady && !store.settings.bypass {
                    spaceKeyDown = true
                    store.setHoldBypass(true)
                }
                return nil
            }
            return ev
        }
    }

    private func removeKeyMonitor() {
        if let m = keyMonitor { NSEvent.removeMonitor(m) }
        keyMonitor = nil
    }

    func openImportPresetPicker() {
        let p = NSOpenPanel()
        p.allowedContentTypes = EqxStore.importPresetAllowedTypes
        p.allowsMultipleSelection = false
        p.message = "Choose an Equalizer APO, ParametricEQ.txt, Peace, REW, or FX .json file"
        p.begin { response in
            guard response == .OK, let url = p.url else { return }
            if let preview = store.parseParametricPreview(url: url) {
                ui.importPreview = preview
                ui.overlay = .import
            } else {
                ui.showToast("Could not read file \(url.lastPathComponent)")
            }
        }
    }
}

// MARK: - Engine Status Screen (Offline / No Permission / Error)

struct NormalEngineScreen: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState

    private enum Mode { case offline, permission, error }

    private var mode: Mode {
        if !store.connected { return .offline }
        if store.engine.state == .no_permission { return .permission }
        return .error
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Text("Audio engine")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.text)
                Text(mode == .offline ? "Stopped" : (mode == .permission ? "Waiting for permission" : "Stopped with an error"))
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                Spacer()
            }
            .padding(.horizontal, 24)
            .frame(height: 40)
            .overlay(alignment: .bottom) { Rectangle().fill(NormalColor.line).frame(height: 1) }

            Spacer()

            VStack(spacing: 16) {
                NormalPictogram(kind: mode == .offline ? .plug : (mode == .permission ? .lock : .warn), color: NormalColor.dim)
                Text(mode == .offline ? "eqx isn't running" : (mode == .permission ? "eqx can't hear your Mac's audio yet" : "eqx stopped with an error"))
                    .font(NormalFont.big)
                    .foregroundStyle(NormalColor.text)
                Text(mode == .offline
                     ? "The audio engine is stopped, so sound goes straight to your output with no EQ or effects."
                     : (mode == .permission
                        ? "Allow eqx in System Settings › Privacy & Security › Screen & System Audio Recording. eqx only processes audio on this Mac and never records it."
                        : "The output device went away while eqx was using it. Sound is playing without EQ until eqx restarts."))
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.mid)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 520)

                HStack(spacing: 8) {
                    if mode == .offline {
                        NormalButton(title: "Start eqx", isOn: true, hasLed: true, ledOn: true) {
                            store.perform(.startDaemon)
                        }
                    } else if mode == .permission {
                        NormalButton(title: "Open System Settings", isOn: true) {
                            store.perform(.openPrivacySettings)
                        }
                        NormalButton(title: "Check again") {
                            store.refreshAll()
                        }
                    } else {
                        NormalButton(title: "Restart eqx", isOn: true) {
                            store.perform(.restartDaemon)
                        }
                        if let msg = store.engine.message, !msg.isEmpty {
                            NormalButton(title: "Copy error details") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(msg, forType: .string)
                                ui.showToast("Error details copied")
                            }
                        }
                    }
                }

                if mode == .error, let msg = store.engine.message, !msg.isEmpty {
                    Text(msg)
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: 520)
                }
            }
            .padding(.bottom, 40)

            Spacer()
        }
    }
}
