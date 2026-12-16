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
            | "fs_patch"
            | "fs_write"
            | "fs_delete"
            | "fs_move"
            | "fs_apply_edits"
            | "shell_exec"
            | "proc_start"
            | "proc_stop"
            | "term_open"
            | "term_send"
            | "term_close"
            | "desktop_open"
            | "desktop_close_window"
            | "desktop_ui_act"
            | "desktop_input"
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
        ("del /f", "forced file deletion"),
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

/// Validate command against dangerous-command denylist AND policy whitelist.
pub fn validate_command_with_denylist(
    command: &str,
    whitelist: &[String],
    custom_blocked: &[String],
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
        bail!(
            "COMMAND_NOT_WHITELISTED: '{}' is not in policy command whitelist {:?}",
            exe_name,
            whitelist
        );
    }
    Ok(())
}

/// Validate command against policy whitelist and built-in dangerous command guard.
pub fn validate_command_whitelist(command: &str, whitelist: &[String]) -> Result<()> {
    validate_command_with_denylist(command, whitelist, &[])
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
