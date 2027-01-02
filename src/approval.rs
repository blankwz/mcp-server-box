use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tokio::sync::oneshot;

fn default_true() -> bool {
    true
}

fn default_timeout_secs() -> u64 {
    60
}

fn default_approval_tools() -> Vec<String> {
    [
        "shell_exec",
        "run_checks",
        "fs_delete",
        "desktop_input",
        "desktop_close_window",
        "proc_start",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn default_approval_keywords() -> Vec<String> {
    [
        "rm ",
        "del ",
        "drop ",
        "reset --hard",
        "push --force",
        "shutdown",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalConfig {
    /// Enable real-time Human-in-the-Loop (HITL) approval queue for high-risk MCP tool calls
    #[serde(default)]
    pub enabled: bool,
    /// Seconds to wait for human decision before auto-denying (10..300, default 60)
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Tool names that always require real-time approval when enabled
    #[serde(default = "default_approval_tools")]
    pub require_approval_tools: Vec<String>,
    /// Case-insensitive argument/command keywords that trigger real-time approval on any mutating/exec tool
    #[serde(default = "default_approval_keywords")]
    pub require_approval_keywords: Vec<String>,
    /// Show native desktop notification (Windows tray balloon) when a new approval is pending
    #[serde(default = "default_true")]
    pub desktop_notify: bool,
    /// Optional Webhook URL (Feishu / DingTalk / WeCom / Slack / generic JSON) for remote approval alerts
    #[serde(default)]
    pub webhook_url: String,
    /// Broadcast pending approval cards to enabled IM channels (with `/approve <id>` & `/deny <id>`)
    #[serde(default = "default_true")]
    pub notify_im: bool,
    /// Allow remote one-shot approval override when a non-dangerous `shell_exec` command is not in `shell_whitelist`
    #[serde(default = "default_true")]
    pub allow_oneshot_whitelist_override: bool,
}

impl Default for ApprovalConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_secs: default_timeout_secs(),
            require_approval_tools: default_approval_tools(),
            require_approval_keywords: default_approval_keywords(),
            desktop_notify: true,
            webhook_url: String::new(),
            notify_im: true,
            allow_oneshot_whitelist_override: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    ApproveOnce,
    ApproveSession,
    Deny,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingApprovalView {
    pub id: String,
    pub token_name: String,
    pub client_ip: String,
    pub workspace: String,
    pub tool_name: String,
    pub args_summary: String,
    pub reason: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

struct PendingEntry {
    view: PendingApprovalView,
    tx: oneshot::Sender<ApprovalDecision>,
}

pub struct ApprovalManager {
    pending: Mutex<HashMap<String, PendingEntry>>,
    /// `(token_name, tool_name)` pairs approved for the remainder of the current server session
    session_approved: Mutex<HashSet<(String, String)>>,
}

impl ApprovalManager {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            session_approved: Mutex::new(HashSet::new()),
        }
    }

    /// Check whether a tool call requires real-time approval.
    /// Returns `Some(reason)` if approval is needed, or `None` if it may proceed directly.
    pub fn check_requires_approval(
        &self,
        cfg: &ApprovalConfig,
        token_name: &str,
        tool_name: &str,
        args_summary: &str,
    ) -> Option<String> {
        if !cfg.enabled {
            return None;
        }
        // Keyword triggers always take precedence over `ApproveSession` exemption so a prior
        // session-wide approval cannot silently allow future dangerous arguments.
        let is_readonly_builtin = matches!(
            tool_name,
            "workspace_list"
                | "policy_self_inspect"
                | "skill_list"
                | "skill_read"
                | "model_list"
                | "session_list"
                | "task_list"
                | "task_get"
                | "worktree_list"
                | "fs_tree"
                | "fs_read"
                | "fs_read_batch"
                | "fs_read_image"
                | "fs_search"
                | "fs_find_files"
                | "fs_batch_search"
                | "fs_quick_outline"
                | "env_runtime"
                | "env_vars"
                | "env_ports"
                | "sys_overview"
                | "sys_processes"
                | "sys_log_tail"
                | "local_http_probe"
                | "net_probe"
                | "preview_list"
                | "ask_user_status"
                | "ask_user_list"
                | "gemini_api_status"
                | "gemini_web_status"
                | "gemini_web_models"
                | "proc_logs"
                | "desktop_windows"
                | "desktop_ui_tree"
                | "desktop_screenshot"
        );
        if !is_readonly_builtin {
            let lower_args = args_summary.to_lowercase();
            for kw in &cfg.require_approval_keywords {
                let k = kw.trim().to_lowercase();
                if !k.is_empty() && lower_args.contains(&k) {
                    return Some(format!("调用参数命中高危关键词 '{}'", kw.trim()));
                }
            }
        }
        {
            let approved = self
                .session_approved
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if approved.contains(&(token_name.to_string(), tool_name.to_string())) {
                return None;
            }
        }
        if cfg
            .require_approval_tools
            .iter()
            .any(|t| t.trim().eq_ignore_ascii_case(tool_name))
        {
            return Some(format!("工具 '{}' 已列入实时审批清单", tool_name));
        }
        None
    }

    /// Suspend the calling MCP request until an operator approves/denies or timeout expires.
    #[allow(clippy::too_many_arguments)]
    pub async fn request_approval(
        &self,
        cfg: &ApprovalConfig,
        token_name: &str,
        client_ip: &str,
        workspace: &str,
        tool_name: &str,
        args_summary: &str,
        reason: &str,
    ) -> Result<ApprovalDecision, String> {
        self.request_approval_with_hook(
            cfg,
            token_name,
            client_ip,
            workspace,
            tool_name,
            args_summary,
            reason,
            |_, _| {},
        )
        .await
    }

    /// Suspend the calling MCP request until an operator approves/denies or timeout expires,
    /// invoking `on_created(view, timeout_secs)` right after enqueueing (e.g. for IM channel broadcast).
    #[allow(clippy::too_many_arguments)]
    pub async fn request_approval_with_hook<F>(
        &self,
        cfg: &ApprovalConfig,
        token_name: &str,
        client_ip: &str,
        workspace: &str,
        tool_name: &str,
        args_summary: &str,
        reason: &str,
        on_created: F,
    ) -> Result<ApprovalDecision, String>
    where
        F: FnOnce(PendingApprovalView, u64),
    {
        let id = format!("apr_{}", uuid::Uuid::new_v4().simple());
        let timeout_secs = cfg.timeout_secs.clamp(10, 300);
        let now = Utc::now();
        let view = PendingApprovalView {
            id: id.clone(),
            token_name: token_name.to_string(),
            client_ip: client_ip.to_string(),
            workspace: workspace.to_string(),
            tool_name: tool_name.to_string(),
            args_summary: args_summary.to_string(),
            reason: reason.to_string(),
            created_at: now,
            expires_at: now + Duration::seconds(timeout_secs as i64),
        };
        let view_for_notify = view.clone();
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, e| e.view.expires_at > now);
            const MAX_PENDING_APPROVALS: usize = 128;
            if map.len() >= MAX_PENDING_APPROVALS {
                return Err(
                    "APPROVAL_QUEUE_FULL: too many pending approval requests (max 128)".to_string(),
                );
            }
            map.insert(id.clone(), PendingEntry { view, tx });
        }

        // Fire non-blocking desktop toast, optional Webhook alert, and caller hook (e.g. IM broadcast)
        if cfg.desktop_notify {
            spawn_desktop_approval_toast(&view_for_notify);
        }
        if !cfg.webhook_url.trim().is_empty() {
            spawn_webhook_approval_alert(
                cfg.webhook_url.trim().to_string(),
                view_for_notify.clone(),
            );
        }
        on_created(view_for_notify, timeout_secs);

        let wait_res = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), rx).await;

        // Ensure cleanup regardless of outcome
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);

        match wait_res {
            Ok(Ok(ApprovalDecision::ApproveOnce)) => Ok(ApprovalDecision::ApproveOnce),
            Ok(Ok(ApprovalDecision::ApproveSession)) => {
                self.session_approved
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((token_name.to_string(), tool_name.to_string()));
                Ok(ApprovalDecision::ApproveSession)
            }
            Ok(Ok(ApprovalDecision::Deny)) => Err(format!(
                "APPROVAL_DENIED: 管理员拒绝了 '{}' 调用（{}）",
                tool_name, reason
            )),
            Ok(Err(_)) => Err(format!(
                "APPROVAL_CANCELLED: '{}' 审批通道已取消",
                tool_name
            )),
            Err(_) => Err(format!(
                "APPROVAL_TIMEOUT: '{}' 等待人工审批超过 {} 秒已自动拒绝（可通过 IM 回复 /approve <id> 或在 Web 控制台「实时审批」处理）",
                tool_name, timeout_secs
            )),
        }
    }

    pub fn list_pending(&self) -> Vec<PendingApprovalView> {
        let now = Utc::now();
        let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.view.expires_at > now);
        let mut list: Vec<PendingApprovalView> = map.values().map(|e| e.view.clone()).collect();
        list.sort_by_key(|v| v.created_at);
        list
    }

    pub fn list_session_approved(&self) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = self
            .session_approved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        items.sort();
        items
    }

    pub fn clear_session_approved(&self) {
        self.session_approved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn decide(
        &self,
        id: &str,
        decision: ApprovalDecision,
    ) -> Result<PendingApprovalView, String> {
        let entry = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
            .ok_or_else(|| format!("审批请求 '{}' 不存在或已超时", id))?;
        let view = entry.view.clone();
        let _ = entry.tx.send(decision);
        Ok(view)
    }
}

fn sanitize_toast_text(input: &str, max_chars: usize) -> String {
    input
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
static LAST_TOAST_AT: std::sync::OnceLock<Mutex<Option<std::time::Instant>>> =
    std::sync::OnceLock::new();

fn spawn_desktop_approval_toast(view: &PendingApprovalView) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        // Throttle desktop notifications to at most 1 per 3 seconds
        let lock = LAST_TOAST_AT.get_or_init(|| Mutex::new(None));
        {
            let mut last = lock.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            if let Some(prev) = *last {
                if now.duration_since(prev) < std::time::Duration::from_secs(3) {
                    return;
                }
            }
            *last = Some(now);
        }

        let title = sanitize_toast_text(&format!("MCP 高危调用待审批: {}", view.tool_name), 80);
        let body = sanitize_toast_text(
            &format!("来源: {} | 参数: {}", view.token_name, view.args_summary),
            160,
        );

        #[cfg(target_os = "windows")]
        {
            // Constant PowerShell script reading untrusted text strictly from environment variables
            // (zero string interpolation -> immune to command/quote injection).
            const PS_SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; $n = New-Object System.Windows.Forms.NotifyIcon; $n.Icon = [System.Drawing.SystemIcons]::Warning; $n.Visible = $true; $n.ShowBalloonTip(8000, $env:MCPBOX_TOAST_TITLE, $env:MCPBOX_TOAST_BODY, [System.Windows.Forms.ToolTipIcon]::Warning); Start-Sleep -Seconds 9; $n.Dispose()";
            tokio::spawn(async move {
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                let _ = tokio::process::Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        PS_SCRIPT,
                    ])
                    .env("MCPBOX_TOAST_TITLE", title)
                    .env("MCPBOX_TOAST_BODY", body)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            });
        }

        #[cfg(target_os = "macos")]
        {
            const OSA_SCRIPT: &str = r#"display notification (system attribute "MCPBOX_TOAST_BODY") with title (system attribute "MCPBOX_TOAST_TITLE") sound name "Ping""#;
            tokio::spawn(async move {
                let _ = tokio::process::Command::new("osascript")
                    .args(["-e", OSA_SCRIPT])
                    .env("MCPBOX_TOAST_TITLE", title)
                    .env("MCPBOX_TOAST_BODY", body)
                    .spawn();
            });
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = view;
    }
}

fn spawn_webhook_approval_alert(webhook_url: String, view: PendingApprovalView) {
    tokio::spawn(async move {
        if crate::security::validate_outbound_url_resolved(&webhook_url, false)
            .await
            .is_err()
        {
            tracing::warn!("approval webhook URL blocked by SSRF guard");
            return;
        }
        let text = format!(
            "[mcp-server-box 实时审批] 工具: {} | 来源: {} | 工作区: {} | 原因: {} | 参数: {}",
            view.tool_name, view.token_name, view.workspace, view.reason, view.args_summary
        );
        // Universal JSON payload compatible with Feishu/Lark, DingTalk, WeCom, Slack & generic webhooks
        let payload = serde_json::json!({
            "msg_type": "text",
            "msgtype": "text",
            "text": text,
            "content": { "text": text },
            "approval": view,
        });
        let client = crate::state::shared_no_redirect_http_client();
        let _ = client
            .post(webhook_url)
            .timeout(std::time::Duration::from_secs(8))
            .json(&payload)
            .send()
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn approval_flow_approve_once_and_session() {
        let mgr = Arc::new(ApprovalManager::new());
        let cfg = ApprovalConfig {
            enabled: true,
            timeout_secs: 15,
            ..Default::default()
        };

        assert!(mgr
            .check_requires_approval(&cfg, "tok1", "shell_exec", "cargo test")
            .is_some());
        assert!(mgr
            .check_requires_approval(&cfg, "tok1", "fs_read", "README.md")
            .is_none());
        // Read-only tools must not be false-positived by dangerous command keywords
        assert!(mgr
            .check_requires_approval(&cfg, "tok1", "fs_search", r#"{"pattern":"drop table"}"#)
            .is_none());
        assert!(mgr
            .check_requires_approval(&cfg, "tok1", "fs_write", r#"{"content":"drop table x"}"#)
            .is_some());

        let mgr_bg = Arc::clone(&mgr);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            let list = mgr_bg.list_pending();
            assert_eq!(list.len(), 1);
            mgr_bg
                .decide(&list[0].id, ApprovalDecision::ApproveSession)
                .unwrap();
        });

        let res = mgr
            .request_approval(
                &cfg,
                "tok1",
                "127.0.0.1",
                "default",
                "shell_exec",
                "cargo test",
                "test",
            )
            .await;
        handle.await.unwrap();
        assert_eq!(res.unwrap(), ApprovalDecision::ApproveSession);
        // Subsequent call in same session should bypass approval
        assert!(mgr
            .check_requires_approval(&cfg, "tok1", "shell_exec", "cargo test")
            .is_none());
    }
}
