use super::*;

pub(super) async fn get_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (bind, mode, kill_switch, workspace_count, active_token_count, tunnel_auto_start) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.security.mode,
            cfg.security.kill_switch,
            cfg.workspaces.len(),
            cfg.tokens.iter().filter(|t| !t.revoked).count(),
            cfg.tunnel.auto_start,
        )
    };
    let procs = state.proc_pool.list_processes().await;
    let running_procs = procs.iter().filter(|p| p.status == "running").count();
    let (tunnel_running, tunnel_public_url, tunnel_state) = state.tunnel.try_cached_tray_info();
    let plugins_list = state.plugins.list_plugins().await;
    let enabled_plugins: Vec<String> = plugins_list
        .iter()
        .filter(|p| p.enabled)
        .map(|p| p.id.clone())
        .collect();
    let one_hour_ago = (Utc::now() - Duration::hours(1)).to_rfc3339();
    let db = Arc::clone(&state.db);
    let recent_blocked_count = tokio::task::spawn_blocking(move || {
        db.count_recent_blocked_audits(&one_hour_ago).unwrap_or(0)
    })
    .await
    .unwrap_or(0);
    let restart_required = bind != state.active_bind;
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "dev_mode": crate::is_dev_mode(),
        "bind": bind,
        "active_bind": state.active_bind,
        "restart_required": restart_required,
        "started_at": state.started_at.to_rfc3339(),
        "uptime_secs": (Utc::now() - state.started_at).num_seconds(),
        "mode": mode,
        "kill_switch": kill_switch,
        "workspace_count": workspace_count,
        "active_token_count": active_token_count,
        "running_processes": running_procs,
        "recent_blocked_count": recent_blocked_count,
        "enabled_plugins": enabled_plugins,
        "plugin_count": plugins_list.len(),
        "tunnel": {
            "running": tunnel_running,
            "auto_start": tunnel_auto_start,
            "public_url": tunnel_public_url,
            "tunnel_state": tunnel_state,
        }
    }))
}

#[derive(Deserialize)]
pub(super) struct ModeReq {
    mode: SecurityMode,
}

pub(super) async fn set_mode(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ModeReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        cfg.security.mode = req.mode;
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "mode": req.mode })).into_response()
}

#[derive(Deserialize)]
pub(super) struct KillSwitchReq {
    enabled: bool,
}

pub(super) async fn set_kill_switch(
    State(state): State<Arc<AppState>>,
    Json(req): Json<KillSwitchReq>,
) -> impl IntoResponse {
    match state.trigger_kill_switch(req.enabled).await {
        Ok(killed) => Json(json!({
            "kill_switch": req.enabled,
            "killed_processes": killed
        }))
        .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_processes(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let list = state.proc_pool.list_processes().await;
    Json(list)
}

pub(super) async fn stop_process(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.proc_pool.stop_process(&id).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn list_inflight_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let items = state.inflight.list();
    let cooldowns = state.cooldowns.list_active();
    Json(json!({
        "items": items,
        "count": items.len(),
        "cooldowns": cooldowns,
    }))
}

pub(super) async fn cancel_inflight_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.inflight.cancel(&id) {
        crate::inflight::CancelOutcome::Cancelled => {
            Json(json!({ "cancelled": true, "already_cancelling": false, "id": id })).into_response()
        }
        crate::inflight::CancelOutcome::AlreadyCancelling => {
            Json(json!({ "cancelled": true, "already_cancelling": true, "id": id })).into_response()
        }
        crate::inflight::CancelOutcome::NotFound => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("in-flight request '{}' not found or already finished", id) })),
        )
            .into_response(),
    }
}

pub(super) async fn list_workspaces(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(cfg.workspaces.clone())
}

pub(super) async fn add_workspace(
    State(state): State<Arc<AppState>>,
    Json(mut ws): Json<WorkspaceConfig>,
) -> impl IntoResponse {
    ws.name = ws.name.trim().to_string();
    ws.path = normalize_display_path(&ws.path);
    ws.description = ws.description.trim().to_string();
    ws.aliases = ws
        .aliases
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if ws.name.is_empty() || ws.path.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "name and path are required" })),
        )
            .into_response();
    }
    {
        let mut cfg = state.config.write().await;
        if cfg.workspaces.iter().any(|w| w.name == ws.name) {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("workspace '{}' already exists", ws.name) })),
            )
                .into_response();
        }
        cfg.workspaces.push(ws.clone());
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    (StatusCode::CREATED, Json(ws)).into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateWorkspaceReq {
    path: Option<String>,
    permission: Option<WorkspacePermission>,
    description: Option<String>,
    aliases: Option<Vec<String>>,
}

pub(super) async fn update_workspace(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<UpdateWorkspaceReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let Some(ws) = cfg.workspaces.iter_mut().find(|w| w.name == name) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "workspace not found" })),
            )
                .into_response();
        };
        if let Some(p) = req.path {
            ws.path = normalize_display_path(&p);
        }
        if let Some(perm) = req.permission {
            ws.permission = perm;
        }
        if let Some(desc) = req.description {
            ws.description = desc.trim().to_string();
        }
        if let Some(aliases) = req.aliases {
            ws.aliases = aliases
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        ws.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(updated).into_response()
}

pub(super) async fn delete_workspace(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.workspaces.len();
        cfg.workspaces.retain(|w| w.name != name);
        if cfg.workspaces.len() == before {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "workspace not found" })),
            )
                .into_response();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "deleted": name })).into_response()
}

pub(super) async fn get_mcpignore(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let ws_path = {
        let cfg = state.config.read().await;
        cfg.workspaces
            .iter()
            .find(|w| w.name == name)
            .map(|w| w.path.clone())
    };
    let Some(path) = ws_path else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "workspace not found" })),
        )
            .into_response();
    };
    let file = std::path::Path::new(&path).join(".mcpignore");
    let content = std::fs::read_to_string(&file).unwrap_or_default();
    Json(json!({ "workspace": name, "content": content })).into_response()
}

#[derive(Deserialize)]
pub(super) struct McpIgnoreReq {
    content: String,
}

pub(super) async fn put_mcpignore(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<McpIgnoreReq>,
) -> impl IntoResponse {
    let ws_path = {
        let cfg = state.config.read().await;
        cfg.workspaces
            .iter()
            .find(|w| w.name == name)
            .map(|w| w.path.clone())
    };
    let Some(path) = ws_path else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "workspace not found" })),
        )
            .into_response();
    };
    let file = std::path::Path::new(&path).join(".mcpignore");
    if let Err(e) = std::fs::write(&file, &req.content) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "workspace": name, "saved": true })).into_response()
}

#[derive(Serialize)]
pub(super) struct PoliciesOverviewDto {
    policies: Vec<PolicyProfile>,
    max_output_bytes: usize,
    shell_timeout_secs: u64,
    blocked_command_patterns: Vec<String>,
}

pub(super) async fn list_policies(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(PoliciesOverviewDto {
        policies: cfg.policies.clone(),
        max_output_bytes: cfg.security.max_output_bytes,
        shell_timeout_secs: cfg.security.shell_timeout_secs,
        blocked_command_patterns: cfg.security.blocked_command_patterns.clone(),
    })
}

#[derive(Deserialize)]
pub(super) struct UpdatePolicyReq {
    name: Option<String>,
    description: Option<String>,
    enabled_tools: BTreeMap<String, bool>,
    shell_whitelist: Vec<String>,
    proc_whitelist: Vec<String>,
    #[serde(default)]
    allowed_apps: Option<Vec<crate::config::AllowedAppEntry>>,
    #[serde(default)]
    allowed_services: Option<Vec<String>>,
    #[serde(default)]
    desktop_policy: Option<DesktopPolicy>,
    #[serde(default)]
    default_upstream_mode: Option<UpstreamPolicyMode>,
    #[serde(default)]
    upstream_rules: Option<BTreeMap<String, UpstreamPolicyRule>>,
}

pub(super) async fn update_policy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePolicyReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let Some(p) = cfg.policies.iter_mut().find(|p| p.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "policy not found" })),
            )
                .into_response();
        };
        if let Some(n) = req.name {
            p.name = n;
        }
        if let Some(d) = req.description {
            p.description = d;
        }
        p.enabled_tools = req.enabled_tools;
        p.shell_whitelist = req.shell_whitelist;
        p.proc_whitelist = req.proc_whitelist;
        if let Some(apps) = req.allowed_apps {
            p.allowed_apps = apps;
        }
        if let Some(svcs) = req.allowed_services {
            p.allowed_services = svcs;
        }
        if let Some(dp) = req.desktop_policy {
            p.desktop_policy = dp;
        }
        if let Some(mode) = req.default_upstream_mode {
            p.default_upstream_mode = mode;
        }
        if let Some(rules) = req.upstream_rules {
            p.upstream_rules = rules;
        }
        p.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(updated).into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateLimitsReq {
    max_output_bytes: usize,
    shell_timeout_secs: u64,
    #[serde(default)]
    blocked_command_patterns: Option<Vec<String>>,
}

pub(super) async fn update_limits(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateLimitsReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        cfg.security.max_output_bytes = req.max_output_bytes.clamp(1024, 512 * 1024);
        cfg.security.shell_timeout_secs = req.shell_timeout_secs.clamp(1, 300);
        if let Some(patterns) = req.blocked_command_patterns {
            cfg.security.blocked_command_patterns = patterns
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "saved": true })).into_response()
}

#[derive(Serialize)]
pub(super) struct TokenView {
    id: String,
    name: String,
    app_name: String,
    account: String,
    token_prefix: String,
    token: Option<String>,
    policy_id: String,
    allowed_workspaces: Vec<String>,
    created_at: String,
    expires_at: Option<String>,
    ip_whitelist: Vec<String>,
    tool_profile: String,
    allow_url_token: bool,
    allow_basic_auth: bool,
    revoked: bool,
    last_used_at: Option<String>,
    today_calls: i64,
    total_calls: i64,
}

pub(super) async fn list_tokens(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let today_start = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.with_timezone(&chrono::Utc).to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT00:00:00Z").to_string());
    let today_start_db = today_start.clone();
    let usage_map = state
        .db
        .run(move |db| Ok(db.get_token_usage_stats(&today_start_db)))
        .await
        .unwrap_or_default();
    let cfg = state.config.read().await;
    let views: Vec<TokenView> = cfg
        .tokens
        .iter()
        .map(|t| {
            let (last_used_at, today_calls, total_calls) =
                usage_map.get(&t.name).cloned().unwrap_or((None, 0, 0));
            TokenView {
                id: t.id.clone(),
                name: t.name.clone(),
                app_name: t.app_name.clone(),
                account: t.account.clone(),
                token_prefix: t.token_prefix.clone(),
                token: t.token_value.clone(),
                policy_id: t.policy_id.clone(),
                allowed_workspaces: t.allowed_workspaces.clone(),
                created_at: t.created_at.to_rfc3339(),
                expires_at: t.expires_at.map(|e| e.to_rfc3339()),
                ip_whitelist: t.ip_whitelist.clone(),
                tool_profile: t.tool_profile.clone(),
                allow_url_token: t.allow_url_token,
                allow_basic_auth: t.allow_basic_auth,
                revoked: t.revoked,
                last_used_at,
                today_calls,
                total_calls,
            }
        })
        .collect();
    Json(views)
}

#[derive(Deserialize)]
pub(super) struct CreateTokenReq {
    name: String,
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    account: String,
    #[serde(default = "default_low")]
    policy_id: String,
    #[serde(default)]
    allowed_workspaces: Vec<String>,
    expires_in_days: Option<i64>,
    #[serde(default)]
    ip_whitelist: Vec<String>,
    #[serde(default)]
    tool_profile: String,
    #[serde(default)]
    allow_url_token: bool,
    #[serde(default)]
    allow_basic_auth: bool,
}

pub(super) fn default_low() -> String {
    "low".to_string()
}

pub(super) fn normalize_and_validate_tool_profile(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if let Some(gid) = trimmed.strip_prefix("group:") {
        let clean_gid = gid.trim();
        if clean_gid.is_empty()
            || !clean_gid
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(format!("无效的自定义分组标识 '{}'", raw));
        }
        return Ok(format!("group:{}", clean_gid));
    }
    let norm = trimmed.to_ascii_lowercase();
    let allowed = [
        "",
        "full",
        "daily-office",
        "coding-core",
        "ops-readonly",
        "patrol-only",
        "desktop-rpa",
    ];
    if !allowed.contains(&norm.as_str()) {
        return Err(format!(
            "不支持的 tool_profile '{}'（可选: full, daily-office, coding-core, ops-readonly, patrol-only, desktop-rpa 或 group:<分组ID>）",
            raw
        ));
    }
    Ok(if norm == "full" { String::new() } else { norm })
}

pub(super) async fn create_token(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateTokenReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "name is required" })),
        )
            .into_response();
    }
    let stored_profile = match normalize_and_validate_tool_profile(&req.tool_profile) {
        Ok(p) => p,
        Err(msg) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    };
    let plain_token = generate_secret("mcp_live_", 24);
    let prefix: String = plain_token.chars().take(14).collect();
    let now = Utc::now();
    let expires_at = req
        .expires_in_days
        .filter(|d| *d > 0)
        .map(|d| now + Duration::days(d));

    let id = format!("tok_{}", uuid::Uuid::new_v4().simple());
    {
        let mut cfg = state.config.write().await;
        if cfg.get_policy(&req.policy_id).is_none() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("policy '{}' not found", req.policy_id) })),
            )
                .into_response();
        }
        cfg.tokens.push(TokenConfig {
            id: id.clone(),
            name: req.name.trim().to_string(),
            app_name: req.app_name.trim().to_string(),
            account: req.account.trim().to_string(),
            token_hash: sha256_hex(&plain_token),
            token_prefix: prefix,
            token_value: Some(plain_token.clone()),
            policy_id: req.policy_id.clone(),
            allowed_workspaces: req.allowed_workspaces.clone(),
            created_at: now,
            expires_at,
            ip_whitelist: req.ip_whitelist,
            tool_profile: stored_profile,
            allow_url_token: req.allow_url_token,
            allow_basic_auth: req.allow_basic_auth,
            revoked: false,
        });
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "name": req.name,
            "policy_id": req.policy_id,
            "token": plain_token,
            "expires_at": expires_at.map(|e| e.to_rfc3339())
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenMetaReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    app_name: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    ip_whitelist: Option<Vec<String>>,
}

pub(super) async fn update_token_meta(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenMetaReq>,
) -> impl IntoResponse {
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "name cannot be empty" })),
            )
                .into_response();
        }
    }
    let updated_name;
    let updated_app;
    let updated_account;
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        if let Some(ref name) = req.name {
            let trimmed = name.trim();
            if !tok.name.starts_with("oauth:") && trimmed.starts_with("oauth:") {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "普通连接名称不能以 oauth: 开头" })),
                )
                    .into_response();
            }
            tok.name = trimmed.to_string();
        }
        if let Some(ref app) = req.app_name {
            tok.app_name = app.trim().to_string();
        }
        if let Some(ref acc) = req.account {
            tok.account = acc.trim().to_string();
        }
        if let Some(ref ips) = req.ip_whitelist {
            tok.ip_whitelist = ips
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        updated_name = tok.name.clone();
        updated_app = tok.app_name.clone();
        updated_account = tok.account.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({
        "id": id,
        "name": updated_name,
        "app_name": updated_app,
        "account": updated_account
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenPolicyReq {
    policy_id: String,
}

pub(super) async fn update_token_policy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenPolicyReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        if cfg.get_policy(&req.policy_id).is_none() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("policy '{}' not found", req.policy_id) })),
            )
                .into_response();
        }
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.policy_id = req.policy_id.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "id": id, "policy_id": req.policy_id })).into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenProfileReq {
    tool_profile: String,
}

pub(super) async fn update_token_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenProfileReq>,
) -> impl IntoResponse {
    let stored = match normalize_and_validate_tool_profile(&req.tool_profile) {
        Ok(p) => p,
        Err(msg) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    };
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.tool_profile = stored.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "id": id, "tool_profile": stored })).into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenAuthCompatReq {
    #[serde(default)]
    allow_url_token: Option<bool>,
    #[serde(default)]
    allow_basic_auth: Option<bool>,
}

pub(super) async fn update_token_auth_compat(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenAuthCompatReq>,
) -> impl IntoResponse {
    let (allow_url_token, allow_basic_auth) = {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        if let Some(v) = req.allow_url_token {
            tok.allow_url_token = v;
        }
        if let Some(v) = req.allow_basic_auth {
            tok.allow_basic_auth = v;
        }
        (tok.allow_url_token, tok.allow_basic_auth)
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({
        "id": id,
        "allow_url_token": allow_url_token,
        "allow_basic_auth": allow_basic_auth
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenWorkspacesReq {
    allowed_workspaces: Vec<String>,
}

pub(super) async fn update_token_workspaces(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenWorkspacesReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.allowed_workspaces = req.allowed_workspaces.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "id": id, "allowed_workspaces": req.allowed_workspaces })).into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateTokenExpiresReq {
    expires_in_days: Option<i64>,
}

pub(super) async fn update_token_expires(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenExpiresReq>,
) -> impl IntoResponse {
    let next_expires = req
        .expires_in_days
        .filter(|d| *d > 0)
        .map(|d| Utc::now() + Duration::days(d));
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.expires_at = next_expires;
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "id": id, "expires_at": next_expires.map(|e| e.to_rfc3339()) })).into_response()
}

pub(super) async fn revoke_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.revoked = true;
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "revoked": id })).into_response()
}

pub(super) async fn restore_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        };
        tok.revoked = false;
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "restored": id })).into_response()
}

pub(super) async fn delete_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.tokens.len();
        cfg.tokens.retain(|t| t.id != id);
        if cfg.tokens.len() == before {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "token not found" })),
            )
                .into_response();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "deleted": id })).into_response()
}

#[derive(Deserialize)]
pub(super) struct AuditQuery {
    tool: Option<String>,
    status: Option<String>,
    workspace: Option<String>,
    keyword: Option<String>,
    limit: Option<i64>,
}

pub(super) async fn list_audits(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AuditQuery>,
) -> impl IntoResponse {
    let tool = q.tool;
    let status = q.status;
    let workspace = q.workspace;
    let keyword = q.keyword;
    let limit = q.limit.unwrap_or(100);
    match state
        .db
        .run(move |db| {
            db.query_audits(
                tool.as_deref(),
                status.as_deref(),
                workspace.as_deref(),
                keyword.as_deref(),
                limit,
            )
        })
        .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct BrowseFsQuery {
    path: Option<String>,
    include_files: Option<bool>,
}

#[derive(Serialize)]
pub(super) struct BrowseFsEntry {
    name: String,
    path: String,
    has_git: bool,
    is_dir: bool,
}

pub(super) async fn browse_fs(Query(q): Query<BrowseFsQuery>) -> impl IntoResponse {
    let raw = q.path.unwrap_or_default().trim().to_string();
    let include_files = q.include_files.unwrap_or(false);

    #[cfg(windows)]
    if raw == "__drives__" {
        let mut entries = Vec::new();
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            let p = std::path::Path::new(&root);
            if p.exists() {
                entries.push(BrowseFsEntry {
                    name: root.clone(),
                    path: root,
                    has_git: false,
                    is_dir: true,
                });
            }
        }
        return Json(json!({
            "current_path": "__drives__",
            "parent_path": serde_json::Value::Null,
            "entries": entries,
        }))
        .into_response();
    }

    let mut target = if raw.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"))
    } else {
        std::path::PathBuf::from(&raw)
    };
    if target.is_file() {
        if let Some(parent) = target.parent() {
            target = parent.to_path_buf();
        }
    }

    let canonical = dunce::canonicalize(&target).unwrap_or_else(|_| {
        std::path::PathBuf::from(normalize_display_path(&target.to_string_lossy()))
    });
    if !canonical.exists() || !canonical.is_dir() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("目录不存在或不可访问: {}", canonical.display()) })),
        )
            .into_response();
    }

    let mut entries = Vec::new();
    match std::fs::read_dir(&canonical) {
        Ok(rd) => {
            for ent in rd.flatten() {
                let path = ent.path();
                let is_dir = path.is_dir();
                if is_dir || (include_files && path.is_file()) {
                    let name = ent.file_name().to_string_lossy().to_string();
                    let has_git = is_dir && path.join(".git").exists();
                    entries.push(BrowseFsEntry {
                        name,
                        path: normalize_display_path(&path.to_string_lossy()),
                        has_git,
                        is_dir,
                    });
                }
            }
        }
        Err(e) => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": format!("无法读取目录: {}", e) })),
            )
                .into_response();
        }
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let parent_path = canonical
        .parent()
        .map(|p| normalize_display_path(&p.to_string_lossy()));
    #[cfg(windows)]
    let parent_path = parent_path.or_else(|| Some("__drives__".to_string()));

    Json(json!({
        "current_path": normalize_display_path(&canonical.to_string_lossy()),
        "parent_path": parent_path,
        "entries": entries,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct SnapshotQuery {
    workspace: Option<String>,
    operation: Option<String>,
    keyword: Option<String>,
    status: Option<String>,
    limit: Option<i64>,
}

pub(super) async fn list_snapshots(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SnapshotQuery>,
) -> impl IntoResponse {
    let workspace = q.workspace;
    let operation = q.operation;
    let keyword = q.keyword;
    let status = q.status;
    let limit = q.limit.unwrap_or(200);
    match state
        .db
        .run(move |db| {
            db.list_snapshots(
                workspace.as_deref(),
                operation.as_deref(),
                keyword.as_deref(),
                status.as_deref(),
                limit,
            )
        })
        .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Serialize)]
pub(super) struct DiffLine {
    kind: &'static str, // "same" | "add" | "del"
    old_line: Option<usize>,
    new_line: Option<usize>,
    text: String,
}

pub(super) fn compute_line_diff(old_text: &str, new_text: &str) -> (Vec<DiffLine>, usize, usize) {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old_text, new_text);
    let mut out = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    for change in diff.iter_all_changes() {
        let text = change
            .value()
            .trim_end_matches('\n')
            .trim_end_matches('\r')
            .to_string();
        match change.tag() {
            ChangeTag::Equal => out.push(DiffLine {
                kind: "same",
                old_line: change.old_index().map(|i| i + 1),
                new_line: change.new_index().map(|i| i + 1),
                text,
            }),
            ChangeTag::Delete => {
                removed += 1;
                out.push(DiffLine {
                    kind: "del",
                    old_line: change.old_index().map(|i| i + 1),
                    new_line: None,
                    text,
                });
            }
            ChangeTag::Insert => {
                added += 1;
                out.push(DiffLine {
                    kind: "add",
                    old_line: None,
                    new_line: change.new_index().map(|i| i + 1),
                    text,
                });
            }
        }
    }
    (out, added, removed)
}

pub(super) async fn snapshot_diff(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let db = Arc::clone(&state.db);
    let computed =
        tokio::task::spawn_blocking(move || -> Result<Option<serde_json::Value>, String> {
            let Some(snap) = db.get_snapshot(id).map_err(|e| e.to_string())? else {
                return Ok(None);
            };
            let target = std::path::Path::new(&snap.summary.abs_path);
            let current_exists = target.exists();
            let current_bytes = if current_exists {
                std::fs::read(target).ok()
            } else {
                None
            };

            let orig_bytes = snap.original_blob.as_deref().unwrap_or(&[]);
            let cur_bytes = current_bytes.as_deref().unwrap_or(&[]);
            let max_preview = 256 * 1024;
            let is_binary = orig_bytes.len() > max_preview
                || cur_bytes.len() > max_preview
                || orig_bytes.contains(&0)
                || cur_bytes.contains(&0);

            if is_binary {
                return Ok(Some(json!({
                    "summary": snap.summary,
                    "current_exists": current_exists,
                    "is_binary": true,
                    "original_text": "",
                    "current_text": "",
                    "added": 0,
                    "removed": 0,
                    "diff_lines": [],
                })));
            }

            let original_text = String::from_utf8_lossy(orig_bytes).to_string();
            let current_text = String::from_utf8_lossy(cur_bytes).to_string();
            let (diff_lines, added, removed) = compute_line_diff(&original_text, &current_text);
            Ok(Some(json!({
                "summary": snap.summary,
                "current_exists": current_exists,
                "is_binary": false,
                "original_text": original_text,
                "current_text": current_text,
                "added": added,
                "removed": removed,
                "diff_lines": diff_lines,
            })))
        })
        .await;

    match computed {
        Ok(Ok(Some(val))) => Json(val).into_response(),
        Ok(Ok(None)) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "snapshot not found" })),
        )
            .into_response(),
        Ok(Err(e)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) fn apply_single_rollback(state: &AppState, id: i64) -> Result<(String, bool), String> {
    let snap = state
        .db
        .get_snapshot(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("snapshot {} not found", id))?;

    let target = std::path::Path::new(&snap.summary.abs_path);
    let res = if snap.summary.existed {
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(target, snap.original_blob.unwrap_or_default())
    } else if target.exists() {
        std::fs::remove_file(target)
    } else {
        Ok(())
    };

    res.map_err(|e| e.to_string())?;
    let _ = state.db.mark_snapshot_rolled_back(id);
    Ok((snap.summary.rel_path, snap.summary.existed))
}

pub(super) async fn rollback_snapshot(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let st = Arc::clone(&state);
    let res = tokio::task::spawn_blocking(move || apply_single_rollback(&st, id))
        .await
        .unwrap_or_else(|e| Err(format!("rollback task failed: {}", e)));
    match res {
        Ok((path, existed)) => Json(json!({
            "rolled_back": id,
            "path": path,
            "restored_existed": existed
        }))
        .into_response(),
        Err(msg) if msg.contains("not found") => {
            (StatusCode::NOT_FOUND, Json(json!({ "error": msg }))).into_response()
        }
        Err(msg) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": msg })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct BatchRollbackReq {
    #[serde(default)]
    ids: Vec<i64>,
    batch_id: Option<String>,
}

pub(super) async fn batch_rollback_snapshots(
    State(state): State<Arc<AppState>>,
    Json(req): Json<BatchRollbackReq>,
) -> impl IntoResponse {
    let mut target_ids = req.ids;
    if let Some(bid) = req.batch_id.as_deref().filter(|s| !s.trim().is_empty()) {
        let bid_owned = bid.to_string();
        match state
            .db
            .run(move |db| db.list_snapshot_ids_by_batch(&bid_owned))
            .await
        {
            Ok(ids) => target_ids.extend(ids),
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    }
    // Deduplicate and sort descending so newest changes undo first
    target_ids.sort_unstable();
    target_ids.dedup();
    target_ids.reverse();

    if target_ids.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "no snapshot ids specified" })),
        )
            .into_response();
    }

    let st = Arc::clone(&state);
    let (succeeded, failed) = tokio::task::spawn_blocking(move || {
        let mut succeeded = Vec::new();
        let mut failed = Vec::new();
        for id in target_ids {
            match apply_single_rollback(&st, id) {
                Ok((path, _)) => succeeded.push(json!({ "id": id, "path": path })),
                Err(err) => failed.push(json!({ "id": id, "error": err })),
            }
        }
        (succeeded, failed)
    })
    .await
    .unwrap_or_default();

    Json(json!({
        "succeeded": succeeded,
        "failed": failed,
    }))
    .into_response()
}

#[derive(Serialize)]
pub(super) struct OAuthClientView {
    client_id: String,
    name: String,
    app_name: String,
    account: String,
    client_secret_prefix: Option<String>,
    client_secret: Option<String>,
    default_policy_id: String,
    allowed_workspaces: Vec<String>,
    redirect_uris: Vec<String>,
    auto_approve: bool,
    created_at: String,
    last_used_at: Option<String>,
    today_calls: i64,
    total_calls: i64,
}

pub(super) async fn list_oauth_clients(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let today_start = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.with_timezone(&chrono::Utc).to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT00:00:00Z").to_string());
    let today_start_db = today_start.clone();
    let usage_map = state
        .db
        .run(move |db| Ok(db.get_token_usage_stats(&today_start_db)))
        .await
        .unwrap_or_default();
    let cfg = state.config.read().await;
    let views: Vec<OAuthClientView> = cfg
        .oauth_clients
        .iter()
        .map(|c| {
            let direct = usage_map.get(&c.name);
            let prefixed = usage_map.get(&format!("oauth:{}", c.name));
            let today_calls = direct.map(|x| x.1).unwrap_or(0) + prefixed.map(|x| x.1).unwrap_or(0);
            let total_calls = direct.map(|x| x.2).unwrap_or(0) + prefixed.map(|x| x.2).unwrap_or(0);
            let last_used_at = match (
                direct.and_then(|x| x.0.as_ref()),
                prefixed.and_then(|x| x.0.as_ref()),
            ) {
                (Some(a), Some(b)) => Some(if a >= b { a.clone() } else { b.clone() }),
                (Some(a), None) => Some(a.clone()),
                (None, Some(b)) => Some(b.clone()),
                (None, None) => None,
            };
            OAuthClientView {
                client_id: c.client_id.clone(),
                name: c.name.clone(),
                app_name: c.app_name.clone(),
                account: c.account.clone(),
                client_secret_prefix: c.client_secret_prefix.clone(),
                client_secret: c.client_secret.clone(),
                default_policy_id: c.default_policy_id.clone(),
                allowed_workspaces: c.allowed_workspaces.clone(),
                redirect_uris: c.redirect_uris.clone(),
                auto_approve: c.auto_approve,
                created_at: c.created_at.to_rfc3339(),
                last_used_at,
                today_calls,
                total_calls,
            }
        })
        .collect();
    Json(views)
}

pub(super) fn default_true_oauth() -> bool {
    true
}

#[derive(Deserialize)]
pub(super) struct CreateOAuthClientReq {
    name: String,
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    account: String,
    #[serde(default = "default_low")]
    default_policy_id: String,
    #[serde(default)]
    allowed_workspaces: Vec<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default = "default_true_oauth")]
    auto_approve: bool,
}

pub(super) async fn create_oauth_client(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateOAuthClientReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "name is required" })),
        )
            .into_response();
    }
    let client_id = generate_secret("mcp_cid_", 12);
    let client_secret = generate_secret("mcp_sec_", 20);
    let secret_prefix: String = client_secret.chars().take(12).collect();

    let entry = OAuthClientConfig {
        client_id: client_id.clone(),
        name: req.name.trim().to_string(),
        app_name: req.app_name.trim().to_string(),
        account: req.account.trim().to_string(),
        client_secret_hash: Some(sha256_hex(&client_secret)),
        client_secret_prefix: Some(secret_prefix),
        client_secret: Some(client_secret.clone()),
        default_policy_id: req.default_policy_id.clone(),
        allowed_workspaces: req.allowed_workspaces.clone(),
        redirect_uris: req.redirect_uris.clone(),
        auto_approve: req.auto_approve,
        created_at: Utc::now(),
    };

    {
        let mut cfg = state.config.write().await;
        if cfg.get_policy(&req.default_policy_id).is_none() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("policy '{}' not found", req.default_policy_id) })),
            )
                .into_response();
        }
        cfg.oauth_clients.push(entry);
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": client_id,
            "client_secret": client_secret,
            "name": req.name,
            "default_policy_id": req.default_policy_id,
            "auto_approve": req.auto_approve
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateOAuthClientReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    app_name: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    default_policy_id: Option<String>,
    #[serde(default)]
    allowed_workspaces: Option<Vec<String>>,
    #[serde(default)]
    redirect_uris: Option<Vec<String>>,
    #[serde(default)]
    auto_approve: Option<bool>,
}

pub(super) async fn update_oauth_client(
    State(state): State<Arc<AppState>>,
    Path(client_id): Path<String>,
    Json(req): Json<UpdateOAuthClientReq>,
) -> impl IntoResponse {
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "name cannot be empty" })),
            )
                .into_response();
        }
    }
    let synced_tokens;
    {
        let mut cfg = state.config.write().await;
        if let Some(ref pid) = req.default_policy_id {
            if cfg.get_policy(pid).is_none() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("policy '{}' not found", pid) })),
                )
                    .into_response();
            }
        }
        if let Some(ref name) = req.name {
            let trimmed = name.trim();
            if cfg
                .oauth_clients
                .iter()
                .any(|c| c.client_id != client_id && c.name == trimmed)
            {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "error": format!("已存在同名授权连接「{}」", trimmed) })),
                )
                    .into_response();
            }
        }
        let Some(client) = cfg
            .oauth_clients
            .iter_mut()
            .find(|c| c.client_id == client_id)
        else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "oauth client not found" })),
            )
                .into_response();
        };
        let old_linked_token_name = format!("oauth:{}", client.name);
        if let Some(ref name) = req.name {
            client.name = name.trim().to_string();
        }
        if let Some(ref app) = req.app_name {
            client.app_name = app.trim().to_string();
        }
        if let Some(ref acc) = req.account {
            client.account = acc.trim().to_string();
        }
        if let Some(ref pid) = req.default_policy_id {
            client.default_policy_id = pid.clone();
        }
        if let Some(ref ws) = req.allowed_workspaces {
            client.allowed_workspaces = ws.clone();
        }
        if let Some(ref uris) = req.redirect_uris {
            client.redirect_uris = uris
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(aa) = req.auto_approve {
            client.auto_approve = aa && client.client_secret_hash.is_some();
        }
        let new_linked_token_name = format!("oauth:{}", client.name);
        let next_app = client.app_name.clone();
        let next_acc = client.account.clone();
        let next_policy = client.default_policy_id.clone();
        let next_ws = client.allowed_workspaces.clone();
        let mut count = 0usize;
        for tok in &mut cfg.tokens {
            if tok.name == old_linked_token_name {
                tok.name = new_linked_token_name.clone();
                tok.app_name = next_app.clone();
                tok.account = next_acc.clone();
                if let Some(ref pid) = req.default_policy_id {
                    tok.policy_id = pid.clone();
                }
                if let Some(ref ws) = req.allowed_workspaces {
                    tok.allowed_workspaces = ws.clone();
                }
                count += 1;
            }
        }
        synced_tokens = count;
        if req.default_policy_id.is_some() || req.allowed_workspaces.is_some() {
            let _ = state
                .db
                .update_oauth_refresh_policy(&client_id, &next_policy, &next_ws);
        }
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "updated": client_id, "synced_tokens": synced_tokens })).into_response()
}

pub(super) async fn delete_oauth_client(
    State(state): State<Arc<AppState>>,
    Path(client_id): Path<String>,
) -> impl IntoResponse {
    let removed_tokens;
    {
        let mut cfg = state.config.write().await;
        let deleted_name = cfg
            .oauth_clients
            .iter()
            .find(|c| c.client_id == client_id)
            .map(|c| c.name.clone());
        let Some(name) = deleted_name else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "oauth client not found" })),
            )
                .into_response();
        };
        cfg.oauth_clients.retain(|c| c.client_id != client_id);
        let linked_token_name = format!("oauth:{}", name);
        let tok_before = cfg.tokens.len();
        cfg.tokens.retain(|t| t.name != linked_token_name);
        removed_tokens = tok_before - cfg.tokens.len();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "deleted": client_id, "removed_tokens": removed_tokens })).into_response()
}
