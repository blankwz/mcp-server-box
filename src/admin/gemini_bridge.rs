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

async fn build_gemini_web_status_json(state: &Arc<AppState>) -> Value {
    let (cfg, listen_port) = {
        let c = state.config.read().await;
        let port = c
            .server
            .bind
            .rsplit_once(':')
            .map(|(_, p)| p.to_string())
            .unwrap_or_else(|| "8787".to_string());
        (c.gemini_web.clone(), port)
    };
    let ext_token = crate::gemini_web_ext::ensure_extension_token(state).await;
    let ext_status = state.gemini_web_ext.status().await;
    let mut base = serde_json::to_value(state.gemini_web.status(&cfg, &state.config_path).await)
        .unwrap_or_else(|_| json!({}));
    let backend_mode = if cfg.is_extension_mode() {
        "extension"
    } else {
        "sidecar"
    };
    if let Some(obj) = base.as_object_mut() {
        obj.insert("backend_mode".to_string(), json!(backend_mode));
        obj.insert(
            "extension_connected".to_string(),
            json!(ext_status.connected),
        );
        obj.insert("extension_tabs".to_string(), json!(ext_status.tabs));
        obj.insert("extension_token".to_string(), json!(ext_token));
        obj.insert(
            "extension_ws_url".to_string(),
            json!(format!(
                "ws://127.0.0.1:{}{}",
                listen_port,
                crate::gemini_web_ext::EXTENSION_WS_PATH
            )),
        );
        if backend_mode == "extension" {
            let cat = state.gemini_web_ext.catalog().await;
            obj.insert("mode".to_string(), json!("extension"));
            obj.insert("running".to_string(), json!(ext_status.connected));
            obj.insert("reachable".to_string(), json!(!ext_status.tabs.is_empty()));
            obj.insert("total_models".to_string(), json!(cat.models.len()));
            obj.insert("available_models".to_string(), json!(cat.models.len()));
            obj.insert("unavailable_models".to_string(), json!(0));
            if ext_status.connected && !ext_status.tabs.is_empty() {
                obj.insert("last_error".to_string(), Value::Null);
            } else if ext_status.connected {
                obj.insert(
                    "last_error".to_string(),
                    json!(
                        "Chrome 扩展已连接，但尚未检测到已打开的 https://gemini.google.com 标签页"
                    ),
                );
            } else {
                obj.insert(
                    "last_error".to_string(),
                    json!("等待 Chrome 扩展连接到本机 WebSocket（请在浏览器加载 extensions/gemini-web-bridge 并填入配对 Token）"),
                );
            }
        }
    }
    base
}

pub(super) async fn gemini_web_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(build_gemini_web_status_json(&state).await)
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
    #[serde(default)]
    backend_mode: Option<String>,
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
    if let Some(ref bm) = req.backend_mode {
        let trimmed = bm.trim();
        if !matches!(trimmed, "sidecar" | "extension") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "backend_mode 仅支持 'sidecar' 或 'extension'" })),
            )
                .into_response();
        }
    }
    {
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
        if let Some(bm) = req.backend_mode {
            cfg.gemini_web.backend_mode = bm.trim().to_string();
        }
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(build_gemini_web_status_json(&state).await).into_response()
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
    if cfg.is_extension_mode() {
        return Json(state.gemini_web_ext.catalog().await).into_response();
    }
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
    if cfg.is_extension_mode() {
        let ext = state.gemini_web_ext.status().await;
        let cat = state.gemini_web_ext.catalog().await;
        return Json(json!({
            "ok": ext.connected && !ext.tabs.is_empty(),
            "drift_detected": false,
            "live_models": cat.models.len(),
            "unavailable_models": 0,
            "models": cat.models,
            "error": if !ext.connected {
                Some("Chrome 扩展未连接")
            } else if ext.tabs.is_empty() {
                Some("未发现已打开的 gemini.google.com 标签页")
            } else {
                None
            },
        }));
    }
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
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    new_chat: Option<bool>,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    async_mode: bool,
}

pub(super) async fn gemini_web_chat_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GeminiWebChatReq>,
) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    if cfg.is_extension_mode() {
        let new_chat = req.new_chat.unwrap_or(!cfg.continue_session);
        if req.async_mode {
            return match state
                .gemini_web_ext
                .chat_fire_and_forget(
                    &req.prompt,
                    req.system_prompt.as_deref(),
                    req.model.as_deref(),
                    new_chat,
                )
                .await
            {
                Ok(res) => Json(json!({
                    "ok": true,
                    "queued_async": true,
                    "model": res.model,
                    "finish_reason": "queued",
                    "content": res.content,
                }))
                .into_response(),
                Err(e) => (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response(),
            };
        }
        if req.stream {
            return state
                .gemini_web_ext
                .stream_openai_sse_response(
                    &req.prompt,
                    req.system_prompt.as_deref(),
                    req.model.as_deref(),
                    new_chat,
                    cfg.timeout_secs,
                )
                .await;
        }
        return match state
            .gemini_web_ext
            .chat(
                &req.prompt,
                req.system_prompt.as_deref(),
                req.model.as_deref(),
                new_chat,
                cfg.timeout_secs,
            )
            .await
        {
            Ok(res) => Json(res).into_response(),
            Err(e) => (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        };
    }
    if let Some(ref acc) = req.account_id {
        let trimmed = acc.trim();
        if !trimmed.is_empty() && !is_valid_bridge_account_id(trimmed) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "无效的 account_id" })),
            )
                .into_response();
        }
    }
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
            req.account_id.as_deref(),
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

pub(super) async fn gemini_web_extension_rotate_token_api(
    State(state): State<Arc<AppState>>,
) -> Response {
    match crate::gemini_web_ext::rotate_extension_token(&state).await {
        Ok(token) => Json(json!({ "ok": true, "extension_token": token })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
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

pub(super) async fn gemini_web_ext_tab_stop_api(
    State(state): State<Arc<AppState>>,
    Path(tab_id): Path<i64>,
) -> Response {
    match state.gemini_web_ext.tab_action(tab_id, "stop").await {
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
) -> Response {
    match state.gemini_web_ext.tab_action(tab_id, "new_chat").await {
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
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data(tab_id, "list_models", None)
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
        .tab_action_data(tab_id, "switch_model", Some(target))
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
        .tab_action_data(tab_id, "navigate", Some(target))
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
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data(tab_id, "list_sessions", None)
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
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data(tab_id, "read_messages", None)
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
        .tab_action_data(tab_id, "open_session", Some(target))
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
) -> Response {
    match state
        .gemini_web_ext
        .tab_action_data(tab_id, "reload", None)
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
