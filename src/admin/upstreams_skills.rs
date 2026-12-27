use super::*;

// ============================================================
// Upstream MCP Proxy Management APIs
// ============================================================

#[derive(Serialize)]
pub(super) struct UpstreamView {
    id: String,
    name: String,
    enabled: bool,
    transport: UpstreamTransport,
    url: Option<String>,
    has_auth_token: bool,
    auth_token_preview: Option<String>,
    command: Option<String>,
    args: Vec<String>,
    env_keys: Vec<String>,
    tool_prefix: String,
    timeout_secs: u64,
    sandbox_mode: Option<crate::sandbox::SandboxMode>,
    sandbox_allowed_domains: Vec<String>,
    runtime: crate::upstream_mcp::UpstreamRuntimeStatus,
}

pub(super) fn mask_secret_preview(raw: Option<&str>) -> (bool, Option<String>) {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let prefix: String = s.chars().take(6).collect();
            (true, Some(format!("{}***", prefix)))
        }
        None => (false, None),
    }
}

pub(super) async fn build_upstream_view(state: &AppState, u: &UpstreamMcpConfig) -> UpstreamView {
    let (has_auth_token, auth_token_preview) = mask_secret_preview(u.auth_token.as_deref());
    let runtime = state.upstream_pool.get_status(&u.id, u.enabled).await;
    UpstreamView {
        id: u.id.clone(),
        name: u.name.clone(),
        enabled: u.enabled,
        transport: u.transport,
        url: u.url.clone(),
        has_auth_token,
        auth_token_preview,
        command: u.command.clone(),
        args: u.args.clone(),
        env_keys: u.env.keys().cloned().collect(),
        tool_prefix: u.effective_prefix().to_string(),
        timeout_secs: u.timeout_secs,
        sandbox_mode: u.sandbox_mode,
        sandbox_allowed_domains: u.sandbox_allowed_domains.clone(),
        runtime,
    }
}

pub(super) async fn list_upstreams(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let upstreams = {
        let cfg = state.config.read().await;
        cfg.upstreams.clone()
    };
    let mut views = Vec::with_capacity(upstreams.len());
    for u in &upstreams {
        views.push(build_upstream_view(&state, u).await);
    }
    Json(views)
}

#[derive(Deserialize)]
pub(super) struct UpsertUpstreamReq {
    id: Option<String>,
    name: String,
    #[serde(default = "default_true_admin")]
    enabled: bool,
    #[serde(default)]
    transport: UpstreamTransport,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    auth_token: Option<String>,
    #[serde(default)]
    clear_auth_token: bool,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: Option<BTreeMap<String, String>>,
    #[serde(default)]
    tool_prefix: Option<String>,
    #[serde(default)]
    timeout_secs: Option<u64>,
    #[serde(default)]
    sandbox_mode: Option<crate::sandbox::SandboxMode>,
    #[serde(default)]
    sandbox_allowed_domains: Option<Vec<String>>,
}

pub(super) fn default_true_admin() -> bool {
    true
}

pub(super) fn sanitize_upstream_ident(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

pub(super) fn validate_upstream_cfg(u: &UpstreamMcpConfig) -> Result<(), String> {
    if u.id.is_empty() || u.id.contains("__") {
        return Err(
            "upstream id must be non-empty alphanumeric/_/- and cannot contain '__'".to_string(),
        );
    }
    let prefix = u.effective_prefix();
    if prefix.is_empty() || prefix.contains("__") {
        return Err("tool_prefix must be non-empty and cannot contain '__'".to_string());
    }
    match u.transport {
        UpstreamTransport::Http => {
            let url = u.url.as_deref().map(str::trim).unwrap_or("");
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err("HTTP upstream requires a valid http:// or https:// url".to_string());
            }
        }
        UpstreamTransport::Stdio => {
            let cmd = u.command.as_deref().map(str::trim).unwrap_or("");
            if cmd.is_empty() {
                return Err("Stdio upstream requires a non-empty command".to_string());
            }
        }
    }
    Ok(())
}

pub(super) async fn create_upstream(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertUpstreamReq>,
) -> impl IntoResponse {
    let raw_id = req
        .id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&req.name);
    let id = sanitize_upstream_ident(raw_id);
    let prefix = req
        .tool_prefix
        .as_deref()
        .map(sanitize_upstream_ident)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.clone());

    let new_cfg = UpstreamMcpConfig {
        id: id.clone(),
        name: req.name.trim().to_string(),
        enabled: req.enabled,
        transport: req.transport,
        url: req
            .url
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        auth_token: req
            .auth_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        command: req
            .command
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        args: req.args,
        env: req.env.unwrap_or_default(),
        tool_prefix: prefix,
        timeout_secs: req.timeout_secs.unwrap_or(30).clamp(5, 180),
        sandbox_mode: req.sandbox_mode,
        sandbox_allowed_domains: req
            .sandbox_allowed_domains
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    };

    if let Err(msg) = validate_upstream_cfg(&new_cfg) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response();
    }

    {
        let mut cfg = state.config.write().await;
        if cfg.upstreams.iter().any(|u| u.id == new_cfg.id) {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("upstream '{}' already exists", new_cfg.id) })),
            )
                .into_response();
        }
        if cfg
            .upstreams
            .iter()
            .any(|u| u.effective_prefix() == new_cfg.effective_prefix())
        {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("tool_prefix '{}' is already in use", new_cfg.effective_prefix()) })),
            )
                .into_response();
        }
        cfg.upstreams.push(new_cfg.clone());
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    if new_cfg.enabled {
        let _ = state.upstream_pool.refresh_upstream(&new_cfg).await;
    }

    let view = build_upstream_view(&state, &new_cfg).await;
    (StatusCode::CREATED, Json(view)).into_response()
}

pub(super) async fn update_upstream(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpsertUpstreamReq>,
) -> impl IntoResponse {
    let updated = {
        let mut cfg = state.config.write().await;
        let idx = match cfg.upstreams.iter().position(|u| u.id == id) {
            Some(i) => i,
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "upstream not found" })),
                )
                    .into_response();
            }
        };

        let existing = cfg.upstreams[idx].clone();
        let next_prefix = req
            .tool_prefix
            .as_deref()
            .map(sanitize_upstream_ident)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| existing.effective_prefix().to_string());

        let next_auth = if req.clear_auth_token {
            None
        } else if let Some(tok) = req
            .auth_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(tok.to_string())
        } else {
            existing.auth_token.clone()
        };

        let candidate = UpstreamMcpConfig {
            id: existing.id.clone(),
            name: if req.name.trim().is_empty() {
                existing.name.clone()
            } else {
                req.name.trim().to_string()
            },
            enabled: req.enabled,
            transport: req.transport,
            url: req
                .url
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            auth_token: next_auth,
            command: req
                .command
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            args: req.args,
            env: req.env.unwrap_or(existing.env),
            tool_prefix: next_prefix,
            timeout_secs: req
                .timeout_secs
                .unwrap_or(existing.timeout_secs)
                .clamp(5, 180),
            sandbox_mode: req.sandbox_mode,
            sandbox_allowed_domains: req
                .sandbox_allowed_domains
                .map(|v| {
                    v.into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or(existing.sandbox_allowed_domains),
        };

        if let Err(msg) = validate_upstream_cfg(&candidate) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response();
        }
        if cfg
            .upstreams
            .iter()
            .enumerate()
            .any(|(i, u)| i != idx && u.effective_prefix() == candidate.effective_prefix())
        {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("tool_prefix '{}' is already in use", candidate.effective_prefix()) })),
            )
                .into_response();
        }

        cfg.upstreams[idx] = candidate.clone();
        candidate
    };

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    state.upstream_pool.remove_upstream(&id).await;
    if updated.enabled {
        let _ = state.upstream_pool.refresh_upstream(&updated).await;
    }

    let view = build_upstream_view(&state, &updated).await;
    Json(view).into_response()
}

pub(super) async fn delete_upstream(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let removed = {
        let mut cfg = state.config.write().await;
        let before = cfg.upstreams.len();
        cfg.upstreams.retain(|u| u.id != id);
        for p in &mut cfg.policies {
            p.upstream_rules.remove(&id);
        }
        cfg.upstreams.len() < before
    };

    if !removed {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "upstream not found" })),
        )
            .into_response();
    }

    state.upstream_pool.remove_upstream(&id).await;
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    Json(json!({ "deleted": id })).into_response()
}

pub(super) async fn refresh_upstream(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let upstream = {
        let cfg = state.config.read().await;
        cfg.upstreams.iter().find(|u| u.id == id).cloned()
    };
    let Some(u) = upstream else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "upstream not found" })),
        )
            .into_response();
    };

    let res = state.upstream_pool.refresh_upstream(&u).await;
    let view = build_upstream_view(&state, &u).await;
    match res {
        Ok(_) => Json(json!({ "ok": true, "upstream": view })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": e.to_string(), "upstream": view })),
        )
            .into_response(),
    }
}

// ============================================================
// Local Host Skills Management API
// ============================================================

pub(super) async fn list_admin_skills(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let skills = crate::skills::discover_local_skills_all(&cfg.skills, &cfg.workspaces);
    let managed_dir = crate::config::normalize_display_path(
        &crate::skills::primary_managed_skills_dir(&cfg.skills).to_string_lossy(),
    );
    Json(json!({
        "enabled": cfg.skills.enabled,
        "paths": cfg.skills.paths,
        "disabled_skills": cfg.skills.disabled_skills,
        "managed_dir": managed_dir,
        "skills": skills,
    }))
}

#[derive(Deserialize)]
pub(super) struct UpdateSkillsConfigReq {
    enabled: Option<bool>,
    paths: Option<Vec<String>>,
    disabled_skills: Option<Vec<String>>,
}

pub(super) async fn update_skills_config(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateSkillsConfigReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        if let Some(enabled) = req.enabled {
            cfg.skills.enabled = enabled;
        }
        if let Some(paths) = req.paths {
            let cleaned: Vec<String> = paths
                .into_iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            if !cleaned.is_empty() {
                cfg.skills.paths = cleaned;
            }
        }
        if let Some(disabled) = req.disabled_skills {
            cfg.skills.disabled_skills = disabled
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
    let cfg = state.config.read().await;
    let skills = crate::skills::discover_local_skills_all(&cfg.skills, &cfg.workspaces);
    Json(json!({
        "ok": true,
        "enabled": cfg.skills.enabled,
        "paths": cfg.skills.paths,
        "disabled_skills": cfg.skills.disabled_skills,
        "skills": skills,
    }))
    .into_response()
}

pub(super) async fn get_admin_skill_content(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    match crate::skills::read_skill_file(&cfg.skills, &cfg.workspaces, &name, None, true) {
        Ok((skill, file, content)) => Json(json!({
            "skill": skill,
            "file": file,
            "content": content,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct SaveSkillReq {
    name: String,
    content: String,
}

pub(super) async fn save_admin_skill(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SaveSkillReq>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    match crate::skills::save_local_skill(&cfg.skills, &req.name, &req.content) {
        Ok(path) => Json(json!({
            "ok": true,
            "path": crate::config::normalize_display_path(&path.to_string_lossy()),
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn delete_admin_skill(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let cfg = state.config.read().await;
    match crate::skills::delete_local_skill(&cfg.skills, &name) {
        Ok(()) => Json(json!({ "ok": true, "deleted": name })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}
