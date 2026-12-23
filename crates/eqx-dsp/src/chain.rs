use crate::biquad::{BandParams, BiquadState, ChannelMode, Coeffs, FilterType, ResponsePoint};
use crate::denormal::FlushDenormals;
use crate::effects::{BlockProcessor, EffectSpec, EffectState, FX_LATENCY, MAX_AUS, MAX_EFFECTS};
use crate::oversample::Factor;
use crate::update::ChainUpdate;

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

fn default_true() -> bool {
    true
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
    #[serde(default)]
    pub ab_loudness_match: bool,
    pub eq_bypass: bool,
    pub effects_bypass: bool,
    #[serde(default, deserialize_with = "crate::effects::deserialize_effects")]
    pub effects: Vec<EffectSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solo_band: Option<usize>,
    /// Solve a standard graphic band set for filter gains that make the response pass through
    /// each slider value. Stored gains stay the slider targets; `for_engine` resolves them.
    #[serde(default = "default_true")]
    pub graphic_compensation: bool,
    /// Live-only output trim from level-matched compare; never persisted.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub trim_db: f64,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { bands: Vec::new(), correction: None, preamp_db: 0.0, auto_preamp: false, balance: 0.0, limiter_ceiling_db: -0.3, bypass: false, ab_loudness_match: false, eq_bypass: false, effects_bypass: false, effects: Vec::new(), solo_band: None, graphic_compensation: true, trim_db: 0.0 }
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

    /// The gains the sound bands run with at `sample_rate`, index for index, when graphic
    /// compensation is on and the bands hold a standard graphic set.
    pub fn graphic_gains(&self, sample_rate: f64) -> Option<Vec<f64>> {
        if !self.graphic_compensation {
            return None;
        }
        crate::graphic::compensated_gains(self.sound_bands(), sample_rate)
    }

    /// The sound bands as they run, with compensated graphic gains.
    pub fn effective_sound_bands(&self, sample_rate: f64) -> Vec<BandParams> {
        let mut bands = self.sound_bands().to_vec();
        if let Some(gains) = self.graphic_gains(sample_rate) {
            for (b, g) in bands.iter_mut().zip(gains) {
                b.gain_db = g;
            }
        }
        bands
    }

    /// Correction bands followed by the effective sound bands, in processing order.
    pub fn processing_bands(&self, sample_rate: f64) -> impl Iterator<Item = BandParams> + '_ {
        let sound = if self.eq_bypass { Vec::new() } else { self.effective_sound_bands(sample_rate) };
        self.correction_bands().chain(sound)
    }

    /// The settings to hand the engine: graphic compensation resolved into literal band gains,
    /// so `Chain::apply` on the audio thread never solves anything.
    pub fn for_engine(&self, sample_rate: f64) -> EqSettings {
        let mut s = self.clone();
        if !self.eq_bypass && let Some(gains) = self.graphic_gains(sample_rate) {
            for (b, g) in s.bands.iter_mut().zip(gains) {
                b.gain_db = g;
            }
        }
        s.graphic_compensation = false;
        s
    }

    fn manual_preamp_db(&self) -> f64 {
        let sound = if self.eq_bypass { 0.0 } else { self.preamp_db };
        sound + self.active_correction().map_or(0.0, Correction::effective_preamp_db)
    }

    /// Returns the effective preamp gain in dB, computing automatic clipping
    /// headroom across 20 Hz..20 kHz when `auto_preamp` is enabled.
    pub fn effective_preamp_db(&self, sample_rate: f64) -> f64 {
        if self.bypass {
            return 0.0;
        }
        if self.eq_bypass || !self.auto_preamp {
            return self.manual_preamp_db();
        }
        auto_headroom_db(self.processing_bands(sample_rate), sample_rate, &response_grid(sample_rate))
    }
}

fn response_grid(sample_rate: f64) -> [ResponsePoint; GRID] {
    std::array::from_fn(|i| {
        let t = i as f64 / (GRID - 1) as f64;
        ResponsePoint::new(20.0 * (20_000.0f64 / 20.0).powf(t), sample_rate)
    })
}

const MAX_RESPONSE_BANDS: usize = MAX_BANDS + MAX_CORRECTION_BANDS + CORRECTION_EXTRA_BANDS;
const AUDIBLE_LO: f64 = 20.0;
const AUDIBLE_HI: f64 = 20_000.0;

fn channel_mask(mode: ChannelMode) -> u8 {
    match mode {
        ChannelMode::Left => 0b01,
        ChannelMode::Right => 0b10,
        ChannelMode::Stereo | ChannelMode::Mid | ChannelMode::Side => 0b11,
    }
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

/// Headroom for the worst of the left and right channel responses, checked on the log grid
/// and again at every enabled band's centre so narrow peaks are not missed. Mid and side
/// bands count for both channels.
fn auto_headroom_db(bands: impl Iterator<Item = BandParams>, sample_rate: f64, grid: &[ResponsePoint; GRID]) -> f64 {
    let mut coeffs = [(Coeffs::IDENTITY, 0u8, 0.0f64); MAX_RESPONSE_BANDS];
    let mut n = 0;
    for b in bands.filter(|b| b.enabled).take(MAX_RESPONSE_BANDS) {
        coeffs[n] = (Coeffs::design(&b, sample_rate), channel_mask(b.channel), b.freq);
        n += 1;
    }
    let coeffs = &coeffs[..n];
    let (mut left, mut right) = ([0.0; GRID], [0.0; GRID]);
    for (c, mask, _) in coeffs {
        if mask & 0b01 != 0 {
            add_response(&mut left, c, grid);
        }
        if mask & 0b10 != 0 {
            add_response(&mut right, c, grid);
        }
    }
    let worst: [f64; GRID] = std::array::from_fn(|i| left[i].max(right[i]));
    let mut headroom = headroom_db(&worst);
    for &(_, _, freq) in coeffs.iter().filter(|(_, _, f)| (AUDIBLE_LO..=AUDIBLE_HI).contains(f)) {
        let p = ResponsePoint::new(freq, sample_rate);
        for bit in [0b01, 0b10] {
            let total: f64 = coeffs.iter().filter(|(_, m, _)| m & bit != 0).map(|(c, _, _)| c.magnitude_db_at(&p)).sum();
            if total.is_finite() {
                headroom = headroom.min((-total).clamp(-24.0, 0.0));
            }
        }
    }
    headroom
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

    fn clear(&mut self) {
        for b in self.0.iter_mut() {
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

const DELAY: usize = 128;
const _: () = assert!(FX_LATENCY < DELAY);

const OS_LATENCY: usize = Factor::X4.latency();
const FX_CAP: usize = 2 * MAX_EFFECTS;
const FX_OPS: usize = FX_CAP + MAX_EFFECTS;
/// Upper bound on effect states retired between two updates: every state alive after one
/// update (a current and a pending one per slot) plus one new state per effect of the next.
pub(crate) const GRAVEYARD: usize = 2 * FX_CAP + MAX_EFFECTS;
const RECOVER_HOLDOFF_S: f64 = 0.1;

/// Keeps a retired state alive until an update carries it off the audio thread.
fn bury(graveyard: &mut Vec<EffectState>, st: EffectState) {
    debug_assert!(graveyard.len() < graveyard.capacity(), "effect graveyard full");
    if graveyard.len() < graveyard.capacity() {
        graveyard.push(st);
    }
}

fn reap(fx: &mut Vec<FxSlot>, graveyard: &mut Vec<EffectState>, keep: impl Fn(&FxSlot) -> bool) {
    for slot in fx.extract_if(.., |f| !keep(f)) {
        bury(graveyard, slot.st);
        if let Some(next) = slot.next {
            bury(graveyard, next);
        }
    }
}

fn take_prebuilt(prebuilt: &mut [(usize, Option<EffectState>)], i: usize, budget: usize) -> Option<EffectState> {
    prebuilt.iter_mut().find(|(j, st)| *j == i && st.as_ref().is_some_and(|st| st.latency_samples() <= budget))?.1.take()
}

#[derive(Clone, Copy)]
enum FxOp {
    Keep(usize),
    Drop,
    Insert(usize),
}

#[derive(Clone, Copy)]
struct Delay {
    buf: [[f32; 2]; DELAY],
    pos: usize,
}

impl Delay {
    const fn new() -> Self {
        Self { buf: [[0.0; 2]; DELAY], pos: 0 }
    }

    #[inline]
    fn process(&mut self, a: f32, b: f32, d: usize) -> (f32, f32) {
        self.buf[self.pos] = [a, b];
        let [x, y] = self.buf[(self.pos + DELAY - d) % DELAY];
        self.pos = (self.pos + 1) % DELAY;
        (x, y)
    }
}

/// One entry of the effect list. `on` is the fade position; a kind change at this position
/// fades the old effect out, swaps in `next`, then fades it in. `dry` delays the input by the
/// effect's latency so fades never mix misaligned signals. A change that would alter the
/// effects latency (unarmed slot, pending `next` of another latency, dead latent slot) waits
/// for the effects gate to close.
struct FxSlot {
    st: EffectState,
    next: Option<EffectState>,
    on: f32,
    want_on: bool,
    live: bool,
    armed: bool,
    dry: Delay,
}

impl FxSlot {
    fn target(&self) -> f32 {
        if self.live && self.want_on && self.next.is_none() { 1.0 } else { 0.0 }
    }

    fn reserved(&self) -> usize {
        self.st.latency_samples().max(self.next.as_ref().map_or(0, EffectState::latency_samples))
    }

    fn structural(&self) -> bool {
        let lat = self.st.latency_samples();
        !self.armed || (self.on == 0.0 && (self.next.as_ref().is_some_and(|n| n.latency_samples() != lat) || (!self.live && lat > 0)))
    }
}

pub struct Chain {
    sample_rate: f64,
    grid: [ResponsePoint; GRID],
    corr: Bank,
    sound: Bank,
    fx: Vec<FxSlot>,
    fx_latency: usize,
    fx_pad: Delay,
    fx_dry: Delay,
    fx_gate: f32,
    fx_hold: usize,
    aus: [Option<Box<dyn BlockProcessor>>; MAX_AUS],
    au_want: [bool; MAX_AUS],
    au_on: [f32; MAX_AUS],
    bypass_dry: Delay,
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
    ab_loudness_match: bool,
    wet: f32,
    wet_power: f64,
    dry_power: f64,
    ab_c_hs: Coeffs,
    ab_c_hp: Coeffs,
    ab_dry_hs: [BiquadState; 2],
    ab_dry_hp: [BiquadState; 2],
    ab_wet_hs: [BiquadState; 2],
    ab_wet_hp: [BiquadState; 2],
    rms_alpha: f64,
    ab_gain: f32,
    tick: usize,
    processed_samples: u64,
    limiter: Limiter,
    graveyard: Vec<EffectState>,
    recover_holdoff: u64,
    recovered_at: Option<u64>,
}

impl Chain {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(1000.0);
        let smooth_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        let block_alpha = 1.0 - (-16.0 / (0.005 * sr)).exp();
        let rms_alpha = 1.0 - (-1.0 / (0.3 * sr)).exp();
        let (ab_c_hs, ab_c_hp) = crate::loudness::k_weighting_coeffs(sr);
        let mut c = Self {
            sample_rate,
            grid: response_grid(sample_rate),
            corr: Bank::new(MAX_CORRECTION_BANDS + CORRECTION_EXTRA_BANDS),
            sound: Bank::new(MAX_BANDS),
            fx: Vec::with_capacity(FX_CAP),
            fx_latency: 0,
            fx_pad: Delay::new(),
            fx_dry: Delay::new(),
            fx_gate: 1.0,
            fx_hold: 0,
            aus: std::array::from_fn(|_| None),
            au_want: [false; MAX_AUS],
            au_on: [0.0; MAX_AUS],
            bypass_dry: Delay::new(),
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
            ab_loudness_match: false,
            wet: 1.0,
            wet_power: 0.0,
            dry_power: 0.0,
            ab_c_hs,
            ab_c_hp,
            ab_dry_hs: Default::default(),
            ab_dry_hp: Default::default(),
            ab_wet_hs: Default::default(),
            ab_wet_hp: Default::default(),
            rms_alpha,
            ab_gain: 1.0,
            tick: 0,
            processed_samples: 0,
            limiter: Limiter::new(sample_rate, -0.3),
            graveyard: Vec::with_capacity(GRAVEYARD),
            recover_holdoff: (RECOVER_HOLDOFF_S * sr) as u64,
            recovered_at: None,
        };
        c.apply(&EqSettings::default());
        c
    }

    /// Constant for the chain's lifetime: the effects stage always pads to `FX_LATENCY`.
    pub fn latency_samples(&self) -> usize {
        self.limiter.lookahead_frames() + FX_LATENCY
    }

    #[cfg(test)]
    pub(crate) fn fx_latencies(&self) -> Vec<usize> {
        self.fx.iter().filter(|f| f.live).map(|f| f.st.latency_samples()).collect()
    }

    #[cfg(test)]
    pub(crate) fn fx_gate_closing(&self) -> bool {
        self.fx_gate < 1.0
    }

    pub fn take_limiter_gr_db(&mut self) -> f32 {
        self.limiter.take_block_gr_db()
    }

    /// Applies `s` directly; may allocate and free, so not for the audio thread.
    pub fn apply(&mut self, s: &EqSettings) {
        self.graveyard.clear();
        self.apply_with(s, None, &mut []);
    }

    /// Applies an update built off the audio thread: new effect states come prebuilt inside it
    /// and every state this chain retired since the last update leaves with it.
    pub fn apply_update(&mut self, u: &mut ChainUpdate) {
        self.apply_with(&u.settings, Some(u.preamp_db), &mut u.prebuilt);
        if u.retired.is_empty() && u.retired.capacity() >= GRAVEYARD {
            std::mem::swap(&mut self.graveyard, &mut u.retired);
        }
    }

    #[cfg(test)]
    pub(crate) fn target_preamp(&self) -> f32 {
        self.target_preamp
    }

    fn apply_with(&mut self, s: &EqSettings, preamp: Option<f64>, prebuilt: &mut [(usize, Option<EffectState>)]) {
        let fresh = self.processed_samples == 0;
        let sr = self.sample_rate;
        self.bypass = s.bypass;
        self.ab_loudness_match = s.ab_loudness_match;

        let sound = if s.eq_bypass { &[] } else { s.sound_bands() };
        let solo = s.solo_band.filter(|&i| i < sound.len());
        let auto_preamp = !s.eq_bypass && s.auto_preamp;
        let mut corr_len = 0;
        for (i, b) in s.correction_bands().enumerate() {
            corr_len = i + 1;
            let c = Coeffs::design(&b, sr);
            self.corr.set(i, if solo.is_some() { thru(&c) } else { c }, b.channel, fresh);
        }
        self.corr.retire_from(corr_len, fresh);
        for (i, b) in sound.iter().enumerate() {
            let c = Coeffs::design(b, sr);
            self.sound.set(i, if solo.is_some_and(|k| k != i) { thru(&c) } else { c }, b.channel, fresh);
        }
        self.sound.retire_from(sound.len(), fresh);

        let effects = &s.effects[..s.effects.len().min(MAX_EFFECTS)];
        let (ops, n) = self.match_fx(effects);
        let mut k = 0;
        for op in &ops[..n] {
            let mut others: usize = self.fx.iter().map(FxSlot::reserved).sum();
            let i = match *op {
                FxOp::Keep(i) => {
                    others -= self.fx[k].reserved();
                    i
                }
                FxOp::Drop => {
                    self.fx[k].live = false;
                    if let Some(next) = self.fx[k].next.take() {
                        bury(&mut self.graveyard, next);
                    }
                    k += 1;
                    continue;
                }
                FxOp::Insert(i) => {
                    let want_on = !s.effects_bypass && effects[i].enabled();
                    let on = if fresh && want_on { 1.0 } else { 0.0 };
                    let budget = FX_LATENCY.saturating_sub(others);
                    let st = take_prebuilt(prebuilt, i, budget).unwrap_or_else(|| EffectState::within(&effects[i], sr, budget));
                    self.fx.insert(k, FxSlot { st, next: None, on, want_on, live: true, armed: fresh, dry: Delay::new() });
                    k += 1;
                    continue;
                }
            };
            let spec = &effects[i];
            let want_on = !s.effects_bypass && spec.enabled();
            let budget = FX_LATENCY.saturating_sub(others);
            let mut make = || take_prebuilt(prebuilt, i, budget).unwrap_or_else(|| EffectState::within(spec, sr, budget));
            let slot = &mut self.fx[k];
            let graveyard = &mut self.graveyard;
            k += 1;
            let silent = slot.on == 0.0;
            slot.live = true;
            slot.want_on = want_on;
            if let Some(next) = slot.next.as_mut() {
                if !next.update(spec, sr) {
                    bury(graveyard, std::mem::replace(next, make()));
                }
            } else if !slot.st.update(spec, sr) || (silent && want_on) {
                let new = make();
                if fresh || (silent && new.latency_samples() == slot.st.latency_samples()) {
                    bury(graveyard, std::mem::replace(&mut slot.st, new));
                } else {
                    slot.next = Some(new);
                }
            }
            if fresh {
                if let Some(next) = slot.next.take() {
                    bury(graveyard, std::mem::replace(&mut slot.st, next));
                }
                slot.on = if want_on { 1.0 } else { 0.0 };
            }
        }
        debug_assert!(self.fx.len() <= FX_CAP);
        if fresh {
            reap(&mut self.fx, &mut self.graveyard, |f| f.live);
            self.commit_fx();
        }

        self.au_want = [false; MAX_AUS];
        let mut au_k = 0;
        for spec in effects {
            if let EffectSpec::AudioUnit(a) = spec {
                if au_k < MAX_AUS {
                    self.au_want[au_k] = !s.effects_bypass && a.enabled;
                }
                au_k += 1;
            }
        }

        let preamp_db = match preamp {
            Some(db) => db,
            None if auto_preamp => auto_headroom_db(s.correction_bands().chain(sound.iter().copied()), sr, &self.grid),
            None => s.manual_preamp_db(),
        };
        self.target_preamp = db_to_lin(preamp_db) as f32;
        (self.target_gain_l, self.target_gain_r) = balance_gains(s.balance);
        let trim = db_to_lin(s.trim_db.clamp(-24.0, 0.0)) as f32;
        self.target_gain_l *= trim;
        self.target_gain_r *= trim;
        if fresh {
            self.snap_levels();
        }
        self.limiter.set_ceiling_db(s.limiter_ceiling_db);
    }

    /// Maps the new effect list onto the existing slots in order, keeping slots whose kind
    /// survives an insertion or removal around them (live slots preferred over fading ones) and
    /// pairing leftovers positionally as kind changes. Falls back to purely positional pairing
    /// when the extra slots would not fit the preallocated capacity.
    fn match_fx(&self, effects: &[EffectSpec]) -> ([FxOp; FX_OPS], usize) {
        let (n, m) = (self.fx.len(), effects.len());
        let same = |i: usize, j: usize| self.fx[i].next.as_ref().unwrap_or(&self.fx[i].st).same_kind(&effects[j]);
        let mut dp = [[0u8; MAX_EFFECTS + 1]; FX_CAP + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                let hit = if same(i, j) { dp[i + 1][j + 1] + 1 + self.fx[i].live as u8 } else { 0 };
                dp[i][j] = hit.max(dp[i + 1][j]).max(dp[i][j + 1]);
            }
        }
        let mut ops = [FxOp::Drop; FX_OPS];
        let mut len = 0;
        let (mut i, mut j) = (0, 0);
        let (mut gi, mut gj) = (0, 0);
        loop {
            let anchor = i < n && j < m && same(i, j) && dp[i][j] == dp[i + 1][j + 1] + 1 + self.fx[i].live as u8;
            if anchor || (i == n && j == m) {
                for g in 0..(i - gi).max(j - gj) {
                    ops[len] = match (gi + g < i, gj + g < j) {
                        (true, true) => FxOp::Keep(gj + g),
                        (true, false) => FxOp::Drop,
                        _ => FxOp::Insert(gj + g),
                    };
                    len += 1;
                }
                if !anchor {
                    break;
                }
                ops[len] = FxOp::Keep(j);
                len += 1;
                (i, j) = (i + 1, j + 1);
                (gi, gj) = (i, j);
            } else if i < n && (j == m || dp[i + 1][j] >= dp[i][j + 1]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        let inserts = ops[..len].iter().filter(|o| matches!(o, FxOp::Insert(_))).count();
        if n + inserts > FX_CAP {
            len = n.max(m);
            for (k, op) in ops[..len].iter_mut().enumerate() {
                *op = if k >= m { FxOp::Drop } else if k < n { FxOp::Keep(k) } else { FxOp::Insert(k) };
            }
        }
        (ops, len)
    }

    /// Applies every pending effect-list change that alters the effects latency, then moves
    /// effects that fell back to 1× up to 4× while the budget allows; only safe while the
    /// effects gate is closed or nothing has been heard yet.
    fn commit_fx(&mut self) {
        for slot in self.fx.iter_mut() {
            if slot.on == 0.0
                && let Some(next) = slot.next.take()
            {
                bury(&mut self.graveyard, std::mem::replace(&mut slot.st, next));
            }
            slot.armed = true;
        }
        reap(&mut self.fx, &mut self.graveyard, |f| f.live || f.on != 0.0);
        let mut reserved = self.fx.iter().map(FxSlot::reserved).sum::<usize>();
        for slot in self.fx.iter_mut() {
            if slot.live && slot.next.is_none() && reserved + OS_LATENCY <= FX_LATENCY && slot.st.promote() {
                reserved += OS_LATENCY;
            }
        }
        let total = self.fx.iter().map(|f| f.st.latency_samples()).sum::<usize>();
        debug_assert!(total <= FX_LATENCY, "effects latency {total} exceeds budget");
        self.fx_latency = total.min(FX_LATENCY);
        let fresh = self.processed_samples == 0;
        self.fx_gate = if fresh { 1.0 } else { 0.0 };
        self.fx_hold = if fresh { 0 } else { FX_LATENCY + 1 };
    }

    fn snap_levels(&mut self) {
        self.preamp = self.target_preamp;
        self.gain_l = self.target_gain_l;
        self.gain_r = self.target_gain_r;
        self.wet = if self.bypass { 0.0 } else { 1.0 };
        for k in 0..MAX_AUS {
            self.au_on[k] = if self.au_want[k] { 1.0 } else { 0.0 };
        }
    }

    pub fn install_processor(&mut self, slot: usize, p: Option<Box<dyn BlockProcessor>>) -> Option<Box<dyn BlockProcessor>> {
        match self.aus.get_mut(slot) {
            Some(s) => std::mem::replace(s, p),
            None => p,
        }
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
        for slot in self.fx.iter_mut() {
            if !slot.armed && slot.reserved() == 0 {
                slot.armed = true;
            }
        }
        let mut pending = self.fx.iter().any(FxSlot::structural);
        for frame in buf.as_chunks_mut::<2>().0 {
            if self.tick & 15 == 0 {
                self.corr.glide(self.block_alpha);
                self.sound.glide(self.block_alpha);
            }
            self.tick = self.tick.wrapping_add(1);
            self.preamp += (self.target_preamp - self.preamp) * alpha;
            let (a, b) = self.corr.process(frame[0] * self.preamp, frame[1] * self.preamp);
            let (mut a, mut b) = self.sound.process(a, b);
            let (fx_in_a, fx_in_b) = (a, b);
            if pending && self.fx_gate == 0.0 && self.fx_hold == 0 {
                self.commit_fx();
                pending = false;
            }
            for slot in self.fx.iter_mut() {
                if !slot.armed {
                    continue;
                }
                let lat = slot.st.latency_samples();
                if slot.on == 0.0
                    && let Some(next) = slot.next.take_if(|n| n.latency_samples() == lat)
                {
                    bury(&mut self.graveyard, std::mem::replace(&mut slot.st, next));
                }
                let (da, db) = if lat == 0 { (a, b) } else { slot.dry.process(a, b, lat) };
                let target = slot.target();
                if slot.on == 0.0 && target == 0.0 {
                    (a, b) = (da, db);
                    continue;
                }
                slot.on = ramp(slot.on, target, step);
                let (wa, wb) = slot.st.render(a, b);
                (a, b) = if slot.on >= 1.0 {
                    (wa, wb)
                } else {
                    let g = smoothstep(slot.on);
                    (da + (wa - da) * g, db + (wb - db) * g)
                };
            }
            let (pa, pb) = if self.fx_latency == FX_LATENCY { (a, b) } else { self.fx_pad.process(a, b, FX_LATENCY - self.fx_latency) };
            let (da, db) = self.fx_dry.process(fx_in_a, fx_in_b, FX_LATENCY);
            if self.fx_gate == 0.0 && self.fx_hold > 0 {
                self.fx_hold -= 1;
            }
            self.fx_gate = ramp(self.fx_gate, if pending || self.fx_hold > 0 { 0.0 } else { 1.0 }, step);
            (frame[0], frame[1]) = if self.fx_gate >= 1.0 {
                (pa, pb)
            } else {
                let g = smoothstep(self.fx_gate);
                (da + (pa - da) * g, db + (pb - db) * g)
            };
        }
        reap(&mut self.fx, &mut self.graveyard, |f| f.live || f.on != 0.0 || f.st.latency_samples() != 0);
        for k in 0..MAX_AUS {
            let target = if self.au_want[k] { 1.0 } else { 0.0 };
            let Some(p) = self.aus[k].as_mut() else {
                self.au_on[k] = target;
                continue;
            };
            if self.au_on[k] == target {
                if target == 1.0 {
                    p.process(buf);
                }
                continue;
            }
            let mut pre = [0f32; CHUNK * 2];
            pre[..buf.len()].copy_from_slice(buf);
            p.process(buf);
            p.aligned_dry(&mut pre[..buf.len()]);
            for (f, d) in buf.as_chunks_mut::<2>().0.iter_mut().zip(pre.as_chunks::<2>().0) {
                self.au_on[k] = ramp(self.au_on[k], target, step);
                let g = smoothstep(self.au_on[k]);
                f[0] = d[0] + (f[0] - d[0]) * g;
                f[1] = d[1] + (f[1] - d[1]) * g;
            }
        }
        let wet_target = if self.bypass { 0.0 } else { 1.0 };
        let target_ab_gain = if self.bypass && self.ab_loudness_match && self.dry_power > 1e-9 && self.wet_power > 1e-9 {
            (self.wet_power / self.dry_power).sqrt().clamp(0.25, 4.0) as f32
        } else {
            1.0
        };
        let mut finite = true;
        for (f, d) in buf.as_chunks_mut::<2>().0.iter_mut().zip(dry.as_chunks::<2>().0) {
            finite &= f[0].is_finite() & f[1].is_finite();
            self.gain_l += (self.target_gain_l - self.gain_l) * alpha;
            self.gain_r += (self.target_gain_r - self.gain_r) * alpha;
            let (d0, d1) = self.bypass_dry.process(d[0], d[1], FX_LATENCY);
            let (oa, ob, da, db) = self.limiter.process_frame_with_dry(f[0] * self.gain_l, f[1] * self.gain_r, d0, d1);
            if !self.bypass {
                let kda = self.ab_dry_hp[0].process(&self.ab_c_hp, self.ab_dry_hs[0].process(&self.ab_c_hs, da)) as f64;
                let kdb = self.ab_dry_hp[1].process(&self.ab_c_hp, self.ab_dry_hs[1].process(&self.ab_c_hs, db)) as f64;
                let koa = self.ab_wet_hp[0].process(&self.ab_c_hp, self.ab_wet_hs[0].process(&self.ab_c_hs, oa)) as f64;
                let kob = self.ab_wet_hp[1].process(&self.ab_c_hp, self.ab_wet_hs[1].process(&self.ab_c_hs, ob)) as f64;
                let dp = 0.5 * (kda * kda + kdb * kdb);
                if dp > 1e-8 {
                    let wp = 0.5 * (koa * koa + kob * kob);
                    self.dry_power += (dp - self.dry_power) * self.rms_alpha;
                    self.wet_power += (wp - self.wet_power) * self.rms_alpha;
                }
            }
            self.ab_gain += (target_ab_gain - self.ab_gain) * alpha;
            let (da, db) = if self.ab_loudness_match {
                let c = self.limiter.ceiling();
                ((da * self.ab_gain).clamp(-c, c), (db * self.ab_gain).clamp(-c, c))
            } else {
                (da, db)
            };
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
        if !finite {
            self.recover();
        }
    }

    /// Clears filter and effect state after the signal went non-finite, at most once per
    /// holdoff so a source that keeps producing NaN cannot make every chunk pay for it.
    fn recover(&mut self) {
        let now = self.processed_samples;
        if self.recovered_at.is_some_and(|t| now.saturating_sub(t) < self.recover_holdoff) {
            return;
        }
        self.recovered_at = Some(now);
        self.corr.clear();
        self.sound.clear();
        for slot in self.fx.iter_mut() {
            slot.st.reset(self.sample_rate);
            if let Some(next) = slot.next.as_mut() {
                next.reset(self.sample_rate);
            }
            slot.dry = Delay::new();
        }
        self.fx_pad = Delay::new();
        self.fx_dry = Delay::new();
    }

    #[cfg(test)]
    pub(crate) fn recoveries(&self) -> Option<u64> {
        self.recovered_at
    }

    pub fn reset(&mut self) {
        self.corr.snap();
        self.sound.snap();
        for slot in self.fx.iter_mut() {
            if let Some(next) = slot.next.take() {
                bury(&mut self.graveyard, std::mem::replace(&mut slot.st, next));
            }
            slot.on = slot.target();
            slot.dry = Delay::new();
        }
        reap(&mut self.fx, &mut self.graveyard, |f| f.live);
        self.snap_levels();
        self.processed_samples = 0;
        self.commit_fx();
        self.fx_pad = Delay::new();
        self.fx_dry = Delay::new();
        self.bypass_dry = Delay::new();
        self.ab_dry_hs = Default::default();
        self.ab_dry_hp = Default::default();
        self.ab_wet_hs = Default::default();
        self.ab_wet_hp = Default::default();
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
    tp_l: TruePeak,
    tp_r: TruePeak,
    cursor: usize,
    lookahead: usize,
    window: usize,
    hold_gain: f32,
    hold_rem: usize,
    min_gain: f32,
}

const TP_PHASES: usize = 4;
const TP_TAPS: usize = 12;
const TP_DELAY: usize = TP_TAPS / 2;

/// 4x polyphase FIR true-peak detector: a 48-tap windowed-sinc interpolator split into four
/// 12-tap phases, as in ITU-R BS.1770-4 Annex 2. Its output reflects the input `TP_DELAY`
/// samples ago.
struct TruePeak {
    phases: [[f32; TP_TAPS]; TP_PHASES],
    hist: [f32; TP_TAPS],
}

impl TruePeak {
    fn new() -> Self {
        let n = TP_PHASES * TP_TAPS;
        let c = (n / 2) as f64;
        let sinc = |x: f64| if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
        let mut phases = [[0.0f32; TP_TAPS]; TP_PHASES];
        for k in 0..n {
            let x = k as f64 - c;
            let window = 0.54 + 0.46 * (std::f64::consts::PI * x / c).cos();
            phases[k % TP_PHASES][k / TP_PHASES] = (sinc(x / TP_PHASES as f64) * window) as f32;
        }
        Self { phases, hist: [0.0; TP_TAPS] }
    }

    #[inline]
    fn push(&mut self, x: f32) -> f32 {
        self.hist.copy_within(0..TP_TAPS - 1, 1);
        self.hist[0] = x;
        let mut peak = 0.0f32;
        for phase in &self.phases {
            let y: f32 = phase.iter().zip(&self.hist).map(|(h, v)| h * v).sum();
            peak = peak.max(y.abs());
        }
        peak
    }

    fn reset(&mut self) {
        self.hist = [0.0; TP_TAPS];
    }
}

impl Limiter {
    pub fn new(sample_rate: f64, ceiling_db: f64) -> Self {
        let sr = sample_rate.max(1000.0);
        let window = ((0.003 * sr).round() as usize).clamp(1, 256);
        let lookahead = window + TP_DELAY;
        let attack = (1.0 - (-6.9 / window as f64).exp()) as f32;
        let release_s = 0.040;
        Self {
            ceiling: db_to_lin(ceiling_db) as f32,
            gain: 1.0,
            attack,
            release: (-1.0 / (release_s * sr)).exp() as f32,
            delay_l: vec![0.0; lookahead],
            delay_r: vec![0.0; lookahead],
            dry_l: vec![0.0; lookahead],
            dry_r: vec![0.0; lookahead],
            tp_l: TruePeak::new(),
            tp_r: TruePeak::new(),
            cursor: 0,
            lookahead,
            window,
            hold_gain: 1.0,
            hold_rem: 0,
            min_gain: 1.0,
        }
    }

    pub fn lookahead_frames(&self) -> usize {
        self.lookahead
    }

    pub fn ceiling(&self) -> f32 {
        self.ceiling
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
        let tp = self.tp_l.push(in_l).max(self.tp_r.push(in_r));
        let in_peak = in_l.abs().max(in_r.abs()).max(tp);
        let needed_in = if in_peak > self.ceiling { self.ceiling / in_peak } else { 1.0 };
        if needed_in <= self.hold_gain || self.hold_rem == 0 {
            self.hold_gain = needed_in;
            self.hold_rem = self.window;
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
        if out_peak * self.gain > self.ceiling {
            self.gain = self.ceiling / out_peak;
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
        self.tp_l.reset();
        self.tp_r.reset();
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.dry_l.fill(0.0);
        self.dry_r.fill(0.0);
    }
}
