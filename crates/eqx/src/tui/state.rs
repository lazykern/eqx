use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use eqx_dsp::{ChannelMode, EqSettings, FilterType};
use ratatui::layout::Rect;

use eqx_dsp::Correction;

use crate::eqmodel::PreampSlot;
use crate::proto::{AppInfo, AuItem, AutoEqHit, CallApp, Client, EngineHealth, EqPreamps, EqSlots, EqType, OutputItem, PresetKind, Request, Response, Slot, Status};
use crate::tui::keymap::Key;
use crate::tui::theme::{Theme, ThemeKind};

pub trait Api {
    fn call(&mut self, req: &Request) -> Result<Response, String>;
    fn call_slow(&mut self, req: &Request) -> Result<Response, String>;
}

impl Api for Client {
    fn call(&mut self, req: &Request) -> Result<Response, String> {
        Client::call(self, req)
    }
    fn call_slow(&mut self, req: &Request) -> Result<Response, String> {
        self.call_with_timeout(req, Duration::from_secs(8))
    }
}

pub enum AsyncReq {
    ListAudioUnits,
    AutoEqSearch { source: String, query: String, refresh: bool },
    AutoEqApply { source: String, path: String, name: String },
}

pub enum AsyncRes {
    AudioUnits(Result<Vec<AuItem>, String>),
    AutoEqSearch(Result<Vec<crate::proto::AutoEqHit>, String>),
    AutoEqApply { name: String, res: Result<Box<Response>, String> },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Eq,
    Effects,
    Apps,
    Presets,
    Outputs,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Eq, Tab::Effects, Tab::Apps, Tab::Presets, Tab::Outputs];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Eq => "EQ",
            Tab::Effects => "FX",
            Tab::Apps => "APPS",
            Tab::Presets => "PRESETS",
            Tab::Outputs => "HEADPHONES",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EqViewMode {
    Parametric,
    Graphic,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpectrumMode {
    PinkTilt,
    Flat,
    Off,
}

impl SpectrumMode {
    pub fn next(self) -> Self {
        match self {
            SpectrumMode::PinkTilt => SpectrumMode::Flat,
            SpectrumMode::Flat => SpectrumMode::Off,
            SpectrumMode::Off => SpectrumMode::PinkTilt,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SpectrumMode::PinkTilt => "FFT:Pink",
            SpectrumMode::Flat => "FFT:Flat",
            SpectrumMode::Off => "FFT:Off",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKind {
    Freq,
    Gain,
    Q,
    Param,
    Vol,
    Preamp,
    Limiter,
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub kind: EditKind,
    pub buf: String,
}

pub const EQ_TYPES: [EqType; 5] = [EqType::Simple, EqType::Graphic10, EqType::Graphic15, EqType::Graphic31, EqType::Parametric];

#[derive(Clone, Debug)]
pub enum Modal {
    Help,
    SavePreset { buf: String, kind: PresetKind },
    Command(String),
    Edit(Edit),
    EqTypePicker { sel: usize },
    AddEffect { au_items: Vec<AuItem>, sel: usize, filter: String, loading: bool },
    QuickPreset { filter: String, sel: usize, kind: PresetKind },
    QuickOutput { items: Vec<OutputItem>, sel: usize, filter: String },
    BindDevice { uid: String, name: String, kind: PresetKind, sel: usize, filter: String },
    Library { sel: usize, filter: String },
    AutoEq { query: String, sel: usize },
    Import(String),
}

#[derive(Clone, Copy, Debug)]
pub enum Drag {
    BandCell { kind: EditKind, idx: usize, start_row: u16, start_val: f64, moved: bool },
    CanvasNode { idx: usize },
    GraphicFader { idx: usize },
}

#[derive(Clone, Copy, Default)]
pub struct Hit {
    pub tabs: [Rect; 5],
    pub canvas: Rect,
    pub canvas_inner: Rect,
    pub bands: Rect,
    pub bands_off: usize,
    pub graphic_area: Rect,
    pub effects: Rect,
    pub effects_off: usize,
    pub apps: Rect,
    pub apps_off: usize,
    pub presets_rect: Rect,
    pub presets_off: usize,
    pub fx_presets_rect: Rect,
    pub fx_presets_off: usize,
    pub outputs_rect: Rect,
    pub outputs_off: usize,
    pub correction_rect: Rect,
    pub help_rows: usize,
    pub master_preamp: Rect,
    pub master_limiter: Rect,
}

/// An undo step: the settings with the EQ type, every type's bands/preamps, and preset names.
#[derive(Clone, Debug)]
pub struct Snap {
    pub settings: EqSettings,
    pub eq_type: EqType,
    pub eq_slots: EqSlots,
    pub eq_preamps: EqPreamps,
    pub eq_preset: Option<String>,
    pub fx_preset: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct UndoStack {
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_tag: Option<&'static str>,
    last_at: Option<Instant>,
}

impl UndoStack {
    pub fn push(&mut self, prev: Snap) {
        self.undo.push(prev);
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_tag = None;
        self.last_at = None;
    }

    pub fn push_coalesced(&mut self, prev: Snap, tag: &'static str) {
        let now = Instant::now();
        if self.last_tag == Some(tag)
            && self.last_at.is_some_and(|t| now.duration_since(t) < Duration::from_millis(500))
            && !self.undo.is_empty()
        {
            self.last_at = Some(now);
            self.redo.clear();
            return;
        }
        self.push(prev);
        self.last_tag = Some(tag);
        self.last_at = Some(now);
    }

    pub fn undo(&mut self, current: Snap) -> Option<Snap> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        self.last_tag = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: Snap) -> Option<Snap> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        self.last_tag = None;
        Some(next)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.undo.len()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PeakHold {
    pub in_l: f64,
    pub in_r: f64,
    pub out_l: f64,
    pub out_r: f64,
    pub clip_l: bool,
    pub clip_r: bool,
    pub last_decay: Instant,
}

impl Default for PeakHold {
    fn default() -> Self {
        Self { in_l: -90.0, in_r: -90.0, out_l: -90.0, out_r: -90.0, clip_l: false, clip_r: false, last_decay: Instant::now() }
    }
}

impl PeakHold {
    pub fn update(&mut self, s: &Status) {
        let dt = self.last_decay.elapsed().as_secs_f64();
        self.last_decay = Instant::now();
        let decay = dt * 12.0;
        let to_db = |lin: f64| if lin <= 1e-7 { -90.0 } else { 20.0 * lin.log10() };
        let il = to_db(s.in_l_peak.max(s.in_l_rms));
        let ir = to_db(s.in_r_peak.max(s.in_r_rms));
        let ol = to_db(s.out_l_peak.max(s.out_l_rms));
        let or = to_db(s.out_r_peak.max(s.out_r_rms));
        self.in_l = il.max(self.in_l - decay);
        self.in_r = ir.max(self.in_r - decay);
        self.out_l = ol.max(self.out_l - decay);
        self.out_r = or.max(self.out_r - decay);
        if s.out_l_peak >= 0.999 {
            self.clip_l = true;
        }
        if s.out_r_peak >= 0.999 {
            self.clip_r = true;
        }
    }

    pub fn clear_clip(&mut self) {
        self.clip_l = false;
        self.clip_r = false;
    }
}

pub struct App {
    pub tab: Tab,
    pub eq_view: EqViewMode,
    pub spectrum_mode: SpectrumMode,
    pub spectrum_peak: Vec<f32>,
    pub spectrum_peak_at: Instant,
    pub db_range: f64,
    pub theme: Theme,
    pub settings: EqSettings,
    pub confirmed: EqSettings,
    /// The daemon's protocol number; 0 for a daemon older than EQ types.
    pub proto: u32,
    pub eq_type: EqType,
    pub eq_slots: EqSlots,
    pub eq_preamps: EqPreamps,
    pub undo: UndoStack,
    pub rev: u64,
    pub events_live: bool,
    pub hold: bool,
    pub compare: Option<Slot>,
    pub match_loudness: bool,
    pub compare_trim_db: Option<f64>,
    pub stored_slots: Vec<Slot>,
    pub engine: EngineHealth,
    pub calls_bypass: bool,
    pub calls: Vec<CallApp>,
    pub cmd_sel: Option<usize>,
    pub selected: usize,
    pub eff_sel: usize,
    pub param_sel: usize,
    pub apps: Vec<AppInfo>,
    pub app_sel: usize,
    pub outputs: Vec<OutputItem>,
    pub out_sel: usize,
    pub device_profiles: BTreeMap<String, String>,
    pub device_fx_profiles: BTreeMap<String, String>,
    pub device_off: Vec<String>,
    pub device_bypass: bool,
    pub fallback_preset: Option<String>,
    pub fallback_fx_preset: Option<String>,
    pub eq_presets: Vec<String>,
    pub fx_presets: Vec<String>,
    pub preset_kind: PresetKind,
    pub preset_sel: usize,
    pub fx_preset_sel: usize,
    pub eq_preset: Option<String>,
    pub fx_preset: Option<String>,
    pub corrections: BTreeMap<String, Correction>,
    pub library: BTreeMap<String, Correction>,
    pub status: Option<Status>,
    pub peaks: PeakHold,
    pub modal: Option<Modal>,
    pub message: String,
    pub autoeq_source: String,
    pub autoeq_query: String,
    pub autoeq_hits: Vec<AutoEqHit>,
    pub sample_rate: f64,
    pub prev_gain: HashMap<String, f64>,
    pub last_edit: Instant,
    pub last_canvas_click: Option<(Instant, u16, u16)>,
    pub drag: Option<Drag>,
    pub hit: std::cell::Cell<Hit>,
    pub async_tx: Option<Sender<AsyncReq>>,
    pub pending: Vec<Key>,
    pub band_field: EditKind,
    pub help_scroll: usize,
    pub yanked_band: Option<eqx_dsp::BandParams>,
    pub yanked_effect: Option<eqx_dsp::EffectSpec>,
}

impl App {
    pub fn comparing(&self) -> bool {
        self.compare.is_some()
    }

    /// The EQ type the daemon reports, or what the bands look like to an older daemon.
    pub fn eq_type_label(&self) -> &'static str {
        if self.proto > 0 {
            return self.eq_type.label();
        }
        crate::eqmodel::classify(&self.settings.bands).map_or("Parametric", EqType::label)
    }

    pub fn is_eq_type_flat(&self, t: EqType) -> bool {
        let bands = if t == self.eq_type { &self.settings.bands } else { self.eq_slots.get(t) };
        if t == EqType::Parametric {
            !bands.iter().any(|b| b.enabled && (b.gain_db.abs() >= 0.05 || matches!(b.kind, FilterType::LowPass | FilterType::HighPass | FilterType::Notch)))
        } else {
            bands.iter().all(|b| b.gain_db.abs() < 0.05)
        }
    }

    pub fn snap(&self) -> Snap {
        let mut eq_slots = self.eq_slots.clone();
        *eq_slots.get_mut(self.eq_type) = self.settings.bands.clone();
        let mut eq_preamps = self.eq_preamps.clone();
        *eq_preamps.get_mut(self.eq_type) = PreampSlot { preamp_db: self.settings.preamp_db, auto_preamp: self.settings.auto_preamp };
        Snap {
            settings: self.settings.clone(),
            eq_type: self.eq_type,
            eq_slots,
            eq_preamps,
            eq_preset: self.eq_preset.clone(),
            fx_preset: self.fx_preset.clone(),
        }
    }

    pub fn new(settings: EqSettings) -> Self {
        let confirmed = settings.clone();
        let eq = crate::eqmodel::EqModel::from_settings(&settings.bands, settings.preamp_db, settings.auto_preamp);
        Self {
            tab: Tab::Eq,
            eq_view: EqViewMode::Parametric,
            spectrum_mode: SpectrumMode::PinkTilt,
            spectrum_peak: Vec::new(),
            spectrum_peak_at: Instant::now(),
            db_range: 18.0,
            theme: Theme::from_kind(ThemeKind::StudioDark),
            settings,
            confirmed,
            proto: 0,
            eq_type: eq.active,
            eq_slots: eq.slots,
            eq_preamps: eq.preamps,
            undo: UndoStack::default(),
            rev: 0,
            events_live: false,
            hold: false,
            compare: None,
            match_loudness: true,
            compare_trim_db: None,
            stored_slots: Vec::new(),
            engine: EngineHealth::default(),
            calls_bypass: true,
            calls: Vec::new(),
            cmd_sel: None,
            selected: 0,
            eff_sel: 0,
            param_sel: 0,
            apps: Vec::new(),
            app_sel: 0,
            outputs: Vec::new(),
            out_sel: 0,
            device_profiles: BTreeMap::new(),
            device_fx_profiles: BTreeMap::new(),
            device_off: Vec::new(),
            device_bypass: false,
            fallback_preset: None,
            fallback_fx_preset: None,
            eq_presets: Vec::new(),
            fx_presets: Vec::new(),
            preset_kind: PresetKind::Eq,
            preset_sel: 0,
            fx_preset_sel: 0,
            eq_preset: None,
            fx_preset: None,
            corrections: BTreeMap::new(),
            library: BTreeMap::new(),
            status: None,
            peaks: PeakHold::default(),
            modal: None,
            message: String::new(),
            autoeq_source: "autoeq".into(),
            autoeq_query: String::new(),
            autoeq_hits: Vec::new(),
            sample_rate: 48_000.0,
            prev_gain: HashMap::new(),
            last_edit: Instant::now() - Duration::from_secs(10),
            last_canvas_click: None,
            drag: None,
            hit: std::cell::Cell::new(Hit::default()),
            async_tx: None,
            pending: Vec::new(),
            band_field: EditKind::Gain,
            help_scroll: 0,
            yanked_band: None,
            yanked_effect: None,
        }
    }

    pub fn update_spectrum_peak(&mut self, spectrum: &[f32]) {
        let now = Instant::now();
        let dt = now.duration_since(self.spectrum_peak_at).as_secs_f32().min(0.5);
        self.spectrum_peak_at = now;
        let fall = 10.0 * dt;
        if self.spectrum_peak.len() != spectrum.len() {
            self.spectrum_peak = spectrum.to_vec();
            return;
        }
        for (p, &v) in self.spectrum_peak.iter_mut().zip(spectrum.iter()) {
            let decayed = (*p - fall).max(-100.0);
            *p = decayed.max(v);
        }
    }
}

pub const TYPES: [FilterType; 9] = [
    FilterType::Peak,
    FilterType::LowShelf,
    FilterType::HighShelf,
    FilterType::LowPass,
    FilterType::HighPass,
    FilterType::BandPass,
    FilterType::Notch,
    FilterType::AllPass,
    FilterType::TiltShelf,
];

pub const CHANNELS: [ChannelMode; 5] = [
    ChannelMode::Stereo,
    ChannelMode::Left,
    ChannelMode::Right,
    ChannelMode::Mid,
    ChannelMode::Side,
];

pub fn type_name(t: FilterType) -> &'static str {
    match t {
        FilterType::Peak => "Peak",
        FilterType::LowShelf => "LowShelf",
        FilterType::HighShelf => "HighShelf",
        FilterType::LowPass => "LowPass",
        FilterType::HighPass => "HighPass",
        FilterType::BandPass => "BandPass",
        FilterType::Notch => "Notch",
        FilterType::AllPass => "AllPass",
        FilterType::TiltShelf => "TiltShelf",
    }
}

pub fn channel_short(c: ChannelMode) -> &'static str {
    match c {
        ChannelMode::Stereo => "ST",
        ChannelMode::Left => "L",
        ChannelMode::Right => "R",
        ChannelMode::Mid => "M",
        ChannelMode::Side => "S",
    }
}

pub fn rms_db(v: f64) -> f64 {
    if v <= 1e-7 { -90.0 } else { 20.0 * v.log10() }
}

pub fn freq_to_x(freq: f64) -> f64 {
    (freq.clamp(20.0, 20_000.0) / 20.0).log10() / (20_000.0f64 / 20.0).log10()
}

pub fn x_to_freq(t: f64) -> f64 {
    20.0 * (20_000.0f64 / 20.0).powf(t.clamp(0.0, 1.0))
}
