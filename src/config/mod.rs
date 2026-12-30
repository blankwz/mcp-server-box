use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};


mod persistence;
mod plugins;
mod policy;

#[allow(unused_imports)]
pub use persistence::{backup_config_before_migration, harden_config_permissions};
#[allow(unused_imports)]
pub use plugins::*;
#[allow(unused_imports)]
pub use policy::*;

pub const CURRENT_CONFIG_SCHEMA_VERSION: u32 = 2;

fn default_legacy_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Config schema version used for safe backup-before-migration
    #[serde(default = "default_legacy_schema_version")]
    pub schema_version: u32,
    pub server: ServerConfig,
    pub admin: AdminConfig,
    pub security: SecurityConfig,
    /// Named security policy profiles (default: "low", "medium", "full") bound to individual tokens
    #[serde(default = "default_policies")]
    pub policies: Vec<PolicyProfile>,
    #[serde(default)]
    pub workspaces: Vec<WorkspaceConfig>,
    #[serde(default)]
    pub tokens: Vec<TokenConfig>,
    #[serde(default)]
    pub oauth_clients: Vec<OAuthClientConfig>,
    /// Local SKILL.md discovery configuration (injected into MCP ServerInfo.instructions)
    #[serde(default)]
    pub skills: SkillsConfig,
    /// Upstream MCP servers proxied & governed by mcp-server-box (e.g. Freefall, Playwright MCP)
    #[serde(default)]
    pub upstreams: Vec<UpstreamMcpConfig>,
    /// Virtual MCP Tool Groups exposed at `/mcp/g/{id}` with optional 3-meta-tool lazy-loading mode
    #[serde(default)]
    pub tool_groups: Vec<ToolGroupConfig>,
    /// Declarative REST-to-MCP bridge tools (exposed as `rest__<id>` when `builtin:protocol-bridge` is enabled)
    #[serde(default)]
    pub rest_bridges: Vec<crate::protocol_bridge::RestBridgeToolConfig>,
    /// Embedded tunnel-gui Sidecar configuration for public HTTPS access
    #[serde(default)]
    pub tunnel: TunnelConfig,
    /// Built-in quick phrases with global hotkey & tray floating picker
    #[serde(default)]
    pub quick_phrases: QuickPhrasesConfig,
    /// Local Magpie LLM gateway configuration for multi-model orchestration & token/cache-hit tracking
    #[serde(default)]
    pub magpie: MagpieConfig,
    /// Built-in RustXNG metasearch & web grounding sidecar plugin configuration
    #[serde(default)]
    pub rustxng: RustXngConfig,
    /// Presigned binary/image transfer URL & chunked binary write / ZIP extraction limits
    #[serde(default)]
    pub transfer: TransferConfig,
    /// Built-in Ops Toolbox plugin (scheduled log/security analysis, AI-generated approved scripts, reports & SMTP/Webhook alerts)
    #[serde(default)]
    pub ops_toolbox: OpsToolboxConfig,
    /// Multi-channel IM gateway (Telegram, Feishu, DingTalk, WeCom, Discord, Slack, QQ OneBot 11)
    #[serde(default)]
    pub channels: ChannelsConfig,
    /// Built-in Gemini API CLI plugin (`builtin:gemini-api`) configuration
    #[serde(default)]
    pub gemini_api: GeminiApiConfig,
    /// Built-in Gemini Web reverse-bridge plugin (`builtin:gemini-web`) configuration
    #[serde(default)]
    pub gemini_web: GeminiWebConfig,
}


pub(super) fn default_true() -> bool {
    true
}


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_db_path")]
    pub db_path: String,
    /// SSE keepalive comment interval in seconds (default: 15s, prevents Cloudflare Tunnel / proxy idle disconnects)
    #[serde(default = "default_sse_keep_alive_secs")]
    pub sse_keep_alive_secs: u64,
    /// MCP session idle TTL in seconds before soft auto-renewal (default: 7200s = 2 hours)
    #[serde(default = "default_mcp_session_ttl_secs")]
    pub mcp_session_ttl_secs: u64,
    /// TCP keepalive probe interval in seconds for accepted HTTP connections (default: 30s)
    #[serde(default = "default_tcp_keepalive_secs")]
    pub tcp_keepalive_secs: u64,
    /// Optional custom MCP server title advertised in ServerInfo.server_info.title
    #[serde(default)]
    pub mcp_title: Option<String>,
    /// Optional MCP server icon URL or data URI advertised in ServerInfo.server_info.icons
    #[serde(default)]
    pub mcp_icon_url: Option<String>,
    /// Host header allowlist for DNS Rebinding defense on `/mcp` (defaults to loopback hosts; supports exact match & `*.example.com`)
    #[serde(default = "default_allowed_hosts")]
    pub allowed_hosts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminConfig {
    #[serde(default = "default_admin_username")]
    pub username: String,
    pub password_hash: String,
    #[serde(default = "default_session_ttl_hours")]
    pub session_ttl_hours: u64,
    /// Optional RFC 6238 TOTP 2FA enabled flag
    #[serde(default)]
    pub totp_enabled: bool,
    /// Encrypted TOTP Base32 secret (`enc:v1:...`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp_secret: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecurityMode {
    Readonly,
    Readwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    #[serde(default = "default_mode")]
    pub mode: SecurityMode,
    #[serde(default)]
    pub kill_switch: bool,
    #[serde(default)]
    pub ip_whitelist: Vec<String>,
    #[serde(default = "default_max_output_bytes")]
    pub max_output_bytes: usize,
    #[serde(default = "default_shell_timeout_secs")]
    pub shell_timeout_secs: u64,
    /// Max seconds to hold a shell command synchronously before auto-promoting it to a background process (default: 45s, configurable up to 120s)
    #[serde(default = "default_smart_hold_secs")]
    pub smart_hold_secs: u64,
    /// Grace period (seconds) during which a rotated OAuth refresh_token remains valid for concurrent subagents (default: 300s)
    #[serde(default = "default_refresh_grace_secs")]
    pub refresh_token_grace_secs: i64,
    /// User-defined extra dangerous command patterns (case-insensitive substring match) always blocked across shell_exec / proc_start / term_send
    #[serde(default)]
    pub blocked_command_patterns: Vec<String>,
    /// Outbound tool-output secret & PII redaction rules
    #[serde(default)]
    pub redaction: crate::redaction::RedactionConfig,
    /// Real-time Human-in-the-Loop (HITL) approval queue rules for high-risk MCP tool calls
    #[serde(default)]
    pub approval: crate::approval::ApprovalConfig,
    /// Per-token sliding-window rate limit (requests per minute; 0 = unlimited)
    #[serde(default)]
    pub max_requests_per_minute: u32,
    /// Persistent tool rename/alias map (`old_tool_name -> canonical_tool_name`) for backward compatibility
    #[serde(default)]
    pub tool_aliases: std::collections::BTreeMap<String, String>,
    /// OS-level process sandboxing, mandatory escape-path protection, and loopback outbound proxy
    #[serde(default)]
    pub sandbox: crate::sandbox::SandboxConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum WorkspacePermission {
    Ro,
    Rw,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    pub name: String,
    pub path: String,
    pub permission: WorkspacePermission,
    /// Human & AI readable description of what this workspace/project is for.
    #[serde(default)]
    pub description: String,
    /// Optional aliases/nicknames (e.g. ["gTool", "工具箱项目"]) that AI/users can use to refer to this workspace.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Return the OS-standard per-user data directory for `mcp-server-box` config & SQLite database.
/// - Windows: `%APPDATA%\mcp-server-box` (fallback `%LOCALAPPDATA%\mcp-server-box` / `%USERPROFILE%\.mcp-server-box`)
/// - macOS: `~/Library/Application Support/mcp-server-box`
/// - Linux/Unix: `$XDG_CONFIG_HOME/mcp-server-box` or `~/.config/mcp-server-box`
pub fn default_user_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(appdata).join("mcp-server-box");
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("mcp-server-box");
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(profile).join(".mcp-server-box");
        }
        PathBuf::from(".")
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("mcp-server-box");
        }
        return PathBuf::from(".");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("mcp-server-box");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join(".config").join("mcp-server-box");
        }
        return PathBuf::from(".");
    }
}

/// Normalize a filesystem path for display/storage, stripping Windows extended-length `\\?\` prefixes.
pub fn normalize_display_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };
    let p = PathBuf::from(&stripped);
    if p.exists() {
        if let Ok(canon) = dunce::canonicalize(&p) {
            return canon.to_string_lossy().to_string();
        }
    }
    stripped
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub account: String,
    pub token_hash: String,
    pub token_prefix: String,
    #[serde(default)]
    pub token_value: Option<String>,
    #[serde(default = "default_policy_id")]
    pub policy_id: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub allowed_workspaces: Vec<String>,
    #[serde(default)]
    pub ip_whitelist: Vec<String>,
    #[serde(default)]
    pub tool_profile: String,
    /// Opt-in compatibility: allow authenticating `/mcp` via `?token=<secret>` query parameter
    /// (stripped immediately before logging/forwarding; default false)
    #[serde(default)]
    pub allow_url_token: bool,
    /// Opt-in compatibility: allow authenticating `/mcp` via `Authorization: Basic ...`
    /// (default false)
    #[serde(default)]
    pub allow_basic_auth: bool,
    #[serde(default)]
    pub revoked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthClientConfig {
    pub client_id: String,
    pub name: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub client_secret_hash: Option<String>,
    #[serde(default)]
    pub client_secret_prefix: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default = "default_policy_id")]
    pub default_policy_id: String,
    #[serde(default)]
    pub allowed_workspaces: Vec<String>,
    #[serde(default)]
    pub redirect_uris: Vec<String>,
    #[serde(default)]
    pub auto_approve: bool,
    pub created_at: DateTime<Utc>,
}

fn default_bind() -> String {
    "127.0.0.1:8787".to_string()
}

fn default_allowed_hosts() -> Vec<String> {
    vec![
        "127.0.0.1".to_string(),
        "localhost".to_string(),
        "::1".to_string(),
    ]
}

fn default_db_path() -> String {
    "mcp-server-box.db".to_string()
}

fn default_sse_keep_alive_secs() -> u64 {
    15
}

fn default_mcp_session_ttl_secs() -> u64 {
    7200
}

fn default_tcp_keepalive_secs() -> u64 {
    30
}

fn default_admin_username() -> String {
    "admin".to_string()
}

fn default_session_ttl_hours() -> u64 {
    24
}

fn default_mode() -> SecurityMode {
    SecurityMode::Readonly
}

fn default_max_output_bytes() -> usize {
    32 * 1024
}

fn default_shell_timeout_secs() -> u64 {
    30
}

fn default_smart_hold_secs() -> u64 {
    45
}

fn default_refresh_grace_secs() -> i64 {
    300
}

fn default_policy_id() -> String {
    "low".to_string()
}


pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_secret(prefix: &str, bytes_len: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes_len];
    rand::rng().fill_bytes(&mut buf);
    format!("{}{}", prefix, hex::encode(buf))
}
