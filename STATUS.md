# Status

Capture uses a Core Audio process tap and a private aggregate device. No driver, no admin rights. The daemon is packaged as an .app so macOS gives it its own audio recording permission.

| Feature | Status |
|---|---|
| System-wide processing | Works; tested on built-in speakers, wired headphones and a Bluetooth headset |
| Preamp and limiter | Works, up to +24 dB |
| Balance | Works |
| HDMI / DisplayPort | Multichannel output handled; not tested on HDMI hardware. System volume keys do not change eqx's gain |
| Simple, Graphic (10/15/31-band) and Parametric EQ | Works; parametric up to 64 bands, 9 filter types |
| Headphone correction | Works; AutoEq search and apply, `ParametricEQ.txt` and Equalizer APO import, per output, saved headphone list. Strength, bass, tilt and keep-bass are unit-tested |
| Equalizer APO import and export | Unit-tested with sample configs |
| Spectrum | Works in the editor window and the TUI; includes pre-EQ trace, peak-hold, and note/dBFS hover readout |
| LUFS & true peak | Works (ITU-R BS.1770-4 M/S/I LUFS, 4x true peak, and LUFS reset); unit-tested and live in UI/TUI/CLI |
| Software master volume | Works per output (`eqx volume`, `⌃⌥⌘↑/↓`, UI slider); hardware-volume detection not yet tested on HDMI |
| App preset rules | Works (`eqx rules`, `app_rules.json`) for playing and frontmost apps; live in UI/TUI/CLI |
| `eqx://` URL scheme | Registered in `eqx.app` (`bypass`, `toggle`, `preset`, `volume`, `compare`, `open`) |
| Compressor, bass enhancer, crossfeed, widener, loudness | Works |
| Exciter, tube, speaker boost | Unit-tested; exciter and tube are 4x oversampled |
| A/B compare and hold | Works; now run by the daemon for the app, TUI and CLI, not yet re-tested on hardware |
| Per-app volume | Tested with separate processes; few real apps tested |
| Calls passthrough | Detection unit-tested; not tested with real call apps |
| Engine health in `eqx status` | Unit-tested |
| Menu bar app | Native menu from the Swift app; without it the daemon runs headless |

Out of scope: a virtual device in System Settings and microphone EQ. Both need a driver and admin rights.

## Not verified

- Sleep and wake: the engine stops before sleep and restarts about 1.5 s after wake, with retries. Only the state machine is unit-tested.
- Idle sleep while eqx runs and nothing plays (eqx now tells Core Audio that sleeping is allowed).
- Per-output off (e.g. an HDMI TV) and the fallback preset when outputs change.
- Core Audio listeners and make-before-break rebuilds on real output and app changes: whether the swap is gap-free.
- The fade-in after a rebuild.
- Rebuild when the output's sample rate changes.
- Calls passthrough with Zoom, Google Meet (browser helper processes) and FaceTime.
- Detection of a denied audio recording permission, which relies on a private TCC call.
- Per-app volume with browsers and other multi-process apps (helper processes may have their own bundle ids).
- HDMI and multichannel output, AirPods switching to the mic profile.
