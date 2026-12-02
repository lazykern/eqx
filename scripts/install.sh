#!/bin/sh
set -eu
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<'EOF'
Usage: scripts/install.sh [--build]

Installs target/eqx.app to APP_DIR and symlinks eqx CLI to BIN_DIR.

Options:
  --build       Run scripts/bundle.sh before installing (auto-runs if target/eqx.app is missing)
  -h, --help    Show this help

Environment:
  APP_DIR       Install directory for eqx.app (default: ~/Applications)
  BIN_DIR       Install directory for eqx CLI (default: ~/.local/bin)
EOF
}

DO_BUILD=0
while [ $# -gt 0 ]; do
  case "$1" in
    --build)    DO_BUILD=1 ;;
    -h|--help)  usage; exit 0 ;;
    *)          echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

A=target/eqx.app
if [ "$DO_BUILD" -eq 1 ] || [ ! -d "$A" ]; then
  "$ROOT_DIR/scripts/bundle.sh"
fi

APP_DIR="${APP_DIR:-$HOME/Applications}"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
INSTALLED_EQX="$APP_DIR/eqx.app/Contents/MacOS/eqx"
PROBE_EQX="$A/Contents/MacOS/eqx"

WAS_RUNNING=0
if [ -x "$PROBE_EQX" ] && "$PROBE_EQX" daemon status >/dev/null 2>&1; then
  WAS_RUNNING=1
  "$PROBE_EQX" daemon stop >/dev/null 2>&1 || true
fi

UI_WAS_RUNNING=0
if pgrep -x eqx-ui >/dev/null 2>&1; then
  UI_WAS_RUNNING=1
  pkill -x eqx-ui >/dev/null 2>&1 || true
  i=0
  while pgrep -x eqx-ui >/dev/null 2>&1 && [ "$i" -lt 30 ]; do sleep 0.1; i=$((i + 1)); done
fi

mkdir -p "$APP_DIR" "$BIN_DIR"
rm -rf "$APP_DIR/eqx.app"
cp -R "$A" "$APP_DIR/eqx.app"
ln -sf "$INSTALLED_EQX" "$BIN_DIR/eqx"
echo "installed $APP_DIR/eqx.app and linked $BIN_DIR/eqx"

if [ "$WAS_RUNNING" -eq 1 ]; then
  "$INSTALLED_EQX" daemon start >/dev/null && echo "restarted eqx daemon"
elif [ "$UI_WAS_RUNNING" -eq 1 ]; then
  open "$APP_DIR/eqx.app" && echo "relaunched eqx menu bar app"
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "note: $BIN_DIR is not in PATH; add it to your shell profile to run 'eqx' directly" >&2 ;;
esac
