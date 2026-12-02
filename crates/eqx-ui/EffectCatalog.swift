import Foundation

enum EffectKind: String, CaseIterable, Identifiable {
    case loudness, bass, compressor, crossfeed, widener, exciter, tube, magicBoost, deEsser, reverb, autoGain, stereoUtil, convolver, audioUnit
    var id: String { rawValue }

    var title: String {
        switch self {
        case .loudness: return "Loudness compensation"
        case .bass: return "Fuller bass"
        case .compressor: return "Even out volume"
        case .crossfeed: return "Headphone crossfeed"
        case .widener: return "Stereo width"
        case .exciter: return "Clarity"
        case .tube: return "Warmth"
        case .magicBoost: return "Speaker boost"
        case .deEsser: return "De-esser"
        case .reverb: return "Room reverb"
        case .autoGain: return "Auto gain"
        case .stereoUtil: return "Stereo utility"
        case .convolver: return "Convolver (IR)"
        case .audioUnit: return "Audio Unit"
        }
    }

    var blurb: String {
        switch self {
        case .loudness: return "Keeps bass and treble audible when you listen quietly."
        case .bass: return "Adds harmonics so small speakers and earbuds seem to have more low end."
        case .compressor: return "Quiet parts louder, loud parts quieter. Good for late night and dialogue."
        case .crossfeed: return "Blends a little of each side into the other, so music sounds less like it is inside your head."
        case .widener: return "Makes the stereo image wider or narrower."
        case .exciter: return "Adds high-frequency detail to dull recordings."
        case .tube: return "Gentle analog-style saturation."
        case .magicBoost: return "Louder, clearer sound for laptop and small speakers."
        case .deEsser: return "Softens harsh 's' and 't' sibilance in vocals and bright headphones."
        case .reverb: return "Adds natural room ambience and acoustic space."
        case .autoGain: return "Levels loudness smoothly across quiet and loud tracks."
        case .stereoUtil: return "Mono sum, channel swap, polarity invert, and speaker delay alignment."
        case .convolver: return "Applies .wav impulse responses for rooms, speakers, or binaural HRTF."
        case .audioUnit: return "macOS Audio Unit effect plugin."
        }
    }

    var symbol: String {
        switch self {
        case .loudness: return "speaker.wave.1"
        case .bass: return "waveform.path"
        case .compressor: return "arrow.down.right.and.arrow.up.left"
        case .crossfeed: return "headphones"
        case .widener: return "arrow.left.and.right"
        case .exciter: return "sparkle"
        case .tube: return "flame"
        case .magicBoost: return "laptopcomputer"
        case .deEsser: return "waveform.badge.minus"
        case .reverb: return "dot.radiowaves.left.and.right"
        case .autoGain: return "dial.medium"
        case .stereoUtil: return "arrow.triangle.2.circlepath"
        case .convolver: return "waveform.and.magnifyingglass"
        case .audioUnit: return "puzzlepiece.extension"
        }
    }

    var category: EffectCategory {
        switch self {
        case .loudness, .bass, .exciter, .tube, .magicBoost: return .tone
        case .compressor, .deEsser, .autoGain: return .dynamics
        case .crossfeed, .widener, .reverb, .convolver: return .space
        case .stereoUtil, .audioUnit: return .utility
        }
    }

    static let builtins: [EffectKind] = [.loudness, .bass, .compressor, .crossfeed, .widener, .exciter, .tube, .magicBoost, .deEsser, .reverb, .autoGain, .stereoUtil, .convolver]
}

enum EffectCategory: String, CaseIterable, Identifiable {
    case tone, dynamics, space, utility
    var id: String { rawValue }

    var title: String {
        switch self {
        case .tone: return "Tone & Harmonic"
        case .dynamics: return "Dynamics"
        case .space: return "Space & Stereo"
        case .utility: return "Utility"
        }
    }

    var kinds: [EffectKind] {
        EffectKind.builtins.filter { $0.category == self }
    }
}

extension EffectKind {

    func makeDefault() -> EffectSpec {
        switch self {
        case .loudness: return .Loudness(LoudnessParams())
        case .bass: return .BassEnhancer(BassParams())
        case .compressor: return .Compressor(CompressorParams())
        case .crossfeed: return .Crossfeed(CrossfeedParams())
        case .widener: return .Widener(WidenerParams())
        case .exciter: return .Exciter(ExciterParams())
        case .tube: return .Tube(TubeParams())
        case .magicBoost: return .MagicBoost(MagicBoostParams())
        case .deEsser: return .DeEsser(DeEsserParams())
        case .reverb: return .Reverb(ReverbParams())
        case .autoGain: return .AutoGain(AutoGainParams())
        case .stereoUtil: return .StereoUtil(StereoUtilParams())
        case .convolver: return .Convolver(ConvolverParams())
        case .audioUnit: return .AudioUnit(AuSpec())
        }
    }
}

struct EffectParam: Identifiable {
    var id: String { label }
    var label: String
    var value: Double
    var range: ClosedRange<Double>
    var advanced: Bool = false
    var isToggle: Bool = false
    var display: (Double) -> String
    var apply: (inout EffectSpec, Double) -> Void
}

private func pct(_ v: Double) -> String { "\(Int((v * 100).rounded()))%" }
private func db(_ v: Double) -> String { String(format: "%.1f dB", v) }
private func ms(_ v: Double) -> String { v < 10 ? String(format: "%.1f ms", v) : String(format: "%.0f ms", v) }
private func subMs(_ v: Double) -> String { String(format: "%.2f ms", v) }
private func onOff(_ v: Double) -> String { v >= 0.5 ? "On" : "Off" }

extension EffectSpec {
    var kind: EffectKind {
        switch self {
        case .AudioUnit: return .audioUnit
        case .Compressor: return .compressor
        case .BassEnhancer: return .bass
        case .Crossfeed: return .crossfeed
        case .Widener: return .widener
        case .Exciter: return .exciter
        case .Tube: return .tube
        case .Loudness: return .loudness
        case .MagicBoost: return .magicBoost
        case .DeEsser: return .deEsser
        case .Reverb: return .reverb
        case .AutoGain: return .autoGain
        case .StereoUtil: return .stereoUtil
        case .Convolver: return .convolver
        }
    }

    var title: String {
        if case .AudioUnit(let a) = self, !a.name.isEmpty {
            return a.name
        }
        return kind.title
    }

    var summaryLine: String {
        switch self {
        case .AudioUnit(let a):
            return "\(a.params.count) parameters"
        case .Compressor(let p):
            return String(format: "%.0f dB · %.1f:1", p.threshold_db, p.ratio)
        case .BassEnhancer(let p):
            return "\(pct(p.amount)) · < \(formatHz(p.freq))"
        case .Crossfeed(let p):
            return String(format: "%.1f dB · %@", p.level_db, formatHz(p.cutoff))
        case .Widener(let p):
            return "Width \(pct(p.width))"
        case .Exciter(let p):
            return "\(pct(p.amount)) · > \(formatHz(p.freq))"
        case .Tube(let p):
            return "Drive \(pct(p.drive)) · Mix \(pct(p.mix))"
        case .Loudness(let p):
            return "Amount \(pct(p.amount))"
        case .MagicBoost(let p):
            return "Boost \(pct(p.amount)) · Clarity \(pct(p.clarity))"
        case .DeEsser(let p):
            return String(format: "%@ · %.0f dB", formatHz(p.freq), p.threshold_db)
        case .Reverb(let p):
            return "Size \(pct(p.room_size)) · Mix \(pct(p.mix))"
        case .AutoGain(let p):
            return String(format: "%.1f LUFS", p.target_lufs)
        case .StereoUtil(let p):
            var tags: [String] = []
            if p.mono { tags.append("Mono") }
            if p.swap_lr { tags.append("Swap L/R") }
            return tags.isEmpty ? NormalFormat.balance(p.balance, compact: true) : tags.joined(separator: " · ")
        case .Convolver(let p):
            let name = p.ir_path.isEmpty ? "No IR" : URL(fileURLWithPath: p.ir_path).lastPathComponent
            return "\(name) · \(pct(p.mix))"
        }
    }

    var params: [EffectParam] {
        switch self {
        case .AudioUnit(let a):
            return a.params.enumerated().map { idx, q in
                EffectParam(label: q.name, value: q.value, range: q.min...max(q.max, q.min + 1e-6), display: { String(format: "%.2f", $0) }) { s, v in
                    if case .AudioUnit(var au) = s, idx < au.params.count {
                        au.params[idx].value = v
                        s = .AudioUnit(au)
                    }
                }
            }
        case .Compressor(let p):
            return [
                EffectParam(label: "Threshold", value: p.threshold_db, range: -60...0, display: db) { s, v in if case .Compressor(var c) = s { c.threshold_db = v; s = .Compressor(c) } },
                EffectParam(label: "Ratio", value: p.ratio, range: 1...20, display: { String(format: "%.1f:1", $0) }) { s, v in if case .Compressor(var c) = s { c.ratio = v; s = .Compressor(c) } },
                EffectParam(label: "Attack", value: p.attack_ms, range: 0.1...200, display: ms) { s, v in if case .Compressor(var c) = s { c.attack_ms = v; s = .Compressor(c) } },
                EffectParam(label: "Release", value: p.release_ms, range: 5...2000, display: ms) { s, v in if case .Compressor(var c) = s { c.release_ms = v; s = .Compressor(c) } },
                EffectParam(label: "Output gain", value: p.makeup_db, range: 0...24, display: db) { s, v in if case .Compressor(var c) = s { c.makeup_db = v; s = .Compressor(c) } },
                EffectParam(label: "Soft knee", value: p.knee_db, range: 0...24, advanced: true, display: db) { s, v in if case .Compressor(var c) = s { c.knee_db = v; s = .Compressor(c) } },
                EffectParam(label: "Mix", value: p.mix, range: 0...1, advanced: true, display: pct) { s, v in if case .Compressor(var c) = s { c.mix = v; s = .Compressor(c) } },
                EffectParam(label: "RMS mode", value: p.rms_mode ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .Compressor(var c) = s { c.rms_mode = v >= 0.5; s = .Compressor(c) } },
                EffectParam(label: "Sidechain HPF", value: p.sc_hpf_hz, range: 20...500, advanced: true, display: { $0 <= 20.5 ? "Off" : formatHz($0) }) { s, v in if case .Compressor(var c) = s { c.sc_hpf_hz = v; s = .Compressor(c) } },
                EffectParam(label: "Sidechain LPF", value: p.sc_lpf_hz, range: 1000...20000, advanced: true, display: { $0 >= 19500 ? "Off" : formatHz($0) }) { s, v in if case .Compressor(var c) = s { c.sc_lpf_hz = v; s = .Compressor(c) } },
            ]
        case .BassEnhancer(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .BassEnhancer(var c) = s { c.amount = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Below", value: p.freq, range: 30...200, display: { formatHz($0) }) { s, v in if case .BassEnhancer(var c) = s { c.freq = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Harmonics", value: p.harmonics, range: 0...1, advanced: true, display: pct) { s, v in if case .BassEnhancer(var c) = s { c.harmonics = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Character", value: p.character, range: 0...1, advanced: true, display: { $0 < 0.35 ? "Warm" : ($0 > 0.65 ? "Punchy" : "Balanced") }) { s, v in if case .BassEnhancer(var c) = s { c.character = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Floor cut", value: p.floor_active ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .BassEnhancer(var c) = s { c.floor_active = v >= 0.5; s = .BassEnhancer(c) } },
                EffectParam(label: "Floor freq", value: p.floor_hz, range: 10...120, advanced: true, display: { formatHz($0) }) { s, v in if case .BassEnhancer(var c) = s { c.floor_hz = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Ceiling", value: p.ceiling_hz, range: 100...1500, advanced: true, display: { formatHz($0) }) { s, v in if case .BassEnhancer(var c) = s { c.ceiling_hz = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Listen (solo)", value: p.listen ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .BassEnhancer(var c) = s { c.listen = v >= 0.5; s = .BassEnhancer(c) } },
            ]
        case .Crossfeed(let p):
            return [
                EffectParam(label: "Amount", value: p.level_db, range: -20...0, display: db) { s, v in if case .Crossfeed(var c) = s { c.level_db = v; s = .Crossfeed(c) } },
                EffectParam(label: "Below", value: p.cutoff, range: 200...2000, display: { formatHz($0) }) { s, v in if case .Crossfeed(var c) = s { c.cutoff = v; s = .Crossfeed(c) } },
                EffectParam(label: "ITD delay", value: p.delay_ms, range: 0...1, advanced: true, display: subMs) { s, v in if case .Crossfeed(var c) = s { c.delay_ms = v; s = .Crossfeed(c) } },
            ]
        case .Widener(let p):
            return [
                EffectParam(label: "Width", value: p.width, range: 0...2, display: pct) { s, v in if case .Widener(var c) = s { c.width = v; s = .Widener(c) } },
                EffectParam(label: "Bass mono", value: p.bass_mono_hz, range: 0...300, advanced: true, display: { $0 <= 20 ? "Off" : formatHz($0) }) { s, v in if case .Widener(var c) = s { c.bass_mono_hz = v; s = .Widener(c) } },
            ]
        case .Exciter(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .Exciter(var c) = s { c.amount = v; s = .Exciter(c) } },
                EffectParam(label: "Above", value: p.freq, range: 2000...12000, display: { formatHz($0) }) { s, v in if case .Exciter(var c) = s { c.freq = v; s = .Exciter(c) } },
                EffectParam(label: "Harmonics", value: p.harmonics, range: 0...1, advanced: true, display: pct) { s, v in if case .Exciter(var c) = s { c.harmonics = v; s = .Exciter(c) } },
                EffectParam(label: "Even blend", value: p.blend, range: 0...1, advanced: true, display: pct) { s, v in if case .Exciter(var c) = s { c.blend = v; s = .Exciter(c) } },
                EffectParam(label: "Listen (solo)", value: p.listen ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .Exciter(var c) = s { c.listen = v >= 0.5; s = .Exciter(c) } },
            ]
        case .Tube(let p):
            return [
                EffectParam(label: "Drive", value: p.drive, range: 0...1, display: pct) { s, v in if case .Tube(var c) = s { c.drive = v; s = .Tube(c) } },
                EffectParam(label: "Mix", value: p.mix, range: 0...1, display: pct) { s, v in if case .Tube(var c) = s { c.mix = v; s = .Tube(c) } },
                EffectParam(label: "Bias", value: p.bias, range: 0...1, advanced: true, display: pct) { s, v in if case .Tube(var c) = s { c.bias = v; s = .Tube(c) } },
                EffectParam(label: "Tone", value: p.tone, range: 0...1, advanced: true, display: { $0 >= 0.99 ? "Bright" : pct($0) }) { s, v in if case .Tube(var c) = s { c.tone = v; s = .Tube(c) } },
            ]
        case .Loudness(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .Loudness(var c) = s { c.amount = v; s = .Loudness(c) } },
                EffectParam(label: "Bass bias", value: p.bass_bias, range: 0...1, advanced: true, display: pct) { s, v in if case .Loudness(var c) = s { c.bass_bias = v; s = .Loudness(c) } },
                EffectParam(label: "Treble bias", value: p.treble_bias, range: 0...1, advanced: true, display: pct) { s, v in if case .Loudness(var c) = s { c.treble_bias = v; s = .Loudness(c) } },
                EffectParam(label: "Bass corner", value: p.bass_freq, range: 40...200, advanced: true, display: { formatHz($0) }) { s, v in if case .Loudness(var c) = s { c.bass_freq = v; s = .Loudness(c) } },
                EffectParam(label: "Output trim", value: p.output_db, range: -12...6, advanced: true, display: db) { s, v in if case .Loudness(var c) = s { c.output_db = v; s = .Loudness(c) } },
            ]
        case .MagicBoost(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .MagicBoost(var c) = s { c.amount = v; s = .MagicBoost(c) } },
                EffectParam(label: "Clarity", value: p.clarity, range: 0...1, display: pct) { s, v in if case .MagicBoost(var c) = s { c.clarity = v; s = .MagicBoost(c) } },
                EffectParam(label: "Low xover", value: p.low_xover, range: 100...600, advanced: true, display: { formatHz($0) }) { s, v in if case .MagicBoost(var c) = s { c.low_xover = v; s = .MagicBoost(c) } },
                EffectParam(label: "High xover", value: p.high_xover, range: 1500...6000, advanced: true, display: { formatHz($0) }) { s, v in if case .MagicBoost(var c) = s { c.high_xover = v; s = .MagicBoost(c) } },
            ]
        case .DeEsser(let p):
            return [
                EffectParam(label: "Frequency", value: p.freq, range: 3000...12000, display: { formatHz($0) }) { s, v in if case .DeEsser(var c) = s { c.freq = v; s = .DeEsser(c) } },
                EffectParam(label: "Threshold", value: p.threshold_db, range: -48...0, display: db) { s, v in if case .DeEsser(var c) = s { c.threshold_db = v; s = .DeEsser(c) } },
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .DeEsser(var c) = s { c.amount = v; s = .DeEsser(c) } },
                EffectParam(label: "Q", value: p.q, range: 0.5...6.0, advanced: true, display: { String(format: "%.2f", $0) }) { s, v in if case .DeEsser(var c) = s { c.q = v; s = .DeEsser(c) } },
                EffectParam(label: "Listen (solo)", value: p.listen ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .DeEsser(var c) = s { c.listen = v >= 0.5; s = .DeEsser(c) } },
            ]
        case .Reverb(let p):
            return [
                EffectParam(label: "Room size", value: p.room_size, range: 0...1, display: pct) { s, v in if case .Reverb(var c) = s { c.room_size = v; s = .Reverb(c) } },
                EffectParam(label: "Mix", value: p.mix, range: 0...1, display: pct) { s, v in if case .Reverb(var c) = s { c.mix = v; s = .Reverb(c) } },
                EffectParam(label: "Damping", value: p.damping, range: 0...1, advanced: true, display: pct) { s, v in if case .Reverb(var c) = s { c.damping = v; s = .Reverb(c) } },
                EffectParam(label: "Width", value: p.width, range: 0...1, advanced: true, display: pct) { s, v in if case .Reverb(var c) = s { c.width = v; s = .Reverb(c) } },
                EffectParam(label: "Pre-delay", value: p.pre_delay_ms, range: 0...80, advanced: true, display: ms) { s, v in if case .Reverb(var c) = s { c.pre_delay_ms = v; s = .Reverb(c) } },
                EffectParam(label: "Low cut", value: p.low_cut_hz, range: 20...500, advanced: true, display: { $0 <= 20.5 ? "Off" : formatHz($0) }) { s, v in if case .Reverb(var c) = s { c.low_cut_hz = v; s = .Reverb(c) } },
                EffectParam(label: "High cut", value: p.high_cut_hz, range: 2000...20000, advanced: true, display: { $0 >= 19500 ? "Off" : formatHz($0) }) { s, v in if case .Reverb(var c) = s { c.high_cut_hz = v; s = .Reverb(c) } },
            ]
        case .AutoGain(let p):
            return [
                EffectParam(label: "Target LUFS", value: p.target_lufs, range: -30...(-6), display: { String(format: "%.1f LUFS", $0) }) { s, v in if case .AutoGain(var c) = s { c.target_lufs = v; s = .AutoGain(c) } },
                EffectParam(label: "Max boost", value: p.max_boost_db, range: 0...18, display: db) { s, v in if case .AutoGain(var c) = s { c.max_boost_db = v; s = .AutoGain(c) } },
                EffectParam(label: "Max cut", value: p.max_cut_db, range: 0...24, advanced: true, display: db) { s, v in if case .AutoGain(var c) = s { c.max_cut_db = v; s = .AutoGain(c) } },
                EffectParam(label: "Silence gate", value: p.silence_db, range: -80...(-20), advanced: true, display: db) { s, v in if case .AutoGain(var c) = s { c.silence_db = v; s = .AutoGain(c) } },
                EffectParam(label: "Speed", value: p.speed, range: 0...1, advanced: true, display: pct) { s, v in if case .AutoGain(var c) = s { c.speed = v; s = .AutoGain(c) } },
            ]
        case .StereoUtil(let p):
            return [
                EffectParam(label: "Mono sum", value: p.mono ? 1 : 0, range: 0...1, isToggle: true, display: onOff) { s, v in if case .StereoUtil(var c) = s { c.mono = v >= 0.5; s = .StereoUtil(c) } },
                EffectParam(label: "Swap L/R", value: p.swap_lr ? 1 : 0, range: 0...1, isToggle: true, display: onOff) { s, v in if case .StereoUtil(var c) = s { c.swap_lr = v >= 0.5; s = .StereoUtil(c) } },
                EffectParam(label: "Balance", value: p.balance, range: -1...1, display: { NormalFormat.balance($0, compact: true) }) { s, v in if case .StereoUtil(var c) = s { c.balance = v; s = .StereoUtil(c) } },
                EffectParam(label: "Mid gain", value: p.mid_db, range: -12...12, advanced: true, display: db) { s, v in if case .StereoUtil(var c) = s { c.mid_db = v; s = .StereoUtil(c) } },
                EffectParam(label: "Side gain", value: p.side_db, range: -12...12, advanced: true, display: db) { s, v in if case .StereoUtil(var c) = s { c.side_db = v; s = .StereoUtil(c) } },
                EffectParam(label: "Invert L", value: p.invert_l ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .StereoUtil(var c) = s { c.invert_l = v >= 0.5; s = .StereoUtil(c) } },
                EffectParam(label: "Invert R", value: p.invert_r ? 1 : 0, range: 0...1, advanced: true, isToggle: true, display: onOff) { s, v in if case .StereoUtil(var c) = s { c.invert_r = v >= 0.5; s = .StereoUtil(c) } },
                EffectParam(label: "Delay L", value: p.delay_l_ms, range: 0...20, advanced: true, display: ms) { s, v in if case .StereoUtil(var c) = s { c.delay_l_ms = v; s = .StereoUtil(c) } },
                EffectParam(label: "Delay R", value: p.delay_r_ms, range: 0...20, advanced: true, display: ms) { s, v in if case .StereoUtil(var c) = s { c.delay_r_ms = v; s = .StereoUtil(c) } },
            ]
        case .Convolver(let p):
            return [
                EffectParam(label: "Mix", value: p.mix, range: 0...1, display: pct) { s, v in if case .Convolver(var c) = s { c.mix = v; s = .Convolver(c) } },
                EffectParam(label: "Gain", value: p.gain_db, range: -24...24, display: db) { s, v in if case .Convolver(var c) = s { c.gain_db = v; s = .Convolver(c) } },
            ]
        }
    }
}
