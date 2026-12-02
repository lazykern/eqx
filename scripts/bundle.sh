#!/bin/sh
set -eu
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<'EOF'
Usage: scripts/bundle.sh [options]

Builds target/eqx.app (Rust daemon/CLI + SwiftUI menu bar app + icons + signing).

Options:
  --dev         Fast dev build (debug Rust with optimized eqx-dsp, Swift -Onone)
  --universal   Build universal binary (arm64 + x86_64)
  --arch ARCH     Build for a specific arch (arm64 or x86_64; default: host arch)
  --version VER   Override version string (default: version from Cargo.toml)
  --clean         Clear cached Swift/icon bundle artifacts before building
  -h, --help    Show this help

Environment:
  EQX_ARCHS     Space-separated architectures (overrides default host arch)
  EQX_SIGN_ID   Code signing identity (default: eqx-dev if present, else '-')
EOF
}

MODE=release
DO_CLEAN=0
ARCHS="${EQX_ARCHS:-$(uname -m)}"
VERSION=""

while [ $# -gt 0 ]; do
  case "$1" in
    --dev)       MODE=dev ;;
    --universal) ARCHS="arm64 x86_64" ;;
    --arch)
      shift
      [ $# -gt 0 ] || { echo "error: --arch requires an argument" >&2; exit 2; }
      ARCHS="$1"
      ;;
    --version)
      shift
      [ $# -gt 0 ] || { echo "error: --version requires an argument" >&2; exit 2; }
      VERSION="$1"
      ;;
    --clean)     DO_CLEAN=1 ;;
    -h|--help)   usage; exit 0 ;;
    *)           echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

A=target/eqx.app
CACHE=target/bundle-cache
SWIFTPM_SCRATCH="$CACHE/swiftpm"
ICONSET="$CACHE/eqx.iconset"

if [ "$DO_CLEAN" -eq 1 ]; then
  rm -rf "$CACHE" "$A"
fi

rm -rf "$A"
mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources" "$SWIFTPM_SCRATCH"

if [ -z "$VERSION" ]; then
  VERSION=$(awk -F'"' '/^version *= *"/ { print $2; exit }' Cargo.toml)
  VERSION="${VERSION:-0.1.1}"
fi
VERSION="${VERSION#v}"

PLIST_CACHE="$CACHE/Info.plist"
cp crates/eqx/Info.plist "$PLIST_CACHE"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$PLIST_CACHE" 2>/dev/null \
  || /usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $VERSION" "$PLIST_CACHE"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$PLIST_CACHE" 2>/dev/null \
  || /usr/libexec/PlistBuddy -c "Add :CFBundleVersion string $VERSION" "$PLIST_CACHE"

if [ "$MODE" = "dev" ]; then
  CARGO_PROFILE_FLAG=""
  CARGO_OUT_DIR="debug"
  SWIFT_CONF="debug"
else
  CARGO_PROFILE_FLAG="--release --locked"
  CARGO_OUT_DIR="release"
  SWIFT_CONF="release"
fi

RUST_BINS=""
SWIFT_BINS=""

for arch in $ARCHS; do
  case "$arch" in
    arm64)  triple="aarch64-apple-darwin" ;;
    x86_64) triple="x86_64-apple-darwin" ;;
    *)      echo "unsupported arch: $arch" >&2; exit 2 ;;
  esac

  swift build --package-path crates/eqx-ui --scratch-path "$SWIFTPM_SCRATCH" \
    -c "$SWIFT_CONF" --arch "$arch" -Xswiftc -target -Xswiftc "${arch}-apple-macosx14.2" &
  SWIFT_PID=$!

  # shellcheck disable=SC2086
  MACOSX_DEPLOYMENT_TARGET=14.2 cargo rustc -p eqx --bin eqx $CARGO_PROFILE_FLAG --target "$triple" -- \
    -C "link-arg=-Wl,-sectcreate,__TEXT,__info_plist,$PLIST_CACHE"

  wait "$SWIFT_PID"
  SWIFT_BIN_DIR="$(swift build --show-bin-path --package-path crates/eqx-ui --scratch-path "$SWIFTPM_SCRATCH" -c "$SWIFT_CONF" --arch "$arch")"

  RUST_BINS="$RUST_BINS target/$triple/$CARGO_OUT_DIR/eqx"
  SWIFT_BINS="$SWIFT_BINS $SWIFT_BIN_DIR/eqx-ui"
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

cp "$PLIST_CACHE" "$A/Contents/Info.plist"
/usr/libexec/PlistBuddy \
  -c "Add :CFBundleExecutable string eqx-ui" \
  -c "Add :CFBundlePackageType string APPL" \
  -c "Add :LSUIElement bool true" \
  -c "Add :CFBundleIconFile string eqx" \
  "$A/Contents/Info.plist"
if [ -f "$A/Contents/Resources/Assets.car" ]; then
  if [ -d crates/eqx-ui/Resources/eqx.icon ]; then
    /usr/libexec/PlistBuddy -c "Add :CFBundleIconName string eqx" "$A/Contents/Info.plist"
  else
    /usr/libexec/PlistBuddy -c "Add :CFBundleIconName string AppIcon" "$A/Contents/Info.plist"
  fi
fi

if [ -z "${EQX_SIGN_ID:-}" ]; then
  if security find-identity -p codesigning | grep -q "eqx-dev"; then
    EQX_SIGN_ID=eqx-dev
  else
    EQX_SIGN_ID=-
    echo "note: signing ad-hoc; run 'just setup-sign' once to avoid repeated audio-permission prompts" >&2
  fi
fi

SIGN_FLAGS="-f"
case "$EQX_SIGN_ID" in
  -|eqx-dev) ;;
  *) SIGN_FLAGS="-f --options runtime --timestamp --entitlements crates/eqx/entitlements.plist" ;;
esac

# shellcheck disable=SC2086
codesign -s "$EQX_SIGN_ID" $SIGN_FLAGS --identifier dev.lazykern.eqx "$A/Contents/MacOS/eqx"
# shellcheck disable=SC2086
codesign -s "$EQX_SIGN_ID" $SIGN_FLAGS --identifier dev.lazykern.eqx "$A/Contents/MacOS/eqx-ui"
# shellcheck disable=SC2086
codesign -s "$EQX_SIGN_ID" $SIGN_FLAGS --identifier dev.lazykern.eqx "$A"
echo "$A"
