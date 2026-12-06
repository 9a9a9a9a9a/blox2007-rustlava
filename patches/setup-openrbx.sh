#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OPENRBX_DIR="${1:-$ROOT_DIR/OpenRBX}"
OPENRBX_REPO="https://github.com/OpenRBX-org/OpenRBX.git"
OPENRBX_COMMIT="bedc4886548f66e873fb06232d6d778396522844"
PATCH_FILE="$ROOT_DIR/patches/openrbx.patch"

if [ ! -d "$OPENRBX_DIR/.git" ]; then
    git clone --depth 1 "$OPENRBX_REPO" "$OPENRBX_DIR"
    git -C "$OPENRBX_DIR" fetch --depth 1 origin "$OPENRBX_COMMIT"
    git -C "$OPENRBX_DIR" checkout --detach "$OPENRBX_COMMIT"
fi

if git -C "$OPENRBX_DIR" apply --reverse --check "$PATCH_FILE" 2>/dev/null; then
    echo "OpenRBX patch is already applied in $OPENRBX_DIR"
    exit 0
fi

git -C "$OPENRBX_DIR" apply --check "$PATCH_FILE"
git -C "$OPENRBX_DIR" apply "$PATCH_FILE"
echo "Applied patches/openrbx.patch to $OPENRBX_DIR"
