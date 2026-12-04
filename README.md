<p align="center">
  <img src="assets/icon.png" width="128" alt="eqx icon">
</p>

<h1 align="center">eqx</h1>

<p align="center">A free, open-source system-wide equalizer and audio effects for macOS,<br>with a menu bar app, an editor window, a terminal UI and a CLI.</p>

> [!WARNING]
> eqx is unstable. It is a personal project under active development: expect bugs, audio dropouts, and breaking changes to the config files and the socket protocol between versions. There are no prebuilt releases yet; you build it from source.

<p align="center">
  <img src="assets/eqx.gif" width="720" alt="eqx editor window with live spectrum">
  &nbsp;
  <img src="assets/menu.png" width="200" alt="eqx menu bar menu">
</p>

## Why eqx

- **No driver.** Most system-wide EQs on macOS add a virtual audio device. eqx uses the process taps built into macOS 14.2, so your real output stays selected and nothing is installed into the audio system.
- **Correction and taste are separate.** Headphone correction follows the output; presets change only your sound and never overwrite the correction.
- **Fair comparisons.** A/B compare matches loudness across the whole chain, effects included, so the louder setting doesn't win just for being louder. Hold to hear the original at any time.
- **Scriptable.** A CLI, a terminal UI and a JSON socket API alongside the menu bar app. The daemon pushes state changes, so every client stays in sync.

## What it does

- EQ for everything your Mac plays: Simple (Bass, Mids and Treble), Graphic (10, 15 or 31 bands with gain compensation on by default so the response meets each slider; `--graphic-compensation` switches it), or Parametric (up to 64 bands and 9 filter types), with per-type preamp
- Two separate preset kinds: EQ presets (EQ type, bands, preamp) and Effect presets (effects chain), never mixed; both can be bound per output, per app, or set as fallbacks
- Headphone correction from [AutoEq](https://github.com/jaakkopasanen/AutoEq) measurements (thousands of headphone models, plus Spinorama speaker measurements) or an imported `ParametricEQ.txt`, Equalizer APO, Peace or REW file, kept separate from your sound presets, with strength, bass shelf, tilt and keep-bass adjustments
- Import and export [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) `config.txt` files (the format AutoEq, Peace and MacEQ share) as presets or corrections; unsupported lines are reported, not dropped silently
- Effects (up to 16 in a chain, with quick-start chains): loudness compensation, compressor, bass enhancer, crossfeed, stereo widener, exciter and tube saturation (4x oversampled), speaker boost, de-esser, room reverb, auto gain, stereo utility, convolver (IR), and up to 4 macOS Audio Units
- Preamp up to +24 dB with a limiter, balance, master volume, per-app volume
- Live spectrum, LUFS and true-peak meter, level-matched A/B compare, hold to hear the original
- Apps in a call (mic and sound in use) play unprocessed; `eqx calls off` turns this off
- A menu bar menu, an editor window, a terminal UI, and a CLI, all talking to one background daemon

## Requirements

- macOS 14.2 or later (Core Audio process taps)
- Apple Silicon or Intel (`./scripts/bundle.sh` builds for your Mac's architecture by default; pass `--universal` or run `just build-universal` to build both `arm64` and `x86_64`)
- Rust toolchain, [just](https://github.com/casey/just) (optional, or run `./scripts/*.sh` directly), and the Xcode command line tools (`swiftc`, `codesign`, `iconutil`)

## Install

```sh
git clone https://github.com/lazykern/eqx
cd eqx
just setup-sign              # optional: creates a local eqx-dev cert so macOS remembers audio permission
just install                 # builds and installs eqx.app to ~/Applications and symlinks ~/.local/bin/eqx
eqx autostart on             # start at login (optional)
open ~/Applications/eqx.app
```

On first launch macOS asks once for **System Audio Recording** permission.

`just setup-sign` (or `./scripts/setup-sign.sh`) creates a local `eqx-dev` certificate in `.sign/` (git-ignored) and imports it into your login keychain. Without it, builds are ad-hoc signed, which changes the signature on every rebuild and causes macOS to ask for audio permission again.

## Using it

**Menu bar.** The header has the on/off switch and an output meter; while comparing it shows A, B and Stop, and while holding it shows "Hearing original". Below it: the current output (a submenu with the outputs and Headphone Correction), the EQ preset and the effects preset (each with an "All … Presets" submenu where you choose which presets show in the menu), effect toggles and Add Effect, app volumes, then Open eqx… (⌥ for Open eqx in Terminal), Restart eqx and Quit. Shortcuts that work from anywhere: ⌃⌥⌘E turns eqx on or off, hold ⌃⌥⌘H to hear the original, ⌃⌥⌘B starts A/B compare or switches between A and B, and ⌃⌥⌘↑/↓ adjusts master volume.

**Editor window** (Open eqx… in the menu). Tabs along the top, ⌘1 to ⌘5. A strip under them shows the active preset, the output and its correction, preamp (with Auto), balance, limiter ceiling, volume and an output meter. The bar at the bottom has A/B compare with Match loudness, and Hold for original.

- EQ: five slots, Simple (Bass, Mids and Treble), Graphic 10, 15 and 31, and Parametric, each keeping its own bands and preamp so switching is instant and lossless; only the selected one plays. Drag points on the graph, double-click to add a band, scroll over a band to change its Q, or switch to a table view. Editing a Simple or Graphic sound beyond what it can show moves it to Parametric; an EQ preset loads into its own type without touching effects
- Effects: the chain in order with a live view of what each effect does, presets per effect, quick-start chains, and Audio Units
- Headphones: the correction for the current output (strength, bass, tilt, keep my bass, export), saved corrections, search AutoEq headphones or Spinorama speakers, import a file; outputs with their own EQ and effects presets, outputs eqx leaves alone, and the fallback presets
- Apps: per-app volume and mute, and per-app sound (switch presets when an app plays or comes to the front)
- Settings: accent colour, colour coding, graphic EQ compensation, graph grid, start at login, calls passthrough, audio engine, setup assistant, backup & restore, keyboard shortcuts

![Effects page](assets/effects.png)

**Terminal UI.** Run `eqx tui`. The full editor works from the keyboard or mouse, with a live spectrum and meters. Tabs: EQ, FX, Apps, Presets, and Headphones (outputs and headphone correction: search AutoEq with `/`, pick a saved correction with `c`, import a `ParametricEQ.txt` with `i`, Space turns it on or off, `dd` clears it, `h`/`l` set the strength, `[`/`]` the bass shelf, `{`/`}` the tilt, `K` keeps the headphones' own bass, `B` binds a preset to the output, `X` leaves the output unprocessed). Common keys: `j`/`k` select, `h`/`l` adjust (Shift for coarse steps), Enter types a value, Space toggles, `dd` deletes, Ctrl-d/u scroll; in EQ and FX `a` adds and `yy`/`Y` copy and paste. In the graphic fader view `h`/`l` select and `j`/`k` adjust. `T` opens the EQ type picker (Simple, Graphic 10/15/31, Parametric; each keeps its own bands), `:eq <type>` and `:bands 10|15|31` pick one. `A` switches A/B compare (level-matched; `:compare off` ends it, `:compare with <preset>` loads a preset into the other slot), `C` copies the current sound to the other slot, and `O` holds the original until you press it again. `:` opens a fuzzy command palette and `?` lists every key for the current tab.

![Terminal UI](assets/tui.png)

**CLI.** Run `eqx` for help, `eqx <command> --help` for details.

```
eqx on | off | toggle | status | watch
eqx hold        on | off
eqx compare     a | b | off | copy a|b | with <preset> [--kind eq|fx] [--match | --no-match]
eqx volume      [<dB|+dB|-dB|up|down|reset>]
eqx meter       [--lufs] [--reset]
eqx preset      list [--kind eq|fx] | load <name> [--kind eq|fx] | save <name> [--kind eq|fx] | rm <name> [--kind eq|fx]
                | export [name] [--format parametric|apo] [--kind eq|fx] | import <file> [--name <preset>] [-f] [--kind eq|fx]
eqx eq          get | set [--preamp DB] [--auto-preamp on|off] [--graphic-compensation on|off] [--balance X] [--limiter DB] [--band I:gain=..,freq=..,q=..,type=..]... [--transient]
                | patch '<json>' [--transient] | reset [--scope eq|effects|all] | response <hz>...
                | type [simple|graphic10|graphic15|graphic31|parametric] [--copy-to-parametric]
                | export-ir <out.wav> [--with-correction] [--rate HZ] [--frames N]
eqx fx          list | on <effect> | off <effect>
eqx au          list | add <subtype> <manufacturer>
eqx ir          list | import <file> [--name <name>] [-f] | rm <name>
eqx output      list | use <name|uid> | bind <preset> [--kind eq|fx] [--output <name>] | unbind [--kind eq|fx] [--output <name>]
                | off|on [--output <name>] | fallback <preset>|none [--kind eq|fx] | profiles
eqx correction  list | show [--output <name>] | use <saved> | off | forget <saved>
                | adjust [--strength %] [--bass DB] [--tilt DB] [--keep-bass on|off] [--reset]
                | search <model> [--refresh] | apply <model> [n] | save <model> [n] [--as <preset>]   (add --speaker for Spinorama speakers)
                | download-ir <model> [n] [--linear] [--rate 44100|48000] [--apply]
                | import <file> [--name <name>] | export [--output <name>] | export-ir <out.wav> [--output <name>] [--rate HZ] [--frames N]
eqx app         list | vol <app> <50%|0.5> | reset <app>
eqx per-app     list | add <bundle_id> [--eq <preset>] [--fx <preset>] [--trigger playing|frontmost] | rm <bundle_id>
eqx backup      export <file.json> [--with-irs] | import <file.json> [-f]
eqx calls       [on | off | status]
eqx daemon      start [--no-menubar] | stop | restart | status | run | doctor | selftest | apptest
eqx tui | ui | autostart on|off|status | completions <shell> | raw '<json request>'
```

`correction import` reads `ParametricEQ.txt`, Equalizer APO / Peace `config.txt` and REW filter files. Equalizer APO import reads `Preamp`, `Filter` (PK, PEQ, Modal, LP, LPQ, HP, HPQ, BP, NO, AP, LS, LSC, HS, HSC with Q, `BW Oct` or a dB/oct slope), `GraphicEQ` (fitted with up to 31 peak filters, up to 16 kHz) and `Channel: L|R|1|2|all`. `Include` is followed for file imports (up to 8 levels). `Convolution` becomes a convolver effect when imported as a preset. `Device`, `Stage` and `If`/`Else`/`EndIf` are reported and ignored, so the filters after them always apply. `Delay`, `Copy`, `Eval`, custom IIR and inline expressions are skipped with a warning naming the line. `--format apo` exports at full precision with per-channel bands.

Names (outputs, apps, presets, saved corrections) match on any unique part, case-insensitively. Bands are numbered from 1; `--band` one past the last adds a band. `--transient` applies a change live without saving it. `--json` prints the daemon's raw response. Exit codes: 0 ok, 1 the request failed (rejected by the daemon, or a local error such as an unreadable file), 2 usage error, 3 the daemon isn't running.

Shell completions (`bash`, `zsh`, `fish`, `elvish`, `powershell`):

```sh
eqx completions fish > ~/.config/fish/completions/eqx.fish
eqx completions zsh > "${fpath[1]}/_eqx"                    # or any directory in $fpath
eqx completions bash > ~/.local/share/bash-completion/completions/eqx
```

`eqx status` shows the engine state (running, starting, idle with no usable output, no permission, error) and any apps in a call. `eqx watch` prints state changes as they happen. `eqx daemon doctor` checks that capture works. `eqx daemon selftest` plays a tone and measures the gain of the EQ, preamp and filters; `eqx daemon apptest` checks per-app volume with two tones. Both need the daemon stopped.

## Headphone correction

Every headphone model colors the sound in its own way. A correction uses a lab measurement of your model to flatten that, so your headphones sound closer to a neutral reference and presets sound similar on any pair. It is optional: fit (especially with in-ears) and unit-to-unit variation change how well it works, and you may prefer your headphones as they are.

Corrections are saved per output and are never changed by loading or saving a preset. macOS reports any wired headphones in the same jack or adapter as the same output, so when you swap pairs, pick the new pair under Headphone Correction in the menu or on the Headphones page.

![Headphones page](assets/headphones.png)

## How it works

```
apps ─► process tap (source muted) ─► per-app volume ─► preamp ─► correction ─► sound EQ ─► effects ─► balance, limiter ─► output device
apps in a call ─────────────────────────────── not tapped, play unprocessed ──────────────────────────────────────────────► output device

eqx daemon ◄── unix socket (requests, pushed state events) ──► menu bar app, editor, TUI, CLI
```

The daemon captures system audio with Core Audio process taps and a private aggregate device, runs it through the DSP chain in Rust, and plays the result to the real output device. Core Audio listeners tell it when the default output, the device list, the sample rate or the set of playing apps changes (slow polling stays as a fallback). It then builds the new graph while the old one keeps playing, swaps them and fades in. It follows the system default output and switches the correction with it.

| Path | Contents |
|---|---|
| `crates/eqx-dsp` | Filters, EQ chain, effects, spectrum; `oversample.rs` is the 4x oversampler for the exciter and tube |
| `crates/eqx-engine` | Core Audio tap and aggregate device (`lib.rs`), property listeners (`watch.rs`), rebuild planning (`plan.rs`), call detection (`calls.rs`), permission check (`perm.rs`) |
| `crates/eqx` | Daemon, socket protocol, CLI (`cli.rs`), TUI, AutoEq and Spinorama clients, Equalizer APO import and export (`apo.rs`) |
| `crates/eqx-ui` | SwiftUI menu bar app and editor window |
| `justfile` / `scripts/` | Builds, signs, installs, and packages `eqx.app` (`.dmg` / `.zip`) |

State lives in `~/.config/eqx`: `current.json`, `eq_slots.json`, `eq_preset_slots.json`, `current_preset`, `current_fx_preset`, `presets/eq/`, `presets/fx/` (legacy presets are backed up in `presets/legacy-backup/`), `corrections.json`, `correction_library.json`, `device_profiles.json`, `device_fx_profiles.json`, `apps.json`, `app_sounds.json`, `irs/`, `daemon.json` (calls passthrough, outputs eqx is off for, fallback presets, master volume per output, preset order), `ui.toml` (accent, colour coding, TUI theme), `autoeq_index.md` and `spinorama_index.json` (cached search indexes), `daemon.log` and `daemon.log.1` (when started at login), `eqx-tui.command` (written by the app to open the TUI), `ui.lock`, and the socket.

## Development

```sh
just test                    # cargo test --workspace
just lint                    # cargo clippy --all-targets -- -D warnings
just build                   # build target/eqx.app without installing
just dev                     # fast dev build (debug Rust + optimized DSP, Swift -Onone)
just install-dev             # fast dev build and install
just package                 # build universal .dmg, .zip, and checksums in target/dist/
```

[STATUS.md](STATUS.md) lists what has been tested on real hardware and what has not.

## Known limits

- eqx doesn't install an audio driver, so it can't appear as its own output device in System Settings, and it can't EQ your microphone for other apps.
- Rebuilding the audio graph (an app starts playing, the output or its sample rate changes) builds the new graph before the old one stops and fades in. A short gap is still possible.
- Latency is the limiter lookahead (3 ms plus 6 samples for true-peak detection) plus 64 samples reserved for the oversampled effects, about 4.5 ms at 48 kHz, on top of the device buffers. It stays the same whether or not those effects are on. Only as many exciter and tube effects as fit that budget (two) run oversampled; extra ones run at 1x.
- Dolby Atmos and other object audio reach the tap as stereo. Apple's Spatial Audio head tracking is not available.
- Bypass, A/B, EQ, preamp, balance and correction changes, adding or removing bands, toggling effects and effect levels fade over about 15 ms.
- Per-app volume handles up to 8 apps. The effect chain holds up to 16 effects, including up to 4 Audio Units.
- Call detection treats any app that records and plays at the same time for a second as a call. DAWs, OBS and similar apps then play unprocessed. Turn it off with `eqx calls off`.
- The permission check uses a private, undocumented macOS (TCC) call. When it can't tell, a tap that stays silent for 2 s while other apps play is reported as no permission. Real audio from the tap always overrides it.
- If an app holds the output open while playing silence, the watchdog may rebuild the engine (at most every 30 s, backing off to 10 min).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The app icon wordmark uses [Departure Mono](https://departuremono.com), licensed under the SIL Open Font License 1.1 (`crates/eqx-ui/Resources/DepartureMono-LICENSE.txt`). Headphone measurements are downloaded at runtime from the [AutoEq](https://github.com/jaakkopasanen/AutoEq) project.
