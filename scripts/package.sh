#!/bin/sh
set -eu
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<'EOF'
Usage: scripts/package.sh [options]

Packages target/eqx.app into a .zip and .dmg in target/dist/ with SHA256 checksums.
Optionally notarizes and staples if Developer ID signing and notary credentials are set.

Options:
  --skip-build    Use existing target/eqx.app instead of running scripts/bundle.sh --universal
  --version VER   Override version string (default: version from crates/eqx/Cargo.toml)
  -h, --help      Show this help

Environment:
  EQX_SIGN_ID         Signing identity (set to 'Developer ID Application: ...' for release)
  EQX_NOTARY_PROFILE  Keychain profile name for 'xcrun notarytool' (optional)
  APPLE_ID            Apple ID for notarytool (alternative to EQX_NOTARY_PROFILE)
  APPLE_APP_PASSWORD  App-specific password for notarytool
  APPLE_TEAM_ID       Apple Developer Team ID for notarytool
EOF
}

SKIP_BUILD=0
VERSION=""

while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1 ;;
    --version)
      shift
      [ $# -gt 0 ] || { echo "error: --version requires an argument" >&2; exit 2; }
      VERSION="$1"
      ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

if [ "$SKIP_BUILD" -eq 0 ]; then
  "$ROOT_DIR/scripts/bundle.sh" --universal
fi

A=target/eqx.app
[ -d "$A" ] || { echo "error: $A not found" >&2; exit 1; }

if [ -z "$VERSION" ]; then
  VERSION=$(awk -F'"' '/^version *= *"/ { print $2; exit }' crates/eqx/Cargo.toml)
fi
VERSION="${VERSION#v}"

DIST=target/dist
STAGE="$DIST/dmg-stage"
ZIP_NAME="eqx-${VERSION}-universal.zip"
DMG_NAME="eqx-${VERSION}-universal.dmg"
ZIP_PATH="$DIST/$ZIP_NAME"
DMG_PATH="$DIST/$DMG_NAME"

rm -rf "$DIST"
mkdir -p "$STAGE"

ditto -c -k --keepParent "$A" "$ZIP_PATH"

notarize_item() {
  item="$1"
  if [ -n "${EQX_NOTARY_PROFILE:-}" ]; then
    xcrun notarytool submit "$item" --keychain-profile "$EQX_NOTARY_PROFILE" --wait
  elif [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ]; then
    xcrun notarytool submit "$item" \
      --apple-id "$APPLE_ID" \
      --password "$APPLE_APP_PASSWORD" \
      --team-id "$APPLE_TEAM_ID" \
      --wait
  else
    return 1
  fi
}

CAN_NOTARIZE=0
case "${EQX_SIGN_ID:--}" in
  -|eqx-dev) ;;
  *)
    if [ -n "${EQX_NOTARY_PROFILE:-}" ] || { [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ]; }; then
      CAN_NOTARIZE=1
    fi
    ;;
esac

if [ "$CAN_NOTARIZE" -eq 1 ]; then
  echo "notarizing $A..."
  notarize_item "$ZIP_PATH"
  xcrun stapler staple "$A"
  rm -f "$ZIP_PATH"
  ditto -c -k --keepParent "$A" "$ZIP_PATH"
else
  echo "note: skipping notarization (set Developer ID EQX_SIGN_ID and notarytool credentials to enable)" >&2
fi

cp -R "$A" "$STAGE/eqx.app"
ln -s /Applications "$STAGE/Applications"

hdiutil create -volname "eqx ${VERSION}" -srcfolder "$STAGE" -ov -format UDZO "$DMG_PATH" >/dev/null
rm -rf "$STAGE"

if [ "$CAN_NOTARIZE" -eq 1 ]; then
  if [ -n "${EQX_SIGN_ID:-}" ]; then
    codesign -s "$EQX_SIGN_ID" --timestamp "$DMG_PATH"
  fi
  echo "notarizing $DMG_PATH..."
  notarize_item "$DMG_PATH"
  xcrun stapler staple "$DMG_PATH"
fi

(
  cd "$DIST"
  shasum -a 256 "$DMG_NAME" "$ZIP_NAME" > checksums.txt
)

echo "packaged:"
echo "  $DMG_PATH"
echo "  $ZIP_PATH"
echo "  $DIST/checksums.txt"
