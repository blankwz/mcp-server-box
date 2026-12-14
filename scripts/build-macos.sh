#!/usr/bin/env bash
set -euo pipefail

ARCH="${1:-$(uname -m)}"
case "$ARCH" in
  arm64|aarch64) TARGET="aarch64-apple-darwin" ;;
  x86_64)        TARGET="x86_64-apple-darwin" ;;
  *)
    echo "Unsupported macOS arch: $ARCH (use arm64 or x86_64)" >&2
    exit 1
    ;;
esac

echo "[1/3] Building embedded Web UI..."
(cd web && npm ci && npm run build)

echo "[2/3] Ensuring Rust target $TARGET..."
rustup target add "$TARGET"

echo "[3/3] Building release binary for $TARGET..."
cargo build --release --target "$TARGET"

echo "Done: target/$TARGET/release/mcp-server-box"
