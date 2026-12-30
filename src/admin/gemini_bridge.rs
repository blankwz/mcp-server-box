use super::*;
use serde_json::Value;

pub(super) async fn gemini_api_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(crate::gemini_api::get_status(&state).await)
}

#[derive(Deserialize)]
pub(super) struct UpdateGeminiApiConfigReq {
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    clear_api_key: bool,
    #[serde(default)]
    bin_path: Option<String>,
    #[serde(default)]
    default_model: Option<String>,
    #[serde(default)]
    timeout_secs: Option<u64>,
}

pub(super) async fn gemini_api_update_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateGeminiApiConfigReq>,
) -> Response {
    let enc_key_update: Option<String> = if req.clear_api_key {
        Some(String::new())
    } else if let Some(raw_key) = req
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match crate::gemini_api::encrypt_api_key_for_config(&state.config_path, raw_key) {
            Ok(enc) => Some(enc),
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("加密 API Key 失败: {}", e) })),
                )
                    .into_response();
            }
        }
    } else {
        None
    };

    {
        let mut cfg = state.config.write().await;
        if let Some(enc) = enc_key_update {
            cfg.gemini_api.api_key_enc = enc;
        }
        if let Some(bp) = req.bin_path {
            cfg.gemini_api.bin_path = bp.trim().to_string();
        }
        if let Some(dm) = req.default_model {
            cfg.gemini_api.default_model = dm.trim().to_string();
        }
        if let Some(ts) = req.timeout_secs {
            cfg.gemini_api.timeout_secs = ts.clamp(10, 300);
        }
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存配置失败: {}", e) })),
        )
            .into_response();
    }
    Json(crate::gemini_api::get_status(&state).await).into_response()
}

pub(super) async fn gemini_api_install_api(State(state): State<Arc<AppState>>) -> Response {
    match crate::gemini_api::install_latest_binary(&state).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct InstallGeminiSkillReq {
    #[serde(default)]
    agents: Option<String>,
    #[serde(default = "default_true_flag")]
    global: bool,
    #[serde(default)]
    dry_run: bool,
}

pub(super) fn default_true_flag() -> bool {
    true
}

pub(super) async fn gemini_api_install_skill_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<InstallGeminiSkillReq>,
) -> Response {
    let agents = req.agents.as_deref().unwrap_or("all");
    match crate::gemini_api::install_gemini_skill(&state, agents, req.global, req.dry_run).await {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.gemini_web.clone();
    Json(state.gemini_web.status(&cfg, &state.config_path).await)
}

#[derive(Deserialize)]
pub(super) struct UpdateGeminiWebConfigReq {
    #[serde(default)]
    bin_path: Option<String>,
    #[serde(default)]
    auth_dir: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    default_model: Option<String>,
    #[serde(default)]
    default_thinking_level: Option<String>,
    #[serde(default)]
    context_limit: Option<u64>,
    #[serde(default)]
    clear_context_limit: bool,
    #[serde(default)]
    continue_session: Option<bool>,
    #[serde(default)]
    auto_start: Option<bool>,
    #[serde(default)]
    cdp_address: Option<String>,
    #[serde(default)]
    timeout_secs: Option<u64>,
}

pub(super) async fn gemini_web_update_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateGeminiWebConfigReq>,
) -> Response {
    if let Some(ref ext) = req.external_url {
        let trimmed = ext.trim();
        if !trimmed.is_empty() {
            if let Err(e) = crate::gemini_web::validate_loopback_base_url(trimmed) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    }
    if let Some(p) = req.port {
        if p < 1024 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "监听端口必须位于 1024-65535 之间" })),
            )
                .into_response();
        }
    }
    if let Some(ref dt) = req.default_thinking_level {
        let trimmed = dt.trim();
        if !trimmed.is_empty() && !crate::gemini_web::VALID_THINKING_LEVELS.contains(&trimmed) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": format!(
                        "不支持的思考强度 '{}'，可选: {}",
                        trimmed,
                        crate::gemini_web::VALID_THINKING_LEVELS.join(", ")
                    )
                })),
            )
                .into_response();
        }
    }
    if let Some(ref cdp) = req.cdp_address {
        let trimmed = cdp.trim();
        if !trimmed.is_empty() {
            if let Err(e) = crate::gemini_web::validate_loopback_host_port(trimmed) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    }
    let updated_cfg = {
        let mut cfg = state.config.write().await;
        if let Some(bp) = req.bin_path {
            cfg.gemini_web.bin_path = bp.trim().to_string();
        }
        if let Some(ad) = req.auth_dir {
            cfg.gemini_web.auth_dir = ad.trim().to_string();
        }
        if let Some(p) = req.port {
            cfg.gemini_web.port = p;
        }
        if let Some(ext) = req.external_url {
            cfg.gemini_web.external_url = ext.trim().to_string();
        }
        if let Some(dm) = req.default_model {
            cfg.gemini_web.default_model = dm.trim().to_string();
        }
        if let Some(dt) = req.default_thinking_level {
            cfg.gemini_web.default_thinking_level = dt.trim().to_string();
        }
        if req.clear_context_limit {
            cfg.gemini_web.context_limit = None;
        } else if let Some(cl) = req.context_limit {
            cfg.gemini_web.context_limit = if cl > 0 { Some(cl) } else { None };
        }
        if let Some(cs) = req.continue_session {
            cfg.gemini_web.continue_session = cs;
        }
        if let Some(a) = req.auto_start {
            cfg.gemini_web.auto_start = a;
        }
        if let Some(cdp) = req.cdp_address {
            cfg.gemini_web.cdp_address = cdp.trim().to_string();
        }
        if let Some(ts) = req.timeout_secs {
            cfg.gemini_web.timeout_secs = ts.clamp(15, 600);
        }
        cfg.gemini_web.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(
        state
            .gemini_web
            .status(&updated_cfg, &state.config_path)
            .await,
    )
    .into_response()
}

pub(super) async fn gemini_web_install_api(State(state): State<Arc<AppState>>) -> Response {
    match crate::gemini_web::install_latest_binary(&state).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_start_api(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    match state.gemini_web.start(&cfg, &state.config_path).await {
        Ok(pid) => Json(json!({ "ok": true, "pid": pid })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_stop_api(State(state): State<Arc<AppState>>) -> Response {
    let stopped = state.gemini_web.stop().await;
    Json(json!({ "ok": true, "stopped": stopped })).into_response()
}

pub(super) async fn gemini_web_models_api(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    match state.gemini_web.fetch_catalog(&cfg).await {
        Ok(cat) => Json(cat).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn gemini_web_doctor_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.gemini_web.clone();
    Json(state.gemini_web.doctor(&cfg).await)
}

#[derive(Deserialize)]
pub(super) struct GeminiWebKeepaliveReq {
    #[serde(default)]
    force: bool,
}

pub(super) async fn gemini_web_keepalive_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<GeminiWebKeepaliveReq>>,
) -> Response {
    let force = body.map(|b| b.0.force).unwrap_or(false);
    let cfg = state.config.read().await.gemini_web.clone();
    match state
        .gemini_web
        .keepalive(&cfg, &state.config_path, force)
        .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct GeminiWebChatReq {
    prompt: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    #[serde(default)]
    max_tokens: Option<u64>,
    #[serde(default)]
    temperature: Option<f64>,
}

pub(super) async fn gemini_web_chat_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GeminiWebChatReq>,
) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    match state
        .gemini_web
        .chat(
            &cfg,
            req.model.as_deref(),
            &req.prompt,
            req.system_prompt.as_deref(),
            req.reasoning_effort.as_deref(),
            req.max_tokens,
            req.temperature,
        )
        .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

fn is_valid_bridge_account_id(id: &str) -> bool {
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
