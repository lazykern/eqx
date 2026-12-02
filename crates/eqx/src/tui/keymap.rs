use crossterm::event::{KeyCode, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctx {
    Global,
    Eq,
    Graphic,
    Effects,
    Apps,
    Presets,
    Outputs,
    Prompt,
    Help,
}

impl Ctx {
    #[cfg(test)]
    pub const ALL: [Ctx; 9] = [Ctx::Global, Ctx::Eq, Ctx::Graphic, Ctx::Effects, Ctx::Apps, Ctx::Presets, Ctx::Outputs, Ctx::Prompt, Ctx::Help];

    pub fn title(self) -> &'static str {
        match self {
            Ctx::Global => "Everywhere",
            Ctx::Eq => "EQ",
            Ctx::Graphic => "EQ graphic view (overrides EQ)",
            Ctx::Effects => "FX",
            Ctx::Apps => "Apps",
            Ctx::Presets => "Presets",
            Ctx::Outputs => "Headphones: outputs and headphone correction",
            Ctx::Prompt => "Pickers and prompts",
            Ctx::Help => "Help",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    NextTab,
    PrevTab,
    GoTab,
    Top,
    Bottom,
    PageDown,
    PageUp,
    Help,
    Palette,
    Quit,
    ClearSolo,
    Bypass,
    On,
    Off,
    Flat,
    Undo,
    Redo,
    AbSwap,
    AbCopy,
    MatchLoudness,
    Hold,
    Calls,
    Preset,
    Save,
    NextPreset,
    PrevPreset,
    Output,
    Preamp,
    PreampUp,
    PreampDown,
    AutoPreamp,
    Limiter,
    LimiterUp,
    LimiterDown,
    BalanceLeft,
    BalanceRight,
    Zoom,
    Spectrum,
    ClearClip,
    AutoEq,
    AutoEqRefresh,
    SpeakerSearch,
    Import,
    ImportPreset,
    ImportIr,
    ExportEq,
    ExportFx,
    ExportCorrection,
    Theme,
    Accent,
    Next,
    Prev,
    NextFar,
    PrevFar,
    Inc,
    Dec,
    IncCoarse,
    DecCoarse,
    FieldNext,
    FieldPrev,
    Edit,
    Toggle,
    Add,
    Delete,
    Yank,
    Paste,
    Zero,
    CycleType,
    CycleChannel,
    Solo,
    View,
    MoveUp,
    MoveDown,
    Mute,
    Apply,
    Pick,
    Bind,
    Strength,
    BassShelf,
    BassUp,
    BassDown,
    Tilt,
    TiltUp,
    TiltDown,
    KeepBass,
    OutputOff,
    Fallback,
    EqType,
    GraphicBands,
    CopyToParametric,
    Cancel,
    Complete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cmd {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub args: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Bind {
    pub ctx: Ctx,
    pub keys: &'static [&'static str],
    pub action: Action,
    pub label: &'static str,
    pub help: &'static str,
    pub foot: bool,
    pub cmd: Option<Cmd>,
}

const fn b(ctx: Ctx, keys: &'static [&'static str], action: Action, label: &'static str, help: &'static str) -> Bind {
    Bind { ctx, keys, action, label, help, foot: false, cmd: None }
}

impl Bind {
    const fn foot(self) -> Self {
        Self { foot: true, ..self }
    }

    const fn cmd(self, name: &'static str, aliases: &'static [&'static str], args: &'static str) -> Self {
        Self { cmd: Some(Cmd { name, aliases, args }), ..self }
    }
}

use Action as A;
use Ctx::{Apps, Effects, Eq as E, Global as G, Graphic, Help as H, Outputs, Presets, Prompt};

pub static BINDINGS: &[Bind] = &[
    b(G, &["gt", "<Tab>"], A::NextTab, "next tab", "Next tab"),
    b(G, &["gT", "<S-Tab>"], A::PrevTab, "prev tab", "Previous tab"),
    b(G, &["1", "2", "3", "4", "5"], A::GoTab, "tab", "Go to tab 1 to 5"),
    b(G, &["gg"], A::Top, "top", "First row"),
    b(G, &["G"], A::Bottom, "bottom", "Last row"),
    b(G, &["<C-d>", "<PgDn>"], A::PageDown, "page down", "Half a page down"),
    b(G, &["<C-u>", "<PgUp>"], A::PageUp, "page up", "Half a page up"),
    b(G, &[":"], A::Palette, "commands", "Command palette: type to filter, Tab completes, Enter runs"),
    b(G, &["?"], A::Help, "help", "Show the keys for this tab").cmd("help", &["h"], ""),
    b(G, &["<C-q>", "<C-c>"], A::Quit, "quit", "Quit the terminal UI").cmd("quit", &["q"], ""),
    b(G, &["<Esc>"], A::ClearSolo, "unsolo", "Clear the band solo"),
    b(G, &["b"], A::Bypass, "bypass", "Turn eqx on or off").cmd("bypass", &[], ""),
    b(G, &[], A::On, "on", "Turn eqx on").cmd("on", &[], ""),
    b(G, &[], A::Off, "off", "Turn eqx off").cmd("off", &[], ""),
    b(G, &["u"], A::Undo, "undo", "Undo (50 steps; rapid steps count as one)"),
    b(G, &["<C-r>"], A::Redo, "redo", "Redo"),
    b(G, &["A"], A::AbSwap, "A/B", "Compare: switch between slot A and B (:compare off ends it, :compare with <preset> loads a preset into the other slot)").cmd("compare", &["ab"], "<a|b|off|with preset>"),
    b(G, &["C"], A::AbCopy, "copy A/B", "Copy the current sound to the other compare slot"),
    b(G, &[], A::MatchLoudness, "match", "Level matching for compare on or off").cmd("match", &[], ""),
    b(G, &[], A::Calls, "calls", "Leave audio unprocessed while a call app is active").cmd("calls", &[], "<on|off>"),
    b(G, &["O"], A::Hold, "original", "Hear the original without eqx until O is pressed again").cmd("hold", &[], ""),
    b(G, &["p"], A::Preset, "preset", "Load a preset").cmd("preset", &["p"], "<name>"),
    b(G, &["s"], A::Save, "save", "Save the current sound as a preset").cmd("save", &["w"], "<name>"),
    b(G, &["n"], A::NextPreset, "next preset", "Load the next preset"),
    b(G, &["N"], A::PrevPreset, "prev preset", "Load the previous preset"),
    b(G, &["o"], A::Output, "output", "Switch the output device"),
    b(G, &["P"], A::Preamp, "preamp", "Set the preamp, or let eqx pick it").cmd("preamp", &[], "<dB|auto>"),
    b(G, &["-"], A::PreampDown, "preamp", "Preamp -0.5 dB"),
    b(G, &["+", "="], A::PreampUp, "preamp", "Preamp +0.5 dB"),
    b(G, &["x"], A::AutoPreamp, "auto preamp", "Auto preamp on or off"),
    b(G, &["M"], A::Limiter, "limiter", "Set the limiter ceiling").cmd("limiter", &[], "<dB>"),
    b(G, &["("], A::LimiterDown, "limiter", "Limiter ceiling -0.5 dB"),
    b(G, &[")"], A::LimiterUp, "limiter", "Limiter ceiling +0.5 dB"),
    b(G, &["<lt>", ","], A::BalanceLeft, "balance", "Balance to the left"),
    b(G, &["<gt>", "."], A::BalanceRight, "balance", "Balance to the right"),
    b(G, &["z"], A::Zoom, "zoom", "Cycle the dB range of the graph"),
    b(G, &["w"], A::Spectrum, "spectrum", "Cycle the spectrum: pink tilt, flat, off"),
    b(G, &["<C-l>"], A::ClearClip, "clear clip", "Clear the clip indicators"),
    b(G, &[], A::Flat, "flat", "Reset the active EQ type and everything else (eq: only the active EQ type, fx: clear effects)").cmd("flat", &["reset"], "[eq|fx]"),
    b(G, &[], A::EqType, "EQ type", "Open EQ type picker, or switch with an argument").cmd("eq", &["type"], "[simple|graphic|parametric]"),
    b(G, &[], A::GraphicBands, "graphic bands", "Switch to the 10, 15 or 31-band graphic EQ").cmd("bands", &[], "<10|15|31>"),
    b(G, &[], A::AutoEq, "AutoEq", "Search AutoEq headphone corrections").cmd("autoeq", &[], "<headphones>"),
    b(G, &[], A::AutoEqRefresh, "refresh AutoEq", "Force-refresh the cached AutoEq index").cmd("autoeq-refresh", &["autoeqrefresh"], ""),
    b(G, &[], A::SpeakerSearch, "speakers", "Search Spinorama speaker EQ corrections").cmd("speaker", &["speakers", "spinorama"], "<speaker>"),
    b(G, &[], A::CopyToParametric, "to parametric", "Copy the playing bands into Parametric and switch to it").cmd("toparametric", &["copyparam"], ""),
    b(G, &[], A::Import, "import", "Import a ParametricEQ.txt as the correction").cmd("import", &[], "<path>"),
    b(G, &[], A::ImportPreset, "import preset", "Import an EQ (.txt/.peace) or FX (.json) preset").cmd("import-preset", &["importpreset"], "<path>"),
    b(G, &[], A::ImportIr, "import IR", "Import a .wav/.aiff/.irs impulse response").cmd("import-ir", &["importir"], "<path>"),
    b(G, &[], A::ExportEq, "export EQ", "Export the current EQ to a file").cmd("export", &["export-eq"], "<path>"),
    b(G, &[], A::ExportFx, "export FX", "Export the current effects chain as JSON").cmd("export-fx", &["exportfx"], "<path>"),
    b(G, &[], A::ExportCorrection, "export correction", "Export the current output's correction").cmd("export-correction", &["exportcorrection"], "<path>"),
    b(G, &[], A::Strength, "strength", "How much of the correction to apply, 0 to 100%").cmd("strength", &[], "<0-100>"),
    b(G, &[], A::BassShelf, "bass", "Bass shelf at 105 Hz on top of the correction, -6 to 12 dB").cmd("bass", &[], "<dB>"),
    b(G, &[], A::Tilt, "tilt", "Tilt the correction around 1 kHz: dB at the treble end, -6 to 6").cmd("tilt", &[], "<dB>"),
    b(G, &[], A::KeepBass, "keep bass", "Leave the correction out below 250 Hz").cmd("keepbass", &["keep-bass"], "[on|off]"),
    b(G, &[], A::Fallback, "fallback", "Preset loaded on outputs without a bound preset (`fx <name>` for effects; `none` clears)").cmd("fallback", &[], "[fx] <preset|none>"),
    b(G, &[], A::Theme, "theme", "Switch the colour theme").cmd("theme", &[], "<name|next>"),
    b(G, &[], A::Accent, "accent", "Set the accent colour").cmd("accent", &[], "<system|#hex>"),
    b(E, &["j", "<Down>"], A::Next, "band", "Next band").foot(),
    b(E, &["k", "<Up>"], A::Prev, "band", "Previous band").foot(),
    b(E, &["h", "<Left>"], A::Dec, "adjust", "Lower the focused field (gain 0.5 dB, freq 1/12 oct, Q 10%)").foot(),
    b(E, &["l", "<Right>"], A::Inc, "adjust", "Raise the focused field").foot(),
    b(E, &["H"], A::DecCoarse, "coarse", "Lower the focused field, coarse (2 dB, 1/3 oct, 50%)"),
    b(E, &["L"], A::IncCoarse, "coarse", "Raise the focused field, coarse"),
    b(E, &["["], A::FieldPrev, "field", "Focus the previous field (freq, gain, Q)").foot(),
    b(E, &["]"], A::FieldNext, "field", "Focus the next field").foot(),
    b(E, &["<Enter>"], A::Edit, "edit", "Type a value for the focused field; Tab moves on").foot(),
    b(E, &["<Space>"], A::Toggle, "on/off", "Band on or off").foot(),
    b(E, &["a"], A::Add, "add", "Add a band").foot(),
    b(E, &["dd"], A::Delete, "delete", "Delete the band"),
    b(E, &["yy"], A::Yank, "yank", "Copy the band"),
    b(E, &["Y"], A::Paste, "paste", "Paste the copied band below"),
    b(E, &["0"], A::Zero, "0 dB", "Set the band gain to 0 dB"),
    b(E, &["t"], A::CycleType, "type", "Cycle the filter type"),
    b(E, &["c"], A::CycleChannel, "channel", "Cycle the channel: stereo, L, R, mid, side"),
    b(E, &["S"], A::Solo, "solo", "Solo the band (Esc clears)"),
    b(E, &["v"], A::View, "view", "Switch between the band table and graphic faders").foot(),
    b(E, &["T"], A::EqType, "EQ type", "Change EQ type (opens picker)").foot(),
    b(Graphic, &["h", "<Left>"], A::Prev, "band", "Previous band").foot(),
    b(Graphic, &["l", "<Right>"], A::Next, "band", "Next band").foot(),
    b(Graphic, &["j", "<Down>"], A::Dec, "adjust", "Lower the focused field").foot(),
    b(Graphic, &["k", "<Up>"], A::Inc, "adjust", "Raise the focused field").foot(),
    b(Graphic, &["J"], A::DecCoarse, "coarse", "Lower the focused field, coarse"),
    b(Graphic, &["K"], A::IncCoarse, "coarse", "Raise the focused field, coarse"),
    b(Graphic, &["H"], A::PrevFar, "3 bands", "Three bands left"),
    b(Graphic, &["L"], A::NextFar, "3 bands", "Three bands right"),
    b(Effects, &["j", "<Down>"], A::Next, "effect", "Next effect").foot(),
    b(Effects, &["k", "<Up>"], A::Prev, "effect", "Previous effect").foot(),
    b(Effects, &["h", "<Left>"], A::Dec, "adjust", "Lower the parameter one step").foot(),
    b(Effects, &["l", "<Right>"], A::Inc, "adjust", "Raise the parameter one step").foot(),
    b(Effects, &["H"], A::DecCoarse, "coarse", "Lower the parameter five steps"),
    b(Effects, &["L"], A::IncCoarse, "coarse", "Raise the parameter five steps"),
    b(Effects, &["["], A::FieldPrev, "param", "Previous parameter").foot(),
    b(Effects, &["]"], A::FieldNext, "param", "Next parameter").foot(),
    b(Effects, &["<Enter>"], A::Edit, "edit", "Type a value for the parameter").foot(),
    b(Effects, &["<Space>"], A::Toggle, "on/off", "Effect on or off").foot(),
    b(Effects, &["a", "/"], A::Add, "add", "Add an effect").foot(),
    b(Effects, &["dd"], A::Delete, "delete", "Delete the effect"),
    b(Effects, &["yy"], A::Yank, "yank", "Copy the effect"),
    b(Effects, &["Y"], A::Paste, "paste", "Paste the copied effect below"),
    b(Effects, &["{"], A::MoveUp, "move up", "Move the effect earlier in the chain"),
    b(Effects, &["}"], A::MoveDown, "move down", "Move the effect later in the chain"),
    b(Apps, &["j", "<Down>"], A::Next, "app", "Next app").foot(),
    b(Apps, &["k", "<Up>"], A::Prev, "app", "Previous app").foot(),
    b(Apps, &["h", "<Left>"], A::Dec, "volume", "Volume -5%").foot(),
    b(Apps, &["l", "<Right>"], A::Inc, "volume", "Volume +5%").foot(),
    b(Apps, &["H"], A::DecCoarse, "coarse", "Volume -20%"),
    b(Apps, &["L"], A::IncCoarse, "coarse", "Volume +20%"),
    b(Apps, &["<Enter>"], A::Edit, "edit", "Type a volume in percent").foot(),
    b(Apps, &["m"], A::Mute, "mute", "Mute or unmute").foot(),
    b(Apps, &["0"], A::Zero, "100%", "Volume back to 100%").foot(),
    b(Apps, &["dd"], A::Delete, "forget", "Forget the volume override"),
    b(Presets, &["j", "<Down>"], A::Next, "preset", "Next preset").foot(),
    b(Presets, &["k", "<Up>"], A::Prev, "preset", "Previous preset").foot(),
    b(Presets, &["h", "<Left>"], A::FieldPrev, "EQ/FX", "Switch between EQ and Effect presets").foot(),
    b(Presets, &["l", "<Right>"], A::FieldNext, "EQ/FX", "Switch between EQ and Effect presets").foot(),
    b(Presets, &["<Enter>"], A::Apply, "load", "Load the selected EQ or effect preset").foot(),
    b(Presets, &["/"], A::Preset, "filter", "Filter presets by name").foot(),
    b(Presets, &["dd"], A::Delete, "delete", "Delete the preset file"),
    b(Outputs, &["j", "<Down>"], A::Next, "output", "Next output").foot(),
    b(Outputs, &["k", "<Up>"], A::Prev, "output", "Previous output").foot(),
    b(Outputs, &["<Enter>"], A::Apply, "use", "Make this the output").foot(),
    b(Outputs, &["<Space>"], A::Toggle, "on/off", "Correction of the current output on or off").foot(),
    b(Outputs, &["c"], A::Pick, "saved", "Pick a saved correction for the current output").foot(),
    b(Outputs, &["/"], A::AutoEq, "AutoEq", "Search AutoEq and apply a correction to the current output").foot(),
    b(Outputs, &["i"], A::Import, "import", "Import a ParametricEQ.txt for the current output").foot(),
    b(Outputs, &["dd"], A::Delete, "clear", "Remove the correction from the current output (it stays saved)").foot(),
    b(Outputs, &["B"], A::Bind, "bind preset", "Load a preset whenever this output becomes active"),
    b(Outputs, &["X"], A::OutputOff, "off here", "eqx off whenever this output is active (again: back on)").cmd("outputoff", &["offhere"], "[on|off]"),
    b(Outputs, &["h", "<Left>"], A::Dec, "strength", "Correction strength -5%").foot(),
    b(Outputs, &["l", "<Right>"], A::Inc, "strength", "Correction strength +5%").foot(),
    b(Outputs, &["H"], A::DecCoarse, "strength", "Correction strength -25%"),
    b(Outputs, &["L"], A::IncCoarse, "strength", "Correction strength +25%"),
    b(Outputs, &["["], A::BassDown, "bass", "Bass shelf -1 dB"),
    b(Outputs, &["]"], A::BassUp, "bass", "Bass shelf +1 dB"),
    b(Outputs, &["{"], A::TiltDown, "tilt", "Tilt -0.5 dB (darker)"),
    b(Outputs, &["}"], A::TiltUp, "tilt", "Tilt +0.5 dB (brighter)"),
    b(Outputs, &["K"], A::KeepBass, "keep bass", "Keep your headphones' own bass: no correction below 250 Hz"),
    b(Prompt, &["<Enter>"], A::Apply, "ok", "Run, load or apply the selection"),
    b(Prompt, &["<Esc>", "<C-c>"], A::Cancel, "cancel", "Close without changes"),
    b(Prompt, &["<Down>", "<C-n>", "<C-j>"], A::Next, "next", "Next item"),
    b(Prompt, &["<Up>", "<C-p>", "<C-k>"], A::Prev, "prev", "Previous item"),
    b(Prompt, &["<Tab>"], A::Complete, "complete", "Complete the command, switch EQ/FX, or go to the next field"),
    b(H, &["<Esc>", "?", "q", "<Enter>"], A::Cancel, "close", "Close help"),
    b(H, &["j", "<Down>"], A::Next, "scroll", "Scroll down"),
    b(H, &["k", "<Up>"], A::Prev, "scroll", "Scroll up"),
    b(H, &["<C-d>", "<PgDn>"], A::PageDown, "page", "Half a page down"),
    b(H, &["<C-u>", "<PgUp>"], A::PageUp, "page", "Half a page up"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
}

pub fn key_of(code: KeyCode, mods: KeyModifiers) -> Option<Key> {
    if mods.contains(KeyModifiers::ALT) {
        return None;
    }
    let ctrl = mods.contains(KeyModifiers::CONTROL);
    let code = match code {
        KeyCode::Char(c) if ctrl => KeyCode::Char(c.to_ascii_lowercase()),
        KeyCode::Char(c) if mods.contains(KeyModifiers::SHIFT) && c.is_ascii_lowercase() => KeyCode::Char(c.to_ascii_uppercase()),
        c => c,
    };
    Some(Key { code, ctrl })
}

fn token(t: &str) -> Option<Key> {
    let plain = |code| Some(Key { code, ctrl: false });
    if let Some(c) = t.strip_prefix("C-") {
        let mut it = c.chars();
        return match (it.next(), it.next()) {
            (Some(ch), None) => Some(Key { code: KeyCode::Char(ch), ctrl: true }),
            _ => None,
        };
    }
    match t {
        "Up" => plain(KeyCode::Up),
        "Down" => plain(KeyCode::Down),
        "Left" => plain(KeyCode::Left),
        "Right" => plain(KeyCode::Right),
        "Enter" => plain(KeyCode::Enter),
        "Esc" => plain(KeyCode::Esc),
        "Tab" => plain(KeyCode::Tab),
        "S-Tab" => plain(KeyCode::BackTab),
        "Space" => plain(KeyCode::Char(' ')),
        "PgUp" => plain(KeyCode::PageUp),
        "PgDn" => plain(KeyCode::PageDown),
        "lt" => plain(KeyCode::Char('<')),
        "gt" => plain(KeyCode::Char('>')),
        _ => None,
    }
}

pub fn parse_seq(s: &str) -> Option<Vec<Key>> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let end = rest.find('>')?;
            out.push(token(&rest[1..end])?);
            rest = &rest[end + 1..];
        } else {
            out.push(Key { code: KeyCode::Char(c), ctrl: false });
            rest = &rest[c.len_utf8()..];
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn show_seq(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let t = &rest[1..end];
            out.push_str(&match t {
                "Up" => "↑".into(),
                "Down" => "↓".into(),
                "Left" => "←".into(),
                "Right" => "→".into(),
                "PgUp" => "PgUp".into(),
                "PgDn" => "PgDn".into(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "S-Tab" => "S-Tab".into(),
                _ => match t.strip_prefix("C-") {
                    Some(k) => format!("^{k}"),
                    None => t.to_string(),
                },
            });
            rest = &rest[end + 1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

pub fn show_keys(bind: &Bind) -> String {
    let digits: Vec<char> = bind.keys.iter().filter_map(|k| (k.len() == 1).then(|| k.chars().next()).flatten().filter(char::is_ascii_digit)).collect();
    if digits.len() == bind.keys.len() && digits.len() > 2 {
        return format!("{}-{}", digits[0], digits[digits.len() - 1]);
    }
    bind.keys.iter().map(|k| show_seq(k)).collect::<Vec<_>>().join(" ")
}

pub fn in_ctx(ctx: Ctx) -> impl Iterator<Item = &'static Bind> {
    BINDINGS.iter().filter(move |b| b.ctx == ctx)
}

pub enum Lookup {
    Run(&'static Bind),
    Prefix(Vec<&'static Bind>),
    None,
}

pub fn lookup(chain: &[Ctx], seq: &[Key]) -> Lookup {
    for ctx in chain {
        for bind in in_ctx(*ctx) {
            if bind.keys.iter().any(|k| parse_seq(k).as_deref() == Some(seq)) {
                return Lookup::Run(bind);
            }
        }
    }
    let longer: Vec<&'static Bind> = chain
        .iter()
        .flat_map(|c| in_ctx(*c))
        .filter(|b| b.keys.iter().any(|k| parse_seq(k).is_some_and(|p| p.len() > seq.len() && p.starts_with(seq))))
        .collect();
    if longer.is_empty() { Lookup::None } else { Lookup::Prefix(longer) }
}

fn shadowed(bind: &Bind, higher: &[Ctx]) -> bool {
    let first = bind.keys.first().and_then(|k| parse_seq(k));
    higher.iter().flat_map(|c| in_ctx(*c)).any(|h| h.keys.iter().any(|k| parse_seq(k) == first))
}

pub fn footer_binds(chain: &[Ctx]) -> Vec<&'static Bind> {
    let mut out = Vec::new();
    for (i, ctx) in chain.iter().enumerate() {
        if *ctx == Ctx::Global {
            continue;
        }
        out.extend(in_ctx(*ctx).filter(|b| b.foot && !shadowed(b, &chain[..i])));
    }
    out
}

pub fn join_hints(binds: &[&Bind]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < binds.len() {
        let first = binds[i].keys.first().map(|k| show_seq(k)).unwrap_or_default();
        if i + 1 < binds.len() && binds[i + 1].label == binds[i].label {
            let second = binds[i + 1].keys.first().map(|k| show_seq(k)).unwrap_or_default();
            parts.push(format!("{first}/{second} {}", binds[i].label));
            i += 2;
        } else {
            parts.push(format!("{first} {}", binds[i].label));
            i += 1;
        }
    }
    parts.join(" · ")
}

pub fn footer_hint(chain: &[Ctx]) -> String {
    join_hints(&footer_binds(chain))
}

pub fn hint_for(ctx: Ctx, actions: &[Action]) -> String {
    let binds: Vec<&Bind> = actions.iter().filter_map(|a| in_ctx(ctx).find(|b| b.action == *a && !b.keys.is_empty())).collect();
    join_hints(&binds)
}

pub enum HelpLine {
    Header(&'static str),
    Row(String, &'static str),
}

pub fn help_lines(chain: &[Ctx]) -> Vec<HelpLine> {
    let mut out = Vec::new();
    for ctx in chain {
        out.push(HelpLine::Header(ctx.title()));
        for bind in in_ctx(*ctx) {
            let keys = if bind.keys.is_empty() {
                bind.cmd.map(|c| format!(":{} {}", c.name, c.args)).unwrap_or_default()
            } else {
                show_keys(bind)
            };
            out.push(HelpLine::Row(keys, bind.help));
        }
    }
    out
}

pub fn palette() -> impl Iterator<Item = (&'static Bind, Cmd)> {
    BINDINGS.iter().filter_map(|b| b.cmd.map(|c| (b, c)))
}

pub fn find_cmd(word: &str) -> Option<(&'static Bind, Cmd)> {
    let w = word.to_ascii_lowercase();
    palette().find(|(_, c)| c.name == w || c.aliases.contains(&w.as_str()))
}
