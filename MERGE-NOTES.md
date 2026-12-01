# Merge Notes (`te-build` -> `main`)

Merged `te-build` into `main` via fast-forward (`9542ee6..ce3b292`).

## What Merged

- **Daemon & Preset Model (`b8e2706`, `94d32cb`, `0f13ea3`, `0eca454`, `19c8389`):**
  - Split presets into EQ (`eq_preset`) and effect (`fx_preset`) presets with migration, per-type preamp & band slots (`EqModel`, `EqPresetSlots`), graphic compensation default on, per-output EQ + FX bindings, and CLI updates.
  - Editing keeps the loaded preset name in its slot until `Reset` or `Copy to Parametric` clears it.
- **TUI (`5b4a809`):**
  - Separate EQ and effect preset pickers, per-type preamp undo, and per-output FX bindings.
- **Swift App Logic (`422ebb8`, `94d32cb`, `95032fd`):**
  - Proto v3 decoding/encoding, EQ and FX pin lists, `EqxStore` intents/actions shared across UIs, ParametricEQ.txt export/preview, and A/B compare snapshots across EQ types/slots/effects.
- **Console UI (`e6176ec`, `a5088b7`, `ce3b292`):**
  - Selected via `ui = "te"` in `~/.config/eqx/ui.toml` (or `--ui te` / `EQX_UI=te`). Now the default (`ce3b292`) after covering every page (`TeShellView`, `TeSoundPage`, `TeEffectsPage`, `TeHeadphonesPage`, `TeAppsPage`, `TeSettingsPage`, `TeOverlays`, `TeTheme`).
  - Uses Departure Mono typography, borderless `NSPanel` dropdowns, fixed `#FFB340` clip and >3 dB uncompensated graphic actual readouts, and menu bar EQ + Effects sections (`MenuViews`, `StatusMenu`).
- **Native macOS UI (`56cb18e`, `a5088b7`):**
  - Selected via `ui = "native"` in `~/.config/eqx/ui.toml` (or `--ui native` / `EQX_UI=native`) with `NativeTheme`, `NativeShellView`, `NativeSoundPage`, and `NativePages`.
  - Follows system light/dark appearance (`#A84300` amber text in light mode, `#FFB340` in dark mode), collapsible sidebar, inspector panel (`⌥⌘I`), and More menu.
- **Classic UI fallback:**
  - Still selectable via `ui = "classic"` in `~/.config/eqx/ui.toml` or `--ui classic`.

## Verification Summary (on `ce3b292`)

- `swiftc -typecheck -parse-as-library -target arm64-apple-macosx14.2 ... crates/eqx-ui/*.swift`: passed (exit 0).
- `cargo clippy --all-targets -- -D warnings`: passed (exit 0).
- `cargo test --workspace`: passed (`eqx`: 166 passed, 1 ignored; `eqx-dsp`: 77 passed, 1 ignored; `eqx-engine`: 34 passed; 0 failed).
- `./bundle.sh`: built universal (`arm64` + `x86_64`) `target/eqx.app` cleanly without installing to `~/Applications` or `~/.local/bin`.
- UI screenshot comparison: verified TE (`te-v12.html`) and Native dark/light (`native-v7.html`) pages rendered via `NSHostingView` connected live to an isolated daemon (`HOME=/tmp/eqx-verify-home`, cleaned up afterwards).

## Not Done / Notes

- `screencapture` / `orca computer` window capture returned `screen_locked` because the host display was locked, so visual screenshot verification used an offscreen `NSHostingView.cacheDisplay` runner bound live to the isolated daemon instead of on-screen interaction.
- The user's installed `~/Applications/eqx.app` and `~/.local/bin/eqx` were intentionally left untouched (`./bundle.sh install` was not run).
