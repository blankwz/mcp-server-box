use super::*;

// ---------------------------------------------------------------------------
// Project Vision Document API (`/api/admin/workspaces/{name}/vision*`)
// ---------------------------------------------------------------------------

pub(super) async fn get_workspace_vision_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let magpie_enabled = state.is_magpie_enabled().await;
    let ws_opt = {
        let cfg = state.config.read().await;
        cfg.find_workspace(&name).cloned()
    };
    let Some(ws) = ws_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("项目文件夹 '{}' 不存在", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let content = crate::tasks::read_workspace_vision(&root);
    let has_readme = crate::tasks::read_workspace_readme_snippet(&root, 256).is_some();
    Json(json!({
        "workspace": ws.name,
        "exists": content.is_some(),
        "rel_path": crate::tasks::VISION_REL_PATH,
        "content": content.unwrap_or_default(),
        "has_readme": has_readme,
        "magpie_enabled": magpie_enabled,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct PutVisionReq {
    content: String,
}

pub(super) async fn put_workspace_vision_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<PutVisionReq>,
) -> impl IntoResponse {
    let ws_opt = {
        let cfg = state.config.read().await;
        cfg.find_workspace(&name).cloned()
    };
    let Some(ws) = ws_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("项目文件夹 '{}' 不存在", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    if let Err(e) = crate::tasks::write_workspace_vision(&root, &req.content) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("写入愿景说明失败: {}", e) })),
        )
            .into_response();
    }
    Json(json!({
        "ok": true,
        "rel_path": crate::tasks::VISION_REL_PATH,
        "content": req.content,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct GenerateVisionReq {
    #[serde(default)]
    mode: String,
    #[serde(default)]
    purpose: String,
    #[serde(default)]
    problem: String,
    #[serde(default)]
    final_form: String,
    #[serde(default)]
    todos: String,
}

pub(super) async fn generate_workspace_vision_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<GenerateVisionReq>,
) -> impl IntoResponse {
    let (ws_opt, magpie_cfg) = {
        let cfg = state.config.read().await;
        (cfg.find_workspace(&name).cloned(), cfg.magpie.clone())
    };
    let Some(ws) = ws_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("项目文件夹 '{}' 不存在", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let mode = req.mode.trim().to_ascii_lowercase();

    let open_tasks_text: String = crate::tasks::list_workspace_tasks(&root, None)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.status != "done")
        .take(15)
        .map(|t| format!("- [ ] [{}] {} ({})", t.id, t.title, t.status))
        .collect::<Vec<_>>()
        .join("\n");

    let magpie_enabled = state.is_magpie_enabled().await;
    let mut used_ai = false;
    let final_md = if mode == "interview" {
        let draft = crate::tasks::build_vision_markdown(
            &ws.name,
            &req.purpose,
            &req.problem,
            &req.final_form,
            if req.todos.trim().is_empty() {
                &open_tasks_text
            } else {
                &req.todos
            },
        );
        if magpie_enabled && !magpie_cfg.default_model.trim().is_empty() {
            let prompt = format!(
                "请将以下用户回答整理润色为清晰、简洁、鼓舞人心的中文 Markdown《愿景说明》，保留四个固定二级结构（1. 为什么会出现（项目目的）、2. 解决了什么问题、3. 最终形态会是什么、4. 还有哪些待做的任务），不要编造未提及的技术细节：\n\n{}",
                draft
            );
            let messages = vec![
                json!({ "role": "system", "content": "你是资深产品与架构文档助手，直接输出规范 Markdown，不要包裹代码围栏。" }),
                json!({ "role": "user", "content": prompt }),
            ];
            let (_tx, rx) = tokio::sync::broadcast::channel::<()>(1);
            match crate::magpie::chat_completion(
                &magpie_cfg,
                &magpie_cfg.default_model,
                &format!("vision-{}", ws.name),
                &messages,
                Some(0.3),
                Some(1800),
                None,
                None,
                rx,
            )
            .await
            {
                Ok(res) if !res.content.trim().is_empty() => {
                    used_ai = true;
                    crate::ops_toolbox::strip_code_fences(&res.content)
                }
                _ => draft,
            }
        } else {
            draft
        }
    } else {
        let fallback = crate::tasks::build_fallback_vision_from_readme(&root, &ws.name);
        if magpie_enabled && !magpie_cfg.default_model.trim().is_empty() {
            let readme_text = crate::tasks::read_workspace_readme_snippet(&root, 8000)
                .map(|(f, c)| format!("文件 {} 内容：\n{}", f, c))
                .unwrap_or_else(|| "（该项目根目录暂无 README.md）".to_string());
            let prompt = format!(
                "项目名称：{}\n\n{}\n\n当前未完成任务列表：\n{}\n\n请基于以上信息，用简洁清晰的中文 Markdown 撰写《愿景说明》，必须包含以下四个章节：\n## 1. 为什么会出现（项目目的）\n## 2. 解决了什么问题\n## 3. 最终形态会是什么\n## 4. 还有哪些待做的任务",
                ws.name,
                readme_text,
                if open_tasks_text.is_empty() { "（暂无）" } else { &open_tasks_text }
            );
            let messages = vec![
                json!({ "role": "system", "content": "你是资深产品与架构文档助手，直接输出规范 Markdown，不要包裹代码围栏。" }),
                json!({ "role": "user", "content": prompt }),
            ];
            let (_tx, rx) = tokio::sync::broadcast::channel::<()>(1);
            match crate::magpie::chat_completion(
                &magpie_cfg,
                &magpie_cfg.default_model,
                &format!("vision-auto-{}", ws.name),
                &messages,
                Some(0.3),
                Some(1800),
                None,
                None,
                rx,
            )
            .await
            {
                Ok(res) if !res.content.trim().is_empty() => {
                    used_ai = true;
                    crate::ops_toolbox::strip_code_fences(&res.content)
                }
                _ => fallback,
            }
        } else {
            fallback
        }
    };

    if let Err(e) = crate::tasks::write_workspace_vision(&root, &final_md) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("写入愿景说明失败: {}", e) })),
        )
            .into_response();
    }

    Json(json!({
        "ok": true,
        "used_ai": used_ai,
        "rel_path": crate::tasks::VISION_REL_PATH,
        "content": final_md,
    }))
    .into_response()
}

pub(super) async fn reload_config_api(State(state): State<Arc<AppState>>) -> Response {
    let outcome = crate::hot_reload::reload_now(&state, "admin_api").await;
    let code = if outcome.reloaded {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (code, Json(outcome)).into_response()
}

pub(super) async fn get_reload_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.hot_reload.status())
}

#[derive(Deserialize)]
pub(super) struct CreatePreviewReq {
    port: u16,
    #[serde(default)]
    ttl_secs: Option<u64>,
    #[serde(default)]
    label: Option<String>,
}

pub(super) async fn list_previews_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let base = crate::transfer::resolve_transfer_base_url(&state).await;
    let items = state.port_previews.list(&base);
    Json(json!({ "items": items }))
}

pub(super) async fn create_preview_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreatePreviewReq>,
) -> Response {
    let ttl = req
        .ttl_secs
        .unwrap_or(crate::port_preview::DEFAULT_PREVIEW_TTL_SECS);
    let label = req.label.unwrap_or_default();
    match state.port_previews.expose(
        req.port,
        ttl,
        label,
        "admin".to_string(),
        &state.active_bind,
    ) {
        Ok(entry) => {
            let preview_url = crate::port_preview::build_preview_url(&state, &entry).await;
            Json(json!({
                "ok": true,
                "id": entry.id,
                "port": entry.port,
                "label": entry.label,
                "expires_at": entry.expires_at,
                "preview_url": preview_url,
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

pub(super) async fn revoke_preview_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if state.port_previews.revoke(&id).is_some() {
        Json(json!({ "ok": true, "id": id })).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("端口预览 '{}' 不存在或已过期", id) })),
        )
            .into_response()
    }
}

pub(super) async fn list_shares_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let entries = state.expose.list();
    let mut items = Vec::with_capacity(entries.len());
    for e in &entries {
        items.push(crate::expose::build_share_view(&state, e).await);
    }
    Json(json!({ "items": items }))
}

pub(super) async fn revoke_share_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if let Some(closed) = state.expose.close(&id) {
        if let Some(ref pid) = closed.port_preview_id {
            let _ = state.port_previews.revoke(pid);
        }
        Json(json!({ "ok": true, "id": id })).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("分享链接 '{}' 不存在或已过期", id) })),
        )
            .into_response()
    }
}

pub(super) async fn revoke_all_shares_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let closed = state.expose.close_all();
    for e in &closed {
        if let Some(ref pid) = e.port_preview_id {
            let _ = state.port_previews.revoke(pid);
        }
    }
    Json(json!({ "ok": true, "closed_count": closed.len() }))
}

#[derive(Deserialize)]
pub(super) struct ListQuestionsQuery {
    status: Option<String>,
    workspace: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_questions_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListQuestionsQuery>,
) -> Response {
    let status = q.status;
    let workspace = q.workspace;
    let limit = q.limit.unwrap_or(50);
    match state
        .db
        .run(move |db| db.list_async_questions(status.as_deref(), workspace.as_deref(), limit))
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

#[derive(Deserialize)]
pub(super) struct AnswerQuestionReq {
    answer: String,
}

pub(super) async fn answer_question_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<AnswerQuestionReq>,
) -> Response {
    let ans = req.answer.trim();
    if ans.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "答复内容不能为空" })),
        )
            .into_response();
    }
    match state
        .db
        .answer_async_question(&id.to_ascii_uppercase(), ans, "web_admin")
    {
        Ok(Some(rec)) => Json(json!({ "ok": true, "question": rec })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("提问 '{}' 不存在或已处理", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn cancel_question_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let upper = id.to_ascii_uppercase();
    match state
        .db
        .run(move |db| db.cancel_async_question(&upper))
        .await
    {
        Ok(true) => Json(json!({ "ok": true, "id": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("提问 '{}' 不存在或不可取消", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ── Patrol Cards, Reverse Schedule Directives & CLI Workers Admin APIs ────────

pub(super) async fn list_patrol_cards_api(State(state): State<Arc<AppState>>) -> Response {
    match state
        .db
        .run(|db| db.list_patrol_cards(None, None, 100))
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

#[derive(Deserialize)]
pub(super) struct UpsertPatrolCardReq {
    card_id: Option<String>,
    workspace: Option<String>,
    title: Option<String>,
    check_prompt: Option<String>,
    cadence_hint: Option<String>,
    priority: Option<String>,
    status: Option<String>,
    last_result: Option<String>,
    mark_checked: Option<bool>,
}

pub(super) async fn upsert_patrol_card_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertPatrolCardReq>,
) -> Response {
    let card_id = req
        .card_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let title = req.title.as_deref().unwrap_or("").trim();
    let check_prompt = req.check_prompt.as_deref().unwrap_or("").trim();
    if card_id.is_none() && (title.is_empty() || check_prompt.is_empty()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "新建检测卡片必须填写标题和巡检内容" })),
        )
            .into_response();
    }
    let priority =
        match crate::patrol::validate_card_priority(req.priority.as_deref().unwrap_or("")) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        };
    let status = match crate::patrol::validate_card_status(req.status.as_deref().unwrap_or("")) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let card_id_owned = card_id.map(String::from);
    let ws_owned = req.workspace.as_deref().unwrap_or("").trim().to_string();
    let title_owned = title.to_string();
    let prompt_owned = check_prompt.to_string();
    let cadence_owned = req.cadence_hint.as_deref().unwrap_or("").trim().to_string();
    let last_result_owned = req.last_result.clone();
    let mark_checked = req.mark_checked.unwrap_or(false);
    match state
        .db
        .run(move |db| {
            db.upsert_patrol_card(
                card_id_owned.as_deref(),
                &ws_owned,
                &title_owned,
                &prompt_owned,
                &cadence_owned,
                &priority,
                &status,
                last_result_owned.as_deref(),
                mark_checked,
            )
        })
        .await
    {
        Ok(rec) => Json(json!({ "ok": true, "card": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_patrol_card_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let upper = id.to_ascii_uppercase();
    match state.db.run(move |db| db.delete_patrol_card(&upper)).await {
        Ok(true) => Json(json!({ "ok": true, "id": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("卡片 '{}' 不存在", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_patrol_directives_api(State(state): State<Arc<AppState>>) -> Response {
    match state
        .db
        .run(|db| db.list_schedule_directives(None, 50))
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

#[derive(Deserialize)]
pub(super) struct CreateDirectiveReq {
    action: String,
    target_schedule: Option<String>,
    cron: Option<String>,
    trigger_description: Option<String>,
    query_override: Option<String>,
    reason: Option<String>,
    owner_account: Option<String>,
    bot_id: Option<String>,
}

pub(super) async fn create_patrol_directive_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateDirectiveReq>,
) -> Response {
    let action = match crate::patrol::validate_directive_action(&req.action) {
        Ok(a) => a,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let target = req
        .target_schedule
        .as_deref()
        .unwrap_or("McpHome 总巡检")
        .trim()
        .to_string();
    let cron = req.cron.as_deref().unwrap_or("").trim().to_string();
    let trig = req
        .trigger_description
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let q_ov = req
        .query_override
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let reason = req.reason.as_deref().unwrap_or("").trim().to_string();
    let owner = req
        .owner_account
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let bot_id_s = req.bot_id.as_deref().unwrap_or("").trim().to_string();
    match state
        .db
        .run(move |db| {
            db.create_schedule_directive_scoped(
                &action, &target, &cron, &trig, &q_ov, &reason, &owner, &bot_id_s,
            )
        })
        .await
    {
        Ok(rec) => Json(json!({ "ok": true, "directive": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_patrol_directive_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let upper = id.to_ascii_uppercase();
    match state
        .db
        .run(move |db| db.delete_schedule_directive(&upper))
        .await
    {
        Ok(true) => Json(json!({ "ok": true, "id": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("未找到指令 {}", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_bot_sync_state_api(State(state): State<Arc<AppState>>) -> Response {
    let st = Arc::clone(&state);
    let res = tokio::task::spawn_blocking(move || crate::bot_factory::build_sync_state(&st))
        .await
        .map_err(|e| anyhow::anyhow!("sync state task failed: {}", e))
        .and_then(|r| r);
    match res {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct DryRunHeartbeatReq {
    owner_account: Option<String>,
    peer_client: Option<String>,
    verify_only: Option<bool>,
}

pub(super) async fn dry_run_bot_heartbeat_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DryRunHeartbeatReq>,
) -> Response {
    let st = Arc::clone(&state);
    let owner = req
        .owner_account
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "__legacy__");
    let peer = req.peer_client.unwrap_or_else(|| "DryRun".to_string());
    let verify_only = req.verify_only.unwrap_or(false);
    let res = tokio::task::spawn_blocking(move || {
        crate::bot_factory::build_bot_heartbeat_scoped(
            &st,
            crate::bot_factory::BotHeartbeatOptions {
                workspace: None,
                limit: 50,
                peer_client: Some(&peer),
                owner_account: owner.as_deref(),
                caller_account: owner.as_deref(),
                bot_ids: Vec::new(),
                include_global: owner.is_none(),
                verify_only,
                dry_run: true,
            },
        )
    })
    .await
    .map_err(|e| anyhow::anyhow!("dry-run heartbeat task failed: {}", e))
    .and_then(|r| r);
    match res {
        Ok(payload) => {
            let serialized = serde_json::to_string(&payload).unwrap_or_default();
            let bytes = serialized.len();
            let est_tokens = (bytes / 4).max(1);
            Json(json!({
                "payload": payload,
                "bytes": bytes,
                "est_tokens": est_tokens,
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

pub(super) async fn test_bot_wake_email_api(State(state): State<Arc<AppState>>) -> Response {
    match crate::bot_factory::send_test_wake_email(&state).await {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "sent": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct BotMessagesQuery {
    workspace: Option<String>,
    bot_id: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_bot_messages_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BotMessagesQuery>,
) -> Response {
    let ws = q.workspace;
    let bid = q.bot_id;
    let limit = q.limit.unwrap_or(100);
    match state
        .db
        .run(move |db| db.list_bot_dispatch_messages(ws.as_deref(), bid.as_deref(), limit))
        .await
    {
        Ok(items) => Json(json!({ "count": items.len(), "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn clear_bot_messages_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BotMessagesQuery>,
) -> Response {
    let ws = q.workspace;
    let bid = q.bot_id;
    match state
        .db
        .run(move |db| db.clear_bot_dispatch_messages(ws.as_deref(), bid.as_deref()))
        .await
    {
        Ok(deleted) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct DispatchBotTaskReq {
    workspace: Option<String>,
    bot_id: Option<String>,
    content: String,
    send_wake_email: Option<bool>,
    task_id: Option<String>,
}

pub(super) async fn dispatch_bot_task_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DispatchBotTaskReq>,
) -> Response {
    let ws = req.workspace.unwrap_or_default();
    let bid = req.bot_id.unwrap_or_default();
    let send_wake = req.send_wake_email.unwrap_or(true);
    match crate::bot_factory::dispatch_bot_task(
        &state,
        &ws,
        &bid,
        &req.content,
        send_wake,
        req.task_id.as_deref(),
    )
    .await
    {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct NudgeRoomReq {
    workspace: Option<String>,
}

pub(super) async fn nudge_bot_room_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<NudgeRoomReq>,
) -> Response {
    let ws = req.workspace.unwrap_or_default();
    match crate::bot_factory::nudge_room_dispatches(&state, &ws).await {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "sent": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_bot_dispatch_children_api(
    State(state): State<Arc<AppState>>,
    Path(dispatch_id): Path<String>,
) -> Response {
    let did = dispatch_id.trim().to_ascii_uppercase();
    match state
        .db
        .run(move |db| {
            let root = db.get_bot_dispatch_root(&did)?;
            let children = db.list_child_bot_dispatches(&did)?;
            Ok((root, children))
        })
        .await
    {
        Ok((root, children)) => Json(json!({
            "dispatch_id": dispatch_id.trim().to_ascii_uppercase(),
            "parent_dispatch_id": root.map(|r| r.parent_dispatch_id).unwrap_or_default(),
            "children": children,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct DelegateSubtaskReq {
    #[serde(default)]
    workspace: String,
    #[serde(default)]
    bot_id: String,
    content: String,
    #[serde(default = "default_true_flag")]
    send_wake_email: bool,
}

pub(super) async fn delegate_bot_subtask_api(
    State(state): State<Arc<AppState>>,
    Path(dispatch_id): Path<String>,
    Json(req): Json<DelegateSubtaskReq>,
) -> Response {
    match crate::bot_factory::delegate_bot_subtask(
        &state,
        &dispatch_id,
        &req.workspace,
        &req.bot_id,
        &req.content,
        req.send_wake_email,
    )
    .await
    {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct CancelBotDispatchReq {
    #[serde(default)]
    force: bool,
}

pub(super) async fn cancel_bot_dispatch_api(
    State(state): State<Arc<AppState>>,
    Path(dispatch_id): Path<String>,
    body: Option<Json<CancelBotDispatchReq>>,
) -> Response {
    let did = dispatch_id.trim().to_ascii_uppercase();
    let force = body.map(|b| b.0.force).unwrap_or(false);
    match state
        .db
        .run(move |db| {
            let root = db.get_bot_dispatch_root(&did)?;
            let prev_status = root.as_ref().map(|r| r.status.clone()).unwrap_or_default();
            let linked_task_id = root.as_ref().map(|r| r.task_id.clone()).unwrap_or_default();
            let cancelled = db.cancel_bot_dispatch_with_options(&did, force)?;
            Ok((prev_status, linked_task_id, cancelled))
        })
        .await
    {
        Ok((prev_status, linked_task_id, Some(rec))) => {
            // Sync cancellation note to the linked Markdown task card if present
            if !linked_task_id.trim().is_empty() && !rec.workspace.trim().is_empty() {
                let ws_root = {
                    let cfg = state.config.read().await;
                    cfg.workspaces
                        .iter()
                        .find(|w| {
                            w.name == rec.workspace
                                || w.aliases.iter().any(|a| a == &rec.workspace)
                        })
                        .map(|w| std::path::PathBuf::from(&w.path))
                };
                if let Some(ws_root) = ws_root {
                    let tid = linked_task_id.clone();
                    let note = rec.content.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = crate::tasks::update_workspace_task(
                            &ws_root,
                            &tid,
                            crate::tasks::TaskUpdatePatch {
                                progress_note: Some(note),
                                actor: Some("Bot 工厂".to_string()),
                                ..Default::default()
                            },
                        );
                    })
                    .await;
                }
            }
            // Notify parent dispatch if this cancelled task was a delegated child
            crate::bot_factory::notify_parent_on_child_settle(
                &state,
                &rec.dispatch_id,
                "cancelled",
                &rec.content,
            )
            .await;
            // Promote the next queued task if the cancelled task held an active slot
            // (pending/mail_sent/received/working) and no other dispatch is currently running.
            let was_active_slot = matches!(
                prev_status.as_str(),
                "pending" | "mail_sent" | "received" | "working"
            );
            let mut promoted_id: Option<String> = None;
            if was_active_slot && !rec.workspace.trim().is_empty() {
                let ws_q = rec.workspace.clone();
                if let Ok(Some(next_d)) = state
                    .db
                    .run(move |db| {
                        if db.has_inflight_workspace_dispatch(&ws_q)? {
                            return Ok(None);
                        }
                        db.promote_next_queued_workspace_dispatch(&ws_q)
                    })
                    .await
                {
                    promoted_id = Some(next_d.dispatch_id.clone());
                    let _ = crate::bot_factory::send_room_nudge_email(
                        &state,
                        &rec.workspace,
                        &[next_d],
                        None,
                    )
                    .await;
                }
            }
            Json(json!({
                "ok": true,
                "cancelled": true,
                "forced": force,
                "dispatch_id": rec.dispatch_id,
                "promoted_dispatch_id": promoted_id,
            }))
            .into_response()
        }
        Ok((_, _, None)) => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": if force {
                    "该任务不存在或已处于终态，无法终止"
                } else {
                    "该任务不存在或已进入执行/终态，无法取消（如需终止执行中任务请使用强制终止）"
                }
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UpsertRemoteScheduleReq {
    peer_client: Option<String>,
    remote_id: Option<String>,
    name: String,
    cadence: Option<String>,
    status: Option<String>,
    notes: Option<String>,
    owner_account: Option<String>,
    bot_ids: Option<String>,
}

pub(super) async fn upsert_remote_schedule_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertRemoteScheduleReq>,
) -> Response {
    let name = req.name.trim();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请填写对端定时任务名称" })),
        )
            .into_response();
    }
    let status = match crate::bot_factory::validate_remote_schedule_status(
        req.status.as_deref().unwrap_or("active"),
    ) {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let peer = req.peer_client.as_deref().unwrap_or("Web AI").to_string();
    let remote_id = req.remote_id.as_deref().unwrap_or("").to_string();
    let name_owned = name.to_string();
    let cadence = req.cadence.as_deref().unwrap_or("").to_string();
    let notes = req.notes.as_deref().unwrap_or("").to_string();
    let owner = req.owner_account.as_deref().unwrap_or("").to_string();
    let bot_ids = req.bot_ids.as_deref().unwrap_or("").to_string();
    match state
        .db
        .run(move |db| {
            db.upsert_remote_schedule_scoped(
                &peer,
                &remote_id,
                &name_owned,
                &cadence,
                &status,
                &notes,
                &owner,
                &bot_ids,
            )
        })
        .await
    {
        Ok(rec) => Json(json!({ "ok": true, "schedule": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_remote_schedule_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let upper = id.to_ascii_uppercase();
    match state
        .db
        .run(move |db| db.delete_remote_schedule(&upper))
        .await
    {
        Ok(true) => Json(json!({ "ok": true, "id": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("未找到对端定时记录 {}", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_cli_workers_api(State(state): State<Arc<AppState>>) -> Response {
    match state.db.run(|db| db.list_cli_workers(None, None, 50)).await {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct DispatchWorkerReq {
    workspace: String,
    engine: String,
    prompt: String,
    task_id: Option<String>,
    use_worktree: Option<bool>,
    preview_port: Option<u16>,
    timeout_secs: Option<u64>,
    notify_im: Option<bool>,
}

pub(super) async fn dispatch_cli_worker_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DispatchWorkerReq>,
) -> Response {
    let (canonical_ws, ws_root) = {
        let cfg = state.config.read().await;
        match cfg.find_workspace(req.workspace.trim()) {
            Some(ws) if ws.permission == crate::config::WorkspacePermission::Rw => {
                (ws.name.clone(), std::path::PathBuf::from(&ws.path))
            }
            Some(ws) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": format!("工作区 '{}' 为只读，无法派发 CLI Worker", ws.name) })),
                )
                    .into_response();
            }
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": format!("未找到工作区 '{}'", req.workspace) })),
                )
                    .into_response();
            }
        }
    };
    match crate::cli_worker::dispatch_worker(
        &state,
        crate::cli_worker::DispatchWorkerParams {
            workspace: canonical_ws,
            workspace_root: ws_root,
            engine: req.engine,
            prompt: req.prompt,
            task_id: req.task_id.unwrap_or_default(),
            use_worktree: req.use_worktree.unwrap_or(true),
            preview_port: req.preview_port,
            timeout_secs: req
                .timeout_secs
                .unwrap_or(crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS),
            notify_im: req.notify_im.unwrap_or(true),
            requested_by: "web_admin".to_string(),
        },
    )
    .await
    {
        Ok(rec) => Json(json!({ "ok": true, "worker": rec })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ── Bot Factory Plugin Admin APIs ─────────────────────────────────────────────

pub(super) async fn list_bot_templates_api() -> Response {
    Json(json!({ "templates": crate::bot_factory::builtin_bot_templates() })).into_response()
}

pub(super) async fn list_bots_api(State(state): State<Arc<AppState>>) -> Response {
    match state
        .db
        .run(|db| db.list_bot_blueprints(None, None, 100))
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

#[derive(Deserialize)]
pub(super) struct UpsertBotReq {
    bot_id: Option<String>,
    template_id: Option<String>,
    name: Option<String>,
    workspace: Option<String>,
    tool_profile: Option<String>,
    autonomy_level: Option<String>,
    prompt: Option<String>,
    notify_condition: Option<String>,
    cadence_hint: Option<String>,
    cooldown_mins: Option<i64>,
    memory_notes: Option<String>,
    max_failures: Option<i64>,
    status: Option<String>,
    owner_account: Option<String>,
    bot_kind: Option<String>,
}

pub(super) async fn upsert_bot_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertBotReq>,
) -> Response {
    let tpl = match req
        .template_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tid) => match crate::bot_factory::find_template(tid) {
            Some(t) => Some(t),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("未找到预设模板 '{}'", tid) })),
                )
                    .into_response();
            }
        },
        None => None,
    };
    let bot_id = req
        .bot_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let name = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.name))
        .unwrap_or("");
    let prompt = req
        .prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.default_prompt))
        .unwrap_or("");
    if bot_id.is_none() && (name.is_empty() || prompt.is_empty()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请指定预设模板，或填写 Bot 名称与执行说明" })),
        )
            .into_response();
    }
    let autonomy = match crate::bot_factory::validate_autonomy_level(
        req.autonomy_level
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| tpl.as_ref().map(|t| t.autonomy_level))
            .unwrap_or(""),
    ) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let status = match crate::bot_factory::validate_bot_status(req.status.as_deref().unwrap_or(""))
    {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };
    let bot_id_owned = bot_id.map(String::from);
    let had_bot_id = bot_id.is_some();
    let name_owned = name.to_string();
    let role_owned = tpl.as_ref().map(|t| t.role).unwrap_or("custom").to_string();
    let ws_raw = req.workspace.clone();
    let ws_trimmed = req.workspace.as_deref().unwrap_or("").trim().to_string();
    let tool_profile = req
        .tool_profile
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.tool_profile))
        .unwrap_or("")
        .to_string();
    let prompt_owned = prompt.to_string();
    let notify_cond = req
        .notify_condition
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.notify_condition))
        .unwrap_or("")
        .to_string();
    let cadence = req
        .cadence_hint
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.cadence_hint))
        .unwrap_or("")
        .to_string();
    let cooldown_mins = req
        .cooldown_mins
        .or_else(|| tpl.as_ref().map(|t| t.cooldown_mins));
    let memory_notes = req.memory_notes.clone();
    let max_failures = req
        .max_failures
        .or_else(|| tpl.as_ref().map(|t| t.max_failures));
    let owner_opt = req.owner_account.clone();
    let kind_opt = req
        .bot_kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| tpl.as_ref().map(|t| t.bot_kind.to_string()));
    match state
        .db
        .run(move |db| {
            let mut bot = db.upsert_bot_blueprint(
                bot_id_owned.as_deref(),
                &name_owned,
                &role_owned,
                &ws_trimmed,
                &tool_profile,
                &autonomy,
                &prompt_owned,
                &notify_cond,
                &cadence,
                cooldown_mins,
                memory_notes.as_deref(),
                max_failures,
                &status,
            )?;
            if let Some(ws) = ws_raw.as_deref() {
                if ws.trim().is_empty() && had_bot_id {
                    if let Ok(Some(updated)) = db.set_bot_workspace(&bot.id, "") {
                        bot = updated;
                    }
                }
            }
            if let Some(owner) = owner_opt.as_deref() {
                if let Ok(Some(updated)) = db.set_bot_owner_account(&bot.id, owner) {
                    bot = updated;
                }
            }
            if let Some(kind) = kind_opt.as_deref() {
                if let Ok(Some(updated)) = db.set_bot_kind(&bot.id, kind) {
                    bot = updated;
                }
            }
            Ok(bot)
        })
        .await
    {
        Ok(bot) => Json(json!({ "ok": true, "bot": bot })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_bot_webhook_info_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let bid = id.trim().to_ascii_uppercase();
    let bot = match state.db.run(move |db| db.get_bot_blueprint(&bid)).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("Bot '{}' 不存在", id) })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };
    let (bind_addr, pw_hash) = {
        let cfg = state.config.read().await;
        (cfg.server.bind.clone(), cfg.admin.password_hash.clone())
    };
    if pw_hash.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请先完成管理员密码初始化，再生成本地 Webhook 触发链接" })),
        )
            .into_response();
    }
    let port = bind_addr
        .rsplit(':')
        .next()
        .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or("8787");
    let token = crate::bot_factory::compute_bot_webhook_token(&pw_hash, &bot.id);
    let path = format!("/api/hooks/bots/{}/{}", bot.id, token);
    let local_url = format!("http://127.0.0.1:{}{}", port, path);
    let sample_ws = if bot.workspace.trim().is_empty() {
        "default"
    } else {
        bot.workspace.trim()
    };
    let curl_example = format!(
        "curl -X POST \"{}\" -H \"Content-Type: application/json\" -d '{{\"workspace\":\"{}\",\"content\":\"请执行巡检并汇报结果\"}}'",
        local_url, sample_ws
    );
    Json(json!({
        "bot_id": bot.id,
        "bot_name": bot.name,
        "path": path,
        "local_url": local_url,
        "curl_example": curl_example,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub(super) struct TriggerBotWebhookReq {
    workspace: Option<String>,
    content: Option<String>,
    send_wake_email: Option<bool>,
}

pub(super) async fn trigger_bot_webhook_api(
    State(state): State<Arc<AppState>>,
    Path((bot_id, token)): Path<(String, String)>,
    body: Option<Json<TriggerBotWebhookReq>>,
) -> Response {
    let bid = bot_id.trim().to_ascii_uppercase();
    let pw_hash = {
        let cfg = state.config.read().await;
        cfg.admin.password_hash.clone()
    };
    if pw_hash.trim().is_empty()
        || !crate::bot_factory::verify_bot_webhook_token(&pw_hash, &bid, &token)
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "Invalid bot webhook token" })),
        )
            .into_response();
    }
    let bid_q = bid.clone();
    let bot = match state.db.run(move |db| db.get_bot_blueprint(&bid_q)).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": format!("Bot '{}' not found", bid) })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": e.to_string() })),
            )
                .into_response();
        }
    };
    if bot.status != "active" {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "error": format!("Bot '{}' is currently '{}' (must be active)", bot.id, bot.status)
            })),
        )
            .into_response();
    }
    let req = body.map(|b| b.0).unwrap_or_default();
    let raw_ws = req
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| bot.workspace.clone());
    // Validate & canonicalize target workspace when a concrete workspace is specified
    let workspace = if raw_ws.is_empty() || raw_ws == "__global__" {
        raw_ws
    } else {
        let cfg = state.config.read().await;
        match cfg
            .workspaces
            .iter()
            .find(|w| w.name == raw_ws || w.aliases.iter().any(|a| a == &raw_ws))
        {
            Some(w) => w.name.clone(),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error": format!("Workspace '{}' is not configured on this server", raw_ws)
                    })),
                )
                    .into_response();
            }
        }
    };
    let content = req
        .content
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            if workspace.trim().is_empty() {
                format!("Webhook 触发执行「{}」", bot.name)
            } else {
                format!("Webhook 触发：请对项目「{}」执行「{}」全流程。", workspace, bot.name)
            }
        });
    let send_wake = req.send_wake_email.unwrap_or(true);
    match crate::bot_factory::dispatch_bot_task(
        &state,
        &workspace,
        &bot.id,
        &content,
        send_wake,
        None,
    )
    .await
    {
        Ok(val) => Json(json!({ "ok": true, "dispatch": val })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_bot_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let upper = id.to_ascii_uppercase();
    match state
        .db
        .run(move |db| db.delete_bot_blueprint(&upper))
        .await
    {
        Ok(true) => Json(json!({ "ok": true, "id": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Bot '{}' 不存在", id) })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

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

#[derive(Deserialize)]
pub(super) struct RevokeAllReq {
    #[serde(default)]
    revoke_oauth_tokens: bool,
}

pub(super) async fn revoke_all_sessions_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<RevokeAllReq>>,
) -> Response {
    let revoke_oauth = body.map(|b| b.0.revoke_oauth_tokens).unwrap_or(false);
    match state.revoke_all_sessions(revoke_oauth).await {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ExportManifestsQuery {
    #[serde(default)]
    server_name: Option<String>,
    #[serde(default)]
    endpoint_url: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    transport: Option<String>,
    #[serde(default)]
    token_id: Option<String>,
}

pub(super) async fn build_export_bundle_from_query(
    state: &Arc<AppState>,
    q: &ExportManifestsQuery,
) -> Result<crate::client_export::ClientManifestBundle, String> {
    let cfg = state.config.read().await;
    let server_name = q
        .server_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "mcp-server-box".to_string());
    let base_url = q
        .endpoint_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| state.tunnel.try_cached_tray_info().1)
        .unwrap_or_else(|| format!("http://{}", state.active_bind));
    let bearer = q.token_id.as_deref().and_then(|tid| {
        cfg.tokens
            .iter()
            .find(|t| t.id == tid && !t.revoked)
            .and_then(|t| t.token_value.clone())
    });
    let transport = q.transport.as_deref().unwrap_or("http");
    crate::client_export::build_client_manifests(
        &server_name,
        &base_url,
        q.group.as_deref(),
        transport,
        bearer.as_deref(),
        env!("CARGO_PKG_VERSION"),
    )
    .map_err(|e| e.to_string())
}

pub(super) async fn export_client_manifests_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportManifestsQuery>,
) -> Response {
    match build_export_bundle_from_query(&state, &q).await {
        Ok(bundle) => Json(bundle).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

pub(super) async fn export_client_bundle_zip_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportManifestsQuery>,
) -> Response {
    match build_export_bundle_from_query(&state, &q).await {
        Ok(bundle) => match crate::client_export::build_manifest_zip_bytes(&bundle) {
            Ok(bytes) => (
                StatusCode::OK,
                [
                    (http::header::CONTENT_TYPE, "application/zip"),
                    (
                        http::header::CONTENT_DISPOSITION,
                        "attachment; filename=\"mcp-client-manifests.zip\"",
                    ),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        },
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

pub(super) async fn list_terminals_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let sessions = state.term_pool.list_sessions().await;
    Json(json!({ "sessions": sessions }))
}

pub(super) async fn close_terminal_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.term_pool.close_session(&id).await {
        Ok(info) => Json(json!({ "ok": true, "session": info })).into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_nodes_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let nodes = state.node_hub.list_nodes().await;
    let now = Utc::now();
    let pending: Vec<_> = {
        let map = state.oauth_device_codes.read().await;
        map.values()
            .filter(|v| v.status == "pending" && v.expires_at > now)
            .map(|v| {
                json!({
                    "user_code": v.user_code,
                    "device_name": v.device_name,
                    "created_at": v.created_at.to_rfc3339(),
                    "expires_at": v.expires_at.to_rfc3339()
                })
            })
            .collect()
    };
    Json(json!({ "nodes": nodes, "pending_devices": pending }))
}

pub(super) async fn ping_node_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Response {
    match state.node_hub.ping_node(&name, 5).await {
        Ok(rtt_ms) => {
            Json(json!({ "ok": true, "node_name": name, "rtt_ms": rtt_ms })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn shutdown_node_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Response {
    match state
        .node_hub
        .shutdown_node(&name, "Shutdown requested from Admin Web UI")
        .await
    {
        Ok(stopped) => Json(json!({ "ok": stopped, "node_name": name })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_pending_device_codes_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let now = Utc::now();
    let pending: Vec<_> = state
        .oauth_device_codes
        .read()
        .await
        .values()
        .filter(|v| v.status == "pending" && v.expires_at > now)
        .map(|v| {
            json!({
                "user_code": v.user_code,
                "device_name": v.device_name,
                "created_at": v.created_at.to_rfc3339(),
                "expires_at": v.expires_at.to_rfc3339()
            })
        })
        .collect();
    Json(json!({ "pending": pending }))
}

#[derive(Deserialize)]
pub(super) struct ApproveDeviceReq {
    user_code: String,
    #[serde(default = "default_true_flag")]
    approve: bool,
}

pub(super) async fn approve_device_code_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ApproveDeviceReq>,
) -> Response {
    match crate::oauth::approve_device_by_user_code(&state, &req.user_code, req.approve).await {
        Ok(device_name) => Json(json!({
            "ok": true,
            "device_name": device_name,
            "approved": req.approve
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_wire_diag_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.wire_diag.status())
}

#[derive(Deserialize, Default)]
pub(super) struct ArmWireDiagReq {
    #[serde(default)]
    note: Option<String>,
}

pub(super) async fn arm_wire_diag_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<ArmWireDiagReq>>,
) -> impl IntoResponse {
    let note = body.and_then(|Json(b)| b.note);
    Json(state.wire_diag.arm(note))
}

#[derive(Deserialize, Default)]
pub(super) struct DisarmWireDiagReq {
    #[serde(default)]
    clear_capture: bool,
}

pub(super) async fn disarm_wire_diag_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<DisarmWireDiagReq>>,
) -> impl IntoResponse {
    let clear = body.map(|Json(b)| b.clear_capture).unwrap_or(false);
    Json(state.wire_diag.disarm(clear))
}

pub(super) async fn resolve_effective_public_url_for_health(
    state: &AppState,
) -> (bool, Option<String>) {
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let mode = crate::config::normalize_tunnel_mode(&tunnel_cfg.mode);
    if mode == "local_only" {
        return (false, None);
    }
    if mode == "external" {
        let ext = tunnel_cfg
            .external_public_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        let ok = ext.starts_with("http://") || ext.starts_with("https://");
        return (ok, if ok { Some(ext) } else { None });
    }
    let cfg_dir = tunnel_config_dir(state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    let fallback_origin = state.last_public_origin.lock().ok().and_then(|g| g.clone());
    (snap.running, snap.public_url.or(fallback_origin))
}

pub(super) async fn get_dual_track_health_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let cfg = state.config.read().await.clone();
    let (tunnel_running, pub_url) = resolve_effective_public_url_for_health(&state).await;
    let health =
        crate::doctor::probe_dual_track_health(&cfg, tunnel_running, pub_url.as_deref()).await;
    Json(health)
}

#[derive(Deserialize, Default)]
pub(super) struct ExportDiagnosticsQuery {
    #[serde(default)]
    download: Option<u8>,
}

pub(super) async fn export_sanitized_diagnostics_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportDiagnosticsQuery>,
) -> Response {
    let cfg = state.config.read().await.clone();
    let (tunnel_running, pub_url) = resolve_effective_public_url_for_health(&state).await;
    let health =
        crate::doctor::probe_dual_track_health(&cfg, tunnel_running, pub_url.as_deref()).await;

    let cutoff = (Utc::now() - Duration::hours(24)).to_rfc3339();
    let (mut total, mut errs, mut blocked) = (0i64, 0i64, 0i64);
    if let Ok(records) = state
        .db
        .run(|db| db.query_audits(None, None, None, None, 500))
        .await
    {
        for r in records {
            if r.timestamp < cutoff {
                continue;
            }
            total += 1;
            if r.status == "blocked" || r.status == "denied" {
                blocked += 1;
            } else if r.status != "ok" {
                errs += 1;
            }
        }
    }

    let bundle =
        crate::doctor::build_sanitized_diagnostics_bundle(&cfg, health, total, errs, blocked);
    if q.download.unwrap_or(0) == 1 {
        let body = serde_json::to_string_pretty(&bundle).unwrap_or_else(|_| "{}".to_string());
        return (
            StatusCode::OK,
            [
                (
                    http::header::CONTENT_TYPE,
                    "application/json; charset=utf-8",
                ),
                (
                    http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"mcp-server-box-diagnostics.json\"",
                ),
            ],
            body,
        )
            .into_response();
    }
    Json(bundle).into_response()
}
