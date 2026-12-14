use crate::config::{sha256_hex, AppConfig, SecurityMode, WorkspacePermission};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AuthenticatedClient {
    pub token_name: String,
    pub client_ip: String,
    pub policy_id: String,
    pub allowed_workspaces: Vec<String>,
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
        "fs_patch" | "fs_write" | "fs_delete" | "shell_exec" | "proc_start" | "proc_stop"
    )
}

/// Extract the real client IP, honoring reverse-proxy forwarding headers
/// (`CF-Connecting-IP`, `True-Client-IP`, `X-Forwarded-For`, `X-Real-IP`) before falling back to peer IP.
pub fn extract_client_ip(headers: &http::HeaderMap, peer_ip: &str) -> String {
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
        .unwrap_or(peer_ip);

    raw.strip_prefix("::ffff:").unwrap_or(raw).to_string()
}

/// Gate 1: Global Kill Switch
pub fn check_kill_switch(cfg: &AppConfig) -> Result<()> {
    if cfg.security.kill_switch {
        bail!("KILL_SWITCH_ACTIVE: MCP server is in emergency shutdown mode");
    }
    Ok(())
}

/// Gate 2: Bearer Token + Expiration + Optional IP Whitelist (resolves bound policy_id)
pub fn verify_mcp_bearer(
    cfg: &AppConfig,
    bearer_token: Option<&str>,
    client_ip: &str,
) -> Result<AuthenticatedClient> {
    check_kill_switch(cfg)?;

    if !cfg.security.ip_whitelist.is_empty()
        && !cfg.security.ip_whitelist.iter().any(|ip| ip == client_ip)
    {
        bail!("IP_NOT_ALLOWED: client IP '{}' is not in global whitelist", client_ip);
    }

    let raw = bearer_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("UNAUTHORIZED: missing Bearer token"))?;

    let digest = sha256_hex(raw);
    let now = Utc::now();

    for tok in &cfg.tokens {
        if tok.token_hash == digest {
            if tok.revoked {
                bail!("UNAUTHORIZED: token '{}' has been revoked", tok.name);
            }
            if let Some(exp) = tok.expires_at {
                if exp < now {
                    bail!("UNAUTHORIZED: token '{}' has expired", tok.name);
                }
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

pub fn is_mcpignored(root: &Path, abs_path: &Path, is_dir: bool) -> bool {
    let gi = build_mcpignore(root);
    if let Ok(rel) = abs_path.strip_prefix(root) {
        if rel.as_os_str().is_empty() {
            return false;
        }
        return gi.matched_path_or_any_parents(rel, is_dir).is_ignore();
    }
    false
}

/// Gate 5a: Token-level workspace allowlist check
pub fn check_workspace_access(allowed_workspaces: &[String], workspace_name: &str) -> Result<()> {
    if !allowed_workspaces.is_empty() && !allowed_workspaces.iter().any(|w| w == workspace_name) {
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
    let ws = cfg
        .find_workspace(workspace_name)
        .ok_or_else(|| anyhow!("WORKSPACE_NOT_FOUND: workspace '{}' not configured", workspace_name))?;

    if require_write && ws.permission != WorkspacePermission::Rw {
        bail!(
            "WORKSPACE_READONLY: workspace '{}' is configured as RO",
            workspace_name
        );
    }

    let root = dunce::canonicalize(&ws.path)
        .map_err(|e| anyhow!("invalid workspace root '{}': {}", ws.path, e))?;

    let rel = rel_path.trim();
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

    Ok(ResolvedPath {
        workspace_name: ws.name.clone(),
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

/// Validate command against policy whitelist and block shell injection metacharacters
pub fn validate_command_whitelist(command: &str, whitelist: &[String]) -> Result<()> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        bail!("EMPTY_COMMAND: command cannot be empty");
    }

    const FORBIDDEN: [&str; 9] = [";", "&&", "||", "|", "`", "$(", "\n", "\r", ">"];
    for pat in FORBIDDEN {
        if trimmed.contains(pat) {
            bail!(
                "COMMAND_FORBIDDEN: shell metacharacter '{}' is not allowed",
                pat
            );
        }
    }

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
        bail!(
            "COMMAND_NOT_WHITELISTED: '{}' is not in policy command whitelist {:?}",
            exe_name,
            whitelist
        );
    }
    Ok(())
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
