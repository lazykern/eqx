//! The EQ types. Each type keeps its own bands in a slot; only the active slot plays, and the
//! settings' `bands` always equal it.

use eqx_dsp::graphic::{standard_set_size, GRAPHIC_10_FREQS, GRAPHIC_10_Q, GRAPHIC_15_FREQS, GRAPHIC_15_Q, GRAPHIC_31_FREQS, GRAPHIC_31_Q};
use eqx_dsp::{BandParams, BandRole, FilterType};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum EqType {
    Simple,
    #[default]
    Graphic10,
    Graphic15,
    Graphic31,
    Parametric,
}

impl EqType {
    pub const ALL: [EqType; 5] = [EqType::Simple, EqType::Graphic10, EqType::Graphic15, EqType::Graphic31, EqType::Parametric];

    pub fn label(self) -> &'static str {
        match self {
            EqType::Simple => "Simple",
            EqType::Graphic10 => "Graphic 10",
            EqType::Graphic15 => "Graphic 15",
            EqType::Graphic31 => "Graphic 31",
            EqType::Parametric => "Parametric",
        }
    }

    pub fn graphic_count(self) -> Option<usize> {
        match self {
            EqType::Graphic10 => Some(10),
            EqType::Graphic15 => Some(15),
            EqType::Graphic31 => Some(31),
            _ => None,
        }
    }

    pub fn graphic(count: usize) -> Option<EqType> {
        match count {
            10 => Some(EqType::Graphic10),
            15 => Some(EqType::Graphic15),
            31 => Some(EqType::Graphic31),
            _ => None,
        }
    }

    /// Parses a type name; a bare "graphic" means `graphic_default`.
    pub fn parse(s: &str, graphic_default: EqType) -> Option<EqType> {
        match s.trim().to_ascii_lowercase().replace([' ', '-', '_'], "").as_str() {
            "simple" | "tone" => Some(EqType::Simple),
            "graphic" | "geq" => Some(graphic_default),
            "graphic10" | "10" => Some(EqType::Graphic10),
            "graphic15" | "15" => Some(EqType::Graphic15),
            "graphic31" | "31" => Some(EqType::Graphic31),
            "parametric" | "param" | "peq" => Some(EqType::Parametric),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct EqSlots {
    pub simple: Vec<BandParams>,
    pub graphic10: Vec<BandParams>,
    pub graphic15: Vec<BandParams>,
    pub graphic31: Vec<BandParams>,
    pub parametric: Vec<BandParams>,
}

impl Default for EqSlots {
    fn default() -> Self {
        Self {
            simple: default_bands(EqType::Simple),
            graphic10: default_bands(EqType::Graphic10),
            graphic15: default_bands(EqType::Graphic15),
            graphic31: default_bands(EqType::Graphic31),
            parametric: Vec::new(),
        }
    }
}

impl EqSlots {
    pub fn get(&self, t: EqType) -> &Vec<BandParams> {
        match t {
            EqType::Simple => &self.simple,
            EqType::Graphic10 => &self.graphic10,
            EqType::Graphic15 => &self.graphic15,
            EqType::Graphic31 => &self.graphic31,
            EqType::Parametric => &self.parametric,
        }
    }

    pub fn get_mut(&mut self, t: EqType) -> &mut Vec<BandParams> {
        match t {
            EqType::Simple => &mut self.simple,
            EqType::Graphic10 => &mut self.graphic10,
            EqType::Graphic15 => &mut self.graphic15,
            EqType::Graphic31 => &mut self.graphic31,
            EqType::Parametric => &mut self.parametric,
        }
    }
}

fn tone(role: BandRole, kind: FilterType, freq: f64) -> BandParams {
    BandParams { role, ..BandParams::new(kind, freq, 0.0, 0.71) }
}

/// Resamples a graphic preset to a graphic target of at least the same band count on log-frequency.
/// Returns `None` if either side is not graphic or `to` has fewer bands than `from` (so loading
/// a higher-resolution graphic preset switches to that type losslessly instead of downsampling).
pub fn adapt_graphic_bands(from: EqType, bands: &[BandParams], to: EqType) -> Option<Vec<BandParams>> {
    let (src_n, dst_n) = (from.graphic_count()?, to.graphic_count()?);
    if dst_n < src_n {
        return None;
    }
    if from == to {
        return Some(bands.to_vec());
    }
    let mut pts: Vec<(f64, f64)> = bands.iter().filter(|b| b.freq > 0.0).map(|b| (b.freq, b.gain_db)).collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if pts.is_empty() {
        return Some(default_bands(to));
    }
    let last = pts.len() - 1;
    let mut out = default_bands(to);
    for b in &mut out {
        let g = if b.freq <= pts[0].0 {
            pts[0].1
        } else if b.freq >= pts[last].0 {
            pts[last].1
        } else {
            let idx = pts.partition_point(|p| p.0 <= b.freq);
            let (f0, g0) = pts[idx - 1];
            let (f1, g1) = pts[idx];
            if f1 <= f0 {
                g0
            } else {
                let t = (b.freq / f0).ln() / (f1 / f0).ln();
                g0 + t * (g1 - g0)
            }
        };
        b.gain_db = ((g * 10.0).round() / 10.0).clamp(-24.0, 24.0);
    }
    Some(out)
}

/// What a slot holds when it is reset: the zeroed tone bands, a flat graphic set, or nothing.
pub fn default_bands(t: EqType) -> Vec<BandParams> {
    let set = |freqs: &[f64], q: f64| freqs.iter().map(|&f| BandParams::new(FilterType::Peak, f, 0.0, q)).collect();
    match t {
        EqType::Simple => vec![tone(BandRole::Bass, FilterType::LowShelf, 100.0), tone(BandRole::Mid, FilterType::Peak, 1000.0), tone(BandRole::Treble, FilterType::HighShelf, 8000.0)],
        EqType::Graphic10 => set(&GRAPHIC_10_FREQS, GRAPHIC_10_Q),
        EqType::Graphic15 => set(&GRAPHIC_15_FREQS, GRAPHIC_15_Q),
        EqType::Graphic31 => set(&GRAPHIC_31_FREQS, GRAPHIC_31_Q),
        EqType::Parametric => Vec::new(),
    }
}

/// The type a band list belongs to: tone bands only (each role at most once) are Simple, a
/// whole standard graphic set and nothing else is Graphic N, anything else is Parametric.
/// An empty list belongs to no type in particular.
pub fn classify(bands: &[BandParams]) -> Option<EqType> {
    if bands.is_empty() {
        return None;
    }
    let roles: Vec<BandRole> = bands.iter().map(|b| b.role).collect();
    if roles.iter().all(|r| !r.is_none()) && roles.iter().enumerate().all(|(i, r)| !roles[..i].contains(r)) {
        return Some(EqType::Simple);
    }
    Some(standard_set_size(bands).and_then(EqType::graphic).unwrap_or(EqType::Parametric))
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct PreampSlot {
    pub preamp_db: f64,
    pub auto_preamp: bool,
}

impl Default for PreampSlot {
    fn default() -> Self {
        Self { preamp_db: 0.0, auto_preamp: false }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct EqPreamps {
    pub simple: PreampSlot,
    pub graphic10: PreampSlot,
    pub graphic15: PreampSlot,
    pub graphic31: PreampSlot,
    pub parametric: PreampSlot,
}

impl EqPreamps {
    pub fn get(&self, t: EqType) -> PreampSlot {
        match t {
            EqType::Simple => self.simple,
            EqType::Graphic10 => self.graphic10,
            EqType::Graphic15 => self.graphic15,
            EqType::Graphic31 => self.graphic31,
            EqType::Parametric => self.parametric,
        }
    }

    pub fn get_mut(&mut self, t: EqType) -> &mut PreampSlot {
        match t {
            EqType::Simple => &mut self.simple,
            EqType::Graphic10 => &mut self.graphic10,
            EqType::Graphic15 => &mut self.graphic15,
            EqType::Graphic31 => &mut self.graphic31,
            EqType::Parametric => &mut self.parametric,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct EqPresetSlots {
    pub simple: Option<String>,
    pub graphic10: Option<String>,
    pub graphic15: Option<String>,
    pub graphic31: Option<String>,
    pub parametric: Option<String>,
}

impl EqPresetSlots {
    pub fn get(&self, t: EqType) -> Option<&str> {
        match t {
            EqType::Simple => self.simple.as_deref(),
            EqType::Graphic10 => self.graphic10.as_deref(),
            EqType::Graphic15 => self.graphic15.as_deref(),
            EqType::Graphic31 => self.graphic31.as_deref(),
            EqType::Parametric => self.parametric.as_deref(),
        }
    }

    pub fn get_mut(&mut self, t: EqType) -> &mut Option<String> {
        match t {
            EqType::Simple => &mut self.simple,
            EqType::Graphic10 => &mut self.graphic10,
            EqType::Graphic15 => &mut self.graphic15,
            EqType::Graphic31 => &mut self.graphic31,
            EqType::Parametric => &mut self.parametric,
        }
    }

    pub fn clear_named(&mut self, name: &str) {
        for t in EqType::ALL {
            let slot = self.get_mut(t);
            if slot.as_deref() == Some(name) {
                *slot = None;
            }
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct EqModel {
    #[serde(rename = "eq_type", default)]
    pub active: EqType,
    #[serde(rename = "eq_slots", default)]
    pub slots: EqSlots,
    #[serde(rename = "eq_preamps", default)]
    pub preamps: EqPreamps,
}

impl EqModel {
    /// A model whose active slot is `bands`, in the slot they classify as. Empty bands start
    /// in Parametric so nothing is added to the sound.
    #[cfg(test)]
    pub fn from_bands(bands: &[BandParams]) -> Self {
        Self::from_settings(bands, 0.0, false)
    }

    pub fn from_settings(bands: &[BandParams], preamp_db: f64, auto_preamp: bool) -> Self {
        let mut m = EqModel::default();
        let t = classify(bands).unwrap_or(EqType::Parametric);
        m.active = t;
        *m.slots.get_mut(t) = bands.to_vec();
        *m.preamps.get_mut(t) = PreampSlot { preamp_db, auto_preamp };
        m
    }

    pub fn bands(&self) -> &Vec<BandParams> {
        self.slots.get(self.active)
    }

    pub fn preamp(&self) -> PreampSlot {
        self.preamps.get(self.active)
    }

    /// Makes `bands` the active slot after they came from somewhere that knows no types (a
    /// settings file written by an older eqx): they go to the slot they classify as.
    pub fn adopt(&mut self, bands: &[BandParams]) {
        if self.bands().as_slice() == bands {
            return;
        }
        if let Some(t) = classify(bands) {
            self.active = t;
        }
        *self.slots.get_mut(self.active) = bands.to_vec();
    }

    pub fn adopt_settings(&mut self, bands: &[BandParams], preamp_db: f64, auto_preamp: bool) {
        self.adopt(bands);
        *self.preamps.get_mut(self.active) = PreampSlot { preamp_db, auto_preamp };
    }

    pub fn edit_preamp(&mut self, preamp_db: f64, auto_preamp: bool) {
        *self.preamps.get_mut(self.active) = PreampSlot { preamp_db, auto_preamp };
    }

    /// An edit to the playing bands. Bands that no longer fit Simple or Graphic move to
    /// Parametric, leaving the old slot with its last valid content.
    pub fn edit(&mut self, bands: Vec<BandParams>) {
        if self.active != EqType::Parametric && !bands.is_empty() && classify(&bands) != Some(self.active) {
            self.preamps.parametric = self.preamp();
            self.active = EqType::Parametric;
        }
        *self.slots.get_mut(self.active) = bands;
    }

    /// Loads an EQ preset, adapting a lower-or-equal graphic preset to the active graphic slot
    /// without switching modes, or otherwise switching to `eq_type` and overwriting only that slot.
    pub fn load_eq_preset(&mut self, eq_type: EqType, bands: Vec<BandParams>, preamp_db: f64, auto_preamp: bool) {
        if let Some(adapted) = adapt_graphic_bands(eq_type, &bands, self.active) {
            *self.slots.get_mut(self.active) = adapted;
            *self.preamps.get_mut(self.active) = PreampSlot { preamp_db, auto_preamp };
        } else {
            self.active = eq_type;
            *self.slots.get_mut(eq_type) = bands;
            *self.preamps.get_mut(eq_type) = PreampSlot { preamp_db, auto_preamp };
        }
    }

    pub fn switch(&mut self, t: EqType) {
        self.active = t;
        if t != EqType::Parametric && self.slots.get(t).is_empty() {
            *self.slots.get_mut(t) = default_bands(t);
        }
    }

    pub fn copy_to_parametric(&mut self) {
        self.slots.parametric = self.bands().clone();
        self.preamps.parametric = self.preamp();
        self.active = EqType::Parametric;
    }

    pub fn reset_active(&mut self) {
        *self.slots.get_mut(self.active) = default_bands(self.active);
        *self.preamps.get_mut(self.active) = PreampSlot { preamp_db: 0.0, auto_preamp: true };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peq(freq: f64) -> BandParams {
        BandParams::new(FilterType::Peak, freq, 3.0, 1.0)
    }

    fn with_gain(mut b: Vec<BandParams>, g: f64) -> Vec<BandParams> {
        b.iter_mut().for_each(|b| b.gain_db = g);
        b
    }

    #[test]
    fn classify_cases() {
        assert_eq!(classify(&[]), None);
        assert_eq!(classify(&default_bands(EqType::Simple)), Some(EqType::Simple));
        assert_eq!(classify(&default_bands(EqType::Simple)[..1]), Some(EqType::Simple));
        let mut dup = default_bands(EqType::Simple);
        dup[1].role = BandRole::Bass;
        assert_eq!(classify(&dup), Some(EqType::Parametric));
        for t in [EqType::Graphic10, EqType::Graphic15, EqType::Graphic31] {
            assert_eq!(classify(&with_gain(default_bands(t), 4.0)), Some(t));
        }
        let mut near = default_bands(EqType::Graphic10);
        near[4].freq *= 1.02;
        near[5].q *= 0.95;
        near[6].enabled = false;
        assert_eq!(classify(&near), Some(EqType::Graphic10));
        let mut mixed = default_bands(EqType::Graphic10);
        mixed.extend(default_bands(EqType::Simple));
        assert_eq!(classify(&mixed), Some(EqType::Parametric));
        let mut off_grid = default_bands(EqType::Graphic10);
        off_grid[3].freq = 300.0;
        assert_eq!(classify(&off_grid), Some(EqType::Parametric));
        assert_eq!(classify(&default_bands(EqType::Graphic10)[..9]), Some(EqType::Parametric));
        assert_eq!(classify(&[peq(1000.0)]), Some(EqType::Parametric));
    }

    #[test]
    fn switching_round_trip_keeps_every_slot() {
        let mut m = EqModel::from_bands(&with_gain(default_bands(EqType::Graphic10), 2.0));
        assert_eq!(m.active, EqType::Graphic10);
        m.switch(EqType::Simple);
        m.edit(with_gain(default_bands(EqType::Simple), -3.0));
        m.switch(EqType::Parametric);
        m.edit(vec![peq(200.0), peq(5000.0)]);
        m.switch(EqType::Graphic31);
        assert_eq!(m.bands(), &default_bands(EqType::Graphic31));
        m.switch(EqType::Graphic10);
        assert_eq!(m.bands(), &with_gain(default_bands(EqType::Graphic10), 2.0));
        m.switch(EqType::Simple);
        assert_eq!(m.bands(), &with_gain(default_bands(EqType::Simple), -3.0));
        m.switch(EqType::Parametric);
        assert_eq!(m.bands(), &vec![peq(200.0), peq(5000.0)]);
    }

    #[test]
    fn edits_that_leave_the_type_move_to_parametric() {
        let flat = default_bands(EqType::Graphic10);
        let mut m = EqModel::from_bands(&flat);
        m.edit(with_gain(flat.clone(), 1.0));
        assert_eq!(m.active, EqType::Graphic10);
        let mut moved = with_gain(flat.clone(), 1.0);
        moved[2].freq = 140.0;
        m.edit(moved.clone());
        assert_eq!(m.active, EqType::Parametric);
        assert_eq!(m.slots.parametric, moved);
        assert_eq!(m.slots.graphic10, with_gain(flat, 1.0));

        let mut m = EqModel::from_bands(&default_bands(EqType::Simple));
        let mut stacked = default_bands(EqType::Simple);
        stacked.push(peq(3000.0));
        m.edit(stacked.clone());
        assert_eq!((m.active, m.bands()), (EqType::Parametric, &stacked));
        assert_eq!(m.slots.simple, default_bands(EqType::Simple));

        let mut m = EqModel::from_bands(&[peq(100.0)]);
        m.edit(default_bands(EqType::Graphic15));
        assert_eq!(m.active, EqType::Parametric, "parametric holds any bands");
    }

    #[test]
    fn eq_presets_always_switch_to_their_type_and_keep_other_slots() {
        let mut m = EqModel::from_settings(&default_bands(EqType::Simple), -1.5, false);
        m.load_eq_preset(EqType::Graphic15, with_gain(default_bands(EqType::Graphic15), 2.0), -2.5, false);
        assert_eq!(m.active, EqType::Graphic15);
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -2.5, auto_preamp: false });
        assert_eq!(m.preamps.simple, PreampSlot { preamp_db: -1.5, auto_preamp: false });

        m.switch(EqType::Parametric);
        let p = vec![peq(80.0)];
        m.edit(p.clone());
        m.edit_preamp(-3.0, false);
        m.load_eq_preset(EqType::Graphic10, with_gain(default_bands(EqType::Graphic10), 5.0), -5.0, true);
        assert_eq!(m.active, EqType::Graphic10);
        assert_eq!(m.bands(), &with_gain(default_bands(EqType::Graphic10), 5.0));
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -5.0, auto_preamp: true });
        assert_eq!(m.slots.parametric, p);
        assert_eq!(m.preamps.parametric, PreampSlot { preamp_db: -3.0, auto_preamp: false });
    }

    #[test]
    fn per_type_preamp_round_trip_and_copy_and_reset() {
        let mut m = EqModel::from_settings(&with_gain(default_bands(EqType::Graphic10), 2.0), -2.0, false);
        m.switch(EqType::Simple);
        m.edit_preamp(-1.0, true);
        m.switch(EqType::Graphic10);
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -2.0, auto_preamp: false });
        m.copy_to_parametric();
        assert_eq!(m.active, EqType::Parametric);
        assert_eq!(m.slots.parametric, m.slots.graphic10);
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -2.0, auto_preamp: false });
        m.reset_active();
        assert!(m.bands().is_empty());
        assert_eq!(m.preamp(), PreampSlot { preamp_db: 0.0, auto_preamp: true });
        m.switch(EqType::Simple);
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -1.0, auto_preamp: true });
    }

    #[test]
    fn reset_and_copy_touch_only_what_they_name() {
        let mut m = EqModel::from_bands(&with_gain(default_bands(EqType::Graphic10), 2.0));
        m.switch(EqType::Simple);
        m.edit(with_gain(default_bands(EqType::Simple), 4.0));
        m.reset_active();
        assert_eq!(m.slots.simple, default_bands(EqType::Simple));
        assert_eq!(m.slots.graphic10, with_gain(default_bands(EqType::Graphic10), 2.0));
        m.switch(EqType::Graphic10);
        m.copy_to_parametric();
        assert_eq!(m.active, EqType::Parametric);
        assert_eq!(m.slots.parametric, m.slots.graphic10);
        m.reset_active();
        assert!(m.bands().is_empty());
        assert_eq!(m.slots.graphic10, with_gain(default_bands(EqType::Graphic10), 2.0));
    }

    #[test]
    fn adopt_and_migration_are_lossless() {
        let mut mixed = default_bands(EqType::Graphic10);
        mixed.extend(with_gain(default_bands(EqType::Simple), 2.0));
        let m = EqModel::from_bands(&mixed);
        assert_eq!((m.active, m.bands()), (EqType::Parametric, &mixed));
        assert_eq!(EqModel::from_bands(&[]).active, EqType::Parametric);
        let mut m = EqModel::from_bands(&default_bands(EqType::Graphic10));
        m.adopt(&default_bands(EqType::Simple));
        assert_eq!(m.active, EqType::Simple);
        m.adopt(&[]);
        assert_eq!(m.active, EqType::Simple);
        assert!(m.bands().is_empty());
    }

    #[test]
    fn wire_forms() {
        let names: Vec<String> = EqType::ALL.iter().map(|t| serde_json::to_value(t).unwrap().as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["simple", "graphic10", "graphic15", "graphic31", "parametric"]);
        let v = serde_json::to_value(EqModel::default()).unwrap();
        assert_eq!(v["eq_type"], "graphic10");
        assert_eq!(v["eq_slots"]["graphic31"].as_array().unwrap().len(), 31);
        let partial: EqSlots = serde_json::from_str(r#"{"parametric":[]}"#).unwrap();
        assert_eq!(partial.graphic15, default_bands(EqType::Graphic15));
        assert_eq!(EqType::parse("Graphic 31", EqType::Graphic10), Some(EqType::Graphic31));
        assert_eq!(EqType::parse("graphic", EqType::Graphic15), Some(EqType::Graphic15));
        assert_eq!(EqType::parse("nope", EqType::Graphic10), None);
    }

    #[test]
    fn graphic_presets_adapt_up_without_switching_modes_and_switch_when_higher_res() {
        let mut bass_boost = default_bands(EqType::Graphic10);
        for (b, g) in bass_boost.iter_mut().zip([4.0, 5.5, 3.5, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]) {
            b.gain_db = g;
        }
        let g10_existing = with_gain(default_bands(EqType::Graphic10), -2.0);

        // Loading Graphic10 into Graphic15 stays in Graphic15, interpolates curve, keeps Graphic10 slot.
        let mut m = EqModel::from_settings(&g10_existing, -1.0, false);
        m.switch(EqType::Graphic15);
        m.load_eq_preset(EqType::Graphic10, bass_boost.clone(), -5.5, false);
        assert_eq!(m.active, EqType::Graphic15);
        assert_eq!(m.bands().len(), 15);
        assert_eq!(m.bands()[0].gain_db, 4.0);
        assert!(m.bands()[1].gain_db > 4.0 && m.bands()[1].gain_db < 5.5);
        assert_eq!(m.bands()[14].gain_db, 0.0);
        assert_eq!(m.preamp(), PreampSlot { preamp_db: -5.5, auto_preamp: false });
        assert_eq!(m.slots.graphic10, g10_existing);

        // Loading flat Graphic10 into Graphic31 stays flat at 31 bands.
        m.switch(EqType::Graphic31);
        m.load_eq_preset(EqType::Graphic10, default_bands(EqType::Graphic10), 0.0, false);
        assert_eq!(m.active, EqType::Graphic31);
        assert_eq!(m.bands(), &default_bands(EqType::Graphic31));

        // Loading Graphic31 into Graphic10 switches to Graphic31 losslessly.
        let g31_custom = with_gain(default_bands(EqType::Graphic31), 3.0);
        m.switch(EqType::Graphic10);
        m.load_eq_preset(EqType::Graphic31, g31_custom.clone(), -3.0, false);
        assert_eq!(m.active, EqType::Graphic31);
        assert_eq!(m.bands(), &g31_custom);
        assert_eq!(m.slots.graphic10, g10_existing);

        // Loading Graphic10 while in Simple or Parametric switches to Graphic10.
        let mut m = EqModel::from_settings(&default_bands(EqType::Simple), 0.0, false);
        m.load_eq_preset(EqType::Graphic10, bass_boost.clone(), -5.5, false);
        assert_eq!(m.active, EqType::Graphic10);
        assert_eq!(m.bands(), &bass_boost);

        let mut m = EqModel::from_settings(&[peq(500.0)], 0.0, true);
        m.load_eq_preset(EqType::Graphic10, bass_boost.clone(), -5.5, false);
        assert_eq!(m.active, EqType::Graphic10);
        assert_eq!(m.bands(), &bass_boost);
    }
}
