use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_skills_paths")]
    pub paths: Vec<String>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            paths: default_skills_paths(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_skills_paths() -> Vec<String> {
    vec![
        "~/.mcp-server-box/skills".to_string(),
        "~/.agents/skills".to_string(),
        "~/.claude/skills".to_string(),
    ]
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminConfig {
    #[serde(default = "default_admin_username")]
    pub username: String,
    pub password_hash: String,
    #[serde(default = "default_session_ttl_hours")]
    pub session_ttl_hours: u64,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyProfile {
    pub id: String,          // "low" | "medium" | "full" | custom
    pub name: String,        // Display name
    pub level: String,       // "low" | "medium" | "full"
    pub description: String,
    pub enabled_tools: BTreeMap<String, bool>,
    #[serde(default)]
    pub shell_whitelist: Vec<String>,
    #[serde(default)]
    pub proc_whitelist: Vec<String>,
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
        return PathBuf::from(".");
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
    pub revoked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthClientConfig {
    pub client_id: String,
    pub name: String,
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
    pub created_at: DateTime<Utc>,
}

fn default_bind() -> String {
    "127.0.0.1:8787".to_string()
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

const READONLY_TOOLS: [&str; 17] = [
    "workspace_list",
    "fs_tree",
    "fs_read",
    "fs_read_batch",
    "fs_read_image",
    "fs_search",
    "fs_batch_search",
    "fs_quick_outline",
    "env_runtime",
    "env_vars",
    "env_ports",
    "sys_overview",
    "sys_processes",
    "sys_log_tail",
    "local_http_probe",
    "net_probe",
    "desktop_windows",
];

const MEDIUM_TOOLS: [&str; 7] = [
    "fs_patch",
    "fs_write",
    "fs_delete",
    "fs_move",
    "fs_apply_edits",
    "desktop_screenshot",
    "desktop_clipboard",
];

const EXEC_TOOLS: [&str; 9] = [
    "shell_exec",
    "proc_start",
    "proc_logs",
    "proc_stop",
    "term_open",
    "term_send",
    "term_close",
    "desktop_open",
    "desktop_close_window",
];

fn build_tool_map(allow_medium: bool, allow_exec: bool) -> BTreeMap<String, bool> {
    let mut m = BTreeMap::new();
    for t in READONLY_TOOLS {
        m.insert(t.to_string(), true);
    }
    for t in MEDIUM_TOOLS {
        m.insert(t.to_string(), allow_medium);
    }
    for t in EXEC_TOOLS {
        m.insert(t.to_string(), allow_exec);
    }
    m
}

pub fn default_policies() -> Vec<PolicyProfile> {
    vec![
        PolicyProfile {
            id: "low".to_string(),
            name: "低权限 · 只读排查".to_string(),
            level: "low".to_string(),
            description: "仅允许只读文件检索、环境检查、系统排查与本机接口探测，禁止一切写入与命令执行。".to_string(),
            enabled_tools: build_tool_map(false, false),
            shell_whitelist: vec![],
            proc_whitelist: vec![],
        },
        PolicyProfile {
            id: "medium".to_string(),
            name: "中权限 · 日常开发".to_string(),
            level: "medium".to_string(),
            description: "在只读排查基础上开放代码读写与增量补丁（每次写入自动快照可回滚），禁止 Shell 与后台进程。".to_string(),
            enabled_tools: build_tool_map(true, false),
            shell_whitelist: ["git", "cargo", "pytest", "npm", "npx", "node", "python", "python3", "go"]
                .into_iter()
                .map(String::from)
                .collect(),
            proc_whitelist: vec![],
        },
        PolicyProfile {
            id: "full".to_string(),
            name: "全权限 · 完整运维".to_string(),
            level: "full".to_string(),
            description: "开放全部 33 个工具，包含网络诊断、批处理检索/编辑、持久终端、受控 Shell、后台进程池与桌面操控（仍受全局模式与熔断保护）。".to_string(),
            enabled_tools: build_tool_map(true, true),
            shell_whitelist: [
                "git", "cargo", "pytest", "npm", "npx", "node", "python", "python3", "go", "ls",
                "cat", "pwd", "ping", "nslookup",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            proc_whitelist: ["uvicorn", "npm", "node", "python", "python3", "cargo", "go"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
    ]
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

impl AppConfig {
    pub fn new_default(
        admin_password_plain: &str,
        initial_token_plain: &str,
        workspace_path: &Path,
    ) -> Self {
        let now = Utc::now();
        let token_prefix: String = initial_token_plain.chars().take(14).collect();
        Self {
            server: ServerConfig {
                bind: default_bind(),
                db_path: default_db_path(),
                sse_keep_alive_secs: default_sse_keep_alive_secs(),
                mcp_session_ttl_secs: default_mcp_session_ttl_secs(),
                tcp_keepalive_secs: default_tcp_keepalive_secs(),
                mcp_title: None,
                mcp_icon_url: None,
            },
            admin: AdminConfig {
                username: default_admin_username(),
                password_hash: sha256_hex(admin_password_plain),
                session_ttl_hours: default_session_ttl_hours(),
            },
            security: SecurityConfig {
                mode: SecurityMode::Readonly,
                kill_switch: false,
                ip_whitelist: vec![],
                max_output_bytes: default_max_output_bytes(),
                shell_timeout_secs: default_shell_timeout_secs(),
                smart_hold_secs: default_smart_hold_secs(),
                refresh_token_grace_secs: default_refresh_grace_secs(),
                blocked_command_patterns: vec![],
            },
            policies: default_policies(),
            workspaces: vec![WorkspaceConfig {
                name: "default".to_string(),
                path: normalize_display_path(&workspace_path.to_string_lossy()),
                permission: WorkspacePermission::Ro,
                description: String::new(),
                aliases: vec![],
            }],
            tokens: vec![TokenConfig {
                id: format!("tok_{}", uuid::Uuid::new_v4().simple()),
                name: "initial-client".to_string(),
                token_hash: sha256_hex(initial_token_plain),
                token_prefix,
                token_value: Some(initial_token_plain.to_string()),
                policy_id: "low".to_string(),
                created_at: now,
                expires_at: None,
                allowed_workspaces: vec![],
                ip_whitelist: vec![],
                revoked: false,
            }],
            oauth_clients: vec![],
            skills: SkillsConfig::default(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;
        let mut cfg: Self = toml::from_str(&raw)
            .with_context(|| format!("failed to parse TOML config {}", path.display()))?;
        if cfg.policies.is_empty() {
            cfg.policies = default_policies();
        } else {
            for p in &mut cfg.policies {
                let (allow_medium, allow_exec) = match p.level.as_str() {
                    "full" => (true, true),
                    "medium" => (true, false),
                    _ => (false, false),
                };
                for (k, v) in build_tool_map(allow_medium, allow_exec) {
                    p.enabled_tools.entry(k).or_insert(v);
                }
            }
        }
        for ws in &mut cfg.workspaces {
            ws.path = normalize_display_path(&ws.path);
        }
        Ok(cfg)
    }

    /// Find a workspace by exact name, case-insensitive name, or any configured alias.
    pub fn find_workspace(&self, query: &str) -> Option<&WorkspaceConfig> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        if let Some(ws) = self.workspaces.iter().find(|w| w.name == q) {
            return Some(ws);
        }
        let q_lower = q.to_lowercase();
        if let Some(ws) = self
            .workspaces
            .iter()
            .find(|w| w.name.to_lowercase() == q_lower)
        {
            return Some(ws);
        }
        self.workspaces.iter().find(|w| {
            w.aliases
                .iter()
                .any(|a| a.trim().eq_ignore_ascii_case(q) || a.trim().to_lowercase() == q_lower)
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self).context("failed to serialize config to TOML")?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, content)
            .with_context(|| format!("failed to write config file {}", path.display()))?;
        Ok(())
    }

    pub fn get_policy(&self, policy_id: &str) -> Option<&PolicyProfile> {
        self.policies.iter().find(|p| p.id == policy_id)
    }

    pub fn is_tool_enabled_for_policy(&self, policy_id: &str, tool_name: &str) -> bool {
        self.get_policy(policy_id)
            .and_then(|p| p.enabled_tools.get(tool_name).copied())
            .unwrap_or(false)
    }

    pub fn resolve_db_path(&self, config_path: &Path) -> PathBuf {
        let db = PathBuf::from(&self.server.db_path);
        if db.is_absolute() {
            db
        } else {
            config_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(db)
        }
    }
}
