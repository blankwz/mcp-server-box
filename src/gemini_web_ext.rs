//! Chrome Extension WebSocket Bridge Hub for `builtin:gemini-web`.
//!
//! Accepts loopback-only WebSocket connections from `extensions/gemini-web-bridge/`
//! authenticated via a dedicated pairing token, tracks live logged-in `gemini.google.com`
//! tabs, and dispatches chat prompts directly through the user's real browser session.

use crate::gemini_web::{GeminiWebCatalog, GeminiWebChatResult, GeminiWebModel};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Mutex};

pub const EXTENSION_WS_PATH: &str = "/ws/gemini-web-ext";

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
    pub site_id: String,
    #[serde(default)]
    pub queue_depth: usize,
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
        tabs.sort_by_key(|t| t.tab_id);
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
        )
        .await
    }

    /// Fire-and-forget async dispatch: enqueues the prompt on the target tab,
    /// triggers browser input/click submission, and returns immediately once
    /// submission is confirmed without blocking on the full model response.
    pub async fn chat_fire_and_forget(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
    ) -> Result<GeminiWebChatResult> {
        self.chat_with_mode(prompt, system_prompt, requested_model, new_chat, 30, true)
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
    ) -> Result<GeminiWebChatResult> {
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }

        let preferred_tab_id = requested_model
            .and_then(|m| m.trim().strip_prefix("gemini-ext-tab-"))
            .and_then(|s| s.parse::<i64>().ok());

        let req_id = format!("ext_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();

        let clamped_timeout = timeout_secs.clamp(15, 600);
        let (conn_tx, target_tab_id) = {
            let mut guard = self.inner.lock().await;
            let mut chosen: Option<(String, mpsc::UnboundedSender<String>, i64)> = None;

            if let Some(pref_id) = preferred_tab_id {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.iter().find(|t| t.tab_id == pref_id) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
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
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }
        let preferred_tab_id = requested_model
            .and_then(|m| m.trim().strip_prefix("gemini-ext-tab-"))
            .and_then(|s| s.parse::<i64>().ok());

        let req_id = format!("ext_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        let (delta_tx, delta_rx) = mpsc::unbounded_channel();
        let clamped_timeout = timeout_secs.clamp(15, 600);

        let (conn_tx, target_tab_id) = {
            let mut guard = self.inner.lock().await;
            let mut chosen: Option<(String, mpsc::UnboundedSender<String>, i64)> = None;
            if let Some(pref_id) = preferred_tab_id {
                for (cid, conn) in &guard.connections {
                    if let Some(tab) = conn.tabs.iter().find(|t| t.tab_id == pref_id) {
                        chosen = Some((cid.clone(), conn.tx.clone(), tab.tab_id));
                        break;
                    }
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

    /// Build a true OpenAI SSE `Response` backed by live `chat_delta` chunks from the Chrome extension.
    pub async fn stream_openai_sse_response(
        self: &Arc<Self>,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
    ) -> Response {
        let (req_id, mut delta_rx, done_rx) = match self
            .chat_stream(
                prompt,
                system_prompt,
                requested_model,
                new_chat,
                timeout_secs,
            )
            .await
        {
            Ok(tuple) => tuple,
            Err(e) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": e.to_string() } })),
                )
                    .into_response();
            }
        };
        let (out_tx, out_rx) = mpsc::unbounded_channel::<Result<String, std::io::Error>>();
        let model_label = requested_model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("gemini-web-ext")
            .to_string();
        let id = format!("chatcmpl-ext-{}", uuid::Uuid::new_v4().simple());
        let wait_dur = Duration::from_secs(timeout_secs.clamp(15, 600));
        let hub = Arc::clone(self);

        tokio::spawn(async move {
            let mut accumulated = String::new();
            let mut delta_closed = false;
            let mut done_fut = Box::pin(tokio::time::timeout(wait_dur, done_rx));
            loop {
                tokio::select! {
                    maybe_delta = delta_rx.recv(), if !delta_closed => {
                        match maybe_delta {
                            Some(delta) => {
                                accumulated.push_str(&delta);
                                let chunk = json!({
                                    "id": id,
                                    "object": "chat.completion.chunk",
                                    "model": model_label,
                                    "choices": [{
                                        "index": 0,
                                        "delta": { "content": delta },
                                        "finish_reason": Value::Null
                                    }]
                                });
                                if out_tx.send(Ok(format!("data: {chunk}\n\n"))).is_err() {
                                    hub.cancel_pending(&req_id).await;
                                    break;
                                }
                            }
                            None => {
                                delta_closed = true;
                            }
                        }
                    }
                    finished = &mut done_fut => {
                        match finished {
                            Ok(Ok(Ok(res))) => {
                                let mut replace_content: Option<&str> = None;
                                if !res.content.is_empty() && res.content != accumulated {
                                    if let Some(tail) = res.content.strip_prefix(&accumulated) {
                                        if !tail.is_empty() {
                                            let chunk = json!({
                                                "id": id,
                                                "object": "chat.completion.chunk",
                                                "model": res.model,
                                                "choices": [{
                                                    "index": 0,
                                                    "delta": { "content": tail },
                                                    "finish_reason": Value::Null
                                                }]
                                            });
                                            let _ = out_tx.send(Ok(format!("data: {chunk}\n\n")));
                                        }
                                    } else {
                                        replace_content = Some(res.content.as_str());
                                    }
                                }
                                let mut end_chunk = json!({
                                    "id": id,
                                    "object": "chat.completion.chunk",
                                    "model": res.model,
                                    "choices": [{
                                        "index": 0,
                                        "delta": {},
                                        "finish_reason": "stop"
                                    }]
                                });
                                if let Some(full) = replace_content {
                                    if let Some(obj) = end_chunk.as_object_mut() {
                                        obj.insert("replace_content".to_string(), json!(full));
                                    }
                                }
                                let _ = out_tx.send(Ok(format!("data: {end_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Ok(Ok(Err(e))) => {
                                let err_chunk = json!({ "error": { "message": e.to_string() } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Ok(Err(_)) => {
                                hub.cancel_pending(&req_id).await;
                                let err_chunk = json!({ "error": { "message": "Chrome 扩展连接已断开" } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Err(_) => {
                                hub.cancel_pending(&req_id).await;
                                let err_chunk = json!({ "error": { "message": "Chrome 扩展流式响应超时" } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                        }
                        break;
                    }
                }
            }
        });

        let stream = futures_util::stream::unfold(out_rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream; charset=utf-8")
            .header("cache-control", "no-cache")
            .body(axum::body::Body::from_stream(stream))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
    }

    /// Send a remote control action (`"stop"` or `"new_chat"`) to a connected Chrome Gemini tab.
    pub async fn tab_action(&self, tab_id: i64, action: &str) -> Result<()> {
        self.tab_action_data(tab_id, action, None).await.map(|_| ())
    }

    /// Send a remote control action (`"stop"`, `"new_chat"`, `"list_models"`, `"switch_model"`, `"navigate"`, `"list_sessions"`, `"read_messages"`, `"open_session"`, `"reload"`) and return structured data.
    pub async fn tab_action_data(
        &self,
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
        ) {
            bail!("不支持的标签页操作: {action}");
        }
        let req_id = format!("act_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();
        let conn_tx = {
            let mut guard = self.inner.lock().await;
            let mut found = None;
            for (cid, conn) in &guard.connections {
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

    async fn push_delta(&self, req_id: &str, text: String) {
        let guard = self.inner.lock().await;
        if let Some(p) = guard.pending.get(req_id) {
            if let Some(ref dtx) = p.delta_tx {
                let _ = dtx.send(text);
            }
        }
    }

    async fn resolve_action(&self, req_id: &str, ok: bool, err_msg: String, data: Value) {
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

    async fn register(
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
                tabs: Vec::new(),
            },
        );
    }

    async fn update_tabs(&self, conn_id: &str, mut tabs: Vec<ExtTabInfo>) {
        for t in &mut tabs {
            t.connection_id = conn_id.to_string();
        }
        let mut guard = self.inner.lock().await;
        if let Some(conn) = guard.connections.get_mut(conn_id) {
            conn.tabs = tabs;
        }
    }

    async fn unregister(&self, conn_id: &str) {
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

    async fn resolve_done(&self, req_id: &str, content: String, model: String) {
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

    async fn resolve_error(&self, req_id: &str, err_msg: String) {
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
        models.push(GeminiWebModel {
            id: format!("gemini-ext-tab-{}", tab.tab_id),
            display_name: format!("#{} {} ({})", tab.tab_id, title, label),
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

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() || ab.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub async fn ensure_extension_token(state: &Arc<AppState>) -> String {
    let existing = state
        .config
        .read()
        .await
        .gemini_web
        .extension_token
        .trim()
        .to_string();
    if !existing.is_empty() {
        return existing;
    }
    let generated = format!("gwext_{}", uuid::Uuid::new_v4().simple());
    {
        let mut cfg = state.config.write().await;
        if cfg.gemini_web.extension_token.trim().is_empty() {
            cfg.gemini_web.extension_token = generated.clone();
        } else {
            return cfg.gemini_web.extension_token.trim().to_string();
        }
    }
    let _ = state.persist_config().await;
    generated
}

pub async fn rotate_extension_token(state: &Arc<AppState>) -> Result<String> {
    let generated = format!("gwext_{}", uuid::Uuid::new_v4().simple());
    {
        let mut cfg = state.config.write().await;
        cfg.gemini_web.extension_token = generated.clone();
    }
    state.persist_config().await?;
    state.gemini_web_ext.disconnect_all().await;
    Ok(generated)
}

fn is_allowed_ws_origin(origin: Option<&str>) -> bool {
    let Some(raw) = origin else {
        return true;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("chrome-extension://") || lower.starts_with("moz-extension://")
}

#[derive(Deserialize)]
struct ExtWsQuery {
    #[serde(default)]
    token: String,
}

pub fn ws_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route(EXTENSION_WS_PATH, get(ws_handler))
        .with_state(state)
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<ExtWsQuery>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if !peer.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "仅允许本机环回连接 Chrome 扩展桥接" })),
        )
            .into_response();
    }
    let origin = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if !is_allowed_ws_origin(origin) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "拒绝非浏览器扩展来源的 WebSocket 连接" })),
        )
            .into_response();
    }
    let expected = ensure_extension_token(&state).await;
    if !constant_time_eq(query.token.trim(), &expected) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Chrome 扩展配对 Token 无效" })),
        )
            .into_response();
    }
    ws.on_upgrade(move |socket| handle_ext_socket(socket, state))
}

async fn handle_ext_socket(socket: WebSocket, state: Arc<AppState>) {
    let conn_id = format!("conn_{}", uuid::Uuid::new_v4().simple());
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let tx_pong = tx.clone();
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

    state
        .gemini_web_ext
        .register(conn_id.clone(), tx, Some(shutdown_tx))
        .await;

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    loop {
        let frame_opt = tokio::select! {
            _ = &mut shutdown_rx => None,
            next = ws_rx.next() => next,
        };
        let Some(Ok(frame)) = frame_opt else {
            break;
        };
        match frame {
            Message::Text(txt) => {
                if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                    let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
                    match kind {
                        "ping" => {
                            let _ = tx_pong.send(json!({ "type": "pong" }).to_string());
                        }
                        "hello" | "tabs_update" => {
                            let tabs: Vec<ExtTabInfo> = val
                                .get("tabs")
                                .and_then(|v| serde_json::from_value(v.clone()).ok())
                                .unwrap_or_default();
                            state.gemini_web_ext.update_tabs(&conn_id, tabs).await;
                            if kind == "hello" {
                                let profiles =
                                    crate::web_ai_profiles::load_profiles(&state.config_path);
                                let sync_msg = json!({
                                    "type": "profiles_sync",
                                    "profiles": profiles,
                                })
                                .to_string();
                                let _ = tx_pong.send(sync_msg);
                            }
                        }
                        "chat_delta" => {
                            let req_id =
                                val.get("request_id").and_then(Value::as_str).unwrap_or("");
                            let text = val
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            if !req_id.is_empty() && !text.is_empty() {
                                state.gemini_web_ext.push_delta(req_id, text).await;
                            }
                        }
                        "action_result" => {
                            let req_id =
                                val.get("request_id").and_then(Value::as_str).unwrap_or("");
                            let ok = val.get("ok").and_then(Value::as_bool).unwrap_or(false);
                            let err_msg = val
                                .get("error")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let data = val.get("data").cloned().unwrap_or_else(|| json!({}));
                            if !req_id.is_empty() {
                                state
                                    .gemini_web_ext
                                    .resolve_action(req_id, ok, err_msg, data)
                                    .await;
                            }
                        }
                        "chat_done" => {
                            let req_id =
                                val.get("request_id").and_then(Value::as_str).unwrap_or("");
                            let content = val
                                .get("content")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let model = val
                                .get("model")
                                .and_then(Value::as_str)
                                .unwrap_or("gemini-web-ext")
                                .to_string();
                            if !req_id.is_empty() {
                                state
                                    .gemini_web_ext
                                    .resolve_done(req_id, content, model)
                                    .await;
                            }
                        }
                        "chat_error" => {
                            let req_id =
                                val.get("request_id").and_then(Value::as_str).unwrap_or("");
                            let err_msg = val
                                .get("error")
                                .and_then(Value::as_str)
                                .unwrap_or("Chrome 扩展返回未知错误")
                                .to_string();
                            if !req_id.is_empty() {
                                state.gemini_web_ext.resolve_error(req_id, err_msg).await;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    writer.abort();
    state.gemini_web_ext.unregister(&conn_id).await;
}

#[derive(rust_embed::RustEmbed)]
#[folder = "extensions/gemini-web-bridge/"]
struct ExtensionAssets;

/// Build an in-memory ZIP archive of the built-in Chrome extension (`extensions/gemini-web-bridge/`).
/// Embedded at compile time via `rust-embed` so standalone `mcp-server-box` binaries can export
/// all extension files (manifest, scripts, popup UI, icons) anywhere.
pub fn build_extension_zip_bytes() -> Result<Vec<u8>> {
    use std::io::Write;

    let mut file_names: Vec<String> = ExtensionAssets::iter().map(|s| s.to_string()).collect();
    file_names.sort();

    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for rel_path in file_names {
            if let Some(asset) = ExtensionAssets::get(&rel_path) {
                let normalized = rel_path.replace('\\', "/");
                let zip_entry = format!("gemini-web-bridge/{normalized}");
                writer.start_file(zip_entry, opts)?;
                writer.write_all(asset.data.as_ref())?;
            }
        }
        writer.finish()?;
    }
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            site_id: "gemini".to_string(),
            queue_depth: 0,
        }];
        let cat = build_catalog_from_tabs(&tabs);
        assert_eq!(cat.models.len(), 2);
        assert_eq!(cat.models[0].id, "gemini-web-ext");
        assert_eq!(cat.models[1].id, "gemini-ext-tab-42");
        assert!(cat.models[1].display_name.contains("2.5 Pro"));
    }

    #[test]
    fn test_ws_origin_guard() {
        assert!(is_allowed_ws_origin(None));
        assert!(is_allowed_ws_origin(Some("")));
        assert!(is_allowed_ws_origin(Some(
            "chrome-extension://abcdef123456"
        )));
        assert!(is_allowed_ws_origin(Some("MOZ-EXTENSION://uuid-1234")));
        assert!(!is_allowed_ws_origin(Some("https://evil.example.com")));
        assert!(!is_allowed_ws_origin(Some("http://127.0.0.1:8080")));
        assert!(!is_allowed_ws_origin(Some("null")));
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
                site_id: "gemini".to_string(),
                queue_depth: 0,
            }],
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

    #[test]
    fn test_build_extension_zip_contains_all_assets() {
        use std::io::Read;

        let bytes = build_extension_zip_bytes().expect("zip build should succeed");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .expect("should produce valid zip archive");
        let mut names = Vec::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).expect("zip entry");
            let name = f.name().to_string();
            assert!(
                !name.contains('\\'),
                "zip entry must use forward slashes: {name}"
            );
            if name.ends_with(".json") || name.ends_with(".js") || name.ends_with(".html") {
                let mut text = String::new();
                f.read_to_string(&mut text).expect("utf-8 extension asset");
                let lower = text.to_ascii_lowercase();
                for forbidden in [
                    "kirktools",
                    "chromewebstore",
                    "nativemessaging",
                    "pcikojpobkohmeahagbdimhofmcddbbg",
                    "google-ai-hub",
                ] {
                    assert!(
                        !lower.contains(forbidden),
                        "forbidden token '{forbidden}' found in {name}"
                    );
                }
            }
            names.push(name);
        }
        for required in [
            "gemini-web-bridge/manifest.json",
            "gemini-web-bridge/background.js",
            "gemini-web-bridge/content.js",
            "gemini-web-bridge/antigravity-background.js",
            "gemini-web-bridge/chunks/utils.js",
            "gemini-web-bridge/popup.html",
            "gemini-web-bridge/popup.js",
            "gemini-web-bridge/popup.css",
            "gemini-web-bridge/icons/icon-128.png",
        ] {
            assert!(
                names.iter().any(|n| n == required),
                "missing {required} in extension zip: {names:?}"
            );
        }
    }
}
