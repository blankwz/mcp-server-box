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
    let res = crate::gemini_api::install_latest_binary_with_logs(&state).await;
    if res.ok {
        Json(res).into_response()
    } else {
        (StatusCode::BAD_GATEWAY, Json(res)).into_response()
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
    let to_api_key = crate::gemini_web_to_api::ensure_to_api_key(state).await;
    let ext_status = state.gemini_web_ext.status().await;
    let sidecar_status = state.gemini_web.status(&cfg, &state.config_path).await;
    let sidecar_running = sidecar_status.running;
    let sidecar_reachable = sidecar_status.reachable;
    let sidecar_total_models = sidecar_status.total_models;
    let sidecar_available_models = sidecar_status.available_models;
    let sidecar_last_error = sidecar_status.last_error.clone();
    let mut base = serde_json::to_value(sidecar_status).unwrap_or_else(|_| json!({}));
    let backend_mode = if cfg.is_extension_mode() {
        "extension"
    } else {
        "sidecar"
    };
    if let Some(obj) = base.as_object_mut() {
        obj.insert("backend_mode".to_string(), json!(backend_mode));
        obj.insert("listen_port".to_string(), json!(listen_port));
        obj.insert(
            "extension_connected".to_string(),
            json!(ext_status.connected),
        );
        obj.insert(
            "extension_tab_count".to_string(),
            json!(ext_status.tabs.len()),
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
        obj.insert("sidecar_running".to_string(), json!(sidecar_running));
        obj.insert("sidecar_reachable".to_string(), json!(sidecar_reachable));
        obj.insert(
            "sidecar_total_models".to_string(),
            json!(sidecar_total_models),
        );
        obj.insert(
            "sidecar_available_models".to_string(),
            json!(sidecar_available_models),
        );
        obj.insert("sidecar_last_error".to_string(), json!(sidecar_last_error));
        obj.insert("to_api_enabled".to_string(), json!(cfg.to_api_enabled));
        obj.insert("to_api_key".to_string(), json!(to_api_key));
        obj.insert(
            "to_api_allow_loopback_no_auth".to_string(),
            json!(cfg.to_api_allow_loopback_no_auth),
        );
        obj.insert(
            "to_api_session_mode".to_string(),
            json!(cfg.to_api_session_mode),
        );
        obj.insert(
            "to_api_endpoints".to_string(),
            json!({
                "unified": "/v1/gemini-web",
                "chrome": "/v1/bridge/chrome",
                "sidecar": "/v1/bridge/sidecar",
            }),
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
    #[serde(default)]
    to_api_enabled: Option<bool>,
    #[serde(default)]
    to_api_allow_loopback_no_auth: Option<bool>,
    #[serde(default)]
    to_api_session_mode: Option<String>,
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
    if let Some(ref sm) = req.to_api_session_mode {
        let trimmed = sm.trim();
        if !matches!(trimmed, "stateless" | "sticky" | "inherit") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "to_api_session_mode 仅支持 'stateless'、'sticky' 或 'inherit'" })),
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
        if let Some(en) = req.to_api_enabled {
            cfg.gemini_web.to_api_enabled = en;
        }
        if let Some(no_auth) = req.to_api_allow_loopback_no_auth {
            cfg.gemini_web.to_api_allow_loopback_no_auth = no_auth;
        }
        if let Some(sm) = req.to_api_session_mode {
            cfg.gemini_web.to_api_session_mode = sm.trim().to_string();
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

#[derive(Deserialize, Default)]
pub(super) struct BridgeEngineQuery {
    #[serde(default)]
    engine: Option<String>,
}

pub(super) async fn gemini_web_models_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BridgeEngineQuery>,
) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    let mode = q.engine.as_deref().map(str::trim).unwrap_or("");
    let use_chrome = match mode {
        "chrome" | "extension" => true,
        "sidecar" => false,
        _ => cfg.is_extension_mode(),
    };
    if use_chrome {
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

pub(super) async fn gemini_web_doctor_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BridgeEngineQuery>,
) -> impl IntoResponse {
    let cfg = state.config.read().await.gemini_web.clone();
    let mode = q.engine.as_deref().map(str::trim).unwrap_or("");
    let use_chrome = match mode {
        "chrome" | "extension" => true,
        "sidecar" => false,
        _ => cfg.is_extension_mode(),
    };
    if use_chrome {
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
    #[serde(default)]
    attachments: Vec<crate::gemini_web_ext::ExtChatAttachment>,
}

pub(super) async fn gemini_web_chat_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GeminiWebChatReq>,
) -> Response {
    let cfg = state.config.read().await.gemini_web.clone();
    if cfg.is_extension_mode() {
        if req.attachments.len() > 4 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "单次最多附带 4 个附件" })),
            )
                .into_response();
        }
        if req
            .attachments
            .iter()
            .any(|a| a.data_base64.len() > 7_500_000)
        {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "单个附件体积不能超过 5MB" })),
            )
                .into_response();
        }
        let new_chat = req.new_chat.unwrap_or(!cfg.continue_session);
        if req.async_mode {
            return match state
                .gemini_web_ext
                .chat_fire_and_forget_with_attachments(
                    &req.prompt,
                    req.system_prompt.as_deref(),
                    req.model.as_deref(),
                    new_chat,
                    &req.attachments,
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
                .stream_openai_sse_response_with_attachments(
                    &req.prompt,
                    req.system_prompt.as_deref(),
                    req.model.as_deref(),
                    new_chat,
                    cfg.timeout_secs,
                    &req.attachments,
                )
                .await;
        }
        return match state
            .gemini_web_ext
            .chat_with_attachments(
                &req.prompt,
                req.system_prompt.as_deref(),
                req.model.as_deref(),
                new_chat,
                cfg.timeout_secs,
                &req.attachments,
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

pub(super) async fn gemini_web_to_api_rotate_key_api(
    State(state): State<Arc<AppState>>,
) -> Response {
    match crate::gemini_web_to_api::rotate_to_api_key(&state).await {
        Ok(key) => Json(json!({ "ok": true, "to_api_key": key })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct ToApiTestReq {
    #[serde(default)]
    engine: Option<String>,
}

pub(super) async fn gemini_web_to_api_test_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<ToApiTestReq>>,
) -> Response {
    let raw = body
        .and_then(|b| b.0.engine)
        .unwrap_or_else(|| "unified".to_string());
    let (engine_label, engine) = match raw.trim().to_ascii_lowercase().as_str() {
        "chrome" | "extension" => ("chrome", crate::gemini_web_to_api::ToApiEngine::Chrome),
        "sidecar" => ("sidecar", crate::gemini_web_to_api::ToApiEngine::Sidecar),
        _ => ("unified", crate::gemini_web_to_api::ToApiEngine::Unified),
    };
    let started = std::time::Instant::now();
    match crate::gemini_web_to_api::collect_models_for_engine(&state, engine).await {
        Ok(models) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let sample_ids: Vec<String> = models
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .take(8)
                .collect();
            let ok = !models.is_empty();
            Json(json!({
                "ok": ok,
                "engine": engine_label,
                "model_count": models.len(),
                "sample_models": sample_ids,
                "latency_ms": latency_ms,
                "error": if ok {
                    Value::Null
                } else if engine_label == "chrome" {
                    json!("Chrome 扩展暂无在线标签页，请打开已登录的 Gemini/Web AI 标签页")
                } else {
                    json!("未检测到可用模型")
                }
            }))
            .into_response()
        }
        Err(msg) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            Json(json!({
                "ok": false,
                "engine": engine_label,
                "model_count": 0,
                "sample_models": [],
                "latency_ms": latency_ms,
                "error": msg,
            }))
            .into_response()
        }
    }
}
