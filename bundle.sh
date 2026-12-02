#!/bin/sh
set -e
cd "$(dirname "$0")"

usage() {
  cat <<'EOF'
Usage: ./bundle.sh [options] [install | setup-sign]

Commands:
  (default)     Build target/eqx.app
  install       Build and install to ~/Applications/eqx.app and ~/.local/bin/eqx
  setup-sign    Create and import a local 'eqx-dev' code-signing certificate

Options:
  --dev         Fast dev build (debug Rust with optimized eqx-dsp, Swift -Onone)
  --universal   Build universal binary (arm64 + x86_64)
  --arch ARCH   Build for a specific arch (arm64 or x86_64; default: host arch)
  --clean       Clear cached Swift/icon bundle artifacts before building
  -h, --help    Show this help

Environment:
  EQX_ARCHS     Space-separated architectures (overrides default host arch)
  EQX_SIGN_ID   Code signing identity (default: eqx-dev if present, else '-')
  APP_DIR       Install directory for eqx.app (default: ~/Applications)
  BIN_DIR       Install directory for eqx CLI (default: ~/.local/bin)
EOF
}

MODE=release
DO_INSTALL=0
DO_CLEAN=0
ARCHS="${EQX_ARCHS:-$(uname -m)}"

while [ $# -gt 0 ]; do
  case "$1" in
    install)     DO_INSTALL=1 ;;
    setup-sign)
      if security find-identity -p codesigning | grep -q "eqx-dev"; then
        echo "eqx-dev certificate already exists in login keychain"
        exit 0
      fi
      mkdir -p .sign
      openssl req -x509 -newkey rsa:2048 -keyout .sign/k.pem -out .sign/c.pem -days 3650 -nodes \
        -subj "/CN=eqx-dev" \
        -addext keyUsage=critical,digitalSignature \
        -addext extendedKeyUsage=critical,codeSigning 2>/dev/null
      /usr/bin/openssl pkcs12 -export -inkey .sign/k.pem -in .sign/c.pem -out .sign/eqx-dev.p12 -passout pass:eqx
      security import .sign/eqx-dev.p12 -k "$HOME/Library/Keychains/login.keychain-db" -P eqx -T /usr/bin/codesign
      echo "created and imported eqx-dev certificate"
      exit 0
      ;;
    --dev)       MODE=dev ;;
    --universal) ARCHS="arm64 x86_64" ;;
    --arch)
      shift
      [ $# -gt 0 ] || { echo "error: --arch requires an argument" >&2; exit 2; }
      ARCHS="$1"
      ;;
    --clean)     DO_CLEAN=1 ;;
    -h|--help)   usage; exit 0 ;;
    *)           echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

A=target/eqx.app
CACHE=target/bundle-cache
SWIFT_CACHE="$CACHE/swift-module-cache"
ICONSET="$CACHE/eqx.iconset"

if [ "$DO_CLEAN" -eq 1 ]; then
  rm -rf "$CACHE" "$A"
fi

rm -rf "$A"
mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources" "$SWIFT_CACHE"

if [ "$MODE" = "dev" ]; then
  CARGO_PROFILE_FLAG=""
  CARGO_OUT_DIR="debug"
  SWIFT_OPT_FLAG="-Onone"
else
  CARGO_PROFILE_FLAG="--release"
  CARGO_OUT_DIR="release"
  SWIFT_OPT_FLAG="-O"
fi

swift_needs_rebuild() {
  bin="$1"
  [ ! -f "$bin" ] && return 0
  for f in crates/eqx-ui/*.swift; do
    [ "$f" -nt "$bin" ] && return 0
  done
  return 1
}

RUST_BINS=""
SWIFT_BINS=""

for arch in $ARCHS; do
  case "$arch" in
    arm64)  triple="aarch64-apple-darwin" ;;
    x86_64) triple="x86_64-apple-darwin" ;;
    *)      echo "unsupported arch: $arch" >&2; exit 2 ;;
  esac

  ARCH_CACHE="$CACHE/$MODE/$arch"
  mkdir -p "$ARCH_CACHE"
  SWIFT_BIN="$ARCH_CACHE/eqx-ui"

  SWIFT_PID=""
  if swift_needs_rebuild "$SWIFT_BIN"; then
    swiftc $SWIFT_OPT_FLAG -parse-as-library -target "$arch-apple-macosx14.2" \
      -module-cache-path "$SWIFT_CACHE" \
      -framework SwiftUI -framework AppKit -framework Foundation -framework Carbon \
      -o "$SWIFT_BIN" crates/eqx-ui/*.swift &
    SWIFT_PID=$!
  fi

  MACOSX_DEPLOYMENT_TARGET=14.2 cargo rustc -p eqx --bin eqx $CARGO_PROFILE_FLAG --target "$triple" -- \
    -C link-arg=-Wl,-sectcreate,__TEXT,__info_plist,crates/eqx/Info.plist

  if [ -n "$SWIFT_PID" ]; then
    wait "$SWIFT_PID"
  fi

  RUST_BINS="$RUST_BINS target/$triple/$CARGO_OUT_DIR/eqx"
  SWIFT_BINS="$SWIFT_BINS $SWIFT_BIN"
done

# shellcheck disable=SC2086
set -- $RUST_BINS
if [ $# -eq 1 ]; then
  cp "$1" "$A/Contents/MacOS/eqx"
else
  lipo -create "$@" -output "$A/Contents/MacOS/eqx"
fi

# shellcheck disable=SC2086
set -- $SWIFT_BINS
if [ $# -eq 1 ]; then
  cp "$1" "$A/Contents/MacOS/eqx-ui"
else
  lipo -create "$@" -output "$A/Contents/MacOS/eqx-ui"
fi

cp crates/eqx-ui/Resources/DepartureMono-Regular.otf crates/eqx-ui/Resources/DepartureMono-LICENSE.txt "$A/Contents/Resources/"

ICNS_CACHE="$CACHE/eqx.icns"
CAR_CACHE="$CACHE/Assets.car"
if [ ! -f "$ICNS_CACHE" ] || [ "$A/Contents/MacOS/eqx-ui" -nt "$ICNS_CACHE" ] || [ crates/eqx-ui/Resources/DepartureMono-Regular.otf -nt "$ICNS_CACHE" ]; then
  rm -rf "$ICONSET" "$CAR_CACHE"
  "$A/Contents/MacOS/eqx-ui" --write-iconset "$ICONSET"
  iconutil -c icns "$ICONSET" -o "$ICNS_CACHE"
fi
cp "$ICNS_CACHE" "$A/Contents/Resources/eqx.icns"

if [ ! -f "$CAR_CACHE" ] && xcrun --find actool >/dev/null 2>&1; then
  ACTOOL_OUT="$CACHE/actool-out"
  rm -rf "$CACHE/Assets.xcassets" "$ACTOOL_OUT"
  mkdir -p "$ACTOOL_OUT"
  if [ -d crates/eqx-ui/Resources/eqx.icon ]; then
    ACTOOL_SRC="crates/eqx-ui/Resources/eqx.icon"
    ACTOOL_ICON="eqx"
  else
    cp -R crates/eqx-ui/Resources/Assets.xcassets "$CACHE/Assets.xcassets"
    [ -d "$ICONSET" ] && cp "$ICONSET"/*.png "$CACHE/Assets.xcassets/AppIcon.appiconset/"
    ACTOOL_SRC="$CACHE/Assets.xcassets"
    ACTOOL_ICON="AppIcon"
  fi
  if xcrun actool "$ACTOOL_SRC" \
      --compile "$ACTOOL_OUT" \
      --platform macosx \
      --minimum-deployment-target 14.2 \
      --app-icon "$ACTOOL_ICON" \
      --output-partial-info-plist "$ACTOOL_OUT/assetcatalog_generated_info.plist" >/dev/null 2>&1 \
      && [ -f "$ACTOOL_OUT/Assets.car" ]; then
    cp "$ACTOOL_OUT/Assets.car" "$CAR_CACHE"
  fi
fi
[ -f "$CAR_CACHE" ] && cp "$CAR_CACHE" "$A/Contents/Resources/Assets.car"

VERSION=$(awk -F'"' '/^version *= *"/ { print $2; exit }' crates/eqx/Cargo.toml)
cp crates/eqx/Info.plist "$A/Contents/Info.plist"
/usr/libexec/PlistBuddy \
  -c "Add :CFBundleExecutable string eqx" \
  -c "Add :CFBundlePackageType string APPL" \
  -c "Add :LSUIElement bool true" \
  -c "Add :CFBundleIconFile string eqx" \
  -c "Add :CFBundleShortVersionString string ${VERSION:-0.1.1}" \
  -c "Set :CFBundleVersion ${VERSION:-0.1.1}" \
  "$A/Contents/Info.plist"
if [ -f "$A/Contents/Resources/Assets.car" ]; then
  if [ -d crates/eqx-ui/Resources/eqx.icon ]; then
    /usr/libexec/PlistBuddy -c "Add :CFBundleIconName string eqx" "$A/Contents/Info.plist"
  else
    /usr/libexec/PlistBuddy -c "Add :CFBundleIconName string AppIcon" "$A/Contents/Info.plist"
  fi
fi

if [ -z "$EQX_SIGN_ID" ]; then
  if security find-identity -p codesigning | grep -q "eqx-dev"; then
    EQX_SIGN_ID=eqx-dev
  else
    EQX_SIGN_ID=-
    echo "note: signing ad-hoc; run './bundle.sh setup-sign' once to avoid repeated audio-permission prompts" >&2
  fi
fi

codesign -s "$EQX_SIGN_ID" -f --identifier dev.lazykern.eqx.ui "$A/Contents/MacOS/eqx-ui"
codesign -s "$EQX_SIGN_ID" -f --identifier dev.lazykern.eqx "$A"
echo "$A"

if [ "$DO_INSTALL" -eq 1 ]; then
  APP_DIR="${APP_DIR:-$HOME/Applications}"
  BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
  INSTALLED_EQX="$APP_DIR/eqx.app/Contents/MacOS/eqx"

  WAS_RUNNING=0
  if [ -x "$INSTALLED_EQX" ] && "$INSTALLED_EQX" daemon status >/dev/null 2>&1; then
    WAS_RUNNING=1
    "$INSTALLED_EQX" daemon stop >/dev/null 2>&1 || true
  fi

  mkdir -p "$APP_DIR" "$BIN_DIR"
  rm -rf "$APP_DIR/eqx.app"
  cp -R "$A" "$APP_DIR/eqx.app"
  rm -f "$BIN_DIR/eqx"
  cp "$A/Contents/MacOS/eqx" "$BIN_DIR/eqx"
  echo "installed $APP_DIR/eqx.app and $BIN_DIR/eqx"

  if [ "$WAS_RUNNING" -eq 1 ]; then
    "$INSTALLED_EQX" daemon start >/dev/null && echo "restarted eqx daemon"
  fi

  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "note: $BIN_DIR is not in PATH; add it to your shell profile to run 'eqx' directly" >&2 ;;
  esac
fi
