use crate::config::{sha256_hex, AppConfig, SecurityMode, WorkspacePermission};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct RequestRouteInfo {
    pub request_host: String,
    pub forward_via: String,
}

/// Extract the accessed domain/host and how the request was forwarded (Cloudflare Tunnel / Reverse Proxy / Direct).
pub fn extract_request_route_info(headers: &http::HeaderMap, peer_ip: &str) -> RequestRouteInfo {
    let hdr = |name: &str| -> Option<String> {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };

    let xf_host = hdr("x-forwarded-host")
        .and_then(|v| v.split(',').next().map(str::trim).map(ToString::to_string))
        .filter(|s| !s.is_empty());
    let host_hdr = hdr("host");
    let fwd_hdr = hdr("forwarded");
    let fwd_host = fwd_hdr.as_deref().and_then(|raw| {
        raw.split(',').next().and_then(|entry| {
            entry.split(';').find_map(|part| {
                let (k, v) = part.trim().split_once('=')?;
                if k.trim().eq_ignore_ascii_case("host") {
                    let clean = v.trim().trim_matches('"');
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                }
                None
            })
        })
    });

    let request_host = xf_host
        .clone()
        .or(fwd_host)
        .or_else(|| host_hdr.clone())
        .unwrap_or_default();

    let xf_proto = hdr("x-forwarded-proto")
        .and_then(|v| v.split(',').next().map(str::trim).map(ToString::to_string));
    let cf_ip = hdr("cf-connecting-ip");
    let cf_ray = hdr("cf-ray");
    let xff = hdr("x-forwarded-for");
    let x_real_ip = hdr("x-real-ip");

    let forward_via = if cf_ip.is_some() || cf_ray.is_some() {
        let mut parts = Vec::new();
        if let Some(p) = xf_proto.as_deref() {
            parts.push(p.to_string());
        }
        if let Some(ip) = cf_ip.as_deref() {
            parts.push(format!("CF-Connecting-IP={}", ip));
        }
        if let Some(ray) = cf_ray.as_deref() {
            parts.push(format!("CF-Ray={}", ray));
        }
        parts.push(format!("peer={}", peer_ip));
        format!("Cloudflare Tunnel ({})", parts.join(", "))
    } else if xf_host.is_some() || xff.is_some() || x_real_ip.is_some() || fwd_hdr.is_some() {
        let mut parts = Vec::new();
        if let Some(p) = xf_proto.as_deref() {
            parts.push(p.to_string());
        }
        if let Some(h) = xf_host.as_deref() {
            parts.push(format!("X-Forwarded-Host={}", h));
        }
        if let Some(f) = xff.as_deref() {
            parts.push(format!("X-Forwarded-For={}", f));
        } else if let Some(r) = x_real_ip.as_deref() {
            parts.push(format!("X-Real-IP={}", r));
        }
        parts.push(format!("peer={}", peer_ip));
        format!("Reverse Proxy ({})", parts.join(", "))
    } else {
        format!("Direct (peer={})", peer_ip)
    };

    RequestRouteInfo {
        request_host,
        forward_via,
    }
}

#[derive(Debug, Clone)]
pub struct AuthenticatedClient {
    pub token_name: String,
    pub client_ip: String,
    pub policy_id: String,
    pub allowed_workspaces: Vec<String>,
}

/// Resolve the canonical Bot Factory `owner_account` key (`oauth:<client_id>` or `token:<id>`)
/// from an authenticated MCP caller's `token_name` against current `AppConfig`.
pub fn resolve_caller_account_key(cfg: &AppConfig, client: &AuthenticatedClient) -> Option<String> {
    let raw = client.token_name.trim();
    if raw.is_empty() || raw == "unknown" || raw == "local_admin" {
        return None;
    }
    if let Some(oauth_name) = raw.strip_prefix("oauth:") {
        if let Some(oc) = cfg.oauth_clients.iter().find(|c| c.name == oauth_name) {
            return Some(format!("oauth:{}", oc.client_id));
        }
    }
    if let Some(tok) = cfg.tokens.iter().find(|t| !t.revoked && t.name == raw) {
        return Some(format!("token:{}", tok.id));
    }
    None
}

#[derive(Debug, Clone)]
pub struct ResolvedPath {
    pub workspace_name: String,
    pub root: PathBuf,
    pub abs_path: PathBuf,
    pub rel_path: String,
}

/// Tools that mutate state or execute commands/processes (blocked in global Readonly mode).
pub fn is_mutating_or_exec_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "task_create"
            | "task_update"
            | "worktree_create"
            | "worktree_remove"
            | "worktree_finish"
            | "fs_patch"
            | "fs_write"
            | "fs_write_binary"
            | "fs_extract_zip"
            | "fs_delete"
            | "fs_move"
            | "fs_apply_edits"
            | "fs_undo_edit"
            | "fs_rollback_batch"
            | "shell_exec"
            | "run_checks"
            | "proc_start"
            | "proc_stop"
            | "term_open"
            | "term_send"
            | "term_close"
            | "desktop_open"
            | "desktop_launch_app"
            | "desktop_close_window"
            | "desktop_ui_act"
            | "desktop_input"
            | "sys_service_control"
            | "patrol_card_upsert"
            | "patrol_directive_create"
            | "patrol_directive_ack"
            | "worker_dispatch"
            | "bot_create"
            | "bot_delete"
            | "bot_record_run"
            | "bot_delegate"
            | "bot_schedule_sync"
            | "gemini_web_keepalive"
    )
}

/// Extract the real client IP.
/// Reverse-proxy forwarding headers (`CF-Connecting-IP`, `True-Client-IP`, `X-Forwarded-For`,
/// `X-Real-IP`) are only trusted when the TCP peer itself is a local loopback address
/// (i.e. traffic arrives via a local tunnel or reverse proxy). Direct LAN connections
/// always use the real TCP peer IP to prevent header-spoofing bypasses of IP whitelists.
pub fn extract_client_ip(headers: &http::HeaderMap, peer_ip: &str) -> String {
    let normalized_peer = peer_ip.strip_prefix("::ffff:").unwrap_or(peer_ip).trim();
    let is_loopback_peer = normalized_peer
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false);

    if !is_loopback_peer {
        return normalized_peer.to_string();
    }

    // Only trust CF-Connecting-IP when CF-Ray is also present (prevents spoofing behind non-CF local proxies)
    let cf_ip = if headers.contains_key("cf-ray") {
        headers.get("cf-connecting-ip")
    } else {
        None
    };
    let raw = cf_ip
        .or_else(|| headers.get("true-client-ip"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(',').next())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(normalized_peer);

    let candidate = raw.strip_prefix("::ffff:").unwrap_or(raw).trim();
    if let Ok(ip) = candidate.parse::<std::net::IpAddr>() {
        return ip.to_string();
    }
    normalized_peer.to_string()
}

/// Gate 1: Global Kill Switch
pub fn check_kill_switch(cfg: &AppConfig) -> Result<()> {
    if cfg.security.kill_switch {
        bail!("KILL_SWITCH_ACTIVE: MCP server is in emergency shutdown mode");
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpAuthSource {
    Bearer,
    UrlToken,
    Basic,
}

/// Extract optional `?token=<secret>` from a raw query string and return the remaining
/// query string with every `token` parameter stripped (so secrets never leak into logs
/// or downstream handlers).
pub fn extract_url_token_and_strip_query(
    raw_query: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(query) = raw_query else {
        return (None, None);
    };
    if query.is_empty() {
        return (None, None);
    }
    let mut extracted: Option<String> = None;
    let mut kept_pairs: Vec<&str> = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if k.eq_ignore_ascii_case("token") {
            if extracted.is_none() && !v.trim().is_empty() {
                let decoded = url::form_urlencoded::parse(pair.as_bytes())
                    .next()
                    .map(|(_, val)| val.into_owned())
                    .unwrap_or_else(|| v.to_string());
                let trimmed = decoded.trim().to_string();
                if !trimmed.is_empty() {
                    extracted = Some(trimmed);
                }
            }
        } else {
            kept_pairs.push(pair);
        }
    }
    let stripped = if kept_pairs.is_empty() {
        None
    } else {
        Some(kept_pairs.join("&"))
    };
    (extracted, stripped)
}

/// Extract the token secret from an `Authorization: Basic <base64(user:pass)>` header.
/// Uses the password part when non-empty; falls back to username if password is empty
/// (supporting clients that put the API token in either field).
pub fn extract_basic_auth_secret(auth_header: &str) -> Option<String> {
    use base64::Engine;
    let b64 = auth_header
        .strip_prefix("Basic ")
        .or_else(|| auth_header.strip_prefix("basic "))?
        .trim();
    if b64.is_empty() {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (user, pass) = text.split_once(':')?;
    let candidate = if !pass.trim().is_empty() {
        pass.trim()
    } else {
        user.trim()
    };
    if candidate.is_empty() {
        None
    } else {
        Some(candidate.to_string())
    }
}

/// Gate 2: Bearer Token + Expiration + Optional IP Whitelist (resolves bound policy_id)
pub fn verify_mcp_bearer(
    cfg: &AppConfig,
    bearer_token: Option<&str>,
    client_ip: &str,
) -> Result<AuthenticatedClient> {
    verify_mcp_credential(cfg, bearer_token, McpAuthSource::Bearer, client_ip)
}

/// Gate 2 (extended): Constant-time credential verification supporting Bearer,
/// opt-in URL-Token (`?token=`), and opt-in HTTP Basic Auth.
pub fn verify_mcp_credential(
    cfg: &AppConfig,
    raw_token: Option<&str>,
    source: McpAuthSource,
    client_ip: &str,
) -> Result<AuthenticatedClient> {
    check_kill_switch(cfg)?;

    if !cfg.security.ip_whitelist.is_empty()
        && !cfg.security.ip_whitelist.iter().any(|ip| ip == client_ip)
    {
        bail!(
            "IP_NOT_ALLOWED: client IP '{}' is not in global whitelist",
            client_ip
        );
    }

    let raw = raw_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("UNAUTHORIZED: missing Bearer token"))?;

    let digest = sha256_hex(raw);
    let now = Utc::now();

    for tok in &cfg.tokens {
        if crate::crypto::ct_eq(tok.token_hash.as_bytes(), digest.as_bytes()) {
            if tok.revoked {
                bail!("UNAUTHORIZED: token '{}' has been revoked", tok.name);
            }
            if let Some(exp) = tok.expires_at {
                if exp < now {
                    bail!("UNAUTHORIZED: token '{}' has expired", tok.name);
                }
            }
            if source == McpAuthSource::UrlToken && !tok.allow_url_token {
                bail!(
                    "UNAUTHORIZED: URL-token auth (?token=) is disabled for token '{}'",
                    tok.name
                );
            }
            if source == McpAuthSource::Basic && !tok.allow_basic_auth {
                bail!(
                    "UNAUTHORIZED: HTTP Basic auth is disabled for token '{}'",
                    tok.name
                );
            }
            if !tok.ip_whitelist.is_empty() && !tok.ip_whitelist.iter().any(|ip| ip == client_ip) {
                bail!(
                    "IP_NOT_ALLOWED: client IP '{}' is not allowed for token '{}'",
                    client_ip,
                    tok.name
                );
            }
            return Ok(AuthenticatedClient {
                token_name: tok.name.clone(),
                client_ip: client_ip.to_string(),
                policy_id: tok.policy_id.clone(),
                allowed_workspaces: tok.allowed_workspaces.clone(),
            });
        }
    }

    bail!("UNAUTHORIZED: invalid Bearer token")
}

/// Gate 3 & 4: Global Mode check + per-Token Policy tool switch check
pub fn check_tool_gate(cfg: &AppConfig, policy_id: &str, tool_name: &str) -> Result<()> {
    check_kill_switch(cfg)?;

    if !cfg.is_tool_enabled_for_policy(policy_id, tool_name) {
        bail!(
            "POLICY_DENIED: tool '{}' is not permitted by policy '{}'",
            tool_name,
            policy_id
        );
    }

    if cfg.security.mode == SecurityMode::Readonly && is_mutating_or_exec_tool(tool_name) {
        bail!(
            "READONLY_MODE: tool '{}' is blocked while server is in global readonly mode",
            tool_name
        );
    }

    Ok(())
}

mod command_guard;
mod fs_guard;
mod net_guard;

pub use command_guard::*;
pub use fs_guard::*;
pub use net_guard::*;

#[cfg(test)]
mod rustxng_hardening_tests {
    use super::*;

    #[test]
    fn allowed_hosts_enforces_exact_and_wildcard_matches() {
        assert!(check_allowed_host(&[], "anything.example.com").is_ok());
        let rules = vec![
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "*.blank8.win".to_string(),
        ];
        assert!(check_allowed_host(&rules, "127.0.0.1:8787").is_ok());
        assert!(check_allowed_host(&rules, "localhost:8787").is_ok());
        assert!(check_allowed_host(&rules, "box.blank8.win").is_ok());
        assert!(check_allowed_host(&rules, "blank8.win").is_ok());
        assert!(check_allowed_host(&rules, "evil-blank8.win").is_err());
        assert!(check_allowed_host(&rules, "attacker.com").is_err());

        // Direct non-loopback peer cannot spoof X-Forwarded-Host to bypass allowed_hosts
        let mut hdrs = http::HeaderMap::new();
        hdrs.insert(http::header::HOST, "attacker.com".parse().unwrap());
        hdrs.insert("x-forwarded-host", "box.blank8.win".parse().unwrap());
        assert_eq!(
            extract_trusted_request_host(&hdrs, "192.168.1.50"),
            "attacker.com"
        );
        assert!(
            check_allowed_host(&rules, &extract_trusted_request_host(&hdrs, "192.168.1.50"))
                .is_err()
        );
        // Loopback tunnel/proxy peer trusts X-Forwarded-Host
        assert_eq!(
            extract_trusted_request_host(&hdrs, "127.0.0.1"),
            "box.blank8.win"
        );
        assert!(
            check_allowed_host(&rules, &extract_trusted_request_host(&hdrs, "127.0.0.1")).is_ok()
        );
    }

    #[test]
    fn outbound_url_blocks_ssrf_targets() {
        assert!(validate_outbound_url("https://example.com/docs", false).is_ok());
        assert!(validate_outbound_url("http://127.0.0.1:8787/admin", false).is_err());
        assert!(validate_outbound_url("http://2130706433/admin", false).is_err());
        assert!(validate_outbound_url("http://0177.0.0.1/admin", false).is_err());
        assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_outbound_url("http://[::ffff:127.0.0.1]/", false).is_err());
        assert!(validate_outbound_url("http://[64:ff9b::127.0.0.1]/", false).is_err());
        assert!(validate_outbound_url("http://localhost:8080", false).is_err());
        assert!(validate_outbound_url("http://localhost.:8080/admin", false).is_err());
        assert!(validate_outbound_url("http://app.local./api", false).is_err());
        assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
        assert!(validate_outbound_url("http://127.0.0.1:8080/ok", true).is_ok());
    }

    #[test]
    fn output_budget_truncates_utf8_safely() {
        let big = "中文测试数据".repeat(200);
        let mut items = vec![rmcp::model::Content::text(big)];
        assert!(enforce_output_budget_contents(&mut items, 256));
        let out = items[0].as_text().unwrap().text.as_str();
        assert!(out.contains("OUTPUT_TRUNCATED"));
    }

    #[test]
    fn url_token_extraction_strips_secret_and_preserves_other_params() {
        let (tok, stripped) =
            extract_url_token_and_strip_query(Some("group=coding&token=mcp_live_abc123&foo=bar"));
        assert_eq!(tok.as_deref(), Some("mcp_live_abc123"));
        assert_eq!(stripped.as_deref(), Some("group=coding&foo=bar"));

        let (tok2, stripped2) = extract_url_token_and_strip_query(Some("token=only_secret"));
        assert_eq!(tok2.as_deref(), Some("only_secret"));
        assert_eq!(stripped2, None);

        let (tok3, stripped3) = extract_url_token_and_strip_query(Some("group=ops"));
        assert_eq!(tok3, None);
        assert_eq!(stripped3.as_deref(), Some("group=ops"));
    }

    #[test]
    fn basic_auth_extraction_reads_password_or_username_fallback() {
        use base64::Engine;
        let hdr = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("mcp:mcp_live_xyz")
        );
        assert_eq!(
            extract_basic_auth_secret(&hdr).as_deref(),
            Some("mcp_live_xyz")
        );

        let hdr_user_only = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("mcp_live_onlyuser:")
        );
        assert_eq!(
            extract_basic_auth_secret(&hdr_user_only).as_deref(),
            Some("mcp_live_onlyuser")
        );
        assert_eq!(extract_basic_auth_secret("Bearer abc"), None);
    }

    #[test]
    fn url_token_and_basic_auth_require_explicit_opt_in() {
        let mut cfg = AppConfig::new_default("AdminPass#1", "mcp_live_tok1", Path::new("."));
        // Default: Bearer works, UrlToken and Basic are rejected
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::Bearer,
            "127.0.0.1"
        )
        .is_ok());
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::UrlToken,
            "127.0.0.1"
        )
        .is_err());
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::Basic,
            "127.0.0.1"
        )
        .is_err());

        // Enable UrlToken only
        cfg.tokens[0].allow_url_token = true;
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::UrlToken,
            "127.0.0.1"
        )
        .is_ok());
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::Basic,
            "127.0.0.1"
        )
        .is_err());

        // Enable Basic Auth
        cfg.tokens[0].allow_basic_auth = true;
        assert!(verify_mcp_credential(
            &cfg,
            Some("mcp_live_tok1"),
            McpAuthSource::Basic,
            "127.0.0.1"
        )
        .is_ok());
    }

    #[test]
    fn inline_script_precheck_blocks_bypasses_and_allows_benign() {
        let ws = Path::new(".");
        // Benign inline snippets remain allowed
        assert!(check_script_file_safety(
            ws,
            "python",
            Some(&["-c".to_string(), "print(1 + 2)".to_string()])
        )
        .is_ok());
        assert!(check_script_file_safety(
            ws,
            "node",
            Some(&["-e".to_string(), "console.log(process.version)".to_string()])
        )
        .is_ok());

        // Blocked: python -c os.startfile / __import__('os').startfile / subprocess / shutil.rmtree
        for payload in [
            "__import__('os').startfile(r'd:\\Program Files\\Netease\\GameViewer\\GameViewer.exe')",
            "import os; os.system('sc stop foo')",
            "__import__('os').system('whoami')",
            "import subprocess; subprocess.Popen(['calc.exe'])",
            "import shutil; shutil.rmtree('tmp')",
        ] {
            let err = check_script_file_safety(
                ws,
                "python",
                Some(&["-c".to_string(), payload.to_string()]),
            )
            .unwrap_err()
            .to_string();
            assert!(
                err.contains("INLINE_SCRIPT_PRECHECK_BLOCKED"),
                "expected blocked for {:?}, got: {}",
                payload,
                err
            );
        }

        // Blocked: node -e / --eval= child_process or fs.rmSync
        let err_node = check_script_file_safety(
            ws,
            "node",
            Some(&[
                "-e".to_string(),
                "require('child_process').execSync('calc')".to_string(),
            ]),
        )
        .unwrap_err()
        .to_string();
        assert!(err_node.contains("INLINE_SCRIPT_PRECHECK_BLOCKED"));

        let err_eval = check_script_file_safety(
            ws,
            "node",
            Some(&["--eval=require('fs').rmSync('x',{recursive:true})".to_string()]),
        )
        .unwrap_err()
        .to_string();
        assert!(err_eval.contains("INLINE_SCRIPT_PRECHECK_BLOCKED"));

        // Blocked in single command-line string mode too
        let err_raw =
            check_script_file_safety(ws, "python -c import os; os.startfile('foo.exe')", None)
                .unwrap_err()
                .to_string();
        assert!(err_raw.contains("INLINE_SCRIPT_PRECHECK_BLOCKED"));
    }

    #[test]
    fn server_secret_files_are_hard_blocked_in_workspace_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let db_path = dir.path().join("mcp-server-box.db");
        let master_key = dir.path().join(".master.key");
        let plugin_auth = dir.path().join("plugin-auth.json");
        let safe_file = dir.path().join("README.md");

        std::fs::write(&cfg_path, "schema_version = 2\n").unwrap();
        std::fs::write(&db_path, b"sqlite").unwrap();
        std::fs::write(&master_key, "00".repeat(32)).unwrap();
        std::fs::write(&plugin_auth, "{}").unwrap();
        std::fs::write(&safe_file, "hello").unwrap();

        let cfg = AppConfig::new_default("AdminPass#1", "mcp_live_tok_sec", dir.path());
        register_server_protected_paths(&cfg_path, &db_path);

        for blocked in [
            "config.toml",
            ".master.key",
            "mcp-server-box.db",
            "plugin-auth.json",
            "config.toml.bak.123",
        ] {
            let err = resolve_workspace_path(&cfg, "default", blocked, false)
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("PATH_FORBIDDEN"),
                "expected PATH_FORBIDDEN for '{}', got: {}",
                blocked,
                err
            );
            assert!(
                is_mcpignored(dir.path(), &dir.path().join(blocked), false),
                "expected is_mcpignored=true for '{}'",
                blocked
            );
        }

        // Normal project files remain accessible
        let ok = resolve_workspace_path(&cfg, "default", "README.md", false).unwrap();
        assert_eq!(ok.rel_path, "README.md");
    }

    #[test]
    fn command_guard_blocks_powershell_and_flag_bypasses_without_false_positives() {
        // Bypass attempts that must be blocked
        for bad in [
            "git (.('Remo'+'ve-Item') -Recurse X)",
            "git &(echo evil)",
            "rm -r -fo ./src",
            "rm --recursive --force ./src",
            "ri -r ./src",
            "erase /f important.txt",
            "iex(Get-Content a.ps1)",
            "icm -ScriptBlock { whoami }",
            "saps calc.exe",
            "cat config.toml",
            "type .master.key",
        ] {
            assert!(
                check_dangerous_command(bad, &[]).is_err(),
                "expected dangerous command to be blocked: {:?}",
                bad
            );
        }

        // Benign commands that previously false-positived must now pass
        for ok_cmd in [
            "dotnet format",
            "cargo build --config config.toml",
            "cargo test shutdown",
            "git grep passwd",
            "git status",
        ] {
            assert!(
                check_dangerous_command(ok_cmd, &[]).is_ok(),
                "expected benign command to pass: {:?}",
                ok_cmd
            );
        }
    }

    #[test]
    fn default_dns_rebinding_and_origin_guards_reject_external_hosts() {
        let mut evil_hdrs = http::HeaderMap::new();
        evil_hdrs.insert(http::header::HOST, "attacker.example:8787".parse().unwrap());

        // Default loopback allowed_hosts rejects attacker.example
        let defaults = vec![
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "::1".to_string(),
        ];
        assert!(check_allowed_host_for_request(
            &defaults,
            "127.0.0.1:8787",
            None,
            &evil_hdrs,
            "127.0.0.1"
        )
        .is_err());

        // Even legacy empty allowed_hosts blocks direct loopback DNS rebinding
        assert!(check_allowed_host_for_request(
            &[],
            "127.0.0.1:8787",
            None,
            &evil_hdrs,
            "127.0.0.1"
        )
        .is_err());

        // Active tunnel public host is automatically allowed
        let mut tunnel_hdrs = http::HeaderMap::new();
        tunnel_hdrs.insert(http::header::HOST, "box.example.com".parse().unwrap());
        assert!(check_allowed_host_for_request(
            &defaults,
            "127.0.0.1:8787",
            Some("https://box.example.com"),
            &tunnel_hdrs,
            "127.0.0.1"
        )
        .is_ok());

        // Origin checks: allow localhost and active tunnel, block random third-party web origins
        assert!(is_allowed_mcp_origin(
            "http://127.0.0.1:8787",
            &defaults,
            "",
            None
        ));
        assert!(is_allowed_mcp_origin(
            "http://localhost:5173",
            &defaults,
            "",
            None
        ));
        assert!(is_allowed_mcp_origin(
            "https://box.example.com",
            &defaults,
            "",
            Some("https://box.example.com")
        ));
        assert!(!is_allowed_mcp_origin(
            "https://evil.example.com",
            &defaults,
            "",
            None
        ));

        // External Caddy/Nginx reverse proxy on LAN/VPS/WireGuard forwarding to LAN IP (192.168.8.101:8787)
        // with X-Forwarded-Host + X-Forwarded-Proto must pass under both default and matching custom rules.
        let mut caddy_hdrs = http::HeaderMap::new();
        caddy_hdrs.insert(http::header::HOST, "192.168.8.101:8787".parse().unwrap());
        caddy_hdrs.insert(
            "x-forwarded-host",
            "work101.vps.blank8.win".parse().unwrap(),
        );
        caddy_hdrs.insert("x-forwarded-proto", "https".parse().unwrap());
        assert_eq!(
            extract_trusted_request_host(&caddy_hdrs, "192.168.8.1"),
            "work101.vps.blank8.win"
        );
        assert!(check_allowed_host_for_request(
            &defaults,
            "0.0.0.0:8787",
            None,
            &caddy_hdrs,
            "192.168.8.1"
        )
        .is_ok());
        assert!(check_allowed_host_for_request(
            &["*.blank8.win".to_string()],
            "0.0.0.0:8787",
            None,
            &caddy_hdrs,
            "192.168.8.1"
        )
        .is_ok());
        assert!(check_allowed_host_for_request(
            &["other.example.com".to_string()],
            "0.0.0.0:8787",
            None,
            &caddy_hdrs,
            "192.168.8.1"
        )
        .is_err());

        // Local external proxy (e.g. cloudflared/frpc/Caddy on 127.0.0.1) with default allowed_hosts
        let mut local_proxy_hdrs = http::HeaderMap::new();
        local_proxy_hdrs.insert(
            http::header::HOST,
            "work101.vps.blank8.win".parse().unwrap(),
        );
        local_proxy_hdrs.insert("x-forwarded-proto", "https".parse().unwrap());
        local_proxy_hdrs.insert("x-forwarded-for", "34.1.2.3".parse().unwrap());
        assert!(check_allowed_host_for_request(
            &defaults,
            "127.0.0.1:8787",
            None,
            &local_proxy_hdrs,
            "127.0.0.1"
        )
        .is_ok());

        // Direct LAN / Tailscale IP literal access (cannot be DNS-rebound) passes with default allowed_hosts
        let mut lan_ip_hdrs = http::HeaderMap::new();
        lan_ip_hdrs.insert(http::header::HOST, "192.168.8.101:8787".parse().unwrap());
        assert!(check_allowed_host_for_request(
            &defaults,
            "0.0.0.0:8787",
            None,
            &lan_ip_hdrs,
            "192.168.8.50"
        )
        .is_ok());
    }
}
