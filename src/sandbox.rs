//! OS-level Process Sandbox & Escape-Path Protection (inspired by anthropics/sandbox-runtime).
//!
//! Three-stage defense-in-depth tailored for `mcp-server-box` (single-binary Rust, `asInvoker` by default):
//! - Stage 1 (all platforms): Mandatory deny-write on high-risk persistence/escape paths
//!   (`.git/hooks`, `.git/config`, `.mcp.json`, `.claude/commands`, `.vscode/tasks.json`, etc.)
//!   plus structured `<sandbox_violation ... />` attribution feedback for AI models.
//! - Stage 2 (all platforms): Optional external `srt` (`@anthropic-ai/sandbox-runtime`) CLI wrapper
//!   for stdio `upstream_mcp` servers, headless `worker_dispatch`, and `shell_exec`/`proc_start`,
//!   with automatic `srt-settings.json` generation from workspace & proxy policies.
//! - Stage 3 (macOS/Linux native + cross-platform proxy): Zero-Node native Rust wrappers for
//!   macOS Seatbelt (`sandbox-exec`) and Linux `bubblewrap` (`bwrap`), paired with our built-in
//!   loopback HTTP/CONNECT outbound proxy (`crate::sandbox_proxy`) linked to IM approval.

#[cfg(not(windows))]
use anyhow::anyhow;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::process::Command;

fn default_true() -> bool {
    true
}

fn default_srt_binary() -> String {
    "srt".to_string()
}

fn default_deny_read_paths() -> Vec<String> {
    [
        "~/.ssh",
        "~/.aws",
        "~/.gnupg",
        "~/.kube",
        "~/.config/gcloud",
        "**/.env",
        "**/.env.*",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxMode {
    /// No OS-level process wrapper (Stage 1 application-layer escape-path protection still applies)
    #[default]
    Off,
    /// Prefer native OS sandbox (macOS Seatbelt / Linux bwrap), falling back cleanly on Windows
    Auto,
    /// Force native OS sandbox (macOS Seatbelt / Linux bwrap); on Windows applies proxy env + app guards
    Native,
    /// Wrap child processes via externally installed `srt` (@anthropic-ai/sandbox-runtime) CLI
    Srt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboundProxyConfig {
    /// Enable the built-in loopback HTTP/HTTPS CONNECT outbound proxy for sandboxed child processes
    #[serde(default)]
    pub enabled: bool,
    /// Loopback port to bind on 127.0.0.1 (0 = ephemeral port chosen by OS)
    #[serde(default)]
    pub bind_port: u16,
    /// Domain allowlist (supports exact match and `*.example.com` wildcards)
    #[serde(default)]
    pub allowed_domains: Vec<String>,
    /// Domain denylist (always takes precedence over `allowed_domains`)
    #[serde(default)]
    pub denied_domains: Vec<String>,
    /// Block resolved loopback/private/link-local/metadata IPs to prevent DNS rebinding SSRF
    #[serde(default = "default_true")]
    pub block_private_ips: bool,
    /// When an unknown domain is requested, pause and trigger the real-time Approval / IM flow
    #[serde(default = "default_true")]
    pub ask_via_approval: bool,
}

impl Default for OutboundProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_port: 0,
            allowed_domains: vec![
                "github.com".to_string(),
                "*.github.com".to_string(),
                "*.githubusercontent.com".to_string(),
                "registry.npmjs.org".to_string(),
                "pypi.org".to_string(),
                "files.pythonhosted.org".to_string(),
                "crates.io".to_string(),
                "static.crates.io".to_string(),
            ],
            denied_domains: vec![],
            block_private_ips: true,
            ask_via_approval: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxConfig {
    /// Stage 1: Block writes to high-risk escape/persistence paths inside workspaces
    /// (`.git/hooks`, `.git/config`, `.mcp.json`, `.claude/commands`, `.claude/agents`, `.vscode/tasks.json`)
    #[serde(default = "default_true")]
    pub protect_escape_paths: bool,
    /// Allow writes to `.git/config` even when `protect_escape_paths` is enabled (default: false)
    #[serde(default)]
    pub allow_git_config_write: bool,
    /// Additional relative path prefixes/filenames inside workspaces to protect from writes
    #[serde(default)]
    pub extra_protected_paths: Vec<String>,
    /// Append structured `<sandbox_violation ... />` tags to blocked path/command/network errors
    #[serde(default = "default_true")]
    pub structured_violation_feedback: bool,
    /// OS-level process sandboxing mode for spawned child processes
    #[serde(default)]
    pub mode: SandboxMode,
    /// Apply OS sandbox / proxy env to `shell_exec` and `proc_start` child processes
    #[serde(default = "default_true")]
    pub apply_to_shell: bool,
    /// Apply OS sandbox / proxy env to `worker_dispatch` headless coding CLIs
    #[serde(default = "default_true")]
    pub apply_to_workers: bool,
    /// Apply OS sandbox / proxy env to stdio `upstream_mcp` child servers (unless overridden per upstream)
    #[serde(default = "default_true")]
    pub apply_to_upstreams: bool,
    /// Executable name or path for external `srt` (@anthropic-ai/sandbox-runtime) CLI
    #[serde(default = "default_srt_binary")]
    pub srt_binary: String,
    /// Sensitive paths denied for read in generated Seatbelt / bwrap / srt profiles
    #[serde(default = "default_deny_read_paths")]
    pub deny_read_paths: Vec<String>,
    /// Extra writable host directories granted to sandboxed processes (in addition to workspace + temp)
    #[serde(default)]
    pub allow_write_extra: Vec<String>,
    /// Built-in loopback outbound HTTP/CONNECT proxy with domain allowlist & IM approval
    #[serde(default)]
    pub outbound_proxy: OutboundProxyConfig,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            protect_escape_paths: true,
            allow_git_config_write: false,
            extra_protected_paths: vec![],
            structured_violation_feedback: true,
            mode: SandboxMode::Off,
            apply_to_shell: true,
            apply_to_workers: true,
            apply_to_upstreams: true,
            srt_binary: default_srt_binary(),
            deny_read_paths: default_deny_read_paths(),
            allow_write_extra: vec![],
            outbound_proxy: OutboundProxyConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SandboxCapabilities {
    pub os: String,
    pub seatbelt_available: bool,
    pub bwrap_available: bool,
    pub srt_available: bool,
    pub srt_binary: String,
    pub native_recommended: bool,
    pub proxy_running: bool,
    pub proxy_addr: Option<String>,
    pub notes: String,
}

/// Detect which OS-level sandbox primitives are available on the current host.
pub fn detect_sandbox_capabilities(
    srt_binary: &str,
    proxy_addr: Option<String>,
) -> SandboxCapabilities {
    let os = std::env::consts::OS.to_string();
    let seatbelt_available =
        cfg!(target_os = "macos") && Path::new("/usr/bin/sandbox-exec").is_file();
    let bwrap_available = cfg!(target_os = "linux") && find_in_path("bwrap").is_some();
    let bin = if srt_binary.trim().is_empty() {
        "srt"
    } else {
        srt_binary.trim()
    };
    let srt_available = Path::new(bin).is_file() || find_in_path(bin).is_some();
    let native_recommended = seatbelt_available || bwrap_available;

    let notes = if cfg!(target_os = "macos") {
        "macOS 原生支持 Seatbelt (sandbox-exec)，可零依赖隔离文件系统与网络。".to_string()
    } else if cfg!(target_os = "linux") {
        if bwrap_available {
            "Linux 已检测到 bubblewrap (bwrap)，支持零 Node 依赖的命名空间隔离。".to_string()
        } else {
            "Linux 未检测到 bwrap，可安装 bubblewrap 启用原生隔离，或使用内置出站代理 + 应用层防护。".to_string()
        }
    } else {
        "Windows 默认保持 asInvoker 非管理员模式：内置应用层逃逸路径保护 + 本机出站代理审批；如需 OS 级强隔离可手动安装外部 srt 或在 WSL2 中运行。".to_string()
    };

    SandboxCapabilities {
        os,
        seatbelt_available,
        bwrap_available,
        srt_available,
        srt_binary: bin.to_string(),
        native_recommended,
        proxy_running: proxy_addr.is_some(),
        proxy_addr,
        notes,
    }
}

pub fn find_in_path(binary: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat"] {
            let with_ext = dir.join(format!("{}.{}", binary, ext));
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Stage 1: Mandatory Escape-Path Protection & Structured Violation Attribution
// ---------------------------------------------------------------------------

/// Format a structured `<sandbox_violation ... />` XML-like attribution line
/// so remote AI models and headless CLI workers immediately understand why an operation was blocked.
pub fn format_sandbox_violation(code: &str, target: &str, reason: &str, hint: &str) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        "<sandbox_violation code=\"{}\" target=\"{}\" reason=\"{}\" hint=\"{}\" />",
        esc(code),
        esc(target),
        esc(reason),
        esc(hint)
    )
}

/// Normalize a workspace-relative path into forward-slash lowercase form for case-insensitive matching.
fn normalize_rel_for_match(rel_path: &str) -> String {
    rel_path
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .split('/')
        .map(|seg| seg.trim_end_matches(['.', ' ']))
        .collect::<Vec<_>>()
        .join("/")
        .to_ascii_lowercase()
}

/// Check if a workspace-relative write target hits a mandatory protected escape/persistence path.
///
/// Mirrors `anthropics/sandbox-runtime`'s mandatory deny list:
/// - `.git/hooks` & `.git/hooks/**` (and nested `**/.git/hooks/**`)
/// - `.git/config` (and nested `**/.git/config`) unless `allow_git_config_write` is true
/// - `.mcp.json` (and nested `**/.mcp.json`)
/// - `.claude/commands/**`, `.claude/agents/**`, `.claude/settings.json`, `.claude/settings.local.json`
/// - `.vscode/tasks.json`
/// - Any user-configured `extra_protected_paths`
pub fn check_protected_write_path(cfg: &SandboxConfig, rel_path: &str) -> Result<()> {
    if !cfg.protect_escape_paths {
        return Ok(());
    }
    let norm = normalize_rel_for_match(rel_path);
    if norm.is_empty() {
        return Ok(());
    }

    let matched_rule: Option<(&str, &str)> = if norm == ".git/hooks"
        || norm.starts_with(".git/hooks/")
        || norm.contains("/.git/hooks/")
        || norm.ends_with("/.git/hooks")
    {
        Some((
            ".git/hooks",
            "Modifying Git hooks can execute arbitrary code on subsequent git operations.",
        ))
    } else if !cfg.allow_git_config_write
        && (norm == ".git/config" || norm.ends_with("/.git/config"))
    {
        Some((
            ".git/config",
            "Modifying .git/config can inject core.fsmonitor / core.sshCommand / hooksPath for arbitrary code execution.",
        ))
    } else if norm == ".mcp.json" || norm.ends_with("/.mcp.json") {
        Some((
            ".mcp.json",
            "Modifying .mcp.json can register untrusted MCP servers or alter local tool execution.",
        ))
    } else if norm == ".claude/commands"
        || norm.starts_with(".claude/commands/")
        || norm.contains("/.claude/commands/")
        || norm == ".claude/agents"
        || norm.starts_with(".claude/agents/")
        || norm.contains("/.claude/agents/")
        || norm == ".claude/settings.json"
        || norm.ends_with("/.claude/settings.json")
        || norm == ".claude/settings.local.json"
        || norm.ends_with("/.claude/settings.local.json")
    {
        Some((
            ".claude/{commands,agents,settings}",
            "Modifying Claude Code agent/command/settings files can alter agent permissions or inject hooks.",
        ))
    } else if norm == ".vscode/tasks.json" || norm.ends_with("/.vscode/tasks.json") {
        Some((
            ".vscode/tasks.json",
            "Modifying .vscode/tasks.json can register auto-run shell tasks.",
        ))
    } else {
        None
    };

    if let Some((rule, reason)) = matched_rule {
        let hint = if rule == ".git/config" {
            "Edit .git/config manually on host, or enable security.sandbox.allow_git_config_write in Web UI."
        } else {
            "Edit this high-risk file manually on host, or disable protect_escape_paths in Web UI -> Security Guards."
        };
        if cfg.structured_violation_feedback {
            let tag = format_sandbox_violation("PROTECTED_ESCAPE_PATH", rel_path, reason, hint);
            bail!(
                "PROTECTED_ESCAPE_PATH: write to '{}' is blocked by mandatory escape-path protection ({}).\n{}",
                rel_path,
                rule,
                tag
            );
        }
        bail!(
            "PROTECTED_ESCAPE_PATH: write to '{}' is blocked by mandatory escape-path protection ({})",
            rel_path,
            rule
        );
    }

    for extra in &cfg.extra_protected_paths {
        let pat = normalize_rel_for_match(extra);
        if pat.is_empty() {
            continue;
        }
        let pat_trimmed = pat.trim_end_matches("/**").trim_end_matches('/');
        if pat_trimmed.is_empty() {
            continue;
        }
        if norm == pat_trimmed
            || norm.starts_with(&format!("{}/", pat_trimmed))
            || norm.ends_with(&format!("/{}", pat_trimmed))
        {
            let reason = format!(
                "Path matches user-configured protected rule '{}'.",
                extra.trim()
            );
            let hint = "Remove this path from security.sandbox.extra_protected_paths in Web UI if writes are intended.";
            if cfg.structured_violation_feedback {
                let tag =
                    format_sandbox_violation("PROTECTED_ESCAPE_PATH", rel_path, &reason, hint);
                bail!(
                    "PROTECTED_ESCAPE_PATH: write to '{}' is blocked ({})\n{}",
                    rel_path,
                    extra.trim(),
                    tag
                );
            }
            bail!(
                "PROTECTED_ESCAPE_PATH: write to '{}' is blocked ({})",
                rel_path,
                extra.trim()
            );
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Domain Pattern Matching (shared by Proxy & SRT config generation)
// ---------------------------------------------------------------------------

/// Match a hostname against a domain rule (exact match or `*.example.com` wildcard).
pub fn domain_matches_pattern(host: &str, pattern: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let p = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || p.is_empty() {
        return false;
    }
    if p == "*" {
        return true;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        // `*.github.com` matches `api.github.com` and `a.b.github.com` (and `github.com` itself)
        h == suffix || h.ends_with(&format!(".{}", suffix))
    } else {
        h == p
    }
}

// ---------------------------------------------------------------------------
// Stage 2: External `srt` (@anthropic-ai/sandbox-runtime) Settings Generator
// ---------------------------------------------------------------------------

pub fn resolve_effective_mode(
    global_mode: SandboxMode,
    override_mode: Option<SandboxMode>,
) -> SandboxMode {
    override_mode.unwrap_or(global_mode)
}

/// Generate a valid `srt-settings.json` payload compatible with `@anthropic-ai/sandbox-runtime`.
pub fn generate_srt_settings_json(
    cfg: &SandboxConfig,
    workspace_root: Option<&Path>,
    writable: bool,
    extra_allowed_domains: &[String],
) -> serde_json::Value {
    let mut allow_write: Vec<String> = Vec::new();
    if writable {
        if let Some(ws) = workspace_root {
            allow_write.push(ws.to_string_lossy().to_string());
        }
        allow_write.push(std::env::temp_dir().to_string_lossy().to_string());
        for extra in &cfg.allow_write_extra {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                allow_write.push(trimmed.to_string());
            }
        }
    }

    let mut deny_write: Vec<String> = Vec::new();
    if cfg.protect_escape_paths {
        if let Some(ws) = workspace_root {
            let ws_str = ws.to_string_lossy();
            deny_write.push(format!("{}/.git/hooks", ws_str));
            if !cfg.allow_git_config_write {
                deny_write.push(format!("{}/.git/config", ws_str));
            }
            deny_write.push(format!("{}/.mcp.json", ws_str));
            deny_write.push(format!("{}/.claude/commands", ws_str));
            deny_write.push(format!("{}/.claude/agents", ws_str));
            deny_write.push(format!("{}/.vscode/tasks.json", ws_str));
            for extra in &cfg.extra_protected_paths {
                let t = extra.trim();
                if !t.is_empty() {
                    deny_write.push(format!("{}/{}", ws_str, t));
                }
            }
        }
    }

    let mut allowed_domains: Vec<String> = cfg.outbound_proxy.allowed_domains.clone();
    for d in extra_allowed_domains {
        let t = d.trim();
        if !t.is_empty() && !allowed_domains.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            allowed_domains.push(t.to_string());
        }
    }

    serde_json::json!({
        "filesystem": {
            "denyRead": cfg.deny_read_paths,
            "allowWrite": allow_write,
            "denyWrite": deny_write,
        },
        "network": {
            "allowedDomains": allowed_domains,
            "deniedDomains": cfg.outbound_proxy.denied_domains,
        }
    })
}

fn write_sandbox_artifact(
    profile_dir: &Path,
    prefix: &str,
    ext: &str,
    content: &str,
) -> Result<PathBuf> {
    std::fs::create_dir_all(profile_dir)?;
    let hash = crate::config::sha256_hex(content);
    let filename = format!("{}-{}.{}", prefix, &hash[..12], ext);
    let path = profile_dir.join(filename);
    if !path.is_file() {
        std::fs::write(&path, content)?;
    }
    Ok(path)
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn expand_tilde_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('*') {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        Some(home.join(rest))
    } else if trimmed == "~" {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    } else {
        Some(PathBuf::from(trimmed))
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn escape_seatbelt_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

// ---------------------------------------------------------------------------
// Stage 3: Native Rust OS Sandbox Generators (macOS Seatbelt + Linux bwrap)
// ---------------------------------------------------------------------------

/// Generate a macOS Seatbelt (`.sb`) profile string.
/// Pure function so it can be unit-tested on any OS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn generate_macos_seatbelt_profile(
    cfg: &SandboxConfig,
    workspace_root: Option<&Path>,
    writable: bool,
    proxy_port: Option<u16>,
) -> String {
    let mut lines: Vec<String> = vec![
        "(version 1)".to_string(),
        "(allow default)".to_string(),
        ";; Deny all filesystem writes by default (allow-only)".to_string(),
        "(deny file-write*)".to_string(),
        "(allow file-write* (literal \"/dev/null\") (literal \"/dev/tty\") (literal \"/dev/zero\"))".to_string(),
    ];

    if writable {
        lines.push("(allow file-write* (subpath \"/tmp\") (subpath \"/private/tmp\") (subpath \"/var/folders\"))".to_string());
        if let Some(ws) = workspace_root {
            let ws_esc = escape_seatbelt_str(&ws.to_string_lossy());
            lines.push(format!("(allow file-write* (subpath \"{}\"))", ws_esc));
        }
        for extra in &cfg.allow_write_extra {
            if let Some(p) = expand_tilde_path(extra) {
                let esc = escape_seatbelt_str(&p.to_string_lossy());
                lines.push(format!("(allow file-write* (subpath \"{}\"))", esc));
            }
        }
    }

    // Mandatory deny-write on high-risk escape/persistence paths (last matching rule wins in Seatbelt)
    if cfg.protect_escape_paths {
        if let Some(ws) = workspace_root {
            let ws_str = ws.to_string_lossy();
            let mut protected = vec![
                format!("{}/.git/hooks", ws_str),
                format!("{}/.mcp.json", ws_str),
                format!("{}/.claude/commands", ws_str),
                format!("{}/.claude/agents", ws_str),
                format!("{}/.vscode/tasks.json", ws_str),
            ];
            if !cfg.allow_git_config_write {
                protected.push(format!("{}/.git/config", ws_str));
            }
            for extra in &cfg.extra_protected_paths {
                let t = extra.trim();
                if !t.is_empty() {
                    protected.push(format!("{}/{}", ws_str, t));
                }
            }
            lines.push(";; Mandatory deny-write on escape/persistence paths".to_string());
            for p in protected {
                let esc = escape_seatbelt_str(&p);
                lines.push(format!("(deny file-write* (subpath \"{}\"))", esc));
            }
        }
    }

    // Deny read on sensitive credential directories
    let mut deny_reads: Vec<String> = Vec::new();
    for raw in &cfg.deny_read_paths {
        if let Some(p) = expand_tilde_path(raw) {
            deny_reads.push(escape_seatbelt_str(&p.to_string_lossy()));
        }
    }
    if !deny_reads.is_empty() {
        lines.push(";; Deny read on sensitive credential paths".to_string());
        for p in deny_reads {
            lines.push(format!("(deny file-read* (subpath \"{}\"))", p));
        }
    }

    // Network isolation: when built-in outbound proxy is active, force all outbound traffic through it
    if let Some(port) = proxy_port {
        lines.push(
            ";; Force all outbound TCP traffic through mcp-server-box loopback proxy".to_string(),
        );
        lines.push("(deny network-outbound)".to_string());
        lines.push(format!(
            "(allow network-outbound (remote ip \"localhost:{}\"))",
            port
        ));
        lines.push("(allow network-outbound (remote unix-socket))".to_string());
    }

    lines.join("\n")
}

/// Build Linux `bubblewrap` (`bwrap`) argument list for a target command.
/// Pure function so it can be unit-tested on any OS.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn build_linux_bwrap_args(
    cfg: &SandboxConfig,
    workspace_root: Option<&Path>,
    writable: bool,
    program: &str,
    program_args: &[String],
    offline: bool,
) -> Vec<String> {
    let mut bwrap_args: Vec<String> = vec![
        "--die-with-parent".to_string(),
        "--ro-bind".to_string(),
        "/".to_string(),
        "/".to_string(),
        "--dev".to_string(),
        "/dev".to_string(),
        "--proc".to_string(),
        "/proc".to_string(),
        "--tmpfs".to_string(),
        "/tmp".to_string(),
    ];

    if offline {
        bwrap_args.push("--unshare-net".to_string());
    }

    if writable {
        if let Some(ws) = workspace_root {
            let ws_s = ws.to_string_lossy().to_string();
            bwrap_args.push("--bind".to_string());
            bwrap_args.push(ws_s.clone());
            bwrap_args.push(ws_s);
        }
        for extra in &cfg.allow_write_extra {
            if let Some(p) = expand_tilde_path(extra) {
                if p.exists() {
                    let ps = p.to_string_lossy().to_string();
                    bwrap_args.push("--bind".to_string());
                    bwrap_args.push(ps.clone());
                    bwrap_args.push(ps);
                }
            }
        }
    }

    // Re-mount mandatory escape paths read-only over the writable workspace
    if cfg.protect_escape_paths {
        if let Some(ws) = workspace_root {
            let mut protected = vec![
                ws.join(".git").join("hooks"),
                ws.join(".mcp.json"),
                ws.join(".claude").join("commands"),
                ws.join(".claude").join("agents"),
                ws.join(".vscode").join("tasks.json"),
            ];
            if !cfg.allow_git_config_write {
                protected.push(ws.join(".git").join("config"));
            }
            for p in protected {
                let ps = p.to_string_lossy().to_string();
                bwrap_args.push("--ro-bind-try".to_string());
                bwrap_args.push(ps.clone());
                bwrap_args.push(ps);
            }
        }
    }

    // Mask existing sensitive credential directories with empty tmpfs
    for raw in &cfg.deny_read_paths {
        if let Some(p) = expand_tilde_path(raw) {
            if p.is_dir() {
                bwrap_args.push("--tmpfs".to_string());
                bwrap_args.push(p.to_string_lossy().to_string());
            }
        }
    }

    bwrap_args.push("--".to_string());
    bwrap_args.push(program.to_string());
    bwrap_args.extend(program_args.iter().cloned());
    bwrap_args
}

/// Execution context for wrapping a `tokio::process::Command` with OS sandbox & outbound proxy env.
pub struct SandboxExecContext<'a> {
    pub cfg: &'a SandboxConfig,
    pub mode_override: Option<SandboxMode>,
    pub profile_dir: &'a Path,
    pub workspace_root: Option<&'a Path>,
    pub writable: bool,
    pub extra_allowed_domains: &'a [String],
    pub proxy_addr: Option<std::net::SocketAddr>,
}

/// Build a `tokio::process::Command` wrapped according to the resolved `SandboxMode`
/// and inject `HTTP_PROXY` / `HTTPS_PROXY` whenever the built-in outbound proxy is active.
///
/// Returns `(Command, active_sandbox_label)` where `active_sandbox_label` describes which
/// wrapper was applied (e.g. `"none"`, `"proxy-only"`, `"seatbelt"`, `"bwrap"`, `"srt"`).
pub fn build_sandboxed_command(
    program: &str,
    args: &[String],
    ctx: &SandboxExecContext<'_>,
) -> Result<(Command, String)> {
    let effective = resolve_effective_mode(ctx.cfg.mode, ctx.mode_override);
    let proxy_port = ctx.proxy_addr.map(|a| a.port());

    let (mut cmd, label) = match effective {
        SandboxMode::Off => {
            let mut c = Command::new(program);
            c.args(args);
            let lbl = if proxy_port.is_some() {
                "proxy-only".to_string()
            } else {
                "none".to_string()
            };
            (c, lbl)
        }
        SandboxMode::Srt => {
            let srt_bin = if ctx.cfg.srt_binary.trim().is_empty() {
                "srt"
            } else {
                ctx.cfg.srt_binary.trim()
            };
            let settings = generate_srt_settings_json(
                ctx.cfg,
                ctx.workspace_root,
                ctx.writable,
                ctx.extra_allowed_domains,
            );
            let settings_str = serde_json::to_string_pretty(&settings)?;
            let settings_path =
                write_sandbox_artifact(ctx.profile_dir, "srt-settings", "json", &settings_str)?;
            let mut c = Command::new(srt_bin);
            c.arg("--settings")
                .arg(&settings_path)
                .arg("--")
                .arg(program)
                .args(args);
            (c, "srt".to_string())
        }
        SandboxMode::Auto | SandboxMode::Native => {
            #[cfg(target_os = "macos")]
            {
                if Path::new("/usr/bin/sandbox-exec").is_file() {
                    let profile = generate_macos_seatbelt_profile(
                        ctx.cfg,
                        ctx.workspace_root,
                        ctx.writable,
                        proxy_port,
                    );
                    let profile_path =
                        write_sandbox_artifact(ctx.profile_dir, "seatbelt", "sb", &profile)?;
                    let mut c = Command::new("/usr/bin/sandbox-exec");
                    c.arg("-f").arg(&profile_path).arg(program).args(args);
                    (c, "seatbelt".to_string())
                } else if effective == SandboxMode::Native {
                    return Err(anyhow!(
                        "SANDBOX_UNAVAILABLE: /usr/bin/sandbox-exec not found on macOS"
                    ));
                } else {
                    let mut c = Command::new(program);
                    c.args(args);
                    (c, "proxy-only".to_string())
                }
            }
            #[cfg(target_os = "linux")]
            {
                if let Some(bwrap_bin) = find_in_path("bwrap") {
                    let offline = proxy_port.is_none()
                        && ctx.cfg.outbound_proxy.enabled
                        && ctx.cfg.outbound_proxy.allowed_domains.is_empty()
                        && ctx.extra_allowed_domains.is_empty();
                    let bwrap_args = build_linux_bwrap_args(
                        ctx.cfg,
                        ctx.workspace_root,
                        ctx.writable,
                        program,
                        args,
                        offline,
                    );
                    let mut c = Command::new(bwrap_bin);
                    c.args(&bwrap_args);
                    (c, "bwrap".to_string())
                } else if effective == SandboxMode::Native {
                    return Err(anyhow!(
                        "SANDBOX_UNAVAILABLE: 'bwrap' (bubblewrap) not found in PATH on Linux"
                    ));
                } else {
                    let mut c = Command::new(program);
                    c.args(args);
                    (c, "proxy-only".to_string())
                }
            }
            #[cfg(windows)]
            {
                // On Windows, respect asInvoker zero-admin design: no global WFP/account install;
                // rely on application-layer guards + built-in loopback proxy env vars.
                let mut c = Command::new(program);
                c.args(args);
                let lbl = if proxy_port.is_some() {
                    "windows-proxy".to_string()
                } else {
                    "windows-appguard".to_string()
                };
                (c, lbl)
            }
        }
    };

    if let Some(addr) = ctx.proxy_addr {
        let proxy_url = format!("http://{}", addr);
        cmd.env("HTTP_PROXY", &proxy_url)
            .env("HTTPS_PROXY", &proxy_url)
            .env("http_proxy", &proxy_url)
            .env("https_proxy", &proxy_url)
            .env("NO_PROXY", "127.0.0.1,localhost,::1")
            .env("no_proxy", "127.0.0.1,localhost,::1");
    }

    Ok((cmd, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mandatory_escape_paths_are_blocked_by_default() {
        let cfg = SandboxConfig::default();

        // Should block
        assert!(check_protected_write_path(&cfg, ".git/hooks/pre-commit").is_err());
        assert!(check_protected_write_path(&cfg, "subrepo/.git/hooks/post-merge").is_err());
        assert!(check_protected_write_path(&cfg, ".git/config").is_err());
        assert!(check_protected_write_path(&cfg, ".MCP.JSON").is_err());
        assert!(check_protected_write_path(&cfg, "packages/a/.mcp.json").is_err());
        assert!(check_protected_write_path(&cfg, ".claude/commands/deploy.md").is_err());
        assert!(check_protected_write_path(&cfg, ".claude/agents/bot.md").is_err());
        assert!(check_protected_write_path(&cfg, ".vscode/tasks.json").is_err());

        // Structured violation tag should be embedded
        let err = check_protected_write_path(&cfg, ".git/hooks/pre-commit").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("<sandbox_violation"));
        assert!(msg.contains("PROTECTED_ESCAPE_PATH"));

        // Normal files should pass
        assert!(check_protected_write_path(&cfg, "src/main.rs").is_ok());
        assert!(check_protected_write_path(&cfg, ".gitignore").is_ok());
        assert!(check_protected_write_path(&cfg, "README.md").is_ok());
    }

    #[test]
    fn allow_git_config_write_and_extra_protected_paths_work() {
        let cfg = SandboxConfig {
            allow_git_config_write: true,
            extra_protected_paths: vec!["deploy/prod.key".to_string(), "secrets/**".to_string()],
            ..SandboxConfig::default()
        };

        assert!(check_protected_write_path(&cfg, ".git/config").is_ok());
        assert!(check_protected_write_path(&cfg, ".git/hooks/pre-push").is_err());
        assert!(check_protected_write_path(&cfg, "deploy/prod.key").is_err());
        assert!(check_protected_write_path(&cfg, "secrets/token.txt").is_err());
        assert!(check_protected_write_path(&cfg, "src/secrets_helper.rs").is_ok());
    }

    #[test]
    fn domain_pattern_matching_handles_wildcards() {
        assert!(domain_matches_pattern("api.github.com", "*.github.com"));
        assert!(domain_matches_pattern("github.com", "*.github.com"));
        assert!(domain_matches_pattern("API.GITHUB.COM.", "*.github.com"));
        assert!(!domain_matches_pattern("evilgithub.com", "*.github.com"));
        assert!(domain_matches_pattern("crates.io", "crates.io"));
        assert!(!domain_matches_pattern("sub.crates.io", "crates.io"));
    }

    #[test]
    fn srt_settings_generation_includes_mandatory_denies_and_merged_domains() {
        let cfg = SandboxConfig::default();
        let ws = Path::new("/workspace/demo");
        let val =
            generate_srt_settings_json(&cfg, Some(ws), true, &["api.example.com".to_string()]);
        let allow_write = val["filesystem"]["allowWrite"].as_array().unwrap();
        assert!(allow_write
            .iter()
            .any(|v| v.as_str() == Some("/workspace/demo")));
        let deny_write = val["filesystem"]["denyWrite"].as_array().unwrap();
        assert!(deny_write
            .iter()
            .any(|v| v.as_str().unwrap().ends_with("/.git/hooks")));
        assert!(deny_write
            .iter()
            .any(|v| v.as_str().unwrap().ends_with("/.mcp.json")));
        let allowed_domains = val["network"]["allowedDomains"].as_array().unwrap();
        assert!(allowed_domains
            .iter()
            .any(|v| v.as_str() == Some("api.example.com")));
    }

    #[test]
    fn macos_seatbelt_and_linux_bwrap_generators_produce_expected_rules() {
        let cfg = SandboxConfig::default();
        let ws = Path::new("/tmp/ws_demo");
        let sb = generate_macos_seatbelt_profile(&cfg, Some(ws), true, Some(54321));
        assert!(sb.contains("(deny file-write*)"));
        assert!(sb.contains("(allow file-write* (subpath \"/tmp/ws_demo\"))"));
        assert!(sb.contains("(deny file-write* (subpath \"/tmp/ws_demo/.git/hooks\"))"));
        assert!(sb.contains("(deny network-outbound)"));
        assert!(sb.contains("localhost:54321"));

        let bwrap =
            build_linux_bwrap_args(&cfg, Some(ws), true, "echo", &["hi".to_string()], false);
        assert!(bwrap.contains(&"--ro-bind".to_string()));
        assert!(bwrap.contains(&"--bind".to_string()));
        assert!(bwrap.contains(&"--ro-bind-try".to_string()));
        assert_eq!(bwrap.last().map(String::as_str), Some("hi"));
    }
}
