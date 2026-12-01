use serde::{Deserialize, Serialize};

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
    pub const KINDS: [&'static str; 5] = ["Compressor", "BassEnhancer", "Crossfeed", "Widener", "Room"];

    pub fn default_for(kind: &str) -> Option<EffectSpec> {
        Some(match kind {
            "Compressor" => EffectSpec::Compressor(Default::default()),
            "BassEnhancer" => EffectSpec::BassEnhancer(Default::default()),
            "Crossfeed" => EffectSpec::Crossfeed(Default::default()),
            "Widener" => EffectSpec::Widener(Default::default()),
            "Room" => EffectSpec::Room(Default::default()),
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

pub struct CompState {
    p: CompressorParams,
    env: f64,
    att: f64,
    rel: f64,
}

pub struct BassState {
    p: BassParams,
    lp: [BiquadState; 2],
    hp_a: [BiquadState; 2],
    hp_b: [BiquadState; 2],
    c_lp: Coeffs,
    c_hp: Coeffs,
}

pub struct CrossState {
    p: CrossfeedParams,
    lp: [BiquadState; 2],
    c_lp: Coeffs,
    gain: f64,
}

pub struct WideState {
    p: WidenerParams,
}

pub enum EffectState {
    Au,
    Room(RoomParams),
    Compressor(CompState),
    Bass(BassState),
    Crossfeed(CrossState),
    Widener(WideState),
}

fn lp(freq: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::LowPass, freq, 0.0, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn hp(freq: f64, sr: f64) -> Coeffs {
    Coeffs::design(&BandParams::new(FilterType::HighPass, freq, 0.0, std::f64::consts::FRAC_1_SQRT_2), sr)
}

fn coef(ms: f64, sr: f64) -> f64 {
    (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp()
}

impl EffectState {
    pub fn new(spec: &EffectSpec, sr: f64) -> EffectState {
        match spec {
            EffectSpec::AudioUnit(_) => EffectState::Au,
            EffectSpec::Compressor(c) => EffectState::Compressor(CompState { p: *c, env: 0.0, att: coef(c.attack_ms, sr), rel: coef(c.release_ms, sr) }),
            EffectSpec::BassEnhancer(c) => EffectState::Bass(BassState {
                p: *c,
                lp: Default::default(),
                hp_a: Default::default(),
                hp_b: Default::default(),
                c_lp: lp(c.freq, sr),
                c_hp: hp(c.freq * 1.8, sr),
            }),
            EffectSpec::Crossfeed(c) => EffectState::Crossfeed(CrossState {
                p: *c,
                lp: Default::default(),
                c_lp: lp(c.cutoff, sr),
                gain: 10f64.powf(c.level_db / 20.0),
            }),
            EffectSpec::Widener(c) => EffectState::Widener(WideState { p: *c }),
            EffectSpec::Room(c) => EffectState::Room(*c),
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
                s.c_lp = lp(c.freq, sr);
                s.c_hp = hp(c.freq * 1.8, sr);
                true
            }
            (EffectState::Crossfeed(s), EffectSpec::Crossfeed(c)) => {
                s.p = *c;
                s.c_lp = lp(c.cutoff, sr);
                s.gain = 10f64.powf(c.level_db / 20.0);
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
            _ => false,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        match self {
            EffectState::Au | EffectState::Room(_) => (l, r),
            EffectState::Compressor(s) => {
                if !s.p.enabled {
                    return (l, r);
                }
                let level = l.abs().max(r.abs()) as f64;
                s.env = if level > s.env { s.env + (level - s.env) * (1.0 - s.att) } else { s.env * s.rel + level * (1.0 - s.rel) };
                let level_db = 20.0 * s.env.max(1e-9).log10();
                let over = level_db - s.p.threshold_db;
                let gr = if over > 0.0 { over * (1.0 - 1.0 / s.p.ratio.max(1.0)) } else { 0.0 };
                let g = 10f64.powf((s.p.makeup_db - gr) / 20.0) as f32;
                (l * g, r * g)
            }
            EffectState::Bass(s) => {
                if !s.p.enabled {
                    return (l, r);
                }
                let mut out = [l, r];
                for ch in 0..2 {
                    let x = out[ch];
                    let low = s.lp[ch].process(&s.c_lp, x);
                    let sat = (low * 4.0).tanh() * 0.25;
                    let h = s.hp_a[ch].process(&s.c_hp, sat);
                    let h = s.hp_b[ch].process(&s.c_hp, h);
                    out[ch] = x + h * (s.p.amount as f32) * 4.0;
                }
                (out[0], out[1])
            }
            EffectState::Crossfeed(s) => {
                if !s.p.enabled {
                    return (l, r);
                }
                let fl = s.lp[0].process(&s.c_lp, l);
                let fr = s.lp[1].process(&s.c_lp, r);
                let g = s.gain as f32;
                let norm = 1.0 / (1.0 + g);
                ((l + g * fr) * norm, (r + g * fl) * norm)
            }
            EffectState::Widener(s) => {
                if !s.p.enabled {
                    return (l, r);
                }
                let m = (l + r) * 0.5;
                let sd = (l - r) * 0.5 * s.p.width as f32;
                (m + sd, m - sd)
            }
        }
    }
}
