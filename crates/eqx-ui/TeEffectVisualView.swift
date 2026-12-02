import SwiftUI

struct TeEffectVisualView: View {
    let effect: EffectSpec
    let bypassed: Bool

    private var active: Bool { !bypassed && effect.isEnabled }
    private var primaryColor: Color { active ? TeColor.param(.blue) : TeColor.dim }
    private var secondaryColor: Color { active ? TeColor.param(.green) : TeColor.dim }
    private var warnColor: Color { active ? TeColor.param(.orange) : TeColor.dim }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(headerTitle)
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                Spacer()
                Text(headerMeta)
                    .font(TeFont.body)
                    .foregroundStyle(active ? TeColor.text : TeColor.dim)
            }

            Canvas { ctx, size in
                drawGrid(ctx: ctx, size: size)
                switch effect {
                case .Compressor(let p): drawCompressor(ctx: ctx, size: size, p: p)
                case .BassEnhancer(let p): drawBassEnhancer(ctx: ctx, size: size, p: p)
                case .Loudness(let p): drawLoudness(ctx: ctx, size: size, p: p)
                case .MagicBoost(let p): drawMagicBoost(ctx: ctx, size: size, p: p)
                case .DeEsser(let p): drawDeEsser(ctx: ctx, size: size, p: p)
                case .Exciter(let p): drawExciter(ctx: ctx, size: size, p: p)
                case .Tube(let p): drawTube(ctx: ctx, size: size, p: p)
                case .Crossfeed(let p): drawCrossfeed(ctx: ctx, size: size, p: p)
                case .Widener(let p): drawWidener(ctx: ctx, size: size, p: p)
                case .Reverb(let p): drawReverb(ctx: ctx, size: size, p: p)
                case .AutoGain(let p): drawAutoGain(ctx: ctx, size: size, p: p)
                case .StereoUtil(let p): drawStereoUtil(ctx: ctx, size: size, p: p)
                case .Convolver(let p): drawConvolver(ctx: ctx, size: size, p: p)
                case .AudioUnit(let a): drawAudioUnit(ctx: ctx, size: size, a: a)
                }
            }
            .frame(height: 92)
            .background(TeColor.canvas)
            .overlay(Rectangle().strokeBorder(TeColor.gridZero, lineWidth: 1))
        }
    }

    private var headerTitle: String {
        switch effect {
        case .Compressor: return "Transfer curve (-60 to 0 dB)"
        case .BassEnhancer: return "Harmonic band (20 Hz - 2 kHz)"
        case .Loudness: return "Equal-loudness contour (20 Hz - 20 kHz)"
        case .MagicBoost: return "3-band crossover (20 Hz - 20 kHz)"
        case .DeEsser: return "Sibilance band (2 kHz - 16 kHz)"
        case .Exciter: return "High-frequency harmonics (500 Hz - 20 kHz)"
        case .Tube: return "Saturation curve (-1 to +1)"
        case .Crossfeed: return "Crossfeed filter (20 Hz - 20 kHz)"
        case .Widener: return "Stereo width & bass mono"
        case .Reverb: return "Decay envelope (0 - 1500 ms)"
        case .AutoGain: return "Leveling curve (-60 to 0 LUFS)"
        case .StereoUtil: return "Channel routing & M/S trim"
        case .Convolver: return "Impulse response mix & gain"
        case .AudioUnit: return "Audio Unit state"
        }
    }

    private var headerMeta: String {
        switch effect {
        case .Compressor(let p):
            let det = p.rms_mode ? "RMS" : "Peak"
            return String(format: "%.0f dB · %.1f:1 · %@", p.threshold_db, p.ratio, det)
        case .BassEnhancer(let p):
            return p.listen ? "SOLO HARMONICS" : "\(formatHz(p.freq)) → \(formatHz(p.ceiling_hz))"
        case .Loudness(let p):
            return "\(formatHz(p.bass_freq)) · \(Int((p.amount * 100).rounded()))%"
        case .MagicBoost(let p):
            return "\(formatHz(p.low_xover)) / \(formatHz(p.high_xover))"
        case .DeEsser(let p):
            return p.listen ? "SOLO SIBILANCE" : String(format: "%@ · Q %.1f", formatHz(p.freq), p.q)
        case .Exciter(let p):
            return p.listen ? "SOLO HARMONICS" : "> \(formatHz(p.freq))"
        case .Tube(let p):
            return "Drive \(Int((p.drive * 100).rounded()))% · Mix \(Int((p.mix * 100).rounded()))%"
        case .Crossfeed(let p):
            return String(format: "%.1f dB @ %@ · %.2f ms", p.level_db, formatHz(p.cutoff), p.delay_ms)
        case .Widener(let p):
            let bm = p.bass_mono_hz > 20 ? " · Mono < \(formatHz(p.bass_mono_hz))" : ""
            return "\(Int((p.width * 100).rounded()))%\(bm)"
        case .Reverb(let p):
            return String(format: "Pre %.0f ms · Mix %d%%", p.pre_delay_ms, Int((p.mix * 100).rounded()))
        case .AutoGain(let p):
            return String(format: "%.1f LUFS (+%.0f / -%.0f dB)", p.target_lufs, p.max_boost_db, p.max_cut_db)
        case .StereoUtil(let p):
            var tags: [String] = []
            if p.mono { tags.append("MONO") }
            if p.swap_lr { tags.append("SWAP") }
            if p.invert_l { tags.append("ØL") }
            if p.invert_r { tags.append("ØR") }
            return tags.isEmpty ? TeFormat.balance(p.balance, compact: true) : tags.joined(separator: " · ")
        case .Convolver(let p):
            let name = p.ir_path.isEmpty ? "No IR" : URL(fileURLWithPath: p.ir_path).lastPathComponent
            return String(format: "%@ · %+.1f dB", name, p.gain_db)
        case .AudioUnit(let a):
            return "\(a.params.count) params"
        }
    }

    private func drawGrid(ctx: GraphicsContext, size: CGSize) {
        var g = Path()
        for i in 1..<4 {
            let y = size.height * CGFloat(i) / 4.0
            g.move(to: CGPoint(x: 0, y: y))
            g.addLine(to: CGPoint(x: size.width, y: y))
        }
        for i in 1..<6 {
            let x = size.width * CGFloat(i) / 6.0
            g.move(to: CGPoint(x: x, y: 0))
            g.addLine(to: CGPoint(x: x, y: size.height))
        }
        ctx.stroke(g, with: .color(TeColor.grid), lineWidth: 1)
    }

    private func logX(_ f: Double, minF: Double, maxF: Double, w: CGFloat) -> CGFloat {
        let lo = log10(minF), hi = log10(maxF)
        let t = (log10(max(minF, min(maxF, f))) - lo) / max(0.001, hi - lo)
        return CGFloat(t) * w
    }

    private func drawCompressor(ctx: GraphicsContext, size: CGSize, p: CompressorParams) {
        let w = size.width, h = size.height
        var unity = Path()
        unity.move(to: CGPoint(x: 0, y: h))
        unity.addLine(to: CGPoint(x: w, y: 0))
        ctx.stroke(unity, with: .color(TeColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let tx = CGFloat((p.threshold_db + 60.0) / 60.0) * w
        var tLine = Path()
        tLine.move(to: CGPoint(x: tx, y: 0))
        tLine.addLine(to: CGPoint(x: tx, y: h))
        ctx.stroke(tLine, with: .color(TeColor.gridZero), lineWidth: 1)

        var curve = Path()
        let steps = 80
        let slope = 1.0 - 1.0 / max(1.0, p.ratio)
        let halfKnee = p.knee_db * 0.5
        for i in 0...steps {
            let xNorm = Double(i) / Double(steps)
            let inDb = -60.0 + xNorm * 60.0
            let over = inDb - p.threshold_db
            let gr: Double
            if p.knee_db > 0.0 && over > -halfKnee && over < halfKnee {
                let x = over + halfKnee
                gr = slope * (x * x) / (2.0 * p.knee_db)
            } else if over > 0.0 {
                gr = over * slope
            } else {
                gr = 0.0
            }
            let wetOut = inDb - gr + p.makeup_db
            let outDb = inDb * (1.0 - p.mix) + wetOut * p.mix
            let yNorm = ((outDb + 60.0) / 60.0).clamped(to: 0...1)
            let pt = CGPoint(x: CGFloat(xNorm) * w, y: h - CGFloat(yNorm) * h)
            if i == 0 { curve.move(to: pt) } else { curve.addLine(to: pt) }
        }
        ctx.stroke(curve, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawBassEnhancer(ctx: GraphicsContext, size: CGSize, p: BassParams) {
        let w = size.width, h = size.height
        let minF = 20.0, maxF = 2000.0
        let baseY = h * 0.82

        let xFloor = logX(p.floor_hz, minF: minF, maxF: maxF, w: w)
        let xFreq = logX(p.freq, minF: minF, maxF: maxF, w: w)
        let xHarmLo = logX(p.freq * 1.8, minF: minF, maxF: maxF, w: w)
        let xCeil = logX(p.ceiling_hz, minF: minF, maxF: maxF, w: w)

        // Fundamental pickup zone
        let fundRect = CGRect(x: p.floor_active ? xFloor : 0, y: h * 0.25, width: max(4, xFreq - (p.floor_active ? xFloor : 0)), height: baseY - h * 0.25)
        ctx.fill(Path(fundRect), with: .color(primaryColor.opacity(0.18)))

        // Generated harmonics band
        let harmHeight = CGFloat(0.15 + 0.6 * p.amount) * (baseY - 8)
        let harmRect = CGRect(x: xHarmLo, y: baseY - harmHeight, width: max(4, xCeil - xHarmLo), height: harmHeight)
        ctx.fill(Path(harmRect), with: .color(secondaryColor.opacity(0.24)))

        var harmCurve = Path()
        harmCurve.move(to: CGPoint(x: xHarmLo, y: baseY))
        harmCurve.addLine(to: CGPoint(x: xHarmLo + 10, y: baseY - harmHeight))
        harmCurve.addLine(to: CGPoint(x: max(xHarmLo + 12, xCeil - 10), y: baseY - harmHeight))
        harmCurve.addLine(to: CGPoint(x: xCeil, y: baseY))
        ctx.stroke(harmCurve, with: .color(secondaryColor), lineWidth: 2)

        if p.floor_active {
            var fl = Path()
            fl.move(to: CGPoint(x: xFloor, y: 0))
            fl.addLine(to: CGPoint(x: xFloor, y: h))
            ctx.stroke(fl, with: .color(warnColor), style: StrokeStyle(lineWidth: 1.5, dash: [3, 3]))
        }
    }

    private func drawLoudness(ctx: GraphicsContext, size: CGSize, p: LoudnessParams) {
        let w = size.width, h = size.height
        let midY = h * 0.55
        var zero = Path()
        zero.move(to: CGPoint(x: 0, y: midY))
        zero.addLine(to: CGPoint(x: w, y: midY))
        ctx.stroke(zero, with: .color(TeColor.gridZero), lineWidth: 1)

        let lowGain = 9.0 * p.amount * (p.bass_bias * 2.0)
        let highGain = 4.5 * p.amount * (p.treble_bias * 2.0)
        let steps = 90
        var path = Path()
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = 20.0 * pow(1000.0, t)
            let lowShelf = lowGain / (1.0 + pow(f / max(20.0, p.bass_freq), 2.0))
            let highShelf = highGain / (1.0 + pow(10000.0 / f, 2.0))
            let totalDb = lowShelf + highShelf + p.output_db
            let y = midY - CGFloat(totalDb / 18.0) * (h * 0.42)
            let pt = CGPoint(x: CGFloat(t) * w, y: y.clamped(to: 4...(h - 4)))
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        ctx.stroke(path, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawMagicBoost(ctx: GraphicsContext, size: CGSize, p: MagicBoostParams) {
        let w = size.width, h = size.height
        let xLow = logX(p.low_xover, minF: 20, maxF: 20000, w: w)
        let xHigh = logX(p.high_xover, minF: 20, maxF: 20000, w: w)
        let baseY = h * 0.72

        var xovers = Path()
        xovers.move(to: CGPoint(x: xLow, y: 0)); xovers.addLine(to: CGPoint(x: xLow, y: h))
        xovers.move(to: CGPoint(x: xHigh, y: 0)); xovers.addLine(to: CGPoint(x: xHigh, y: h))
        ctx.stroke(xovers, with: .color(TeColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let lowLift = CGFloat(p.amount) * h * 0.45
        let hiLift = CGFloat(p.clarity) * h * 0.42
        var curve = Path()
        curve.move(to: CGPoint(x: 0, y: baseY - lowLift))
        curve.addLine(to: CGPoint(x: xLow, y: baseY - lowLift * 0.8))
        curve.addLine(to: CGPoint(x: (xLow + xHigh) * 0.5, y: baseY))
        curve.addLine(to: CGPoint(x: xHigh, y: baseY - hiLift * 0.7))
        curve.addLine(to: CGPoint(x: w, y: baseY - hiLift))
        ctx.stroke(curve, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawDeEsser(ctx: GraphicsContext, size: CGSize, p: DeEsserParams) {
        let w = size.width, h = size.height
        let baseY = h * 0.78
        let thY = h * CGFloat(1.0 - ((p.threshold_db + 48.0) / 48.0).clamped(to: 0.08...0.92))

        var th = Path()
        th.move(to: CGPoint(x: 0, y: thY))
        th.addLine(to: CGPoint(x: w, y: thY))
        ctx.stroke(th, with: .color(warnColor), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let steps = 80
        var path = Path()
        let centerLog = log10(p.freq)
        let bw = 0.35 / max(0.5, p.q)
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = 2000.0 * pow(8.0, t)
            let d = (log10(f) - centerLog) / bw
            let bell = exp(-0.5 * d * d)
            let y = baseY - CGFloat(bell * (0.25 + 0.55 * p.amount)) * (baseY - 8)
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        ctx.stroke(path, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawExciter(ctx: GraphicsContext, size: CGSize, p: ExciterParams) {
        let w = size.width, h = size.height
        let xFreq = logX(p.freq, minF: 500, maxF: 20000, w: w)
        let baseY = h * 0.82
        let topY = baseY - CGFloat(0.15 + 0.65 * p.amount) * (baseY - 8)

        let rect = CGRect(x: xFreq, y: topY, width: max(2, w - xFreq), height: baseY - topY)
        ctx.fill(Path(rect), with: .color(secondaryColor.opacity(0.2)))

        var path = Path()
        path.move(to: CGPoint(x: 0, y: baseY))
        path.addLine(to: CGPoint(x: max(0, xFreq - 16), y: baseY))
        path.addLine(to: CGPoint(x: min(w, xFreq + 16), y: topY))
        path.addLine(to: CGPoint(x: w, y: topY))
        ctx.stroke(path, with: .color(secondaryColor), lineWidth: 2)
    }

    private func drawTube(ctx: GraphicsContext, size: CGSize, p: TubeParams) {
        let w = size.width, h = size.height
        var unity = Path()
        unity.move(to: CGPoint(x: 0, y: h))
        unity.addLine(to: CGPoint(x: w, y: 0))
        ctx.stroke(unity, with: .color(TeColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let g = 1.0 + p.drive * 4.0
        let b = p.bias * 0.45
        let steps = 80
        var path = Path()
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let x = -1.0 + 2.0 * t
            let wet = tanh(x * g + b) - tanh(b)
            let normWet = wet / max(0.1, tanh(g + b) - tanh(b))
            let yVal = x * (1.0 - p.mix) + normWet * p.mix
            let y = h * 0.5 - CGFloat(yVal.clamped(to: -1...1)) * (h * 0.44)
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        ctx.stroke(path, with: .color(warnColor), lineWidth: 2)
    }

    private func drawCrossfeed(ctx: GraphicsContext, size: CGSize, p: CrossfeedParams) {
        let w = size.width, h = size.height
        let steps = 80
        var path = Path()
        let baseAtten = ((p.level_db + 20.0) / 20.0).clamped(to: 0.05...1.0)
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = 20.0 * pow(1000.0, t)
            let lp = 1.0 / sqrt(1.0 + pow(f / max(100.0, p.cutoff), 2.0))
            let y = h * 0.88 - CGFloat(lp * baseAtten) * (h * 0.72)
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        ctx.stroke(path, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawWidener(ctx: GraphicsContext, size: CGSize, p: WidenerParams) {
        let w = size.width, h = size.height
        let cy = h * 0.45
        let cx = w * 0.5
        let maxHalf = w * 0.42
        let curHalf = maxHalf * CGFloat((p.width / 2.0).clamped(to: 0.02...1.0))

        var track = Path()
        track.addRect(CGRect(x: cx - maxHalf, y: cy - 8, width: maxHalf * 2, height: 16))
        ctx.stroke(track, with: .color(TeColor.gridZero), lineWidth: 1)

        var center = Path()
        center.move(to: CGPoint(x: cx, y: cy - 14))
        center.addLine(to: CGPoint(x: cx, y: cy + 14))
        ctx.stroke(center, with: .color(TeColor.faint), lineWidth: 1)

        let fill = CGRect(x: cx - curHalf, y: cy - 7, width: curHalf * 2, height: 14)
        ctx.fill(Path(fill), with: .color(primaryColor.opacity(0.65)))

        if p.bass_mono_hz > 20.0 {
            let bmFrac = CGFloat((p.bass_mono_hz / 300.0).clamped(to: 0...1))
            let bmRect = CGRect(x: cx - maxHalf, y: h * 0.75, width: maxHalf * 2 * bmFrac, height: 6)
            ctx.fill(Path(bmRect), with: .color(secondaryColor))
        }
    }

    private func drawReverb(ctx: GraphicsContext, size: CGSize, p: ReverbParams) {
        let w = size.width, h = size.height
        let baseY = h * 0.86
        let preX = CGFloat((p.pre_delay_ms / 1500.0).clamped(to: 0...0.2)) * w
        let decaySpan = max(0.15, 0.25 + p.room_size * 0.72) * (w - preX)
        let amp = CGFloat(0.2 + 0.75 * p.mix) * (baseY - 10)

        var env = Path()
        env.move(to: CGPoint(x: preX, y: baseY))
        env.addLine(to: CGPoint(x: preX, y: baseY - amp))
        let steps = 60
        for i in 1...steps {
            let t = Double(i) / Double(steps)
            let x = preX + CGFloat(t) * decaySpan
            let y = baseY - amp * CGFloat(exp(-3.5 * t * (1.0 + p.damping * 0.8)))
            env.addLine(to: CGPoint(x: x, y: y))
        }
        env.addLine(to: CGPoint(x: w, y: baseY))
        ctx.fill(env, with: .color(primaryColor.opacity(0.22)))
        ctx.stroke(env, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawAutoGain(ctx: GraphicsContext, size: CGSize, p: AutoGainParams) {
        let w = size.width, h = size.height
        let minDb = -60.0, spanDb = 60.0
        func pt(_ inDb: Double, _ outDb: Double) -> CGPoint {
            let x = CGFloat(((inDb - minDb) / spanDb).clamped(to: 0...1)) * w
            let y = h - CGFloat(((outDb - minDb) / spanDb).clamped(to: 0...1)) * h
            return CGPoint(x: x, y: y)
        }

        // 1:1 unity reference
        var unity = Path()
        unity.move(to: CGPoint(x: 0, y: h))
        unity.addLine(to: CGPoint(x: w, y: 0))
        ctx.stroke(unity, with: .color(TeColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        // Target loudness horizontal reference
        let targetY = pt(minDb, p.target_lufs).y
        var targetLine = Path()
        targetLine.move(to: CGPoint(x: 0, y: targetY))
        targetLine.addLine(to: CGPoint(x: w, y: targetY))
        ctx.stroke(targetLine, with: .color(TeColor.gridZero), lineWidth: 1)

        // Silence gate vertical reference
        let silX = pt(p.silence_db, minDb).x
        var silLine = Path()
        silLine.move(to: CGPoint(x: silX, y: 0))
        silLine.addLine(to: CGPoint(x: silX, y: h))
        ctx.stroke(silLine, with: .color(TeColor.faint), style: StrokeStyle(lineWidth: 1, dash: [2, 3]))

        func outFor(_ inDb: Double) -> Double {
            if inDb <= p.silence_db { return inDb }
            let gain = (p.target_lufs - inDb).clamped(to: -p.max_cut_db...p.max_boost_db)
            return (inDb + gain).clamped(to: minDb...0.0)
        }

        let steps = 120
        var curve = Path()
        var boostArea = Path()
        var cutArea = Path()
        var inBoost = false
        var inCut = false

        for i in 0...steps {
            let inDb = minDb + (Double(i) / Double(steps)) * spanDb
            let outDb = outFor(inDb)
            let pCurve = pt(inDb, outDb)
            let pUnity = pt(inDb, inDb)

            if i == 0 { curve.move(to: pCurve) } else { curve.addLine(to: pCurve) }

            if outDb > inDb + 0.05 {
                if !inBoost {
                    boostArea.move(to: pUnity)
                    boostArea.addLine(to: pCurve)
                    inBoost = true
                } else {
                    boostArea.addLine(to: pCurve)
                }
            } else if inBoost {
                boostArea.addLine(to: pUnity)
                boostArea.closeSubpath()
                inBoost = false
            }

            if outDb < inDb - 0.05 {
                if !inCut {
                    cutArea.move(to: pUnity)
                    cutArea.addLine(to: pCurve)
                    inCut = true
                } else {
                    cutArea.addLine(to: pCurve)
                }
            } else if inCut {
                cutArea.addLine(to: pUnity)
                cutArea.closeSubpath()
                inCut = false
            }
        }
        if inBoost {
            boostArea.addLine(to: pt(0.0, 0.0))
            boostArea.closeSubpath()
        }
        if inCut {
            cutArea.addLine(to: pt(0.0, 0.0))
            cutArea.closeSubpath()
        }

        ctx.fill(boostArea, with: .color(secondaryColor.opacity(0.22)))
        ctx.fill(cutArea, with: .color(warnColor.opacity(0.22)))
        ctx.stroke(curve, with: .color(primaryColor), lineWidth: 2)

        // Target point on unity
        let tp = pt(p.target_lufs, p.target_lufs)
        ctx.fill(Path(ellipseIn: CGRect(x: tp.x - 3, y: tp.y - 3, width: 6, height: 6)), with: .color(TeColor.text))
    }

    private func drawStereoUtil(ctx: GraphicsContext, size: CGSize, p: StereoUtilParams) {
        let w = size.width, h = size.height
        let lY = h * 0.34, rY = h * 0.68
        let x0: CGFloat = 24, x1: CGFloat = w - 24
        let midX = w * 0.5

        var lines = Path()
        if p.mono {
            lines.move(to: CGPoint(x: x0, y: lY)); lines.addLine(to: CGPoint(x: midX, y: h * 0.5))
            lines.move(to: CGPoint(x: x0, y: rY)); lines.addLine(to: CGPoint(x: midX, y: h * 0.5))
            lines.move(to: CGPoint(x: midX, y: h * 0.5)); lines.addLine(to: CGPoint(x: x1, y: lY))
            lines.move(to: CGPoint(x: midX, y: h * 0.5)); lines.addLine(to: CGPoint(x: x1, y: rY))
        } else if p.swap_lr {
            lines.move(to: CGPoint(x: x0, y: lY)); lines.addLine(to: CGPoint(x: x1, y: rY))
            lines.move(to: CGPoint(x: x0, y: rY)); lines.addLine(to: CGPoint(x: x1, y: lY))
        } else {
            lines.move(to: CGPoint(x: x0, y: lY)); lines.addLine(to: CGPoint(x: x1, y: lY))
            lines.move(to: CGPoint(x: x0, y: rY)); lines.addLine(to: CGPoint(x: x1, y: rY))
        }
        ctx.stroke(lines, with: .color(primaryColor), lineWidth: 2)

        // Balance dot
        let bx = midX + CGFloat(p.balance) * (w * 0.32)
        let dot = CGRect(x: bx - 4, y: h * 0.5 - 4, width: 8, height: 8)
        ctx.fill(Path(ellipseIn: dot), with: .color(secondaryColor))
    }

    private func drawConvolver(ctx: GraphicsContext, size: CGSize, p: ConvolverParams) {
        let w = size.width, h = size.height
        let pad: CGFloat = 20
        let barW = w - pad * 2
        let y = h * 0.5
        ctx.stroke(Path(CGRect(x: pad, y: y - 7, width: barW, height: 14)), with: .color(TeColor.gridZero), lineWidth: 1)
        ctx.fill(Path(CGRect(x: pad, y: y - 6, width: barW * CGFloat(p.mix.clamped(to: 0...1)), height: 12)), with: .color(p.ir_path.isEmpty ? TeColor.dim : primaryColor))
    }

    private func drawAudioUnit(ctx: GraphicsContext, size: CGSize, a: AuSpec) {
        let w = size.width, h = size.height
        let dot = CGRect(x: w * 0.5 - 5, y: h * 0.5 - 5, width: 10, height: 10)
        ctx.fill(Path(ellipseIn: dot), with: .color(active ? secondaryColor : TeColor.dim))
    }
}
