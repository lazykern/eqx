import AppKit
import SwiftUI

// MARK: - Presets Manager Page

struct NormalPresetsManagePage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var kind: PresetKind
    var onClose: () -> Void

    @State private var focusedRowId: String? = nil
    @State private var keyMonitor: Any? = nil
    @State private var filterText = ""

    var body: some View {
        let fx = kind == .fx
        let cur = store.currentPresetName(for: kind)
        let fq = filterText.trimmingCharacters(in: .whitespaces).lowercased()
        let matchesFilter: (String) -> Bool = { fq.isEmpty || $0.lowercased().contains(fq) }
        let menubar = store.menubarPresets(for: kind).filter(matchesFilter)
        let own = store.userPresetsList(for: kind).filter(matchesFilter)
        let builtIn = store.builtinPresetsList(for: kind).filter(matchesFilter)
        let _ = store.pinRevision

        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Text(fx ? "Effect presets" : "EQ presets")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text(fx
                     ? "An effect preset sets the effects chain. Loading one never changes the EQ."
                     : "An EQ preset sets one EQ type and its bands. Loading one plays that type. The other types keep their settings.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid).lineLimit(1)
                Spacer()
                HStack(spacing: 6) {
                    NormalPictogram(kind: .search, color: NormalColor.dim)
                    TextField("Filter presets…", text: $filterText)
                        .textFieldStyle(.plain)
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.text)
                }
                .padding(.horizontal, 8)
                .frame(width: 170, height: 26)
                .background(NormalColor.canvas)
                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                NormalButton(title: "Import…") {
                    NotificationCenter.default.post(name: .eqxImportPreset, object: nil)
                }
                NormalButton(title: "From clipboard") {
                    NotificationCenter.default.post(name: .eqxImportClipboard, object: nil)
                }
                NormalButton(title: "Export…") {
                    NotificationCenter.default.post(name: fx ? .eqxExportFx : .eqxExportEq, object: nil)
                }
                NormalButton(title: "+ Save current as…") {
                    ui.overlay = .save(kind)
                }
                NormalButton(title: "Done", action: onClose)
            }
            .padding(.horizontal, 24)
            .frame(height: 40)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    VStack(alignment: .leading, spacing: 4) {
                        NormalSectionHeader("In the menu bar")
                        if menubar.isEmpty {
                            Text("Presets you show in the menu bar appear here. Drag to change their order.")
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.dim)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 12)
                                .overlay(
                                    Rectangle().strokeBorder(NormalColor.faint, style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
                                )
                        } else {
                            reorderableSection(
                                scope: "mb",
                                names: menubar,
                                cur: cur,
                                allowDelete: false
                            ) { from, to in
                                store.moveMenubarPreset(kind: kind, from: from, to: to)
                            }
                        }
                    }

                    HStack(alignment: .top, spacing: 40) {
                        VStack(alignment: .leading, spacing: 2) {
                            NormalSectionHeader(fx ? "Your effect presets" : "Your EQ presets")
                            if own.isEmpty {
                                Text("None yet. Save the current \(fx ? "effects" : "EQ") to make one.")
                                    .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                    .padding(10)
                            } else {
                                reorderableSection(
                                    scope: "own",
                                    names: own,
                                    cur: cur,
                                    allowDelete: true
                                ) { from, to in
                                    store.moveUserPreset(kind: kind, from: from, to: to)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .topLeading)

                        VStack(alignment: .leading, spacing: 2) {
                            NormalSectionHeader("Built in")
                            ForEach(builtIn, id: \.self) { name in
                                presetRow(name, isOwn: false, isPlaying: cur == name, showGrip: false, scope: "bi")
                            }
                            Text("Built-in presets can be shown in the menu bar but not deleted.")
                                .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                .padding(10)
                        }
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 18)
            }
        }
        .onAppear { installKeyboardReorderMonitor() }
        .onDisappear {
            if let m = keyMonitor { NSEvent.removeMonitor(m); keyMonitor = nil }
        }
    }

    @ViewBuilder
    private func reorderableSection(
        scope: String,
        names: [String],
        cur: String?,
        allowDelete: Bool,
        onMove: @escaping (Int, Int) -> Void
    ) -> some View {
        NormalReorderablePresetList(
            names: names,
            onMove: { from, to in
                onMove(from, to)
                announceMove(name: names[from], toIndex: to, total: names.count)
            }
        ) { name, isDragging in
            presetRow(name, isOwn: allowDelete, isPlaying: cur == name, showGrip: true, scope: scope, isDragging: isDragging)
        }
    }

    private func presetRow(
        _ name: String,
        isOwn: Bool,
        isPlaying: Bool,
        showGrip: Bool,
        scope: String,
        isDragging: Bool = false
    ) -> some View {
        let inMb = store.isInMenubar(name, kind: kind)
        let rowKey = "\(scope)|\(name)"
        let isFocused = focusedRowId == rowKey
        return HStack(spacing: 12) {
            if showGrip {
                Button {
                    focusedRowId = rowKey
                } label: {
                    NormalPictogram(kind: .grip, color: isDragging || isFocused ? NormalColor.text : NormalColor.dim)
                        .frame(width: 20, height: 22)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Drag or press Option+Up/Down to reorder \(name)")
                .accessibilityLabel("Reorder \(name). Press Option+Up or Option+Down.")
            }

            Circle().fill(isPlaying ? NormalColor.text : Color.clear).frame(width: 7, height: 7)

            Button {
                focusedRowId = rowKey
                ui.requestLoadPreset(name, kind: kind, store: store) {
                    onClose()
                    ui.showToast("\(kind == .fx ? "Effects" : "EQ"): \(name) loaded")
                }
            } label: {
                HStack(spacing: 10) {
                    NormalMarquee(text: name, font: NormalFont.body, color: isPlaying ? NormalColor.text : NormalColor.mid)
                    if isPlaying {
                        Text("Playing").font(NormalFont.body).foregroundStyle(NormalColor.dim)
                    }
                    Spacer()
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .frame(maxWidth: .infinity)

            Text(store.presetLoadNote(name, kind: kind) ?? store.presetNote(name, kind: kind))
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.mid)
                .frame(width: 110, alignment: .trailing)

            NormalButton(title: inMb ? "In menu bar" : "Show in menu bar", isOn: inMb, small: true, width: 132) {
                store.toggleMenubarPreset(name, kind: kind)
                ui.showToast(inMb ? "\(name) removed from the menu bar" : "\(name) added to the menu bar")
            }

            if isOwn {
                NormalButton(title: "Delete", small: true) {
                    ui.overlay = .delete(name, kind)
                }
            } else if scope != "mb" {
                Color.clear.frame(width: 58, height: 1)
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 34)
        .background(isDragging ? Color(hex: 0x0C0C0E) : (isPlaying ? NormalColor.sel : NormalColor.canvas))
        .overlay(
            isDragging ? Rectangle().strokeBorder(NormalColor.text, lineWidth: 1)
                : (isFocused ? Rectangle().strokeBorder(NormalColor.dim, lineWidth: 1) : nil)
        )
        .onTapGesture {
            if showGrip { focusedRowId = rowKey }
        }
    }

    private func installKeyboardReorderMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            if NSApp.keyWindow?.firstResponder is NSTextView { return ev }
            guard let key = focusedRowId else { return ev }
            let parts = key.split(separator: "|", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { return ev }
            let scope = parts[0], name = parts[1]
            let delta: Int?
            switch ev.keyCode {
            case 126: delta = -1 // Up
            case 125: delta = 1  // Down
            default: delta = nil
            }
            guard let delta else { return ev }
            let list = scope == "mb" ? store.menubarPresets(for: kind) : store.userPresetsList(for: kind)
            guard let idx = list.firstIndex(of: name) else { return ev }
            if ev.modifierFlags.contains(.option) {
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
            } else {
                let nextIdx = min(max(idx + delta, 0), list.count - 1)
                focusedRowId = "\(scope)|\(list[nextIdx])"
                return nil
            }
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

private struct NormalReorderablePresetList<Row: View>: View {
    var names: [String]
    var onMove: (Int, Int) -> Void
    @ViewBuilder var rowContent: (String, Bool) -> Row

    @State private var draggingName: String? = nil
    @State private var dragOffsetY: CGFloat = 0
    @State private var targetIndex: Int? = nil

    private let rowStride: CGFloat = 36

    var body: some View {
        let fromIdx = draggingName.flatMap { names.firstIndex(of: $0) }
        VStack(spacing: 2) {
            ForEach(Array(names.enumerated()), id: \.element) { idx, name in
                let isDragging = draggingName == name
                let visualOffset: CGFloat = {
                    if isDragging { return dragOffsetY }
                    guard let from = fromIdx, let to = targetIndex, from != to else { return 0 }
                    if from < to && idx > from && idx <= to { return -rowStride }
                    if from > to && idx >= to && idx < from { return rowStride }
                    return 0
                }()
                rowContent(name, isDragging)
                    .offset(y: visualOffset)
                    .zIndex(isDragging ? 2 : 0)
                    .gesture(
                        DragGesture(minimumDistance: 3)
                            .onChanged { val in
                                if draggingName == nil { draggingName = name }
                                dragOffsetY = val.translation.height
                                let raw = idx + Int((val.translation.height / rowStride).rounded())
                                targetIndex = min(max(raw, 0), max(0, names.count - 1))
                            }
                            .onEnded { _ in
                                let from = names.firstIndex(of: name) ?? idx
                                let to = targetIndex ?? from
                                draggingName = nil
                                dragOffsetY = 0
                                targetIndex = nil
                                if from != to {
                                    onMove(from, to)
                                }
                            }
                    )
            }
        }
    }
}

// MARK: - Modal Overlay Host

struct NormalOverlayHost: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var overlay: NormalOverlay
    var onClose: () -> Void

    var body: some View {
        VStack {
            switch overlay {
            case .save(let kind, let thenLoad):
                NormalSavePresetSheet(store: store, ui: ui, kind: kind, thenLoad: thenLoad, onClose: onClose)
                    .padding(.top, 44)
            case .unsavedPreset(let nextName, let kind):
                NormalUnsavedPresetSheet(store: store, ui: ui, nextName: nextName, kind: kind, onClose: onClose)
                    .padding(.top, 44)
            case .import:
                NormalImportPresetSheet(store: store, ui: ui, onClose: onClose)
                    .padding(.top, 44)
            case .delete(let name, let kind):
                NormalDeletePresetSheet(store: store, ui: ui, name: name, kind: kind, onClose: onClose)
                    .padding(.top, 44)
            case .setup:
                NormalSetupSheet(store: store, onClose: onClose)
                    .padding(.top, 44)
            case .about:
                NormalAboutSheet(onClose: onClose)
                    .padding(.top, 44)
            }
            Spacer()
        }
    }
}

// MARK: - Command Palette (⌘K)

struct NormalCommandPalette: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var onClose: () -> Void

    @State private var query = ""
    @State private var selectedIndex = 0
    @State private var scrollTick = 0
    @State private var monitor: Any? = nil
    @FocusState private var searchFocused: Bool

    private struct ActionItem: Identifiable {
        var id: String { "\(category)|\(label)" }
        var category: String
        var label: String
        var shortcut: String
        var matchMask: [Bool] = []
        var run: () -> Void
    }

    private func buildActions() -> [ActionItem] {
        var out: [ActionItem] = []
        let setPage: (Page) -> Void = { p in
            NotificationCenter.default.post(name: .eqxSelectPage, object: p)
            ui.manageKind = nil
        }

        for (i, p) in Page.allCases.enumerated() {
            out.append(ActionItem(category: "Go to", label: p == .headphones ? "Headphones" : p.short, shortcut: "⌘ \(i + 1)") { setPage(p) })
        }
        if store.connected {
            out.append(ActionItem(category: "EQ", label: "Change EQ type…", shortcut: "") {
                onClose()
                NotificationCenter.default.post(name: .eqxOpenTypePicker, object: nil)
            })
        }
        if store.eqType != .parametric {
            out.append(ActionItem(category: "EQ", label: "Copy to Parametric", shortcut: "") {
                setPage(.sound); store.copyToParametric()
            })
        }
        out.append(ActionItem(category: "Settings", label: store.settings.graphic_compensation ? "Stop matching graphic sliders exactly" : "Match graphic sliders exactly", shortcut: "") {
            store.setGraphicCompensation(!store.settings.graphic_compensation)
        })
        out.append(ActionItem(category: "eqx", label: store.settings.bypass ? "Turn eqx on" : "Turn eqx off", shortcut: "⌃ ⌥ ⌘ E") {
            store.toggleEnabled()
        })
        if !store.undoStack.isEmpty {
            out.append(ActionItem(category: "Edit", label: "Undo", shortcut: "⌘ Z") { store.undo() })
        }
        if !store.redoStack.isEmpty {
            out.append(ActionItem(category: "Edit", label: "Redo", shortcut: "⇧ ⌘ Z") { store.redo() })
        }
        out.append(ActionItem(category: "EQ", label: store.resetActiveEqLabel, shortcut: "⇧ ⌘ ⌫") {
            store.resetActiveEq()
            ui.showToast("\(store.eqType.label) reset. ⌘Z undoes it.")
        })
        out.append(ActionItem(category: "Equalizer", label: store.comparing ? "Switch A ↔ B" : "Start A/B compare", shortcut: "⌘ B") {
            store.toggleCompareSlot()
        })
        if store.comparing {
            let slot = store.compareIsB ? "B" : "A"
            let other = store.compareIsB ? "A" : "B"
            out.append(ActionItem(category: "Equalizer", label: "Stop A/B compare (keep \(slot))", shortcut: "⇧ ⌘ B") {
                store.stopComparing()
            })
            out.append(ActionItem(category: "Equalizer", label: "Copy \(slot) to \(other)", shortcut: "") { store.copyCurrentToOtherSlot() })
        }
        out.append(ActionItem(category: "Equalizer", label: store.levelMatch ? "Don't match loudness in A/B" : "Match loudness in A/B", shortcut: "") {
            store.setLevelMatch(!store.levelMatch)
        })
        for r in [6, 12, 24] {
            out.append(ActionItem(category: "Sound", label: "Graph range ±\(r) dB", shortcut: "") { ui.dbRange = Double(r) })
        }
        out.append(ActionItem(category: "Sound", label: store.settings.auto_preamp ? "Turn off auto preamp" : "Turn on auto preamp", shortcut: "") {
            store.mutate { $0.auto_preamp.toggle() }
        })
        out.append(ActionItem(category: "EQ preset", label: "Save EQ preset…", shortcut: "⌘ S") {
            ui.overlay = .save(.eq)
        })
        out.append(ActionItem(category: "Effect preset", label: "Save effect preset…", shortcut: "") {
            ui.overlay = .save(.fx)
        })
        out.append(ActionItem(category: "EQ", label: "Copy as ParametricEQ.txt", shortcut: "⇧ ⌘ C") {
            let n = store.copyParametricToClipboard()
            ui.showToast("Copied \(n) filters as ParametricEQ.txt")
        })
        out.append(ActionItem(category: "Preset", label: "Import preset from a file…", shortcut: "⌘ I") {
            NotificationCenter.default.post(name: .eqxImportPreset, object: nil)
        })
        out.append(ActionItem(category: "Preset", label: "Import preset from clipboard…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxImportClipboard, object: nil)
        })
        out.append(ActionItem(category: "Export", label: "Export EQ preset to a file…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxExportEq, object: nil)
        })
        out.append(ActionItem(category: "Export", label: "Export EQ as FIR impulse (.wav)…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxExportFir, object: nil)
        })
        out.append(ActionItem(category: "Export", label: "Export effects preset to a file…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxExportFx, object: nil)
        })
        if store.settings.correction != nil {
            out.append(ActionItem(category: "Export", label: "Export headphone correction…", shortcut: "") {
                NotificationCenter.default.post(name: .eqxExportCorrection, object: nil)
            })
        }
        out.append(ActionItem(category: "Backup", label: "Export configuration backup…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxExportBackup, object: nil)
        })
        out.append(ActionItem(category: "Backup", label: "Import configuration backup…", shortcut: "") {
            NotificationCenter.default.post(name: .eqxImportBackup, object: nil)
        })
        out.append(ActionItem(category: "EQ preset", label: "Manage EQ presets", shortcut: "") {
            setPage(.sound); ui.manageKind = .eq
        })
        out.append(ActionItem(category: "Effect preset", label: "Manage effect presets", shortcut: "") {
            setPage(.effects); ui.manageKind = .fx
        })

        for p in (store.userPresetsList(for: .eq) + store.builtinPresetsList(for: .eq)) {
            out.append(ActionItem(category: "EQ preset", label: "Load EQ preset \(p)", shortcut: "") {
                ui.requestLoadPreset(p, kind: .eq, store: store)
            })
            let inMb = store.isInMenubar(p, kind: .eq)
            out.append(ActionItem(
                category: "EQ preset",
                label: inMb ? "Remove EQ preset \(p) from the menu bar" : "Show EQ preset \(p) in the menu bar",
                shortcut: ""
            ) {
                store.toggleMenubarPreset(p, kind: .eq)
            })
        }
        for p in (store.userPresetsList(for: .fx) + store.builtinPresetsList(for: .fx)) {
            out.append(ActionItem(category: "Effect preset", label: "Load effect preset \(p)", shortcut: "") {
                ui.requestLoadPreset(p, kind: .fx, store: store)
            })
            let inMb = store.isInMenubar(p, kind: .fx)
            out.append(ActionItem(
                category: "Effect preset",
                label: inMb ? "Remove effect preset \(p) from the menu bar" : "Show effect preset \(p) in the menu bar",
                shortcut: ""
            ) {
                store.toggleMenubarPreset(p, kind: .fx)
            })
        }
        for (i, fx) in store.settings.effects.enumerated() {
            out.append(ActionItem(category: "Effect", label: "\(fx.isEnabled ? "Turn off" : "Turn on") \(fx.title.lowercased())", shortcut: "") {
                store.setEffectEnabled(at: i, on: !fx.isEnabled)
            })
        }
        let inChain = Set(store.settings.effects.map(\.kind))
        for k in EffectKind.builtins where !inChain.contains(k) {
            out.append(ActionItem(category: "Effect", label: "Add \(k.title.lowercased())", shortcut: "") { store.setEffect(k, on: true) })
        }
        for o in store.outputs {
            out.append(ActionItem(category: "Output", label: "Play through \(o.name)", shortcut: "") { store.setOutput(o.uid) })
        }
        let callKeys = Set(store.calls.map(\.key))
        for app in store.apps {
            if store.callsBypass && callKeys.contains(app.key) { continue }
            let muted = app.controlled && app.gain == 0
            out.append(ActionItem(category: "App", label: "\(muted ? "Unmute" : "Mute") \(app.label)", shortcut: "") { store.toggleAppMute(app) })
            if app.controlled || abs(app.gain - 1.0) > 0.01 {
                out.append(ActionItem(category: "App", label: "Reset \(app.label) to 100%", shortcut: "") { store.clearApp(key: app.key) })
            }
        }
        out.append(ActionItem(category: "eqx", label: "Open eqx in Terminal", shortcut: "") { store.openTerminalEditor() })
        return out
    }

    private func filtered() -> [ActionItem] {
        let all = buildActions()
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        if q.isEmpty { return all }
        return all.compactMap { item -> (Int, ActionItem)? in
            if let (sc, mask) = fuzzyScore(query: q, target: item.label) {
                if q.count < 3 || sc >= q.count * 2 {
                    var copy = item; copy.matchMask = mask
                    return (sc, copy)
                }
            }
            if let (sc, _) = fuzzyScore(query: q, target: "\(item.category) \(item.label)") {
                if q.count < 3 || sc >= q.count * 2 + 5 {
                    return (sc - 5, item)
                }
            }
            return nil
        }
        .sorted { $0.0 > $1.0 }
        .map(\.1)
    }

    private func fuzzyScore(query: String, target: String) -> (Int, [Bool])? {
        let qChars = Array(query)
        let tChars = Array(target.lowercased())
        var mask = Array(repeating: false, count: tChars.count)
        var qi = 0
        var score = 0
        var last = -2
        for (j, c) in tChars.enumerated() where qi < qChars.count && c == qChars[qi] {
            score += (j == last + 1 ? 3 : 1) + (j == 0 || tChars[j - 1] == " " ? 2 : 0)
            last = j
            mask[j] = true
            qi += 1
        }
        return qi == qChars.count ? (score, mask) : nil
    }

    var body: some View {
        let items = filtered()
        let bounded = Array(items.prefix(60))
        let clampedSel = min(selectedIndex, max(0, bounded.count - 1))

        VStack(spacing: 0) {
            HStack(spacing: 12) {
                NormalPictogram(kind: .search, color: NormalColor.dim)
                TextField("Search every action", text: $query)
                    .textFieldStyle(.plain)
                    .font(NormalFont.big)
                    .foregroundStyle(NormalColor.text)
                    .focused($searchFocused)
                NormalKeycap(symbol: "Esc")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        if bounded.isEmpty {
                            HStack {
                                Text("Nothing matches.")
                                    .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                Spacer()
                            }
                            .padding(.horizontal, 10)
                            .frame(height: 28)
                        } else {
                            ForEach(Array(bounded.enumerated()), id: \.offset) { idx, item in
                                let sel = idx == clampedSel
                                Button {
                                    onClose()
                                    item.run()
                                } label: {
                                    HStack(spacing: 14) {
                                        Text(item.category)
                                            .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                            .frame(width: 90, alignment: .leading)
                                        highlightedLabel(item.label, mask: item.matchMask, selected: sel)
                                        Spacer()
                                        if !item.shortcut.isEmpty {
                                            HStack(spacing: 3) {
                                                ForEach(item.shortcut.split(separator: " ").map(String.init), id: \.self) { k in
                                                    NormalKeycap(symbol: k)
                                                }
                                            }
                                        }
                                    }
                                    .padding(.horizontal, 10)
                                    .frame(height: 28)
                                    .background(sel ? Color(hex: 0x202024) : Color.clear)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .onHover { inside in if inside { selectedIndex = idx } }
                                .id(idx)
                            }
                        }
                    }
                    .padding(6)
                }
                .frame(maxHeight: 364)
                .onChange(of: scrollTick) { _, _ in proxy.scrollTo(clampedSel) }
            }

            Rectangle().fill(NormalColor.line).frame(height: 1)
            HStack(spacing: 18) {
                Text("↑ ↓ to move").font(NormalFont.body).foregroundStyle(NormalColor.dim)
                Text("↵ to run").font(NormalFont.body).foregroundStyle(NormalColor.dim)
                Spacer()
                Text("\(items.count) actions").font(NormalFont.body).foregroundStyle(NormalColor.dim)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
        .frame(width: 620)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x34343A), lineWidth: 1))
        .onChange(of: query) { _, _ in selectedIndex = 0; scrollTick &+= 1 }
        .onAppear {
            searchFocused = true
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
                if ev.keyCode == 125 { // Down
                    selectedIndex = min(max(0, bounded.count - 1), selectedIndex + 1)
                    scrollTick &+= 1
                    return nil
                }
                if ev.keyCode == 126 { // Up
                    selectedIndex = max(0, selectedIndex - 1)
                    scrollTick &+= 1
                    return nil
                }
                if ev.keyCode == 36 || ev.keyCode == 76 { // Return
                    if clampedSel < bounded.count {
                        let chosen = bounded[clampedSel]
                        onClose()
                        chosen.run()
                    }
                    return nil
                }
                if ev.keyCode == 53 { // Esc
                    onClose()
                    return nil
                }
                return ev
            }
        }
        .onDisappear {
            if let m = monitor { NSEvent.removeMonitor(m); monitor = nil }
        }
    }

    private func highlightedLabel(_ text: String, mask: [Bool], selected: Bool) -> some View {
        let chars = Array(text)
        var attr = AttributedString()
        for (i, ch) in chars.enumerated() {
            var seg = AttributedString(String(ch))
            let hit = i < mask.count && mask[i]
            seg.foregroundColor = hit ? NormalColor.text : (selected ? NormalColor.text : NormalColor.mid)
            if hit { seg.underlineStyle = .single }
            attr.append(seg)
        }
        return Text(attr).font(NormalFont.body).lineLimit(1)
    }
}

// MARK: - Save Preset Sheet (⌘S)

struct NormalSavePresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var kind: PresetKind
    var thenLoad: String? = nil
    var onClose: () -> Void

    @State private var name = ""
    @FocusState private var nameFocused: Bool

    private var summary: String {
        if kind == .fx {
            let n = store.settings.effects.count
            return n > 0
                ? "Saves these \(n) effect\(n == 1 ? "" : "s") in order, with their settings. The EQ and headphone correction aren't included."
                : "Saves an empty effects chain. The EQ and headphone correction aren't included."
        }
        return "Saves the \(store.eqType.label) EQ and its preamp. Effects and headphone correction aren't included."
    }

    var body: some View {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        let list = store.presetsList(for: kind)
        let collision = !trimmed.isEmpty && list.contains(trimmed)
        let collisionOwn = collision && store.isUserPreset(trimmed, kind: kind)

        VStack(alignment: .leading, spacing: 0) {
            Text("Save \(kind == .fx ? "effect" : "EQ") preset")
                .font(NormalFont.big).foregroundStyle(NormalColor.text)
            Text(summary)
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                .padding(.top, 6)

            Text("Name").font(NormalFont.body).foregroundStyle(NormalColor.dim).padding(.top, 14)

            TextField("", text: $name)
                .textFieldStyle(.plain)
                .font(NormalFont.big)
                .foregroundStyle(NormalColor.text)
                .focused($nameFocused)
                .padding(.horizontal, 10)
                .frame(height: 40)
                .background(NormalColor.canvas)
                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                .padding(.top, 4)
                .onSubmit {
                    if !trimmed.isEmpty && !collision { save(trimmed) }
                }

            if collision {
                Text(collisionOwn
                     ? "You already have an \(kind == .fx ? "effect" : "EQ") preset called \(trimmed). Replace it, or keep both?"
                     : "\(trimmed) is a built-in \(kind == .fx ? "effect" : "EQ") preset and can't be replaced. Keep both?")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                    .padding(.top, 12)
            }

            HStack(spacing: 10) {
                Spacer()
                NormalButton(title: "Cancel", action: onClose)
                if collision {
                    if collisionOwn {
                        NormalButton(title: "Replace") { save(trimmed) }
                    }
                    NormalButton(title: "Keep both", isOn: true) {
                        save(store.uniquePresetName(base: trimmed, kind: kind))
                    }
                } else {
                    NormalButton(title: "Save", isOn: true, disabled: trimmed.isEmpty) {
                        save(trimmed)
                    }
                }
            }
            .padding(.top, 16)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 480)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
        .onAppear {
            let root = store.currentPresetName(for: kind) ?? "My preset"
            name = store.uniquePresetName(base: root, kind: kind)
            nameFocused = true
        }
    }

    private func save(_ finalName: String) {
        store.savePreset(finalName, kind: kind)
        onClose()
        if let thenLoad {
            store.loadPreset(thenLoad, kind: kind)
            ui.manageKind = nil
            ui.showToast("Saved \(finalName) and loaded \(thenLoad)")
        } else {
            ui.showToast("\(kind == .fx ? "Effect" : "EQ") preset \(finalName) saved")
        }
    }
}

struct NormalUnsavedPresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var nextName: String
    var kind: PresetKind
    var onClose: () -> Void

    private var currentName: String {
        (kind == .fx ? store.fxPreset : store.eqPreset) ?? "current preset"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Unsaved changes to \(currentName)")
                .font(NormalFont.big).foregroundStyle(NormalColor.text)
            Text("You modified \"\(currentName)\". Switching to \"\(nextName)\" will discard your changes unless you save them first.")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                .padding(.top, 8)

            HStack(spacing: 10) {
                Spacer()
                NormalButton(title: "Cancel", action: onClose)
                NormalButton(title: "Save first…") {
                    ui.overlay = .save(kind, thenLoad: nextName)
                }
                NormalButton(title: "Discard & switch", isOn: true) {
                    store.loadPreset(nextName, kind: kind)
                    ui.manageKind = nil
                    onClose()
                }
            }
            .padding(.top, 18)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 480)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
    }
}

// MARK: - Import EQ Preset Sheet (⌘I)

struct NormalImportPresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var onClose: () -> Void

    @State private var name = ""
    @FocusState private var nameFocused: Bool

    var body: some View {
        let preview = ui.importPreview
        let kind = preview?.kind ?? .eq
        let isFx = kind == .fx
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        let list = store.presetsList(for: kind)
        let collision = !trimmed.isEmpty && list.contains(trimmed)
        let collisionOwn = collision && store.isUserPreset(trimmed, kind: kind)

        VStack(alignment: .leading, spacing: 0) {
            Text(isFx ? "Import effect preset" : "Import EQ preset").font(NormalFont.big).foregroundStyle(NormalColor.text)

            if let preview {
                Text(isFx
                     ? "\(preview.fileName). Creates an effect preset from an eqx JSON export."
                     : "\(preview.fileName). Creates an EQ preset from Equalizer APO, ParametricEQ.txt, Peace, or REW.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    .padding(.top, 6)

                Text("Name").font(NormalFont.body).foregroundStyle(NormalColor.dim).padding(.top, 14)

                TextField("", text: $name)
                    .textFieldStyle(.plain)
                    .font(NormalFont.big)
                    .foregroundStyle(NormalColor.text)
                    .focused($nameFocused)
                    .padding(.horizontal, 10)
                    .frame(height: 40)
                    .background(NormalColor.canvas)
                    .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                    .padding(.top, 4)

                Text(isFx
                     ? "\(preview.effectCount) effect\(preview.effectCount == 1 ? "" : "s")"
                     : "\(preview.filterCount) filter\(preview.filterCount == 1 ? "" : "s"), preamp \(NormalFormat.db(preview.preampDb))")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    .padding(.top, 8)

                ForEach(preview.warnings, id: \.self) { w in
                    HStack(spacing: 8) {
                        Text("Warning").font(NormalFont.body).foregroundStyle(NormalColor.text)
                            .padding(.horizontal, 6).padding(.vertical, 1).background(NormalColor.faint)
                        Text(w).font(NormalFont.body).foregroundStyle(NormalColor.text)
                    }
                    .padding(.top, 8)
                }
            }

            if collision {
                Text(collisionOwn
                     ? "You already have a preset called \(trimmed). Replace it, or keep both?"
                     : "\(trimmed) is a built-in preset and can't be replaced. Keep both?")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                    .padding(.top, 12)
            }

            HStack(spacing: 10) {
                Spacer()
                NormalButton(title: "Cancel", action: onClose)
                if let preview {
                    if collision {
                        if collisionOwn {
                            NormalButton(title: "Replace") { performImport(name: trimmed, text: preview.text, kind: kind, overwrite: true) }
                        }
                        NormalButton(title: "Keep both", isOn: true) {
                            performImport(name: store.uniquePresetName(base: trimmed, kind: kind), text: preview.text, kind: kind, overwrite: false)
                        }
                    } else {
                        NormalButton(title: "Import", isOn: true, disabled: trimmed.isEmpty) {
                            performImport(name: trimmed, text: preview.text, kind: kind, overwrite: false)
                        }
                    }
                }
            }
            .padding(.top, 16)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 480)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
        .onAppear {
            name = ui.importPreview?.name ?? ""
            nameFocused = true
        }
    }

    private func performImport(name finalName: String, text: String, kind: PresetKind, overwrite: Bool) {
        store.importPreset(name: finalName, text: text, kind: kind, overwrite: overwrite) { r in
            if let r, r.ok {
                store.loadPreset(finalName, kind: kind)
                ui.importPreview = nil
                onClose()
                let nw = r.warnings?.count ?? 0
                ui.showToast("\(finalName) imported" + (nw > 0 ? " with \(nw) warning\(nw == 1 ? "" : "s")" : ""))
            }
        }
    }
}

// MARK: - Delete Preset Alert Sheet

struct NormalDeletePresetSheet: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var name: String
    var kind: PresetKind
    var onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Delete \(name)?").font(NormalFont.big).foregroundStyle(NormalColor.text)
            Text("The \(kind == .fx ? "effect" : "EQ") preset is removed from your list, the menu bar and any output that loads it.")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                .padding(.top, 8)
            HStack(spacing: 10) {
                Spacer()
                NormalButton(title: "Cancel", action: onClose)
                NormalButton(title: "Delete", isOn: true) {
                    store.deletePreset(name, kind: kind)
                    onClose()
                    ui.showToast("\(name) deleted")
                }
            }
            .padding(.top, 16)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 480)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
    }
}

// MARK: - Setup Assistant & About Sheets

struct NormalSetupSheet: View {
    @Bindable var store: EqxStore
    var onClose: () -> Void
    @State private var prefs = UiPrefs.shared

    var body: some View {
        let permOk = store.engine.state != .no_permission
        VStack(alignment: .leading, spacing: 0) {
            Text("Set up eqx").font(NormalFont.big).foregroundStyle(NormalColor.text)
            Text("Four steps. You can change all of them later.")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                .padding(.top, 6)
                .padding(.bottom, 12)

            stepRow(
                num: 1,
                title: "Interface",
                sub: prefs.uiStyle.summary
            ) {
                HStack(spacing: 6) {
                    ForEach(UiStyle.allCases, id: \.self) { style in
                        let sel = prefs.uiStyle == style
                        NormalButton(title: style.shortName, isOn: sel, hasLed: true, ledOn: sel, small: true) {
                            if prefs.uiStyle != style {
                                prefs.setUiStyle(style)
                                DispatchQueue.main.async {
                                    NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
                                }
                            }
                        }
                    }
                }
            }

            stepRow(
                num: 2,
                title: "Let eqx hear system audio",
                sub: permOk ? "Allowed" : "Not allowed yet"
            ) {
                if permOk {
                    HStack(spacing: 8) {
                        NormalLed(on: true)
                        Text("Done").font(NormalFont.body).foregroundStyle(NormalColor.text)
                    }
                } else {
                    NormalButton(title: "Open System Settings") {
                        store.perform(.openPrivacySettings)
                    }
                }
            }

            stepRow(
                num: 3,
                title: "Your headphones",
                sub: store.settings.correction.map { "\($0.name) correction" } ?? "No correction yet"
            ) {
                NormalButton(title: "Choose…") {
                    onClose()
                    NotificationCenter.default.post(name: .eqxSelectPage, object: Page.headphones)
                }
            }

            stepRow(
                num: 4,
                title: "Start at login",
                sub: store.startAtLogin ? "On" : "Off"
            ) {
                NormalButton(title: "Start at login", isOn: store.startAtLogin, hasLed: true, ledOn: store.startAtLogin) {
                    store.setStartAtLogin(!store.startAtLogin)
                }
            }

            HStack {
                Spacer()
                NormalButton(title: "Done", isOn: true, action: onClose)
            }
            .padding(.top, 16)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 560)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
    }

    private func stepRow<Action: View>(num: Int, title: String, sub: String, @ViewBuilder action: () -> Action) -> some View {
        HStack(spacing: 14) {
            Text("\(num)").font(NormalFont.body).foregroundStyle(NormalColor.dim).frame(width: 16, alignment: .leading)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text(sub).font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            action()
        }
        .frame(height: 52)
        .overlay(alignment: .top) { Rectangle().fill(NormalColor.line).frame(height: 1) }
    }
}

struct NormalAboutSheet: View {
    var onClose: () -> Void

    var body: some View {
        let version = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.1"
        VStack(alignment: .leading, spacing: 0) {
            Text("eqx").font(NormalFont.big).foregroundStyle(NormalColor.text)
            Text("Version \(version)").font(NormalFont.body).foregroundStyle(NormalColor.mid).padding(.top, 6)
            Text("A system-wide equalizer for macOS.").font(NormalFont.body).foregroundStyle(NormalColor.mid)
            HStack {
                Spacer()
                NormalButton(title: "OK", isOn: true, action: onClose)
            }
            .padding(.top, 16)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 20)
        .frame(width: 320)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
    }
}
