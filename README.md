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
| AutoEQ headphone correction | `eqx autoeq search "hd 650"`, `eqx autoeq apply "hd 650"` |
| Spectrum analyzer | TUI |
| Effects: compressor, bass enhancer, crossfeed, stereo widener, room reverb | TUI effects panel |
| Hosting AudioUnit effects | `u` in the effects panel, or `eqx ctl au-add <subtype> <manufacturer>` |
| Per-app volume | TUI apps panel, `eqx ctl appvol <bundle-id> 0.5` |
| Output device switching | `eqx ctl outputs`, `eqx ctl output <uid>`; the engine follows the system default output |
| Presets | `s` to save, `n/N` to cycle; also `eqx ctl save|load <name>` |
| Menu bar icon | on/off, presets, output device, start at login, open the editor in Terminal |

The menu bar icon appears when the daemon runs (`eqx run --no-menubar` to skip it). **Start at login** can be toggled from the menu or with `eqx autostart on|off|status`.

Not possible without a driver: a named virtual device in System Settings, microphone EQ for other apps.

## Commands

```
eqx run | tui | doctor | selftest | apptest
eqx ctl status|get|presets|apps|outputs|output <uid>|au-list|au-add <subtype> <mfr>|appvol <key> <gain>|appclear <key>|response <hz>|load <name>|save <name>|set '<json>'
eqx autoeq search|apply|file
eqx autostart on|off|status
```

`doctor` checks that capture works. `selftest` plays a tone and verifies the measured gain of EQ, preamp and filters. State lives in `~/.config/eqx` (socket, `current.json`, `presets/`, `apps.json`).

## Known limits

- Reverb is an algorithmic network, not convolution with recorded rooms.
- AudioUnits run after the built-in effects and before balance and the limiter; AU windows are not shown, parameters are edited in the TUI. Only in-process effect AUs are supported.
- The limiter attacks instantly and parameters are not smoothed, so extreme settings can click.
- Dolby Atmos and other object audio reach the tap as stereo.
- Rebuilding the audio graph (new app taps, output change) causes a short interruption.
- If an app keeps an output open while playing only silence, the silent-tap watchdog may rebuild the engine (at most every 30 s, backing off up to 10 min).
- Per-app volume is limited to 8 apps.
- No AirPods head tracking.
