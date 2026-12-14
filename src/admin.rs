use crate::config::{
    generate_secret, normalize_display_path, sha256_hex, OAuthClientConfig, PolicyProfile,
    SecurityMode, TokenConfig, WorkspaceConfig, WorkspacePermission,
};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

pub fn admin_router(state: Arc<AppState>) -> Router {
    let public = Router::new()
        .route("/api/admin/login", post(admin_login))
        .route("/api/admin/ws", get(admin_ws_handler))
        .with_state(Arc::clone(&state));

    let protected = Router::new()
        .route("/api/admin/status", get(get_status))
        .route("/api/admin/mode", put(set_mode))
        .route("/api/admin/kill-switch", post(set_kill_switch))
        .route("/api/admin/processes", get(list_processes))
        .route("/api/admin/processes/{id}/stop", post(stop_process))
        .route("/api/admin/workspaces", get(list_workspaces).post(add_workspace))
        .route(
            "/api/admin/workspaces/{name}",
            put(update_workspace).delete(delete_workspace),
        )
        .route(
            "/api/admin/workspaces/{name}/mcpignore",
            get(get_mcpignore).put(put_mcpignore),
        )
        .route("/api/admin/policies", get(list_policies))
        .route("/api/admin/policies/{id}", put(update_policy))
        .route("/api/admin/limits", put(update_limits))
        .route("/api/admin/tokens", get(list_tokens).post(create_token))
        .route("/api/admin/tokens/{id}/policy", put(update_token_policy))
        .route("/api/admin/tokens/{id}/workspaces", put(update_token_workspaces))
        .route("/api/admin/tokens/{id}/revoke", post(revoke_token))
        .route("/api/admin/tokens/{id}", delete(delete_token))
        .route("/api/admin/oauth-clients", get(list_oauth_clients).post(create_oauth_client))
        .route("/api/admin/oauth-clients/{client_id}", delete(delete_oauth_client))
        .route("/api/admin/fs/browse", get(browse_fs))
        .route("/api/admin/audits", get(list_audits))
        .route("/api/admin/snapshots", get(list_snapshots))
        .route("/api/admin/snapshots/{id}/diff", get(snapshot_diff))
        .route("/api/admin/snapshots/{id}/rollback", post(rollback_snapshot))
        .route("/api/admin/snapshots/batch-rollback", post(batch_rollback_snapshots))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            admin_auth_middleware,
        ))
        .with_state(state);

    public.merge(protected)
}

async fn validate_admin_session(state: &AppState, token: &str) -> bool {
    let now = Utc::now();
    let sessions = state.admin_sessions.read().await;
    sessions.get(token).map(|exp| *exp > now).unwrap_or(false)
}

async fn admin_auth_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let token = req
        .headers()
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            req.headers()
                .get(http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Admin "))
        });

    match token {
        Some(t) if validate_admin_session(&state, t).await => next.run(req).await,
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "admin authentication required" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct LoginReq {
    password: String,
}

async fn admin_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginReq>,
) -> impl IntoResponse {
    let (expected_hash, ttl_hours) = {
        let cfg = state.config.read().await;
        (cfg.admin.password_hash.clone(), cfg.admin.session_ttl_hours)
    };
    if sha256_hex(&req.password) != expected_hash {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid admin password" })),
        )
            .into_response();
    }
    let session_token = generate_secret("adm_", 24);
    let expires_at = Utc::now() + Duration::hours(ttl_hours as i64);
    state
        .admin_sessions
        .write()
        .await
        .insert(session_token.clone(), expires_at);

    (
        StatusCode::OK,
        Json(json!({
            "token": session_token,
            "expires_at": expires_at.to_rfc3339()
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
}

async fn admin_ws_handler(
    State(state): State<Arc<AppState>>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let valid = match q.token.as_deref() {
        Some(t) => validate_admin_session(&state, t).await,
        None => false,
    };
    if !valid {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(mut socket: WebSocket, state: Arc<AppState>) {
    let mut rx = state.audit_tx.subscribe();
    loop {
        tokio::select! {
            res = rx.recv() => {
                match res {
                    Ok(rec) => {
                        if let Ok(text) = serde_json::to_string(&rec) {
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

async fn get_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let procs = state.proc_pool.list_processes().await;
    let running_procs = procs.iter().filter(|p| p.status == "running").count();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "bind": cfg.server.bind,
        "started_at": state.started_at.to_rfc3339(),
        "uptime_secs": (Utc::now() - state.started_at).num_seconds(),
        "mode": cfg.security.mode,
        "kill_switch": cfg.security.kill_switch,
        "workspace_count": cfg.workspaces.len(),
        "active_token_count": cfg.tokens.iter().filter(|t| !t.revoked).count(),
        "running_processes": running_procs,
    }))
}

#[derive(Deserialize)]
struct ModeReq {
    mode: SecurityMode,
}

async fn set_mode(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ModeReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        cfg.security.mode = req.mode;
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "mode": req.mode })).into_response()
}

#[derive(Deserialize)]
struct KillSwitchReq {
    enabled: bool,
}

async fn set_kill_switch(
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

async fn list_processes(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let list = state.proc_pool.list_processes().await;
    Json(list)
}

async fn stop_process(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.proc_pool.stop_process(&id).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn list_workspaces(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(cfg.workspaces.clone())
}

async fn add_workspace(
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    (StatusCode::CREATED, Json(ws)).into_response()
}

#[derive(Deserialize)]
struct UpdateWorkspaceReq {
    path: Option<String>,
    permission: Option<WorkspacePermission>,
    description: Option<String>,
    aliases: Option<Vec<String>>,
}

async fn update_workspace(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<UpdateWorkspaceReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let Some(ws) = cfg.workspaces.iter_mut().find(|w| w.name == name) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "workspace not found" }))).into_response();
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(updated).into_response()
}

async fn delete_workspace(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.workspaces.len();
        cfg.workspaces.retain(|w| w.name != name);
        if cfg.workspaces.len() == before {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "workspace not found" }))).into_response();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "deleted": name })).into_response()
}

async fn get_mcpignore(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let ws_path = {
        let cfg = state.config.read().await;
        cfg.workspaces.iter().find(|w| w.name == name).map(|w| w.path.clone())
    };
    let Some(path) = ws_path else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "workspace not found" }))).into_response();
    };
    let file = std::path::Path::new(&path).join(".mcpignore");
    let content = std::fs::read_to_string(&file).unwrap_or_default();
    Json(json!({ "workspace": name, "content": content })).into_response()
}

#[derive(Deserialize)]
struct McpIgnoreReq {
    content: String,
}

async fn put_mcpignore(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<McpIgnoreReq>,
) -> impl IntoResponse {
    let ws_path = {
        let cfg = state.config.read().await;
        cfg.workspaces.iter().find(|w| w.name == name).map(|w| w.path.clone())
    };
    let Some(path) = ws_path else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "workspace not found" }))).into_response();
    };
    let file = std::path::Path::new(&path).join(".mcpignore");
    if let Err(e) = std::fs::write(&file, &req.content) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "workspace": name, "saved": true })).into_response()
}

#[derive(Serialize)]
struct PoliciesOverviewDto {
    policies: Vec<PolicyProfile>,
    max_output_bytes: usize,
    shell_timeout_secs: u64,
}

async fn list_policies(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(PoliciesOverviewDto {
        policies: cfg.policies.clone(),
        max_output_bytes: cfg.security.max_output_bytes,
        shell_timeout_secs: cfg.security.shell_timeout_secs,
    })
}

#[derive(Deserialize)]
struct UpdatePolicyReq {
    name: Option<String>,
    description: Option<String>,
    enabled_tools: BTreeMap<String, bool>,
    shell_whitelist: Vec<String>,
    proc_whitelist: Vec<String>,
}

async fn update_policy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePolicyReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let Some(p) = cfg.policies.iter_mut().find(|p| p.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "policy not found" }))).into_response();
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
        p.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(updated).into_response()
}

#[derive(Deserialize)]
struct UpdateLimitsReq {
    max_output_bytes: usize,
    shell_timeout_secs: u64,
}

async fn update_limits(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateLimitsReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        cfg.security.max_output_bytes = req.max_output_bytes.clamp(1024, 512 * 1024);
        cfg.security.shell_timeout_secs = req.shell_timeout_secs.clamp(1, 300);
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "saved": true })).into_response()
}

#[derive(Serialize)]
struct TokenView {
    id: String,
    name: String,
    token_prefix: String,
    token: Option<String>,
    policy_id: String,
    allowed_workspaces: Vec<String>,
    created_at: String,
    expires_at: Option<String>,
    ip_whitelist: Vec<String>,
    revoked: bool,
}

async fn list_tokens(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let views: Vec<TokenView> = cfg
        .tokens
        .iter()
        .map(|t| TokenView {
            id: t.id.clone(),
            name: t.name.clone(),
            token_prefix: t.token_prefix.clone(),
            token: t.token_value.clone(),
            policy_id: t.policy_id.clone(),
            allowed_workspaces: t.allowed_workspaces.clone(),
            created_at: t.created_at.to_rfc3339(),
            expires_at: t.expires_at.map(|e| e.to_rfc3339()),
            ip_whitelist: t.ip_whitelist.clone(),
            revoked: t.revoked,
        })
        .collect();
    Json(views)
}

#[derive(Deserialize)]
struct CreateTokenReq {
    name: String,
    #[serde(default = "default_low")]
    policy_id: String,
    #[serde(default)]
    allowed_workspaces: Vec<String>,
    expires_in_days: Option<i64>,
    #[serde(default)]
    ip_whitelist: Vec<String>,
}

fn default_low() -> String {
    "low".to_string()
}

async fn create_token(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateTokenReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "name is required" }))).into_response();
    }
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
            token_hash: sha256_hex(&plain_token),
            token_prefix: prefix,
            token_value: Some(plain_token.clone()),
            policy_id: req.policy_id.clone(),
            allowed_workspaces: req.allowed_workspaces.clone(),
            created_at: now,
            expires_at,
            ip_whitelist: req.ip_whitelist,
            revoked: false,
        });
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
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
struct UpdateTokenPolicyReq {
    policy_id: String,
}

async fn update_token_policy(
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
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.policy_id = req.policy_id.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "id": id, "policy_id": req.policy_id })).into_response()
}

#[derive(Deserialize)]
struct UpdateTokenWorkspacesReq {
    allowed_workspaces: Vec<String>,
}

async fn update_token_workspaces(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenWorkspacesReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.allowed_workspaces = req.allowed_workspaces.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "id": id, "allowed_workspaces": req.allowed_workspaces })).into_response()
}

async fn revoke_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.revoked = true;
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "revoked": id })).into_response()
}

async fn delete_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.tokens.len();
        cfg.tokens.retain(|t| t.id != id);
        if cfg.tokens.len() == before {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "deleted": id })).into_response()
}

#[derive(Deserialize)]
struct AuditQuery {
    tool: Option<String>,
    status: Option<String>,
    keyword: Option<String>,
    limit: Option<i64>,
}

async fn list_audits(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AuditQuery>,
) -> impl IntoResponse {
    match state.db.query_audits(
        q.tool.as_deref(),
        q.status.as_deref(),
        q.keyword.as_deref(),
        q.limit.unwrap_or(100),
    ) {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct BrowseFsQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct BrowseFsEntry {
    name: String,
    path: String,
    has_git: bool,
}

async fn browse_fs(Query(q): Query<BrowseFsQuery>) -> impl IntoResponse {
    let raw = q.path.unwrap_or_default().trim().to_string();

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

    let target = if raw.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"))
    } else {
        std::path::PathBuf::from(&raw)
    };

    let canonical = dunce::canonicalize(&target)
        .unwrap_or_else(|_| std::path::PathBuf::from(normalize_display_path(&target.to_string_lossy())));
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
                if path.is_dir() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    let has_git = path.join(".git").exists();
                    entries.push(BrowseFsEntry {
                        name,
                        path: normalize_display_path(&path.to_string_lossy()),
                        has_git,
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

    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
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
struct SnapshotQuery {
    workspace: Option<String>,
    operation: Option<String>,
    keyword: Option<String>,
    status: Option<String>,
    limit: Option<i64>,
}

async fn list_snapshots(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SnapshotQuery>,
) -> impl IntoResponse {
    match state.db.list_snapshots(
        q.workspace.as_deref(),
        q.operation.as_deref(),
        q.keyword.as_deref(),
        q.status.as_deref(),
        q.limit.unwrap_or(200),
    ) {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Serialize)]
struct DiffLine {
    kind: &'static str, // "same" | "add" | "del"
    old_line: Option<usize>,
    new_line: Option<usize>,
    text: String,
}

fn compute_line_diff(old_text: &str, new_text: &str) -> (Vec<DiffLine>, usize, usize) {
    let old_lines: Vec<&str> = if old_text.is_empty() {
        vec![]
    } else {
        old_text.lines().collect()
    };
    let new_lines: Vec<&str> = if new_text.is_empty() {
        vec![]
    } else {
        new_text.lines().collect()
    };

    // Guard against huge O(N*M) DP matrices
    if old_lines.len() * new_lines.len() > 250_000 {
        let mut out = Vec::new();
        for (i, l) in old_lines.iter().take(400).enumerate() {
            out.push(DiffLine {
                kind: "del",
                old_line: Some(i + 1),
                new_line: None,
                text: (*l).to_string(),
            });
        }
        for (i, l) in new_lines.iter().take(400).enumerate() {
            out.push(DiffLine {
                kind: "add",
                old_line: None,
                new_line: Some(i + 1),
                text: (*l).to_string(),
            });
        }
        return (out, new_lines.len(), old_lines.len());
    }

    let n = old_lines.len();
    let m = new_lines.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if old_lines[i] == new_lines[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut added, mut removed) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            out.push(DiffLine {
                kind: "same",
                old_line: Some(i + 1),
                new_line: Some(j + 1),
                text: old_lines[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: "del",
                old_line: Some(i + 1),
                new_line: None,
                text: old_lines[i].to_string(),
            });
            removed += 1;
            i += 1;
        } else {
            out.push(DiffLine {
                kind: "add",
                old_line: None,
                new_line: Some(j + 1),
                text: new_lines[j].to_string(),
            });
            added += 1;
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine {
            kind: "del",
            old_line: Some(i + 1),
            new_line: None,
            text: old_lines[i].to_string(),
        });
        removed += 1;
        i += 1;
    }
    while j < m {
        out.push(DiffLine {
            kind: "add",
            old_line: None,
            new_line: Some(j + 1),
            text: new_lines[j].to_string(),
        });
        added += 1;
        j += 1;
    }
    (out, added, removed)
}

async fn snapshot_diff(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let snap = match state.db.get_snapshot(id) {
        Ok(Some(s)) => s,
        Ok(None) => return (StatusCode::NOT_FOUND, Json(json!({ "error": "snapshot not found" }))).into_response(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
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
        return Json(json!({
            "summary": snap.summary,
            "current_exists": current_exists,
            "is_binary": true,
            "original_text": "",
            "current_text": "",
            "added": 0,
            "removed": 0,
            "diff_lines": [],
        }))
        .into_response();
    }

    let original_text = String::from_utf8_lossy(orig_bytes).to_string();
    let current_text = String::from_utf8_lossy(cur_bytes).to_string();
    let (diff_lines, added, removed) = compute_line_diff(&original_text, &current_text);

    Json(json!({
        "summary": snap.summary,
        "current_exists": current_exists,
        "is_binary": false,
        "original_text": original_text,
        "current_text": current_text,
        "added": added,
        "removed": removed,
        "diff_lines": diff_lines,
    }))
    .into_response()
}

fn apply_single_rollback(state: &AppState, id: i64) -> Result<(String, bool), String> {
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

async fn rollback_snapshot(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match apply_single_rollback(&state, id) {
        Ok((path, existed)) => Json(json!({
            "rolled_back": id,
            "path": path,
            "restored_existed": existed
        }))
        .into_response(),
        Err(msg) if msg.contains("not found") => {
            (StatusCode::NOT_FOUND, Json(json!({ "error": msg }))).into_response()
        }
        Err(msg) => {
            (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": msg }))).into_response()
        }
    }
}

#[derive(Deserialize)]
struct BatchRollbackReq {
    #[serde(default)]
    ids: Vec<i64>,
    batch_id: Option<String>,
}

async fn batch_rollback_snapshots(
    State(state): State<Arc<AppState>>,
    Json(req): Json<BatchRollbackReq>,
) -> impl IntoResponse {
    let mut target_ids = req.ids;
    if let Some(bid) = req.batch_id.as_deref().filter(|s| !s.trim().is_empty()) {
        match state.db.list_snapshot_ids_by_batch(bid) {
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

    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    for id in target_ids {
        match apply_single_rollback(&state, id) {
            Ok((path, _)) => succeeded.push(json!({ "id": id, "path": path })),
            Err(err) => failed.push(json!({ "id": id, "error": err })),
        }
    }

    Json(json!({
        "succeeded": succeeded,
        "failed": failed,
    }))
    .into_response()
}


#[derive(Serialize)]
struct OAuthClientView {
    client_id: String,
    name: String,
    client_secret_prefix: Option<String>,
    client_secret: Option<String>,
    default_policy_id: String,
    allowed_workspaces: Vec<String>,
    redirect_uris: Vec<String>,
    created_at: String,
}

async fn list_oauth_clients(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let views: Vec<OAuthClientView> = cfg
        .oauth_clients
        .iter()
        .map(|c| OAuthClientView {
            client_id: c.client_id.clone(),
            name: c.name.clone(),
            client_secret_prefix: c.client_secret_prefix.clone(),
            client_secret: c.client_secret.clone(),
            default_policy_id: c.default_policy_id.clone(),
            allowed_workspaces: c.allowed_workspaces.clone(),
            redirect_uris: c.redirect_uris.clone(),
            created_at: c.created_at.to_rfc3339(),
        })
        .collect();
    Json(views)
}

#[derive(Deserialize)]
struct CreateOAuthClientReq {
    name: String,
    #[serde(default = "default_low")]
    default_policy_id: String,
    #[serde(default)]
    allowed_workspaces: Vec<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

async fn create_oauth_client(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateOAuthClientReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "name is required" }))).into_response();
    }
    let client_id = generate_secret("mcp_cid_", 12);
    let client_secret = generate_secret("mcp_sec_", 20);
    let secret_prefix: String = client_secret.chars().take(12).collect();

    let entry = OAuthClientConfig {
        client_id: client_id.clone(),
        name: req.name.trim().to_string(),
        client_secret_hash: Some(sha256_hex(&client_secret)),
        client_secret_prefix: Some(secret_prefix),
        client_secret: Some(client_secret.clone()),
        default_policy_id: req.default_policy_id.clone(),
        allowed_workspaces: req.allowed_workspaces.clone(),
        redirect_uris: req.redirect_uris.clone(),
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": client_id,
            "client_secret": client_secret,
            "name": req.name,
            "default_policy_id": req.default_policy_id
        })),
    )
        .into_response()
}

async fn delete_oauth_client(
    State(state): State<Arc<AppState>>,
    Path(client_id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.oauth_clients.len();
        cfg.oauth_clients.retain(|c| c.client_id != client_id);
        if cfg.oauth_clients.len() == before {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "oauth client not found" }))).into_response();
        }
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "deleted": client_id })).into_response()
}
