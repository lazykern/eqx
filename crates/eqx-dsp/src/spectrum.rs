use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

pub const BANDS: usize = 96;
const SIZE: usize = 4096;
const FLOOR_DB: f32 = -100.0;

pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    ring: Vec<f32>,
    pos: usize,
    scratch: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    edges: Vec<(usize, usize)>,
    smoothed: Vec<f32>,
    pub sample_rate: f64,
}

impl Analyzer {
    pub fn new(sample_rate: f64) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(SIZE);
        let window = (0..SIZE).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / SIZE as f32).cos()).collect();
        let bin_hz = sample_rate / SIZE as f64;
        let edges = (0..BANDS)
            .map(|b| {
                let lo = 20.0 * (1000.0f64).powf(b as f64 / BANDS as f64);
                let hi = 20.0 * (1000.0f64).powf((b + 1) as f64 / BANDS as f64);
                let lo_bin = ((lo / bin_hz).floor() as usize).max(1);
                if lo_bin >= SIZE / 2 {
                    return (0, 0);
                }
                let hi_bin = ((hi / bin_hz).ceil() as usize).clamp(lo_bin + 1, SIZE / 2);
                (lo_bin, hi_bin)
            })
            .collect();
        let fft_scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        Self { fft, window, ring: vec![0.0; SIZE], pos: 0, scratch: vec![Complex::new(0.0, 0.0); SIZE], fft_scratch, edges, smoothed: vec![FLOOR_DB; BANDS], sample_rate }
    }

    pub fn push(&mut self, samples: &[f32]) {
        for s in samples {
            self.ring[self.pos] = if s.is_finite() { *s } else { 0.0 };
            self.pos = (self.pos + 1) % SIZE;
        }
    }

    pub fn compute(&mut self, release_db: f32) -> &[f32] {
        for i in 0..SIZE {
            self.scratch[i] = Complex::new(self.ring[(self.pos + i) % SIZE] * self.window[i], 0.0);
        }
        self.fft.process_with_scratch(&mut self.scratch, &mut self.fft_scratch);
        let norm = 4.0 / SIZE as f32;
        for (b, (lo, hi)) in self.edges.iter().enumerate() {
            if lo >= hi {
                self.smoothed[b] = (self.smoothed[b] - release_db).max(FLOOR_DB);
                continue;
            }
            let peak = self.scratch[*lo..*hi].iter().map(|c| c.norm()).fold(0.0f32, f32::max) * norm;
            let db = if peak > 1e-9 { (20.0 * peak.log10()).max(FLOOR_DB) } else { FLOOR_DB };
            self.smoothed[b] = if db > self.smoothed[b] { db } else { (self.smoothed[b] - release_db).max(db) };
        }
        &self.smoothed
    }

    pub fn band_center_hz(band: usize) -> f64 {
        20.0 * (1000.0f64).powf((band as f64 + 0.5) / BANDS as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs_and_runs_at_low_sample_rates() {
        for rate in [8_000.0, 16_000.0, 22_050.0, 32_000.0, 48_000.0] {
            let mut a = Analyzer::new(rate);
            let tone: Vec<f32> = (0..SIZE).map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate).sin() as f32 * 0.5).collect();
            a.push(&tone);
            let out = a.compute(1.0).to_vec();
            assert_eq!(out.len(), BANDS);
            assert!(out.iter().all(|v| v.is_finite() && *v >= FLOOR_DB));
            let above = (0..BANDS).filter(|&b| Analyzer::band_center_hz(b) > rate / 2.0);
            for b in above {
                assert_eq!(out[b], FLOOR_DB, "{rate} band {b}");
            }
        }
    }
}
