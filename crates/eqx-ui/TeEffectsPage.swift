import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct TeEffectsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool
    @State private var showAdvanced: Set<Int> = []
    @State private var keyMonitor: Any? = nil

    private var chain: [EffectSpec] { store.settings.effects }

    private var selectedIndex: Int {
        min(max(ui.selectedFxIndex, 0), max(0, chain.count - 1))
    }

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        VStack(spacing: 0) {
            // Sub bar (40px)
            HStack(spacing: 14) {
                let effectsOn = !store.settings.effects_bypass
                TeButton(title: effectsOn ? "Effects on" : "Effects off", isOn: effectsOn, hasLed: true, ledOn: effectsOn,
                         small: true, disabled: !store.canToggleProcessingStages, helpText: "Bypass the entire effects chain, keeping its settings") {
                    store.setEffectsEnabled(!effectsOn)
                }
                .accessibilityLabel("Effects")
                .accessibilityValue(effectsOn ? "On" : "Off")
                Text(!effectsOn ? "Effects are bypassed. Your settings are kept."
                     : chain.isEmpty ? "No effects in the chain."
                     : "\(chain.count) in chain, after EQ and before the limiter.")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .lineLimit(1)
                Spacer()
                if !chain.isEmpty && !narrow {
                    Text("← → select · ⌥← ⌥→ move · ↵ on/off · ⌫ remove")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(TeColor.line).frame(height: 1)

            // Main scrollable chain + selected settings
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    chainSection(inset: inset)

                    if !chain.isEmpty && selectedIndex < chain.count {
                        selectedSettings(effect: chain[selectedIndex], index: selectedIndex, inset: inset)
                    }
                }
                .padding(.top, 18)
                .padding(.bottom, 18)
            }

            Rectangle().fill(TeColor.line).frame(height: 1)
            addEffectDock(inset: inset)
        }
        .onAppear { installKeyMonitor() }
        .onDisappear { removeKeyMonitor() }
    }

    @ViewBuilder
    private func chainSection(inset: CGFloat) -> some View {
        let n = chain.count
        if n == 0 {
            HStack(spacing: 8) {
                endpointCircle("EQ")
                Rectangle().fill(TeColor.faint).frame(height: 1).frame(maxWidth: .infinity)
                Text("Add an effect below.")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                Rectangle().fill(TeColor.faint).frame(height: 1).frame(maxWidth: .infinity)
                endpointCircle("Out")
            }
            .padding(.horizontal, inset)
            .frame(height: 190)
        } else if n <= 3 {
            HStack(spacing: 8) {
                endpointCircle("EQ")
                ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                    chainArrow
                    effectTile(fx: fx, index: idx, compact: false)
                        .frame(maxWidth: wide ? 380 : 300)
                }
                chainArrow
                endpointCircle("Out")
                Spacer(minLength: 0)
            }
            .padding(.horizontal, inset)
            .frame(height: 190)
        } else {
            HStack(spacing: 8) {
                endpointCircle("EQ")
                chainArrow
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 185, maximum: 280), spacing: 8)], spacing: 8) {
                    ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                        effectTile(fx: fx, index: idx, compact: true)
                    }
                }
                .frame(maxWidth: .infinity)
                chainArrow
                endpointCircle("Out")
            }
            .padding(.horizontal, inset)
            .frame(minHeight: 190)
        }
    }

    private func endpointCircle(_ label: String) -> some View {
        Circle()
            .strokeBorder(Color(hex: 0x55555B), lineWidth: 1)
            .overlay(Text(label).font(TeFont.body).foregroundStyle(TeColor.mid))
            .frame(width: 52, height: 52)
    }

    private var chainArrow: some View {
        Canvas { ctx, _ in
            var p = Path()
            p.move(to: CGPoint(x: 0, y: 5)); p.addLine(to: CGPoint(x: 20, y: 5))
            p.move(to: CGPoint(x: 17, y: 1)); p.addLine(to: CGPoint(x: 22, y: 5)); p.addLine(to: CGPoint(x: 17, y: 9))
            ctx.stroke(p, with: .color(Color(hex: 0x7E7E85)), lineWidth: 1.5)
        }
        .frame(width: 24, height: 10)
    }

    private func effectTile(fx: EffectSpec, index: Int, compact: Bool) -> some View {
        let sel = index == selectedIndex
        let on = fx.isEnabled
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                if !compact {
                    TePictogram(kind: .fx(fx.kind), color: on ? TeColor.text : TeColor.dim)
                }
                TeMarquee(text: "\(index + 1). \(fx.title)", font: TeFont.body, color: on ? TeColor.text : TeColor.dim)
            }

            if !compact {
                Text(fx.kind.blurb)
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }

            HStack(spacing: 4) {
                TeButton(title: on ? "On" : "Off", isOn: on, hasLed: true, ledOn: on, small: true, width: compact ? 52 : 56) {
                    ui.selectedFxIndex = index
                    store.setEffectEnabled(at: index, on: !on)
                }
                Spacer(minLength: 2)
                TeButton(title: "‹", small: true, width: compact ? 24 : nil, disabled: index == 0, helpText: "Move earlier (⌥←)") {
                    store.moveEffect(from: index, by: -1)
                    ui.selectedFxIndex = max(0, index - 1)
                }
                TeButton(title: "›", small: true, width: compact ? 24 : nil, disabled: index == chain.count - 1, helpText: "Move later (⌥→)") {
                    store.moveEffect(from: index, by: 1)
                    ui.selectedFxIndex = min(chain.count - 1, index + 1)
                }
                TeButton(title: compact ? "×" : "Remove", small: true, width: compact ? 24 : nil, helpText: "Remove effect (⌫)") {
                    removeEffect(at: index)
                }
            }
        }
        .padding(compact ? 8 : 12)
        .frame(height: compact ? 84 : 190)
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .topLeading)
        .clipped()
        .background(TeColor.canvas)
        .overlay(Rectangle().strokeBorder(sel ? TeColor.text : TeColor.gridZero, lineWidth: sel ? 2 : 1))
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedFxIndex = index }
    }

    private func removeEffect(at index: Int) {
        guard index >= 0 && index < chain.count else { return }
        let title = chain[index].title
        let nextCount = chain.count - 1
        store.removeEffect(at: index)
        ui.selectedFxIndex = min(index, max(0, nextCount - 1))
        ui.showToast("\(title) removed")
    }

    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            guard ui.overlay == nil && ui.manageKind == nil else { return ev }
            if NSApp.keyWindow?.firstResponder is NSTextView { return ev }
            let mods = ev.modifierFlags.intersection([.command, .option, .control, .shift])
            guard !chain.isEmpty else { return ev }
            let idx = selectedIndex

            switch ev.keyCode {
            case 123: // Left
                if mods == .option {
                    if idx > 0 {
                        store.moveEffect(from: idx, by: -1)
                        ui.selectedFxIndex = idx - 1
                    }
                    return nil
                }
                if mods.isEmpty {
                    ui.selectedFxIndex = max(0, idx - 1)
                    return nil
                }
            case 124: // Right
                if mods == .option {
                    if idx < chain.count - 1 {
                        store.moveEffect(from: idx, by: 1)
                        ui.selectedFxIndex = idx + 1
                    }
                    return nil
                }
                if mods.isEmpty {
                    ui.selectedFxIndex = min(chain.count - 1, idx + 1)
                    return nil
                }
            case 126: // Up
                if mods.isEmpty {
                    ui.selectedFxIndex = max(0, idx - 1)
                    return nil
                }
            case 125: // Down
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

    private func selectedSettings(effect: EffectSpec, index: Int, inset: CGFloat) -> some View {
        let allParams = effect.params
        let defaults = effect.kind == .audioUnit ? allParams : effect.kind.makeDefault().params
        let hasAdv = allParams.contains(where: \.advanced)
        let isAdvOpen = showAdvanced.contains(index)
        let visible = allParams.enumerated().filter { !$0.element.advanced || isAdvOpen }
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                TeSectionHeader("\(effect.title) settings")
                Spacer()
                if hasAdv {
                    TeButton(title: isAdvOpen ? "Hide advanced" : "Advanced", isOn: isAdvOpen, small: true) {
                        if isAdvOpen { showAdvanced.remove(index) } else { showAdvanced.insert(index) }
                    }
                }
            }
            TeEffectVisualView(store: store, effect: effect, bypassed: store.settings.effects_bypass)
            if case .Convolver(let conv) = effect {
                HStack(spacing: 12) {
                    Text("Impulse file")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.mid)
                        .frame(width: 112, alignment: .leading)
                    let label = conv.ir_path.isEmpty ? "None selected" : URL(fileURLWithPath: conv.ir_path).lastPathComponent
                    Menu {
                        if !store.irFiles.isEmpty {
                            ForEach(store.irFiles, id: \.self) { file in
                                Button(file) { store.setConvolverIr(at: index, path: file) }
                            }
                            Divider()
                        }
                        Button("Choose .wav file...") { pickIrFile(index: index) }
                        if !conv.ir_path.isEmpty {
                            Divider()
                            Button("Clear", role: .destructive) { store.setConvolverIr(at: index, path: "") }
                        }
                    } label: {
                        Text(label)
                            .font(TeFont.body)
                            .foregroundStyle(conv.ir_path.isEmpty ? TeColor.dim : TeColor.text)
                            .padding(.horizontal, 10)
                            .frame(height: 26)
                            .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .onAppear { store.refreshIrs() }
                    Spacer()
                }
                .frame(height: 30)
            }
            ForEach(visible, id: \.offset) { pIdx, param in
                let role = colorRole(for: effect.kind, paramIndex: pIdx, label: param.label)
                let col = TeColor.param(role)
                let span = max(0.0001, param.range.upperBound - param.range.lowerBound)
                let frac = (param.value - param.range.lowerBound) / span
                let defVal = pIdx < defaults.count ? defaults[pIdx].value : param.value

                HStack(spacing: 16) {
                    Text(param.label)
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.mid)
                        .frame(width: 112, alignment: .leading)

                    if param.isToggle {
                        let on = param.value >= 0.5
                        TeButton(title: on ? "On" : "Off", isOn: on, hasLed: true, ledOn: on, small: true, width: 64) {
                            store.beginUndoGroup()
                            updateParam(effectIndex: index, apply: param.apply, value: on ? 0.0 : 1.0, recordUndo: false)
                        }
                        Spacer()
                    } else {
                        TeSegmentedSlider(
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
                            TeValueControl(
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
                        .frame(width: 140)
                    }
                }
                .frame(height: 30)
            }
        }
        .padding(.horizontal, inset)
    }

    private func addEffectDock(inset: CGFloat) -> some View {
        let canAdd = chain.count < 16
        return VStack(alignment: .leading, spacing: 10) {
            Text("Add an effect").font(TeFont.body).foregroundStyle(TeColor.dim)
            if !canAdd {
                Text("Effect chain is full (16 slots max).").font(TeFont.body).foregroundStyle(TeColor.dim)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(EffectKind.builtins) { kind in
                            Button {
                                store.addEffect(kind)
                                ui.selectedFxIndex = max(0, store.settings.effects.count - 1)
                                ui.showToast("\(kind.title) added")
                            } label: {
                                HStack(spacing: 8) {
                                    TePictogram(kind: .fx(kind), color: TeColor.dim)
                                    Text(kind.title).font(TeFont.body).foregroundStyle(TeColor.text)
                                }
                                .padding(.horizontal, 10)
                                .frame(height: 36)
                                .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .help(kind.blurb)
                        }
                        Menu {
                            if store.audioUnits.isEmpty {
                                Text("No Audio Units found")
                            } else {
                                ForEach(store.audioUnits) { au in
                                    Button(au.name) {
                                        store.addAudioUnit(au)
                                        ui.showToast("\(au.name) added")
                                    }
                                }
                            }
                        } label: {
                            HStack(spacing: 8) {
                                TePictogram(kind: .fx(.audioUnit), color: TeColor.dim)
                                Text("Audio Units").font(TeFont.body).foregroundStyle(TeColor.text)
                            }
                            .padding(.horizontal, 10)
                            .frame(height: 36)
                            .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .onAppear { store.refreshAudioUnits() }
                    }
                }
            }
        }
        .padding(.horizontal, inset)
        .padding(.top, 12)
        .padding(.bottom, 16)
        .frame(height: 92, alignment: .topLeading)
    }

    private func pickIrFile(index: Int) {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.wav]
        p.allowsMultipleSelection = false
        p.canChooseDirectories = false
        if p.runModal() == .OK, let url = p.url {
            store.setConvolverIr(at: index, path: url.path)
        }
    }

    private func updateParam(effectIndex: Int, apply: (inout EffectSpec, Double) -> Void, value: Double, recordUndo: Bool) {
        store.mutate({ s in
            guard effectIndex < s.effects.count else { return }
            apply(&s.effects[effectIndex], value)
        }, recordUndo: recordUndo)
    }

    private func colorRole(for kind: EffectKind, paramIndex: Int, label: String) -> TeColor.Role {
        let l = label.lowercased()
        if l.contains("threshold") || l.contains("below") || l.contains("above") || l.contains("attack") || l.contains("release") {
            return .blue
        }
        if l.contains("ratio") || l.contains("width") || l.contains("mix") || l.contains("clarity") {
            return .white
        }
        return .green
    }
}
