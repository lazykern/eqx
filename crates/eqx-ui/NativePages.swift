import AppKit
import SwiftUI
import UniformTypeIdentifiers

// MARK: - Effects Page

private struct NativeFxRecipe: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let kinds: [EffectKind]
}

private let nativeFxRecipes: [NativeFxRecipe] = [
    NativeFxRecipe(
        id: "laptop",
        title: "Laptop Speakers",
        subtitle: "Speaker boost + fuller bass harmonics",
        kinds: [.magicBoost, .bass]
    ),
    NativeFxRecipe(
        id: "night",
        title: "Late-Night Dialogue",
        subtitle: "Even out volume + low-volume loudness",
        kinds: [.compressor, .loudness]
    ),
    NativeFxRecipe(
        id: "headphone",
        title: "Headphone Stage",
        subtitle: "Natural crossfeed + subtle room space",
        kinds: [.crossfeed, .reverb]
    ),
    NativeFxRecipe(
        id: "warm",
        title: "Warm & Smooth",
        subtitle: "Analog tube warmth + gentle de-esser",
        kinds: [.tube, .deEsser]
    ),
]

struct NativeEffectsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @State private var showAdvanced: Set<String> = []
    @State private var showAddEffect = false
    @State private var addSearch = ""
    @State private var auParamSearch: [String: String] = [:]
    @State private var selectedIndex: Int? = 0
    @State private var dropTargetIndex: Int? = nil
    @State private var keyMonitor: Any? = nil

    private var chain: [EffectSpec] { store.settings.effects }

    var body: some View {
        let canAdd = chain.count < 16

        VStack(alignment: .leading, spacing: 0) {
            NativeSectionHeader("Effects Chain") {
                if store.settings.effects_bypass {
                    Text("Bypassed").font(.system(size: 12)).foregroundStyle(.secondary)
                }
                Toggle("Effects", isOn: Binding(get: { !store.settings.effects_bypass }, set: store.setEffectsEnabled))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .disabled(!store.canToggleProcessingStages)
                    .accessibilityLabel("Effects chain enabled")
                    .help("Bypass the entire effects chain, keeping its settings")
            }
            if chain.isEmpty {
                NativeCard {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("No effects. Add one or start from a recipe to shape the sound after the EQ.")
                            .font(.system(size: 12)).foregroundStyle(.secondary)

                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), spacing: 8)], spacing: 8) {
                            ForEach(nativeFxRecipes) { recipe in
                                Button {
                                    applyRecipe(recipe)
                                } label: {
                                    VStack(alignment: .leading, spacing: 3) {
                                        HStack(spacing: 6) {
                                            ForEach(recipe.kinds, id: \.self) { k in
                                                Image(systemName: k.symbol)
                                                    .font(.system(size: 11))
                                                    .foregroundStyle(NativeColors.accent())
                                            }
                                            Text(recipe.title)
                                                .font(.system(size: 12, weight: .medium))
                                                .foregroundStyle(.primary)
                                            Spacer()
                                        }
                                        Text(recipe.subtitle)
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(2)
                                            .multilineTextAlignment(.leading)
                                    }
                                    .padding(10)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(NativeColors.fillBg(for: colorScheme))
                                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                    .padding(12)
                }
            } else {
                VStack(spacing: 10) {
                    ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                        let fxKey = "\(fx.id)-\(idx)"
                        let isSelected = selectedIndex == idx
                        let isDropTarget = dropTargetIndex == idx
                        NativeCard {
                            NativeRow {
                                Image(systemName: "line.3.horizontal")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.tertiary)
                                    .help("Drag to reorder")

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(fx.title)
                                        .font(.system(size: 13, weight: .semibold))
                                    Text(fx.kind.blurb)
                                        .font(.system(size: 11)).foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)

                                Toggle("", isOn: Binding(get: { fx.isEnabled }, set: { store.setEffectEnabled(at: idx, on: $0) }))
                                    .labelsHidden()
                                    .toggleStyle(.switch)
                                    .accessibilityLabel("Enable \(fx.title)")

                                Menu {
                                    if fx.kind != .audioUnit {
                                        if !fx.kind.presets.isEmpty {
                                            Menu("Presets") {
                                                ForEach(fx.kind.presets) { preset in
                                                    Button {
                                                        let next = preset.apply(fx)
                                                        store.mutate { s in
                                                            guard idx < s.effects.count else { return }
                                                            s.effects[idx] = next
                                                        }
                                                        ui.showHud("\(fx.title): \(preset.name)")
                                                    } label: {
                                                        HStack {
                                                            Text(preset.name)
                                                            if preset.matches(fx) {
                                                                Image(systemName: "checkmark")
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        Button("Reset to Default") {
                                            var fresh = fx.kind.makeDefault()
                                            fresh.isEnabled = fx.isEnabled
                                            store.mutate { s in
                                                guard idx < s.effects.count else { return }
                                                s.effects[idx] = fresh
                                            }
                                            ui.showHud("\(fx.title) reset", icon: "arrow.counterclockwise")
                                        }
                                        Divider()
                                    }
                                    Button("Move Earlier") { moveEffect(from: idx, to: idx - 1) }
                                        .disabled(idx == 0)
                                    Button("Move Later") { moveEffect(from: idx, to: idx + 1) }
                                        .disabled(idx == chain.count - 1)
                                    Divider()
                                    Button("Remove", role: .destructive) { removeEffect(at: idx) }
                                } label: {
                                    Image(systemName: "ellipsis")
                                        .frame(width: 24, height: 24)
                                }
                                .menuStyle(.borderlessButton)
                                .menuIndicator(.hidden)
                                .fixedSize()
                                .accessibilityLabel("\(fx.title) options")
                            }

                            if fx.isEnabled && fx.kind != .audioUnit {
                                NativeRowDivider()
                                NormalEffectVisualView(store: store, effect: fx, bypassed: store.settings.effects_bypass)
                                    .padding(10)
                                    .background(NormalColor.canvas)
                                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 8)
                            }

                        if case .Convolver(let conv) = fx {
                            NativeRowDivider()
                            NativeRow {
                                Text("Impulse file").frame(width: 110, alignment: .leading)
                                Spacer()
                                let label = conv.ir_path.isEmpty ? "Choose .wav..." : URL(fileURLWithPath: conv.ir_path).lastPathComponent
                                Menu(label) {
                                    if !store.irFiles.isEmpty {
                                        ForEach(store.irFiles, id: \.self) { file in
                                            Button(file) { store.setConvolverIr(at: idx, path: file) }
                                        }
                                        Divider()
                                    }
                                    Button("Choose IR file…") {
                                        let p = NSOpenPanel()
                                        p.allowedContentTypes = [.wav, .aiff] + ["aif", "irs"].compactMap { UTType(filenameExtension: $0) }
                                        p.allowsMultipleSelection = false
                                        p.canChooseDirectories = false
                                        if p.runModal() == .OK, let url = p.url {
                                            store.importIr(from: url) { stored in
                                                if let stored {
                                                    store.setConvolverIr(at: idx, path: stored)
                                                    ui.showHud("Imported \(stored)")
                                                }
                                            }
                                        }
                                    }
                                    if !conv.ir_path.isEmpty {
                                        Divider()
                                        Button("Clear", role: .destructive) { store.setConvolverIr(at: idx, path: "") }
                                    }
                                }
                                .fixedSize()
                                .onAppear { store.refreshIrs() }
                            }
                            .opacity(fx.isEnabled ? 1 : 0.45)
                        }

                        let allParams = fx.params
                        let defaults = fx.kind == .audioUnit ? allParams : fx.kind.makeDefault().params
                        let advCount = allParams.filter(\.advanced).count
                        let hasAdv = advCount > 0
                        let isAdvOpen = showAdvanced.contains(fx.id)
                        let auQ = (auParamSearch[fxKey] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                        let visible = allParams.enumerated().filter {
                            let advOk = !$0.element.advanced || isAdvOpen
                            let searchOk = fx.kind != .audioUnit || auQ.isEmpty || $0.element.label.lowercased().contains(auQ)
                            return advOk && searchOk
                        }
                        if fx.kind == .audioUnit && allParams.count > 6 {
                            NativeRowDivider()
                            NativeRow {
                                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                                TextField("Search \(allParams.count) parameters…", text: Binding(
                                    get: { auParamSearch[fxKey] ?? "" },
                                    set: { auParamSearch[fxKey] = $0 }
                                ))
                                .textFieldStyle(.plain)
                                if !auQ.isEmpty {
                                    Button("Clear") { auParamSearch[fxKey] = "" }
                                        .buttonStyle(.borderless)
                                        .controlSize(.small)
                                }
                            }
                        }
                        ForEach(visible, id: \.offset) { pIdx, param in
                            NativeRowDivider()
                            NativeRow {
                                Text(param.label).frame(width: 110, alignment: .leading)
                                if param.isToggle {
                                    Spacer()
                                    Toggle("", isOn: Binding(
                                        get: { param.value >= 0.5 },
                                        set: { v in
                                            store.mutate { s in
                                                guard idx < s.effects.count else { return }
                                                param.apply(&s.effects[idx], v ? 1.0 : 0.0)
                                            }
                                        }
                                    ))
                                    .labelsHidden()
                                    .toggleStyle(.switch)
                                    .disabled(!fx.isEnabled)
                                } else {
                                    Slider(
                                        value: Binding(
                                            get: { param.value },
                                            set: { v in
                                                store.mutate { s in
                                                    guard idx < s.effects.count else { return }
                                                    param.apply(&s.effects[idx], v)
                                                }
                                            }
                                        ),
                                        in: param.range
                                    )
                                    .tint(NativeColors.accent())
                                    .disabled(!fx.isEnabled)

                                    let defVal = pIdx < defaults.count ? defaults[pIdx].value : param.value
                                    let shown = param.display(param.value)
                                    let isPct = shown.contains("%") && param.range.upperBound <= 2.0
                                    let initText = isPct ? String(format: "%.0f", param.value * 100) : String(format: "%.1f", param.value)
                                    NativeEditableValue(
                                        displayText: shown,
                                        editInitialText: initText,
                                        width: 72,
                                        disabled: !fx.isEnabled,
                                        onCommitNumber: { raw in
                                            let mapped = (param.range.upperBound <= 2.0 && (isPct || raw > 2.0)) ? (raw / 100.0) : raw
                                            store.mutate { s in
                                                guard idx < s.effects.count else { return }
                                                param.apply(&s.effects[idx], mapped.clamped(to: param.range))
                                            }
                                        },
                                        onReset: {
                                            store.mutate { s in
                                                guard idx < s.effects.count else { return }
                                                param.apply(&s.effects[idx], defVal)
                                            }
                                        }
                                    )
                                }
                            }
                            .opacity(fx.isEnabled ? 1 : 0.45)
                        }
                        if hasAdv {
                            NativeRowDivider()
                            NativeRow {
                                Button(isAdvOpen ? "Hide Advanced" : "Show Advanced (\(advCount))") {
                                    if isAdvOpen { showAdvanced.remove(fx.id) } else { showAdvanced.insert(fx.id) }
                                }
                                .buttonStyle(.link)
                                .font(.system(size: 11))
                                Spacer()
                            }
                        }
                        }
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .strokeBorder(
                                    isDropTarget ? NativeColors.accent() : (isSelected ? NativeColors.accent().opacity(0.45) : Color.clear),
                                    lineWidth: isDropTarget ? 2 : 1.5
                                )
                        )
                        .contentShape(Rectangle())
                        .onTapGesture { selectedIndex = idx }
                        .draggable("\(idx)")
                        .dropDestination(for: String.self) { items, _ in
                            guard let first = items.first, let from = Int(first), from != idx,
                                  from >= 0, from < chain.count, idx >= 0, idx < chain.count else {
                                return false
                            }
                            moveEffect(from: from, to: idx)
                            return true
                        } isTargeted: { targeted in
                            dropTargetIndex = targeted ? idx : (dropTargetIndex == idx ? nil : dropTargetIndex)
                        }
                    }
                }
                .padding(.top, 6)
            }

            HStack(spacing: 10) {
                Button("Add Effect…") {
                    addSearch = ""
                    showAddEffect = true
                }
                .disabled(!canAdd)
                .popover(isPresented: $showAddEffect, arrowEdge: .bottom) {
                    let q = addSearch.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 6) {
                            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                            TextField("Search effects…", text: $addSearch)
                                .textFieldStyle(.plain)
                        }
                        .padding(6)
                        .background(Color.secondary.opacity(0.1), in: RoundedRectangle(cornerRadius: 6))

                        ScrollView {
                            VStack(alignment: .leading, spacing: 8) {
                                ForEach(EffectCategory.allCases) { category in
                                    let items = category.kinds.filter {
                                        q.isEmpty || $0.title.lowercased().contains(q) || $0.blurb.lowercased().contains(q)
                                    }
                                    if !items.isEmpty {
                                        Text(category.title)
                                            .font(.system(size: 11, weight: .semibold))
                                            .foregroundStyle(.secondary)
                                        ForEach(items) { k in
                                            Button {
                                                store.addEffect(k)
                                                selectedIndex = max(0, store.settings.effects.count - 1)
                                                showAddEffect = false
                                                addSearch = ""
                                            } label: {
                                                HStack {
                                                    VStack(alignment: .leading, spacing: 1) {
                                                        Text(k.title).font(.system(size: 12, weight: .medium))
                                                        Text(k.blurb).font(.system(size: 10)).foregroundStyle(.secondary).lineLimit(1)
                                                    }
                                                    Spacer()
                                                }
                                                .contentShape(Rectangle())
                                            }
                                            .buttonStyle(.plain)
                                        }
                                    }
                                }
                            }
                        }
                        .frame(width: 280, height: 300)
                    }
                    .padding(12)
                }

                Menu("Recipes") {
                    ForEach(nativeFxRecipes) { recipe in
                        Button {
                            applyRecipe(recipe)
                        } label: {
                            Text(recipe.title)
                            Text(recipe.subtitle)
                        }
                    }
                }
                .fixedSize()
                .disabled(!canAdd)

                Menu("Add Audio Unit") {
                    if store.audioUnits.isEmpty {
                        Text("No Audio Units found")
                    } else {
                        ForEach(store.audioUnits) { au in
                            Button(au.name) { store.addAudioUnit(au) }
                        }
                    }
                }
                .fixedSize()
                .disabled(!canAdd)
                .onAppear { store.refreshAudioUnits() }

                Text(!canAdd ? "Effect chain is full (16 slots max)" : "Effects run top to bottom, after the EQ.")
                    .font(.system(size: 11)).foregroundStyle(.secondary)
            }
            .padding(.top, 16)
            .padding(.horizontal, 2)
        }
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity, alignment: .center)
        .onAppear { installKeyMonitor() }
        .onDisappear { removeKeyMonitor() }
    }

    private func applyRecipe(_ recipe: NativeFxRecipe) {
        store.beginUndoGroup(label: recipe.title)
        for kind in recipe.kinds where store.settings.effects.count < 16 {
            store.mutate({ s in s.effects.append(kind.makeDefault()) }, recordUndo: false)
        }
        selectedIndex = 0
        ui.showHud("\(recipe.title) applied")
    }

    private func moveEffect(from: Int, to: Int) {
        guard from != to, from >= 0, from < chain.count, to >= 0, to < chain.count else { return }
        if abs(to - from) == 1 {
            store.moveEffect(from: from, by: to - from)
        } else {
            store.mutate { s in
                guard from < s.effects.count, to < s.effects.count else { return }
                let item = s.effects.remove(at: from)
                s.effects.insert(item, at: to)
            }
        }
        selectedIndex = to
    }

    private func removeEffect(at idx: Int) {
        guard idx >= 0 && idx < chain.count else { return }
        let title = chain[idx].title
        let nextCount = chain.count - 1
        store.removeEffect(at: idx)
        selectedIndex = nextCount == 0 ? nil : min(idx, nextCount - 1)
        ui.showHud("\(title) removed")
    }

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            guard ui.sheet == nil && !showAddEffect else { return ev }
            if NSApp.keyWindow?.firstResponder is NSTextView { return ev }
            let mods = ev.modifierFlags.intersection([.command, .option, .control, .shift])
            guard !chain.isEmpty else { return ev }
            let idx = min(max(selectedIndex ?? 0, 0), chain.count - 1)

            switch ev.keyCode {
            case 126: // Up
                if mods == .option {
                    if idx > 0 { moveEffect(from: idx, to: idx - 1) }
                    return nil
                }
                if mods.isEmpty {
                    selectedIndex = selectedIndex == nil ? 0 : max(0, idx - 1)
                    return nil
                }
            case 125: // Down
                if mods == .option {
                    if idx < chain.count - 1 { moveEffect(from: idx, to: idx + 1) }
                    return nil
                }
                if mods.isEmpty {
                    selectedIndex = selectedIndex == nil ? 0 : min(chain.count - 1, idx + 1)
                    return nil
                }
            case 49: // Space
                if mods.isEmpty, let sel = selectedIndex, sel >= 0, sel < chain.count {
                    if !ev.isARepeat {
                        store.setEffectEnabled(at: sel, on: !chain[sel].isEnabled)
                    }
                    return nil
                }
            case 51, 117: // Backspace / Forward Delete
                if mods.isEmpty, let sel = selectedIndex, sel >= 0, sel < chain.count {
                    removeEffect(at: sel)
                    return nil
                }
            default:
                break
            }
            return ev
        }
    }

    private func removeKeyMonitor() {
        if let m = keyMonitor { NSEvent.removeMonitor(m) }
        keyMonitor = nil
    }
}

// MARK: - Headphones & Outputs Page

struct NativeHeadphonesPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @State private var dropTargeted = false
    @State private var onlineQuery = ""
    @State private var onlineSource = "autoeq"
    @State private var savedFilter = ""
    @State private var searchDebounce: Task<Void, Never>? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let sug = store.suggestion, sug.outputUid == store.currentOutputUid, store.settings.correction == nil {
                NativeCard {
                    HStack(alignment: .top, spacing: 12) {
                        Image(systemName: "headphones").font(.system(size: 20)).foregroundStyle(NativeColors.accent())
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Correct for \(sug.hit.name)?").font(.system(size: 13, weight: .semibold))
                            Text("AutoEq has a measurement of these headphones from \(sug.hit.source).")
                                .font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button("Not Now") { store.dismissSuggestion() }
                        Button("Correct Them") { store.applyAutoEq(sug.hit) }.buttonStyle(.borderedProminent)
                    }
                    .padding(12)
                }
                .padding(.bottom, 10)
            }

            NativeSectionHeader("Correction for \(store.currentOutputName)")
            if let corr = store.settings.correction {
                NativeCard {
                    NativeRow {
                        Image(systemName: "headphones")
                            .frame(width: 26, height: 26)
                            .background(NativeColors.selectedBg(for: colorScheme))
                            .clipShape(RoundedRectangle(cornerRadius: 7))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(corr.name).font(.system(size: 13))
                            Text(corr.source.isEmpty ? "\(corr.bands.count) filters, applied before your sound" : "Measured by \(corr.source)")
                                .font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Toggle("", isOn: Binding(get: { corr.enabled }, set: { store.setCorrectionEnabled($0) }))
                            .labelsHidden()
                            .toggleStyle(.switch)
                            .accessibilityLabel("Enable headphone correction")
                    }
                    NativeRowDivider()
                    miniCurve(corr)
                        .frame(height: 84)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .opacity(corr.enabled ? 1 : 0.45)
                }

                NativeSectionHeader("Adjust Correction")
                NativeCard {
                    adjSliderRow("Strength", value: corr.strength, range: Correction.strengthRange, display: "\(Int(corr.strength.rounded()))%", enabled: corr.enabled) { v in
                        store.adjustCorrection(strength: (v / 5).rounded() * 5, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                    } onReset: {
                        store.adjustCorrection(strength: 100, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                    }
                    NativeRowDivider()
                    adjSliderRow("Bass", value: corr.bass_db, range: Correction.bassRange, display: NormalFormat.db(corr.bass_db), enabled: corr.enabled && !corr.keep_bass) { v in
                        store.adjustCorrection(strength: corr.strength, bassDb: (v * 2).rounded() / 2, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                    } onReset: {
                        store.adjustCorrection(strength: corr.strength, bassDb: 0, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                    }
                    NativeRowDivider()
                    adjSliderRow("Tilt", value: corr.tilt_db, range: Correction.tiltRange, display: NormalFormat.db(corr.tilt_db), enabled: corr.enabled) { v in
                        store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: (v * 2).rounded() / 2, keepBass: corr.keep_bass)
                    } onReset: {
                        store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: 0, keepBass: corr.keep_bass)
                    }
                    NativeRowDivider()
                    NativeRow {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Keep my bass")
                            Text("Correction leaves everything below 250 Hz alone.")
                                .font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Toggle("", isOn: Binding(get: { corr.keep_bass }, set: { v in
                            store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: v)
                        }))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .disabled(!corr.enabled)
                    }
                    NativeRowDivider()
                    NativeRow {
                        Button("Reset") { store.resetCorrectionAdjustments() }
                            .disabled(!corr.isAdjusted)
                        Spacer()
                        Button("Export…") {
                            store.exportCorrection { text in
                                guard let text else { return }
                                store.presentSavePanel(
                                    defaultName: "\(corr.name).txt",
                                    allowedExtensions: ["txt"],
                                    title: "Export Headphone Correction",
                                    text: text
                                ) { url in
                                    ui.showHud("Exported \(url.lastPathComponent)")
                                }
                            }
                        }
                        .buttonStyle(.borderless)
                        Button("Remove Correction") { store.setCorrection(nil) }
                            .buttonStyle(.borderless)
                    }
                }
                NativeFooterNote("Strength scales the measured filters. Bass adds a shelf at 105 Hz; tilt pivots around 1 kHz.")
            } else {
                NativeCard {
                    NativeRow {
                        Text("Off for this output. Import a ParametricEQ.txt file or choose a saved correction.")
                            .font(.system(size: 12)).foregroundStyle(.secondary)
                    }
                }
            }

            NativeSectionHeader("Search Online (AutoEq & Spinorama)")
            NativeCard {
                NativeRow {
                    Picker("", selection: $onlineSource) {
                        Text("Headphones (AutoEq)").tag("autoeq")
                        Text("Speakers (Spinorama)").tag("spinorama")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .onChange(of: onlineSource) { _, src in
                        let q = onlineQuery.trimmingCharacters(in: .whitespaces)
                        if !q.isEmpty { store.searchOnline(source: src, query: q) }
                    }
                    Spacer()
                    Button("Refresh") {
                        let q = onlineQuery.trimmingCharacters(in: .whitespaces)
                        store.searchOnline(source: onlineSource, query: q.isEmpty ? (onlineSource == "spinorama" ? "Genelec" : "HD 650") : q, refresh: true)
                    }
                    .controlSize(.small)
                }
                NativeRowDivider()
                NativeRow {
                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField(
                            onlineSource == "spinorama" ? "Search speakers (e.g. Genelec 8030C)" : "Search AutoEq by model or source",
                            text: Binding(
                                get: { onlineQuery },
                                set: { q in
                                    onlineQuery = q
                                    searchDebounce?.cancel()
                                    let src = onlineSource
                                    searchDebounce = Task {
                                        try? await Task.sleep(for: .milliseconds(200))
                                        if !Task.isCancelled {
                                            await MainActor.run {
                                                store.searchOnline(source: src, query: q)
                                            }
                                        }
                                    }
                                }
                            )
                        )
                        .textFieldStyle(.plain)
                        .onSubmit { store.searchOnline(source: onlineSource, query: onlineQuery) }
                        if store.autoEqSearching {
                            ProgressView().controlSize(.small)
                        }
                    }
                }
                if !store.autoEqHits.isEmpty {
                    ForEach(store.autoEqHits.prefix(15)) { hit in
                        NativeRowDivider()
                        let inUse = store.settings.correction?.path == hit.path || store.settings.correction?.name == hit.name
                        NativeRow {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(hit.name).font(.system(size: 12))
                                Text(hit.source).font(.system(size: 11)).foregroundStyle(.secondary)
                            }
                            Spacer()
                            if onlineSource == "autoeq" {
                                Button(store.autoEqDownloadingIr == hit.path ? "…" : "IR .wav") {
                                    store.downloadAutoEqIr(hit, linearPhase: false, apply: true) { r in
                                        if r?.ok == true { ui.showHud("Applied IR for \(hit.name)") }
                                    }
                                }
                                .controlSize(.small)
                                .disabled(store.autoEqDownloadingIr != nil)
                                .accessibilityLabel(store.autoEqDownloadingIr == hit.path ? "Downloading IR for \(hit.name)" : "Download IR .wav for \(hit.name)")
                            }
                            if inUse {
                                Label("In Use", systemImage: "checkmark")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                            } else {
                                Button("Use") { store.applyOnline(source: onlineSource, hit: hit) }
                                    .controlSize(.small)
                                    .disabled(store.autoEqApplying != nil)
                            }
                        }
                    }
                }
            }

            if !store.savedCorrections.isEmpty {
                NativeSectionHeader("Saved Headphones")
                NativeCard {
                    if store.savedCorrections.count > 4 {
                        NativeRow {
                            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                            TextField("Filter saved headphones…", text: $savedFilter)
                                .textFieldStyle(.plain)
                        }
                    }
                    let fq = savedFilter.trimmingCharacters(in: .whitespaces).lowercased()
                    let list = fq.isEmpty ? store.savedCorrections : store.savedCorrections.filter {
                        $0.name.lowercased().contains(fq) || $0.source.lowercased().contains(fq)
                    }
                    ForEach(Array(list.enumerated()), id: \.element.name) { idx, item in
                        if idx > 0 || store.savedCorrections.count > 4 { NativeRowDivider() }
                        let isCurrent = store.settings.correction?.name == item.name
                        NativeRow {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(item.name).font(.system(size: 12))
                                if !item.source.isEmpty {
                                    Text("Measured by \(item.source)").font(.system(size: 11)).foregroundStyle(.secondary)
                                }
                            }
                            Spacer()
                            if isCurrent {
                                Label("In Use", systemImage: "checkmark")
                                    .font(.system(size: 11)).foregroundStyle(.secondary)
                            } else {
                                Button("Use") { store.useSavedCorrection(item.name) }.controlSize(.small)
                            }
                        }
                    }
                }
            }

            NativeSectionHeader("Import a Correction")
            NativeCard {
                HStack(spacing: 10) {
                    Image(systemName: "doc.text")
                    Text("Drop a ParametricEQ.txt, APO, Peace, or REW file here, or")
                    Button("Choose File…") { pickCorrectionFile() }.controlSize(.small)
                }
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .padding(12)
                .frame(maxWidth: .infinity)
                .overlay(
                    RoundedRectangle(cornerRadius: 9)
                        .strokeBorder(dropTargeted ? NativeColors.accent() : Color.secondary.opacity(0.3), style: StrokeStyle(lineWidth: 1, dash: [5, 4]))
                )
                .padding([.horizontal, .bottom], 12)
                .padding(.top, 4)
                .onDrop(of: [.fileURL], isTargeted: $dropTargeted) { providers in
                    handleDrop(providers)
                }
            }

            NativeSectionHeader("Outputs")
            NativeCard {
                ForEach(Array(store.outputs.enumerated()), id: \.element.id) { idx, out in
                    if idx > 0 { NativeRowDivider() }
                    let isOff = store.deviceOff.contains(out.uid)
                    let corr = store.corrections[out.uid]
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 10) {
                            Image(systemName: DeviceIcon.symbol(for: out.name))
                                .frame(width: 26, height: 26)
                                .background(NativeColors.selectedBg(for: colorScheme))
                                .clipShape(RoundedRectangle(cornerRadius: 7))

                            Button { store.setOutput(out.uid) } label: {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(out.name)
                                    Text(isOff ? "eqx is off for this output" : (corr != nil ? "Corrected for \(corr!.name)" : "No correction"))
                                        .font(.system(size: 11)).foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if out.is_default {
                                Label("Playing", systemImage: "checkmark")
                                    .font(.system(size: 11)).foregroundStyle(.secondary)
                            }

                            Toggle("", isOn: Binding(get: { !isOff }, set: { store.setDeviceOff(uid: out.uid, off: !$0) }))
                                .labelsHidden()
                                .toggleStyle(.switch)
                        }

                        HStack(spacing: 8) {
                            Text("EQ").font(.system(size: 11)).foregroundStyle(.secondary)
                            presetConnectMenu(kind: .eq, current: store.deviceProfiles[out.uid], disabled: isOff) { val in
                                store.setDeviceProfile(uid: out.uid, preset: val, kind: .eq)
                            }
                            Text("Effects").font(.system(size: 11)).foregroundStyle(.secondary).padding(.leading, 6)
                            presetConnectMenu(kind: .fx, current: store.deviceFxProfiles[out.uid], disabled: isOff) { val in
                                store.setDeviceProfile(uid: out.uid, preset: val, kind: .fx)
                            }
                        }
                        .padding(.leading, 36)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                }

                NativeRowDivider()
                VStack(alignment: .leading, spacing: 6) {
                    Text("Outputs Without Their Own Presets Use")
                    HStack(spacing: 8) {
                        Text("EQ").font(.system(size: 11)).foregroundStyle(.secondary)
                        presetConnectMenu(kind: .eq, current: store.fallbackPreset, disabled: false) { val in
                            store.setFallbackPreset(val, kind: .eq)
                        }
                        Text("Effects").font(.system(size: 11)).foregroundStyle(.secondary).padding(.leading, 6)
                        presetConnectMenu(kind: .fx, current: store.fallbackFxPreset, disabled: false) { val in
                            store.setFallbackPreset(val, kind: .fx)
                        }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
            }
            NativeFooterNote("Click an output to play through it. The switch turns eqx off for that output only.")
        }
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity, alignment: .center)
    }

    private func adjSliderRow(_ label: String, value: Double, range: ClosedRange<Double>, display: String, enabled: Bool, onChange: @escaping (Double) -> Void, onReset: @escaping () -> Void) -> some View {
        NativeRow {
            Text(label).frame(width: 72, alignment: .leading)
            Slider(value: Binding(get: { value }, set: onChange), in: range)
                .tint(NativeColors.accent())
                .disabled(!enabled)
            NativeEditableValue(displayText: display, editInitialText: String(format: "%.1f", value), width: 70, onCommitNumber: { onChange($0.clamped(to: range)) }, onReset: onReset)
                .disabled(!enabled)
        }
        .opacity(enabled ? 1 : 0.45)
    }

    private func miniCurve(_ corr: Correction) -> some View {
        let bands = corr.effectiveBands
        return Canvas { ctx, size in
            let w = size.width, h = size.height
            let yOf: (Double) -> CGFloat = { g in h / 2 - CGFloat(g.clamped(to: -9...9) / 9) * (h / 2 - 4) }
            var zero = Path()
            zero.move(to: CGPoint(x: 0, y: h / 2)); zero.addLine(to: CGPoint(x: w, y: h / 2))
            ctx.stroke(zero, with: .color(NativeColors.separator(for: colorScheme)), lineWidth: 1)

            var p = Path()
            for i in 0...120 {
                let f = 20.0 * pow(1000.0, Double(i) / 120.0)
                let db = bands.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
                let pt = CGPoint(x: CGFloat(i) / 120.0 * w, y: yOf(db))
                if i == 0 { p.move(to: pt) } else { p.addLine(to: pt) }
            }
            ctx.stroke(p, with: .color(NativeColors.accent()), lineWidth: 2)
        }
    }

    private func presetConnectMenu(kind: PresetKind, current: String?, disabled: Bool, onSelect: @escaping (String?) -> Void) -> some View {
        let yours = store.userPresetsList(for: kind)
        let builtins = store.builtinPresetsList(for: kind)
        return Picker("", selection: Binding<String>(
            get: { current ?? "" },
            set: { onSelect($0.isEmpty ? nil : $0) }
        )) {
            Text("Keep Current").tag("")
            if !yours.isEmpty {
                Section("Yours") {
                    ForEach(yours, id: \.self) { p in Text(p).tag(p) }
                }
            }
            Section("Built In") {
                ForEach(builtins, id: \.self) { p in Text(p).tag(p) }
            }
        }
        .labelsHidden()
        .pickerStyle(.menu)
        .frame(width: 170)
        .disabled(disabled)
    }

    private func pickCorrectionFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.plainText] + ["peace", "aupreset", "apo"].compactMap { UTType(filenameExtension: $0) }
        p.allowsMultipleSelection = false
        p.begin { resp in
            guard resp == .OK, let url = p.url else { return }
            importCorrectionFile(url)
        }
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        guard let item = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) else {
            return false
        }
        item.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
            guard let udata = data as? Data, let url = URL(dataRepresentation: udata, relativeTo: nil) else { return }
            Task { @MainActor in importCorrectionFile(url) }
        }
        return true
    }

    private func importCorrectionFile(_ url: URL) {
        let name = url.deletingPathExtension().lastPathComponent
        store.importCorrection(from: url)
        ui.showHud("Imported \(name)")
    }
}

// MARK: - Apps Page

struct NativeAppsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @State private var ruleBundleId = ""
    @State private var ruleEqPreset = ""
    @State private var ruleFxPreset = ""
    @State private var ruleTrigger: RuleTrigger = .playing

    var body: some View {
        let callKeys = Set(store.calls.map(\.key))
        let callNote = store.callsBypass ? StatusNotice.callsNote(store.calls) : nil

        VStack(alignment: .leading, spacing: 0) {
            if let callNote {
                NativeCard {
                    HStack(spacing: 12) {
                        Image(systemName: "phone.fill").font(.system(size: 18)).foregroundStyle(.green)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(callNote).font(.system(size: 13, weight: .semibold))
                            Text("Zoom, FaceTime and other calls skip EQ and effects so voices stay natural.")
                                .font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button("Change…") { NotificationCenter.default.post(name: .eqxOpenSettings, object: nil) }
                    }
                    .padding(12)
                }
                .padding(.bottom, 8)
            }

            NativeSectionHeader("Apps")
            NativeCard {
                if store.apps.isEmpty {
                    NativeRow {
                        Text("No apps are playing audio right now.")
                            .font(.system(size: 12)).foregroundStyle(.secondary)
                    }
                } else {
                    ForEach(Array(store.apps.enumerated()), id: \.element.id) { idx, app in
                        if idx > 0 { NativeRowDivider() }
                        let pct = Int((app.gain * 100).rounded())
                        let inCall = store.callsBypass && callKeys.contains(app.key)
                        let muted = !inCall && app.controlled && pct == 0

                        NativeRow {
                            Image(nsImage: store.icon(for: app))
                                .resizable()
                                .frame(width: 26, height: 26)
                                .opacity(muted || inCall ? 0.45 : 1)

                            VStack(alignment: .leading, spacing: 1) {
                                Text(app.label).lineLimit(1)
                                Text(inCall ? "In a call, unprocessed" : (muted ? "Muted" : (app.running ? "Playing" : "Not playing")))
                                    .font(.system(size: 11)).foregroundStyle(.secondary)
                            }
                            .frame(width: 150, alignment: .leading)

                            Button { store.toggleAppMute(app) } label: {
                                Image(systemName: muted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                                    .frame(width: 24, height: 24)
                            }
                            .buttonStyle(.borderless)
                            .disabled(inCall)
                            .accessibilityLabel(muted ? "Unmute \(app.label)" : "Mute \(app.label)")
                            .help(inCall ? "Unavailable while in a call (unprocessed)" : (muted ? "Unmute" : "Mute"))

                            Slider(value: Binding(get: { app.gain }, set: { v in
                                let stepped = (v * 20).rounded() / 20
                                store.setAppVolume(key: app.key, gain: abs(stepped - 1) < 0.04 ? 1 : stepped)
                            }), in: 0...2)
                            .tint(pct > 100 ? NativeColors.amberFill : NativeColors.accent())
                            .disabled(muted || inCall)

                            HStack(spacing: 4) {
                                if !inCall && pct > 100 {
                                    Text("BOOST")
                                        .font(.system(size: 10, weight: .semibold))
                                        .foregroundStyle(NativeColors.amberText(for: colorScheme))
                                }
                                NativeEditableValue(
                                    displayText: "\(pct)%",
                                    editInitialText: "\(pct)",
                                    width: 48,
                                    disabled: inCall,
                                    onCommitNumber: { v in store.setAppVolume(key: app.key, gain: v.clamped(to: 0...200) / 100) },
                                    onReset: { store.clearApp(key: app.key) }
                                )
                            }
                            .frame(width: 96, alignment: .trailing)

                            Button { store.clearApp(key: app.key) } label: {
                                Image(systemName: "arrow.counterclockwise").frame(width: 24, height: 24)
                            }
                            .buttonStyle(.borderless)
                            .opacity(pct == 100 || inCall ? 0 : 1)
                            .disabled(pct == 100 || inCall)
                            .accessibilityLabel("Reset \(app.label) to 100%")
                            .help("Reset to 100%")
                        }
                    }
                }
            }
            NativeFooterNote("Each volume applies before the EQ. Above 100% is a boost. The limiter keeps it from clipping.")

            NativeSectionHeader("App Preset Rules")
            NativeCard {
                if store.appRules.isEmpty {
                    NativeRow {
                        Text("No app rules yet. Automatically switch EQ or effects presets when an app plays or becomes frontmost.")
                            .font(.system(size: 12)).foregroundStyle(.secondary)
                    }
                } else {
                    ForEach(Array(store.appRules.enumerated()), id: \.element.id) { idx, rule in
                        if idx > 0 { NativeRowDivider() }
                        let isActive = store.activeRule == rule.bundle_id
                        let appName = appDisplayName(for: rule.bundle_id)
                        let eqLabel = rule.preset ?? "Keep EQ"
                        let fxLabel = rule.fx_preset ?? "Keep FX"
                        let triggerLabel = rule.trigger == .frontmost ? "When frontmost" : "When playing"

                        NativeRow {
                            Image(nsImage: appIcon(for: rule.bundle_id))
                                .resizable()
                                .frame(width: 24, height: 24)

                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(appName)
                                        .font(.system(size: 13, weight: .medium))
                                        .lineLimit(1)
                                    if isActive {
                                        Text("Active")
                                            .font(.system(size: 10, weight: .semibold))
                                            .foregroundStyle(NativeColors.accent())
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 1)
                                            .background(NativeColors.accent().opacity(0.14), in: Capsule())
                                    }
                                }
                                Text("\(rule.bundle_id) · \(triggerLabel) · EQ: \(eqLabel) · FX: \(fxLabel)")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)

                            Button(role: .destructive) {
                                store.removeAppRule(bundleId: rule.bundle_id)
                                ui.showHud("Removed rule for \(appName)")
                            } label: {
                                Image(systemName: "trash")
                                    .frame(width: 24, height: 24)
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Remove rule for \(appName)")
                            .help("Remove rule")
                        }
                    }
                }

                NativeRowDivider()
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Menu("Choose App…") {
                            let choices = availableAppChoices()
                            if choices.isEmpty {
                                Text("No running apps found")
                            } else {
                                ForEach(choices, id: \.bundleId) { item in
                                    Button("\(item.name) (\(item.bundleId))") {
                                        ruleBundleId = item.bundleId
                                    }
                                }
                            }
                        }
                        .fixedSize()

                        TextField("Bundle ID (e.g. com.apple.Music)", text: $ruleBundleId)
                            .textFieldStyle(.roundedBorder)
                    }

                    HStack(spacing: 10) {
                        Picker("EQ", selection: $ruleEqPreset) {
                            Text("No change").tag("")
                            ForEach(store.presetsList(for: .eq), id: \.self) { p in
                                Text(p).tag(p)
                            }
                        }
                        .frame(maxWidth: 200)

                        Picker("FX", selection: $ruleFxPreset) {
                            Text("No change").tag("")
                            ForEach(store.presetsList(for: .fx), id: \.self) { p in
                                Text(p).tag(p)
                            }
                        }
                        .frame(maxWidth: 200)

                        Picker("Trigger", selection: $ruleTrigger) {
                            Text("When playing").tag(RuleTrigger.playing)
                            Text("When frontmost").tag(RuleTrigger.frontmost)
                        }
                        .frame(maxWidth: 185)

                        Spacer()

                        let trimmedId = ruleBundleId.trimmingCharacters(in: .whitespacesAndNewlines)
                        Button("Add Rule") {
                            let rule = AppRule(
                                bundle_id: trimmedId,
                                preset: ruleEqPreset.isEmpty ? nil : ruleEqPreset,
                                fx_preset: ruleFxPreset.isEmpty ? nil : ruleFxPreset,
                                trigger: ruleTrigger
                            )
                            store.addAppRule(rule)
                            ui.showHud("Added rule for \(appDisplayName(for: trimmedId))")
                            ruleBundleId = ""
                            ruleEqPreset = ""
                            ruleFxPreset = ""
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(trimmedId.isEmpty || (ruleEqPreset.isEmpty && ruleFxPreset.isEmpty))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
            }
            NativeFooterNote("Rules automatically load an EQ or effects preset when the matching app plays audio or comes to the front.")
        }
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity, alignment: .center)
    }

    private func appDisplayName(for bundleId: String) -> String {
        if let app = store.apps.first(where: { $0.key == bundleId }) {
            return app.label
        }
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleId) {
            return url.deletingPathExtension().lastPathComponent
        }
        return bundleId
    }

    private func appIcon(for bundleId: String) -> NSImage {
        if let app = store.apps.first(where: { $0.key == bundleId }) {
            return store.icon(for: app)
        }
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleId) {
            return NSWorkspace.shared.icon(forFile: url.path)
        }
        return NSImage(systemSymbolName: "app", accessibilityDescription: nil) ?? NSImage()
    }

    private func availableAppChoices() -> [(name: String, bundleId: String)] {
        var seen: Set<String> = []
        var out: [(name: String, bundleId: String)] = []
        for app in store.apps where !app.key.isEmpty && seen.insert(app.key).inserted {
            out.append((app.label, app.key))
        }
        for running in NSWorkspace.shared.runningApplications where running.activationPolicy == .regular {
            guard let bid = running.bundleIdentifier, !bid.isEmpty, seen.insert(bid).inserted else { continue }
            out.append((running.localizedName ?? bid, bid))
        }
        return out.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }
}

// MARK: - Settings Page

struct NativeSettingsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @State private var prefs = UiPrefs.shared
    @AppStorage("teShowGrid") private var showGrid = true
    @State private var customColor = Color.orange

    private let keys: [(String, String)] = [
        ("Turn eqx on or off, from any app", "⌃⌥⌘E"),
        ("Hold to hear the original, from any app", "⌃⌥⌘H"),
        ("Compare A/B, from any app", "⌃⌥⌘B"),
        ("Master volume ±2 dB, from any app", "⌃⌥⌘↑/↓"),
        ("Go to a page", "⌘1–5"),
        ("Settings", "⌘,"),
        ("Hold to hear the original", "Space"),
        ("Undo", "⌘Z"),
        ("Redo", "⇧⌘Z"),
        ("Compare A/B (switch A ↔ B)", "⌘B"),
        ("Stop A/B compare", "⇧⌘B"),
        ("Toggle band inspector", "⌥⌘I"),
        ("Save EQ or effect preset", "⌘S"),
        ("Import EQ preset", "⌘I"),
        ("Copy as ParametricEQ.txt", "⇧⌘C"),
        ("Reset the selected EQ or effects", "⇧⌘⌫"),
    ]

    var body: some View {
        let version = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.1"
        VStack(alignment: .leading, spacing: 0) {
            NativeCard {
                NativeRow {
                    Image(nsImage: Bundle.main.bundleURL.pathExtension == "app"
                        ? NSWorkspace.shared.icon(forFile: Bundle.main.bundlePath)
                        : PixelArt.appIcon(size: 128))
                        .resizable().frame(width: 44, height: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("eqx").font(.system(size: 13, weight: .semibold))
                        Text("System-wide EQ, version \(version)").font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Text(store.connected ? "Running" : "Not running").font(.system(size: 11)).foregroundStyle(.secondary)
                }
            }

            NativeSectionHeader("Appearance")
            NativeCard {
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Interface")
                        Text(prefs.uiStyle.summary).font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Picker("", selection: Binding(get: { prefs.uiStyle }, set: { prefs.setUiStyle($0) })) {
                        Text("Normal").tag(UiStyle.normal)
                        Text("Native macOS").tag(UiStyle.native)
                    }
                    .labelsHidden()
                    .frame(width: 170)
                }
                NativeRowDivider()
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Accent")
                        Text("Marks what is live. The terminal UI uses it too.").font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    HStack(alignment: .bottom, spacing: 10) {
                        Picker("", selection: Binding(
                            get: { prefs.isCustom },
                            set: { isCustom in
                                if isCustom {
                                    prefs.setAccent(customColor.hexString)
                                } else {
                                    prefs.setAccent("system")
                                }
                            }
                        )) {
                            Text("Use macOS accent").tag(false)
                            Text("Custom").tag(true)
                        }
                        .labelsHidden()
                        .pickerStyle(.radioGroup)

                        ColorPicker("", selection: $customColor, supportsOpacity: false)
                            .labelsHidden()
                            .accessibilityLabel("Custom accent color")
                            .onChange(of: customColor) { _, c in prefs.setAccent(c.hexString) }
                    }
                }
            }

            NativeSectionHeader("General")
            NativeCard {
                NativeRow {
                    Text("Start at login")
                    Spacer()
                    Toggle("", isOn: Binding(get: { store.startAtLogin }, set: { store.setStartAtLogin($0) }))
                        .labelsHidden().toggleStyle(.switch)
                }
                NativeRowDivider()
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Match sliders exactly")
                        Text(store.settings.graphic_compensation
                             ? "Graphic EQ: the curve meets each slider."
                             : "Graphic EQ: neighboring bands add up, so the curve can go past a slider.")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(get: { store.settings.graphic_compensation }, set: { store.setGraphicCompensation($0) }))
                        .labelsHidden().toggleStyle(.switch)
                        .accessibilityLabel("Match sliders exactly")
                }
                NativeRowDivider()
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Graph grid")
                        Text(showGrid ? "Grid lines are shown behind the EQ curve." : "Grid lines are hidden.")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Toggle("", isOn: $showGrid)
                        .labelsHidden().toggleStyle(.switch)
                        .accessibilityLabel("Graph grid")
                }
                NativeRowDivider()
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Calls play unprocessed")
                        Text("Zoom, FaceTime and other calls skip EQ and effects so voices stay natural.")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(get: { store.callsBypass }, set: { store.setCallsBypass($0) }))
                        .labelsHidden().toggleStyle(.switch)
                }
                NativeRowDivider()
                NativeRow {
                    HStack(spacing: 8) {
                        Circle()
                            .fill(store.connected ? NativeColors.accent() : Color.secondary.opacity(0.35))
                            .frame(width: 7, height: 7)
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Audio engine")
                            Text(store.connected ? "Running at \(store.sampleRateKhzLabel)." : "Stopped.")
                                .font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Button(store.connected ? "Stop Engine" : "Start Engine") {
                        if store.connected { store.stopEngine() } else { store.perform(.startDaemon) }
                    }
                }
                NativeRowDivider()
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Setup assistant")
                        Text("Interface, permission, headphones and start at login, in four steps.")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Show Again") { ui.sheet = .setup }
                    Button("About eqx") { ui.sheet = .about }
                }
            }

            NativeSectionHeader("Backup & Restore")
            NativeCard {
                NativeRow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Configuration backup")
                        Text("Export or restore presets, corrections, output bindings, and IRs.")
                            .font(.system(size: 11)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Export Backup…") {
                        store.presentExportBackupPanel { msg in ui.showHud(msg) }
                    }
                    Button("Import Backup…") {
                        store.presentImportBackupPanel { msg in ui.showHud(msg) }
                    }
                }
            }

            NativeSectionHeader("Keyboard")
            NativeCard {
                DisclosureGroup("Keyboard Shortcuts") {
                    VStack(spacing: 0) {
                        ForEach(Array(keys.enumerated()), id: \.offset) { idx, row in
                            if idx > 0 { NativeRowDivider() }
                            HStack {
                                Text(row.0)
                                    .font(.system(size: 12))
                                Spacer()
                                Text(row.1)
                                    .font(.system(size: 12).monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }
                            .padding(.vertical, 6)
                        }
                    }
                    .padding(.top, 6)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
            }
        }
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity, alignment: .center)
        .onAppear {
            if let c = Color(hexString: prefs.accent) { customColor = c }
        }
    }
}
