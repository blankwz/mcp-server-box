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
