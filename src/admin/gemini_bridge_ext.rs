//! Admin HTTP handlers for the Chrome Extension Web AI Bridge (`builtin:gemini-web`).

use super::*;

#[derive(Deserialize, Default)]
pub(super) struct ExtTabConnQuery {
    #[serde(default)]
    conn_id: Option<String>,
}

pub(super) async fn gemini_web_ext_tab_stop_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_for_conn(q.conn_id.as_deref(), tab_id, "stop")
        .await
    {
        Ok(()) => Json(json!({ "ok": true, "tab_id": tab_id, "action": "stop" })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_new_chat_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_for_conn(q.conn_id.as_deref(), tab_id, "new_chat")
        .await
    {
        Ok(()) => {
            Json(json!({ "ok": true, "tab_id": tab_id, "action": "new_chat" })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_list_models_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "list_models", None)
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct SwitchExtModelReq {
    model: String,
}

pub(super) async fn gemini_web_ext_tab_switch_model_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
    Json(req): Json<SwitchExtModelReq>,
) -> Response {
    let target = req.model.trim();
    if target.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "model 不能为空" })),
        )
            .into_response();
    }
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "switch_model", Some(target))
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct NavigateExtTabReq {
    url: String,
}

fn is_allowed_profile_url(state: &Arc<AppState>, url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "gemini.google.com" {
        return true;
    }
    let profiles = crate::web_ai_profiles::load_profiles(&state.config_path);
    profiles.iter().any(|p| {
        p.enabled
            && p.host_patterns
                .iter()
                .any(|hp| hp.trim().eq_ignore_ascii_case(&lower_host))
    })
}

pub(super) async fn gemini_web_ext_tab_navigate_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
    Json(req): Json<NavigateExtTabReq>,
) -> Response {
    let target = req.url.trim();
    if !is_allowed_profile_url(&state, target) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "仅允许跳转到已启用 Web AI 站点配方中的 HTTPS 会话地址" })),
        )
            .into_response();
    }
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "navigate", Some(target))
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_sessions_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "list_sessions", None)
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_messages_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "read_messages", None)
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_open_session_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
    Json(req): Json<NavigateExtTabReq>,
) -> Response {
    let target = req.url.trim();
    if !is_allowed_profile_url(&state, target) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "仅允许打开已启用 Web AI 站点配方中的 HTTPS 会话地址" })),
        )
            .into_response();
    }
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "open_session", Some(target))
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_reload_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "reload", None)
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_tab_probe_selectors_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
    Query(q): Query<ExtTabConnQuery>,
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data_for_conn(q.conn_id.as_deref(), tab_id, "probe_selectors", None)
        .await
    {
        Ok(data) => Json(json!({ "ok": true, "tab_id": tab_id, "data": data })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_profiles_get_api(
    State(state): State<Arc<AppState>>,
) -> Response {
    let profiles = crate::web_ai_profiles::load_profiles(&state.config_path);
    let path = crate::web_ai_profiles::profiles_file_path(&state.config_path);
    Json(json!({
        "ok": true,
        "profiles": profiles,
        "file_path": path.to_string_lossy(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateExtProfilesReq {
    profiles: Vec<crate::web_ai_profiles::WebAiSiteProfile>,
}

pub(super) async fn gemini_web_ext_profiles_put_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateExtProfilesReq>,
) -> Response {
    if let Err(e) = crate::web_ai_profiles::save_profiles(&state.config_path, &req.profiles) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    let pushed = state
        .gemini_web_ext
        .broadcast_profiles(&req.profiles)
        .await;
    Json(json!({
        "ok": true,
        "profiles": req.profiles,
        "pushed_connections": pushed,
    }))
    .into_response()
}

pub(super) async fn gemini_web_ext_profiles_reset_api(
    State(state): State<Arc<AppState>>,
) -> Response {
    match crate::web_ai_profiles::reset_profiles(&state.config_path) {
        Ok(profiles) => {
            let pushed = state.gemini_web_ext.broadcast_profiles(&profiles).await;
            Json(json!({
                "ok": true,
                "profiles": profiles,
                "pushed_connections": pushed,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_ext_download_zip_api() -> Response {
    match crate::gemini_web_ext::build_extension_zip_bytes() {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(axum::http::header::CONTENT_TYPE, "application/zip")
            .header(
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"mcpbox-gemini-web-bridge-extension.zip\"",
            )
            .body(axum::body::Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("打包 Chrome 扩展失败: {e}") })),
        )
            .into_response(),
    }
}
