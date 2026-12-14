#!/usr/bin/env bash
set -euo pipefail

# Build embedded Web UI
(cd web && npm ci && npm run build)

# Build fully static Linux x86_64 binary via musl (zero external libc/SQLite/OpenSSL deps)
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl

BIN="target/x86_64-unknown-linux-musl/release/mcp-server-box"
ls -lh "$BIN"
file "$BIN" || true
ldd "$BIN" 2>&1 || true
