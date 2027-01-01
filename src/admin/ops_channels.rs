use super::*;

// ---------------------------------------------------------------------------
// Built-in RustXNG Metasearch & Grounding Plugin Admin API (`/api/admin/rustxng/*`)
// ---------------------------------------------------------------------------

pub(super) async fn get_rustxng_status_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let cfg = state.config.read().await.rustxng.clone();
    let cfg_dir = state
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    let snapshot = state.rustxng.status(&cfg, &cfg_dir).await;
    let enabled = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_RUSTXNG)
        .await;
    Json(json!({
        "plugin_enabled": enabled,
        "config": cfg,
        "status": snapshot,
    }))
}

pub(super) async fn update_rustxng_config_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<crate::config::RustXngConfig>,
) -> impl IntoResponse {
    req.profile =
        crate::rustxng::RustXngSidecarManager::normalize_profile(&req.profile).to_string();
    req.bin_path = req.bin_path.trim().to_string();
    req.external_url = req.external_url.trim().trim_end_matches('/').to_string();
    req.config_path = req.config_path.trim().to_string();
    if req.port == 0 {
        req.port = 29483;
    }
    req.max_results = req.max_results.clamp(1, 10);
    req.max_page_chars = req.max_page_chars.clamp(500, 20_000);

    if !req.external_url.is_empty() {
        if let Err(e) = crate::security::validate_outbound_url(&req.external_url, true) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("外部 URL 不合法: {}", e) })),
            )
                .into_response();
        }
        // Switching to external mode: cleanly stop any previously managed local sidecar to avoid orphan processes
        let _ = state.rustxng.stop().await;
    }

    {
        let mut cfg = state.config.write().await;
        cfg.rustxng = req.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "config": req })).into_response()
}

pub(super) async fn start_rustxng_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.rustxng.clone();
    let cfg_dir = state
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    match state.rustxng.start(&cfg, &cfg_dir).await {
        Ok(pid) => {
            let snap = state.rustxng.status(&cfg, &cfg_dir).await;
            Json(json!({ "ok": true, "pid": pid, "status": snap })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn stop_rustxng_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let _ = state.rustxng.stop().await;
    let cfg = state.config.read().await.rustxng.clone();
    let cfg_dir = state
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    let snap = state.rustxng.status(&cfg, &cfg_dir).await;
    Json(json!({ "ok": true, "status": snap })).into_response()
}

#[derive(Deserialize)]
pub(super) struct TestRustXngSearchReq {
    query: String,
    max_results: Option<u64>,
}

pub(super) async fn test_rustxng_search_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TestRustXngSearchReq>,
) -> impl IntoResponse {
    let cfg = state.config.read().await.rustxng.clone();
    let mut args = rmcp::model::JsonObject::new();
    args.insert("query".to_string(), serde_json::Value::String(req.query));
    if let Some(mr) = req.max_results {
        args.insert(
            "max_results".to_string(),
            serde_json::Value::Number(mr.into()),
        );
    }
    match state
        .rustxng
        .execute_search(&cfg, "__admin_test__", &args)
        .await
    {
        Ok(text) => {
            let parsed: serde_json::Value =
                serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
            Json(json!({ "ok": true, "result": parsed })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Built-in Ops Toolbox Plugin Admin API (`/api/admin/ops/*`)
// ---------------------------------------------------------------------------

pub(super) async fn get_ops_overview_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let enabled = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_OPS_TOOLBOX)
        .await;
    let magpie_enabled = state.is_magpie_enabled().await;
    let (tasks, smtp, webhook_url, magpie_default_model) = {
        let cfg = state.config.read().await;
        (
            cfg.ops_toolbox.tasks.clone(),
            cfg.ops_toolbox.smtp.clone(),
            cfg.ops_toolbox.webhook_url.clone(),
            cfg.magpie.default_model.clone(),
        )
    };
    let reports = state
        .db
        .run(|db| db.list_ops_reports(None, 50))
        .await
        .unwrap_or_default();
    let has_password = !smtp.password.trim().is_empty();
    let smtp_view = json!({
        "enabled": smtp.enabled,
        "host": smtp.host,
        "port": smtp.port,
        "username": smtp.username,
        "password": "",
        "has_password": has_password,
        "from_email": smtp.from_email,
        "default_to": smtp.default_to,
        "use_starttls": smtp.use_starttls,
    });
    Json(json!({
        "plugin_enabled": enabled,
        "magpie_enabled": magpie_enabled,
        "magpie_default_model": magpie_default_model,
        "tasks": tasks,
        "smtp": smtp_view,
        "webhook_url": webhook_url,
        "reports": reports,
    }))
}

#[derive(Deserialize)]
pub(super) struct UpsertOpsTaskReq {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_ops_true")]
    enabled: bool,
    #[serde(default)]
    kind: crate::config::OpsTaskKind,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    script_lang: String,
    #[serde(default)]
    generated_script: String,
    #[serde(default)]
    schedule_kind: crate::config::OpsScheduleKind,
    #[serde(default)]
    schedule_time: String,
    #[serde(default)]
    interval_minutes: u32,
    #[serde(default)]
    notify_email: String,
    #[serde(default)]
    notify_webhook: bool,
}

pub(super) fn default_ops_true() -> bool {
    true
}

pub(super) async fn create_ops_task_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertOpsTaskReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "任务名称不能为空" })),
        )
            .into_response();
    }
    let id = format!("ops_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let task = crate::config::OpsTaskConfig {
        id: id.clone(),
        name: req.name.trim().to_string(),
        description: req.description.trim().to_string(),
        enabled: req.enabled,
        kind: req.kind,
        scope: req.scope.trim().to_string(),
        prompt: req.prompt.trim().to_string(),
        model: req.model.trim().to_string(),
        script_lang: if req.script_lang.trim().is_empty() {
            if cfg!(target_os = "windows") {
                "powershell".to_string()
            } else {
                "bash".to_string()
            }
        } else {
            req.script_lang.trim().to_ascii_lowercase()
        },
        generated_script: req.generated_script,
        script_approved: false,
        approved_at: None,
        schedule_kind: req.schedule_kind,
        schedule_time: if req.schedule_time.trim().is_empty() {
            "03:00".to_string()
        } else {
            req.schedule_time.trim().to_string()
        },
        interval_minutes: if req.interval_minutes == 0 {
            60
        } else {
            req.interval_minutes.clamp(5, 10_080)
        },
        notify_email: req.notify_email.trim().to_string(),
        notify_webhook: req.notify_webhook,
        last_run_at: None,
        last_status: "never".to_string(),
    };
    {
        let mut cfg = state.config.write().await;
        cfg.ops_toolbox.tasks.push(task.clone());
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "task": task })).into_response()
}

pub(super) async fn update_ops_task_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpsertOpsTaskReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let Some(t) = cfg.ops_toolbox.tasks.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("任务 '{}' 不存在", id) })),
            )
                .into_response();
        };
        t.name = req.name.trim().to_string();
        t.description = req.description.trim().to_string();
        t.enabled = req.enabled;
        t.kind = req.kind;
        t.scope = req.scope.trim().to_string();
        t.prompt = req.prompt.trim().to_string();
        t.model = req.model.trim().to_string();
        if !req.script_lang.trim().is_empty() {
            t.script_lang = req.script_lang.trim().to_ascii_lowercase();
        }
        // Any script edit invalidates previous approval until re-approved by human
        if t.generated_script != req.generated_script {
            t.generated_script = req.generated_script;
            t.script_approved = false;
            t.approved_at = None;
        }
        t.schedule_kind = req.schedule_kind;
        if !req.schedule_time.trim().is_empty() {
            t.schedule_time = req.schedule_time.trim().to_string();
        }
        if req.interval_minutes > 0 {
            t.interval_minutes = req.interval_minutes.clamp(5, 10_080);
        }
        t.notify_email = req.notify_email.trim().to_string();
        t.notify_webhook = req.notify_webhook;
        t.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "task": updated })).into_response()
}

pub(super) async fn delete_ops_task_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let removed = {
        let mut cfg = state.config.write().await;
        let before = cfg.ops_toolbox.tasks.len();
        cfg.ops_toolbox.tasks.retain(|t| t.id != id);
        cfg.ops_toolbox.tasks.len() != before
    };
    if !removed {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("任务 '{}' 不存在", id) })),
        )
            .into_response();
    }
    let _ = state.persist_config().await;
    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn generate_ops_script_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let task_opt = {
        let cfg = state.config.read().await;
        cfg.ops_toolbox.tasks.iter().find(|t| t.id == id).cloned()
    };
    let Some(task) = task_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("任务 '{}' 不存在", id) })),
        )
            .into_response();
    };
    match crate::ops_toolbox::generate_script_via_magpie(
        &state,
        &task.prompt,
        &task.scope,
        &task.script_lang,
        &task.model,
    )
    .await
    {
        Ok((script, used_model)) => {
            let updated = {
                let mut cfg = state.config.write().await;
                if let Some(t) = cfg.ops_toolbox.tasks.iter_mut().find(|t| t.id == id) {
                    t.generated_script = script.clone();
                    t.script_approved = false;
                    t.approved_at = None;
                    Some(t.clone())
                } else {
                    None
                }
            };
            let _ = state.persist_config().await;
            Json(json!({
                "ok": true,
                "model": used_model,
                "script": script,
                "task": updated,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ApproveOpsScriptReq {
    approved: bool,
}

pub(super) async fn approve_ops_script_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<ApproveOpsScriptReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let blocked = cfg.security.blocked_command_patterns.clone();
        let Some(t) = cfg.ops_toolbox.tasks.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("任务 '{}' 不存在", id) })),
            )
                .into_response();
        };
        if req.approved {
            if t.generated_script.trim().is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "脚本内容为空，无法批准" })),
                )
                    .into_response();
            }
            if let Err(e) = crate::security::check_dangerous_command(&t.generated_script, &blocked)
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("脚本命中安全拦截规则: {}", e) })),
                )
                    .into_response();
            }
            t.script_approved = true;
            t.approved_at = Some(chrono::Utc::now().to_rfc3339());
        } else {
            t.script_approved = false;
            t.approved_at = None;
        }
        t.clone()
    };
    let _ = state.persist_config().await;
    Json(json!({ "ok": true, "task": updated })).into_response()
}

pub(super) async fn run_ops_task_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match crate::ops_toolbox::run_ops_task(&state, &id, "manual").await {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ListOpsReportsQuery {
    task_id: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_ops_reports_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListOpsReportsQuery>,
) -> impl IntoResponse {
    let lim = q.limit.unwrap_or(50).clamp(1, 200);
    let task_id_opt = q.task_id;
    match state
        .db
        .run(move |db| db.list_ops_reports(task_id_opt.as_deref(), lim))
        .await
    {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_ops_report_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state.db.run(move |db| db.delete_ops_report(id)).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UpdateOpsNotifyReq {
    smtp: crate::config::OpsSmtpConfig,
    #[serde(default)]
    webhook_url: String,
}

pub(super) async fn update_ops_notify_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<UpdateOpsNotifyReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let existing_pass = cfg.ops_toolbox.smtp.password.clone();
        if req.smtp.password.trim().is_empty() {
            req.smtp.password = existing_pass;
        } else {
            req.smtp.password =
                crate::crypto::encrypt_secret(&state.config_path, req.smtp.password.trim());
        }
        req.smtp.host = req.smtp.host.trim().to_string();
        req.smtp.username = req.smtp.username.trim().to_string();
        req.smtp.from_email = req.smtp.from_email.trim().to_string();
        req.smtp.default_to = req.smtp.default_to.trim().to_string();
        cfg.ops_toolbox.smtp = req.smtp;
        cfg.ops_toolbox.webhook_url = req.webhook_url.trim().to_string();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct TestOpsNotifyReq {
    channel: String, // "email" | "webhook"
    to_email: Option<String>,
}

pub(super) async fn test_ops_notify_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TestOpsNotifyReq>,
) -> impl IntoResponse {
    let (smtp, webhook_url, fallback_wh) = {
        let cfg = state.config.read().await;
        (
            cfg.ops_toolbox.smtp.clone(),
            cfg.ops_toolbox.webhook_url.clone(),
            cfg.security.approval.webhook_url.clone(),
        )
    };
    let sample = crate::db::OpsReportRecord {
        id: 0,
        created_at: chrono::Utc::now().to_rfc3339(),
        task_id: "test".to_string(),
        task_name: "运维工具箱通知连通性测试".to_string(),
        task_kind: "prompt_analysis".to_string(),
        scope: "全局".to_string(),
        trigger_source: "manual".to_string(),
        status: "ok".to_string(),
        risk_level: "low".to_string(),
        summary: "测试消息发送成功，邮件/Webhook 通道工作正常。".to_string(),
        rows: vec![crate::db::OpsReportRow {
            category: "连通性测试".to_string(),
            target: "mcp-server-box".to_string(),
            severity: "low".to_string(),
            count: "1".to_string(),
            detail: "通知通道配置正确".to_string(),
            recommendation: "无需处置".to_string(),
        }],
        raw_output: String::new(),
        duration_ms: 1,
        notified_email: false,
        notified_webhook: false,
    };

    match req.channel.trim().to_ascii_lowercase().as_str() {
        "email" => {
            let to = req
                .to_email
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(smtp.default_to.trim());
            if to.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "请先填写收件人邮箱" })),
                )
                    .into_response();
            }
            let (html, plain) = crate::ops_toolbox::render_report_email(&sample);
            match crate::ops_toolbox::send_smtp_email(
                &state.config_path,
                &smtp,
                to,
                "[运维工具箱] 通知连通性测试",
                &html,
                &plain,
            )
            .await
            {
                Ok(()) => Json(json!({ "ok": true })).into_response(),
                Err(e) => (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response(),
            }
        }
        "webhook" => {
            let url = if !webhook_url.trim().is_empty() {
                webhook_url.trim()
            } else {
                fallback_wh.trim()
            };
            match crate::ops_toolbox::send_webhook_report(url, &sample).await {
                Ok(()) => Json(json!({ "ok": true })).into_response(),
                Err(e) => (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response(),
            }
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "channel must be 'email' or 'webhook'" })),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Built-in Channels Plugin Admin API (`/api/admin/channels/*`)
// ---------------------------------------------------------------------------

pub(super) fn mask_channel_for_ui(c: &crate::config::ChannelConfig) -> serde_json::Value {
    json!({
        "id": c.id,
        "name": c.name,
        "kind": c.kind,
        "enabled": c.enabled,
        "access_mode": c.access_mode,
        "allowed_senders": c.allowed_senders,
        "bot_token": "",
        "has_bot_token": !c.bot_token.trim().is_empty(),
        "app_id": c.app_id,
        "app_secret": "",
        "has_app_secret": !c.app_secret.trim().is_empty(),
        "webhook_url": c.webhook_url,
        "verify_token": c.verify_token,
        "default_target": c.default_target,
        "auto_reply": c.auto_reply,
        "model": c.model,
        "system_prompt": c.system_prompt,
        "poll_enabled": c.poll_enabled,
        "notify_events": c.notify_events,
        "auto_notify_ready": crate::channels::is_channel_auto_notify_ready(c),
        "last_status": c.last_status,
        "last_error": c.last_error,
        "last_activity_at": c.last_activity_at,
    })
}

pub(super) async fn get_channels_overview_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let plugin_enabled = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_CHANNELS)
        .await;
    let magpie_enabled = state.is_magpie_enabled().await;
    let (items, magpie_default_model, bind_addr, transfer_base) = {
        let cfg = state.config.read().await;
        (
            cfg.channels.items.clone(),
            cfg.magpie.default_model.clone(),
            cfg.server.bind.clone(),
            cfg.transfer.public_base_url.clone(),
        )
    };
    let public_origin = if !transfer_base.trim().is_empty() {
        transfer_base.trim().trim_end_matches('/').to_string()
    } else if let (_, Some(u), _) = state.tunnel.try_cached_tray_info() {
        u.trim_end_matches('/').to_string()
    } else {
        format!("http://{}", bind_addr)
    };
    let masked: Vec<serde_json::Value> = items.iter().map(mask_channel_for_ui).collect();
    let messages = state
        .db
        .run(|db| db.list_channel_messages(None, 80))
        .await
        .unwrap_or_default();
    let installed_plugins: Vec<_> = state
        .plugins
        .list_plugins()
        .await
        .into_iter()
        .filter(|p| !p.builtin)
        .collect();

    Json(json!({
        "plugin_enabled": plugin_enabled,
        "magpie_enabled": magpie_enabled,
        "magpie_default_model": magpie_default_model,
        "public_origin": public_origin,
        "items": masked,
        "messages": messages,
        "installed_plugins": installed_plugins,
    }))
}

#[derive(Deserialize)]
pub(super) struct UpsertChannelReq {
    name: String,
    #[serde(default)]
    kind: crate::config::ChannelKind,
    #[serde(default = "default_ch_true")]
    enabled: bool,
    #[serde(default)]
    access_mode: crate::config::ChannelAccessMode,
    #[serde(default)]
    allowed_senders: Vec<String>,
    #[serde(default)]
    bot_token: String,
    #[serde(default)]
    app_id: String,
    #[serde(default)]
    app_secret: String,
    #[serde(default)]
    webhook_url: String,
    #[serde(default)]
    verify_token: String,
    #[serde(default)]
    default_target: String,
    #[serde(default = "default_ch_true")]
    auto_reply: bool,
    #[serde(default)]
    model: String,
    #[serde(default)]
    system_prompt: String,
    #[serde(default)]
    poll_enabled: bool,
    #[serde(default)]
    notify_events: Vec<String>,
}

pub(super) fn default_ch_true() -> bool {
    true
}

pub(super) async fn create_channel_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertChannelReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "渠道名称不能为空" })),
        )
            .into_response();
    }
    let id = format!("ch_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let bot_token = if req.bot_token.trim().is_empty() {
        String::new()
    } else {
        crate::crypto::encrypt_secret(&state.config_path, req.bot_token.trim())
    };
    let app_secret = if req.app_secret.trim().is_empty() {
        String::new()
    } else {
        crate::crypto::encrypt_secret(&state.config_path, req.app_secret.trim())
    };
    let allowed_senders: Vec<String> = req
        .allowed_senders
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let ch = crate::config::ChannelConfig {
        id,
        name: req.name.trim().to_string(),
        kind: req.kind,
        enabled: req.enabled,
        access_mode: req.access_mode,
        allowed_senders,
        bot_token,
        app_id: req.app_id.trim().to_string(),
        app_secret,
        webhook_url: req.webhook_url.trim().to_string(),
        verify_token: req.verify_token.trim().to_string(),
        default_target: req.default_target.trim().to_string(),
        auto_reply: req.auto_reply,
        model: req.model.trim().to_string(),
        system_prompt: req.system_prompt.trim().to_string(),
        poll_enabled: req.poll_enabled,
        notify_events: req
            .notify_events
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
        last_status: "idle".to_string(),
        last_error: None,
        last_activity_at: None,
    };
    let masked = mask_channel_for_ui(&ch);
    {
        let mut cfg = state.config.write().await;
        cfg.channels.items.push(ch);
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "item": masked })).into_response()
}

pub(super) async fn update_channel_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpsertChannelReq>,
) -> impl IntoResponse {
    let masked = {
        let mut cfg = state.config.write().await;
        let Some(c) = cfg.channels.items.iter_mut().find(|c| c.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("渠道 '{}' 不存在", id) })),
            )
                .into_response();
        };
        c.name = req.name.trim().to_string();
        c.kind = req.kind;
        c.enabled = req.enabled;
        c.access_mode = req.access_mode;
        c.allowed_senders = req
            .allowed_senders
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !req.bot_token.trim().is_empty() {
            c.bot_token = crate::crypto::encrypt_secret(&state.config_path, req.bot_token.trim());
        }
        c.app_id = req.app_id.trim().to_string();
        if !req.app_secret.trim().is_empty() {
            c.app_secret = crate::crypto::encrypt_secret(&state.config_path, req.app_secret.trim());
        }
        c.webhook_url = req.webhook_url.trim().to_string();
        c.verify_token = req.verify_token.trim().to_string();
        c.default_target = req.default_target.trim().to_string();
        c.auto_reply = req.auto_reply;
        c.model = req.model.trim().to_string();
        c.system_prompt = req.system_prompt.trim().to_string();
        c.poll_enabled = req.poll_enabled;
        c.notify_events = req
            .notify_events
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        mask_channel_for_ui(c)
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "item": masked })).into_response()
}

pub(super) async fn delete_channel_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let removed = {
        let mut cfg = state.config.write().await;
        let before = cfg.channels.items.len();
        cfg.channels.items.retain(|c| c.id != id);
        cfg.channels.items.len() != before
    };
    if !removed {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("渠道 '{}' 不存在", id) })),
        )
            .into_response();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct SendChannelReq {
    text: String,
    target: Option<String>,
}

pub(super) async fn send_channel_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<SendChannelReq>,
) -> impl IntoResponse {
    let ch_opt = {
        let cfg = state.config.read().await;
        cfg.channels.items.iter().find(|c| c.id == id).cloned()
    };
    let Some(ch) = ch_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("渠道 '{}' 不存在", id) })),
        )
            .into_response();
    };
    match crate::channels::send_channel_message(&state, &ch, req.target.as_deref(), &req.text).await
    {
        Ok(rec) => Json(json!({ "ok": true, "message": rec })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct ChannelMessagesQuery {
    channel_id: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_channel_messages_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ChannelMessagesQuery>,
) -> impl IntoResponse {
    let lim = q.limit.unwrap_or(80).clamp(1, 500);
    let list = state
        .db
        .list_channel_messages(q.channel_id.as_deref(), lim)
        .unwrap_or_default();
    Json(json!({ "messages": list }))
}

pub(super) async fn clear_channel_messages_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ChannelMessagesQuery>,
) -> impl IntoResponse {
    let deleted = state
        .db
        .clear_channel_messages(q.channel_id.as_deref())
        .unwrap_or(0);
    Json(json!({ "ok": true, "deleted": deleted }))
}

pub(super) async fn get_channels_market_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let (all_items, source) = state.plugins.discover_catalog().await;
    let channel_items: Vec<_> = all_items
        .iter()
        .filter(|it| crate::channels::is_channel_related_discover_item(it))
        .cloned()
        .collect();
    let installed_plugins: Vec<_> = state
        .plugins
        .list_plugins()
        .await
        .into_iter()
        .filter(|p| !p.builtin)
        .collect();
    Json(json!({
        "source": source,
        "channel_items": channel_items,
        "all_items": all_items,
        "installed_plugins": installed_plugins,
    }))
}
