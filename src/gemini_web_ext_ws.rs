//! WebSocket transport & loopback authentication for Chrome Extension Web AI Bridge.

use crate::gemini_web_ext::{ExtTabInfo, EXTENSION_WS_PATH};
use crate::state::AppState;
use anyhow::Result;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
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

pub(crate) fn is_allowed_ws_origin(origin: Option<&str>) -> bool {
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
                            let client_id = val
                                .get("client_id")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            let browser_label = val
                                .get("browser_label")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            state
                                .gemini_web_ext
                                .update_tabs(&conn_id, tabs, client_id, browser_label)
                                .await;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
