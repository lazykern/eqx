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

## Follow-up Updates on `main`

- **Titlebar & Menu Bar Lifecycle Fixes:**
  - Integrated TE (`44pt`) and Native (`52pt`) headers into the macOS titlebar with vertically centered traffic lights (`layoutTrafficLights()`), aligned sidebar collapse control, and drag-to-move regions (`TeShellView`, `NativeShellView`, `main.swift`).
  - Fixed TE borderless `NSPanel` dropdown sizing (`NSHostingView` with explicit frame and live screen anchor lookup) so dropdowns render full-sized menus instead of collapsing (`TeTheme`).
  - Removed live-rebuild timer inside `StatusMenuController` so the menu bar popup no longer collapses into a blank box while open, fixed `Open eqx…` window activation ordering, added a per-`HOME` `flock` single-instance guard with `DistributedNotificationCenter` window wake, and fixed bundle/Spotlight launches (`daemon::run_bundle()` + `--open`) so opening `eqx.app` reveals/opens the window even when the daemon is already running.
- **EQ Type Picker (`te-v13` / `native-v8`):**
  - Replaced Sound page mode segments and the separate Graphic band-count control with `"EQ type  <active>  Change…"` and an explicit 5-row picker (`Simple`, `Graphic 10`, `Graphic 15`, `Graphic 31`, `Parametric`) showing descriptions, neutral checkmark on the playing type, `"flat"` on empty/all-0 dB slots, and one-step labeled undo (`Edit > Undo Switch to …`, TE toast with `Undo`, Native inline fade status line).
  - Updated preset labels to `"EQ preset"` with type tags in-window and in the menu bar; menu bar now displays read-only `"EQ type: …"` with no type switch; `View > Change EQ Type…` and Command Palette open the picker; TUI `T` / `:eq` opens `Modal::EqTypePicker` instead of cycling and displays preset type tags.
- **Menu Bar Wording & Reorderable Preset Lists (`te-v14`/`te-v15` & `native-v9`/`native-v10`, `PROTO_VERSION = 4`):**
  - Persisted per-kind menu bar preset order (`eq_menubar_presets`, `fx_menubar_presets`) and user preset order (`eq_user_order`, `fx_user_order`) in daemon prefs (`SetPresetOrder` / `daemon.json`), migrating legacy user-defaults pins cleanly.
  - Renamed all user-visible `"Pin"`/`"Pinned"` references to menu bar wording (`"Show in menu bar"` / `"In menu bar"`, `"In the menu bar"` section, `"Show in Menu Bar"`, `"<name> added to the menu bar"` / `"removed from the menu bar"`) and replaced the pin icon with a drag grip.
  - Made both `"In the menu bar"` and `"Yours"` sections reorderable (drag + `Option+Up`/`Option+Down` + VoiceOver announcement + one undo step), appended new saved/imported presets to the end of `Yours` (preserving position and menu bar state on overwrite), and kept `"Built in"` stably sorted by EQ type (`Simple` -> `Graphic 10` -> `Graphic 15` -> `Graphic 31` -> `Parametric`).
- **Latest Verification & Install:**
  - `swiftc -typecheck -parse-as-library -target arm64-apple-macosx14.2 ... crates/eqx-ui/*.swift`: passed (exit 0).
  - `cargo clippy --all-targets -- -D warnings`: passed (exit 0).
  - `cargo test --workspace`: passed (`eqx`: 167 passed, 1 ignored; `eqx-dsp`: 77 passed, 1 ignored; `eqx-engine`: 34 passed; 0 failed).
  - `./bundle.sh install`: built universal (`arm64` + `x86_64`) `target/eqx.app` and installed `~/Applications/eqx.app` and `~/.local/bin/eqx` (exit 0).
  - **Settings > Audio engine Stop/Start fix:** Updated `TeSettingsPage` (`Stop engine` / `Start engine`) and `NativePages` (`Stop Engine` / `Start Engine`) to show sample rate in `kHz` (`"Running at 48 kHz."` / `"Stopped."`) and stop/start the daemon via `EqxStore.stopEngine()` without exiting the UI app (`DaemonLauncher.keepAliveOnDaemonStop`) or changing Start at login, keeping Settings reachable when stopped (`!engineReady && page != .settings`) while keeping `Restart eqx` only in the error banner.
  - **Spotlight / Finder bundle launch fix (`crates/eqx/src/daemon.rs`):** `run_bundle()` now wakes an existing daemon's UI (`launch_ui`) or spawns `eqx run` detached (`EQX_OPEN_WINDOW=1`) and exits `0` immediately so macOS LaunchServices does not track the headless `eqx` bundle binary as an active app swallowing `kAEReopenApplication` events. Verified in isolated `HOME=/tmp/eqx-verify-open`: both first launch and second launch exit `0` immediately with a single `eqx-ui --agent --managed --open`, and `daemon quit` exits cleanly.
  - **Daemon CLI lifecycle, duplicate-supervisor guard, and text-editing shortcuts:** Added `eqx daemon start|stop|restart|status` (keeping `quit` as a hidden alias) with `process_group(0)` detachment and updated `proto.rs` start hint; removed duplicate `supervise_menubar_ui` fallback in `daemon::run_impl` and added automatic running-daemon restart to `./bundle.sh install`; guarded global key monitors (`TeShellView.swift`, `NativeShellView.swift`, `TeOverlays.swift`) and Edit menu `Undo`/`Redo` (`main.swift`) when typing in an `NSTextView` so `⌘⌫`, `⌘Z`/`⌘⇧Z`, `⌘B`/`⌘I`/`⌘1..5`/`⌘,`, and `⌥↑`/`⌥↓` don't hijack text editing. Verified `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` (`167` `eqx`, `77` `eqx-dsp`, `34` `eqx-engine`, `0` failed), `./bundle.sh install`, cross-shell daemon survival (`daemon status`), and isolated `HOME=/tmp/eqx-verify-cli` lifecycle smoke tests (`start`/`status`/`restart`/`stop`).
  - Isolated live verification (`HOME=/tmp/eqx-verify-v15`, cleaned up afterwards): confirmed single-instance + bundle launch wakes the running agent without spawning a second `eqx-ui`, and visually inspected live TE/Native titlebar alignment, Sound page, and TE Manage Presets (`In the menu bar` / `Yours` / `Built in`).

- **Built-in preset curation:** Added Pop and Bass reduction EQ curves and retired the redundant flat Simple preset, speaker-specific EQs, Loudness, Gaming, and Lo-Fi. The seven built-in effect presets each combine two or three effects. Crossfeed and other individual effects are still available in Add Effect. Saved user presets are unchanged; output bindings to retired built-ins need to be reassigned.

- **Independent processing switches (protocol v5):** Sound and Effects can each bypass their own processing without clearing presets or settings. EQ bypass includes the EQ preamp but leaves headphone correction in place. Effects bypass preserves each effect's own switch. Global bypass still plays the original audio.

## Not Done / Notes

- `screencapture` / `orca computer` window capture returned `screen_locked` because the host display was locked, so visual screenshot verification used an offscreen `NSHostingView.cacheDisplay` runner bound live to the isolated daemon instead of on-screen interaction.
- The user's installed `~/Applications/eqx.app` and `~/.local/bin/eqx` were intentionally left untouched (`./bundle.sh install` was not run).
