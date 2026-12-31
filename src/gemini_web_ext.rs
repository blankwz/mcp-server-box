//! Chrome Extension WebSocket Bridge Hub for `builtin:gemini-web`.
//!
//! Accepts loopback-only WebSocket connections from `extensions/gemini-web-bridge/`
//! authenticated via a dedicated pairing token, tracks live logged-in `gemini.google.com`
//! tabs, and dispatches chat prompts directly through the user's real browser session.

use crate::gemini_web::{GeminiWebCatalog, GeminiWebChatResult, GeminiWebModel};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Mutex};

pub const EXTENSION_WS_PATH: &str = "/ws/gemini-web-ext";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtChatAttachment {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtTabInfo {
    pub tab_id: i64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub busy: bool,
    #[serde(default)]
    pub connection_id: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub browser_label: String,
    #[serde(default)]
    pub site_id: String,
    #[serde(default)]
    pub queue_depth: usize,
}

pub fn parse_ext_tab_target(requested_model: Option<&str>) -> Option<(Option<String>, i64)> {
    let raw = requested_model?.trim().strip_prefix("gemini-ext-tab-")?;
    if let Some((conn_part, tab_part)) = raw.rsplit_once(':') {
        let tid = tab_part.parse::<i64>().ok()?;
        let cid = conn_part.trim();
        let conn = if cid.is_empty() {
            None
        } else {
            Some(cid.to_string())
        };
        return Some((conn, tid));
    }
    raw.parse::<i64>().ok().map(|tid| (None, tid))
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiWebExtStatus {
    pub connected: bool,
    pub connection_count: usize,
    pub tabs: Vec<ExtTabInfo>,
    pub ws_path: String,
}

struct ExtConnection {
    tx: mpsc::UnboundedSender<String>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    client_id: String,
    browser_label: String,
    tabs: Vec<ExtTabInfo>,
}

struct PendingChat {
    conn_id: String,
    tx: oneshot::Sender<Result<GeminiWebChatResult>>,
    delta_tx: Option<mpsc::UnboundedSender<String>>,
}

struct PendingAction {
    conn_id: String,
    tx: oneshot::Sender<Result<Value>>,
}

struct ExtHubInner {
    connections: HashMap<String, ExtConnection>,
    pending: HashMap<String, PendingChat>,
    pending_actions: HashMap<String, PendingAction>,
}

pub struct GeminiWebExtHub {
    inner: Mutex<ExtHubInner>,
}

impl GeminiWebExtHub {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(ExtHubInner {
                connections: HashMap::new(),
                pending: HashMap::new(),
                pending_actions: HashMap::new(),
            }),
        }
    }

    pub async fn status(&self) -> GeminiWebExtStatus {
        let guard = self.inner.lock().await;
        let mut tabs = Vec::new();
        for conn in guard.connections.values() {
            tabs.extend(conn.tabs.iter().cloned());
        }
        tabs.sort_by(|a, b| {
            a.browser_label
                .cmp(&b.browser_label)
                .then_with(|| a.connection_id.cmp(&b.connection_id))
                .then_with(|| a.tab_id.cmp(&b.tab_id))
        });
        GeminiWebExtStatus {
            connected: !guard.connections.is_empty(),
            connection_count: guard.connections.len(),
            tabs,
            ws_path: EXTENSION_WS_PATH.to_string(),
        }
    }

    pub async fn catalog(&self) -> GeminiWebCatalog {
        let st = self.status().await;
        build_catalog_from_tabs(&st.tabs)
    }

    pub async fn chat(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
    ) -> Result<GeminiWebChatResult> {
        self.chat_with_mode(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            timeout_secs,
            false,
            &[],
        )
        .await
    }

    pub async fn chat_with_attachments(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
        attachments: &[ExtChatAttachment],
    ) -> Result<GeminiWebChatResult> {
        self.chat_with_mode(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            timeout_secs,
            false,
            attachments,
        )
        .await
    }

    /// Fire-and-forget async dispatch: enqueues the prompt on the target tab,
    /// triggers browser input/click submission, and returns immediately once
    /// submission is confirmed without blocking on the full model response.
    #[allow(dead_code)]
    pub async fn chat_fire_and_forget(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
    ) -> Result<GeminiWebChatResult> {
        self.chat_with_mode(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            30,
            true,
            &[],
        )
        .await
    }

    pub async fn chat_fire_and_forget_with_attachments(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        attachments: &[ExtChatAttachment],
    ) -> Result<GeminiWebChatResult> {
        self.chat_with_mode(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            30,
            true,
            attachments,
        )
        .await
    }

    async fn chat_with_mode(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
        fire_and_forget: bool,
        attachments: &[ExtChatAttachment],
    ) -> Result<GeminiWebChatResult> {
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }

        let preferred_target = parse_ext_tab_target(requested_model);

        let req_id = format!("ext_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();

        let clamped_timeout = timeout_secs.clamp(15, 600);
        let (conn_tx, target_tab_id) = {
            let mut guard = self.inner.lock().await;
            let mut chosen: Option<(String, mpsc::UnboundedSender<String>, i64)> = None;

            if let Some((ref pref_cid, pref_id)) = preferred_target {
                for (cid, conn) in &guard.connections {
                    if let Some(ref want_cid) = pref_cid {
                        let cid_matches = cid == want_cid
                            || (!conn.client_id.is_empty() && conn.client_id == *want_cid);
                        if !cid_matches {
                            continue;
                        }
                    }
                    if let Some(tab) = conn.tabs.iter().find(|t| t.tab_id == pref_id) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
                if chosen.is_none() {
                    bail!("指定的目标浏览器标签页 #{pref_id} 已断开或关闭，请重新选择标签页或切换为自动调度");
                }
            }
            if chosen.is_none() {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.iter().find(|t| !t.busy) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }
            if chosen.is_none() {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.first() {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }

            let Some((conn_id, conn_tx, tab_id)) = chosen else {
                bail!("当前没有已连接的 Chrome Gemini 标签页，请先在 Chrome 中加载扩展并打开 https://gemini.google.com");
            };
            guard.pending.insert(
                req_id.clone(),
                PendingChat {
                    conn_id,
                    tx,
                    delta_tx: None,
                },
            );
            (conn_tx, tab_id)
        };

        let payload = json!({
            "type": "chat_request",
            "request_id": req_id,
            "tab_id": target_tab_id,
            "prompt": prompt_trimmed,
            "system_prompt": system_prompt.unwrap_or(""),
            "new_chat": new_chat,
            "timeout_secs": clamped_timeout,
            "fire_and_forget": fire_and_forget,
            "attachments": attachments,
        });

        if conn_tx.send(payload.to_string()).is_err() {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(&req_id);
            bail!("Chrome 扩展 WebSocket 连接已断开，请检查浏览器扩展状态");
        }

        let wait_dur = Duration::from_secs(clamped_timeout);
        match tokio::time::timeout(wait_dur, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(anyhow!("Chrome 扩展连接在响应完成前断开")),
            Err(_) => {
                let mut guard = self.inner.lock().await;
                guard.pending.remove(&req_id);
                Err(anyhow!(
                    "等待 Chrome 扩展返回 Gemini 回复超时（{}s）",
                    wait_dur.as_secs()
                ))
            }
        }
    }

    /// Dispatch a chat request with a live delta channel for true SSE streaming.
    #[allow(dead_code)]
    pub async fn chat_stream(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
    ) -> Result<(
        String,
        mpsc::UnboundedReceiver<String>,
        oneshot::Receiver<Result<GeminiWebChatResult>>,
    )> {
        self.chat_stream_with_attachments(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            timeout_secs,
            &[],
        )
        .await
    }

    pub async fn chat_stream_with_attachments(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
        attachments: &[ExtChatAttachment],
    ) -> Result<(
        String,
        mpsc::UnboundedReceiver<String>,
        oneshot::Receiver<Result<GeminiWebChatResult>>,
    )> {
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }
        let preferred_target = parse_ext_tab_target(requested_model);

        let req_id = format!("ext_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        let (delta_tx, delta_rx) = mpsc::unbounded_channel();
        let clamped_timeout = timeout_secs.clamp(15, 600);

        let (conn_tx, target_tab_id) = {
            let mut guard = self.inner.lock().await;
            let mut chosen: Option<(String, mpsc::UnboundedSender<String>, i64)> = None;
            if let Some((ref pref_cid, pref_id)) = preferred_target {
                for (cid, conn) in &guard.connections {
                    if let Some(ref want_cid) = pref_cid {
                        let cid_matches = cid == want_cid
                            || (!conn.client_id.is_empty() && conn.client_id == *want_cid);
                        if !cid_matches {
                            continue;
                        }
                    }
                    if let Some(tab) = conn.tabs.iter().find(|t| t.tab_id == pref_id) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
                if chosen.is_none() {
                    bail!("指定的目标浏览器标签页 #{pref_id} 已断开或关闭，请重新选择标签页或切换为自动调度");
                }
            }
            if chosen.is_none() {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.iter().find(|t| !t.busy) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }
            if chosen.is_none() {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.first() {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }
            let Some((conn_id, conn_tx, tab_id)) = chosen else {
                bail!("当前没有已连接的 Chrome Gemini 标签页，请先在 Chrome 中加载扩展并打开 https://gemini.google.com");
            };
            guard.pending.insert(
                req_id.clone(),
                PendingChat {
                    conn_id,
                    tx,
                    delta_tx: Some(delta_tx),
                },
            );
            (conn_tx, tab_id)
        };

        let payload = json!({
            "type": "chat_request",
            "request_id": req_id,
            "tab_id": target_tab_id,
            "prompt": prompt_trimmed,
            "system_prompt": system_prompt.unwrap_or(""),
            "new_chat": new_chat,
            "timeout_secs": clamped_timeout,
            "attachments": attachments,
        });
        if conn_tx.send(payload.to_string()).is_err() {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(&req_id);
            bail!("Chrome 扩展 WebSocket 连接已断开");
        }
        Ok((req_id, delta_rx, rx))
    }

    pub async fn cancel_pending(&self, req_id: &str) {
        let mut guard = self.inner.lock().await;
        guard.pending.remove(req_id);
    }

    /// Send a remote control action (`"stop"` or `"new_chat"`) to a connected Chrome Gemini tab.
    #[allow(dead_code)]
    pub async fn tab_action(&self, tab_id: i64, action: &str) -> Result<()> {
        self.tab_action_data_for_conn(None, tab_id, action, None)
            .await
            .map(|_| ())
    }

    pub async fn tab_action_for_conn(
        &self,
        conn_id: Option<&str>,
        tab_id: i64,
        action: &str,
    ) -> Result<()> {
        self.tab_action_data_for_conn(conn_id, tab_id, action, None)
            .await
            .map(|_| ())
    }

    /// Send a remote control action (`"stop"`, `"new_chat"`, `"list_models"`, `"switch_model"`, `"navigate"`, `"list_sessions"`, `"read_messages"`, `"open_session"`, `"reload"`) and return structured data.
    #[allow(dead_code)]
    pub async fn tab_action_data(
        &self,
        tab_id: i64,
        action: &str,
        model: Option<&str>,
    ) -> Result<Value> {
        self.tab_action_data_for_conn(None, tab_id, action, model)
            .await
    }

    pub async fn tab_action_data_for_conn(
        &self,
        target_conn_id: Option<&str>,
        tab_id: i64,
        action: &str,
        model: Option<&str>,
    ) -> Result<Value> {
        if !matches!(
            action,
            "stop"
                | "new_chat"
                | "list_models"
                | "switch_model"
                | "navigate"
                | "list_sessions"
                | "read_messages"
                | "open_session"
                | "reload"
                | "probe_selectors"
        ) {
            bail!("不支持的标签页操作: {action}");
        }
        let target_cid_filter = target_conn_id.map(str::trim).filter(|s| !s.is_empty());
        let req_id = format!("act_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        let conn_tx = {
            let mut guard = self.inner.lock().await;
            let mut found = None;
            for (cid, conn) in &guard.connections {
                if let Some(want_cid) = target_cid_filter {
                    let cid_matches = cid == want_cid
                        || (!conn.client_id.is_empty() && conn.client_id == want_cid);
                    if !cid_matches {
                        continue;
                    }
                }
                if conn.tabs.iter().any(|t| t.tab_id == tab_id) {
                    found = Some((cid.clone(), conn.tx.clone()));
                    break;
                }
            }
            let Some((conn_id, conn_tx)) = found else {
                bail!("未找到已连接的标签页 #{tab_id}");
            };
            guard
                .pending_actions
                .insert(req_id.clone(), PendingAction { conn_id, tx });
            conn_tx
        };

        let payload = json!({
            "type": "tab_action",
            "request_id": req_id,
            "tab_id": tab_id,
            "action": action,
            "model": model.unwrap_or(""),
            "url": if matches!(action, "navigate" | "open_session") { model.unwrap_or("") } else { "" },
        });
        if conn_tx.send(payload.to_string()).is_err() {
            let mut guard = self.inner.lock().await;
            guard.pending_actions.remove(&req_id);
            bail!("Chrome 扩展 WebSocket 连接已断开");
        }
        match tokio::time::timeout(Duration::from_secs(20), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(anyhow!("Chrome 扩展连接已断开")),
            Err(_) => {
                let mut guard = self.inner.lock().await;
                guard.pending_actions.remove(&req_id);
                Err(anyhow!("等待 Chrome 扩展执行操作超时（20s）"))
            }
        }
    }

    pub(crate) async fn push_delta(&self, req_id: &str, text: String) {
        let guard = self.inner.lock().await;
        if let Some(p) = guard.pending.get(req_id) {
            if let Some(ref dtx) = p.delta_tx {
                let _ = dtx.send(text);
            }
        }
    }

    pub(crate) async fn resolve_action(&self, req_id: &str, ok: bool, err_msg: String, data: Value) {
        let pending = {
            let mut guard = self.inner.lock().await;
            guard.pending_actions.remove(req_id)
        };
        if let Some(pa) = pending {
            if ok {
                let _ = pa.tx.send(Ok(data));
            } else {
                let _ = pa.tx.send(Err(anyhow!(if err_msg.is_empty() {
                    "标签页操作失败".to_string()
                } else {
                    err_msg
                })));
            }
        }
    }

    pub(crate) async fn register(
        &self,
        conn_id: String,
        tx: mpsc::UnboundedSender<String>,
        shutdown_tx: Option<oneshot::Sender<()>>,
    ) {
        let mut guard = self.inner.lock().await;
        guard.connections.insert(
            conn_id,
            ExtConnection {
                tx,
                shutdown_tx,
                client_id: String::new(),
                browser_label: String::new(),
                tabs: Vec::new(),
            },
        );
    }

    pub(crate) async fn update_tabs(
        &self,
        conn_id: &str,
        mut tabs: Vec<ExtTabInfo>,
        client_id: Option<String>,
        browser_label: Option<String>,
    ) {
        let mut guard = self.inner.lock().await;
        if let Some(conn) = guard.connections.get_mut(conn_id) {
            if let Some(cid) = client_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                conn.client_id = cid;
            }
            if let Some(lbl) = browser_label
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                conn.browser_label = lbl;
            }
            let eff_client_id = conn.client_id.clone();
            let eff_browser_label = if conn.browser_label.is_empty() {
                conn_id.chars().take(10).collect()
            } else {
                conn.browser_label.clone()
            };
            for t in &mut tabs {
                t.connection_id = conn_id.to_string();
                t.client_id = eff_client_id.clone();
                t.browser_label = eff_browser_label.clone();
            }
            conn.tabs = tabs;
        }
    }

    pub(crate) async fn unregister(&self, conn_id: &str) {
        let (failed_chats, failed_actions) = {
            let mut guard = self.inner.lock().await;
            guard.connections.remove(conn_id);
            let chat_keys: Vec<String> = guard
                .pending
                .iter()
                .filter(|(_, p)| p.conn_id == conn_id)
                .map(|(k, _)| k.clone())
                .collect();
            let mut chats = Vec::with_capacity(chat_keys.len());
            for k in chat_keys {
                if let Some(p) = guard.pending.remove(&k) {
                    chats.push(p);
                }
            }
            let action_keys: Vec<String> = guard
                .pending_actions
                .iter()
                .filter(|(_, a)| a.conn_id == conn_id)
                .map(|(k, _)| k.clone())
                .collect();
            let mut actions = Vec::with_capacity(action_keys.len());
            for k in action_keys {
                if let Some(a) = guard.pending_actions.remove(&k) {
                    actions.push(a);
                }
            }
            (chats, actions)
        };
        for p in failed_chats {
            let _ = p.tx.send(Err(anyhow!("Chrome 扩展连接已断开")));
        }
        for a in failed_actions {
            let _ = a.tx.send(Err(anyhow!("Chrome 扩展连接已断开")));
        }
    }

    pub async fn broadcast_profiles(
        &self,
        profiles: &[crate::web_ai_profiles::WebAiSiteProfile],
    ) -> usize {
        let payload = json!({
            "type": "profiles_sync",
            "profiles": profiles,
        })
        .to_string();
        let guard = self.inner.lock().await;
        let mut sent = 0usize;
        for conn in guard.connections.values() {
            if conn.tx.send(payload.clone()).is_ok() {
                sent += 1;
            }
        }
        sent
    }

    pub async fn disconnect_all(&self) {
        let (conns, failed_chats, failed_actions) = {
            let mut guard = self.inner.lock().await;
            let conns: Vec<ExtConnection> = guard.connections.drain().map(|(_, c)| c).collect();
            let chats: Vec<PendingChat> = guard.pending.drain().map(|(_, p)| p).collect();
            let actions: Vec<PendingAction> =
                guard.pending_actions.drain().map(|(_, a)| a).collect();
            (conns, chats, actions)
        };
        for conn in conns {
            if let Some(stx) = conn.shutdown_tx {
                let _ = stx.send(());
            }
        }
        for p in failed_chats {
            let _ =
                p.tx.send(Err(anyhow!("Chrome 扩展配对 Token 已重置，连接已断开")));
        }
        for a in failed_actions {
            let _ =
                a.tx.send(Err(anyhow!("Chrome 扩展配对 Token 已重置，连接已断开")));
        }
    }

    pub(crate) async fn resolve_done(&self, req_id: &str, content: String, model: String) {
        let pending = {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(req_id)
        };
        if let Some(p) = pending {
            let m = if model.trim().is_empty() {
                "gemini-web-ext".to_string()
            } else {
                model
            };
            let _ = p.tx.send(Ok(GeminiWebChatResult {
                model: m.clone(),
                upstream_model: Some(m),
                reasoning_effort: None,
                finish_reason: "stop".to_string(),
                content,
                reasoning_content: None,
                usage: None,
            }));
        }
    }

    pub(crate) async fn resolve_error(&self, req_id: &str, err_msg: String) {
        let pending = {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(req_id)
        };
        if let Some(p) = pending {
            let _ = p.tx.send(Err(anyhow!(err_msg)));
        }
    }
}

pub fn build_catalog_from_tabs(tabs: &[ExtTabInfo]) -> GeminiWebCatalog {
    if tabs.is_empty() {
        return GeminiWebCatalog::default();
    }
    let mut models = vec![GeminiWebModel {
        id: "gemini-web-ext".to_string(),
        display_name: format!("Chrome 插件自动调度（{} 个标签页）", tabs.len()),
        thinking_levels: vec![],
        input_modalities: vec!["text".to_string()],
        context_window: None,
        max_tokens: None,
        available_account_count: Some(tabs.len() as u64),
    }];
    let distinct_conns: std::collections::HashSet<&str> = tabs
        .iter()
        .map(|t| t.connection_id.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    let multi_browser = distinct_conns.len() > 1;
    for tab in tabs {
        let label = if tab.model.trim().is_empty() {
            "gemini-web"
        } else {
            tab.model.trim()
        };
        let title = if tab.title.trim().is_empty() {
            "Gemini"
        } else {
            tab.title.trim()
        };
        let model_id = if !tab.connection_id.trim().is_empty() {
            format!("gemini-ext-tab-{}:{}", tab.connection_id.trim(), tab.tab_id)
        } else {
            format!("gemini-ext-tab-{}", tab.tab_id)
        };
        let browser_prefix = if multi_browser && !tab.browser_label.trim().is_empty() {
            format!("[{}] ", tab.browser_label.trim())
        } else {
            String::new()
        };
        models.push(GeminiWebModel {
            id: model_id,
            display_name: format!("{}#{} {} ({})", browser_prefix, tab.tab_id, title, label),
            thinking_levels: vec![],
            input_modalities: vec!["text".to_string()],
            context_window: None,
            max_tokens: None,
            available_account_count: Some(1),
        });
    }
    GeminiWebCatalog {
        models,
        unavailable: vec![],
        excluded_by_limit: vec![],
    }
}

pub use crate::gemini_web_ext_assets::build_extension_zip_bytes;
pub use crate::gemini_web_ext_ws::{ensure_extension_token, rotate_extension_token, ws_router};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gemini_web_ext_ws::constant_time_eq;
    use std::sync::Arc;

    #[test]
    fn test_constant_time_eq_and_catalog_builder() {
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
        assert!(!constant_time_eq("", ""));

        let empty = build_catalog_from_tabs(&[]);
        assert!(empty.models.is_empty());

        let tabs = vec![ExtTabInfo {
            tab_id: 42,
            url: "https://gemini.google.com/app".to_string(),
            title: "Gemini".to_string(),
            model: "2.5 Pro".to_string(),
            busy: false,
            connection_id: "c1".to_string(),
            client_id: "br_1".to_string(),
            browser_label: "Chrome-1".to_string(),
            site_id: "gemini".to_string(),
            queue_depth: 0,
        }];
        let cat = build_catalog_from_tabs(&tabs);
        assert_eq!(cat.models.len(), 2);
        assert_eq!(cat.models[0].id, "gemini-web-ext");
        assert_eq!(cat.models[1].id, "gemini-ext-tab-c1:42");
        assert!(cat.models[1].display_name.contains("2.5 Pro"));
        assert_eq!(
            parse_ext_tab_target(Some("gemini-ext-tab-c1:42")),
            Some((Some("c1".to_string()), 42))
        );
        assert_eq!(parse_ext_tab_target(Some("gemini-ext-tab-42")), Some((None, 42)));
    }

    #[tokio::test]
    async fn test_multi_browser_same_tab_id_routing() {
        let hub = Arc::new(GeminiWebExtHub::new());
        let (tx1, mut rx1) = mpsc::unbounded_channel::<String>();
        let (tx2, mut rx2) = mpsc::unbounded_channel::<String>();
        hub.register("c1".to_string(), tx1, None).await;
        hub.register("c2".to_string(), tx2, None).await;
        let make_tab = || {
            vec![ExtTabInfo {
                tab_id: 7,
                url: "https://gemini.google.com/app".to_string(),
                title: "Gemini".to_string(),
                model: "2.5 Pro".to_string(),
                busy: false,
                connection_id: String::new(),
                client_id: String::new(),
                browser_label: String::new(),
                site_id: "gemini".to_string(),
                queue_depth: 0,
            }]
        };
        hub.update_tabs(
            "c1",
            make_tab(),
            Some("br_a".to_string()),
            Some("Chrome-A".to_string()),
        )
        .await;
        hub.update_tabs(
            "c2",
            make_tab(),
            Some("br_b".to_string()),
            Some("Edge-B".to_string()),
        )
        .await;

        let hub_clone = Arc::clone(&hub);
        let act_task = tokio::spawn(async move {
            hub_clone
                .tab_action_data_for_conn(Some("c2"), 7, "read_messages", None)
                .await
        });
        let sent_to_c2 = tokio::time::timeout(Duration::from_secs(1), rx2.recv())
            .await
            .expect("action should route strictly to c2")
            .expect("message present");
        assert!(sent_to_c2.contains("\"tab_id\":7"));
        assert!(rx1.try_recv().is_err(), "c1 must not receive c2 action");
        act_task.abort();

        // Pinned tab on disconnected/non-existent connection must fail closed, never leak to c1
        let fail_res = hub
            .chat("secret", None, Some("gemini-ext-tab-c_missing:7"), false, 15)
            .await;
        assert!(fail_res.is_err());
        assert!(rx1.try_recv().is_err(), "c1 must not receive pinned message for missing conn");
    }

    #[tokio::test]
    async fn test_unregister_fails_inflight_immediately() {
        let hub = Arc::new(GeminiWebExtHub::new());
        let (tx, _rx) = mpsc::unbounded_channel::<String>();
        hub.register("c1".to_string(), tx, None).await;
        hub.update_tabs(
            "c1",
            vec![ExtTabInfo {
                tab_id: 7,
                url: "https://gemini.google.com/app".to_string(),
                title: "Gemini".to_string(),
                model: "2.5 Pro".to_string(),
                busy: false,
                connection_id: String::new(),
                client_id: String::new(),
                browser_label: String::new(),
                site_id: "gemini".to_string(),
                queue_depth: 0,
            }],
            None,
            None,
        )
        .await;

        let hub_clone = Arc::clone(&hub);
        let chat_task =
            tokio::spawn(async move { hub_clone.chat("hello", None, None, false, 120).await });

        // Wait briefly for the chat request to register in `pending`.
        tokio::time::sleep(Duration::from_millis(30)).await;
        hub.unregister("c1").await;

        let res = tokio::time::timeout(Duration::from_secs(2), chat_task)
            .await
            .expect("unregister should fail in-flight chat immediately")
            .expect("task join ok");
        assert!(res.is_err());
    }
}
