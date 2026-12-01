import Foundation

enum EffectKind: String, CaseIterable, Identifiable {
    case loudness, bass, compressor, crossfeed, widener, room, exciter, tube, magicBoost, audioUnit
    var id: String { rawValue }

    var title: String {
        switch self {
        case .loudness: return "Loudness compensation"
        case .bass: return "Fuller bass"
        case .compressor: return "Even out volume"
        case .crossfeed: return "Headphone crossfeed"
        case .widener: return "Stereo width"
        case .room: return "Room"
        case .exciter: return "Clarity"
        case .tube: return "Warmth"
        case .magicBoost: return "Speaker boost"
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
        case .room: return "Adds the reflections of a room or hall."
        case .exciter: return "Adds high-frequency detail to dull recordings."
        case .tube: return "Gentle analog-style saturation."
        case .magicBoost: return "Louder, clearer sound for laptop and small speakers."
        case .audioUnit: return "A third-party Audio Unit effect."
        }
    }

    var symbol: String {
        switch self {
        case .loudness: return "speaker.wave.1"
        case .bass: return "waveform.path"
        case .compressor: return "arrow.down.right.and.arrow.up.left"
        case .crossfeed: return "headphones"
        case .widener: return "arrow.left.and.right"
        case .room: return "building.columns"
        case .exciter: return "sparkle"
        case .tube: return "flame"
        case .magicBoost: return "laptopcomputer"
        case .audioUnit: return "puzzlepiece.extension"
        }
    }

    static let quick: [EffectKind] = [.loudness, .bass, .compressor, .crossfeed]
    static let builtins: [EffectKind] = [.loudness, .bass, .compressor, .crossfeed, .widener, .room, .exciter, .tube, .magicBoost]

    func makeDefault() -> EffectSpec? {
        switch self {
        case .loudness: return .Loudness(LoudnessParams())
        case .bass: return .BassEnhancer(BassParams())
        case .compressor: return .Compressor(CompressorParams(enabled: true, threshold_db: -24, ratio: 3, attack_ms: 10, release_ms: 200, makeup_db: 4))
        case .crossfeed: return .Crossfeed(CrossfeedParams())
        case .widener: return .Widener(WidenerParams())
        case .room: return .Room(RoomParams())
        case .exciter: return .Exciter(ExciterParams())
        case .tube: return .Tube(TubeParams())
        case .magicBoost: return .MagicBoost(MagicBoostParams())
        case .audioUnit: return nil
        }
    }
}

struct EffectParam: Identifiable {
    var id: String { label }
    var label: String
    var value: Double
    var range: ClosedRange<Double>
    var display: (Double) -> String
    var apply: (inout EffectSpec, Double) -> Void
}

private func pct(_ v: Double) -> String { "\(Int((v * 100).rounded()))%" }
private func db(_ v: Double) -> String { String(format: "%.1f dB", v) }
private func ms(_ v: Double) -> String { v < 10 ? String(format: "%.1f ms", v) : String(format: "%.0f ms", v) }

extension EffectSpec {
    var kind: EffectKind {
        switch self {
        case .AudioUnit: return .audioUnit
        case .Compressor: return .compressor
        case .BassEnhancer: return .bass
        case .Crossfeed: return .crossfeed
        case .Widener: return .widener
        case .Room: return .room
        case .Exciter: return .exciter
        case .Tube: return .tube
        case .Loudness: return .loudness
        case .MagicBoost: return .magicBoost
        }
    }

    var title: String {
        if case .AudioUnit(let a) = self { return a.name.isEmpty ? "Audio Unit" : a.name }
        return kind.title
    }

    var params: [EffectParam] {
        switch self {
        case .Compressor(let p):
            return [
                EffectParam(label: "Threshold", value: p.threshold_db, range: -60...0, display: db) { s, v in if case .Compressor(var c) = s { c.threshold_db = v; s = .Compressor(c) } },
                EffectParam(label: "Ratio", value: p.ratio, range: 1...20, display: { String(format: "%.1f:1", $0) }) { s, v in if case .Compressor(var c) = s { c.ratio = v; s = .Compressor(c) } },
                EffectParam(label: "Attack", value: p.attack_ms, range: 0.1...200, display: ms) { s, v in if case .Compressor(var c) = s { c.attack_ms = v; s = .Compressor(c) } },
                EffectParam(label: "Release", value: p.release_ms, range: 5...2000, display: ms) { s, v in if case .Compressor(var c) = s { c.release_ms = v; s = .Compressor(c) } },
                EffectParam(label: "Output gain", value: p.makeup_db, range: 0...24, display: db) { s, v in if case .Compressor(var c) = s { c.makeup_db = v; s = .Compressor(c) } },
            ]
        case .BassEnhancer(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .BassEnhancer(var c) = s { c.amount = v; s = .BassEnhancer(c) } },
                EffectParam(label: "Below", value: p.freq, range: 30...200, display: { formatHz($0) }) { s, v in if case .BassEnhancer(var c) = s { c.freq = v; s = .BassEnhancer(c) } },
            ]
        case .Crossfeed(let p):
            return [
                EffectParam(label: "Amount", value: p.level_db, range: -20...0, display: db) { s, v in if case .Crossfeed(var c) = s { c.level_db = v; s = .Crossfeed(c) } },
                EffectParam(label: "Below", value: p.cutoff, range: 200...2000, display: { formatHz($0) }) { s, v in if case .Crossfeed(var c) = s { c.cutoff = v; s = .Crossfeed(c) } },
            ]
        case .Widener(let p):
            return [EffectParam(label: "Width", value: p.width, range: 0...2, display: pct) { s, v in if case .Widener(var c) = s { c.width = v; s = .Widener(c) } }]
        case .Room(let p):
            return [
                EffectParam(label: "Mix", value: p.mix, range: 0...1, display: pct) { s, v in if case .Room(var c) = s { c.mix = v; s = .Room(c) } },
                EffectParam(label: "Size", value: p.size, range: 0.3...3, display: { String(format: "%.1f×", $0) }) { s, v in if case .Room(var c) = s { c.size = v; s = .Room(c) } },
                EffectParam(label: "Decay", value: p.rt60_s, range: 0.1...10, display: { String(format: "%.1f s", $0) }) { s, v in if case .Room(var c) = s { c.rt60_s = v; s = .Room(c) } },
                EffectParam(label: "Damping", value: p.damping, range: 0...1, display: pct) { s, v in if case .Room(var c) = s { c.damping = v; s = .Room(c) } },
                EffectParam(label: "Pre-delay", value: p.predelay_ms, range: 0...150, display: ms) { s, v in if case .Room(var c) = s { c.predelay_ms = v; s = .Room(c) } },
            ]
        case .Exciter(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .Exciter(var c) = s { c.amount = v; s = .Exciter(c) } },
                EffectParam(label: "Above", value: p.freq, range: 2000...12000, display: { formatHz($0) }) { s, v in if case .Exciter(var c) = s { c.freq = v; s = .Exciter(c) } },
            ]
        case .Tube(let p):
            return [
                EffectParam(label: "Drive", value: p.drive, range: 0...1, display: pct) { s, v in if case .Tube(var c) = s { c.drive = v; s = .Tube(c) } },
                EffectParam(label: "Mix", value: p.mix, range: 0...1, display: pct) { s, v in if case .Tube(var c) = s { c.mix = v; s = .Tube(c) } },
            ]
        case .Loudness(let p):
            return [EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .Loudness(var c) = s { c.amount = v; s = .Loudness(c) } }]
        case .MagicBoost(let p):
            return [
                EffectParam(label: "Amount", value: p.amount, range: 0...1, display: pct) { s, v in if case .MagicBoost(var c) = s { c.amount = v; s = .MagicBoost(c) } },
                EffectParam(label: "Clarity", value: p.clarity, range: 0...1, display: pct) { s, v in if case .MagicBoost(var c) = s { c.clarity = v; s = .MagicBoost(c) } },
            ]
        case .AudioUnit(let a):
            return a.params.enumerated().map { i, prm in
                EffectParam(label: prm.name, value: prm.value, range: prm.min...max(prm.max, prm.min + 0.001), display: { String(format: "%.2f", $0) }) { s, v in
                    if case .AudioUnit(var c) = s, i < c.params.count { c.params[i].value = v; s = .AudioUnit(c) }
                }
            }
        }
    }
}
