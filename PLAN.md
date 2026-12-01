# eqx status

Capture: Core Audio process tap + private aggregate device. No driver, no sudo. Packaged as .app for its own TCC identity.

## eqMac parity (source: eqMac README)

| eqMac feature | tier | status |
|---|---|---|
| System audio processing | free | done, tested on built-in speakers and a Bluetooth headset |
| Volume booster | free | done (preamp up to +24 dB, limiter) |
| Balance | free | done |
| HDMI / DisplayPort | free | multichannel output handled; not tested on HDMI hardware; system volume keys do not drive our gain |
| Basic EQ (bass/mids/treble) | free | done (built-in preset, 3 bands) |
| Advanced EQ, 10 band | free | done |
| Expert EQ, unlimited bands | pro | done (64 bands, 8 filter types) |
| AutoEQ | free/pro | done (search + apply from the AutoEq repo, file import) |
| Spectrum analyzer | pro | done (TUI) |
| AudioUnit hosting | pro | done for in-process effect AUs (tested with Apple's own); no plugin windows |
| Spatial / room simulation | pro | algorithmic room reverb with 5 presets; not convolution |
| Per-app volume mixer | pro | done (tested with separate processes; real apps untested) |
| Custom UI colors / layout | pro | not done |
| Menu bar app | - | done (tested by driving the menu programmatically against the live daemon, not by clicking the icon) |

Extras beyond eqMac: compressor, bass enhancer, crossfeed, stereo widener, output switching from the CLI, built-in presets, watchdog for a silent tap.

Out of scope: virtual device in System Settings and mic EQ (both need a driver and admin).

## Not verified

- Behaviour after sleep/wake (watchdog logic is unit-tested, not exercised on a real wake).
- Per-app volume with browsers and other multi-process apps (helper processes may carry their own bundle ids).
- HDMI / multichannel output, AirPods mic profile switching.
- Permission denied path.
