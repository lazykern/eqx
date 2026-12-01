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
- **Fair comparisons.** A/B compare matches loudness, so the louder setting doesn't win just for being louder. Hold to hear the original at any time.
- **Scriptable.** A CLI, a terminal UI and a JSON socket API alongside the menu bar app.

## What it does

- EQ for everything your Mac plays: simple presets, a 10-band graphic EQ, or a parametric EQ with up to 64 bands and 8 filter types
- Headphone correction from [AutoEq](https://github.com/jaakkopasanen/AutoEq) measurements (about 5,000 models) or an imported `ParametricEQ.txt` or Equalizer APO config, kept separate from your sound presets
- Import and export [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) `config.txt` files (the format AutoEq, Peace and MacEQ share) as presets or corrections; unsupported lines are reported, not dropped silently
- Effects: loudness compensation, compressor, bass enhancer, crossfeed, stereo widener
- Preamp up to +24 dB with a limiter, balance, per-app volume
- Live spectrum, level-matched A/B compare, press-and-hold to hear the original
- A menu bar menu, an editor window, a terminal UI, and a CLI, all talking to one background daemon

## Requirements

- macOS 14.2 or later (Core Audio process taps)
- Apple Silicon or Intel (`bundle.sh` builds a universal app; set `EQX_ARCHS=arm64` to build one architecture)
- Rust toolchain with the `aarch64-apple-darwin` and `x86_64-apple-darwin` targets, and the Xcode command line tools (`swiftc`, `codesign`, `iconutil`)

## Install

```sh
git clone https://github.com/lazykern/eqx
cd eqx
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./bundle.sh install          # builds and copies eqx.app to ~/Applications and the CLI to ~/.local/bin/eqx
eqx autostart on             # start at login (optional)
open -n ~/Applications/eqx.app --args run
```

On first launch macOS asks once for **System Audio Recording** permission.

The build is signed with a local certificate named `eqx-dev` if your login keychain has one, otherwise ad-hoc. Ad-hoc signatures change on every build, so macOS asks for the permission again after each rebuild. To avoid that, create the certificate once:

```sh
mkdir -p .sign && cd .sign
openssl req -x509 -newkey rsa:2048 -keyout k.pem -out c.pem -days 3650 -nodes -subj "/CN=eqx-dev" \
  -addext keyUsage=critical,digitalSignature -addext extendedKeyUsage=critical,codeSigning
/usr/bin/openssl pkcs12 -export -inkey k.pem -in c.pem -out eqx-dev.p12 -passout pass:eqx
security import eqx-dev.p12 -k ~/Library/Keychains/login.keychain-db -P eqx -T /usr/bin/codesign
cd ..
```

`.sign/` is git-ignored.

## Using it

**Menu bar.** Turn eqx on or off, pick the output, headphone correction and preset, toggle effects, and set app volumes. ⌃⌥⌘E turns eqx on or off from anywhere.

**Editor window** (Open eqx… in the menu):

- Sound: Simple (presets plus Bass, Mids and Treble sliders, each owning one tone band), Graphic (a 10-band fader editor for 10-band curves, with a lossy convert for others) and Parametric (every band, tone bands included, fully editable)
- Effects
- Headphones & Outputs
- App Volume

**Terminal UI.** Run `eqx tui`. The full editor works from the keyboard or mouse, with a live spectrum and meters. Tabs: EQ, FX, Apps, Presets, and Headphones (outputs and headphone correction: search AutoEq with `/`, pick a saved correction with `c`, import a `ParametricEQ.txt` with `i`, Space turns it on or off, `dd` clears it). Keys are the same across tabs: `j`/`k` select, `h`/`l` adjust (Shift for coarse steps), Enter types a value, Space toggles, `a` adds, `dd` deletes, `yy`/`Y` copy and paste, Ctrl-d/u scroll. `A` switches A/B compare (level-matched; `:compare off` ends it), `C` stores the current sound in the other slot, and `O` holds the original until you press it again. `:` opens a fuzzy command palette and `?` lists every key for the current tab.

![Terminal UI](assets/tui.png)

**CLI.** Run `eqx` for help, `eqx <command> --help` for details.

```
eqx on | off | toggle | status
eqx preset      list | load <name> [--eq|--fx] | save <name> | rm <name>
                | export [name] [--format parametric|apo] | import <config.txt> [--name <preset>]
eqx eq          get | set [--preamp DB] [--auto-preamp on|off] [--balance X] [--limiter DB] [--band I:gain=..,freq=..,q=..,type=..]...
                | patch '<json>' | response <hz>...
eqx fx          list | on <effect> | off <effect>
eqx output      list | use <name> | bind <preset> [--output <name>] | unbind [--output <name>] | profiles
eqx correction  list | use <saved> | off | search <model> | apply <model> [n] | import <ParametricEQ.txt|config.txt>
                | export [--output <name>] | save <model> [n] [--as <preset>] | forget <saved>
eqx app         list | vol <app> <50%|0.5> | reset <app>
eqx daemon      run | quit | doctor | selftest | apptest
eqx tui | ui | autostart on|off|status | completions <shell> | raw '<json request>'
```

Equalizer APO import reads `Preamp`, `Filter` (PK, PEQ, Modal, LP, LPQ, HP, HPQ, BP, NO, AP, LS, LSC, HS, HSC with Q, `BW Oct` or a dB/oct slope), `GraphicEQ` (fitted with up to 31 peak filters, up to 16 kHz) and `Channel: L|R|all`. Other commands (`Include`, `Device`, `Convolution`, `Delay`, `Copy`, `Stage`, `If`, `Eval`, custom IIR) are skipped with a warning naming the line. `--format apo` exports at full precision with per-channel bands.

Names (outputs, apps, presets, saved corrections) match on any unique part, case-insensitively. Bands are numbered from 1. `--json` prints the daemon's raw response. Exit codes: 0 ok, 1 the daemon rejected the request, 2 usage error, 3 the daemon isn't running.

Shell completions:

```sh
eqx completions fish > ~/.config/fish/completions/eqx.fish
eqx completions zsh > "${fpath[1]}/_eqx"                    # or any directory in $fpath
eqx completions bash > ~/.local/share/bash-completion/completions/eqx
```

`eqx daemon doctor` checks that capture works. `eqx daemon selftest` plays a tone and measures the gain of the EQ, preamp and filters.

## Headphone correction

Every headphone model colors the sound in its own way. A correction uses a lab measurement of your model to flatten that, so your headphones sound closer to a neutral reference and presets sound similar on any pair. It is optional: fit (especially with in-ears) and unit-to-unit variation change how well it works, and you may prefer your headphones as they are.

Corrections are saved per output and are never changed by loading or saving a preset. macOS reports any wired headphones in the same jack or adapter as the same output, so when you swap pairs, pick the new pair under Headphone Correction in the menu or on the Headphones page.

![Headphones page](assets/headphones.png)

## How it works

```
system audio ─► process tap (source muted) ─► correction ─► sound EQ ─► effects ─► preamp, balance, limiter ─► output device
                                                    ▲
                     eqx daemon ◄── unix socket ◄── menu bar app, editor, TUI, CLI
```

The daemon captures system audio with a Core Audio process tap and a private aggregate device, runs it through the DSP chain in Rust, and plays the result to the real output device. It follows the system default output and switches the correction with it.

| Path | Contents |
|---|---|
| `crates/eqx-dsp` | Filters, EQ chain, effects, spectrum |
| `crates/eqx-engine` | Core Audio tap, aggregate device |
| `crates/eqx` | Daemon, socket protocol, CLI, TUI, AutoEq client |
| `crates/eqx-ui` | SwiftUI menu bar app and editor window |
| `bundle.sh` | Builds and signs `eqx.app` |

State lives in `~/.config/eqx`: `current.json`, `presets/`, `corrections.json`, `correction_library.json`, `device_profiles.json`, `apps.json`, and the socket.

## Development

```sh
cargo test --workspace
./bundle.sh                  # build target/eqx.app without installing
```

[STATUS.md](STATUS.md) lists what has been tested on real hardware and what has not.

## Known limits

- eqx doesn't install an audio driver, so it can't appear as its own output device in System Settings, and it can't EQ your microphone for other apps.
- Rebuilding the audio graph (an app starts playing, the output changes) causes a short dropout.
- Dolby Atmos and other object audio reach the tap as stereo. Apple's Spatial Audio head tracking is not available.
- Bypass, A/B, EQ, preamp, balance and correction changes, adding or removing bands, toggling effects and effect levels fade over about 15 ms.
- Per-app volume handles up to 8 apps.
- If an app holds the output open while playing silence, the watchdog may rebuild the engine (at most every 30 s, backing off to 10 min).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The app icon wordmark uses [Departure Mono](https://departuremono.com), licensed under the SIL Open Font License 1.1 (`crates/eqx-ui/Resources/DepartureMono-LICENSE.txt`). Headphone measurements are downloaded at runtime from the [AutoEq](https://github.com/jaakkopasanen/AutoEq) project.
