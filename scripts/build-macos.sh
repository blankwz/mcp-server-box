#!/usr/bin/env bash
set -euo pipefail

ARCH="${1:-$(uname -m)}"
case "$ARCH" in
  arm64|aarch64)
    TARGET="aarch64-apple-darwin"
    ARCH_LABEL="arm64"
    ;;
  x86_64)
    TARGET="x86_64-apple-darwin"
    ARCH_LABEL="x86_64"
    ;;
  *)
    echo "Unsupported macOS arch: $ARCH (use arm64 or x86_64)" >&2
    exit 1
    ;;
esac

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSION="${VERSION:-0.0.0}"

echo "[1/4] Building embedded Web UI..."
(cd web && npm ci && npm run build)

echo "[2/4] Ensuring Rust target $TARGET..."
rustup target add "$TARGET"

HOST_ARCH="$(uname -m)"
if { [ "$HOST_ARCH" = "arm64" ] && [ "$ARCH_LABEL" = "arm64" ]; } || { [ "$HOST_ARCH" = "x86_64" ] && [ "$ARCH_LABEL" = "x86_64" ]; }; then
  echo "[3/4] Running unit tests & building release binary for $TARGET..."
  cargo test
else
  echo "[3/4] Cross-building release binary for $TARGET..."
fi
cargo build --release --target "$TARGET"

BIN_PATH="target/$TARGET/release/mcp-server-box"
OUT_DMG="mcp-server-box-v${VERSION}-macos-${ARCH_LABEL}.dmg"

echo "[4/4] Packaging macOS .app + .dmg..."
bash scripts/package-macos-dmg.sh "$BIN_PATH" "$VERSION" "$OUT_DMG"

echo "Done:"
echo "  Binary: $BIN_PATH"
echo "  DMG:    $OUT_DMG"
