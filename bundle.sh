#!/bin/sh
set -e
cd "$(dirname "$0")"
ARCHS="${EQX_ARCHS:-arm64 x86_64}"
A=target/eqx.app
rm -rf "$A" target/universal
mkdir -p "$A/Contents/MacOS" target/universal /tmp/eqx-swift-cache
for arch in $ARCHS; do
  triple=$([ "$arch" = arm64 ] && echo aarch64-apple-darwin || echo x86_64-apple-darwin)
  cargo rustc -p eqx --bin eqx --release --target "$triple" -- -C link-arg=-Wl,-sectcreate,__TEXT,__info_plist,crates/eqx/Info.plist
  cp "target/$triple/release/eqx" "target/universal/eqx-$arch"
  swiftc -O -parse-as-library -target "$arch-apple-macosx14.2" -module-cache-path /tmp/eqx-swift-cache \
    -framework SwiftUI -framework AppKit -framework Foundation -framework Carbon \
    -o "target/universal/eqx-ui-$arch" crates/eqx-ui/*.swift
done
lipo -create target/universal/eqx-[!u]* -output "$A/Contents/MacOS/eqx"
lipo -create target/universal/eqx-ui-* -output "$A/Contents/MacOS/eqx-ui"
mkdir -p "$A/Contents/Resources"
cp crates/eqx-ui/Resources/DepartureMono-Regular.otf crates/eqx-ui/Resources/DepartureMono-LICENSE.txt "$A/Contents/Resources/"
rm -rf /tmp/eqx-icon.iconset
"$A/Contents/MacOS/eqx-ui" --write-iconset /tmp/eqx-icon.iconset && iconutil -c icns /tmp/eqx-icon.iconset -o "$A/Contents/Resources/eqx.icns"
cp crates/eqx/Info.plist "$A/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleExecutable string eqx" -c "Add :CFBundlePackageType string APPL" -c "Add :LSUIElement bool true" -c "Add :CFBundleIconFile string eqx" "$A/Contents/Info.plist"
if [ -z "$EQX_SIGN_ID" ]; then
  if security find-identity -p codesigning | grep -q "eqx-dev"; then EQX_SIGN_ID=eqx-dev; else EQX_SIGN_ID=-; fi
fi
codesign -s "$EQX_SIGN_ID" -f --deep --identifier dev.lazykern.eqx "$A"
echo "$A"
if [ "$1" = "install" ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/eqx.app"
  cp -R "$A" "$HOME/Applications/eqx.app"
  mkdir -p "$HOME/.local/bin"
  rm -f "$HOME/.local/bin/eqx"
  cp "$A/Contents/MacOS/eqx" "$HOME/.local/bin/eqx"
  echo "installed ~/Applications/eqx.app and ~/.local/bin/eqx"
  if "$HOME/Applications/eqx.app/Contents/MacOS/eqx" daemon status >/dev/null 2>&1; then
    "$HOME/Applications/eqx.app/Contents/MacOS/eqx" daemon restart >/dev/null && echo "restarted running eqx daemon"
  fi
fi
