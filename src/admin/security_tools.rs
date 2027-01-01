use super::*;

// ---------------------------------------------------------------------------
// Phase 1 (v0.15.0): Security Guards (Redaction + HITL Approval), Audit Export, Web Doctor
// ---------------------------------------------------------------------------

pub(super) async fn get_security_guards(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let pending = state.approvals.list_pending();
    let session_approved = state.approvals.list_session_approved();
    let desktop_blocked_window_keywords = cfg
        .policies
        .first()
        .map(|p| p.desktop_policy.blocked_window_keywords.clone())
        .unwrap_or_else(crate::config::default_blocked_window_keywords);
    let proxy_addr = state.sandbox_proxy.listen_addr().map(|a| a.to_string());
    let sandbox_capabilities =
        crate::sandbox::detect_sandbox_capabilities(&cfg.security.sandbox.srt_binary, proxy_addr);
    let sandbox_proxy_events = state.sandbox_proxy.recent_events(30);
    let sandbox_session_domains = state.sandbox_proxy.session_allowed_domains();
    let local_nic_ips = crate::security::local_interface_ips();
    Json(json!({
        "redaction": cfg.security.redaction,
        "approval": cfg.security.approval,
        "sandbox": cfg.security.sandbox,
        "sandbox_capabilities": sandbox_capabilities,
        "sandbox_proxy_events": sandbox_proxy_events,
        "sandbox_session_domains": sandbox_session_domains,
        "max_requests_per_minute": cfg.security.max_requests_per_minute,
        "allowed_hosts": cfg.server.allowed_hosts,
        "local_nic_ips": local_nic_ips,
        "max_output_bytes": cfg.security.max_output_bytes,
        "desktop_blocked_window_keywords": desktop_blocked_window_keywords,
        "pending_approvals": pending,
        "session_approved": session_approved,
    }))
}

#[derive(Deserialize)]
pub(super) struct UpdateSecurityGuardsReq {
    redaction: Option<crate::redaction::RedactionConfig>,
    approval: Option<crate::approval::ApprovalConfig>,
    sandbox: Option<crate::sandbox::SandboxConfig>,
    max_requests_per_minute: Option<u32>,
    allowed_hosts: Option<Vec<String>>,
    max_output_bytes: Option<usize>,
    desktop_blocked_window_keywords: Option<Vec<String>>,
}

pub(super) async fn update_security_guards(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateSecurityGuardsReq>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        if let Some(rpm) = req.max_requests_per_minute {
            cfg.security.max_requests_per_minute = rpm.min(10_000);
        }
        if let Some(hosts) = req.allowed_hosts {
            cfg.server.allowed_hosts = hosts
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(max_bytes) = req.max_output_bytes {
            cfg.security.max_output_bytes = max_bytes.clamp(4096, 512 * 1024);
        }
        if let Some(kws) = req.desktop_blocked_window_keywords {
            let cleaned: Vec<String> = kws
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            for p in &mut cfg.policies {
                p.desktop_policy.blocked_window_keywords = cleaned.clone();
            }
        }
        if let Some(mut r) = req.redaction {
            r.custom_patterns = r
                .custom_patterns
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            r.allowlist = r
                .allowlist
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            cfg.security.redaction = r;
        }
        if let Some(mut a) = req.approval {
            a.timeout_secs = a.timeout_secs.clamp(10, 300);
            a.require_approval_tools = a
                .require_approval_tools
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            a.require_approval_keywords = a
                .require_approval_keywords
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            cfg.security.approval = a;
        }
        if let Some(mut sb) = req.sandbox {
            let clean_vec = |v: Vec<String>| -> Vec<String> {
                v.into_iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            sb.srt_binary = if sb.srt_binary.trim().is_empty() {
                "srt".to_string()
            } else {
                sb.srt_binary.trim().to_string()
            };
            sb.extra_protected_paths = clean_vec(sb.extra_protected_paths);
            sb.deny_read_paths = clean_vec(sb.deny_read_paths);
            sb.allow_write_extra = clean_vec(sb.allow_write_extra);
            sb.outbound_proxy.allowed_domains = clean_vec(sb.outbound_proxy.allowed_domains);
            sb.outbound_proxy.denied_domains = clean_vec(sb.outbound_proxy.denied_domains);
            cfg.security.sandbox = sb;
        }
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    let sync_err = state
        .sync_sandbox_runtime()
        .await
        .err()
        .map(|e| e.to_string());
    let cfg = state.config.read().await;
    let proxy_addr = state.sandbox_proxy.listen_addr().map(|a| a.to_string());
    let sandbox_capabilities =
        crate::sandbox::detect_sandbox_capabilities(&cfg.security.sandbox.srt_binary, proxy_addr);
    Json(json!({
        "saved": true,
        "redaction": cfg.security.redaction,
        "approval": cfg.security.approval,
        "sandbox": cfg.security.sandbox,
        "sandbox_capabilities": sandbox_capabilities,
        "sandbox_sync_error": sync_err,
    }))
    .into_response()
}

pub(super) async fn list_pending_approvals(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let enabled = state.config.read().await.security.approval.enabled;
    let pending = state.approvals.list_pending();
    let session_approved = state.approvals.list_session_approved();
    Json(json!({
        "enabled": enabled,
        "pending": pending,
        "session_approved": session_approved,
    }))
}

#[derive(Deserialize)]
pub(super) struct DecideApprovalReq {
    decision: crate::approval::ApprovalDecision,
}

pub(super) async fn decide_approval(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalReq>,
) -> impl IntoResponse {
    match state.approvals.decide(&id, req.decision) {
        Ok(view) => Json(json!({ "ok": true, "approval": view })).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e }))).into_response(),
    }
}

pub(super) async fn clear_session_approvals(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    state.approvals.clear_session_approved();
    state.sandbox_proxy.clear_session_domains();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
pub(super) struct AuditExportQuery {
    format: Option<String>,
    tool: Option<String>,
    status: Option<String>,
    workspace: Option<String>,
    keyword: Option<String>,
    limit: Option<i64>,
}

pub(super) async fn export_audits(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AuditExportQuery>,
) -> impl IntoResponse {
    let fmt = q.format.as_deref().unwrap_or("csv").trim().to_lowercase();
    let limit = q.limit.unwrap_or(2000).clamp(1, 10_000);
    let tool_opt = q.tool;
    let status_opt = q.status;
    let ws_opt = q.workspace;
    let kw_opt = q.keyword;
    let rows = match state
        .db
        .run(move |db| {
            db.query_audits(
                tool_opt.as_deref(),
                status_opt.as_deref(),
                ws_opt.as_deref(),
                kw_opt.as_deref(),
                limit,
            )
        })
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    if fmt == "jsonl" || fmt == "ndjson" || fmt == "json" {
        let mut body = String::new();
        for row in &rows {
            if let Ok(line) = serde_json::to_string(row) {
                body.push_str(&line);
                body.push('\n');
            }
        }
        return (
            StatusCode::OK,
            [
                (
                    http::header::CONTENT_TYPE,
                    "application/x-ndjson; charset=utf-8",
                ),
                (
                    http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"mcp-audits.jsonl\"",
                ),
            ],
            body,
        )
            .into_response();
    }

    let mut csv = String::from(
        "id,timestamp,token_name,client_ip,workspace,tool_name,status,duration_ms,args_summary,error_msg\n",
    );
    for r in &rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            r.id,
            csv_escape(&r.timestamp),
            csv_escape(&r.token_name),
            csv_escape(&r.client_ip),
            csv_escape(&r.workspace),
            csv_escape(&r.tool_name),
            csv_escape(&r.status),
            r.duration_ms,
            csv_escape(&r.args_summary),
            csv_escape(r.error_message.as_deref().unwrap_or("")),
        ));
    }
    (
        StatusCode::OK,
        [
            (http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"mcp-audits.csv\"",
            ),
        ],
        csv,
    )
        .into_response()
}

pub(super) async fn run_doctor_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match crate::doctor::run_doctor(&state.config_path, None).await {
        Ok(report) => {
            let mut pass = 0usize;
            let mut warn = 0usize;
            let mut fail = 0usize;
            let items: Vec<serde_json::Value> = report
                .items
                .into_iter()
                .map(|i| {
                    let level = match i.level {
                        crate::doctor::CheckLevel::Pass => {
                            pass += 1;
                            "pass"
                        }
                        crate::doctor::CheckLevel::Warn => {
                            warn += 1;
                            "warn"
                        }
                        crate::doctor::CheckLevel::Fail => {
                            fail += 1;
                            "fail"
                        }
                    };
                    json!({
                        "level": level,
                        "name": i.name,
                        "detail": i.detail,
                        "hint": i.hint,
                    })
                })
                .collect();
            Json(json!({
                "items": items,
                "summary": { "pass": pass, "warn": warn, "fail": fail },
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

// ---------------------------------------------------------------------------
// Phase 2 (v0.16.0): Virtual Tool Groups (`/mcp/g/{id}`) & Tool Pinning (Rug-Pull Guard)
// ---------------------------------------------------------------------------

pub(super) async fn list_tool_groups_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let groups = state.config.read().await.tool_groups.clone();
    Json(groups)
}

pub(super) async fn list_tool_group_budgets_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let all_tools = crate::protocol_bridge::collect_tools_for_scope(&state, None, None).await;
    let total_bytes: usize = all_tools
        .iter()
        .map(crate::protocol_bridge::estimate_tool_schema_bytes)
        .sum();
    let total_tokens = crate::protocol_bridge::estimate_tokens_from_bytes(total_bytes);

    let groups_cfg = state.config.read().await.tool_groups.clone();
    let mut group_budgets = Vec::with_capacity(groups_cfg.len());
    const LAZY_META_TOKENS: usize = 420;

    for g in &groups_cfg {
        let matched: Vec<_> = all_tools
            .iter()
            .filter(|t| g.matches_tool(t.name.as_ref()))
            .collect();
        let eager_bytes: usize = matched
            .iter()
            .map(|t| crate::protocol_bridge::estimate_tool_schema_bytes(t))
            .sum();
        let eager_tokens = crate::protocol_bridge::estimate_tokens_from_bytes(eager_bytes);
        let effective_tool_count = if g.lazy_mode { 3 } else { matched.len() };
        let effective_tokens = if g.lazy_mode {
            LAZY_META_TOKENS.min(eager_tokens)
        } else {
            eager_tokens
        };
        let saved_pct = if eager_tokens > effective_tokens && eager_tokens > 0 {
            ((eager_tokens - effective_tokens) * 100) / eager_tokens
        } else {
            0
        };
        group_budgets.push(json!({
            "id": g.id,
            "name": g.name,
            "lazy_mode": g.lazy_mode,
            "tool_count": matched.len(),
            "eager_schema_bytes": eager_bytes,
            "eager_estimated_tokens": eager_tokens,
            "effective_tool_count": effective_tool_count,
            "effective_estimated_tokens": effective_tokens,
            "saved_pct": saved_pct,
            "budget_level": crate::protocol_bridge::budget_level_for_tokens(effective_tokens),
        }));
    }

    let profile_names = [
        "full",
        "daily-office",
        "coding-core",
        "ops-readonly",
        "patrol-only",
        "desktop-rpa",
    ];
    let mut profile_budgets = Vec::with_capacity(profile_names.len());
    for prof in profile_names {
        let matched: Vec<_> = all_tools
            .iter()
            .filter(|t| crate::config::tool_allowed_by_profile(prof, t.name.as_ref()))
            .collect();
        let bytes: usize = matched
            .iter()
            .map(|t| crate::protocol_bridge::estimate_tool_schema_bytes(t))
            .sum();
        let tokens = crate::protocol_bridge::estimate_tokens_from_bytes(bytes);
        profile_budgets.push(json!({
            "profile": prof,
            "tool_count": matched.len(),
            "schema_bytes": bytes,
            "estimated_tokens": tokens,
            "budget_level": crate::protocol_bridge::budget_level_for_tokens(tokens),
        }));
    }

    Json(json!({
        "total_available_tools": all_tools.len(),
        "total_schema_bytes": total_bytes,
        "total_estimated_tokens": total_tokens,
        "total_budget_level": crate::protocol_bridge::budget_level_for_tokens(total_tokens),
        "groups": group_budgets,
        "profiles": profile_budgets,
    }))
}

pub(super) fn sanitize_group_id(raw: &str) -> Result<String, String> {
    let id = raw.trim().to_string();
    if id.is_empty() || id.len() > 64 {
        return Err("分组 ID 不能为空且长度不能超过 64".to_string());
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("分组 ID 仅支持英文字母、数字、连字符(-)与下划线(_)".to_string());
    }
    Ok(id)
}

pub(super) async fn create_tool_group_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<crate::config::ToolGroupConfig>,
) -> impl IntoResponse {
    let id = match sanitize_group_id(&req.id) {
        Ok(id) => id,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    };
    req.id = id.clone();
    if req.name.trim().is_empty() {
        req.name = id.clone();
    }
    {
        let mut cfg = state.config.write().await;
        if cfg.tool_groups.iter().any(|g| g.id == id) {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("分组 '{}' 已存在", id) })),
            )
                .into_response();
        }
        cfg.tool_groups.push(req.clone());
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(req).into_response()
}

pub(super) async fn update_tool_group_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(mut req): Json<crate::config::ToolGroupConfig>,
) -> impl IntoResponse {
    req.id = id.clone();
    if req.name.trim().is_empty() {
        req.name = id.clone();
    }
    {
        let mut cfg = state.config.write().await;
        let Some(existing) = cfg.tool_groups.iter_mut().find(|g| g.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("分组 '{}' 不存在", id) })),
            )
                .into_response();
        };
        *existing = req.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(req).into_response()
}

pub(super) async fn delete_tool_group_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let before = cfg.tool_groups.len();
        cfg.tool_groups.retain(|g| g.id != id);
        if cfg.tool_groups.len() == before {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("分组 '{}' 不存在", id) })),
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
    Json(json!({ "deleted": true })).into_response()
}

pub(super) async fn list_tool_pins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let pins = state.tool_pins.list_pins();
    let tampered_count = pins.iter().filter(|p| p.tampered).count();
    Json(json!({
        "pins": pins,
        "tampered_count": tampered_count,
    }))
}

#[derive(Deserialize)]
pub(super) struct ToolPinKeyReq {
    key: String,
}

pub(super) async fn approve_tool_pin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToolPinKeyReq>,
) -> impl IntoResponse {
    match state.tool_pins.approve_pin(&req.key) {
        Ok(rec) => Json(json!({ "ok": true, "pin": rec })).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e }))).into_response(),
    }
}

pub(super) async fn remove_tool_pin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToolPinKeyReq>,
) -> impl IntoResponse {
    let removed = state.tool_pins.remove_pin(&req.key);
    Json(json!({ "removed": removed })).into_response()
}

// ---------------------------------------------------------------------------
// Phase 3 (v0.17.0): One-Click Local Client Sync & Protocol Bridge REST Tools
// ---------------------------------------------------------------------------

pub(super) async fn detect_local_clients_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let title = state
        .config
        .read()
        .await
        .server
        .mcp_title
        .clone()
        .unwrap_or_else(|| "mcp-server-box".to_string());
    let clients = crate::client_sync::detect_local_clients(&title);
    Json(json!({
        "default_server_name": title,
        "clients": clients,
    }))
}

#[derive(Deserialize)]
pub(super) struct SyncLocalClientReq {
    client_id: String,
    #[serde(default)]
    server_name: String,
    endpoint_url: String,
    #[serde(default)]
    token: String,
}

pub(super) async fn sync_local_client_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SyncLocalClientReq>,
) -> impl IntoResponse {
    let sname = if req.server_name.trim().is_empty() {
        state
            .config
            .read()
            .await
            .server
            .mcp_title
            .clone()
            .unwrap_or_else(|| "mcp-server-box".to_string())
    } else {
        req.server_name.trim().to_string()
    };
    match crate::client_sync::sync_local_client(
        &req.client_id,
        &sname,
        &req.endpoint_url,
        &req.token,
    ) {
        Ok(res) => Json(json!({ "ok": true, "result": res })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub(super) async fn discover_local_client_upstreams_api(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let (existing_ids, self_title) = {
        let cfg = state.config.read().await;
        let ids: Vec<String> = cfg.upstreams.iter().map(|u| u.id.clone()).collect();
        let title = cfg
            .server
            .mcp_title
            .clone()
            .unwrap_or_else(|| "mcp-server-box".to_string());
        (ids, title)
    };
    let servers = crate::client_sync::discover_local_client_servers(&existing_ids, &self_title);
    Json(json!({ "servers": servers }))
}

#[derive(Deserialize)]
pub(super) struct ImportLocalClientUpstreamsReq {
    client_id: String,
    names: Vec<String>,
}

pub(super) async fn import_local_client_upstreams_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ImportLocalClientUpstreamsReq>,
) -> impl IntoResponse {
    if req.names.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "请至少选择一个要导入的 MCP 服务" })),
        )
            .into_response();
    }
    let existing_ids: Vec<String> = state
        .config
        .read()
        .await
        .upstreams
        .iter()
        .map(|u| u.id.clone())
        .collect();
    let (imported, skipped) = match crate::client_sync::extract_importable_upstreams(
        &req.client_id,
        &req.names,
        &existing_ids,
    ) {
        Ok(res) => res,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };

    let imported_ids: Vec<String> = imported.iter().map(|u| u.id.clone()).collect();
    if !imported.is_empty() {
        {
            let mut cfg = state.config.write().await;
            cfg.upstreams.extend(imported.clone());
        }
        if let Err(e) = state.persist_config().await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        // Trigger background probe for newly imported upstreams
        let upstreams_pool = state.upstream_pool.clone();
        tokio::spawn(async move {
            for u in imported {
                let _ = upstreams_pool.refresh_upstream(&u).await;
            }
        });
    }

    Json(json!({
        "ok": true,
        "imported_count": imported_ids.len(),
        "imported_ids": imported_ids,
        "skipped": skipped,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub(super) struct JsonlPromptQuery {
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    profile: Option<String>,
}

pub(super) async fn export_jsonl_prompt_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<JsonlPromptQuery>,
) -> impl IntoResponse {
    let tools_list = crate::protocol_bridge::collect_tools_for_scope(
        &state,
        q.group.as_deref(),
        q.profile.as_deref(),
    )
    .await;
    let title = state
        .config
        .read()
        .await
        .server
        .mcp_title
        .clone()
        .unwrap_or_else(|| "mcp-server-box".to_string());
    let prompt = crate::protocol_bridge::compile_jsonl_tool_prompt(&tools_list, &title);
    let char_count = prompt.chars().count();
    let estimated_tokens = crate::protocol_bridge::estimate_tokens_from_bytes(prompt.len());
    Json(json!({
        "prompt": prompt,
        "tool_count": tools_list.len(),
        "char_count": char_count,
        "estimated_tokens": estimated_tokens,
        "group": q.group.unwrap_or_default(),
        "profile": q.profile.unwrap_or_default(),
    }))
}

pub(super) async fn list_rest_bridges_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: 插件「协议桥接网关」已停用" })),
        )
            .into_response();
    }
    let bridges = state.config.read().await.rest_bridges.clone();
    Json(bridges).into_response()
}

pub(super) async fn create_rest_bridge_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<crate::protocol_bridge::RestBridgeToolConfig>,
) -> impl IntoResponse {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: 插件「协议桥接网关」已停用" })),
        )
            .into_response();
    }
    let id = match sanitize_group_id(&req.id) {
        Ok(id) => id,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    };
    if req.url_template.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "url_template 不能为空" })),
        )
            .into_response();
    }
    req.id = id.clone();
    {
        let mut cfg = state.config.write().await;
        if cfg.rest_bridges.iter().any(|r| r.id == id) {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("REST 工具 '{}' 已存在", id) })),
            )
                .into_response();
        }
        cfg.rest_bridges.push(req.clone());
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(req).into_response()
}

pub(super) async fn update_rest_bridge_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(mut req): Json<crate::protocol_bridge::RestBridgeToolConfig>,
) -> impl IntoResponse {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: 插件「协议桥接网关」已停用" })),
        )
            .into_response();
    }
    req.id = id.clone();
    {
        let mut cfg = state.config.write().await;
        let Some(existing) = cfg.rest_bridges.iter_mut().find(|r| r.id == id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("REST 工具 '{}' 不存在", id) })),
            )
                .into_response();
        };
        *existing = req.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(req).into_response()
}

pub(super) async fn delete_rest_bridge_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: 插件「协议桥接网关」已停用" })),
        )
            .into_response();
    }
    {
        let mut cfg = state.config.write().await;
        let before = cfg.rest_bridges.len();
        cfg.rest_bridges.retain(|r| r.id != id);
        if cfg.rest_bridges.len() == before {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("REST 工具 '{}' 不存在", id) })),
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
    Json(json!({ "deleted": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct TestRestBridgeReq {
    #[serde(default)]
    arguments: serde_json::Map<String, serde_json::Value>,
}

pub(super) async fn test_rest_bridge_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<TestRestBridgeReq>,
) -> impl IntoResponse {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: 插件「协议桥接网关」已停用" })),
        )
            .into_response();
    }
    let rb = {
        let cfg = state.config.read().await;
        cfg.rest_bridges.iter().find(|r| r.id == id).cloned()
    };
    let Some(rb) = rb else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("REST 工具 '{}' 不存在", id) })),
        )
            .into_response();
    };
    let started = std::time::Instant::now();
    match crate::protocol_bridge::execute_rest_bridge_tool_detailed(&rb, &req.arguments).await {
        Ok((rendered_url, status, raw_text)) => {
            let redaction_cfg = state.config.read().await.security.redaction.clone();
            let (result, redacted_hits) = crate::redaction::redact_text(&raw_text, &redaction_cfg);
            Json(json!({
                "ok": true,
                "status": status,
                "rendered_url": rendered_url,
                "duration_ms": started.elapsed().as_millis(),
                "redacted_hits": redacted_hits,
                "result": result,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "ok": false,
                "duration_ms": started.elapsed().as_millis(),
                "error": e.to_string(),
            })),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// v0.18.0: Admin TOTP 2FA Management
// ---------------------------------------------------------------------------

pub(super) async fn totp_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let is_pbkdf2 = cfg.admin.password_hash.starts_with("$pbkdf2-sha256$");
    Json(json!({
        "totp_enabled": cfg.admin.totp_enabled,
        "password_kdf": if is_pbkdf2 { "PBKDF2-HMAC-SHA256 (600k)" } else { "SHA-256 (下次登录自动升级)" },
    }))
}

pub(super) async fn totp_setup_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let username = state.config.read().await.admin.username.clone();
    let secret = crate::crypto::generate_totp_secret();
    let otpauth_uri = crate::crypto::build_totp_uri(&username, &secret);
    Json(json!({
        "secret": secret,
        "otpauth_uri": otpauth_uri,
    }))
}

#[derive(Deserialize)]
pub(super) struct TotpEnableReq {
    secret: String,
    code: String,
}

pub(super) async fn totp_enable_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TotpEnableReq>,
) -> impl IntoResponse {
    if state.config.read().await.admin.totp_enabled {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "TOTP 2FA 已启用，请先验证管理员密码与当前动态码停用后再重新绑定" })),
        )
            .into_response();
    }
    let clean_secret: String = req
        .secret
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '='))
        .collect();
    if clean_secret.len() < 26 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "TOTP Base32 密钥长度不足（至少 128-bit / 26 位 Base32）" })),
        )
            .into_response();
    }
    match crate::crypto::verify_totp_step(&clean_secret, req.code.trim()) {
        Some(step) => {
            // Consume the setup time-step so the same 6-digit code cannot be replayed immediately after enabling
            let _ = state.rate_limiter.consume_totp_step(step);
        }
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "6 位动态验证码不正确，请检查手机时间同步与密钥后重试" })),
            )
                .into_response();
        }
    }
    let encrypted = crate::crypto::encrypt_secret(&state.config_path, &clean_secret);
    {
        let mut cfg = state.config.write().await;
        if cfg.admin.totp_enabled {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": "TOTP 2FA 已启用，请先停用后再重新绑定" })),
            )
                .into_response();
        }
        cfg.admin.totp_enabled = true;
        cfg.admin.totp_secret = Some(encrypted);
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "totp_enabled": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct TotpDisableReq {
    password: String,
    #[serde(default)]
    code: String,
}

pub(super) async fn totp_disable_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TotpDisableReq>,
) -> impl IntoResponse {
    let (expected_hash, totp_enabled, totp_secret_enc) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.password_hash.clone(),
            cfg.admin.totp_enabled,
            cfg.admin.totp_secret.clone(),
        )
    };
    if !crate::crypto::verify_password_async(req.password.clone(), expected_hash)
        .await
        .0
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "管理员密码不正确" })),
        )
            .into_response();
    }
    if totp_enabled {
        let sec = totp_secret_enc
            .as_deref()
            .map(|enc| crate::crypto::decrypt_secret(&state.config_path, enc))
            .unwrap_or_default();
        if sec.is_empty() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "error": "TOTP 密钥解密失败（.master.key 缺失或已损坏），请执行 mcp-server-box reset-password 恢复"
                })),
            )
                .into_response();
        }
        match crate::crypto::verify_totp_step(&sec, req.code.trim()) {
            Some(step) if state.rate_limiter.consume_totp_step(step) => {}
            Some(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "该 TOTP 动态码已被使用，请等待下一组 6 位验证码" })),
                )
                    .into_response();
            }
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "当前 TOTP 验证码不正确" })),
                )
                    .into_response();
            }
        }
    }
    {
        let mut cfg = state.config.write().await;
        cfg.admin.totp_enabled = false;
        cfg.admin.totp_secret = None;
    }
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "totp_enabled": false })).into_response()
}
