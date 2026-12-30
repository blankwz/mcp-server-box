use super::*;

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
                            w.name == rec.workspace || w.aliases.iter().any(|a| a == &rec.workspace)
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
    let (pw_hash, kill_switch) = {
        let cfg = state.config.read().await;
        (cfg.admin.password_hash.clone(), cfg.security.kill_switch)
    };
    if kill_switch {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false, "error": "Kill switch is active" })),
        )
            .into_response();
    }
    if let Err(retry_secs) = state
        .rate_limiter
        .check_token_rpm(&format!("bot_webhook:{}", bid), 20)
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "ok": false,
                "error": format!("Bot webhook rate limit exceeded; retry in {}s", retry_secs),
                "retry_after_secs": retry_secs
            })),
        )
            .into_response();
    }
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
    // Prevent a workspace-bound Bot's webhook from being redirected to a different workspace
    let bound_ws = bot.workspace.trim();
    if !bound_ws.is_empty() && bound_ws != "__global__" && workspace != bound_ws {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": format!("Bot '{}' is bound to workspace '{}' and cannot be triggered for '{}'", bot.id, bound_ws, workspace)
            })),
        )
            .into_response();
    }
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
                format!(
                    "Webhook 触发：请对项目「{}」执行「{}」全流程。",
                    workspace, bot.name
                )
            }
        });
    let send_wake = req.send_wake_email.unwrap_or(true);
    match crate::bot_factory::dispatch_bot_task(
        &state, &workspace, &bot.id, &content, send_wake, None,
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
