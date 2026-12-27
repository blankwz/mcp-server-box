use super::*;

// ============================================================
// Project Markdown Tasks (.mcp-server-box/tasks/*.md)
// ============================================================

#[derive(Deserialize)]
pub(super) struct WorkspaceFilesQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Serialize)]
pub(super) struct WorkspaceFileEntry {
    path: String,
    size: u64,
}

pub(super) async fn list_workspace_files_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(query): Query<WorkspaceFilesQuery>,
) -> impl IntoResponse {
    let (ws_name, root) = {
        let cfg = state.config.read().await;
        let Some(ws) = cfg.find_workspace(&name) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("workspace '{}' not found", name) })),
            )
                .into_response();
        };
        (ws.name.clone(), std::path::PathBuf::from(&ws.path))
    };

    let q_lower = query.q.trim().to_lowercase();
    let limit = query.limit.unwrap_or(40).clamp(1, 100);

    let files = tokio::task::spawn_blocking(move || {
        let mut builder = ignore::WalkBuilder::new(&root);
        builder
            .hidden(true)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .add_custom_ignore_filename(".mcpignore")
            .max_depth(Some(8));

        let mut scored: Vec<(u8, usize, WorkspaceFileEntry)> = Vec::new();
        let mut scanned = 0usize;
        for entry in builder.build().flatten() {
            if scanned >= 6000 {
                break;
            }
            let Some(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_file() {
                continue;
            }
            scanned += 1;
            let Ok(rel) = entry.path().strip_prefix(&root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if rel_str.is_empty() {
                continue;
            }
            let rel_lower = rel_str.to_lowercase();
            let file_name = rel_str
                .rsplit('/')
                .next()
                .unwrap_or(&rel_str)
                .to_lowercase();

            let rank = if q_lower.is_empty() {
                2u8
            } else if file_name.starts_with(&q_lower) {
                0u8
            } else if file_name.contains(&q_lower) {
                1u8
            } else if rel_lower.contains(&q_lower) {
                2u8
            } else {
                // Multi-token match (e.g. "home wiz")
                let tokens: Vec<&str> = q_lower.split_whitespace().collect();
                if tokens.len() > 1 && tokens.iter().all(|t| rel_lower.contains(t)) {
                    3u8
                } else {
                    continue;
                }
            };

            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            scored.push((
                rank,
                rel_str.len(),
                WorkspaceFileEntry {
                    path: rel_str,
                    size,
                },
            ));
        }

        scored.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.path.cmp(&b.2.path))
        });
        scored.truncate(limit);
        scored.into_iter().map(|(_, _, e)| e).collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();

    Json(json!({
        "workspace": ws_name,
        "files": files,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct TaskListQuery {
    status: Option<String>,
}

pub(super) async fn list_workspace_tasks_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(q): Query<TaskListQuery>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    match crate::tasks::list_workspace_tasks(&root, q.status.as_deref()) {
        Ok(tasks) => Json(json!({
            "workspace": ws.name,
            "dir": crate::tasks::TASKS_REL_DIR,
            "tasks": tasks,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct CreateTaskReq {
    title: String,
    priority: Option<String>,
    task_type: Option<String>,
    branch: Option<String>,
    body: Option<String>,
}

pub(super) async fn create_workspace_task_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<CreateTaskReq>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    match crate::tasks::create_workspace_task(
        &root,
        &req.title,
        req.priority.as_deref(),
        req.body.as_deref(),
        req.branch.as_deref(),
    ) {
        Ok(mut task) => {
            if let Some(tt) = req
                .task_type
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Ok(updated) = crate::tasks::update_workspace_task(
                    &root,
                    &task.id,
                    crate::tasks::TaskUpdatePatch {
                        task_type: Some(tt.to_string()),
                        ..Default::default()
                    },
                ) {
                    task = updated;
                }
            }
            Json(json!({ "ok": true, "task": task })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_workspace_task_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    match crate::tasks::get_workspace_task(&root, &task_id) {
        Ok(task) => Json(json!({ "task": task })).into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UpdateTaskReq {
    title: Option<String>,
    status: Option<String>,
    priority: Option<String>,
    task_type: Option<String>,
    branch: Option<String>,
    body: Option<String>,
    progress_note: Option<String>,
}

pub(super) async fn update_workspace_task_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(req): Json<UpdateTaskReq>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let patch = crate::tasks::TaskUpdatePatch {
        title: req.title,
        status: req.status,
        priority: req.priority,
        task_type: req.task_type,
        branch: req.branch,
        worktree_path: None,
        body: req.body,
        progress_note: req.progress_note,
        actor: Some("admin".to_string()),
        ..Default::default()
    };
    match crate::tasks::update_workspace_task(&root, &task_id, patch) {
        Ok(task) => Json(json!({ "ok": true, "task": task })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_workspace_task_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    match crate::tasks::delete_workspace_task(&root, &task_id) {
        Ok(()) => Json(json!({ "ok": true, "deleted": task_id })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_task_snapshots_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let ws_name = {
        let cfg = state.config.read().await;
        cfg.find_workspace(&name)
            .map(|w| w.name.clone())
            .unwrap_or(name)
    };
    let ws_for_db = ws_name.clone();
    let tid_for_db = task_id.clone();
    match state
        .db
        .run(move |db| db.list_snapshots_for_task(&ws_for_db, &tid_for_db, 100))
        .await
    {
        Ok(items) => Json(json!({ "workspace": ws_name, "task_id": task_id, "snapshots": items }))
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ============================================================
// Task Git Worktree Isolation
// ============================================================

pub(super) async fn list_workspace_worktrees_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    match crate::worktree::list_worktrees(&root) {
        Ok((is_git_repo, worktrees)) => Json(json!({
            "workspace": ws.name,
            "is_git_repo": is_git_repo,
            "worktrees": worktrees,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct CreateWorktreeReq {
    branch: Option<String>,
    base_ref: Option<String>,
}

pub(super) async fn create_task_worktree_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
    body: Option<Json<CreateWorktreeReq>>,
) -> impl IntoResponse {
    let req = body.map(|b| b.0).unwrap_or_default();
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let existing_branch = crate::tasks::get_workspace_task(&root, &task_id)
        .ok()
        .map(|t| t.branch)
        .filter(|b| !b.is_empty());
    let chosen_branch = req.branch.or(existing_branch);

    match crate::worktree::create_task_worktree(
        &root,
        &ws.name,
        &task_id,
        chosen_branch.as_deref(),
        req.base_ref.as_deref(),
    ) {
        Ok((wt_path, branch)) => {
            let wt_display = crate::config::normalize_display_path(&wt_path.to_string_lossy());
            let wt_ws = format!("{}@{}", ws.name, task_id);
            let _ = crate::tasks::update_workspace_task(
                &root,
                &task_id,
                crate::tasks::TaskUpdatePatch {
                    branch: Some(branch.clone()),
                    worktree_path: Some(wt_display.clone()),
                    progress_note: Some(format!(
                        "已创建隔离 Worktree（分支 `{}`，工作区 `{}`）",
                        branch, wt_ws
                    )),
                    actor: Some("admin".to_string()),
                    ..Default::default()
                },
            );
            Json(json!({
                "ok": true,
                "task_id": task_id,
                "branch": branch,
                "worktree_path": wt_display,
                "worktree_workspace": wt_ws,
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

pub(super) async fn get_task_worktree_diff_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let wt_dir = match crate::worktree::compute_task_worktree_dir(&root, &ws.name, &task_id) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };
    match crate::worktree::get_worktree_diff_summary(&wt_dir) {
        Ok(summary) => Json(json!({
            "task_id": task_id,
            "worktree_workspace": format!("{}@{}", ws.name, task_id),
            "summary": summary,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct DeleteWorktreeQuery {
    force: Option<bool>,
    delete_branch: Option<bool>,
}

pub(super) async fn delete_task_worktree_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
    Query(q): Query<DeleteWorktreeQuery>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let Some(ws) = cfg.find_workspace(&name) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("workspace '{}' not found", name) })),
        )
            .into_response();
    };
    let root = std::path::PathBuf::from(&ws.path);
    let wt_dir = match crate::worktree::compute_task_worktree_dir(&root, &ws.name, &task_id) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };
    let branch_to_del = if q.delete_branch.unwrap_or(false) {
        crate::tasks::get_workspace_task(&root, &task_id)
            .ok()
            .map(|t| t.branch)
            .filter(|b| !b.is_empty())
            .or_else(|| Some(format!("task/{}", task_id)))
    } else {
        None
    };

    match crate::worktree::remove_task_worktree(
        &root,
        &wt_dir,
        q.force.unwrap_or(false),
        branch_to_del.as_deref(),
    ) {
        Ok(()) => {
            let _ = crate::tasks::update_workspace_task(
                &root,
                &task_id,
                crate::tasks::TaskUpdatePatch {
                    worktree_path: Some(String::new()),
                    progress_note: Some("已清理任务隔离 Worktree".to_string()),
                    actor: Some("admin".to_string()),
                    ..Default::default()
                },
            );
            Json(json!({ "ok": true, "removed": task_id })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) fn tunnel_config_dir(state: &AppState) -> std::path::PathBuf {
    state
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf()
}

#[derive(Deserialize)]
pub(super) struct UpdateTunnelConfigReq {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    external_public_url: Option<String>,
    #[serde(default)]
    auto_start: Option<bool>,
    #[serde(default)]
    bin_path: Option<String>,
    #[serde(default)]
    data_dir: Option<String>,
    #[serde(default)]
    allow_origin: Option<String>,
    #[serde(default)]
    protocol: Option<String>,
}

pub(super) async fn get_tunnel_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let cfg_dir = tunnel_config_dir(&state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    Json(snap).into_response()
}

pub(super) async fn update_tunnel_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateTunnelConfigReq>,
) -> impl IntoResponse {
    let (tunnel_cfg, bind) = {
        let mut cfg = state.config.write().await;
        if let Some(v) = req.mode {
            cfg.tunnel.mode = crate::config::normalize_tunnel_mode(&v).to_string();
        }
        if let Some(v) = req.external_public_url {
            let clean = v.trim().trim_end_matches('/').to_string();
            if !clean.is_empty() && !clean.starts_with("http://") && !clean.starts_with("https://")
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "外部公网地址必须以 http:// 或 https:// 开头" })),
                )
                    .into_response();
            }
            cfg.tunnel.external_public_url = clean;
        }
        if let Some(v) = req.auto_start {
            cfg.tunnel.auto_start = v;
        }
        if let Some(v) = req.bin_path {
            cfg.tunnel.bin_path = v.trim().to_string();
        }
        if let Some(v) = req.data_dir {
            cfg.tunnel.data_dir = v.trim().to_string();
        }
        if let Some(v) = req.allow_origin {
            let clean = v.trim();
            cfg.tunnel.allow_origin = if clean.is_empty() {
                "*".to_string()
            } else {
                clean.to_string()
            };
        }
        if let Some(v) = req.protocol {
            cfg.tunnel.protocol = crate::tunnel::normalize_tunnel_protocol(&v).to_string();
        }
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存隧道配置失败: {}", e) })),
        )
            .into_response();
    }
    let cfg_dir = tunnel_config_dir(&state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    Json(snap).into_response()
}

pub(super) async fn start_tunnel_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let cfg_dir = tunnel_config_dir(&state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    match state.tunnel.start(&tunnel_cfg, &cfg_dir, local_port).await {
        Ok(snap) => Json(snap).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn stop_tunnel_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.tunnel.shutdown().await;
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let cfg_dir = tunnel_config_dir(&state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    Json(snap).into_response()
}

#[derive(Deserialize)]
pub(super) struct AgentLogsQuery {
    workspace: Option<String>,
    q: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_agent_logs_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AgentLogsQuery>,
) -> impl IntoResponse {
    let ws_db = q.workspace;
    let q_db = q.q;
    let limit = q.limit.unwrap_or(200);
    match state
        .db
        .run(move |db| db.list_agent_conversations(ws_db.as_deref(), q_db.as_deref(), limit))
        .await
    {
        Ok(items) => Json(json!({ "logs": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_agent_log_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state
        .db
        .run(move |db| db.delete_agent_conversation(id))
        .await
    {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "记录不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) fn resolve_mcp_prefix(cfg: &crate::config::AppConfig) -> String {
    let raw = cfg
        .server
        .mcp_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("McpHome");
    if raw.starts_with('@') {
        raw.to_string()
    } else {
        format!("@{}", raw)
    }
}

pub(super) async fn get_quick_phrases_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let qp = &cfg.quick_phrases;
    Json(json!({
        "hotkey": qp.hotkey,
        "append_space_for_mention": qp.append_space_for_mention,
        "auto_prefix_mcp": qp.auto_prefix_mcp,
        "items": qp.items,
        "mcp_prefix": resolve_mcp_prefix(&cfg),
    }))
    .into_response()
}

pub(super) async fn update_quick_phrases_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<crate::config::QuickPhrasesConfig>,
) -> impl IntoResponse {
    req.hotkey = req.hotkey.trim().to_string();
    for item in &mut req.items {
        if item.id.trim().is_empty() {
            item.id = format!("qp_{}", uuid::Uuid::new_v4().simple());
        }
        item.label = item.label.trim().to_string();
    }
    req.items.retain(|i| !i.text.trim().is_empty());
    let mcp_prefix = {
        let mut cfg = state.config.write().await;
        cfg.quick_phrases = req.clone();
        resolve_mcp_prefix(&cfg)
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存常用短语失败: {}", e) })),
        )
            .into_response();
    }
    crate::tray::reload_quick_phrase_hotkey();
    Json(json!({
        "hotkey": req.hotkey,
        "append_space_for_mention": req.append_space_for_mention,
        "auto_prefix_mcp": req.auto_prefix_mcp,
        "items": req.items,
        "mcp_prefix": mcp_prefix,
    }))
    .into_response()
}

pub(super) async fn open_quick_phrase_picker_api() -> impl IntoResponse {
    crate::tray::open_quick_phrase_picker();
    Json(json!({ "ok": true })).into_response()
}
