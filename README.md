# eqx

System-wide audio EQ and effects for macOS. Terminal UI, no kernel extension, no virtual driver, no admin rights.

It captures system audio with a Core Audio process tap (macOS 14.2+), runs it through a DSP chain written in Rust, and plays the result to your real output device.

```
system audio -> process tap (muted at source) -> [preamp, EQ, effects, AudioUnits, balance, limiter] -> output device
                                                          ^
                              daemon <- unix socket <- TUI / CLI
```

## Install

```
cargo --version                 # Rust toolchain required
./bundle.sh install             # builds, signs, copies to ~/Applications/eqx.app and ~/.local/bin/eqx
eqx autostart on                # optional: start at login
open -n ~/Applications/eqx.app --args run    # or start it now by hand
eqx tui
```

First launch asks once for **System Audio Recording** permission. The app is signed with a local certificate named `eqx-dev` if it exists in your login keychain, otherwise ad-hoc. Ad-hoc signatures change on every build, so macOS asks again after each rebuild; a stable certificate avoids that. A release build for other people needs a Developer ID certificate and notarization.

Create the local certificate (no admin needed):

```
mkdir -p .sign && cd .sign
openssl req -x509 -newkey rsa:2048 -keyout k.pem -out c.pem -days 3650 -nodes -subj "/CN=eqx-dev" \
  -addext keyUsage=critical,digitalSignature -addext extendedKeyUsage=critical,codeSigning
/usr/bin/openssl pkcs12 -export -inkey k.pem -in c.pem -out eqx-dev.p12 -passout pass:eqx
security import eqx-dev.p12 -k ~/Library/Keychains/login.keychain-db -P eqx -T /usr/bin/codesign
cd ..
```

## Features

| Feature | How |
|---|---|
| Parametric EQ, up to 64 bands, 8 filter types | TUI bands panel |
| Graphic 10-band and Basic bass/mids/treble | built-in presets |
| Preamp / volume boost with limiter, balance | `p/P`, `< >` in the TUI |
| Headphone correction (optional) | Headphones & Outputs page, or `eqx autoeq apply "hd 650"`; stored per output, separate from presets |
| Spectrum analyzer | TUI |
| Effects: compressor, bass enhancer, crossfeed, stereo widener, room reverb | TUI effects panel |
| Hosting AudioUnit effects | `u` in the effects panel, or `eqx ctl au-add <subtype> <manufacturer>` |
| Per-app volume | TUI apps panel, `eqx ctl appvol <bundle-id> 0.5` |
| Output device switching | `eqx ctl outputs`, `eqx ctl output <uid>`; the engine follows the system default output |
| Presets | 19 built-in (flat, genre curves, speech, night mode, bass enhancer, spatial); `s` to save, `n/N` to cycle; also `eqx ctl save|load <name>`; `eqx autoeq save "tin hifi p2" --as "Tin HiFi P2"` stores an AutoEQ profile as a preset without changing what you hear |
| Menu bar | on/off, output, correction, sound presets, quick effects, app volumes; ⌃⌥⌘E toggles eqx anywhere |
| Editor window | Sound (Simple / Graphic / Parametric), Effects, Headphones & Outputs, App Volume; level-matched A/B compare, hold to hear original |

The menu bar app (`eqx-ui --popover`) is started by the daemon (`eqx run --no-menubar` to skip it); if the Swift binary is missing, a plain menu is used instead. Start at login: `eqx autostart on|off|status`.

### How the sound is built

```
system audio -> correction (per output) -> sound EQ (preset) -> effects -> preamp, balance, limiter -> output
```

The correction evens out a specific headphone model using an AutoEQ measurement or an imported ParametricEQ.txt. It is saved per output in `corrections.json`, switches with the output, and is never touched by loading or saving a preset. It is optional: fit (especially with in-ears) and unit variation affect how well it works, and some people prefer their headphones as they are.

Not possible without a driver: a named virtual device in System Settings, microphone EQ for other apps.

## Commands

```
eqx run | tui | doctor | selftest | apptest
eqx ctl status|get|presets|apps|outputs|corrections|quit|output <uid>|au-list|au-add <subtype> <mfr>|appvol <key> <gain>|appclear <key>|response <hz>|load <name>|save <name>|set '<json>'
eqx autoeq search <name> | apply <name> [n] | file <ParametricEQ.txt> | clear | save <name> [n] [--as <preset>]
eqx autostart on|off|status
```

`doctor` checks that capture works. `selftest` plays a tone and verifies the measured gain of EQ, preamp and filters. State lives in `~/.config/eqx` (socket, `current.json`, `corrections.json`, `device_profiles.json`, `presets/`, `apps.json`).

## Known limits

- Reverb is an algorithmic network, not convolution with recorded rooms.
- AudioUnits run after the built-in effects and before balance and the limiter; AU windows are not shown, parameters are edited in the TUI. Only in-process effect AUs are supported.
- The limiter attacks instantly and parameters are not smoothed, so extreme settings can click.
- Dolby Atmos and other object audio reach the tap as stereo.
- Rebuilding the audio graph (new app taps, output change) causes a short interruption.
- If an app keeps an output open while playing only silence, the silent-tap watchdog may rebuild the engine (at most every 30 s, backing off up to 10 min).
- Per-app volume is limited to 8 apps.
- No AirPods head tracking.

## Turning on bass enhancement and spatial audio

In the TUI press `Tab` until the effects panel is focused, then press `2` bass enhancer, `3` crossfeed (headphones), `4` stereo widener or `5` room reverb. `Enter` types an exact value for the selected parameter, `space` switches the effect on or off. The menu bar presets "Bass enhancer", "Spatial - widen" and "Spatial - widen and room" turn them on in one click. These are eqx's own effects; Apple's Spatial Audio / head tracking is not available to a Core Audio tap.
