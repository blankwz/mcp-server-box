use super::*;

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

/// Built-in Tool Profile presets to trim exposed MCP tools by scenario
/// and reduce LLM context token overhead.
pub fn tool_allowed_by_profile(profile: &str, tool_name: &str) -> bool {
    match profile.trim().to_ascii_lowercase().as_str() {
        "" | "full" => true,
        "daily-office" => matches!(
            tool_name,
            "workspace_list"
                | "fs_tree"
                | "fs_read"
                | "fs_read_batch"
                | "fs_find_files"
                | "fs_search"
                | "fs_write"
                | "fs_patch"
                | "fs_move"
                | "fs_undo_edit"
                | "fs_read_image"
                | "fs_create_transfer_url"
                | "expose_manage"
                | "desktop_screenshot"
                | "desktop_open"
                | "desktop_clipboard"
                | "task_list"
                | "task_get"
                | "task_create"
                | "task_update"
                | "ask_user"
                | "ask_user_status"
                | "channel_send"
                | "agent_log"
        ),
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
                | "run_checks"
                | "batch_pipeline"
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

const MEDIUM_TOOLS: [&str; 34] = [
    "batch_pipeline",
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

const EXEC_TOOLS: [&str; 15] = [
    "shell_exec",
    "run_checks",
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

pub(super) fn build_tool_map(allow_medium: bool, allow_exec: bool) -> BTreeMap<String, bool> {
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
