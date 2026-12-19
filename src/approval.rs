use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tokio::sync::oneshot;

fn default_timeout_secs() -> u64 {
    60
}

fn default_approval_tools() -> Vec<String> {
    [
        "shell_exec",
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
}

impl Default for ApprovalConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_secs: default_timeout_secs(),
            require_approval_tools: default_approval_tools(),
            require_approval_keywords: default_approval_keywords(),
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
        {
            let approved = self.session_approved.lock().unwrap();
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
        // Keyword triggers only apply to mutating/exec or external/upstream/rest tools
        // so read-only search/read tools (e.g. fs_search for "drop ") are never false-positived.
        let is_readonly_builtin = matches!(
            tool_name,
            "workspace_list"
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
        None
    }

    /// Suspend the calling MCP request until an operator approves/denies or timeout expires.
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
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().unwrap();
            map.insert(id.clone(), PendingEntry { view, tx });
        }

        let wait_res =
            tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), rx).await;

        // Ensure cleanup regardless of outcome
        self.pending.lock().unwrap().remove(&id);

        match wait_res {
            Ok(Ok(ApprovalDecision::ApproveOnce)) => Ok(ApprovalDecision::ApproveOnce),
            Ok(Ok(ApprovalDecision::ApproveSession)) => {
                self.session_approved
                    .lock()
                    .unwrap()
                    .insert((token_name.to_string(), tool_name.to_string()));
                Ok(ApprovalDecision::ApproveSession)
            }
            Ok(Ok(ApprovalDecision::Deny)) => Err(format!(
                "APPROVAL_DENIED: 管理员在 Web 控制台拒绝了 '{}' 调用（{}）",
                tool_name, reason
            )),
            Ok(Err(_)) => Err(format!(
                "APPROVAL_CANCELLED: '{}' 审批通道已取消",
                tool_name
            )),
            Err(_) => Err(format!(
                "APPROVAL_TIMEOUT: '{}' 等待人工审批超过 {} 秒已自动拒绝（请在 Web 控制台「权限 → 实时审批」处理）",
                tool_name, timeout_secs
            )),
        }
    }

    pub fn list_pending(&self) -> Vec<PendingApprovalView> {
        let now = Utc::now();
        let mut map = self.pending.lock().unwrap();
        map.retain(|_, e| e.view.expires_at > now);
        let mut list: Vec<PendingApprovalView> = map.values().map(|e| e.view.clone()).collect();
        list.sort_by_key(|v| v.created_at);
        list
    }

    pub fn list_session_approved(&self) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> =
            self.session_approved.lock().unwrap().iter().cloned().collect();
        items.sort();
        items
    }

    pub fn clear_session_approved(&self) {
        self.session_approved.lock().unwrap().clear();
    }

    pub fn decide(&self, id: &str, decision: ApprovalDecision) -> Result<PendingApprovalView, String> {
        let entry = self
            .pending
            .lock()
            .unwrap()
            .remove(id)
            .ok_or_else(|| format!("审批请求 '{}' 不存在或已超时", id))?;
        let view = entry.view.clone();
        let _ = entry.tx.send(decision);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn approval_flow_approve_once_and_session() {
        let mgr = Arc::new(ApprovalManager::new());
        let mut cfg = ApprovalConfig::default();
        cfg.enabled = true;
        cfg.timeout_secs = 15;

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
