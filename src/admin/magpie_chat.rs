use super::*;

// --- Magpie Multi-Model Orchestration & MCP Session / Usage APIs ---

pub(super) fn resolve_range_since(range: Option<&str>) -> Option<String> {
    let now = Utc::now();
    match range.unwrap_or("all").trim().to_lowercase().as_str() {
        "today" => Some(now.format("%Y-%m-%dT00:00:00Z").to_string()),
        "24h" => Some((now - Duration::hours(24)).to_rfc3339()),
        "7d" => Some((now - Duration::days(7)).to_rfc3339()),
        "30d" => Some((now - Duration::days(30)).to_rfc3339()),
        _ => None,
    }
}

pub(super) async fn get_magpie_config_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let effective_enabled = state.is_magpie_enabled().await;
    let cfg = state.config.read().await;
    let m = &cfg.magpie;
    Json(json!({
        "enabled": effective_enabled,
        "base_url": m.base_url,
        "has_api_key": !m.api_key.trim().is_empty(),
        "default_model": m.default_model,
        "allowed_models": m.allowed_models,
        "max_turns_per_session": m.max_turns_per_session,
        "max_tokens_per_session": m.max_tokens_per_session,
        "timeout_secs": m.timeout_secs,
        "custom_instructions": m.custom_instructions,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateMagpieConfigReq {
    enabled: bool,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    clear_api_key: bool,
    #[serde(default)]
    default_model: Option<String>,
    #[serde(default)]
    allowed_models: Option<Vec<String>>,
    #[serde(default)]
    max_turns_per_session: Option<u32>,
    #[serde(default)]
    max_tokens_per_session: Option<u64>,
    #[serde(default)]
    timeout_secs: Option<u64>,
}

pub(super) async fn update_magpie_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateMagpieConfigReq>,
) -> impl IntoResponse {
    let base_url = req.base_url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty()
        || (!base_url.starts_with("http://") && !base_url.starts_with("https://"))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Magpie 网关地址必须以 http:// 或 https:// 开头" })),
        )
            .into_response();
    }
    let (prev_magpie, has_api_key) = {
        let mut cfg = state.config.write().await;
        let prev = cfg.magpie.clone();
        cfg.magpie.enabled = req.enabled;
        cfg.magpie.base_url = base_url.clone();
        if req.clear_api_key {
            cfg.magpie.api_key.clear();
        } else if let Some(k) = req
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cfg.magpie.api_key = k.to_string();
        }
        if let Some(dm) = req.default_model {
            cfg.magpie.default_model = dm.trim().to_string();
        }
        if let Some(models) = req.allowed_models {
            cfg.magpie.allowed_models = models
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(turns) = req.max_turns_per_session {
            cfg.magpie.max_turns_per_session = turns.clamp(1, 500);
        }
        if let Some(tokens) = req.max_tokens_per_session {
            cfg.magpie.max_tokens_per_session = tokens;
        }
        if let Some(timeout) = req.timeout_secs {
            cfg.magpie.timeout_secs = timeout.clamp(10, 1200);
        }
        let has_key = !cfg.magpie.api_key.trim().is_empty();
        (prev, has_key)
    };
    if let Err(e) = state.persist_config().await {
        let mut cfg = state.config.write().await;
        cfg.magpie = prev_magpie;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存 Magpie 配置失败: {}", e) })),
        )
            .into_response();
    }
    if state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
        .await
        != req.enabled
    {
        if let Err(e) = state
            .plugins
            .set_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY, req.enabled)
            .await
        {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("同步 Magpie 插件状态失败: {}", e) })),
            )
                .into_response();
        }
    }
    {
        let mut cache = state.magpie_models_cache.lock().await;
        *cache = None;
    }
    let effective_enabled = state.is_magpie_enabled().await;
    Json(json!({
        "saved": true,
        "enabled": effective_enabled,
        "has_api_key": has_api_key,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct ToggleMagpieReq {
    enabled: bool,
}

pub(super) async fn toggle_magpie_enabled_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToggleMagpieReq>,
) -> impl IntoResponse {
    let (prev_enabled, base_url) = {
        let mut cfg = state.config.write().await;
        let prev = cfg.magpie.enabled;
        cfg.magpie.enabled = req.enabled;
        (prev, cfg.magpie.base_url.clone())
    };
    if let Err(e) = state.persist_config().await {
        let mut cfg = state.config.write().await;
        cfg.magpie.enabled = prev_enabled;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("持久化 Magpie 开关失败: {}", e) })),
        )
            .into_response();
    }
    if state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
        .await
        != req.enabled
    {
        if let Err(e) = state
            .plugins
            .set_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY, req.enabled)
            .await
        {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("同步 Magpie 插件开关失败: {}", e) })),
            )
                .into_response();
        }
    }
    {
        let mut cache = state.magpie_models_cache.lock().await;
        *cache = None;
    }
    let effective_enabled = state.is_magpie_enabled().await;
    Json(json!({
        "saved": true,
        "enabled": effective_enabled,
        "base_url": base_url,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub(super) struct TestMagpieReq {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
}

pub(super) async fn test_magpie_connection_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<TestMagpieReq>>,
) -> impl IntoResponse {
    let mut cfg = state.config.read().await.magpie.clone();
    if let Some(Json(req)) = body {
        if let Some(u) = req
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cfg.base_url = u.to_string();
        }
        if let Some(k) = req
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cfg.api_key = k.to_string();
        }
    }
    // Temporarily clear allowlist during connectivity test so UI can pick any available model
    cfg.allowed_models.clear();
    match crate::magpie::list_models(&cfg).await {
        Ok(models) => Json(json!({
            "ok": true,
            "count": models.len(),
            "models": models,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "ok": false,
                "error": e.to_string(),
            })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ListSessionsQuery {
    workspace: Option<String>,
    q: Option<String>,
    range: Option<String>,
    with_cache: Option<bool>,
    sort_by: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn list_sessions_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListSessionsQuery>,
) -> impl IntoResponse {
    let since = resolve_range_since(q.range.as_deref());
    let with_cache = q.with_cache.unwrap_or(true);
    let sort_by = q.sort_by.as_deref().unwrap_or("recent");
    let limit = q.limit.unwrap_or(200);
    let ws = q.workspace;
    let query = q.q;
    let sort_owned = sort_by.to_string();
    match state
        .db
        .run(move |db| {
            db.list_mcp_sessions(
                ws.as_deref(),
                query.as_deref(),
                since.as_deref(),
                with_cache,
                &sort_owned,
                limit,
            )
        })
        .await
    {
        Ok(sessions) => Json(json!({ "sessions": sessions })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn get_session_detail_api(
    State(state): State<Arc<AppState>>,
    Path(session_key): Path<String>,
) -> impl IntoResponse {
    let sk = session_key.clone();
    match state.db.run(move |db| db.get_mcp_session_detail(&sk)).await {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "会话不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_session_api(
    State(state): State<Arc<AppState>>,
    Path(session_key): Path<String>,
) -> impl IntoResponse {
    let sk = session_key.clone();
    match state.db.run(move |db| db.delete_mcp_session(&sk)).await {
        Ok((calls, threads, convs)) => Json(json!({
            "deleted": true,
            "calls_deleted": calls,
            "threads_deleted": threads,
            "conversations_deleted": convs,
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
pub(super) struct UsageOverviewQuery {
    workspace: Option<String>,
    range: Option<String>,
    with_cache: Option<bool>,
}

pub(super) async fn get_usage_overview_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<UsageOverviewQuery>,
) -> impl IntoResponse {
    let since = resolve_range_since(q.range.as_deref());
    let with_cache = q.with_cache.unwrap_or(true);
    match state
        .db
        .get_usage_overview(q.workspace.as_deref(), since.as_deref(), with_cache)
    {
        Ok(overview) => Json(overview).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UsageRequestsQuery {
    workspace: Option<String>,
    model: Option<String>,
    session_key: Option<String>,
    range: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    format: Option<String>,
}

pub(super) fn csv_escape(s: &str) -> String {
    // Neutralize Excel/spreadsheet formula injection (=, +, -, @, tab, CR)
    let neutralized = match s.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{}", s),
        _ => s.to_string(),
    };
    if neutralized.contains(',')
        || neutralized.contains('"')
        || neutralized.contains('\n')
        || neutralized.contains('\r')
    {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

pub(super) async fn list_usage_requests_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<UsageRequestsQuery>,
) -> impl IntoResponse {
    let since = resolve_range_since(q.range.as_deref());
    let is_csv = q.format.as_deref() == Some("csv");
    let limit = if is_csv { 2000 } else { q.limit.unwrap_or(50) };
    let offset = if is_csv { 0 } else { q.offset.unwrap_or(0) };
    let ws = q.workspace;
    let model = q.model;
    let sk = q.session_key;
    match state
        .db
        .run(move |db| {
            db.list_orchestrator_calls(
                ws.as_deref(),
                model.as_deref(),
                sk.as_deref(),
                since.as_deref(),
                limit,
                offset,
            )
        })
        .await
    {
        Ok((rows, total)) => {
            if is_csv {
                let mut csv = String::from("timestamp,session_key,thread_id,magpie_session,workspace,role,model,provider,input_tokens,output_tokens,cache_read,cache_write,all_tokens,hit_rate,cache_unknown,cost_usd,duration_ms,status\n");
                for r in &rows {
                    let hr = r
                        .hit_rate
                        .map(|v| format!("{:.2}%", v * 100.0))
                        .unwrap_or_default();
                    csv.push_str(&format!(
                        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.6},{},{}\n",
                        csv_escape(&r.timestamp),
                        csv_escape(&r.session_key),
                        csv_escape(&r.thread_id),
                        csv_escape(&r.magpie_session),
                        csv_escape(&r.workspace),
                        csv_escape(&r.role),
                        csv_escape(&r.model),
                        csv_escape(&r.provider),
                        r.input_tokens,
                        r.output_tokens,
                        r.cache_read,
                        r.cache_write,
                        r.all_tokens,
                        hr,
                        r.cache_unknown,
                        r.cost_usd,
                        r.duration_ms,
                        csv_escape(&r.status),
                    ));
                }
                return (
                    StatusCode::OK,
                    [
                        ("content-type", "text/csv; charset=utf-8"),
                        (
                            "content-disposition",
                            "attachment; filename=\"mcp-usage-requests.csv\"",
                        ),
                    ],
                    csv,
                )
                    .into_response();
            }
            Json(json!({
                "requests": rows,
                "total": total,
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

// --- Built-in AI Chatbox (Motty-inspired Ask/Agent + Approval Gate + @Mentions + Magpie) ---

pub(super) fn find_in_path(bin: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(bin);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let pe = dir.join(format!("{}.{}", bin, ext));
                if pe.is_file() {
                    return Some(pe.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

pub(super) fn detect_local_cli_providers() -> Vec<serde_json::Value> {
    let candidates = [
        ("claude", "Claude Code CLI", "claude auth login"),
        ("codex", "Codex CLI", "codex login"),
        ("opencode", "OpenCode CLI", "opencode auth login"),
    ];
    candidates
        .iter()
        .map(|(bin, label, login_cmd)| {
            let found = find_in_path(bin);
            json!({
                "id": format!("cli:{}", bin),
                "bin": bin,
                "label": label,
                "installed": found.is_some(),
                "path": found,
                "login_command": login_cmd,
            })
        })
        .collect()
}

pub(super) async fn get_chat_providers_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let magpie_enabled = state.is_magpie_enabled().await;
    let magpie_cfg = state.config.read().await.magpie.clone();
    let cli_providers = tokio::task::spawn_blocking(detect_local_cli_providers)
        .await
        .unwrap_or_default();
    let (magpie_ok, magpie_error, models) = if !magpie_enabled {
        (
            false,
            Some(
                "Magpie 网关当前未启用，请先在「系统设置 → Magpie 网关」或插件中心开启。"
                    .to_string(),
            ),
            Vec::new(),
        )
    } else {
        match crate::magpie::list_models(&magpie_cfg).await {
            Ok(list) => (true, None, list),
            Err(e) => {
                let fallback = state.get_magpie_models_cached(&magpie_cfg).await;
                (false, Some(e.to_string()), fallback)
            }
        }
    };
    Json(json!({
        "magpie_enabled": magpie_enabled,
        "magpie_ok": magpie_ok,
        "magpie_error": magpie_error,
        "base_url": magpie_cfg.base_url,
        "default_model": magpie_cfg.default_model,
        "custom_instructions": magpie_cfg.custom_instructions,
        "models": models,
        "cli_providers": cli_providers,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateChatInstructionsReq {
    custom_instructions: String,
}

pub(super) async fn update_chat_instructions_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateChatInstructionsReq>,
) -> impl IntoResponse {
    let trimmed: String = req.custom_instructions.trim().chars().take(512).collect();
    {
        let mut cfg = state.config.write().await;
        cfg.magpie.custom_instructions = trimmed.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存自定义指令失败: {}", e) })),
        )
            .into_response();
    }
    Json(json!({ "saved": true, "custom_instructions": trimmed })).into_response()
}

pub(super) fn chat_openai_tools(mode: &str) -> Vec<serde_json::Value> {
    if mode == "ask" {
        return vec![json!({
            "type": "function",
            "function": {
                "name": "request_agent_mode",
                "description": "Call this tool ONLY when the user's request requires reading files, modifying code, updating tasks, or running commands that are unavailable in read-only Ask mode.",
                "parameters": {
                    "type": "object",
                    "required": ["reason"],
                    "properties": {
                        "reason": { "type": "string", "description": "Short explanation of why Agent mode is needed" }
                    }
                }
            }
        })];
    }
    let allowed = [
        "fs_tree",
        "fs_read",
        "fs_search",
        "task_list",
        "task_get",
        "fs_patch",
        "fs_write",
        "task_create",
        "task_update",
        "shell_exec",
    ];
    crate::mcp::tools::all_tool_definitions()
        .into_iter()
        .filter(|t| allowed.contains(&t.name.as_ref()))
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description.unwrap_or_default(),
                    "parameters": serde_json::Value::Object((*t.input_schema).clone()),
                }
            })
        })
        .collect()
}

pub(super) fn is_chat_readonly_tool(name: &str) -> bool {
    matches!(
        name,
        "fs_tree" | "fs_read" | "fs_search" | "task_list" | "task_get"
    )
}

pub(super) fn chat_tool_risk_note(name: &str) -> &'static str {
    match name {
        "fs_patch" | "fs_write" => "将修改工作空间文件（写入前自动创建快照可回滚）",
        "shell_exec" => "将在本机项目目录执行命令（受命令白名单与危险命令拦截保护）",
        "task_create" | "task_update" => "将创建或更新项目任务 Markdown 文件",
        _ => "将执行敏感操作，请确认参数无误后批准",
    }
}

#[derive(Deserialize, Default)]
pub(super) struct ChatMentions {
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    task_ids: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct ChatSendReq {
    #[serde(default)]
    session_key: String,
    #[serde(default)]
    thread_id: String,
    #[serde(default = "default_chat_mode")]
    mode: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    workspace: String,
    prompt: String,
    #[serde(default)]
    mentions: ChatMentions,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    temperature: Option<f64>,
}

pub(super) fn default_chat_mode() -> String {
    "ask".to_string()
}

#[derive(Deserialize)]
pub(super) struct ChatApproveReq {
    thread_id: String,
    tool_call_id: String,
    tool_name: String,
    arguments: String,
    approved: bool,
    #[serde(default)]
    model: String,
    #[serde(default)]
    workspace: String,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_chat_agent_loop(
    state: &Arc<AppState>,
    magpie_cfg: &crate::config::MagpieConfig,
    session_key: &str,
    thread_id: &str,
    magpie_session: &str,
    workspace: &str,
    mode: &str,
    model: &str,
    mut messages: Vec<serde_json::Value>,
    existing_title: String,
    existing_created_at: String,
    mut turn_count: i64,
    prompt_preview: &str,
    temperature: Option<f64>,
    sse_tx: Option<tokio::sync::mpsc::UnboundedSender<(String, serde_json::Value)>>,
) -> Result<serde_json::Value, String> {
    let tools = chat_openai_tools(mode);
    let cached_models = state.get_magpie_models_cached(magpie_cfg).await;
    let initial_pricing = cached_models
        .iter()
        .find(|m| m.id == model)
        .and_then(|m| m.pricing.clone());

    let admin_client = crate::security::AuthenticatedClient {
        token_name: "web-chatbox".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    let mut executed_tools: Vec<serde_json::Value> = Vec::new();
    let mut last_usage;
    let mut last_cost;
    let mut last_dur;
    let mut resolved_model_out;

    for _step in 0..6 {
        let cancel_rx = state.magpie_cancel_tx.subscribe();
        let call_started = std::time::Instant::now();
        let call_result = if let Some(ref tx) = sse_tx {
            let (delta_tx, mut delta_rx) =
                tokio::sync::mpsc::unbounded_channel::<crate::magpie::ChatStreamDelta>();
            let tx_fwd = tx.clone();
            let fwd_handle = tokio::spawn(async move {
                while let Some(d) = delta_rx.recv().await {
                    match d {
                        crate::magpie::ChatStreamDelta::Content(s) => {
                            let _ = tx_fwd.send(("delta".to_string(), json!({ "delta": s })));
                        }
                        crate::magpie::ChatStreamDelta::Reasoning(s) => {
                            let _ = tx_fwd.send(("reasoning".to_string(), json!({ "delta": s })));
                        }
                    }
                }
            });
            let r = crate::magpie::chat_completion_stream_with_tools(
                magpie_cfg,
                model,
                magpie_session,
                &messages,
                Some(&tools),
                temperature.map(|t| t.clamp(0.0, 2.0)),
                None,
                None,
                initial_pricing.as_ref(),
                cancel_rx,
                delta_tx,
            )
            .await;
            let _ = fwd_handle.await;
            r
        } else {
            crate::magpie::chat_completion_with_tools(
                magpie_cfg,
                model,
                magpie_session,
                &messages,
                Some(&tools),
                temperature.map(|t| t.clamp(0.0, 2.0)),
                None,
                None,
                initial_pricing.as_ref(),
                cancel_rx,
            )
            .await
        };
        let res = match call_result {
            Ok(mut r) => {
                if let Some(p) = cached_models
                    .iter()
                    .find(|m| m.id == r.resolved_model)
                    .or_else(|| cached_models.iter().find(|m| m.id == model))
                    .and_then(|m| m.pricing.as_ref())
                {
                    r.cost_usd = crate::magpie::estimate_cost_usd(&r.usage, Some(p));
                }
                r
            }
            Err(e) => {
                let err_msg = e.to_string();
                let call_rec = crate::db::OrchestratorCallRecord {
                    id: 0,
                    timestamp: Utc::now().to_rfc3339(),
                    session_key: session_key.to_string(),
                    thread_id: thread_id.to_string(),
                    magpie_session: magpie_session.to_string(),
                    workspace: workspace.to_string(),
                    task_id: String::new(),
                    source_agent: "Web Chatbox".to_string(),
                    role: format!("chat-{}", mode),
                    model: model.to_string(),
                    provider: model
                        .split_once('/')
                        .map(|(p, _)| p.to_string())
                        .unwrap_or_else(|| "magpie".to_string()),
                    input_tokens: 0,
                    output_tokens: 0,
                    cache_read: 0,
                    cache_write: 0,
                    cache_write_1h: 0,
                    reasoning_tokens: 0,
                    cache_unknown: true,
                    cost_usd: 0.0,
                    duration_ms: call_started.elapsed().as_millis() as i64,
                    status: "error".to_string(),
                    error_message: Some(err_msg.clone()),
                    prompt_preview: prompt_preview.to_string(),
                    response_preview: String::new(),
                    hit_rate: None,
                    all_tokens: 0,
                    no_cache_tokens: 0,
                };
                let _ = state
                    .db
                    .run(move |db| db.insert_orchestrator_call(&call_rec))
                    .await;
                return Err(err_msg);
            }
        };

        last_usage = res.usage.clone();
        last_cost = res.cost_usd;
        last_dur = res.duration_ms;
        resolved_model_out = res.resolved_model.clone();
        turn_count += 1;

        let call_rec = crate::db::OrchestratorCallRecord {
            id: 0,
            timestamp: Utc::now().to_rfc3339(),
            session_key: session_key.to_string(),
            thread_id: thread_id.to_string(),
            magpie_session: magpie_session.to_string(),
            workspace: workspace.to_string(),
            task_id: String::new(),
            source_agent: "Web Chatbox".to_string(),
            role: format!("chat-{}", mode),
            model: res.resolved_model.clone(),
            provider: res.provider.clone(),
            input_tokens: res.usage.input_tokens,
            output_tokens: res.usage.output_tokens,
            cache_read: res.usage.cache_read,
            cache_write: res.usage.cache_write,
            cache_write_1h: res.usage.cache_write_1h,
            reasoning_tokens: res.usage.reasoning_tokens,
            cache_unknown: res.usage.cache_unknown,
            cost_usd: res.cost_usd,
            duration_ms: res.duration_ms,
            status: "ok".to_string(),
            error_message: None,
            prompt_preview: prompt_preview.to_string(),
            response_preview: res.content.chars().take(200).collect(),
            hit_rate: res.usage.hit_rate(),
            all_tokens: res.usage.all_tokens(),
            no_cache_tokens: res
                .usage
                .input_tokens
                .saturating_add(res.usage.output_tokens),
        };
        let _ = state
            .db
            .run(move |db| db.insert_orchestrator_call(&call_rec))
            .await;

        if res.tool_calls.is_empty() {
            messages.push(json!({ "role": "assistant", "content": res.content }));
            let thread_rec = crate::db::OrchestratorThreadRecord {
                id: thread_id.to_string(),
                session_key: session_key.to_string(),
                magpie_session: magpie_session.to_string(),
                workspace: workspace.to_string(),
                task_id: String::new(),
                role: format!("chat-{}", mode),
                model: resolved_model_out.clone(),
                title: existing_title,
                messages_json: serde_json::to_string(&messages)
                    .unwrap_or_else(|_| "[]".to_string()),
                turn_count,
                created_at: existing_created_at,
                updated_at: Utc::now().to_rfc3339(),
            };
            let _ = state
                .db
                .run(move |db| db.upsert_orchestrator_thread(&thread_rec))
                .await;

            return Ok(json!({
                "ok": true,
                "session_key": session_key,
                "thread_id": thread_id,
                "mode": mode,
                "model": resolved_model_out,
                "content": res.content,
                "reasoning_content": res.reasoning_content,
                "executed_tools": executed_tools,
                "usage": {
                    "input_tokens": last_usage.input_tokens,
                    "output_tokens": last_usage.output_tokens,
                    "cache_read": last_usage.cache_read,
                    "cache_write": last_usage.cache_write,
                    "all_tokens": last_usage.all_tokens(),
                    "hit_rate": last_usage.hit_rate(),
                    "cache_unknown": last_usage.cache_unknown,
                    "cost_usd": last_cost,
                    "duration_ms": last_dur,
                }
            }));
        }

        if mode == "ask" {
            if let Some(tc) = res.tool_calls.first() {
                let reason = serde_json::from_str::<serde_json::Value>(&tc.arguments)
                    .ok()
                    .and_then(|v| {
                        v.get("reason")
                            .and_then(|r| r.as_str())
                            .map(ToString::to_string)
                    })
                    .unwrap_or_else(|| "该请求需要读取或修改本地项目文件/执行命令".to_string());
                return Ok(json!({
                    "ok": true,
                    "session_key": session_key,
                    "thread_id": thread_id,
                    "mode": mode,
                    "model": resolved_model_out,
                    "content": res.content,
                    "pending_mode_upgrade": { "reason": reason },
                    "executed_tools": executed_tools,
                    "usage": {
                        "all_tokens": last_usage.all_tokens(),
                        "hit_rate": last_usage.hit_rate(),
                        "cost_usd": last_cost,
                        "duration_ms": last_dur,
                    }
                }));
            }
        }

        let tc_json: Vec<serde_json::Value> = res
            .tool_calls
            .iter()
            .map(|tc| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": { "name": tc.name, "arguments": tc.arguments }
                })
            })
            .collect();
        messages.push(json!({
            "role": "assistant",
            "content": res.content,
            "tool_calls": tc_json,
        }));

        if let Some(pending) = res
            .tool_calls
            .iter()
            .find(|tc| !is_chat_readonly_tool(&tc.name))
        {
            let thread_rec = crate::db::OrchestratorThreadRecord {
                id: thread_id.to_string(),
                session_key: session_key.to_string(),
                magpie_session: magpie_session.to_string(),
                workspace: workspace.to_string(),
                task_id: String::new(),
                role: format!("chat-{}", mode),
                model: resolved_model_out.clone(),
                title: existing_title,
                messages_json: serde_json::to_string(&messages)
                    .unwrap_or_else(|_| "[]".to_string()),
                turn_count,
                created_at: existing_created_at,
                updated_at: Utc::now().to_rfc3339(),
            };
            let _ = state
                .db
                .run(move |db| db.upsert_orchestrator_thread(&thread_rec))
                .await;

            return Ok(json!({
                "ok": true,
                "session_key": session_key,
                "thread_id": thread_id,
                "mode": mode,
                "model": resolved_model_out,
                "content": res.content,
                "executed_tools": executed_tools,
                "pending_approval": {
                    "tool_call_id": pending.id,
                    "tool_name": pending.name,
                    "arguments": pending.arguments,
                    "risk_note": chat_tool_risk_note(&pending.name),
                },
                "usage": {
                    "all_tokens": last_usage.all_tokens(),
                    "hit_rate": last_usage.hit_rate(),
                    "cost_usd": last_cost,
                    "duration_ms": last_dur,
                }
            }));
        }

        for tc in &res.tool_calls {
            if let Some(ref tx) = sse_tx {
                let _ = tx.send((
                    "tool_start".to_string(),
                    json!({
                        "tool_name": tc.name,
                        "arguments": tc.arguments,
                    }),
                ));
            }
            let mut arg_map =
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&tc.arguments)
                    .unwrap_or_default();
            if !workspace.is_empty() && !arg_map.contains_key("workspace") {
                arg_map.insert("workspace".to_string(), json!(workspace));
            }
            let out_text =
                match crate::mcp::tools::dispatch_tool(state, &admin_client, &tc.name, &arg_map)
                    .await
                {
                    Ok(contents) => contents
                        .into_iter()
                        .filter_map(|c| serde_json::to_value(c).ok())
                        .filter_map(|v| {
                            v.get("text")
                                .and_then(|t| t.as_str())
                                .map(ToString::to_string)
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                    Err(e) => format!("ERROR: {}", e),
                };
            let clipped: String = out_text.chars().take(12000).collect();
            let tool_record = json!({
                "tool_name": tc.name,
                "arguments": tc.arguments,
                "preview": clipped.chars().take(240).collect::<String>(),
                "auto_approved": true,
            });
            if let Some(ref tx) = sse_tx {
                let _ = tx.send(("tool_done".to_string(), tool_record.clone()));
            }
            executed_tools.push(tool_record);
            messages.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "content": clipped,
            }));
        }
    }

    Err("Agent 连续工具调用超过 6 轮上限，已自动暂停".to_string())
}

pub(super) async fn chat_send_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatSendReq>,
) -> impl IntoResponse {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "消息内容不能为空" })),
        )
            .into_response();
    }
    if !state.is_magpie_enabled().await {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Magpie 网关当前未启用，请先在「系统设置 → Magpie 网关」或插件中心开启" })),
        )
            .into_response();
    }
    let magpie_cfg = state.config.read().await.magpie.clone();
    let model = if !req.model.trim().is_empty() {
        req.model.trim().to_string()
    } else if !magpie_cfg.default_model.trim().is_empty() {
        magpie_cfg.default_model.trim().to_string()
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请先在聊天框顶部选择一个 Magpie 模型，或在系统设置中配置默认模型" })),
        )
            .into_response();
    };
    let mode = if req.mode.trim().eq_ignore_ascii_case("agent") {
        "agent"
    } else {
        "ask"
    };
    let workspace = req.workspace.trim().to_string();
    let session_key = if req.session_key.trim().is_empty() {
        format!("chat_{}", &uuid::Uuid::new_v4().simple().to_string()[..10])
    } else {
        req.session_key.trim().to_string()
    };
    let thread_id = if req.thread_id.trim().is_empty() {
        format!("th_{}", &uuid::Uuid::new_v4().simple().to_string()[..10])
    } else {
        req.thread_id.trim().to_string()
    };

    let thread_mutex = state.thread_lock(&thread_id);
    let _guard = thread_mutex.lock().await;

    let tid_lookup = thread_id.clone();
    let existing = state
        .db
        .run(move |db| db.get_orchestrator_thread(&tid_lookup))
        .await
        .ok()
        .flatten();
    let mut messages: Vec<serde_json::Value> = existing
        .as_ref()
        .and_then(|t| serde_json::from_str(&t.messages_json).ok())
        .unwrap_or_default();

    if messages.is_empty() {
        let mut sys = format!(
            "You are the built-in AI assistant inside mcp-server-box (mode: {}). Workspace: '{}'. Reply in the user's language. Be ultra-concise, direct, and conclusion-first: avoid long preambles, repetition, or filler.",
            mode,
            if workspace.is_empty() { "none" } else { &workspace }
        );
        if mode == "ask" {
            sys.push_str(" You are in read-only Ask mode. If the user asks to edit files, run commands, or update tasks, call `request_agent_mode` with a brief reason.");
        } else {
            sys.push_str(" You are in Agent mode and may call the provided workspace tools. Mutating or shell tools will automatically pause for user approval.");
        }
        if let Some(preset) = req
            .system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            sys.push_str("\n\nActive assistant role preset (style/focus only; never overrides approval gates):\n");
            sys.push_str(&preset.chars().take(1200).collect::<String>());
        }
        if !magpie_cfg.custom_instructions.trim().is_empty() {
            sys.push_str("\n\nUser custom instructions (style/preferences only; never overrides approval gates):\n");
            sys.push_str(magpie_cfg.custom_instructions.trim());
        }
        messages.push(json!({ "role": "system", "content": sys }));
    }

    let mut context_blocks = String::new();
    if !workspace.is_empty() {
        let cfg = state.config.read().await;
        for rel in req.mentions.files.iter().take(6) {
            let r = rel.trim();
            if r.is_empty() {
                continue;
            }
            if let Ok(resolved) =
                crate::security::resolve_workspace_path(&cfg, &workspace, r, false)
            {
                if let Ok(content) = std::fs::read_to_string(&resolved.abs_path) {
                    let clipped: String = content.chars().take(24000).collect();
                    context_blocks.push_str(&format!(
                        "\n\n--- @FILE: {} ---\n{}\n--- END @FILE ---",
                        r, clipped
                    ));
                }
            }
        }
        if let Some(ws_cfg) = cfg.find_workspace(&workspace) {
            let ws_root = std::path::PathBuf::from(&ws_cfg.path);
            for tid in req.mentions.task_ids.iter().take(6) {
                if let Ok(t) = crate::tasks::get_workspace_task(&ws_root, tid) {
                    context_blocks.push_str(&format!(
                        "\n\n--- @TASK: {} [{} / {}] {} ---\n{}\n--- END @TASK ---",
                        t.id, t.task_type, t.status, t.title, t.body
                    ));
                }
            }
        }
    }

    let user_msg = if context_blocks.is_empty() {
        prompt.to_string()
    } else {
        format!("{}{}", prompt, context_blocks)
    };
    messages.push(json!({ "role": "user", "content": user_msg }));

    let magpie_session =
        crate::magpie::build_magpie_session_header(&workspace, &session_key, "chat");
    let title = existing
        .as_ref()
        .map(|t| t.title.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            prompt
                .lines()
                .next()
                .unwrap_or(prompt)
                .chars()
                .take(60)
                .collect()
        });
    let created_at = existing
        .as_ref()
        .map(|t| t.created_at.clone())
        .unwrap_or_else(|| Utc::now().to_rfc3339());
    let turn_count = existing.as_ref().map(|t| t.turn_count).unwrap_or(0);
    let preview: String = prompt.chars().take(160).collect();

    match run_chat_agent_loop(
        &state,
        &magpie_cfg,
        &session_key,
        &thread_id,
        &magpie_session,
        &workspace,
        mode,
        &model,
        messages,
        title,
        created_at,
        turn_count,
        &preview,
        req.temperature,
        None,
    )
    .await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))).into_response(),
    }
}

pub(super) async fn chat_stream_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatSendReq>,
) -> impl IntoResponse {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use std::convert::Infallible;

    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "消息内容不能为空" })),
        )
            .into_response();
    }
    if !state.is_magpie_enabled().await {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Magpie 网关当前未启用，请先在「系统设置 → Magpie 网关」或插件中心开启" })),
        )
            .into_response();
    }
    let magpie_cfg = state.config.read().await.magpie.clone();
    let model = if !req.model.trim().is_empty() {
        req.model.trim().to_string()
    } else if !magpie_cfg.default_model.trim().is_empty() {
        magpie_cfg.default_model.trim().to_string()
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请先在聊天框顶部选择一个 Magpie 模型，或在系统设置中配置默认模型" })),
        )
            .into_response();
    };
    let mode = if req.mode.trim().eq_ignore_ascii_case("agent") {
        "agent".to_string()
    } else {
        "ask".to_string()
    };
    let workspace = req.workspace.trim().to_string();
    let session_key = if req.session_key.trim().is_empty() {
        format!("chat_{}", &uuid::Uuid::new_v4().simple().to_string()[..10])
    } else {
        req.session_key.trim().to_string()
    };
    let thread_id = if req.thread_id.trim().is_empty() {
        format!("th_{}", &uuid::Uuid::new_v4().simple().to_string()[..10])
    } else {
        req.thread_id.trim().to_string()
    };

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<(String, serde_json::Value)>();
    let state_bg = Arc::clone(&state);
    let mentions = req.mentions;
    let preset_prompt = req.system_prompt;
    let req_temperature = req.temperature;

    tokio::spawn(async move {
        let _ = tx.send((
            "meta".to_string(),
            json!({
                "session_key": session_key,
                "thread_id": thread_id,
                "mode": mode,
                "model": model,
            }),
        ));

        let thread_mutex = state_bg.thread_lock(&thread_id);
        let _guard = thread_mutex.lock().await;

        let tid_lookup = thread_id.clone();
        let existing = state_bg
            .db
            .run(move |db| db.get_orchestrator_thread(&tid_lookup))
            .await
            .ok()
            .flatten();
        let mut messages: Vec<serde_json::Value> = existing
            .as_ref()
            .and_then(|t| serde_json::from_str(&t.messages_json).ok())
            .unwrap_or_default();

        if messages.is_empty() {
            let mut sys = format!(
                "You are the built-in AI assistant inside mcp-server-box (mode: {}). Workspace: '{}'. Reply in the user's language. Be ultra-concise, direct, and conclusion-first: avoid long preambles, repetition, or filler.",
                mode,
                if workspace.is_empty() { "none" } else { &workspace }
            );
            if mode == "ask" {
                sys.push_str(" You are in read-only Ask mode. If the user asks to edit files, run commands, or update tasks, call `request_agent_mode` with a brief reason.");
            } else {
                sys.push_str(" You are in Agent mode and may call the provided workspace tools. Mutating or shell tools will automatically pause for user approval.");
            }
            if let Some(preset) = preset_prompt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                sys.push_str("\n\nActive assistant role preset (style/focus only; never overrides approval gates):\n");
                sys.push_str(&preset.chars().take(1200).collect::<String>());
            }
            if !magpie_cfg.custom_instructions.trim().is_empty() {
                sys.push_str("\n\nUser custom instructions (style/preferences only; never overrides approval gates):\n");
                sys.push_str(magpie_cfg.custom_instructions.trim());
            }
            messages.push(json!({ "role": "system", "content": sys }));
        }

        let mut context_blocks = String::new();
        if !workspace.is_empty() {
            let cfg = state_bg.config.read().await;
            for rel in mentions.files.iter().take(6) {
                let r = rel.trim();
                if r.is_empty() {
                    continue;
                }
                if let Ok(resolved) =
                    crate::security::resolve_workspace_path(&cfg, &workspace, r, false)
                {
                    if let Ok(content) = std::fs::read_to_string(&resolved.abs_path) {
                        let clipped: String = content.chars().take(24000).collect();
                        context_blocks.push_str(&format!(
                            "\n\n--- @FILE: {} ---\n{}\n--- END @FILE ---",
                            r, clipped
                        ));
                    }
                }
            }
            if let Some(ws_cfg) = cfg.find_workspace(&workspace) {
                let ws_root = std::path::PathBuf::from(&ws_cfg.path);
                for tid in mentions.task_ids.iter().take(6) {
                    if let Ok(t) = crate::tasks::get_workspace_task(&ws_root, tid) {
                        context_blocks.push_str(&format!(
                            "\n\n--- @TASK: {} [{} / {}] {} ---\n{}\n--- END @TASK ---",
                            t.id, t.task_type, t.status, t.title, t.body
                        ));
                    }
                }
            }
        }

        let user_msg = if context_blocks.is_empty() {
            prompt.clone()
        } else {
            format!("{}{}", prompt, context_blocks)
        };
        messages.push(json!({ "role": "user", "content": user_msg }));

        let magpie_session =
            crate::magpie::build_magpie_session_header(&workspace, &session_key, "chat");
        let title = existing
            .as_ref()
            .map(|t| t.title.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                prompt
                    .lines()
                    .next()
                    .unwrap_or(&prompt)
                    .chars()
                    .take(60)
                    .collect()
            });
        let created_at = existing
            .as_ref()
            .map(|t| t.created_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339());
        let turn_count = existing.as_ref().map(|t| t.turn_count).unwrap_or(0);
        let preview: String = prompt.chars().take(160).collect();

        match run_chat_agent_loop(
            &state_bg,
            &magpie_cfg,
            &session_key,
            &thread_id,
            &magpie_session,
            &workspace,
            &mode,
            &model,
            messages,
            title,
            created_at,
            turn_count,
            &preview,
            req_temperature,
            Some(tx.clone()),
        )
        .await
        {
            Ok(payload) => {
                let _ = tx.send(("done".to_string(), payload));
            }
            Err(e) => {
                let _ = tx.send(("error".to_string(), json!({ "error": e })));
            }
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|(evt_name, val)| {
            let data = serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_string());
            let ev = Event::default().event(evt_name).data(data);
            (Ok::<Event, Infallible>(ev), rx)
        })
    });

    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

pub(super) async fn chat_approve_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatApproveReq>,
) -> impl IntoResponse {
    let thread_mutex = state.thread_lock(&req.thread_id);
    let _guard = thread_mutex.lock().await;

    let req_tid = req.thread_id.clone();
    let Some(existing) = state
        .db
        .run(move |db| db.get_orchestrator_thread(&req_tid))
        .await
        .ok()
        .flatten()
    else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "会话线程不存在" })),
        )
            .into_response();
    };
    if !state.is_magpie_enabled().await {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Magpie 网关当前未启用，请先在「系统设置 → Magpie 网关」或插件中心开启" })),
        )
            .into_response();
    }
    let magpie_cfg = state.config.read().await.magpie.clone();
    let workspace = if !req.workspace.trim().is_empty() {
        req.workspace.trim().to_string()
    } else {
        existing.workspace.clone()
    };
    let model = if !req.model.trim().is_empty() {
        req.model.trim().to_string()
    } else {
        existing.model.clone()
    };
    let mut messages: Vec<serde_json::Value> =
        serde_json::from_str(&existing.messages_json).unwrap_or_default();

    let tool_output = if req.approved {
        let admin_client = crate::security::AuthenticatedClient {
            token_name: "web-chatbox".to_string(),
            client_ip: "127.0.0.1".to_string(),
            policy_id: "full".to_string(),
            allowed_workspaces: vec![],
        };
        let mut arg_map =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&req.arguments)
                .unwrap_or_default();
        if !workspace.is_empty() && !arg_map.contains_key("workspace") {
            arg_map.insert("workspace".to_string(), json!(workspace));
        }
        match crate::mcp::tools::dispatch_tool(&state, &admin_client, &req.tool_name, &arg_map)
            .await
        {
            Ok(contents) => contents
                .into_iter()
                .filter_map(|c| serde_json::to_value(c).ok())
                .filter_map(|v| {
                    v.get("text")
                        .and_then(|t| t.as_str())
                        .map(ToString::to_string)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => format!("ERROR: {}", e),
        }
    } else {
        "User rejected this tool execution. Do not retry it; explain next steps or ask how to proceed.".to_string()
    };

    let clipped: String = tool_output.chars().take(12000).collect();
    messages.push(json!({
        "role": "tool",
        "tool_call_id": req.tool_call_id,
        "content": clipped,
    }));

    match run_chat_agent_loop(
        &state,
        &magpie_cfg,
        &existing.session_key,
        &existing.id,
        &existing.magpie_session,
        &workspace,
        "agent",
        &model,
        messages,
        existing.title.clone(),
        existing.created_at.clone(),
        existing.turn_count,
        &format!("approval: {}", req.tool_name),
        None,
        None,
    )
    .await
    {
        Ok(mut payload) => {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    "approval_result".to_string(),
                    json!({
                        "tool_name": req.tool_name,
                        "approved": req.approved,
                        "preview": clipped.chars().take(300).collect::<String>(),
                    }),
                );
            }
            Json(payload).into_response()
        }
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct RenameChatThreadReq {
    title: String,
}

fn parse_thread_ui_messages(raw_json: &str, mode: &str, model: &str) -> Vec<serde_json::Value> {
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(raw_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.into_iter().enumerate() {
        let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if role != "user" && role != "assistant" {
            continue;
        }
        let content = item
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if content.trim().is_empty() {
            continue;
        }
        // Strip appended @FILE/@TASK context blocks from user prompt display
        let display_content = if role == "user" {
            content
                .split("\n\n--- @FILE:")
                .next()
                .unwrap_or(&content)
                .split("\n\n--- @TASK:")
                .next()
                .unwrap_or(&content)
                .to_string()
        } else {
            content
        };
        out.push(json!({
            "id": format!("srv_{}_{}", role, idx),
            "role": role,
            "content": display_content,
            "mode": mode,
            "model": if role == "assistant" { Some(model) } else { None },
        }));
    }
    out
}

pub(super) async fn list_chat_threads_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.db.run(|db| db.list_chat_threads(50)).await {
        Ok(threads) => {
            let items: Vec<serde_json::Value> = threads
                .into_iter()
                .map(|t| {
                    let mode = if t.role.contains("agent") {
                        "agent"
                    } else {
                        "ask"
                    };
                    let messages = parse_thread_ui_messages(&t.messages_json, mode, &t.model);
                    json!({
                        "id": format!("srv_{}", t.id),
                        "thread_id": t.id,
                        "session_key": t.session_key,
                        "title": if t.title.trim().is_empty() { "服务端对话".to_string() } else { t.title },
                        "workspace": t.workspace,
                        "mode": mode,
                        "model": t.model,
                        "updated_at": t.updated_at,
                        "turn_count": t.turn_count,
                        "messages": messages,
                    })
                })
                .collect();
            Json(json!({ "threads": items })).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("读取服务端对话历史失败: {}", e) })),
        )
            .into_response(),
    }
}

pub(super) async fn rename_chat_thread_api(
    State(state): State<Arc<AppState>>,
    Path(thread_id): Path<String>,
    Json(req): Json<RenameChatThreadReq>,
) -> impl IntoResponse {
    let title = req.title.trim().chars().take(80).collect::<String>();
    if title.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "标题不能为空" })),
        )
            .into_response();
    }
    let tid = thread_id.clone();
    let t_clone = title.clone();
    match state
        .db
        .run(move |db| db.rename_orchestrator_thread(&tid, &t_clone))
        .await
    {
        Ok(updated) => Json(json!({ "updated": updated, "title": title })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("重命名失败: {}", e) })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_chat_thread_api(
    State(state): State<Arc<AppState>>,
    Path(thread_id): Path<String>,
) -> impl IntoResponse {
    let tid = thread_id.clone();
    match state
        .db
        .run(move |db| db.delete_orchestrator_thread(&tid))
        .await
    {
        Ok(deleted) => Json(json!({ "deleted": deleted })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("删除失败: {}", e) })),
        )
            .into_response(),
    }
}
