import AppKit
import SwiftUI

/// Frequency-response graph. The bold curve is the sound EQ (what presets and editing change).
/// The dashed curve is the per-device correction. The grey area is the output spectrum on its own dBFS scale.
struct EqGraph: View {
    @Bindable var store: EqxStore
    var interactive: Bool
    var dbRange: Double = 12
    var showSpectrum: Bool = true
    var showLabels: Bool = true

    @State private var dragIdx: Int? = nil
    @State private var dragStart: (freq: Double, gain: Double, point: CGPoint)? = nil
    @State private var hover: CGPoint? = nil
    @State private var lastNudge: (idx: Int, at: Date)? = nil
    @FocusState private var focused: Bool

    private let minHz = 20.0
    private let maxHz = 20_000.0
    private let spectrumFloor = -90.0
    private var sr: Double { store.status?.sample_rate ?? 48_000 }

    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            let plot = plotRect(size)
            ZStack(alignment: .topLeading) {
                Canvas { ctx, _ in
                    drawGrid(&ctx, plot)
                    if showSpectrum, !store.settings.bypass {
                        if let pre = store.status?.spectrum_pre, !pre.isEmpty {
                            drawSpectrumTrace(&ctx, plot, pre, color: Palette.spectrumLine.opacity(0.45), dashed: true)
                        }
                        if let spec = store.status?.spectrum, !spec.isEmpty {
                            drawSpectrum(&ctx, plot, spec)
                        }
                        if !store.spectrumPeakHold.isEmpty {
                            drawSpectrumTrace(&ctx, plot, store.spectrumPeakHold, color: Palette.spectrumLine.opacity(0.75), dashed: false)
                        }
                    }
                    ctx.clip(to: Path(plot))
                    drawCurves(&ctx, plot)
                    if interactive { drawSelectedFill(&ctx, plot) }
                }
                if interactive {
                    ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, band in
                        node(idx: idx, band: band, plot: plot)
                    }
                    if let h = hover, dragIdx == nil, plot.contains(h) {
                        let f = freq(h.x, plot)
                        let g = gain(h.y, plot)
                        let note = Self.noteLabel(f)
                        let specTxt = Self.spectrumReadout(freq: f, spec: store.status?.spectrum)
                        Text("\(formatHz(f)) (\(note))  \(formatDb(g))\(specTxt)")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 4))
                            .position(x: min(max(h.x, plot.minX + 95), plot.maxX - 95), y: plot.minY + 12)
                            .allowsHitTesting(false)
                    }
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                if case .active(let p) = phase { hover = p } else { hover = nil }
            }
            .onScrollWheelIf { dy in
                guard interactive, dragIdx == nil, let h = hover,
                      let idx = hoveredBandIndex(at: h, plot: plot) else { return false }
                store.selectedBandIndex = idx
                nudge(idx) { $0.q = ($0.q * pow(1.04, dy)).clamped(to: 0.1...20) }
                return true
            }
            .gesture(interactive ? SpatialTapGesture(count: 2).onEnded { v in addBand(at: v.location, plot: plot) } : nil)
            .onTapGesture {
                guard interactive else { return }
                store.selectedBandIndex = nil
                focused = true
            }
        }
        .focusable(interactive)
        .focused($focused)
        .onKeyPress(phases: [.down, .repeat]) { press in interactive ? handleKey(press) : .ignored }
        .background(Palette.graphBackground)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Color(nsColor: .separatorColor)))
        .accessibilityElement(children: interactive ? .contain : .ignore)
        .accessibilityLabel("Equalizer curve")
        .accessibilityValue(store.settings.bypass ? "Equalizer off" : "\(store.settings.bands.count) bands")
    }

    // MARK: Geometry

    private func plotRect(_ size: CGSize) -> CGRect {
        let left: CGFloat = showLabels ? 34 : 0
        let right: CGFloat = showLabels && showSpectrum ? 34 : 0
        let bottom: CGFloat = showLabels ? 18 : 0
        return CGRect(x: left, y: 6, width: max(size.width - left - right, 10), height: max(size.height - bottom - 6, 10))
    }

    private func x(_ f: Double, _ r: CGRect) -> CGFloat {
        r.minX + CGFloat(log(f / minHz) / log(maxHz / minHz)) * r.width
    }

    private func freq(_ px: CGFloat, _ r: CGRect) -> Double {
        minHz * pow(maxHz / minHz, Double((px - r.minX) / r.width).clamped(to: 0...1))
    }

    private func y(_ db: Double, _ r: CGRect) -> CGFloat {
        r.midY - CGFloat(db / dbRange) * r.height / 2
    }

    private func gain(_ py: CGFloat, _ r: CGRect) -> Double {
        Double((r.midY - py) / (r.height / 2)) * dbRange
    }

    private func specY(_ dbfs: Double, _ r: CGRect) -> CGFloat {
        r.minY + CGFloat(((0 - dbfs) / (0 - spectrumFloor)).clamped(to: 0...1)) * r.height
    }

    // MARK: Drawing

    private func drawGrid(_ ctx: inout GraphicsContext, _ r: CGRect) {
        let freqs: [Double] = [50, 100, 200, 500, 1000, 2000, 5000, 10000]
        for f in freqs {
            let px = x(f, r)
            ctx.stroke(Path { $0.move(to: CGPoint(x: px, y: r.minY)); $0.addLine(to: CGPoint(x: px, y: r.maxY)) }, with: .color(Palette.grid), lineWidth: 1)
            if showLabels {
                ctx.draw(Text(formatHzShort(f)).font(.system(size: 10)).foregroundStyle(Palette.axisLabel), at: CGPoint(x: px, y: r.maxY + 9))
            }
        }
        let step: Double = dbRange <= 6 ? 3 : (dbRange <= 12 ? 6 : 6)
        var d = -dbRange
        while d <= dbRange + 0.01 {
            let py = y(d, r)
            let zero = abs(d) < 0.01
            ctx.stroke(Path { $0.move(to: CGPoint(x: r.minX, y: py)); $0.addLine(to: CGPoint(x: r.maxX, y: py)) }, with: .color(zero ? Palette.gridStrong : Palette.grid), lineWidth: 1)
            if showLabels, abs(d) < dbRange - 0.01 || zero {
                ctx.draw(Text(d > 0 ? "+\(Int(d))" : "\(Int(d))").font(.system(size: 10).monospacedDigit()).foregroundStyle(Palette.axisLabel), at: CGPoint(x: r.minX - 6, y: py), anchor: .trailing)
            }
            d += step
        }
        if showLabels && showSpectrum {
            for v in [0.0, -30.0, -60.0] {
                ctx.draw(Text("\(Int(v))").font(.system(size: 9).monospacedDigit()).foregroundStyle(Color.secondary.opacity(0.7)), at: CGPoint(x: r.maxX + 6, y: specY(v, r) + (v == 0 ? 6 : 0)), anchor: .leading)
            }
            ctx.draw(Text("dBFS").font(.system(size: 9)).foregroundStyle(Color.secondary.opacity(0.7)), at: CGPoint(x: r.maxX + 6, y: r.maxY - 4), anchor: .leading)
        }
    }

    private func drawSpectrum(_ ctx: inout GraphicsContext, _ r: CGRect, _ spec: [Float]) {
        let n = spec.count
        var pts: [CGPoint] = []
        pts.reserveCapacity(n)
        for (i, v) in spec.enumerated() {
            let f = 20.0 * pow(1000.0, (Double(i) + 0.5) / Double(n))
            pts.append(CGPoint(x: x(f, r), y: specY(Double(v), r)))
        }
        guard let first = pts.first, let last = pts.last else { return }
        var line = Path()
        line.move(to: first)
        for i in 1..<pts.count {
            let mid = CGPoint(x: (pts[i - 1].x + pts[i].x) / 2, y: (pts[i - 1].y + pts[i].y) / 2)
            line.addQuadCurve(to: mid, control: pts[i - 1])
        }
        line.addLine(to: last)
        var fill = line
        fill.addLine(to: CGPoint(x: last.x, y: r.maxY))
        fill.addLine(to: CGPoint(x: first.x, y: r.maxY))
        fill.closeSubpath()
        ctx.fill(fill, with: .color(Palette.spectrum))
        ctx.stroke(line, with: .color(Palette.spectrumLine), lineWidth: 1)
    }

    private func drawSpectrumTrace(_ ctx: inout GraphicsContext, _ r: CGRect, _ spec: [Float], color: Color, dashed: Bool) {
        let n = spec.count
        var pts: [CGPoint] = []
        pts.reserveCapacity(n)
        for (i, v) in spec.enumerated() {
            let f = 20.0 * pow(1000.0, (Double(i) + 0.5) / Double(n))
            pts.append(CGPoint(x: x(f, r), y: specY(Double(v), r)))
        }
        guard let first = pts.first, let last = pts.last else { return }
        var line = Path()
        line.move(to: first)
        for i in 1..<pts.count {
            let mid = CGPoint(x: (pts[i - 1].x + pts[i].x) / 2, y: (pts[i - 1].y + pts[i].y) / 2)
            line.addQuadCurve(to: mid, control: pts[i - 1])
        }
        line.addLine(to: last)
        if dashed {
            ctx.stroke(line, with: .color(color), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
        } else {
            ctx.stroke(line, with: .color(color), lineWidth: 0.8)
        }
    }

    private static func noteLabel(_ freq: Double) -> String {
        guard freq > 0 else { return "" }
        let names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]
        let midi = 12.0 * log2(freq / 440.0) + 69.0
        let nearest = Int(midi.rounded())
        let cents = Int(((midi - Double(nearest)) * 100.0).rounded())
        let name = names[((nearest % 12) + 12) % 12]
        let octave = (nearest / 12) - 1
        if cents == 0 { return "\(name)\(octave)" }
        return String(format: "%@%d %+dc", name, octave, cents)
    }

    private static func spectrumReadout(freq: Double, spec: [Float]?) -> String {
        guard let spec, !spec.isEmpty, freq >= 20.0, freq <= 20_000.0 else { return "" }
        let norm = log(freq / 20.0) / log(1000.0)
        let idx = min(max(Int((norm * Double(spec.count)).rounded(.down)), 0), spec.count - 1)
        let db = spec[idx]
        if db <= -98.0 { return "" }
        return String(format: "  %.0f dBFS", db)
    }

    private func curvePath(_ r: CGRect, bands: [BandParams], offset: Double = 0) -> Path {
        var p = Path()
        let steps = max(Int(r.width / 3), 60)
        for i in 0...steps {
            let px = r.minX + CGFloat(i) / CGFloat(steps) * r.width
            let f = freq(px, r)
            let db = bands.reduce(offset) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: sr) }
            let pt = CGPoint(x: px, y: y(db.clamped(to: -dbRange * 1.5...dbRange * 1.5), r))
            if i == 0 { p.move(to: pt) } else { p.addLine(to: pt) }
        }
        return p
    }

    private var soloedBands: [BandParams] {
        let s = store.settings
        if let solo = s.solo_band, solo < s.bands.count { return [s.bands[solo]] }
        return s.bands
    }

    private func drawCurves(_ ctx: inout GraphicsContext, _ r: CGRect) {
        let s = store.settings
        let off = s.bypass
        if let c = s.activeCorrection, !c.bands.isEmpty {
            let corr = curvePath(r, bands: c.bands)
            ctx.stroke(corr, with: .color(Palette.correction.opacity(off ? 0.3 : 0.8)), style: StrokeStyle(lineWidth: 1.2, dash: [4, 3]))
            if !off {
                let total = curvePath(r, bands: c.bands + s.bands)
                ctx.stroke(total, with: .color(Color.primary.opacity(0.25)), lineWidth: 1)
            }
        }
        let main = curvePath(r, bands: soloedBands)
        var fill = main
        fill.addLine(to: CGPoint(x: r.maxX, y: r.midY))
        fill.addLine(to: CGPoint(x: r.minX, y: r.midY))
        fill.closeSubpath()
        let color: Color = off ? .secondary : Palette.accent
        ctx.fill(fill, with: .color(color.opacity(off ? 0.04 : 0.12)))
        ctx.stroke(main, with: .color(color.opacity(off ? 0.5 : 1)), lineWidth: 2)
    }

    private func drawSelectedFill(_ ctx: inout GraphicsContext, _ r: CGRect) {
        guard let i = store.selectedBandIndex, i < store.settings.bands.count else { return }
        let b = store.settings.bands[i]
        guard b.enabled else { return }
        var p = curvePath(r, bands: [b])
        p.addLine(to: CGPoint(x: r.maxX, y: r.midY))
        p.addLine(to: CGPoint(x: r.minX, y: r.midY))
        p.closeSubpath()
        ctx.fill(p, with: .color(Palette.accent.opacity(0.15)))
    }

    // MARK: Nodes

    private func hoveredBandIndex(at pt: CGPoint, plot: CGRect) -> Int? {
        var bestIdx: Int? = nil
        var bestDist: CGFloat = 15 * 15
        for (idx, band) in store.settings.bands.enumerated() {
            let nx = x(band.freq, plot)
            let ny = nodeY(band, plot)
            let d2 = (pt.x - nx) * (pt.x - nx) + (pt.y - ny) * (pt.y - ny)
            if d2 <= bestDist {
                bestDist = d2
                bestIdx = idx
            }
        }
        return bestIdx
    }

    private func nodeY(_ band: BandParams, _ r: CGRect) -> CGFloat {
        if band.kind.hasGain { return y(band.gain_db, r) }
        let db = soloedBands.reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: band.freq, sampleRate: sr) }
        return y(db.clamped(to: -dbRange...dbRange), r)
    }

    @ViewBuilder
    private func node(idx: Int, band: BandParams, plot: CGRect) -> some View {
        let selected = store.selectedBandIndex == idx
        let pos = CGPoint(x: x(band.freq, plot), y: nodeY(band, plot))
        ZStack {
            Circle()
                .fill(selected ? Palette.accent : Palette.panel)
            Circle()
                .strokeBorder(band.enabled ? Palette.accent : Color.secondary, lineWidth: 1.5)
            Text("\(idx + 1)")
                .font(.system(size: 9, weight: .semibold).monospacedDigit())
                .foregroundStyle(selected ? Color.white : (band.enabled ? Color.primary : Color.secondary))
        }
        .frame(width: 18, height: 18)
        .opacity(band.enabled ? 1 : 0.6)
        .frame(width: 30, height: 30)
        .contentShape(Circle())
        .position(pos)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { v in
                    focused = true
                    drag(idx: idx, v: v, plot: plot)
                }
                .onEnded { _ in
                    dragIdx = nil
                    dragStart = nil
                }
        )
        .contextMenu { nodeMenu(idx: idx, band: band) }
        .help("\(band.kind.shortLabel) \(formatHz(band.freq))\(band.kind.hasGain ? " " + formatDb(band.gain_db) : "") · Q \(String(format: "%.2f", band.q))\nDrag to move · Scroll for width · ⌥-drag for fine control\nArrows nudge, ⇧ for bigger steps · [ ] or ⌥↑↓ for width · Tab for next band")
        .accessibilityElement()
        .accessibilityLabel(accessibilityLabel(idx: idx, band: band))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityAdjustableAction { dir in
            let up = dir == .increment
            store.beginUndoGroup()
            store.mutate({ s in
                guard idx < s.bands.count else { return }
                let hasGain = s.bands[idx].kind.hasGain
                Self.step(&s.bands[idx], gain: hasGain ? (up ? 0.5 : -0.5) : 0, semitones: hasGain ? 0 : (up ? 1 : -1))
            }, recordUndo: false)
        }
        .accessibilityAction(named: "Delete band") { deleteBand(idx) }
    }

    private func accessibilityLabel(idx: Int, band: BandParams) -> String {
        var parts = ["Band \(idx + 1)", band.kind.shortLabel.lowercased(), formatHz(band.freq)]
        if band.kind.hasGain { parts.append(formatDb(band.gain_db)) }
        parts.append("Q \(String(format: "%.1f", band.q))")
        if !band.enabled { parts.append("off") }
        return parts.joined(separator: ", ")
    }

    // MARK: Keyboard

    private func handleKey(_ press: KeyPress) -> KeyPress.Result {
        let n = store.settings.bands.count
        guard n > 0, press.modifiers.isDisjoint(with: [.command, .control]) else { return .ignored }
        let shift = press.modifiers.contains(.shift)
        let option = press.modifiers.contains(.option)
        let backtab = press.characters == "\u{19}"
        if press.key == .tab || backtab {
            guard press.phase == .down else { return .handled }
            let back = shift || backtab
            let cur = store.selectedBandIndex ?? (back ? 0 : -1)
            store.selectedBandIndex = ((cur + (back ? -1 : 1)) % n + n) % n
            return .handled
        }
        guard let idx = store.selectedBandIndex, idx < n else { return .ignored }
        let mult: Double = shift ? 4 : 1
        let up = press.key == .upArrow, down = press.key == .downArrow
        if (up && option) || press.characters == "]" || press.characters == "}" {
            nudge(idx) { $0.q = ($0.q * pow(1.1, mult)).clamped(to: 0.1...20) }
        } else if (down && option) || press.characters == "[" || press.characters == "{" {
            nudge(idx) { $0.q = ($0.q / pow(1.1, mult)).clamped(to: 0.1...20) }
        } else if up || down {
            guard store.settings.bands[idx].kind.hasGain else { return .ignored }
            nudge(idx) { Self.step(&$0, gain: (up ? 0.5 : -0.5) * mult, semitones: 0) }
        } else if press.key == .rightArrow || press.key == .leftArrow {
            nudge(idx) { Self.step(&$0, gain: 0, semitones: (press.key == .rightArrow ? 1 : -1) * mult) }
        } else {
            return .ignored
        }
        return .handled
    }

    /// Gain in 0.5 dB steps, frequency in 1/12-octave steps.
    private static func step(_ b: inout BandParams, gain: Double, semitones: Double) {
        if gain != 0, b.kind.hasGain {
            b.gain_db = (((b.gain_db + gain) * 2).rounded() / 2).clamped(to: -24...24)
        }
        if semitones != 0 {
            b.freq = (((b.freq * pow(2, semitones / 12)) * 10).rounded() / 10).clamped(to: 20...20000)
        }
    }

    /// Edits one band; rapid repeats on the same band (held keys, a scroll gesture) share one undo step.
    private func nudge(_ idx: Int, _ edit: (inout BandParams) -> Void) {
        guard idx < store.settings.bands.count else { return }
        let now = Date()
        if let last = lastNudge, last.idx == idx, now.timeIntervalSince(last.at) < 0.6 {} else { store.beginUndoGroup() }
        lastNudge = (idx, now)
        store.mutate({ s in if idx < s.bands.count { edit(&s.bands[idx]) } }, recordUndo: false)
    }

    @ViewBuilder
    private func nodeMenu(idx: Int, band: BandParams) -> some View {
        Picker("Type", selection: Binding(get: { band.kind }, set: { k in store.mutate { if idx < $0.bands.count { $0.bands[idx].setKind(k) } } })) {
            ForEach(FilterType.common + FilterType.advanced, id: \.self) { Text($0.label).tag($0) }
        }
        Button(band.enabled ? "Turn Off" : "Turn On") { store.mutate { if idx < $0.bands.count { $0.bands[idx].enabled.toggle() } } }
        Button(store.settings.solo_band == idx ? "Stop Solo" : "Solo") {
            store.mutate({ $0.solo_band = $0.solo_band == idx ? nil : idx }, recordUndo: false)
        }
        Divider()
        Button("Delete Band", role: .destructive) { deleteBand(idx) }
    }

    private func drag(idx: Int, v: DragGesture.Value, plot: CGRect) {
        guard idx < store.settings.bands.count else { return }
        if dragIdx != idx {
            store.beginUndoGroup()
            store.selectedBandIndex = idx
            let b = store.settings.bands[idx]
            dragIdx = idx
            dragStart = (b.freq, b.gain_db, v.startLocation)
        }
        guard let start = dragStart else { return }
        let fine = NSEvent.modifierFlags.contains(.option) ? 0.2 : 1.0
        let dx = (v.location.x - start.point.x) * fine
        let dy = (v.location.y - start.point.y) * fine
        let newF = freq(x(start.freq, plot) + dx, plot).clamped(to: 20...20000)
        let newG = (start.gain - Double(dy / (plot.height / 2)) * dbRange).clamped(to: -24...24)
        store.mutate({ s in
            guard idx < s.bands.count else { return }
            s.bands[idx].freq = (newF * 10).rounded() / 10
            if s.bands[idx].kind.hasGain { s.bands[idx].gain_db = (newG * 10).rounded() / 10 }
        }, recordUndo: false)
    }

    private func addBand(at p: CGPoint, plot: CGRect) {
        guard plot.contains(p), store.settings.bands.count < 64 else { return }
        let f = freq(p.x, plot)
        let g = (gain(p.y, plot) * 2).rounded() / 2
        store.mutate { s in s.bands.append(BandParams(kind: .Peak, freq: (f * 10).rounded() / 10, gain_db: g.clamped(to: -24...24), q: 1.0)) }
        store.selectedBandIndex = store.settings.bands.count - 1
    }

    private func deleteBand(_ idx: Int) {
        store.mutate { s in
            guard idx < s.bands.count else { return }
            s.bands.remove(at: idx)
            if let solo = s.solo_band { s.solo_band = solo == idx ? nil : (solo > idx ? solo - 1 : solo) }
        }
        let n = store.settings.bands.count
        store.selectedBandIndex = n == 0 ? nil : min(idx, n - 1)
    }
}

/// Small read-only curve for one set of bands (used for corrections).
struct MiniCurve: View {
    var bands: [BandParams]
    var range: Double = 12

    var body: some View {
        Canvas { ctx, size in
            let r = CGRect(origin: .zero, size: size)
            ctx.stroke(Path { $0.move(to: CGPoint(x: 0, y: r.midY)); $0.addLine(to: CGPoint(x: r.maxX, y: r.midY)) }, with: .color(Palette.gridStrong), lineWidth: 1)
            var p = Path()
            let steps = 120
            for i in 0...steps {
                let t = Double(i) / Double(steps)
                let f = 20 * pow(1000.0, t)
                let db = bands.reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: 48000) }
                let pt = CGPoint(x: CGFloat(t) * r.width, y: r.midY - CGFloat((db / range).clamped(to: -1...1)) * r.height / 2)
                if i == 0 { p.move(to: pt) } else { p.addLine(to: pt) }
            }
            ctx.stroke(p, with: .color(Palette.accent), lineWidth: 1.5)
        }
    }
}
