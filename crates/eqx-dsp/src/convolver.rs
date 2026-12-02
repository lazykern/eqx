use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use rustfft::num_complex::Complex;

use crate::biquad::{BiquadState, ChannelMode, Coeffs};
use crate::chain::{balance_gains, db_to_lin, EqSettings};

pub const PART: usize = 256;
const TAIL_PART: usize = 4096;
const MAX_WAV_BYTES: u64 = 16 * 1024 * 1024;
const MAX_IR_SECS: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StagePlan {
    size: usize,
    offset: usize,
    parts: usize,
}

fn stage_plan(frames: usize) -> Vec<StagePlan> {
    let mut plan = Vec::new();
    if frames > PART {
        let end = frames.min(TAIL_PART);
        plan.push(StagePlan { size: PART, offset: PART, parts: (end - PART).div_ceil(PART) });
    }
    if frames > TAIL_PART {
        plan.push(StagePlan { size: TAIL_PART, offset: TAIL_PART, parts: (frames - TAIL_PART).div_ceil(TAIL_PART) });
    }
    plan
}

#[derive(Clone, Debug)]
pub struct PreparedKernel {
    pub head: [f32; PART],
    pub stages: Vec<Vec<Complex<f32>>>,
}

#[derive(Clone, Debug)]
pub struct PreparedIr {
    pub path: String,
    pub sample_rate: f64,
    pub frames: usize,
    pub true_stereo: bool,
    pub fingerprint: u64,
    pub ll: PreparedKernel,
    pub lr: Option<PreparedKernel>,
    pub rl: Option<PreparedKernel>,
    pub rr: PreparedKernel,
}

impl PartialEq for PreparedIr {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && (self.sample_rate - other.sample_rate).abs() < 0.5
            && self.frames == other.frames
            && self.fingerprint == other.fingerprint
    }
}

impl PreparedIr {
    pub fn heap_bytes(&self) -> usize {
        let kernel = |k: &PreparedKernel| {
            std::mem::size_of::<PreparedKernel>() + k.stages.iter().map(|s| s.len() * std::mem::size_of::<Complex<f32>>()).sum::<usize>()
        };
        std::mem::size_of::<Self>()
            + self.path.len()
            + kernel(&self.ll)
            + kernel(&self.rr)
            + self.lr.as_ref().map_or(0, kernel)
            + self.rl.as_ref().map_or(0, kernel)
    }
}

fn prepare_kernel(samples: &[f32], plan: &[StagePlan], planner: &mut RealFftPlanner<f32>) -> PreparedKernel {
    let mut head = [0.0f32; PART];
    let head_len = samples.len().min(PART);
    head[..head_len].copy_from_slice(&samples[..head_len]);
    let stages = plan
        .iter()
        .map(|st| {
            let fft = planner.plan_fft_forward(st.size * 2);
            let bins = st.size + 1;
            let mut time = vec![0.0f32; st.size * 2];
            let mut scratch = fft.make_scratch_vec();
            let mut spectra = vec![Complex::new(0.0, 0.0); st.parts * bins];
            for (p, dst) in spectra.chunks_exact_mut(bins).enumerate() {
                time.fill(0.0);
                let start = (st.offset + p * st.size).min(samples.len());
                let end = (start + st.size).min(samples.len());
                time[..end - start].copy_from_slice(&samples[start..end]);
                let _ = fft.process_with_scratch(&mut time, dst, &mut scratch);
            }
            spectra
        })
        .collect();
    PreparedKernel { head, stages }
}

fn fingerprint(channels: &[Vec<f32>]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    channels.len().hash(&mut h);
    for c in channels {
        c.len().hash(&mut h);
        for v in c {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

pub fn prepare_ir_channels(path: impl Into<String>, channels: &[Vec<f32>], sample_rate: f64) -> Result<Arc<PreparedIr>, String> {
    if channels.is_empty() {
        return Err("IR has no channels".into());
    }
    let frames = channels[0].len();
    if frames == 0 {
        return Err("IR is empty".into());
    }
    if channels.iter().any(|c| c.len() != frames) {
        return Err("IR channels have different lengths".into());
    }
    let plan = stage_plan(frames);
    let mut planner = RealFftPlanner::<f32>::new();
    let mut prep = |c: &[f32]| prepare_kernel(c, &plan, &mut planner);
    let fingerprint = fingerprint(channels);

    let (true_stereo, ll, lr, rl, rr) = match channels.len() {
        1 => {
            let k = prep(&channels[0]);
            (false, k.clone(), None, None, k)
        }
        2 => (false, prep(&channels[0]), None, None, prep(&channels[1])),
        4 => (true, prep(&channels[0]), Some(prep(&channels[1])), Some(prep(&channels[2])), prep(&channels[3])),
        n => return Err(format!("unsupported IR channel count {n}; expected 1, 2, or 4")),
    };
    Ok(Arc::new(PreparedIr { path: path.into(), sample_rate, frames, true_stereo, fingerprint, ll, lr, rl, rr }))
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..32 {
        term *= x / (2.0 * k as f64);
        sum += term * term;
    }
    sum
}

fn resample_sinc(input: &[f32], from_sr: f64, to_sr: f64) -> Vec<f32> {
    if input.is_empty() || (from_sr - to_sr).abs() < 0.5 {
        return input.to_vec();
    }
    const HALF_LOBES: f64 = 16.0;
    const BETA: f64 = 8.5;
    const WIN_RES: usize = 4096;
    let inv_i0_beta = 1.0 / bessel_i0(BETA);
    let window: Vec<f64> = (0..=WIN_RES + 1)
        .map(|i| {
            let r = (i as f64 / WIN_RES as f64).min(1.0);
            bessel_i0(BETA * (1.0 - r * r).sqrt()) * inv_i0_beta
        })
        .collect();
    let ratio = from_sr / to_sr;
    let half = HALF_LOBES * ratio.max(1.0);
    let half_taps = half.ceil() as isize;
    // Bandwidth-limit to the lower Nyquist when downsampling to prevent aliasing.
    let cutoff = (to_sr / from_sr).min(1.0) * 0.92;
    let gain = from_sr / to_sr;
    let out_len = ((input.len() as f64) * to_sr / from_sr).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let center = pos.floor() as isize;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        for k in (center - half_taps + 1)..=(center + half_taps) {
            let d = pos - k as f64;
            let r = d.abs() / half;
            if r >= 1.0 {
                continue;
            }
            let wf = r * WIN_RES as f64;
            let wi = wf as usize;
            let w = window[wi] + (window[wi + 1] - window[wi]) * (wf - wi as f64);
            let x = std::f64::consts::PI * cutoff * d;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
            let coef = sinc * cutoff * w;
            norm += coef;
            if k >= 0 && (k as usize) < input.len() {
                acc += input[k as usize] as f64 * coef;
            }
        }
        out.push(if norm.abs() > 1e-12 { (acc / norm * gain) as f32 } else { 0.0 });
    }
    out
}

pub fn parse_wav(bytes: &[u8]) -> Result<(Vec<Vec<f32>>, f64), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a valid RIFF/WAVE file".into());
    }
    let mut pos = 12usize;
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        if id == b"fmt " && size >= 16 && body_end - body_start >= 16 {
            let b = &bytes[body_start..body_end];
            let mut fmt_tag = u16::from_le_bytes([b[0], b[1]]);
            let ch = u16::from_le_bytes([b[2], b[3]]);
            let sr = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            let bits = u16::from_le_bytes([b[14], b[15]]);
            if fmt_tag == 0xFFFE && b.len() >= 26 {
                fmt_tag = u16::from_le_bytes([b[24], b[25]]);
            }
            format = Some((fmt_tag, ch, sr, bits));
        } else if id == b"data" {
            data = Some(&bytes[body_start..body_end]);
        }
        pos = body_start.saturating_add(size + (size & 1));
    }

    let (fmt_tag, ch, sr, bits) = format.ok_or_else(|| "WAV missing fmt chunk".to_string())?;
    let raw = data.ok_or_else(|| "WAV missing data chunk".to_string())?;
    if !(8_000..=384_000).contains(&sr) {
        return Err(format!("unsupported WAV sample rate {sr}"));
    }
    if !matches!(ch, 1 | 2 | 4) {
        return Err(format!("unsupported WAV channel count {ch}; expected 1, 2, or 4"));
    }
    let bytes_per_sample = (bits / 8) as usize;
    let frame_bytes = (ch as usize) * bytes_per_sample;
    if frame_bytes == 0 || !matches!((fmt_tag, bits), (1, 16) | (1, 24) | (1, 32) | (3, 32)) {
        return Err(format!("unsupported WAV format tag {fmt_tag} ({bits}-bit)"));
    }
    let frames = raw.len() / frame_bytes;
    let max_frames = ((sr as f64) * MAX_IR_SECS) as usize;
    if frames == 0 || frames > max_frames {
        return Err(format!("WAV length ({frames} frames) must be 1..={max_frames} frames"));
    }

    let mut out = vec![Vec::with_capacity(frames); ch as usize];
    for f in 0..frames {
        let base = f * frame_bytes;
        for (c, ch_out) in out.iter_mut().enumerate() {
            let off = base + c * bytes_per_sample;
            let sample = match (fmt_tag, bits) {
                (1, 16) => i16::from_le_bytes([raw[off], raw[off + 1]]) as f32 / 32768.0,
                (1, 24) => {
                    let sign = if raw[off + 2] & 0x80 != 0 { 0xFF } else { 0x00 };
                    i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], sign]) as f32 / 8_388_608.0
                }
                (1, 32) => i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]) as f32 / 2_147_483_648.0,
                (3, 32) => {
                    let v = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                    if v.is_finite() { v } else { 0.0 }
                }
                _ => 0.0,
            };
            ch_out.push(sample);
        }
    }
    Ok((out, sr as f64))
}

fn parse_f80_be(b: &[u8]) -> Option<f64> {
    if b.len() < 10 {
        return None;
    }
    let sign = if b[0] & 0x80 != 0 { -1.0 } else { 1.0 };
    let exp = (((b[0] & 0x7F) as i32) << 8) | (b[1] as i32);
    let hi = u32::from_be_bytes([b[2], b[3], b[4], b[5]]) as u64;
    let lo = u32::from_be_bytes([b[6], b[7], b[8], b[9]]) as u64;
    let mantissa = (hi << 32) | lo;
    if exp == 0 && mantissa == 0 {
        return Some(0.0);
    }
    if exp == 0x7FFF {
        return None;
    }
    let val = (mantissa as f64) * 2f64.powi(exp - 16383 - 63);
    Some(sign * val)
}

pub fn parse_aiff(bytes: &[u8]) -> Result<(Vec<Vec<f32>>, f64), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" || (&bytes[8..12] != b"AIFF" && &bytes[8..12] != b"AIFC") {
        return Err("not a valid FORM/AIFF file".into());
    }
    let is_aifc = &bytes[8..12] == b"AIFC";
    let mut pos = 12usize;
    let mut comm: Option<(u16, usize, u16, f64, [u8; 4])> = None;
    let mut ssnd: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_be_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        if id == b"COMM" && body_end - body_start >= 18 {
            let b = &bytes[body_start..body_end];
            let ch = i16::from_be_bytes([b[0], b[1]]) as u16;
            let frames = u32::from_be_bytes([b[2], b[3], b[4], b[5]]) as usize;
            let bits = i16::from_be_bytes([b[6], b[7]]) as u16;
            let sr = parse_f80_be(&b[8..18]).unwrap_or(0.0);
            let comp = if is_aifc && b.len() >= 22 { [b[18], b[19], b[20], b[21]] } else { *b"NONE" };
            comm = Some((ch, frames, bits, sr, comp));
        } else if id == b"SSND" && body_end - body_start >= 8 {
            let b = &bytes[body_start..body_end];
            let offset = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
            let audio_start = (8 + offset).min(b.len());
            ssnd = Some(&b[audio_start..]);
        }
        pos = body_start.saturating_add(size + (size & 1));
    }

    let (ch, header_frames, bits, sr, comp) = comm.ok_or_else(|| "AIFF missing COMM chunk".to_string())?;
    let raw = ssnd.ok_or_else(|| "AIFF missing SSND chunk".to_string())?;
    if !(8_000.0..=384_000.0).contains(&sr) || !sr.is_finite() {
        return Err(format!("unsupported AIFF sample rate {sr}"));
    }
    if !matches!(ch, 1 | 2 | 4) {
        return Err(format!("unsupported AIFF channel count {ch}; expected 1, 2, or 4"));
    }
    let little_endian = &comp == b"sowt";
    let float32 = &comp == b"fl32" || &comp == b"FL32";
    if &comp != b"NONE" && !little_endian && !float32 {
        return Err(format!("unsupported AIFF compression {:?}", std::str::from_utf8(&comp).unwrap_or("?")));
    }
    if (!float32 && !matches!(bits, 16 | 24 | 32)) || (float32 && bits != 32) {
        return Err(format!("unsupported AIFF bit depth {bits}"));
    }
    let bytes_per_sample = (bits / 8) as usize;
    let frame_bytes = (ch as usize) * bytes_per_sample;
    let frames = header_frames.min(raw.len() / frame_bytes);
    let max_frames = (sr * MAX_IR_SECS) as usize;
    if frames == 0 || frames > max_frames {
        return Err(format!("AIFF length ({frames} frames) must be 1..={max_frames} frames"));
    }

    let mut out = vec![Vec::with_capacity(frames); ch as usize];
    for f in 0..frames {
        let base = f * frame_bytes;
        for (c, ch_out) in out.iter_mut().enumerate() {
            let off = base + c * bytes_per_sample;
            let sample = match (float32, little_endian, bits) {
                (true, _, 32) => {
                    let v = f32::from_be_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                    if v.is_finite() { v } else { 0.0 }
                }
                (false, true, 16) => i16::from_le_bytes([raw[off], raw[off + 1]]) as f32 / 32768.0,
                (false, false, 16) => i16::from_be_bytes([raw[off], raw[off + 1]]) as f32 / 32768.0,
                (false, true, 24) => {
                    let sign = if raw[off + 2] & 0x80 != 0 { 0xFF } else { 0x00 };
                    i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], sign]) as f32 / 8_388_608.0
                }
                (false, false, 24) => {
                    let sign = if raw[off] & 0x80 != 0 { 0xFF } else { 0x00 };
                    i32::from_be_bytes([sign, raw[off], raw[off + 1], raw[off + 2]]) as f32 / 8_388_608.0
                }
                (false, true, 32) => i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]) as f32 / 2_147_483_648.0,
                (false, false, 32) => i32::from_be_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]) as f32 / 2_147_483_648.0,
                _ => 0.0,
            };
            ch_out.push(sample);
        }
    }
    Ok((out, sr))
}

/// Parses WAV, Viper4Android/HeSuVi `.irs` (RIFF/WAVE), or uncompressed AIFF/AIFC IR bytes.
pub fn parse_ir_bytes(bytes: &[u8]) -> Result<(Vec<Vec<f32>>, f64), String> {
    if bytes.len() >= 12 && &bytes[0..4] == b"FORM" && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC") {
        parse_aiff(bytes)
    } else {
        parse_wav(bytes)
    }
}

pub fn load_ir(path: &Path, target_sr: f64) -> Result<Arc<PreparedIr>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if meta.len() > MAX_WAV_BYTES {
        return Err(format!("IR file exceeds {} MB limit", MAX_WAV_BYTES / (1024 * 1024)));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let (channels, wav_sr) = parse_ir_bytes(&bytes)?;
    let resampled: Vec<Vec<f32>> = channels.iter().map(|c| resample_sinc(c, wav_sr, target_sr)).collect();
    prepare_ir_channels(path.to_string_lossy().into_owned(), &resampled, target_sr)
}

/// Renders the linear impulse response of the EQ (and optionally headphone correction) without
/// dynamic effects or limiter lookahead/gain reduction.
pub fn render_eq_ir(settings: &EqSettings, include_correction: bool, sample_rate: f64, frames: usize) -> Vec<[f32; 2]> {
    let frames = frames.clamp(64, (sample_rate * MAX_IR_SECS) as usize);
    let clean = EqSettings {
        effects: Vec::new(),
        limiter_ceiling_db: 24.0,
        bypass: false,
        eq_bypass: false,
        correction: if include_correction { settings.correction.clone() } else { None },
        ..settings.clone()
    };
    let preamp = db_to_lin(clean.effective_preamp_db(sample_rate)) as f32;
    let (gain_l, gain_r) = balance_gains(clean.balance);
    let mut filters: Vec<(Coeffs, ChannelMode, BiquadState, BiquadState)> = clean
        .processing_bands(sample_rate)
        .filter(|b| b.enabled)
        .map(|b| (Coeffs::design(&b, sample_rate), b.channel, BiquadState::default(), BiquadState::default()))
        .collect();

    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let mut a = if i == 0 { preamp } else { 0.0 };
        let mut b = a;
        for (c, mode, sl, sr) in &mut filters {
            match mode {
                ChannelMode::Stereo => {
                    a = sl.process(c, a);
                    b = sr.process(c, b);
                }
                ChannelMode::Left => a = sl.process(c, a),
                ChannelMode::Right => b = sr.process(c, b),
                ChannelMode::Mid => {
                    let m = (a + b) * 0.5;
                    let s = (a - b) * 0.5;
                    let m2 = sl.process(c, m);
                    a = m2 + s;
                    b = m2 - s;
                }
                ChannelMode::Side => {
                    let m = (a + b) * 0.5;
                    let s = (a - b) * 0.5;
                    let s2 = sr.process(c, s);
                    a = m + s2;
                    b = m - s2;
                }
            }
        }
        out.push([a * gain_l, b * gain_r]);
    }
    out
}

/// Encodes stereo frames as a standard 32-bit IEEE float WAV file (format tag 3).
pub fn encode_wav_f32(samples: &[[f32; 2]], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 8) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate.saturating_mul(8)).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &[l, r] in samples {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

fn prefault<T: Copy>(v: &mut [T]) {
    let step = (4096 / std::mem::size_of::<T>().max(1)).max(1);
    for i in (0..v.len()).step_by(step) {
        unsafe { std::ptr::write_volatile(&mut v[i], v[i]) };
    }
}

fn zeroed<T: Copy>(len: usize, zero: T) -> Vec<T> {
    let mut v = vec![zero; len];
    prefault(&mut v);
    v
}

#[inline]
fn mac(acc: &mut [Complex<f32>], x: &[Complex<f32>], h: &[Complex<f32>]) {
    for ((a, x), h) in acc.iter_mut().zip(x).zip(h) {
        a.re += x.re * h.re - x.im * h.im;
        a.im += x.re * h.im + x.im * h.re;
    }
}

struct Stage {
    size: usize,
    parts: usize,
    ticks: usize,
    tick: usize,
    fdl_pos: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    input: [Vec<f32>; 2],
    fdl: [Vec<Complex<f32>>; 2],
    acc: [Vec<Complex<f32>>; 2],
    ola: [Vec<f32>; 2],
    time: Vec<f32>,
}

impl Stage {
    fn new(plan: StagePlan, planner: &mut RealFftPlanner<f32>) -> Self {
        let n = plan.size * 2;
        let bins = plan.size + 1;
        let zc = Complex::new(0.0f32, 0.0);
        Self {
            size: plan.size,
            parts: plan.parts,
            ticks: plan.size / PART,
            tick: 0,
            fdl_pos: 0,
            fwd: planner.plan_fft_forward(n),
            inv: planner.plan_fft_inverse(n),
            input: [zeroed(n, 0.0), zeroed(n, 0.0)],
            fdl: [zeroed(plan.parts * bins, zc), zeroed(plan.parts * bins, zc)],
            acc: [zeroed(bins, zc), zeroed(bins, zc)],
            ola: [zeroed(n, 0.0), zeroed(n, 0.0)],
            time: zeroed(n, 0.0),
        }
    }

    fn reset(&mut self) {
        let zc = Complex::new(0.0f32, 0.0);
        self.tick = 0;
        self.fdl_pos = 0;
        for ch in 0..2 {
            self.input[ch].fill(0.0);
            self.fdl[ch].fill(zc);
            self.acc[ch].fill(zc);
            self.ola[ch].fill(0.0);
        }
        self.time.fill(0.0);
    }

    fn scratch_len(&self) -> usize {
        self.fwd.get_scratch_len().max(self.inv.get_scratch_len())
    }

    fn mac_part(&mut self, p: usize, paths: &[(usize, usize, &[Complex<f32>])]) {
        let bins = self.size + 1;
        let x_off = ((self.fdl_pos + self.parts - p) % self.parts) * bins;
        let h_off = p * bins;
        for &(in_ch, out_ch, h) in paths {
            mac(&mut self.acc[out_ch], &self.fdl[in_ch][x_off..x_off + bins], &h[h_off..h_off + bins]);
        }
    }

    fn tick(&mut self, paths: &[(usize, usize, &[Complex<f32>])], scratch: &mut [Complex<f32>]) {
        let rest = self.parts - 1;
        let lo = 1 + rest * self.tick / self.ticks;
        let hi = 1 + rest * (self.tick + 1) / self.ticks;
        for p in lo..hi {
            self.mac_part(p, paths);
        }
        self.tick += 1;
        if self.tick < self.ticks {
            return;
        }
        self.tick = 0;

        let bins = self.size + 1;
        let slot = self.fdl_pos * bins;
        for ch in 0..2 {
            self.input[ch][self.size..].fill(0.0);
            let _ = self.fwd.process_with_scratch(&mut self.input[ch], &mut self.fdl[ch][slot..slot + bins], scratch);
        }
        self.mac_part(0, paths);

        let scale = 1.0 / (self.size * 2) as f32;
        for out_ch in 0..2 {
            let acc = &mut self.acc[out_ch];
            acc[0].im = 0.0;
            acc[self.size].im = 0.0;
            let _ = self.inv.process_with_scratch(acc, &mut self.time, scratch);
            acc.fill(Complex::new(0.0, 0.0));
            let (head, tail) = self.ola[out_ch].split_at_mut(self.size);
            for ((o, t), y) in head.iter_mut().zip(tail.iter()).zip(&self.time[..self.size]) {
                *o = *t + *y * scale;
            }
            for (o, y) in tail.iter_mut().zip(&self.time[self.size..]) {
                *o = *y * scale;
            }
        }
        self.fdl_pos = (self.fdl_pos + 1) % self.parts;
    }
}

pub struct ConvolverState {
    ir: Arc<PreparedIr>,
    heads: [[f32; PART]; 4],
    cross: bool,
    in_ring: [[f32; 2 * PART]; 2],
    head_pos: usize,
    block_pos: usize,
    stages: Vec<Stage>,
    scratch: Vec<Complex<f32>>,
}

impl ConvolverState {
    pub fn new(ir: Arc<PreparedIr>) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let stages: Vec<Stage> = stage_plan(ir.frames).into_iter().map(|p| Stage::new(p, &mut planner)).collect();
        let scratch_len = stages.iter().map(Stage::scratch_len).max().unwrap_or(0);
        let rev = |k: Option<&PreparedKernel>| {
            let mut h = [0.0f32; PART];
            if let Some(k) = k {
                for (d, s) in h.iter_mut().zip(k.head.iter().rev()) {
                    *d = *s;
                }
            }
            h
        };
        Self {
            heads: [rev(Some(&ir.ll)), rev(ir.rl.as_ref()), rev(Some(&ir.rr)), rev(ir.lr.as_ref())],
            cross: ir.rl.is_some() || ir.lr.is_some(),
            ir,
            in_ring: [[0.0; 2 * PART]; 2],
            head_pos: 0,
            block_pos: 0,
            stages,
            scratch: zeroed(scratch_len, Complex::new(0.0, 0.0)),
        }
    }

    pub fn matches_ir(&self, ir: &Arc<PreparedIr>) -> bool {
        Arc::ptr_eq(&self.ir, ir) || *self.ir == **ir
    }

    #[inline]
    fn dot_head(rev_head: &[f32; PART], window: &[f32]) -> f32 {
        let mut acc = [0.0f32; 8];
        for (h, x) in rev_head.as_chunks::<8>().0.iter().zip(window.as_chunks::<8>().0) {
            for i in 0..8 {
                acc[i] += h[i] * x[i];
            }
        }
        acc.iter().sum()
    }

    fn process_tail_block(&mut self) {
        let ir = &*self.ir;
        for (si, stage) in self.stages.iter_mut().enumerate() {
            let mut paths: [(usize, usize, &[Complex<f32>]); 4] = [(0, 0, &[]); 4];
            let mut n = 0;
            for (in_ch, out_ch, k) in [(0, 0, Some(&ir.ll)), (1, 0, ir.rl.as_ref()), (1, 1, Some(&ir.rr)), (0, 1, ir.lr.as_ref())] {
                if let Some(k) = k {
                    paths[n] = (in_ch, out_ch, &k.stages[si]);
                    n += 1;
                }
            }
            stage.tick(&paths[..n], &mut self.scratch);
        }
    }

    #[inline]
    pub fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
        let pos = self.head_pos;
        self.in_ring[0][pos] = l;
        self.in_ring[0][pos + PART] = l;
        self.in_ring[1][pos] = r;
        self.in_ring[1][pos + PART] = r;
        let wl = &self.in_ring[0][pos + 1..pos + 1 + PART];
        let wr = &self.in_ring[1][pos + 1..pos + 1 + PART];

        let mut yl = Self::dot_head(&self.heads[0], wl);
        let mut yr = Self::dot_head(&self.heads[2], wr);
        if self.cross {
            yl += Self::dot_head(&self.heads[1], wr);
            yr += Self::dot_head(&self.heads[3], wl);
        }

        if !self.stages.is_empty() {
            for st in &mut self.stages {
                let i = st.tick * PART + self.block_pos;
                yl += st.ola[0][i];
                yr += st.ola[1][i];
                st.input[0][i] = l;
                st.input[1][i] = r;
            }
            self.block_pos += 1;
            if self.block_pos == PART {
                self.process_tail_block();
                self.block_pos = 0;
            }
        }
        self.head_pos = (self.head_pos + 1) % PART;
        (yl, yr)
    }

    /// Zeroes every signal buffer in place, without allocating.
    pub fn reset(&mut self) {
        self.in_ring = [[0.0; 2 * PART]; 2];
        self.head_pos = 0;
        self.block_pos = 0;
        for st in &mut self.stages {
            st.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> f32 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }

    fn noise_ir(len: usize, decay_samples: f64, seed: u64) -> Vec<f32> {
        let mut s = seed;
        (0..len).map(|n| lcg(&mut s) * (-(n as f64) / decay_samples).exp() as f32).collect()
    }

    fn response_db(h: &[f32], sr: f64, freq: f64) -> f64 {
        let w = std::f64::consts::TAU * freq / sr;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (n, &v) in h.iter().enumerate() {
            re += v as f64 * (w * n as f64).cos();
            im -= v as f64 * (w * n as f64).sin();
        }
        10.0 * (re * re + im * im).log10()
    }

    fn band_power_db(h: &[f32], sr: f64) -> f64 {
        let pts = 48;
        let mean = (0..pts)
            .map(|i| {
                let f = 200.0 * (8000.0f64 / 200.0).powf(i as f64 / (pts - 1) as f64);
                10f64.powf(response_db(h, sr, f) / 10.0)
            })
            .sum::<f64>()
            / pts as f64;
        10.0 * mean.log10()
    }

    #[test]
    fn resampled_ir_keeps_convolution_gain() {
        for (from, to) in [(44_100.0, 96_000.0), (44_100.0, 48_000.0), (96_000.0, 48_000.0), (192_000.0, 44_100.0)] {
            let len = (from * 0.3) as usize;
            let tau = from * 0.05;
            let mut s = 1234u64;
            let h: Vec<f32> = (0..len).map(|n| (0.4 + lcg(&mut s)) * (-(n as f64) / tau).exp() as f32).collect();
            let out = resample_sinc(&h, from, to);
            let dc_in = 20.0 * (h.iter().map(|&v| v as f64).sum::<f64>()).abs().log10();
            let dc_out = 20.0 * (out.iter().map(|&v| v as f64).sum::<f64>()).abs().log10();
            let k_in = response_db(&h, from, 1000.0);
            let k_out = response_db(&out, to, 1000.0);
            let bb_in = band_power_db(&h, from);
            let bb_out = band_power_db(&out, to);
            assert!((dc_out - dc_in).abs() < 0.2, "{from}->{to}: DC {dc_in:.2} -> {dc_out:.2} dB");
            assert!((k_out - k_in).abs() < 0.2, "{from}->{to}: 1 kHz {k_in:.2} -> {k_out:.2} dB");
            assert!((bb_out - bb_in).abs() < 0.2, "{from}->{to}: broadband {bb_in:.2} -> {bb_out:.2} dB");
        }
    }

    #[test]
    fn true_stereo_matches_direct_convolution() {
        let frames = 17_003;
        let chans: Vec<Vec<f32>> = (0..4)
            .map(|c| {
                let h = noise_ir(frames, 6000.0, 31 + c as u64);
                let e = h.iter().map(|&v| (v as f64).powi(2)).sum::<f64>().sqrt() as f32;
                h.iter().map(|&v| v / e).collect()
            })
            .collect();
        let ir = prepare_ir_channels("ts", &chans, 48_000.0).unwrap();
        let mut conv = ConvolverState::new(ir);
        let mut s = 5u64;
        let n = 21_000;
        let input: Vec<(f32, f32)> = (0..n).map(|_| (lcg(&mut s) * 0.5, lcg(&mut s) * 0.5)).collect();
        let out: Vec<(f32, f32)> = input.iter().map(|&(l, r)| conv.process_sample(l, r)).collect();
        let mut max_err = 0.0f64;
        for t in (0..n).step_by(3) {
            let (mut yl, mut yr) = (0.0f64, 0.0f64);
            for k in 0..frames.min(t + 1) {
                let (l, r) = input[t - k];
                yl += chans[0][k] as f64 * l as f64 + chans[2][k] as f64 * r as f64;
                yr += chans[3][k] as f64 * r as f64 + chans[1][k] as f64 * l as f64;
            }
            max_err = max_err.max((out[t].0 as f64 - yl).abs()).max((out[t].1 as f64 - yr).abs());
        }
        assert!(max_err < 2.2e-5, "max error {max_err:e}");
    }

    #[test]
    fn delta_alignment_across_partition_boundaries() {
        let len = 12_345;
        for k in [0usize, 255, 256, 4095, 4096, 8191, 8192, len - 1] {
            let mut h = vec![0.0f32; len];
            h[k] = 1.0;
            let ir = prepare_ir_channels("delta", &[h], 48_000.0).unwrap();
            let mut conv = ConvolverState::new(ir);
            for n in 0..len + 600 {
                let x = if n == 5 { 0.75 } else { 0.0 };
                let (yl, yr) = conv.process_sample(x, -x);
                let want = if n == 5 + k { 0.75 } else { 0.0 };
                assert!((yl - want).abs() < 1e-5 && (yr + want).abs() < 1e-5, "k={k} n={n} got {yl}/{yr} want {want}");
            }
        }
    }

    #[test]
    fn long_sparse_true_stereo_matches_direct_convolution() {
        let frames = 131_071;
        let positions = [0usize, 7, 200, 255, 256, 1000, 4095, 4096, 4097, 8191, 8192, 30_000, 4096 * 17 + 3, 4096 * 25, 100_000, 122_880, frames - 1];
        let mut s = 77u64;
        let taps: Vec<Vec<(usize, f32)>> = (0..4).map(|_| positions.iter().map(|&p| (p, lcg(&mut s) * 0.25)).collect()).collect();
        let chans: Vec<Vec<f32>> = taps
            .iter()
            .map(|t| {
                let mut h = vec![0.0f32; frames];
                for &(p, v) in t {
                    h[p] = v;
                }
                h
            })
            .collect();
        let mut conv = ConvolverState::new(prepare_ir_channels("sparse", &chans, 48_000.0).unwrap());
        let n = frames + 3000;
        let input: Vec<(f32, f32)> = (0..n).map(|_| (lcg(&mut s) * 0.5, lcg(&mut s) * 0.5)).collect();
        let mut max_err = 0.0f64;
        for t in 0..n {
            let (ol, or) = conv.process_sample(input[t].0, input[t].1);
            let tap = |c: usize, right: bool| {
                taps[c]
                    .iter()
                    .filter(|(p, _)| *p <= t)
                    .map(|&(p, v)| {
                        let x = input[t - p];
                        v as f64 * if right { x.1 } else { x.0 } as f64
                    })
                    .sum::<f64>()
            };
            let yl = tap(0, false) + tap(2, true);
            let yr = tap(3, true) + tap(1, false);
            max_err = max_err.max((ol as f64 - yl).abs()).max((or as f64 - yr).abs());
        }
        assert!(max_err < 2.2e-5, "max error {max_err:e}");
    }

    #[test]
    #[ignore]
    fn bench_long_ir_callbacks() {
        const BLOCK: usize = 512;
        for sr in [48_000.0f64, 96_000.0] {
            for channels in [2usize, 4] {
                let frames = (sr * 10.0) as usize;
                let chans: Vec<Vec<f32>> = (0..channels).map(|c| noise_ir(frames, sr * 2.0, 7 + c as u64)).collect();
                let ir = prepare_ir_channels("bench", &chans, sr).unwrap();
                let mut conv = ConvolverState::new(ir);
                let mut seed = 99u64;
                let input: Vec<(f32, f32)> = (0..BLOCK * 64).map(|_| (lcg(&mut seed) * 0.1, lcg(&mut seed) * 0.1)).collect();
                let callbacks = (sr * 12.0) as usize / BLOCK;
                let budget = BLOCK as f64 / sr;
                let warmup = (sr * 2.0) as usize / BLOCK;
                let (mut total, mut worst, mut worst_steady) = (0.0f64, 0.0f64, 0.0f64);
                let mut times = Vec::with_capacity(callbacks);
                let mut sink = 0.0f32;
                for cb in 0..callbacks {
                    let chunk = &input[(cb % 64) * BLOCK..(cb % 64 + 1) * BLOCK];
                    let t = std::time::Instant::now();
                    for &(l, r) in chunk {
                        let (a, b) = conv.process_sample(l, r);
                        sink += a + b;
                    }
                    let dt = t.elapsed().as_secs_f64();
                    total += dt;
                    times.push(dt);
                    worst = worst.max(dt);
                    if cb >= warmup {
                        worst_steady = worst_steady.max(dt);
                    }
                }
                let avg = total / callbacks as f64;
                times.sort_by(f64::total_cmp);
                let pct = |q: f64| times[((times.len() - 1) as f64 * q) as usize] * 1e6;
                eprintln!(
                    "sr={} {}: avg {:.1} us ({:.1}% RT), p99 {:.1} us, p99.9 {:.1} us, worst {:.1} us ({:.1}%), steady worst {:.1} us ({:.1}%) of {:.2} ms [{}]",
                    sr as u32,
                    if channels == 4 { "true-stereo" } else { "stereo     " },
                    avg * 1e6,
                    avg / budget * 100.0,
                    pct(0.99),
                    pct(0.999),
                    worst * 1e6,
                    worst / budget * 100.0,
                    worst_steady * 1e6,
                    worst_steady / budget * 100.0,
                    budget * 1e3,
                    sink.is_finite()
                );
            }
        }
    }
}
