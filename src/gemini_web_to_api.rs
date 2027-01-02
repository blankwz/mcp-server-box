//! Dual-engine OpenAI-compatible To-API gateway for `builtin:gemini-web`.
//!
//! Exposes three independent OpenAI-compatible base paths so external gateways
//! such as Magpie can schedule Chrome Extension direct-control and Go Sidecar
//! simultaneously without interfering with the workbench's active backend mode:
//! - `/v1/bridge/chrome/*`  -> strictly Chrome Extension sync-control
//! - `/v1/bridge/sidecar/*` -> strictly Go Sidecar protocol engine
//! - `/v1/gemini-web/*`     -> unified aggregator (auto-routes by model prefix)

use crate::config::generate_secret;
use crate::gemini_web::{
    is_context_overflow_code, sanitized_context_overflow_body, validate_tool_calls_complete,
    verify_response_metadata, GeminiWebManager, GeminiWebModel,
};
use crate::gemini_web_ext::{ExtChatAttachment, ExtTabInfo};
use crate::gemini_web_ext_ws::constant_time_eq;
use crate::security::{extract_client_ip, verify_mcp_bearer};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, Mutex};

const MAX_CHAT_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_STICKY_ENTRIES: usize = 256;
pub const MCPBOX_HOP_HEADER: &str = "x-mcpbox-hop";
pub const TO_API_KEY_PREFIX: &str = "sk-mcpbox";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToApiEngine {
    Chrome,
    Sidecar,
    Unified,
}

/// Per-target sticky session map so OpenAI clients passing `X-Magpie-Session` or `user`
/// can reuse an existing browser conversation without duplicating prior turns.
static STICKY_SESSIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn sticky_map() -> &'static Mutex<HashMap<String, String>> {
    STICKY_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Estimate rough token count from UTF-8 text for OpenAI `usage` compatibility.
fn estimate_tokens(text: &str) -> u64 {
    let chars = text.chars().count() as u64;
    if chars == 0 {
        0
    } else {
        chars.div_ceil(3).max(1)
    }
}

/// Ensure `gemini_web.to_api_key` exists and is persisted in config.toml.
pub async fn ensure_to_api_key(state: &Arc<AppState>) -> String {
    {
        let cfg = state.config.read().await;
        let existing = cfg.gemini_web.to_api_key.trim();
        if !existing.is_empty() {
            return existing.to_string();
        }
    }
    let generated = generate_secret(TO_API_KEY_PREFIX, 18);
    {
        let mut cfg = state.config.write().await;
        if !cfg.gemini_web.to_api_key.trim().is_empty() {
            return cfg.gemini_web.to_api_key.trim().to_string();
        }
        cfg.gemini_web.to_api_key = generated.clone();
    }
    let _ = state.persist_config().await;
    generated
}

/// Rotate the dedicated OpenAI To-API key and persist immediately.
pub async fn rotate_to_api_key(state: &Arc<AppState>) -> anyhow::Result<String> {
    let next = generate_secret(TO_API_KEY_PREFIX, 18);
    {
        let mut cfg = state.config.write().await;
        cfg.gemini_web.to_api_key = next.clone();
    }
    state.persist_config().await?;
    Ok(next)
}

/// Mount all OpenAI-compatible To-API routes.
pub fn bridge_router(state: Arc<AppState>) -> Router {
    Router::new()
        // Unified dual-engine aggregator (backward-compatible `/v1/gemini-web/*`)
        .route("/v1/gemini-web/models", get(unified_models_handler))
        .route(
            "/v1/gemini-web/chat/completions",
            post(unified_chat_completions_handler),
        )
        // Dedicated Chrome sync-control engine (`/v1/bridge/chrome/*`)
        .route("/v1/bridge/chrome/models", get(chrome_models_handler))
        .route(
            "/v1/bridge/chrome/chat/completions",
            post(chrome_chat_completions_handler),
        )
        // Dedicated Go Sidecar engine (`/v1/bridge/sidecar/*`)
        .route("/v1/bridge/sidecar/models", get(sidecar_models_handler))
        .route(
            "/v1/bridge/sidecar/chat/completions",
            post(sidecar_chat_completions_handler),
        )
        .layer(DefaultBodyLimit::max(MAX_CHAT_BODY_BYTES))
        .with_state(state)
}

/// Return true if a requested model ID explicitly targets the Chrome Extension engine.
pub fn is_chrome_model_id(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m == "chrome-auto"
        || m == "gemini-web-ext"
        || m.starts_with("chrome-tab-")
        || m.starts_with("gemini-ext-tab-")
}

/// Build OpenAI-friendly model catalog for Chrome Extension tabs (`chrome-auto` + `chrome-tab-*`).
pub fn build_chrome_to_api_models(tabs: &[ExtTabInfo]) -> Vec<Value> {
    if tabs.is_empty() {
        return Vec::new();
    }
    let now = unix_now_secs();
    let mut out = vec![json!({
        "id": "chrome-auto",
        "object": "model",
        "created": now,
        "owned_by": "mcpbox-chrome",
        "display_name": format!("Chrome 同步控制 · 自动调度（{} 个标签页）", tabs.len()),
        "input_modalities": ["text", "image"],
        "available_account_count": tabs.len(),
    })];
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
        let id = if !tab.connection_id.trim().is_empty() {
            format!("chrome-tab-{}:{}", tab.connection_id.trim(), tab.tab_id)
        } else {
            format!("chrome-tab-{}", tab.tab_id)
        };
        let browser_prefix = if multi_browser && !tab.browser_label.trim().is_empty() {
            format!("[{}] ", tab.browser_label.trim())
        } else {
            String::new()
        };
        out.push(json!({
            "id": id,
            "object": "model",
            "created": now,
            "owned_by": "mcpbox-chrome",
            "display_name": format!("{}#{} {} ({})", browser_prefix, tab.tab_id, title, label),
            "input_modalities": ["text", "image"],
            "available_account_count": 1,
        }));
    }
    out
}

fn map_sidecar_models(models: Vec<GeminiWebModel>) -> Vec<Value> {
    let now = unix_now_secs();
    models
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id,
                "object": "model",
                "created": now,
                "owned_by": "mcpbox-sidecar",
                "display_name": m.display_name,
                "thinking_levels": m.thinking_levels,
                "input_modalities": m.input_modalities,
                "context_window": m.context_window,
                "max_tokens": m.max_tokens,
                "available_account_count": m.available_account_count,
            })
        })
        .collect()
}

fn check_hop_loop(headers: &HeaderMap) -> Result<(), Response> {
    let hop = headers
        .get(MCPBOX_HOP_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    if hop >= 1 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": {
                    "type": "invalid_request_error",
                    "code": "loop_detected",
                    "message": "Loop detected: request already originated from MCP Box (X-McpBox-Hop >= 1). Do not route MCP Box -> Magpie -> MCP Box recursively."
                }
            })),
        )
            .into_response());
    }
    Ok(())
}

fn is_direct_loopback_without_proxy(headers: &HeaderMap, peer_addr: SocketAddr) -> bool {
    if !peer_addr.ip().is_loopback() {
        return false;
    }
    let has_forwarded = headers.contains_key("x-forwarded-for")
        || headers.contains_key("x-real-ip")
        || headers.contains_key("cf-connecting-ip");
    !has_forwarded
}

/// Dual-track auth guard:
/// 1) `builtin:gemini-web` enabled & `to_api_enabled == true`
/// 2) Loop guard (`X-McpBox-Hop`)
/// 3) Dedicated `to_api_key` match OR optional direct loopback no-auth OR legacy MCP Bearer Token
async fn require_to_api_access(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
    required_tool: &str,
) -> Result<(), Response> {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
        .await
    {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": { "message": "builtin:gemini-web 插件未启用，请先在插件管理页开启" }
            })),
        )
            .into_response());
    }

    check_hop_loop(headers)?;

    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(str::trim);

    let x_api_key = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim);
    let presented_key = bearer.or(x_api_key);

    let client_ip = extract_client_ip(headers, &peer_addr.ip().to_string());
    let cfg = state.config.read().await;

    // DNS Rebinding Host Guard for /v1/bridge/* and /v1/gemini-web/*
    let tunnel_url = state.tunnel.try_cached_tray_info().1;
    if let Err(e) = crate::security::check_allowed_host_for_request(
        &cfg.server.allowed_hosts,
        &cfg.server.bind,
        tunnel_url.as_deref(),
        headers,
        &peer_addr.ip().to_string(),
    ) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": { "message": e.to_string() } })),
        )
            .into_response());
    }

    if !cfg.gemini_web.to_api_enabled {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": { "message": "To-API 服务已关闭，请在「Web 逆向桥接控制台」中开启" }
            })),
        )
            .into_response());
    }

    // Track 1: Dedicated To-API Key (ideal for Magpie & OpenAI clients)
    let configured_key = cfg.gemini_web.to_api_key.trim();
    if !configured_key.is_empty() {
        if let Some(k) = presented_key {
            if constant_time_eq(k, configured_key) {
                return Ok(());
            }
        }
    }

    // Track 2: Optional direct loopback no-auth (strictly 127.0.0.1 / ::1 with loopback Host & no proxy headers)
    let raw_host_is_loopback = headers
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| {
            let clean = h
                .trim()
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            matches!(clean.as_str(), "localhost" | "127.0.0.1" | "::1")
        })
        .unwrap_or(true);
    if cfg.gemini_web.to_api_allow_loopback_no_auth
        && raw_host_is_loopback
        && is_direct_loopback_without_proxy(headers, peer_addr)
    {
        return Ok(());
    }

    // Track 3: Legacy MCP Bearer Token + policy tool permission
    let client = match verify_mcp_bearer(&cfg, bearer, &client_ip) {
        Ok(c) => c,
        Err(_) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "error": {
                        "type": "authentication_error",
                        "message": "Unauthorized: invalid To-API key or MCP Bearer token"
                    }
                })),
            )
                .into_response());
        }
    };
    if !cfg.is_tool_enabled_for_policy(&client.policy_id, required_tool) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": {
                    "message": format!(
                        "Forbidden: token policy '{}' does not allow '{}'",
                        client.policy_id, required_tool
                    )
                }
            })),
        )
            .into_response());
    }
    Ok(())
}

/// Extract text prompt, system prompt, and OpenAI `image_url` data-URI attachments from `messages[]`.
pub fn parse_openai_messages_for_chrome(
    messages: &[Value],
    only_latest_user: bool,
) -> (String, Option<String>, Vec<ExtChatAttachment>) {
    let mut system_parts = Vec::new();
    let mut user_parts = Vec::new();
    let mut attachments = Vec::new();
    let mut latest_user_text = String::new();
    let mut latest_user_attachments = Vec::new();

    for m in messages {
        let role = m.get("role").and_then(Value::as_str).unwrap_or("user");
        let mut msg_texts = Vec::new();
        let mut msg_atts = Vec::new();

        match m.get("content") {
            Some(Value::String(s)) => {
                let t = s.trim();
                if !t.is_empty() {
                    msg_texts.push(t.to_string());
                }
            }
            Some(Value::Array(parts)) => {
                for (idx, part) in parts.iter().enumerate() {
                    let ptype = part.get("type").and_then(Value::as_str).unwrap_or("text");
                    if ptype == "image_url" {
                        let url_opt = part.get("image_url").and_then(|v| {
                            v.as_str().or_else(|| v.get("url").and_then(Value::as_str))
                        });
                        if let Some(url) = url_opt {
                            if let Some(att) = parse_data_uri_attachment(url, idx) {
                                msg_atts.push(att);
                            }
                        }
                    } else if let Some(t) = part.get("text").and_then(Value::as_str) {
                        let trimmed = t.trim();
                        if !trimmed.is_empty() {
                            msg_texts.push(trimmed.to_string());
                        }
                    }
                }
            }
            _ => {}
        }

        let joined = msg_texts.join("\n");
        if role == "system" || role == "developer" {
            if !joined.is_empty() {
                system_parts.push(joined);
            }
        } else {
            if role == "user" {
                latest_user_text = joined.clone();
                latest_user_attachments = msg_atts.clone();
            }
            if !joined.is_empty() {
                user_parts.push(format!("{role}: {joined}"));
            }
            attachments.extend(msg_atts);
        }
    }

    let (prompt, final_atts) = if only_latest_user && !latest_user_text.is_empty() {
        (latest_user_text, latest_user_attachments)
    } else {
        let p = if user_parts.len() == 1 {
            user_parts[0]
                .split_once(": ")
                .map(|(_, body)| body.to_string())
                .unwrap_or_else(|| user_parts[0].clone())
        } else {
            user_parts.join("\n\n")
        };
        (p, attachments)
    };

    let final_atts: Vec<ExtChatAttachment> = final_atts.into_iter().take(4).collect();
    let system_joined = system_parts.join("\n");
    let sys_opt = if system_joined.is_empty() {
        None
    } else {
        Some(system_joined)
    };
    (prompt, sys_opt, final_atts)
}

fn parse_data_uri_attachment(url: &str, idx: usize) -> Option<ExtChatAttachment> {
    let trimmed = url.trim();
    let rest = trimmed.strip_prefix("data:")?;
    let (meta, b64) = rest.split_once(";base64,")?;
    if b64.is_empty() || b64.len() > 7_500_000 {
        return None;
    }
    let mime = if meta.trim().is_empty() {
        "image/png"
    } else {
        meta.trim()
    };
    let ext = match mime {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "png",
    };
    Some(ExtChatAttachment {
        name: format!("image_{}.{}", idx + 1, ext),
        mime_type: mime.to_string(),
        data_base64: b64.to_string(),
    })
}

async fn resolve_chrome_new_chat_policy(
    session_mode: &str,
    continue_session_fallback: bool,
    target_bucket: &str,
    sticky_key: Option<&str>,
) -> (bool, bool) {
    // Returns (should_new_chat, only_send_latest_user_message)
    match session_mode.trim().to_ascii_lowercase().as_str() {
        "inherit" => (!continue_session_fallback, false),
        "sticky" => {
            let Some(sk) = sticky_key.map(str::trim).filter(|s| !s.is_empty()) else {
                return (true, false);
            };
            let mut map = sticky_map().lock().await;
            if let Some(prev) = map.get(target_bucket) {
                if prev == sk {
                    return (false, true);
                }
            }
            if map.len() >= MAX_STICKY_ENTRIES {
                map.clear();
            }
            map.insert(target_bucket.to_string(), sk.to_string());
            (true, false)
        }
        // "stateless" (default): start fresh web chat each OpenAI API call
        _ => (true, false),
    }
}

/// Fetch model list for a specific engine (also reused by admin test endpoint).
pub async fn collect_models_for_engine(
    state: &Arc<AppState>,
    engine: ToApiEngine,
) -> Result<Vec<Value>, String> {
    let cfg = state.config.read().await.gemini_web.clone();
    match engine {
        ToApiEngine::Chrome => {
            let st = state.gemini_web_ext.status().await;
            Ok(build_chrome_to_api_models(&st.tabs))
        }
        ToApiEngine::Sidecar => state
            .gemini_web
            .fetch_catalog(&cfg)
            .await
            .map(|cat| map_sidecar_models(cat.models))
            .map_err(|e| e.to_string()),
        ToApiEngine::Unified => {
            let mut combined = Vec::new();
            let ext_st = state.gemini_web_ext.status().await;
            combined.extend(build_chrome_to_api_models(&ext_st.tabs));
            let sidecar_res = state.gemini_web.fetch_catalog(&cfg).await;
            if let Ok(cat) = sidecar_res {
                combined.extend(map_sidecar_models(cat.models));
            } else if combined.is_empty() {
                if let Err(e) = sidecar_res {
                    return Err(format!("Chrome 扩展无在线标签页且 Go 边车未就绪（{}）", e));
                }
            }
            Ok(combined)
        }
    }
}

async fn handle_models(
    state: Arc<AppState>,
    peer_addr: SocketAddr,
    headers: HeaderMap,
    engine: ToApiEngine,
) -> Response {
    if let Err(resp) = require_to_api_access(&state, &headers, peer_addr, "gemini_web_models").await
    {
        return resp;
    }
    match collect_models_for_engine(&state, engine).await {
        Ok(data) => (
            StatusCode::OK,
            Json(json!({ "object": "list", "data": data })),
        )
            .into_response(),
        Err(msg) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": { "message": msg } })),
        )
            .into_response(),
    }
}

async fn unified_models_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    handle_models(state, peer_addr, headers, ToApiEngine::Unified).await
}

async fn chrome_models_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    handle_models(state, peer_addr, headers, ToApiEngine::Chrome).await
}

async fn sidecar_models_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    handle_models(state, peer_addr, headers, ToApiEngine::Sidecar).await
}

async fn unified_chat_completions_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    handle_chat_completions(state, peer_addr, headers, body, ToApiEngine::Unified).await
}

async fn chrome_chat_completions_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    handle_chat_completions(state, peer_addr, headers, body, ToApiEngine::Chrome).await
}

async fn sidecar_chat_completions_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    handle_chat_completions(state, peer_addr, headers, body, ToApiEngine::Sidecar).await
}

async fn handle_chat_completions(
    state: Arc<AppState>,
    peer_addr: SocketAddr,
    headers: HeaderMap,
    body: axum::body::Bytes,
    engine: ToApiEngine,
) -> Response {
    if let Err(resp) = require_to_api_access(&state, &headers, peer_addr, "gemini_web_chat").await {
        return resp;
    }
    if body.len() > MAX_CHAT_BODY_BYTES {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": { "message": "Request too large" } })),
        )
            .into_response();
    }
    let request: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "message": "Invalid JSON body" } })),
            )
                .into_response();
        }
    };
    let valid_messages = request
        .get("messages")
        .and_then(Value::as_array)
        .map(|arr| !arr.is_empty())
        .unwrap_or(false);
    let valid_n = request
        .get("n")
        .map(|n| n.as_u64() == Some(1))
        .unwrap_or(true);
    if !valid_messages || !valid_n {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "Expected non-empty messages array and n=1" } })),
        )
            .into_response();
    }

    let req_model = request.get("model").and_then(Value::as_str).unwrap_or("");
    let cfg = state.config.read().await.gemini_web.clone();

    let use_chrome = match engine {
        ToApiEngine::Chrome => true,
        ToApiEngine::Sidecar => false,
        ToApiEngine::Unified => {
            if is_chrome_model_id(req_model) {
                true
            } else if req_model.trim().is_empty() {
                cfg.is_extension_mode()
            } else {
                false
            }
        }
    };

    if use_chrome {
        return dispatch_chrome_completion(&state, &headers, &request, &cfg).await;
    }
    dispatch_sidecar_completion(&state, &request, &body, &cfg).await
}

async fn dispatch_chrome_completion(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    request: &Value,
    cfg: &crate::config::GeminiWebConfig,
) -> Response {
    let msgs = request
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let req_model = request.get("model").and_then(Value::as_str);
    let sticky_key = headers
        .get("x-magpie-session")
        .and_then(|v| v.to_str().ok())
        .or_else(|| request.get("user").and_then(Value::as_str));
    let bucket = req_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("chrome-auto");

    let (should_new_chat, only_latest_user) = resolve_chrome_new_chat_policy(
        &cfg.to_api_session_mode,
        cfg.continue_session,
        bucket,
        sticky_key,
    )
    .await;

    let (prompt, sys_opt, attachments) = parse_openai_messages_for_chrome(msgs, only_latest_user);
    if prompt.trim().is_empty() && attachments.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "No non-empty user message or image attachment found" } })),
        )
            .into_response();
    }

    let is_stream = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if is_stream {
        return state
            .gemini_web_ext
            .stream_openai_sse_response_with_attachments(
                &prompt,
                sys_opt.as_deref(),
                req_model,
                should_new_chat,
                cfg.timeout_secs,
                &attachments,
            )
            .await;
    }

    match state
        .gemini_web_ext
        .chat_with_attachments(
            &prompt,
            sys_opt.as_deref(),
            req_model,
            should_new_chat,
            cfg.timeout_secs,
            &attachments,
        )
        .await
    {
        Ok(res) => {
            let id = format!("chatcmpl-ext-{}", uuid::Uuid::new_v4().simple());
            let prompt_tokens =
                estimate_tokens(&prompt) + sys_opt.as_deref().map(estimate_tokens).unwrap_or(0);
            let completion_tokens = estimate_tokens(&res.content);
            (
                StatusCode::OK,
                Json(json!({
                    "id": id,
                    "object": "chat.completion",
                    "created": unix_now_secs(),
                    "model": req_model.filter(|s| !s.trim().is_empty()).unwrap_or(&res.model),
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": res.content },
                        "finish_reason": res.finish_reason
                    }],
                    "usage": {
                        "prompt_tokens": prompt_tokens,
                        "completion_tokens": completion_tokens,
                        "total_tokens": prompt_tokens + completion_tokens
                    }
                })),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": { "message": e.to_string() } })),
        )
            .into_response(),
    }
}

async fn dispatch_sidecar_completion(
    state: &Arc<AppState>,
    request: &Value,
    body: &axum::body::Bytes,
    cfg: &crate::config::GeminiWebConfig,
) -> Response {
    let req_model = request.get("model").and_then(Value::as_str).unwrap_or("");
    let req_effort = request.get("reasoning_effort").and_then(Value::as_str);
    let is_stream = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let v1_base = match GeminiWebManager::effective_v1_base(cfg) {
        Ok(u) => u,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": e.to_string() } })),
            )
                .into_response();
        }
    };

    let timeout = Duration::from_secs(cfg.timeout_secs.clamp(15, 600));
    let resp = match state
        .gemini_web
        .http
        .post(format!("{}/chat/completions", v1_base))
        .timeout(timeout)
        .header("Content-Type", "application/json")
        .body(body.to_vec())
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": format!("Go 边车连接失败: {}", e) } })),
            )
                .into_response();
        }
    };

    let status = resp.status();
    if !status.is_success() {
        if matches!(status.as_u16(), 400 | 413 | 422) {
            if let Ok(detail) = resp.json::<Value>().await {
                if is_context_overflow_code(detail.get("error")) {
                    return (status, Json(sanitized_context_overflow_body())).into_response();
                }
            }
        }
        return (
            status,
            Json(json!({ "error": { "message": format!("Model endpoint returned HTTP {}", status.as_u16()) } })),
        )
            .into_response();
    }

    if is_stream {
        let req_model_owned = req_model.to_string();
        let req_effort_owned = req_effort.map(str::to_string);
        let req_cloned = request.clone();
        let (tx, rx) = mpsc::channel::<Result<String, std::io::Error>>(32);

        let mut resp = resp;
        tokio::spawn(async move {
            let mut line_buf = String::new();
            let mut total_bytes: usize = 0;
            let mut calls: BTreeMap<usize, (String, String, String, String)> = BTreeMap::new();
            let mut pending: Vec<String> = Vec::new();
            let mut finish_reason: Option<String> = None;

            while let Ok(Some(bytes)) = resp.chunk().await {
                total_bytes = total_bytes.saturating_add(bytes.len());
                if total_bytes > MAX_CHAT_BODY_BYTES {
                    let _ = tx
                        .send(Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Upstream SSE response exceeded size limit",
                        )))
                        .await;
                    return;
                }
                line_buf.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(nl_pos) = line_buf.find('\n') {
                    let mut line = line_buf[..nl_pos].to_string();
                    line_buf.drain(..=nl_pos);
                    if line.ends_with('\r') {
                        line.pop();
                    }
                    if line == ": ping" {
                        if tx.send(Ok(": ping\n\n".to_string())).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    let Some(rest) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = rest.trim();
                    if data == "[DONE]" {
                        let assembled: Vec<Value> = calls
                            .values()
                            .map(|(id, ctype, name, args)| {
                                json!({
                                    "id": id,
                                    "type": ctype,
                                    "function": { "name": name, "arguments": args }
                                })
                            })
                            .collect();
                        if validate_tool_calls_complete(
                            &assembled,
                            finish_reason.as_deref(),
                            &req_cloned,
                        )
                        .is_err()
                        {
                            let _ = tx
                                .send(Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Stream tool_call validation failed",
                                )))
                                .await;
                            return;
                        }
                        for frame in pending.drain(..) {
                            if tx.send(Ok(format!("data: {frame}\n\n"))).await.is_err() {
                                return;
                            }
                        }
                        let _ = tx.send(Ok("data: [DONE]\n\n".to_string())).await;
                        return;
                    }
                    let chunk: Value = match serde_json::from_str(data) {
                        Ok(v) => v,
                        Err(_) => {
                            let _ = tx
                                .send(Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Invalid SSE JSON frame",
                                )))
                                .await;
                            return;
                        }
                    };
                    if let Err(e) = verify_response_metadata(
                        &chunk,
                        &req_model_owned,
                        req_effort_owned.as_deref(),
                    ) {
                        if e.to_string().contains("CONTEXT_LENGTH_EXCEEDED") {
                            let _ = tx
                                .send(Ok(format!(
                                    "data: {}\n\n",
                                    sanitized_context_overflow_body()
                                )))
                                .await;
                            return;
                        }
                        let _ = tx
                            .send(Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                e.to_string(),
                            )))
                            .await;
                        return;
                    }
                    if let Some(choice) = chunk
                        .get("choices")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                    {
                        if let Some(tcs) = choice
                            .get("delta")
                            .and_then(|d| d.get("tool_calls"))
                            .and_then(Value::as_array)
                        {
                            for part in tcs {
                                let Some(idx) = part.get("index").and_then(Value::as_u64) else {
                                    let _ = tx
                                        .send(Err(std::io::Error::new(
                                            std::io::ErrorKind::InvalidData,
                                            "tool_call delta missing index",
                                        )))
                                        .await;
                                    return;
                                };
                                let entry = calls.entry(idx as usize).or_insert_with(|| {
                                    (
                                        part.get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        part.get("type")
                                            .and_then(Value::as_str)
                                            .unwrap_or("function")
                                            .to_string(),
                                        part.get("function")
                                            .and_then(|f| f.get("name"))
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        String::new(),
                                    )
                                });
                                if let Some(arg_part) = part
                                    .get("function")
                                    .and_then(|f| f.get("arguments"))
                                    .and_then(Value::as_str)
                                {
                                    entry.3.push_str(arg_part);
                                }
                            }
                        }
                        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                            if !fr.is_empty() {
                                finish_reason = Some(fr.to_string());
                            }
                        }
                    }
                    if !calls.is_empty() || finish_reason.is_some() {
                        pending.push(data.to_string());
                    } else if tx.send(Ok(format!("data: {data}\n\n"))).await.is_err() {
                        return;
                    }
                }
            }
            let _ = tx
                .send(Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "Upstream SSE stream terminated before [DONE]",
                )))
                .await;
        });

        let out_stream = futures_util::stream::unfold(rx, |mut rx| async {
            rx.recv().await.map(|item| (item, rx))
        });
        (
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, "text/event-stream"),
                (axum::http::header::CACHE_CONTROL, "no-cache"),
            ],
            Body::from_stream(out_stream),
        )
            .into_response()
    } else {
        let reply: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": "Invalid JSON from upstream" } })),
                )
                    .into_response();
            }
        };
        if let Err(e) = verify_response_metadata(&reply, req_model, req_effort) {
            if e.to_string().contains("CONTEXT_LENGTH_EXCEEDED") {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(sanitized_context_overflow_body()),
                )
                    .into_response();
            }
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": e.to_string() } })),
            )
                .into_response();
        }
        if let Some(choice) = reply
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        {
            let calls = choice
                .get("message")
                .and_then(|m| m.get("tool_calls"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let finish = choice.get("finish_reason").and_then(Value::as_str);
            if let Err(e) = validate_tool_calls_complete(&calls, finish, request) {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": e.to_string() } })),
                )
                    .into_response();
            }
        }
        (StatusCode::OK, Json(reply)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_chrome_model_id_detection() {
        assert!(is_chrome_model_id("chrome-auto"));
        assert!(is_chrome_model_id("chrome-tab-c1:42"));
        assert!(is_chrome_model_id("gemini-web-ext"));
        assert!(is_chrome_model_id("gemini-ext-tab-42"));
        assert!(!is_chrome_model_id("gemini-auto"));
        assert!(!is_chrome_model_id("gemini-neon-task"));
    }

    #[test]
    fn test_parse_openai_messages_extracts_text_and_base64_images() {
        let msgs = vec![
            json!({ "role": "system", "content": "You are terse." }),
            json!({
                "role": "user",
                "content": [
                    { "type": "text", "text": "Describe this screenshot" },
                    { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0KGgo=" } }
                ]
            }),
        ];
        let (prompt, sys, atts) = parse_openai_messages_for_chrome(&msgs, false);
        assert_eq!(prompt, "Describe this screenshot");
        assert_eq!(sys.as_deref(), Some("You are terse."));
        assert_eq!(atts.len(), 1);
        assert_eq!(atts[0].mime_type, "image/png");
        assert_eq!(atts[0].data_base64, "iVBORw0KGgo=");
    }

    #[test]
    fn test_check_hop_loop_rejects_recursive_hops() {
        let mut h = HeaderMap::new();
        assert!(check_hop_loop(&h).is_ok());
        h.insert(MCPBOX_HOP_HEADER, "1".parse().unwrap());
        let resp = check_hop_loop(&h).unwrap_err();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_sticky_session_policy_behavior() {
        let bucket = format!("test-bucket-{}", uuid::Uuid::new_v4().simple());
        // First call with session A -> new_chat=true, full context
        assert_eq!(
            resolve_chrome_new_chat_policy("sticky", true, &bucket, Some("sess-A")).await,
            (true, false)
        );
        // Second call with same session A -> reuse tab, send only latest user msg
        assert_eq!(
            resolve_chrome_new_chat_policy("sticky", true, &bucket, Some("sess-A")).await,
            (false, true)
        );
        // Switch to session B -> new_chat=true, full context
        assert_eq!(
            resolve_chrome_new_chat_policy("sticky", true, &bucket, Some("sess-B")).await,
            (true, false)
        );
        // Stateless always resets
        assert_eq!(
            resolve_chrome_new_chat_policy("stateless", true, &bucket, Some("sess-B")).await,
            (true, false)
        );
    }
}
