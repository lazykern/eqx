import AppKit
import SwiftUI

struct EqCanvasView: View {
    @Bindable var store: EqxStore
    var dbRange: Double = 18.0
    var showSpectrum: Bool = true
    var interactive: Bool = true

    @State private var dragBandIdx: Int? = nil
    @State private var dragStartFreq: Double = 1000.0
    @State private var dragStartGain: Double = 0.0
    @State private var hoverPoint: CGPoint? = nil

    private func xForFreq(_ freq: Double, width: CGFloat) -> CGFloat {
        let t = log10(min(max(freq, 20.0), 20_000.0) / 20.0) / log10(20_000.0 / 20.0)
        return CGFloat(t) * width
    }

    private func freqForX(_ x: CGFloat, width: CGFloat) -> Double {
        let t = min(max(Double(x / max(width, 1)), 0.0), 1.0)
        return 20.0 * pow(20_000.0 / 20.0, t)
    }

    private func yForDb(_ db: Double, height: CGFloat) -> CGFloat {
        let norm = (db + dbRange) / (2.0 * dbRange)
        return height * CGFloat(1.0 - min(max(norm, 0.0), 1.0))
    }

    private func dbForY(_ y: CGFloat, height: CGFloat) -> Double {
        let norm = 1.0 - min(max(Double(y / max(height, 1)), 0.0), 1.0)
        return (norm * 2.0 - 1.0) * dbRange
    }

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width
            let h = geo.size.height
            let sr = max(store.status?.sample_rate ?? 48_000.0, 8_000.0)

            ZStack(alignment: .topLeading) {
                Canvas { ctx, size in
                    drawGrid(ctx: &ctx, size: size)
                    if showSpectrum, store.visualizerStyle != .off, let spec = store.status?.spectrum, !spec.isEmpty {
                        switch store.visualizerStyle {
                        case .smoothSpline:
                            drawSplineSpectrum(ctx: &ctx, size: size, spec: spec, peaks: store.spectrumPeaks)
                        case .ledBars:
                            drawLedBarsSpectrum(ctx: &ctx, size: size, spec: spec, peaks: store.spectrumPeaks)
                        case .ribbon:
                            drawRibbonSpectrum(ctx: &ctx, size: size, spec: spec)
                        case .off:
                            break
                        }
                    }
                    drawSelectedBandFill(ctx: &ctx, size: size, sr: sr)
                    drawCombinedCurve(ctx: &ctx, size: size, sr: sr)
                }
                .background(StudioTheme.canvasBg)
                .contentShape(Rectangle())
                .onContinuousHover { phase in
                    guard interactive else { return }
                    switch phase {
                    case .active(let loc): hoverPoint = loc
                    case .ended: hoverPoint = nil
                    }
                }
                .gesture(
                    SpatialTapGesture(count: 2)
                        .onEnded { val in
                            guard interactive else { return }
                            let f = freqForX(val.location.x, width: w).rounded()
                            let g = (dbForY(val.location.y, height: h) * 2).rounded() / 2
                            store.mutate { s in
                                guard s.bands.count < 64 else { return }
                                s.bands.append(BandParams(kind: .Peak, freq: f, gain_db: g, q: 1.0))
                            }
                            store.selectedBandIndex = max(0, store.settings.bands.count - 1)
                        }
                )

                if interactive {
                    ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, band in
                        bandNodeView(idx: idx, band: band, width: w, height: h)
                    }

                    // Top-left cursor frequency + note readout
                    if let hp = hoverPoint, dragBandIdx == nil {
                        let hf = freqForX(hp.x, width: w)
                        let hd = dbForY(hp.y, height: h)
                        Text("\(formatFreq(hf)) · \(musicalNote(for: hf)) · \(String(format: "%+.1f dB", hd))")
                            .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(StudioTheme.textSecondary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(StudioTheme.surface.opacity(0.85), in: Capsule())
                            .overlay(Capsule().stroke(StudioTheme.border, lineWidth: 0.75))
                            .padding(8)
                    }

                    // Live floating readout while dragging a node
                    if let dIdx = dragBandIdx, dIdx < store.settings.bands.count {
                        let b = store.settings.bands[dIdx]
                        Text("#\(dIdx + 1)  \(formatFreq(b.freq)) (\(musicalNote(for: b.freq))) · \(String(format: "%+.1f dB", b.gain_db)) · Q \(String(format: "%.2f", b.q))")
                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                            .foregroundStyle(StudioTheme.textPrimary)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(StudioTheme.elevated.opacity(0.92), in: Capsule())
                            .overlay(Capsule().stroke(StudioTheme.borderStrong, lineWidth: 1))
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }

                    // Appear-on-demand Pro-Q floating inspector pill
                    if let selIdx = store.selectedBandIndex, selIdx < store.settings.bands.count, dragBandIdx == nil {
                        VStack {
                            Spacer()
                            floatingBandHud(idx: selIdx, band: store.settings.bands[selIdx])
                                .padding(.bottom, 18)
                        }
                        .frame(maxWidth: .infinity)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(StudioTheme.border, lineWidth: 1))
        }
    }

    private func bandColor(_ band: BandParams, selected: Bool) -> Color {
        if !band.enabled { return StudioTheme.textMuted.opacity(0.6) }
        if selected { return StudioTheme.amber }
        switch band.kind {
        case .Peak: return StudioTheme.cyan
        case .LowShelf, .HighShelf: return Color(red: 0.376, green: 0.647, blue: 0.980)
        case .LowPass, .HighPass: return StudioTheme.amber
        case .BandPass, .Notch: return StudioTheme.coral
        case .AllPass, .TiltShelf: return StudioTheme.indigo
        }
    }

    private func drawGrid(ctx: inout GraphicsContext, size: CGSize) {
        let gridFreqs: [(Double, String)] = [
            (32.7, "33 C1"),
            (65.4, "65 C2"),
            (130.8, "131 C3"),
            (261.6, "262 C4"),
            (523.3, "523 C5"),
            (1000, "1k"),
            (2000, "2k"),
            (5000, "5k"),
            (10000, "10k"),
        ]
        for (f, label) in gridFreqs {
            let x = xForFreq(f, width: size.width)
            var p = Path()
            p.move(to: CGPoint(x: x, y: 0))
            p.addLine(to: CGPoint(x: x, y: size.height))
            ctx.stroke(p, with: .color(Color.white.opacity(0.055)), lineWidth: 1)
            if interactive {
                ctx.draw(
                    Text(label).font(.system(size: 8.5, design: .monospaced)).foregroundStyle(StudioTheme.textMuted),
                    at: CGPoint(x: x + 3, y: size.height - 4),
                    anchor: .bottomLeading
                )
            }
        }
        let step: Double = dbRange <= 6 ? 3.0 : 6.0
        var db = -dbRange + step
        while db < dbRange {
            let y = yForDb(db, height: size.height)
            var p = Path()
            p.move(to: CGPoint(x: 0, y: y))
            p.addLine(to: CGPoint(x: size.width, y: y))
            let isZero = abs(db) < 0.01
            ctx.stroke(p, with: .color(Color.white.opacity(isZero ? 0.18 : 0.055)), lineWidth: isZero ? 1.2 : 1)
            if interactive {
                ctx.draw(
                    Text("\(Int(db))").font(.system(size: 8.5, design: .monospaced)).foregroundStyle(StudioTheme.textMuted),
                    at: CGPoint(x: 5, y: y - 2),
                    anchor: .bottomLeading
                )
            }
            db += step
        }
    }

    private func normalizedBins(_ spec: [Float]) -> [Double] {
        let count = max(spec.count, 1)
        var vals = [Double](repeating: 0.0, count: spec.count)
        var maxTiltDb = -90.0
        for (i, raw) in spec.enumerated() {
            let hz = 20.0 * pow(1000.0, (Double(i) + 0.5) / Double(count))
            let tilted = Double(raw) + 4.5 * log2(hz / 1000.0)
            vals[i] = tilted
            if tilted > maxTiltDb { maxTiltDb = tilted }
        }
        let agcBoost: Double
        if store.visualizerAgc, maxTiltDb > -78.0, maxTiltDb < -12.0 {
            agcBoost = min(-12.0 - maxTiltDb, 28.0)
        } else {
            agcBoost = 0.0
        }
        return vals.map { min(max(($0 + agcBoost + 78.0) / 78.0, 0.0), 1.0) }
    }

    private func spectrumPoints(norm: [Double], size: CGSize) -> [CGPoint] {
        let count = max(norm.count, 1)
        return norm.enumerated().map { i, n in
            let x = CGFloat((Double(i) + 0.5) / Double(count)) * size.width
            let y = size.height * CGFloat(1.0 - n * 0.90)
            return CGPoint(x: x, y: y)
        }
    }

    private func smoothPath(points: [CGPoint], closedBottom height: CGFloat?) -> Path {
        var path = Path()
        guard let first = points.first else { return path }
        if let h = height {
            path.move(to: CGPoint(x: 0, y: h))
            path.addLine(to: first)
        } else {
            path.move(to: first)
        }
        if points.count > 1 {
            for i in 1..<points.count {
                let prev = points[i - 1]
                let curr = points[i]
                let mid = CGPoint(x: (prev.x + curr.x) * 0.5, y: (prev.y + curr.y) * 0.5)
                path.addQuadCurve(to: mid, control: prev)
            }
            if let last = points.last {
                path.addLine(to: last)
            }
        }
        if let h = height, let last = points.last {
            path.addLine(to: CGPoint(x: last.x, y: h))
            path.closeSubpath()
        }
        return path
    }

    private func drawSplineSpectrum(ctx: inout GraphicsContext, size: CGSize, spec: [Float], peaks: [Float]) {
        let norm = normalizedBins(spec)
        let pts = spectrumPoints(norm: norm, size: size)
        let fillPath = smoothPath(points: pts, closedBottom: size.height)
        ctx.fill(fillPath, with: .linearGradient(
            Gradient(colors: [StudioTheme.cyan.opacity(0.32), StudioTheme.indigo.opacity(0.14), Color.clear]),
            startPoint: CGPoint(x: 0, y: 0),
            endPoint: CGPoint(x: 0, y: size.height)
        ))
        let strokePath = smoothPath(points: pts, closedBottom: nil)
        ctx.stroke(strokePath, with: .color(StudioTheme.cyan.opacity(0.65)), lineWidth: 1.5)

        if peaks.count == spec.count {
            let peakNorm = normalizedBins(peaks)
            let peakPts = spectrumPoints(norm: peakNorm, size: size)
            let peakPath = smoothPath(points: peakPts, closedBottom: nil)
            ctx.stroke(peakPath, with: .color(Color.white.opacity(0.28)), lineWidth: 1.0)
        }
    }

    private func drawLedBarsSpectrum(ctx: inout GraphicsContext, size: CGSize, spec: [Float], peaks: [Float]) {
        let norm = normalizedBins(spec)
        let peakNorm = peaks.count == spec.count ? normalizedBins(peaks) : norm
        let bars = 36
        let step = max(norm.count / bars, 1)
        let colW = size.width / CGFloat(bars)
        let segH: CGFloat = 3.5
        let segGap: CGFloat = 1.5
        let stride = segH + segGap

        for b in 0..<bars {
            let start = b * step
            let end = min((b + 1) * step, norm.count)
            guard start < end else { continue }
            let val = norm[start..<end].max() ?? 0.0
            let pk = peakNorm[start..<end].max() ?? val
            let barH = CGFloat(val * 0.90) * size.height
            let x = CGFloat(b) * colW + 1.5
            let w = max(colW - 3.0, 2.0)

            var y = size.height - segH
            while y >= size.height - barH {
                let heightRatio = 1.0 - (y / max(size.height, 1))
                let col: Color
                if heightRatio > 0.78 { col = StudioTheme.coral }
                else if heightRatio > 0.56 { col = StudioTheme.amber }
                else if heightRatio > 0.30 { col = StudioTheme.cyan }
                else { col = StudioTheme.emerald }
                ctx.fill(
                    Path(roundedRect: CGRect(x: x, y: y, width: w, height: segH), cornerRadius: 1.2),
                    with: .color(col.opacity(0.85))
                )
                y -= stride
            }

            if pk > 0.04 {
                let py = max(size.height * CGFloat(1.0 - pk * 0.90), 2)
                ctx.fill(
                    Path(roundedRect: CGRect(x: x, y: py, width: w, height: 2.0), cornerRadius: 1.0),
                    with: .color(Color.white.opacity(0.75))
                )
            }
        }
    }

    private func drawRibbonSpectrum(ctx: inout GraphicsContext, size: CGSize, spec: [Float]) {
        let norm = normalizedBins(spec)
        let midY = size.height * 0.5
        let count = max(norm.count, 1)
        var upper: [CGPoint] = []
        var lower: [CGPoint] = []
        for (i, n) in norm.enumerated() {
            let x = CGFloat((Double(i) + 0.5) / Double(count)) * size.width
            let amp = CGFloat(n) * (size.height * 0.42)
            upper.append(CGPoint(x: x, y: midY - amp))
            lower.append(CGPoint(x: x, y: midY + amp))
        }
        var path = Path()
        if let f = upper.first { path.move(to: f) }
        for pt in upper.dropFirst() { path.addLine(to: pt) }
        for pt in lower.reversed() { path.addLine(to: pt) }
        path.closeSubpath()
        ctx.fill(path, with: .linearGradient(
            Gradient(colors: [StudioTheme.indigo.opacity(0.32), StudioTheme.cyan.opacity(0.22)]),
            startPoint: CGPoint(x: 0, y: 0),
            endPoint: CGPoint(x: size.width, y: size.height)
        ))
    }

    private func drawSelectedBandFill(ctx: inout GraphicsContext, size: CGSize, sr: Double) {
        guard interactive, let idx = store.selectedBandIndex, idx < store.settings.bands.count else { return }
        let band = store.settings.bands[idx]
        guard band.enabled && !store.settings.bypass else { return }
        let effPre = BiquadEval.effectivePreampDb(store.settings, sampleRate: sr)
        let baseY = yForDb(effPre, height: size.height)
        var path = Path()
        path.move(to: CGPoint(x: 0, y: baseY))
        let steps = 120
        for i in 0...steps {
            let x = CGFloat(i) / CGFloat(steps) * size.width
            let hz = freqForX(x, width: size.width)
            let db = effPre + BiquadEval.magnitudeDb(band: band, freq: hz, sampleRate: sr)
            path.addLine(to: CGPoint(x: x, y: yForDb(db, height: size.height)))
        }
        path.addLine(to: CGPoint(x: size.width, y: baseY))
        path.closeSubpath()
        ctx.fill(path, with: .color(StudioTheme.amber.opacity(0.14)))
    }

    private func drawCombinedCurve(ctx: inout GraphicsContext, size: CGSize, sr: Double) {
        let effPre = BiquadEval.effectivePreampDb(store.settings, sampleRate: sr)
        let solo = store.settings.solo_band.flatMap { $0 < store.settings.bands.count ? $0 : nil }
        var path = Path()
        let steps = 180
        for i in 0...steps {
            let x = CGFloat(i) / CGFloat(steps) * size.width
            let hz = freqForX(x, width: size.width)
            let db: Double
            if store.settings.bypass {
                db = 0.0
            } else {
                db = store.settings.bands.enumerated().reduce(effPre) { acc, item in
                    if let solo, solo != item.offset { return acc }
                    return acc + BiquadEval.magnitudeDb(band: item.element, freq: hz, sampleRate: sr)
                }
            }
            let pt = CGPoint(x: x, y: yForDb(db, height: size.height))
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        let curveColor = store.settings.bypass ? StudioTheme.textMuted : StudioTheme.cyan
        if !store.settings.bypass {
            ctx.stroke(path, with: .color(curveColor.opacity(0.24)), lineWidth: interactive ? 6.5 : 4.5)
        }
        ctx.stroke(path, with: .color(curveColor), lineWidth: interactive ? 2.2 : 1.7)
    }

    @ViewBuilder
    private func bandNodeView(idx: Int, band: BandParams, width w: CGFloat, height h: CGFloat) -> some View {
        let nx = xForFreq(band.freq, width: w)
        let ny = yForDb(band.gain_db, height: h)
        let isSel = store.selectedBandIndex == idx
        let isSolo = store.settings.solo_band == idx
        let col = bandColor(band, selected: isSel)
        let diam: CGFloat = isSel ? 22 : 17
        let px = min(max(nx, 12), max(w - 12, 12))
        let py = min(max(ny, 12), max(h - 12, 12))

        ZStack {
            if isSel {
                Circle()
                    .fill(col.opacity(0.22))
                    .frame(width: diam + 10, height: diam + 10)
            }
            Circle()
                .fill(StudioTheme.bg)
                .frame(width: diam, height: diam)
                .overlay(Circle().stroke(isSolo ? StudioTheme.amber : col, lineWidth: isSel ? 2.5 : 2.0))
                .overlay(
                    Text("\(idx + 1)")
                        .font(.system(size: 9, weight: .bold, design: .monospaced))
                        .foregroundStyle(isSel ? col : StudioTheme.textPrimary)
                )
        }
        .shadow(color: isSel ? col.opacity(0.6) : .clear, radius: 5)
        .position(x: px, y: py)
        .onTapGesture(count: 1) {
            store.selectedBandIndex = idx
        }
        .onTapGesture(count: 2) {
            store.mutate { s in
                guard idx < s.bands.count else { return }
                if abs(s.bands[idx].gain_db) > 0.05 {
                    s.bands[idx].gain_db = 0.0
                } else {
                    s.bands[idx].enabled.toggle()
                }
            }
        }
        .onScrollWheel { dy in
            guard idx < store.settings.bands.count else { return }
            store.beginUndoGroup()
            let factor = exp(dy * 0.04)
            store.mutate({ s in
                guard idx < s.bands.count else { return }
                s.bands[idx].q = ((s.bands[idx].q * factor).clamped(to: 0.1...18.0) * 100.0).rounded() / 100.0
            }, recordUndo: false)
        }
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { val in
                    if dragBandIdx == nil {
                        dragBandIdx = idx
                        store.selectedBandIndex = idx
                        dragStartFreq = band.freq
                        dragStartGain = band.gain_db
                        store.beginUndoGroup()
                    }
                    let fine = NSEvent.modifierFlags.contains(.option)
                    let nf: Double
                    let ng: Double
                    if fine {
                        let ratio = pow(2.0, Double(val.translation.width) / max(w * 0.4, 80.0))
                        nf = (dragStartFreq * ratio).rounded()
                        let dg = -Double(val.translation.height) / max(h, 80.0) * (dbRange * 0.5)
                        ng = ((dragStartGain + dg) * 4.0).rounded() / 4.0
                    } else {
                        nf = freqForX(val.location.x, width: w).rounded()
                        ng = (dbForY(val.location.y, height: h) * 2.0).rounded() / 2.0
                    }
                    store.mutate({ s in
                        guard idx < s.bands.count else { return }
                        s.bands[idx].freq = nf.clamped(to: 20.0...20_000.0)
                        s.bands[idx].gain_db = ng.clamped(to: -24.0...24.0)
                    }, recordUndo: false)
                }
                .onEnded { _ in
                    dragBandIdx = nil
                }
        )
        .contextMenu { bandContextMenu(idx: idx, band: band, isSolo: isSolo) }
    }

    @ViewBuilder
    private func bandContextMenu(idx: Int, band: BandParams, isSolo: Bool) -> some View {
        Button(band.enabled ? "Disable Band" : "Enable Band") {
            store.mutate { if idx < $0.bands.count { $0.bands[idx].enabled.toggle() } }
        }
        Button(isSolo ? "Unsolo Band" : "Solo Band") {
            store.mutate { $0.solo_band = ($0.solo_band == idx) ? nil : idx }
        }
        Menu("Filter Type") {
            ForEach(FilterType.allCases, id: \.self) { t in
                Button(t.rawValue) { store.mutate { if idx < $0.bands.count { $0.bands[idx].kind = t } } }
            }
        }
        Menu("Channel") {
            ForEach(ChannelMode.allCases, id: \.self) { ch in
                Button(ch.rawValue) { store.mutate { if idx < $0.bands.count { $0.bands[idx].channel = ch } } }
            }
        }
        Menu("Q Preset") {
            ForEach([0.5, 0.71, 1.0, 1.41, 2.5, 5.0, 10.0], id: \.self) { qv in
                Button(String(format: "Q %.2f", qv)) { store.mutate { if idx < $0.bands.count { $0.bands[idx].q = qv } } }
            }
        }
        Divider()
        Button("Delete Band", role: .destructive) {
            store.mutate {
                guard idx < $0.bands.count else { return }
                $0.bands.remove(at: idx)
                if $0.solo_band == idx { $0.solo_band = nil }
            }
            store.selectedBandIndex = store.settings.bands.isEmpty ? nil : max(0, idx - 1)
        }
    }

    @ViewBuilder
    private func floatingBandHud(idx: Int, band: BandParams) -> some View {
        let isSolo = store.settings.solo_band == idx
        HStack(spacing: 10) {
            Button {
                store.mutate { if idx < $0.bands.count { $0.bands[idx].enabled.toggle() } }
            } label: {
                HStack(spacing: 5) {
                    Circle()
                        .fill(band.enabled ? bandColor(band, selected: true) : StudioTheme.textMuted)
                        .frame(width: 7, height: 7)
                    Text("#\(idx + 1)")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .foregroundStyle(StudioTheme.textPrimary)
                }
            }
            .buttonStyle(.plain)
            .help("Toggle Band Power")

            Menu(band.kind.rawValue) {
                ForEach(FilterType.allCases, id: \.self) { t in
                    Button(t.rawValue) { store.mutate { if idx < $0.bands.count { $0.bands[idx].kind = t } } }
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .font(.system(size: 11, weight: .medium))

            Menu(band.channel.shortLabel) {
                ForEach(ChannelMode.allCases, id: \.self) { ch in
                    Button(ch.rawValue) { store.mutate { if idx < $0.bands.count { $0.bands[idx].channel = ch } } }
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .font(.system(size: 11, weight: .semibold, design: .monospaced))

            Divider().frame(height: 14)

            Text("\(formatFreq(band.freq)) · \(musicalNote(for: band.freq))")
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(StudioTheme.textPrimary)

            Text(String(format: "%+.1f dB", band.gain_db))
                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                .foregroundStyle(abs(band.gain_db) > 0.05 ? StudioTheme.cyan : StudioTheme.textSecondary)

            HStack(spacing: 4) {
                Text("Q")
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(StudioTheme.textSecondary)
                Text(String(format: "%.2f", band.q))
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .foregroundStyle(StudioTheme.textPrimary)
                    .onScrollWheel { dy in
                        store.beginUndoGroup()
                        let factor = exp(dy * 0.04)
                        store.mutate({ s in
                            guard idx < s.bands.count else { return }
                            s.bands[idx].q = ((s.bands[idx].q * factor).clamped(to: 0.1...18.0) * 100.0).rounded() / 100.0
                        }, recordUndo: false)
                    }
                    .help("Scroll wheel on node or Q to adjust Q")
            }

            Divider().frame(height: 14)

            Button {
                store.mutate { $0.solo_band = ($0.solo_band == idx) ? nil : idx }
            } label: {
                Image(systemName: "headphones")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(isSolo ? StudioTheme.amber : StudioTheme.textSecondary)
            }
            .buttonStyle(.plain)
            .help("Solo Band")

            Button {
                store.mutate { if idx < $0.bands.count { $0.bands[idx].gain_db = 0.0 } }
            } label: {
                Text("0dB")
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(StudioTheme.textSecondary)
            }
            .buttonStyle(.plain)
            .help("Zero Band Gain")

            Button {
                store.mutate {
                    guard idx < $0.bands.count else { return }
                    $0.bands.remove(at: idx)
                    if $0.solo_band == idx { $0.solo_band = nil }
                }
                store.selectedBandIndex = store.settings.bands.isEmpty ? nil : max(0, idx - 1)
            } label: {
                Image(systemName: "trash")
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.coral.opacity(0.9))
            }
            .buttonStyle(.plain)
            .help("Delete Band")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(StudioTheme.surface.opacity(0.92), in: Capsule())
        .overlay(Capsule().stroke(StudioTheme.borderStrong, lineWidth: 1))
        .shadow(color: Color.black.opacity(0.45), radius: 8, y: 3)
    }
}

extension Comparable {
    func clamped(to r: ClosedRange<Self>) -> Self {
        min(max(self, r.lowerBound), r.upperBound)
    }
}
