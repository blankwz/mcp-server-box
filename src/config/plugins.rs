use super::*;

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

fn default_gemini_web_backend_mode() -> String {
    "extension".to_string()
}

fn default_to_api_enabled() -> bool {
    true
}

fn default_to_api_session_mode() -> String {
    "stateless".to_string()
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
    /// Active backend mode: `"sidecar"` (Go protocol bridge) or `"extension"` (Chrome extension WS)
    #[serde(default = "default_gemini_web_backend_mode")]
    pub backend_mode: String,
    /// Loopback WebSocket pairing token for the built-in Chrome extension
    #[serde(default)]
    pub extension_token: String,
    /// Enable OpenAI-compatible To-API endpoints (`/v1/bridge/chrome`, `/v1/bridge/sidecar`, `/v1/gemini-web`)
    #[serde(default = "default_to_api_enabled")]
    pub to_api_enabled: bool,
    /// Dedicated OpenAI To-API Bearer key (`sk-mcpbox-...`) for Magpie and OpenAI clients
    #[serde(default)]
    pub to_api_key: String,
    /// Allow direct 127.0.0.1/::1 requests without Bearer auth (for local Magpie convenience)
    #[serde(default)]
    pub to_api_allow_loopback_no_auth: bool,
    /// Chrome To-API session strategy: `"stateless"` (default, new chat per request), `"sticky"` (by X-Magpie-Session/user), or `"inherit"`
    #[serde(default = "default_to_api_session_mode")]
    pub to_api_session_mode: String,
}

impl GeminiWebConfig {
    /// Returns true when the active backend mode is Chrome extension (the default unless explicitly `"sidecar"`).
    pub fn is_extension_mode(&self) -> bool {
        !self.backend_mode.trim().eq_ignore_ascii_case("sidecar")
    }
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
            backend_mode: default_gemini_web_backend_mode(),
            extension_token: String::new(),
            to_api_enabled: default_to_api_enabled(),
            to_api_key: String::new(),
            to_api_allow_loopback_no_auth: false,
            to_api_session_mode: default_to_api_session_mode(),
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
    /// Optional event-type subscription filter for automatic system broadcasts.
    /// Empty = subscribe to all events; ["none"] = mute all auto-broadcasts;
    /// otherwise subset of: "ask_user", "approval", "bot_alert", "cli_worker", "tunnel".
    #[serde(default)]
    pub notify_events: Vec<String>,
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

fn default_max_injected_skills() -> usize {
    20
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_skills_paths")]
    pub paths: Vec<String>,
    #[serde(default)]
    pub disabled_skills: Vec<String>,
    /// Optional opt-in: inject a deterministic, compact catalog of enabled local skills into
    /// MCP ServerInfo.instructions on initialize (default false to keep Prompt Cache prefixes minimal).
    #[serde(default)]
    pub inject_into_instructions: bool,
    /// Max number of skills included when `inject_into_instructions` is enabled (clamped 1..=40).
    #[serde(default = "default_max_injected_skills")]
    pub max_injected_skills: usize,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            paths: default_skills_paths(),
            disabled_skills: vec![],
            inject_into_instructions: false,
            max_injected_skills: default_max_injected_skills(),
        }
    }
}

fn default_skills_paths() -> Vec<String> {
    vec![
        "~/.mcp-server-box/skills".to_string(),
        "~/.agents/skills".to_string(),
        "~/.claude/skills".to_string(),
        "~/.codex/skills".to_string(),
    ]
}
