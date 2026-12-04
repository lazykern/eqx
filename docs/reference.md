# eqx reference

## Menu bar

The header has the on/off switch and an output meter; while comparing it shows A, B and Stop, and while holding it shows "Hearing original". Below it: the current output (a submenu with the outputs and Headphone Correction), the EQ preset and the effects preset (each with an "All … Presets" submenu where you choose which presets show in the menu), effect toggles and Add Effect, app volumes, then Open eqx… (⌥ for Open eqx in Terminal), Restart eqx and Quit.

Global shortcuts: ⌃⌥⌘E turns eqx on or off, hold ⌃⌥⌘H to hear the original, ⌃⌥⌘B starts A/B compare or switches between A and B, ⌃⌥⌘↑/↓ adjusts master volume.

## Editor window

Tabs along the top, ⌘1 to ⌘5. A strip under them shows the active preset, the output and its correction, preamp (with Auto), balance, limiter ceiling, volume and an output meter. The bottom bar has A/B compare with Match loudness, and Hold for original.

- **EQ**: five slots, Simple (Bass, Mids and Treble), Graphic 10, 15 and 31, and Parametric, each keeping its own bands and preamp so switching is instant and lossless; only the selected one plays. Drag points on the graph, double-click to add a band, scroll over a band to change its Q, or switch to a table view. Editing a Simple or Graphic sound beyond what it can show moves it to Parametric; an EQ preset loads into its own type without touching effects.
- **Effects**: the chain in order with a live view of what each effect does, presets per effect, quick-start chains, and Audio Units.
- **Headphones**: the correction for the current output (strength, bass, tilt, keep my bass, export), saved corrections, search AutoEq headphones or Spinorama speakers, import a file; outputs with their own EQ and effects presets, outputs eqx leaves alone, and the fallback presets.
- **Apps**: per-app volume and mute, and per-app sound (switch presets when an app plays or comes to the front).
- **Settings**: accent colour, colour coding, graphic EQ compensation, graph grid, start at login, calls passthrough, audio engine, setup assistant, backup & restore, keyboard shortcuts.

## Terminal UI

`eqx tui`. Tabs: EQ, FX, Apps, Presets, Headphones. `?` lists every key for the current tab and `:` opens a fuzzy command palette.

| Keys | Action |
|---|---|
| `j`/`k`, `h`/`l` | select, adjust (Shift for coarse steps; swapped in the graphic fader view) |
| Enter, Space, `dd` | type a value, toggle, delete |
| `a`, `yy`/`Y` | add, copy and paste (EQ and FX) |
| `T`, `:eq <type>`, `:bands 10\|15\|31` | EQ type |
| `A`, `C`, `O` | A/B compare, copy to the other slot, hold the original |
| `:compare off`, `:compare with <preset>` | end compare, compare with a preset |
| Ctrl-d/u | scroll |

Headphones tab: `/` searches AutoEq, `c` picks a saved correction, `i` imports a file, Space turns it on or off, `dd` clears it, `h`/`l` strength, `[`/`]` bass shelf, `{`/`}` tilt, `K` keeps the headphones' own bass, `B` binds a preset to the output, `X` leaves the output unprocessed.

## CLI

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

Names (outputs, apps, presets, saved corrections) match on any unique part, case-insensitively. Bands are numbered from 1; `--band` one past the last adds a band. `--transient` applies a change live without saving it. `--json` prints the daemon's raw response. Exit codes: 0 ok, 1 the request failed, 2 usage error, 3 the daemon isn't running.

`eqx status` shows the engine state and any apps in a call; `eqx watch` prints state changes as they happen. `eqx daemon doctor` checks that capture works. `eqx daemon selftest` measures the gain of the EQ, preamp and filters with a tone, and `eqx daemon apptest` checks per-app volume; both need the daemon stopped.

Shell completions (`bash`, `zsh`, `fish`, `elvish`, `powershell`):

```sh
eqx completions fish > ~/.config/fish/completions/eqx.fish
eqx completions zsh > "${fpath[1]}/_eqx"
eqx completions bash > ~/.local/share/bash-completion/completions/eqx
```

## Importing files

`correction import` reads `ParametricEQ.txt`, Equalizer APO / Peace `config.txt` and REW filter files. Equalizer APO import reads `Preamp`, `Filter` (PK, PEQ, Modal, LP, LPQ, HP, HPQ, BP, NO, AP, LS, LSC, HS, HSC with Q, `BW Oct` or a dB/oct slope), `GraphicEQ` (fitted with up to 31 peak filters, up to 16 kHz) and `Channel: L|R|1|2|all`. `Include` is followed for file imports (up to 8 levels). `Convolution` becomes a convolver effect when imported as a preset. `Device`, `Stage` and `If`/`Else`/`EndIf` are reported and ignored, so the filters after them always apply. `Delay`, `Copy`, `Eval`, custom IIR and inline expressions are skipped with a warning naming the line. `--format apo` exports at full precision with per-channel bands.

## Files

State lives in `~/.config/eqx`: `current.json`, `eq_slots.json`, `eq_preset_slots.json`, `current_preset`, `current_fx_preset`, `presets/eq/`, `presets/fx/` (legacy presets are backed up in `presets/legacy-backup/`), `corrections.json`, `correction_library.json`, `device_profiles.json`, `device_fx_profiles.json`, `apps.json`, `app_sounds.json`, `irs/`, `daemon.json` (calls passthrough, outputs eqx is off for, fallback presets, master volume per output, preset order), `ui.toml` (accent, colour coding, TUI theme), `autoeq_index.md` and `spinorama_index.json` (cached search indexes), `daemon.log` and `daemon.log.1` (when started at login), `eqx-tui.command`, `ui.lock`, and the socket.

## Source layout

| Path | Contents |
|---|---|
| `crates/eqx-dsp` | Filters, EQ chain, effects, spectrum; `oversample.rs` is the 4x oversampler for the exciter and tube |
| `crates/eqx-engine` | Core Audio tap and aggregate device (`lib.rs`), property listeners (`watch.rs`), rebuild planning (`plan.rs`), call detection (`calls.rs`), permission check (`perm.rs`) |
| `crates/eqx` | Daemon, socket protocol, CLI (`cli.rs`), TUI, AutoEq and Spinorama clients, Equalizer APO import and export (`apo.rs`) |
| `crates/eqx-ui` | SwiftUI menu bar app and editor window |
| `justfile` / `scripts/` | Builds, signs, installs, and packages `eqx.app` (`.dmg` / `.zip`) |

The daemon captures system audio with Core Audio process taps and a private aggregate device, runs it through the DSP chain in Rust, and plays the result to the real output device. Core Audio listeners tell it when the default output, the device list, the sample rate or the set of playing apps changes; it builds the new graph while the old one keeps playing, swaps them and fades in.

## Known limits

- No audio driver, so eqx can't appear as its own output device, and it can't EQ your microphone for other apps.
- Rebuilding the audio graph (an app starts playing, the output or its sample rate changes) fades in, but a short gap is still possible.
- Latency is about 4.5 ms at 48 kHz on top of the device buffers: the limiter lookahead (3 ms plus 6 samples for true-peak detection) plus 64 samples reserved for oversampled effects. Only two exciter or tube effects run oversampled; extra ones run at 1x.
- Dolby Atmos and other object audio reach the tap as stereo. Spatial Audio head tracking is not available.
- Changes fade over about 15 ms.
- Per-app volume handles up to 8 apps. The effect chain holds up to 16 effects, including up to 4 Audio Units.
- Call detection treats any app that records and plays at the same time for a second as a call, so DAWs and OBS play unprocessed. Turn it off with `eqx calls off`.
- The permission check uses a private macOS (TCC) call. When it can't tell, a tap that stays silent for 2 s while other apps play is reported as no permission.
- If an app holds the output open while playing silence, the watchdog may rebuild the engine (at most every 30 s, backing off to 10 min).
