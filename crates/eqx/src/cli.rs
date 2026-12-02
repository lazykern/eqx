use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use eqx_dsp::{BandParams, BandRole, Coeffs, Correction, CorrectionAdjust, EffectSpec, EqSettings, FilterType, BASS_RANGE, STRENGTH_RANGE, TILT_RANGE};
use serde_json::{Map, Value, json};

use crate::proto::{AppSound, AutoEqHit, CallApp, Client, EngineHealth, EngineState, EqType, OutputItem, PresetKind, Request, ResetScope, Response, AppSoundTrigger, Slot, StateEvent, Status, socket_path};
use crate::{apo, autoeq, backup, presets, spinorama};

#[derive(Parser, Debug)]
#[command(name = "eqx", version, about = "System-wide EQ for macOS", after_help = "Run `eqx <command> --help` for details. The daemon must be running for most commands.")]
pub struct Cli {
    /// Print the daemon's raw JSON response instead of text
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Turn the EQ on
    On,
    /// Turn the EQ off (bypass)
    Off,
    /// Toggle the EQ on or off
    Toggle,
    /// Show what the daemon is doing
    Status,
    /// Hear the original sound until turned off (not saved)
    Hold { state: Switch },
    /// A/B compare: `a`/`b` plays a slot, `off` ends compare, `copy a|b` copies the current sound into a slot,
    /// `with <preset>` loads a preset into the other slot and plays it
    Compare {
        #[arg(value_enum)]
        action: CompareAction,
        /// Slot for `copy`, preset name for `with`
        target: Vec<String>,
        /// Preset kind for `with`: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
        /// Level-match: turn the louder slot down to the quieter one
        #[arg(long = "match", conflicts_with = "no_match")]
        match_loudness: bool,
        /// Compare without level matching
        #[arg(long)]
        no_match: bool,
    },
    /// Print state changes as they happen
    Watch,
    /// Sound presets
    #[command(subcommand)]
    Preset(PresetCmd),
    /// Sound EQ: preamp, balance, bands
    #[command(subcommand)]
    Eq(EqCmd),
    /// Built-in effects
    #[command(subcommand)]
    Fx(FxCmd),
    /// Output devices and per-device presets
    #[command(subcommand)]
    Output(OutputCmd),
    /// Headphone correction (AutoEq, ParametricEQ.txt or Equalizer APO config)
    #[command(subcommand)]
    Correction(CorrectionCmd),
    /// Speaker correction from Spinorama (same as `correction … --speaker`)
    #[command(subcommand)]
    Speaker(SpeakerCmd),
    /// Manage convolution impulse response (.wav, .aiff, .irs) files
    #[command(subcommand)]
    Ir(IrCmd),
    /// Export or import a full eqx configuration backup
    #[command(subcommand)]
    Backup(BackupCmd),
    /// Per-app volume
    #[command(subcommand)]
    App(AppCmd),
    /// macOS AudioUnit effects
    #[command(subcommand)]
    Au(AuCmd),
    /// Software master volume for the active output (-60..+6 dB, useful for HDMI/DACs)
    Volume {
        /// Target dB (e.g. -12, +2, -60 for mute), relative (+2 / -2), up, down, or reset
        #[arg(allow_hyphen_values = true)]
        value: Option<String>,
    },
    /// Loudness (LUFS) and 4x true-peak meter
    Meter {
        /// Stream LUFS and true-peak readings
        #[arg(long)]
        lufs: bool,
        /// Reset integrated loudness and true-peak hold
        #[arg(long)]
        reset: bool,
    },
    /// Per-app sound: switch presets automatically when an app plays or comes to the front
    #[command(subcommand, name = "per-app", alias = "rules")]
    PerApp(AppSoundCmd),
    /// Play apps in a call (mic and sound in use) unprocessed: on, off or status
    Calls {
        #[arg(value_enum, default_value = "status")]
        action: CallsAction,
    },
    /// Start, stop, restart and check the daemon
    #[command(subcommand)]
    Daemon(DaemonCmd),
    /// Terminal UI
    Tui,
    /// Open the editor window
    Ui {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
        args: Vec<String>,
    },
    /// Start the daemon at login
    #[command(subcommand)]
    Autostart(AutostartCmd),
    /// Print a shell completion script
    Completions { shell: clap_complete::Shell },
    /// Send a raw JSON request to the daemon and print the response
    Raw {
        /// e.g. '{"cmd":"status"}'
        request: String,
    },
    #[command(hide = true)]
    Run {
        #[arg(long)]
        no_menubar: bool,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetKindArg {
    Eq,
    Fx,
}

impl From<PresetKindArg> for PresetKind {
    fn from(k: PresetKindArg) -> PresetKind {
        match k {
            PresetKindArg::Eq => PresetKind::Eq,
            PresetKindArg::Fx => PresetKind::Fx,
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum PresetCmd {
    /// List presets (* = active)
    List {
        /// Show only EQ or only effect presets
        #[arg(long, value_enum)]
        kind: Option<PresetKindArg>,
    },
    /// Load a preset (name or unique part of it)
    Load {
        #[arg(required = true)]
        name: Vec<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// Save the current EQ or effects as a preset
    Save {
        #[arg(required = true)]
        name: Vec<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// Delete a user preset
    #[command(alias = "delete")]
    Rm {
        #[arg(required = true)]
        name: Vec<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// Print the current sound (or a saved EQ/FX preset)
    Export {
        name: Vec<String>,
        #[arg(long, value_enum, default_value_t = ExportFormat::Parametric)]
        format: ExportFormat,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// Save an Equalizer APO config (eq) or JSON effect chain (fx) as a preset
    Import {
        file: PathBuf,
        /// Preset name (default: file name)
        #[arg(long)]
        name: Option<String>,
        /// Replace a preset of the same name
        #[arg(long, short)]
        force: bool,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    /// AutoEq ParametricEQ.txt (rounded values)
    Parametric,
    /// Equalizer APO config.txt (full precision, per-channel bands)
    Apo,
}

#[derive(Subcommand, Debug)]
pub enum EqCmd {
    /// Show the current EQ
    Get,
    /// Change preamp, balance, limiter or bands
    Set(EqSet),
    /// Apply a JSON merge-patch to the settings, e.g. '{"preamp_db":-3}'
    Patch {
        settings: String,
        /// Apply live without saving
        #[arg(long)]
        transient: bool,
    },
    /// Reset to flat: `eq` (bands and preamp), `effects`, or `all` (keeps the headphone correction)
    Reset {
        #[arg(long, value_enum, default_value = "eq")]
        scope: ScopeArg,
    },
    /// Print the EQ response (correction + sound EQ + preamp) in dB at the given frequencies
    Response {
        #[arg(required = true, value_parser = parse_hz)]
        hz: Vec<f64>,
    },
    /// Show or switch the EQ type. Each type keeps its own bands; only the selected one plays
    Type {
        eq_type: Option<TypeArg>,
        /// Copy the playing bands into Parametric and switch to it
        #[arg(long, conflicts_with = "eq_type")]
        copy_to_parametric: bool,
    },
    /// Render the current EQ (and optionally headphone correction) as a 32-bit float FIR .wav
    ExportIr {
        file: PathBuf,
        #[arg(long)]
        with_correction: bool,
        #[arg(long, default_value_t = 48_000)]
        rate: u32,
        #[arg(long, default_value_t = 4096)]
        frames: usize,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeArg {
    Simple,
    Graphic10,
    Graphic15,
    Graphic31,
    Parametric,
}

impl From<TypeArg> for EqType {
    fn from(t: TypeArg) -> EqType {
        match t {
            TypeArg::Simple => EqType::Simple,
            TypeArg::Graphic10 => EqType::Graphic10,
            TypeArg::Graphic15 => EqType::Graphic15,
            TypeArg::Graphic31 => EqType::Graphic31,
            TypeArg::Parametric => EqType::Parametric,
        }
    }
}

/// The type a daemon reports, or for one older than EQ types, the type its bands look like.
pub fn eq_type_label(st: &Status, s: &EqSettings) -> &'static str {
    if st.proto > 0 {
        return st.eq_type.label();
    }
    crate::eqmodel::classify(&s.bands).map_or("Parametric", EqType::label)
}

#[derive(Args, Debug)]
pub struct EqSet {
    #[command(flatten)]
    pub change: EqChange,
    /// Apply live without saving
    #[arg(long)]
    pub transient: bool,
}

#[derive(Args, Debug)]
#[group(required = true, multiple = true)]
pub struct EqChange {
    /// Preamp in dB
    #[arg(long, allow_negative_numbers = true)]
    pub preamp: Option<f64>,
    #[arg(long)]
    pub auto_preamp: Option<Switch>,
    /// Solve a standard 10, 15 or 31-band graphic set so the response meets each band's gain
    #[arg(long)]
    pub graphic_compensation: Option<Switch>,
    /// -1 (left) .. 1 (right)
    #[arg(long, allow_negative_numbers = true)]
    pub balance: Option<f64>,
    /// Limiter ceiling in dB
    #[arg(long, allow_negative_numbers = true)]
    pub limiter: Option<f64>,
    /// Edit band I (1-based; one past the last adds a band):
    /// I:gain=DB,freq=HZ,q=Q,type=peak|lowshelf|highshelf|lowpass|highpass|bandpass|notch|allpass|tilt,on|off
    #[arg(long = "band", value_name = "I:KEY=VAL,..", value_parser = parse_band_edit, allow_hyphen_values = true)]
    pub bands: Vec<BandEdit>,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareAction {
    A,
    B,
    Off,
    #[value(alias = "store")]
    Copy,
    With,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallsAction {
    On,
    Off,
    Status,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotArg {
    A,
    B,
}

impl From<SlotArg> for Slot {
    fn from(s: SlotArg) -> Slot {
        match s {
            SlotArg::A => Slot::A,
            SlotArg::B => Slot::B,
        }
    }
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeArg {
    Eq,
    Effects,
    All,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
}

#[derive(Args, Debug)]
#[group(required = true, multiple = true)]
pub struct AdjustArgs {
    /// How much of the correction to apply, 0..100 %
    #[arg(long)]
    pub strength: Option<f64>,
    /// Bass shelf at 105 Hz on top of the correction, -6..12 dB
    #[arg(long, allow_negative_numbers = true)]
    pub bass: Option<f64>,
    /// Tilt around 1 kHz: dB at the treble end, the opposite at the bass end, -6..6
    #[arg(long, allow_negative_numbers = true)]
    pub tilt: Option<f64>,
    /// Leave the correction out below 250 Hz
    #[arg(long)]
    pub keep_bass: Option<Switch>,
    /// Back to 100 %, no bass, no tilt, keep bass off (other flags apply on top)
    #[arg(long)]
    pub reset: bool,
}

#[derive(Subcommand, Debug)]
pub enum FxCmd {
    /// List effects in the chain and the ones that can be added
    List,
    /// Turn an effect on (adds it if missing)
    On { kind: String },
    /// Turn an effect off
    Off { kind: String },
}

#[derive(Subcommand, Debug)]
pub enum OutputCmd {
    /// List output devices (* = default)
    List,
    /// Make an output the system default (name, unique part of it, or UID)
    Use {
        #[arg(required = true)]
        name: Vec<String>,
    },
    /// Load a preset whenever an output becomes active (default: current output)
    Bind {
        #[arg(required = true)]
        preset: Vec<String>,
        #[arg(long)]
        output: Option<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// Remove the preset binding of an output (default: current output)
    Unbind {
        #[arg(long)]
        output: Option<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
    /// List output to preset bindings, outputs eqx is off for and the fallback preset
    Profiles,
    /// Leave an output unprocessed: eqx is off whenever it is active (default: current output)
    Off {
        #[arg(long)]
        output: Option<String>,
    },
    /// Process an output again (default: current output)
    On {
        #[arg(long)]
        output: Option<String>,
    },
    /// Preset for outputs without a bound preset; `none` clears it
    Fallback {
        #[arg(required = true)]
        preset: Vec<String>,
        /// Preset kind: eq or fx
        #[arg(long, value_enum, default_value_t = PresetKindArg::Eq)]
        kind: PresetKindArg,
    },
}

#[derive(Subcommand, Debug)]
pub enum CorrectionCmd {
    /// Show the correction per output and the saved corrections
    List,
    /// Show an output's correction and its adjustments (default: current output)
    Show {
        #[arg(long)]
        output: Option<String>,
    },
    /// Adjust the current output's correction: strength, bass, tilt, keep bass
    Adjust(AdjustArgs),
    /// Use a saved correction on the current output
    Use {
        #[arg(required = true)]
        name: Vec<String>,
    },
    /// Remove the correction from the current output
    #[command(alias = "clear")]
    Off,
    /// Search AutoEq headphone profiles (or Spinorama speakers with --speaker)
    Search {
        #[arg(required = true)]
        query: Vec<String>,
        /// Force-refresh the cached index
        #[arg(long)]
        refresh: bool,
        /// Use Spinorama speaker measurements instead of AutoEq headphones
        #[arg(long)]
        speaker: bool,
    },
    /// Apply the n-th search hit (default 1) to the current output
    Apply {
        #[arg(required = true)]
        args: Vec<String>,
        /// Use Spinorama speaker measurements instead of AutoEq headphones
        #[arg(long)]
        speaker: bool,
    },
    /// Download an AutoEq convolution impulse response (.wav) into ~/.config/eqx/irs
    DownloadIr {
        #[arg(required = true)]
        args: Vec<String>,
        /// Download linear phase IR instead of minimum phase
        #[arg(long)]
        linear: bool,
        /// Target sample rate (44100 or 48000)
        #[arg(long, default_value_t = 48_000)]
        rate: u32,
        /// Add/update a Convolver effect with the downloaded IR
        #[arg(long)]
        apply: bool,
    },
    /// Import a ParametricEQ.txt, Equalizer APO, Peace, or REW config as the current output's correction
    Import {
        file: PathBuf,
        /// Name to save it under (default: file name)
        #[arg(long)]
        name: Option<String>,
    },
    /// Save the n-th search hit as a sound preset
    Save {
        #[arg(required = true)]
        args: Vec<String>,
        /// Preset name (default: the model)
        #[arg(long = "as")]
        preset: Option<String>,
        /// Use Spinorama speaker measurements instead of AutoEq headphones
        #[arg(long)]
        speaker: bool,
    },
    /// Delete a saved correction
    Forget {
        #[arg(required = true)]
        name: Vec<String>,
    },
    /// Print an output's correction as an Equalizer APO config
    Export {
        /// Output device (default: the current output)
        #[arg(long)]
        output: Option<String>,
    },
    /// Render an output's correction as a 32-bit float FIR .wav
    ExportIr {
        file: PathBuf,
        #[arg(long)]
        output: Option<String>,
        #[arg(long, default_value_t = 48_000)]
        rate: u32,
        #[arg(long, default_value_t = 4096)]
        frames: usize,
    },
}

#[derive(Subcommand, Debug)]
pub enum SpeakerCmd {
    /// Search Spinorama speaker EQ profiles
    Search {
        #[arg(required = true)]
        query: Vec<String>,
        /// Force-refresh the cached Spinorama index
        #[arg(long)]
        refresh: bool,
    },
    /// Apply the n-th Spinorama speaker EQ (default 1) as the current output's correction
    Apply {
        #[arg(required = true)]
        args: Vec<String>,
    },
    /// Save the n-th Spinorama speaker EQ as a sound preset
    Save {
        #[arg(required = true)]
        args: Vec<String>,
        #[arg(long = "as")]
        preset: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum IrCmd {
    /// List impulse response files in ~/.config/eqx/irs
    List,
    /// Import a .wav, .aiff, or .irs file into ~/.config/eqx/irs
    Import {
        file: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, short)]
        force: bool,
    },
    /// Remove an imported impulse response file
    #[command(alias = "delete")]
    Rm { name: String },
}

#[derive(Subcommand, Debug)]
pub enum BackupCmd {
    /// Export all presets, corrections, bindings, and settings to a JSON backup file
    Export {
        file: PathBuf,
        /// Include ~/.config/eqx/irs audio files (base64-encoded)
        #[arg(long)]
        with_irs: bool,
    },
    /// Import settings, presets, corrections, and IRs from a JSON backup file
    Import {
        file: PathBuf,
        /// Overwrite existing presets, corrections, and IRs
        #[arg(long, short)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum AppCmd {
    /// List apps playing audio and apps with a volume set
    List,
    /// Set an app's volume: 50% or a gain 0..2 (1 = 100%)
    Vol {
        app: String,
        #[arg(value_parser = parse_gain)]
        volume: f64,
    },
    /// Forget an app's volume
    Reset { app: String },
}

#[derive(Subcommand, Debug)]
pub enum AuCmd {
    /// List installed effect AudioUnits
    List,
    /// Add an AudioUnit to the effect chain
    Add { subtype: String, manufacturer: String },
}

#[derive(Subcommand, Debug)]
pub enum DaemonCmd {
    /// Start the daemon in the background
    Start {
        /// Don't start the menu bar app
        #[arg(long)]
        no_menubar: bool,
    },
    /// Stop the daemon
    #[command(alias = "quit")]
    Stop,
    /// Restart the daemon in the background
    Restart {
        /// Don't start the menu bar app
        #[arg(long)]
        no_menubar: bool,
    },
    /// Show what the daemon is doing
    Status,
    /// Run the daemon in the foreground
    Run {
        /// Don't start the menu bar app
        #[arg(long)]
        no_menubar: bool,
    },
    /// Check that system audio capture works
    Doctor,
    /// Play a tone and measure EQ gain (daemon must be stopped)
    Selftest,
    /// Check per-app volume with two tones (daemon must be stopped)
    Apptest,
}

#[derive(Subcommand, Debug)]
pub enum AutostartCmd {
    /// Install the LaunchAgent and start the daemon now
    On {
        /// Path to eqx.app (default: ~/Applications/eqx.app)
        app: Option<String>,
    },
    /// Remove the LaunchAgent
    Off,
    Status,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BandEdit {
    pub index: usize,
    pub gain: Option<f64>,
    pub freq: Option<f64>,
    pub q: Option<f64>,
    pub kind: Option<FilterType>,
    pub enabled: Option<bool>,
}

pub enum Fail {
    Rejected(String),
    Unreachable(String),
    Local(String),
    Usage(String),
}

impl Fail {
    fn code(&self) -> i32 {
        match self {
            Fail::Rejected(_) | Fail::Local(_) => 1,
            Fail::Usage(_) => 2,
            Fail::Unreachable(_) => 3,
        }
    }
    fn message(&self) -> &str {
        match self {
            Fail::Rejected(m) | Fail::Unreachable(m) | Fail::Local(m) | Fail::Usage(m) => m,
        }
    }
}

type Res<T = ()> = Result<T, Fail>;

fn local<T>(r: Result<T, String>) -> Res<T> {
    r.map_err(Fail::Local)
}

fn parse_hz(s: &str) -> Result<f64, String> {
    match s.trim().parse::<f64>() {
        Ok(f) if f.is_finite() && f > 0.0 && f <= 24_000.0 => Ok(f),
        Ok(_) => Err("frequency must be between 0 and 24000 Hz".into()),
        Err(_) => Err(format!("{s:?} is not a frequency in Hz")),
    }
}

pub fn parse_gain(s: &str) -> Result<f64, String> {
    let t = s.trim();
    let (num, pct) = match t.strip_suffix('%') {
        Some(n) => (n.trim(), true),
        None => (t, false),
    };
    let v: f64 = num.parse().map_err(|_| format!("{s:?} is not a volume; use a percent like 50% or a gain like 0.5"))?;
    let g = if pct { v / 100.0 } else { v };
    if !g.is_finite() || !(0.0..=2.0).contains(&g) {
        return Err(if pct { "volume must be 0%..200%".into() } else { "gain must be 0..2 (1 = 100%); add % for a percent, e.g. 50%".into() });
    }
    Ok(g)
}

pub fn parse_filter_type(s: &str) -> Result<FilterType, String> {
    let n: String = s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    Ok(match n.as_str() {
        "peak" | "pk" | "bell" => FilterType::Peak,
        "lowshelf" | "ls" | "lsc" => FilterType::LowShelf,
        "highshelf" | "hs" | "hsc" => FilterType::HighShelf,
        "lowpass" | "lp" => FilterType::LowPass,
        "highpass" | "hp" => FilterType::HighPass,
        "bandpass" | "bp" => FilterType::BandPass,
        "notch" | "no" => FilterType::Notch,
        "allpass" | "ap" => FilterType::AllPass,
        "tilt" | "tiltshelf" => FilterType::TiltShelf,
        _ => return Err(format!("unknown filter type {s:?}")),
    })
}

pub fn parse_band_edit(s: &str) -> Result<BandEdit, String> {
    let (idx, rest) = s.split_once(':').unwrap_or((s, ""));
    let index: usize = idx.trim().parse().map_err(|_| format!("band index {idx:?} is not a number (bands are 1-based)"))?;
    if index == 0 {
        return Err("bands are numbered from 1".into());
    }
    let mut e = BandEdit { index, ..Default::default() };
    let num = |k: &str, v: &str| v.trim().parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| format!("{k}={v:?} is not a number"));
    let positive = |k: &str, v: &str| num(k, v).and_then(|x| if x > 0.0 { Ok(x) } else { Err(format!("{k} must be > 0")) });
    for part in rest.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some(("gain" | "g", v)) => e.gain = Some(num("gain", v)?),
            Some(("freq" | "f", v)) => e.freq = Some(positive("freq", v)?),
            Some(("q", v)) => e.q = Some(positive("q", v)?),
            Some(("type" | "t", v)) => e.kind = Some(parse_filter_type(v)?),
            None if part == "on" => e.enabled = Some(true),
            None if part == "off" => e.enabled = Some(false),
            _ => return Err(format!("unknown band setting {part:?}; use gain=, freq=, q=, type=, on, off")),
        }
    }
    if e == (BandEdit { index, ..Default::default() }) {
        return Err(format!("nothing to change for band {index}; e.g. {index}:gain=3"));
    }
    Ok(e)
}

pub fn apply_band_edit(bands: &mut Vec<BandParams>, e: &BandEdit) -> Result<(), String> {
    if e.index > bands.len() + 1 {
        return Err(format!("band {} out of range: there are {} bands ({} adds one)", e.index, bands.len(), bands.len() + 1));
    }
    if e.index == bands.len() + 1 {
        bands.push(BandParams::new(FilterType::Peak, 1000.0, 0.0, 1.0));
    }
    let b = &mut bands[e.index - 1];
    if let Some(v) = e.gain {
        b.gain_db = v;
    }
    if let Some(v) = e.freq {
        b.freq = v;
    }
    if let Some(v) = e.q {
        b.q = v;
    }
    if let Some(v) = e.kind {
        if v != b.kind {
            b.role = BandRole::None;
        }
        b.kind = v;
    }
    if let Some(v) = e.enabled {
        b.enabled = v;
    }
    Ok(())
}

pub fn response_db(s: &EqSettings, hz: f64, sample_rate: f64) -> f64 {
    if s.bypass {
        return 0.0;
    }
    s.effective_preamp_db(sample_rate) + s.processing_bands(sample_rate).map(|b| Coeffs::design(&b, sample_rate).magnitude_db(hz, sample_rate)).sum::<f64>()
}

/// Case-insensitive lookup: a unique exact match on any key wins, then a unique substring match.
pub fn find_one<'a, T>(items: &'a [T], query: &str, what: &str, keys: impl Fn(&T) -> Vec<String>, label: impl Fn(&T) -> String) -> Result<&'a T, String> {
    let q = query.trim().to_lowercase();
    let exact: Vec<&T> = items.iter().filter(|i| keys(i).iter().any(|k| k.to_lowercase() == q)).collect();
    let hits = if exact.is_empty() { items.iter().filter(|i| keys(i).iter().any(|k| k.to_lowercase().contains(&q))).collect() } else { exact };
    match hits.len() {
        0 => Err(format!("no {what} matches {query:?}")),
        1 => Ok(hits[0]),
        _ => Err(format!("{query:?} matches several {what}s: {}", hits.iter().map(|i| label(i)).collect::<Vec<_>>().join(", "))),
    }
}

fn print_json(r: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(r).unwrap_or_default());
}

fn fmt_db(v: f64) -> String {
    format!("{v:+.1} dB")
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() { "-" } else { s }
}

struct Ctx {
    client: Option<Client>,
    json: bool,
    daemon_current: Option<bool>,
}

const OLD_DAEMON: &str = "the running eqx daemon is older than this eqx; quit it (eqx daemon stop) and open eqx again";

const SLOW: Duration = Duration::from_secs(20);

impl Ctx {
    fn exchange(&mut self, req: &Request, timeout: Duration) -> Res<Response> {
        if self.client.is_none() {
            self.client = Some(Client::connect().map_err(Fail::Unreachable)?);
        }
        let c = self.client.as_mut().expect("connected above");
        if matches!(req, Request::Set { .. }) {
            if self.daemon_current.is_none() {
                self.daemon_current = Some(c.call_with_timeout(&Request::Status, timeout).map_err(Fail::Unreachable)?.rev.is_some());
            }
            if self.daemon_current == Some(false) {
                return Err(Fail::Rejected(OLD_DAEMON.into()));
            }
        }
        c.call_with_timeout(req, timeout).map_err(Fail::Unreachable)
    }

    fn call_t(&mut self, req: &Request, timeout: Duration) -> Res<Response> {
        let r = self.exchange(req, timeout)?;
        if r.ok {
            return Ok(r);
        }
        if self.json {
            print_json(&r);
        }
        Err(Fail::Rejected(r.error.unwrap_or_else(|| "request failed".into())))
    }

    fn call(&mut self, req: &Request) -> Res<Response> {
        self.call_t(req, Duration::from_millis(1500))
    }

    fn show(&self, r: &Response, human: impl FnOnce(&Response)) {
        if self.json { print_json(r) } else { human(r) }
    }

    fn show_settings(&self, r: &Response) {
        self.show(r, |r| {
            let default = EqSettings::default();
            print_settings(r.settings.as_ref().unwrap_or(&default));
        });
    }

    fn settings(&mut self) -> Res<EqSettings> {
        Ok(self.call(&Request::Get)?.settings.unwrap_or_default())
    }

    fn patch(&mut self, patch: Value, transient: bool, human: impl FnOnce(&Response)) -> Res {
        let r = self.call(&Request::Set { settings: patch, transient, base_rev: None })?;
        self.show(&r, human);
        Ok(())
    }

    fn outputs(&mut self) -> Res<Vec<OutputItem>> {
        Ok(self.call(&Request::ListOutputs)?.outputs.unwrap_or_default())
    }

    fn resolve_preset(&mut self, query: &str, kind: PresetKind) -> Res<String> {
        let r = self.call(&Request::ListPresets)?;
        let names = presets_of_kind(&r, kind);
        Ok(local(find_one(&names, query, "preset", |n| vec![n.clone()], Clone::clone))?.clone())
    }

    fn resolve_output(&mut self, query: Option<&str>) -> Res<(String, String)> {
        let outs = self.outputs()?;
        match query {
            Some(q) => match find_one(&outs, q, "output", |o| vec![o.name.clone(), o.uid.clone()], |o| o.name.clone()) {
                Ok(o) => Ok((o.uid.clone(), o.name.clone())),
                Err(_) if !outs.iter().any(|o| o.name.to_lowercase().contains(&q.to_lowercase())) => Ok((q.to_string(), q.to_string())),
                Err(e) => Err(Fail::Local(e)),
            },
            None => {
                let st = self.call(&Request::Status)?.status.unwrap_or_default();
                let uid = if !st.output_uid.is_empty() {
                    st.output_uid
                } else {
                    outs.iter().find(|o| o.is_default).map(|o| o.uid.clone()).ok_or_else(|| Fail::Local("no current output".into()))?
                };
                let name = outs.into_iter().find(|o| o.uid == uid).map(|o| o.name).unwrap_or_else(|| uid.clone());
                Ok((uid, name))
            }
        }
    }

    fn resolve_app(&mut self, query: &str, raw_key_ok: bool) -> Res<(String, String)> {
        let apps = self.call(&Request::ListApps)?.apps.unwrap_or_default();
        match find_one(&apps, query, "app", |a| vec![a.display_name.clone(), a.key.clone()], |a| format!("{} ({})", a.display_name, a.key)) {
            Ok(a) => Ok((a.key.clone(), a.display_name.clone())),
            Err(_) if raw_key_ok && !apps.iter().any(|a| a.display_name.to_lowercase().contains(&query.to_lowercase()) || a.key.to_lowercase().contains(&query.to_lowercase())) => Ok((query.to_string(), query.to_string())),
            Err(e) => Err(Fail::Local(e)),
        }
    }

    fn autoeq_hits(&mut self, query: &str, refresh: bool) -> Res<Vec<AutoEqHit>> {
        let hits = match self.call_t(&Request::AutoEqSearch { query: query.to_string(), refresh }, SLOW) {
            Ok(r) => r.autoeq_hits.unwrap_or_default(),
            Err(Fail::Unreachable(_)) => {
                let entries = local(autoeq::fetch_index(refresh))?;
                autoeq::search(&entries, query).into_iter()
                    .map(|e| AutoEqHit { name: e.name.clone(), source: e.source.clone(), path: e.path.clone() })
                    .collect()
            }
            Err(e) => return Err(e),
        };
        if hits.is_empty() { return Err(Fail::Local(format!("no AutoEq profile matches {query:?}"))); }
        Ok(hits)
    }

    fn speaker_hits(&mut self, query: &str, refresh: bool) -> Res<Vec<AutoEqHit>> {
        let hits = match self.call_t(&Request::OnlineSearch { source: "spinorama".into(), query: query.to_string(), refresh }, SLOW) {
            Ok(r) => r.autoeq_hits.unwrap_or_default(),
            Err(Fail::Unreachable(_)) => {
                let entries = local(spinorama::fetch_index(refresh))?;
                spinorama::search(&entries, query).into_iter()
                    .map(|e| AutoEqHit { name: e.name.clone(), source: e.source.clone(), path: e.path.clone() })
                    .collect()
            }
            Err(e) => return Err(e),
        };
        if hits.is_empty() { return Err(Fail::Local(format!("no Spinorama speaker profile matches {query:?}"))); }
        Ok(hits)
    }

    fn library(&mut self) -> Res<Vec<Correction>> {
        Ok(self.call(&Request::ListCorrections)?.library.unwrap_or_default().into_values().collect())
    }

}

pub fn run(cli: Cli) -> i32 {
    let json = cli.json;
    let mut ctx = Ctx { client: None, json, daemon_current: None };
    let res = match cli.cmd {
        Cmd::Run { no_menubar } | Cmd::Daemon(DaemonCmd::Run { no_menubar }) => return crate::daemon::run(no_menubar),
        Cmd::Daemon(DaemonCmd::Doctor) => return crate::doctor(),
        Cmd::Daemon(DaemonCmd::Selftest) => return crate::selftest(),
        Cmd::Daemon(DaemonCmd::Apptest) => return crate::apptest(),
        Cmd::Tui => return crate::tui::run(),
        Cmd::Ui { args } => return crate::launch_ui(&args),
        Cmd::Autostart(a) => return crate::autostart(a),
        Cmd::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "eqx", &mut std::io::stdout());
            return 0;
        }
        Cmd::Daemon(DaemonCmd::Start { no_menubar }) => {
            local(crate::daemon::start_background(no_menubar)).map(|started| {
                let label = if started { "daemon started" } else { "daemon already running" };
                if ctx.json { print_json(&json!({"ok": true, "started": started})) } else { println!("{label}") }
            })
        }
        Cmd::Daemon(DaemonCmd::Stop) => ctx
            .call(&Request::Quit)
            .and_then(|r| local(crate::daemon::wait_until_stopped()).map(|()| r))
            .map(|r| ctx.show(&r, |_| println!("daemon stopped"))),
        Cmd::Daemon(DaemonCmd::Restart { no_menubar }) => {
            local(crate::daemon::stop_and_wait()).and_then(|_| local(crate::daemon::start_background(no_menubar))).map(|_| {
                if ctx.json { print_json(&json!({"ok": true, "restarted": true})) } else { println!("daemon restarted") }
            })
        }
        Cmd::Daemon(DaemonCmd::Status) => status(&mut ctx),
        Cmd::Raw { request } => raw(&mut ctx, &request),
        Cmd::On => ctx.patch(json!({"bypass": false}), false, |_| println!("eqx on")).and_then(|_| off_here_note(&mut ctx)),
        Cmd::Off => ctx.patch(json!({"bypass": true}), false, |_| println!("eqx off")),
        Cmd::Toggle => ctx.settings().and_then(|s| {
            let on = s.bypass;
            ctx.patch(json!({"bypass": !on}), false, |_| println!("eqx {}", if on { "on" } else { "off" }))?;
            if on { off_here_note(&mut ctx) } else { Ok(()) }
        }),
        Cmd::Status => status(&mut ctx),
        Cmd::Hold { state } => {
            let on = state == Switch::On;
            ctx.call(&Request::Hold { on }).map(|r| ctx.show(&r, |_| println!("{}", if on { "holding: playing the original sound" } else { "hold off" })))
        }
        Cmd::Compare { action, target, kind, match_loudness, no_match } => compare(&mut ctx, action, &target, kind.into(), (match_loudness || no_match).then_some(match_loudness)),
        Cmd::Watch => watch(ctx.json),
        Cmd::Preset(c) => preset(&mut ctx, c),
        Cmd::Eq(c) => eq(&mut ctx, c),
        Cmd::Fx(c) => fx(&mut ctx, c),
        Cmd::Output(c) => output(&mut ctx, c),
        Cmd::Correction(c) => correction(&mut ctx, c),
        Cmd::Speaker(c) => speaker(&mut ctx, c),
        Cmd::Ir(c) => ir_cmd(&mut ctx, c),
        Cmd::Backup(c) => backup_cmd(&mut ctx, c),
        Cmd::App(c) => app(&mut ctx, c),
        Cmd::Au(c) => au(&mut ctx, c),
        Cmd::Volume { value } => volume(&mut ctx, &value),
        Cmd::Meter { lufs, reset } => meter(&mut ctx, lufs, reset),
        Cmd::PerApp(c) => per_app(&mut ctx, &c),
        Cmd::Calls { action } => calls(&mut ctx, action),
    };
    match res {
        Ok(()) => 0,
        Err(f) => {
            eprintln!("eqx: {}", f.message());
            f.code()
        }
    }
}

fn raw(ctx: &mut Ctx, request: &str) -> Res {
    let req: Request = serde_json::from_str(request).map_err(|e| Fail::Usage(format!("bad request json: {e}")))?;
    let r = ctx.exchange(&req, SLOW)?;
    print_json(&r);
    if r.ok { Ok(()) } else { Err(Fail::Rejected(r.error.unwrap_or_else(|| "request failed".into()))) }
}

fn correction_label(c: &Correction) -> String {
    format!("{} ({} filters, preamp {})", c.name, c.bands.len(), fmt_db(c.preamp_db))
}

fn print_correction(c: Option<&Correction>) {
    let Some(c) = c else {
        println!("correction  none");
        return;
    };
    let a = c.adjust;
    println!("correction  {}{}", correction_label(c), if c.enabled { "" } else { " (off)" });
    if !c.source.is_empty() {
        println!("source      {}", c.source);
    }
    println!("strength    {}%", a.strength);
    println!("bass        {}", fmt_db(a.bass_db));
    println!("tilt        {}", fmt_db(a.tilt_db));
    println!("keep bass   {}", if a.keep_bass { "on" } else { "off" });
    println!("preamp      {} effective", fmt_db(c.effective_preamp_db()));
}

fn adjust_request(a: &AdjustArgs) -> Res<Request> {
    let check = |v: Option<f64>, (lo, hi): (f64, f64), what: &str| match v {
        Some(x) if !(lo..=hi).contains(&x) => Err(Fail::Usage(format!("{what} must be between {lo} and {hi}"))),
        _ => Ok(v),
    };
    let d = CorrectionAdjust::default();
    let reset = |v: Option<f64>, def: f64| v.or(a.reset.then_some(def));
    Ok(Request::CorrectionAdjust {
        strength: reset(check(a.strength, STRENGTH_RANGE, "--strength")?, d.strength),
        bass_db: reset(check(a.bass, BASS_RANGE, "--bass")?, d.bass_db),
        tilt_db: reset(check(a.tilt, TILT_RANGE, "--tilt")?, d.tilt_db),
        keep_bass: a.keep_bass.map(|s| s == Switch::On).or(a.reset.then_some(d.keep_bass)),
    })
}

fn status(ctx: &mut Ctx) -> Res {
    let r = ctx.call(&Request::Status)?;
    if ctx.json {
        print_json(&r);
        return Ok(());
    }
    let st = r.status.unwrap_or_default();
    let s = ctx.settings()?;
    println!("eqx         {}", eqx_label(s.bypass, st.device_bypass));
    println!("engine      {}", engine_label(&st.engine));
    println!("eq preset   {}", or_dash(st.eq_preset.as_deref().unwrap_or(&st.active_preset)));
    println!("fx preset   {}", or_dash(st.fx_preset.as_deref().unwrap_or("")));
    println!("eq          {}{}", eq_type_label(&st, &s), if s.eq_bypass { " (bypassed)" } else { "" });
    if st.output_uid.is_empty() {
        println!("output      none (engine not running)");
    } else {
        println!("output      {} @ {} Hz", if st.output_name.is_empty() { &st.output_uid } else { &st.output_name }, st.sample_rate);
    }
    println!("correction  {}", s.active_correction().map(correction_label).unwrap_or_else(|| "none".into()));
    println!("preamp      {}{}", fmt_db(s.preamp_db), if s.auto_preamp { " (auto)" } else { "" });
    let fx: Vec<&str> = s.effects.iter().filter(|e| e.enabled()).map(|e| e.name()).collect();
    println!("effects     {}{}", if fx.is_empty() { "none".into() } else { fx.join(", ") }, if s.effects_bypass { " (bypassed)" } else { "" });
    println!("calls       {}", calls_label(st.calls_bypass, &st.calls));
    Ok(())
}

pub fn eqx_label(bypass: bool, device_bypass: bool) -> &'static str {
    match (device_bypass, bypass) {
        (true, _) => "off for this output (eqx output on)",
        (false, true) => "off",
        (false, false) => "on",
    }
}

pub fn engine_label(h: &EngineHealth) -> String {
    let state = match h.state {
        EngineState::Running => "running",
        EngineState::Starting => "starting",
        EngineState::Idle => "idle (no usable output)",
        EngineState::NoPermission => "no permission",
        EngineState::Error => "error",
    };
    match &h.message {
        Some(m) => format!("{state}: {m}"),
        None => state.to_string(),
    }
}

pub fn calls_label(bypass: bool, calls: &[CallApp]) -> String {
    if !bypass {
        return "processed (bypass off)".into();
    }
    if calls.is_empty() {
        return "unprocessed during calls (none now)".into();
    }
    let names: Vec<&str> = calls.iter().map(|c| c.name.as_str()).collect();
    format!("unprocessed during calls (in a call: {})", names.join(", "))
}

fn calls(ctx: &mut Ctx, action: CallsAction) -> Res {
    let bypass = match action {
        CallsAction::On => Some(true),
        CallsAction::Off => Some(false),
        CallsAction::Status => None,
    };
    let r = ctx.call(&Request::Calls { bypass })?;
    ctx.show(&r, |r| println!("calls  {}", calls_label(r.calls_bypass.unwrap_or(false), r.calls.as_deref().unwrap_or_default())));
    Ok(())
}

fn presets_of_kind(r: &Response, kind: PresetKind) -> Vec<String> {
    match kind {
        PresetKind::Eq => r.eq_presets.clone().or_else(|| r.presets.clone()).unwrap_or_default(),
        PresetKind::Fx => r.fx_presets.clone().unwrap_or_default(),
    }
}

fn kind_label(kind: PresetKind) -> &'static str {
    match kind {
        PresetKind::Eq => "eq",
        PresetKind::Fx => "fx",
    }
}

fn preset(ctx: &mut Ctx, c: PresetCmd) -> Res {
    match c {
        PresetCmd::List { kind } => {
            let r = ctx.call(&Request::ListPresets)?;
            if ctx.json {
                print_json(&r);
                return Ok(());
            }
            let st = ctx.call(&Request::Status).ok().and_then(|r| r.status).unwrap_or_default();
            let eq_active = st.eq_preset.as_deref().unwrap_or(&st.active_preset);
            let fx_active = st.fx_preset.as_deref().unwrap_or("");
            if kind != Some(PresetKindArg::Fx) {
                if kind.is_none() {
                    println!("eq:");
                }
                for p in presets_of_kind(&r, PresetKind::Eq) {
                    println!("{} {p}", if p == eq_active { "*" } else { " " });
                }
            }
            if kind != Some(PresetKindArg::Eq) {
                if kind.is_none() {
                    println!("fx:");
                }
                for p in presets_of_kind(&r, PresetKind::Fx) {
                    println!("{} {p}", if p == fx_active { "*" } else { " " });
                }
            }
            Ok(())
        }
        PresetCmd::Load { name, kind } => {
            let k: PresetKind = kind.into();
            let name = ctx.resolve_preset(&name.join(" "), k)?;
            let r = ctx.call(&Request::LoadPreset { name: name.clone(), kind: k })?;
            ctx.show(&r, |_| println!("loaded {name} ({})", kind_label(k)));
            Ok(())
        }
        PresetCmd::Save { name, kind } => {
            let k: PresetKind = kind.into();
            let name = name.join(" ");
            let r = ctx.call(&Request::SavePreset { name: name.clone(), kind: k })?;
            ctx.show(&r, |_| println!("saved {name} ({})", kind_label(k)));
            Ok(())
        }
        PresetCmd::Rm { name, kind } => {
            let k: PresetKind = kind.into();
            let name = ctx.resolve_preset(&name.join(" "), k)?;
            let r = ctx.call(&Request::DeletePreset { name: name.clone(), kind: k })?;
            ctx.show(&r, |_| println!("deleted {name} ({})", kind_label(k)));
            Ok(())
        }
        PresetCmd::Export { name, format, kind } => {
            match kind.into() {
                PresetKind::Fx => {
                    let fx = if name.is_empty() {
                        presets::FxPreset { effects: ctx.settings()?.effects }
                    } else {
                        local(presets::load_fx_preset(&name.join(" ")))?
                    };
                    println!("{}", local(presets::export_fx_json(&fx))?);
                }
                PresetKind::Eq => {
                    let s = if name.is_empty() { ctx.settings()? } else { local(presets::load_eq_preset(&name.join(" ")))?.to_settings() };
                    match format {
                        ExportFormat::Parametric => print!("{}", autoeq::export_parametric(&s)),
                        ExportFormat::Apo => print!("{}", apo::export_settings(&s)),
                    }
                }
            }
            Ok(())
        }
        PresetCmd::Import { file, name, force, kind } => {
            let k: PresetKind = kind.into();
            let raw_text = std::fs::read_to_string(&file).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            let name = match name {
                Some(n) => n,
                None => preset_name_from_file(&file).ok_or_else(|| Fail::Usage(format!("cannot derive a preset name from {}; pass --name", file.display())))?,
            };
            let (text, pre_warnings, summary) = match k {
                PresetKind::Eq => {
                    let cfg = local(apo::parse_with_base_dir(&raw_text, file.parent()))?;
                    let (s, mut w) = cfg.into_settings(&EqSettings::default());
                    let summary = format!("{} filters, preamp {}", s.bands.len(), fmt_db(s.preamp_db));
                    let has_include = raw_text.lines().any(|l| l.trim_start().to_ascii_lowercase().starts_with("include:"));
                    let send_text = if has_include { apo::export_settings(&s) } else { raw_text.clone() };
                    if !has_include { w.clear(); }
                    (send_text, w, summary)
                }
                PresetKind::Fx => {
                    let p: presets::FxPreset = serde_json::from_str(&raw_text).map_err(|e| Fail::Local(format!("invalid FX preset JSON: {e}")))?;
                    (raw_text, Vec::new(), format!("{} effects", p.effects.len()))
                }
            };
            let hint = |m: String| if m.ends_with("already exists") { format!("{m}; pass --force to replace it") } else { m };
            match ctx.call(&Request::ImportPreset { name: name.clone(), text: text.clone(), overwrite: force, kind: k }) {
                Ok(r) => ctx.show(&r, |r| {
                    print_warnings(&pre_warnings);
                    print_warnings(&r.warnings);
                    println!("saved preset {name:?}: {summary}");
                }),
                Err(Fail::Unreachable(_)) => {
                    let warnings = match k {
                        PresetKind::Eq => presets::import_apo_with_base(&name, &text, file.parent(), force).map_err(|e| Fail::Local(hint(e)))?.1,
                        PresetKind::Fx => {
                            presets::import_fx_json(&name, &text, force).map_err(|e| Fail::Local(hint(e)))?;
                            Vec::new()
                        }
                    };
                    print_warnings(&pre_warnings);
                    print_warnings(&warnings);
                    println!("saved preset {name:?}: {summary} (the daemon is not running)");
                }
                Err(Fail::Rejected(m)) => return Err(Fail::Rejected(hint(m))),
                Err(e) => return Err(e),
            }
            Ok(())
        }
    }
}

fn print_settings(s: &EqSettings) {
    println!("eqx         {}", if s.bypass { "off" } else { "on" });
    println!("preamp      {}{}", fmt_db(s.preamp_db), if s.auto_preamp { " (auto preamp on)" } else { "" });
    println!("balance     {:+.2}", s.balance);
    println!("limiter     {}", fmt_db(s.limiter_ceiling_db));
    println!("correction  {}", s.active_correction().map(correction_label).unwrap_or_else(|| "none".into()));
    let runs = s.graphic_gains(48_000.0);
    match (&runs, s.graphic_compensation) {
        (Some(_), _) => println!("graphic     compensated (filter gains at 48 kHz shown after each band)"),
        (None, true) => println!("graphic     compensation on, no standard 10, 15 or 31-band set"),
        (None, false) => {}
    }
    if s.bands.is_empty() {
        println!("bands       none");
    } else {
        println!("bands");
        for (i, b) in s.bands.iter().enumerate() {
            let run = runs.as_ref().map(|g| g[i]).filter(|g| *g != b.gain_db).map(|g| format!("  runs {g:+.2} dB")).unwrap_or_default();
            println!("  {:>2}  {:<10} {:>8.1} Hz  {:>+7.2} dB  Q {:.2}{}{run}", i + 1, format!("{:?}", b.kind), b.freq, b.gain_db, b.q, if b.enabled { "" } else { "  off" });
        }
    }
    let fx: Vec<String> = s.effects.iter().map(|e| format!("{} {}", e.name(), if e.enabled() { "on" } else { "off" })).collect();
    println!("effects     {}", if fx.is_empty() { "none".into() } else { fx.join(", ") });
}

fn eq(ctx: &mut Ctx, c: EqCmd) -> Res {
    match c {
        EqCmd::Get => {
            let r = ctx.call(&Request::Get)?;
            ctx.show_settings(&r);
            Ok(())
        }
        EqCmd::Set(EqSet { change, transient }) => {
            let mut patch = Map::new();
            if let Some(v) = change.preamp {
                patch.insert("preamp_db".into(), json!(v));
            }
            if let Some(v) = change.auto_preamp {
                patch.insert("auto_preamp".into(), json!(v == Switch::On));
            }
            if let Some(v) = change.graphic_compensation {
                patch.insert("graphic_compensation".into(), json!(v == Switch::On));
            }
            if let Some(v) = change.balance {
                patch.insert("balance".into(), json!(v));
            }
            if let Some(v) = change.limiter {
                patch.insert("limiter_ceiling_db".into(), json!(v));
            }
            let mut base_rev = None;
            if !change.bands.is_empty() {
                let r = ctx.call(&Request::Get)?;
                base_rev = r.rev;
                let mut bands = r.settings.unwrap_or_default().bands;
                for e in &change.bands {
                    local(apply_band_edit(&mut bands, e))?;
                }
                patch.insert("bands".into(), json!(bands));
            }
            let r = ctx.call(&Request::Set { settings: Value::Object(patch), transient, base_rev })?;
            ctx.show_settings(&r);
            Ok(())
        }
        EqCmd::Patch { settings, transient } => {
            let v: Value = serde_json::from_str(&settings).map_err(|e| Fail::Usage(format!("bad settings json: {e}")))?;
            if !v.is_object() {
                return Err(Fail::Usage("bad settings json: expected an object".into()));
            }
            let r = ctx.call(&Request::Set { settings: v, transient, base_rev: None })?;
            ctx.show_settings(&r);
            Ok(())
        }
        EqCmd::Reset { scope } => {
            let scope = match scope {
                ScopeArg::Eq => ResetScope::Eq,
                ScopeArg::Effects => ResetScope::Effects,
                ScopeArg::All => ResetScope::All,
            };
            let r = ctx.call(&Request::Reset { scope })?;
            ctx.show_settings(&r);
            Ok(())
        }
        EqCmd::Type { eq_type, copy_to_parametric } => {
            let req = match (eq_type, copy_to_parametric) {
                (Some(t), _) => Request::SetEqType { eq_type: t.into() },
                (None, true) => Request::CopyToParametric,
                (None, false) => {
                    let r = ctx.call(&Request::Status)?;
                    let st = r.status.clone().unwrap_or_default();
                    let label = if st.proto > 0 {
                        st.eq_type.label()
                    } else {
                        let s = ctx.settings()?;
                        eq_type_label(&st, &s)
                    };
                    ctx.show(&r, |_| println!("{label}"));
                    return Ok(());
                }
            };
            let r = ctx.call(&req)?;
            ctx.show_settings(&r);
            Ok(())
        }
        EqCmd::ExportIr { file, with_correction, rate, frames } => {
            let s = ctx.settings()?;
            let samples = eqx_dsp::convolver::render_eq_ir(&s, with_correction, rate as f64, frames);
            let bytes = eqx_dsp::convolver::encode_wav_f32(&samples, rate);
            std::fs::write(&file, bytes).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            println!("exported {} FIR frames at {rate} Hz to {}", samples.len(), file.display());
            Ok(())
        }
        EqCmd::Response { hz } => {
            let s = ctx.settings()?;
            let sr = ctx.call(&Request::Status)?.status.map(|s| s.sample_rate).filter(|r| *r > 0.0).unwrap_or(48_000.0);
            if let Some(f) = hz.iter().find(|f| **f >= sr / 2.0) {
                return Err(Fail::Local(format!("{f} Hz is above Nyquist at {sr} Hz")));
            }
            let pts: Vec<(f64, f64)> = hz.iter().map(|f| (*f, response_db(&s, *f, sr))).collect();
            if ctx.json {
                print_json(&pts.iter().map(|(f, d)| json!({"hz": f, "db": d})).collect::<Vec<_>>());
            } else if pts.len() == 1 {
                println!("{:.2}", pts[0].1);
            } else {
                for (f, d) in pts {
                    println!("{f:>8.1} Hz  {d:+.2} dB");
                }
            }
            Ok(())
        }
    }
}

fn compare(ctx: &mut Ctx, action: CompareAction, target: &[String], kind: PresetKind, match_loudness: Option<bool>) -> Res {
    let slot = match (action, target) {
        (CompareAction::Copy, [t]) => Some(match t.to_ascii_lowercase().as_str() {
            "a" => Slot::A,
            "b" => Slot::B,
            _ => return Err(Fail::Usage("compare copy needs a slot: a or b".into())),
        }),
        (CompareAction::Copy, _) => return Err(Fail::Usage("compare copy needs a slot: a or b".into())),
        (CompareAction::With, []) => return Err(Fail::Usage("compare with needs a preset name".into())),
        (CompareAction::With, _) => None,
        (_, []) => None,
        _ => return Err(Fail::Usage("only `compare copy` and `compare with` take an argument".into())),
    };
    let req = match action {
        CompareAction::Copy => Request::CompareStore { slot: slot.unwrap_or(Slot::A) },
        CompareAction::With => {
            let name = ctx.resolve_preset(&target.join(" "), kind)?;
            match kind {
                PresetKind::Eq => Request::CompareWith { eq: Some(name), fx: None },
                PresetKind::Fx => Request::CompareWith { eq: None, fx: Some(name) },
            }
        }
        CompareAction::A => Request::Compare { slot: Some(Slot::A), match_loudness },
        CompareAction::B => Request::Compare { slot: Some(Slot::B), match_loudness },
        CompareAction::Off => Request::Compare { slot: None, match_loudness },
    };
    let r = ctx.call(&req)?;
    ctx.show(&r, |_| match action {
        CompareAction::Copy => println!("copied the current sound to slot {}", slot_name(slot.unwrap_or(Slot::A))),
        CompareAction::With => println!("playing {} in the other slot", target.join(" ")),
        CompareAction::Off => println!("compare off"),
        _ => println!("playing slot {}", if action == CompareAction::A { "A" } else { "B" }),
    });
    Ok(())
}

fn slot_name(s: Slot) -> &'static str {
    match s {
        Slot::A => "A",
        Slot::B => "B",
    }
}

fn describe_event(ev: &StateEvent) -> String {
    let s = &ev.settings;
    let mut parts = vec![
        format!("rev {}", ev.rev),
        format!("eq_preset {}", or_dash(ev.eq_preset.as_deref().unwrap_or(&ev.active_preset))),
        format!("fx_preset {}", or_dash(ev.fx_preset.as_deref().unwrap_or(""))),
        format!("eq {}", if s.bypass { "off" } else { "on" }),
        format!("preamp {}{}", fmt_db(s.preamp_db), if s.auto_preamp { " (auto)" } else { "" }),
        format!("{} {} bands", if ev.proto > 0 { ev.eq_type.label() } else { "eq" }, s.bands.len()),
    ];
    let fx: Vec<&str> = s.effects.iter().filter(|e| e.enabled()).map(|e| e.name()).collect();
    parts.push(format!("fx {}", if fx.is_empty() { "none".into() } else { fx.join(",") }));
    if ev.hold {
        parts.push("hold".into());
    }
    if let Some(c) = ev.compare {
        parts.push(format!("compare {}{}", slot_name(c), if ev.match_loudness { " (level-matched)" } else { "" }));
    }
    if let Some(l) = &ev.live
        && !ev.hold
        && l.preamp_db != s.preamp_db
    {
        parts.push(format!("playing preamp {}", fmt_db(l.preamp_db)));
    }
    let sections = [("presets", ev.presets.is_some()), ("corrections", ev.corrections.is_some()), ("device profiles", ev.device_profiles.is_some()), ("app volumes", ev.app_volumes.is_some())];
    let changed: Vec<&str> = sections.iter().filter(|(_, c)| *c).map(|(n, _)| *n).collect();
    if !changed.is_empty() {
        parts.push(format!("updated: {}", changed.join(", ")));
    }
    parts.join("  ")
}

fn watch(json: bool) -> Res {
    use std::io::BufRead;
    let mut reader = Client::subscribe_events(&socket_path()).map_err(Fail::Unreachable)?;
    let mut line = String::new();
    loop {
        match reader.read_line(&mut line) {
            Ok(0) => return Err(Fail::Unreachable("daemon closed the connection".into())),
            Ok(_) => {
                if let Ok(ev) = serde_json::from_str::<StateEvent>(&line)
                    && ev.event == "state"
                {
                    if json {
                        println!("{}", line.trim_end());
                    } else {
                        println!("{}", describe_event(&ev));
                    }
                }
                line.clear();
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return Err(Fail::Unreachable(e.to_string())),
        }
    }
}

fn fx(ctx: &mut Ctx, c: FxCmd) -> Res {
    let r = ctx.call(&Request::Get)?;
    let mut effects = r.settings.clone().unwrap_or_default().effects;
    let (kind, on) = match c {
        FxCmd::List => {
            ctx.show(&r, |_| {
                for e in &effects {
                    println!("{:<14} {}", e.name(), if e.enabled() { "on" } else { "off" });
                }
                let missing: Vec<&str> = EffectSpec::KINDS.iter().copied().filter(|k| !effects.iter().any(|e| e.name() == *k)).collect();
                if !missing.is_empty() {
                    println!("available: {}", missing.join(", "));
                }
            });
            return Ok(());
        }
        FxCmd::On { kind } => (kind, true),
        FxCmd::Off { kind } => (kind, false),
    };
    let names: Vec<String> = effects.iter().map(|e| e.name().to_string()).collect();
    let label = match find_one(&names, &kind, "effect", |n| vec![n.clone()], Clone::clone) {
        Ok(n) => {
            let i = names.iter().position(|x| x == n).unwrap_or(0);
            effects[i].set_enabled(on);
            n.clone()
        }
        Err(_) if on && !names.iter().any(|n| n.to_lowercase().contains(&kind.to_lowercase())) => {
            let k = local(find_one(&EffectSpec::KINDS, &kind, "effect", |k| vec![k.to_string()], |k| k.to_string()))?;
            let mut spec = EffectSpec::default_for(k).ok_or_else(|| Fail::Local(format!("unknown effect {k}")))?;
            spec.set_enabled(true);
            effects.push(spec);
            k.to_string()
        }
        Err(e) => return Err(Fail::Local(e)),
    };
    ctx.patch(json!({"effects": effects}), false, |_| println!("{label} {}", if on { "on" } else { "off" }))
}

fn output(ctx: &mut Ctx, c: OutputCmd) -> Res {
    match c {
        OutputCmd::List => {
            let r = ctx.call(&Request::ListOutputs)?;
            ctx.show(&r, |r| {
                for o in r.outputs.iter().flatten() {
                    println!("{} {}  ({})", if o.is_default { "*" } else { " " }, o.name, o.uid);
                }
            });
            Ok(())
        }
        OutputCmd::Use { name } => {
            let outs = ctx.outputs()?;
            let o = local(find_one(&outs, &name.join(" "), "output", |o| vec![o.name.clone(), o.uid.clone()], |o| o.name.clone()))?.clone();
            let r = ctx.call(&Request::SetOutput { uid: o.uid.clone() })?;
            ctx.show(&r, |_| println!("output: {}", o.name));
            Ok(())
        }
        OutputCmd::Bind { preset, output, kind } => {
            let k: PresetKind = kind.into();
            let (uid, name) = ctx.resolve_output(output.as_deref())?;
            let preset = ctx.resolve_preset(&preset.join(" "), k)?;
            let r = ctx.call(&Request::SetDeviceProfile { uid, preset: Some(preset.clone()), kind: k })?;
            ctx.show(&r, |_| println!("{name} loads {preset} ({})", kind_label(k)));
            Ok(())
        }
        OutputCmd::Unbind { output, kind } => {
            let k: PresetKind = kind.into();
            let (uid, name) = ctx.resolve_output(output.as_deref())?;
            let r = ctx.call(&Request::SetDeviceProfile { uid, preset: None, kind: k })?;
            ctx.show(&r, |_| println!("{name} no longer loads an {} preset", kind_label(k)));
            Ok(())
        }
        OutputCmd::Profiles => {
            let r = ctx.call(&Request::ListDeviceProfiles)?;
            if ctx.json {
                print_json(&r);
                return Ok(());
            }
            let outs = ctx.outputs().unwrap_or_default();
            let name_of = |uid: &str| outs.iter().find(|o| o.uid == uid).map(|o| o.name.clone()).unwrap_or_else(|| uid.to_string());
            let profiles = r.device_profiles.unwrap_or_default();
            let fx_profiles = r.device_fx_profiles.unwrap_or_default();
            if profiles.is_empty() && fx_profiles.is_empty() {
                println!("no output has a preset bound");
            }
            for (uid, p) in &profiles {
                println!("{} (eq): {p}", name_of(uid));
            }
            for (uid, p) in &fx_profiles {
                println!("{} (fx): {p}", name_of(uid));
            }
            for uid in r.device_off.unwrap_or_default() {
                println!("{}: eqx off", name_of(&uid));
            }
            println!("fallback eq: {}", r.fallback_preset.as_deref().unwrap_or("none"));
            println!("fallback fx: {}", r.fallback_fx_preset.as_deref().unwrap_or("none"));
            Ok(())
        }
        OutputCmd::Off { output } => output_off(ctx, output, true),
        OutputCmd::On { output } => output_off(ctx, output, false),
        OutputCmd::Fallback { preset, kind } => {
            let k: PresetKind = kind.into();
            let words = preset.join(" ");
            let preset = if words.eq_ignore_ascii_case("none") {
                None
            } else {
                Some(ctx.resolve_preset(&words, k)?)
            };
            let r = ctx.call(&Request::SetFallbackPreset { preset: preset.clone(), kind: k })?;
            ctx.show(&r, |_| match &preset {
                Some(p) => println!("outputs without a bound {} preset load {p}", kind_label(k)),
                None => println!("no fallback {} preset", kind_label(k)),
            });
            Ok(())
        }
    }
}

fn off_here_note(ctx: &mut Ctx) -> Res {
    if !ctx.json && ctx.call(&Request::Status).ok().and_then(|r| r.status).is_some_and(|s| s.device_bypass) {
        println!("this output stays unprocessed (eqx output on)");
    }
    Ok(())
}

fn output_off(ctx: &mut Ctx, output: Option<String>, off: bool) -> Res {
    let (uid, name) = ctx.resolve_output(output.as_deref())?;
    let r = ctx.call(&Request::SetDeviceOff { uid, off })?;
    ctx.show(&r, |_| println!("{}", if off { format!("eqx is off for {name}") } else { format!("eqx processes {name}") }));
    Ok(())
}

fn correction(ctx: &mut Ctx, c: CorrectionCmd) -> Res {
    match c {
        CorrectionCmd::Search { query, refresh, speaker: true } => speaker(ctx, SpeakerCmd::Search { query, refresh }),
        CorrectionCmd::Apply { args, speaker: true } => speaker(ctx, SpeakerCmd::Apply { args }),
        CorrectionCmd::Save { args, preset, speaker: true } => speaker(ctx, SpeakerCmd::Save { args, preset }),
        CorrectionCmd::List => {
            let r = ctx.call(&Request::ListCorrections)?;
            if ctx.json {
                print_json(&r);
                return Ok(());
            }
            let outs = ctx.outputs().unwrap_or_default();
            let current = ctx.call(&Request::Status).ok().and_then(|r| r.status).map(|s| s.output_uid).unwrap_or_default();
            let per_output = r.corrections.unwrap_or_default();
            println!("per output:");
            if per_output.is_empty() {
                println!("  none");
            }
            for (uid, c) in &per_output {
                let name = outs.iter().find(|o| o.uid == *uid).map(|o| o.name.as_str()).unwrap_or(uid);
                println!("{} {name}: {}{}", if *uid == current { "*" } else { " " }, correction_label(c), if c.enabled { "" } else { " (off)" });
            }
            println!("saved:");
            for name in r.library.unwrap_or_default().keys() {
                println!("  {name}");
            }
            Ok(())
        }
        CorrectionCmd::Show { output } => {
            let (uid, _) = ctx.resolve_output(output.as_deref())?;
            let c = ctx.call(&Request::ListCorrections)?.corrections.unwrap_or_default().remove(&uid);
            if ctx.json {
                print_json(&c);
            } else {
                print_correction(c.as_ref());
            }
            Ok(())
        }
        CorrectionCmd::Adjust(a) => {
            let req = adjust_request(&a)?;
            let r = ctx.call(&req)?;
            ctx.show(&r, |r| print_correction(r.settings.as_ref().and_then(|s| s.correction.as_ref())));
            Ok(())
        }
        CorrectionCmd::Use { name } => {
            let lib = ctx.library()?;
            let c = local(find_one(&lib, &name.join(" "), "saved correction", |c| vec![c.name.clone()], |c| c.name.clone()))?.clone();
            let label = correction_label(&c);
            let r = ctx.call(&Request::SetCorrection { correction: Some(Correction { enabled: true, ..c }) })?;
            ctx.show(&r, |_| println!("correction: {label}"));
            Ok(())
        }
        CorrectionCmd::Off => {
            let r = ctx.call(&Request::SetCorrection { correction: None })?;
            ctx.show(&r, |_| println!("removed the correction from the current output"));
            Ok(())
        }
        CorrectionCmd::Search { query, refresh, .. } => {
            let hits = ctx.autoeq_hits(&query.join(" "), refresh)?;
            if ctx.json { print_json(&hits); } else {
                for (i, h) in hits.iter().take(15).enumerate() { println!("{:>2}. {}  (by {})", i + 1, h.name, h.source); }
                if hits.len() > 15 { println!("... {} more; narrow the search", hits.len() - 15); }
            }
            Ok(())
        }
        CorrectionCmd::Apply { args, .. } => {
            let (query, n) = split_query_and_index(args)?;
            let hits = ctx.autoeq_hits(&query, false)?;
            let hit = pick(&hits, n)?.clone();
            let r = ctx.call_t(&Request::AutoEqApply { path: hit.path.clone(), name: hit.name.clone(), source: hit.source.clone() }, SLOW)?;
            let label = r.settings.as_ref().and_then(|s| s.correction.as_ref()).map(correction_label).unwrap_or_else(|| hit.name.clone());
            ctx.show(&r, |_| println!("correction: {label} (by {})", hit.source));
            Ok(())
        }
        CorrectionCmd::DownloadIr { args, linear, rate, apply } => {
            let (query, n) = split_query_and_index(args)?;
            let hits = ctx.autoeq_hits(&query, false)?;
            let hit = pick(&hits, n)?.clone();
            let r = ctx.call_t(&Request::AutoEqDownloadIr {
                path: hit.path.clone(),
                name: hit.name.clone(),
                linear_phase: linear,
                sample_rate: Some(rate),
                apply,
            }, SLOW)?;
            let ir_name = r.ir_name.clone().unwrap_or_else(|| hit.name.clone());
            ctx.show(&r, |_| {
                println!("downloaded IR {ir_name:?}{}", if apply { " and applied to Convolver" } else { "" });
            });
            Ok(())
        }
        CorrectionCmd::Import { file, name } => {
            let raw_text = std::fs::read_to_string(&file).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            let name = match name {
                Some(n) => n,
                None => preset_name_from_file(&file).ok_or_else(|| Fail::Usage(format!("cannot derive a preset name from {}; pass --name", file.display())))?,
            };
            let has_include = raw_text.lines().any(|l| l.trim_start().to_ascii_lowercase().starts_with("include:"));
            let (text, pre_warnings) = if has_include {
                let cfg = local(apo::parse_with_base_dir(&raw_text, file.parent()))?;
                let (c, w) = cfg.into_correction(name.clone());
                (apo::export_correction(&c), w)
            } else {
                (raw_text, Vec::new())
            };
            let r = ctx.call(&Request::ImportCorrection { name: name.clone(), text })?;
            let label = r.settings.as_ref().and_then(|s| s.correction.as_ref()).map(correction_label).unwrap_or(name);
            ctx.show(&r, |r| {
                print_warnings(&pre_warnings);
                print_warnings(&r.warnings);
                println!("correction: {label}");
            });
            Ok(())
        }
        CorrectionCmd::Save { args, preset, .. } => {
            let (query, n) = split_query_and_index(args)?;
            let entries = local(autoeq::fetch_index_cached())?;
            let hits = autoeq::search(&entries, &query);
            if hits.is_empty() { return Err(Fail::Local(format!("no AutoEq profile matches {query:?}"))); }
            let entry = *pick(&hits, n)?;
            let (pre, bands) = local(autoeq::fetch_entry(entry))?;
            let name = preset.unwrap_or_else(|| entry.name.clone());
            let count = bands.len();
            let eq_type = crate::eqmodel::classify(&bands).unwrap_or(EqType::Parametric);
            local(presets::save_eq_preset(&name, &presets::EqPreset { eq_type, bands, preamp_db: pre, auto_preamp: false }))?;
            println!("saved preset {name:?} from {} (by {}): {count} filters, preamp {}", entry.name, entry.source, fmt_db(pre));
            Ok(())
        }
        CorrectionCmd::Export { output } => {
            let (uid, _) = ctx.resolve_output(output.as_deref())?;
            let mut per_output = ctx.call(&Request::ListCorrections)?.corrections.unwrap_or_default();
            let c = per_output.remove(&uid).ok_or_else(|| Fail::Local("this output has no correction".into()))?;
            print!("{}", apo::export_correction(&c));
            Ok(())
        }
        CorrectionCmd::ExportIr { file, output, rate, frames } => {
            let (uid, _) = ctx.resolve_output(output.as_deref())?;
            let mut per_output = ctx.call(&Request::ListCorrections)?.corrections.unwrap_or_default();
            let mut c = per_output.remove(&uid).ok_or_else(|| Fail::Local("this output has no correction".into()))?;
            c.enabled = true;
            let s = EqSettings { correction: Some(c), ..Default::default() };
            let samples = eqx_dsp::convolver::render_eq_ir(&s, true, rate as f64, frames);
            let bytes = eqx_dsp::convolver::encode_wav_f32(&samples, rate);
            std::fs::write(&file, bytes).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            println!("exported {} FIR frames at {rate} Hz to {}", samples.len(), file.display());
            Ok(())
        }
        CorrectionCmd::Forget { name } => {
            let lib = ctx.library()?;
            let c = local(find_one(&lib, &name.join(" "), "saved correction", |c| vec![c.name.clone()], |c| c.name.clone()))?.name.clone();
            let r = ctx.call(&Request::ForgetCorrection { name: c.clone() })?;
            ctx.show(&r, |_| println!("forgot {c}"));
            Ok(())
        }
    }
}

fn speaker(ctx: &mut Ctx, c: SpeakerCmd) -> Res {
    match c {
        SpeakerCmd::Search { query, refresh } => {
            let hits = ctx.speaker_hits(&query.join(" "), refresh)?;
            if ctx.json {
                print_json(&hits);
            } else {
                for (i, h) in hits.iter().take(15).enumerate() {
                    println!("{:>2}. {}  ({})", i + 1, h.name, h.source);
                }
                if hits.len() > 15 {
                    println!("... {} more; narrow the search", hits.len() - 15);
                }
            }
            Ok(())
        }
        SpeakerCmd::Apply { args } => {
            let (query, n) = split_query_and_index(args)?;
            let hits = ctx.speaker_hits(&query, false)?;
            let hit = pick(&hits, n)?.clone();
            let r = ctx.call_t(&Request::OnlineApply {
                source: "spinorama".into(),
                path: hit.path.clone(),
                name: hit.name.clone(),
                kind: "correction".into(),
            }, SLOW)?;
            let label = r.settings.as_ref().and_then(|s| s.correction.as_ref()).map(correction_label).unwrap_or_else(|| hit.name.clone());
            ctx.show(&r, |_| println!("correction: {label} (Spinorama)"));
            Ok(())
        }
        SpeakerCmd::Save { args, preset } => {
            let (query, n) = split_query_and_index(args)?;
            let hits = ctx.speaker_hits(&query, false)?;
            let hit = pick(&hits, n)?.clone();
            let target = if hit.path.is_empty() { hit.name.clone() } else { hit.path.clone() };
            let (pre, bands) = local(spinorama::fetch_eq(&target))?;
            let name = preset.unwrap_or_else(|| hit.name.clone());
            let count = bands.len();
            let eq_type = crate::eqmodel::classify(&bands).unwrap_or(EqType::Parametric);
            local(presets::save_eq_preset(&name, &presets::EqPreset { eq_type, bands, preamp_db: pre, auto_preamp: false }))?;
            println!("saved preset {name:?} from {} (Spinorama): {count} filters, preamp {}", hit.name, fmt_db(pre));
            Ok(())
        }
    }
}

fn ir_cmd(ctx: &mut Ctx, c: IrCmd) -> Res {
    match c {
        IrCmd::List => {
            let irs = match ctx.call(&Request::ListIrs) {
                Ok(r) => r.irs.unwrap_or_default(),
                Err(Fail::Unreachable(_)) => presets::list_irs(),
                Err(e) => return Err(e),
            };
            if ctx.json {
                print_json(&irs);
            } else if irs.is_empty() {
                println!("no impulse responses in {}", presets::irs_dir().display());
            } else {
                for ir in irs {
                    println!("{ir}");
                }
            }
            Ok(())
        }
        IrCmd::Import { file, name, force } => {
            let abs = std::fs::canonicalize(&file).unwrap_or_else(|_| file.clone());
            match ctx.call(&Request::ImportIr { path: abs.to_string_lossy().into_owned(), name: name.clone(), overwrite: force }) {
                Ok(r) => {
                    ctx.show(&r, |r| {
                        println!("imported IR {:?}", r.ir_name.as_deref().unwrap_or(""));
                    });
                    Ok(())
                }
                Err(Fail::Unreachable(_)) => {
                    let stored = local(presets::import_ir(&abs, name.as_deref(), force))?;
                    println!("imported IR {stored:?} (the daemon is not running)");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        IrCmd::Rm { name } => match ctx.call(&Request::DeleteIr { name: name.clone() }) {
            Ok(r) => {
                ctx.show(&r, |_| println!("removed IR {name:?}"));
                Ok(())
            }
            Err(Fail::Unreachable(_)) => {
                local(presets::delete_ir(&name))?;
                println!("removed IR {name:?} (the daemon is not running)");
                Ok(())
            }
            Err(e) => Err(e),
        },
    }
}

fn backup_cmd(ctx: &mut Ctx, c: BackupCmd) -> Res {
    match c {
        BackupCmd::Export { file, with_irs } => {
            let json = match ctx.call(&Request::ExportBackup { include_irs: with_irs }) {
                Ok(r) => r.exported_text.unwrap_or_default(),
                Err(Fail::Unreachable(_)) => local(backup::export_backup(with_irs))?,
                Err(e) => return Err(e),
            };
            std::fs::write(&file, &json).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            println!("exported backup to {}", file.display());
            Ok(())
        }
        BackupCmd::Import { file, force } => {
            let data = std::fs::read_to_string(&file).map_err(|e| Fail::Local(format!("{}: {e}", file.display())))?;
            match ctx.call(&Request::ImportBackup { data: data.clone(), overwrite: force }) {
                Ok(r) => {
                    ctx.show(&r, |r| {
                        println!("{}", r.backup_summary.as_deref().unwrap_or("backup imported"));
                    });
                    Ok(())
                }
                Err(Fail::Unreachable(_)) => {
                    let sum = local(backup::import_backup(&data, force))?;
                    println!("{sum} (the daemon is not running)");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
    }
}

fn print_warnings(warnings: &[String]) {
    for w in warnings {
        eprintln!("warning: {w}");
    }
}

fn preset_name_from_file(file: &std::path::Path) -> Option<String> {
    let stem = file.file_stem()?.to_string_lossy();
    let stem = stem.trim_end_matches(" ParametricEQ").trim_end_matches(" GraphicEQ");
    let cleaned: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { ' ' }).collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name.truncate(64);
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

fn split_query_and_index(mut args: Vec<String>) -> Res<(String, Option<u32>)> {
    let n = if args.len() > 1
        && let Some(Ok(n)) = args.last().map(|a| a.parse::<u32>())
    {
        if n == 0 {
            return Err(Fail::Usage("match number must be >= 1".into()));
        }
        args.pop();
        Some(n)
    } else {
        None
    };
    Ok((args.join(" "), n))
}

fn pick<T>(hits: &[T], n: Option<u32>) -> Res<&T> {
    let n = n.unwrap_or(1) as usize;
    hits.get(n.saturating_sub(1)).ok_or_else(|| Fail::Local(format!("only {} matches", hits.len())))
}

fn app(ctx: &mut Ctx, c: AppCmd) -> Res {
    match c {
        AppCmd::List => {
            let r = ctx.call(&Request::ListApps)?;
            ctx.show(&r, |r| {
                for a in r.apps.iter().flatten() {
                    let name = if a.display_name.is_empty() { &a.key } else { &a.display_name };
                    println!("{:<24} {:>4.0}%  {}{}", name, a.gain * 100.0, a.key, if a.running { "" } else { "  (not playing)" });
                }
            });
            Ok(())
        }
        AppCmd::Vol { app, volume } => {
            let (key, name) = ctx.resolve_app(&app, app.contains('.'))?;
            let r = ctx.call(&Request::SetAppVolume { key, gain: volume })?;
            ctx.show(&r, |_| println!("{name}: {:.0}%", volume * 100.0));
            Ok(())
        }
        AppCmd::Reset { app } => {
            let (key, name) = ctx.resolve_app(&app, true)?;
            let r = ctx.call(&Request::ClearApp { key })?;
            ctx.show(&r, |_| println!("{name}: volume reset"));
            Ok(())
        }
    }
}

fn au(ctx: &mut Ctx, c: AuCmd) -> Res {
    match c {
        AuCmd::List => {
            let r = ctx.call(&Request::ListAudioUnits)?;
            ctx.show(&r, |r| {
                for u in r.audio_units.iter().flatten() {
                    println!("{:<32} {} {}", u.name, u.subtype, u.manufacturer);
                }
            });
            Ok(())
        }
        AuCmd::Add { subtype, manufacturer } => {
            let r = ctx.call(&Request::AddAudioUnit { subtype: subtype.clone(), manufacturer: manufacturer.clone() })?;
            ctx.show(&r, |_| println!("added {subtype}/{manufacturer}"));
            Ok(())
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum AppSoundCmd {
    /// List per-app sounds
    List,
    /// Add or update an app's sound
    Add {
        /// Bundle ID (e.g. com.spotify.client) or process key
        bundle_id: String,
        /// EQ preset to load
        #[arg(long)]
        eq: Option<String>,
        /// Effect preset to load
        #[arg(long)]
        fx: Option<String>,
        /// Trigger mode: playing or frontmost
        #[arg(long, value_enum, default_value = "playing")]
        trigger: TriggerArg,
    },
    /// Remove an app's sound
    Rm { bundle_id: String },
}

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub enum TriggerArg {
    Playing,
    Frontmost,
}

fn volume(ctx: &mut Ctx, value: &Option<String>) -> Result<(), Fail> {
    let Some(raw) = value.as_deref() else {
        let r = ctx.call(&Request::Status)?;
        ctx.show(&r, |r| {
            if let Some(s) = &r.status {
                let hw = if s.hw_volume { "hw" } else { "sw-only" };
                println!("{:.1} dB ({hw})", s.master_volume_db);
            }
        });
        return Ok(());
    };
    let req = match raw.trim().to_ascii_lowercase().as_str() {
        "up" => Request::SetMasterVolume { db: None, delta_db: Some(2.0) },
        "down" => Request::SetMasterVolume { db: None, delta_db: Some(-2.0) },
        "reset" | "0" => Request::SetMasterVolume { db: Some(0.0), delta_db: None },
        "mute" => Request::SetMasterVolume { db: Some(-60.0), delta_db: None },
        s if s.starts_with('+') => {
            let v: f64 = s.parse().map_err(|_| Fail::Usage(format!("invalid volume '{raw}'")))?;
            Request::SetMasterVolume { db: None, delta_db: Some(v) }
        }
        s => {
            let v: f64 = s.parse().map_err(|_| Fail::Usage(format!("invalid volume '{raw}'")))?;
            Request::SetMasterVolume { db: Some(v), delta_db: None }
        }
    };
    let r = ctx.call(&req)?;
    if r.ok {
        let st = ctx.call(&Request::Status)?;
        ctx.show(&st, |r| {
            if let Some(s) = &r.status {
                println!("{:.1} dB", s.master_volume_db);
            }
        });
    } else {
        ctx.show(&r, |_| {});
    }
    Ok(())
}

fn meter(ctx: &mut Ctx, _lufs: bool, reset: bool) -> Result<(), Fail> {
    if reset {
        let r = ctx.call(&Request::ResetLoudness)?;
        ctx.show(&r, |_| println!("loudness reset"));
        return Ok(());
    }
    let r = ctx.call(&Request::Status)?;
    ctx.show(&r, |r| {
        if let Some(s) = &r.status {
            if let Some(l) = &s.loudness {
                println!(
                    "M: {:.1} LUFS  S: {:.1} LUFS  I: {:.1} LUFS  TP: {:.1} / {:.1} dBTP",
                    l.momentary_lufs, l.short_term_lufs, l.integrated_lufs, l.true_peak_l_dbtp, l.true_peak_r_dbtp
                );
            } else {
                println!("M: -- LUFS  S: -- LUFS  I: -- LUFS  TP: -- / -- dBTP (audio idle)");
            }
        }
    });
    Ok(())
}

fn per_app(ctx: &mut Ctx, cmd: &AppSoundCmd) -> Result<(), Fail> {
    match cmd {
        AppSoundCmd::List => {
            let r = ctx.call(&Request::ListAppSounds)?;
            ctx.show(&r, |r| {
                let list = r.app_sounds.as_deref().unwrap_or(&[]);
                if list.is_empty() {
                    println!("no per-app sound set");
                } else {
                    for sound in list {
                        let trig = match sound.trigger {
                            AppSoundTrigger::Playing => "playing",
                            AppSoundTrigger::Frontmost => "frontmost",
                        };
                        println!(
                            "{}\t{}\teq={}\tfx={}",
                            sound.bundle_id,
                            trig,
                            sound.preset.as_deref().unwrap_or("-"),
                            sound.fx_preset.as_deref().unwrap_or("-")
                        );
                    }
                }
            });
            Ok(())
        }
        AppSoundCmd::Add { bundle_id, eq, fx, trigger } => {
            let sound = AppSound {
                bundle_id: bundle_id.clone(),
                preset: eq.clone(),
                fx_preset: fx.clone(),
                trigger: match trigger {
                    TriggerArg::Playing => AppSoundTrigger::Playing,
                    TriggerArg::Frontmost => AppSoundTrigger::Frontmost,
                },
            };
            let r = ctx.call(&Request::AddAppSound { sound })?;
            ctx.show(&r, |_| println!("per-app sound saved for {bundle_id}"));
            Ok(())
        }
        AppSoundCmd::Rm { bundle_id } => {
            let r = ctx.call(&Request::RemoveAppSound { bundle_id: bundle_id.clone() })?;
            ctx.show(&r, |_| println!("per-app sound removed for {bundle_id}"));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        let argv: Vec<String> = std::iter::once("eqx").chain(args.iter().copied()).map(String::from).collect();
        Cli::try_parse_from(argv)
    }

    fn cmd(args: &[&str]) -> Cmd {
        parse(args).unwrap_or_else(|e| panic!("{args:?}: {e}")).cmd
    }

    #[test]
    fn cli_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn top_level_commands() {
        assert!(matches!(cmd(&["on"]), Cmd::On));
        assert!(matches!(cmd(&["toggle"]), Cmd::Toggle));
        assert!(parse(&["status", "--json"]).unwrap().json);
        assert!(matches!(cmd(&["completions", "fish"]), Cmd::Completions { shell: clap_complete::Shell::Fish }));
        assert!(matches!(cmd(&["raw", r#"{"cmd":"status"}"#]), Cmd::Raw { .. }));
        assert!(matches!(cmd(&["autostart", "on"]), Cmd::Autostart(AutostartCmd::On { app: None })));
        assert!(parse(&["bogus"]).is_err());
    }

    #[test]
    fn output_off_on_and_fallback_parse() {
        assert!(matches!(cmd(&["output", "off"]), Cmd::Output(OutputCmd::Off { output: None })));
        match cmd(&["output", "on", "--output", "LG TV"]) {
            Cmd::Output(OutputCmd::On { output }) => assert_eq!(output.as_deref(), Some("LG TV")),
            c => panic!("{c:?}"),
        }
        match cmd(&["output", "fallback", "Bass", "boost"]) {
            Cmd::Output(OutputCmd::Fallback { preset, kind }) => assert_eq!((preset.join(" "), kind), ("Bass boost".into(), PresetKindArg::Eq)),
            c => panic!("{c:?}"),
        }
        assert!(matches!(cmd(&["output", "fallback", "Night", "--kind", "fx"]), Cmd::Output(OutputCmd::Fallback { kind: PresetKindArg::Fx, .. })));
        assert!(matches!(cmd(&["output", "fallback", "none"]), Cmd::Output(OutputCmd::Fallback { .. })));
        assert!(parse(&["output", "fallback"]).is_err());
        assert!(parse(&["output", "off", "hdmi"]).is_err(), "the output goes after --output");
        assert!(parse(&["output", "profiles", "--json"]).unwrap().json);
        assert_eq!(eqx_label(false, true), "off for this output (eqx output on)");
        assert_eq!(eqx_label(true, true), "off for this output (eqx output on)");
        assert_eq!(eqx_label(true, false), "off");
        assert_eq!(eqx_label(false, false), "on");
    }

    #[test]
    fn calls_command_parses_and_labels() {
        assert!(matches!(cmd(&["calls", "on"]), Cmd::Calls { action: CallsAction::On }));
        assert!(matches!(cmd(&["calls", "off"]), Cmd::Calls { action: CallsAction::Off }));
        assert!(matches!(cmd(&["calls", "status"]), Cmd::Calls { action: CallsAction::Status }));
        assert!(matches!(cmd(&["calls"]), Cmd::Calls { action: CallsAction::Status }));
        assert!(parse(&["calls", "maybe"]).is_err());
        assert!(parse(&["calls", "status", "--json"]).unwrap().json);
        let zoom = [CallApp { key: "us.zoom.xos".into(), name: "zoom.us".into() }];
        assert_eq!(calls_label(true, &zoom), "unprocessed during calls (in a call: zoom.us)");
        assert_eq!(calls_label(false, &zoom), "processed (bypass off)");
        assert_eq!(calls_label(true, &[]), "unprocessed during calls (none now)");
        let h = EngineHealth { state: EngineState::NoPermission, message: Some(crate::proto::NO_PERMISSION_HINT.into()) };
        assert!(engine_label(&h).starts_with("no permission: Allow eqx in System Settings"));
        assert_eq!(engine_label(&EngineHealth { state: EngineState::Running, message: None }), "running");
    }

    #[test]
    fn hidden_daemon_aliases_keep_working() {
        assert!(matches!(cmd(&["run"]), Cmd::Run { no_menubar: false }));
        assert!(matches!(cmd(&["run", "--no-menubar"]), Cmd::Run { no_menubar: true }));
        assert!(matches!(cmd(&["daemon", "run", "--no-menubar"]), Cmd::Daemon(DaemonCmd::Run { no_menubar: true })));
        assert!(matches!(cmd(&["daemon", "start"]), Cmd::Daemon(DaemonCmd::Start { no_menubar: false })));
        assert!(matches!(cmd(&["daemon", "start", "--no-menubar"]), Cmd::Daemon(DaemonCmd::Start { no_menubar: true })));
        assert!(matches!(cmd(&["daemon", "stop"]), Cmd::Daemon(DaemonCmd::Stop)));
        assert!(matches!(cmd(&["daemon", "quit"]), Cmd::Daemon(DaemonCmd::Stop)));
        assert!(matches!(cmd(&["daemon", "restart"]), Cmd::Daemon(DaemonCmd::Restart { no_menubar: false })));
        assert!(matches!(cmd(&["daemon", "restart", "--no-menubar"]), Cmd::Daemon(DaemonCmd::Restart { no_menubar: true })));
        assert!(matches!(cmd(&["daemon", "status"]), Cmd::Daemon(DaemonCmd::Status)));
        assert!(matches!(cmd(&["daemon", "doctor"]), Cmd::Daemon(DaemonCmd::Doctor)));
        assert!(matches!(cmd(&["daemon", "selftest"]), Cmd::Daemon(DaemonCmd::Selftest)));
        assert!(matches!(cmd(&["daemon", "apptest"]), Cmd::Daemon(DaemonCmd::Apptest)));
        assert!(parse(&["menubar-test"]).is_err());
        let help = Cli::command().render_help().to_string();
        assert!(!help.contains("selftest") && help.contains("daemon"));
    }

    #[test]
    fn preset_and_output_names_join_words() {
        match cmd(&["preset", "load", "Bass", "boost", "--kind", "eq"]) {
            Cmd::Preset(PresetCmd::Load { name, kind }) => assert_eq!((name.join(" "), kind), ("Bass boost".into(), PresetKindArg::Eq)),
            c => panic!("{c:?}"),
        }
        assert!(matches!(cmd(&["preset", "save", "Night", "--kind", "fx"]), Cmd::Preset(PresetCmd::Save { kind: PresetKindArg::Fx, .. })));
        assert!(matches!(cmd(&["preset", "list", "--kind", "fx"]), Cmd::Preset(PresetCmd::List { kind: Some(PresetKindArg::Fx) })));
        match cmd(&["output", "use", "airpods", "pro"]) {
            Cmd::Output(OutputCmd::Use { name }) => assert_eq!(name, ["airpods", "pro"]),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn eq_set_needs_a_change_and_accepts_negative_numbers() {
        assert!(parse(&["eq", "set"]).is_err());
        assert!(parse(&["eq", "set", "--transient"]).is_err());
        match cmd(&["eq", "set", "--preamp", "-3", "--balance", "-0.5", "--auto-preamp", "off", "--band", "2:gain=-4,freq=100,type=ls", "--band", "3:off"]) {
            Cmd::Eq(EqCmd::Set(EqSet { change, transient: false })) => {
                assert_eq!(change.preamp, Some(-3.0));
                assert_eq!(change.balance, Some(-0.5));
                assert_eq!(change.auto_preamp, Some(Switch::Off));
                assert_eq!(change.bands[0], BandEdit { index: 2, gain: Some(-4.0), freq: Some(100.0), kind: Some(FilterType::LowShelf), ..Default::default() });
                assert_eq!(change.bands[1], BandEdit { index: 3, enabled: Some(false), ..Default::default() });
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn eq_response_rejects_non_numeric() {
        assert!(parse(&["eq", "response", "abc"]).is_err());
        assert!(parse(&["eq", "response", "0"]).is_err());
        assert!(parse(&["eq", "response"]).is_err());
        assert!(matches!(cmd(&["eq", "response", "60", "1000"]), Cmd::Eq(EqCmd::Response { hz }) if hz == [60.0, 1000.0]));
    }

    #[test]
    fn app_volume_parsing() {
        assert!(matches!(cmd(&["app", "vol", "spotify", "50%"]), Cmd::App(AppCmd::Vol { volume, .. }) if volume == 0.5));
        assert_eq!(parse_gain("1.5"), Ok(1.5));
        assert_eq!(parse_gain("0"), Ok(0.0));
        assert_eq!(parse_gain("200%"), Ok(2.0));
        assert!(parse_gain("50").is_err());
        assert!(parse_gain("250%").is_err());
        assert!(parse_gain("loud").is_err());
    }

    #[test]
    fn apo_import_and_export_commands() {
        assert!(matches!(cmd(&["preset", "export"]), Cmd::Preset(PresetCmd::Export { format: ExportFormat::Parametric, .. })));
        assert!(matches!(cmd(&["preset", "export", "Bass", "boost", "--format", "apo"]), Cmd::Preset(PresetCmd::Export { name, format: ExportFormat::Apo, .. }) if name == ["Bass", "boost"]));
        assert!(parse(&["preset", "export", "--format", "wav"]).is_err());
        assert!(matches!(cmd(&["preset", "import", "config.txt", "--name", "Room"]), Cmd::Preset(PresetCmd::Import { name: Some(n), .. }) if n == "Room"));
        assert!(matches!(cmd(&["correction", "export"]), Cmd::Correction(CorrectionCmd::Export { output: None })));
        assert!(matches!(cmd(&["correction", "export", "--output", "AirPods"]), Cmd::Correction(CorrectionCmd::Export { output: Some(o) }) if o == "AirPods"));
        assert!(matches!(cmd(&["preset", "import", "config.txt"]), Cmd::Preset(PresetCmd::Import { force: false, .. })));
        assert!(matches!(cmd(&["preset", "import", "config.txt", "--force"]), Cmd::Preset(PresetCmd::Import { force: true, .. })));
        assert!(matches!(cmd(&["preset", "import", "-f", "config.txt"]), Cmd::Preset(PresetCmd::Import { force: true, .. })));
    }

    fn adjust(args: &[&str]) -> Res<Request> {
        match cmd(&[&["correction", "adjust"], args].concat()) {
            Cmd::Correction(CorrectionCmd::Adjust(a)) => adjust_request(&a),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn correction_adjust_and_show_commands() {
        assert!(matches!(cmd(&["correction", "show"]), Cmd::Correction(CorrectionCmd::Show { output: None })));
        assert!(matches!(cmd(&["correction", "show", "--output", "AirPods"]), Cmd::Correction(CorrectionCmd::Show { output: Some(o) }) if o == "AirPods"));
        assert!(parse(&["correction", "adjust"]).is_err(), "needs at least one change");
        assert!(matches!(
            adjust(&["--strength", "70", "--bass", "3", "--tilt", "-1", "--keep-bass", "on"]),
            Ok(Request::CorrectionAdjust { strength: Some(70.0), bass_db: Some(3.0), tilt_db: Some(-1.0), keep_bass: Some(true) })
        ));
        assert!(matches!(adjust(&["--bass", "-3"]), Ok(Request::CorrectionAdjust { strength: None, bass_db: Some(-3.0), tilt_db: None, keep_bass: None })));
        assert!(matches!(adjust(&["--keep-bass", "off"]), Ok(Request::CorrectionAdjust { keep_bass: Some(false), .. })));
        assert!(matches!(
            adjust(&["--reset", "--bass", "2"]),
            Ok(Request::CorrectionAdjust { strength: Some(100.0), bass_db: Some(2.0), tilt_db: Some(0.0), keep_bass: Some(false) })
        ));
        assert!(matches!(adjust(&["--strength", "120"]), Err(Fail::Usage(m)) if m.contains("--strength")));
        assert!(matches!(adjust(&["--bass", "-7"]), Err(Fail::Usage(_))));
        assert!(matches!(adjust(&["--tilt", "6.5"]), Err(Fail::Usage(_))));
        assert!(parse(&["correction", "adjust", "--keep-bass", "maybe"]).is_err());
    }

    #[test]
    fn preset_names_from_files_are_valid() {
        let n = |p: &str| preset_name_from_file(std::path::Path::new(p));
        assert_eq!(n("/x/Sennheiser HD 650 ParametricEQ.txt").as_deref(), Some("Sennheiser HD 650"));
        assert_eq!(n("config.txt").as_deref(), Some("config"));
        assert_eq!(n("My EQ (v2.1).txt").as_deref(), Some("My EQ v2 1"));
        assert_eq!(n("ünïcode.txt").as_deref(), Some("n code"));
        assert_eq!(n("().txt"), None);
        assert!(n(&format!("{}.txt", "a".repeat(100))).unwrap().len() <= 64);
    }

    #[test]
    fn band_edits() {
        assert!(parse_band_edit("0:gain=1").is_err());
        assert!(parse_band_edit("1").is_err());
        assert!(parse_band_edit("1:gain=x").is_err());
        assert!(parse_band_edit("1:freq=-5").is_err());
        assert!(parse_band_edit("1:wat=1").is_err());
        let mut bands = vec![BandParams::new(FilterType::Peak, 100.0, 0.0, 1.0)];
        apply_band_edit(&mut bands, &parse_band_edit("1:gain=3,q=2").unwrap()).unwrap();
        assert_eq!((bands[0].gain_db, bands[0].q, bands[0].freq), (3.0, 2.0, 100.0));
        apply_band_edit(&mut bands, &parse_band_edit("2:freq=8000,type=highshelf").unwrap()).unwrap();
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[1].kind, FilterType::HighShelf);
        assert!(apply_band_edit(&mut bands, &parse_band_edit("4:gain=1").unwrap()).is_err());
    }

    #[test]
    fn filter_type_names() {
        assert_eq!(parse_filter_type("Low_Shelf"), Ok(FilterType::LowShelf));
        assert_eq!(parse_filter_type("PK"), Ok(FilterType::Peak));
        assert_eq!(parse_filter_type("tilt"), Ok(FilterType::TiltShelf));
        assert!(parse_filter_type("wobble").is_err());
    }

    #[test]
    fn name_matching() {
        let items = vec!["AirPods".to_string(), "AirPods Pro".to_string(), "MacBook Pro Speakers".to_string()];
        let f = |q: &str| find_one(&items, q, "output", |s| vec![s.clone()], Clone::clone).cloned();
        assert_eq!(f("airpods").unwrap(), "AirPods");
        assert_eq!(f("macbook").unwrap(), "MacBook Pro Speakers");
        let err = f("pro").unwrap_err();
        assert!(err.contains("AirPods Pro") && err.contains("MacBook Pro Speakers"));
        assert!(f("sonos").is_err());
    }

    #[test]
    fn response_meets_graphic_sliders_when_compensated() {
        let mut s = crate::presets::graphic_10_flat();
        s.bands[5].gain_db = 6.0;
        s.bands[6].gain_db = 6.0;
        assert!((response_db(&s, 1000.0, 44_100.0) - 6.0).abs() < 0.01);
        s.graphic_compensation = false;
        assert!(response_db(&s, 1000.0, 44_100.0) > 6.5);
        match cmd(&["eq", "set", "--graphic-compensation", "off"]) {
            Cmd::Eq(EqCmd::Set(EqSet { change, .. })) => assert_eq!(change.graphic_compensation, Some(Switch::Off)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn response_includes_correction_and_its_preamp() {
        let sr = 48_000.0;
        let mut s = EqSettings { bands: vec![BandParams::new(FilterType::Peak, 1000.0, 6.0, 1.0)], preamp_db: -2.0, ..Default::default() };
        assert!((response_db(&s, 1000.0, sr) - 4.0).abs() < 0.01);
        s.correction = Some(Correction { name: "c".into(), enabled: true, preamp_db: -1.0, bands: vec![BandParams::new(FilterType::Peak, 1000.0, -3.0, 1.0)], ..Default::default() });
        assert!((response_db(&s, 1000.0, sr) - 0.0).abs() < 0.01);
        s.correction.as_mut().unwrap().enabled = false;
        assert!((response_db(&s, 1000.0, sr) - 4.0).abs() < 0.01);
        s.bypass = true;
        assert_eq!(response_db(&s, 1000.0, sr), 0.0);
    }

    #[test]
    fn hold_compare_reset_and_watch_parse() {
        assert!(matches!(cmd(&["hold", "on"]), Cmd::Hold { state: Switch::On }));
        assert!(matches!(cmd(&["compare", "a", "--match"]), Cmd::Compare { action: CompareAction::A, match_loudness: true, no_match: false, .. }));
        assert!(matches!(cmd(&["compare", "off"]), Cmd::Compare { action: CompareAction::Off, .. }));
        assert!(matches!(cmd(&["compare", "copy", "b"]), Cmd::Compare { action: CompareAction::Copy, ref target, .. } if target == &["b"]));
        assert!(matches!(cmd(&["compare", "store", "b"]), Cmd::Compare { action: CompareAction::Copy, .. }), "store stays an alias");
        assert!(matches!(cmd(&["compare", "with", "Bass", "boost", "--kind", "fx"]), Cmd::Compare { action: CompareAction::With, kind: PresetKindArg::Fx, ref target, .. } if target.len() == 2));
        assert!(matches!(cmd(&["eq", "reset"]), Cmd::Eq(EqCmd::Reset { scope: ScopeArg::Eq })));
        assert!(matches!(cmd(&["eq", "reset", "--scope", "all"]), Cmd::Eq(EqCmd::Reset { scope: ScopeArg::All })));
        assert!(matches!(cmd(&["watch", "--json"]), Cmd::Watch));
        assert!(parse(&["compare", "a", "--match", "--no-match"]).is_err());
    }

    #[test]
    fn correction_apply_and_save_join_words_and_pick_index() {
        match cmd(&["correction", "apply", "AirPods", "Pro"]) {
            Cmd::Correction(CorrectionCmd::Apply { args, .. }) => assert_eq!(split_query_and_index(args).ok(), Some(("AirPods Pro".into(), None))),
            c => panic!("{c:?}"),
        }
        match cmd(&["correction", "apply", "AirPods", "Pro", "2"]) {
            Cmd::Correction(CorrectionCmd::Apply { args, .. }) => assert_eq!(split_query_and_index(args).ok(), Some(("AirPods Pro".into(), Some(2)))),
            c => panic!("{c:?}"),
        }
        match cmd(&["correction", "apply", "990"]) {
            Cmd::Correction(CorrectionCmd::Apply { args, .. }) => assert_eq!(split_query_and_index(args).ok(), Some(("990".into(), None))),
            c => panic!("{c:?}"),
        }
        match cmd(&["correction", "save", "HD", "650", "3", "--as", "Sennheiser"]) {
            Cmd::Correction(CorrectionCmd::Save { args, preset, .. }) => {
                assert_eq!(split_query_and_index(args).ok(), Some(("HD 650".into(), Some(3))));
                assert_eq!(preset.as_deref(), Some("Sennheiser"));
            }
            c => panic!("{c:?}"),
        }
        assert!(matches!(split_query_and_index(vec!["AirPods".into(), "0".into()]), Err(Fail::Usage(_))));
    }

    #[test]
    fn eq_type_parses_and_labels() {
        assert!(matches!(cmd(&["per-app", "list"]), Cmd::PerApp(AppSoundCmd::List)));
        assert!(matches!(cmd(&["rules", "rm", "com.x"]), Cmd::PerApp(AppSoundCmd::Rm { .. })), "rules stays an alias");
        assert!(matches!(cmd(&["eq", "type"]), Cmd::Eq(EqCmd::Type { eq_type: None, copy_to_parametric: false })));
        assert!(matches!(cmd(&["eq", "type", "graphic31"]), Cmd::Eq(EqCmd::Type { eq_type: Some(TypeArg::Graphic31), .. })));
        assert!(matches!(cmd(&["eq", "type", "--copy-to-parametric"]), Cmd::Eq(EqCmd::Type { copy_to_parametric: true, .. })));
        assert!(parse(&["eq", "type", "simple", "--copy-to-parametric"]).is_err());
        assert!(parse(&["eq", "type", "graphic12"]).is_err());
        let s = crate::presets::load_eq_preset("Vocal").unwrap().to_settings();
        assert_eq!(eq_type_label(&Status::default(), &s), "Graphic 10", "an older daemon's bands are classified locally");
        let st = Status { proto: crate::proto::PROTO_VERSION, eq_type: EqType::Simple, ..Default::default() };
        assert_eq!(eq_type_label(&st, &s), "Simple");
    }

    #[test]
    fn speaker_ir_backup_and_export_ir_commands_parse() {
        assert!(matches!(cmd(&["correction", "search", "hd650", "--refresh"]), Cmd::Correction(CorrectionCmd::Search { refresh: true, .. })));
        assert!(matches!(cmd(&["correction", "download-ir", "hd650", "--linear", "--rate", "44100", "--apply"]), Cmd::Correction(CorrectionCmd::DownloadIr { linear: true, rate: 44100, apply: true, .. })));
        assert!(matches!(cmd(&["correction", "export-ir", "corr.wav"]), Cmd::Correction(CorrectionCmd::ExportIr { .. })));
        assert!(matches!(cmd(&["eq", "export-ir", "eq.wav", "--with-correction"]), Cmd::Eq(EqCmd::ExportIr { with_correction: true, .. })));
        assert!(matches!(cmd(&["speaker", "search", "genelec", "--refresh"]), Cmd::Speaker(SpeakerCmd::Search { refresh: true, .. })));
        assert!(matches!(cmd(&["correction", "search", "genelec", "--speaker"]), Cmd::Correction(CorrectionCmd::Search { speaker: true, .. })));
        assert!(matches!(cmd(&["correction", "apply", "kef", "2", "--speaker"]), Cmd::Correction(CorrectionCmd::Apply { speaker: true, .. })));
        assert!(matches!(cmd(&["speaker", "apply", "kef", "2"]), Cmd::Speaker(SpeakerCmd::Apply { .. })));
        assert!(matches!(cmd(&["ir", "list"]), Cmd::Ir(IrCmd::List)));
        assert!(matches!(cmd(&["ir", "import", "room.aiff", "--force"]), Cmd::Ir(IrCmd::Import { force: true, .. })));
        assert!(matches!(cmd(&["ir", "rm", "room.aiff"]), Cmd::Ir(IrCmd::Rm { .. })));
        assert!(matches!(cmd(&["backup", "export", "b.json", "--with-irs"]), Cmd::Backup(BackupCmd::Export { with_irs: true, .. })));
        assert!(matches!(cmd(&["backup", "import", "b.json", "-f"]), Cmd::Backup(BackupCmd::Import { force: true, .. })));
    }
}
