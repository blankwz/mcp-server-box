# mcp-server-box Engineering Guardrails

## Security Invariants
- **Protected server files**: Every file, search, and archive extraction path (`resolve_workspace_path`, `is_mcpignored`, `extract_zip_safely`) must hard-block server runtime/secret files (`config.toml`, `config.toml*.bak.*`, `.master.key`, `plugin-auth.json`, `*.db*`, `fs_undo`, `sandbox_profiles`).
- **Command execution**: `shell_exec` and `proc_start` must spawn via parsed argv (`split_command_argv` + direct spawn), never via `powershell -Command` / `sh -c`. Never add script-sourcing builtins (`source`, `.`) to `is_term_builtin_command`.
- **Network & SSRF**: Outbound webhooks/fetches must validate DNS-resolved IPs (`validate_outbound_url_resolved`) and enforce SSRF-safe redirect policies. Keep `/mcp`, `/sse`, and `/api/openapi` CORS restricted via `is_allowed_mcp_origin` (never treat `tunnel.allow_origin == "*"` as wildcard MCP CORS). Keep admin APIs isolated to `X-Admin-Token` / `Admin` auth (never MCP `Bearer`).
- **Bounded auth state**: All in-memory auth/code maps (`admin_sessions`, `oauth_codes`, `oauth_device_codes`) must enforce expiry cleanup and a hard max capacity.

## Reliability & Quality Gates
- **No blocking DB in async**: All SQLite calls inside `async fn` must go through `state.db.run(...)`, `*_async`, or `tokio::task::spawn_blocking`.
- **No production mutex panics**: Use `.unwrap_or_else(|e| e.into_inner())` instead of `.lock().unwrap()`, and keep `[profile.release] panic = "unwind"`.
- **Pre-commit verification**: Before committing, verify `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, and in `web/`: `npm test`, `npm run build`, `npm run lint:ui`.
- **Quality gate parity**: Keep version synchronized across `Cargo.toml`, `Cargo.lock`, and `web/package.json`; keep `README.md` strictly zero-emoji; run `npm --prefix web run verify` before packaging or committing frontend/doc changes.
- **No dead UI actions**: Every newly added or moved settings button, modal trigger, and navigation route must be verified end-to-end across all active views/sections (including `?demo=1` read-only GET mocks in `web/src/demoData.ts`).
- **Unified release build & root output**: Always build local release binaries via `node scripts/build-release.mjs` (or `npm --prefix web run build:release`), which runs `cargo build --release --locked` **without** `--target` so only `target/release/` is cached (never creating duplicate `target/<triple>/release/` caches) and copies the output directly to the repository root as both `mcp-server-box-v<version>-windows-x64.exe` and `mcp-server-box.exe`.
