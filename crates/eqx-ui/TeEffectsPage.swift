import SwiftUI

struct TeEffectsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool

    private var chain: [EffectSpec] { store.settings.effects }

    private var selectedIndex: Int {
        min(max(ui.selectedFxIndex, 0), max(0, chain.count - 1))
    }

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        VStack(spacing: 0) {
            // Sub bar (40px)
            HStack(spacing: 14) {
                Text("Effects").font(TeFont.body).foregroundStyle(TeColor.text)
                Text(chain.isEmpty
                     ? "No effects are on."
                     : "Sound goes through these \(chain.count) effect\(chain.count == 1 ? "" : "s") in order, after the EQ and before the limiter.")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .lineLimit(1)
                Spacer()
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
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 8) {
                    ForEach(Array(chain.enumerated()), id: \.offset) { idx, fx in
                        effectTile(fx: fx, index: idx, compact: true)
                    }
                }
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
                TeButton(title: on ? "On" : "Off", isOn: on, hasLed: true, ledOn: on, small: true, width: 56) {
                    ui.selectedFxIndex = index
                    store.setEffectEnabled(at: index, on: !on)
                }
                Spacer(minLength: 2)
                TeButton(title: "←", small: true, disabled: index == 0, helpText: "Move earlier") {
                    store.moveEffect(from: index, by: -1)
                    ui.selectedFxIndex = max(0, index - 1)
                }
                TeButton(title: "→", small: true, disabled: index == chain.count - 1, helpText: "Move later") {
                    store.moveEffect(from: index, by: 1)
                    ui.selectedFxIndex = min(chain.count - 1, index + 1)
                }
                TeButton(title: "Remove", small: true) {
                    let title = fx.title
                    store.removeEffect(at: index)
                    ui.selectedFxIndex = min(ui.selectedFxIndex, max(0, chain.count - 2))
                    ui.showToast("\(title) removed")
                }
            }
        }
        .padding(compact ? 8 : 12)
        .frame(height: compact ? 84 : 190)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(TeColor.canvas)
        .overlay(Rectangle().strokeBorder(sel ? TeColor.text : TeColor.gridZero, lineWidth: sel ? 2 : 1))
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedFxIndex = index }
    }

    private func selectedSettings(effect: EffectSpec, index: Int, inset: CGFloat) -> some View {
        let defaults = effect.kind.makeDefault().params
        return VStack(alignment: .leading, spacing: 10) {
            TeSectionHeader("\(effect.title) settings")
            ForEach(Array(effect.params.enumerated()), id: \.offset) { pIdx, param in
                let role = colorRole(for: effect.kind, paramIndex: pIdx, label: param.label)
                let col = TeColor.param(role)
                let span = max(0.0001, param.range.upperBound - param.range.lowerBound)
                let frac = (param.value - param.range.lowerBound) / span
                let defVal = pIdx < defaults.count ? defaults[pIdx].value : param.value

                HStack(spacing: 16) {
                    Text(param.label)
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.mid)
                        .frame(width: 100, alignment: .leading)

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
                .frame(height: 30)
            }
        }
        .padding(.horizontal, inset)
    }

    private func addEffectDock(inset: CGFloat) -> some View {
        let inChain = Set(chain.map(\.kind))
        let avail = EffectKind.builtins.filter { !inChain.contains($0) }
        return VStack(alignment: .leading, spacing: 10) {
            Text("Add an effect").font(TeFont.body).foregroundStyle(TeColor.dim)
            if avail.isEmpty {
                Text("Every effect is already in the chain.").font(TeFont.body).foregroundStyle(TeColor.dim)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(avail) { kind in
                            Button {
                                store.setEffect(kind, on: true)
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
                    }
                }
            }
        }
        .padding(.horizontal, inset)
        .padding(.top, 12)
        .padding(.bottom, 16)
        .frame(height: 92, alignment: .topLeading)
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
