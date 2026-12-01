use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ChannelMode {
    #[default]
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FilterType {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    BandPass,
    Notch,
    AllPass,
    TiltShelf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BandRole {
    Bass,
    Mid,
    Treble,
    #[default]
    #[serde(rename = "", other)]
    None,
}

impl BandRole {
    pub fn is_none(&self) -> bool {
        *self == BandRole::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BandParams {
    pub kind: FilterType,
    pub freq: f64,
    pub gain_db: f64,
    pub q: f64,
    pub enabled: bool,
    #[serde(default)]
    pub channel: ChannelMode,
    #[serde(default, skip_serializing_if = "BandRole::is_none")]
    pub role: BandRole,
}

impl BandParams {
    pub fn new(kind: FilterType, freq: f64, gain_db: f64, q: f64) -> Self {
        Self { kind, freq, gain_db, q, enabled: true, channel: ChannelMode::Stereo, role: BandRole::None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    pub fn design(p: &BandParams, sample_rate: f64) -> Coeffs {
        if !p.enabled {
            return Coeffs::IDENTITY;
        }
        let nyquist = sample_rate * 0.5;
        let f = p.freq.clamp(1.0, nyquist * 0.999);
        let q = p.q.max(0.01);
        let a = 10f64.powf(p.gain_db / 40.0);
        let w0 = 2.0 * PI * f / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match p.kind {
            FilterType::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            FilterType::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            FilterType::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
            FilterType::LowPass => (
                (1.0 - cos) / 2.0,
                1.0 - cos,
                (1.0 - cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterType::HighPass => (
                (1.0 + cos) / 2.0,
                -(1.0 + cos),
                (1.0 + cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterType::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::AllPass => (
                1.0 - alpha,
                -2.0 * cos,
                1.0 + alpha,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterType::TiltShelf => {
                // First-order symmetric tilt centered at `freq` (0 dB at Fc, +/- gain_db/2 at DC/Nyquist).
                let t = (w0 * 0.5).tan();
                let a2 = 10f64.powf(p.gain_db / 40.0);
                (a2 + t, t - a2, 0.0, 1.0 + a2 * t, a2 * t - 1.0, 0.0)
            }
        };

        Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    /// Moves one smoothing step toward `t`; snaps once within `eps`. Returns true when equal.
    #[inline]
    pub fn glide_to(&mut self, t: &Coeffs, a: f64, eps: f64) -> bool {
        let close = (t.b0 - self.b0).abs() < eps
            && (t.b1 - self.b1).abs() < eps
            && (t.b2 - self.b2).abs() < eps
            && (t.a1 - self.a1).abs() < eps
            && (t.a2 - self.a2).abs() < eps;
        if close {
            *self = *t;
            return true;
        }
        self.b0 += (t.b0 - self.b0) * a;
        self.b1 += (t.b1 - self.b1) * a;
        self.b2 += (t.b2 - self.b2) * a;
        self.a1 += (t.a1 - self.a1) * a;
        self.a2 += (t.a2 - self.a2) * a;
        false
    }

    pub fn magnitude_db(&self, freq: f64, sample_rate: f64) -> f64 {
        self.magnitude_db_at(&ResponsePoint::new(freq, sample_rate))
    }

    #[inline]
    pub fn magnitude_db_at(&self, p: &ResponsePoint) -> f64 {
        let ResponsePoint { s1, c1, s2, c2 } = *p;
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        let num = nr * nr + ni * ni;
        let den = dr * dr + di * di;
        10.0 * (num / den).log10()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ResponsePoint {
    s1: f64,
    c1: f64,
    s2: f64,
    c2: f64,
}

impl ResponsePoint {
    pub fn new(freq: f64, sample_rate: f64) -> Self {
        let w = 2.0 * PI * freq / sample_rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        Self { s1, c1, s2, c2 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    pub fn process(&mut self, c: &Coeffs, x: f32) -> f32 {
        let x = x as f64;
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y as f32
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
