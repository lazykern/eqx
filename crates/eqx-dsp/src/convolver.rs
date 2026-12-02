use std::path::Path;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::biquad::{BiquadState, ChannelMode, Coeffs};
use crate::chain::{balance_gains, db_to_lin, EqSettings};

pub const PART: usize = 256;
pub const FFT_N: usize = PART * 2;
const MAX_WAV_BYTES: u64 = 16 * 1024 * 1024;
const MAX_IR_SECS: f64 = 10.0;

#[derive(Clone, Debug)]
pub struct PreparedKernel {
    pub head: [f32; PART],
    pub parts: Vec<Complex<f32>>,
    pub num_parts: usize,
}

#[derive(Clone, Debug)]
pub struct PreparedIr {
    pub path: String,
    pub sample_rate: f64,
    pub frames: usize,
    pub true_stereo: bool,
    pub ll: PreparedKernel,
    pub lr: Option<PreparedKernel>,
    pub rl: Option<PreparedKernel>,
    pub rr: PreparedKernel,
}

impl PartialEq for PreparedIr {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && (self.sample_rate - other.sample_rate).abs() < 0.5 && self.frames == other.frames
    }
}

fn prepare_kernel(samples: &[f32], fft: &dyn Fft<f32>, scratch: &mut [Complex<f32>]) -> PreparedKernel {
    let mut head = [0.0f32; PART];
    let head_len = samples.len().min(PART);
    head[..head_len].copy_from_slice(&samples[..head_len]);
    if samples.len() <= PART {
        return PreparedKernel { head, parts: Vec::new(), num_parts: 0 };
    }
    let tail = &samples[PART..];
    let num_parts = tail.len().div_ceil(PART);
    let mut parts = vec![Complex::new(0.0, 0.0); num_parts * FFT_N];
    for p in 0..num_parts {
        let start = p * PART;
        let end = (start + PART).min(tail.len());
        let dst = &mut parts[p * FFT_N..(p + 1) * FFT_N];
        for (i, &v) in tail[start..end].iter().enumerate() {
            dst[i] = Complex::new(v, 0.0);
        }
        fft.process_with_scratch(dst, scratch);
    }
    PreparedKernel { head, parts, num_parts }
}

pub fn prepare_ir_channels(path: impl Into<String>, channels: &[Vec<f32>], sample_rate: f64) -> Result<Arc<PreparedIr>, String> {
    if channels.is_empty() {
        return Err("IR has no channels".into());
    }
    let frames = channels[0].len();
    if frames == 0 {
        return Err("IR is empty".into());
    }
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_N);
    let mut scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];

    match channels.len() {
        1 => {
            let k = prepare_kernel(&channels[0], fft.as_ref(), &mut scratch);
            Ok(Arc::new(PreparedIr {
                path: path.into(),
                sample_rate,
                frames,
                true_stereo: false,
                ll: k.clone(),
                lr: None,
                rl: None,
                rr: k,
            }))
        }
        2 => {
            let ll = prepare_kernel(&channels[0], fft.as_ref(), &mut scratch);
            let rr = prepare_kernel(&channels[1], fft.as_ref(), &mut scratch);
            Ok(Arc::new(PreparedIr {
                path: path.into(),
                sample_rate,
                frames,
                true_stereo: false,
                ll,
                lr: None,
                rl: None,
                rr,
            }))
        }
        4 => {
            let ll = prepare_kernel(&channels[0], fft.as_ref(), &mut scratch);
            let lr = prepare_kernel(&channels[1], fft.as_ref(), &mut scratch);
            let rl = prepare_kernel(&channels[2], fft.as_ref(), &mut scratch);
            let rr = prepare_kernel(&channels[3], fft.as_ref(), &mut scratch);
            Ok(Arc::new(PreparedIr {
                path: path.into(),
                sample_rate,
                frames,
                true_stereo: true,
                ll,
                lr: Some(lr),
                rl: Some(rl),
                rr,
            }))
        }
        n => Err(format!("unsupported IR channel count {n}; expected 1, 2, or 4")),
    }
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
    const HALF_TAPS: isize = 16;
    const BETA: f64 = 8.5;
    let inv_i0_beta = 1.0 / bessel_i0(BETA);
    let ratio = from_sr / to_sr;
    // Bandwidth-limit to the lower Nyquist when downsampling to prevent aliasing.
    let cutoff = (to_sr / from_sr).min(1.0) * 0.92;
    let out_len = ((input.len() as f64) * to_sr / from_sr).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let center = pos.floor() as isize;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        for k in (center - HALF_TAPS + 1)..=(center + HALF_TAPS) {
            let d = pos - k as f64;
            let r = d / HALF_TAPS as f64;
            if r.abs() >= 1.0 {
                continue;
            }
            let w = bessel_i0(BETA * (1.0 - r * r).sqrt()) * inv_i0_beta;
            let x = std::f64::consts::PI * cutoff * d;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
            let coef = sinc * cutoff * w;
            norm += coef;
            if k >= 0 && (k as usize) < input.len() {
                acc += input[k as usize] as f64 * coef;
            }
        }
        out.push(if norm.abs() > 1e-12 { (acc / norm) as f32 } else { 0.0 });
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

pub struct ConvolverState {
    ir: Arc<PreparedIr>,
    fft: Arc<dyn Fft<f32>>,
    ifft: Arc<dyn Fft<f32>>,
    in_ring: [[f32; PART]; 2],
    head_pos: usize,
    block_in: [[f32; PART]; 2],
    block_pos: usize,
    fdl: [Vec<Complex<f32>>; 2],
    fdl_pos: usize,
    num_parts: usize,
    ola: [[f32; FFT_N]; 2],
    acc: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl ConvolverState {
    pub fn new(ir: Arc<PreparedIr>) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_N);
        let ifft = planner.plan_fft_inverse(FFT_N);
        let num_parts = ir.ll.num_parts.max(ir.rr.num_parts);
        let scratch_len = fft.get_inplace_scratch_len().max(ifft.get_inplace_scratch_len());
        Self {
            ir,
            fft,
            ifft,
            in_ring: [[0.0; PART]; 2],
            head_pos: 0,
            block_in: [[0.0; PART]; 2],
            block_pos: 0,
            fdl: [vec![Complex::new(0.0, 0.0); num_parts * FFT_N], vec![Complex::new(0.0, 0.0); num_parts * FFT_N]],
            fdl_pos: 0,
            num_parts,
            ola: [[0.0; FFT_N]; 2],
            acc: vec![Complex::new(0.0, 0.0); FFT_N],
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
        }
    }

    pub fn matches_ir(&self, ir: &Arc<PreparedIr>) -> bool {
        Arc::ptr_eq(&self.ir, ir) || *self.ir == **ir
    }

    #[inline]
    fn dot_head(head: &[f32; PART], ring: &[f32; PART], pos: usize) -> f32 {
        let first = pos + 1;
        let tail_len = PART - first;
        let mut acc = 0.0f32;
        for (h, x) in head[..first].iter().zip(ring[..first].iter().rev()) {
            acc += *h * *x;
        }
        for (h, x) in head[first..].iter().zip(ring[first..].iter().rev()) {
            acc += *h * *x;
        }
        let _ = tail_len;
        acc
    }

    fn process_tail_block(&mut self) {
        if self.num_parts == 0 {
            return;
        }
        for ch in 0..2 {
            let slot = &mut self.fdl[ch][self.fdl_pos * FFT_N..(self.fdl_pos + 1) * FFT_N];
            for i in 0..PART {
                slot[i] = Complex::new(self.block_in[ch][i], 0.0);
            }
            for s in &mut slot[PART..FFT_N] {
                *s = Complex::new(0.0, 0.0);
            }
            self.fft.process_with_scratch(slot, &mut self.scratch);
        }

        let inv_scale = 1.0 / (FFT_N as f32);
        for out_ch in 0..2 {
            self.acc.fill(Complex::new(0.0, 0.0));
            for p in 0..self.num_parts {
                let idx = (self.fdl_pos + self.num_parts - p) % self.num_parts;
                let off = idx * FFT_N;
                let poff = p * FFT_N;
                if out_ch == 0 {
                    if p < self.ir.ll.num_parts {
                        let x = &self.fdl[0][off..off + FFT_N];
                        let h = &self.ir.ll.parts[poff..poff + FFT_N];
                        for i in 0..FFT_N {
                            self.acc[i] += x[i] * h[i];
                        }
                    }
                    if let Some(rl) = &self.ir.rl && p < rl.num_parts {
                        let x = &self.fdl[1][off..off + FFT_N];
                        let h = &rl.parts[poff..poff + FFT_N];
                        for i in 0..FFT_N {
                            self.acc[i] += x[i] * h[i];
                        }
                    }
                } else {
                    if p < self.ir.rr.num_parts {
                        let x = &self.fdl[1][off..off + FFT_N];
                        let h = &self.ir.rr.parts[poff..poff + FFT_N];
                        for i in 0..FFT_N {
                            self.acc[i] += x[i] * h[i];
                        }
                    }
                    if let Some(lr) = &self.ir.lr && p < lr.num_parts {
                        let x = &self.fdl[0][off..off + FFT_N];
                        let h = &lr.parts[poff..poff + FFT_N];
                        for i in 0..FFT_N {
                            self.acc[i] += x[i] * h[i];
                        }
                    }
                }
            }
            self.ifft.process_with_scratch(&mut self.acc, &mut self.scratch);
            for i in 0..PART {
                self.ola[out_ch][i] = self.ola[out_ch][i + PART] + self.acc[i].re * inv_scale;
            }
            for i in PART..FFT_N {
                self.ola[out_ch][i] = self.acc[i].re * inv_scale;
            }
        }
        self.fdl_pos = (self.fdl_pos + 1) % self.num_parts;
    }

    #[inline]
    pub fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.in_ring[0][self.head_pos] = l;
        self.in_ring[1][self.head_pos] = r;

        let mut yl = Self::dot_head(&self.ir.ll.head, &self.in_ring[0], self.head_pos);
        let mut yr = Self::dot_head(&self.ir.rr.head, &self.in_ring[1], self.head_pos);
        if let Some(rl) = &self.ir.rl {
            yl += Self::dot_head(&rl.head, &self.in_ring[1], self.head_pos);
        }
        if let Some(lr) = &self.ir.lr {
            yr += Self::dot_head(&lr.head, &self.in_ring[0], self.head_pos);
        }

        if self.num_parts > 0 {
            yl += self.ola[0][self.block_pos];
            yr += self.ola[1][self.block_pos];
            self.block_in[0][self.block_pos] = l;
            self.block_in[1][self.block_pos] = r;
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
        self.in_ring = [[0.0; PART]; 2];
        self.block_in = [[0.0; PART]; 2];
        self.ola = [[0.0; FFT_N]; 2];
        for f in self.fdl.iter_mut() {
            f.fill(Complex::new(0.0, 0.0));
        }
        self.acc.fill(Complex::new(0.0, 0.0));
        self.head_pos = 0;
        self.block_pos = 0;
        self.fdl_pos = 0;
    }
}
