use crate::biquad::{BandParams, BiquadState, Coeffs};
use crate::effects::{BlockProcessor, EffectSpec, EffectState, MAX_AUS, MAX_EFFECTS};
use crate::room::Fdn;

pub const MAX_BANDS: usize = 64;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EqSettings {
    pub bands: Vec<BandParams>,
    pub preamp_db: f64,
    pub balance: f64,
    pub limiter_ceiling_db: f64,
    pub bypass: bool,
    pub effects: Vec<EffectSpec>,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { bands: Vec::new(), preamp_db: 0.0, balance: 0.0, limiter_ceiling_db: -0.3, bypass: false, effects: Vec::new() }
    }
}

pub struct Chain {
    sample_rate: f64,
    coeffs: Vec<Coeffs>,
    left: Vec<BiquadState>,
    right: Vec<BiquadState>,
    effects: Vec<EffectState>,
    fdn: Fdn,
    room_active: bool,
    aus: [Option<Box<dyn BlockProcessor>>; MAX_AUS],
    au_enabled: [bool; MAX_AUS],
    preamp: f32,
    gain_l: f32,
    gain_r: f32,
    limiter: Limiter,
}

impl Chain {
    pub fn new(sample_rate: f64) -> Self {
        let mut c = Self {
            sample_rate,
            coeffs: Vec::with_capacity(MAX_BANDS),
            left: Vec::with_capacity(MAX_BANDS),
            right: Vec::with_capacity(MAX_BANDS),
            effects: Vec::with_capacity(MAX_EFFECTS),
            fdn: Fdn::new(),
            room_active: false,
            aus: std::array::from_fn(|_| None),
            au_enabled: [false; MAX_AUS],
            preamp: 1.0,
            gain_l: 1.0,
            gain_r: 1.0,
            limiter: Limiter::new(sample_rate, -0.3),
        };
        c.apply(&EqSettings::default());
        c
    }

    pub fn apply(&mut self, s: &EqSettings) {
        let n = if s.bypass { 0 } else { s.bands.len().min(MAX_BANDS) };
        self.coeffs.clear();
        self.coeffs.extend(s.bands[..n].iter().map(|b| Coeffs::design(b, self.sample_rate)));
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
        self.preamp = if s.bypass { 1.0 } else { db_to_lin(s.preamp_db) as f32 };
        let (l, r) = balance_gains(if s.bypass { 0.0 } else { s.balance });
        self.gain_l = l;
        self.gain_r = r;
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
        for frame in buf.as_chunks_mut::<2>().0 {
            let mut a = frame[0] * self.preamp;
            let mut b = frame[1] * self.preamp;
            for (k, c) in self.coeffs.iter().enumerate() {
                a = self.left[k].process(c, a);
                b = self.right[k].process(c, b);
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
            let a = frame[0] * self.gain_l;
            let b = frame[1] * self.gain_r;
            let g = self.limiter.gain_for(a.abs().max(b.abs()));
            frame[0] = a * g;
            frame[1] = b * g;
        }
    }

    pub fn reset(&mut self) {
        self.left.iter_mut().for_each(BiquadState::reset);
        self.right.iter_mut().for_each(BiquadState::reset);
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
    release: f32,
}

impl Limiter {
    pub fn new(sample_rate: f64, ceiling_db: f64) -> Self {
        let release_s = 0.080;
        Self {
            ceiling: db_to_lin(ceiling_db) as f32,
            gain: 1.0,
            release: (-1.0 / (release_s * sample_rate)).exp() as f32,
        }
    }

    pub fn set_ceiling_db(&mut self, db: f64) {
        self.ceiling = db_to_lin(db) as f32;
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
        self.gain
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
    }
}
