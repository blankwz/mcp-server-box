use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

fn default_gemini_web_port() -> u16 {
    18007
}

fn default_gemini_web_timeout_secs() -> u64 {
    180
}

fn default_gemini_web_cdp_address() -> String {
    "127.0.0.1:9222".to_string()
}

fn default_gemini_web_continue_session() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiWebConfig {
    /// Optional explicit path to `gemini-web2api(.exe)` binary (auto-discovered if empty)
    #[serde(default)]
    pub bin_path: String,
    /// Optional custom auth directory for Gemini-Web2API sessions (defaults to `<config_dir>/gemini-web2api/auth`)
    #[serde(default)]
    pub auth_dir: String,
    /// Loopback port for managed sidecar mode (default 18007)
    #[serde(default = "default_gemini_web_port")]
    pub port: u16,
    /// Optional external loopback Gemini-Web2API URL (e.g. `http://127.0.0.1:8007/v1`); disables sidecar spawn when set
    #[serde(default)]
    pub external_url: String,
    /// Default model ID (e.g. `gemini-auto`, `gemini-neon-task`)
    #[serde(default)]
    pub default_model: String,
    /// Default thinking level (`off`, `minimal`, `low`, `medium`, `high`, `max`)
    #[serde(default)]
    pub default_thinking_level: String,
    /// Optional advertised context window cap in tokens (`GEMINI_WEB_CONTEXT_LIMIT` equivalent)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_limit: Option<u64>,
    /// Enable `GEMINI_CONTINUE_SESSION=true` on managed sidecar
    #[serde(default = "default_gemini_web_continue_session")]
    pub continue_session: bool,
    /// Auto-start sidecar on mcp-server-box boot when plugin is enabled
    #[serde(default)]
    pub auto_start: bool,
    /// Chrome DevTools Protocol address for cookie keepalive (`setup --cdp`)
    #[serde(default = "default_gemini_web_cdp_address")]
    pub cdp_address: String,
    /// Request timeout in seconds (15..=600, default 180)
    #[serde(default = "default_gemini_web_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for GeminiWebConfig {
    fn default() -> Self {
        Self {
            bin_path: String::new(),
            auth_dir: String::new(),
            port: default_gemini_web_port(),
            external_url: String::new(),
            default_model: String::new(),
            default_thinking_level: String::new(),
            context_limit: None,
            continue_session: default_gemini_web_continue_session(),
            auto_start: false,
            cdp_address: default_gemini_web_cdp_address(),
            timeout_secs: default_gemini_web_timeout_secs(),
        }
    }
}

fn default_gemini_api_timeout_secs() -> u64 {
    120
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiApiConfig {
    /// Optional explicit path to `gemini-api(.exe)` binary (auto-discovered if empty)
    #[serde(default)]
    pub bin_path: String,
    /// Encrypted Gemini API key (`enc:v1:...`); falls back to `GEMINI_API_KEY` env var if empty
    #[serde(default)]
    pub api_key_enc: String,
    /// Optional default model hint
    #[serde(default)]
    pub default_model: String,
    /// Command execution timeout in seconds (10..=300, default 120)
    #[serde(default = "default_gemini_api_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for GeminiApiConfig {
    fn default() -> Self {
        Self {
            bin_path: String::new(),
            api_key_enc: String::new(),
            default_model: String::new(),
            timeout_secs: default_gemini_api_timeout_secs(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpsTaskKind {
    /// Prompt-driven analysis via local Magpie LLM gateway (collects scope logs/metrics & outputs structured report)
    #[default]
    PromptAnalysis,
    /// Deterministic script generated by AI (or authored manually) requiring human approval before scheduled execution
    ApprovedScript,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpsScheduleKind {
    #[default]
    Manual,
    Daily,
    IntervalMinutes,
}

fn default_ops_script_lang() -> String {
    if cfg!(target_os = "windows") {
        "powershell".to_string()
    } else {
        "bash".to_string()
    }
}

fn default_ops_schedule_time() -> String {
    "03:00".to_string()
}

fn default_ops_interval_minutes() -> u32 {
    60
}

fn default_ops_last_status() -> String {
    "never".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpsTaskConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub kind: OpsTaskKind,
    /// Target scope: empty = global host, `<workspace>`, or `<workspace>:<rel_path>` (e.g. `default:logs/access.log`)
    #[serde(default)]
    pub scope: String,
    /// Natural-language ops prompt (used directly in PromptAnalysis or to generate deterministic script in ApprovedScript)
    #[serde(default)]
    pub prompt: String,
    /// Optional Magpie model override (empty = use magpie.default_model)
    #[serde(default)]
    pub model: String,
    /// Script runtime: "powershell" | "bash" | "python"
    #[serde(default = "default_ops_script_lang")]
    pub script_lang: String,
    /// AI-generated or manually edited script body (for ApprovedScript tasks)
    #[serde(default)]
    pub generated_script: String,
    /// Mandatory human approval gate: must be true before ApprovedScript can run on schedule or via MCP
    #[serde(default)]
    pub script_approved: bool,
    #[serde(default)]
    pub approved_at: Option<String>,
    #[serde(default)]
    pub schedule_kind: OpsScheduleKind,
    /// Local HH:MM time for Daily schedule (e.g. "03:00")
    #[serde(default = "default_ops_schedule_time")]
    pub schedule_time: String,
    /// Interval in minutes for IntervalMinutes schedule (5..=10080)
    #[serde(default = "default_ops_interval_minutes")]
    pub interval_minutes: u32,
    /// Optional per-task recipient email (falls back to ops_toolbox.smtp.default_to)
    #[serde(default)]
    pub notify_email: String,
    #[serde(default)]
    pub notify_webhook: bool,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default = "default_ops_last_status")]
    pub last_status: String,
}

fn default_smtp_port() -> u16 {
    587
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpsSmtpConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_smtp_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    /// Encrypted via `crypto::encrypt_secret` (`enc:v1:...`) when persisted
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub from_email: String,
    #[serde(default)]
    pub default_to: String,
    #[serde(default = "default_true")]
    pub use_starttls: bool,
}

impl Default for OpsSmtpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: default_smtp_port(),
            username: String::new(),
            password: String::new(),
            from_email: String::new(),
            default_to: String::new(),
            use_starttls: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpsToolboxConfig {
    #[serde(default)]
    pub tasks: Vec<OpsTaskConfig>,
    #[serde(default)]
    pub smtp: OpsSmtpConfig,
    /// Optional Webhook URL (Feishu / DingTalk / WeCom / Slack / generic JSON); falls back to security.approval.webhook_url
    #[serde(default)]
    pub webhook_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferConfig {
    /// Enable presigned download/upload transfer URL endpoints (`/api/transfer/*`)
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional explicit public HTTPS base URL (e.g. "https://box.blank8.win"). Empty = auto-detect from Tunnel / request origin / bind.
    #[serde(default)]
    pub public_base_url: String,
    /// Default TTL in seconds for presigned URLs (30..=900, default: 300)
    #[serde(default = "default_transfer_ttl_secs")]
    pub default_ttl_secs: u64,
    /// Max allowed upload file size in bytes (default: 50 MiB)
    #[serde(default = "default_transfer_max_upload_bytes")]
    pub max_upload_bytes: u64,
    /// Max base64 payload bytes per single `fs_write_binary` chunk call (default: 1.5 MiB)
    #[serde(default = "default_transfer_max_chunk_base64_bytes")]
    pub max_chunk_base64_bytes: usize,
    /// Max total decompressed bytes for `fs_extract_zip` (default: 200 MiB)
    #[serde(default = "default_transfer_max_zip_bytes")]
    pub max_zip_extract_bytes: u64,
    /// Max file count for `fs_extract_zip` (default: 2000)
    #[serde(default = "default_transfer_max_zip_files")]
    pub max_zip_extract_files: usize,
}

fn default_transfer_ttl_secs() -> u64 {
    300
}

fn default_transfer_max_upload_bytes() -> u64 {
    50 * 1024 * 1024
}

fn default_transfer_max_chunk_base64_bytes() -> usize {
    1_500_000
}

fn default_transfer_max_zip_bytes() -> u64 {
    200 * 1024 * 1024
}

fn default_transfer_max_zip_files() -> usize {
    2000
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            public_base_url: String::new(),
            default_ttl_secs: default_transfer_ttl_secs(),
            max_upload_bytes: default_transfer_max_upload_bytes(),
            max_chunk_base64_bytes: default_transfer_max_chunk_base64_bytes(),
            max_zip_extract_bytes: default_transfer_max_zip_bytes(),
            max_zip_extract_files: default_transfer_max_zip_files(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    #[default]
    Telegram,
    Feishu,
    Dingtalk,
    Wecom,
    Discord,
    Slack,
    QqOnebot,
}

impl ChannelKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelKind::Telegram => "telegram",
            ChannelKind::Feishu => "feishu",
            ChannelKind::Dingtalk => "dingtalk",
            ChannelKind::Wecom => "wecom",
            ChannelKind::Discord => "discord",
            ChannelKind::Slack => "slack",
            ChannelKind::QqOnebot => "qq_onebot",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChannelAccessMode {
    /// Only senders listed in `allowed_senders` can trigger inbound AI replies (OpenClaw safe default)
    #[default]
    Allowlist,
    /// Allow any sender in the connected chat/group to trigger inbound AI replies
    Open,
    /// Outbound sends/notifications only; ignore inbound chat messages
    OutboundOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: ChannelKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub access_mode: ChannelAccessMode,
    #[serde(default)]
    pub allowed_senders: Vec<String>,
    /// Bot token (Telegram / Discord / Slack), encrypted at rest
    #[serde(default)]
    pub bot_token: String,
    /// App ID (Feishu / Lark / QQ)
    #[serde(default)]
    pub app_id: String,
    /// App Secret / DingTalk Sign Secret / OneBot Access Token, encrypted at rest
    #[serde(default)]
    pub app_secret: String,
    /// Outbound Webhook URL or OneBot 11 HTTP API base URL
    #[serde(default)]
    pub webhook_url: String,
    /// Inbound callback verification token
    #[serde(default)]
    pub verify_token: String,
    /// Default target chat_id / receive_id / channel_id / group:123 / private:456
    #[serde(default)]
    pub default_target: String,
    /// Auto-reply to inbound messages via local Magpie LLM gateway
    #[serde(default = "default_true")]
    pub auto_reply: bool,
    /// Optional Magpie model override
    #[serde(default)]
    pub model: String,
    /// Optional system prompt for inbound AI replies
    #[serde(default)]
    pub system_prompt: String,
    /// Enable background long-polling (Telegram getUpdates)
    #[serde(default)]
    pub poll_enabled: bool,
    #[serde(default = "default_channel_status")]
    pub last_status: String,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_activity_at: Option<String>,
}

fn default_channel_status() -> String {
    "idle".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelsConfig {
    #[serde(default)]
    pub items: Vec<ChannelConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RustXngConfig {
    /// Automatically start local rustxng sidecar when mcp-server-box launches
    #[serde(default)]
    pub auto_start: bool,
    /// Path to rustxng executable (empty = auto-detect beside binary / bin / PATH)
    #[serde(default)]
    pub bin_path: String,
    /// Optional external RustXNG base URL (e.g. "http://127.0.0.1:29483" for Docker). When non-empty, sidecar is not spawned.
    #[serde(default)]
    pub external_url: String,
    /// Local loopback port for managed rustxng sidecar (default: 29483)
    #[serde(default = "default_rustxng_port")]
    pub port: u16,
    /// RustXNG search profile: "standard" (default, keyless API/RSS/JSON), "clean" (local index only), or "full"
    #[serde(default = "default_rustxng_profile")]
    pub profile: String,
    /// Optional custom settings.toml path passed via `--config`
    #[serde(default)]
    pub config_path: String,
    /// Default max search results per call (1..=10, default: 5)
    #[serde(default = "default_rustxng_max_results")]
    pub max_results: usize,
    /// Default character budget for rustxng_read_page / rustxng_scrape_page (500..=20000, default: 4000)
    #[serde(default = "default_rustxng_max_page_chars")]
    pub max_page_chars: usize,
    /// Security guard (from RustXNG MCP design): only allow reading/scraping URLs returned by rustxng_search in the same session
    #[serde(default = "default_true")]
    pub session_url_guard: bool,
}

fn default_rustxng_port() -> u16 {
    29483
}

fn default_rustxng_profile() -> String {
    "standard".to_string()
}

fn default_rustxng_max_results() -> usize {
    5
}

fn default_rustxng_max_page_chars() -> usize {
    4000
}

impl Default for RustXngConfig {
    fn default() -> Self {
        Self {
            auto_start: false,
            bin_path: String::new(),
            external_url: String::new(),
            port: default_rustxng_port(),
            profile: default_rustxng_profile(),
            config_path: String::new(),
            max_results: default_rustxng_max_results(),
            max_page_chars: default_rustxng_max_page_chars(),
            session_url_guard: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MagpieConfig {
    /// Enable connecting to local Magpie LLM gateway for multi-model orchestration
    #[serde(default)]
    pub enabled: bool,
    /// Magpie OpenAI-compatible gateway base URL (default: "http://127.0.0.1:3425")
    #[serde(default = "default_magpie_base_url")]
    pub base_url: String,
    /// Optional API key / Bearer token for Magpie gateway
    #[serde(default)]
    pub api_key: String,
    /// Default model or routing group ID (e.g. "auto/glm-5.4")
    #[serde(default)]
    pub default_model: String,
    /// Allowed model IDs or prefixes (empty = allow all models exposed by Magpie)
    #[serde(default)]
    pub allowed_models: Vec<String>,
    /// Max worker turns per orchestration session before circuit breaker triggers (default: 40)
    #[serde(default = "default_magpie_max_turns")]
    pub max_turns_per_session: u32,
    /// Max total tokens (input + output + cache) per session (0 = unlimited)
    #[serde(default)]
    pub max_tokens_per_session: u64,
    /// HTTP request timeout in seconds for worker model calls (default: 300)
    #[serde(default = "default_magpie_timeout_secs")]
    pub timeout_secs: u64,
    /// Optional local custom instructions appended to built-in Chatbox Ask/Agent prompts (never overrides approval gates)
    #[serde(default)]
    pub custom_instructions: String,
}

fn default_magpie_base_url() -> String {
    "http://127.0.0.1:3425".to_string()
}

fn default_magpie_max_turns() -> u32 {
    40
}

fn default_magpie_timeout_secs() -> u64 {
    300
}

impl Default for MagpieConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: default_magpie_base_url(),
            api_key: String::new(),
            default_model: String::new(),
            allowed_models: vec![],
            max_turns_per_session: default_magpie_max_turns(),
            max_tokens_per_session: 0,
            timeout_secs: default_magpie_timeout_secs(),
            custom_instructions: String::new(),
        }
    }
}

impl MagpieConfig {
    /// Check whether a requested model ID is allowed by `allowed_models` (empty = allow all).
    pub fn is_model_allowed(&self, model: &str) -> bool {
        if self.allowed_models.is_empty() {
            return true;
        }
        let target = model.trim();
        self.allowed_models.iter().any(|rule| {
            let r = rule.trim();
            if r.is_empty() {
                false
            } else if let Some(prefix) = r.strip_suffix('*') {
                target.starts_with(prefix)
            } else {
                target.eq_ignore_ascii_case(r)
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickPhraseItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickPhrasesConfig {
    /// Global Windows hotkey to summon the floating picker (e.g. "Alt+Q", "Alt+P", "Ctrl+Shift+P", or "" to disable)
    #[serde(default = "default_phrase_hotkey")]
    pub hotkey: String,
    /// Automatically append a trailing space for bare `@mention` phrases (e.g. `@McpHome` -> `@McpHome `)
    #[serde(default = "default_true")]
    pub append_space_for_mention: bool,
    /// Automatically prepend `@<mcp_title> ` when adding new quick phrases in Web UI
    #[serde(default = "default_true")]
    pub auto_prefix_mcp: bool,
    #[serde(default = "default_quick_phrases")]
    pub items: Vec<QuickPhraseItem>,
}

fn default_phrase_hotkey() -> String {
    "Alt+Q".to_string()
}

fn default_quick_phrases() -> Vec<QuickPhraseItem> {
    vec![
        QuickPhraseItem {
            id: "qp_1".to_string(),
            text: "@McpHome ".to_string(),
            label: "@McpHome".to_string(),
            pinned: true,
        },
        QuickPhraseItem {
            id: "qp_2".to_string(),
            text: "@McpHome 继续刚才的任务".to_string(),
            label: "续接".to_string(),
            pinned: true,
        },
        QuickPhraseItem {
            id: "qp_3".to_string(),
            text: "@McpHome 检查当前状态并继续".to_string(),
            label: "检查".to_string(),
            pinned: false,
        },
        QuickPhraseItem {
            id: "qp_4".to_string(),
            text: "请用中文简洁回复，先给结论再列要点。".to_string(),
            label: "风格".to_string(),
            pinned: false,
        },
    ]
}

impl Default for QuickPhrasesConfig {
    fn default() -> Self {
        Self {
            hotkey: default_phrase_hotkey(),
            append_space_for_mention: true,
            auto_prefix_mcp: true,
            items: default_quick_phrases(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelConfig {
    /// Remote access mode: "sidecar" (embedded tunnel-gui), "local_only", or "external" (FRP / reverse proxy)
    #[serde(default = "default_tunnel_mode")]
    pub mode: String,
    /// Public HTTPS base URL when `mode == "external"` (e.g. self-hosted FRP / Nginx / Caddy)
    #[serde(default)]
    pub external_public_url: String,
    /// Automatically start tunnel-gui sidecar when mcp-server-box launches
    #[serde(default)]
    pub auto_start: bool,
    /// Path to tunnel-gui executable (empty = auto-detect beside binary / bin / PATH)
    #[serde(default)]
    pub bin_path: String,
    /// Independent data directory for tunnel-gui (empty = `<config_dir>/tunnel-data`)
    #[serde(default)]
    pub data_dir: String,
    /// Host origin allowed to embed tunnel-gui iframe (default: "*")
    #[serde(default = "default_tunnel_allow_origin")]
    pub allow_origin: String,
    /// Cloudflared transport protocol: "auto" (QUIC with automatic http2 fallback), "quic", or "http2"
    #[serde(default = "default_tunnel_protocol")]
    pub protocol: String,
}

fn default_tunnel_mode() -> String {
    "sidecar".to_string()
}

pub fn normalize_tunnel_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "local_only" | "local" | "none" => "local_only",
        "external" | "frp" | "reverse_proxy" => "external",
        _ => "sidecar",
    }
}

fn default_tunnel_allow_origin() -> String {
    "*".to_string()
}

fn default_tunnel_protocol() -> String {
    "auto".to_string()
}

impl Default for TunnelConfig {
    fn default() -> Self {
        Self {
            mode: default_tunnel_mode(),
            external_public_url: String::new(),
            auto_start: false,
            bin_path: String::new(),
            data_dir: String::new(),
            allow_origin: default_tunnel_allow_origin(),
            protocol: default_tunnel_protocol(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_skills_paths")]
    pub paths: Vec<String>,
    #[serde(default)]
    pub disabled_skills: Vec<String>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            paths: default_skills_paths(),
            disabled_skills: vec![],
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopExecutionMode {
    #[default]
    DryRun,
    Background,
    Drive,
}

fn default_excluded_apps() -> Vec<String> {
    [
        "1password",
        "keepass",
        "bitwarden",
        "enpass",
        "dashlane",
        "lastpass",
        "windows security",
        "mcp-server-box",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn default_blocked_hotkeys() -> Vec<String> {
    ["alt+f4", "win+l", "ctrl+alt+del", "ctrl+shift+esc"]
        .into_iter()
        .map(String::from)
        .collect()
}

fn default_sensitive_action_keywords() -> Vec<String> {
    [
        "delete",
        "remove",
        "pay",
        "purchase",
        "transfer",
        "confirm send",
        "删除",
        "清空",
        "支付",
        "付款",
        "转账",
        "确认发送",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub fn default_blocked_window_keywords() -> Vec<String> {
    [
        "网银",
        "网上银行",
        "支付宝",
        "微信支付",
        "收银台",
        "密码管理",
        "银行卡",
        "私钥",
        "助记词",
        "online banking",
        "internet banking",
        "password manager",
        "vault",
        "authenticator",
        "checkout",
        "payment",
        "credit card",
        "seed phrase",
        "private key",
        "incognito",
        "inprivate",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopPolicy {
    /// Highest desktop automation mode allowed by this policy: dry_run < background < drive
    #[serde(default)]
    pub max_mode: DesktopExecutionMode,
    /// Optional app allowlist (process name or window title substring, case-insensitive). Empty = any non-excluded app.
    #[serde(default)]
    pub allowed_apps: Vec<String>,
    /// Privacy denylist (password managers, security prompts, self). Masked in screenshots & blocked in UIA.
    #[serde(default = "default_excluded_apps")]
    pub excluded_apps: Vec<String>,
    /// Sensitive browser tab / window title keyword blocklist (online banking, payment, vaults, incognito, etc.).
    #[serde(default = "default_blocked_window_keywords")]
    pub blocked_window_keywords: Vec<String>,
    /// Hard privacy guard: never read or return values of password fields (UIA IsPassword=true).
    #[serde(default = "default_true")]
    pub redact_passwords: bool,
    /// Allow raw pixel coordinate clicks without an element_id from desktop_ui_tree (default: false).
    #[serde(default)]
    pub allow_raw_coordinates: bool,
    /// Dangerous hotkeys blocked locally in code.
    #[serde(default = "default_blocked_hotkeys")]
    pub blocked_hotkeys: Vec<String>,
    /// Case-insensitive keywords in target button/element names that require explicit confirmation or are blocked.
    #[serde(default = "default_sensitive_action_keywords")]
    pub sensitive_action_keywords: Vec<String>,
}

impl Default for DesktopPolicy {
    fn default() -> Self {
        Self::for_level("low")
    }
}

impl DesktopPolicy {
    pub fn for_level(level: &str) -> Self {
        let max_mode = match level {
            "full" => DesktopExecutionMode::Drive,
            "medium" => DesktopExecutionMode::Background,
            _ => DesktopExecutionMode::DryRun,
        };
        Self {
            max_mode,
            allowed_apps: vec![],
            excluded_apps: default_excluded_apps(),
            blocked_window_keywords: default_blocked_window_keywords(),
            redact_passwords: true,
            allow_raw_coordinates: false,
            blocked_hotkeys: default_blocked_hotkeys(),
            sensitive_action_keywords: default_sensitive_action_keywords(),
        }
    }

    /// Combined privacy denylist (apps + sensitive window/browser site keywords) for screenshot masking.
    pub fn all_privacy_block_patterns(&self) -> Vec<String> {
        let mut out =
            Vec::with_capacity(self.excluded_apps.len() + self.blocked_window_keywords.len());
        for item in self
            .excluded_apps
            .iter()
            .chain(self.blocked_window_keywords.iter())
        {
            let trimmed = item.trim();
            if !trimmed.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed))
            {
                out.push(trimmed.to_string());
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamTransport {
    #[default]
    Http,
    Stdio,
}

fn default_upstream_timeout_secs() -> u64 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamMcpConfig {
    /// Unique identifier (e.g. "freefall", "playwright")
    pub id: String,
    /// Human-readable display name
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub transport: UpstreamTransport,
    /// Endpoint URL for `http` transport (e.g. "http://127.0.0.1:8766/mcp")
    #[serde(default)]
    pub url: Option<String>,
    /// Optional Bearer token sent in `Authorization: Bearer <token>` for `http` transport
    #[serde(default)]
    pub auth_token: Option<String>,
    /// Executable command for `stdio` transport (e.g. "freefall")
    #[serde(default)]
    pub command: Option<String>,
    /// Command arguments for `stdio` transport (e.g. ["mcp"])
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional environment variables passed to `stdio` child process
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Prefix used when exposing upstream tools: `<tool_prefix>__<remote_tool>`
    #[serde(default)]
    pub tool_prefix: String,
    /// Request timeout in seconds (5..=180, default 30)
    #[serde(default = "default_upstream_timeout_secs")]
    pub timeout_secs: u64,
    /// Optional per-upstream OS sandbox override for `stdio` transport (None = inherit global sandbox mode)
    #[serde(default)]
    pub sandbox_mode: Option<crate::sandbox::SandboxMode>,
    /// Additional allowed outbound domains for this upstream when sandboxed (merged with global allowlist)
    #[serde(default)]
    pub sandbox_allowed_domains: Vec<String>,
}

impl UpstreamMcpConfig {
    pub fn effective_prefix(&self) -> &str {
        let p = self.tool_prefix.trim();
        if p.is_empty() {
            self.id.trim()
        } else {
            p
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolGroupConfig {
    /// URL slug exposed at `/mcp/g/{id}` (alphanumeric, `-`, `_`)
    pub id: String,
    /// Human-readable display name
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Allowed tool names or prefix wildcards (e.g. `fs_*`, `github__*`). Empty = allow all policy-permitted tools.
    #[serde(default)]
    pub included_tools: Vec<String>,
    /// Excluded tool names or prefix wildcards (always takes precedence over included_tools)
    #[serde(default)]
    pub excluded_tools: Vec<String>,
    /// When true, `tools/list` exposes only 3 meta-tools (`mcp_tool_list`, `mcp_tool_schema`, `mcp_tool_invoke`) to slash LLM context token usage
    #[serde(default)]
    pub lazy_mode: bool,
}

fn match_tool_pattern(pattern: &str, tool_name: &str) -> bool {
    let p = pattern.trim();
    if p.is_empty() {
        return false;
    }
    if p == "*" {
        return true;
    }
    if let Some(prefix) = p.strip_suffix('*') {
        tool_name.starts_with(prefix)
    } else {
        tool_name.eq_ignore_ascii_case(p)
    }
}

impl ToolGroupConfig {
    /// Returns true if `tool_name` is permitted by this Tool Group (exclusions always win).
    pub fn matches_tool(&self, tool_name: &str) -> bool {
        if self
            .excluded_tools
            .iter()
            .any(|p| match_tool_pattern(p, tool_name))
        {
            return false;
        }
        if self.included_tools.is_empty() {
            return true;
        }
        self.included_tools
            .iter()
            .any(|p| match_tool_pattern(p, tool_name))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamPolicyMode {
    #[default]
    DenyAll,
    ReadonlyOnly,
    Allowlist,
    AllowAll,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpstreamPolicyRule {
    #[serde(default)]
    pub mode: UpstreamPolicyMode,
    /// Allowed remote tool names (exact or prefix wildcard `foo*`) when mode == Allowlist
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    /// Denied remote tool names (always takes precedence over mode/allowed_tools)
    #[serde(default)]
    pub denied_tools: Vec<String>,
}

fn matches_tool_pattern(pattern: &str, tool_name: &str) -> bool {
    let p = pattern.trim();
    if p.is_empty() {
        return false;
    }
    if p == "*" {
        return true;
    }
    if let Some(prefix) = p.strip_suffix('*') {
        tool_name.starts_with(prefix)
    } else {
        tool_name == p
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AllowedAppEntry {
    pub alias: String,
    pub path: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyProfile {
    pub id: String,    // "low" | "medium" | "full" | custom
    pub name: String,  // Display name
    pub level: String, // "low" | "medium" | "full"
    pub description: String,
    pub enabled_tools: BTreeMap<String, bool>,
    #[serde(default)]
    pub shell_whitelist: Vec<String>,
    #[serde(default)]
    pub proc_whitelist: Vec<String>,
    /// Explicitly whitelisted host applications launchable via `desktop_launch_app`
    #[serde(default)]
    pub allowed_apps: Vec<AllowedAppEntry>,
    /// Explicitly whitelisted OS service names controllable via `sys_service_control`
    #[serde(default)]
    pub allowed_services: Vec<String>,
    /// Desktop automation security policy (mode ceiling, app allow/exclude lists, hotkeys, password redaction)
    #[serde(default)]
    pub desktop_policy: DesktopPolicy,
    /// Fallback permission mode for upstream MCP servers without an explicit entry in `upstream_rules`
    #[serde(default)]
    pub default_upstream_mode: UpstreamPolicyMode,
    /// Per-upstream MCP fine-grained tool rules keyed by `UpstreamMcpConfig.id`
    #[serde(default)]
    pub upstream_rules: BTreeMap<String, UpstreamPolicyRule>,
}

impl PolicyProfile {
    /// Evaluate whether this policy permits calling `remote_tool_name` on `upstream_id`.
    pub fn check_upstream_tool_allowed(
        &self,
        upstream_id: &str,
        remote_tool_name: &str,
        is_readonly_hint: bool,
    ) -> std::result::Result<(), String> {
        let rule = self.upstream_rules.get(upstream_id);
        if let Some(r) = rule {
            if r.denied_tools
                .iter()
                .any(|pat| matches_tool_pattern(pat, remote_tool_name))
            {
                return Err(format!(
                    "UPSTREAM_POLICY_DENIED: tool '{}' on upstream '{}' is explicitly denied by policy '{}'",
                    remote_tool_name, upstream_id, self.id
                ));
            }
        }

        let effective_mode = rule.map(|r| r.mode).unwrap_or(self.default_upstream_mode);
        match effective_mode {
            UpstreamPolicyMode::DenyAll => Err(format!(
                "UPSTREAM_POLICY_DENIED: upstream '{}' is denied by policy '{}'",
                upstream_id, self.id
            )),
            UpstreamPolicyMode::ReadonlyOnly => {
                if is_readonly_hint {
                    Ok(())
                } else {
                    Err(format!(
                        "UPSTREAM_POLICY_DENIED: tool '{}' on upstream '{}' is not marked readOnlyHint=true (policy '{}' only allows readonly upstream tools)",
                        remote_tool_name, upstream_id, self.id
                    ))
                }
            }
            UpstreamPolicyMode::Allowlist => {
                let allowed = rule
                    .map(|r| {
                        r.allowed_tools
                            .iter()
                            .any(|pat| matches_tool_pattern(pat, remote_tool_name))
                    })
                    .unwrap_or(false);
                if allowed {
                    Ok(())
                } else {
                    Err(format!(
                        "UPSTREAM_POLICY_DENIED: tool '{}' on upstream '{}' is not in allowlist for policy '{}'",
                        remote_tool_name, upstream_id, self.id
                    ))
                }
            }
            UpstreamPolicyMode::AllowAll => Ok(()),
        }
    }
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

/// Built-in Tool Profile presets to trim exposed MCP tools by scenario
/// and reduce LLM context token overhead.
pub fn tool_allowed_by_profile(profile: &str, tool_name: &str) -> bool {
    match profile.trim().to_ascii_lowercase().as_str() {
        "" | "full" => true,
        "coding-core" => matches!(
            tool_name,
            "workspace_list"
                | "fs_tree"
                | "fs_read"
                | "fs_read_batch"
                | "fs_search"
                | "fs_find_files"
                | "fs_batch_search"
                | "fs_quick_outline"
                | "fs_patch"
                | "fs_write"
                | "fs_apply_edits"
                | "fs_rollback_batch"
                | "fs_undo_edit"
                | "expose_manage"
                | "fs_delete"
                | "fs_move"
                | "shell_exec"
                | "task_list"
                | "task_get"
                | "task_create"
                | "task_update"
                | "worktree_list"
                | "worktree_create"
                | "worktree_finish"
                | "worktree_remove"
                | "agent_log"
                | "run_timeline"
        ),
        "ops-readonly" => matches!(
            tool_name,
            "workspace_list"
                | "policy_self_inspect"
                | "sys_overview"
                | "sys_processes"
                | "sys_log_tail"
                | "env_ports"
                | "env_runtime"
                | "env_vars"
                | "net_probe"
                | "local_http_probe"
                | "ops_task_list"
                | "ops_report_list"
                | "fs_read"
                | "fs_search"
                | "fs_find_files"
                | "run_timeline"
        ),
        "patrol-only" => matches!(
            tool_name,
            "workspace_list"
                | "bot_templates"
                | "bot_create"
                | "bot_delete"
                | "bot_list"
                | "bot_heartbeat"
                | "bot_record_run"
                | "bot_delegate"
                | "bot_schedule_sync"
                | "patrol_heartbeat"
                | "patrol_card_upsert"
                | "patrol_directive_create"
                | "patrol_directive_ack"
                | "ask_user"
                | "ask_user_status"
                | "ask_user_list"
                | "worker_dispatch"
                | "worker_status"
                | "worker_list"
                | "task_list"
                | "task_get"
                | "task_update"
                | "agent_log"
                | "run_timeline"
        ),
        "desktop-rpa" => matches!(
            tool_name,
            "workspace_list"
                | "desktop_windows"
                | "desktop_screenshot"
                | "desktop_ui_tree"
                | "desktop_ui_act"
                | "desktop_input"
                | "desktop_clipboard"
                | "desktop_open"
                | "desktop_close_window"
                | "agent_log"
        ),
        _ => true,
    }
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

const READONLY_TOOLS: [&str; 50] = [
    "workspace_list",
    "policy_self_inspect",
    "skill_list",
    "skill_read",
    "agent_log",
    "model_list",
    "session_list",
    "task_list",
    "task_get",
    "worktree_list",
    "fs_tree",
    "fs_read",
    "fs_read_batch",
    "fs_read_image",
    "fs_create_transfer_url",
    "fs_search",
    "fs_find_files",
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
    "desktop_ui_tree",
    "preview_list",
    "ask_user_status",
    "ask_user_list",
    "patrol_heartbeat",
    "worker_status",
    "worker_list",
    "run_timeline",
    "bot_templates",
    "bot_list",
    "bot_heartbeat",
    "gemini_api_status",
    "gemini_web_status",
    "gemini_web_models",
    "term_list",
    "search_start",
    "search_next",
    "search_stop",
    "audit_recent_activity",
    "audit_usage_stats",
    "device_list",
    "device_ping",
];

const MEDIUM_TOOLS: [&str; 33] = [
    "model_ask",
    "ask_user",
    "preview_expose_port",
    "preview_revoke",
    "task_create",
    "task_update",
    "worktree_create",
    "worktree_remove",
    "worktree_finish",
    "fs_patch",
    "fs_write",
    "fs_write_binary",
    "fs_extract_zip",
    "fs_delete",
    "fs_move",
    "fs_apply_edits",
    "desktop_screenshot",
    "desktop_clipboard",
    "desktop_ui_act",
    "patrol_card_upsert",
    "patrol_directive_create",
    "patrol_directive_ack",
    "fs_rollback_batch",
    "fs_undo_edit",
    "expose_manage",
    "bot_create",
    "bot_delete",
    "bot_record_run",
    "bot_delegate",
    "bot_schedule_sync",
    "gemini_api_run",
    "gemini_web_chat",
    "gemini_web_keepalive",
];

const EXEC_TOOLS: [&str; 14] = [
    "shell_exec",
    "proc_start",
    "proc_logs",
    "proc_stop",
    "term_open",
    "term_send",
    "term_close",
    "desktop_open",
    "desktop_launch_app",
    "desktop_close_window",
    "desktop_input",
    "sys_service_control",
    "worker_dispatch",
    "device_shutdown",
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
            allowed_apps: vec![],
            allowed_services: vec![],
            desktop_policy: DesktopPolicy::for_level("low"),
            default_upstream_mode: UpstreamPolicyMode::DenyAll,
            upstream_rules: BTreeMap::new(),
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
            allowed_apps: vec![],
            allowed_services: vec![],
            desktop_policy: DesktopPolicy::for_level("medium"),
            default_upstream_mode: UpstreamPolicyMode::ReadonlyOnly,
            upstream_rules: BTreeMap::new(),
        },
        PolicyProfile {
            id: "full".to_string(),
            name: "全权限 · 完整运维".to_string(),
            level: "full".to_string(),
            description: "开放全部 46 个内置工具，包含远端对话归档、项目待办任务、Git Worktree 隔离、网络诊断、批处理检索/编辑、持久终端、受控 Shell、后台进程池、原生 UIA 桌面操控与上游 MCP 代理（仍受全局模式、桌面策略与双击 Esc 熔断保护）。".to_string(),
            enabled_tools: build_tool_map(true, true),
            shell_whitelist: default_full_shell_whitelist(),
            proc_whitelist: ["uvicorn", "npm", "node", "python", "python3", "cargo", "go"]
                .into_iter()
                .map(String::from)
                .collect(),
            allowed_apps: vec![],
            allowed_services: vec![],
            desktop_policy: DesktopPolicy::for_level("full"),
            default_upstream_mode: UpstreamPolicyMode::AllowAll,
            upstream_rules: BTreeMap::new(),
        },
    ]
}

pub fn default_full_shell_whitelist() -> Vec<String> {
    #[cfg(target_os = "windows")]
    let defaults: &[&str] = &[
        "git", "cargo", "pytest", "npm", "npx", "node", "python", "python3", "go", "where", "ping",
        "nslookup",
    ];
    #[cfg(not(target_os = "windows"))]
    let defaults: &[&str] = &[
        "git", "cargo", "pytest", "npm", "npx", "node", "python", "python3", "go", "ls", "cat",
        "pwd", "ping", "nslookup",
    ];
    defaults.iter().map(|s| (*s).to_string()).collect()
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
            schema_version: CURRENT_CONFIG_SCHEMA_VERSION,
            server: ServerConfig {
                bind: default_bind(),
                db_path: default_db_path(),
                sse_keep_alive_secs: default_sse_keep_alive_secs(),
                mcp_session_ttl_secs: default_mcp_session_ttl_secs(),
                tcp_keepalive_secs: default_tcp_keepalive_secs(),
                mcp_title: None,
                mcp_icon_url: None,
                allowed_hosts: default_allowed_hosts(),
            },
            admin: AdminConfig {
                username: default_admin_username(),
                password_hash: crate::crypto::hash_password(admin_password_plain),
                session_ttl_hours: default_session_ttl_hours(),
                totp_enabled: false,
                totp_secret: None,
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
                redaction: crate::redaction::RedactionConfig::default(),
                approval: crate::approval::ApprovalConfig::default(),
                max_requests_per_minute: 0,
                tool_aliases: std::collections::BTreeMap::new(),
                sandbox: crate::sandbox::SandboxConfig::default(),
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
                app_name: String::new(),
                account: String::new(),
                token_hash: sha256_hex(initial_token_plain),
                token_prefix,
                token_value: Some(initial_token_plain.to_string()),
                policy_id: "low".to_string(),
                created_at: now,
                expires_at: None,
                allowed_workspaces: vec![],
                ip_whitelist: vec![],
                tool_profile: String::new(),
                allow_url_token: false,
                allow_basic_auth: false,
                revoked: false,
            }],
            oauth_clients: vec![],
            skills: SkillsConfig::default(),
            upstreams: vec![],
            tool_groups: vec![],
            rest_bridges: vec![],
            tunnel: TunnelConfig::default(),
            quick_phrases: QuickPhrasesConfig::default(),
            magpie: MagpieConfig::default(),
            rustxng: RustXngConfig::default(),
            transfer: TransferConfig::default(),
            ops_toolbox: OpsToolboxConfig::default(),
            channels: ChannelsConfig::default(),
            gemini_api: GeminiApiConfig::default(),
            gemini_web: GeminiWebConfig::default(),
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
        // Transparently decrypt at-rest secrets (backward-compatible with legacy plaintext values)
        // and detect whether any secret on disk is still unencrypted so we can auto-migrate it.
        let is_sensitive_key = |k: &str| {
            let u = k.to_ascii_uppercase();
            u.contains("KEY")
                || u.contains("SECRET")
                || u.contains("TOKEN")
                || u.contains("AUTH")
                || u.contains("PASS")
                || u.contains("COOKIE")
        };
        let mut had_plaintext_secrets = false;
        for tok in &mut cfg.tokens {
            if let Some(ref val) = tok.token_value {
                if !val.is_empty() {
                    if !val.starts_with("enc:v1:") {
                        had_plaintext_secrets = true;
                    }
                    let dec = crate::crypto::decrypt_secret(path, val);
                    if !dec.is_empty() {
                        tok.token_value = Some(dec);
                    }
                }
            }
        }
        if !cfg.security.approval.webhook_url.is_empty() {
            if !cfg.security.approval.webhook_url.starts_with("enc:v1:") {
                had_plaintext_secrets = true;
            }
            let dec = crate::crypto::decrypt_secret(path, &cfg.security.approval.webhook_url);
            if !dec.is_empty() {
                cfg.security.approval.webhook_url = dec;
            }
        }
        for up in &mut cfg.upstreams {
            if let Some(ref tok) = up.auth_token {
                if !tok.is_empty() {
                    if !tok.starts_with("enc:v1:") {
                        had_plaintext_secrets = true;
                    }
                    let dec = crate::crypto::decrypt_secret(path, tok);
                    if !dec.is_empty() {
                        up.auth_token = Some(dec);
                    }
                }
            }
            for (k, v) in &mut up.env {
                if v.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, v);
                    if !dec.is_empty() {
                        *v = dec;
                    }
                } else if !v.is_empty() && is_sensitive_key(k) {
                    had_plaintext_secrets = true;
                }
            }
        }
        for rb in &mut cfg.rest_bridges {
            for (k, v) in &mut rb.headers {
                if v.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, v);
                    if !dec.is_empty() {
                        *v = dec;
                    }
                } else if !v.is_empty() && is_sensitive_key(k) {
                    had_plaintext_secrets = true;
                }
            }
        }
        for oc in &mut cfg.oauth_clients {
            if let Some(ref sec) = oc.client_secret {
                if sec.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, sec);
                    if !dec.is_empty() {
                        oc.client_secret = Some(dec);
                    }
                } else if !sec.is_empty() {
                    had_plaintext_secrets = true;
                }
            }
        }
        if cfg.magpie.api_key.starts_with("enc:v1:") {
            let dec = crate::crypto::decrypt_secret(path, &cfg.magpie.api_key);
            if !dec.is_empty() {
                cfg.magpie.api_key = dec;
            }
        } else if !cfg.magpie.api_key.is_empty() {
            had_plaintext_secrets = true;
        }
        if !cfg.ops_toolbox.smtp.password.is_empty()
            && !cfg.ops_toolbox.smtp.password.starts_with("enc:v1:")
        {
            had_plaintext_secrets = true;
        }
        for ch in &cfg.channels.items {
            if (!ch.bot_token.is_empty() && !ch.bot_token.starts_with("enc:v1:"))
                || (!ch.app_secret.is_empty() && !ch.app_secret.starts_with("enc:v1:"))
            {
                had_plaintext_secrets = true;
            }
        }

        // Automatically re-encrypt legacy plaintext secrets on disk so tokens/keys never linger in plaintext.
        if had_plaintext_secrets {
            match cfg.save(path) {
                Ok(()) => tracing::info!(
                    path = %path.display(),
                    "Migrated legacy plaintext secrets in config.toml to enc:v1 at-rest encryption"
                ),
                Err(e) => tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to auto-migrate legacy plaintext secrets in config.toml"
                ),
            }
        }

        crate::security::register_server_protected_paths(path, &cfg.resolve_db_path(path));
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
        let mut to_save = self.clone();
        // Backup-before-migration: if an existing on-disk config has an older schema_version
        // (or none), preserve an untouched `.bak.<timestamp>` copy before upgrading.
        let _ = backup_config_before_migration(path, CURRENT_CONFIG_SCHEMA_VERSION);
        to_save.schema_version = CURRENT_CONFIG_SCHEMA_VERSION;
        for tok in &mut to_save.tokens {
            if let Some(ref val) = tok.token_value {
                if !val.is_empty() {
                    tok.token_value = Some(crate::crypto::encrypt_secret(path, val));
                }
            }
        }
        if !to_save.security.approval.webhook_url.is_empty() {
            to_save.security.approval.webhook_url =
                crate::crypto::encrypt_secret(path, &to_save.security.approval.webhook_url);
        }
        let is_sensitive_key = |k: &str| {
            let u = k.to_ascii_uppercase();
            u.contains("KEY")
                || u.contains("SECRET")
                || u.contains("TOKEN")
                || u.contains("AUTH")
                || u.contains("PASS")
                || u.contains("COOKIE")
        };
        for up in &mut to_save.upstreams {
            if let Some(ref tok) = up.auth_token {
                if !tok.is_empty() {
                    up.auth_token = Some(crate::crypto::encrypt_secret(path, tok));
                }
            }
            for (k, v) in &mut up.env {
                if !v.is_empty() && is_sensitive_key(k) {
                    *v = crate::crypto::encrypt_secret(path, v);
                }
            }
        }
        for rb in &mut to_save.rest_bridges {
            for (k, v) in &mut rb.headers {
                if !v.is_empty() && is_sensitive_key(k) {
                    *v = crate::crypto::encrypt_secret(path, v);
                }
            }
        }
        for oc in &mut to_save.oauth_clients {
            if let Some(ref sec) = oc.client_secret {
                if !sec.is_empty() {
                    oc.client_secret = Some(crate::crypto::encrypt_secret(path, sec));
                }
            }
        }
        if !to_save.magpie.api_key.is_empty() {
            to_save.magpie.api_key = crate::crypto::encrypt_secret(path, &to_save.magpie.api_key);
        }
        if !to_save.ops_toolbox.smtp.password.is_empty() {
            to_save.ops_toolbox.smtp.password =
                crate::crypto::encrypt_secret(path, &to_save.ops_toolbox.smtp.password);
        }
        for ch in &mut to_save.channels.items {
            if !ch.bot_token.is_empty() {
                ch.bot_token = crate::crypto::encrypt_secret(path, &ch.bot_token);
            }
            if !ch.app_secret.is_empty() {
                ch.app_secret = crate::crypto::encrypt_secret(path, &ch.app_secret);
            }
        }
        let content =
            toml::to_string_pretty(&to_save).context("failed to serialize config to TOML")?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let tmp_name = format!(
            ".{}.tmp.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.toml"),
            uuid::Uuid::new_v4().simple()
        );
        let tmp_path = path.with_file_name(tmp_name);
        std::fs::write(&tmp_path, &content)
            .with_context(|| format!("failed to write temp config file {}", tmp_path.display()))?;
        if let Err(_rename_err) = std::fs::rename(&tmp_path, path) {
            // On Windows, rename over an existing file can fail if concurrently opened; fall back safely
            let write_res = std::fs::write(path, &content)
                .with_context(|| format!("failed to write config file {}", path.display()));
            let _ = std::fs::remove_file(&tmp_path);
            write_res?;
        }
        harden_config_permissions(path);
        Ok(())
    }

    pub fn get_policy(&self, policy_id: &str) -> Option<&PolicyProfile> {
        self.policies.iter().find(|p| p.id == policy_id)
    }

    pub fn tool_profile_for_token(&self, token_name: &str) -> String {
        self.tokens
            .iter()
            .find(|t| !t.revoked && t.name == token_name)
            .map(|t| t.tool_profile.clone())
            .unwrap_or_default()
    }

    /// Check whether `tool_name` is permitted under a built-in `tool_profile`
    /// OR a user-defined custom tool group (`group:<group_id>`).
    pub fn is_tool_allowed_by_profile(&self, profile: &str, tool_name: &str) -> bool {
        let p = profile.trim();
        if let Some(gid) = p.strip_prefix("group:") {
            return self
                .tool_groups
                .iter()
                .find(|g| g.id == gid && g.enabled)
                .map(|g| g.matches_tool(tool_name))
                .unwrap_or(true);
        }
        tool_allowed_by_profile(p, tool_name)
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

/// Tighten Unix permissions on the config file (`0600`) and its private parent directory (`0700`).
/// Skips system/shared parent directories such as `/`, `/tmp`, `/etc`, `/var`.
pub fn harden_config_permissions(config_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(config_path, std::fs::Permissions::from_mode(0o600));
        if let Some(parent) = config_path.parent() {
            let p_str = parent.to_string_lossy();
            let is_shared_dir = parent.as_os_str().is_empty()
                || p_str == "."
                || p_str == "/"
                || p_str == "/tmp"
                || p_str == "/var"
                || p_str == "/etc"
                || p_str == "/var/tmp";
            if !is_shared_dir && parent.is_dir() {
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = config_path;
    }
}

/// Inspect an existing on-disk config file; if its `schema_version` is missing or lower than
/// `target_version`, preserve an untouched `.bak.<timestamp>` backup copy before overwriting.
/// Returns `Ok(Some(backup_path))` when a backup was created.
pub fn backup_config_before_migration(
    config_path: &Path,
    target_version: u32,
) -> Result<Option<PathBuf>> {
    if !config_path.exists() {
        return Ok(None);
    }
    let raw = match std::fs::read_to_string(config_path) {
        Ok(s) => s,
        Err(_) => return Ok(None),
    };
    let on_disk_version: u32 = toml::from_str::<toml::Value>(&raw)
        .ok()
        .and_then(|v| v.get("schema_version").and_then(|n| n.as_integer()))
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);

    if on_disk_version >= target_version {
        return Ok(None);
    }

    let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
    let fname = config_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let backup_path =
        config_path.with_file_name(format!("{}.v{}.bak.{}", fname, on_disk_version, ts));
    std::fs::copy(config_path, &backup_path).with_context(|| {
        format!(
            "failed to back up legacy config {} -> {}",
            config_path.display(),
            backup_path.display()
        )
    })?;
    harden_config_permissions(&backup_path);
    Ok(Some(backup_path))
}

#[cfg(test)]
mod config_migration_tests {
    use super::*;

    #[test]
    fn backs_up_legacy_config_before_schema_upgrade() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("config.toml");
        let legacy_toml = "
[server]
bind = \"127.0.0.1:8787\"
";
        std::fs::write(&cfg_path, legacy_toml).unwrap();

        let bak = backup_config_before_migration(&cfg_path, CURRENT_CONFIG_SCHEMA_VERSION)
            .expect("backup ok")
            .expect("backup should be created for legacy v1 config");
        assert!(bak.exists());
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), legacy_toml);

        // Once upgraded to current schema_version, no duplicate backup is created
        let upgraded = format!(
            "schema_version = {}\n{}",
            CURRENT_CONFIG_SCHEMA_VERSION, legacy_toml
        );
        std::fs::write(&cfg_path, upgraded).unwrap();
        let bak2 = backup_config_before_migration(&cfg_path, CURRENT_CONFIG_SCHEMA_VERSION)
            .expect("backup check ok");
        assert!(bak2.is_none());
    }

    #[test]
    fn load_auto_encrypts_legacy_plaintext_tokens_on_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("config.toml");
        let mut cfg =
            AppConfig::new_default("AdminPass#1", "mcp_live_legacy_plain_1234", dir.path());
        cfg.magpie.api_key = "sk-legacy-plain-key".to_string();
        // Write raw TOML with plaintext token_value & magpie.api_key (simulating legacy config)
        let raw_toml = toml::to_string_pretty(&cfg).unwrap();
        assert!(raw_toml.contains("mcp_live_legacy_plain_1234"));
        std::fs::write(&cfg_path, raw_toml).unwrap();

        // Loading must transparently decrypt in memory AND re-encrypt on disk
        let loaded = AppConfig::load(&cfg_path).expect("load should succeed");
        assert_eq!(
            loaded.tokens[0].token_value.as_deref(),
            Some("mcp_live_legacy_plain_1234")
        );
        assert_eq!(loaded.magpie.api_key, "sk-legacy-plain-key");

        let persisted = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(
            !persisted.contains("mcp_live_legacy_plain_1234"),
            "plaintext token must not remain on disk after AppConfig::load"
        );
        assert!(
            !persisted.contains("sk-legacy-plain-key"),
            "plaintext api_key must not remain on disk after AppConfig::load"
        );
        assert!(persisted.contains("enc:v1:"));
    }

    #[test]
    fn default_config_restricts_allowed_hosts_to_loopback() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = AppConfig::new_default("AdminPass#1", "mcp_tok", dir.path());
        assert!(cfg.server.allowed_hosts.contains(&"127.0.0.1".to_string()));
        assert!(cfg.server.allowed_hosts.contains(&"localhost".to_string()));
        assert!(cfg.server.allowed_hosts.contains(&"::1".to_string()));
    }

    #[test]
    fn normalizes_tunnel_modes() {
        assert_eq!(normalize_tunnel_mode("local_only"), "local_only");
        assert_eq!(normalize_tunnel_mode("frp"), "external");
        assert_eq!(normalize_tunnel_mode("external"), "external");
        assert_eq!(normalize_tunnel_mode("sidecar"), "sidecar");
        assert_eq!(normalize_tunnel_mode("unknown"), "sidecar");
    }
}
