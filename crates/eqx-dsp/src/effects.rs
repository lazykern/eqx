use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

use crate::biquad::{BandParams, BiquadState, Coeffs, FilterType};
use crate::convolver::{ConvolverState, PreparedIr};
use crate::oversample::{Factor, Oversampler};

pub const MAX_EFFECTS: usize = 16;
/// Latency the chain reserves for its effects so enabling or adding one never shifts the output.
pub const FX_LATENCY: usize = 2 * Factor::X4.latency();

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressorParams {
    pub enabled: bool,
    pub threshold_db: f64,
    pub ratio: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
    pub makeup_db: f64,
    pub knee_db: f64,
    pub mix: f64,
    pub rms_mode: bool,
    pub sc_hpf_hz: f64,
    pub sc_lpf_hz: f64,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -18.0,
            ratio: 3.0,
            attack_ms: 5.0,
            release_ms: 120.0,
            makeup_db: 0.0,
            knee_db: 0.0,
            mix: 1.0,
            rms_mode: false,
            sc_hpf_hz: 60.0,
            sc_lpf_hz: 20000.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BassParams {
    pub enabled: bool,
    pub freq: f64,
    pub amount: f64,
    pub harmonics: f64,
    pub character: f64,
    pub floor_hz: f64,
    pub floor_active: bool,
    pub ceiling_hz: f64,
    pub listen: bool,
}

impl Default for BassParams {
    fn default() -> Self {
        Self {
            enabled: true,
            freq: 80.0,
            amount: 0.5,
            harmonics: 0.5,
            character: 0.5,
            floor_hz: 20.0,
            floor_active: false,
            ceiling_hz: 500.0,
            listen: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrossfeedParams {
    pub enabled: bool,
    pub level_db: f64,
    pub cutoff: f64,
    pub delay_ms: f64,
}

impl Default for CrossfeedParams {
    fn default() -> Self {
        Self { enabled: true, level_db: -6.0, cutoff: 700.0, delay_ms: 0.33 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidenerParams {
    pub enabled: bool,
    pub width: f64,
    pub bass_mono_hz: f64,
}

impl Default for WidenerParams {
    fn default() -> Self {
        Self { enabled: true, width: 1.3, bass_mono_hz: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExciterParams {
    pub enabled: bool,
    pub freq: f64,
    pub amount: f64,
    pub harmonics: f64,
    pub blend: f64,
    pub listen: bool,
}

impl Default for ExciterParams {
    fn default() -> Self {
        Self { enabled: true, freq: 4500.0, amount: 0.35, harmonics: 0.5, blend: 0.25, listen: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TubeParams {
    pub enabled: bool,
    pub drive: f64,
    pub mix: f64,
    pub bias: f64,
    pub tone: f64,
}

impl Default for TubeParams {
    fn default() -> Self {
        Self { enabled: true, drive: 0.35, mix: 0.5, bias: 0.4, tone: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoudnessParams {
    pub enabled: bool,
    pub amount: f64,
    pub bass_bias: f64,
    pub treble_bias: f64,
    pub bass_freq: f64,
    pub output_db: f64,
}

impl Default for LoudnessParams {
    fn default() -> Self {
        Self { enabled: true, amount: 0.5, bass_bias: 0.5, treble_bias: 0.5, bass_freq: 90.0, output_db: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MagicBoostParams {
    pub enabled: bool,
    pub amount: f64,
    pub clarity: f64,
    pub low_xover: f64,
    pub high_xover: f64,
}

impl Default for MagicBoostParams {
    fn default() -> Self {
        Self { enabled: true, amount: 0.5, clarity: 0.3, low_xover: 250.0, high_xover: 3500.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeEsserParams {
    pub enabled: bool,
    pub freq: f64,
    pub threshold_db: f64,
    pub amount: f64,
    pub q: f64,
    pub listen: bool,
}

impl Default for DeEsserParams {
    fn default() -> Self {
        Self { enabled: true, freq: 6500.0, threshold_db: -18.0, amount: 0.5, q: 2.0, listen: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReverbParams {
    pub enabled: bool,
    pub room_size: f64,
    pub damping: f64,
    pub width: f64,
    pub mix: f64,
    pub pre_delay_ms: f64,
    pub low_cut_hz: f64,
    pub high_cut_hz: f64,
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self { enabled: true, room_size: 0.45, damping: 0.5, width: 0.8, mix: 0.2, pre_delay_ms: 10.0, low_cut_hz: 20.0, high_cut_hz: 16000.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoGainParams {
    pub enabled: bool,
    pub target_lufs: f64,
    pub max_boost_db: f64,
    pub max_cut_db: f64,
    pub silence_db: f64,
    pub speed: f64,
}

impl Default for AutoGainParams {
    fn default() -> Self {
        Self { enabled: true, target_lufs: -14.0, max_boost_db: 9.0, max_cut_db: 18.0, silence_db: -55.0, speed: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StereoUtilParams {
    pub enabled: bool,
    pub mono: bool,
    pub swap_lr: bool,
    pub invert_l: bool,
    pub invert_r: bool,
    pub delay_l_ms: f64,
    pub delay_r_ms: f64,
    pub balance: f64,
    pub mid_db: f64,
    pub side_db: f64,
}

impl Default for StereoUtilParams {
    fn default() -> Self {
        Self { enabled: true, mono: false, swap_lr: false, invert_l: false, invert_r: false, delay_l_ms: 0.0, delay_r_ms: 0.0, balance: 0.0, mid_db: 0.0, side_db: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConvolverParams {
    pub enabled: bool,
    pub ir_path: String,
    pub mix: f64,
    pub gain_db: f64,
    #[serde(skip)]
    pub prepared: Option<Arc<PreparedIr>>,
}

impl Default for ConvolverParams {
    fn default() -> Self {
        Self { enabled: true, ir_path: String::new(), mix: 1.0, gain_db: 0.0, prepared: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AuParamValue {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuSpec {
    pub enabled: bool,
    pub name: String,
    pub subtype: String,
    pub manufacturer: String,
    pub params: Vec<AuParamValue>,
}

impl Default for AuSpec {
    fn default() -> Self {
        Self { enabled: true, name: String::new(), subtype: String::new(), manufacturer: String::new(), params: Vec::new() }
    }
}

pub const MAX_AUS: usize = 4;

pub trait BlockProcessor: Send {
    fn process(&mut self, interleaved: &mut [f32]);
    /// Replaces `interleaved`, the input of the last `process` call, with that input delayed by the processor's latency.
    fn aligned_dry(&self, _interleaved: &mut [f32]) {}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum EffectSpec {
    AudioUnit(AuSpec),
    Compressor(CompressorParams),
    BassEnhancer(BassParams),
    Crossfeed(CrossfeedParams),
    Widener(WidenerParams),
    Exciter(ExciterParams),
    Tube(TubeParams),
    Loudness(LoudnessParams),
    MagicBoost(MagicBoostParams),
    DeEsser(DeEsserParams),
    Reverb(ReverbParams),
    AutoGain(AutoGainParams),
    StereoUtil(StereoUtilParams),
    Convolver(ConvolverParams),
}

/// Decodes an effect list, dropping entries whose kind is unknown or malformed so settings
/// saved by older versions still load.
pub fn deserialize_effects<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<EffectSpec>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lenient {
        Known(EffectSpec),
        Unknown(serde::de::IgnoredAny),
    }
    let v: Vec<Lenient> = Vec::deserialize(d)?;
    Ok(v.into_iter().filter_map(|e| if let Lenient::Known(s) = e { Some(s) } else { None }).collect())
}

pub struct ParamInfo {
    pub name: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

fn p(name: &str, value: f64, min: f64, max: f64, step: f64) -> ParamInfo {
    ParamInfo { name: name.to_string(), value, min, max, step }
}

impl EffectSpec {
    pub const KINDS: [&'static str; 13] = [
        "Compressor",
        "BassEnhancer",
        "Crossfeed",
        "Widener",
        "Exciter",
        "Tube",
        "Loudness",
        "MagicBoost",
        "DeEsser",
        "Reverb",
        "AutoGain",
        "StereoUtil",
        "Convolver",
    ];

    pub fn default_for(kind: &str) -> Option<EffectSpec> {
        Some(match kind {
            "Compressor" => EffectSpec::Compressor(Default::default()),
            "BassEnhancer" => EffectSpec::BassEnhancer(Default::default()),
            "Crossfeed" => EffectSpec::Crossfeed(Default::default()),
            "Widener" => EffectSpec::Widener(Default::default()),
            "Exciter" => EffectSpec::Exciter(Default::default()),
            "Tube" => EffectSpec::Tube(Default::default()),
            "Loudness" => EffectSpec::Loudness(Default::default()),
            "MagicBoost" => EffectSpec::MagicBoost(Default::default()),
            "DeEsser" => EffectSpec::DeEsser(Default::default()),
            "Reverb" => EffectSpec::Reverb(Default::default()),
            "AutoGain" => EffectSpec::AutoGain(Default::default()),
            "StereoUtil" => EffectSpec::StereoUtil(Default::default()),
            "Convolver" => EffectSpec::Convolver(Default::default()),
            _ => return None,
        })
    }

    pub fn name(&self) -> &str {
        match self {
            EffectSpec::AudioUnit(a) => if a.name.is_empty() { "AudioUnit" } else { &a.name },
            EffectSpec::Compressor(_) => "Compressor",
            EffectSpec::BassEnhancer(_) => "BassEnhancer",
            EffectSpec::Crossfeed(_) => "Crossfeed",
            EffectSpec::Widener(_) => "Widener",
            EffectSpec::Exciter(_) => "Exciter",
            EffectSpec::Tube(_) => "Tube",
            EffectSpec::Loudness(_) => "Loudness",
            EffectSpec::MagicBoost(_) => "MagicBoost",
            EffectSpec::DeEsser(_) => "DeEsser",
            EffectSpec::Reverb(_) => "Reverb",
            EffectSpec::AutoGain(_) => "AutoGain",
            EffectSpec::StereoUtil(_) => "StereoUtil",
            EffectSpec::Convolver(_) => "Convolver",
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            EffectSpec::AudioUnit(c) => c.enabled,
            EffectSpec::Compressor(c) => c.enabled,
            EffectSpec::BassEnhancer(c) => c.enabled,
            EffectSpec::Crossfeed(c) => c.enabled,
            EffectSpec::Widener(c) => c.enabled,
            EffectSpec::Exciter(c) => c.enabled,
            EffectSpec::Tube(c) => c.enabled,
            EffectSpec::Loudness(c) => c.enabled,
            EffectSpec::MagicBoost(c) => c.enabled,
            EffectSpec::DeEsser(c) => c.enabled,
            EffectSpec::Reverb(c) => c.enabled,
            EffectSpec::AutoGain(c) => c.enabled,
            EffectSpec::StereoUtil(c) => c.enabled,
            EffectSpec::Convolver(c) => c.enabled,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        match self {
            EffectSpec::AudioUnit(c) => c.enabled = on,
            EffectSpec::Compressor(c) => c.enabled = on,
            EffectSpec::BassEnhancer(c) => c.enabled = on,
            EffectSpec::Crossfeed(c) => c.enabled = on,
            EffectSpec::Widener(c) => c.enabled = on,
            EffectSpec::Exciter(c) => c.enabled = on,
            EffectSpec::Tube(c) => c.enabled = on,
            EffectSpec::Loudness(c) => c.enabled = on,
            EffectSpec::MagicBoost(c) => c.enabled = on,
            EffectSpec::DeEsser(c) => c.enabled = on,
            EffectSpec::Reverb(c) => c.enabled = on,
            EffectSpec::AutoGain(c) => c.enabled = on,
            EffectSpec::StereoUtil(c) => c.enabled = on,
            EffectSpec::Convolver(c) => c.enabled = on,
        }
    }

    pub fn params(&self) -> Vec<ParamInfo> {
        match self {
            EffectSpec::AudioUnit(a) => a.params.iter().map(|q| p(&q.name, q.value, q.min, q.max, ((q.max - q.min) / 100.0).max(1e-6))).collect(),
            EffectSpec::Compressor(c) => vec![
                p("threshold dB", c.threshold_db, -60.0, 0.0, 1.0),
                p("ratio", c.ratio, 1.0, 20.0, 0.5),
                p("attack ms", c.attack_ms, 0.1, 200.0, 1.0),
                p("release ms", c.release_ms, 5.0, 2000.0, 10.0),
                p("makeup dB", c.makeup_db, 0.0, 24.0, 0.5),
                p("knee dB", c.knee_db, 0.0, 24.0, 1.0),
                p("mix", c.mix, 0.0, 1.0, 0.05),
                p("rms mode", if c.rms_mode { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("sc hpf Hz", c.sc_hpf_hz, 20.0, 500.0, 10.0),
                p("sc lpf Hz", c.sc_lpf_hz, 1000.0, 20000.0, 250.0),
            ],
            EffectSpec::BassEnhancer(c) => vec![
                p("freq Hz", c.freq, 30.0, 200.0, 5.0),
                p("amount", c.amount, 0.0, 1.0, 0.05),
                p("harmonics", c.harmonics, 0.0, 1.0, 0.05),
                p("character", c.character, 0.0, 1.0, 0.05),
                p("floor Hz", c.floor_hz, 10.0, 120.0, 5.0),
                p("floor active", if c.floor_active { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("ceiling Hz", c.ceiling_hz, 100.0, 1500.0, 25.0),
                p("listen", if c.listen { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
            ],
            EffectSpec::Crossfeed(c) => vec![
                p("level dB", c.level_db, -20.0, 0.0, 0.5),
                p("cutoff Hz", c.cutoff, 200.0, 2000.0, 50.0),
                p("delay ms", c.delay_ms, 0.0, 1.0, 0.05),
            ],
            EffectSpec::Widener(c) => vec![
                p("width", c.width, 0.0, 2.0, 0.05),
                p("bass mono Hz", c.bass_mono_hz, 0.0, 300.0, 10.0),
            ],
            EffectSpec::Exciter(c) => vec![
                p("freq Hz", c.freq, 2000.0, 12000.0, 250.0),
                p("amount", c.amount, 0.0, 1.0, 0.05),
                p("harmonics", c.harmonics, 0.0, 1.0, 0.05),
                p("blend", c.blend, 0.0, 1.0, 0.05),
                p("listen", if c.listen { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
            ],
            EffectSpec::Tube(c) => vec![
                p("drive", c.drive, 0.0, 1.0, 0.05),
                p("mix", c.mix, 0.0, 1.0, 0.05),
                p("bias", c.bias, 0.0, 1.0, 0.05),
                p("tone", c.tone, 0.0, 1.0, 0.05),
            ],
            EffectSpec::Loudness(c) => vec![
                p("amount", c.amount, 0.0, 1.0, 0.05),
                p("bass bias", c.bass_bias, 0.0, 1.0, 0.05),
                p("treble bias", c.treble_bias, 0.0, 1.0, 0.05),
                p("bass freq Hz", c.bass_freq, 40.0, 200.0, 5.0),
                p("output dB", c.output_db, -12.0, 6.0, 0.5),
            ],
            EffectSpec::MagicBoost(c) => vec![
                p("amount", c.amount, 0.0, 1.0, 0.05),
                p("clarity", c.clarity, 0.0, 1.0, 0.05),
                p("low xover Hz", c.low_xover, 100.0, 600.0, 10.0),
                p("high xover Hz", c.high_xover, 1500.0, 6000.0, 100.0),
            ],
            EffectSpec::DeEsser(c) => vec![
                p("freq Hz", c.freq, 3000.0, 12000.0, 250.0),
                p("threshold dB", c.threshold_db, -48.0, 0.0, 1.0),
                p("amount", c.amount, 0.0, 1.0, 0.05),
                p("q", c.q, 0.5, 6.0, 0.25),
                p("listen", if c.listen { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
            ],
            EffectSpec::Reverb(c) => vec![
                p("room size", c.room_size, 0.0, 1.0, 0.05),
                p("damping", c.damping, 0.0, 1.0, 0.05),
                p("width", c.width, 0.0, 1.0, 0.05),
                p("mix", c.mix, 0.0, 1.0, 0.05),
                p("pre delay ms", c.pre_delay_ms, 0.0, 80.0, 2.0),
                p("low cut Hz", c.low_cut_hz, 20.0, 500.0, 10.0),
                p("high cut Hz", c.high_cut_hz, 2000.0, 20000.0, 250.0),
            ],
            EffectSpec::AutoGain(c) => vec![
                p("target LUFS", c.target_lufs, -30.0, -6.0, 0.5),
                p("max boost dB", c.max_boost_db, 0.0, 18.0, 0.5),
                p("speed", c.speed, 0.0, 1.0, 0.05),
                p("max cut dB", c.max_cut_db, 0.0, 24.0, 0.5),
                p("silence dB", c.silence_db, -80.0, -20.0, 1.0),
            ],
            EffectSpec::StereoUtil(c) => vec![
                p("mono", if c.mono { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("swap lr", if c.swap_lr { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("invert l", if c.invert_l { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("invert r", if c.invert_r { 1.0 } else { 0.0 }, 0.0, 1.0, 1.0),
                p("delay l ms", c.delay_l_ms, 0.0, 20.0, 0.1),
                p("delay r ms", c.delay_r_ms, 0.0, 20.0, 0.1),
                p("balance", c.balance, -1.0, 1.0, 0.05),
                p("mid dB", c.mid_db, -12.0, 12.0, 0.5),
                p("side dB", c.side_db, -12.0, 12.0, 0.5),
            ],
            EffectSpec::Convolver(c) => vec![
                p("mix", c.mix, 0.0, 1.0, 0.05),
                p("gain dB", c.gain_db, -24.0, 24.0, 0.5),
            ],
        }
    }

    pub fn set_param(&mut self, idx: usize, v: f64) {
        let Some(info) = self.params().into_iter().nth(idx) else { return };
        let v = v.clamp(info.min, info.max);
        if let EffectSpec::AudioUnit(a) = self {
            if let Some(q) = a.params.get_mut(idx) {
                q.value = v;
            }
            return;
        }
        match (self, idx) {
            (EffectSpec::Compressor(c), 0) => c.threshold_db = v,
            (EffectSpec::Compressor(c), 1) => c.ratio = v,
            (EffectSpec::Compressor(c), 2) => c.attack_ms = v,
            (EffectSpec::Compressor(c), 3) => c.release_ms = v,
            (EffectSpec::Compressor(c), 4) => c.makeup_db = v,
            (EffectSpec::Compressor(c), 5) => c.knee_db = v,
            (EffectSpec::Compressor(c), 6) => c.mix = v,
            (EffectSpec::Compressor(c), 7) => c.rms_mode = v >= 0.5,
            (EffectSpec::Compressor(c), 8) => c.sc_hpf_hz = v,
            (EffectSpec::Compressor(c), 9) => c.sc_lpf_hz = v,
            (EffectSpec::BassEnhancer(c), 0) => c.freq = v,
            (EffectSpec::BassEnhancer(c), 1) => c.amount = v,
            (EffectSpec::BassEnhancer(c), 2) => c.harmonics = v,
            (EffectSpec::BassEnhancer(c), 3) => c.character = v,
            (EffectSpec::BassEnhancer(c), 4) => c.floor_hz = v,
            (EffectSpec::BassEnhancer(c), 5) => c.floor_active = v >= 0.5,
            (EffectSpec::BassEnhancer(c), 6) => c.ceiling_hz = v,
            (EffectSpec::BassEnhancer(c), 7) => c.listen = v >= 0.5,
            (EffectSpec::Crossfeed(c), 0) => c.level_db = v,
            (EffectSpec::Crossfeed(c), 1) => c.cutoff = v,
            (EffectSpec::Crossfeed(c), 2) => c.delay_ms = v,
            (EffectSpec::Widener(c), 0) => c.width = v,
            (EffectSpec::Widener(c), 1) => c.bass_mono_hz = v,
            (EffectSpec::Exciter(c), 0) => c.freq = v,
            (EffectSpec::Exciter(c), 1) => c.amount = v,
            (EffectSpec::Exciter(c), 2) => c.harmonics = v,
            (EffectSpec::Exciter(c), 3) => c.blend = v,
            (EffectSpec::Exciter(c), 4) => c.listen = v >= 0.5,
            (EffectSpec::Tube(c), 0) => c.drive = v,
            (EffectSpec::Tube(c), 1) => c.mix = v,
            (EffectSpec::Tube(c), 2) => c.bias = v,
            (EffectSpec::Tube(c), 3) => c.tone = v,
            (EffectSpec::Loudness(c), 0) => c.amount = v,
            (EffectSpec::Loudness(c), 1) => c.bass_bias = v,
            (EffectSpec::Loudness(c), 2) => c.treble_bias = v,
            (EffectSpec::Loudness(c), 3) => c.bass_freq = v,
            (EffectSpec::Loudness(c), 4) => c.output_db = v,
            (EffectSpec::MagicBoost(c), 0) => c.amount = v,
            (EffectSpec::MagicBoost(c), 1) => c.clarity = v,
            (EffectSpec::MagicBoost(c), 2) => c.low_xover = v,
            (EffectSpec::MagicBoost(c), 3) => c.high_xover = v,
            (EffectSpec::DeEsser(c), 0) => c.freq = v,
            (EffectSpec::DeEsser(c), 1) => c.threshold_db = v,
            (EffectSpec::DeEsser(c), 2) => c.amount = v,
            (EffectSpec::DeEsser(c), 3) => c.q = v,
            (EffectSpec::DeEsser(c), 4) => c.listen = v >= 0.5,
            (EffectSpec::Reverb(c), 0) => c.room_size = v,
            (EffectSpec::Reverb(c), 1) => c.damping = v,
            (EffectSpec::Reverb(c), 2) => c.width = v,
            (EffectSpec::Reverb(c), 3) => c.mix = v,
            (EffectSpec::Reverb(c), 4) => c.pre_delay_ms = v,
            (EffectSpec::Reverb(c), 5) => c.low_cut_hz = v,
            (EffectSpec::Reverb(c), 6) => c.high_cut_hz = v,
            (EffectSpec::AutoGain(c), 0) => c.target_lufs = v,
            (EffectSpec::AutoGain(c), 1) => c.max_boost_db = v,
            (EffectSpec::AutoGain(c), 2) => c.speed = v,
            (EffectSpec::AutoGain(c), 3) => c.max_cut_db = v,
            (EffectSpec::AutoGain(c), 4) => c.silence_db = v,
            (EffectSpec::StereoUtil(c), 0) => c.mono = v >= 0.5,
            (EffectSpec::StereoUtil(c), 1) => c.swap_lr = v >= 0.5,
            (EffectSpec::StereoUtil(c), 2) => c.invert_l = v >= 0.5,
            (EffectSpec::StereoUtil(c), 3) => c.invert_r = v >= 0.5,
            (EffectSpec::StereoUtil(c), 4) => c.delay_l_ms = v,
            (EffectSpec::StereoUtil(c), 5) => c.delay_r_ms = v,
            (EffectSpec::StereoUtil(c), 6) => c.balance = v,
            (EffectSpec::StereoUtil(c), 7) => c.mid_db = v,
            (EffectSpec::StereoUtil(c), 8) => c.side_db = v,
            (EffectSpec::Convolver(c), 0) => c.mix = v,
            (EffectSpec::Convolver(c), 1) => c.gain_db = v,
            _ => {}
        }
    }

    pub fn sanitized(mut self) -> EffectSpec {
        if let EffectSpec::AudioUnit(a) = &mut self {
            a.params.truncate(512);
            a.params.retain(|q| q.min.is_finite() && q.max.is_finite() && q.min <= q.max);
        }
        for i in 0..self.params().len() {
            let v = self.params()[i].value;
            let v = if v.is_finite() { v } else { 0.0 };
            self.set_param(i, v);
        }
        self
    }
}

const EPS: f64 = 1e-9;

#[inline]
fn approach(cur: &mut f64, target: f64, a: f64) {
    let d = target - *cur;
    if d.abs() < EPS {
        *cur = target;
    } else {
        *cur += d * a;
    }
}

const DELAY_SLEW: f64 = 0.25;

#[inline]
fn glide_delay(cur: &mut f64, target: f64, a: f64) {
    let d = target - *cur;
    if d.abs() < 1e-6 {
        *cur = target;
    } else {
        *cur += (d * a).clamp(-DELAY_SLEW, DELAY_SLEW);
    }
}

#[inline]
fn tap(buf: &[f32], pos: usize, delay: f64) -> f32 {
    let n = buf.len();
    let i = delay as usize;
    let fr = (delay - i as f64) as f32;
    let a = buf[(pos + n - i) % n];
    let b = buf[(pos + 2 * n - i - 1) % n];
    a + (b - a) * fr
}

fn bilinear1(b1: f64, b0: f64, a1: f64, a0: f64, sr: f64) -> Coeffs {
    let k = 2.0 * sr;
    let n = a1 * k + a0;
    Coeffs { b0: (b1 * k + b0) / n, b1: (b0 - b1 * k) / n, b2: 0.0, a1: (a0 - a1 * k) / n, a2: 0.0 }
}

/// bs2b-style crossfeed: `out_l = K·(l + x·(LP(r)·z^-d − LP(l)·z^-d/2))` with first-order `LP` and shelf `K`.
/// `x = g/(1+g)` keeps the low-frequency cross/direct ratio at `g`; `K` splits the unavoidable mono vs
/// hard-panned level difference evenly. `delay_ms` is the total low-frequency interaural delay, so the
/// lowpass's own group delay counts toward it.
fn crossfeed_design(c: &CrossfeedParams, sr: f64) -> (Coeffs, Coeffs, f64, f64) {
    let g = 10f64.powf(c.level_db / 20.0);
    let x = g / (1.0 + g);
    let wc = 2.0 * sr * (std::f64::consts::PI * c.cutoff.clamp(10.0, sr * 0.45) / sr).tan();
    let a = ((1.0 - x).powi(2) + x * x).sqrt();
    let lp = bilinear1(0.0, wc, 1.0, wc, sr);
    let shelf = bilinear1(1.0, a.powf(0.25) * wc, 1.0, a.powf(0.75) * wc, sr);
    let delay = ((c.delay_ms * 0.001 - 1.0 / wc).max(0.0) * sr).min(250.0);
    (lp, shelf, g, delay)
}

pub(crate) fn smooth_alpha(sr: f64) -> f64 {
    1.0 - (-1.0 / (0.005 * sr.max(1000.0))).exp()
}

pub struct CompState {
    p: CompressorParams,
    env: f64,
    env_rms: bool,
    att: f64,
    rel: f64,
    sm: f64,
    threshold: f64,
    ratio: f64,
    makeup: f64,
    knee: f64,
    mix: f64,
    sc_hp: [BiquadState; 2],
    c_sc: Coeffs,
    t_sc: Coeffs,
    sc_lp: [BiquadState; 2],
    c_sc_lp: Coeffs,
    t_sc_lp: Coeffs,
}

pub struct BassState {
    p: BassParams,
    lp: [BiquadState; 2],
    hp_a: [BiquadState; 2],
    hp_b: [BiquadState; 2],
    ceil_lp: [BiquadState; 2],
    floor_hp: [BiquadState; 2],
    c_lp: Coeffs,
    c_hp: Coeffs,
    c_ceil: Coeffs,
    c_floor: Coeffs,
    t_lp: Coeffs,
    t_hp: Coeffs,
    t_ceil: Coeffs,
    t_floor: Coeffs,
    sm: f64,
    amount: f64,
    harmonics: f64,
    character: f64,
    floor_mix: f64,
    listen_mix: f64,
}

pub struct CrossState {
    p: CrossfeedParams,
    lp: [BiquadState; 2],
    c_lp: Coeffs,
    t_lp: Coeffs,
    comp_ls: [BiquadState; 2],
    c_comp: Coeffs,
    t_comp: Coeffs,
    gain: f64,
    t_gain: f64,
    sm: f64,
    delay_l: [f32; 256],
    delay_r: [f32; 256],
    pos: usize,
    delay: f64,
    t_delay: f64,
}

pub struct WideState {
    p: WidenerParams,
    sm: f64,
    width: f64,
    lp_a: [BiquadState; 2],
    lp_b: [BiquadState; 2],
    hp_a: [BiquadState; 2],
    hp_b: [BiquadState; 2],
    c_lp: Coeffs,
    t_lp: Coeffs,
    c_hp: Coeffs,
    t_hp: Coeffs,
    bass_mono_mix: f64,
}

pub struct ExciterState {
    p: ExciterParams,
    hp_in: [BiquadState; 2],
    hp_out: [BiquadState; 2],
    ceil_lp: [BiquadState; 2],
    c_hp: Coeffs,
    t_hp: Coeffs,
    c_ceil: Coeffs,
    sm: f64,
    amount: f64,
    harmonics: f64,
    blend: f64,
    listen_mix: f64,
    os: [Oversampler; 2],
}

pub struct TubeState {
    p: TubeParams,
    os: [Oversampler; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    dc_pole: f32,
    tone_lp: [BiquadState; 2],
    c_tone: Coeffs,
    t_tone: Coeffs,
    tone_mix: f64,
    sm: f64,
    drive: f64,
    mix: f64,
    bias: f64,
}

pub struct LoudnessState {
    p: LoudnessParams,
    low: [BiquadState; 2],
    high: [BiquadState; 2],
    c_low: Coeffs,
    c_high: Coeffs,
    t_low: Coeffs,
    t_high: Coeffs,
    gain: f64,
    t_gain: f64,
    sm: f64,
}

pub struct MagicBoostState {
    p: MagicBoostParams,
    lp_low_a: [BiquadState; 2],
    lp_low_b: [BiquadState; 2],
    hp_low_a: [BiquadState; 2],
    hp_low_b: [BiquadState; 2],
    lp_mid_a: [BiquadState; 2],
    lp_mid_b: [BiquadState; 2],
    hp_mid_a: [BiquadState; 2],
    hp_mid_b: [BiquadState; 2],
    ap_low: [BiquadState; 2],
    c_lp_low: Coeffs,
    c_hp_low: Coeffs,
    c_lp_mid: Coeffs,
    c_hp_mid: Coeffs,
    c_ap_low: Coeffs,
    t_lp_low: Coeffs,
    t_hp_low: Coeffs,
    t_lp_mid: Coeffs,
    t_hp_mid: Coeffs,
    t_ap_low: Coeffs,
    env: [f64; 3],
    gains: [f32; 3],
    tick: u8,
    att: f64,
    rel: f64,
    sm: f64,
    amount: f64,
    clarity: f64,
}

pub struct DeEsserState {
    p: DeEsserParams,
    bp: [BiquadState; 2],
    c_bp: Coeffs,
    t_bp: Coeffs,
    env: f64,
    att: f64,
    rel: f64,
    sm: f64,
    threshold: f64,
    amount: f64,
    listen_mix: f64,
}

struct Comb {
    buf: Vec<f32>,
    pos: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0, store: 0.0 }
    }
    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.pos];
        self.store = out * (1.0 - damp) + self.store * damp;
        self.buf[self.pos] = input + self.store * feedback;
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.pos = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0 }
    }
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let bufout = self.buf[self.pos];
        let out = -input + bufout;
        self.buf[self.pos] = input + bufout * 0.5;
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.pos = 0;
        }
        out
    }
}

pub struct ReverbState {
    p: ReverbParams,
    sr: f64,
    combs_l: Vec<Comb>,
    combs_r: Vec<Comb>,
    allpass_l: Vec<Allpass>,
    allpass_r: Vec<Allpass>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_pos: usize,
    pre_len: usize,
    pre: f64,
    sm: f64,
    room_size: f64,
    damping: f64,
    width: f64,
    mix: f64,
    wet_hp: [BiquadState; 2],
    wet_lp: [BiquadState; 2],
    c_hp: Coeffs,
    t_hp: Coeffs,
    c_lp: Coeffs,
    t_lp: Coeffs,
}

impl ReverbState {
    fn new(p: ReverbParams, sr: f64, sm: f64) -> Self {
        let scale = sr / 44_100.0;
        let comb_t = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        let ap_t = [556, 441, 341, 225];
        let spread = (23.0 * scale).round() as usize;
        let combs_l = comb_t.iter().map(|&n| Comb::new((n as f64 * scale).round() as usize)).collect();
        let combs_r = comb_t.iter().map(|&n| Comb::new((n as f64 * scale).round() as usize + spread)).collect();
        let allpass_l = ap_t.iter().map(|&n| Allpass::new((n as f64 * scale).round() as usize)).collect();
        let allpass_r = ap_t.iter().map(|&n| Allpass::new((n as f64 * scale).round() as usize + spread)).collect();
        let max_pre = ((0.08 * sr).ceil() as usize).max(4) + 2;
        let pre_len = ((p.pre_delay_ms * 0.001 * sr).round() as usize).min(max_pre - 1);
        let c_hp = hp(p.low_cut_hz.max(20.0), sr);
        let c_lp = lp(p.high_cut_hz.min(sr * 0.45), sr);
        Self {
            p,
            sr,
            combs_l,
            combs_r,
            allpass_l,
            allpass_r,
            pre_l: vec![0.0; max_pre],
            pre_r: vec![0.0; max_pre],
            pre_pos: 0,
            pre_len,
            pre: pre_len as f64,
            sm,
            room_size: p.room_size,
            damping: p.damping,
            width: p.width,
            mix: p.mix,
            wet_hp: Default::default(),
            wet_lp: Default::default(),
            c_hp,
            t_hp: c_hp,
            c_lp,
            t_lp: c_lp,
        }
    }
}

pub struct AutoGainState {
    p: AutoGainParams,
    sr: f64,
    k_hs: [BiquadState; 2],
    k_hp: [BiquadState; 2],
    c_hs: Coeffs,
    c_hp: Coeffs,
    power: f64,
    short: f64,
    peak: f64,
    gain_db: f64,
    sm: f64,
}

pub struct StereoUtilState {
    p: StereoUtilParams,
    sr: f64,
    dl: [f32; 4096],
    dr: [f32; 4096],
    pos: usize,
    delay_l_samples: usize,
    delay_r_samples: usize,
    delay_l: f64,
    delay_r: f64,
    mono_mix: f64,
    swap_mix: f64,
    inv_l_sign: f64,
    inv_r_sign: f64,
    balance: f64,
    mid_gain: f64,
    side_gain: f64,
    sm: f64,
}

pub struct ConvolverFxState {
    p: ConvolverParams,
    conv: Option<Box<ConvolverState>>,
    sm: f64,
    mix: f64,
    gain: f64,
}

pub enum EffectState {
    Au,
    Compressor(CompState),
    Bass(BassState),
    Crossfeed(CrossState),
    Widener(WideState),
    Exciter(ExciterState),
    Tube(TubeState),
    Loudness(LoudnessState),
    MagicBoost(MagicBoostState),
    DeEsser(DeEsserState),
    Reverb(Box<ReverbState>),
    AutoGain(AutoGainState),
    StereoUtil(Box<StereoUtilState>),
    Convolver(ConvolverFxState),
}

fn bp(freq: f64, q: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::BandPass, freq, 0.0, q), sr)
}

fn lp(freq: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::LowPass, freq, 0.0, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn hp(freq: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::HighPass, freq, 0.0, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn ls(freq: f64, gain_db: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::LowShelf, freq, gain_db, 0.65), sr)
}

fn ap(freq: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::AllPass, freq, 0.0, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn hs(freq: f64, gain_db: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::HighShelf, freq, gain_db, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn coef(ms: f64, sr: f64) -> f64 {
    (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp()
}

fn oversamplers(factor: Factor) -> [Oversampler; 2] {
    [Oversampler::new(factor), Oversampler::new(factor)]
}

impl EffectState {
    pub fn new(spec: &EffectSpec, sr: f64) -> EffectState {
        Self::within(spec, sr, usize::MAX)
    }

    /// Like `new`, but falls back to 1× when oversampling would exceed `budget` samples of latency.
    pub fn within(spec: &EffectSpec, sr: f64, budget: usize) -> EffectState {
        let factor = match spec {
            EffectSpec::Exciter(_) | EffectSpec::Tube(_) if Factor::X4.latency() <= budget => Factor::X4,
            _ => Factor::X1,
        };
        Self::with_factor(spec, sr, factor)
    }

    pub(crate) fn with_factor(spec: &EffectSpec, sr: f64, factor: Factor) -> EffectState {
        let sm = smooth_alpha(sr);
        match spec {
            EffectSpec::AudioUnit(_) => EffectState::Au,
            EffectSpec::Compressor(c) => EffectState::Compressor(CompState {
                p: *c,
                env: 0.0,
                env_rms: c.rms_mode,
                att: coef(c.attack_ms, sr),
                rel: coef(c.release_ms, sr),
                sm,
                threshold: c.threshold_db,
                ratio: c.ratio,
                makeup: c.makeup_db,
                knee: c.knee_db,
                mix: c.mix,
                sc_hp: Default::default(),
                c_sc: hp(c.sc_hpf_hz.max(20.0), sr),
                t_sc: hp(c.sc_hpf_hz.max(20.0), sr),
                sc_lp: Default::default(),
                c_sc_lp: lp(c.sc_lpf_hz.min(sr * 0.45), sr),
                t_sc_lp: lp(c.sc_lpf_hz.min(sr * 0.45), sr),
            }),
            EffectSpec::BassEnhancer(c) => EffectState::Bass(BassState {
                p: *c,
                lp: Default::default(),
                hp_a: Default::default(),
                hp_b: Default::default(),
                ceil_lp: Default::default(),
                floor_hp: Default::default(),
                c_lp: lp(c.freq, sr),
                c_hp: hp(c.freq * 1.5, sr),
                c_ceil: lp(c.ceiling_hz, sr),
                c_floor: hp(c.floor_hz, sr),
                t_lp: lp(c.freq, sr),
                t_hp: hp(c.freq * 1.5, sr),
                t_ceil: lp(c.ceiling_hz, sr),
                t_floor: hp(c.floor_hz, sr),
                sm,
                amount: c.amount,
                harmonics: c.harmonics,
                character: c.character,
                floor_mix: if c.floor_active { 1.0 } else { 0.0 },
                listen_mix: if c.listen { 1.0 } else { 0.0 },
            }),
            EffectSpec::Crossfeed(c) => {
                let (c_lp, c_comp, g, delay) = crossfeed_design(c, sr);
                EffectState::Crossfeed(CrossState {
                    p: *c,
                    lp: Default::default(),
                    c_lp,
                    t_lp: c_lp,
                    comp_ls: Default::default(),
                    c_comp,
                    t_comp: c_comp,
                    gain: g,
                    t_gain: g,
                    sm,
                    delay_l: [0.0; 256],
                    delay_r: [0.0; 256],
                    pos: 0,
                    delay,
                    t_delay: delay,
                })
            }
            EffectSpec::Widener(c) => EffectState::Widener(WideState {
                p: *c,
                sm,
                width: c.width,
                lp_a: Default::default(),
                lp_b: Default::default(),
                hp_a: Default::default(),
                hp_b: Default::default(),
                c_lp: lp(c.bass_mono_hz.max(20.0), sr),
                t_lp: lp(c.bass_mono_hz.max(20.0), sr),
                c_hp: hp(c.bass_mono_hz.max(20.0), sr),
                t_hp: hp(c.bass_mono_hz.max(20.0), sr),
                bass_mono_mix: if c.bass_mono_hz > 20.0 { 1.0 } else { 0.0 },
            }),
            EffectSpec::Exciter(c) => EffectState::Exciter(ExciterState {
                p: *c,
                hp_in: Default::default(),
                hp_out: Default::default(),
                ceil_lp: Default::default(),
                c_hp: hp(c.freq, sr),
                t_hp: hp(c.freq, sr),
                c_ceil: lp(16_000.0_f64.min(sr * 0.45), sr),
                sm,
                amount: c.amount,
                harmonics: c.harmonics,
                blend: c.blend,
                listen_mix: if c.listen { 1.0 } else { 0.0 },
                os: oversamplers(factor),
            }),
            EffectSpec::Tube(c) => EffectState::Tube(TubeState {
                p: *c,
                os: oversamplers(factor),
                dc_x: [0.0; 2],
                dc_y: [0.0; 2],
                dc_pole: (-2.0 * std::f64::consts::PI * 7.0 / sr).exp() as f32,
                tone_lp: Default::default(),
                c_tone: hs(6500.0, (c.tone - 1.0) * 6.0, sr),
                t_tone: hs(6500.0, (c.tone - 1.0) * 6.0, sr),
                tone_mix: if c.tone >= 0.99 { 0.0 } else { 1.0 },
                sm,
                drive: c.drive,
                mix: c.mix,
                bias: c.bias,
            }),
            EffectSpec::Loudness(c) => {
                let lg = 6.5 * c.amount * (c.bass_bias * 2.0);
                let hg = 4.5 * c.amount * (c.treble_bias * 2.0);
                let g = 10f64.powf(c.output_db / 20.0);
                EffectState::Loudness(LoudnessState {
                    p: *c,
                    low: Default::default(),
                    high: Default::default(),
                    c_low: ls(c.bass_freq, lg, sr),
                    c_high: hs(6_000.0, hg, sr),
                    t_low: ls(c.bass_freq, lg, sr),
                    t_high: hs(6_000.0, hg, sr),
                    gain: g,
                    t_gain: g,
                    sm,
                })
            }
            EffectSpec::MagicBoost(c) => EffectState::MagicBoost(MagicBoostState {
                p: *c,
                lp_low_a: Default::default(),
                lp_low_b: Default::default(),
                hp_low_a: Default::default(),
                hp_low_b: Default::default(),
                lp_mid_a: Default::default(),
                lp_mid_b: Default::default(),
                hp_mid_a: Default::default(),
                hp_mid_b: Default::default(),
                ap_low: Default::default(),
                c_lp_low: lp(c.low_xover, sr),
                c_hp_low: hp(c.low_xover, sr),
                c_lp_mid: lp(c.high_xover, sr),
                c_hp_mid: hp(c.high_xover, sr),
                c_ap_low: ap(c.high_xover, sr),
                t_lp_low: lp(c.low_xover, sr),
                t_hp_low: hp(c.low_xover, sr),
                t_lp_mid: lp(c.high_xover, sr),
                t_hp_mid: hp(c.high_xover, sr),
                t_ap_low: ap(c.high_xover, sr),
                env: [0.0; 3],
                gains: [1.0; 3],
                tick: 0,
                att: coef(12.0, sr),
                rel: coef(160.0, sr),
                sm,
                amount: c.amount,
                clarity: c.clarity,
            }),
            EffectSpec::DeEsser(c) => EffectState::DeEsser(DeEsserState {
                p: *c,
                bp: Default::default(),
                c_bp: bp(c.freq, c.q, sr),
                t_bp: bp(c.freq, c.q, sr),
                env: 0.0,
                att: coef(2.0, sr),
                rel: coef(40.0, sr),
                sm,
                threshold: c.threshold_db,
                amount: c.amount,
                listen_mix: if c.listen { 1.0 } else { 0.0 },
            }),
            EffectSpec::Reverb(c) => EffectState::Reverb(Box::new(ReverbState::new(*c, sr, sm))),
            EffectSpec::AutoGain(c) => EffectState::AutoGain(AutoGainState {
                p: *c,
                sr,
                k_hs: Default::default(),
                k_hp: Default::default(),
                c_hs: Coeffs::design(&BandParams::new(FilterType::HighShelf, 1680.0, 4.0, std::f64::consts::FRAC_1_SQRT_2), sr),
                c_hp: Coeffs::design(&BandParams::new(FilterType::HighPass, 38.0, 0.0, 0.5), sr),
                power: 10f64.powf(c.target_lufs / 10.0),
                short: 10f64.powf(c.target_lufs / 10.0),
                peak: 0.0,
                gain_db: 0.0,
                sm,
            }),
            EffectSpec::StereoUtil(c) => EffectState::StereoUtil(Box::new(StereoUtilState {
                p: *c,
                sr,
                dl: [0.0; 4096],
                dr: [0.0; 4096],
                pos: 0,
                delay_l_samples: ((c.delay_l_ms * 0.001 * sr).round() as usize).clamp(0, 4095),
                delay_r_samples: ((c.delay_r_ms * 0.001 * sr).round() as usize).clamp(0, 4095),
                delay_l: ((c.delay_l_ms * 0.001 * sr).round()).clamp(0.0, 4095.0),
                delay_r: ((c.delay_r_ms * 0.001 * sr).round()).clamp(0.0, 4095.0),
                mono_mix: if c.mono { 1.0 } else { 0.0 },
                swap_mix: if c.swap_lr { 1.0 } else { 0.0 },
                inv_l_sign: if c.invert_l { -1.0 } else { 1.0 },
                inv_r_sign: if c.invert_r { -1.0 } else { 1.0 },
                balance: c.balance,
                mid_gain: 10f64.powf(c.mid_db / 20.0),
                side_gain: 10f64.powf(c.side_db / 20.0),
                sm,
            })),
            EffectSpec::Convolver(c) => EffectState::Convolver(ConvolverFxState {
                p: c.clone(),
                conv: c.prepared.as_ref().map(|ir| Box::new(ConvolverState::new(Arc::clone(ir)))),
                sm,
                mix: c.mix,
                gain: 10f64.powf(c.gain_db / 20.0),
            }),
        }
    }

    pub fn update(&mut self, spec: &EffectSpec, sr: f64) -> bool {
        match (self, spec) {
            (EffectState::Compressor(s), EffectSpec::Compressor(c)) => {
                s.p = *c;
                s.att = coef(c.attack_ms, sr);
                s.rel = coef(c.release_ms, sr);
                s.t_sc = hp(c.sc_hpf_hz.max(20.0), sr);
                s.t_sc_lp = lp(c.sc_lpf_hz.min(sr * 0.45), sr);
                true
            }
            (EffectState::Bass(s), EffectSpec::BassEnhancer(c)) => {
                s.p = *c;
                s.t_lp = lp(c.freq, sr);
                s.t_hp = hp(c.freq * 1.5, sr);
                s.t_ceil = lp(c.ceiling_hz, sr);
                s.t_floor = hp(c.floor_hz, sr);
                true
            }
            (EffectState::Crossfeed(s), EffectSpec::Crossfeed(c)) => {
                s.p = *c;
                (s.t_lp, s.t_comp, s.t_gain, s.t_delay) = crossfeed_design(c, sr);
                true
            }
            (EffectState::Widener(s), EffectSpec::Widener(c)) => {
                s.p = *c;
                s.t_lp = lp(c.bass_mono_hz.max(20.0), sr);
                s.t_hp = hp(c.bass_mono_hz.max(20.0), sr);
                true
            }
            (EffectState::Exciter(s), EffectSpec::Exciter(c)) => {
                s.p = *c;
                s.t_hp = hp(c.freq, sr);
                true
            }
            (EffectState::Tube(s), EffectSpec::Tube(c)) => {
                s.p = *c;
                s.t_tone = hs(6500.0, (c.tone - 1.0) * 6.0, sr);
                true
            }
            (EffectState::Loudness(s), EffectSpec::Loudness(c)) => {
                s.p = *c;
                s.t_low = ls(c.bass_freq, 6.5 * c.amount * (c.bass_bias * 2.0), sr);
                s.t_high = hs(6_000.0, 4.5 * c.amount * (c.treble_bias * 2.0), sr);
                s.t_gain = 10f64.powf(c.output_db / 20.0);
                true
            }
            (EffectState::MagicBoost(s), EffectSpec::MagicBoost(c)) => {
                s.p = *c;
                s.t_lp_low = lp(c.low_xover, sr);
                s.t_hp_low = hp(c.low_xover, sr);
                s.t_lp_mid = lp(c.high_xover, sr);
                s.t_hp_mid = hp(c.high_xover, sr);
                s.t_ap_low = ap(c.high_xover, sr);
                true
            }
            (EffectState::DeEsser(s), EffectSpec::DeEsser(c)) => {
                s.p = *c;
                s.t_bp = bp(c.freq, c.q, sr);
                true
            }
            (EffectState::Reverb(s), EffectSpec::Reverb(c)) => {
                s.p = *c;
                s.pre_len = ((c.pre_delay_ms * 0.001 * s.sr).round() as usize).min(s.pre_l.len().saturating_sub(1));
                s.t_hp = hp(c.low_cut_hz.max(20.0), s.sr);
                s.t_lp = lp(c.high_cut_hz.min(s.sr * 0.45), s.sr);
                true
            }
            (EffectState::AutoGain(s), EffectSpec::AutoGain(c)) => {
                s.p = *c;
                true
            }
            (EffectState::StereoUtil(s), EffectSpec::StereoUtil(c)) => {
                s.p = *c;
                s.delay_l_samples = ((c.delay_l_ms * 0.001 * s.sr).round() as usize).clamp(0, 4095);
                s.delay_r_samples = ((c.delay_r_ms * 0.001 * s.sr).round() as usize).clamp(0, 4095);
                true
            }
            (EffectState::Convolver(s), EffectSpec::Convolver(c)) => {
                let ir_same = match (&s.conv, &c.prepared) {
                    (None, None) => s.p.ir_path == c.ir_path,
                    (Some(cur), Some(new)) => cur.matches_ir(new),
                    _ => false,
                };
                if !ir_same {
                    return false;
                }
                let ConvolverParams { enabled, mix, gain_db, ir_path: _, prepared: _ } = *c;
                s.p.enabled = enabled;
                s.p.mix = mix;
                s.p.gain_db = gain_db;
                true
            }
            (EffectState::Au, EffectSpec::AudioUnit(_)) => true,
            _ => false,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            EffectState::Au => true,
            EffectState::Compressor(s) => s.p.enabled,
            EffectState::Bass(s) => s.p.enabled,
            EffectState::Crossfeed(s) => s.p.enabled,
            EffectState::Widener(s) => s.p.enabled,
            EffectState::Exciter(s) => s.p.enabled,
            EffectState::Tube(s) => s.p.enabled,
            EffectState::Loudness(s) => s.p.enabled,
            EffectState::MagicBoost(s) => s.p.enabled,
            EffectState::DeEsser(s) => s.p.enabled,
            EffectState::Reverb(s) => s.p.enabled,
            EffectState::AutoGain(s) => s.p.enabled,
            EffectState::StereoUtil(s) => s.p.enabled,
            EffectState::Convolver(s) => s.p.enabled,
        }
    }

    pub(crate) fn same_kind(&self, spec: &EffectSpec) -> bool {
        matches!(
            (self, spec),
            (EffectState::Au, EffectSpec::AudioUnit(_))
                | (EffectState::Compressor(_), EffectSpec::Compressor(_))
                | (EffectState::Bass(_), EffectSpec::BassEnhancer(_))
                | (EffectState::Crossfeed(_), EffectSpec::Crossfeed(_))
                | (EffectState::Widener(_), EffectSpec::Widener(_))
                | (EffectState::Exciter(_), EffectSpec::Exciter(_))
                | (EffectState::Tube(_), EffectSpec::Tube(_))
                | (EffectState::Loudness(_), EffectSpec::Loudness(_))
                | (EffectState::MagicBoost(_), EffectSpec::MagicBoost(_))
                | (EffectState::DeEsser(_), EffectSpec::DeEsser(_))
                | (EffectState::Reverb(_), EffectSpec::Reverb(_))
                | (EffectState::AutoGain(_), EffectSpec::AutoGain(_))
                | (EffectState::StereoUtil(_), EffectSpec::StereoUtil(_))
                | (EffectState::Convolver(_), EffectSpec::Convolver(_))
        )
    }

    /// Switches an effect that fell back to 1× over to 4× oversampling, keeping its filter state.
    pub(crate) fn promote(&mut self) -> bool {
        match self {
            EffectState::Exciter(ExciterState { os, .. }) | EffectState::Tube(TubeState { os, .. }) if os[0].latency() == 0 => {
                *os = oversamplers(Factor::X4);
                true
            }
            _ => false,
        }
    }

    /// Clears all signal state in place without allocating or freeing: heap-backed states
    /// zero their buffers, the rest are rebuilt from their parameters.
    pub(crate) fn reset(&mut self, sr: f64) {
        let spec = match self {
            EffectState::Au => return,
            EffectState::Reverb(s) => {
                for c in s.combs_l.iter_mut().chain(s.combs_r.iter_mut()) {
                    c.buf.fill(0.0);
                    c.store = 0.0;
                }
                for a in s.allpass_l.iter_mut().chain(s.allpass_r.iter_mut()) {
                    a.buf.fill(0.0);
                }
                s.pre_l.fill(0.0);
                s.pre_r.fill(0.0);
                s.wet_hp = Default::default();
                s.wet_lp = Default::default();
                return;
            }
            EffectState::StereoUtil(s) => {
                s.dl.fill(0.0);
                s.dr.fill(0.0);
                return;
            }
            EffectState::Convolver(s) => {
                if let Some(c) = s.conv.as_mut() {
                    c.reset();
                }
                return;
            }
            EffectState::Compressor(s) => EffectSpec::Compressor(s.p),
            EffectState::Bass(s) => EffectSpec::BassEnhancer(s.p),
            EffectState::Crossfeed(s) => EffectSpec::Crossfeed(s.p),
            EffectState::Widener(s) => EffectSpec::Widener(s.p),
            EffectState::Exciter(s) => EffectSpec::Exciter(s.p),
            EffectState::Tube(s) => EffectSpec::Tube(s.p),
            EffectState::Loudness(s) => EffectSpec::Loudness(s.p),
            EffectState::MagicBoost(s) => EffectSpec::MagicBoost(s.p),
            EffectState::DeEsser(s) => EffectSpec::DeEsser(s.p),
            EffectState::AutoGain(s) => EffectSpec::AutoGain(s.p),
        };
        let factor = if self.latency_samples() > 0 { Factor::X4 } else { Factor::X1 };
        *self = Self::with_factor(&spec, sr, factor);
    }

    /// Delay of this effect's output relative to its input, in samples.
    pub fn latency_samples(&self) -> usize {
        match self {
            EffectState::Exciter(ExciterState { os, .. }) | EffectState::Tube(TubeState { os, .. }) => os[0].latency(),
            _ => 0,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.enabled() { self.render(l, r) } else { (l, r) }
    }

    #[inline]
    pub fn render(&mut self, l: f32, r: f32) -> (f32, f32) {
        match self {
            EffectState::Au => (l, r),
            EffectState::Compressor(s) => {
                approach(&mut s.threshold, s.p.threshold_db, s.sm);
                approach(&mut s.ratio, s.p.ratio, s.sm);
                approach(&mut s.makeup, s.p.makeup_db, s.sm);
                approach(&mut s.knee, s.p.knee_db, s.sm);
                approach(&mut s.mix, s.p.mix, s.sm);
                s.c_sc.glide_to(&s.t_sc, s.sm, EPS);
                s.c_sc_lp.glide_to(&s.t_sc_lp, s.sm, EPS);
                let (mut dl, mut dr) = if s.p.sc_hpf_hz > 20.5 {
                    (s.sc_hp[0].process(&s.c_sc, l), s.sc_hp[1].process(&s.c_sc, r))
                } else {
                    (l, r)
                };
                if s.p.sc_lpf_hz < 19_500.0 {
                    dl = s.sc_lp[0].process(&s.c_sc_lp, dl);
                    dr = s.sc_lp[1].process(&s.c_sc_lp, dr);
                }
                if s.env_rms != s.p.rms_mode {
                    s.env = if s.p.rms_mode { s.env * s.env } else { s.env.sqrt() };
                    s.env_rms = s.p.rms_mode;
                }
                let level_db = if s.p.rms_mode {
                    let sq = 0.5 * ((dl as f64).powi(2) + (dr as f64).powi(2));
                    s.env = if sq > s.env { s.env + (sq - s.env) * (1.0 - s.att) } else { s.env * s.rel + sq * (1.0 - s.rel) };
                    10.0 * s.env.max(1e-18).log10()
                } else {
                    let level = dl.abs().max(dr.abs()) as f64;
                    s.env = if level > s.env { s.env + (level - s.env) * (1.0 - s.att) } else { s.env * s.rel + level * (1.0 - s.rel) };
                    20.0 * s.env.max(1e-9).log10()
                };
                let over = level_db - s.threshold;
                let slope = 1.0 - 1.0 / s.ratio.max(1.0);
                let half_knee = s.knee * 0.5;
                let gr = if s.knee > 0.0 && over > -half_knee && over < half_knee {
                    let x = over + half_knee;
                    slope * (x * x) / (2.0 * s.knee)
                } else if over > 0.0 {
                    over * slope
                } else {
                    0.0
                };
                let g = 10f64.powf((s.makeup - gr) / 20.0) as f32;
                let mix = s.mix as f32;
                let g_eff = 1.0 - mix + g * mix;
                (l * g_eff, r * g_eff)
            }
            EffectState::Bass(s) => {
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                s.c_ceil.glide_to(&s.t_ceil, s.sm, EPS);
                s.c_floor.glide_to(&s.t_floor, s.sm, EPS);
                approach(&mut s.amount, s.p.amount, s.sm);
                approach(&mut s.harmonics, s.p.harmonics, s.sm);
                approach(&mut s.character, s.p.character, s.sm);
                approach(&mut s.floor_mix, if s.p.floor_active { 1.0 } else { 0.0 }, s.sm);
                approach(&mut s.listen_mix, if s.p.listen { 1.0 } else { 0.0 }, s.sm);
                let drive = (1.5 + s.harmonics * 5.0) as f32;
                let ch_odd = s.character as f32;
                let ch_even = 1.0 - ch_odd;
                let wet_g = (s.amount as f32) * 1.8;
                let floor_m = s.floor_mix as f32;
                let dry_m = 1.0 - (s.listen_mix as f32);
                let mut out = [l, r];
                for ch in 0..2 {
                    let x = out[ch];
                    let x_floored = s.floor_hp[ch].process(&s.c_floor, x);
                    let dry = x * (1.0 - floor_m) + x_floored * floor_m;
                    let low = s.lp[ch].process(&s.c_lp, x);
                    let d = low * drive;
                    let odd = d.tanh();
                    let even = odd + 0.25 * (d * d) / (1.0 + d * d);
                    let sat = (even * ch_even + odd * ch_odd) * 0.25;
                    let h = s.hp_a[ch].process(&s.c_hp, sat);
                    let h = s.hp_b[ch].process(&s.c_hp, h);
                    let h = s.ceil_lp[ch].process(&s.c_ceil, h);
                    out[ch] = dry * dry_m + h * wet_g;
                }
                (out[0], out[1])
            }
            EffectState::Crossfeed(s) => {
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                s.c_comp.glide_to(&s.t_comp, s.sm, EPS);
                approach(&mut s.gain, s.t_gain, s.sm);
                glide_delay(&mut s.delay, s.t_delay, s.sm);
                s.delay_l[s.pos] = s.lp[0].process(&s.c_lp, l);
                s.delay_r[s.pos] = s.lp[1].process(&s.c_lp, r);
                let own_l = tap(&s.delay_l, s.pos, 0.5 * s.delay);
                let own_r = tap(&s.delay_r, s.pos, 0.5 * s.delay);
                let cross_l = tap(&s.delay_l, s.pos, s.delay);
                let cross_r = tap(&s.delay_r, s.pos, s.delay);
                s.pos = (s.pos + 1) & 255;
                let x = (s.gain / (1.0 + s.gain)) as f32;
                (s.comp_ls[0].process(&s.c_comp, l + x * (cross_r - own_l)), s.comp_ls[1].process(&s.c_comp, r + x * (cross_l - own_r)))
            }
            EffectState::Widener(s) => {
                approach(&mut s.width, s.p.width, s.sm);
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                approach(&mut s.bass_mono_mix, if s.p.bass_mono_hz > 20.0 { 1.0 } else { 0.0 }, s.sm);
                let bm = s.bass_mono_mix as f32;
                if bm <= 0.0 {
                    let m = (l + r) * 0.5;
                    let sd = (l - r) * 0.5 * s.width as f32;
                    (m + sd, m - sd)
                } else {
                    let low_l = s.lp_b[0].process(&s.c_lp, s.lp_a[0].process(&s.c_lp, l));
                    let low_r = s.lp_b[1].process(&s.c_lp, s.lp_a[1].process(&s.c_lp, r));
                    let low_m = (low_l + low_r) * 0.5;
                    let low_s = (low_l - low_r) * 0.5 * (1.0 - bm);
                    let hi_l = s.hp_b[0].process(&s.c_hp, s.hp_a[0].process(&s.c_hp, l));
                    let hi_r = s.hp_b[1].process(&s.c_hp, s.hp_a[1].process(&s.c_hp, r));
                    let hi_m = (hi_l + hi_r) * 0.5;
                    let hi_s = (hi_l - hi_r) * 0.5 * s.width as f32;
                    let full_m = (l + r) * 0.5;
                    let full_s = (l - r) * 0.5 * s.width as f32;
                    let wl = (low_m + low_s) + (hi_m + hi_s);
                    let wr = (low_m - low_s) + (hi_m - hi_s);
                    ((full_m + full_s) * (1.0 - bm) + wl * bm, (full_m - full_s) * (1.0 - bm) + wr * bm)
                }
            }
            EffectState::Exciter(s) => {
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                approach(&mut s.amount, s.p.amount, s.sm);
                approach(&mut s.harmonics, s.p.harmonics, s.sm);
                approach(&mut s.blend, s.p.blend, s.sm);
                approach(&mut s.listen_mix, if s.p.listen { 1.0 } else { 0.0 }, s.sm);
                let pre = (3.0 + s.harmonics * 5.0) as f32;
                let even_mix = s.blend as f32;
                let dry_m = 1.0 - (s.listen_mix as f32);
                let wet_g = (s.amount as f32) * 3.5;
                let mut out = [l, r];
                for ch in 0..2 {
                    let h = s.hp_in[ch].process(&s.c_hp, out[ch]);
                    let (harm, x) = s.os[ch].process(h, out[ch], |h| {
                        let odd = h - (h * pre).tanh() / pre;
                        let even = (h * h * pre) / (1.0 + (h * pre).abs());
                        odd * (1.0 - even_mix) + even * even_mix
                    });
                    let clean = s.ceil_lp[ch].process(&s.c_ceil, s.hp_out[ch].process(&s.c_hp, harm));
                    out[ch] = x * dry_m + clean * wet_g;
                }
                (out[0], out[1])
            }
            EffectState::Tube(s) => {
                approach(&mut s.drive, s.p.drive, s.sm);
                approach(&mut s.mix, s.p.mix, s.sm);
                approach(&mut s.bias, s.p.bias, s.sm);
                s.c_tone.glide_to(&s.t_tone, s.sm, EPS);
                approach(&mut s.tone_mix, if s.p.tone >= 0.99 { 0.0 } else { 1.0 }, s.sm);
                let g = (1.0 + s.drive * 4.0) as f32;
                let bias = (0.2 * s.bias * s.drive) as f32;
                let bias_off = bias.tanh();
                let norm = 1.0 / (1.0 - bias_off * bias_off).max(0.5);
                let mix = s.mix as f32;
                let tm = s.tone_mix as f32;
                let mut out = [l, r];
                for ch in 0..2 {
                    let (shaped, x) = s.os[ch].process(out[ch], out[ch], |x| ((x * g + bias).tanh() - bias_off) * norm / g);
                    let dc = shaped - s.dc_x[ch] + s.dc_pole * s.dc_y[ch];
                    s.dc_x[ch] = shaped;
                    s.dc_y[ch] = dc;
                    let toned = s.tone_lp[ch].process(&s.c_tone, dc);
                    let wet = dc * (1.0 - tm) + toned * tm;
                    out[ch] = x * (1.0 - mix) + wet * mix;
                }
                (out[0], out[1])
            }
            EffectState::Loudness(s) => {
                s.c_low.glide_to(&s.t_low, s.sm, EPS);
                s.c_high.glide_to(&s.t_high, s.sm, EPS);
                approach(&mut s.gain, s.t_gain, s.sm);
                let g = s.gain as f32;
                let mut out = [l, r];
                for ch in 0..2 {
                    let y = s.low[ch].process(&s.c_low, out[ch]);
                    out[ch] = s.high[ch].process(&s.c_high, y) * g;
                }
                (out[0], out[1])
            }
            EffectState::MagicBoost(s) => {
                approach(&mut s.amount, s.p.amount, s.sm);
                approach(&mut s.clarity, s.p.clarity, s.sm);
                s.c_lp_low.glide_to(&s.t_lp_low, s.sm, EPS);
                s.c_hp_low.glide_to(&s.t_hp_low, s.sm, EPS);
                s.c_lp_mid.glide_to(&s.t_lp_mid, s.sm, EPS);
                s.c_hp_mid.glide_to(&s.t_hp_mid, s.sm, EPS);
                s.c_ap_low.glide_to(&s.t_ap_low, s.sm, EPS);

                let low_l = s.ap_low[0].process(&s.c_ap_low, s.lp_low_b[0].process(&s.c_lp_low, s.lp_low_a[0].process(&s.c_lp_low, l)));
                let low_r = s.ap_low[1].process(&s.c_ap_low, s.lp_low_b[1].process(&s.c_lp_low, s.lp_low_a[1].process(&s.c_lp_low, r)));
                let rem_l = s.hp_low_b[0].process(&s.c_hp_low, s.hp_low_a[0].process(&s.c_hp_low, l));
                let rem_r = s.hp_low_b[1].process(&s.c_hp_low, s.hp_low_a[1].process(&s.c_hp_low, r));
                let mid_l = s.lp_mid_b[0].process(&s.c_lp_mid, s.lp_mid_a[0].process(&s.c_lp_mid, rem_l));
                let mid_r = s.lp_mid_b[1].process(&s.c_lp_mid, s.lp_mid_a[1].process(&s.c_lp_mid, rem_r));
                let high_l = s.hp_mid_b[0].process(&s.c_hp_mid, s.hp_mid_a[0].process(&s.c_hp_mid, rem_l));
                let high_r = s.hp_mid_b[1].process(&s.c_hp_mid, s.hp_mid_a[1].process(&s.c_hp_mid, rem_r));

                let bands = [(low_l, low_r), (mid_l, mid_r), (high_l, high_r)];
                for i in 0..3 {
                    let sq = 0.5 * ((bands[i].0 as f64).powi(2) + (bands[i].1 as f64).powi(2));
                    s.env[i] = if sq > s.env[i] { s.env[i] + (sq - s.env[i]) * (1.0 - s.att) } else { s.env[i] * s.rel + sq * (1.0 - s.rel) };
                }
                if s.tick & 15 == 0 {
                    let targets = [0.18, 0.14, 0.08];
                    let max_boost = [0.65 * s.amount, 0.55 * s.amount + 0.35 * s.clarity, 0.85 * s.amount + 0.75 * s.clarity];
                    let exp = 0.38 * s.amount;
                    for i in 0..3 {
                        let rms = s.env[i].sqrt().max(0.015);
                        let g = (targets[i] / rms).powf(exp);
                        s.gains[i] = g.clamp(0.85, 1.0 + max_boost[i]) as f32;
                    }
                }
                s.tick = s.tick.wrapping_add(1);
                let gains = s.gains;
                let clarity = 1.0 + (s.clarity as f32) * 0.35;
                let norm = 1.0 / (1.0 + 0.25 * (s.amount as f32));
                let ol = (low_l * gains[0] + mid_l * gains[1] + high_l * gains[2] * clarity) * norm;
                let or = (low_r * gains[0] + mid_r * gains[1] + high_r * gains[2] * clarity) * norm;
                (ol, or)
            }
            EffectState::DeEsser(s) => {
                s.c_bp.glide_to(&s.t_bp, s.sm, EPS);
                approach(&mut s.threshold, s.p.threshold_db, s.sm);
                approach(&mut s.amount, s.p.amount, s.sm);
                approach(&mut s.listen_mix, if s.p.listen { 1.0 } else { 0.0 }, s.sm);
                let sl = s.bp[0].process(&s.c_bp, l);
                let sr_v = s.bp[1].process(&s.c_bp, r);
                let lvl = sl.abs().max(sr_v.abs()) as f64;
                s.env = if lvl > s.env { s.env + (lvl - s.env) * (1.0 - s.att) } else { s.env * s.rel + lvl * (1.0 - s.rel) };
                let level_db = 20.0 * s.env.max(1e-9).log10();
                let over = (level_db - s.threshold).max(0.0);
                let gr_db = (over * s.amount).min(18.0 * s.amount);
                let g = 10f64.powf(-gr_db / 20.0) as f32;
                let dl = l - sl * (1.0 - g);
                let dr = r - sr_v * (1.0 - g);
                let lm = s.listen_mix as f32;
                (dl * (1.0 - lm) + sl * lm, dr * (1.0 - lm) + sr_v * lm)
            }
            EffectState::Reverb(s) => {
                approach(&mut s.room_size, s.p.room_size, s.sm);
                approach(&mut s.damping, s.p.damping, s.sm);
                approach(&mut s.width, s.p.width, s.sm);
                approach(&mut s.mix, s.p.mix, s.sm);
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                glide_delay(&mut s.pre, s.pre_len as f64, s.sm);
                s.pre_l[s.pre_pos] = l;
                s.pre_r[s.pre_pos] = r;
                let pl = tap(&s.pre_l, s.pre_pos, s.pre);
                let pr = tap(&s.pre_r, s.pre_pos, s.pre);
                s.pre_pos = (s.pre_pos + 1) % s.pre_l.len();

                let in_l = pl * 0.015 + pr * 0.005;
                let in_r = pr * 0.015 + pl * 0.005;
                let feedback = (0.7 + s.room_size * 0.28) as f32;
                let damp = (s.damping * 0.4) as f32;
                let mut out_l = 0.0f32;
                let mut out_r = 0.0f32;
                for c in s.combs_l.iter_mut() {
                    out_l += c.process(in_l, feedback, damp);
                }
                for c in s.combs_r.iter_mut() {
                    out_r += c.process(in_r, feedback, damp);
                }
                for ap in s.allpass_l.iter_mut() {
                    out_l = ap.process(out_l);
                }
                for ap in s.allpass_r.iter_mut() {
                    out_r = ap.process(out_r);
                }
                let wet1 = 0.5 * (1.0 + s.width as f32);
                let wet2 = 0.5 * (1.0 - s.width as f32);
                let mut wl = out_l * wet1 + out_r * wet2;
                let mut wr = out_r * wet1 + out_l * wet2;
                if s.p.low_cut_hz > 20.5 {
                    wl = s.wet_hp[0].process(&s.c_hp, wl);
                    wr = s.wet_hp[1].process(&s.c_hp, wr);
                }
                if s.p.high_cut_hz < 19_500.0 {
                    wl = s.wet_lp[0].process(&s.c_lp, wl);
                    wr = s.wet_lp[1].process(&s.c_lp, wr);
                }
                let mix = s.mix as f32;
                let dry_g = 1.0 - 0.35 * mix;
                (l * dry_g + wl * mix, r * dry_g + wr * mix)
            }
            EffectState::AutoGain(s) => {
                let kl = s.k_hp[0].process(&s.c_hp, s.k_hs[0].process(&s.c_hs, l));
                let kr = s.k_hp[1].process(&s.c_hp, s.k_hs[1].process(&s.c_hs, r));
                let ms = 0.5 * ((kl as f64).powi(2) + (kr as f64).powi(2));
                s.short += (ms - s.short) * (1.0 - coef(400.0, s.sr));
                let silence = 10f64.powf(s.p.silence_db / 10.0);
                if s.short > silence && (s.short > s.power || ms > silence) {
                    let tau_ms = if s.short > s.power { 50.0 } else { (2.0 - s.p.speed * 1.6) * 1000.0 };
                    s.power += (s.short - s.power) * (1.0 - coef(tau_ms, s.sr));
                }
                let lufs = 10.0 * s.power.max(1e-9).log10() - 0.691;
                let desired = (s.p.target_lufs - lufs).clamp(-s.p.max_cut_db, s.p.max_boost_db);
                let rate = if desired < s.gain_db { s.sm } else { s.sm * 0.05 };
                approach(&mut s.gain_db, desired, rate);
                let pk = l.abs().max(r.abs()) as f64;
                s.peak = if pk > s.peak { pk } else { s.peak * coef(1000.0, s.sr) };
                s.gain_db = s.gain_db.min(-20.0 * s.peak.max(1e-9).log10());
                let g = 10f64.powf(s.gain_db / 20.0) as f32;
                (l * g, r * g)
            }
            EffectState::StereoUtil(s) => {
                approach(&mut s.mono_mix, if s.p.mono { 1.0 } else { 0.0 }, s.sm);
                approach(&mut s.swap_mix, if s.p.swap_lr { 1.0 } else { 0.0 }, s.sm);
                approach(&mut s.inv_l_sign, if s.p.invert_l { -1.0 } else { 1.0 }, s.sm);
                approach(&mut s.inv_r_sign, if s.p.invert_r { -1.0 } else { 1.0 }, s.sm);
                approach(&mut s.balance, s.p.balance, s.sm);
                approach(&mut s.mid_gain, 10f64.powf(s.p.mid_db / 20.0), s.sm);
                approach(&mut s.side_gain, 10f64.powf(s.p.side_db / 20.0), s.sm);
                glide_delay(&mut s.delay_l, s.delay_l_samples as f64, s.sm);
                glide_delay(&mut s.delay_r, s.delay_r_samples as f64, s.sm);
                s.dl[s.pos] = l;
                s.dr[s.pos] = r;
                let xl = tap(&s.dl, s.pos, s.delay_l);
                let xr = tap(&s.dr, s.pos, s.delay_r);
                s.pos = (s.pos + 1) & 4095;
                let sw = s.swap_mix as f32;
                let sl = xl * (1.0 - sw) + xr * sw;
                let sr_v = xr * (1.0 - sw) + xl * sw;
                let mid = (sl + sr_v) * 0.5 * s.mid_gain as f32;
                let side = (sl - sr_v) * 0.5 * s.side_gain as f32;
                let ms_l = mid + side;
                let ms_r = mid - side;
                let m = (ms_l + ms_r) * 0.5;
                let mm = s.mono_mix as f32;
                let ml = ms_l * (1.0 - mm) + m * mm;
                let mr = ms_r * (1.0 - mm) + m * mm;
                let bal = s.balance as f32;
                let gl = (1.0 - bal.max(0.0)) * s.inv_l_sign as f32;
                let gr = (1.0 + bal.min(0.0)) * s.inv_r_sign as f32;
                (ml * gl, mr * gr)
            }
            EffectState::Convolver(s) => {
                approach(&mut s.mix, s.p.mix, s.sm);
                approach(&mut s.gain, 10f64.powf(s.p.gain_db / 20.0), s.sm);
                let Some(conv) = s.conv.as_mut() else {
                    return (l, r);
                };
                let (wl, wr) = conv.process_sample(l, r);
                let mix = s.mix as f32;
                let g = s.gain as f32;
                ((l * (1.0 - mix) + wl * mix) * g, (r * (1.0 - mix) + wr * mix) * g)
            }
        }
    }
}
