#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "${1:-}" == "--test" ]]; then
    exec docker build --target test "$SCRIPT_DIR"
fi

OUT_DIR="${1:-$SCRIPT_DIR/out}"
mkdir -p "$OUT_DIR"

BUILD_ARGS=()
if [[ -n "${DEFAULT_BASE_URL:-}" ]]; then
    BUILD_ARGS+=(--build-arg "DEFAULT_BASE_URL=$DEFAULT_BASE_URL")
fi

docker build --target builder-win "${BUILD_ARGS[@]}" -t blox2007-launcher-win "$SCRIPT_DIR"
docker build --target builder-linux "${BUILD_ARGS[@]}" -t blox2007-launcher-linux "$SCRIPT_DIR"

CID_WIN=$(docker create blox2007-launcher-win)
CID_LIN=$(docker create blox2007-launcher-linux)
trap 'docker rm -f "$CID_WIN" "$CID_LIN" >/dev/null 2>&1 || true' EXIT

docker cp "$CID_WIN:/src/build/Blox2007Launcher.exe" "$OUT_DIR/Blox2007Launcher.exe"
docker cp "$CID_LIN:/src/build/blox2007-launcher" "$OUT_DIR/blox2007-launcher"
chmod +x "$OUT_DIR/blox2007-launcher"

ls -lh "$OUT_DIR/Blox2007Launcher.exe" "$OUT_DIR/blox2007-launcher"
