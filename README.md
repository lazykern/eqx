<p align="center">
  <img src="assets/icon.png" width="128" alt="eqx icon">
</p>

<h1 align="center">eqx</h1>

<p align="center">A free, open-source system-wide equalizer and audio effects for macOS,<br>with a menu bar app, an editor window, a terminal UI and a CLI.</p>

> [!WARNING]
> eqx is unstable. It is a personal project under active development: expect bugs, audio dropouts, and breaking changes to the config files and the socket protocol between versions. There are no prebuilt releases yet; you build it from source.

<p align="center">
  <img src="assets/eqx.gif" width="640" alt="eqx editor window with live spectrum">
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
- Two separate preset kinds: EQ presets (EQ type, bands, preamp) and Effect presets (effects chain), never mixed; both can be bound per output or set as fallbacks
- Headphone correction from [AutoEq](https://github.com/jaakkopasanen/AutoEq) measurements (about 5,000 models) or an imported `ParametricEQ.txt` or Equalizer APO config, kept separate from your sound presets, with strength, bass shelf, tilt and keep-bass adjustments
- Import and export [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) `config.txt` files (the format AutoEq, Peace and MacEQ share) as presets or corrections; unsupported lines are reported, not dropped silently
- Effects: loudness compensation, compressor, bass enhancer, crossfeed, stereo widener, exciter and tube saturation (both 4x oversampled), speaker boost, de-esser, room reverb, auto gain, stereo utility, convolver (IR), and macOS Audio Units
- Preamp up to +24 dB with a limiter, balance, per-app volume
- Live spectrum, level-matched A/B compare, hold to hear the original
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

**Menu bar.** Turn eqx on or off, pick the output, headphone correction and preset, toggle effects, and set app volumes. Shortcuts that work from anywhere: ⌃⌥⌘E turns eqx on or off, hold ⌃⌥⌘H to hear the original, ⌃⌥⌘B starts A/B compare or switches between A and B, and ⌃⌥⌘↑/↓ adjusts master volume.

**Editor window** (Open eqx… in the menu):

- Sound: three EQ types, each keeping its own bands and preamp so switching is instant and lossless; only the selected one plays. Simple (Bass, Mids and Treble sliders), Graphic (10, 15 or 31 faders) and Parametric (any bands, fully editable). Editing a Simple or Graphic sound beyond what it can show moves it to Parametric; an EQ preset loads into its own type without touching effects
- Effects
- Headphones & Outputs
- App Volume
- Settings (accent colour, fallback presets, graphic compensation, calls passthrough, backup & restore, start at login)

**Terminal UI.** Run `eqx tui`. The full editor works from the keyboard or mouse, with a live spectrum and meters. Tabs: EQ, FX, Apps, Presets, and Headphones (outputs and headphone correction: search AutoEq with `/`, pick a saved correction with `c`, import a `ParametricEQ.txt` with `i`, Space turns it on or off, `dd` clears it, `h`/`l` set the strength, `[`/`]` the bass shelf, `{`/`}` the tilt, `K` keeps the headphones' own bass). Keys are the same across tabs: `j`/`k` select, `h`/`l` adjust (Shift for coarse steps), Enter types a value, Space toggles, `a` adds, `dd` deletes, `yy`/`Y` copy and paste, Ctrl-d/u scroll. In the graphic fader view `h`/`l` select and `j`/`k` adjust. `T` opens the EQ type picker (Simple, Graphic 10/15/31, Parametric; each keeps its own bands), `:eq <type>` and `:bands 10|15|31` pick one. `A` switches A/B compare (level-matched; `:compare off` ends it, `:compare with <preset>` loads a preset into the other slot), `C` copies the current sound to the other slot, and `O` holds the original until you press it again. `:` opens a fuzzy command palette and `?` lists every key for the current tab.

![Terminal UI](assets/tui.png)

**CLI.** Run `eqx` for help, `eqx <command> --help` for details.

```
eqx on | off | toggle | status | watch
eqx hold        on | off
eqx compare     a | b | off | copy a|b | with <preset> [--kind eq|fx]
eqx volume      [<dB|+dB|-dB|up|down|reset>]
eqx meter       [--lufs] [--reset]
eqx preset      list [--kind eq|fx] | load <name> [--kind eq|fx] | save <name> [--kind eq|fx] | rm <name> [--kind eq|fx]
                | export [name] [--format parametric|apo] [--kind eq|fx] | import <file> [--name <preset>] [-f] [--kind eq|fx]
eqx eq          get | set [--preamp DB] [--auto-preamp on|off] [--graphic-compensation on|off] [--balance X] [--limiter DB] [--band I:gain=..,freq=..,q=..,type=..]... [--transient]
                | patch '<json>' | reset [--scope eq|effects|all] | response <hz>...
                | type [simple|graphic10|graphic15|graphic31|parametric] [--copy-to-parametric]
eqx fx          list | on <effect> | off <effect>
eqx au          list | add <subtype> <manufacturer>
eqx ir          list | import <file> [--name <name>] [-f] | rm <name> | export-eq <out.wav> [--no-correction] [--rate HZ] [--frames N]
eqx output      list | use <name> | bind <preset> [--kind eq|fx] [--output <name>] | unbind [--kind eq|fx] [--output <name>] | off|on [--output <name>] | fallback <preset>|none [--kind eq|fx] | profiles
eqx correction  list | show [--output <name>] | use <saved> | off | forget <saved>
                | adjust [--strength %] [--bass DB] [--tilt DB] [--keep-bass on|off] [--reset]
                | search <model> | apply <model> [n] | save <model> [n] [--as <preset>]   (add --speaker for Spinorama speakers)
                | import <ParametricEQ.txt|config.txt> [--name <name>] | export [--output <name>]
eqx speaker     search | apply | save   (alias for eqx correction … --speaker)
eqx app         list | vol <app> <50%|0.5> | reset <app>
eqx per-app     (alias rules) list | add <bundle_id> [--eq <preset>] [--fx <preset>] [--trigger playing|frontmost] | rm <bundle_id>
eqx backup      export <file.json> [--no-irs] | import <file.json> [-f]
eqx calls       [on | off | status]
eqx daemon      start | stop | restart | status | run | doctor | selftest | apptest
eqx tui | ui | autostart on|off|status | completions <shell> | raw '<json request>'
```

Equalizer APO import reads `Preamp`, `Filter` (PK, PEQ, Modal, LP, LPQ, HP, HPQ, BP, NO, AP, LS, LSC, HS, HSC with Q, `BW Oct` or a dB/oct slope), `GraphicEQ` (fitted with up to 31 peak filters, up to 16 kHz) and `Channel: L|R|all`. Other commands (`Include`, `Device`, `Convolution`, `Delay`, `Copy`, `Stage`, `If`, `Eval`, custom IIR) are skipped with a warning naming the line. `--format apo` exports at full precision with per-channel bands.

Names (outputs, apps, presets, saved corrections) match on any unique part, case-insensitively. Bands are numbered from 1; `--band` one past the last adds a band. `--transient` applies a change live without saving it. `--json` prints the daemon's raw response. Exit codes: 0 ok, 1 the daemon rejected the request, 2 usage error, 3 the daemon isn't running.

Shell completions:

```sh
eqx completions fish > ~/.config/fish/completions/eqx.fish
eqx completions zsh > "${fpath[1]}/_eqx"                    # or any directory in $fpath
eqx completions bash > ~/.local/share/bash-completion/completions/eqx
```

`eqx status` shows the engine state (running, starting, no permission, error) and any apps in a call. `eqx watch` prints state changes as they happen. `eqx daemon doctor` checks that capture works. `eqx daemon selftest` plays a tone and measures the gain of the EQ, preamp and filters; `eqx daemon apptest` checks per-app volume with two tones. Both need the daemon stopped.

## Headphone correction

Every headphone model colors the sound in its own way. A correction uses a lab measurement of your model to flatten that, so your headphones sound closer to a neutral reference and presets sound similar on any pair. It is optional: fit (especially with in-ears) and unit-to-unit variation change how well it works, and you may prefer your headphones as they are.

Corrections are saved per output and are never changed by loading or saving a preset. macOS reports any wired headphones in the same jack or adapter as the same output, so when you swap pairs, pick the new pair under Headphone Correction in the menu or on the Headphones & Outputs page.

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
| `crates/eqx` | Daemon, socket protocol, CLI (`cli.rs`), TUI, AutoEq client, Equalizer APO import and export (`apo.rs`) |
| `crates/eqx-ui` | SwiftUI menu bar app and editor window |
| `justfile` / `scripts/` | Builds, signs, installs, and packages `eqx.app` (`.dmg` / `.zip`) |

State lives in `~/.config/eqx`: `current.json`, `eq_slots.json`, `current_preset`, `current_fx_preset`, `presets/eq/`, `presets/fx/` (legacy presets are backed up in `presets/legacy-backup/`), `corrections.json`, `correction_library.json`, `device_profiles.json`, `device_fx_profiles.json`, `apps.json`, `app_sounds.json` (renamed from `app_rules.json` on first start), `irs/`, `daemon.json` (calls passthrough, outputs eqx is off for, fallback presets, menu bar preset order), `ui.toml` (accent, colour coding), `autoeq_index.md` (cached AutoEq index), `daemon.log` (when started at login), `eqx-tui.command` (written by the app to open the TUI), and the socket.

## Development

```sh
just test                    # cargo test --workspace
just build                   # build target/eqx.app without installing
just dev                     # fast dev build (debug Rust + optimized DSP, Swift -Onone)
just package                 # build universal .dmg, .zip, and checksums in target/dist/
```

[STATUS.md](STATUS.md) lists what has been tested on real hardware and what has not.

## Known limits

- eqx doesn't install an audio driver, so it can't appear as its own output device in System Settings, and it can't EQ your microphone for other apps.
- Rebuilding the audio graph (an app starts playing, the output or its sample rate changes) builds the new graph before the old one stops and fades in. A short gap is still possible.
- Latency is the limiter lookahead (3 ms) plus 64 samples reserved for the oversampled effects, about 4.3 ms at 48 kHz, on top of the device buffers. It stays the same whether or not those effects are on.
- Dolby Atmos and other object audio reach the tap as stereo. Apple's Spatial Audio head tracking is not available.
- Bypass, A/B, EQ, preamp, balance and correction changes, adding or removing bands, toggling effects and effect levels fade over about 15 ms.
- Per-app volume handles up to 8 apps.
- Call detection treats any app that records and plays at the same time for a second as a call. DAWs, OBS and similar apps then play unprocessed. Turn it off with `eqx calls off`.
- The permission check uses a private, undocumented macOS (TCC) call. When it can't tell, a tap that stays silent for 2 s while other apps play is reported as no permission. Real audio from the tap always overrides it.
- If an app holds the output open while playing silence, the watchdog may rebuild the engine (at most every 30 s, backing off to 10 min).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The app icon wordmark uses [Departure Mono](https://departuremono.com), licensed under the SIL Open Font License 1.1 (`crates/eqx-ui/Resources/DepartureMono-LICENSE.txt`). Headphone measurements are downloaded at runtime from the [AutoEq](https://github.com/jaakkopasanen/AutoEq) project.
