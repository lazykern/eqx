import AppKit
import SwiftUI

struct EqxRootView: View {
    @Bindable var store: EqxStore

    var body: some View {
        let style = UiPrefs.shared.uiStyle
        Group {
            switch style {
            case .te:
                TeRootView(store: store)
            case .native:
                NativeRootView(store: store)
            case .classic:
                StudioView(store: store)
            }
        }
        .onAppear { UiPrefs.shared.reload() }
        .onChange(of: UiPrefs.shared.uiStyle) { _, _ in
            NotificationCenter.default.post(name: .eqxUiStyleChanged, object: nil)
        }
    }
}

struct TeRootView: View {
    @Bindable var store: EqxStore
    @State private var ui = TeUiState()
    @AppStorage("page") private var pageRaw = Page.sound.rawValue
    @AppStorage("onboarded") private var onboarded = false
    @State private var windowWidth: CGFloat = 1120
    @State private var isFullScreen = false
    @State private var spaceKeyDown = false
    @State private var keyMonitor: Any? = nil
    @State private var presetAnchor = TeAnchorRef()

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
            TeColor.canvas.ignoresSafeArea()

            VStack(spacing: 0) {
                topBar
                Rectangle().fill(TeColor.line).frame(height: 1)

                masterBar
                Rectangle().fill(TeColor.line).frame(height: 1)

                if !engineReady && page != .settings {
                    TeEngineScreen(store: store, ui: ui)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    if manageOpen, let kind = ui.manageKind {
                        TePresetsManagePage(store: store, ui: ui, kind: kind, onClose: { ui.manageKind = nil })
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        switch page {
                        case .sound:
                            TeSoundPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .effects:
                            TeEffectsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .headphones:
                            TeHeadphonesPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .apps:
                            TeAppsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        case .settings:
                            TeSettingsPage(store: store, ui: ui, narrow: narrow, wide: wide)
                        }
                    }

                    if showStrip {
                        Rectangle().fill(TeColor.line).frame(height: 1)
                        bottomStrip
                    }
                }
            }

            if let toast = ui.toastText {
                VStack {
                    Spacer()
                    HStack(spacing: 12) {
                        Text(toast)
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.text)
                        if let undoAct = ui.toastUndoAction {
                            TeButton(title: "Undo", small: true) {
                                undoAct()
                                ui.dismissToast()
                            }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(TeColor.canvas)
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
                TeOverlayHost(store: store, ui: ui, overlay: ov, onClose: { ui.overlay = nil })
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
            if !onboarded {
                onboarded = true
                ui.overlay = .setup
            }
            installKeyMonitor()
        }
        .onDisappear { removeKeyMonitor() }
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
        .onReceive(NotificationCenter.default.publisher(for: .eqxImportPreset)) { _ in
            openImportPresetPicker()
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
                ui.showToast(fb.teMessage, undo: fb.canUndo ? { store.undo() } : nil)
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
                .font(TeFont.big)
                .foregroundStyle(TeColor.text)
                .padding(.trailing, 14)

            ForEach(Page.allCases) { p in
                let isSel = page == p
                Button {
                    setPage(p)
                } label: {
                    HStack(spacing: 8) {
                        TePictogram(kind: tabIcon(p), color: isSel ? TeColor.text : TeColor.dim)
                        if !narrow {
                            Text(p == .headphones ? "Headphones" : p.short)
                                .font(TeFont.body)
                                .foregroundStyle(isSel ? TeColor.text : TeColor.dim)
                                .lineLimit(1)
                        }
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 44)
                    .fixedSize(horizontal: true, vertical: false)
                    .overlay(alignment: .bottom) {
                        Rectangle()
                            .fill(isSel ? TeColor.text : Color.clear)
                            .frame(height: 2)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .fixedSize(horizontal: true, vertical: false)
                .help("\(p == .headphones ? "Headphones" : p.short) (⌘\(tabShortcutNumber(p)))")
            }

            Spacer(minLength: 8)

            if store.callsBypass && engineReady, let note = StatusNotice.callsNote(store.calls) {
                Button { setPage(.apps) } label: {
                    HStack(spacing: 8) {
                        TePictogram(kind: .phone, color: TeColor.mid)
                        TeMarquee(text: note, font: TeFont.body, color: TeColor.mid)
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
        .padding(.trailing, inset)
        .frame(height: 44)
        .background(WindowDragArea())
    }

    @ViewBuilder
    private var topPowerControl: some View {
        if !store.connected {
            statusActionButton(label: "Not running", color: TeColor.mid, borderColor: TeColor.mid, help: "Click to start eqx") {
                store.perform(.startDaemon)
            }
        } else if store.engine.state == .no_permission {
            statusActionButton(label: "No access", color: TeColor.amber, borderColor: TeColor.amber, help: "eqx can't hear audio yet. Click to open System Settings.") {
                store.perform(.openPrivacySettings)
            }
        } else if store.engine.state == .error {
            statusActionButton(label: "Error", color: TeColor.error, borderColor: TeColor.error, help: "The audio engine stopped. Click to retry.") {
                store.perform(.restartDaemon)
            }
        } else if store.deviceBypass {
            TeDropdownButton(
                title: "eqx is off for \(store.currentOutputName). Sound plays unprocessed.",
                items: {
                    [
                        TeDropdownItem(label: "Process this output", value: "process"),
                        TeDropdownItem(label: "Open Headphones", value: "phones"),
                    ]
                },
                width: 132,
                menuWidth: 280,
                helpText: "eqx is off for \(store.currentOutputName). Click for options."
            ) { val in
                if val == "process" {
                    let uid = store.currentOutputUid
                    if !uid.isEmpty {
                        store.setDeviceOff(uid: uid, off: false)
                        ui.showToast("Processing \(store.currentOutputName)")
                    }
                } else {
                    setPage(.headphones)
                }
            } label: {
                HStack(spacing: 7) {
                    TeLed(on: false)
                    TePictogram(kind: .power, color: TeColor.mid)
                    Text("Off here")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.mid)
                    Spacer()
                }
            }
        } else {
            let on = !store.settings.bypass
            Button {
                store.toggleEnabled()
            } label: {
                HStack(spacing: 7) {
                    TeLed(on: on)
                    TePictogram(kind: .power, color: on ? TeColor.text : TeColor.mid)
                    Text(on ? "eqx on" : "eqx off")
                        .font(TeFont.body)
                        .foregroundStyle(on ? TeColor.text : TeColor.mid)
                    Spacer()
                }
                .padding(.horizontal, 10)
                .frame(width: 132, height: 26)
                .overlay(Rectangle().strokeBorder(on ? TeColor.text : TeColor.faint, lineWidth: 1))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Turn eqx on or off")
        }
    }

    private func statusActionButton(label: String, color: Color, borderColor: Color, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 7) {
                TeLed(on: true, color: color)
                TePictogram(kind: .power, color: color)
                Text(label)
                    .font(TeFont.body)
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

    private func tabIcon(_ p: Page) -> TeIconKind {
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
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .fixedSize(horizontal: true, vertical: false)

                        Spacer(minLength: 4)

                        miniStepBtn("Save…", disabled: off) {
                            ui.overlay = .save(kind)
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Save the current \(fxMode ? "effects" : "EQ") as a new \(fxMode ? "effect" : "EQ") preset (⌘S)")

                        miniStepBtn("‹", disabled: off || store.presetsList(for: kind).isEmpty) {
                            if let next = store.nextPresetName(delta: -1, kind: kind) {
                                ui.requestLoadPreset(next, kind: kind, store: store)
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Previous \(fxMode ? "effect" : "EQ") preset")

                        miniStepBtn("›", disabled: off || store.presetsList(for: kind).isEmpty) {
                            if let next = store.nextPresetName(delta: 1, kind: kind) {
                                ui.requestLoadPreset(next, kind: kind, store: store)
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .help("Next \(fxMode ? "effect" : "EQ") preset")
                    }

                    Button {
                        guard !off else { return }
                        openPresetDropdown(kind: kind)
                    } label: {
                        HStack(spacing: 8) {
                            TeMarquee(text: off ? "None" : activeLabel, font: TeFont.big, color: off ? TeColor.dim : TeColor.text)
                            if !fxMode && !off {
                                Text(store.eqType.label)
                                    .font(TeFont.body)
                                    .foregroundStyle(TeColor.mid)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                                    .fixedSize()
                            }
                            TePictogram(kind: .caret, color: TeColor.dim)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(off)
                    .background(TeWindowRectReader(anchor: presetAnchor))
                } else {
                    Text("Active sound")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .fixedSize(horizontal: true, vertical: false)

                    HStack(spacing: 8) {
                        Button { setPage(.sound) } label: {
                            HStack(spacing: 5) {
                                Text("EQ")
                                    .font(TeFont.body)
                                    .foregroundStyle(TeColor.dim)
                                TeMarquee(text: off ? "None" : store.eqPresetLabel, font: TeFont.body, color: off ? TeColor.dim : TeColor.text)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help("Open EQ")

                        Text("·")
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.faint)

                        Button { setPage(.effects) } label: {
                            HStack(spacing: 5) {
                                Text("FX")
                                    .font(TeFont.body)
                                    .foregroundStyle(TeColor.dim)
                                TeMarquee(text: off ? "None" : store.fxPresetLabel, font: TeFont.body, color: off ? TeColor.dim : TeColor.text)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help("Open Effects")
                    }
                    .frame(height: 22)
                }
            }
            .padding(.horizontal, 14)
            .frame(minWidth: narrow ? 210 : 250, maxWidth: .infinity, alignment: .leading)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(TeColor.line).frame(width: 1) }

            // Output field (flex ~1.0)
            Button {
                setPage(.headphones)
            } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        Text("Output")
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.dim)
                            .fixedSize(horizontal: true, vertical: false)
                        Spacer(minLength: 4)
                        HStack(spacing: 6) {
                            TeLed(on: !off && !store.deviceBypass && (corr?.enabled ?? false))
                            if !narrow {
                                Text(store.deviceBypass ? "Not processed" : (corr != nil ? (corr!.enabled ? "Corrected" : "Correction off") : "No correction"))
                                    .font(TeFont.body)
                                    .foregroundStyle(TeColor.mid)
                                    .lineLimit(1)
                            }
                        }
                    }
                    TeMarquee(text: store.currentOutputName, font: TeFont.body, color: TeColor.text)
                }
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .frame(width: narrow ? 140 : (wide ? 260 : 185))
            .overlay(alignment: .trailing) { Rectangle().fill(TeColor.line).frame(width: 1) }
            .help("Change output or correction")

            // Preamp field
            let eqOff = off || store.settings.eq_bypass
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("Preamp")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                    Spacer()
                    Button {
                        store.mutate { s in s.auto_preamp.toggle() }
                    } label: {
                        HStack(spacing: 5) {
                            TeLed(on: !eqOff && store.settings.auto_preamp)
                            Text("Auto")
                                .font(TeFont.body)
                                .foregroundStyle(eqOff ? TeColor.dim : TeColor.text)
                        }
                        .padding(.horizontal, 6)
                        .frame(height: 18)
                        .overlay(Rectangle().strokeBorder(store.settings.auto_preamp && !eqOff ? TeColor.text : TeColor.faint, lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                    .disabled(eqOff)
                }
                HStack(spacing: 8) {
                    TeTrackSlider(
                        fraction: (store.displayedPreampDb + 24.0) / 30.0,
                        disabled: eqOff,
                        width: narrow ? 44 : 68,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let snapped = ((t * 30.0 - 24.0) * 2.0).rounded() / 2.0
                            store.mutate({ $0.auto_preamp = false; $0.preamp_db = snapped }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.auto_preamp = true; $0.preamp_db = 0.0 }, recordUndo: false)
                        }
                    )
                    Text(eqOff ? "–" : TeFormat.db(store.displayedPreampDb))
                        .font(TeFont.body)
                        .foregroundStyle(eqOff ? TeColor.dim : TeColor.param(.orange))
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 14)
            .frame(width: narrow ? 136 : 168)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(TeColor.line).frame(width: 1) }

            // Balance field
            VStack(alignment: .leading, spacing: 4) {
                Text("Balance")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                HStack(spacing: 8) {
                    TeTrackSlider(
                        fraction: (store.settings.balance + 1.0) * 0.5,
                        centered: true,
                        disabled: off,
                        width: narrow ? 44 : 64,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let pct = ((t * 2.0 - 1.0) * 50.0).rounded() / 50.0
                            store.mutate({ $0.balance = abs(pct) < 0.02 ? 0.0 : pct }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.balance = 0.0 }, recordUndo: false)
                        }
                    )
                    Text(off ? "–" : TeFormat.balance(store.settings.balance, compact: true))
                        .font(TeFont.body)
                        .foregroundStyle(off ? TeColor.dim : TeColor.text)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 14)
            .frame(width: narrow ? 118 : 144)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(TeColor.line).frame(width: 1) }

            // Limiter ceiling field
            VStack(alignment: .leading, spacing: 4) {
                Text(narrow ? "Ceiling" : "Limiter ceiling")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                    .lineLimit(1)
                HStack(spacing: 8) {
                    TeTrackSlider(
                        fraction: (store.settings.limiter_ceiling_db + 12.0) / 12.0,
                        disabled: off,
                        width: narrow ? 44 : 66,
                        onBeginUndo: { store.beginUndoGroup() },
                        onChangeFraction: { t in
                            let v = ((t * 12.0 - 12.0) * 10.0).rounded() / 10.0
                            store.mutate({ $0.limiter_ceiling_db = min(max(v, -12.0), 0.0) }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ $0.limiter_ceiling_db = -0.3 }, recordUndo: false)
                        }
                    )
                    Text(off ? "–" : TeFormat.db(store.settings.limiter_ceiling_db))
                        .font(TeFont.body)
                        .foregroundStyle(off ? TeColor.dim : TeColor.text)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 14)
            .frame(width: narrow ? 132 : 162)
            .frame(maxHeight: .infinity)
            .overlay(alignment: .trailing) { Rectangle().fill(TeColor.line).frame(width: 1) }

            // Output level meters
            VStack(alignment: .leading, spacing: 4) {
                Text(narrow ? "Level" : "Output level")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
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
                .font(TeFont.body)
                .foregroundStyle(disabled ? TeColor.dim : TeColor.text)
                .padding(.horizontal, 6)
                .frame(height: 18)
                .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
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
                .font(TeFont.body)
                .foregroundStyle(TeColor.dim)
                .frame(width: 8, alignment: .leading)
            HStack(spacing: 1) {
                ForEach(0..<20, id: \.self) { i in
                    Rectangle()
                        .fill(i < lit ? (i >= 17 ? TeColor.over : TeColor.text) : TeColor.line)
                        .frame(maxWidth: .infinity)
                        .frame(height: 7)
                }
            }
            Button(action: clear) {
                TeLed(
                    on: clipped && !off,
                    color: TeColor.over,
                    offFill: Color(hex: 0x33271A),
                    offStroke: Color(hex: 0x5A4426)
                )
            }
            .buttonStyle(.plain)
            .help("Clipped. Click to reset.")
        }
    }

    private func openPresetDropdown(kind: PresetKind) {
        let cur = store.currentPresetName(for: kind)
        var items: [TeDropdownItem] = []
        for group in store.presetLoadGroups(for: kind) {
            items.append(.group(group.id))
            items.append(contentsOf: group.names.map {
                TeDropdownItem(label: $0, value: $0, note: store.presetLoadNote($0, kind: kind) ?? store.presetNote($0, kind: kind), isSelected: $0 == cur)
            })
        }
        items.append(.group(""))
        if kind == .eq {
            items.append(TeDropdownItem(label: store.resetActiveEqLabel, value: ":reset"))
        }
        items.append(TeDropdownItem(label: kind == .fx ? "Manage effect presets…" : "Manage EQ presets…", value: ":manage"))

        let (rect, win) = presetAnchor.screenRect()
        TeDropdownCoordinator.shared.show(
            anchorRectInScreen: rect,
            hostWindow: win,
            title: kind == .fx ? "Effect presets" : "EQ presets",
            items: items,
            width: 300
        ) { value in
            if value == ":manage" {
                ui.manageKind = kind
            } else if value == ":reset" {
                store.resetActiveEq()
            } else {
                ui.requestLoadPreset(value, kind: kind, store: store)
            }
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
                .font(TeFont.body)
                .foregroundStyle(store.comparing ? TeColor.text : TeColor.dim)

            TeButton(title: "A", isOn: activeA, hasLed: true, ledOn: activeA, width: 48) {
                store.startComparing(slotB: false)
            }
            TeButton(title: "B", isOn: activeB, hasLed: true, ledOn: activeB, width: 48) {
                store.startComparing(slotB: true)
            }

            TeButton(title: narrow ? "Match" : "Match loudness", isOn: store.levelMatch, hasLed: true, ledOn: store.levelMatch, width: narrow ? 96 : 146,
                     helpText: "Plays A and B at the same loudness so the louder one doesn't win") {
                store.setLevelMatch(!store.levelMatch)
            }

            if store.comparing {
                TeButton(title: "Copy \(slot)→\(other)") {
                    store.copyCurrentToOtherSlot()
                    ui.showToast("Copied \(slot) to \(other)")
                }
                .fixedSize(horizontal: true, vertical: false)

                TeButton(title: "Keep A") {
                    store.stopComparing(keepB: false)
                    ui.showToast("Kept A")
                }
                .fixedSize(horizontal: true, vertical: false)

                TeButton(title: "Keep B") {
                    store.stopComparing(keepB: true)
                    ui.showToast("Kept B")
                }
                .fixedSize(horizontal: true, vertical: false)
            }

            Spacer(minLength: 8)

            if !store.comparing && page == .sound {
                TeButton(title: store.resetActiveEqLabel, width: 190) {
                    store.resetActiveEq()
                    ui.showToast("\(store.eqType.label) reset. ⌘Z undoes it.")
                }
            }

            Text("Hold for original")
                .font(TeFont.body)
                .foregroundStyle(!engineReady || store.settings.bypass ? TeColor.dim : (store.holdBypass ? TeColor.canvas : TeColor.text))
                .frame(width: 156, height: 26)
                .background(store.holdBypass ? TeColor.text : Color.clear)
                .overlay(Rectangle().strokeBorder(store.holdBypass ? TeColor.text : TeColor.faint, lineWidth: 1))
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
                if ui.overlay != nil { ui.overlay = nil; return nil }
                if ui.manageKind != nil { ui.manageKind = nil; return nil }
                if ui.hpFindView { ui.hpFindView = false; return nil }
                return ev
            }
            if typing {
                return ev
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
            if cmd && shift && ev.keyCode == 51 && ui.overlay == nil && ui.manageKind == nil { // ⇧⌘⌫ Reset active EQ or effects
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
            if ev.keyCode == 49 && !cmd && ui.overlay == nil { // Space hold-for-original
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
        p.allowedContentTypes = [.plainText]
        p.allowsMultipleSelection = false
        p.message = "Choose an EqualizerAPO or ParametricEQ.txt file"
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

struct TeEngineScreen: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState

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
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.text)
                Text(mode == .offline ? "Stopped" : (mode == .permission ? "Waiting for permission" : "Stopped with an error"))
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                Spacer()
            }
            .padding(.horizontal, 24)
            .frame(height: 40)
            .overlay(alignment: .bottom) { Rectangle().fill(TeColor.line).frame(height: 1) }

            Spacer()

            VStack(spacing: 16) {
                TePictogram(kind: mode == .offline ? .plug : (mode == .permission ? .lock : .warn), color: TeColor.dim)
                Text(mode == .offline ? "eqx isn't running" : (mode == .permission ? "eqx can't hear your Mac's audio yet" : "eqx stopped with an error"))
                    .font(TeFont.big)
                    .foregroundStyle(TeColor.text)
                Text(mode == .offline
                     ? "The audio engine is stopped, so sound goes straight to your output with no EQ or effects."
                     : (mode == .permission
                        ? "Allow eqx in System Settings › Privacy & Security › Screen & System Audio Recording. eqx only processes audio on this Mac and never records it."
                        : "The output device went away while eqx was using it. Sound is playing without EQ until eqx restarts."))
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 520)

                HStack(spacing: 8) {
                    if mode == .offline {
                        TeButton(title: "Start eqx", isOn: true, hasLed: true, ledOn: true) {
                            store.perform(.startDaemon)
                        }
                    } else if mode == .permission {
                        TeButton(title: "Open System Settings", isOn: true) {
                            store.perform(.openPrivacySettings)
                        }
                        TeButton(title: "Check again") {
                            store.refreshAll()
                        }
                    } else {
                        TeButton(title: "Restart eqx", isOn: true) {
                            store.perform(.restartDaemon)
                        }
                        if let msg = store.engine.message, !msg.isEmpty {
                            TeButton(title: "Copy error details") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(msg, forType: .string)
                                ui.showToast("Error details copied")
                            }
                        }
                    }
                }

                if mode == .error, let msg = store.engine.message, !msg.isEmpty {
                    Text(msg)
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: 520)
                }
            }
            .padding(.bottom, 40)

            Spacer()
        }
    }
}
