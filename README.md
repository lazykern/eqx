<p align="center">
  <img src="assets/icon.png" width="128" alt="eqx icon">
</p>

<h1 align="center">eqx</h1>

<p align="center">A free, open-source system-wide equalizer and audio effects for macOS,<br>with a menu bar app, an editor window, a terminal UI and a CLI.</p>

> [!WARNING]
> eqx is unstable: expect bugs, audio dropouts, and breaking changes between versions. There are no prebuilt releases yet; you build it from source.

<p align="center">
  <img src="assets/eqx.gif" width="720" alt="eqx editor window with live spectrum">
  &nbsp;
  <img src="assets/menu.png" width="200" alt="eqx menu bar menu">
</p>

## Features

- **No driver.** Uses the process taps built into macOS 14.2, so your real output stays selected and nothing is installed into the audio system.
- **EQ** for everything your Mac plays: Simple, Graphic (10, 15 or 31 bands) or Parametric (up to 64 bands).
- **Headphone correction** from [AutoEq](https://github.com/jaakkopasanen/AutoEq) or your own file, saved per output and never touched by presets.
- **Effects**: loudness, compressor, bass enhancer, crossfeed, widener, exciter, tube, speaker boost, de-esser, reverb, convolver, Audio Units and more.
- **Fair A/B compare** that matches loudness, and hold to hear the original.
- **Per-app** volume and presets, presets per output, Equalizer APO import and export.
- **Scriptable**: CLI, terminal UI and a JSON socket API, all in sync with the app.

## Install

Needs macOS 14.2+, a Rust toolchain, the Xcode command line tools and optionally [just](https://github.com/casey/just).

```sh
git clone https://github.com/lazykern/eqx
cd eqx
just setup-sign      # optional: local signing cert so macOS remembers audio permission
just install         # installs ~/Applications/eqx.app and ~/.local/bin/eqx
eqx autostart on     # optional: start at login
open ~/Applications/eqx.app
```

macOS asks once for **System Audio Recording** permission.

## Usage

- **Menu bar**: turn eqx on or off, pick output, correction and presets, toggle effects, set app volumes. ⌃⌥⌘E toggles eqx, hold ⌃⌥⌘H to hear the original.
- **Editor window**: EQ, Effects, Headphones, Apps and Settings.
- **Terminal UI**: `eqx tui`, press `?` for keys.
- **CLI**: `eqx --help`.

![Effects page](assets/effects.png)

![Headphones page](assets/headphones.png)

![Terminal UI](assets/tui.png)

See [docs/reference.md](docs/reference.md) for the full CLI, keyboard shortcuts, import formats, config files and known limits.

## How it works

```
apps ─► process tap ─► per-app volume ─► preamp ─► correction ─► EQ ─► effects ─► limiter ─► output
apps in a call ──────────────────── play unprocessed ─────────────────────────────────────► output

eqx daemon ◄── unix socket ──► menu bar app, editor, TUI, CLI
```

## Development

```sh
just test       # cargo test --workspace
just lint       # clippy
just dev        # fast dev build
just package    # universal .dmg and .zip in target/dist/
```

[STATUS.md](STATUS.md) lists what has been tested on real hardware.

## License

GPL-3.0-or-later. The icon wordmark uses [Departure Mono](https://departuremono.com) (SIL OFL 1.1). Headphone measurements come from [AutoEq](https://github.com/jaakkopasanen/AutoEq) at runtime.
