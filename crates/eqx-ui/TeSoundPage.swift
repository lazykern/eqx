import AppKit
import SwiftUI

struct TeSoundPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool

    @AppStorage("teShowGrid") private var showGrid = true
    @State private var typePickerAnchor = TeAnchorRef()

    private var mode: SoundMode { store.eqType.soundMode }

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        VStack(spacing: 0) {
            subBar(inset: inset)
            Rectangle().fill(TeColor.line).frame(height: 1)

            infoBar(inset: inset)
            Rectangle().fill(TeColor.line).frame(height: 1)

            GeometryReader { geo in
                let avail = max(240, geo.size.height)
                if mode == .parametric {
                    if ui.paramViewMode == .table {
                        let gh = (avail * 0.55).rounded()
                        VStack(spacing: 0) {
                            TeEqGraphView(store: store, ui: ui, dbRange: ui.dbRange, interactive: true, showGrid: showGrid, narrow: narrow, inset: inset)
                                .frame(height: gh)
                            TeParametricTable(store: store, dbRange: ui.dbRange, narrow: narrow, inset: inset)
                                .frame(height: avail - gh)
                        }
                    } else {
                        let ih: CGFloat = 104
                        VStack(spacing: 0) {
                            TeEqGraphView(store: store, ui: ui, dbRange: ui.dbRange, interactive: true, showGrid: showGrid, narrow: narrow, inset: inset)
                                .frame(height: max(120, avail - ih))
                            TeParametricInspector(store: store, ui: ui, narrow: narrow, inset: inset)
                                .frame(height: ih)
                        }
                    }
                } else if mode == .graphic {
                    let bh = min(368, max(180, avail - 130))
                    VStack(spacing: 0) {
                        TeEqGraphView(store: store, ui: ui, dbRange: ui.dbRange, interactive: false, showGrid: showGrid, narrow: narrow, inset: inset)
                            .frame(height: max(110, avail - bh))
                        TeGraphicBars(store: store, ui: ui, narrow: narrow, inset: inset, height: bh)
                            .frame(height: bh)
                    }
                } else {
                    let ch = min(300, max(160, avail - 140))
                    VStack(spacing: 0) {
                        TeEqGraphView(store: store, ui: ui, dbRange: ui.dbRange, interactive: false, showGrid: showGrid, narrow: narrow, inset: inset)
                            .frame(height: max(120, avail - ch))
                        TeToneDials(store: store, inset: inset, height: ch)
                            .frame(height: ch)
                    }
                }
            }
        }
        .onChange(of: ui.openTypePickerTrigger) { _, _ in
            openTypePicker()
        }
    }

    // MARK: - Sub Bar (40px)

    private func subBar(inset: CGFloat) -> some View {
        HStack(spacing: narrow ? 12 : 18) {
            let eqOn = !store.settings.eq_bypass
            TeButton(title: eqOn ? "EQ on" : "EQ off", isOn: eqOn, hasLed: true, ledOn: eqOn, small: true,
                     disabled: !store.canToggleProcessingStages, helpText: "Bypass only the EQ, keeping its settings") {
                store.setEqEnabled(!eqOn)
            }
            .accessibilityLabel("Equalizer")
            .accessibilityValue(eqOn ? "On" : "Off")

            HStack(spacing: 10) {
                Text("EQ type")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                    .fixedSize()
                Text(store.eqType.label)
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.text)
                    .frame(minWidth: 84, alignment: .leading)
                    .fixedSize(horizontal: true, vertical: false)
                TeButton(title: "Change…", small: true, disabled: !store.connected, helpText: "Change which EQ type plays") {
                    openTypePicker()
                }
                .background(TeWindowRectReader(anchor: typePickerAnchor))
                if (store.settings.bypass || store.deviceBypass) && store.connected {
                    Text("(\(store.eqOffReason))")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 8)

            if store.deviceBypass {
                statusTag("eqx is off for this output")
            } else if store.settings.bypass {
                statusTag("eqx is off")
            } else if store.holdBypass {
                statusTag("Playing the original")
            }

            if !narrow {
                HStack(spacing: 8) {
                    Canvas { ctx, size in
                        var p = Path()
                        p.move(to: CGPoint(x: 0, y: size.height / 2))
                        p.addLine(to: CGPoint(x: size.width, y: size.height / 2))
                        ctx.stroke(p, with: .color(TeColor.corrStroke), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                    }
                    .frame(width: 22, height: 4)
                    Text((store.settings.activeCorrection != nil) ? "Headphone correction" : "No headphone correction")
                        .font(TeFont.body)
                        .foregroundStyle(TeColor.dim)
                        .lineLimit(1)
                }
            }

            if mode == .parametric {
                HStack(spacing: 6) {
                    Text("View").font(TeFont.body).foregroundStyle(TeColor.dim)
                    TeButton(title: "Chips", isOn: ui.paramViewMode == .chips, small: true, width: 58) {
                        ui.paramViewMode = .chips
                    }
                    TeButton(title: "Table", isOn: ui.paramViewMode == .table, small: true, width: 58) {
                        ui.paramViewMode = .table
                    }
                }
            }

            TeDropdownButton(
                title: "Graph range",
                items: {
                    [6.0, 12.0, 24.0].map { r in
                        TeDropdownItem(label: "±\(Int(r)) dB", value: "\(Int(r))", isSelected: abs(ui.dbRange - r) < 0.1)
                    }
                },
                menuWidth: 180
            ) { val in
                if let r = Double(val) {
                    ui.dbRange = r
                }
            } label: {
                Text("\(narrow ? "" : "Graph range ")±\(Int(ui.dbRange)) dB")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.text)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, inset)
        .frame(height: 40)
    }

    private func statusTag(_ text: String) -> some View {
        Text(text)
            .font(TeFont.body)
            .foregroundStyle(TeColor.text)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .background(TeColor.faint)
    }

    // MARK: - Mode Info Bar (40px)

    private func infoBar(inset: CGFloat) -> some View {
        let uncompGraphic = mode == .graphic && !store.settings.graphic_compensation
        return HStack(spacing: 12) {
            Text(uncompGraphic
                 ? "Match sliders exactly is off, so neighbouring bands add up."
                 : "Only the selected EQ plays. The others keep their settings.")
                .font(TeFont.body)
                .foregroundStyle(TeColor.mid)
                .lineLimit(1)
            Spacer(minLength: 8)
            if uncompGraphic {
                TeButton(title: "Change in Settings", small: true) {
                    NotificationCenter.default.post(name: .eqxOpenSettings, object: nil)
                }
            }
            if mode != .parametric {
                TeButton(
                    title: "Copy to Parametric",
                    small: true,
                    helpText: "Copies the current bands into Parametric and switches to it. \(store.eqType.label) stays as it is."
                ) {
                    store.copyToParametric()
                }
            }
        }
        .padding(.horizontal, inset)
        .frame(height: 40)
    }

    private func openTypePicker() {
        guard store.connected else { return }
        let (rect, win) = typePickerAnchor.screenRect()
        guard rect.width > 0 else { return }
        let items = EqType.pickerOrder.map { t in
            TeDropdownItem(
                label: t.label,
                value: t.rawValue,
                description: t.pickerDescription,
                note: store.isEqTypeFlat(t) ? "flat" : nil,
                isSelected: t == store.eqType
            )
        }
        TeDropdownCoordinator.shared.show(
            anchorRectInScreen: rect,
            hostWindow: win,
            title: "EQ type",
            items: items,
            width: 340,
            labelColumnWidth: 92,
            useCheckmark: true,
            footerText: "Each type keeps its own settings. Only the selected one plays."
        ) { val in
            if let t = EqType(rawValue: val) {
                store.setEqType(t)
            }
        }
    }
}

// MARK: - Graph View

struct TeEqGraphView: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var dbRange: Double
    var interactive: Bool
    var showGrid: Bool
    var narrow: Bool
    var inset: CGFloat

    @State private var hoveredBandIndex: Int? = nil
    @State private var draggingIndex: Int? = nil
    @State private var dragStart: (freq: Double, gain: Double, point: CGPoint)? = nil

    private let gutterW: CGFloat = 52
    private let axisH: CGFloat = 24
    private let frequencies: [Double] = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]
    private let axisLabels: [Double] = [50, 100, 200, 500, 1000, 2000, 5000, 10000]

    private func xOf(_ f: Double, _ w: CGFloat) -> CGFloat {
        CGFloat(log10(max(20, f) / 20.0) / 3.0) * w
    }

    private func fOf(_ x: CGFloat, _ w: CGFloat) -> Double {
        let t = min(max(Double(x / max(w, 1)), 0), 1)
        return 20.0 * pow(1000.0, t)
    }

    private func yOf(_ g: Double, _ h: CGFloat) -> CGFloat {
        h / 2.0 - CGFloat(g / dbRange) * max(1, h / 2.0 - 18.0)
    }

    private func gOf(_ y: CGFloat, _ h: CGFloat) -> Double {
        Double(h / 2.0 - y) / Double(max(1, h / 2.0 - 18.0)) * dbRange
    }

    private func curvePoints(bands: [BandParams], count: Int) -> [Double] {
        let active = bands.filter(\.enabled)
        return (0..<count).map { i in
            let f = 20.0 * pow(1000.0, Double(i) / Double(max(count - 1, 1)))
            return active.reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
        }
    }

    private func effectiveEqCurveBands() -> [BandParams] {
        let bands = store.settings.bands
        if store.eqType.graphicCount != nil,
           store.settings.graphic_compensation,
           store.graphicCompensated {
            let gains = store.effectiveGraphicGains
            if gains.count == bands.count {
                return zip(bands, gains).map { b, g in
                    var copy = b; copy.gain_db = g; return copy
                }
            }
        }
        if let soloIdx = store.settings.solo_band, soloIdx >= 0, soloIdx < bands.count {
            return [bands[soloIdx]]
        }
        return bands.filter(\.enabled)
    }

    var body: some View {
        GeometryReader { outer in
            let totalW = max(200, outer.size.width - inset * 2)
            let totalH = max(80, outer.size.height - 10)
            let pw = max(100, totalW - gutterW)
            let ph = max(50, totalH - axisH)
            let bypass = store.settings.bypass || store.holdBypass || store.deviceBypass
            let step = dbRange / 2.0
            let ticks: [Double] = [-dbRange, -step, 0, step, dbRange]

            ZStack(alignment: .topLeading) {
                // Y-axis gutter
                ZStack(alignment: .topTrailing) {
                    ForEach(ticks, id: \.self) { v in
                        Text("\(v > 0 ? "+" : (v < 0 ? "−" : ""))\(Int(abs(v).rounded())) dB")
                            .font(TeFont.body)
                            .foregroundStyle(Color(hex: 0x7E7E85))
                            .position(x: gutterW - 28, y: yOf(v, ph))
                    }
                }
                .frame(width: gutterW, height: ph)

                // Plot surface
                ZStack(alignment: .topLeading) {
                    Canvas { ctx, size in
                        drawPlot(ctx: ctx, size: size, bypass: bypass, ticks: ticks)
                    }
                    .contentShape(Rectangle())
                    .gesture(
                        SpatialTapGesture(count: 2)
                            .onEnded { value in
                                guard interactive else { return }
                                let newFreq = fOf(value.location.x, pw).clamped(to: 20...20000)
                                let newGain = (gOf(value.location.y, ph) * 2.0).rounded() / 2.0
                                let clampedGain = newGain.clamped(to: -dbRange...dbRange)
                                store.addBand(BandParams(kind: .Peak, freq: newFreq, gain_db: clampedGain, q: 1.4))
                                if let idx = store.settings.bands.firstIndex(where: { abs($0.freq - newFreq) < 0.01 && abs($0.gain_db - clampedGain) < 0.01 }) {
                                    store.selectedBandIndex = idx
                                }
                            }
                    )

                    if interactive {
                        nodesOverlay(pw: pw, ph: ph, bypass: bypass || store.settings.eq_bypass)
                    }

                    if !interactive && store.eqType.graphicCount != nil && ui.graphicHintUntil > Date() {
                        Text("Frequencies are fixed in Graphic. Use Copy to Parametric to move bands.")
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.text)
                            .padding(.horizontal, 10)
                            .frame(height: 22)
                            .background(TeColor.canvas)
                            .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                            .position(x: pw / 2, y: 37)
                    }

                    if store.deviceBypass {
                        Text("eqx is off for \(store.currentOutputName). Sound plays unprocessed.")
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.mid)
                            .position(x: pw / 2, y: ph / 2 - 12)
                    }
                }
                .frame(width: pw, height: ph)
                .coordinateSpace(name: "plot")
                .background(TeColor.canvas)
                .overlay(Rectangle().strokeBorder(TeColor.line, lineWidth: 1))
                .simultaneousGesture(
                    DragGesture(minimumDistance: 0, coordinateSpace: .local)
                        .onChanged { value in
                            if !interactive && store.eqType.graphicCount != nil && abs(value.translation.width) > 14 {
                                ui.showLockedHint()
                            }
                        }
                )
                .offset(x: gutterW)

                // X-axis
                ZStack(alignment: .topLeading) {
                    ForEach(axisLabels, id: \.self) { f in
                        Text(TeFormat.hzShort(f))
                            .font(TeFont.body)
                            .foregroundStyle(Color(hex: 0x7E7E85))
                            .position(x: xOf(f, pw), y: 8)
                    }
                    HStack {
                        Spacer()
                        Text("Hz")
                            .font(TeFont.body)
                            .foregroundStyle(Color(hex: 0x7E7E85))
                    }
                }
                .frame(width: pw, height: 16)
                .offset(x: gutterW, y: ph + 6)
            }
            .offset(x: inset, y: 10)
        }
    }

    private func drawPlot(ctx: GraphicsContext, size: CGSize, bypass: Bool, ticks: [Double]) {
        let w = size.width
        let h = size.height

        if showGrid {
            for f in frequencies {
                let x = xOf(f, w).rounded() + 0.5
                var p = Path()
                p.move(to: CGPoint(x: x, y: 0))
                p.addLine(to: CGPoint(x: x, y: h))
                ctx.stroke(p, with: .color(TeColor.grid), lineWidth: 1)
            }
            for v in ticks {
                let y = yOf(v, h).rounded() + 0.5
                var p = Path()
                p.move(to: CGPoint(x: 0, y: y))
                p.addLine(to: CGPoint(x: w, y: y))
                ctx.stroke(p, with: .color(v == 0 ? TeColor.gridZero : TeColor.grid), lineWidth: 1)
            }
        } else {
            let y0 = yOf(0, h).rounded() + 0.5
            var p = Path()
            p.move(to: CGPoint(x: 0, y: y0))
            p.addLine(to: CGPoint(x: w, y: y0))
            ctx.stroke(p, with: .color(TeColor.gridZero), lineWidth: 1)
        }

        // Spectrum bars
        if !store.spectrumPeaks.isEmpty && !store.holdBypass {
            let spec = store.spectrumPeaks
            let n = spec.count
            for i in 0..<n {
                let x = CGFloat(i) / CGFloat(max(n - 1, 1)) * w
                let db = Double(spec[i])
                let norm = min(max((db + 60.0) / 60.0, 0.0), 1.0)
                let bh = CGFloat(norm) * h * 0.42
                if bh > 1 {
                    ctx.fill(Path(CGRect(x: x - 2.5, y: h - bh, width: 5, height: bh)), with: .color(TeColor.faint.opacity(0.35)))
                    ctx.fill(Path(CGRect(x: x - 2.5, y: h - bh, width: 5, height: 2)), with: .color(TeColor.faint.opacity(0.90)))
                }
            }
        }

        let nPts = max(512, Int(w.rounded()))

        // Dashed headphone correction overlay
        if let corr = store.settings.activeCorrection {
            let pts = curvePoints(bands: corr.effectiveBands, count: nPts)
            var cp = Path()
            for (i, g) in pts.enumerated() {
                let pt = CGPoint(x: CGFloat(i) / CGFloat(nPts - 1) * w, y: yOf(g.clamped(to: -dbRange * 1.25...dbRange * 1.25), h))
                if i == 0 { cp.move(to: pt) } else { cp.addLine(to: pt) }
            }
            ctx.stroke(cp, with: .color(bypass ? TeColor.faint : TeColor.corrStroke), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
        }

        // Main EQ curve
        let eqBypassed = bypass || store.settings.eq_bypass
        let mainPts = eqBypassed ? Array(repeating: 0.0, count: nPts) : curvePoints(bands: effectiveEqCurveBands(), count: nPts)
        var line = Path()
        for (i, g) in mainPts.enumerated() {
            let pt = CGPoint(x: CGFloat(i) / CGFloat(nPts - 1) * w, y: yOf(g.clamped(to: -dbRange * 1.25...dbRange * 1.25), h))
            if i == 0 { line.move(to: pt) } else { line.addLine(to: pt) }
        }
        var fill = line
        fill.addLine(to: CGPoint(x: w, y: yOf(0, h)))
        fill.addLine(to: CGPoint(x: 0, y: yOf(0, h)))
        fill.closeSubpath()
        if !eqBypassed {
            ctx.fill(fill, with: .color(TeColor.text.opacity(0.06)))
        }
        ctx.stroke(line, with: .color(eqBypassed ? Color(hex: 0x55555B) : TeColor.text), lineWidth: 2)
    }

    @ViewBuilder
    private func nodesOverlay(pw: CGFloat, ph: CGFloat, bypass: Bool) -> some View {
        let bands = store.settings.bands
        let selIdx = store.selectedBandIndex.flatMap { $0 < bands.count ? $0 : nil }

        // Crosshairs + Q bracket for selected band
        if let idx = selIdx, !bypass {
            let b = bands[idx]
            let bx = xOf(b.freq, pw)
            let by = yOf(b.kind.hasGain ? b.gain_db : 0.0, ph)
            let bw = min(pw, xOf(b.freq * pow(2.0, 1.0 / (max(b.q, 0.1) * 1.4)), pw) - bx)

            Path { p in
                p.move(to: CGPoint(x: bx, y: 0)); p.addLine(to: CGPoint(x: bx, y: ph))
            }.stroke(TeColor.param(.blue), lineWidth: 1)

            if b.kind.hasGain {
                Path { p in
                    p.move(to: CGPoint(x: 0, y: by)); p.addLine(to: CGPoint(x: pw, y: by))
                }.stroke(TeColor.param(.green).opacity(0.8), lineWidth: 1)
            }

            Path { p in
                p.move(to: CGPoint(x: bx - bw, y: by + 22))
                p.addLine(to: CGPoint(x: bx - bw, y: by + 27))
                p.addLine(to: CGPoint(x: bx + bw, y: by + 27))
                p.addLine(to: CGPoint(x: bx + bw, y: by + 22))
            }.stroke(TeColor.param(.white), lineWidth: 1)
        }

        // Clamped numbered nodes
        ForEach(Array(bands.enumerated()), id: \.offset) { idx, b in
            let rawY = yOf(b.kind.hasGain ? b.gain_db : 0.0, ph)
            let x = xOf(b.freq, pw).clamped(to: 13...max(13, pw - 13))
            let y = rawY.clamped(to: 13...max(13, ph - 13))
            let isSel = idx == selIdx
            let dimmed = bypass || !b.enabled || (store.settings.solo_band != nil && store.settings.solo_band != idx)

            ZStack {
                RoundedRectangle(cornerRadius: b.role != .none ? 10 : 2)
                    .fill(isSel ? TeColor.text : TeColor.canvas)
                    .frame(width: 20, height: 20)
                    .overlay(
                        RoundedRectangle(cornerRadius: b.role != .none ? 10 : 2)
                            .strokeBorder(TeColor.text, lineWidth: 1.5)
                    )
                Text("\(idx + 1)")
                    .font(TeFont.body)
                    .foregroundStyle(isSel ? TeColor.canvas : TeColor.text)
            }
            .frame(width: 38, height: 38)
            .contentShape(Circle())
            .opacity(dimmed ? 0.35 : 1.0)
            .position(x: x, y: y)
            .onHover { inside in
                hoveredBandIndex = inside ? idx : (hoveredBandIndex == idx ? nil : hoveredBandIndex)
            }
            .onScrollWheel { dy in
                store.selectedBandIndex = idx
                store.beginUndoGroup()
                store.mutate({ s in
                    guard idx < s.bands.count else { return }
                    s.bands[idx].q = ((s.bands[idx].q * pow(1.04, dy)) * 100.0).rounded() / 100.0
                    s.bands[idx].q = s.bands[idx].q.clamped(to: 0.1...18.0)
                }, recordUndo: false)
            }
            .gesture(
                DragGesture(minimumDistance: 0, coordinateSpace: .named("plot"))
                    .onChanged { value in
                        if dragStart == nil {
                            store.selectedBandIndex = idx
                            dragStart = (b.freq, b.gain_db, value.startLocation)
                        }
                        guard let start = dragStart else { return }
                        let moved = hypot(value.location.x - start.point.x, value.location.y - start.point.y)
                        if draggingIndex != idx {
                            guard moved > 1.5 else { return }
                            draggingIndex = idx
                            store.beginUndoGroup()
                        }
                        let fine = NSEvent.modifierFlags.contains(.option) ? 0.2 : 1.0
                        let dx = (value.location.x - start.point.x) * fine
                        let dy = (value.location.y - start.point.y) * fine
                        let newFreq = fOf(xOf(start.freq, pw) + dx, pw).clamped(to: 20...20000)
                        let span = Double(max(1, ph / 2.0 - 18.0))
                        let rawGain = start.gain - Double(dy) / span * dbRange
                        let newGain = b.kind.hasGain ? (rawGain * 10.0).rounded() / 10.0 : b.gain_db
                        let clampedGain = newGain.clamped(to: -dbRange...dbRange)
                        store.mutate({ s in
                            guard idx < s.bands.count else { return }
                            s.bands[idx].freq = newFreq
                            if s.bands[idx].kind.hasGain { s.bands[idx].gain_db = clampedGain }
                        }, recordUndo: false)
                    }
                    .onEnded { _ in
                        draggingIndex = nil
                        dragStart = nil
                    }
            )
            .simultaneousGesture(
                TapGesture(count: 2).onEnded {
                    store.selectedBandIndex = idx
                    store.mutate { s in
                        guard idx < s.bands.count, s.bands[idx].kind.hasGain else { return }
                        s.bands[idx].gain_db = 0.0
                    }
                }
            )
            .help("Drag to move · Scroll for Q · ⌥-drag for fine control\nDouble-click to set gain to 0 dB")

            if rawY < 13 || rawY > ph - 13 {
                Text(TeFormat.db(b.gain_db))
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .position(x: min(pw - 30, x + 36), y: y)
            }
            if b.channel != .Stereo {
                Text(b.channel.shortLabel)
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .position(x: min(pw - 20, x + 22), y: min(ph - 10, y + 16))
            }
        }

        // Hover readout tag on non-selected node
        if draggingIndex == nil, let hi = hoveredBandIndex, hi < bands.count, hi != selIdx {
            let b = bands[hi]
            let x = xOf(b.freq, pw).clamped(to: 40...max(40, pw - 90))
            let y = yOf(b.kind.hasGain ? b.gain_db : 0.0, ph).clamped(to: 24...max(24, ph - 20))
            HStack(spacing: 8) {
                Text(TeFormat.hz(b.freq)).foregroundStyle(TeColor.param(.blue))
                if b.kind.hasGain {
                    Text(TeFormat.db(b.gain_db)).foregroundStyle(TeColor.param(.green))
                }
                if b.kind != .LowShelf && b.kind != .HighShelf {
                    Text(String(format: "Q %.2f", b.q)).foregroundStyle(TeColor.param(.white))
                }
            }
            .font(TeFont.body)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(TeColor.canvas)
            .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
            .position(x: x + 48, y: max(18, y - 24))
            .allowsHitTesting(false)
        }

        // Top-right instruction label
        HStack {
            Spacer()
            Text(bands.isEmpty ? "No bands. Double-click the graph to add one." : (narrow ? "Drag points. Double-click to add." : "Drag a point to move it. Double-click to add a band."))
                .font(TeFont.body)
                .foregroundStyle(Color(hex: 0x7E7E85))
                .padding(.trailing, 12)
                .padding(.top, 8)
        }
        .allowsHitTesting(false)
    }
}

// MARK: - Simple Tone Dials

struct TeToneDials: View {
    @Bindable var store: EqxStore
    var inset: CGFloat
    var height: CGFloat

    private let roles: [(String, TeColor.Role, FilterType, Double)] = [
        ("Bass", .blue, .LowShelf, 100),
        ("Mids", .green, .Peak, 1000),
        ("Treble", .white, .HighShelf, 8000),
    ]

    var body: some View {
        let small = height < 250
        let scale = small ? max(0.65, (height - 90) / 130.0) : 1.0
        HStack(spacing: 0) {
            ForEach(0..<3, id: \.self) { i in
                let band = i < store.settings.bands.count
                    ? store.settings.bands[i]
                    : BandParams(kind: roles[i].2, freq: roles[i].3, gain_db: 0, q: 0.71)
                let col = TeColor.param(roles[i].1)
                dialColumn(index: i, name: roles[i].0, band: band, color: col, small: small, scale: scale)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(.horizontal, inset)
        .overlay(alignment: .top) { Rectangle().fill(TeColor.line).frame(height: 1).padding(.horizontal, inset) }
    }

    private func dialColumn(index: Int, name: String, band: BandParams, color: Color, small: Bool, scale: CGFloat) -> some View {
        let angle = band.gain_db / 12.0 * 135.0
        let w = (140 * min(1, scale)).rounded()
        let h = (130 * min(1, scale)).rounded()
        return VStack(spacing: 6) {
            Text(name).font(TeFont.big).foregroundStyle(TeColor.text)

            ZStack {
                Canvas { ctx, size in
                    let sc = size.width / 140.0
                    let center = CGPoint(x: 70 * sc, y: 70 * sc)
                    let r = 56 * sc
                    let lw = 9 * sc
                    var track = Path()
                    track.addArc(center: center, radius: r, startAngle: .degrees(-225), endAngle: .degrees(45), clockwise: false)
                    ctx.stroke(track, with: .color(TeColor.meterOff), style: StrokeStyle(lineWidth: lw, lineCap: .butt))

                    if abs(band.gain_db) > 0.01 {
                        var active = Path()
                        active.addArc(center: center, radius: r, startAngle: .degrees(-90), endAngle: .degrees(-90 + angle), clockwise: angle < 0)
                        ctx.stroke(active, with: .color(color), style: StrokeStyle(lineWidth: lw, lineCap: .butt))
                    }

                    var tick = Path()
                    tick.move(to: CGPoint(x: 70 * sc, y: 6 * sc))
                    tick.addLine(to: CGPoint(x: 70 * sc, y: 16 * sc))
                    ctx.stroke(tick, with: .color(Color(hex: 0x55555B)), lineWidth: 2 * sc)

                    let innerR = 36 * sc
                    ctx.stroke(Path(ellipseIn: CGRect(x: center.x - innerR, y: center.y - innerR, width: innerR * 2, height: innerR * 2)),
                               with: .color(TeColor.gridZero), lineWidth: 2 * sc)

                    let rad = (angle - 90) * .pi / 180.0
                    var needle = Path()
                    needle.move(to: CGPoint(x: center.x + cos(rad) * 26 * sc, y: center.y + sin(rad) * 26 * sc))
                    needle.addLine(to: CGPoint(x: center.x + cos(rad) * 36 * sc, y: center.y + sin(rad) * 36 * sc))
                    ctx.stroke(needle, with: .color(TeColor.text), lineWidth: 2 * sc)
                }
            }
            .frame(width: w, height: h)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { v in
                        let step = (-v.translation.height / 4.0 * 0.5).rounded() * 2.0 / 2.0
                        let next = (step).clamped(to: -12...12)
                        setGain(index: index, gain: next, recordUndo: false)
                    }
            )
            .simultaneousGesture(
                TapGesture(count: 2).onEnded { setGain(index: index, gain: 0.0, recordUndo: true) }
            )

            TeValueControl(
                displayText: TeFormat.db(band.gain_db),
                editInitialText: String(format: "%.1f", band.gain_db),
                font: TeFont.big,
                color: color,
                onBeginUndo: { store.beginUndoGroup() },
                onDeltaSteps: { steps in
                    let cur = index < store.settings.bands.count ? store.settings.bands[index].gain_db : 0.0
                    let next = (cur + steps * 0.5).clamped(to: -12...12)
                    setGain(index: index, gain: next, recordUndo: false)
                },
                onCommitNumber: { val in
                    setGain(index: index, gain: val.clamped(to: -12...12), recordUndo: false)
                },
                onReset: {
                    setGain(index: index, gain: 0.0, recordUndo: false)
                }
            )

            if !small {
                Text("\(band.kind.shortLabel) at \(TeFormat.hz(band.freq))")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
            }
        }
    }

    private func setGain(index: Int, gain: Double, recordUndo: Bool) {
        store.mutate({ s in
            while s.bands.count < 3 {
                let r = roles[s.bands.count]
                let role: BandRole = s.bands.count == 0 ? .bass : (s.bands.count == 1 ? .mid : .treble)
                s.bands.append(BandParams(kind: r.2, freq: r.3, gain_db: 0, q: 0.71, role: role))
            }
            s.bands[index].gain_db = gain
        }, recordUndo: recordUndo)
    }
}

// MARK: - Graphic LED Faders (10 / 15 / 31)

struct TeGraphicBars: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var inset: CGFloat
    var height: CGFloat

    @State private var hoveredIdx: Int? = nil
    @State private var dragStartSet = false

    var body: some View {
        let bands = store.settings.bands
        let n = max(bands.count, 10)
        let tot = !store.settings.graphic_compensation
        let per = max(80, height - (tot ? 94 : 74))
        let half = (per / 24.0 - 2.0 < 4.0) ? 6 : 12
        let step = 12.0 / Double(half)
        let sh = max(1.0, floor(per / Double(half * 2)) - 2.0)
        let fw: CGFloat = n == 31 ? 16 : (n == 15 ? 34 : 52)
        let every = n == 31 ? 3 : 1

        HStack(spacing: 0) {
            ForEach(Array(bands.enumerated()), id: \.offset) { idx, b in
                let g = b.gain_db
                let sel = idx == ui.selectedGraphicIndex
                let hover = idx == hoveredIdx
                let showVal = n != 31 || sel || hover
                let showLabel = idx % every == 0 || sel || hover
                let actualCurve: Double = {
                    guard tot else { return g }
                    return bands.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: b.freq, sampleRate: store.sampleRate) }
                }()
                let diff = abs(actualCurve - g)
                let barH = CGFloat(half * 2) * (sh + 2.0) + 2.0

                VStack(spacing: 0) {
                    Text(n == 10 ? TeFormat.db(g) : TeFormat.db(g, unit: false))
                        .font(TeFont.body)
                        .foregroundStyle(sel ? TeColor.param(.green) : TeColor.text)
                        .lineLimit(1)
                        .fixedSize(horizontal: n == 31 && (hover || sel), vertical: false)
                        .padding(.horizontal, hover && n == 31 ? 3 : 0)
                        .background(hover && n == 31 ? TeColor.canvas : Color.clear)
                        .frame(height: 20)
                        .opacity(showVal ? 1 : 0)

                    GeometryReader { barGeo in
                        VStack(spacing: 2) {
                            ForEach((-half...half).reversed(), id: \.self) { s in
                                if s == 0 {
                                    Rectangle().fill(Color(hex: 0x55555B)).frame(width: fw, height: 2)
                                } else {
                                    let gq = Int((g / step).rounded())
                                    let lit = (g > 0 && s > 0 && s <= gq) || (g < 0 && s < 0 && s >= gq)
                                    Rectangle()
                                        .fill(lit ? (sel ? TeColor.param(.green) : TeColor.text) : TeColor.meterOff)
                                        .frame(width: fw, height: sh)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
                        .contentShape(Rectangle())
                        .gesture(
                            DragGesture(minimumDistance: 0)
                                .onChanged { value in
                                    if !dragStartSet {
                                        dragStartSet = true
                                        ui.selectedGraphicIndex = idx
                                        store.beginUndoGroup()
                                    }
                                    if abs(value.translation.width) > 14 {
                                        ui.showLockedHint()
                                    }
                                    let mid = barGeo.size.height / 2.0
                                    let halfPx = max(20.0, barH / 2.0)
                                    let rawGain = ((mid - value.location.y) / halfPx * 12.0 * 2.0).rounded() / 2.0
                                    let clamped = rawGain.clamped(to: -12...12)
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].gain_db = clamped }
                                    }, recordUndo: false)
                                }
                                .onEnded { _ in dragStartSet = false }
                        )
                        .simultaneousGesture(
                            TapGesture(count: 2).onEnded {
                                ui.selectedGraphicIndex = idx
                                store.mutate { s in
                                    if idx < s.bands.count { s.bands[idx].gain_db = 0.0 }
                                }
                            }
                        )
                    }
                    .frame(maxHeight: .infinity)

                    Text(n == 10 ? TeFormat.hz(b.freq) : TeFormat.hzShort(b.freq))
                        .font(TeFont.body)
                        .foregroundStyle(sel ? TeColor.param(.blue) : TeColor.mid)
                        .lineLimit(1)
                        .fixedSize(horizontal: n == 31 && (hover || sel), vertical: false)
                        .padding(.horizontal, hover && n == 31 ? 3 : 0)
                        .background(hover && n == 31 ? TeColor.canvas : Color.clear)
                        .padding(.top, 6)
                        .frame(height: 20)
                        .opacity(showLabel ? 1 : 0)

                    if tot {
                        Group {
                            if diff >= 0.5 && showVal {
                                Text((n == 10 && !narrow ? "actual " : "") + TeFormat.db(actualCurve, unit: false))
                                    .font(TeFont.body)
                                    .foregroundStyle((actualCurve - g > 3.0) ? TeColor.over : TeColor.mid)
                                    .lineLimit(1)
                                    .help("Actual curve at \(TeFormat.hz(b.freq)): \(TeFormat.db(actualCurve))\nNeighbouring bands overlap, so the curve can differ from the slider.")
                            } else {
                                Color.clear
                            }
                        }
                        .frame(height: 18)
                    }
                }
                .padding(.vertical, 10)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
                .zIndex(hover ? 10 : (sel ? 5 : 0))
                .onHover { inside in hoveredIdx = inside ? idx : (hoveredIdx == idx ? nil : hoveredIdx) }
                .onTapGesture { ui.selectedGraphicIndex = idx }
                .help("\(TeFormat.hz(b.freq))  \(TeFormat.db(g))\nDrag bar to change\nDouble-click bar to reset")
            }
        }
        .padding(.horizontal, inset)
        .overlay(alignment: .top) { Rectangle().fill(TeColor.line).frame(height: 1).padding(.horizontal, inset) }
    }
}

// MARK: - Parametric Inspector & Band Strip

struct TeParametricInspector: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var inset: CGFloat

    private var selectedIndex: Int? {
        guard let idx = store.selectedBandIndex, idx >= 0, idx < store.settings.bands.count else { return nil }
        return idx
    }

    var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(TeColor.line).frame(height: 1)
            bandStrip
            Rectangle().fill(TeColor.line).frame(height: 1)
            inspectorBar
        }
    }

    private var bandStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, b in
                    let sel = idx == selectedIndex
                    Button {
                        store.selectedBandIndex = idx
                    } label: {
                        HStack(spacing: 8) {
                            Text(b.role == .none ? "\(idx + 1)" : b.role.rawValue.capitalized)
                                .font(TeFont.body)
                                .foregroundStyle(sel ? TeColor.text : TeColor.mid)
                            TePictogram(kind: .filter(b.kind), color: TeColor.dim)
                            Text(TeFormat.hz(b.freq))
                                .font(TeFont.body)
                                .foregroundStyle(TeColor.text)
                            if b.kind.hasGain {
                                Text(TeFormat.db(b.gain_db))
                                    .font(TeFont.body)
                                    .foregroundStyle(TeColor.mid)
                            }
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 30)
                        .background(sel ? TeColor.sel : Color.clear)
                        .overlay(Rectangle().strokeBorder(sel ? TeColor.text : TeColor.faint, lineWidth: 1))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }

                Button {
                    addSmartBand()
                } label: {
                    HStack(spacing: 7) {
                        TePictogram(kind: .plus, color: TeColor.text)
                        Text("Add band").font(TeFont.body).foregroundStyle(TeColor.text)
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 30)
                    .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, inset)
            .frame(height: 45)
        }
    }

    @ViewBuilder
    private var inspectorBar: some View {
        if let idx = selectedIndex {
            let b = store.settings.bands[idx]
            let isSolo = store.settings.solo_band == idx
            HStack(spacing: narrow ? 12 : 18) {
                if !narrow {
                    col(label: "Selected", width: 96) {
                        Text(b.role == .none ? "Band \(idx + 1)" : b.role.rawValue.capitalized)
                            .font(TeFont.big)
                            .foregroundStyle(TeColor.text)
                            .lineLimit(1)
                    }
                }

                col(label: "Type") {
                    TeDropdownButton(
                        title: "Filter type",
                        items: {
                            (FilterType.common + FilterType.advanced).map { t in
                                TeDropdownItem(label: t.shortLabel, value: t.rawValue, isSelected: t == b.kind)
                            }
                        },
                        width: 126,
                        small: true,
                        menuWidth: 180,
                        disabled: b.role != .none
                    ) { raw in
                        if let t = FilterType(rawValue: raw) {
                            store.mutate { s in
                                if idx < s.bands.count { s.bands[idx].setKind(t) }
                            }
                        }
                    } label: {
                        HStack(spacing: 6) {
                            TePictogram(kind: .filter(b.kind), color: TeColor.dim)
                            Text(b.kind.shortLabel).font(TeFont.body).foregroundStyle(TeColor.text).lineLimit(1)
                        }
                        Spacer()
                    }
                }

                col(label: "Channel") {
                    TeDropdownButton(
                        title: "Channel",
                        items: {
                            ChannelMode.allCases.map { ch in
                                TeDropdownItem(label: ch.rawValue, value: ch.rawValue, isSelected: ch == b.channel)
                            }
                        },
                        width: 86,
                        small: true,
                        menuWidth: 140
                    ) { raw in
                        if let ch = ChannelMode(rawValue: raw) {
                            store.mutate { s in
                                if idx < s.bands.count { s.bands[idx].channel = ch }
                            }
                        }
                    } label: {
                        Text(b.channel == .Stereo ? "Both" : b.channel.rawValue)
                            .font(TeFont.body).foregroundStyle(TeColor.text).lineLimit(1)
                        Spacer()
                    }
                }

                col(label: "Frequency", width: 112) {
                    TeValueControl(
                        displayText: TeFormat.hz(b.freq),
                        editInitialText: String(Int(b.freq.rounded())),
                        color: TeColor.param(.blue),
                        onBeginUndo: { store.beginUndoGroup() },
                        onDeltaSteps: { steps in
                            store.mutate({ s in
                                guard idx < s.bands.count else { return }
                                s.bands[idx].freq = (s.bands[idx].freq * pow(2.0, steps / 24.0)).clamped(to: 20...20000)
                            }, recordUndo: false)
                        },
                        onCommitNumber: { v in
                            store.mutate({ s in
                                if idx < s.bands.count { s.bands[idx].freq = v.clamped(to: 20...20000) }
                            }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ s in
                                if idx < s.bands.count { s.bands[idx].freq = 1000.0 }
                            }, recordUndo: false)
                        }
                    )
                }

                col(label: "Gain", width: 112) {
                    if b.kind.hasGain {
                        TeValueControl(
                            displayText: TeFormat.db(b.gain_db),
                            editInitialText: String(format: "%.1f", b.gain_db),
                            color: TeColor.param(.green),
                            onBeginUndo: { store.beginUndoGroup() },
                            onDeltaSteps: { steps in
                                store.mutate({ s in
                                    guard idx < s.bands.count else { return }
                                    let next = ((s.bands[idx].gain_db + steps * 0.5) * 2.0).rounded() / 2.0
                                    s.bands[idx].gain_db = next.clamped(to: -ui.dbRange...ui.dbRange)
                                }, recordUndo: false)
                            },
                            onCommitNumber: { v in
                                store.mutate({ s in
                                    if idx < s.bands.count { s.bands[idx].gain_db = v.clamped(to: -ui.dbRange...ui.dbRange) }
                                }, recordUndo: false)
                            },
                            onReset: {
                                store.mutate({ s in
                                    if idx < s.bands.count { s.bands[idx].gain_db = 0.0 }
                                }, recordUndo: false)
                            }
                        )
                    } else {
                        Text("None").font(TeFont.value).foregroundStyle(TeColor.dim)
                    }
                }

                col(label: "Q", width: 64) {
                    TeValueControl(
                        displayText: String(format: "%.2f", b.q),
                        editInitialText: String(format: "%.2f", b.q),
                        color: TeColor.param(.white),
                        onBeginUndo: { store.beginUndoGroup() },
                        onDeltaSteps: { steps in
                            store.mutate({ s in
                                guard idx < s.bands.count else { return }
                                s.bands[idx].q = ((s.bands[idx].q * pow(1.06, steps)) * 100.0).rounded() / 100.0
                                s.bands[idx].q = s.bands[idx].q.clamped(to: 0.1...18.0)
                            }, recordUndo: false)
                        },
                        onCommitNumber: { v in
                            store.mutate({ s in
                                if idx < s.bands.count { s.bands[idx].q = v.clamped(to: 0.1...18.0) }
                            }, recordUndo: false)
                        },
                        onReset: {
                            store.mutate({ s in
                                if idx < s.bands.count { s.bands[idx].q = 0.71 }
                            }, recordUndo: false)
                        }
                    )
                }

                Spacer(minLength: 4)

                TeButton(title: "Solo", isOn: isSolo, hasLed: true, ledOn: isSolo, width: 68) {
                    store.mutate { s in
                        s.solo_band = (s.solo_band == idx) ? nil : idx
                    }
                }

                TeButton(title: "Delete", disabled: b.role != .none) {
                    store.removeBand(at: idx)
                    store.selectedBandIndex = store.settings.bands.isEmpty ? nil : min(idx, store.settings.bands.count - 1)
                }
            }
            .padding(.horizontal, inset)
            .frame(height: 57)
        } else {
            HStack {
                Text("No band selected").font(TeFont.body).foregroundStyle(TeColor.dim)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 57)
        }
    }

    private func col<Content: View>(label: String, width: CGFloat? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(TeFont.body).foregroundStyle(TeColor.dim)
            content()
        }
        .frame(width: width, alignment: .leading)
    }

    private func addSmartBand() {
        let fs = ([20.0, 20000.0] + store.settings.bands.map(\.freq)).sorted()
        var bestRatio = 0.0
        var bestIdx = 0
        for i in 0..<(fs.count - 1) {
            let ratio = fs[i + 1] / max(fs[i], 1)
            if ratio > bestRatio {
                bestRatio = ratio
                bestIdx = i
            }
        }
        let targetFreq = sqrt(fs[bestIdx] * fs[bestIdx + 1]).rounded()
        store.addBand(BandParams(kind: .Peak, freq: targetFreq, gain_db: 0, q: 1.4))
        store.selectedBandIndex = store.settings.bands.count - 1
        ui.showToast("Band added")
    }
}

// MARK: - Parametric Table View

struct TeParametricTable: View {
    @Bindable var store: EqxStore
    var dbRange: Double = 12.0
    var narrow: Bool
    var inset: CGFloat

    var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(TeColor.line).frame(height: 1)
            HStack(spacing: 8) {
                Text("On").frame(width: narrow ? 26 : 34, alignment: .leading)
                Text("Band").frame(width: narrow ? 54 : 70, alignment: .leading)
                Text("Type").frame(width: narrow ? 126 : 150, alignment: .leading)
                Text("Frequency").frame(width: narrow ? 86 : 110, alignment: .leading)
                Text("Gain").frame(width: narrow ? 80 : 100, alignment: .leading)
                Text("Q").frame(width: narrow ? 52 : 70, alignment: .leading)
                Text("Channel").frame(width: narrow ? 88 : 100, alignment: .leading)
                Text("Solo").frame(width: narrow ? 40 : 70, alignment: .leading)
                Spacer()
                TeButton(title: "Add band", small: true) {
                    store.addBand(BandParams(kind: .Peak, freq: 1000, gain_db: 0, q: 1.4))
                    store.selectedBandIndex = store.settings.bands.count - 1
                }
            }
            .font(TeFont.body)
            .foregroundStyle(TeColor.dim)
            .frame(height: 30)
            .overlay(alignment: .bottom) { Rectangle().fill(TeColor.line).frame(height: 1) }

            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, b in
                        let sel = store.selectedBandIndex == idx
                        let isSolo = store.settings.solo_band == idx
                        HStack(spacing: 8) {
                            Button {
                                store.selectedBandIndex = idx
                                store.mutate { s in
                                    if idx < s.bands.count { s.bands[idx].enabled.toggle() }
                                }
                            } label: {
                                TeLed(on: b.enabled)
                                    .frame(width: narrow ? 26 : 34, height: 26, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            Text(b.role == .none ? "\(idx + 1)" : b.role.rawValue.capitalized)
                                .font(TeFont.body)
                                .foregroundStyle(sel ? TeColor.text : TeColor.mid)
                                .frame(width: narrow ? 54 : 70, alignment: .leading)

                            TeDropdownButton(
                                title: "Type of band \(idx + 1)",
                                items: {
                                    (FilterType.common + FilterType.advanced).map { t in
                                        TeDropdownItem(label: t.shortLabel, value: t.rawValue, isSelected: t == b.kind)
                                    }
                                },
                                width: narrow ? 120 : 142,
                                small: true,
                                menuWidth: 180,
                                disabled: b.role != .none
                            ) { raw in
                                if let t = FilterType(rawValue: raw) {
                                    store.selectedBandIndex = idx
                                    store.mutate { s in
                                        if idx < s.bands.count { s.bands[idx].setKind(t) }
                                    }
                                }
                            } label: {
                                HStack(spacing: 6) {
                                    TePictogram(kind: .filter(b.kind), color: TeColor.dim)
                                    Text(b.kind.shortLabel).font(TeFont.body).foregroundStyle(TeColor.text).lineLimit(1)
                                }
                                Spacer()
                            }
                            .frame(width: narrow ? 126 : 150, alignment: .leading)

                            TeValueControl(
                                displayText: TeFormat.hz(b.freq),
                                editInitialText: String(Int(b.freq.rounded())),
                                font: TeFont.body,
                                color: sel ? TeColor.param(.blue) : TeColor.mid,
                                onBeginUndo: { store.selectedBandIndex = idx; store.beginUndoGroup() },
                                onDeltaSteps: { steps in
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].freq = (s.bands[idx].freq * pow(2.0, steps / 24.0)).clamped(to: 20...20000) }
                                    }, recordUndo: false)
                                },
                                onCommitNumber: { v in
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].freq = v.clamped(to: 20...20000) }
                                    }, recordUndo: false)
                                },
                                onReset: {
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].freq = 1000 }
                                    }, recordUndo: false)
                                }
                            )
                            .frame(width: narrow ? 86 : 110, alignment: .leading)

                            if b.kind.hasGain {
                                TeValueControl(
                                    displayText: TeFormat.db(b.gain_db),
                                    editInitialText: String(format: "%.1f", b.gain_db),
                                    font: TeFont.body,
                                    color: sel ? TeColor.param(.green) : TeColor.mid,
                                    onBeginUndo: { store.selectedBandIndex = idx; store.beginUndoGroup() },
                                    onDeltaSteps: { steps in
                                        store.mutate({ s in
                                            if idx < s.bands.count { s.bands[idx].gain_db = (s.bands[idx].gain_db + steps * 0.5).clamped(to: -dbRange...dbRange) }
                                        }, recordUndo: false)
                                    },
                                    onCommitNumber: { v in
                                        store.mutate({ s in
                                            if idx < s.bands.count { s.bands[idx].gain_db = v.clamped(to: -dbRange...dbRange) }
                                        }, recordUndo: false)
                                    },
                                    onReset: {
                                        store.mutate({ s in
                                            if idx < s.bands.count { s.bands[idx].gain_db = 0 }
                                        }, recordUndo: false)
                                    }
                                )
                                .frame(width: narrow ? 80 : 100, alignment: .leading)
                            } else {
                                Text("None").font(TeFont.body).foregroundStyle(TeColor.dim).frame(width: narrow ? 80 : 100, alignment: .leading)
                            }

                            TeValueControl(
                                displayText: String(format: "%.2f", b.q),
                                editInitialText: String(format: "%.2f", b.q),
                                font: TeFont.body,
                                color: sel ? TeColor.param(.white) : TeColor.mid,
                                onBeginUndo: { store.selectedBandIndex = idx; store.beginUndoGroup() },
                                onDeltaSteps: { steps in
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].q = ((s.bands[idx].q * pow(1.06, steps)) * 100.0).rounded() / 100.0 }
                                    }, recordUndo: false)
                                },
                                onCommitNumber: { v in
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].q = v.clamped(to: 0.1...18.0) }
                                    }, recordUndo: false)
                                },
                                onReset: {
                                    store.mutate({ s in
                                        if idx < s.bands.count { s.bands[idx].q = 0.71 }
                                    }, recordUndo: false)
                                }
                            )
                            .frame(width: narrow ? 52 : 70, alignment: .leading)

                            TeDropdownButton(
                                title: "Channel",
                                items: {
                                    ChannelMode.allCases.map { ch in
                                        TeDropdownItem(label: ch.rawValue, value: ch.rawValue, isSelected: ch == b.channel)
                                    }
                                },
                                width: narrow ? 82 : 92,
                                small: true,
                                menuWidth: 140
                            ) { raw in
                                if let ch = ChannelMode(rawValue: raw) {
                                    store.selectedBandIndex = idx
                                    store.mutate { s in
                                        if idx < s.bands.count { s.bands[idx].channel = ch }
                                    }
                                }
                            } label: {
                                Text(b.channel == .Stereo ? "Both" : b.channel.rawValue).font(TeFont.body).foregroundStyle(TeColor.text)
                                Spacer()
                            }
                            .frame(width: narrow ? 88 : 100, alignment: .leading)

                            Button {
                                store.selectedBandIndex = idx
                                store.mutate { s in s.solo_band = isSolo ? nil : idx }
                            } label: {
                                TeLed(on: isSolo)
                                    .frame(width: narrow ? 40 : 70, height: 26, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            Spacer()

                            TeButton(title: "Delete", small: true, disabled: b.role != .none) {
                                store.removeBand(at: idx)
                            }
                        }
                        .frame(height: 26)
                        .background(sel ? TeColor.sel : Color.clear)
                        .overlay(sel ? Rectangle().strokeBorder(TeColor.faint, lineWidth: 1) : nil)
                        .contentShape(Rectangle())
                        .onTapGesture { store.selectedBandIndex = idx }
                    }
                }
            }
        }
        .padding(.horizontal, inset)
    }
}
