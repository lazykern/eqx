import AVFoundation
import SwiftUI

@MainActor
@Observable
private final class IrWaveformCache {
    static let shared = IrWaveformCache()
    private var cache: [String: [Float]] = [:]
    private var loading: Set<String> = []
    private var failed: Set<String> = []

    func peaks(for path: String, bins: Int = 96) -> [Float]? {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if let hit = cache[trimmed] { return hit }
        if loading.contains(trimmed) || failed.contains(trimmed) { return nil }

        loading.insert(trimmed)
        DispatchQueue.global(qos: .utility).async {
            let computed = Self.loadPeaks(trimmed, bins: bins)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.loading.remove(trimmed)
                if let computed {
                    self.cache[trimmed] = computed
                } else {
                    self.failed.insert(trimmed)
                }
            }
        }
        return nil
    }

    nonisolated private static func loadPeaks(_ trimmed: String, bins: Int) -> [Float]? {
        let resolved = resolveUrl(trimmed)
        guard let url = resolved,
              let file = try? AVAudioFile(forReading: url) else {
            return nil
        }

        let total = Int(file.length)
        guard total > 0 else { return nil }
        let format = file.processingFormat
        let chCount = Int(format.channelCount)
        guard chCount > 0 else { return nil }

        // Read up to 250k frames (covers >5s at 48kHz)
        let cap = min(total, 262_144)
        guard let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(cap)) else {
            return nil
        }
        do {
            try file.read(into: buf, frameCount: AVAudioFrameCount(cap))
        } catch {
            return nil
        }

        let n = Int(buf.frameLength)
        guard n > 0, let channels = buf.floatChannelData else { return nil }

        var out = [Float](repeating: 0, count: bins)
        var maxPeak: Float = 1e-6
        for b in 0..<bins {
            let start = (b * n) / bins
            let end = max(start + 1, ((b + 1) * n) / bins)
            var pk: Float = 0
            for i in start..<min(end, n) {
                for c in 0..<chCount {
                    pk = max(pk, abs(channels[c][i]))
                }
            }
            out[b] = pk
            maxPeak = max(maxPeak, pk)
        }
        if maxPeak > 0 {
            for b in 0..<bins { out[b] /= maxPeak }
        }
        return out
    }

    nonisolated private static func resolveUrl(_ raw: String) -> URL? {
        let fm = FileManager.default
        let expanded = (raw as NSString).expandingTildeInPath
        if expanded.hasPrefix("/") && fm.fileExists(atPath: expanded) {
            return URL(fileURLWithPath: expanded)
        }
        let home = fm.homeDirectoryForCurrentUser
        let candidates = [
            home.appendingPathComponent(".config/eqx/irs").appendingPathComponent(raw),
            home.appendingPathComponent("Library/Application Support/eqx/irs").appendingPathComponent(raw),
        ]
        for url in candidates where fm.fileExists(atPath: url.path) {
            return url
        }
        return nil
    }
}

struct NormalEffectVisualView: View {
    @Bindable var store: EqxStore
    let effect: EffectSpec
    let bypassed: Bool

    private var active: Bool { !bypassed && effect.isEnabled }
    private var primaryColor: Color { active ? NormalColor.param(.blue) : NormalColor.dim }
    private var secondaryColor: Color { active ? NormalColor.param(.green) : NormalColor.dim }
    private var warnColor: Color { active ? NormalColor.param(.orange) : NormalColor.dim }

    private var spectrum: [Float] {
        store.holdBypass ? [] : store.spectrumPeaks
    }

    private var liveInDb: Double {
        guard let s = store.status, !store.holdBypass else { return -90.0 }
        let peak = max(s.in_l_peak ?? 0.0, s.in_r_peak ?? 0.0)
        let rms = max(s.in_rms ?? 0.0, max(s.in_l_rms ?? 0.0, s.in_r_rms ?? 0.0))
        let v = max(peak, rms)
        return v > 1e-6 ? 20.0 * log10(v) : -90.0
    }

    private var liveInRmsDb: Double {
        guard let s = store.status, !store.holdBypass else { return -90.0 }
        let rms = max(s.in_rms ?? 0.0, max(s.in_l_rms ?? 0.0, s.in_r_rms ?? 0.0))
        return rms > 1e-6 ? 20.0 * log10(rms) : -90.0
    }

    private var liveOutLR: (Double, Double) {
        guard let s = store.status, !store.holdBypass else { return (0.0, 0.0) }
        return (max(s.out_l_rms, s.out_l_peak), max(s.out_r_rms, s.out_r_peak))
    }

    var body: some View {
        if case .AudioUnit = effect {
            EmptyView()
        } else {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(headerTitle)
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.mid)
                    Spacer()
                    Text(headerMeta)
                        .font(NormalFont.body)
                        .foregroundStyle(active ? NormalColor.text : NormalColor.dim)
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
                    case .AudioUnit: break
                    }
                }
                .frame(height: 92)
                .background(NormalColor.canvas)
                .overlay(Rectangle().strokeBorder(NormalColor.gridZero, lineWidth: 1))
            }
        }
    }

    private var headerTitle: String {
        switch effect {
        case .Compressor: return "Transfer curve (-60 to 0 dB)"
        case .BassEnhancer: return "Harmonic band (20 Hz - 2 kHz)"
        case .Loudness: return "Equal-loudness contour (20 Hz - 20 kHz)"
        case .MagicBoost: return "3-band boost envelope (20 Hz - 20 kHz)"
        case .DeEsser: return "Sibilance band (2 kHz - 16 kHz)"
        case .Exciter: return "High-frequency harmonics (500 Hz - 20 kHz)"
        case .Tube: return "Saturation curve & waveform shaping"
        case .Crossfeed: return "L/R crossfeed bleed, ITD & lowpass"
        case .Widener: return "Stereo spread & bass mono core"
        case .Reverb: return "Decay envelope (0 - 1500 ms) & tone"
        case .AutoGain: return "Leveling curve (-80 to 0 LUFS)"
        case .StereoUtil: return "Channel routing, delay & M/S trim"
        case .Convolver: return "Impulse response waveform, mix & gain"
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
            return p.listen ? "SOLO SIBILANCE" : String(format: "%@ · %.0f dB · Q %.1f", formatHz(p.freq), p.threshold_db, p.q)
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
            return tags.isEmpty ? NormalFormat.balance(p.balance, compact: true) : tags.joined(separator: " · ")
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
        ctx.stroke(g, with: .color(NormalColor.grid), lineWidth: 1)
    }

    private func logX(_ f: Double, minF: Double, maxF: Double, w: CGFloat) -> CGFloat {
        let lo = log10(minF), hi = log10(maxF)
        let t = (log10(max(minF, min(maxF, f))) - lo) / max(0.001, hi - lo)
        return CGFloat(t) * w
    }

    private func drawSpectrum(ctx: GraphicsContext, size: CGSize, minF: Double, maxF: Double, baseY: CGFloat? = nil) {
        let spec = spectrum
        guard !spec.isEmpty else { return }
        let n = spec.count
        let bottom = baseY ?? size.height
        let maxH = bottom - 4
        var path = Path()
        var fill = Path()
        var started = false
        var firstX: CGFloat = 0
        var lastX: CGFloat = 0

        for i in 0..<n {
            let hz = 20.0 * pow(1000.0, (Double(i) + 0.5) / Double(n))
            if hz < minF * 0.85 || hz > maxF * 1.15 { continue }
            let x = logX(hz, minF: minF, maxF: maxF, w: size.width)
            let norm = ((Double(spec[i]) + 60.0) / 60.0).clamped(to: 0...1)
            let y = bottom - CGFloat(norm) * maxH
            if !started {
                firstX = x
                fill.move(to: CGPoint(x: x, y: bottom))
                fill.addLine(to: CGPoint(x: x, y: y))
                path.move(to: CGPoint(x: x, y: y))
                started = true
            } else {
                fill.addLine(to: CGPoint(x: x, y: y))
                path.addLine(to: CGPoint(x: x, y: y))
            }
            lastX = x
        }
        if started {
            fill.addLine(to: CGPoint(x: lastX, y: bottom))
            fill.addLine(to: CGPoint(x: firstX, y: bottom))
            fill.closeSubpath()
            ctx.fill(fill, with: .color(NormalColor.faint.opacity(0.28)))
            ctx.stroke(path, with: .color(NormalColor.faint.opacity(0.65)), lineWidth: 1)
        }
    }

    private func compOutDb(_ inDb: Double, _ p: CompressorParams) -> (outDb: Double, gr: Double) {
        let slope = 1.0 - 1.0 / max(1.0, p.ratio)
        let halfKnee = p.knee_db * 0.5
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
        let wetGain = pow(10.0, (p.makeup_db - gr) / 20.0)
        let gEff = (1.0 - p.mix) + p.mix * wetGain
        let outDb = inDb + 20.0 * log10(max(1e-6, gEff))
        return (outDb, gr)
    }

    private func drawCompressor(ctx: GraphicsContext, size: CGSize, p: CompressorParams) {
        let w = size.width, h = size.height
        var unity = Path()
        unity.move(to: CGPoint(x: 0, y: h))
        unity.addLine(to: CGPoint(x: w, y: 0))
        ctx.stroke(unity, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let tx = CGFloat((p.threshold_db + 60.0) / 60.0) * w
        var tLine = Path()
        tLine.move(to: CGPoint(x: tx, y: 0))
        tLine.addLine(to: CGPoint(x: tx, y: h))
        ctx.stroke(tLine, with: .color(NormalColor.gridZero), lineWidth: 1)

        var wetCurve = Path()
        var mixCurve = Path()
        let steps = 80
        for i in 0...steps {
            let xNorm = Double(i) / Double(steps)
            let inDb = -60.0 + xNorm * 60.0
            let (outDb, gr) = compOutDb(inDb, p)
            let wetDb = inDb + p.makeup_db - gr

            let yMix = h - CGFloat(((outDb + 60.0) / 60.0).clamped(to: 0...1)) * h
            let yWet = h - CGFloat(((wetDb + 60.0) / 60.0).clamped(to: 0...1)) * h
            let x = CGFloat(xNorm) * w
            if i == 0 {
                mixCurve.move(to: CGPoint(x: x, y: yMix))
                wetCurve.move(to: CGPoint(x: x, y: yWet))
            } else {
                mixCurve.addLine(to: CGPoint(x: x, y: yMix))
                wetCurve.addLine(to: CGPoint(x: x, y: yWet))
            }
        }
        if p.mix < 0.99 {
            ctx.stroke(wetCurve, with: .color(primaryColor.opacity(0.35)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
        }
        ctx.stroke(mixCurve, with: .color(primaryColor), lineWidth: 2)

        let inDb = p.rms_mode ? liveInRmsDb : liveInDb
        if inDb > -59.5 {
            let (outDb, gr) = compOutDb(inDb, p)
            let lx = CGFloat(((inDb + 60.0) / 60.0).clamped(to: 0...1)) * w
            let ly = h - CGFloat(((outDb + 60.0) / 60.0).clamped(to: 0...1)) * h
            var guide = Path()
            guide.move(to: CGPoint(x: lx, y: h))
            guide.addLine(to: CGPoint(x: lx, y: ly))
            ctx.stroke(guide, with: .color(NormalColor.faint.opacity(0.6)), lineWidth: 1)
            let dotColor = (active && gr > 0.3) ? warnColor : NormalColor.text
            ctx.fill(Path(ellipseIn: CGRect(x: lx - 3.5, y: ly - 3.5, width: 7, height: 7)), with: .color(dotColor))

            if active && gr > 0.2 {
                let grH = CGFloat((gr / 24.0).clamped(to: 0...1)) * (h - 8)
                ctx.fill(Path(CGRect(x: w - 6, y: 4, width: 4, height: grH)), with: .color(warnColor))
            }
        }
    }

    private func drawBassEnhancer(ctx: GraphicsContext, size: CGSize, p: BassParams) {
        let w = size.width, h = size.height
        let minF = 20.0, maxF = 2000.0
        let baseY = h * 0.84
        let steps = 90

        drawSpectrum(ctx: ctx, size: size, minF: minF, maxF: maxF, baseY: baseY)

        let xFloor = logX(p.floor_hz, minF: minF, maxF: maxF, w: w)
        let xFreq = logX(p.freq, minF: minF, maxF: maxF, w: w)

        var ref = Path()
        ref.move(to: CGPoint(x: xFreq, y: 0))
        ref.addLine(to: CGPoint(x: xFreq, y: h))
        ctx.stroke(ref, with: .color(NormalColor.gridZero), lineWidth: 1)

        if p.floor_active {
            var fl = Path()
            fl.move(to: CGPoint(x: xFloor, y: 0))
            fl.addLine(to: CGPoint(x: xFloor, y: h))
            ctx.stroke(fl, with: .color(warnColor), style: StrokeStyle(lineWidth: 1.5, dash: [3, 3]))

            if !p.listen {
                var dryPath = Path()
                for i in 0...steps {
                    let t = Double(i) / Double(steps)
                    let f = minF * pow(maxF / minF, t)
                    let mag = 1.0 / sqrt(1.0 + pow(max(10.0, p.floor_hz) / f, 4.0))
                    let y = baseY - CGFloat(mag) * (baseY - h * 0.35)
                    let pt = CGPoint(x: CGFloat(t) * w, y: y)
                    if i == 0 { dryPath.move(to: pt) } else { dryPath.addLine(to: pt) }
                }
                ctx.stroke(dryPath, with: .color(NormalColor.faint), lineWidth: 1.2)
            }
        }

        let hpCut = p.freq * 1.8
        let lpCut = max(20.0, p.ceiling_hz)
        let amp = CGFloat(0.18 + 0.68 * p.amount) * (baseY - 8)
        var harmCurve = Path()
        var harmFill = Path()
        harmFill.move(to: CGPoint(x: 0, y: baseY))
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = minF * pow(maxF / minF, t)
            let hp2 = 1.0 / (1.0 + pow(hpCut / f, 4.0))
            let lp1 = 1.0 / sqrt(1.0 + pow(f / lpCut, 4.0))
            let mag = hp2 * lp1
            let y = baseY - CGFloat(mag) * amp
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { harmCurve.move(to: pt) } else { harmCurve.addLine(to: pt) }
            harmFill.addLine(to: pt)
        }
        harmFill.addLine(to: CGPoint(x: w, y: baseY))
        harmFill.closeSubpath()

        let bandColor = p.listen ? warnColor : secondaryColor
        ctx.fill(harmFill, with: .color(bandColor.opacity(0.22)))
        ctx.stroke(harmCurve, with: .color(bandColor), lineWidth: 2)
    }

    private func drawLoudness(ctx: GraphicsContext, size: CGSize, p: LoudnessParams) {
        let w = size.width, h = size.height
        let midY = h * 0.5
        drawSpectrum(ctx: ctx, size: size, minF: 20, maxF: 20000)

        var zero = Path()
        zero.move(to: CGPoint(x: 0, y: midY))
        zero.addLine(to: CGPoint(x: w, y: midY))
        ctx.stroke(zero, with: .color(NormalColor.gridZero), lineWidth: 1)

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
            let y = midY - CGFloat(totalDb / 24.0) * (h * 0.44)
            let pt = CGPoint(x: CGFloat(t) * w, y: y.clamped(to: 3...(h - 3)))
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
        }
        ctx.stroke(path, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawMagicBoost(ctx: GraphicsContext, size: CGSize, p: MagicBoostParams) {
        let w = size.width, h = size.height
        let xLow = logX(p.low_xover, minF: 20, maxF: 20000, w: w)
        let xHigh = logX(p.high_xover, minF: 20, maxF: 20000, w: w)
        let baseY = h * 0.82

        drawSpectrum(ctx: ctx, size: size, minF: 20, maxF: 20000, baseY: baseY)

        var zero = Path()
        zero.move(to: CGPoint(x: 0, y: baseY))
        zero.addLine(to: CGPoint(x: w, y: baseY))
        ctx.stroke(zero, with: .color(NormalColor.gridZero), lineWidth: 1)

        var xovers = Path()
        xovers.move(to: CGPoint(x: xLow, y: 0)); xovers.addLine(to: CGPoint(x: xLow, y: h))
        xovers.move(to: CGPoint(x: xHigh, y: 0)); xovers.addLine(to: CGPoint(x: xHigh, y: h))
        ctx.stroke(xovers, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let lowGain = 1.0 + 2.2 * p.amount
        let midGain = 1.0 + 1.5 * p.amount
        let highGain = (1.0 + 1.4 * (p.amount + p.clarity * 0.5)) * (1.0 + p.clarity * 0.45)
        let maxDb = 16.0

        let steps = 90
        var curve = Path()
        var fill = Path()
        fill.move(to: CGPoint(x: 0, y: baseY))
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = 20.0 * pow(1000.0, t)
            let wLow = 1.0 / sqrt(1.0 + pow(f / max(20.0, p.low_xover), 4.0))
            let rem = 1.0 - wLow
            let wMid = rem / sqrt(1.0 + pow(f / max(p.low_xover + 10.0, p.high_xover), 4.0))
            let wHigh = max(0.0, rem - wMid)
            let g = wLow * lowGain + wMid * midGain + wHigh * highGain
            let db = 20.0 * log10(max(1.0, g))
            let y = baseY - CGFloat((db / maxDb).clamped(to: 0...1)) * (baseY - 8)
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { curve.move(to: pt) } else { curve.addLine(to: pt) }
            fill.addLine(to: pt)
        }
        fill.addLine(to: CGPoint(x: w, y: baseY))
        fill.closeSubpath()

        ctx.fill(fill, with: .color(primaryColor.opacity(0.20)))
        ctx.stroke(curve, with: .color(primaryColor), lineWidth: 2)
    }

    private func drawDeEsser(ctx: GraphicsContext, size: CGSize, p: DeEsserParams) {
        let w = size.width, h = size.height
        let minF = 2000.0, maxF = 16000.0
        let steps = 90
        let q = max(0.5, p.q)

        drawSpectrum(ctx: ctx, size: size, minF: minF, maxF: maxF)

        if p.listen {
            let baseY = h * 0.84
            var path = Path()
            var fill = Path()
            fill.move(to: CGPoint(x: 0, y: baseY))
            for i in 0...steps {
                let t = Double(i) / Double(steps)
                let f = minF * pow(maxF / minF, t)
                let x = (f / p.freq) - (p.freq / f)
                let bp = 1.0 / sqrt(1.0 + q * q * x * x)
                let y = baseY - CGFloat(bp) * (baseY - 10)
                let pt = CGPoint(x: CGFloat(t) * w, y: y)
                if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
                fill.addLine(to: pt)
            }
            fill.addLine(to: CGPoint(x: w, y: baseY))
            fill.closeSubpath()
            ctx.fill(fill, with: .color(warnColor.opacity(0.22)))
            ctx.stroke(path, with: .color(warnColor), lineWidth: 2)
        } else {
            let topY = h * 0.18
            var zero = Path()
            zero.move(to: CGPoint(x: 0, y: topY))
            zero.addLine(to: CGPoint(x: w, y: topY))
            ctx.stroke(zero, with: .color(NormalColor.gridZero), lineWidth: 1)

            let maxCutPx = CGFloat(p.amount.clamped(to: 0...1)) * (h - topY - 10)
            var path = Path()
            var fill = Path()
            fill.move(to: CGPoint(x: 0, y: topY))
            for i in 0...steps {
                let t = Double(i) / Double(steps)
                let f = minF * pow(maxF / minF, t)
                let x = (f / p.freq) - (p.freq / f)
                let bp = 1.0 / sqrt(1.0 + q * q * x * x)
                let y = topY + CGFloat(bp) * maxCutPx
                let pt = CGPoint(x: CGFloat(t) * w, y: y)
                if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
                fill.addLine(to: pt)
            }
            fill.addLine(to: CGPoint(x: w, y: topY))
            fill.closeSubpath()
            ctx.fill(fill, with: .color(primaryColor.opacity(0.22)))
            ctx.stroke(path, with: .color(primaryColor), lineWidth: 2)
        }
    }

    private func drawExciter(ctx: GraphicsContext, size: CGSize, p: ExciterParams) {
        let w = size.width, h = size.height
        let minF = 500.0, maxF = 20000.0
        let baseY = h * 0.84
        let amp = CGFloat(0.15 + 0.68 * p.amount) * (baseY - 8)
        let steps = 90

        drawSpectrum(ctx: ctx, size: size, minF: minF, maxF: maxF, baseY: baseY)

        let xFreq = logX(p.freq, minF: minF, maxF: maxF, w: w)
        var ref = Path()
        ref.move(to: CGPoint(x: xFreq, y: 0))
        ref.addLine(to: CGPoint(x: xFreq, y: h))
        ctx.stroke(ref, with: .color(NormalColor.gridZero), lineWidth: 1)

        var path = Path()
        var fill = Path()
        fill.move(to: CGPoint(x: 0, y: baseY))
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let f = minF * pow(maxF / minF, t)
            let hp4 = 1.0 / (1.0 + pow(p.freq / f, 4.0))
            let y = baseY - CGFloat(hp4) * amp
            let pt = CGPoint(x: CGFloat(t) * w, y: y)
            if i == 0 { path.move(to: pt) } else { path.addLine(to: pt) }
            fill.addLine(to: pt)
        }
        fill.addLine(to: CGPoint(x: w, y: baseY))
        fill.closeSubpath()

        let color = p.listen ? warnColor : secondaryColor
        ctx.fill(fill, with: .color(color.opacity(0.20 + 0.12 * p.harmonics)))
        ctx.stroke(path, with: .color(color), lineWidth: 2)
    }

    private func drawTube(ctx: GraphicsContext, size: CGSize, p: TubeParams) {
        let w = size.width, h = size.height
        let txW = w * 0.36
        let waveX0 = w * 0.42
        let waveW = w - waveX0 - 8

        // Left: Transfer curve (-1..+1)
        var axes = Path()
        axes.move(to: CGPoint(x: 0, y: h * 0.5)); axes.addLine(to: CGPoint(x: txW, y: h * 0.5))
        axes.move(to: CGPoint(x: txW * 0.5, y: 0)); axes.addLine(to: CGPoint(x: txW * 0.5, y: h))
        ctx.stroke(axes, with: .color(NormalColor.gridZero), lineWidth: 1)

        var unity = Path()
        unity.move(to: CGPoint(x: 4, y: h - 4))
        unity.addLine(to: CGPoint(x: txW - 4, y: 4))
        ctx.stroke(unity, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let g = 1.0 + p.drive * 4.0
        let b = 0.2 * p.bias * p.drive
        let biasOff = tanh(b)
        func shape(_ x: Double) -> Double {
            let shaped = (tanh(x * g + b) - biasOff) / g
            return x * (1.0 - p.mix) + shaped * p.mix
        }

        let steps = 60
        var txPath = Path()
        for i in 0...steps {
            let t = Double(i) / Double(steps)
            let x = -1.0 + 2.0 * t
            let yVal = shape(x)
            let px = 4 + CGFloat(t) * (txW - 8)
            let py = h * 0.5 - CGFloat(yVal.clamped(to: -1...1)) * (h * 0.42)
            if i == 0 { txPath.move(to: CGPoint(x: px, y: py)) } else { txPath.addLine(to: CGPoint(x: px, y: py)) }
        }
        ctx.stroke(txPath, with: .color(warnColor), lineWidth: 2)

        // Divider
        var div = Path()
        div.move(to: CGPoint(x: w * 0.39, y: 6)); div.addLine(to: CGPoint(x: w * 0.39, y: h - 6))
        ctx.stroke(div, with: .color(NormalColor.gridZero), lineWidth: 1)

        // Right: Dry vs Saturated sine wave preview
        var wAxis = Path()
        wAxis.move(to: CGPoint(x: waveX0, y: h * 0.5)); wAxis.addLine(to: CGPoint(x: waveX0 + waveW, y: h * 0.5))
        ctx.stroke(wAxis, with: .color(NormalColor.gridZero), lineWidth: 1)

        var dryWave = Path()
        var wetWave = Path()
        let wSteps = 90
        for i in 0...wSteps {
            let t = Double(i) / Double(wSteps)
            let x = sin(t * Double.pi * 3.0)
            let yDry = h * 0.5 - CGFloat(x) * (h * 0.38)
            let yWet = h * 0.5 - CGFloat(shape(x).clamped(to: -1...1)) * (h * 0.38)
            let px = waveX0 + CGFloat(t) * waveW
            if i == 0 {
                dryWave.move(to: CGPoint(x: px, y: yDry))
                wetWave.move(to: CGPoint(x: px, y: yWet))
            } else {
                dryWave.addLine(to: CGPoint(x: px, y: yDry))
                wetWave.addLine(to: CGPoint(x: px, y: yWet))
            }
        }
        ctx.stroke(dryWave, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
        ctx.stroke(wetWave, with: .color(warnColor), lineWidth: 2)
    }

    private func drawCrossfeed(ctx: GraphicsContext, size: CGSize, p: CrossfeedParams) {
        let w = size.width, h = size.height
        let routeW = w * 0.64
        let lY = h * 0.28, rY = h * 0.72
        let x0: CGFloat = 20, x1: CGFloat = routeW - 14
        let midX = (x0 + x1) * 0.5

        // Main L and R direct paths
        var direct = Path()
        direct.move(to: CGPoint(x: x0, y: lY)); direct.addLine(to: CGPoint(x: x1, y: lY))
        direct.move(to: CGPoint(x: x0, y: rY)); direct.addLine(to: CGPoint(x: x1, y: rY))
        ctx.stroke(direct, with: .color(primaryColor), lineWidth: 2)

        // Crossfeed bleed paths (thickness/opacity by level_db, horizontal offset by delay_ms)
        let normLevel = ((p.level_db + 20.0) / 20.0).clamped(to: 0.05...1.0)
        let itdShift = CGFloat(p.delay_ms.clamped(to: 0...1)) * 22.0
        var bleed = Path()
        bleed.move(to: CGPoint(x: midX - 24, y: lY))
        bleed.addLine(to: CGPoint(x: midX + 12 + itdShift, y: rY))
        bleed.move(to: CGPoint(x: midX - 24, y: rY))
        bleed.addLine(to: CGPoint(x: midX + 12 + itdShift, y: lY))
        ctx.stroke(bleed, with: .color(secondaryColor.opacity(0.30 + 0.65 * normLevel)),
                   style: StrokeStyle(lineWidth: 1.0 + CGFloat(normLevel) * 2.0, dash: [4, 2]))

        // Live L/R dots
        let (ol, or) = liveOutLR
        if ol > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, ol * 1.4)) * 3.0
            ctx.fill(Path(ellipseIn: CGRect(x: x1 - r, y: lY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }
        if or > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, or * 1.4)) * 3.0
            ctx.fill(Path(ellipseIn: CGRect(x: x1 - r, y: rY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }

        // Right mini lowpass response (cutoff 200-2000 Hz)
        let lpX0 = routeW + 8, lpW = w - lpX0 - 10
        var div = Path()
        div.move(to: CGPoint(x: routeW, y: 6)); div.addLine(to: CGPoint(x: routeW, y: h - 6))
        ctx.stroke(div, with: .color(NormalColor.gridZero), lineWidth: 1)

        let gainLin = pow(10.0, p.level_db / 20.0)
        var lpPath = Path()
        for i in 0...40 {
            let t = Double(i) / 40.0
            let f = 20.0 * pow(1000.0, t)
            let lp = 1.0 / sqrt(1.0 + pow(f / max(100.0, p.cutoff), 2.0))
            let db = 20.0 * log10(max(1e-6, gainLin * lp))
            let norm = ((db + 36.0) / 36.0).clamped(to: 0...1)
            let pt = CGPoint(x: lpX0 + CGFloat(t) * lpW, y: h * 0.88 - CGFloat(norm) * (h * 0.74))
            if i == 0 { lpPath.move(to: pt) } else { lpPath.addLine(to: pt) }
        }
        ctx.stroke(lpPath, with: .color(secondaryColor), lineWidth: 1.8)
    }

    private func drawWidener(ctx: GraphicsContext, size: CGSize, p: WidenerParams) {
        let w = size.width, h = size.height
        let cx = w * 0.5
        let apex = CGPoint(x: cx, y: h - 10)
        let topY: CGFloat = 10
        let fanH = apex.y - topY
        let maxSpread = w * 0.42

        // 100% unity reference cone
        let unityHalf = maxSpread * 0.5
        var unity = Path()
        unity.move(to: apex); unity.addLine(to: CGPoint(x: cx - unityHalf, y: topY))
        unity.move(to: apex); unity.addLine(to: CGPoint(x: cx + unityHalf, y: topY))
        ctx.stroke(unity, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        // Center axis
        var center = Path()
        center.move(to: apex); center.addLine(to: CGPoint(x: cx, y: topY - 2))
        ctx.stroke(center, with: .color(NormalColor.gridZero), lineWidth: 1)

        // Stereo width fan
        let half = maxSpread * CGFloat((p.width / 2.0).clamped(to: 0...1))
        if half > 1.0 {
            var fan = Path()
            fan.move(to: apex)
            fan.addLine(to: CGPoint(x: cx - half, y: topY))
            fan.addLine(to: CGPoint(x: cx + half, y: topY))
            fan.closeSubpath()
            ctx.fill(fan, with: .color(primaryColor.opacity(0.22)))

            var edges = Path()
            edges.move(to: apex); edges.addLine(to: CGPoint(x: cx - half, y: topY))
            edges.move(to: apex); edges.addLine(to: CGPoint(x: cx + half, y: topY))
            ctx.stroke(edges, with: .color(primaryColor), lineWidth: 2)
        } else {
            var mono = Path()
            mono.move(to: apex); mono.addLine(to: CGPoint(x: cx, y: topY))
            ctx.stroke(mono, with: .color(primaryColor), lineWidth: 2.5)
        }

        // Bass mono core at bottom center
        if p.bass_mono_hz > 20.0 {
            let bmFrac = CGFloat((p.bass_mono_hz / 300.0).clamped(to: 0...1))
            let coreH = fanH * (0.18 + 0.55 * bmFrac)
            var core = Path()
            core.move(to: apex); core.addLine(to: CGPoint(x: cx, y: apex.y - coreH))
            ctx.stroke(core, with: .color(secondaryColor), lineWidth: 4)
        }

        // Live L/R activity dots at fan tips
        let (ol, or) = liveOutLR
        if ol > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, ol * 1.4)) * 2.5
            ctx.fill(Path(ellipseIn: CGRect(x: cx - half - r, y: topY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }
        if or > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, or * 1.4)) * 2.5
            ctx.fill(Path(ellipseIn: CGRect(x: cx + half - r, y: topY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }
    }

    private func drawReverb(ctx: GraphicsContext, size: CGSize, p: ReverbParams) {
        let w = size.width, h = size.height
        let baseY = h * 0.78
        let maxMs = 1500.0
        let preX = CGFloat((p.pre_delay_ms / maxMs).clamped(to: 0...0.2)) * w
        let amp = CGFloat(0.2 + 0.75 * p.mix) * (baseY - 10)

        let fb = 0.7 + p.room_size * 0.28
        let hfFb = fb * (1.0 - p.damping * 0.35)
        let steps = 80

        var env = Path()
        var hfEnv = Path()
        env.move(to: CGPoint(x: preX, y: baseY))
        env.addLine(to: CGPoint(x: preX, y: baseY - amp))
        hfEnv.move(to: CGPoint(x: preX, y: baseY))
        hfEnv.addLine(to: CGPoint(x: preX, y: baseY - amp))

        for i in 1...steps {
            let tMs = (Double(i) / Double(steps)) * (maxMs - p.pre_delay_ms)
            let x = preX + CGFloat(tMs / maxMs) * w
            let decay = pow(fb, tMs / 31.2)
            let hfDecay = pow(hfFb, tMs / 31.2)
            env.addLine(to: CGPoint(x: x, y: baseY - amp * CGFloat(decay)))
            hfEnv.addLine(to: CGPoint(x: x, y: baseY - amp * CGFloat(hfDecay)))
        }
        env.addLine(to: CGPoint(x: w, y: baseY))
        hfEnv.addLine(to: CGPoint(x: w, y: baseY))

        ctx.fill(env, with: .color(primaryColor.opacity(0.16)))
        ctx.fill(hfEnv, with: .color(primaryColor.opacity(0.18)))
        ctx.stroke(env, with: .color(primaryColor), lineWidth: 2)

        // Wet passband bar at bottom (low_cut_hz .. high_cut_hz on 20 Hz - 20 kHz)
        let loX = logX(p.low_cut_hz, minF: 20, maxF: 20000, w: w)
        let hiX = logX(p.high_cut_hz, minF: 20, maxF: 20000, w: w)
        let barY = h * 0.87
        ctx.fill(Path(CGRect(x: 0, y: barY, width: w, height: 4)), with: .color(NormalColor.gridZero))
        if hiX > loX + 2 {
            ctx.fill(Path(CGRect(x: loX, y: barY, width: hiX - loX, height: 4)), with: .color(secondaryColor.opacity(0.75)))
        }
    }

    private func drawAutoGain(ctx: GraphicsContext, size: CGSize, p: AutoGainParams) {
        let w = size.width, h = size.height
        let minDb = -80.0, spanDb = 80.0
        func pt(_ inDb: Double, _ outDb: Double) -> CGPoint {
            let x = CGFloat(((inDb - minDb) / spanDb).clamped(to: 0...1)) * w
            let y = h - CGFloat(((outDb - minDb) / spanDb).clamped(to: 0...1)) * h
            return CGPoint(x: x, y: y)
        }

        var unity = Path()
        unity.move(to: CGPoint(x: 0, y: h))
        unity.addLine(to: CGPoint(x: w, y: 0))
        ctx.stroke(unity, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))

        let targetY = pt(minDb, p.target_lufs).y
        var targetLine = Path()
        targetLine.move(to: CGPoint(x: 0, y: targetY))
        targetLine.addLine(to: CGPoint(x: w, y: targetY))
        ctx.stroke(targetLine, with: .color(NormalColor.gridZero), lineWidth: 1)

        let silX = pt(p.silence_db, minDb).x
        var silLine = Path()
        silLine.move(to: CGPoint(x: silX, y: 0))
        silLine.addLine(to: CGPoint(x: silX, y: h))
        ctx.stroke(silLine, with: .color(NormalColor.faint), style: StrokeStyle(lineWidth: 1, dash: [2, 3]))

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

        let tp = pt(p.target_lufs, p.target_lufs)
        ctx.fill(Path(ellipseIn: CGRect(x: tp.x - 3, y: tp.y - 3, width: 6, height: 6)), with: .color(NormalColor.text))

        let inDb = liveInRmsDb
        if inDb > -79.5 {
            let outDb = outFor(inDb)
            let lp = pt(inDb, outDb)
            let dotColor = outDb > inDb + 0.2 ? secondaryColor : (outDb < inDb - 0.2 ? warnColor : NormalColor.text)
            ctx.fill(Path(ellipseIn: CGRect(x: lp.x - 3.5, y: lp.y - 3.5, width: 7, height: 7)), with: .color(dotColor))
        }
    }

    private func drawStereoUtil(ctx: GraphicsContext, size: CGSize, p: StereoUtilParams) {
        let w = size.width, h = size.height
        let lY = h * 0.30, rY = h * 0.70
        let x0: CGFloat = 24
        let x1: CGFloat = w - 66
        let midX = (x0 + x1) * 0.5

        let delL = CGFloat((p.delay_l_ms / 20.0).clamped(to: 0...1)) * 18
        let delR = CGFloat((p.delay_r_ms / 20.0).clamped(to: 0...1)) * 18

        var lines = Path()
        if p.mono {
            lines.move(to: CGPoint(x: x0 + delL, y: lY)); lines.addLine(to: CGPoint(x: midX, y: h * 0.5))
            lines.move(to: CGPoint(x: x0 + delR, y: rY)); lines.addLine(to: CGPoint(x: midX, y: h * 0.5))
            lines.move(to: CGPoint(x: midX, y: h * 0.5)); lines.addLine(to: CGPoint(x: x1, y: lY))
            lines.move(to: CGPoint(x: midX, y: h * 0.5)); lines.addLine(to: CGPoint(x: x1, y: rY))
        } else if p.swap_lr {
            lines.move(to: CGPoint(x: x0 + delL, y: lY)); lines.addLine(to: CGPoint(x: x1, y: rY))
            lines.move(to: CGPoint(x: x0 + delR, y: rY)); lines.addLine(to: CGPoint(x: x1, y: lY))
        } else {
            lines.move(to: CGPoint(x: x0 + delL, y: lY)); lines.addLine(to: CGPoint(x: x1, y: lY))
            lines.move(to: CGPoint(x: x0 + delR, y: rY)); lines.addLine(to: CGPoint(x: x1, y: rY))
        }
        ctx.stroke(lines, with: .color(primaryColor), lineWidth: 2)

        if p.invert_l {
            let r = CGRect(x: x0 - 10, y: lY - 5, width: 10, height: 10)
            ctx.stroke(Path(ellipseIn: r), with: .color(warnColor), lineWidth: 1.5)
        }
        if p.invert_r {
            let r = CGRect(x: x0 - 10, y: rY - 5, width: 10, height: 10)
            ctx.stroke(Path(ellipseIn: r), with: .color(warnColor), lineWidth: 1.5)
        }

        let (ol, or) = liveOutLR
        if ol > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, ol * 1.4)) * 3.0
            ctx.fill(Path(ellipseIn: CGRect(x: x1 - r, y: lY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }
        if or > 0.002 {
            let r = 2.0 + CGFloat(min(1.0, or * 1.4)) * 3.0
            ctx.fill(Path(ellipseIn: CGRect(x: x1 - r, y: rY - r, width: r * 2, height: r * 2)), with: .color(secondaryColor))
        }

        let bx = midX + CGFloat(p.balance) * ((x1 - x0) * 0.32)
        let dot = CGRect(x: bx - 4, y: h * 0.5 - 4, width: 8, height: 8)
        ctx.fill(Path(ellipseIn: dot), with: .color(secondaryColor))

        let msX = x1 + 16
        let barH = h - 20
        let cy = h * 0.5
        for (idx, db) in [p.mid_db, p.side_db].enumerated() {
            let x = msX + CGFloat(idx) * 18
            ctx.stroke(Path(CGRect(x: x, y: 10, width: 10, height: barH)), with: .color(NormalColor.gridZero), lineWidth: 1)
            let frac = CGFloat((db / 12.0).clamped(to: -1...1))
            let fh = abs(frac) * (barH * 0.5)
            let fy = frac >= 0 ? cy - fh : cy
            if fh > 0.5 {
                ctx.fill(Path(CGRect(x: x + 1, y: fy, width: 8, height: fh)), with: .color(idx == 0 ? primaryColor : secondaryColor))
            }
        }
    }

    private func drawConvolver(ctx: GraphicsContext, size: CGSize, p: ConvolverParams) {
        let w = size.width, h = size.height
        if let peaks = IrWaveformCache.shared.peaks(for: p.ir_path, bins: 96), !peaks.isEmpty {
            let waveW = w - 44
            let cy = h * 0.5
            let ampScale = CGFloat(0.25 + 0.75 * p.mix) * CGFloat(pow(10.0, (p.gain_db / 48.0).clamped(to: -0.5...0.3)))
            let maxH = (h * 0.42) * ampScale.clamped(to: 0.15...1.0)
            var axis = Path()
            axis.move(to: CGPoint(x: 10, y: cy)); axis.addLine(to: CGPoint(x: 10 + waveW, y: cy))
            ctx.stroke(axis, with: .color(NormalColor.gridZero), lineWidth: 1)

            let bw = waveW / CGFloat(peaks.count)
            for (i, pk) in peaks.enumerated() {
                let bh = max(1.0, CGFloat(pk) * maxH * 2.0)
                let x = 10 + CGFloat(i) * bw
                ctx.fill(Path(CGRect(x: x, y: cy - bh * 0.5, width: max(1.0, bw - 0.5), height: bh)),
                         with: .color(primaryColor.opacity(0.35 + 0.55 * p.mix)))
            }

            // Compact mix bar on the right
            let bx = w - 22
            let bh = h - 20
            ctx.stroke(Path(CGRect(x: bx, y: 10, width: 10, height: bh)), with: .color(NormalColor.gridZero), lineWidth: 1)
            let mf = CGFloat(p.mix.clamped(to: 0...1)) * bh
            ctx.fill(Path(CGRect(x: bx + 1, y: 10 + bh - mf, width: 8, height: mf)), with: .color(secondaryColor))
            return
        }

        // Fallback when no IR is loaded
        let pad: CGFloat = 20
        let barW = w - pad * 2
        let mixY = h * 0.36
        let gainY = h * 0.66
        let fillColor = p.ir_path.isEmpty ? NormalColor.dim : primaryColor

        ctx.stroke(Path(CGRect(x: pad, y: mixY - 6, width: barW, height: 12)), with: .color(NormalColor.gridZero), lineWidth: 1)
        ctx.fill(Path(CGRect(x: pad, y: mixY - 5, width: barW * CGFloat(p.mix.clamped(to: 0...1)), height: 10)), with: .color(fillColor))

        let cx = pad + barW * 0.5
        ctx.stroke(Path(CGRect(x: pad, y: gainY - 6, width: barW, height: 12)), with: .color(NormalColor.gridZero), lineWidth: 1)
        var center = Path()
        center.move(to: CGPoint(x: cx, y: gainY - 8)); center.addLine(to: CGPoint(x: cx, y: gainY + 8))
        ctx.stroke(center, with: .color(NormalColor.faint), lineWidth: 1)

        let gFrac = CGFloat((p.gain_db / 24.0).clamped(to: -1...1))
        let gw = abs(gFrac) * (barW * 0.5)
        let gx = gFrac >= 0 ? cx : cx - gw
        if gw > 0.5 {
            ctx.fill(Path(CGRect(x: gx, y: gainY - 5, width: gw, height: 10)), with: .color(secondaryColor))
        }
    }
}
