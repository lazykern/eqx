use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use eqx_dsp::{ChannelMode, EqSettings, FilterType};
use ratatui::layout::Rect;

use crate::proto::{AppInfo, AuItem, AutoEqHit, Client, LoadScope, OutputItem, Request, Response, Status};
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
    AutoEqSearch(String),
    AutoEqApply { path: String, name: String },
}

pub enum AsyncRes {
    AudioUnits(Result<Vec<AuItem>, String>),
    AutoEqSearch(Result<Vec<AutoEqHit>, String>),
    AutoEqApply { name: String, res: Result<EqSettings, String> },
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
            Tab::Outputs => "OUTPUTS",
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
pub enum PresetFocus {
    Presets,
    AutoEq,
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

#[derive(Clone, Debug)]
pub enum Modal {
    Help,
    SavePreset(String),
    Command(String),
    Edit(Edit),
    AddEffect { au_items: Vec<AuItem>, sel: usize, filter: String, loading: bool },
    QuickPreset { filter: String, sel: usize, scope: LoadScope },
    QuickOutput { items: Vec<OutputItem>, sel: usize },
    BindDevice { uid: String, name: String, sel: usize },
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
    pub autoeq_rect: Rect,
    pub autoeq_off: usize,
    pub outputs_rect: Rect,
    pub outputs_off: usize,
    pub master_preamp: Rect,
    pub master_limiter: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct UndoStack {
    undo: Vec<EqSettings>,
    redo: Vec<EqSettings>,
    last_tag: Option<&'static str>,
    last_at: Option<Instant>,
}

impl UndoStack {
    pub fn push(&mut self, prev: EqSettings) {
        self.undo.push(prev);
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_tag = None;
        self.last_at = None;
    }

    pub fn push_coalesced(&mut self, prev: EqSettings, tag: &'static str) {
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

    pub fn undo(&mut self, current: EqSettings) -> Option<EqSettings> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        self.last_tag = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: EqSettings) -> Option<EqSettings> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        self.last_tag = None;
        Some(next)
    }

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
    pub db_range: f64,
    pub theme: Theme,
    pub settings: EqSettings,
    pub confirmed: EqSettings,
    pub undo: UndoStack,
    pub ab_other: Option<EqSettings>,
    pub ab_is_b: bool,
    pub cmd_sel: Option<usize>,
    pub selected: usize,
    pub eff_sel: usize,
    pub param_sel: usize,
    pub apps: Vec<AppInfo>,
    pub app_sel: usize,
    pub outputs: Vec<OutputItem>,
    pub out_sel: usize,
    pub device_profiles: BTreeMap<String, String>,
    pub preset_names: Vec<String>,
    pub preset_sel: usize,
    pub lock_fx: bool,
    pub preset_focus: PresetFocus,
    pub autoeq_query: String,
    pub autoeq_typing: bool,
    pub autoeq_hits: Vec<AutoEqHit>,
    pub autoeq_sel: usize,
    pub status: Option<Status>,
    pub peaks: PeakHold,
    pub modal: Option<Modal>,
    pub message: String,
    pub sample_rate: f64,
    pub confirm: Option<char>,
    pub prev_gain: HashMap<String, f64>,
    pub last_edit: Instant,
    pub last_canvas_click: Option<(Instant, u16, u16)>,
    pub drag: Option<Drag>,
    pub hit: std::cell::Cell<Hit>,
    pub async_tx: Option<Sender<AsyncReq>>,
    pub pending_g: bool,
    pub yanked_band: Option<eqx_dsp::BandParams>,
    pub yanked_effect: Option<eqx_dsp::EffectSpec>,
}

impl App {
    pub fn comparing(&self) -> bool {
        self.ab_other.is_some()
    }

    pub fn new(settings: EqSettings) -> Self {
        let confirmed = settings.clone();
        Self {
            tab: Tab::Eq,
            eq_view: EqViewMode::Parametric,
            spectrum_mode: SpectrumMode::PinkTilt,
            db_range: 18.0,
            theme: Theme::from_kind(ThemeKind::StudioDark),
            settings,
            confirmed,
            undo: UndoStack::default(),
            ab_other: None,
            ab_is_b: false,
            cmd_sel: None,
            selected: 0,
            eff_sel: 0,
            param_sel: 0,
            apps: Vec::new(),
            app_sel: 0,
            outputs: Vec::new(),
            out_sel: 0,
            device_profiles: BTreeMap::new(),
            preset_names: Vec::new(),
            preset_sel: 0,
            lock_fx: false,
            preset_focus: PresetFocus::Presets,
            autoeq_query: String::new(),
            autoeq_typing: false,
            autoeq_hits: Vec::new(),
            autoeq_sel: 0,
            status: None,
            peaks: PeakHold::default(),
            modal: None,
            message: String::new(),
            sample_rate: 48_000.0,
            confirm: None,
            prev_gain: HashMap::new(),
            last_edit: Instant::now() - Duration::from_secs(10),
            last_canvas_click: None,
            drag: None,
            hit: std::cell::Cell::new(Hit::default()),
            async_tx: None,
            pending_g: false,
            yanked_band: None,
            yanked_effect: None,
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
