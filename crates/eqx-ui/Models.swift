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

enum BandRole: String, Codable, CaseIterable, Sendable {
    case none = "", bass, mid, treble
}

struct BandParams: Codable, Equatable, Identifiable, Sendable {
    var id: UUID = UUID()
    var kind: FilterType
    var freq: Double
    var gain_db: Double
    var q: Double
    var enabled: Bool
    var channel: ChannelMode
    var role: BandRole = .none

    enum CodingKeys: String, CodingKey {
        case kind, freq, gain_db, q, enabled, channel, role
    }

    init(kind: FilterType = .Peak, freq: Double = 1000, gain_db: Double = 0, q: Double = 1.0, enabled: Bool = true, channel: ChannelMode = .Stereo, role: BandRole = .none) {
        self.kind = kind
        self.freq = freq
        self.gain_db = gain_db
        self.q = q
        self.enabled = enabled
        self.channel = channel
        self.role = role
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(kind, forKey: .kind)
        try c.encode(freq, forKey: .freq)
        try c.encode(gain_db, forKey: .gain_db)
        try c.encode(q, forKey: .q)
        try c.encode(enabled, forKey: .enabled)
        try c.encode(channel, forKey: .channel)
        if role != .none { try c.encode(role, forKey: .role) }
    }

    mutating func setKind(_ k: FilterType) {
        if k != kind { role = .none }
        kind = k
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(FilterType.self, forKey: .kind)
        freq = try c.decode(Double.self, forKey: .freq)
        gain_db = try c.decode(Double.self, forKey: .gain_db)
        q = try c.decode(Double.self, forKey: .q)
        enabled = try c.decode(Bool.self, forKey: .enabled)
        channel = (try? c.decode(ChannelMode.self, forKey: .channel)) ?? .Stereo
        role = (try? c.decode(String.self, forKey: .role)).flatMap(BandRole.init(rawValue:)) ?? .none
    }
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
    case Compressor(CompressorParams)
    case BassEnhancer(BassParams)
    case Crossfeed(CrossfeedParams)
    case Widener(WidenerParams)
    case Exciter(ExciterParams)
    case Tube(TubeParams)
    case Loudness(LoudnessParams)
    case MagicBoost(MagicBoostParams)

    var id: String {
        switch self {
        case .Compressor: return "comp"
        case .BassEnhancer: return "bass"
        case .Crossfeed: return "crossfeed"
        case .Widener: return "widener"
        case .Exciter: return "exciter"
        case .Tube: return "tube"
        case .Loudness: return "loudness"
        case .MagicBoost: return "magicboost"
        }
    }

    var isEnabled: Bool {
        get {
            switch self {
            case .Compressor(let c): return c.enabled
            case .BassEnhancer(let b): return b.enabled
            case .Crossfeed(let c): return c.enabled
            case .Widener(let w): return w.enabled
            case .Exciter(let e): return e.enabled
            case .Tube(let t): return t.enabled
            case .Loudness(let l): return l.enabled
            case .MagicBoost(let m): return m.enabled
            }
        }
        set {
            switch self {
            case .Compressor(var c): c.enabled = newValue; self = .Compressor(c)
            case .BassEnhancer(var b): b.enabled = newValue; self = .BassEnhancer(b)
            case .Crossfeed(var c): c.enabled = newValue; self = .Crossfeed(c)
            case .Widener(var w): w.enabled = newValue; self = .Widener(w)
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
        case "Compressor": self = .Compressor(try CompressorParams(from: decoder))
        case "BassEnhancer": self = .BassEnhancer(try BassParams(from: decoder))
        case "Crossfeed": self = .Crossfeed(try CrossfeedParams(from: decoder))
        case "Widener": self = .Widener(try WidenerParams(from: decoder))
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

private struct LenientEffect: Decodable {
    let value: EffectSpec?
    init(from decoder: Decoder) throws { value = try? EffectSpec(from: decoder) }
}

struct Correction: Codable, Equatable, Sendable {
    var name: String = ""
    var enabled: Bool = true
    var preamp_db: Double = 0.0
    var bands: [BandParams] = []
    var source: String = ""
    var path: String = ""
    var strength: Double = 100.0
    var bass_db: Double = 0.0
    var tilt_db: Double = 0.0
    var keep_bass: Bool = false

    enum CodingKeys: String, CodingKey { case name, enabled, preamp_db, bands, source, path, strength, bass_db, tilt_db, keep_bass }

    init(name: String = "", enabled: Bool = true, preamp_db: Double = 0.0, bands: [BandParams] = [], source: String = "", path: String = "",
         strength: Double = 100.0, bass_db: Double = 0.0, tilt_db: Double = 0.0, keep_bass: Bool = false) {
        self.name = name
        self.enabled = enabled
        self.preamp_db = preamp_db
        self.bands = bands
        self.source = source
        self.path = path
        self.strength = strength
        self.bass_db = bass_db
        self.tilt_db = tilt_db
        self.keep_bass = keep_bass
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(enabled, forKey: .enabled)
        try c.encode(preamp_db, forKey: .preamp_db)
        try c.encode(bands, forKey: .bands)
        if !source.isEmpty { try c.encode(source, forKey: .source) }
        if !path.isEmpty { try c.encode(path, forKey: .path) }
        if strength != 100.0 { try c.encode(strength, forKey: .strength) }
        if bass_db != 0.0 { try c.encode(bass_db, forKey: .bass_db) }
        if tilt_db != 0.0 { try c.encode(tilt_db, forKey: .tilt_db) }
        if keep_bass { try c.encode(keep_bass, forKey: .keep_bass) }
    }

    /// Older corrections have no path; match those by name only when the name is unambiguous among the hits.
    func matches(_ hit: AutoEqHit, among hits: [AutoEqHit]) -> Bool {
        if !path.isEmpty { return path == hit.path }
        return name == hit.name && hits.filter { $0.name == hit.name }.count == 1
    }

    static let strengthRange: ClosedRange<Double> = 0...100
    static let bassRange: ClosedRange<Double> = -6...12
    static let tiltRange: ClosedRange<Double> = -6...6

    var isAdjusted: Bool {
        strength != 100.0 || bass_db != 0.0 || tilt_db != 0.0 || keep_bass
    }

    private static func hasGain(_ kind: FilterType) -> Bool {
        switch kind {
        case .Peak, .LowShelf, .HighShelf, .TiltShelf: return true
        default: return false
        }
    }

    /// The bands after Strength, Keep Bass, Bass and Tilt adjustments, matching eqx-dsp.
    var effectiveBands: [BandParams] {
        let scale = min(max(strength / 100.0, 0.0), 1.0)
        var out = bands.map { b -> BandParams in
            var e = b
            let low = b.kind == .LowShelf || (b.freq < 250.0 && b.kind != .HighShelf && b.kind != .LowPass)
            let k = (keep_bass && low) ? 0.0 : scale
            if Self.hasGain(b.kind) {
                e.gain_db *= k
            } else if k == 0.0 {
                e.enabled = false
            }
            return e
        }
        if bass_db != 0.0 {
            out.append(BandParams(kind: .LowShelf, freq: 105.0, gain_db: bass_db, q: 0.7))
        }
        if tilt_db != 0.0 {
            out.append(BandParams(kind: .TiltShelf, freq: 1000.0, gain_db: 2.0 * tilt_db, q: 0.7))
        }
        return out
    }

    /// Preamp compensated for Strength, Bass and Tilt, matching eqx-dsp.
    var effectivePreampDb: Double {
        let scale = min(max(strength / 100.0, 0.0), 1.0)
        let lowEnd = max(bass_db, 0.0) + max(-tilt_db, 0.0)
        let highEnd = max(tilt_db, 0.0)
        return preamp_db * scale - max(lowEnd, highEnd)
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = (try? c.decode(String.self, forKey: .name)) ?? ""
        enabled = (try? c.decode(Bool.self, forKey: .enabled)) ?? true
        preamp_db = (try? c.decode(Double.self, forKey: .preamp_db)) ?? 0.0
        bands = (try? c.decode([BandParams].self, forKey: .bands)) ?? []
        source = (try? c.decode(String.self, forKey: .source)) ?? ""
        path = (try? c.decode(String.self, forKey: .path)) ?? ""
        strength = (try? c.decode(Double.self, forKey: .strength)) ?? 100.0
        bass_db = (try? c.decode(Double.self, forKey: .bass_db)) ?? 0.0
        tilt_db = (try? c.decode(Double.self, forKey: .tilt_db)) ?? 0.0
        keep_bass = (try? c.decode(Bool.self, forKey: .keep_bass)) ?? false
    }
}

struct EqSettings: Codable, Equatable, Sendable {
    var bands: [BandParams] = []
    var correction: Correction? = nil
    var preamp_db: Double = 0.0
    var auto_preamp: Bool = false
    var balance: Double = 0.0
    var limiter_ceiling_db: Double = -0.3
    var graphic_compensation: Bool = true
    var bypass: Bool = false
    var effects: [EffectSpec] = []
    var solo_band: Int? = nil

    enum CodingKeys: String, CodingKey {
        case bands, correction, preamp_db, auto_preamp, balance, limiter_ceiling_db, graphic_compensation, bypass, effects, solo_band
    }

    var activeCorrection: Correction? { correction.flatMap { $0.enabled ? $0 : nil } }

    var processingBands: [BandParams] { (activeCorrection?.effectiveBands ?? []) + bands }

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
        graphic_compensation = (try? c.decode(Bool.self, forKey: .graphic_compensation)) ?? true
        bypass = (try? c.decode(Bool.self, forKey: .bypass)) ?? false
        effects = ((try? c.decode([LenientEffect].self, forKey: .effects)) ?? []).compactMap(\.value)
        solo_band = try? c.decodeIfPresent(Int.self, forKey: .solo_band)
    }
}

enum EngineState: String, Codable, Sendable {
    case running, starting, idle, no_permission, error
}

struct EngineHealth: Codable, Equatable, Sendable {
    var state: EngineState = .idle
    var message: String? = nil

    init(state: EngineState = .idle, message: String? = nil) {
        self.state = state
        self.message = message
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        state = (try? c.decode(String.self, forKey: .state)).flatMap(EngineState.init(rawValue:)) ?? .idle
        message = try? c.decodeIfPresent(String.self, forKey: .message)
    }
}

struct CallApp: Codable, Equatable, Sendable {
    var key: String
    var name: String
}

struct StatusNotice: Equatable, Identifiable, Sendable {
    enum Kind: Sendable { case problem, quiet }
    enum Action: Sendable { case openPrivacySettings, startDaemon, restartDaemon }

    var id: String
    var kind: Kind
    var title: String
    var detail: String? = nil
    var action: Action? = nil

    var actionTitle: String? {
        switch action {
        case .openPrivacySettings: return "Open System Settings"
        case .startDaemon: return "Start eqx"
        case .restartDaemon: return "Restart"
        case nil: return nil
        }
    }

    static func callsNote(_ calls: [CallApp]) -> String? {
        let names = calls.map { $0.name.isEmpty ? $0.key : $0.name }
        guard let last = names.last else { return nil }
        if names.count == 1 { return "\(last) is in a call, playing unprocessed" }
        return "\(names.dropLast().joined(separator: ", ")) and \(last) are in calls, playing unprocessed"
    }

    /// Problems first; a missing engine report counts as idle.
    static func all(connected: Bool, engine: EngineHealth, deviceBypass: Bool, calls: [CallApp], versionSkew: Bool = false) -> [StatusNotice] {
        guard connected else {
            return [StatusNotice(id: "offline", kind: .problem, title: "eqx isn't running", detail: "EQ and effects are not being applied.", action: .startDaemon)]
        }
        var out: [StatusNotice] = []
        if versionSkew {
            out.append(StatusNotice(id: "updated", kind: .problem, title: "eqx was updated. Restart eqx to finish.", action: .restartDaemon))
        }
        switch engine.state {
        case .no_permission:
            out.append(StatusNotice(id: "permission", kind: .problem, title: "eqx can't hear system audio",
                                    detail: engine.message ?? "Allow eqx in System Settings › Privacy & Security › Screen & System Audio Recording",
                                    action: .openPrivacySettings))
        case .error:
            out.append(StatusNotice(id: "error", kind: .problem, title: "Audio engine stopped", detail: engine.message))
        case .starting:
            out.append(StatusNotice(id: "starting", kind: .quiet, title: "Starting audio"))
        case .idle:
            out.append(StatusNotice(id: "idle", kind: .quiet, title: "Not processing audio right now"))
        case .running:
            break
        }
        if deviceBypass {
            out.append(StatusNotice(id: "output-off", kind: .quiet, title: "Off for this output", detail: "Turn on Process this output in Headphones & Outputs."))
        }
        if let note = callsNote(calls) {
            out.append(StatusNotice(id: "calls", kind: .quiet, title: note))
        }
        return out
    }
}

struct Status: Codable, Sendable {
    var output_uid: String = ""
    var output_name: String = ""
    var active_preset: String = ""
    var eq_preset: String? = nil
    var fx_preset: String? = nil
    var sample_rate: Double = 48000.0
    var out_l_rms: Double = 0.0
    var out_r_rms: Double = 0.0
    var out_l_peak: Double = 0.0
    var out_r_peak: Double = 0.0
    var spectrum: [Float] = []
    var rev: UInt64? = nil
    var hold: Bool? = nil
    var compare: String? = nil
    var engine: EngineHealth? = nil
    var calls_bypass: Bool? = nil
    var calls: [CallApp]? = nil
    var device_bypass: Bool? = nil
    var graphic_compensated: Bool? = nil
    var graphic_gains: [Double]? = nil
    /// Missing from daemons older than EQ types.
    var proto: UInt32? = nil
    var eq_type: String? = nil
    /// Only in status replies and the first subscription frame.
    var eq_slots: EqSlots? = nil
    var eq_preamps: EqPreamps? = nil
}

struct StateEvent: Decodable, Sendable {
    var eq_preset_info: [String: EqPresetInfo]?
    var eq_preset_edited: Bool?
    var event: String
    var rev: UInt64
    var settings: EqSettings
    var live: EqSettings?
    var active_preset: String
    var eq_preset: String?
    var fx_preset: String?
    var hold: Bool
    var compare: String?
    var match_loudness: Bool
    var stored_slots: [String]
    var presets: [String]?
    var eq_presets: [String]?
    var fx_presets: [String]?
    var eq_menubar_presets: [String]?
    var fx_menubar_presets: [String]?
    var eq_user_order: [String]?
    var fx_user_order: [String]?
    var corrections: [String: Correction]?
    var library: [String: Correction]?
    var device_profiles: [String: String]?
    var device_fx_profiles: [String: String]?
    var app_volumes: [String: Double]?
    var engine: EngineHealth?
    var calls_bypass: Bool?
    var calls: [CallApp]?
    var device_bypass: Bool?
    var device_off: [String]?
    var fallback_preset: String?
    var fallback_fx_preset: String?
    var graphic_compensated: Bool?
    var graphic_gains: [Double]?
    var proto: UInt32?
    var eq_type: String?
    var eq_slots: EqSlots?
    var eq_preamps: EqPreamps?
}

/// The EQ types. Each keeps its own bands in a slot; only the active one plays.
enum EqType: String, CaseIterable, Sendable {
    case simple, graphic10, graphic15, graphic31, parametric

    static let pickerOrder: [EqType] = [.simple, .graphic10, .graphic15, .graphic31, .parametric]

    var label: String {
        switch self {
        case .simple: return "Simple"
        case .graphic10: return "Graphic 10"
        case .graphic15: return "Graphic 15"
        case .graphic31: return "Graphic 31"
        case .parametric: return "Parametric"
        }
    }

    var pickerDescription: String {
        switch self {
        case .simple: return "Bass, mids and treble"
        case .graphic10, .graphic15, .graphic31: return "Fixed sliders"
        case .parametric: return "Free bands"
        }
    }

    var graphicCount: Int? {
        switch self {
        case .graphic10: return 10
        case .graphic15: return 15
        case .graphic31: return 31
        default: return nil
        }
    }

    static func graphic(_ count: Int) -> EqType? {
        switch count {
        case 10: return .graphic10
        case 15: return .graphic15
        case 31: return .graphic31
        default: return nil
        }
    }

    /// The standard centres and Q of a graphic type, as in eqx-dsp's graphic.rs.
    var graphicSet: (freqs: [Double], q: Double)? {
        switch self {
        case .graphic10: return ([31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000], 1.41)
        case .graphic15: return ([25, 40, 63, 100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300, 10000, 16000], 2.15)
        case .graphic31:
            return ([20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000, 20000], 4.32)
        default: return nil
        }
    }

    var soundMode: SoundMode {
        switch self {
        case .simple: return .simple
        case .parametric: return .parametric
        default: return .graphic
        }
    }
}

struct EqSlots: Codable, Equatable, Sendable {
    var simple: [BandParams] = []
    var graphic10: [BandParams] = []
    var graphic15: [BandParams] = []
    var graphic31: [BandParams] = []
    var parametric: [BandParams] = []

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        simple = try c.decodeIfPresent([BandParams].self, forKey: .simple) ?? []
        graphic10 = try c.decodeIfPresent([BandParams].self, forKey: .graphic10) ?? []
        graphic15 = try c.decodeIfPresent([BandParams].self, forKey: .graphic15) ?? []
        graphic31 = try c.decodeIfPresent([BandParams].self, forKey: .graphic31) ?? []
        parametric = try c.decodeIfPresent([BandParams].self, forKey: .parametric) ?? []
    }

    subscript(t: EqType) -> [BandParams] {
        get {
            switch t {
            case .simple: return simple
            case .graphic10: return graphic10
            case .graphic15: return graphic15
            case .graphic31: return graphic31
            case .parametric: return parametric
            }
        }
        set {
            switch t {
            case .simple: simple = newValue
            case .graphic10: graphic10 = newValue
            case .graphic15: graphic15 = newValue
            case .graphic31: graphic31 = newValue
            case .parametric: parametric = newValue
            }
        }
    }
}

enum PresetKind: String, Codable, CaseIterable, Sendable {
    case eq, fx
}

struct PreampSlot: Codable, Equatable, Sendable {
    var preamp_db: Double = 0.0
    var auto_preamp: Bool = false

    init(preamp_db: Double = 0.0, auto_preamp: Bool = false) {
        self.preamp_db = preamp_db
        self.auto_preamp = auto_preamp
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        preamp_db = (try? c.decode(Double.self, forKey: .preamp_db)) ?? 0.0
        auto_preamp = (try? c.decode(Bool.self, forKey: .auto_preamp)) ?? false
    }
}

struct EqPreamps: Codable, Equatable, Sendable {
    var simple = PreampSlot()
    var graphic10 = PreampSlot()
    var graphic15 = PreampSlot()
    var graphic31 = PreampSlot()
    var parametric = PreampSlot()

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        simple = try c.decodeIfPresent(PreampSlot.self, forKey: .simple) ?? PreampSlot()
        graphic10 = try c.decodeIfPresent(PreampSlot.self, forKey: .graphic10) ?? PreampSlot()
        graphic15 = try c.decodeIfPresent(PreampSlot.self, forKey: .graphic15) ?? PreampSlot()
        graphic31 = try c.decodeIfPresent(PreampSlot.self, forKey: .graphic31) ?? PreampSlot()
        parametric = try c.decodeIfPresent(PreampSlot.self, forKey: .parametric) ?? PreampSlot()
    }

    subscript(t: EqType) -> PreampSlot {
        get {
            switch t {
            case .simple: return simple
            case .graphic10: return graphic10
            case .graphic15: return graphic15
            case .graphic31: return graphic31
            case .parametric: return parametric
            }
        }
        set {
            switch t {
            case .simple: simple = newValue
            case .graphic10: graphic10 = newValue
            case .graphic15: graphic15 = newValue
            case .graphic31: graphic31 = newValue
            case .parametric: parametric = newValue
            }
        }
    }
}

/// An undo step: the settings with the EQ type, every type's bands/preamps, and active preset names.
struct EqSnapshot: Equatable, Sendable {
    var settings: EqSettings
    var eqType: EqType
    var eqSlots: EqSlots
    var eqPreamps: EqPreamps
    var eqPreset: String?
    var fxPreset: String?
    var eqMenubarPresets: [String] = []
    var fxMenubarPresets: [String] = []
    var eqUserOrder: [String] = []
    var fxUserOrder: [String] = []
    var label: String = ""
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

struct AutoEqHit: Codable, Identifiable, Equatable, Sendable {
    var id: String { path }
    var name: String
    var source: String
    var path: String
}

struct EqPresetInfo: Codable, Sendable {
    var builtin: Bool
    var eq_type: String?
    var description: String?
}

struct Response: Codable, Sendable {
    var eq_preset_info: [String: EqPresetInfo]?
    var ok: Bool
    var error: String?
    var settings: EqSettings?
    var presets: [String]?
    var eq_presets: [String]?
    var fx_presets: [String]?
    var eq_menubar_presets: [String]?
    var fx_menubar_presets: [String]?
    var eq_user_order: [String]?
    var fx_user_order: [String]?
    var status: Status?
    var apps: [AppInfo]?
    var outputs: [OutputItem]?
    var device_profiles: [String: String]?
    var device_fx_profiles: [String: String]?
    var autoeq_hits: [AutoEqHit]?
    var corrections: [String: Correction]?
    var library: [String: Correction]?
    var login: Bool?
    var rev: UInt64?
    var code: String?
    var device_off: [String]?
    var fallback_preset: String?
    var fallback_fx_preset: String?
    var calls_bypass: Bool?
    var calls: [CallApp]?
    var warnings: [String]?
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
        if !s.auto_preamp { return s.preamp_db + (s.activeCorrection?.effectivePreampDb ?? 0.0) }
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
