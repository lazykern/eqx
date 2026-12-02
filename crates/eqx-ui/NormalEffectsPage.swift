import AppKit
import SwiftUI
import UniformTypeIdentifiers

private struct FxRecipe: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let kinds: [EffectKind]
}

private let fxRecipes: [FxRecipe] = [
    FxRecipe(
        id: "laptop",
        title: "Laptop Speakers",
        subtitle: "Speaker boost + fuller bass harmonics",
        kinds: [.magicBoost, .bass]
    ),
    FxRecipe(
        id: "night",
        title: "Late-Night Dialogue",
        subtitle: "Even out volume + low-volume loudness",
        kinds: [.compressor, .loudness]
    ),
    FxRecipe(
        id: "headphone",
        title: "Headphone Stage",
        subtitle: "Natural crossfeed + subtle room space",
        kinds: [.crossfeed, .reverb]
    ),
    FxRecipe(
        id: "warm",
        title: "Warm & Smooth",
        subtitle: "Analog tube warmth + gentle de-esser",
        kinds: [.tube, .deEsser]
    ),
]

struct NormalEffectsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var narrow: Bool
    var wide: Bool

    @State private var showAdvanced: Set<Int> = []
    @State private var showAddPicker = false
    @State private var addSearch = ""
    @State private var auParamSearch = ""
    @State private var draggingIndex: Int? = nil
    @State private var dropTargetIndex: Int? = nil
    @State private var keyMonitor: Any? = nil

    private var chain: [EffectSpec] { store.settings.effects }

    private var selectedIndex: Int {
        min(max(ui.selectedFxIndex, 0), max(0, chain.count - 1))
    }

    private var bypassed: Bool { store.settings.effects_bypass }

    var body: some View {
        let inset: CGFloat = narrow ? 16 : 24
        VStack(spacing: 0) {
            subBar(inset: inset)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            if narrow {
                narrowLayout(inset: inset)
            } else {
                splitLayout(inset: inset)
            }
        }
        .onAppear {
            installKeyMonitor()
            store.refreshAudioUnits()
        }
        .onDisappear { removeKeyMonitor() }
        .onChange(of: selectedIndex) { _, _ in
            auParamSearch = ""
        }
    }

    // MARK: - Sub Bar

    private func subBar(inset: CGFloat) -> some View {
        HStack(spacing: 14) {
            let effectsOn = !bypassed
            NormalButton(
                title: effectsOn ? "Effects on" : "Effects off",
                isOn: effectsOn,
                hasLed: true,
                ledOn: effectsOn,
                small: true,
                disabled: !store.canToggleProcessingStages,
                helpText: "Bypass the entire effects chain, keeping its settings"
            ) {
                store.setEffectsEnabled(!effectsOn)
            }
            .accessibilityLabel("Effects")
            .accessibilityValue(effectsOn ? "On" : "Off")

            Text(
                !effectsOn ? "Effects are bypassed. Your settings are kept."
                    : chain.isEmpty ? "No effects in the chain."
                    : "\(chain.count) in chain · after EQ, before limiter"
            )
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.mid)
            .lineLimit(1)

            Spacer()

            if !chain.isEmpty && !narrow {
                Text("↑ ↓ select · ⌥↑ ⌥↓ move · ↵ on/off · ⌫ remove")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, inset)
        .frame(height: 40)
    }

    // MARK: - Desktop Master-Detail Split

    private func splitLayout(inset: CGFloat) -> some View {
        HStack(spacing: 0) {
            rackSidebar
                .frame(width: wide ? 332 : 296)
            Rectangle().fill(NormalColor.line).frame(width: 1)
            inspectorPane(inset: inset)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var rackSidebar: some View {
        VStack(spacing: 0) {
            // Signal-flow header
            HStack(spacing: 6) {
                flowPill("EQ")
                miniArrow
                Text("Chain (\(chain.count)/16)")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.mid)
                Spacer()
                miniArrow
                flowPill("Out")
            }
            .padding(.horizontal, 14)
            .frame(height: 36)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            if chain.isEmpty {
                VStack(spacing: 10) {
                    Spacer()
                    Text("Empty chain")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.mid)
                    Text("Audio flows directly from EQ to Output.")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .multilineTextAlignment(.center)
                    Spacer()
                }
                .padding(16)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                            if idx > 0 {
                                verticalConnector(highlighted: dropTargetIndex == idx)
                            }
                            rackRow(fx: fx, index: idx)
                                .onDrag {
                                    draggingIndex = idx
                                    return NSItemProvider(object: String(idx) as NSString)
                                }
                                .onDrop(
                                    of: [.text],
                                    delegate: FxDropDelegate(
                                        targetIndex: idx,
                                        draggingIndex: $draggingIndex,
                                        dropTargetIndex: $dropTargetIndex,
                                        onMove: { from, to in moveEffect(from: from, to: to) }
                                    )
                                )
                        }
                    }
                    .padding(12)
                }
            }

            Rectangle().fill(NormalColor.line).frame(height: 1)
            addEffectBar(edge: .trailing)
        }
        .background(NormalColor.canvas)
    }

    private func flowPill(_ label: String) -> some View {
        Text(label)
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.mid)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
    }

    private var miniArrow: some View {
        Canvas { ctx, _ in
            var p = Path()
            p.move(to: CGPoint(x: 0, y: 4)); p.addLine(to: CGPoint(x: 12, y: 4))
            p.move(to: CGPoint(x: 9, y: 1)); p.addLine(to: CGPoint(x: 13, y: 4)); p.addLine(to: CGPoint(x: 9, y: 7))
            ctx.stroke(p, with: .color(NormalColor.dim), lineWidth: 1.2)
        }
        .frame(width: 14, height: 8)
    }

    private func verticalConnector(highlighted: Bool) -> some View {
        HStack {
            Canvas { ctx, size in
                let x = size.width * 0.5
                var p = Path()
                p.move(to: CGPoint(x: x, y: 0))
                p.addLine(to: CGPoint(x: x, y: size.height - 2))
                p.move(to: CGPoint(x: x - 3, y: size.height - 5))
                p.addLine(to: CGPoint(x: x, y: size.height - 1))
                p.addLine(to: CGPoint(x: x + 3, y: size.height - 5))
                ctx.stroke(p, with: .color(highlighted ? NormalColor.accent() : NormalColor.faint), lineWidth: highlighted ? 1.8 : 1.2)
            }
            .frame(width: 24, height: 14)
            Spacer()
        }
        .padding(.leading, 14)
    }

    private func rackRow(fx: EffectSpec, index: Int) -> some View {
        let sel = index == selectedIndex
        let on = fx.isEnabled
        let effectiveOn = on && !bypassed

        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text("\(index + 1)")
                    .font(NormalFont.body)
                    .foregroundStyle(sel ? NormalColor.text : NormalColor.dim)
                    .frame(width: 16, alignment: .leading)

                NormalPictogram(kind: .fx(fx.kind), color: effectiveOn ? NormalColor.text : NormalColor.dim)

                VStack(alignment: .leading, spacing: 2) {
                    NormalMarquee(
                        text: fx.title,
                        font: NormalFont.body,
                        color: effectiveOn ? NormalColor.text : NormalColor.dim
                    )
                    Text(fx.summaryLine)
                        .font(NormalFont.body)
                        .foregroundStyle(effectiveOn ? NormalColor.mid : NormalColor.dim)
                        .lineLimit(1)
                }

                Spacer(minLength: 4)
            }

            HStack(spacing: 4) {
                NormalButton(
                    title: on ? "On" : "Off",
                    isOn: on,
                    hasLed: true,
                    ledOn: effectiveOn,
                    small: true,
                    width: 50
                ) {
                    ui.selectedFxIndex = index
                    store.setEffectEnabled(at: index, on: !on)
                }

                Spacer(minLength: 2)

                NormalButton(title: "↑", small: true, width: 22, disabled: index == 0, helpText: "Move earlier (⌥↑)") {
                    moveEffect(from: index, to: index - 1)
                }
                NormalButton(title: "↓", small: true, width: 22, disabled: index == chain.count - 1, helpText: "Move later (⌥↓)") {
                    moveEffect(from: index, to: index + 1)
                }
                NormalButton(title: "×", small: true, width: 22, helpText: "Remove effect (⌫)") {
                    removeEffect(at: index)
                }
            }
        }
        .padding(9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(sel ? NormalColor.sel : NormalColor.canvas)
        .overlay(
            Rectangle().strokeBorder(
                dropTargetIndex == index ? NormalColor.accent()
                    : sel ? NormalColor.text : NormalColor.gridZero,
                lineWidth: sel || dropTargetIndex == index ? 2 : 1
            )
        )
        .opacity(bypassed ? 0.55 : 1.0)
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedFxIndex = index }
    }

    private func addEffectBar(edge: Edge) -> some View {
        let canAdd = chain.count < 16
        return HStack(spacing: 8) {
            NormalButton(
                title: canAdd ? "+ Add effect" : "Chain full (16/16)",
                isOn: showAddPicker,
                small: false,
                disabled: !canAdd
            ) {
                addSearch = ""
                showAddPicker.toggle()
            }
            .frame(maxWidth: .infinity)
            .popover(isPresented: $showAddPicker, arrowEdge: edge) {
                addEffectPopover
            }
        }
        .padding(12)
    }

    // MARK: - Narrow Fallback Layout

    private func narrowLayout(inset: CGFloat) -> some View {
        VStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    flowPill("EQ")
                    ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                        miniArrow
                        narrowTile(fx: fx, index: idx)
                    }
                    miniArrow
                    let canAdd = chain.count < 16
                    NormalButton(title: "+ Add", isOn: showAddPicker, small: true, disabled: !canAdd) {
                        addSearch = ""
                        showAddPicker.toggle()
                    }
                    .popover(isPresented: $showAddPicker, arrowEdge: .bottom) {
                        addEffectPopover
                    }
                    miniArrow
                    flowPill("Out")
                }
                .padding(.horizontal, inset)
                .padding(.vertical, 12)
            }
            .frame(height: 92)
            Rectangle().fill(NormalColor.line).frame(height: 1)
            inspectorPane(inset: inset)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func narrowTile(fx: EffectSpec, index: Int) -> some View {
        let sel = index == selectedIndex
        let on = fx.isEnabled
        let effectiveOn = on && !bypassed

        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                NormalPictogram(kind: .fx(fx.kind), color: effectiveOn ? NormalColor.text : NormalColor.dim)
                NormalMarquee(text: "\(index + 1). \(fx.title)", font: NormalFont.body, color: effectiveOn ? NormalColor.text : NormalColor.dim)
            }
            HStack(spacing: 4) {
                NormalButton(title: on ? "On" : "Off", isOn: on, hasLed: true, ledOn: effectiveOn, small: true, width: 46) {
                    ui.selectedFxIndex = index
                    store.setEffectEnabled(at: index, on: !on)
                }
                Spacer(minLength: 2)
                NormalButton(title: "‹", small: true, width: 22, disabled: index == 0) {
                    moveEffect(from: index, to: index - 1)
                }
                NormalButton(title: "›", small: true, width: 22, disabled: index == chain.count - 1) {
                    moveEffect(from: index, to: index + 1)
                }
                NormalButton(title: "×", small: true, width: 22) {
                    removeEffect(at: index)
                }
            }
        }
        .padding(8)
        .frame(width: 184, height: 68)
        .background(sel ? NormalColor.sel : NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(sel ? NormalColor.text : NormalColor.gridZero, lineWidth: sel ? 2 : 1))
        .opacity(bypassed ? 0.55 : 1.0)
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedFxIndex = index }
    }

    // MARK: - Inspector Pane (Right / Bottom)

    @ViewBuilder
    private func inspectorPane(inset: CGFloat) -> some View {
        if chain.isEmpty {
            emptyInspector(inset: inset)
        } else if selectedIndex < chain.count {
            let effect = chain[selectedIndex]
            selectedInspector(effect: effect, index: selectedIndex, inset: inset)
        }
    }

    private func emptyInspector(inset: CGFloat) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                VStack(alignment: .leading, spacing: 6) {
                    NormalSectionHeader("Shape your sound")
                    Text("Effects run in series after the EQ and before the safety limiter.")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.mid)
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("Quick-start chains")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)

                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 220, maximum: 340), spacing: 10)], spacing: 10) {
                        ForEach(fxRecipes) { recipe in
                            Button {
                                applyRecipe(recipe)
                            } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    HStack(spacing: 8) {
                                        ForEach(recipe.kinds, id: \.self) { kind in
                                            NormalPictogram(kind: .fx(kind), color: NormalColor.text)
                                        }
                                        Spacer()
                                        Text("Apply")
                                            .font(NormalFont.body)
                                            .foregroundStyle(NormalColor.accent())
                                    }
                                    Text(recipe.title)
                                        .font(NormalFont.body)
                                        .foregroundStyle(NormalColor.text)
                                    Text(recipe.subtitle)
                                        .font(NormalFont.body)
                                        .foregroundStyle(NormalColor.dim)
                                        .lineLimit(2)
                                        .multilineTextAlignment(.leading)
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(NormalColor.canvas)
                                .overlay(Rectangle().strokeBorder(NormalColor.gridZero, lineWidth: 1))
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if narrow {
                    NormalButton(title: "+ Add individual effect", small: false) {
                        addSearch = ""
                        showAddPicker = true
                    }
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(inset)
        }
    }

    private func selectedInspector(effect: EffectSpec, index: Int, inset: CGFloat) -> some View {
        let allParams = effect.params
        let defaults = effect.kind == .audioUnit ? allParams : effect.kind.makeDefault().params
        let advCount = allParams.filter(\.advanced).count
        let hasAdv = advCount > 0
        let isAdvOpen = showAdvanced.contains(index)
        let query = auParamSearch.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let visible = allParams.enumerated().filter { _, param in
            let advOk = !param.advanced || isAdvOpen
            let searchOk = effect.kind != .audioUnit || query.isEmpty || param.label.lowercased().contains(query)
            return advOk && searchOk
        }

        return ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                // Header
                HStack(alignment: .top, spacing: 12) {
                    NormalPictogram(kind: .fx(effect.kind), color: (!bypassed && effect.isEnabled) ? NormalColor.text : NormalColor.dim)
                        .padding(.top, 2)

                    VStack(alignment: .leading, spacing: 3) {
                        Text("\(index + 1). \(effect.title)")
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.text)
                        Text(effect.kind.blurb)
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.mid)
                    }

                    Spacer(minLength: 8)

                    if effect.kind != .audioUnit {
                        NormalButton(title: "Reset", small: true, helpText: "Reset \(effect.title) parameters to defaults") {
                            resetEffect(at: index)
                        }
                    }
                }

                // Live Visualizer
                NormalEffectVisualView(store: store, effect: effect, bypassed: bypassed)

                // Convolver IR selector
                if case .Convolver(let conv) = effect {
                    convolverRow(conv: conv, index: index)
                }

                // Audio Unit parameter filter when > 8 params
                if effect.kind == .audioUnit && allParams.count > 8 {
                    HStack(spacing: 8) {
                        Text("Filter")
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.dim)
                            .frame(width: 112, alignment: .leading)
                        TextField("Search \(allParams.count) parameters...", text: $auParamSearch)
                            .textFieldStyle(.plain)
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.text)
                            .padding(.horizontal, 8)
                            .frame(height: 24)
                            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                        if !auParamSearch.isEmpty {
                            NormalButton(title: "Clear", small: true) { auParamSearch = "" }
                        }
                    }
                }

                // Parameter rows
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(visible, id: \.offset) { pIdx, param in
                        let role = colorRole(for: effect.kind, paramIndex: pIdx, label: param.label)
                        let col = NormalColor.param(role)
                        let span = max(0.0001, param.range.upperBound - param.range.lowerBound)
                        let frac = (param.value - param.range.lowerBound) / span
                        let defVal = pIdx < defaults.count ? defaults[pIdx].value : param.value

                        HStack(spacing: 16) {
                            Text(param.label)
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.mid)
                                .frame(width: 112, alignment: .leading)

                            if param.isToggle {
                                let on = param.value >= 0.5
                                NormalButton(title: on ? "On" : "Off", isOn: on, hasLed: true, ledOn: on, small: true, width: 64) {
                                    store.beginUndoGroup()
                                    updateParam(effectIndex: index, apply: param.apply, value: on ? 0.0 : 1.0, recordUndo: false)
                                }
                                Spacer()
                            } else {
                                NormalSegmentedSlider(
                                    segments: 48,
                                    fraction: frac,
                                    color: col,
                                    onBeginUndo: { store.beginUndoGroup() },
                                    onChangeFraction: { t in
                                        let val = param.range.lowerBound + t * span
                                        updateParam(effectIndex: index, apply: param.apply, value: val, recordUndo: false)
                                    },
                                    onReset: {
                                        updateParam(effectIndex: index, apply: param.apply, value: defVal, recordUndo: false)
                                    }
                                )

                                HStack {
                                    Spacer()
                                    NormalValueControl(
                                        displayText: param.display(param.value),
                                        editInitialText: String(format: "%.1f", param.value),
                                        color: col,
                                        onBeginUndo: { store.beginUndoGroup() },
                                        onDeltaSteps: { steps in
                                            let step = span / 48.0
                                            let next = (param.value + steps * step).clamped(to: param.range)
                                            updateParam(effectIndex: index, apply: param.apply, value: next, recordUndo: false)
                                        },
                                        onCommitNumber: { raw in
                                            let mapped = (param.range.upperBound <= 2.0 && raw > 2.0) ? (raw / 100.0) : raw
                                            updateParam(effectIndex: index, apply: param.apply, value: mapped.clamped(to: param.range), recordUndo: false)
                                        },
                                        onReset: {
                                            updateParam(effectIndex: index, apply: param.apply, value: defVal, recordUndo: false)
                                        }
                                    )
                                }
                                .frame(width: 132)
                            }
                        }
                        .frame(height: 30)
                    }
                    if hasAdv {
                        Button {
                            if isAdvOpen { showAdvanced.remove(index) } else { showAdvanced.insert(index) }
                        } label: {
                            HStack(spacing: 6) {
                                Text(isAdvOpen ? "Hide advanced parameters" : "+ \(advCount) advanced parameter\(advCount == 1 ? "" : "s")")
                                    .font(NormalFont.body)
                                    .foregroundStyle(NormalColor.accent())
                                Spacer()
                            }
                            .frame(height: 28)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(inset)
        }
    }

    private func convolverRow(conv: ConvolverParams, index: Int) -> some View {
        HStack(spacing: 12) {
            Text("Impulse file")
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.mid)
                .frame(width: 112, alignment: .leading)
            let label = conv.ir_path.isEmpty ? "None selected" : URL(fileURLWithPath: conv.ir_path).lastPathComponent
            NormalMenuButton {
                if !store.irFiles.isEmpty {
                    ForEach(store.irFiles, id: \.self) { file in
                        NormalMenuOption(title: file, isSelected: conv.ir_path == file) {
                            store.setConvolverIr(at: index, path: file)
                        }
                    }
                    Divider()
                }
                Button("Choose IR file (.wav, .aiff, .irs)…") { pickIrFile(index: index) }
                if !conv.ir_path.isEmpty {
                    Divider()
                    Button("Clear", role: .destructive) { store.setConvolverIr(at: index, path: "") }
                }
            } label: {
                Text(label)
                    .font(NormalFont.body)
                    .foregroundStyle(conv.ir_path.isEmpty ? NormalColor.dim : NormalColor.text)
            }
            .onAppear { store.refreshIrs() }
            Spacer()
        }
        .frame(height: 30)
    }

    // MARK: - Categorized Add Effect Popover

    private var addEffectPopover: some View {
        let q = addSearch.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return VStack(alignment: .leading, spacing: 10) {
            TextField("Search effects...", text: $addSearch)
                .textFieldStyle(.plain)
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.text)
                .padding(.horizontal, 8)
                .frame(height: 26)
                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(EffectCategory.allCases) { category in
                        let items = category.kinds.filter {
                            q.isEmpty || $0.title.lowercased().contains(q) || $0.blurb.lowercased().contains(q)
                        }
                        if !items.isEmpty {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(category.title.uppercased())
                                    .font(NormalFont.body)
                                    .foregroundStyle(NormalColor.dim)
                                    .padding(.bottom, 2)

                                ForEach(items) { kind in
                                    addPickerRow(kind: kind)
                                }
                            }
                        }
                    }

                    let matchingAus = store.audioUnits.filter {
                        q.isEmpty || $0.name.lowercased().contains(q)
                    }
                    if !matchingAus.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("AUDIO UNITS")
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.dim)
                                .padding(.bottom, 2)

                            ForEach(matchingAus) { au in
                                Button {
                                    store.addAudioUnit(au)
                                    showAddPicker = false
                                    ui.showToast("\(au.name) added")
                                } label: {
                                    HStack(spacing: 8) {
                                        NormalPictogram(kind: .fx(.audioUnit), color: NormalColor.dim)
                                        Text(au.name)
                                            .font(NormalFont.body)
                                            .foregroundStyle(NormalColor.text)
                                        Spacer()
                                    }
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 6)
                                    .overlay(Rectangle().strokeBorder(NormalColor.line, lineWidth: 1))
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 380)
        }
        .padding(12)
        .frame(width: 340)
        .background(NormalColor.canvas)
    }

    private func addPickerRow(kind: EffectKind) -> some View {
        let countInChain = chain.filter { $0.kind == kind }.count
        return Button {
            store.addEffect(kind)
            ui.selectedFxIndex = max(0, store.settings.effects.count - 1)
            showAddPicker = false
            ui.showToast("\(kind.title) added")
        } label: {
            HStack(alignment: .top, spacing: 8) {
                NormalPictogram(kind: .fx(kind), color: countInChain > 0 ? NormalColor.accent() : NormalColor.dim)
                    .padding(.top, 1)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(kind.title)
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.text)
                        if countInChain > 0 {
                            Text(countInChain > 1 ? "×\(countInChain)" : "In chain")
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.accent())
                        }
                    }
                    Text(kind.blurb)
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }
                Spacer(minLength: 4)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .overlay(Rectangle().strokeBorder(NormalColor.line, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    // MARK: - Actions & State Helpers

    private func applyRecipe(_ recipe: FxRecipe) {
        store.beginUndoGroup(label: recipe.title)
        for kind in recipe.kinds where store.settings.effects.count < 16 {
            store.mutate({ s in s.effects.append(kind.makeDefault()) }, recordUndo: false)
        }
        ui.selectedFxIndex = 0
        ui.showToast("\(recipe.title) applied", undo: { store.undo() })
    }

    private func resetEffect(at index: Int) {
        guard index >= 0 && index < chain.count else { return }
        let current = chain[index]
        guard current.kind != .audioUnit else { return }
        var fresh = current.kind.makeDefault()
        fresh.isEnabled = current.isEnabled
        store.mutate { s in
            guard index < s.effects.count else { return }
            s.effects[index] = fresh
        }
        ui.showToast("\(current.title) reset", undo: { store.undo() })
    }

    private func removeEffect(at index: Int) {
        guard index >= 0 && index < chain.count else { return }
        let title = chain[index].title
        let nextCount = chain.count - 1
        store.removeEffect(at: index)
        showAdvanced = Set(showAdvanced.compactMap { i in
            if i == index { return nil }
            return i > index ? i - 1 : i
        })
        ui.selectedFxIndex = min(index, max(0, nextCount - 1))
        ui.showToast("\(title) removed", undo: { store.undo() })
    }

    private func moveEffect(from: Int, to: Int) {
        guard from != to, from >= 0, from < chain.count, to >= 0, to < chain.count else { return }
        store.mutate { s in
            guard from < s.effects.count, to < s.effects.count else { return }
            let item = s.effects.remove(at: from)
            s.effects.insert(item, at: to)
        }
        showAdvanced = Set(showAdvanced.map { i in
            if i == from { return to }
            if from < to && i > from && i <= to { return i - 1 }
            if from > to && i >= to && i < from { return i + 1 }
            return i
        })
        if selectedIndex == from {
            ui.selectedFxIndex = to
        } else if from < to && selectedIndex > from && selectedIndex <= to {
            ui.selectedFxIndex = selectedIndex - 1
        } else if from > to && selectedIndex >= to && selectedIndex < from {
            ui.selectedFxIndex = selectedIndex + 1
        }
    }

    private func pickIrFile(index: Int) {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.wav, .aiff] + ["aif", "irs"].compactMap { UTType(filenameExtension: $0) }
        p.allowsMultipleSelection = false
        p.canChooseDirectories = false
        if p.runModal() == .OK, let url = p.url {
            store.importIr(from: url) { stored in
                if let stored {
                    store.setConvolverIr(at: index, path: stored)
                    ui.showToast("Imported \(stored)")
                }
            }
        }
    }

    private func updateParam(effectIndex: Int, apply: (inout EffectSpec, Double) -> Void, value: Double, recordUndo: Bool) {
        store.mutate({ s in
            guard effectIndex < s.effects.count else { return }
            apply(&s.effects[effectIndex], value)
        }, recordUndo: recordUndo)
    }

    private func colorRole(for kind: EffectKind, paramIndex: Int, label: String) -> NormalColor.Role {
        let l = label.lowercased()
        if l.contains("threshold") || l.contains("below") || l.contains("above") || l.contains("attack") || l.contains("release") {
            return .blue
        }
        if l.contains("ratio") || l.contains("width") || l.contains("mix") || l.contains("clarity") {
            return .white
        }
        return .green
    }

    // MARK: - Keyboard Navigation

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            guard ui.overlay == nil && ui.manageKind == nil && !showAddPicker else { return ev }
            if NSApp.keyWindow?.firstResponder is NSTextView { return ev }
            let mods = ev.modifierFlags.intersection([.command, .option, .control, .shift])
            guard !chain.isEmpty else { return ev }
            let idx = selectedIndex

            switch ev.keyCode {
            case 123, 126: // Left or Up
                if mods == .option {
                    if idx > 0 { moveEffect(from: idx, to: idx - 1) }
                    return nil
                }
                if mods.isEmpty {
                    ui.selectedFxIndex = max(0, idx - 1)
                    return nil
                }
            case 124, 125: // Right or Down
                if mods == .option {
                    if idx < chain.count - 1 { moveEffect(from: idx, to: idx + 1) }
                    return nil
                }
                if mods.isEmpty {
                    ui.selectedFxIndex = min(chain.count - 1, idx + 1)
                    return nil
                }
            case 36, 76: // Return / Enter
                if mods.isEmpty {
                    store.setEffectEnabled(at: idx, on: !chain[idx].isEnabled)
                    return nil
                }
            case 51, 117: // Backspace / Forward Delete
                if mods.isEmpty {
                    removeEffect(at: idx)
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

private struct FxDropDelegate: DropDelegate {
    let targetIndex: Int
    @Binding var draggingIndex: Int?
    @Binding var dropTargetIndex: Int?
    let onMove: (Int, Int) -> Void

    func dropEntered(info: DropInfo) {
        if draggingIndex != nil && draggingIndex != targetIndex {
            dropTargetIndex = targetIndex
        }
    }

    func dropExited(info: DropInfo) {
        if dropTargetIndex == targetIndex {
            dropTargetIndex = nil
        }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: .move)
    }

    func performDrop(info: DropInfo) -> Bool {
        defer {
            draggingIndex = nil
            dropTargetIndex = nil
        }
        guard let from = draggingIndex, from != targetIndex else { return false }
        onMove(from, targetIndex)
        return true
    }
}
