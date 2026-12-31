use super::*;

// ============================================================================
// Magpie-compatible Plugin System HTTP Handlers
// ============================================================================

pub(super) async fn list_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let plugins = state.plugins.list_plugins().await;
    let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
    Json(json!({
        "plugins": plugins,
        "mirrors_cn": mirrors_cn,
        "npm_registry": npm_registry,
    }))
}

#[derive(Deserialize)]
pub(super) struct AddPluginReq {
    spec: String,
    #[serde(default)]
    options: Option<serde_json::Value>,
}

pub(super) async fn add_plugin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AddPluginReq>,
) -> impl IntoResponse {
    match state.plugins.add_plugin(&req.spec, req.options).await {
        Ok(plugin) => Json(json!({ "added": true, "plugin": plugin })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn reload_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.plugins.reload().await;
    let plugins = state.plugins.list_plugins().await;
    let ext_tools = state.plugins.list_external_tools().await;
    Json(json!({
        "reloaded": true,
        "plugin_count": plugins.len(),
        "external_tool_count": ext_tools.len(),
        "plugins": plugins,
    }))
}

#[derive(Deserialize)]
pub(super) struct ReorderPluginsReq {
    order: Vec<String>,
}

pub(super) async fn reorder_plugins_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ReorderPluginsReq>,
) -> impl IntoResponse {
    match state.plugins.reorder_plugins(&req.order).await {
        Ok(plugins) => Json(json!({ "reordered": true, "plugins": plugins })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn scan_local_magpie_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.plugins.scan_local_magpie_plugins())
}

#[derive(Deserialize)]
pub(super) struct PluginSettingsReq {
    #[serde(default)]
    mirrors_cn: Option<bool>,
    #[serde(default)]
    npm_registry: Option<String>,
}

pub(super) async fn update_plugins_settings_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginSettingsReq>,
) -> impl IntoResponse {
    match state
        .plugins
        .update_settings(req.mirrors_cn, req.npm_registry)
        .await
    {
        Ok(()) => {
            let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
            Json(json!({
                "saved": true,
                "mirrors_cn": mirrors_cn,
                "npm_registry": npm_registry,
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

pub(super) async fn discover_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (items, source) = state.plugins.discover_catalog().await;
    let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
    Json(json!({
        "items": items,
        "source": source,
        "mirrors_cn": mirrors_cn,
        "npm_registry": npm_registry,
    }))
}

#[derive(Deserialize)]
pub(super) struct PluginDetailQuery {
    spec: String,
}

pub(super) async fn plugin_detail_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PluginDetailQuery>,
) -> impl IntoResponse {
    let detail = state.plugins.fetch_plugin_detail(&q.spec).await;
    Json(detail)
}

#[derive(Deserialize)]
pub(super) struct CallPluginToolReq {
    #[serde(default)]
    args: serde_json::Value,
}

pub(super) async fn call_plugin_tool_api(
    State(state): State<Arc<AppState>>,
    Path((id, tool_name)): Path<(String, String)>,
    Json(req): Json<CallPluginToolReq>,
) -> impl IntoResponse {
    match state
        .plugins
        .call_plugin_tool_by_id(&id, &tool_name, &req.args)
        .await
    {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct TogglePluginReq {
    enabled: bool,
}

pub(super) async fn toggle_plugin_enabled_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<TogglePluginReq>,
) -> impl IntoResponse {
    match state.plugins.set_enabled(&id, req.enabled).await {
        Ok(plugin) => {
            // Side-effect lifecycle hooks for built-in plugins
            if plugin.spec == crate::plugins::BUILTIN_TUNNEL && !plugin.enabled {
                state.tunnel.shutdown().await;
            }
            if plugin.spec == crate::plugins::BUILTIN_RUSTXNG && !plugin.enabled {
                state.rustxng.shutdown().await;
            }
            if plugin.spec == crate::plugins::BUILTIN_QUICK_PHRASES {
                crate::tray::reload_quick_phrase_hotkey();
            }
            if plugin.spec == crate::plugins::BUILTIN_MAGPIE_GATEWAY {
                let prev_enabled = {
                    let mut cfg = state.config.write().await;
                    let prev = cfg.magpie.enabled;
                    cfg.magpie.enabled = plugin.enabled;
                    prev
                };
                if let Err(e) = state.persist_config().await {
                    {
                        let mut cfg = state.config.write().await;
                        cfg.magpie.enabled = prev_enabled;
                    }
                    let _ = state.plugins.set_enabled(&id, prev_enabled).await;
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": format!("持久化 Magpie 开关失败: {}", e) })),
                    )
                        .into_response();
                }
                let mut cache = state.magpie_models_cache.lock().await;
                *cache = None;
            }
            Json(json!({ "saved": true, "plugin": plugin })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UpdatePluginOptionsReq {
    options: serde_json::Value,
}

pub(super) async fn update_plugin_options_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePluginOptionsReq>,
) -> impl IntoResponse {
    match state.plugins.set_plugin_options(&id, req.options).await {
        Ok(options) => Json(json!({ "saved": true, "options": options })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.get_plugin_auth_status(&id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct SetPluginAuthReq {
    api_key: String,
}

pub(super) async fn set_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<SetPluginAuthReq>,
) -> impl IntoResponse {
    match state.plugins.set_plugin_auth_key(&id, &req.api_key).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.delete_plugin_auth_key(&id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn remove_plugin_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.remove_plugin(&id).await {
        Ok(()) => Json(json!({ "removed": true, "id": id })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct PluginPageReadReq {
    plugin_id: String,
    name: String,
    #[serde(default)]
    params: serde_json::Value,
}

pub(super) async fn plugin_pages_read_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginPageReadReq>,
) -> impl IntoResponse {
    match crate::plugins::handle_plugin_page_read(&state, &req.plugin_id, &req.name, &req.params)
        .await
    {
        Ok(data) => Json(json!({ "result": data })).into_response(),
        Err(e) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct PluginPageOptionsReq {
    plugin_id: String,
    action: String, // "get" | "set"
    #[serde(default)]
    options: Option<serde_json::Value>,
}

pub(super) async fn plugin_pages_options_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginPageOptionsReq>,
) -> impl IntoResponse {
    match req.action.as_str() {
        "get" => match state.plugins.get_plugin_options(&req.plugin_id).await {
            Ok(opts) => Json(json!({ "options": opts })).into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        },
        "set" => {
            let opts = req.options.unwrap_or_else(|| json!({}));
            match state
                .plugins
                .set_plugin_options_rate_limited(&req.plugin_id, opts)
                .await
            {
                Ok(saved) => Json(json!({ "options": saved })).into_response(),
                Err(e) => {
                    let msg = e.to_string();
                    let code = if msg.starts_with("RATE_LIMITED:") {
                        StatusCode::TOO_MANY_REQUESTS
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    (code, Json(json!({ "error": msg }))).into_response()
                }
            }
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid action (expected get or set)" })),
        )
            .into_response(),
    }
}

pub(super) async fn plugin_route_gate_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let required: Option<(&str, &str)> = if path.starts_with("/api/admin/chat") {
        Some((crate::plugins::BUILTIN_AI_CHAT, "AI 聊天"))
    } else if path.starts_with("/api/admin/sessions") || path.starts_with("/api/admin/usage") {
        Some((crate::plugins::BUILTIN_SESSIONS_USAGE, "会话与用量"))
    } else if path.starts_with("/api/admin/magpie") {
        Some((crate::plugins::BUILTIN_MAGPIE_GATEWAY, "Magpie 网关"))
    } else if path.starts_with("/api/admin/quick-phrases") {
        Some((crate::plugins::BUILTIN_QUICK_PHRASES, "常用短语"))
    } else if path.starts_with("/api/admin/tunnel") {
        Some((crate::plugins::BUILTIN_TUNNEL, "内网穿透"))
    } else if path.starts_with("/api/admin/ops-toolbox")
        && !crate::plugins::is_plugin_visible(crate::plugins::BUILTIN_OPS_TOOLBOX)
    {
        Some((crate::plugins::BUILTIN_OPS_TOOLBOX, "运维工具箱"))
    } else if path.starts_with("/api/admin/channels")
        && !crate::plugins::is_plugin_visible(crate::plugins::BUILTIN_CHANNELS)
    {
        Some((crate::plugins::BUILTIN_CHANNELS, "渠道"))
    } else {
        None
    };

    if let Some((spec, label)) = required {
        if !crate::plugins::is_plugin_visible(spec) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("PLUGIN_DEV_ONLY: 插件「{}」当前仅在 dev 模式下可用。", label),
                    "plugin_spec": spec,
                })),
            )
                .into_response();
        }
        if !state.plugins.is_enabled(spec).await {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("PLUGIN_DISABLED: 插件「{}」已停用，请在插件中心开启后再使用。", label),
                    "plugin_spec": spec,
                })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

pub(super) async fn serve_plugin_panel_bridge_js(
    State(state): State<Arc<AppState>>,
    Path((token, _idx)): Path<(String, usize)>,
) -> impl IntoResponse {
    serve_plugin_bridge_js(State(state), Path(token)).await
}

pub(super) async fn serve_plugin_panel_asset(
    State(state): State<Arc<AppState>>,
    Path((token, idx, rel_path)): Path<(String, usize, String)>,
) -> impl IntoResponse {
    let Some(plugin) = state.plugins.get_by_page_token(&token).await else {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    };
    match crate::plugins::resolve_plugin_panel_file(&plugin, idx, &rel_path) {
        Ok((file_path, mime)) => match tokio::fs::read(&file_path).await {
            Ok(bytes) => {
                let csp = format!(
                    "sandbox allow-scripts; default-src 'none'; script-src 'self' /_magpie/plugin/{t}/; style-src 'self' 'unsafe-inline' /_magpie/plugin/{t}/; img-src 'self' data: /_magpie/plugin/{t}/; font-src 'self' data: /_magpie/plugin/{t}/; connect-src 'none'; frame-ancestors 'self';",
                    t = token
                );
                let mut resp = (StatusCode::OK, bytes).into_response();
                if let Ok(v) = http::HeaderValue::from_str(&mime) {
                    resp.headers_mut().insert(http::header::CONTENT_TYPE, v);
                }
                if let Ok(v) = http::HeaderValue::from_str(&csp) {
                    resp.headers_mut()
                        .insert(http::header::CONTENT_SECURITY_POLICY, v);
                }
                resp.headers_mut().insert(
                    http::header::CACHE_CONTROL,
                    http::HeaderValue::from_static("no-store"),
                );
                resp
            }
            Err(_) => (StatusCode::NOT_FOUND, "panel asset read failed").into_response(),
        },
        Err(e) => (StatusCode::FORBIDDEN, e.to_string()).into_response(),
    }
}

pub(super) async fn serve_plugin_bridge_js(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    if state.plugins.get_by_page_token(&token).await.is_none() {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    }
    let body = crate::plugins::bridge_js_source(&token);
    (
        StatusCode::OK,
        [
            (
                http::header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (http::header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

pub(super) async fn serve_plugin_page_asset(
    State(state): State<Arc<AppState>>,
    Path((token, rel_path)): Path<(String, String)>,
) -> impl IntoResponse {
    let Some(plugin) = state.plugins.get_by_page_token(&token).await else {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    };
    match crate::plugins::resolve_plugin_page_file(&plugin, &rel_path) {
        Ok((file_path, mime)) => match tokio::fs::read(&file_path).await {
            Ok(bytes) => {
                let csp = format!(
                    "sandbox allow-scripts; default-src 'none'; script-src 'self' /_magpie/plugin/{t}/; style-src 'self' 'unsafe-inline' /_magpie/plugin/{t}/; img-src 'self' data: /_magpie/plugin/{t}/; font-src 'self' data: /_magpie/plugin/{t}/; connect-src 'none'; frame-ancestors 'self';",
                    t = token
                );
                let mut resp = (StatusCode::OK, bytes).into_response();
                if let Ok(v) = http::HeaderValue::from_str(&mime) {
                    resp.headers_mut().insert(http::header::CONTENT_TYPE, v);
                }
                if let Ok(v) = http::HeaderValue::from_str(&csp) {
                    resp.headers_mut()
                        .insert(http::header::CONTENT_SECURITY_POLICY, v);
                }
                resp.headers_mut().insert(
                    http::header::CACHE_CONTROL,
                    http::HeaderValue::from_static("no-store"),
                );
                resp
            }
            Err(_) => (StatusCode::NOT_FOUND, "asset read failed").into_response(),
        },
        Err(e) => (StatusCode::FORBIDDEN, e.to_string()).into_response(),
    }
}
