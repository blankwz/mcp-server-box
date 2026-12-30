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
use axum::http::StatusCode;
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
    tabs: Vec<ExtTabInfo>,
}

struct PendingChat {
    tx: oneshot::Sender<Result<GeminiWebChatResult>>,
}

struct ExtHubInner {
    connections: HashMap<String, ExtConnection>,
    pending: HashMap<String, PendingChat>,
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
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }

        let preferred_tab_id = requested_model
            .and_then(|m| m.trim().strip_prefix("gemini-ext-tab-"))
            .and_then(|s| s.parse::<i64>().ok());

        let req_id = format!("ext_{}", uuid::Uuid::new_v4().simple());
        let (tx, rx) = oneshot::channel();

        let (conn_tx, target_tab_id) = {
            let mut guard = self.inner.lock().await;
            let mut chosen: Option<(mpsc::UnboundedSender<String>, i64)> = None;

            if let Some(pref_id) = preferred_tab_id {
                for conn in guard.connections.values() {
                    if let Some(tab) = conn.tabs.iter().find(|t| t.tab_id == pref_id) {
                        chosen = Some((conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }
            if chosen.is_none() {
                for conn in guard.connections.values() {
                    if let Some(tab) = conn.tabs.iter().find(|t| !t.busy) {
                        chosen = Some((conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }
            if chosen.is_none() {
                for conn in guard.connections.values() {
                    if let Some(tab) = conn.tabs.first() {
                        chosen = Some((conn.tx.clone(), tab.tab_id));
                        break;
                    }
                }
            }

            let Some((conn_tx, tab_id)) = chosen else {
                bail!("当前没有已连接的 Chrome Gemini 标签页，请先在 Chrome 中加载扩展并打开 https://gemini.google.com");
            };
            guard.pending.insert(req_id.clone(), PendingChat { tx });
            (conn_tx, tab_id)
        };

        let payload = json!({
            "type": "chat_request",
            "request_id": req_id,
            "tab_id": target_tab_id,
            "prompt": prompt_trimmed,
            "system_prompt": system_prompt.unwrap_or(""),
            "new_chat": new_chat,
        });

        if conn_tx.send(payload.to_string()).is_err() {
            let mut guard = self.inner.lock().await;
            guard.pending.remove(&req_id);
            bail!("Chrome 扩展 WebSocket 连接已断开，请检查浏览器扩展状态");
        }

        let wait_dur = Duration::from_secs(timeout_secs.clamp(15, 600));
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

    async fn register(&self, conn_id: String, tx: mpsc::UnboundedSender<String>) {
        let mut guard = self.inner.lock().await;
        guard.connections.insert(
            conn_id,
            ExtConnection {
                tx,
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
        let mut guard = self.inner.lock().await;
        guard.connections.remove(conn_id);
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
    Ok(generated)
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

    state.gemini_web_ext.register(conn_id.clone(), tx).await;

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(frame)) = ws_rx.next().await {
        match frame {
            Message::Text(txt) => {
                if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                    let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
                    match kind {
                        "hello" | "tabs_update" => {
                            let tabs: Vec<ExtTabInfo> = val
                                .get("tabs")
                                .and_then(|v| serde_json::from_value(v.clone()).ok())
                                .unwrap_or_default();
                            state.gemini_web_ext.update_tabs(&conn_id, tabs).await;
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
        }];
        let cat = build_catalog_from_tabs(&tabs);
        assert_eq!(cat.models.len(), 2);
        assert_eq!(cat.models[0].id, "gemini-web-ext");
        assert_eq!(cat.models[1].id, "gemini-ext-tab-42");
        assert!(cat.models[1].display_name.contains("2.5 Pro"));
    }
}
