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
    var knee_db: Double = 0.0
    var mix: Double = 1.0
    var rms_mode: Bool = false
    var sc_hpf_hz: Double = 20.0
    var sc_lpf_hz: Double = 20000.0

    init(
        enabled: Bool = true,
        threshold_db: Double = -18.0,
        ratio: Double = 3.0,
        attack_ms: Double = 5.0,
        release_ms: Double = 120.0,
        makeup_db: Double = 0.0,
        knee_db: Double = 0.0,
        mix: Double = 1.0,
        rms_mode: Bool = false,
        sc_hpf_hz: Double = 20.0,
        sc_lpf_hz: Double = 20000.0
    ) {
        self.enabled = enabled
        self.threshold_db = threshold_db
        self.ratio = ratio
        self.attack_ms = attack_ms
        self.release_ms = release_ms
        self.makeup_db = makeup_db
        self.knee_db = knee_db
        self.mix = mix
        self.rms_mode = rms_mode
        self.sc_hpf_hz = sc_hpf_hz
        self.sc_lpf_hz = sc_lpf_hz
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        threshold_db = try c.decodeIfPresent(Double.self, forKey: .threshold_db) ?? -18.0
        ratio = try c.decodeIfPresent(Double.self, forKey: .ratio) ?? 3.0
        attack_ms = try c.decodeIfPresent(Double.self, forKey: .attack_ms) ?? 5.0
        release_ms = try c.decodeIfPresent(Double.self, forKey: .release_ms) ?? 120.0
        makeup_db = try c.decodeIfPresent(Double.self, forKey: .makeup_db) ?? 0.0
        knee_db = try c.decodeIfPresent(Double.self, forKey: .knee_db) ?? 0.0
        mix = try c.decodeIfPresent(Double.self, forKey: .mix) ?? 1.0
        rms_mode = try c.decodeIfPresent(Bool.self, forKey: .rms_mode) ?? false
        sc_hpf_hz = try c.decodeIfPresent(Double.self, forKey: .sc_hpf_hz) ?? 20.0
        sc_lpf_hz = try c.decodeIfPresent(Double.self, forKey: .sc_lpf_hz) ?? 20000.0
    }
}

struct BassParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var freq: Double = 80.0
    var amount: Double = 0.5
    var harmonics: Double = 0.5
    var character: Double = 0.5
    var floor_hz: Double = 20.0
    var floor_active: Bool = false
    var ceiling_hz: Double = 500.0
    var listen: Bool = false

    init(
        enabled: Bool = true,
        freq: Double = 80.0,
        amount: Double = 0.5,
        harmonics: Double = 0.5,
        character: Double = 0.5,
        floor_hz: Double = 20.0,
        floor_active: Bool = false,
        ceiling_hz: Double = 500.0,
        listen: Bool = false
    ) {
        self.enabled = enabled
        self.freq = freq
        self.amount = amount
        self.harmonics = harmonics
        self.character = character
        self.floor_hz = floor_hz
        self.floor_active = floor_active
        self.ceiling_hz = ceiling_hz
        self.listen = listen
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        freq = try c.decodeIfPresent(Double.self, forKey: .freq) ?? 80.0
        amount = try c.decodeIfPresent(Double.self, forKey: .amount) ?? 0.5
        harmonics = try c.decodeIfPresent(Double.self, forKey: .harmonics) ?? 0.5
        character = try c.decodeIfPresent(Double.self, forKey: .character) ?? 0.5
        floor_hz = try c.decodeIfPresent(Double.self, forKey: .floor_hz) ?? 20.0
        floor_active = try c.decodeIfPresent(Bool.self, forKey: .floor_active) ?? false
        ceiling_hz = try c.decodeIfPresent(Double.self, forKey: .ceiling_hz) ?? 500.0
        listen = try c.decodeIfPresent(Bool.self, forKey: .listen) ?? false
    }
}

struct CrossfeedParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var level_db: Double = -6.0
    var cutoff: Double = 700.0
    var delay_ms: Double = 0.33

    init(enabled: Bool = true, level_db: Double = -6.0, cutoff: Double = 700.0, delay_ms: Double = 0.33) {
        self.enabled = enabled
        self.level_db = level_db
        self.cutoff = cutoff
        self.delay_ms = delay_ms
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        level_db = try c.decodeIfPresent(Double.self, forKey: .level_db) ?? -6.0
        cutoff = try c.decodeIfPresent(Double.self, forKey: .cutoff) ?? 700.0
        delay_ms = try c.decodeIfPresent(Double.self, forKey: .delay_ms) ?? 0.33
    }
}

struct WidenerParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var width: Double = 1.3
    var bass_mono_hz: Double = 0.0

    init(enabled: Bool = true, width: Double = 1.3, bass_mono_hz: Double = 0.0) {
        self.enabled = enabled
        self.width = width
        self.bass_mono_hz = bass_mono_hz
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        width = try c.decodeIfPresent(Double.self, forKey: .width) ?? 1.3
        bass_mono_hz = try c.decodeIfPresent(Double.self, forKey: .bass_mono_hz) ?? 0.0
    }
}

struct ExciterParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var freq: Double = 4500.0
    var amount: Double = 0.35
    var harmonics: Double = 0.5
    var blend: Double = 0.25
    var listen: Bool = false

    init(enabled: Bool = true, freq: Double = 4500.0, amount: Double = 0.35, harmonics: Double = 0.5, blend: Double = 0.25, listen: Bool = false) {
        self.enabled = enabled
        self.freq = freq
        self.amount = amount
        self.harmonics = harmonics
        self.blend = blend
        self.listen = listen
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        freq = try c.decodeIfPresent(Double.self, forKey: .freq) ?? 4500.0
        amount = try c.decodeIfPresent(Double.self, forKey: .amount) ?? 0.35
        harmonics = try c.decodeIfPresent(Double.self, forKey: .harmonics) ?? 0.5
        blend = try c.decodeIfPresent(Double.self, forKey: .blend) ?? 0.25
        listen = try c.decodeIfPresent(Bool.self, forKey: .listen) ?? false
    }
}

struct TubeParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var drive: Double = 0.35
    var mix: Double = 0.5
    var bias: Double = 0.4
    var tone: Double = 1.0

    init(enabled: Bool = true, drive: Double = 0.35, mix: Double = 0.5, bias: Double = 0.4, tone: Double = 1.0) {
        self.enabled = enabled
        self.drive = drive
        self.mix = mix
        self.bias = bias
        self.tone = tone
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        drive = try c.decodeIfPresent(Double.self, forKey: .drive) ?? 0.35
        mix = try c.decodeIfPresent(Double.self, forKey: .mix) ?? 0.5
        bias = try c.decodeIfPresent(Double.self, forKey: .bias) ?? 0.4
        tone = try c.decodeIfPresent(Double.self, forKey: .tone) ?? 1.0
    }
}

struct LoudnessParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var amount: Double = 0.5
    var bass_bias: Double = 0.5
    var treble_bias: Double = 0.5
    var bass_freq: Double = 90.0
    var output_db: Double = 0.0

    init(enabled: Bool = true, amount: Double = 0.5, bass_bias: Double = 0.5, treble_bias: Double = 0.5, bass_freq: Double = 90.0, output_db: Double = 0.0) {
        self.enabled = enabled
        self.amount = amount
        self.bass_bias = bass_bias
        self.treble_bias = treble_bias
        self.bass_freq = bass_freq
        self.output_db = output_db
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        amount = try c.decodeIfPresent(Double.self, forKey: .amount) ?? 0.5
        bass_bias = try c.decodeIfPresent(Double.self, forKey: .bass_bias) ?? 0.5
        treble_bias = try c.decodeIfPresent(Double.self, forKey: .treble_bias) ?? 0.5
        bass_freq = try c.decodeIfPresent(Double.self, forKey: .bass_freq) ?? 90.0
        output_db = try c.decodeIfPresent(Double.self, forKey: .output_db) ?? 0.0
    }
}

struct MagicBoostParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var amount: Double = 0.5
    var clarity: Double = 0.3
    var low_xover: Double = 250.0
    var high_xover: Double = 3500.0

    init(enabled: Bool = true, amount: Double = 0.5, clarity: Double = 0.3, low_xover: Double = 250.0, high_xover: Double = 3500.0) {
        self.enabled = enabled
        self.amount = amount
        self.clarity = clarity
        self.low_xover = low_xover
        self.high_xover = high_xover
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        amount = try c.decodeIfPresent(Double.self, forKey: .amount) ?? 0.5
        clarity = try c.decodeIfPresent(Double.self, forKey: .clarity) ?? 0.3
        low_xover = try c.decodeIfPresent(Double.self, forKey: .low_xover) ?? 250.0
        high_xover = try c.decodeIfPresent(Double.self, forKey: .high_xover) ?? 3500.0
    }
}

struct DeEsserParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var freq: Double = 6500.0
    var threshold_db: Double = -24.0
    var amount: Double = 0.5
    var q: Double = 2.0
    var listen: Bool = false

    init(enabled: Bool = true, freq: Double = 6500.0, threshold_db: Double = -24.0, amount: Double = 0.5, q: Double = 2.0, listen: Bool = false) {
        self.enabled = enabled
        self.freq = freq
        self.threshold_db = threshold_db
        self.amount = amount
        self.q = q
        self.listen = listen
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        freq = try c.decodeIfPresent(Double.self, forKey: .freq) ?? 6500.0
        threshold_db = try c.decodeIfPresent(Double.self, forKey: .threshold_db) ?? -24.0
        amount = try c.decodeIfPresent(Double.self, forKey: .amount) ?? 0.5
        q = try c.decodeIfPresent(Double.self, forKey: .q) ?? 2.0
        listen = try c.decodeIfPresent(Bool.self, forKey: .listen) ?? false
    }
}

struct ReverbParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var room_size: Double = 0.45
    var damping: Double = 0.5
    var width: Double = 0.8
    var mix: Double = 0.2
    var pre_delay_ms: Double = 10.0
    var low_cut_hz: Double = 20.0
    var high_cut_hz: Double = 16000.0

    init(enabled: Bool = true, room_size: Double = 0.45, damping: Double = 0.5, width: Double = 0.8, mix: Double = 0.2, pre_delay_ms: Double = 10.0, low_cut_hz: Double = 20.0, high_cut_hz: Double = 16000.0) {
        self.enabled = enabled
        self.room_size = room_size
        self.damping = damping
        self.width = width
        self.mix = mix
        self.pre_delay_ms = pre_delay_ms
        self.low_cut_hz = low_cut_hz
        self.high_cut_hz = high_cut_hz
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        room_size = try c.decodeIfPresent(Double.self, forKey: .room_size) ?? 0.45
        damping = try c.decodeIfPresent(Double.self, forKey: .damping) ?? 0.5
        width = try c.decodeIfPresent(Double.self, forKey: .width) ?? 0.8
        mix = try c.decodeIfPresent(Double.self, forKey: .mix) ?? 0.2
        pre_delay_ms = try c.decodeIfPresent(Double.self, forKey: .pre_delay_ms) ?? 10.0
        low_cut_hz = try c.decodeIfPresent(Double.self, forKey: .low_cut_hz) ?? 20.0
        high_cut_hz = try c.decodeIfPresent(Double.self, forKey: .high_cut_hz) ?? 16000.0
    }
}

struct AutoGainParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var target_lufs: Double = -18.0
    var max_boost_db: Double = 9.0
    var max_cut_db: Double = 18.0
    var silence_db: Double = -55.0
    var speed: Double = 0.5

    init(enabled: Bool = true, target_lufs: Double = -18.0, max_boost_db: Double = 9.0, max_cut_db: Double = 18.0, silence_db: Double = -55.0, speed: Double = 0.5) {
        self.enabled = enabled
        self.target_lufs = target_lufs
        self.max_boost_db = max_boost_db
        self.max_cut_db = max_cut_db
        self.silence_db = silence_db
        self.speed = speed
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        target_lufs = try c.decodeIfPresent(Double.self, forKey: .target_lufs) ?? -18.0
        max_boost_db = try c.decodeIfPresent(Double.self, forKey: .max_boost_db) ?? 9.0
        max_cut_db = try c.decodeIfPresent(Double.self, forKey: .max_cut_db) ?? 18.0
        silence_db = try c.decodeIfPresent(Double.self, forKey: .silence_db) ?? -55.0
        speed = try c.decodeIfPresent(Double.self, forKey: .speed) ?? 0.5
    }
}

struct StereoUtilParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var mono: Bool = false
    var swap_lr: Bool = false
    var invert_l: Bool = false
    var invert_r: Bool = false
    var delay_l_ms: Double = 0.0
    var delay_r_ms: Double = 0.0
    var balance: Double = 0.0
    var mid_db: Double = 0.0
    var side_db: Double = 0.0

    init(enabled: Bool = true, mono: Bool = false, swap_lr: Bool = false, invert_l: Bool = false, invert_r: Bool = false, delay_l_ms: Double = 0.0, delay_r_ms: Double = 0.0, balance: Double = 0.0, mid_db: Double = 0.0, side_db: Double = 0.0) {
        self.enabled = enabled
        self.mono = mono
        self.swap_lr = swap_lr
        self.invert_l = invert_l
        self.invert_r = invert_r
        self.delay_l_ms = delay_l_ms
        self.delay_r_ms = delay_r_ms
        self.balance = balance
        self.mid_db = mid_db
        self.side_db = side_db
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        mono = try c.decodeIfPresent(Bool.self, forKey: .mono) ?? false
        swap_lr = try c.decodeIfPresent(Bool.self, forKey: .swap_lr) ?? false
        invert_l = try c.decodeIfPresent(Bool.self, forKey: .invert_l) ?? false
        invert_r = try c.decodeIfPresent(Bool.self, forKey: .invert_r) ?? false
        delay_l_ms = try c.decodeIfPresent(Double.self, forKey: .delay_l_ms) ?? 0.0
        delay_r_ms = try c.decodeIfPresent(Double.self, forKey: .delay_r_ms) ?? 0.0
        balance = try c.decodeIfPresent(Double.self, forKey: .balance) ?? 0.0
        mid_db = try c.decodeIfPresent(Double.self, forKey: .mid_db) ?? 0.0
        side_db = try c.decodeIfPresent(Double.self, forKey: .side_db) ?? 0.0
    }
}

struct ConvolverParams: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var ir_path: String = ""
    var mix: Double = 1.0
    var gain_db: Double = 0.0

    init(enabled: Bool = true, ir_path: String = "", mix: Double = 1.0, gain_db: Double = 0.0) {
        self.enabled = enabled
        self.ir_path = ir_path
        self.mix = mix
        self.gain_db = gain_db
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        ir_path = try c.decodeIfPresent(String.self, forKey: .ir_path) ?? ""
        mix = try c.decodeIfPresent(Double.self, forKey: .mix) ?? 1.0
        gain_db = try c.decodeIfPresent(Double.self, forKey: .gain_db) ?? 0.0
    }
}

struct AuParamValue: Codable, Equatable, Sendable {
    var id: UInt32 = 0
    var name: String = ""
    var min: Double = 0.0
    var max: Double = 1.0
    var value: Double = 0.0

    init(id: UInt32 = 0, name: String = "", min: Double = 0.0, max: Double = 1.0, value: Double = 0.0) {
        self.id = id
        self.name = name
        self.min = min
        self.max = max
        self.value = value
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decodeIfPresent(UInt32.self, forKey: .id) ?? 0
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        min = try c.decodeIfPresent(Double.self, forKey: .min) ?? 0.0
        max = try c.decodeIfPresent(Double.self, forKey: .max) ?? 1.0
        value = try c.decodeIfPresent(Double.self, forKey: .value) ?? 0.0
    }
}

struct AuSpec: Codable, Equatable, Sendable {
    var enabled: Bool = true
    var name: String = ""
    var subtype: String = ""
    var manufacturer: String = ""
    var params: [AuParamValue] = []

    init(enabled: Bool = true, name: String = "", subtype: String = "", manufacturer: String = "", params: [AuParamValue] = []) {
        self.enabled = enabled
        self.name = name
        self.subtype = subtype
        self.manufacturer = manufacturer
        self.params = params
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        subtype = try c.decodeIfPresent(String.self, forKey: .subtype) ?? ""
        manufacturer = try c.decodeIfPresent(String.self, forKey: .manufacturer) ?? ""
        params = try c.decodeIfPresent([AuParamValue].self, forKey: .params) ?? []
    }
}

struct AuItem: Codable, Identifiable, Equatable, Sendable {
    var id: String { "\(subtype)/\(manufacturer)" }
    var name: String
    var subtype: String
    var manufacturer: String
}

enum EffectSpec: Codable, Equatable, Identifiable, Sendable {
    case AudioUnit(AuSpec)
    case Compressor(CompressorParams)
    case BassEnhancer(BassParams)
    case Crossfeed(CrossfeedParams)
    case Widener(WidenerParams)
    case Exciter(ExciterParams)
    case Tube(TubeParams)
    case Loudness(LoudnessParams)
    case MagicBoost(MagicBoostParams)
    case DeEsser(DeEsserParams)
    case Reverb(ReverbParams)
    case AutoGain(AutoGainParams)
    case StereoUtil(StereoUtilParams)
    case Convolver(ConvolverParams)

    var id: String {
        switch self {
        case .AudioUnit(let a): return "au-\(a.subtype)-\(a.manufacturer)"
        case .Compressor: return "comp"
        case .BassEnhancer: return "bass"
        case .Crossfeed: return "crossfeed"
        case .Widener: return "widener"
        case .Exciter: return "exciter"
        case .Tube: return "tube"
        case .Loudness: return "loudness"
        case .MagicBoost: return "magicboost"
        case .DeEsser: return "deesser"
        case .Reverb: return "reverb"
        case .AutoGain: return "autogain"
        case .StereoUtil: return "stereoutil"
        case .Convolver: return "convolver"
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
            case .Exciter(let e): return e.enabled
            case .Tube(let t): return t.enabled
            case .Loudness(let l): return l.enabled
            case .MagicBoost(let m): return m.enabled
            case .DeEsser(let d): return d.enabled
            case .Reverb(let r): return r.enabled
            case .AutoGain(let a): return a.enabled
            case .StereoUtil(let u): return u.enabled
            case .Convolver(let v): return v.enabled
            }
        }
        set {
            switch self {
            case .AudioUnit(var a): a.enabled = newValue; self = .AudioUnit(a)
            case .Compressor(var c): c.enabled = newValue; self = .Compressor(c)
            case .BassEnhancer(var b): b.enabled = newValue; self = .BassEnhancer(b)
            case .Crossfeed(var c): c.enabled = newValue; self = .Crossfeed(c)
            case .Widener(var w): w.enabled = newValue; self = .Widener(w)
            case .Exciter(var e): e.enabled = newValue; self = .Exciter(e)
            case .Tube(var t): t.enabled = newValue; self = .Tube(t)
            case .Loudness(var l): l.enabled = newValue; self = .Loudness(l)
            case .MagicBoost(var m): m.enabled = newValue; self = .MagicBoost(m)
            case .DeEsser(var d): d.enabled = newValue; self = .DeEsser(d)
            case .Reverb(var r): r.enabled = newValue; self = .Reverb(r)
            case .AutoGain(var a): a.enabled = newValue; self = .AutoGain(a)
            case .StereoUtil(var u): u.enabled = newValue; self = .StereoUtil(u)
            case .Convolver(var v): v.enabled = newValue; self = .Convolver(v)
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
        case "Exciter": self = .Exciter(try ExciterParams(from: decoder))
        case "Tube": self = .Tube(try TubeParams(from: decoder))
        case "Loudness": self = .Loudness(try LoudnessParams(from: decoder))
        case "MagicBoost": self = .MagicBoost(try MagicBoostParams(from: decoder))
        case "DeEsser": self = .DeEsser(try DeEsserParams(from: decoder))
        case "Reverb": self = .Reverb(try ReverbParams(from: decoder))
        case "AutoGain": self = .AutoGain(try AutoGainParams(from: decoder))
        case "StereoUtil": self = .StereoUtil(try StereoUtilParams(from: decoder))
        case "Convolver": self = .Convolver(try ConvolverParams(from: decoder))
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown effect kind \(kind)")
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .AudioUnit(let p):
            try c.encode("AudioUnit", forKey: .kind)
            try p.encode(to: encoder)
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
        case .DeEsser(let p):
            try c.encode("DeEsser", forKey: .kind)
            try p.encode(to: encoder)
        case .Reverb(let p):
            try c.encode("Reverb", forKey: .kind)
            try p.encode(to: encoder)
        case .AutoGain(let p):
            try c.encode("AutoGain", forKey: .kind)
            try p.encode(to: encoder)
        case .StereoUtil(let p):
            try c.encode("StereoUtil", forKey: .kind)
            try p.encode(to: encoder)
        case .Convolver(let p):
            try c.encode("Convolver", forKey: .kind)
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
    var eq_bypass: Bool = false
    var effects_bypass: Bool = false
    var effects: [EffectSpec] = []
    var solo_band: Int? = nil

    enum CodingKeys: String, CodingKey {
        case bands, correction, preamp_db, auto_preamp, balance, limiter_ceiling_db, graphic_compensation, bypass, eq_bypass, effects_bypass, effects, solo_band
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
        eq_bypass = try c.decodeIfPresent(Bool.self, forKey: .eq_bypass) ?? false
        effects_bypass = try c.decodeIfPresent(Bool.self, forKey: .effects_bypass) ?? false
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

struct LoudnessReading: Codable, Sendable, Equatable {
    var momentary_lufs: Float = -120.0
    var short_term_lufs: Float = -120.0
    var integrated_lufs: Float = -120.0
    var true_peak_l_dbtp: Float = -120.0
    var true_peak_r_dbtp: Float = -120.0
}

enum AppSoundTrigger: String, Codable, Sendable {
    case playing, frontmost
}

struct AppSound: Codable, Sendable, Equatable, Identifiable {
    var id: String { bundle_id }
    var bundle_id: String
    var preset: String? = nil
    var fx_preset: String? = nil
    var trigger: AppSoundTrigger = .playing
}

struct Status: Codable, Sendable {
    var output_uid: String = ""
    var output_name: String = ""
    var active_preset: String = ""
    var eq_preset: String? = nil
    var fx_preset: String? = nil
    var sample_rate: Double = 48000.0
    var in_rms: Double? = nil
    var out_rms: Double? = nil
    var in_l_rms: Double? = nil
    var in_r_rms: Double? = nil
    var out_l_rms: Double = 0.0
    var out_r_rms: Double = 0.0
    var in_l_peak: Double? = nil
    var in_r_peak: Double? = nil
    var out_l_peak: Double = 0.0
    var out_r_peak: Double = 0.0
    var spectrum: [Float] = []
    var spectrum_pre: [Float]? = nil
    var loudness: LoudnessReading? = nil
    var master_volume_db: Double? = nil
    var hw_volume: Bool? = nil
    var active_app_sound: String? = nil
    var rev: UInt64? = nil
    var hold: Bool? = nil
    var compare: String? = nil
    var compare_trim_db: Double? = nil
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
    var fx_preset_edited: Bool?
    var event: String
    var rev: UInt64
    var settings: EqSettings
    var live: EqSettings?
    var active_preset: String
    var eq_preset: String?
    var fx_preset: String?
    var hold: Bool
    var compare: String?
    var compare_trim_db: Double?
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
    var master_volume_db: Double?
    var hw_volume: Bool?
    var active_app_sound: String?
    var app_sounds: [AppSound]?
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
    var irs: [String]?
    var audio_units: [AuItem]?
    var exported_text: String?
    var ir_name: String?
    var backup_summary: String?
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
        if s.eq_bypass { return s.activeCorrection?.effectivePreampDb ?? 0.0 }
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
