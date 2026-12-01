use crate::biquad::{BandParams, BiquadState, ChannelMode, Coeffs, FilterType, ResponsePoint};
use crate::denormal::FlushDenormals;
use crate::effects::{EffectSpec, EffectState, MAX_EFFECTS};

pub const MAX_BANDS: usize = 64;
pub const MAX_CORRECTION_BANDS: usize = 32;

const CHUNK: usize = 256;
const COEFF_EPS: f64 = 1e-9;
const FADE_S: f64 = 0.015;
const GRID: usize = 128;

/// Per-output-device correction (AutoEq, imported file). Runs before the sound bands and is
/// never replaced by loading a preset.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Correction {
    pub name: String,
    pub enabled: bool,
    pub preamp_db: f64,
    pub bands: Vec<BandParams>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(flatten)]
    pub adjust: CorrectionAdjust,
}

impl Default for Correction {
    fn default() -> Self {
        Self { name: String::new(), enabled: true, preamp_db: 0.0, bands: Vec::new(), source: String::new(), path: String::new(), adjust: CorrectionAdjust::default() }
    }
}

pub const CORRECTION_EXTRA_BANDS: usize = 2;
pub const KEEP_BASS_BELOW_HZ: f64 = 250.0;
pub const BASS_SHELF_HZ: f64 = 105.0;
pub const BASS_SHELF_Q: f64 = 0.7;
pub const TILT_PIVOT_HZ: f64 = 1000.0;
pub const STRENGTH_RANGE: (f64, f64) = (0.0, 100.0);
pub const BASS_RANGE: (f64, f64) = (-6.0, 12.0);
pub const TILT_RANGE: (f64, f64) = (-6.0, 6.0);

/// Listening adjustments on top of a correction. `tilt_db` is the level at the treble end
/// (and minus it at the bass end) of a first-order tilt pivoting at 1 kHz.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CorrectionAdjust {
    #[serde(skip_serializing_if = "is_full")]
    pub strength: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub bass_db: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub tilt_db: f64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_bass: bool,
}

fn is_full(v: &f64) -> bool {
    *v == 100.0
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Default for CorrectionAdjust {
    fn default() -> Self {
        Self { strength: 100.0, bass_db: 0.0, tilt_db: 0.0, keep_bass: false }
    }
}

impl CorrectionAdjust {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn clamped(self) -> Self {
        Self {
            strength: self.strength.clamp(STRENGTH_RANGE.0, STRENGTH_RANGE.1),
            bass_db: self.bass_db.clamp(BASS_RANGE.0, BASS_RANGE.1),
            tilt_db: self.tilt_db.clamp(TILT_RANGE.0, TILT_RANGE.1),
            keep_bass: self.keep_bass,
        }
    }
}

fn has_gain(kind: FilterType) -> bool {
    matches!(kind, FilterType::Peak | FilterType::LowShelf | FilterType::HighShelf | FilterType::TiltShelf)
}

impl Correction {
    fn scale(&self) -> f64 {
        (self.adjust.strength / 100.0).clamp(0.0, 1.0)
    }

    fn effective_band(&self, b: &BandParams) -> BandParams {
        let mut e = *b;
        let low = b.kind == FilterType::LowShelf || (b.freq < KEEP_BASS_BELOW_HZ && !matches!(b.kind, FilterType::HighShelf | FilterType::LowPass));
        let k = if self.adjust.keep_bass && low { 0.0 } else { self.scale() };
        if has_gain(b.kind) {
            e.gain_db *= k;
        } else if k == 0.0 {
            e.enabled = false;
        }
        e
    }

    /// The filters that actually run: every stored band in place (scaled, or neutral when
    /// dropped, so positions never shift), then the bass shelf and the tilt when either is set.
    pub fn effective_bands(&self) -> impl Iterator<Item = BandParams> + '_ {
        let a = self.adjust;
        let extra = (a.bass_db != 0.0 || a.tilt_db != 0.0).then(|| {
            [BandParams::new(FilterType::LowShelf, BASS_SHELF_HZ, a.bass_db, BASS_SHELF_Q), BandParams::new(FilterType::TiltShelf, TILT_PIVOT_HZ, 2.0 * a.tilt_db, 0.7)]
        });
        self.bands[..self.bands.len().min(MAX_CORRECTION_BANDS)].iter().map(|b| self.effective_band(b)).chain(extra.into_iter().flatten())
    }

    /// The stored preamp scaled by strength, minus headroom for the boost the bass shelf and
    /// the tilt can add at either end of the range.
    pub fn effective_preamp_db(&self) -> f64 {
        let a = self.adjust;
        let low_end = a.bass_db.max(0.0) + (-a.tilt_db).max(0.0);
        let high_end = a.tilt_db.max(0.0);
        self.preamp_db * self.scale() - low_end.max(high_end)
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
    #[serde(default, deserialize_with = "crate::effects::deserialize_effects")]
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

    fn correction_bands(&self) -> impl Iterator<Item = BandParams> + '_ {
        self.active_correction().into_iter().flat_map(Correction::effective_bands)
    }

    fn sound_bands(&self) -> &[BandParams] {
        &self.bands[..self.bands.len().min(MAX_BANDS)]
    }

    /// Correction bands followed by sound bands, in processing order.
    pub fn processing_bands(&self) -> impl Iterator<Item = BandParams> + '_ {
        self.correction_bands().chain(self.sound_bands().iter().copied())
    }

    fn manual_preamp_db(&self) -> f64 {
        self.preamp_db + self.active_correction().map_or(0.0, Correction::effective_preamp_db)
    }

    /// Returns the effective preamp gain in dB, computing automatic clipping
    /// headroom across 20 Hz..20 kHz when `auto_preamp` is enabled.
    pub fn effective_preamp_db(&self, sample_rate: f64) -> f64 {
        if self.bypass {
            return 0.0;
        }
        if !self.auto_preamp {
            return self.manual_preamp_db();
        }
        let grid = response_grid(sample_rate);
        let mut acc = [0.0; GRID];
        for b in self.processing_bands() {
            add_response(&mut acc, &Coeffs::design(&b, sample_rate), &grid);
        }
        headroom_db(&acc)
    }
}

fn response_grid(sample_rate: f64) -> [ResponsePoint; GRID] {
    std::array::from_fn(|i| {
        let t = i as f64 / (GRID - 1) as f64;
        ResponsePoint::new(20.0 * (20_000.0f64 / 20.0).powf(t), sample_rate)
    })
}

fn add_response(acc: &mut [f64; GRID], c: &Coeffs, grid: &[ResponsePoint; GRID]) {
    for (a, p) in acc.iter_mut().zip(grid) {
        *a += c.magnitude_db_at(p);
    }
}

fn headroom_db(acc: &[f64; GRID]) -> f64 {
    let max_boost = acc.iter().copied().filter(|m| m.is_finite()).fold(0.0f64, f64::max);
    (-max_boost).clamp(-24.0, 0.0)
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ramp(cur: f32, target: f32, step: f32) -> f32 {
    if target > cur { (cur + step).min(target) } else { (cur - step).max(target) }
}

#[derive(Clone, Copy)]
struct Band {
    cur: Coeffs,
    want: Coeffs,
    mode: ChannelMode,
    want_mode: ChannelMode,
    live: bool,
    l: BiquadState,
    r: BiquadState,
}

/// Same poles as `c`, zeros cancelling them: unity response. Gliding between `c` and this
/// moves only the numerator, which equals crossfading the filter output with its input.
fn thru(c: &Coeffs) -> Coeffs {
    Coeffs { b0: 1.0, b1: c.a1, b2: c.a2, a1: c.a1, a2: c.a2 }
}

/// A fixed-capacity list of biquads matched by position. New bands fade in from
/// pass-through, removed bands fade out to pass-through before being dropped, and a
/// channel-mode change fades out, switches routing, then fades back in.
struct Bank(Vec<Band>);

impl Bank {
    fn new(cap: usize) -> Self {
        Self(Vec::with_capacity(cap))
    }

    fn set(&mut self, i: usize, c: Coeffs, mode: ChannelMode, snap: bool) {
        if let Some(b) = self.0.get_mut(i) {
            b.want = c;
            b.want_mode = mode;
            b.live = true;
            if snap {
                if b.mode != mode {
                    b.l.reset();
                    b.r.reset();
                }
                b.cur = c;
                b.mode = mode;
            }
        } else {
            let cur = if snap { c } else { thru(&c) };
            self.0.push(Band { cur, want: c, mode, want_mode: mode, live: true, l: BiquadState::default(), r: BiquadState::default() });
        }
    }

    fn retire_from(&mut self, n: usize, snap: bool) {
        if snap {
            self.0.truncate(n);
            return;
        }
        for b in self.0.iter_mut().skip(n) {
            b.live = false;
            b.want = thru(&b.want);
            b.want_mode = b.mode;
        }
    }

    fn glide(&mut self, a: f64) {
        for b in self.0.iter_mut() {
            let switching = b.mode != b.want_mode;
            let target = if switching { thru(&b.cur) } else { b.want };
            if b.cur.glide_to(&target, a, COEFF_EPS) && switching {
                b.mode = b.want_mode;
                b.l.reset();
                b.r.reset();
            }
        }
        while self.0.last().is_some_and(|b| !b.live && b.cur == b.want) {
            self.0.pop();
        }
    }

    fn snap(&mut self) {
        while self.0.last().is_some_and(|b| !b.live) {
            self.0.pop();
        }
        for b in self.0.iter_mut() {
            b.cur = b.want;
            b.mode = b.want_mode;
            b.l.reset();
            b.r.reset();
        }
    }

    #[inline]
    fn process(&mut self, mut a: f32, mut b: f32) -> (f32, f32) {
        for band in self.0.iter_mut() {
            let c = &band.cur;
            match band.mode {
                ChannelMode::Stereo => {
                    a = band.l.process(c, a);
                    b = band.r.process(c, b);
                }
                ChannelMode::Left => {
                    a = band.l.process(c, a);
                }
                ChannelMode::Right => {
                    b = band.r.process(c, b);
                }
                ChannelMode::Mid => {
                    let m = (a + b) * 0.5;
                    let s = (a - b) * 0.5;
                    let m2 = band.l.process(c, m);
                    a = m2 + s;
                    b = m2 - s;
                }
                ChannelMode::Side => {
                    let m = (a + b) * 0.5;
                    let s = (a - b) * 0.5;
                    let s2 = band.r.process(c, s);
                    a = m + s2;
                    b = m - s2;
                }
            }
        }
        (a, b)
    }
}

/// One entry of the effect list. `on` is the fade position; a kind change at this position
/// fades the old effect out, swaps in `next`, then fades it in.
struct FxSlot {
    st: EffectState,
    next: Option<EffectState>,
    on: f32,
    want_on: bool,
    live: bool,
}

impl FxSlot {
    fn target(&self) -> f32 {
        if self.live && self.want_on && self.next.is_none() { 1.0 } else { 0.0 }
    }
}

pub struct Chain {
    sample_rate: f64,
    grid: [ResponsePoint; GRID],
    corr: Bank,
    sound: Bank,
    fx: Vec<FxSlot>,
    preamp: f32,
    target_preamp: f32,
    gain_l: f32,
    gain_r: f32,
    target_gain_l: f32,
    target_gain_r: f32,
    smooth_alpha: f32,
    block_alpha: f64,
    fade_step: f32,
    bypass: bool,
    wet: f32,
    tick: usize,
    processed_samples: u64,
    limiter: Limiter,
}

impl Chain {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(1000.0);
        let smooth_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        let block_alpha = 1.0 - (-16.0 / (0.005 * sr)).exp();
        let mut c = Self {
            sample_rate,
            grid: response_grid(sample_rate),
            corr: Bank::new(MAX_CORRECTION_BANDS + CORRECTION_EXTRA_BANDS),
            sound: Bank::new(MAX_BANDS),
            fx: Vec::with_capacity(MAX_EFFECTS),
            preamp: 1.0,
            target_preamp: 1.0,
            gain_l: 1.0,
            gain_r: 1.0,
            target_gain_l: 1.0,
            target_gain_r: 1.0,
            smooth_alpha,
            block_alpha,
            fade_step: (1.0 / (FADE_S * sr)) as f32,
            bypass: false,
            wet: 1.0,
            tick: 0,
            processed_samples: 0,
            limiter: Limiter::new(sample_rate, -0.3),
        };
        c.apply(&EqSettings::default());
        c
    }

    pub fn latency_samples(&self) -> usize {
        self.limiter.lookahead_frames()
    }

    pub fn take_limiter_gr_db(&mut self) -> f32 {
        self.limiter.take_block_gr_db()
    }

    pub fn apply(&mut self, s: &EqSettings) {
        let fresh = self.processed_samples == 0;
        let sr = self.sample_rate;
        self.bypass = s.bypass;

        let solo = s.solo_band.filter(|&i| i < s.sound_bands().len());
        let mut response = [0.0; GRID];
        let mut corr_len = 0;
        for (i, b) in s.correction_bands().enumerate() {
            corr_len = i + 1;
            let c = Coeffs::design(&b, sr);
            if s.auto_preamp {
                add_response(&mut response, &c, &self.grid);
            }
            self.corr.set(i, if solo.is_some() { thru(&c) } else { c }, b.channel, fresh);
        }
        self.corr.retire_from(corr_len, fresh);
        let sound = s.sound_bands();
        for (i, b) in sound.iter().enumerate() {
            let c = Coeffs::design(b, sr);
            if s.auto_preamp {
                add_response(&mut response, &c, &self.grid);
            }
            self.sound.set(i, if solo.is_some_and(|k| k != i) { thru(&c) } else { c }, b.channel, fresh);
        }
        self.sound.retire_from(sound.len(), fresh);

        let m = s.effects.len().min(MAX_EFFECTS);
        for (i, spec) in s.effects[..m].iter().enumerate() {
            let want_on = spec.enabled();
            if i == self.fx.len() {
                let on = if fresh && want_on { 1.0 } else { 0.0 };
                self.fx.push(FxSlot { st: EffectState::new(spec, sr), next: None, on, want_on, live: true });
                continue;
            }
            let slot = &mut self.fx[i];
            let silent = slot.on == 0.0;
            slot.live = true;
            slot.want_on = want_on;
            if let Some(next) = slot.next.as_mut() {
                if !next.update(spec, sr) {
                    *next = EffectState::new(spec, sr);
                }
            } else if !slot.st.update(spec, sr) {
                if silent || fresh {
                    slot.st = EffectState::new(spec, sr);
                } else {
                    slot.next = Some(EffectState::new(spec, sr));
                }
            } else if silent && want_on {
                slot.st = EffectState::new(spec, sr);
            }
            if fresh {
                if let Some(next) = slot.next.take() {
                    slot.st = next;
                }
                slot.on = if want_on { 1.0 } else { 0.0 };
            }
        }
        for slot in self.fx.iter_mut().skip(m) {
            slot.live = false;
            slot.next = None;
        }
        if fresh {
            self.fx.truncate(m);
        }

        let preamp_db = if s.auto_preamp { headroom_db(&response) } else { s.manual_preamp_db() };
        self.target_preamp = db_to_lin(preamp_db) as f32;
        (self.target_gain_l, self.target_gain_r) = balance_gains(s.balance);
        if fresh {
            self.snap_levels();
        }
        self.limiter.set_ceiling_db(s.limiter_ceiling_db);
    }

    fn snap_levels(&mut self) {
        self.preamp = self.target_preamp;
        self.gain_l = self.target_gain_l;
        self.gain_r = self.target_gain_r;
        self.wet = if self.bypass { 0.0 } else { 1.0 };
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

    pub fn process_interleaved(&mut self, buf: &mut [f32]) {
        let _ftz = FlushDenormals::new();
        let len = buf.len() & !1;
        for chunk in buf[..len].chunks_mut(CHUNK * 2) {
            self.process_chunk(chunk);
        }
    }

    fn process_chunk(&mut self, buf: &mut [f32]) {
        let frames = buf.len() / 2;
        let mut dry = [0f32; CHUNK * 2];
        dry[..buf.len()].copy_from_slice(buf);
        let alpha = self.smooth_alpha;
        let step = self.fade_step;
        for frame in buf.as_chunks_mut::<2>().0 {
            if self.tick & 15 == 0 {
                self.corr.glide(self.block_alpha);
                self.sound.glide(self.block_alpha);
            }
            self.tick = self.tick.wrapping_add(1);
            self.preamp += (self.target_preamp - self.preamp) * alpha;
            let (a, b) = self.corr.process(frame[0] * self.preamp, frame[1] * self.preamp);
            let (mut a, mut b) = self.sound.process(a, b);
            for slot in self.fx.iter_mut() {
                let target = slot.target();
                if slot.on == 0.0 {
                    if let Some(next) = slot.next.take() {
                        slot.st = next;
                        continue;
                    }
                    if target == 0.0 {
                        continue;
                    }
                }
                slot.on = ramp(slot.on, target, step);
                let (wa, wb) = slot.st.render(a, b);
                if slot.on >= 1.0 {
                    (a, b) = (wa, wb);
                } else {
                    let g = smoothstep(slot.on);
                    a += (wa - a) * g;
                    b += (wb - b) * g;
                }
            }
            frame[0] = a;
            frame[1] = b;
        }
        while self.fx.last().is_some_and(|f| !f.live && f.on == 0.0) {
            self.fx.pop();
        }
        let wet_target = if self.bypass { 0.0 } else { 1.0 };
        for (f, d) in buf.as_chunks_mut::<2>().0.iter_mut().zip(dry.as_chunks::<2>().0) {
            self.gain_l += (self.target_gain_l - self.gain_l) * alpha;
            self.gain_r += (self.target_gain_r - self.gain_r) * alpha;
            let (oa, ob, da, db) = self.limiter.process_frame_with_dry(f[0] * self.gain_l, f[1] * self.gain_r, d[0], d[1]);
            self.wet = ramp(self.wet, wet_target, step);
            (f[0], f[1]) = if self.wet >= 1.0 {
                (oa, ob)
            } else if self.wet <= 0.0 {
                (da, db)
            } else {
                let g = smoothstep(self.wet);
                (da + (oa - da) * g, db + (ob - db) * g)
            };
        }
        self.processed_samples += frames as u64;
    }

    pub fn reset(&mut self) {
        self.corr.snap();
        self.sound.snap();
        for slot in self.fx.iter_mut() {
            if let Some(next) = slot.next.take() {
                slot.st = next;
            }
            slot.on = slot.target();
        }
        self.fx.retain(|f| f.live);
        self.snap_levels();
        self.processed_samples = 0;
        self.limiter.reset();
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
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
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
            dry_l: vec![0.0; lookahead],
            dry_r: vec![0.0; lookahead],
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
        let (a, b, _, _) = self.process_frame_with_dry(l, r, 0.0, 0.0);
        (a, b)
    }

    #[inline]
    pub fn process_frame_with_dry(&mut self, l: f32, r: f32, dry_l: f32, dry_r: f32) -> (f32, f32, f32, f32) {
        let dl = std::mem::replace(&mut self.dry_l[self.cursor], if dry_l.is_finite() { dry_l } else { 0.0 });
        let dr = std::mem::replace(&mut self.dry_r[self.cursor], if dry_r.is_finite() { dry_r } else { 0.0 });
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
        (out_l * self.gain, out_r * self.gain, dl, dr)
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
        self.dry_l.fill(0.0);
        self.dry_r.fill(0.0);
    }
}
