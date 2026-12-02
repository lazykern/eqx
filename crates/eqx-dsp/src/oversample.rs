//! Polyphase half-band oversampling for memoryless nonlinearities, processed one sample at a
//! time with fixed-size state. Passband is flat to 0.4·fs and the stopband (≥ 0.6·fs) is
//! rejected by more than 80 dB, so harmonics that would fold below 0.4·fs are removed.

const M1: usize = 14;
const M2: usize = 5;
const BETA: f64 = 8.5;
const RING: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factor {
    X1,
    X4,
}

impl Factor {
    pub const fn latency(self) -> usize {
        match self {
            Factor::X1 => 0,
            Factor::X4 => 2 * M1 - 1 + M2,
        }
    }
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= x / (2.0 * k as f64);
        sum += term * term;
    }
    sum
}

/// Odd-offset taps g[k] at ±(2k+1) of a Kaiser-windowed half-band; the centre tap is 0.5.
fn half_band<const M: usize>() -> [f32; M] {
    let n = 4 * M - 1;
    let half = (n - 1) as f64 / 2.0;
    let mut g = [0f64; M];
    for (k, t) in g.iter_mut().enumerate() {
        let d = (2 * k + 1) as f64;
        let r = d / half;
        let w = bessel_i0(BETA * (1.0 - r * r).sqrt()) / bessel_i0(BETA);
        *t = (std::f64::consts::FRAC_PI_2 * d).sin() / (std::f64::consts::PI * d) * w;
    }
    let norm = 0.25 / g.iter().sum::<f64>();
    g.map(|t| (t * norm) as f32)
}

/// Doubled ring so the last `RING` samples are always one contiguous slice, newest first.
#[derive(Clone, Copy)]
struct Ring {
    buf: [f32; 2 * RING],
    pos: usize,
}

impl Ring {
    const fn new() -> Self {
        Self { buf: [0.0; 2 * RING], pos: 0 }
    }

    #[inline]
    fn push(&mut self, x: f32) -> &[f32] {
        self.pos = if self.pos == 0 { RING - 1 } else { self.pos - 1 };
        self.buf[self.pos] = x;
        self.buf[self.pos + RING] = x;
        &self.buf[self.pos..self.pos + RING]
    }
}

#[derive(Clone, Copy)]
struct HalfBand<const M: usize> {
    g: [f32; M],
    hist: Ring,
}

impl<const M: usize> HalfBand<M> {
    fn new() -> Self {
        const { assert!(2 * M <= RING) };
        Self { g: half_band::<M>(), hist: Ring::new() }
    }

    #[inline]
    fn fold(g: &[f32; M], s: &[f32]) -> f32 {
        let mut acc = 0.0;
        for k in 0..M {
            acc += g[k] * (s[M - 1 - k] + s[M + k]);
        }
        acc
    }

    #[inline]
    fn up(&mut self, x: f32) -> [f32; 2] {
        let s = self.hist.push(x);
        [2.0 * Self::fold(&self.g, s), s[M - 1]]
    }
}

#[derive(Clone, Copy)]
struct Decimator<const M: usize> {
    even: HalfBand<M>,
    odd: Ring,
}

impl<const M: usize> Decimator<M> {
    fn new() -> Self {
        Self { even: HalfBand::new(), odd: Ring::new() }
    }

    #[inline]
    fn down(&mut self, w: [f32; 2]) -> f32 {
        let odd = self.odd.push(w[1])[M];
        0.5 * odd + HalfBand::fold(&self.even.g, self.even.hist.push(w[0]))
    }
}

/// Oversamples one channel around `f` and delays a dry signal by the same amount.
#[derive(Clone)]
pub struct Oversampler {
    factor: Factor,
    up1: HalfBand<M1>,
    down1: Decimator<M1>,
    up2: HalfBand<M2>,
    down2: Decimator<M2>,
    pad: f32,
    dry: Ring,
}

impl Oversampler {
    pub fn new(factor: Factor) -> Self {
        Self {
            factor,
            up1: HalfBand::new(),
            down1: Decimator::new(),
            up2: HalfBand::new(),
            down2: Decimator::new(),
            pad: 0.0,
            dry: Ring::new(),
        }
    }

    pub fn latency(&self) -> usize {
        self.factor.latency()
    }

    /// Returns `(f(x) band-limited, dry delayed to match)`.
    #[inline]
    pub fn process(&mut self, x: f32, dry: f32, f: impl Fn(f32) -> f32) -> (f32, f32) {
        if self.factor == Factor::X1 {
            return (f(x), dry);
        }
        let mut half = self.up1.up(x);
        for h in &mut half {
            let [p, q] = self.up2.up(*h);
            *h = self.pad;
            self.pad = self.down2.down([f(p), f(q)]);
        }
        (self.down1.down(half), self.dry.push(dry)[self.factor.latency()])
    }
}

/// 4x polyphase upsampler for true-peak measurement.
#[derive(Clone)]
pub struct Upsampler4x {
    up1: HalfBand<M1>,
    up2: HalfBand<M2>,
}

impl Upsampler4x {
    pub fn new() -> Self {
        Self { up1: HalfBand::new(), up2: HalfBand::new() }
    }

    #[inline]
    pub fn upsample(&mut self, x: f32) -> [f32; 4] {
        let [h0, h1] = self.up1.up(x);
        let [a, b] = self.up2.up(h0);
        let [c, d] = self.up2.up(h1);
        [a, b, c, d]
    }
}

impl Default for Upsampler4x {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{BassParams, EffectSpec, EffectState, ExciterParams, TubeParams};
    use rustfft::FftPlanner;
    use rustfft::num_complex::Complex;

    const SR: f64 = 48_000.0;

    fn render(spec: &EffectSpec, factor: Factor, freq: f64, amp: f64) -> Vec<f32> {
        let mut st = EffectState::with_factor(spec, SR, factor);
        let n = 48_000;
        (0..n + 4800)
            .map(|i| {
                let x = (amp * (2.0 * std::f64::consts::PI * freq * i as f64 / SR).sin()) as f32;
                st.render(x, x).0
            })
            .skip(4800)
            .collect()
    }

    /// Power of everything except the tone, between 100 Hz and 19 kHz, relative to the tone.
    fn spur_db(y: &[f32], freq: f64) -> f64 {
        let mut buf: Vec<Complex<f64>> = y.iter().map(|v| Complex::new(*v as f64, 0.0)).collect();
        FftPlanner::new().plan_fft_forward(buf.len()).process(&mut buf);
        let hz = SR / buf.len() as f64;
        let tone = (freq / hz).round() as usize;
        let spur: f64 = ((100.0 / hz) as usize..(19_000.0 / hz) as usize).filter(|&k| k != tone).map(|k| buf[k].norm_sqr()).sum();
        10.0 * (spur / buf[tone].norm_sqr()).log10()
    }

    fn alias_reduction(spec: EffectSpec, factor: Factor) -> (f64, f64) {
        let before = spur_db(&render(&spec, Factor::X1, 15_000.0, 0.5), 15_000.0);
        let after = spur_db(&render(&spec, factor, 15_000.0, 0.5), 15_000.0);
        println!("{}: {factor:?} spurs {before:.1} dB -> {after:.1} dB", spec.name());
        (before, after)
    }

    #[test]
    fn oversampled_exciter_and_tube_cut_aliases_by_40db() {
        let exciter = EffectSpec::Exciter(ExciterParams { freq: 2000.0, amount: 1.0, ..Default::default() });
        let tube = EffectSpec::Tube(TubeParams { drive: 1.0, mix: 1.0, ..Default::default() });
        for spec in [exciter, tube] {
            assert_eq!(EffectState::new(&spec, SR).latency_samples(), Factor::X4.latency());
            let (before, after) = alias_reduction(spec.clone(), Factor::X4);
            assert!(before - after >= 40.0, "{}: {before:.1} -> {after:.1} dB", spec.name());
        }
    }

    #[test]
    fn bass_enhancer_aliasing_is_negligible_at_1x() {
        let spec = EffectSpec::BassEnhancer(BassParams { freq: 200.0, amount: 1.0, ..Default::default() });
        let spurs = spur_db(&render(&spec, Factor::X1, 15_000.0, 0.5), 15_000.0);
        println!("bass 1x spurs {spurs:.1} dB");
        assert!(spurs < -100.0, "{spurs}");
    }

    #[test]
    #[ignore]
    fn bench_oversampled_effects() {
        let input: Vec<f32> = (0..1 << 20).map(|i| ((i as f32) * 0.31).sin() * 0.5).collect();
        for spec in [EffectSpec::Exciter(Default::default()), EffectSpec::Tube(TubeParams { drive: 1.0, mix: 1.0, ..Default::default() })] {
            for f in [Factor::X1, Factor::X4] {
                let mut st = EffectState::with_factor(&spec, SR, f);
                let mut best = f64::MAX;
                for _ in 0..5 {
                    let t = std::time::Instant::now();
                    let mut acc = 0.0f32;
                    for x in &input {
                        let (a, b) = st.render(std::hint::black_box(*x), std::hint::black_box(-*x));
                        acc += a + b;
                    }
                    std::hint::black_box(acc);
                    best = best.min(t.elapsed().as_nanos() as f64 / input.len() as f64);
                }
                println!("{} {f:?}: {best:.1} ns/frame (stereo)", spec.name());
            }
        }
    }

    fn response_db(h: &[f64], f: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, c) in h.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * f * n as f64;
            re += c * w.cos();
            im -= c * w.sin();
        }
        20.0 * (re * re + im * im).sqrt().log10()
    }

    fn full<const M: usize>() -> Vec<f64> {
        let g = half_band::<M>();
        let c = 2 * M - 1;
        let mut h = vec![0.0; 4 * M - 1];
        h[c] = 0.5;
        for (k, t) in g.iter().enumerate() {
            h[c - 2 * k - 1] = *t as f64;
            h[c + 2 * k + 1] = *t as f64;
        }
        h
    }

    #[test]
    fn half_bands_meet_passband_and_80db_stopband() {
        for (h, pass, stop) in [(full::<M1>(), 0.2, 0.3), (full::<M2>(), 0.1, 0.4)] {
            let worst_stop = (0..=500).map(|i| response_db(&h, stop + (0.5 - stop) * i as f64 / 500.0)).fold(f64::MIN, f64::max);
            assert!(worst_stop < -80.0, "stopband {worst_stop} dB");
            let ripple = (0..=500).map(|i| response_db(&h, pass * i as f64 / 500.0).abs()).fold(0.0, f64::max);
            assert!(ripple < 0.01, "passband ripple {ripple} dB");
        }
    }

    #[test]
    fn identity_path_is_a_pure_integer_delay_and_dry_matches() {
        for factor in [Factor::X4] {
            let mut os = Oversampler::new(factor);
            let l = factor.latency();
            let x: Vec<f32> = (0..8000)
                .map(|i| {
                    let t = i as f64 / 48_000.0;
                    [97.0, 1234.0, 5555.0, 11_000.0, 17_500.0].iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin() * 0.18).sum::<f64>() as f32
                })
                .collect();
            let mut err: f64 = 0.0;
            let mut ref_pow: f64 = 0.0;
            for i in 0..x.len() {
                let (w, d) = os.process(x[i], x[i], |v| v);
                if i >= l + 200 {
                    err = err.max((w - x[i - l]).abs() as f64);
                    ref_pow = ref_pow.max(x[i - l].abs() as f64);
                    assert_eq!(d, x[i - l]);
                }
            }
            let db = 20.0 * (err / ref_pow).log10();
            assert!(db < -80.0, "{factor:?} identity residual {db} dB");
        }
    }
}
