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
        raw.split(',')
            .next()
            .and_then(|entry| {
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
pub fn resolve_caller_account_key(
    cfg: &AppConfig,
    client: &AuthenticatedClient,
) -> Option<String> {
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
            | "fs_rollback_batch"
            | "shell_exec"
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
            | "bot_record_run"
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

    let raw = headers
        .get("cf-connecting-ip")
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
pub fn extract_url_token_and_strip_query(raw_query: Option<&str>) -> (Option<String>, Option<String>) {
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
        bail!("IP_NOT_ALLOWED: client IP '{}' is not in global whitelist", client_ip);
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

/// Build `.mcpignore` matcher for a workspace root.
pub fn build_mcpignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let mcpignore = root.join(".mcpignore");
    if mcpignore.exists() {
        let _ = builder.add(mcpignore);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

/// Return a cached `Arc<Gitignore>` keyed by `(workspace_root, .mcpignore mtime + len)` so
/// directory walks and batch searches never re-read or recompile `.mcpignore` on every file.
pub fn cached_mcpignore(root: &Path) -> std::sync::Arc<Gitignore> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::SystemTime;

    type Stamp = Option<(Option<SystemTime>, u64)>;
    type IgnoreCache = HashMap<PathBuf, (Stamp, Arc<Gitignore>)>;
    static CACHE: OnceLock<Mutex<IgnoreCache>> = OnceLock::new();

    let mcpignore_path = root.join(".mcpignore");
    let stamp: Stamp = std::fs::metadata(&mcpignore_path)
        .ok()
        .map(|m| (m.modified().ok(), m.len()));

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let map = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_stamp, gi)) = map.get(root) {
            if *cached_stamp == stamp {
                return Arc::clone(gi);
            }
        }
    }

    let built = Arc::new(build_mcpignore(root));
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 128 && !map.contains_key(root) {
        map.clear();
    }
    map.insert(root.to_path_buf(), (stamp, Arc::clone(&built)));
    built
}

pub fn is_mcpignored(root: &Path, abs_path: &Path, is_dir: bool) -> bool {
    if let Ok(rel) = abs_path.strip_prefix(root) {
        if rel.as_os_str().is_empty() {
            return false;
        }
        let gi = cached_mcpignore(root);
        return gi.matched_path_or_any_parents(rel, is_dir).is_ignore();
    }
    false
}

/// Gate 5a: Token-level workspace allowlist check (normalizes `<workspace>@<task_id>` worktree syntax)
pub fn check_workspace_access(allowed_workspaces: &[String], workspace_name: &str) -> Result<()> {
    let base_name = workspace_name
        .split_once('@')
        .map(|(b, _)| b.trim())
        .filter(|b| !b.is_empty())
        .unwrap_or(workspace_name);
    if !allowed_workspaces.is_empty() && !allowed_workspaces.iter().any(|w| w == base_name) {
        bail!(
            "WORKSPACE_FORBIDDEN: token is not permitted to access workspace '{}'",
            workspace_name
        );
    }
    Ok(())
}

/// Gate 5b: Workspace path sandbox (canonicalize + dunce + symlink escape defense + .mcpignore)
pub fn resolve_workspace_path(
    cfg: &AppConfig,
    workspace_name: &str,
    rel_path: &str,
    require_write: bool,
) -> Result<ResolvedPath> {
    let (base_ws_query, worktree_task_id) = match workspace_name.split_once('@') {
        Some((base, tid)) if !base.trim().is_empty() && !tid.trim().is_empty() => {
            (base.trim(), Some(tid.trim()))
        }
        _ => (workspace_name, None),
    };

    let ws = cfg
        .find_workspace(base_ws_query)
        .ok_or_else(|| anyhow!("WORKSPACE_NOT_FOUND: workspace '{}' not configured", workspace_name))?;

    if require_write && ws.permission != WorkspacePermission::Rw {
        bail!(
            "WORKSPACE_READONLY: workspace '{}' is configured as RO",
            workspace_name
        );
    }

    let (effective_ws_name, root) = if let Some(tid) = worktree_task_id {
        let safe_tid = crate::tasks::validate_task_id(tid)?;
        let wt_dir = crate::worktree::compute_task_worktree_dir(
            Path::new(&ws.path),
            &ws.name,
            &safe_tid,
        )?;
        if !wt_dir.is_dir() {
            bail!(
                "WORKTREE_NOT_FOUND: task worktree '{}@{}' does not exist (call worktree_create first)",
                ws.name,
                safe_tid
            );
        }
        let canon = dunce::canonicalize(&wt_dir)
            .map_err(|e| anyhow!("invalid worktree root '{}': {}", wt_dir.display(), e))?;
        (format!("{}@{}", ws.name, safe_tid), canon)
    } else {
        let canon = dunce::canonicalize(&ws.path)
            .map_err(|e| anyhow!("invalid workspace root '{}': {}", ws.path, e))?;
        (ws.name.clone(), canon)
    };

    let rel = rel_path.trim();
    if rel.contains('\0') {
        bail!("PATH_ESCAPE: NUL byte is forbidden in path");
    }
    #[cfg(windows)]
    if rel.contains(':') {
        bail!("PATH_ESCAPE: ':' (drive prefix or NTFS alternate data stream) is forbidden ('{}')", rel);
    }
    let rel_pb = PathBuf::from(rel);

    if rel_pb.is_absolute() {
        bail!("PATH_ESCAPE: absolute paths are forbidden ('{}')", rel);
    }
    for comp in rel_pb.components() {
        if matches!(comp, Component::ParentDir | Component::Prefix(_) | Component::RootDir) {
            bail!("PATH_ESCAPE: path traversal ('..') is forbidden ('{}')", rel);
        }
    }

    let candidate = if rel.is_empty() || rel == "." {
        root.clone()
    } else {
        root.join(&rel_pb)
    };

    let resolved = if candidate.exists() {
        dunce::canonicalize(&candidate)
            .map_err(|e| anyhow!("failed to resolve path '{}': {}", rel, e))?
    } else {
        let mut existing = candidate.as_path();
        let mut missing_parts = Vec::new();
        while !existing.exists() {
            if let Some(name) = existing.file_name() {
                missing_parts.push(name.to_os_string());
                existing = existing
                    .parent()
                    .ok_or_else(|| anyhow!("PATH_ESCAPE: invalid path '{}'", rel))?;
            } else {
                bail!("PATH_ESCAPE: invalid path '{}'", rel);
            }
        }
        let mut base = dunce::canonicalize(existing)?;
        for part in missing_parts.into_iter().rev() {
            base.push(part);
        }
        base
    };

    if !resolved.starts_with(&root) {
        bail!(
            "PATH_ESCAPE: resolved path escapes workspace '{}'",
            workspace_name
        );
    }

    let is_dir = resolved.is_dir();
    if is_mcpignored(&root, &resolved, is_dir) {
        bail!("PATH_IGNORED: '{}' is excluded by .mcpignore", rel);
    }

    let clean_rel = resolved
        .strip_prefix(&root)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");

    if require_write {
        crate::sandbox::check_protected_write_path(&cfg.security.sandbox, &clean_rel)?;
    }

    Ok(ResolvedPath {
        workspace_name: effective_ws_name,
        root,
        abs_path: resolved,
        rel_path: clean_rel,
    })
}

/// Mandatory env var masking for sensitive keys
pub fn mask_env_value(key: &str, val: &str) -> String {
    let upper = key.to_ascii_uppercase();
    const SENSITIVE_MARKERS: [&str; 5] = ["KEY", "SECRET", "TOKEN", "PASS", "PWD"];
    if SENSITIVE_MARKERS.iter().any(|m| upper.contains(m)) {
        "***REDACTED***".to_string()
    } else {
        val.to_string()
    }
}

/// Strictly allow only 127.0.0.1 / localhost / ::1 for local_http_probe
pub fn validate_local_probe_url(raw_url: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw_url).map_err(|e| anyhow!("INVALID_URL: {}", e))?;
    match url.scheme() {
        "http" | "https" => {}
        s => bail!("INVALID_SCHEME: only http/https allowed, got '{}'", s),
    }
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("INVALID_URL: missing host"))?
        .to_ascii_lowercase();
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" && host != "::1" {
        bail!(
            "HOST_FORBIDDEN: local_http_probe only permits 127.0.0.1 or localhost (got '{}')",
            host
        );
    }
    Ok(url)
}

/// Hardcoded high-risk command denylist + shell injection guard (inspired by Claude Code / Cursor command safety).
/// Runs BEFORE whitelist checks and ALSO guards persistent terminal builtins.
pub fn check_dangerous_command(command: &str, custom_blocked: &[String]) -> Result<()> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        bail!("EMPTY_COMMAND: command cannot be empty");
    }

    // 1. Block shell chaining / redirection / command substitution / variable expansion metacharacters
    const FORBIDDEN_META: [&str; 12] = [";", "&&", "||", "|", "`", "$(", "${", "\n", "\r", ">", "<", "&"];
    for pat in FORBIDDEN_META {
        if trimmed.contains(pat) {
            bail!(
                "COMMAND_FORBIDDEN: shell metacharacter '{}' is not allowed",
                pat
            );
        }
    }

    // Normalize whitespace & lowercase for pattern checks
    let norm = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = norm.to_ascii_lowercase();

    // 2. Hardcoded destructive / privilege-escalation / RCE / sensitive-path patterns
    const HARD_DENY_PATTERNS: &[(&str, &str)] = &[
        // Destructive filesystem & disk ops
        ("rm -rf", "recursive forced deletion"),
        ("rm -fr", "recursive forced deletion"),
        ("rmdir /s", "recursive directory deletion"),
        ("rd /s", "recursive directory deletion"),
        ("del /f", "forced file deletion"),
        ("del /q", "quiet batch file deletion"),
        ("remove-item", "PowerShell destructive Remove-Item"),
        ("format ", "disk formatting"),
        ("diskpart", "disk partitioning"),
        ("mkfs", "filesystem formatting"),
        ("dd if=", "raw disk write"),
        ("cipher /w", "disk wipe"),
        ("bcdedit", "boot configuration modification"),
        ("reg delete", "Windows registry deletion"),
        // Power / system state
        ("shutdown", "system shutdown"),
        ("reboot", "system reboot"),
        ("poweroff", "system poweroff"),
        ("stop-computer", "PowerShell shutdown"),
        ("restart-computer", "PowerShell reboot"),
        // Privilege escalation & account tampering
        ("sudo ", "privilege escalation (sudo)"),
        ("runas ", "privilege escalation (runas)"),
        ("chmod 777", "overly permissive chmod 777"),
        ("chown -r", "recursive ownership change"),
        ("net user", "Windows user account modification"),
        ("net localgroup", "Windows group modification"),
        ("icacls ", "Windows ACL modification"),
        ("passwd", "password modification"),
        // Remote code execution / obfuscation / persistence
        ("invoke-expression", "PowerShell Invoke-Expression"),
        ("iex ", "PowerShell IEX execution"),
        ("-encodedcommand", "encoded PowerShell command"),
        ("-enc ", "encoded PowerShell command"),
        ("certutil", "certutil download/decode abuse"),
        ("bitsadmin", "bitsadmin download abuse"),
        ("nc -e", "reverse shell"),
        ("ncat -e", "reverse shell"),
        ("schtasks", "scheduled task persistence"),
        ("crontab", "cron persistence"),
        // Destructive git operations
        ("git push --force", "destructive git force push"),
        ("git push -f", "destructive git force push"),
        ("git reset --hard", "destructive git hard reset"),
        ("git clean -f", "destructive git clean"),
        ("git clean -fd", "destructive git clean"),
        ("git clean -fx", "destructive git clean"),
        ("git clean -df", "destructive git clean"),
        // Sensitive host/server secrets & system files
        ("config.toml", "access to mcp-server-box config/secrets"),
        (".master.key", "access to mcp-server-box master encryption key"),
        ("plugin-auth.json", "access to mcp-server-box plugin credentials"),
        ("mcp-server-box.db", "access to mcp-server-box SQLite database"),
        (".ssh/id_rsa", "SSH private key access"),
        (".ssh\\id_rsa", "SSH private key access"),
        (".ssh/id_ed25519", "SSH private key access"),
        (".ssh\\id_ed25519", "SSH private key access"),
        ("/etc/shadow", "system password file access"),
        ("windows\\system32", "Windows System32 directory access"),
        ("windows/system32", "Windows System32 directory access"),
    ];

    for (pat, reason) in HARD_DENY_PATTERNS {
        if lower.contains(pat) {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: matched built-in guard '{}' ({})",
                pat,
                reason
            );
        }
    }

    // Case-sensitive check for `git branch -D` (force delete branch)
    if norm.contains("git branch -D") {
        bail!("DANGEROUS_COMMAND_BLOCKED: 'git branch -D' (force branch deletion) is blocked");
    }

    // 3. Guard dangerous inline interpreter one-liners (python -c / node -e)
    let is_inline_script = (lower.starts_with("python ") || lower.starts_with("python3 ") || lower.starts_with("node "))
        && (lower.contains(" -c ") || lower.contains(" -e "));
    if is_inline_script {
        const DANGEROUS_INLINE: &[&str] = &[
            "rmtree",
            "rmsync",
            "unlink",
            "os.system",
            "subprocess",
            "child_process",
            "exec(",
            "eval(",
        ];
        for pat in DANGEROUS_INLINE {
            if lower.contains(pat) {
                bail!(
                    "DANGEROUS_COMMAND_BLOCKED: dangerous inline interpreter call '{}' is blocked",
                    pat
                );
            }
        }
    }

    // 4. User-configured custom blocked patterns (case-insensitive substring match)
    for pat in custom_blocked {
        let p = pat.trim();
        if !p.is_empty() && lower.contains(&p.to_ascii_lowercase()) {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: matched custom security rule '{}'",
                p
            );
        }
    }

    Ok(())
}

/// Detect whether the current server process is running with elevated OS privileges
/// (Administrator token on Windows, root EUID 0 on Unix).
pub fn is_process_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;

        #[repr(C)]
        struct TokenElevation {
            token_is_elevated: u32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }

        #[link(name = "advapi32")]
        extern "system" {
            fn OpenProcessToken(
                process_handle: *mut c_void,
                desired_access: u32,
                token_handle: *mut *mut c_void,
            ) -> i32;
            fn GetTokenInformation(
                token_handle: *mut c_void,
                token_information_class: u32,
                token_information: *mut c_void,
                token_information_length: u32,
                return_length: *mut u32,
            ) -> i32;
        }

        unsafe {
            let mut token: *mut c_void = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
                return false;
            }
            let mut elevation = TokenElevation {
                token_is_elevated: 0,
            };
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&mut elevation as *mut TokenElevation).cast::<c_void>(),
                std::mem::size_of::<TokenElevation>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            ok != 0 && elevation.token_is_elevated != 0
        }
    }

    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }

    #[cfg(not(any(target_os = "windows", unix)))]
    {
        false
    }
}

/// Validate command against dangerous-command denylist AND policy whitelist.
pub fn validate_command_with_denylist(
    command: &str,
    whitelist: &[String],
    custom_blocked: &[String],
) -> Result<()> {
    validate_command_with_context(command, whitelist, custom_blocked, None, None, "policy command whitelist")
}

/// Validate command against dangerous-command denylist AND policy whitelist,
/// attaching actionable policy name and Web UI location hints on rejection.
pub fn validate_command_with_context(
    command: &str,
    whitelist: &[String],
    custom_blocked: &[String],
    policy_id: Option<&str>,
    policy_name: Option<&str>,
    whitelist_label: &str,
) -> Result<()> {
    check_dangerous_command(command, custom_blocked)?;

    let trimmed = command.trim();
    let first_token = trimmed
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow!("EMPTY_COMMAND"))?;
    let exe_name = Path::new(first_token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(first_token)
        .trim_end_matches(".exe");

    if !whitelist.iter().any(|allowed| allowed == exe_name) {
        if let (Some(pid), Some(pname)) = (policy_id, policy_name) {
            bail!(
                "COMMAND_NOT_WHITELISTED: '{}' is not in {} {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> {} and add '{}'.",
                exe_name,
                whitelist_label,
                whitelist,
                pname,
                pid,
                pname,
                whitelist_label,
                exe_name
            );
        }
        bail!(
            "COMMAND_NOT_WHITELISTED: '{}' is not in {} {:?}",
            exe_name,
            whitelist_label,
            whitelist
        );
    }
    Ok(())
}

/// Validate command against policy whitelist and built-in dangerous command guard.
#[allow(dead_code)]
pub fn validate_command_whitelist(command: &str, whitelist: &[String]) -> Result<()> {
    validate_command_with_denylist(command, whitelist, &[])
}

/// Static pre-check for local script files executed via an interpreter
/// (`python`, `python3`, `py`, `node`, `pwsh`, `powershell`, `bash`, `sh`, `cmd`).
/// Reads up to 256 KiB of any referenced script file before spawning the process and
/// blocks destructive file deletion / wipe / shell-escape patterns.
pub fn check_script_file_safety(
    workspace_root: &Path,
    command: &str,
    explicit_args: Option<&[String]>,
) -> Result<()> {
    use std::io::Read;
    const MAX_SCAN_BYTES: u64 = 256 * 1024;

    let (exe_token, arg_tokens): (String, Vec<String>) = match explicit_args {
        Some(args) => (
            command.trim().trim_matches(|c| c == '"' || c == '\'').to_string(),
            args.iter()
                .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                .collect(),
        ),
        None => {
            let mut parts = command.split_whitespace();
            let first = match parts.next() {
                Some(tok) => tok.trim_matches(|c| c == '"' || c == '\'').to_string(),
                None => return Ok(()),
            };
            let rest = parts
                .map(|s| s.trim_matches(|c| c == '"' || c == '\'').to_string())
                .collect();
            (first, rest)
        }
    };

    let exe_name = Path::new(&exe_token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&exe_token)
        .to_ascii_lowercase();
    let exe_name = exe_name.trim_end_matches(".exe");

    const INTERPRETERS: &[&str] = &[
        "python",
        "python3",
        "py",
        "node",
        "pwsh",
        "powershell",
        "bash",
        "sh",
        "cmd",
    ];
    if !INTERPRETERS.contains(&exe_name) {
        return Ok(());
    }

    // Direct destructive deletion / wipe patterns inside script files
    const SCRIPT_DIRECT_DENY: &[(&str, &str)] = &[
        ("shutil.rmtree", "recursive directory deletion (shutil.rmtree)"),
        (".rmtree(", "recursive directory deletion (.rmtree)"),
        ("fs.rmsync", "recursive/forced file deletion (fs.rmSync)"),
        (".rmsync(", "recursive/forced file deletion (.rmSync)"),
        ("fs.rmdirsync", "directory deletion (fs.rmdirSync)"),
        (".rmdirsync(", "directory deletion (.rmdirSync)"),
        ("fs.promises.rm", "file/dir deletion (fs.promises.rm)"),
        ("fs.promises.unlink", "file deletion (fs.promises.unlink)"),
        ("fs.unlinksync", "file deletion (fs.unlinkSync)"),
        (".unlinksync(", "file deletion (.unlinkSync)"),
        ("rimraf", "recursive deletion (rimraf)"),
        ("os.remove(", "file deletion (os.remove)"),
        ("os.unlink(", "file deletion (os.unlink)"),
        (".unlink(", "file deletion (.unlink)"),
        ("remove-item", "PowerShell destructive Remove-Item"),
        ("del /f", "forced file deletion (del /f)"),
        ("del /q", "quiet batch file deletion (del /q)"),
        ("rd /s", "recursive directory deletion (rd /s)"),
        ("rmdir /s", "recursive directory deletion (rmdir /s)"),
        ("rm -rf", "recursive forced deletion (rm -rf)"),
        ("rm -fr", "recursive forced deletion (rm -fr)"),
        ("diskpart", "disk partitioning"),
        ("cipher /w", "disk wipe"),
        ("reg delete", "Windows registry deletion"),
    ];

    const SHELL_ESCAPE_PRIMITIVES: &[&str] = &[
        "os.system(",
        "os.popen(",
        "subprocess.",
        "child_process",
        "execsync(",
        "spawnsync(",
    ];

    const DESTRUCTIVE_SHELL_KEYWORDS: &[&str] = &[
        "rm -",
        "rmdir",
        "del ",
        "erase ",
        "remove-item",
        "unlink",
        "rmtree",
        "diskpart",
        "cipher",
        "format ",
        "reg delete",
        "shutdown",
        "schtasks",
    ];

    const SCRIPT_EXTS: &[&str] = &[
        "py", "js", "mjs", "cjs", "ts", "ps1", "sh", "bash", "bat", "cmd",
    ];

    // Extra bypass rules enforced strictly on inline code flags (`python -c`, `node -e`/`--eval`/`-p`, etc.)
    // so whitelisted interpreters cannot be used to bypass `shell_whitelist` or `desktop_launch_app`.
    const INLINE_BYPASS_DENY: &[(&str, &str)] = &[
        (".startfile(", "arbitrary executable launch via os.startfile (use desktop_launch_app instead)"),
        ("shellexecute", "arbitrary ShellExecute invocation (use desktop_launch_app instead)"),
        ("win32process.createprocess", "arbitrary Win32 CreateProcess invocation"),
        ("ctypes.windll.shell32", "direct shell32 FFI invocation"),
        ("os.system(", "inline shell escape via os.system (use whitelisted shell_exec directly)"),
        (").system(", "inline shell escape via dynamic os.system (use whitelisted shell_exec directly)"),
        ("os.popen(", "inline shell escape via os.popen (use whitelisted shell_exec directly)"),
        (").popen(", "inline shell escape via dynamic os.popen (use whitelisted shell_exec directly)"),
        ("subprocess.popen(", "inline subprocess launch (use whitelisted shell_exec directly)"),
        ("subprocess.run(", "inline subprocess launch (use whitelisted shell_exec directly)"),
        ("subprocess.call(", "inline subprocess launch (use whitelisted shell_exec directly)"),
        ("subprocess.check_output(", "inline subprocess launch (use whitelisted shell_exec directly)"),
        ("subprocess.check_call(", "inline subprocess launch (use whitelisted shell_exec directly)"),
        ("child_process", "inline Node child_process shell escape (use whitelisted shell_exec directly)"),
        ("start-process", "inline Start-Process launch (use desktop_launch_app instead)"),
    ];

    let scan_inline_payload = |flag: &str, payload: &str| -> Result<()> {
        let lower = payload.to_ascii_lowercase();
        for (pat, reason) in SCRIPT_DIRECT_DENY {
            if lower.contains(pat) {
                bail!(
                    "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) matched static safety rule '{}' ({})",
                    exe_name,
                    flag,
                    pat,
                    reason
                );
            }
        }
        for (pat, reason) in INLINE_BYPASS_DENY {
            if lower.contains(pat) {
                bail!(
                    "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) matched bypass safety rule '{}' ({})",
                    exe_name,
                    flag,
                    pat,
                    reason
                );
            }
        }
        if SHELL_ESCAPE_PRIMITIVES.iter().any(|prim| lower.contains(prim)) {
            for kw in DESTRUCTIVE_SHELL_KEYWORDS {
                if lower.contains(kw) {
                    bail!(
                        "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) combines subprocess/shell execution with destructive keyword '{}'",
                        exe_name,
                        flag,
                        kw
                    );
                }
            }
        }
        Ok(())
    };

    let mut skip_next = false;
    let mut checked_positional = false;

    for (idx, tok) in arg_tokens.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let lower_tok = tok.to_ascii_lowercase();
        if let Some(rest) = lower_tok
            .strip_prefix("--eval=")
            .or_else(|| lower_tok.strip_prefix("-e="))
            .or_else(|| lower_tok.strip_prefix("--print="))
            .or_else(|| lower_tok.strip_prefix("-p="))
        {
            scan_inline_payload(&lower_tok[..lower_tok.len() - rest.len()], rest)?;
            continue;
        }
        if matches!(
            lower_tok.as_str(),
            "-c" | "-e" | "--eval" | "-p" | "--print" | "-command" | "/c" | "/k"
        ) {
            if explicit_args.is_some() {
                if let Some(payload) = arg_tokens.get(idx + 1) {
                    scan_inline_payload(&lower_tok, payload)?;
                }
                skip_next = true;
                continue;
            } else {
                // Single command-line string mode: remaining tokens belong to the inline snippet
                if idx + 1 < arg_tokens.len() {
                    let joined = arg_tokens[idx + 1..].join(" ");
                    scan_inline_payload(&lower_tok, &joined)?;
                }
                break;
            }
        }
        if lower_tok == "-m" {
            skip_next = true;
            continue;
        }
        if tok.is_empty() || tok.starts_with('-') || tok.starts_with('/') {
            continue;
        }

        let p = Path::new(tok);
        let has_script_ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| SCRIPT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false);

        if !has_script_ext && checked_positional {
            continue;
        }
        checked_positional = true;

        let candidate = if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace_root.join(p)
        };
        if !candidate.is_file() {
            continue;
        }

        let file = match std::fs::File::open(&candidate) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let mut buf = Vec::new();
        if file.take(MAX_SCAN_BYTES).read_to_end(&mut buf).is_err() {
            continue;
        }
        let content_lower = String::from_utf8_lossy(&buf).to_ascii_lowercase();

        for (pat, reason) in SCRIPT_DIRECT_DENY {
            if content_lower.contains(pat) {
                bail!(
                    "SCRIPT_STATIC_PRECHECK_BLOCKED: script '{}' matched static safety rule '{}' ({})",
                    tok,
                    pat,
                    reason
                );
            }
        }

        if SHELL_ESCAPE_PRIMITIVES
            .iter()
            .any(|prim| content_lower.contains(prim))
        {
            for kw in DESTRUCTIVE_SHELL_KEYWORDS {
                if content_lower.contains(kw) {
                    bail!(
                        "SCRIPT_STATIC_PRECHECK_BLOCKED: script '{}' combines subprocess/shell execution with destructive keyword '{}'",
                        tok,
                        kw
                    );
                }
            }
        }
    }

    Ok(())
}

/// Strip ANSI CSI/OSC color & cursor escape sequences from terminal/command output.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence ends with byte in 0x40..=0x7E ('@'..='~')
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence ends with BEL (\x07) or ST (\x1b\\)
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' {
                            break;
                        }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Strip ANSI codes; if output exceeds `max_bytes` (e.g. 10 KiB), preserve head 40% + tail 60%
/// and spool the complete cleaned output to `logs_dir/<label>_<id>.log` so Gemini never misses tail errors.
pub fn format_bounded_output(
    raw: &str,
    max_bytes: usize,
    logs_dir: &Path,
    label: &str,
) -> String {
    let cleaned = strip_ansi_codes(raw);
    let total = cleaned.len();
    if total <= max_bytes {
        return cleaned;
    }

    let head_budget = ((max_bytes * 4) / 10).max(512);
    let tail_budget = max_bytes.saturating_sub(head_budget).max(512);

    let mut head_end = head_budget.min(total);
    while head_end > 0 && !cleaned.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = total.saturating_sub(tail_budget).max(head_end);
    while tail_start < total && !cleaned.is_char_boundary(tail_start) {
        tail_start += 1;
    }

    let omitted = tail_start.saturating_sub(head_end);
    let log_note = {
        let safe_label: String = label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let fname = format!(
            "{}_{}.log",
            safe_label,
            &uuid::Uuid::new_v4().simple().to_string()[..10]
        );
        let full_path = logs_dir.join(fname);
        if std::fs::create_dir_all(logs_dir).is_ok()
            && std::fs::write(&full_path, cleaned.as_bytes()).is_ok()
        {
            format!(
                "full_log_path={}",
                crate::config::normalize_display_path(&full_path.to_string_lossy())
            )
        } else {
            "full_log_path=unavailable".to_string()
        }
    };

    format!(
        "{}\n\n... [output truncated: total {} bytes, omitted {} middle bytes (kept head {}B + tail {}B); {}] ...\n\n{}",
        &cleaned[..head_end],
        total,
        omitted,
        head_end,
        total - tail_start,
        log_note,
        &cleaned[tail_start..]
    )
}

/// UTF-8 safe truncation to max_bytes (default 32KB)
pub fn truncate_output(mut text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes.saturating_sub(64);
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let total = text.len();
    text.truncate(cut);
    text.push_str(&format!(
        "\n... [truncated: showing {} of {} bytes (limit {} bytes)]",
        cut, total, max_bytes
    ));
    text
}

/// Extract the trusted request host for DNS Rebinding (`server.allowed_hosts`) validation.
/// Reverse-proxy host headers (`X-Forwarded-Host`, `Forwarded: host=...`) are ONLY trusted when
/// the TCP peer is a local loopback address; direct LAN connections always validate the raw `Host` header.
pub fn extract_trusted_request_host(headers: &http::HeaderMap, peer_ip: &str) -> String {
    let hdr = |name: &str| -> Option<String> {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };
    let normalized_peer = peer_ip.strip_prefix("::ffff:").unwrap_or(peer_ip).trim();
    let is_loopback_peer = normalized_peer
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false);

    if is_loopback_peer {
        let xf_host = hdr("x-forwarded-host")
            .and_then(|v| v.split(',').next().map(str::trim).map(ToString::to_string))
            .filter(|s| !s.is_empty());
        let fwd_host = hdr("forwarded").as_deref().and_then(|raw| {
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
        if let Some(h) = xf_host.or(fwd_host) {
            return h;
        }
    }
    hdr("host").unwrap_or_default()
}

/// Normalize a `Host` / `X-Forwarded-Host` header value by stripping port (handling IPv6 `[::1]:8787`),
/// trailing FQDN dot, and lowercasing.
fn normalize_host_without_port(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return rest[..end].to_string();
        }
    }
    // IPv4 or hostname with optional :port
    let host_only = if trimmed.matches(':').count() == 1 {
        trimmed
            .rsplit_once(':')
            .map(|(host, _port)| host)
            .unwrap_or(&trimmed)
    } else {
        trimmed.as_str()
    };
    host_only.trim_end_matches('.').to_string()
}

/// Validate `request_host` against `server.allowed_hosts` (DNS Rebinding protection, inspired by RustXNG `mcp.allowed_hosts`).
/// When `allowed_hosts` has no non-empty entries, all hosts are allowed for backward compatibility with tunnels & reverse proxies.
/// Supports exact hostnames (port-insensitive), `localhost`/`127.0.0.1`/`::1`, and wildcard subdomains (`*.example.com`).
pub fn check_allowed_host(allowed_hosts: &[String], request_host: &str) -> Result<()> {
    let active_rules: Vec<String> = allowed_hosts
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if active_rules.is_empty() {
        return Ok(());
    }
    let norm_req = normalize_host_without_port(request_host);
    if norm_req.is_empty() {
        bail!("HOST_NOT_ALLOWED: missing Host header while server.allowed_hosts is enforced");
    }
    for r in active_rules {
        if r == "*" {
            return Ok(());
        }
        if let Some(raw_suffix) = r.strip_prefix("*.") {
            let suffix = normalize_host_without_port(raw_suffix);
            if !suffix.is_empty()
                && (norm_req == suffix || norm_req.ends_with(&format!(".{}", suffix)))
            {
                return Ok(());
            }
        } else {
            let norm_rule = normalize_host_without_port(&r);
            if norm_req == norm_rule {
                return Ok(());
            }
        }
    }
    bail!(
        "HOST_NOT_ALLOWED: Host '{}' is not permitted by server.allowed_hosts",
        request_host
    )
}

/// Check whether an IP address is non-global (loopback, RFC1918 private, link-local, CGNAT, ULA, multicast,
/// IPv4-mapped IPv6, NAT64 `64:ff9b::/96`, or 6to4 `2002::/16`) for SSRF defense.
pub fn is_non_global_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                // CGNAT 100.64.0.0/10
                || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
                // Benchmarking 198.18.0.0/15
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                // Reserved 240.0.0.0/4
                || o[0] >= 240
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_global_ip(std::net::IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            // NAT64 well-known prefix 64:ff9b::/96
            let is_nat64 = segs[0] == 0x0064
                && segs[1] == 0xff9b
                && segs[2] == 0
                && segs[3] == 0
                && segs[4] == 0
                && segs[5] == 0;
            // 6to4 2002::/16
            let is_6to4 = segs[0] == 0x2002;
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ula
                || is_link_local
                || is_nat64
                || is_6to4
        }
    }
}

/// Validate an outbound URL for scheme (`http`/`https`) and optionally block localhost / non-global IPs (SSRF defense).
pub fn validate_outbound_url(raw_url: &str, allow_private: bool) -> Result<url::Url> {
    let parsed = url::Url::parse(raw_url.trim())
        .map_err(|e| anyhow!("INVALID_URL: '{}' is not a valid URL ({})", raw_url, e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!(
            "INVALID_URL_SCHEME: only http:// and https:// are allowed (got '{}')",
            parsed.scheme()
        );
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow!("INVALID_URL: missing host in '{}'", raw_url))?;
    if !allow_private {
        match parsed.host() {
            Some(url::Host::Ipv4(v4)) => {
                if is_non_global_ip(std::net::IpAddr::V4(v4)) {
                    bail!(
                        "SSRF_BLOCKED: outbound request to non-global IP '{}' is forbidden",
                        v4
                    );
                }
            }
            Some(url::Host::Ipv6(v6)) => {
                if is_non_global_ip(std::net::IpAddr::V6(v6)) {
                    bail!(
                        "SSRF_BLOCKED: outbound request to non-global IP '{}' is forbidden",
                        v6
                    );
                }
            }
            Some(url::Host::Domain(dom)) => {
                let lower = dom.trim_end_matches('.').to_ascii_lowercase();
                if lower == "localhost"
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".local")
                    || lower.ends_with(".internal")
                {
                    bail!(
                        "SSRF_BLOCKED: outbound request to local/internal hostname '{}' is forbidden",
                        host
                    );
                }
            }
            None => bail!("INVALID_URL: missing host in '{}'", raw_url),
        }
    }
    Ok(parsed)
}

/// Enforce a global UTF-8 safe output byte budget across MCP text contents (preserves images untouched).
/// Returns `true` if any content item was truncated.
pub fn enforce_output_budget_contents(
    contents: &mut [rmcp::model::Content],
    max_bytes: usize,
) -> bool {
    if max_bytes == 0 {
        return false;
    }
    let mut remaining = max_bytes;
    let mut truncated_any = false;
    for item in contents.iter_mut() {
        if let rmcp::model::RawContent::Text(txt) = &mut item.raw {
            if remaining == 0 {
                if !txt.text.is_empty() {
                    truncated_any = true;
                    txt.text = "[OUTPUT_TRUNCATED: omitted]".to_string();
                }
                continue;
            }
            if txt.text.len() > remaining {
                truncated_any = true;
                let total = txt.text.len();
                let mut cut = remaining.saturating_sub(80);
                while cut > 0 && !txt.text.is_char_boundary(cut) {
                    cut -= 1;
                }
                txt.text.truncate(cut);
                txt.text.push_str(&format!(
                    "\n... [OUTPUT_TRUNCATED: showing {} of {} bytes (global limit {} bytes)]",
                    cut, total, max_bytes
                ));
                remaining = 0;
            } else {
                remaining = remaining.saturating_sub(txt.text.len());
            }
        }
    }
    truncated_any
}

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
        assert_eq!(extract_trusted_request_host(&hdrs, "192.168.1.50"), "attacker.com");
        assert!(check_allowed_host(&rules, &extract_trusted_request_host(&hdrs, "192.168.1.50")).is_err());
        // Loopback tunnel/proxy peer trusts X-Forwarded-Host
        assert_eq!(extract_trusted_request_host(&hdrs, "127.0.0.1"), "box.blank8.win");
        assert!(check_allowed_host(&rules, &extract_trusted_request_host(&hdrs, "127.0.0.1")).is_ok());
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
        assert_eq!(extract_basic_auth_secret(&hdr).as_deref(), Some("mcp_live_xyz"));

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
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::Bearer, "127.0.0.1").is_ok());
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::UrlToken, "127.0.0.1").is_err());
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::Basic, "127.0.0.1").is_err());

        // Enable UrlToken only
        cfg.tokens[0].allow_url_token = true;
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::UrlToken, "127.0.0.1").is_ok());
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::Basic, "127.0.0.1").is_err());

        // Enable Basic Auth
        cfg.tokens[0].allow_basic_auth = true;
        assert!(verify_mcp_credential(&cfg, Some("mcp_live_tok1"), McpAuthSource::Basic, "127.0.0.1").is_ok());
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
        let err_raw = check_script_file_safety(
            ws,
            "python -c import os; os.startfile('foo.exe')",
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(err_raw.contains("INLINE_SCRIPT_PRECHECK_BLOCKED"));
    }
}
