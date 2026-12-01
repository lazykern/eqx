use crate::biquad::{BandParams, BiquadState, ChannelMode, Coeffs};
use crate::effects::{BlockProcessor, EffectSpec, EffectState, MAX_AUS, MAX_EFFECTS};
use crate::room::Fdn;

pub const MAX_BANDS: usize = 64;
pub const MAX_CORRECTION_BANDS: usize = 32;
const MAX_TOTAL_BANDS: usize = MAX_BANDS + MAX_CORRECTION_BANDS;

/// Per-output-device correction (AutoEQ, imported file). Runs before the sound bands and is
/// never replaced by loading a preset.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Correction {
    pub name: String,
    pub enabled: bool,
    pub preamp_db: f64,
    pub bands: Vec<BandParams>,
}

impl Default for Correction {
    fn default() -> Self {
        Self { name: String::new(), enabled: true, preamp_db: 0.0, bands: Vec::new() }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EqSettings {
    pub bands: Vec<BandParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<Correction>,
    pub preamp_db: f64,
    #[serde(default)]
    pub auto_preamp: bool,
    pub balance: f64,
    pub limiter_ceiling_db: f64,
    pub bypass: bool,
    pub effects: Vec<EffectSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solo_band: Option<usize>,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { bands: Vec::new(), correction: None, preamp_db: 0.0, auto_preamp: false, balance: 0.0, limiter_ceiling_db: -0.3, bypass: false, effects: Vec::new(), solo_band: None }
    }
}

impl EqSettings {
    pub fn active_correction(&self) -> Option<&Correction> {
        self.correction.as_ref().filter(|c| c.enabled)
    }

    /// Correction bands followed by sound bands, in processing order.
    pub fn processing_bands(&self) -> impl Iterator<Item = &BandParams> {
        let corr = self.active_correction().map(|c| &c.bands[..c.bands.len().min(MAX_CORRECTION_BANDS)]).unwrap_or(&[]);
        corr.iter().chain(self.bands[..self.bands.len().min(MAX_BANDS)].iter())
    }

    /// Returns the effective preamp gain in dB, computing automatic clipping
    /// headroom across 20 Hz..20 kHz when `auto_preamp` is enabled.
    pub fn effective_preamp_db(&self, sample_rate: f64) -> f64 {
        if self.bypass {
            return 0.0;
        }
        if !self.auto_preamp {
            return self.preamp_db + self.active_correction().map_or(0.0, |c| c.preamp_db);
        }
        let coeffs: Vec<Coeffs> = self.processing_bands().map(|b| Coeffs::design(b, sample_rate)).collect();
        let mut max_boost = 0.0f64;
        for i in 0..128 {
            let t = i as f64 / 127.0;
            let f = 20.0 * (20_000.0f64 / 20.0).powf(t);
            let mag: f64 = coeffs.iter().map(|c| c.magnitude_db(f, sample_rate)).sum();
            if mag.is_finite() && mag > max_boost {
                max_boost = mag;
            }
        }
        (-max_boost).clamp(-24.0, 0.0)
    }
}

pub struct Chain {
    sample_rate: f64,
    coeffs: Vec<Coeffs>,
    target_coeffs: Vec<Coeffs>,
    channels: Vec<ChannelMode>,
    left: Vec<BiquadState>,
    right: Vec<BiquadState>,
    effects: Vec<EffectState>,
    fdn: Fdn,
    room_active: bool,
    aus: [Option<Box<dyn BlockProcessor>>; MAX_AUS],
    au_enabled: [bool; MAX_AUS],
    preamp: f32,
    target_preamp: f32,
    gain_l: f32,
    gain_r: f32,
    target_gain_l: f32,
    target_gain_r: f32,
    smooth_alpha: f32,
    block_alpha: f32,
    bypass: bool,
    processed_samples: u64,
    limiter: Limiter,
}

impl Chain {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(1000.0);
        let smooth_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        let block_alpha = (1.0 - (-16.0 / (0.005 * sr)).exp()) as f32;
        let mut c = Self {
            sample_rate,
            coeffs: Vec::with_capacity(MAX_TOTAL_BANDS),
            target_coeffs: Vec::with_capacity(MAX_TOTAL_BANDS),
            channels: Vec::with_capacity(MAX_TOTAL_BANDS),
            left: Vec::with_capacity(MAX_TOTAL_BANDS),
            right: Vec::with_capacity(MAX_TOTAL_BANDS),
            effects: Vec::with_capacity(MAX_EFFECTS),
            fdn: Fdn::new(),
            room_active: false,
            aus: std::array::from_fn(|_| None),
            au_enabled: [false; MAX_AUS],
            preamp: 1.0,
            target_preamp: 1.0,
            gain_l: 1.0,
            gain_r: 1.0,
            target_gain_l: 1.0,
            target_gain_r: 1.0,
            smooth_alpha,
            block_alpha,
            bypass: false,
            processed_samples: 0,
            limiter: Limiter::new(sample_rate, -0.3),
        };
        c.apply(&EqSettings::default());
        c
    }

    pub fn latency_samples(&self) -> usize {
        if self.bypass { 0 } else { self.limiter.lookahead_frames() }
    }

    pub fn take_limiter_gr_db(&mut self) -> f32 {
        self.limiter.take_block_gr_db()
    }

    pub fn apply(&mut self, s: &EqSettings) {
        self.bypass = s.bypass;
        let corr_n = if s.bypass { 0 } else { s.active_correction().map_or(0, |c| c.bands.len().min(MAX_CORRECTION_BANDS)) };
        let n = if s.bypass { 0 } else { corr_n + s.bands.len().min(MAX_BANDS) };
        let same_len = n == self.coeffs.len() && self.processed_samples > 0;
        self.target_coeffs.clear();
        self.channels.clear();
        let active_solo = s.solo_band.filter(|&i| i < s.bands.len().min(MAX_BANDS)).map(|i| i + corr_n);
        for (idx, b) in s.processing_bands().take(n).enumerate() {
            let c = if active_solo.is_some_and(|solo| solo != idx) {
                Coeffs::IDENTITY
            } else {
                Coeffs::design(b, self.sample_rate)
            };
            self.target_coeffs.push(c);
            self.channels.push(b.channel);
        }
        if !same_len {
            self.coeffs.clear();
            self.coeffs.extend_from_slice(&self.target_coeffs);
        }
        self.left.resize(n, BiquadState::default());
        self.right.resize(n, BiquadState::default());
        let m = if s.bypass { 0 } else { s.effects.len().min(MAX_EFFECTS) };
        self.effects.truncate(m);
        for (i, spec) in s.effects[..m].iter().enumerate() {
            if i < self.effects.len() {
                if !self.effects[i].update(spec, self.sample_rate) {
                    self.effects[i] = EffectState::new(spec, self.sample_rate);
                }
            } else {
                self.effects.push(EffectState::new(spec, self.sample_rate));
            }
        }
        self.au_enabled = [false; MAX_AUS];
        let mut k = 0;
        for spec in s.effects[..m].iter() {
            if let EffectSpec::AudioUnit(a) = spec {
                if k < MAX_AUS {
                    self.au_enabled[k] = a.enabled;
                }
                k += 1;
            }
        }
        let room = self.effects.iter().find_map(|e| if let EffectState::Room(p) = e { Some(*p) } else { None });
        match room {
            Some(p) if p.enabled => {
                self.fdn.set_params(&p, self.sample_rate);
                self.room_active = true;
            }
            _ => {
                if self.room_active {
                    self.fdn.reset();
                }
                self.room_active = false;
            }
        }
        let eff_preamp = s.effective_preamp_db(self.sample_rate);
        self.target_preamp = if s.bypass { 1.0 } else { db_to_lin(eff_preamp) as f32 };
        let (l, r) = balance_gains(if s.bypass { 0.0 } else { s.balance });
        self.target_gain_l = l;
        self.target_gain_r = r;
        if self.processed_samples == 0 || s.bypass {
            self.preamp = self.target_preamp;
            self.gain_l = self.target_gain_l;
            self.gain_r = self.target_gain_r;
        }
        self.limiter.set_ceiling_db(s.limiter_ceiling_db);
    }

    pub fn process_stereo(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let mut tmp = [0f32; 1024];
        let mut i = 0;
        while i < n {
            let len = (n - i).min(512);
            for k in 0..len {
                tmp[2 * k] = l[i + k];
                tmp[2 * k + 1] = r[i + k];
            }
            self.process_interleaved(&mut tmp[..2 * len]);
            for k in 0..len {
                l[i + k] = tmp[2 * k];
                r[i + k] = tmp[2 * k + 1];
            }
            i += len;
        }
    }

    pub fn install_processor(&mut self, slot: usize, p: Option<Box<dyn BlockProcessor>>) -> Option<Box<dyn BlockProcessor>> {
        match self.aus.get_mut(slot) {
            Some(s) => std::mem::replace(s, p),
            None => p,
        }
    }

    pub fn process_interleaved(&mut self, buf: &mut [f32]) {
        if self.bypass {
            self.processed_samples += (buf.len() / 2) as u64;
            return;
        }
        let frames = buf.as_chunks_mut::<2>().0;
        let alpha = self.smooth_alpha;
        let b_alpha = self.block_alpha as f64;
        for (idx, frame) in frames.iter_mut().enumerate() {
            if idx & 15 == 0 {
                for (c, tc) in self.coeffs.iter_mut().zip(self.target_coeffs.iter()) {
                    c.b0 += (tc.b0 - c.b0) * b_alpha;
                    c.b1 += (tc.b1 - c.b1) * b_alpha;
                    c.b2 += (tc.b2 - c.b2) * b_alpha;
                    c.a1 += (tc.a1 - c.a1) * b_alpha;
                    c.a2 += (tc.a2 - c.a2) * b_alpha;
                }
            }
            self.preamp += (self.target_preamp - self.preamp) * alpha;
            let mut a = frame[0] * self.preamp;
            let mut b = frame[1] * self.preamp;
            for (k, c) in self.coeffs.iter().enumerate() {
                match self.channels[k] {
                    ChannelMode::Stereo => {
                        a = self.left[k].process(c, a);
                        b = self.right[k].process(c, b);
                    }
                    ChannelMode::Left => {
                        a = self.left[k].process(c, a);
                    }
                    ChannelMode::Right => {
                        b = self.right[k].process(c, b);
                    }
                    ChannelMode::Mid => {
                        let m = (a + b) * 0.5;
                        let s = (a - b) * 0.5;
                        let m2 = self.left[k].process(c, m);
                        a = m2 + s;
                        b = m2 - s;
                    }
                    ChannelMode::Side => {
                        let m = (a + b) * 0.5;
                        let s = (a - b) * 0.5;
                        let s2 = self.right[k].process(c, s);
                        a = m + s2;
                        b = m - s2;
                    }
                }
            }
            for e in self.effects.iter_mut() {
                (a, b) = match e {
                    EffectState::Room(_) if self.room_active => self.fdn.process(a, b),
                    _ => e.process(a, b),
                };
            }
            frame[0] = a;
            frame[1] = b;
        }
        for k in 0..MAX_AUS {
            if self.au_enabled[k]
                && let Some(p) = self.aus[k].as_mut() {
                    p.process(buf);
                }
        }
        for frame in buf.as_chunks_mut::<2>().0 {
            self.gain_l += (self.target_gain_l - self.gain_l) * alpha;
            self.gain_r += (self.target_gain_r - self.gain_r) * alpha;
            let a = frame[0] * self.gain_l;
            let b = frame[1] * self.gain_r;
            let (oa, ob) = self.limiter.process_frame(a, b);
            frame[0] = oa;
            frame[1] = ob;
        }
        self.processed_samples += (buf.len() / 2) as u64;
    }

    pub fn reset(&mut self) {
        self.left.iter_mut().for_each(BiquadState::reset);
        self.right.iter_mut().for_each(BiquadState::reset);
        self.coeffs.copy_from_slice(&self.target_coeffs);
        self.preamp = self.target_preamp;
        self.gain_l = self.target_gain_l;
        self.gain_r = self.target_gain_r;
        self.processed_samples = 0;
        self.limiter.reset();
        self.fdn.reset();
    }
}

pub fn db_to_lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

pub fn balance_gains(balance: f64) -> (f32, f32) {
    let b = balance.clamp(-1.0, 1.0);
    let l = if b > 0.0 { 1.0 - b } else { 1.0 };
    let r = if b < 0.0 { 1.0 + b } else { 1.0 };
    (l as f32, r as f32)
}

pub struct Limiter {
    ceiling: f32,
    gain: f32,
    attack: f32,
    release: f32,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    cursor: usize,
    lookahead: usize,
    hold_gain: f32,
    hold_rem: usize,
    min_gain: f32,
}

impl Limiter {
    pub fn new(sample_rate: f64, ceiling_db: f64) -> Self {
        let sr = sample_rate.max(1000.0);
        let lookahead = ((0.003 * sr).round() as usize).clamp(1, 256);
        let attack = (1.0 - (-3.0 / lookahead as f64).exp()) as f32;
        let release_s = 0.080;
        Self {
            ceiling: db_to_lin(ceiling_db) as f32,
            gain: 1.0,
            attack,
            release: (-1.0 / (release_s * sr)).exp() as f32,
            delay_l: vec![0.0; lookahead],
            delay_r: vec![0.0; lookahead],
            cursor: 0,
            lookahead,
            hold_gain: 1.0,
            hold_rem: 0,
            min_gain: 1.0,
        }
    }

    pub fn lookahead_frames(&self) -> usize {
        self.lookahead
    }

    pub fn set_ceiling_db(&mut self, db: f64) {
        self.ceiling = db_to_lin(db) as f32;
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        let in_l = if l.is_finite() { l } else { 0.0 };
        let in_r = if r.is_finite() { r } else { 0.0 };
        let in_peak = in_l.abs().max(in_r.abs());
        let needed_in = if in_peak > self.ceiling { self.ceiling / in_peak } else { 1.0 };
        if needed_in <= self.hold_gain || self.hold_rem == 0 {
            self.hold_gain = needed_in;
            self.hold_rem = self.lookahead;
        } else {
            self.hold_rem -= 1;
        }
        let target = self.hold_gain.min(needed_in);
        if target < self.gain {
            self.gain += (target - self.gain) * self.attack;
        } else {
            self.gain = target + (self.gain - target) * self.release;
            if self.gain > 1.0 {
                self.gain = 1.0;
            }
        }
        let out_l = self.delay_l[self.cursor];
        let out_r = self.delay_r[self.cursor];
        self.delay_l[self.cursor] = in_l;
        self.delay_r[self.cursor] = in_r;
        self.cursor = (self.cursor + 1) % self.lookahead;
        let out_peak = out_l.abs().max(out_r.abs());
        let needed_out = if out_peak > self.ceiling { self.ceiling / out_peak } else { 1.0 };
        if needed_out < self.gain {
            self.gain = needed_out;
        }
        if self.gain < self.min_gain {
            self.min_gain = self.gain;
        }
        (out_l * self.gain, out_r * self.gain)
    }

    #[inline]
    pub fn gain_for(&mut self, peak: f32) -> f32 {
        let peak = if peak.is_finite() { peak } else { 0.0 };
        let needed = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        if needed < self.gain {
            self.gain = needed;
        } else {
            self.gain = needed + (self.gain - needed) * self.release;
            if self.gain > 1.0 {
                self.gain = 1.0;
            }
        }
        if self.gain < self.min_gain {
            self.min_gain = self.gain;
        }
        self.gain
    }

    pub fn take_block_gr_db(&mut self) -> f32 {
        let g = self.min_gain;
        self.min_gain = 1.0;
        if g < 0.9999 { (20.0 * g.log10()).clamp(-60.0, 0.0) } else { 0.0 }
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
        self.hold_gain = 1.0;
        self.hold_rem = 0;
        self.min_gain = 1.0;
        self.cursor = 0;
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
    }
}
