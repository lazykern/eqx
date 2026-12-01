# Status

Capture uses a Core Audio process tap and a private aggregate device. No driver, no admin rights. The daemon is packaged as an .app so macOS gives it its own audio recording permission.

| Feature | Status |
|---|---|
| System-wide processing | Works; tested on built-in speakers, wired headphones and a Bluetooth headset |
| Preamp and limiter | Works, up to +24 dB |
| Balance | Works |
| HDMI / DisplayPort | Multichannel output handled; not tested on HDMI hardware. System volume keys do not change eqx's gain |
| Simple, 10-band and parametric EQ | Works; parametric up to 64 bands, 8 filter types |
| Headphone correction | Works; AutoEq search and apply, `ParametricEQ.txt` import, per output, saved headphone list |
| Spectrum | Works in the editor window and the TUI |
| AudioUnit hosting | In-process effect AUs only, tested with Apple's; no plugin windows |
| Room reverb | Algorithmic, 5 presets; not convolution |
| Compressor, bass enhancer, crossfeed, widener, loudness | Works |
| Per-app volume | Tested with separate processes; few real apps tested |
| Menu bar app | Native menu from the Swift app, with a plain Rust menu as fallback |

Out of scope: a virtual device in System Settings and microphone EQ. Both need a driver and admin rights.

## Not verified

- Behaviour after sleep and wake (the watchdog logic is unit-tested, not exercised on a real wake).
- Per-app volume with browsers and other multi-process apps (helper processes may have their own bundle ids).
- HDMI and multichannel output, AirPods switching to the mic profile.
- What happens when the audio recording permission is denied.
- Light mode in the Swift app.
