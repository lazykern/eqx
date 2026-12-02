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

struct EffectPreset: Identifiable {
    let id: String
    let name: String
    let note: String
    let apply: (EffectSpec) -> EffectSpec
    let matches: (EffectSpec) -> Bool
}

private func makePreset(id: String, name: String, note: String, _ target: EffectSpec) -> EffectPreset {
    EffectPreset(
        id: id,
        name: name,
        note: note,
        apply: { current in
            var next = target
            next.isEnabled = current.isEnabled
            return next
        },
        matches: { current in
            var lhs = current
            var rhs = target
            lhs.isEnabled = true
            rhs.isEnabled = true
            return lhs == rhs
        }
    )
}

private func makeConvolverPreset(id: String, name: String, note: String, mix: Double, gainDb: Double) -> EffectPreset {
    EffectPreset(
        id: id,
        name: name,
        note: note,
        apply: { current in
            guard case .Convolver(var c) = current else { return current }
            c.mix = mix
            c.gain_db = gainDb
            return .Convolver(c)
        },
        matches: { current in
            guard case .Convolver(let c) = current else { return false }
            return abs(c.mix - mix) < 1e-4 && abs(c.gain_db - gainDb) < 1e-4
        }
    )
}

extension EffectKind {
    var presets: [EffectPreset] {
        switch self {
        case .compressor:
            return [
                makePreset(
                    id: "comp_mastering",
                    name: "Mastering Bus Glue",
                    note: "30 ms attack, 100 Hz SC HPF, 1-2 dB glue",
                    .Compressor(CompressorParams(threshold_db: -14.0, ratio: 1.5, attack_ms: 30.0, release_ms: 200.0, makeup_db: 0.8, knee_db: 6.0, mix: 1.0, rms_mode: true, sc_hpf_hz: 100.0, sc_lpf_hz: 20000.0))
                ),
                makePreset(
                    id: "comp_opto",
                    name: "Opto Smooth Leveler",
                    note: "LA-2A style slow RMS leveling",
                    .Compressor(CompressorParams(threshold_db: -22.0, ratio: 2.5, attack_ms: 12.0, release_ms: 350.0, makeup_db: 2.5, knee_db: 10.0, mix: 1.0, rms_mode: true, sc_hpf_hz: 60.0, sc_lpf_hz: 20000.0))
                ),
                makePreset(
                    id: "comp_vocal",
                    name: "Vocal & Podcast Bus",
                    note: "100 Hz–12 kHz SC filter, steady voice",
                    .Compressor(CompressorParams(threshold_db: -24.0, ratio: 3.0, attack_ms: 20.0, release_ms: 120.0, makeup_db: 3.5, knee_db: 6.0, mix: 1.0, rms_mode: true, sc_hpf_hz: 100.0, sc_lpf_hz: 12000.0))
                ),
                makePreset(
                    id: "comp_night",
                    name: "Late-Night Cinema",
                    note: "Lift whispers, tame sudden peaks",
                    .Compressor(CompressorParams(threshold_db: -32.0, ratio: 5.0, attack_ms: 2.0, release_ms: 250.0, makeup_db: 7.0, knee_db: 8.0, mix: 1.0, rms_mode: false, sc_hpf_hz: 60.0, sc_lpf_hz: 20000.0))
                ),
                makePreset(
                    id: "comp_parallel",
                    name: "Parallel NY Punch",
                    note: "35% wet parallel transient energy",
                    .Compressor(CompressorParams(threshold_db: -28.0, ratio: 8.0, attack_ms: 1.0, release_ms: 80.0, makeup_db: 3.0, knee_db: 0.0, mix: 0.35, rms_mode: false, sc_hpf_hz: 90.0, sc_lpf_hz: 20000.0))
                ),
                makePreset(
                    id: "comp_limiter",
                    name: "Transparent Peak Catcher",
                    note: "Fast 0.2 ms peak protection",
                    .Compressor(CompressorParams(threshold_db: -6.0, ratio: 16.0, attack_ms: 0.2, release_ms: 50.0, makeup_db: 0.0, knee_db: 0.0, mix: 1.0, rms_mode: false, sc_hpf_hz: 20.0, sc_lpf_hz: 20000.0))
                ),
            ]
        case .bass:
            return [
                makePreset(
                    id: "bass_openback",
                    name: "Open-Back Sub Weight",
                    note: "Warm low-end below 70 Hz, clean mids",
                    .BassEnhancer(BassParams(freq: 70.0, amount: 0.40, harmonics: 0.35, character: 0.25, floor_hz: 20.0, floor_active: false, ceiling_hz: 320.0))
                ),
                makePreset(
                    id: "bass_tight",
                    name: "Tight Studio Punch",
                    note: "Controlled 28 Hz sub-cut & transient snap",
                    .BassEnhancer(BassParams(freq: 65.0, amount: 0.55, harmonics: 0.50, character: 0.78, floor_hz: 28.0, floor_active: true, ceiling_hz: 360.0))
                ),
                makePreset(
                    id: "bass_warm_analog",
                    name: "Analog Harmonic Body",
                    note: "Rich 2nd-order warmth for thin mixes",
                    .BassEnhancer(BassParams(freq: 90.0, amount: 0.45, harmonics: 0.55, character: 0.20, floor_hz: 25.0, floor_active: true, ceiling_hz: 450.0))
                ),
                makePreset(
                    id: "bass_laptop",
                    name: "Laptop / Small Speaker",
                    note: "Psychoacoustic upper-bass, 75 Hz floor",
                    .BassEnhancer(BassParams(freq: 120.0, amount: 0.60, harmonics: 0.65, character: 0.70, floor_hz: 75.0, floor_active: true, ceiling_hz: 550.0))
                ),
                makePreset(
                    id: "bass_earbud",
                    name: "Earbud Seal Rescue",
                    note: "Compensates for light low-end seal",
                    .BassEnhancer(BassParams(freq: 100.0, amount: 0.50, harmonics: 0.60, character: 0.50, floor_hz: 45.0, floor_active: true, ceiling_hz: 500.0))
                ),
            ]
        case .crossfeed:
            return [
                makePreset(
                    id: "xf_bs2b",
                    name: "BS2B Default (30° / 3m)",
                    note: "700 Hz, -4.5 dB, 0.26 ms speaker geometry",
                    .Crossfeed(CrossfeedParams(level_db: -4.5, cutoff: 700.0, delay_ms: 0.26))
                ),
                makePreset(
                    id: "xf_chumoy",
                    name: "Chu Moy (Warm)",
                    note: "700 Hz, -6.0 dB, 0.26 ms balanced blend",
                    .Crossfeed(CrossfeedParams(level_db: -6.0, cutoff: 700.0, delay_ms: 0.26))
                ),
                makePreset(
                    id: "xf_meier",
                    name: "Jan Meier CORDA",
                    note: "650 Hz, -9.5 dB, 0.28 ms gentlest audiophile",
                    .Crossfeed(CrossfeedParams(level_db: -9.5, cutoff: 650.0, delay_ms: 0.28))
                ),
                makePreset(
                    id: "xf_nearfield",
                    name: "Close Nearfield Monitors",
                    note: "1 kHz, -3.5 dB, 0.20 ms strong center",
                    .Crossfeed(CrossfeedParams(level_db: -3.5, cutoff: 1000.0, delay_ms: 0.20))
                ),
                makePreset(
                    id: "xf_subtle",
                    name: "Ultra-Subtle Relief",
                    note: "500 Hz, -12.0 dB, 0.30 ms minimal timbre shift",
                    .Crossfeed(CrossfeedParams(level_db: -12.0, cutoff: 500.0, delay_ms: 0.30))
                ),
            ]
        case .widener:
            return [
                makePreset(
                    id: "wide_master",
                    name: "Mastering Air (115%)",
                    note: "100 Hz bass mono, preserves center",
                    .Widener(WidenerParams(width: 1.15, bass_mono_hz: 100.0))
                ),
                makePreset(
                    id: "wide_stage",
                    name: "Wide Soundstage (135%)",
                    note: "120 Hz bass mono, open stereo field",
                    .Widener(WidenerParams(width: 1.35, bass_mono_hz: 120.0))
                ),
                makePreset(
                    id: "wide_cinema",
                    name: "Cinema Surround (155%)",
                    note: "140 Hz bass mono for movies & games",
                    .Widener(WidenerParams(width: 1.55, bass_mono_hz: 140.0))
                ),
                makePreset(
                    id: "wide_focus",
                    name: "Intimate Focus (80%)",
                    note: "Tames overly wide or hard-panned mixes",
                    .Widener(WidenerParams(width: 0.80, bass_mono_hz: 140.0))
                ),
                makePreset(
                    id: "wide_mono",
                    name: "Mono Compatibility Check",
                    note: "0% width, full mono sum",
                    .Widener(WidenerParams(width: 0.0, bass_mono_hz: 0.0))
                ),
            ]
        case .exciter:
            return [
                makePreset(
                    id: "exc_air",
                    name: "Silky Mastering Air",
                    note: "Even-harmonic sheen above 8 kHz",
                    .Exciter(ExciterParams(freq: 8000.0, amount: 0.22, harmonics: 0.35, blend: 0.80))
                ),
                makePreset(
                    id: "exc_aural",
                    name: "Aural Presence",
                    note: "Brings forward vocals & acoustic detail",
                    .Exciter(ExciterParams(freq: 3500.0, amount: 0.35, harmonics: 0.45, blend: 0.55))
                ),
                makePreset(
                    id: "exc_stream",
                    name: "Stream / Bluetooth Rescue",
                    note: "Restores sparkle lost to lossy codecs",
                    .Exciter(ExciterParams(freq: 5200.0, amount: 0.45, harmonics: 0.60, blend: 0.35))
                ),
                makePreset(
                    id: "exc_tape",
                    name: "Analog Tape Sheen",
                    note: "Gentle upper-harmonic polish",
                    .Exciter(ExciterParams(freq: 6000.0, amount: 0.20, harmonics: 0.25, blend: 0.85))
                ),
                makePreset(
                    id: "exc_bite",
                    name: "Crisp Transient Bite",
                    note: "Odd-harmonic edge for rock & synth",
                    .Exciter(ExciterParams(freq: 4200.0, amount: 0.40, harmonics: 0.70, blend: 0.15))
                ),
            ]
        case .tube:
            return [
                makePreset(
                    id: "tube_class_a",
                    name: "Class-A Clean Preamp",
                    note: "Subtle 2nd-harmonic weight, bright top",
                    .Tube(TubeParams(drive: 0.18, mix: 0.40, bias: 0.55, tone: 1.0))
                ),
                makePreset(
                    id: "tube_triode",
                    name: "Warm Triode Stage",
                    note: "Rich even-order warmth, soft highs",
                    .Tube(TubeParams(drive: 0.38, mix: 0.55, bias: 0.68, tone: 0.65))
                ),
                makePreset(
                    id: "tube_tape",
                    name: "Reel-to-Reel Tape",
                    note: "Smooth midrange density, rolled-off top",
                    .Tube(TubeParams(drive: 0.48, mix: 0.45, bias: 0.35, tone: 0.45))
                ),
                makePreset(
                    id: "tube_console",
                    name: "Analog Console Bus",
                    note: "Gentle glue & harmonic depth",
                    .Tube(TubeParams(drive: 0.28, mix: 0.50, bias: 0.48, tone: 0.85))
                ),
                makePreset(
                    id: "tube_hot",
                    name: "Parallel Tube Grit",
                    note: "35% wet saturated edge",
                    .Tube(TubeParams(drive: 0.75, mix: 0.35, bias: 0.70, tone: 0.72))
                ),
            ]
        case .loudness:
            return [
                makePreset(
                    id: "loud_iso",
                    name: "ISO 226 Quiet Room",
                    note: "Balanced Fletcher-Munson compensation",
                    .Loudness(LoudnessParams(amount: 0.65, bass_bias: 0.55, treble_bias: 0.50, bass_freq: 90.0, output_db: -2.0))
                ),
                makePreset(
                    id: "loud_bg",
                    name: "Desk Background",
                    note: "Gentle contour for daytime listening",
                    .Loudness(LoudnessParams(amount: 0.35, bass_bias: 0.50, treble_bias: 0.45, bass_freq: 85.0, output_db: 0.0))
                ),
                makePreset(
                    id: "loud_warm",
                    name: "Warm Late-Night",
                    note: "Full sub-bass without bright treble",
                    .Loudness(LoudnessParams(amount: 0.55, bass_bias: 0.68, treble_bias: 0.28, bass_freq: 100.0, output_db: -1.5))
                ),
                makePreset(
                    id: "loud_crisp",
                    name: "Crisp Low-Volume",
                    note: "Keeps dialogue & detail clear quietly",
                    .Loudness(LoudnessParams(amount: 0.45, bass_bias: 0.40, treble_bias: 0.65, bass_freq: 80.0, output_db: 0.0))
                ),
            ]
        case .magicBoost:
            return [
                makePreset(
                    id: "mb_laptop",
                    name: "Laptop Speakers",
                    note: "Balanced fullness & speech clarity",
                    .MagicBoost(MagicBoostParams(amount: 0.55, clarity: 0.40, low_xover: 280.0, high_xover: 3500.0))
                ),
                makePreset(
                    id: "mb_voice",
                    name: "Voice & Meetings",
                    note: "Midrange focus for clear speech",
                    .MagicBoost(MagicBoostParams(amount: 0.30, clarity: 0.65, low_xover: 220.0, high_xover: 2800.0))
                ),
                makePreset(
                    id: "mb_media",
                    name: "Rich Media & Film",
                    note: "Full body and presence on small drivers",
                    .MagicBoost(MagicBoostParams(amount: 0.70, clarity: 0.35, low_xover: 320.0, high_xover: 4000.0))
                ),
                makePreset(
                    id: "mb_subtle",
                    name: "Desktop Monitor Polish",
                    note: "Light dynamic lift",
                    .MagicBoost(MagicBoostParams(amount: 0.30, clarity: 0.25, low_xover: 250.0, high_xover: 3500.0))
                ),
            ]
        case .deEsser:
            return [
                makePreset(
                    id: "de_male",
                    name: "Male Vocal / Podcast",
                    note: "5.5 kHz 's'/'sh' control",
                    .DeEsser(DeEsserParams(freq: 5500.0, threshold_db: -24.0, amount: 0.50, q: 1.8))
                ),
                makePreset(
                    id: "de_female",
                    name: "Female Vocal / Bright",
                    note: "7.5 kHz upper sibilance",
                    .DeEsser(DeEsserParams(freq: 7500.0, threshold_db: -26.0, amount: 0.55, q: 2.2))
                ),
                makePreset(
                    id: "de_iem",
                    name: "Harsh IEM / Headphone Tamer",
                    note: "Wide Q 6.2 kHz fatigue relief",
                    .DeEsser(DeEsserParams(freq: 6200.0, threshold_db: -22.0, amount: 0.40, q: 0.9))
                ),
                makePreset(
                    id: "de_cymbal",
                    name: "Cymbal & Hi-Hat Smooth",
                    note: "9.5 kHz brittle top-end control",
                    .DeEsser(DeEsserParams(freq: 9500.0, threshold_db: -25.0, amount: 0.45, q: 1.4))
                ),
                makePreset(
                    id: "de_tight",
                    name: "Surgical Sibilance Cut",
                    note: "Narrow Q 3.0 deep attenuation",
                    .DeEsser(DeEsserParams(freq: 6800.0, threshold_db: -30.0, amount: 0.75, q: 3.0))
                ),
            ]
        case .reverb:
            return [
                makePreset(
                    id: "rev_nearfield",
                    name: "Nearfield Studio Room",
                    note: "Intimate early ambience, 200 Hz cut",
                    .Reverb(ReverbParams(room_size: 0.24, damping: 0.65, width: 0.70, mix: 0.10, pre_delay_ms: 8.0, low_cut_hz: 200.0, high_cut_hz: 8500.0))
                ),
                makePreset(
                    id: "rev_abbey",
                    name: "Abbey Road Chamber",
                    note: "350 Hz–6.5 kHz wet EQ, zero mud",
                    .Reverb(ReverbParams(room_size: 0.52, damping: 0.58, width: 0.85, mix: 0.16, pre_delay_ms: 22.0, low_cut_hz: 350.0, high_cut_hz: 6500.0))
                ),
                makePreset(
                    id: "rev_plate",
                    name: "Vocal Plate",
                    note: "28 ms pre-delay, bright dense tail",
                    .Reverb(ReverbParams(room_size: 0.45, damping: 0.35, width: 0.90, mix: 0.14, pre_delay_ms: 28.0, low_cut_hz: 250.0, high_cut_hz: 10000.0))
                ),
                makePreset(
                    id: "rev_hall",
                    name: "Warm Concert Hall",
                    note: "Lush acoustic space for orchestral/jazz",
                    .Reverb(ReverbParams(room_size: 0.72, damping: 0.62, width: 0.92, mix: 0.20, pre_delay_ms: 32.0, low_cut_hz: 160.0, high_cut_hz: 7000.0))
                ),
                makePreset(
                    id: "rev_cathedral",
                    name: "Ambient Cathedral",
                    note: "Long atmospheric tail, 45 ms pre-delay",
                    .Reverb(ReverbParams(room_size: 0.88, damping: 0.45, width: 1.0, mix: 0.24, pre_delay_ms: 45.0, low_cut_hz: 180.0, high_cut_hz: 9000.0))
                ),
            ]
        case .autoGain:
            return [
                makePreset(
                    id: "ag_streaming",
                    name: "Streaming (-14 LUFS)",
                    note: "Spotify / YouTube loudness target",
                    .AutoGain(AutoGainParams(target_lufs: -14.0, max_boost_db: 6.0, max_cut_db: 18.0, silence_db: -55.0, speed: 0.45))
                ),
                makePreset(
                    id: "ag_podcast",
                    name: "Broadcast / Podcast (-16 LUFS)",
                    note: "AES/podcast standard, faster tracking",
                    .AutoGain(AutoGainParams(target_lufs: -16.0, max_boost_db: 9.0, max_cut_db: 18.0, silence_db: -50.0, speed: 0.65))
                ),
                makePreset(
                    id: "ag_audiophile",
                    name: "Audiophile Dynamic (-18 LUFS)",
                    note: "Slow, transparent album-level matching",
                    .AutoGain(AutoGainParams(target_lufs: -18.0, max_boost_db: 6.0, max_cut_db: 15.0, silence_db: -60.0, speed: 0.25))
                ),
                makePreset(
                    id: "ag_ebu",
                    name: "EBU R128 Quiet (-23 LUFS)",
                    note: "Broadcast reference with high headroom",
                    .AutoGain(AutoGainParams(target_lufs: -23.0, max_boost_db: 4.0, max_cut_db: 22.0, silence_db: -55.0, speed: 0.40))
                ),
            ]
        case .stereoUtil:
            return [
                makePreset(
                    id: "su_center",
                    name: "Center Focus (+Mid)",
                    note: "+2.0 dB Mid, -1.5 dB Side for vocals",
                    .StereoUtil(StereoUtilParams(mid_db: 2.0, side_db: -1.5))
                ),
                makePreset(
                    id: "su_side",
                    name: "Side Air (+Side)",
                    note: "-1.0 dB Mid, +2.5 dB Side ambience",
                    .StereoUtil(StereoUtilParams(mid_db: -1.0, side_db: 2.5))
                ),
                makePreset(
                    id: "su_mono",
                    name: "Mono Sum",
                    note: "Check phase or single-earbud listening",
                    .StereoUtil(StereoUtilParams(mono: true))
                ),
                makePreset(
                    id: "su_swap",
                    name: "Swap L / R",
                    note: "Flip left and right channels",
                    .StereoUtil(StereoUtilParams(swap_lr: true))
                ),
            ]
        case .convolver:
            return [
                makeConvolverPreset(id: "conv_full", name: "100% Correction / HRTF", note: "Full wet signal", mix: 1.0, gainDb: 0.0),
                makeConvolverPreset(id: "conv_blend", name: "50% Room Blend", note: "Parallel room/speaker IR", mix: 0.5, gainDb: 0.0),
                makeConvolverPreset(id: "conv_subtle", name: "25% Subtle Ambience", note: "Light coloration from IR", mix: 0.25, gainDb: 0.0),
            ]
        case .audioUnit:
            return []
        }
    }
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
