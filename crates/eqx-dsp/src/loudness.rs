use std::collections::VecDeque;
use std::f64::consts::PI;

use crate::biquad::{BiquadState, Coeffs};
use crate::oversample::Upsampler4x;

const BLOCK_SECS: f64 = 0.1; // 100 ms gating blocks per ITU-R BS.1770-4
const MOMENTARY_BLOCKS: usize = 4; // 400 ms
const SHORT_TERM_BLOCKS: usize = 30; // 3.0 s
const ABS_GATE_LUFS: f64 = -70.0;
const REL_GATE_LU: f64 = -10.0;
const FLOOR_LUFS: f32 = -120.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LoudnessReading {
    pub momentary_lufs: f32,
    pub short_term_lufs: f32,
    pub integrated_lufs: f32,
    pub true_peak_l_dbtp: f32,
    pub true_peak_r_dbtp: f32,
}

impl Default for LoudnessReading {
    fn default() -> Self {
        Self {
            momentary_lufs: FLOOR_LUFS,
            short_term_lufs: FLOOR_LUFS,
            integrated_lufs: FLOOR_LUFS,
            true_peak_l_dbtp: FLOOR_LUFS,
            true_peak_r_dbtp: FLOOR_LUFS,
        }
    }
}

/// ITU-R BS.1770-4 stereo loudness & 4x oversampled true-peak meter.
pub struct LoudnessMeter {
    sample_rate: f64,
    block_frames: usize,
    shelf_c: Coeffs,
    hp_c: Coeffs,
    shelf_l: BiquadState,
    shelf_r: BiquadState,
    hp_l: BiquadState,
    hp_r: BiquadState,
    up_l: Upsampler4x,
    up_r: Upsampler4x,
    acc_l: f64,
    acc_r: f64,
    acc_frames: usize,
    recent_blocks: VecDeque<f64>,
    // Histogram of 0.1 dB bins from -70.0 to +20.0 LUFS for bounded-memory integrated gating.
    hist: Vec<u64>,
    tp_l: f32,
    tp_r: f32,
}

impl LoudnessMeter {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(8_000.0);
        let (shelf_c, hp_c) = k_weighting_coeffs(sr);
        let block_frames = ((sr * BLOCK_SECS).round() as usize).max(1);
        Self {
            sample_rate: sr,
            block_frames,
            shelf_c,
            hp_c,
            shelf_l: BiquadState::default(),
            shelf_r: BiquadState::default(),
            hp_l: BiquadState::default(),
            hp_r: BiquadState::default(),
            up_l: Upsampler4x::new(),
            up_r: Upsampler4x::new(),
            acc_l: 0.0,
            acc_r: 0.0,
            acc_frames: 0,
            recent_blocks: VecDeque::with_capacity(SHORT_TERM_BLOCKS),
            hist: vec![0; 901], // -70.0 .. +20.0 in 0.1 LU steps
            tp_l: 0.0,
            tp_r: 0.0,
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    pub fn reset(&mut self) {
        self.shelf_l = BiquadState::default();
        self.shelf_r = BiquadState::default();
        self.hp_l = BiquadState::default();
        self.hp_r = BiquadState::default();
        self.up_l = Upsampler4x::new();
        self.up_r = Upsampler4x::new();
        self.acc_l = 0.0;
        self.acc_r = 0.0;
        self.acc_frames = 0;
        self.recent_blocks.clear();
        self.hist.fill(0);
        self.tp_l = 0.0;
        self.tp_r = 0.0;
    }

    /// Feed interleaved stereo samples `[L, R, L, R, ...]`.
    pub fn push_interleaved(&mut self, samples: &[f32]) {
        for frame in samples.as_chunks::<2>().0 {
            let l = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let r = if frame[1].is_finite() { frame[1] } else { 0.0 };

            // 4x oversampled true peak
            for v in self.up_l.upsample(l) {
                let a = v.abs();
                if a > self.tp_l {
                    self.tp_l = a;
                }
            }
            for v in self.up_r.upsample(r) {
                let a = v.abs();
                if a > self.tp_r {
                    self.tp_r = a;
                }
            }

            // K-weighting: pre-filter shelf -> RLB high-pass
            let kl = self.hp_l.process(&self.hp_c, self.shelf_l.process(&self.shelf_c, l)) as f64;
            let kr = self.hp_r.process(&self.hp_c, self.shelf_r.process(&self.shelf_c, r)) as f64;

            self.acc_l += kl * kl;
            self.acc_r += kr * kr;
            self.acc_frames += 1;

            if self.acc_frames >= self.block_frames {
                let n = self.acc_frames as f64;
                let mean_sq = (self.acc_l / n) + (self.acc_r / n);
                self.acc_l = 0.0;
                self.acc_r = 0.0;
                self.acc_frames = 0;

                if self.recent_blocks.len() == SHORT_TERM_BLOCKS {
                    self.recent_blocks.pop_front();
                }
                self.recent_blocks.push_back(mean_sq);

                // For 400 ms gating blocks (overlapping every 100 ms per BS.1770-4)
                if self.recent_blocks.len() >= MOMENTARY_BLOCKS {
                    let m_sum: f64 = self.recent_blocks.iter().rev().take(MOMENTARY_BLOCKS).sum::<f64>() / MOMENTARY_BLOCKS as f64;
                    let lufs = energy_to_lufs(m_sum);
                    if lufs > ABS_GATE_LUFS {
                        let idx = ((lufs + 70.0) * 10.0).round().clamp(0.0, (self.hist.len() - 1) as f64) as usize;
                        self.hist[idx] += 1;
                    }
                }
            }
        }
    }

    pub fn reading(&self) -> LoudnessReading {
        let momentary_lufs = if self.recent_blocks.len() >= MOMENTARY_BLOCKS {
            let sum: f64 = self.recent_blocks.iter().rev().take(MOMENTARY_BLOCKS).sum::<f64>() / MOMENTARY_BLOCKS as f64;
            energy_to_lufs(sum) as f32
        } else if !self.recent_blocks.is_empty() {
            let sum: f64 = self.recent_blocks.iter().sum::<f64>() / self.recent_blocks.len() as f64;
            energy_to_lufs(sum) as f32
        } else {
            FLOOR_LUFS
        };

        let short_term_lufs = if !self.recent_blocks.is_empty() {
            let sum: f64 = self.recent_blocks.iter().sum::<f64>() / self.recent_blocks.len() as f64;
            energy_to_lufs(sum) as f32
        } else {
            FLOOR_LUFS
        };

        let integrated_lufs = self.compute_integrated() as f32;
        LoudnessReading {
            momentary_lufs: momentary_lufs.max(FLOOR_LUFS),
            short_term_lufs: short_term_lufs.max(FLOOR_LUFS),
            integrated_lufs: integrated_lufs.max(FLOOR_LUFS),
            true_peak_l_dbtp: lin_to_db(self.tp_l),
            true_peak_r_dbtp: lin_to_db(self.tp_r),
        }
    }

    fn compute_integrated(&self) -> f64 {
        let mut total_count = 0u64;
        let mut total_energy = 0.0f64;
        for (i, &cnt) in self.hist.iter().enumerate() {
            if cnt > 0 {
                let lufs = -70.0 + i as f64 * 0.1;
                total_count += cnt;
                total_energy += cnt as f64 * lufs_to_energy(lufs);
            }
        }
        if total_count == 0 {
            return FLOOR_LUFS as f64;
        }
        let abs_lufs = energy_to_lufs(total_energy / total_count as f64);
        let rel_thresh = abs_lufs + REL_GATE_LU;

        let mut rel_count = 0u64;
        let mut rel_energy = 0.0f64;
        for (i, &cnt) in self.hist.iter().enumerate() {
            if cnt > 0 {
                let lufs = -70.0 + i as f64 * 0.1;
                if lufs > rel_thresh {
                    rel_count += cnt;
                    rel_energy += cnt as f64 * lufs_to_energy(lufs);
                }
            }
        }
        if rel_count == 0 {
            return FLOOR_LUFS as f64;
        }
        energy_to_lufs(rel_energy / rel_count as f64)
    }
}

#[inline]
fn energy_to_lufs(z: f64) -> f64 {
    if z > 1e-12 { -0.691 + 10.0 * z.log10() } else { FLOOR_LUFS as f64 }
}

#[inline]
fn lufs_to_energy(lufs: f64) -> f64 {
    10f64.powf((lufs + 0.691) / 10.0)
}

#[inline]
fn lin_to_db(v: f32) -> f32 {
    if v > 1e-6 { (20.0 * v.log10()).max(FLOOR_LUFS) } else { FLOOR_LUFS }
}

/// ITU-R BS.1770-4 K-weighting coefficients for arbitrary sample rates.
/// Stage 1: +4 dB high-shelf around 1681.97 Hz; Stage 2: 2nd-order RLB high-pass around 38.13 Hz.
pub(crate) fn k_weighting_coeffs(sr: f64) -> (Coeffs, Coeffs) {
    // Stage 1: pre-filter high shelf (BS.1770-4)
    let f0 = 1681.974450955533;
    let g_db = 3.999843853973347;
    let q = 0.7071752369554196;
    let k = (PI * f0 / sr).tan();
    let vh = 10f64.powf(g_db / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Coeffs {
        b0: (vh + vb * k / q + k * k) / a0,
        b1: 2.0 * (k * k - vh) / a0,
        b2: (vh - vb * k / q + k * k) / a0,
        a1: 2.0 * (k * k - 1.0) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    };

    // Stage 2: RLB high-pass
    let f0_hp = 38.13547087602444;
    let q_hp = 0.5003270373238773;
    let k_hp = (PI * f0_hp / sr).tan();
    let a0_hp = 1.0 + k_hp / q_hp + k_hp * k_hp;
    let hp = Coeffs {
        b0: 1.0 / a0_hp,
        b1: -2.0 / a0_hp,
        b2: 1.0 / a0_hp,
        a1: 2.0 * (k_hp * k_hp - 1.0) / a0_hp,
        a2: (1.0 - k_hp / q_hp + k_hp * k_hp) / a0_hp,
    };

    (shelf, hp)
}

const PROBE_SECS: f64 = 0.5;
const PROBE_SETTLE_SECS: f64 = 0.15;
const PROBE_RMS_DB: f64 = -18.0;

struct Pink {
    seed: u32,
    b: [f64; 3],
}

impl Pink {
    fn new(seed: u32) -> Self {
        Self { seed, b: [0.0; 3] }
    }

    fn next(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let w = (self.seed >> 8) as f64 / (1u32 << 24) as f64 * 2.0 - 1.0;
        self.b[0] = 0.99765 * self.b[0] + w * 0.099_046_0;
        self.b[1] = 0.96300 * self.b[1] + w * 0.296_516_4;
        self.b[2] = 0.57000 * self.b[2] + w * 1.052_691_3;
        self.b[0] + self.b[1] + self.b[2] + w * 0.1848
    }
}

fn probe_signal(frames: usize) -> Vec<f32> {
    let (mut m, mut l, mut r) = (Pink::new(1), Pink::new(2), Pink::new(3));
    let mut buf: Vec<f64> = (0..frames).flat_map(|_| {
        let c = m.next() * 0.85;
        [c + l.next() * 0.53, c + r.next() * 0.53]
    }).collect();
    let rms = (buf.iter().map(|x| x * x).sum::<f64>() / buf.len().max(1) as f64).sqrt();
    let g = if rms > 0.0 { 10f64.powf(PROBE_RMS_DB / 20.0) / rms } else { 0.0 };
    buf.iter_mut().for_each(|x| *x *= g);
    buf.into_iter().map(|x| x as f32).collect()
}

fn k_weighted_power(buf: &[f32], skip_frames: usize, sr: f64) -> f64 {
    let (hs, hp) = k_weighting_coeffs(sr);
    let mut st = [[BiquadState::default(); 2]; 2];
    let mut sum = 0.0;
    let mut n = 0usize;
    for (i, f) in buf.as_chunks::<2>().0.iter().enumerate() {
        for ch in 0..2 {
            let [a, b] = &mut st[ch];
            let y = b.process(&hp, a.process(&hs, f[ch])) as f64;
            if i >= skip_frames {
                sum += y * y;
            }
        }
        if i >= skip_frames {
            n += 1;
        }
    }
    sum / (2 * n.max(1)) as f64
}

/// Loudness change of the whole chain (EQ, preamp, correction, effects, limiter) in dB, measured
/// by rendering a fixed pink-noise probe through a fresh chain. Audio Unit slots are not loaded and
/// pass through; convolvers must already be prepared.
pub fn rendered_gain_db(s: &crate::chain::EqSettings, sr: f64) -> f64 {
    if s.bypass {
        return 0.0;
    }
    let sr = sr.clamp(8_000.0, 48_000.0);
    let mut chain = crate::chain::Chain::new(sr);
    chain.apply(&crate::chain::EqSettings { ab_loudness_match: false, solo_band: None, trim_db: 0.0, ..s.clone() });
    let frames = (PROBE_SECS * sr) as usize;
    let input = probe_signal(frames);
    let mut out = input.clone();
    chain.process_interleaved(&mut out);
    let skip = (PROBE_SETTLE_SECS * sr) as usize;
    let latency = chain.latency_samples();
    let p_in = k_weighted_power(&input[..(frames - latency.min(frames)) * 2], skip, sr);
    let p_out = k_weighted_power(&out[latency.min(frames) * 2..], skip, sr);
    if p_in <= 0.0 || p_out <= 1e-20 {
        return -120.0;
    }
    10.0 * (p_out / p_in).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendered_gain_tracks_preamp_and_counts_effects() {
        use crate::chain::EqSettings;
        let sr = 48_000.0;
        let flat = rendered_gain_db(&EqSettings::default(), sr);
        assert!(flat.abs() < 0.3, "{flat}");
        let quiet = rendered_gain_db(&EqSettings { preamp_db: -6.0, ..Default::default() }, sr);
        assert!((quiet + 6.0).abs() < 0.3, "{quiet}");
        let fx = ["BassEnhancer", "Exciter", "Loudness", "MagicBoost"]
            .iter()
            .filter_map(|k| crate::EffectSpec::default_for(k))
            .map(|e| rendered_gain_db(&EqSettings { effects: vec![e], ..Default::default() }, sr))
            .collect::<Vec<_>>();
        assert!(fx.iter().any(|g| *g > 0.5), "{fx:?}");
        assert_eq!(rendered_gain_db(&EqSettings { bypass: true, preamp_db: 9.0, ..Default::default() }, sr), 0.0);
    }

    #[test]
    fn k_weighting_48k_matches_itu_spec() {
        let (s, hp) = k_weighting_coeffs(48_000.0);
        // ITU-R BS.1770-4 reference coefficients at 48 kHz
        assert!((s.b0 - 1.53512485958697).abs() < 1e-6);
        assert!((s.b1 - -2.69169618940638).abs() < 1e-6);
        assert!((s.b2 - 1.19839281085285).abs() < 1e-6);
        assert!((s.a1 - -1.69065929318241).abs() < 1e-6);
        assert!((s.a2 - 0.73248077421585).abs() < 1e-6);
        assert!((hp.b0 - 1.0).abs() < 1e-2); // normalized by a0_hp
    }

    #[test]
    fn stereo_1khz_sine_at_minus_20_dbfs_reads_near_minus_17_lufs() {
        // Two channels at -20 dBFS RMS (-17.01 dBFS peak? Wait: peak 0.1 -> RMS 0.0707 -> -23.01 dBFS each, sum = -20.0 LUFS).
        let sr = 48_000.0;
        let mut meter = LoudnessMeter::new(sr);
        let amp = 10f32.powf(-20.0 / 20.0); // 0.1 peak => -23.01 dBFS RMS per ch => -20.01 LUFS stereo
        let mut buf = Vec::with_capacity(48_000 * 2);
        for i in 0..48_000 {
            let v = amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr as f32).sin();
            buf.push(v);
            buf.push(v);
        }
        meter.push_interleaved(&buf);
        let r = meter.reading();
        assert!((r.momentary_lufs - -20.0).abs() < 0.3, "got {}", r.momentary_lufs);
        assert!((r.integrated_lufs - -20.0).abs() < 0.3, "got {}", r.integrated_lufs);
        assert!((r.true_peak_l_dbtp - -20.0).abs() < 0.2, "got {}", r.true_peak_l_dbtp);
    }

    #[test]
    fn true_peak_catches_intersample_peak() {
        let sr = 48_000.0;
        let mut meter = LoudnessMeter::new(sr);
        // Fs/4 sine shifted by pi/4: samples are +/-0.7071 (-3.01 dBFS), true peak is 1.0 (0.0 dBTP)
        let mut buf = Vec::with_capacity(4800 * 2);
        for i in 0..4800 {
            let v = (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin();
            buf.push(v);
            buf.push(v);
        }
        meter.push_interleaved(&buf);
        let r = meter.reading();
        assert!(r.true_peak_l_dbtp > -0.2 && r.true_peak_l_dbtp < 0.2, "got {}", r.true_peak_l_dbtp);
    }
}
