import Foundation

enum ChannelMode: String, Codable, CaseIterable, Sendable {
    case Stereo, Left, Right, Mid, Side

    var shortLabel: String {
        switch self {
        case .Stereo: return "ST"
        case .Left: return "L"
        case .Right: return "R"
        case .Mid: return "M"
        case .Side: return "S"
        }
    }
}

enum FilterType: String, Codable, CaseIterable, Sendable {
    case Peak, LowShelf, HighShelf, LowPass, HighPass, BandPass, Notch, AllPass, TiltShelf
}

struct BandParams: Codable, Equatable, Identifiable, Sendable {
    var id: UUID = UUID()
    var kind: FilterType
    var freq: Double
    var gain_db: Double
    var q: Double
    var enabled: Bool
    var channel: ChannelMode

    enum CodingKeys: String, CodingKey {
        case kind, freq, gain_db, q, enabled, channel
    }

    init(kind: FilterType = .Peak, freq: Double = 1000, gain_db: Double = 0, q: Double = 1.0, enabled: Bool = true, channel: ChannelMode = .Stereo) {
        self.kind = kind
        self.freq = freq
        self.gain_db = gain_db
        self.q = q
        self.enabled = enabled
        self.channel = channel
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(FilterType.self, forKey: .kind)
        freq = try c.decode(Double.self, forKey: .freq)
        gain_db = try c.decode(Double.self, forKey: .gain_db)
        q = try c.decode(Double.self, forKey: .q)
        enabled = try c.decode(Bool.self, forKey: .enabled)
        channel = (try? c.decode(ChannelMode.self, forKey: .channel)) ?? .Stereo
    }
}

struct AuParamValue: Codable, Equatable, Identifiable, Sendable {
    var id: UInt32
    var name: String
    var min: Double
    var max: Double
    var value: Double
}

struct AuSpec: Codable, Equatable, Sendable {
    var enabled: Bool
    var name: String
    var subtype: String
    var manufacturer: String
    var params: [AuParamValue]
}

struct CompressorParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var threshold_db: Double = -18.0
    var ratio: Double = 3.0
    var attack_ms: Double = 5.0
    var release_ms: Double = 120.0
    var makeup_db: Double = 0.0
}

struct BassParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var freq: Double = 80.0
    var amount: Double = 0.5
}

struct CrossfeedParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var level_db: Double = -6.0
    var cutoff: Double = 700.0
}

struct WidenerParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var width: Double = 1.3
}

struct RoomParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var size: Double = 1.0
    var rt60_s: Double = 0.8
    var damping: Double = 0.45
    var predelay_ms: Double = 8.0
    var mix: Double = 0.2

    static let presets: [(String, RoomParams)] = [
        ("Small room", RoomParams(enabled: true, size: 0.6, rt60_s: 0.4, damping: 0.5, predelay_ms: 2.0, mix: 0.2)),
        ("Medium room", RoomParams(enabled: true, size: 1.0, rt60_s: 0.8, damping: 0.45, predelay_ms: 8.0, mix: 0.2)),
        ("Large hall", RoomParams(enabled: true, size: 1.8, rt60_s: 1.8, damping: 0.35, predelay_ms: 20.0, mix: 0.25)),
        ("Concert hall", RoomParams(enabled: true, size: 2.4, rt60_s: 2.6, damping: 0.3, predelay_ms: 30.0, mix: 0.3)),
        ("Cathedral", RoomParams(enabled: true, size: 3.0, rt60_s: 5.5, damping: 0.25, predelay_ms: 45.0, mix: 0.35)),
    ]
}

struct ExciterParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var freq: Double = 4500.0
    var amount: Double = 0.35
}

struct TubeParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var drive: Double = 0.35
    var mix: Double = 0.5
}

struct LoudnessParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var amount: Double = 0.5
}

struct MagicBoostParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var amount: Double = 0.5
    var clarity: Double = 0.3
}

enum EffectSpec: Codable, Equatable, Identifiable, Sendable {
    case AudioUnit(AuSpec)
    case Compressor(CompressorParams)
    case BassEnhancer(BassParams)
    case Crossfeed(CrossfeedParams)
    case Widener(WidenerParams)
    case Room(RoomParams)
    case Exciter(ExciterParams)
    case Tube(TubeParams)
    case Loudness(LoudnessParams)
    case MagicBoost(MagicBoostParams)

    var id: String {
        switch self {
        case .AudioUnit(let a): return "au-\(a.subtype)-\(a.manufacturer)-\(a.name)"
        case .Compressor: return "comp"
        case .BassEnhancer: return "bass"
        case .Crossfeed: return "crossfeed"
        case .Widener: return "widener"
        case .Room: return "room"
        case .Exciter: return "exciter"
        case .Tube: return "tube"
        case .Loudness: return "loudness"
        case .MagicBoost: return "magicboost"
        }
    }

    var displayName: String {
        switch self {
        case .AudioUnit(let a): return a.name.isEmpty ? "AudioUnit" : a.name
        case .Compressor: return "Compressor"
        case .BassEnhancer: return "Bass Enhancer"
        case .Crossfeed: return "Crossfeed"
        case .Widener: return "Stereo Widener"
        case .Room: return "Room Reverb"
        case .Exciter: return "Exciter"
        case .Tube: return "Tube Warmth"
        case .Loudness: return "Loudness (ISO 226)"
        case .MagicBoost: return "Magic Boost"
        }
    }

    var isEnabled: Bool {
        get {
            switch self {
            case .AudioUnit(let a): return a.enabled
            case .Compressor(let c): return c.enabled
            case .BassEnhancer(let b): return b.enabled
            case .Crossfeed(let c): return c.enabled
            case .Widener(let w): return w.enabled
            case .Room(let r): return r.enabled
            case .Exciter(let e): return e.enabled
            case .Tube(let t): return t.enabled
            case .Loudness(let l): return l.enabled
            case .MagicBoost(let m): return m.enabled
            }
        }
        set {
            switch self {
            case .AudioUnit(var a): a.enabled = newValue; self = .AudioUnit(a)
            case .Compressor(var c): c.enabled = newValue; self = .Compressor(c)
            case .BassEnhancer(var b): b.enabled = newValue; self = .BassEnhancer(b)
            case .Crossfeed(var c): c.enabled = newValue; self = .Crossfeed(c)
            case .Widener(var w): w.enabled = newValue; self = .Widener(w)
            case .Room(var r): r.enabled = newValue; self = .Room(r)
            case .Exciter(var e): e.enabled = newValue; self = .Exciter(e)
            case .Tube(var t): t.enabled = newValue; self = .Tube(t)
            case .Loudness(var l): l.enabled = newValue; self = .Loudness(l)
            case .MagicBoost(var m): m.enabled = newValue; self = .MagicBoost(m)
            }
        }
    }

    private enum CodingKeys: String, CodingKey { case kind }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "AudioUnit": self = .AudioUnit(try AuSpec(from: decoder))
        case "Compressor": self = .Compressor(try CompressorParams(from: decoder))
        case "BassEnhancer": self = .BassEnhancer(try BassParams(from: decoder))
        case "Crossfeed": self = .Crossfeed(try CrossfeedParams(from: decoder))
        case "Widener": self = .Widener(try WidenerParams(from: decoder))
        case "Room": self = .Room(try RoomParams(from: decoder))
        case "Exciter": self = .Exciter(try ExciterParams(from: decoder))
        case "Tube": self = .Tube(try TubeParams(from: decoder))
        case "Loudness": self = .Loudness(try LoudnessParams(from: decoder))
        case "MagicBoost": self = .MagicBoost(try MagicBoostParams(from: decoder))
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown effect kind \(kind)")
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .AudioUnit(let a):
            try c.encode("AudioUnit", forKey: .kind)
            try a.encode(to: encoder)
        case .Compressor(let p):
            try c.encode("Compressor", forKey: .kind)
            try p.encode(to: encoder)
        case .BassEnhancer(let p):
            try c.encode("BassEnhancer", forKey: .kind)
            try p.encode(to: encoder)
        case .Crossfeed(let p):
            try c.encode("Crossfeed", forKey: .kind)
            try p.encode(to: encoder)
        case .Widener(let p):
            try c.encode("Widener", forKey: .kind)
            try p.encode(to: encoder)
        case .Room(let p):
            try c.encode("Room", forKey: .kind)
            try p.encode(to: encoder)
        case .Exciter(let p):
            try c.encode("Exciter", forKey: .kind)
            try p.encode(to: encoder)
        case .Tube(let p):
            try c.encode("Tube", forKey: .kind)
            try p.encode(to: encoder)
        case .Loudness(let p):
            try c.encode("Loudness", forKey: .kind)
            try p.encode(to: encoder)
        case .MagicBoost(let p):
            try c.encode("MagicBoost", forKey: .kind)
            try p.encode(to: encoder)
        }
    }
}

struct Correction: Codable, Equatable, Sendable {
    var name: String = ""
    var enabled: Bool = true
    var preamp_db: Double = 0.0
    var bands: [BandParams] = []

    enum CodingKeys: String, CodingKey { case name, enabled, preamp_db, bands }

    init(name: String = "", enabled: Bool = true, preamp_db: Double = 0.0, bands: [BandParams] = []) {
        self.name = name
        self.enabled = enabled
        self.preamp_db = preamp_db
        self.bands = bands
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = (try? c.decode(String.self, forKey: .name)) ?? ""
        enabled = (try? c.decode(Bool.self, forKey: .enabled)) ?? true
        preamp_db = (try? c.decode(Double.self, forKey: .preamp_db)) ?? 0.0
        bands = (try? c.decode([BandParams].self, forKey: .bands)) ?? []
    }
}

struct EqSettings: Codable, Equatable, Sendable {
    var bands: [BandParams] = []
    var correction: Correction? = nil
    var preamp_db: Double = 0.0
    var auto_preamp: Bool = false
    var balance: Double = 0.0
    var limiter_ceiling_db: Double = -0.3
    var bypass: Bool = false
    var effects: [EffectSpec] = []
    var solo_band: Int? = nil

    enum CodingKeys: String, CodingKey {
        case bands, correction, preamp_db, auto_preamp, balance, limiter_ceiling_db, bypass, effects, solo_band
    }

    var activeCorrection: Correction? { correction.flatMap { $0.enabled ? $0 : nil } }

    var processingBands: [BandParams] { (activeCorrection?.bands ?? []) + bands }

    init() {}

    static func graphic10Flat() -> EqSettings {
        let freqs = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0]
        var s = EqSettings()
        s.bands = freqs.map { BandParams(kind: .Peak, freq: $0, gain_db: 0.0, q: 1.41) }
        return s
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        bands = (try? c.decode([BandParams].self, forKey: .bands)) ?? []
        correction = try? c.decodeIfPresent(Correction.self, forKey: .correction)
        preamp_db = (try? c.decode(Double.self, forKey: .preamp_db)) ?? 0.0
        auto_preamp = (try? c.decode(Bool.self, forKey: .auto_preamp)) ?? false
        balance = (try? c.decode(Double.self, forKey: .balance)) ?? 0.0
        limiter_ceiling_db = (try? c.decode(Double.self, forKey: .limiter_ceiling_db)) ?? -0.3
        bypass = (try? c.decode(Bool.self, forKey: .bypass)) ?? false
        effects = (try? c.decode([EffectSpec].self, forKey: .effects)) ?? []
        solo_band = try? c.decodeIfPresent(Int.self, forKey: .solo_band)
    }
}

struct Status: Codable, Sendable {
    var output_uid: String = ""
    var output_name: String = ""
    var active_preset: String = ""
    var sample_rate: Double = 48000.0
    var in_rms: Double = 0.0
    var out_rms: Double = 0.0
    var in_l_rms: Double = 0.0
    var in_r_rms: Double = 0.0
    var out_l_rms: Double = 0.0
    var out_r_rms: Double = 0.0
    var in_l_peak: Double = 0.0
    var in_r_peak: Double = 0.0
    var out_l_peak: Double = 0.0
    var out_r_peak: Double = 0.0
    var limiter_gr_db: Double = 0.0
    var callbacks: UInt64 = 0
    var unsupported: UInt64 = 0
    var spectrum: [Float] = []
}

struct AppInfo: Codable, Identifiable, Equatable, Sendable {
    var id: String { key }
    var key: String
    var display_name: String = ""
    var pid: Int32
    var running: Bool
    var controlled: Bool
    var gain: Double

    var label: String {
        display_name.isEmpty ? key : display_name
    }
}

struct OutputItem: Codable, Identifiable, Equatable, Sendable {
    var id: String { uid }
    var uid: String
    var name: String
    var is_default: Bool
}

struct AuItem: Codable, Identifiable, Equatable, Sendable {
    var id: String { "\(subtype)-\(manufacturer)" }
    var name: String
    var subtype: String
    var manufacturer: String
}

struct AutoEqHit: Codable, Identifiable, Equatable, Sendable {
    var id: String { path }
    var name: String
    var source: String
    var path: String
}

struct Response: Codable, Sendable {
    var ok: Bool
    var error: String?
    var settings: EqSettings?
    var presets: [String]?
    var status: Status?
    var apps: [AppInfo]?
    var audio_units: [AuItem]?
    var outputs: [OutputItem]?
    var device_profiles: [String: String]?
    var autoeq_hits: [AutoEqHit]?
    var corrections: [String: Correction]?
    var library: [String: Correction]?
    var login: Bool?
}

struct BiquadEval {
    static func magnitudeDb(band: BandParams, freq: Double, sampleRate: Double) -> Double {
        guard band.enabled else { return 0.0 }
        let sr = max(sampleRate, 8000.0)
        let nyq = sr * 0.5
        let f = min(max(band.freq, 1.0), nyq * 0.999)
        let q = max(band.q, 0.01)
        let a = pow(10.0, band.gain_db / 40.0)
        let w0 = 2.0 * Double.pi * f / sr
        let s0 = sin(w0)
        let c0 = cos(w0)
        let alpha = s0 / (2.0 * q)

        var b0 = 1.0, b1 = 0.0, b2 = 0.0, a0 = 1.0, a1 = 0.0, a2 = 0.0
        switch band.kind {
        case .Peak:
            b0 = 1 + alpha * a; b1 = -2 * c0; b2 = 1 - alpha * a
            a0 = 1 + alpha / a; a1 = -2 * c0; a2 = 1 - alpha / a
        case .LowShelf:
            let sq = 2 * sqrt(a) * alpha
            b0 = a * ((a + 1) - (a - 1) * c0 + sq)
            b1 = 2 * a * ((a - 1) - (a + 1) * c0)
            b2 = a * ((a + 1) - (a - 1) * c0 - sq)
            a0 = (a + 1) + (a - 1) * c0 + sq
            a1 = -2 * ((a - 1) + (a + 1) * c0)
            a2 = (a + 1) + (a - 1) * c0 - sq
        case .HighShelf:
            let sq = 2 * sqrt(a) * alpha
            b0 = a * ((a + 1) + (a - 1) * c0 + sq)
            b1 = -2 * a * ((a - 1) + (a + 1) * c0)
            b2 = a * ((a + 1) + (a - 1) * c0 - sq)
            a0 = (a + 1) - (a - 1) * c0 + sq
            a1 = 2 * ((a - 1) - (a + 1) * c0)
            a2 = (a + 1) - (a - 1) * c0 - sq
        case .LowPass:
            b0 = (1 - c0) / 2; b1 = 1 - c0; b2 = (1 - c0) / 2
            a0 = 1 + alpha; a1 = -2 * c0; a2 = 1 - alpha
        case .HighPass:
            b0 = (1 + c0) / 2; b1 = -(1 + c0); b2 = (1 + c0) / 2
            a0 = 1 + alpha; a1 = -2 * c0; a2 = 1 - alpha
        case .BandPass:
            b0 = alpha; b1 = 0; b2 = -alpha
            a0 = 1 + alpha; a1 = -2 * c0; a2 = 1 - alpha
        case .Notch:
            b0 = 1; b1 = -2 * c0; b2 = 1
            a0 = 1 + alpha; a1 = -2 * c0; a2 = 1 - alpha
        case .AllPass:
            b0 = 1 - alpha; b1 = -2 * c0; b2 = 1 + alpha
            a0 = 1 + alpha; a1 = -2 * c0; a2 = 1 - alpha
        case .TiltShelf:
            let t = tan(w0 * 0.5)
            let a2p = pow(10.0, band.gain_db / 40.0)
            b0 = a2p + t; b1 = t - a2p; b2 = 0
            a0 = 1 + a2p * t; a1 = a2p * t - 1; a2 = 0
        }
        let nb0 = b0 / a0, nb1 = b1 / a0, nb2 = b2 / a0, na1 = a1 / a0, na2 = a2 / a0
        let w = 2.0 * Double.pi * freq / sr
        let s1 = sin(w), c1 = cos(w), s2 = sin(2 * w), c2 = cos(2 * w)
        let nr = nb0 + nb1 * c1 + nb2 * c2
        let ni = -(nb1 * s1 + nb2 * s2)
        let dr = 1 + na1 * c1 + na2 * c2
        let di = -(na1 * s1 + na2 * s2)
        return 10.0 * log10((nr * nr + ni * ni) / (dr * dr + di * di))
    }

    static func effectivePreampDb(_ s: EqSettings, sampleRate: Double) -> Double {
        if s.bypass { return 0.0 }
        if !s.auto_preamp { return s.preamp_db + (s.activeCorrection?.preamp_db ?? 0.0) }
        let all = s.processingBands
        var maxBoost = 0.0
        for i in 0..<96 {
            let t = Double(i) / 95.0
            let hz = 20.0 * pow(20_000.0 / 20.0, t)
            let mag = all.reduce(0.0) { $0 + magnitudeDb(band: $1, freq: hz, sampleRate: sampleRate) }
            if mag.isFinite && mag > maxBoost { maxBoost = mag }
        }
        return min(max(-maxBoost, -24.0), 0.0)
    }
}
