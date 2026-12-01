use serde::{Deserialize, Deserializer, Serialize};

use crate::biquad::{BandParams, BiquadState, Coeffs, FilterType};

pub const MAX_EFFECTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressorParams {
    pub enabled: bool,
    pub threshold_db: f64,
    pub ratio: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
    pub makeup_db: f64,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self { enabled: true, threshold_db: -18.0, ratio: 3.0, attack_ms: 5.0, release_ms: 120.0, makeup_db: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BassParams {
    pub enabled: bool,
    pub freq: f64,
    pub amount: f64,
}

impl Default for BassParams {
    fn default() -> Self {
        Self { enabled: true, freq: 80.0, amount: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrossfeedParams {
    pub enabled: bool,
    pub level_db: f64,
    pub cutoff: f64,
}

impl Default for CrossfeedParams {
    fn default() -> Self {
        Self { enabled: true, level_db: -6.0, cutoff: 700.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidenerParams {
    pub enabled: bool,
    pub width: f64,
}

impl Default for WidenerParams {
    fn default() -> Self {
        Self { enabled: true, width: 1.3 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomParams {
    pub enabled: bool,
    pub size: f64,
    pub rt60_s: f64,
    pub damping: f64,
    pub predelay_ms: f64,
    pub mix: f64,
}

impl Default for RoomParams {
    fn default() -> Self {
        ROOM_PRESETS[1].1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExciterParams {
    pub enabled: bool,
    pub freq: f64,
    pub amount: f64,
}

impl Default for ExciterParams {
    fn default() -> Self {
        Self { enabled: true, freq: 4500.0, amount: 0.35 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TubeParams {
    pub enabled: bool,
    pub drive: f64,
    pub mix: f64,
}

impl Default for TubeParams {
    fn default() -> Self {
        Self { enabled: true, drive: 0.35, mix: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoudnessParams {
    pub enabled: bool,
    pub amount: f64,
}

impl Default for LoudnessParams {
    fn default() -> Self {
        Self { enabled: true, amount: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MagicBoostParams {
    pub enabled: bool,
    pub amount: f64,
    pub clarity: f64,
}

impl Default for MagicBoostParams {
    fn default() -> Self {
        Self { enabled: true, amount: 0.5, clarity: 0.3 }
    }
}

pub const ROOM_PRESETS: [(&str, RoomParams); 5] = [
    ("Small room", RoomParams { enabled: true, size: 0.6, rt60_s: 0.4, damping: 0.5, predelay_ms: 2.0, mix: 0.2 }),
    ("Medium room", RoomParams { enabled: true, size: 1.0, rt60_s: 0.8, damping: 0.45, predelay_ms: 8.0, mix: 0.2 }),
    ("Large hall", RoomParams { enabled: true, size: 1.8, rt60_s: 1.8, damping: 0.35, predelay_ms: 20.0, mix: 0.25 }),
    ("Concert hall", RoomParams { enabled: true, size: 2.4, rt60_s: 2.6, damping: 0.3, predelay_ms: 30.0, mix: 0.3 }),
    ("Cathedral", RoomParams { enabled: true, size: 3.0, rt60_s: 5.5, damping: 0.25, predelay_ms: 45.0, mix: 0.35 }),
];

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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum EffectSpec {
    AudioUnit(AuSpec),
    Compressor(CompressorParams),
    BassEnhancer(BassParams),
    Crossfeed(CrossfeedParams),
    Widener(WidenerParams),
    Room(RoomParams),
    Exciter(ExciterParams),
    Tube(TubeParams),
    Loudness(LoudnessParams),
    MagicBoost(MagicBoostParams),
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
    pub const KINDS: [&'static str; 9] = ["Compressor", "BassEnhancer", "Crossfeed", "Widener", "Room", "Exciter", "Tube", "Loudness", "MagicBoost"];

    pub fn default_for(kind: &str) -> Option<EffectSpec> {
        Some(match kind {
            "Compressor" => EffectSpec::Compressor(Default::default()),
            "BassEnhancer" => EffectSpec::BassEnhancer(Default::default()),
            "Crossfeed" => EffectSpec::Crossfeed(Default::default()),
            "Widener" => EffectSpec::Widener(Default::default()),
            "Room" => EffectSpec::Room(Default::default()),
            "Exciter" => EffectSpec::Exciter(Default::default()),
            "Tube" => EffectSpec::Tube(Default::default()),
            "Loudness" => EffectSpec::Loudness(Default::default()),
            "MagicBoost" => EffectSpec::MagicBoost(Default::default()),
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
            EffectSpec::Room(_) => "Room",
            EffectSpec::Exciter(_) => "Exciter",
            EffectSpec::Tube(_) => "Tube",
            EffectSpec::Loudness(_) => "Loudness",
            EffectSpec::MagicBoost(_) => "MagicBoost",
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            EffectSpec::AudioUnit(c) => c.enabled,
            EffectSpec::Compressor(c) => c.enabled,
            EffectSpec::BassEnhancer(c) => c.enabled,
            EffectSpec::Crossfeed(c) => c.enabled,
            EffectSpec::Widener(c) => c.enabled,
            EffectSpec::Room(c) => c.enabled,
            EffectSpec::Exciter(c) => c.enabled,
            EffectSpec::Tube(c) => c.enabled,
            EffectSpec::Loudness(c) => c.enabled,
            EffectSpec::MagicBoost(c) => c.enabled,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        match self {
            EffectSpec::AudioUnit(c) => c.enabled = on,
            EffectSpec::Compressor(c) => c.enabled = on,
            EffectSpec::BassEnhancer(c) => c.enabled = on,
            EffectSpec::Crossfeed(c) => c.enabled = on,
            EffectSpec::Widener(c) => c.enabled = on,
            EffectSpec::Room(c) => c.enabled = on,
            EffectSpec::Exciter(c) => c.enabled = on,
            EffectSpec::Tube(c) => c.enabled = on,
            EffectSpec::Loudness(c) => c.enabled = on,
            EffectSpec::MagicBoost(c) => c.enabled = on,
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
            ],
            EffectSpec::BassEnhancer(c) => vec![p("freq Hz", c.freq, 30.0, 200.0, 5.0), p("amount", c.amount, 0.0, 1.0, 0.05)],
            EffectSpec::Crossfeed(c) => vec![p("level dB", c.level_db, -20.0, 0.0, 0.5), p("cutoff Hz", c.cutoff, 200.0, 2000.0, 50.0)],
            EffectSpec::Widener(c) => vec![p("width", c.width, 0.0, 2.0, 0.05)],
            EffectSpec::Room(c) => vec![
                p("size", c.size, 0.3, 3.0, 0.1),
                p("rt60 s", c.rt60_s, 0.1, 10.0, 0.1),
                p("damping", c.damping, 0.0, 1.0, 0.05),
                p("predelay ms", c.predelay_ms, 0.0, 150.0, 1.0),
                p("mix", c.mix, 0.0, 1.0, 0.05),
            ],
            EffectSpec::Exciter(c) => vec![p("freq Hz", c.freq, 2000.0, 12000.0, 250.0), p("amount", c.amount, 0.0, 1.0, 0.05)],
            EffectSpec::Tube(c) => vec![p("drive", c.drive, 0.0, 1.0, 0.05), p("mix", c.mix, 0.0, 1.0, 0.05)],
            EffectSpec::Loudness(c) => vec![p("amount", c.amount, 0.0, 1.0, 0.05)],
            EffectSpec::MagicBoost(c) => vec![p("amount", c.amount, 0.0, 1.0, 0.05), p("clarity", c.clarity, 0.0, 1.0, 0.05)],
        }
    }

    pub fn set_param(&mut self, idx: usize, v: f64) {
        let Some(info) = self.params().into_iter().nth(idx) else { return };
        let v = v.clamp(info.min, info.max);
        if let EffectSpec::AudioUnit(a) = self {
            a.params[idx].value = v;
            return;
        }
        match (self, idx) {
            (EffectSpec::Compressor(c), 0) => c.threshold_db = v,
            (EffectSpec::Compressor(c), 1) => c.ratio = v,
            (EffectSpec::Compressor(c), 2) => c.attack_ms = v,
            (EffectSpec::Compressor(c), 3) => c.release_ms = v,
            (EffectSpec::Compressor(c), 4) => c.makeup_db = v,
            (EffectSpec::BassEnhancer(c), 0) => c.freq = v,
            (EffectSpec::BassEnhancer(c), 1) => c.amount = v,
            (EffectSpec::Crossfeed(c), 0) => c.level_db = v,
            (EffectSpec::Crossfeed(c), 1) => c.cutoff = v,
            (EffectSpec::Widener(c), 0) => c.width = v,
            (EffectSpec::Room(c), 0) => c.size = v,
            (EffectSpec::Room(c), 1) => c.rt60_s = v,
            (EffectSpec::Room(c), 2) => c.damping = v,
            (EffectSpec::Room(c), 3) => c.predelay_ms = v,
            (EffectSpec::Room(c), 4) => c.mix = v,
            (EffectSpec::Exciter(c), 0) => c.freq = v,
            (EffectSpec::Exciter(c), 1) => c.amount = v,
            (EffectSpec::Tube(c), 0) => c.drive = v,
            (EffectSpec::Tube(c), 1) => c.mix = v,
            (EffectSpec::Loudness(c), 0) => c.amount = v,
            (EffectSpec::MagicBoost(c), 0) => c.amount = v,
            (EffectSpec::MagicBoost(c), 1) => c.clarity = v,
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

pub(crate) fn smooth_alpha(sr: f64) -> f64 {
    1.0 - (-1.0 / (0.005 * sr.max(1000.0))).exp()
}

pub struct CompState {
    p: CompressorParams,
    env: f64,
    att: f64,
    rel: f64,
    sm: f64,
    threshold: f64,
    ratio: f64,
    makeup: f64,
}

pub struct BassState {
    p: BassParams,
    lp: [BiquadState; 2],
    hp_a: [BiquadState; 2],
    hp_b: [BiquadState; 2],
    c_lp: Coeffs,
    c_hp: Coeffs,
    t_lp: Coeffs,
    t_hp: Coeffs,
    sm: f64,
    amount: f64,
}

pub struct CrossState {
    p: CrossfeedParams,
    lp: [BiquadState; 2],
    c_lp: Coeffs,
    t_lp: Coeffs,
    gain: f64,
    t_gain: f64,
    sm: f64,
    delay_l: [f32; 32],
    delay_r: [f32; 32],
    pos: usize,
    delay_len: usize,
}

pub struct WideState {
    p: WidenerParams,
    sm: f64,
    width: f64,
}

pub struct ExciterState {
    p: ExciterParams,
    hp_in: [BiquadState; 2],
    hp_out: [BiquadState; 2],
    c_hp: Coeffs,
    t_hp: Coeffs,
    sm: f64,
    amount: f64,
}

pub struct TubeState {
    p: TubeParams,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    sm: f64,
    drive: f64,
    mix: f64,
}

pub struct LoudnessState {
    p: LoudnessParams,
    low: [BiquadState; 2],
    high: [BiquadState; 2],
    c_low: Coeffs,
    c_high: Coeffs,
    t_low: Coeffs,
    t_high: Coeffs,
    sm: f64,
}

pub struct MagicBoostState {
    p: MagicBoostParams,
    lp_low: [BiquadState; 2],
    lp_mid: [BiquadState; 2],
    c_low: Coeffs,
    c_mid: Coeffs,
    env: [f64; 3],
    att: f64,
    rel: f64,
    sm: f64,
    amount: f64,
    clarity: f64,
}

pub enum EffectState {
    Au,
    Room(RoomParams),
    Compressor(CompState),
    Bass(BassState),
    Crossfeed(CrossState),
    Widener(WideState),
    Exciter(ExciterState),
    Tube(TubeState),
    Loudness(LoudnessState),
    MagicBoost(MagicBoostState),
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

fn hs(freq: f64, gain_db: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::HighShelf, freq, gain_db, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn coef(ms: f64, sr: f64) -> f64 {
    (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp()
}

impl EffectState {
    pub fn new(spec: &EffectSpec, sr: f64) -> EffectState {
        let sm = smooth_alpha(sr);
        match spec {
            EffectSpec::AudioUnit(_) => EffectState::Au,
            EffectSpec::Compressor(c) => EffectState::Compressor(CompState {
                p: *c,
                env: 0.0,
                att: coef(c.attack_ms, sr),
                rel: coef(c.release_ms, sr),
                sm,
                threshold: c.threshold_db,
                ratio: c.ratio,
                makeup: c.makeup_db,
            }),
            EffectSpec::BassEnhancer(c) => EffectState::Bass(BassState {
                p: *c,
                lp: Default::default(),
                hp_a: Default::default(),
                hp_b: Default::default(),
                c_lp: lp(c.freq, sr),
                c_hp: hp(c.freq * 1.8, sr),
                t_lp: lp(c.freq, sr),
                t_hp: hp(c.freq * 1.8, sr),
                sm,
                amount: c.amount,
            }),
            EffectSpec::Crossfeed(c) => EffectState::Crossfeed(CrossState {
                p: *c,
                lp: Default::default(),
                c_lp: lp(c.cutoff, sr),
                t_lp: lp(c.cutoff, sr),
                gain: 10f64.powf(c.level_db / 20.0),
                t_gain: 10f64.powf(c.level_db / 20.0),
                sm,
                delay_l: [0.0; 32],
                delay_r: [0.0; 32],
                pos: 0,
                delay_len: ((0.00033 * sr).round() as usize).clamp(1, 31),
            }),
            EffectSpec::Widener(c) => EffectState::Widener(WideState { p: *c, sm, width: c.width }),
            EffectSpec::Room(c) => EffectState::Room(*c),
            EffectSpec::Exciter(c) => EffectState::Exciter(ExciterState {
                p: *c,
                hp_in: Default::default(),
                hp_out: Default::default(),
                c_hp: hp(c.freq, sr),
                t_hp: hp(c.freq, sr),
                sm,
                amount: c.amount,
            }),
            EffectSpec::Tube(c) => EffectState::Tube(TubeState { p: *c, dc_x: [0.0; 2], dc_y: [0.0; 2], sm, drive: c.drive, mix: c.mix }),
            EffectSpec::Loudness(c) => EffectState::Loudness(LoudnessState {
                p: *c,
                low: Default::default(),
                high: Default::default(),
                c_low: ls(90.0, 9.0 * c.amount, sr),
                c_high: hs(10_000.0, 4.5 * c.amount, sr),
                t_low: ls(90.0, 9.0 * c.amount, sr),
                t_high: hs(10_000.0, 4.5 * c.amount, sr),
                sm,
            }),
            EffectSpec::MagicBoost(c) => EffectState::MagicBoost(MagicBoostState {
                p: *c,
                lp_low: Default::default(),
                lp_mid: Default::default(),
                c_low: lp(250.0, sr),
                c_mid: lp(3500.0, sr),
                env: [0.0; 3],
                att: coef(8.0, sr),
                rel: coef(140.0, sr),
                sm,
                amount: c.amount,
                clarity: c.clarity,
            }),
        }
    }

    pub fn update(&mut self, spec: &EffectSpec, sr: f64) -> bool {
        match (self, spec) {
            (EffectState::Compressor(s), EffectSpec::Compressor(c)) => {
                s.p = *c;
                s.att = coef(c.attack_ms, sr);
                s.rel = coef(c.release_ms, sr);
                true
            }
            (EffectState::Bass(s), EffectSpec::BassEnhancer(c)) => {
                s.p = *c;
                s.t_lp = lp(c.freq, sr);
                s.t_hp = hp(c.freq * 1.8, sr);
                true
            }
            (EffectState::Crossfeed(s), EffectSpec::Crossfeed(c)) => {
                s.p = *c;
                s.t_lp = lp(c.cutoff, sr);
                s.t_gain = 10f64.powf(c.level_db / 20.0);
                s.delay_len = ((0.00033 * sr).round() as usize).clamp(1, 31);
                true
            }
            (EffectState::Widener(s), EffectSpec::Widener(c)) => {
                s.p = *c;
                true
            }
            (EffectState::Au, EffectSpec::AudioUnit(_)) => true,
            (EffectState::Room(s), EffectSpec::Room(c)) => {
                *s = *c;
                true
            }
            (EffectState::Exciter(s), EffectSpec::Exciter(c)) => {
                s.p = *c;
                s.t_hp = hp(c.freq, sr);
                true
            }
            (EffectState::Tube(s), EffectSpec::Tube(c)) => {
                s.p = *c;
                true
            }
            (EffectState::Loudness(s), EffectSpec::Loudness(c)) => {
                s.p = *c;
                s.t_low = ls(90.0, 9.0 * c.amount, sr);
                s.t_high = hs(10_000.0, 4.5 * c.amount, sr);
                true
            }
            (EffectState::MagicBoost(s), EffectSpec::MagicBoost(c)) => {
                s.p = *c;
                true
            }
            _ => false,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            EffectState::Au => true,
            EffectState::Room(p) => p.enabled,
            EffectState::Compressor(s) => s.p.enabled,
            EffectState::Bass(s) => s.p.enabled,
            EffectState::Crossfeed(s) => s.p.enabled,
            EffectState::Widener(s) => s.p.enabled,
            EffectState::Exciter(s) => s.p.enabled,
            EffectState::Tube(s) => s.p.enabled,
            EffectState::Loudness(s) => s.p.enabled,
            EffectState::MagicBoost(s) => s.p.enabled,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.enabled() { self.render(l, r) } else { (l, r) }
    }

    #[inline]
    pub fn render(&mut self, l: f32, r: f32) -> (f32, f32) {
        match self {
            EffectState::Au | EffectState::Room(_) => (l, r),
            EffectState::Compressor(s) => {
                approach(&mut s.threshold, s.p.threshold_db, s.sm);
                approach(&mut s.ratio, s.p.ratio, s.sm);
                approach(&mut s.makeup, s.p.makeup_db, s.sm);
                let level = l.abs().max(r.abs()) as f64;
                s.env = if level > s.env { s.env + (level - s.env) * (1.0 - s.att) } else { s.env * s.rel + level * (1.0 - s.rel) };
                let level_db = 20.0 * s.env.max(1e-9).log10();
                let over = level_db - s.threshold;
                let gr = if over > 0.0 { over * (1.0 - 1.0 / s.ratio.max(1.0)) } else { 0.0 };
                let g = 10f64.powf((s.makeup - gr) / 20.0) as f32;
                (l * g, r * g)
            }
            EffectState::Bass(s) => {
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                approach(&mut s.amount, s.p.amount, s.sm);
                let mut out = [l, r];
                for ch in 0..2 {
                    let x = out[ch];
                    let low = s.lp[ch].process(&s.c_lp, x);
                    let sat = (low * 4.0).tanh() * 0.25;
                    let h = s.hp_a[ch].process(&s.c_hp, sat);
                    let h = s.hp_b[ch].process(&s.c_hp, h);
                    out[ch] = x + h * (s.amount as f32) * 4.0;
                }
                (out[0], out[1])
            }
            EffectState::Crossfeed(s) => {
                s.c_lp.glide_to(&s.t_lp, s.sm, EPS);
                approach(&mut s.gain, s.t_gain, s.sm);
                let fl = s.lp[0].process(&s.c_lp, l);
                let fr = s.lp[1].process(&s.c_lp, r);
                let rd = (s.pos + 32 - s.delay_len) & 31;
                let dl = s.delay_l[rd];
                let dr = s.delay_r[rd];
                s.delay_l[s.pos] = fl;
                s.delay_r[s.pos] = fr;
                s.pos = (s.pos + 1) & 31;
                let g = s.gain as f32;
                let norm = 1.0 / (1.0 + g);
                ((l + g * dr) * norm, (r + g * dl) * norm)
            }
            EffectState::Widener(s) => {
                approach(&mut s.width, s.p.width, s.sm);
                let m = (l + r) * 0.5;
                let sd = (l - r) * 0.5 * s.width as f32;
                (m + sd, m - sd)
            }
            EffectState::Exciter(s) => {
                s.c_hp.glide_to(&s.t_hp, s.sm, EPS);
                approach(&mut s.amount, s.p.amount, s.sm);
                let mut out = [l, r];
                for ch in 0..2 {
                    let x = out[ch];
                    let h = s.hp_in[ch].process(&s.c_hp, x);
                    let sat = (h * 3.0).tanh() + 0.12 * h * h;
                    let clean = s.hp_out[ch].process(&s.c_hp, sat);
                    out[ch] = x + clean * (s.amount as f32) * 0.6;
                }
                (out[0], out[1])
            }
            EffectState::Tube(s) => {
                approach(&mut s.drive, s.p.drive, s.sm);
                approach(&mut s.mix, s.p.mix, s.sm);
                let g = (1.0 + s.drive * 4.0) as f32;
                let bias = (0.08 * s.drive) as f32;
                let bias_off = bias.tanh();
                let mix = s.mix as f32;
                let mut out = [l, r];
                for ch in 0..2 {
                    let x = out[ch];
                    let shaped = ((x * g + bias).tanh() - bias_off) / g;
                    let dc = shaped - s.dc_x[ch] + 0.995 * s.dc_y[ch];
                    s.dc_x[ch] = shaped;
                    s.dc_y[ch] = dc;
                    out[ch] = x * (1.0 - mix) + dc * mix;
                }
                (out[0], out[1])
            }
            EffectState::Loudness(s) => {
                s.c_low.glide_to(&s.t_low, s.sm, EPS);
                s.c_high.glide_to(&s.t_high, s.sm, EPS);
                let mut out = [l, r];
                for ch in 0..2 {
                    let y = s.low[ch].process(&s.c_low, out[ch]);
                    out[ch] = s.high[ch].process(&s.c_high, y);
                }
                (out[0], out[1])
            }
            EffectState::MagicBoost(s) => {
                approach(&mut s.amount, s.p.amount, s.sm);
                approach(&mut s.clarity, s.p.clarity, s.sm);
                let low_l = s.lp_low[0].process(&s.c_low, l);
                let low_r = s.lp_low[1].process(&s.c_low, r);
                let rem_l = l - low_l;
                let rem_r = r - low_r;
                let mid_l = s.lp_mid[0].process(&s.c_mid, rem_l);
                let mid_r = s.lp_mid[1].process(&s.c_mid, rem_r);
                let high_l = rem_l - mid_l;
                let high_r = rem_r - mid_r;

                let bands = [(low_l, low_r), (mid_l, mid_r), (high_l, high_r)];
                let max_boost = [2.2 * s.amount, 1.5 * s.amount, 1.4 * (s.amount + s.clarity * 0.5)];
                let mut gains = [1.0f32; 3];
                for i in 0..3 {
                    let lvl = (bands[i].0.abs().max(bands[i].1.abs()) as f64).max(1e-5);
                    s.env[i] = if lvl > s.env[i] { s.env[i] + (lvl - s.env[i]) * (1.0 - s.att) } else { s.env[i] * s.rel + lvl * (1.0 - s.rel) };
                    let target = 0.25;
                    let g = (target / s.env[i].max(0.03)).powf(0.45 * s.amount);
                    gains[i] = g.clamp(0.75, 1.0 + max_boost[i]) as f32;
                }
                let clarity = 1.0 + (s.clarity as f32) * 0.45;
                let ol = low_l * gains[0] + mid_l * gains[1] + high_l * gains[2] * clarity;
                let or = low_r * gains[0] + mid_r * gains[1] + high_r * gains[2] * clarity;
                (ol, or)
            }
        }
    }
}
