use crate::effects::RoomParams;

const N: usize = 8;
const CAP: usize = 1 << 16;
const MASK: usize = CAP - 1;
const CLEAN: usize = usize::MAX;
const BASE: [f64; N] = [1327.0, 1523.0, 1759.0, 1993.0, 2251.0, 2503.0, 2753.0, 3037.0];

pub struct Fdn {
    buf: Vec<f32>,
    pos: usize,
    len: [usize; N],
    gain: [f32; N],
    lp: [f32; N],
    damp: f32,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_pos: usize,
    pre_len: usize,
    mix: f32,
    target_mix: f32,
    mix_alpha: f32,
    clear_pos: usize,
}

impl Fdn {
    pub fn new() -> Self {
        Self {
            buf: vec![0.0; N * CAP],
            pos: 0,
            len: [1000; N],
            gain: [0.0; N],
            lp: [0.0; N],
            damp: 0.0,
            pre_l: vec![0.0; CAP],
            pre_r: vec![0.0; CAP],
            pre_pos: 0,
            pre_len: 0,
            mix: 0.0,
            target_mix: 0.0,
            mix_alpha: 1.0,
            clear_pos: CLEAN,
        }
    }

    pub fn set_params(&mut self, p: &RoomParams, sr: f64) {
        let scale = p.size.clamp(0.3, 3.0) * sr / 48_000.0;
        let rt60 = p.rt60_s.clamp(0.1, 10.0);
        for i in 0..N {
            self.len[i] = ((BASE[i] * scale).round() as usize).clamp(32, CAP - 2);
            self.gain[i] = 10f64.powf(-3.0 * self.len[i] as f64 / (rt60 * sr)) as f32;
        }
        self.damp = (p.damping.clamp(0.0, 1.0) * 0.9) as f32;
        self.pre_len = ((p.predelay_ms.clamp(0.0, 150.0) * 0.001 * sr) as usize).min(CAP - 2);
        self.target_mix = p.mix.clamp(0.0, 1.0) as f32;
        self.mix_alpha = crate::effects::smooth_alpha(sr) as f32;
    }

    pub fn snap(&mut self) {
        self.mix = self.target_mix;
    }

    pub fn is_clean(&self) -> bool {
        self.clear_pos == CLEAN
    }

    pub fn clear_some(&mut self, budget: usize) -> bool {
        if self.clear_pos == CLEAN {
            return true;
        }
        let total = self.buf.len() + 2 * CAP;
        let end = (self.clear_pos + budget).min(total);
        let mut i = self.clear_pos;
        while i < end {
            let (dst, off) = if i < self.buf.len() {
                (&mut self.buf, i)
            } else if i < self.buf.len() + CAP {
                (&mut self.pre_l, i - self.buf.len())
            } else {
                (&mut self.pre_r, i - self.buf.len() - CAP)
            };
            let n = (end - i).min(dst.len() - off);
            dst[off..off + n].fill(0.0);
            i += n;
        }
        self.clear_pos = end;
        if end == total {
            self.lp = [0.0; N];
            self.clear_pos = CLEAN;
        }
        self.clear_pos == CLEAN
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pre_l.fill(0.0);
        self.pre_r.fill(0.0);
        self.lp = [0.0; N];
        self.clear_pos = CLEAN;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, send: f32) -> (f32, f32) {
        if self.clear_pos == CLEAN {
            self.clear_pos = 0;
        }
        let d = self.target_mix - self.mix;
        self.mix = if d.abs() < 1e-7 { self.target_mix } else { self.mix + d * self.mix_alpha };
        self.pre_l[self.pre_pos] = l * send;
        self.pre_r[self.pre_pos] = r * send;
        let rd = (self.pre_pos + CAP - self.pre_len) & MASK;
        let (dl, dr) = (self.pre_l[rd], self.pre_r[rd]);
        self.pre_pos = (self.pre_pos + 1) & MASK;

        let mut y = [0f32; N];
        let mut sum = 0f32;
        for i in 0..N {
            let idx = (self.pos + CAP - self.len[i]) & MASK;
            let v = self.buf[i * CAP + idx];
            let d = (1.0 - self.damp) * v + self.damp * self.lp[i];
            self.lp[i] = d;
            y[i] = d;
            sum += d;
        }
        let mean2 = sum * (2.0 / N as f32);
        let (mut wl, mut wr) = (0f32, 0f32);
        for i in 0..N {
            let input = if i % 2 == 0 { dl } else { dr } * 0.5;
            self.buf[i * CAP + self.pos] = input + self.gain[i] * (y[i] - mean2);
            if i % 2 == 0 {
                wl += y[i];
            } else {
                wr += y[i];
            }
        }
        self.pos = (self.pos + 1) & MASK;
        (l * (1.0 - self.mix) + wl * 0.5 * self.mix, r * (1.0 - self.mix) + wr * 0.5 * self.mix)
    }
}

impl Default for Fdn {
    fn default() -> Self {
        Self::new()
    }
}
