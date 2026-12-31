use super::*;
use serde_json::Value;

pub(super) fn is_valid_bridge_account_id(id: &str) -> bool {
    let trimmed = id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains('?')
        && !trimmed.contains('#')
        && !trimmed.contains('%')
        && !trimmed.contains("..")
        && !trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
}

async fn forward_bridge_accounts(
    state: &Arc<AppState>,
    method: reqwest::Method,
    subpath: &str,
    body: Option<Value>,
) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    match state
        .gemini_web
        .proxy_bridge_api(&cfg, method, subpath, body)
        .await
    {
        Ok((status, payload)) => (status, Json(payload)).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_accounts_list_api(State(state): State<Arc<AppState>>) -> Response {
    forward_bridge_accounts(&state, reqwest::Method::GET, "accounts", None).await
}

pub(super) async fn gemini_web_accounts_chrome_api(State(state): State<Arc<AppState>>) -> Response {
    forward_bridge_accounts(&state, reqwest::Method::GET, "accounts/chrome", None).await
}

pub(super) async fn gemini_web_accounts_import_chrome_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<Value>>,
) -> Response {
    let payload = body.map(|b| b.0).unwrap_or_else(|| json!({}));
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        "accounts/import/chrome",
        Some(payload),
    )
    .await
}

pub(super) async fn gemini_web_accounts_import_cookie_api(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> Response {
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        "accounts/import/cookie",
        Some(body),
    )
    .await
}

pub(super) async fn gemini_web_accounts_import_cdp_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<Value>>,
) -> Response {
    let payload = body.map(|b| b.0).unwrap_or_else(|| json!({}));
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        "accounts/import/cdp",
        Some(payload),
    )
    .await
}

pub(super) async fn gemini_web_accounts_delete_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if !is_valid_bridge_account_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "无效的账号 ID" })),
        )
            .into_response();
    }
    forward_bridge_accounts(
        &state,
        reqwest::Method::DELETE,
        &format!("accounts/{}", id.trim()),
        None,
    )
    .await
}

pub(super) async fn gemini_web_accounts_verify_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if !is_valid_bridge_account_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "无效的账号 ID" })),
        )
            .into_response();
    }
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        &format!("accounts/{}/verify", id.trim()),
        None,
    )
    .await
}

pub(super) async fn gemini_web_accounts_usage_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if !is_valid_bridge_account_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "无效的账号 ID" })),
        )
            .into_response();
    }
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        &format!("accounts/{}/usage", id.trim()),
        None,
    )
    .await
}

pub(super) async fn gemini_web_accounts_toggle_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if !is_valid_bridge_account_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "无效的账号 ID" })),
        )
            .into_response();
    }
    forward_bridge_accounts(
        &state,
        reqwest::Method::POST,
        &format!("accounts/{}/toggle", id.trim()),
        Some(body),
    )
    .await
}

pub(super) async fn gemini_web_gems_list_api(State(state): State<Arc<AppState>>) -> Response {
    forward_bridge_accounts(&state, reqwest::Method::GET, "gems", None).await
}

pub(super) async fn gemini_web_delete_conversation_api(
    State(state): State<Arc<AppState>>,
    Path(cid): Path<String>,
) -> Response {
    if !is_valid_bridge_account_id(&cid) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "无效的会话 ID" })),
        )
            .into_response();
    }
    forward_bridge_accounts(
        &state,
        reqwest::Method::DELETE,
        &format!("conversations/{}", cid.trim()),
        None,
    )
    .await
}
