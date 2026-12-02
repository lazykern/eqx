//! Graphic EQ gain compensation: for a standard set of fixed-Q peak bands, solves for the
//! filter gains whose combined response passes through each slider value at its centre.

use std::cell::RefCell;

use crate::biquad::{BandParams, ChannelMode, Coeffs, FilterType, ResponsePoint};

pub const GRAPHIC_10_FREQS: [f64; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const GRAPHIC_10_Q: f64 = 1.41;
pub const GRAPHIC_15_FREQS: [f64; 15] = [25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0, 10000.0, 16000.0];
pub const GRAPHIC_15_Q: f64 = 2.15;
pub const GRAPHIC_31_FREQS: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0,
    8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
pub const GRAPHIC_31_Q: f64 = 4.32;
/// Relative tolerance on a band's frequency against its standard centre.
pub const GRAPHIC_FREQ_TOLERANCE: f64 = 0.03;
/// Relative tolerance on a band's Q against the set's nominal Q.
pub const GRAPHIC_Q_TOLERANCE: f64 = 0.1;
pub const GRAPHIC_GAIN_LIMIT: f64 = 24.0;

const SETS: [(&[f64], f64); 3] = [(&GRAPHIC_31_FREQS, GRAPHIC_31_Q), (&GRAPHIC_15_FREQS, GRAPHIC_15_Q), (&GRAPHIC_10_FREQS, GRAPHIC_10_Q)];
const MAX_PASSES: usize = 12;
const TOLERANCE_DB: f64 = 1e-4;
const REF_GAIN_DB: f64 = 12.0;
const STEP_DB: f64 = 0.01;
const SOLVABLE_BELOW: f64 = 0.475;
const CACHE: usize = 8;

fn candidate(b: &BandParams) -> bool {
    b.kind == FilterType::Peak && b.role.is_none()
}

fn near(v: f64, nominal: f64, tol: f64) -> bool {
    (v / nominal - 1.0).abs() <= tol
}

/// Indices into `bands` of a standard 31, 15 or 10-band graphic set, one per centre in
/// ascending order, whatever their enabled state or channel routing. The first matching band claims a centre; any others stay ordinary bands.
pub fn detect(bands: &[BandParams]) -> Option<Vec<usize>> {
    SETS.iter().find_map(|&(freqs, q)| {
        let mut picked: Vec<usize> = Vec::with_capacity(freqs.len());
        for &c in freqs {
            let i = bands.iter().enumerate().position(|(i, b)| !picked.contains(&i) && candidate(b) && near(b.freq, c, GRAPHIC_FREQ_TOLERANCE) && near(b.q, q, GRAPHIC_Q_TOLERANCE))?;
            picked.push(i);
        }
        Some(picked)
    })
}

/// The size of the standard set `bands` is, with no other bands: 31, 15 or 10. Unlike
/// `detect`, a band switched off or routed to one channel still counts as its slider.
pub fn standard_set_size(bands: &[BandParams]) -> Option<usize> {
    SETS.iter().find_map(|&(freqs, q)| {
        if bands.len() != freqs.len() {
            return None;
        }
        let mut used = vec![false; bands.len()];
        for &c in freqs {
            let i = (0..bands.len()).find(|&i| {
                let b = &bands[i];
                !used[i] && b.kind == FilterType::Peak && b.role.is_none() && near(b.freq, c, GRAPHIC_FREQ_TOLERANCE) && near(b.q, q, GRAPHIC_Q_TOLERANCE)
            })?;
            used[i] = true;
        }
        Some(freqs.len())
    })
}

/// The gains to run for `bands`, index for index, or None when they hold no graphic set.
/// Only enabled Stereo bands are compensated, as if the others were absent: a disabled band
/// contributes nothing and a one-channel band does not shape the Stereo response.
pub fn compensated_gains(bands: &[BandParams], sample_rate: f64) -> Option<Vec<f64>> {
    let idx: Vec<usize> = detect(bands)?.into_iter().filter(|&i| bands[i].enabled && bands[i].channel == ChannelMode::Stereo).collect();
    let set: Vec<BandParams> = idx.iter().map(|&i| bands[i]).collect();
    let solved = if set.is_empty() { Vec::new() } else { cached_solve(&set, sample_rate) };
    let mut gains: Vec<f64> = bands.iter().map(|b| b.gain_db).collect();
    for (&i, g) in idx.iter().zip(solved) {
        gains[i] = g;
    }
    Some(gains)
}

type Key = Vec<u64>;

thread_local! {
    static SOLVED: RefCell<Vec<(Key, Vec<f64>)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static SOLVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn cached_solve(set: &[BandParams], sample_rate: f64) -> Vec<f64> {
    let key: Key = std::iter::once(sample_rate.to_bits()).chain(set.iter().flat_map(|b| [b.freq.to_bits(), b.q.to_bits(), b.gain_db.to_bits()])).collect();
    if let Some(hit) = SOLVED.with_borrow(|c| c.iter().find(|(k, _)| *k == key).map(|(_, g)| g.clone())) {
        return hit;
    }
    let gains = solve(set, sample_rate);
    SOLVED.with_borrow_mut(|c| {
        if c.len() >= CACHE {
            c.remove(0);
        }
        c.push((key, gains.clone()));
    });
    gains
}

fn peak(b: &BandParams, gain_db: f64, sample_rate: f64) -> Coeffs {
    Coeffs::design(&BandParams { gain_db, ..*b }, sample_rate)
}

/// Solves for filter gains so the summed dB response of `set` equals each band's slider value
/// at its centre. Starts from the interaction matrix at a reference gain, then repeatedly
/// re-solves with the matrix of each band's actual shape at its current gain, which corrects
/// the bandwidth growth of large boosts and cuts. A band that would need more than
/// `GRAPHIC_GAIN_LIMIT` is pinned there and the rest are fitted by least squares around it.
/// Bands too close to Nyquist to solve keep their slider value.
pub fn solve(set: &[BandParams], sample_rate: f64) -> Vec<f64> {
    #[cfg(test)]
    SOLVES.with(|s| s.set(s.get() + 1));
    let mut out: Vec<f64> = set.iter().map(|b| b.gain_db).collect();
    let active: Vec<usize> = (0..set.len()).filter(|&i| set[i].freq < SOLVABLE_BELOW * sample_rate).collect();
    if active.is_empty() {
        return out;
    }
    let points: Vec<ResponsePoint> = active.iter().map(|&i| ResponsePoint::new(set[i].freq, sample_rate)).collect();
    let rhs: Vec<f64> = active
        .iter()
        .zip(&points)
        .map(|(&i, p)| out[i] - (0..set.len()).filter(|j| !active.contains(j)).map(|j| peak(&set[j], out[j], sample_rate).magnitude_db_at(p)).sum::<f64>())
        .collect();

    let n = active.len();
    let response = |g: &[f64]| -> Vec<f64> {
        let coeffs: Vec<Coeffs> = active.iter().zip(g).map(|(&j, &gj)| peak(&set[j], gj, sample_rate)).collect();
        points.iter().map(|p| coeffs.iter().map(|c| c.magnitude_db_at(p)).sum()).collect()
    };
    let column = |j: usize, gain: f64| -> Vec<f64> {
        let c = peak(&set[active[j]], gain, sample_rate);
        points.iter().map(|p| c.magnitude_db_at(p)).collect()
    };
    let mut g = vec![0.0; n];
    let mut pinned = vec![false; n];
    let mut best: Option<(f64, Vec<f64>)> = None;
    for pass in 0..MAX_PASSES + n {
        let cols: Vec<Vec<f64>> = (0..n)
            .map(|j| {
                if pass == 0 {
                    column(j, REF_GAIN_DB).iter().map(|v| v / REF_GAIN_DB).collect()
                } else {
                    let (hi, lo) = (column(j, g[j] + STEP_DB), column(j, g[j] - STEP_DB));
                    hi.iter().zip(lo).map(|(a, b)| (a - b) / (2.0 * STEP_DB)).collect()
                }
            })
            .collect();
        let now = response(&g);
        let resid: Vec<f64> = rhs.iter().zip(&now).map(|(t, r)| t - r).collect();
        let free: Vec<usize> = (0..n).filter(|&k| !pinned[k]).collect();
        let step = if free.len() == n {
            lu_solve((0..n).map(|i| cols.iter().map(|c| c[i]).collect()).collect(), resid)
        } else {
            let normal = free.iter().map(|&a| free.iter().map(|&b| dot(&cols[a], &cols[b])).collect()).collect();
            lu_solve(normal, free.iter().map(|&a| dot(&cols[a], &resid)).collect())
        };
        let Some(step) = step else { break };
        let mut newly = false;
        for (&k, d) in free.iter().zip(step) {
            let v = g[k] + d;
            if v.abs() > GRAPHIC_GAIN_LIMIT {
                pinned[k] = true;
                newly = true;
            }
            g[k] = v.clamp(-GRAPHIC_GAIN_LIMIT, GRAPHIC_GAIN_LIMIT);
        }
        let err: f64 = rhs.iter().zip(response(&g)).map(|(t, r)| (t - r).powi(2)).sum();
        if best.as_ref().is_none_or(|(e, _)| err < *e) {
            best = Some((err, g.clone()));
        }
        if !newly && err.sqrt() < TOLERANCE_DB {
            break;
        }
    }
    if let Some((_, g)) = best {
        for (&i, v) in active.iter().zip(g) {
            out[i] = v;
        }
    }
    out
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Gaussian elimination with partial pivoting; None for a singular system.
fn lu_solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let p = (col..n).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        if a[p][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, p);
        b.swap(col, p);
        let (top, rest) = a.split_at_mut(col + 1);
        let pivot = &top[col];
        for (k, row) in rest.iter_mut().enumerate() {
            let f = row[col] / pivot[col];
            if f != 0.0 {
                for (x, y) in row[col..].iter_mut().zip(&pivot[col..]) {
                    *x -= f * y;
                }
                b[col + 1 + k] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = a[i][i + 1..].iter().zip(&x[i + 1..]).map(|(c, v)| c * v).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biquad::BandRole;

    const RATES: [f64; 3] = [44_100.0, 48_000.0, 96_000.0];

    #[test]
    fn standard_set_size_needs_the_whole_set_and_nothing_else() {
        let set = |freqs: &[f64], q: f64| -> Vec<BandParams> { freqs.iter().map(|&f| BandParams::new(FilterType::Peak, f, 0.0, q)).collect() };
        assert_eq!(standard_set_size(&set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q)), Some(10));
        assert_eq!(standard_set_size(&set(&GRAPHIC_15_FREQS, GRAPHIC_15_Q)), Some(15));
        assert_eq!(standard_set_size(&set(&GRAPHIC_31_FREQS, GRAPHIC_31_Q)), Some(31));
        let mut off = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q);
        off[3].enabled = false;
        off[4].channel = ChannelMode::Left;
        off.reverse();
        assert_eq!(standard_set_size(&off), Some(10));
        let mut extra = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q);
        extra.push(BandParams::new(FilterType::Peak, 3000.0, 0.0, 1.0));
        assert_eq!(standard_set_size(&extra), None);
        assert!(detect(&extra).is_some());
        let mut moved = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q);
        moved[2].freq = 140.0;
        assert_eq!(standard_set_size(&moved), None);
        let mut shelf = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q);
        shelf[0].kind = FilterType::LowShelf;
        assert_eq!(standard_set_size(&shelf), None);
        let mut tone = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q);
        tone[5].role = BandRole::Mid;
        assert_eq!(standard_set_size(&tone), None);
        assert_eq!(standard_set_size(&[]), None);
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn set(freqs: &[f64], q: f64, gains: &[f64]) -> Vec<BandParams> {
        freqs.iter().zip(gains).map(|(&f, &g)| BandParams::new(FilterType::Peak, f, g, q)).collect()
    }

    fn at_centres(bands: &[BandParams], gains: &[f64], rate: f64) -> Vec<f64> {
        bands
            .iter()
            .map(|b| {
                let p = ResponsePoint::new(b.freq, rate);
                bands.iter().zip(gains).map(|(x, &g)| peak(x, g, rate).magnitude_db_at(&p)).sum()
            })
            .collect()
    }

    fn max_error(bands: &[BandParams], gains: &[f64], rate: f64) -> f64 {
        at_centres(bands, gains, rate).iter().zip(bands).map(|(a, b)| (a - b.gain_db).abs()).fold(0.0, f64::max)
    }

    /// Worst centre error over random targets, and the worst among solutions with no gain at the limit.
    fn worst(freqs: &[f64], q: f64, range: f64, rate: f64) -> (f64, f64) {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut all, mut unclamped) = (0.0f64, 0.0f64);
        for _ in 0..200 {
            let targets: Vec<f64> = freqs.iter().map(|_| (rng.next() * 2.0 - 1.0) * range).collect();
            let bands = set(freqs, q, &targets);
            let g = solve(&bands, rate);
            assert!(g.iter().all(|v| v.abs() <= GRAPHIC_GAIN_LIMIT));
            let e = max_error(&bands, &g, rate);
            all = all.max(e);
            if g.iter().all(|v| v.abs() < GRAPHIC_GAIN_LIMIT) {
                unclamped = unclamped.max(e);
            }
        }
        (all, unclamped)
    }

    #[test]
    fn response_passes_through_every_slider() {
        for (freqs, q) in SETS {
            for rate in RATES {
                let (w12, _) = worst(freqs, q, 12.0, rate);
                let (w24, w24_free) = worst(freqs, q, 24.0, rate);
                eprintln!("{:2} bands @ {rate}: ±12 worst {w12:.5} dB, ±24 worst {w24:.2} dB ({w24_free:.5} dB when no gain hits ±24)", freqs.len());
                assert!(w12 < 0.5, "{} bands @ {rate}: {w12}", freqs.len());
                assert!(w24_free < 0.5, "{} bands @ {rate}: {w24_free}", freqs.len());
            }
        }
    }

    #[test]
    fn neighbouring_boosts_stop_adding_up() {
        let mut gains = [0.0; 10];
        gains[5] = 6.0;
        gains[6] = 6.0;
        let bands = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q, &gains);
        let at = |g: &[f64], f: f64| -> f64 { bands.iter().zip(g).map(|(b, &x)| peak(b, x, 48_000.0).magnitude_db(f, 48_000.0)).sum() };
        let g = solve(&bands, 48_000.0);
        eprintln!("1k/2k +6: uncompensated {:.2}/{:.2} dB at 1k/1.41k, compensated {:.2}/{:.2} dB with gains {:.2}/{:.2}", at(&gains, 1000.0), at(&gains, 1414.0), at(&g, 1000.0), at(&g, 1414.0), g[5], g[6]);
        assert!(at(&gains, 1000.0) > 6.5);
        assert!((at(&g, 1000.0) - 6.0).abs() < 1e-3 && (at(&g, 2000.0) - 6.0).abs() < 1e-3);
        assert!(at(&g, 1414.0) < at(&gains, 1414.0));
    }

    #[test]
    fn single_and_full_sliders() {
        for (freqs, q) in SETS {
            for rate in RATES {
                let mut edge = 0.0f64;
                for k in 0..freqs.len() {
                    for v in [18.0, -18.0, 24.0] {
                        let mut t = vec![0.0; freqs.len()];
                        t[k] = v;
                        let bands = set(freqs, q, &t);
                        let e = max_error(&bands, &solve(&bands, rate), rate);
                        if v.abs() < 24.0 {
                            assert!(e < 0.5, "{} bands @ {rate}, {v} at {k}: {e}", freqs.len());
                        }
                        edge = edge.max(e);
                    }
                }
                eprintln!("{:2} bands @ {rate}: one slider at +24, worst {edge:.2} dB", freqs.len());
                for v in [24.0, -24.0] {
                    let bands = set(freqs, q, &vec![v; freqs.len()]);
                    let e = max_error(&bands, &solve(&bands, rate), rate);
                    assert!(e < 0.5, "{} bands @ {rate}, all {v}: {e}", freqs.len());
                }
            }
        }
    }

    #[test]
    fn detects_standard_sets_within_tolerance() {
        let ten = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q, &[0.0; 10]);
        assert_eq!(detect(&ten), Some((0..10).collect()));
        let iso10 = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
        assert!(detect(&set(&iso10, std::f64::consts::SQRT_2, &[0.0; 10])).is_some());
        assert_eq!(detect(&set(&GRAPHIC_15_FREQS, 2.1, &[0.0; 15])).map(|v| v.len()), Some(15));
        assert_eq!(detect(&set(&GRAPHIC_31_FREQS, 4.3, &[0.0; 31])).map(|v| v.len()), Some(31));

        let mut mixed = vec![BandParams::new(FilterType::HighPass, 30.0, 0.0, 0.71), BandParams { role: BandRole::Bass, ..BandParams::new(FilterType::Peak, 1000.0, 3.0, 1.41) }];
        mixed.extend(ten.iter().rev().copied());
        mixed.push(BandParams::new(FilterType::Peak, 1000.0, 2.0, 1.41));
        assert_eq!(detect(&mixed), Some((2..12).rev().collect()), "tone, filter and duplicate bands stay out of the set");
    }

    #[test]
    fn rejects_non_standard_sets() {
        let ten = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q, &[0.0; 10]);
        let with = |f: &dyn Fn(&mut BandParams)| {
            let mut b = ten.clone();
            f(&mut b[4]);
            detect(&b)
        };
        assert!(with(&|b| b.enabled = false).is_some());
        assert!(with(&|b| b.channel = ChannelMode::Left).is_some());
        assert!(with(&|b| b.role = BandRole::Mid).is_none());
        assert!(with(&|b| b.kind = FilterType::LowShelf).is_none());
        assert!(with(&|b| b.q = 1.0).is_none());
        assert!(with(&|b| b.freq = 540.0).is_none());
        assert!(with(&|b| b.freq = 510.0).is_some());
        assert!(detect(&ten[..9]).is_none());
        assert!(detect(&set(&GRAPHIC_31_FREQS, 3.0, &[0.0; 31])).is_none());
        assert_eq!(detect(&set(&GRAPHIC_31_FREQS, GRAPHIC_10_Q, &[0.0; 31])).map(|v| v.len()), Some(10), "octave-Q bands on the octave centres");
        assert!(detect(&[]).is_none());
    }

    #[test]
    fn disabled_or_routed_band_keeps_the_rest_compensated() {
        let sum_at = |bands: &[BandParams], g: &[f64], f: f64| -> f64 { bands.iter().zip(g).filter(|(b, _)| b.enabled && b.channel == ChannelMode::Stereo).map(|(b, &x)| peak(b, x, 48_000.0).magnitude_db(f, 48_000.0)).sum() };
        for off in [0usize, 5] {
            for routed in [false, true] {
                let mut bands = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q, &[6.0; 10]);
                if routed {
                    bands[off].channel = ChannelMode::Left;
                } else {
                    bands[off].enabled = false;
                }
                let g = compensated_gains(&bands, 48_000.0).expect("set still detected");
                assert_eq!(g[off], 6.0);
                for (i, b) in bands.iter().enumerate().filter(|(i, _)| *i != off) {
                    let at = sum_at(&bands, &g, b.freq);
                    assert!((at - 6.0).abs() < 0.05, "off {off} routed {routed} band {i}: {at}");
                }
            }
        }
    }

    #[test]
    fn tone_bands_and_others_keep_their_gain() {
        let mut bands = set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q, &[6.0; 10]);
        bands.insert(0, BandParams { role: BandRole::Bass, ..BandParams::new(FilterType::LowShelf, 100.0, 4.0, 0.71) });
        bands.push(BandParams::new(FilterType::Peak, 3000.0, -3.0, 4.0));
        let g = compensated_gains(&bands, 48_000.0).unwrap();
        assert_eq!((g[0], g[11]), (4.0, -3.0));
        assert!(g[1..11].iter().all(|v| *v < 6.0), "{g:?}");
    }

    #[test]
    fn solve_is_cached_and_deterministic() {
        let bands = set(&GRAPHIC_15_FREQS, GRAPHIC_15_Q, &[3.0, -2.0, 5.0, 0.0, 1.0, 7.0, -6.0, 2.0, 0.5, -1.0, 4.0, 3.0, -8.0, 2.0, 6.0]);
        let before = SOLVES.with(|s| s.get());
        let a = compensated_gains(&bands, 44_100.0).unwrap();
        let b = compensated_gains(&bands, 44_100.0).unwrap();
        assert_eq!(SOLVES.with(|s| s.get()) - before, 1);
        let c = compensated_gains(&bands, 48_000.0).unwrap();
        assert_eq!(SOLVES.with(|s| s.get()) - before, 2, "the rate is part of the key");
        let fresh = std::thread::spawn(move || compensated_gains(&bands, 44_100.0).unwrap()).join().unwrap();
        assert!(a.iter().zip(&b).chain(a.iter().zip(&fresh)).all(|(x, y)| x.to_bits() == y.to_bits()));
        assert_ne!(a, c);
    }

    #[test]
    fn bands_beyond_nyquist_keep_their_value() {
        let t: Vec<f64> = (0..31).map(|i| if i % 2 == 0 { 3.0 } else { -3.0 }).collect();
        let g = solve(&set(&GRAPHIC_31_FREQS, GRAPHIC_31_Q, &t), 32_000.0);
        assert_eq!(&g[29..], &t[29..]);
        assert!(g.iter().all(|v| v.is_finite()));
    }
}
