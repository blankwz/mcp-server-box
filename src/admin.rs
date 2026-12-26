use crate::config::{
    generate_secret, normalize_display_path, sha256_hex, DesktopPolicy, OAuthClientConfig,
    PolicyProfile, SecurityMode, TokenConfig, UpstreamMcpConfig, UpstreamPolicyMode,
    UpstreamPolicyRule, UpstreamTransport, WorkspaceConfig, WorkspacePermission,
};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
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
        .route("/api/admin/auth-status", get(admin_auth_status))
        .route("/api/admin/setup", post(admin_initial_setup))
        .route("/api/admin/login", post(admin_login))
        .route("/api/admin/ws", get(admin_ws_handler))
        .route(
            "/_magpie/plugin/{token}/_magpie/bridge.js",
            get(serve_plugin_bridge_js),
        )
        .route(
            "/_magpie/plugin/{token}/_panel/{idx}/_magpie/bridge.js",
            get(serve_plugin_panel_bridge_js),
        )
        .route(
            "/_magpie/plugin/{token}/_panel/{idx}/{*path}",
            get(serve_plugin_panel_asset),
        )
        .route(
            "/_magpie/plugin/{token}/{*path}",
            get(serve_plugin_page_asset),
        )
        .with_state(Arc::clone(&state));

    let protected = Router::new()
        .route("/api/admin/logout", post(admin_logout))
        .route("/api/admin/status", get(get_status))
        .route("/api/admin/config/reload", post(reload_config_api))
        .route("/api/admin/config/reload-status", get(get_reload_status_api))
        .route("/api/admin/previews", get(list_previews_api).post(create_preview_api))
        .route("/api/admin/previews/{id}", delete(revoke_preview_api))
        .route("/api/admin/shares", get(list_shares_api).delete(revoke_all_shares_api))
        .route("/api/admin/shares/{id}", delete(revoke_share_api))
        .route("/api/admin/questions", get(list_questions_api))
        .route("/api/admin/questions/{id}/answer", post(answer_question_api))
        .route("/api/admin/questions/{id}/cancel", post(cancel_question_api))
        .route("/api/admin/gemini-api/status", get(gemini_api_status_api))
        .route("/api/admin/gemini-api/config", put(gemini_api_update_config_api))
        .route("/api/admin/gemini-api/install", post(gemini_api_install_api))
        .route("/api/admin/gemini-api/install-skill", post(gemini_api_install_skill_api))
        .route("/api/admin/gemini-web/status", get(gemini_web_status_api))
        .route("/api/admin/gemini-web/config", put(gemini_web_update_config_api))
        .route("/api/admin/gemini-web/install", post(gemini_web_install_api))
        .route("/api/admin/gemini-web/start", post(gemini_web_start_api))
        .route("/api/admin/gemini-web/stop", post(gemini_web_stop_api))
        .route("/api/admin/gemini-web/models", get(gemini_web_models_api))
        .route("/api/admin/gemini-web/doctor", get(gemini_web_doctor_api))
        .route("/api/admin/gemini-web/keepalive", post(gemini_web_keepalive_api))
        .route("/api/admin/gemini-web/chat", post(gemini_web_chat_api))
        .route(
            "/api/admin/patrol/cards",
            get(list_patrol_cards_api).post(upsert_patrol_card_api),
        )
        .route("/api/admin/patrol/cards/{id}", delete(delete_patrol_card_api))
        .route(
            "/api/admin/patrol/directives",
            get(list_patrol_directives_api).post(create_patrol_directive_api),
        )
        .route(
            "/api/admin/patrol/directives/{id}",
            delete(delete_patrol_directive_api),
        )
        .route(
            "/api/admin/workers",
            get(list_cli_workers_api).post(dispatch_cli_worker_api),
        )
        .route("/api/admin/bots/templates", get(list_bot_templates_api))
        .route("/api/admin/bots/sync-state", get(get_bot_sync_state_api))
        .route(
            "/api/admin/bots/remote-schedules",
            post(upsert_remote_schedule_api),
        )
        .route(
            "/api/admin/bots/remote-schedules/{id}",
            delete(delete_remote_schedule_api),
        )
        .route(
            "/api/admin/bots",
            get(list_bots_api).post(upsert_bot_api),
        )
        .route("/api/admin/bots/{id}", delete(delete_bot_api))
        .route("/api/admin/mode", put(set_mode))
        .route("/api/admin/kill-switch", post(set_kill_switch))
        .route("/api/admin/kill-switch/revoke-all", post(revoke_all_sessions_api))
        .route("/api/admin/diagnostics/wire", get(get_wire_diag_api))
        .route("/api/admin/diagnostics/wire/arm", post(arm_wire_diag_api))
        .route("/api/admin/diagnostics/wire/disarm", post(disarm_wire_diag_api))
        .route("/api/admin/diagnostics/health", get(get_dual_track_health_api))
        .route("/api/admin/diagnostics/export", get(export_sanitized_diagnostics_api))
        .route("/api/admin/processes", get(list_processes))
        .route("/api/admin/processes/{id}/stop", post(stop_process))
        .route("/api/admin/terminals", get(list_terminals_api))
        .route("/api/admin/terminals/{id}", delete(close_terminal_api))
        .route("/api/admin/clients/export-manifests", get(export_client_manifests_api))
        .route("/api/admin/clients/export-bundle.zip", get(export_client_bundle_zip_api))
        .route("/api/admin/nodes", get(list_nodes_api))
        .route("/api/admin/nodes/{name}/ping", post(ping_node_api))
        .route("/api/admin/nodes/{name}/shutdown", post(shutdown_node_api))
        .route("/api/admin/oauth/device/pending", get(list_pending_device_codes_api))
        .route("/api/admin/oauth/device/approve", post(approve_device_code_api))
        .route("/api/admin/inflight", get(list_inflight_api))
        .route("/api/admin/inflight/{id}/cancel", post(cancel_inflight_api))
        .route("/api/admin/workspaces", get(list_workspaces).post(add_workspace))
        .route(
            "/api/admin/workspaces/{name}",
            put(update_workspace).delete(delete_workspace),
        )
        .route(
            "/api/admin/workspaces/{name}/mcpignore",
            get(get_mcpignore).put(put_mcpignore),
        )
        .route(
            "/api/admin/workspaces/{name}/vision",
            get(get_workspace_vision_api).put(put_workspace_vision_api),
        )
        .route(
            "/api/admin/workspaces/{name}/vision/generate",
            post(generate_workspace_vision_api),
        )
        .route(
            "/api/admin/workspaces/{name}/files",
            get(list_workspace_files_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks",
            get(list_workspace_tasks_api).post(create_workspace_task_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}",
            get(get_workspace_task_api)
                .put(update_workspace_task_api)
                .delete(delete_workspace_task_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/snapshots",
            get(list_task_snapshots_api),
        )
        .route(
            "/api/admin/workspaces/{name}/worktrees",
            get(list_workspace_worktrees_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/worktree",
            post(create_task_worktree_api).delete(delete_task_worktree_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/worktree/diff",
            get(get_task_worktree_diff_api),
        )
        .route("/api/admin/policies", get(list_policies))
        .route("/api/admin/policies/{id}", put(update_policy))
        .route("/api/admin/upstreams", get(list_upstreams).post(create_upstream))
        .route(
            "/api/admin/upstreams/{id}",
            put(update_upstream).delete(delete_upstream),
        )
        .route("/api/admin/upstreams/{id}/refresh", post(refresh_upstream))
        .route("/api/admin/limits", put(update_limits))
        .route("/api/admin/tokens", get(list_tokens).post(create_token))
        .route("/api/admin/tokens/{id}/policy", put(update_token_policy))
        .route("/api/admin/tokens/{id}/workspaces", put(update_token_workspaces))
        .route("/api/admin/tokens/{id}/expires", put(update_token_expires))
        .route("/api/admin/tokens/{id}/profile", put(update_token_profile))
        .route("/api/admin/tokens/{id}/auth-compat", put(update_token_auth_compat))
        .route("/api/admin/tokens/{id}/revoke", post(revoke_token))
        .route("/api/admin/tokens/{id}/restore", post(restore_token))
        .route("/api/admin/tokens/{id}", put(update_token_meta).delete(delete_token))
        .route("/api/admin/oauth-clients", get(list_oauth_clients).post(create_oauth_client))
        .route(
            "/api/admin/oauth-clients/{client_id}",
            put(update_oauth_client).delete(delete_oauth_client),
        )
        .route("/api/admin/fs/browse", get(browse_fs))
        .route("/api/admin/audits", get(list_audits))
        .route("/api/admin/audits/export", get(export_audits))
        .route("/api/admin/audits/purge", post(purge_audits))
        .route(
            "/api/admin/security/guards",
            get(get_security_guards).put(update_security_guards),
        )
        .route("/api/admin/approvals", get(list_pending_approvals))
        .route("/api/admin/approvals/{id}/decide", post(decide_approval))
        .route(
            "/api/admin/approvals/clear-session",
            post(clear_session_approvals),
        )
        .route("/api/admin/doctor", get(run_doctor_api))
        .route(
            "/api/admin/tool-groups",
            get(list_tool_groups_api).post(create_tool_group_api),
        )
        .route(
            "/api/admin/tool-groups/budgets",
            get(list_tool_group_budgets_api),
        )
        .route(
            "/api/admin/tool-groups/{id}",
            put(update_tool_group_api).delete(delete_tool_group_api),
        )
        .route("/api/admin/security/tool-pins", get(list_tool_pins_api))
        .route(
            "/api/admin/security/tool-pins/approve",
            post(approve_tool_pin_api),
        )
        .route(
            "/api/admin/security/tool-pins/remove",
            post(remove_tool_pin_api),
        )
        .route("/api/admin/clients/detect", get(detect_local_clients_api))
        .route("/api/admin/clients/sync", post(sync_local_client_api))
        .route(
            "/api/admin/clients/discover-upstreams",
            get(discover_local_client_upstreams_api),
        )
        .route(
            "/api/admin/clients/import-upstreams",
            post(import_local_client_upstreams_api),
        )
        .route(
            "/api/admin/protocol-bridge/jsonl-prompt",
            get(export_jsonl_prompt_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools",
            get(list_rest_bridges_api).post(create_rest_bridge_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools/{id}",
            put(update_rest_bridge_api).delete(delete_rest_bridge_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools/{id}/test",
            post(test_rest_bridge_api),
        )
        .route("/api/admin/rustxng/status", get(get_rustxng_status_api))
        .route("/api/admin/rustxng/config", put(update_rustxng_config_api))
        .route("/api/admin/rustxng/start", post(start_rustxng_api))
        .route("/api/admin/rustxng/stop", post(stop_rustxng_api))
        .route("/api/admin/rustxng/test-search", post(test_rustxng_search_api))
        .route("/api/admin/ops/overview", get(get_ops_overview_api))
        .route("/api/admin/ops/tasks", post(create_ops_task_api))
        .route(
            "/api/admin/ops/tasks/{id}",
            put(update_ops_task_api).delete(delete_ops_task_api),
        )
        .route(
            "/api/admin/ops/tasks/{id}/generate-script",
            post(generate_ops_script_api),
        )
        .route(
            "/api/admin/ops/tasks/{id}/approve",
            post(approve_ops_script_api),
        )
        .route("/api/admin/ops/tasks/{id}/run", post(run_ops_task_api))
        .route("/api/admin/ops/reports", get(list_ops_reports_api))
        .route("/api/admin/ops/reports/{id}", delete(delete_ops_report_api))
        .route("/api/admin/ops/notify", put(update_ops_notify_api))
        .route("/api/admin/ops/notify/test", post(test_ops_notify_api))
        .route("/api/admin/channels/overview", get(get_channels_overview_api))
        .route("/api/admin/channels/items", post(create_channel_api))
        .route(
            "/api/admin/channels/items/{id}",
            put(update_channel_api).delete(delete_channel_api),
        )
        .route("/api/admin/channels/items/{id}/send", post(send_channel_api))
        .route(
            "/api/admin/channels/messages",
            get(list_channel_messages_api).delete(clear_channel_messages_api),
        )
        .route("/api/admin/channels/market", get(get_channels_market_api))
        .route("/api/admin/agent-logs", get(list_agent_logs_api))
        .route("/api/admin/agent-logs/{id}", delete(delete_agent_log_api))
        .route(
            "/api/admin/magpie/config",
            get(get_magpie_config_api).put(update_magpie_config_api),
        )
        .route("/api/admin/magpie/test", post(test_magpie_connection_api))
        .route("/api/admin/sessions", get(list_sessions_api))
        .route(
            "/api/admin/sessions/{session_key}",
            get(get_session_detail_api).delete(delete_session_api),
        )
        .route("/api/admin/usage/overview", get(get_usage_overview_api))
        .route("/api/admin/usage/requests", get(list_usage_requests_api))
        .route("/api/admin/chat/providers", get(get_chat_providers_api))
        .route("/api/admin/chat/instructions", put(update_chat_instructions_api))
        .route("/api/admin/chat/send", post(chat_send_api))
        .route("/api/admin/chat/stream", post(chat_stream_api))
        .route("/api/admin/chat/approve", post(chat_approve_api))
        .route("/api/admin/settings", get(get_settings))
        .route("/api/admin/account", put(update_account))
        .route("/api/admin/account/totp/status", get(totp_status_api))
        .route("/api/admin/account/totp/setup", post(totp_setup_api))
        .route("/api/admin/account/totp/enable", post(totp_enable_api))
        .route("/api/admin/account/totp/disable", post(totp_disable_api))
        .route("/api/admin/network", put(update_network))
        .route("/api/admin/mcp-identity", put(update_mcp_identity))
        .route("/api/admin/tunnel/status", get(get_tunnel_status_api))
        .route("/api/admin/tunnel/config", put(update_tunnel_config_api))
        .route("/api/admin/tunnel/start", post(start_tunnel_api))
        .route("/api/admin/tunnel/stop", post(stop_tunnel_api))
        .route(
            "/api/admin/quick-phrases",
            get(get_quick_phrases_api).put(update_quick_phrases_api),
        )
        .route(
            "/api/admin/quick-phrases/open-picker",
            post(open_quick_phrase_picker_api),
        )
        .route("/api/admin/export-agent-bundle", post(export_agent_bundle))
        .route("/api/admin/snapshots", get(list_snapshots))
        .route("/api/admin/snapshots/{id}/diff", get(snapshot_diff))
        .route("/api/admin/snapshots/{id}/rollback", post(rollback_snapshot))
        .route("/api/admin/snapshots/batch-rollback", post(batch_rollback_snapshots))
        .route("/api/admin/skills", get(list_admin_skills).post(save_admin_skill))
        .route("/api/admin/skills/config", put(update_skills_config))
        .route(
            "/api/admin/skills/{name}",
            get(get_admin_skill_content).delete(delete_admin_skill),
        )
        // Magpie-compatible Plugin System APIs
        .route("/api/admin/plugins", get(list_plugins_api))
        .route("/api/admin/plugins/add", post(add_plugin_api))
        .route("/api/admin/plugins/reload", post(reload_plugins_api))
        .route("/api/admin/plugins/local-magpie", get(scan_local_magpie_api))
        .route("/api/admin/plugins/settings", put(update_plugins_settings_api))
        .route("/api/admin/plugins/discover", get(discover_plugins_api))
        .route("/api/admin/plugins/detail", get(plugin_detail_api))
        .route("/api/admin/plugins/{id}/enabled", put(toggle_plugin_enabled_api))
        .route("/api/admin/plugins/{id}/options", put(update_plugin_options_api))
        .route(
            "/api/admin/plugins/{id}/auth",
            get(get_plugin_auth_api)
                .put(set_plugin_auth_api)
                .delete(delete_plugin_auth_api),
        )
        .route(
            "/api/admin/plugins/{id}/tools/{tool_name}/call",
            post(call_plugin_tool_api),
        )
        .route("/api/admin/plugins/{id}", delete(remove_plugin_api))
        .route("/api/plugin-pages/read", post(plugin_pages_read_api))
        .route("/api/plugin-pages/options", post(plugin_pages_options_api))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            plugin_route_gate_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            admin_auth_middleware,
        ))
        .with_state(state);

    public
        .merge(protected)
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(middleware::from_fn(admin_origin_guard_middleware))
}

const MAX_ADMIN_SESSIONS: usize = 256;

async fn insert_admin_session(
    state: &AppState,
    session_token: String,
    expires_at: chrono::DateTime<Utc>,
) {
    let now = Utc::now();
    let mut sessions = state.admin_sessions.write().await;
    sessions.retain(|_, exp| *exp > now);
    while sessions.len() >= MAX_ADMIN_SESSIONS {
        if let Some(oldest_key) = sessions
            .iter()
            .min_by_key(|(_, exp)| *exp)
            .map(|(k, _)| k.clone())
        {
            sessions.remove(&oldest_key);
        } else {
            break;
        }
    }
    sessions.insert(session_token, expires_at);
}

async fn admin_logout(State(state): State<Arc<AppState>>, headers: http::HeaderMap) -> impl IntoResponse {
    let token = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Admin "))
        });
    if let Some(t) = token {
        state.admin_sessions.write().await.remove(t);
    }
    Json(json!({ "ok": true }))
}

async fn validate_admin_session(state: &AppState, token: &str) -> bool {
    let now = Utc::now();
    let sessions = state.admin_sessions.read().await;
    sessions.get(token).map(|exp| *exp > now).unwrap_or(false)
}

/// Verify Origin header on mutating Admin API requests (`POST`/`PUT`/`PATCH`/`DELETE`)
/// to defend against cross-site local port probing & CSRF.
/// - Requests without an `Origin` header (CLI tools like curl / remote-push) are allowed
///   because `x-admin-token` authentication is already enforced.
/// - When `Origin` is present, its host must match `X-Forwarded-Host` / `Host`, or both
///   origin and target host must be local loopback (`localhost`, `127.0.0.1`, `::1`).
pub(crate) fn validate_admin_write_origin_headers(
    method: &http::Method,
    origin_hdr: Option<&str>,
    host_hdr: Option<&str>,
) -> Result<(), &'static str> {
    if matches!(
        *method,
        http::Method::GET | http::Method::HEAD | http::Method::OPTIONS
    ) {
        return Ok(());
    }
    let Some(origin_raw) = origin_hdr.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let origin_url = url::Url::parse(origin_raw).map_err(|_| "invalid Origin header")?;
    let origin_host = origin_url
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .ok_or("Origin missing host")?;

    let is_loopback = |h: &str| matches!(h, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    let req_host_only = host_hdr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let first = raw.split(',').next().unwrap_or(raw).trim();
            if first.starts_with('[') {
                first
                    .split(']')
                    .next()
                    .map(|s| format!("{}]", s).to_ascii_lowercase())
                    .unwrap_or_else(|| first.to_ascii_lowercase())
            } else {
                first
                    .split(':')
                    .next()
                    .unwrap_or(first)
                    .to_ascii_lowercase()
            }
        });

    if let Some(target_host) = req_host_only {
        if origin_host == target_host || (is_loopback(&origin_host) && is_loopback(&target_host)) {
            return Ok(());
        }
        return Err("CSRF Origin mismatch on mutating admin endpoint");
    }

    if is_loopback(&origin_host) {
        return Ok(());
    }
    Err("CSRF Origin rejected on mutating admin endpoint")
}

async fn admin_origin_guard_middleware(req: Request, next: Next) -> Response {
    let origin_hdr = req
        .headers()
        .get(http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let host_hdr = req
        .headers()
        .get("x-forwarded-host")
        .or_else(|| req.headers().get(http::header::HOST))
        .and_then(|v| v.to_str().ok());

    if let Err(reason) = validate_admin_write_origin_headers(req.method(), origin_hdr, host_hdr) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": reason })),
        )
            .into_response();
    }
    next.run(req).await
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

async fn admin_auth_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(json!({
        "initialized": !cfg.admin.password_hash.trim().is_empty(),
        "username": cfg.admin.username,
        "version": env!("CARGO_PKG_VERSION")
    }))
}

#[derive(Deserialize)]
struct InitialSetupReq {
    username: String,
    password: String,
}

async fn admin_initial_setup(
    State(state): State<Arc<AppState>>,
    Json(req): Json<InitialSetupReq>,
) -> impl IntoResponse {
    let username = req.username.trim().to_string();
    if username.is_empty() || username.len() > 64 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "管理员账号长度需为 1-64 个字符" })),
        )
            .into_response();
    }
    if req.password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "密码长度至少需要 6 位" })),
        )
            .into_response();
    }

    {
        let cfg = state.config.read().await;
        if !cfg.admin.password_hash.trim().is_empty() {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "管理员账号已初始化，请使用登录接口" })),
            )
                .into_response();
        }
    }
    let hashed = crate::crypto::hash_password_async(req.password.clone()).await;
    let ttl_hours = {
        let mut cfg = state.config.write().await;
        if !cfg.admin.password_hash.trim().is_empty() {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "管理员账号已初始化，请使用登录接口" })),
            )
                .into_response();
        }
        cfg.admin.username = username.clone();
        cfg.admin.password_hash = hashed;
        cfg.admin.session_ttl_hours
    };

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    let session_token = generate_secret("adm_", 24);
    let now = Utc::now();
    let expires_at = now + Duration::hours(ttl_hours as i64);
    insert_admin_session(&state, session_token.clone(), expires_at).await;

    (
        StatusCode::OK,
        Json(json!({
            "token": session_token,
            "username": username,
            "expires_at": expires_at.to_rfc3339()
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct LoginReq {
    #[serde(default)]
    username: Option<String>,
    password: String,
    #[serde(default)]
    totp_code: Option<String>,
}

async fn admin_login(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: http::HeaderMap,
    Json(req): Json<LoginReq>,
) -> impl IntoResponse {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(&headers, &peer_ip);
    if let Err(retry_secs) = state.rate_limiter.check_login_allowed(&client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": format!("登录失败次数过多，IP 已被临时锁定，请 {} 秒后重试", retry_secs),
                "retry_after_secs": retry_secs
            })),
        )
            .into_response();
    }

    let (expected_user, expected_hash, ttl_hours, totp_enabled, totp_secret_enc) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.username.clone(),
            cfg.admin.password_hash.clone(),
            cfg.admin.session_ttl_hours,
            cfg.admin.totp_enabled,
            cfg.admin.totp_secret.clone(),
        )
    };
    if expected_hash.trim().is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "首次启动尚未设置管理员密码，请先完成初始化向导" })),
        )
            .into_response();
    }
    let username_ok = match req.username.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => crate::crypto::ct_eq(u.as_bytes(), expected_user.as_bytes()),
        None => true,
    };
    let (pw_ok, needs_upgrade) =
        crate::crypto::verify_password_async(req.password.clone(), expected_hash.clone()).await;
    if !username_ok || !pw_ok {
        let locked = state.rate_limiter.record_login_failure(&client_ip);
        let msg = if let Some(secs) = locked {
            format!("密码错误次数过多，已锁定 {} 秒", secs)
        } else {
            "invalid admin username or password".to_string()
        };
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": msg }))).into_response();
    }

    if totp_enabled {
        let secret = totp_secret_enc
            .as_deref()
            .map(|s| crate::crypto::decrypt_secret(&state.config_path, s))
            .unwrap_or_default();
        if secret.is_empty() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "error": "TOTP 密钥解密失败（.master.key 缺失或已损坏），请执行 mcp-server-box reset-password 恢复"
                })),
            )
                .into_response();
        }
        let code = req.totp_code.as_deref().unwrap_or("").trim();
        if code.is_empty() {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "error": "需要输入 6 位 TOTP 双因素验证码",
                    "totp_required": true
                })),
            )
                .into_response();
        }
        match crate::crypto::verify_totp_step(&secret, code) {
            Some(step) if state.rate_limiter.consume_totp_step(step) => {}
            Some(_) => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({
                        "error": "该 TOTP 动态码已被使用，请等待下一组 6 位验证码",
                        "totp_required": true
                    })),
                )
                    .into_response();
            }
            None => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({
                        "error": "TOTP 验证码错误或已过期",
                        "totp_required": true
                    })),
                )
                    .into_response();
            }
        }
    }

    state.rate_limiter.record_login_success(&client_ip);

    // Transparently upgrade legacy bare SHA-256 password hash to PBKDF2-HMAC-SHA256
    if needs_upgrade {
        let upgraded = crate::crypto::hash_password_async(req.password.clone()).await;
        {
            let mut cfg = state.config.write().await;
            cfg.admin.password_hash = upgraded;
        }
        let _ = state.persist_config().await;
    }

    let session_token = generate_secret("adm_", 24);
    let now = Utc::now();
    let expires_at = now + Duration::hours(ttl_hours as i64);
    insert_admin_session(&state, session_token.clone(), expires_at).await;

    (
        StatusCode::OK,
        Json(json!({
            "token": session_token,
            "username": expected_user,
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
    headers: http::HeaderMap,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let origin_hdr = headers
        .get(http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let host_hdr = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(http::header::HOST))
        .and_then(|v| v.to_str().ok());
    if let Err(reason) =
        validate_admin_write_origin_headers(&http::Method::POST, origin_hdr, host_hdr)
    {
        return (StatusCode::FORBIDDEN, reason).into_response();
    }
    let token = match q.token.as_deref() {
        Some(t) if validate_admin_session(&state, t).await => t.to_string(),
        _ => return (StatusCode::UNAUTHORIZED, "unauthorized").into_response(),
    };
    ws.on_upgrade(move |socket| handle_ws(socket, state, token))
}

async fn handle_ws(mut socket: WebSocket, state: Arc<AppState>, session_token: String) {
    let mut rx = state.audit_tx.subscribe();
    let mut auth_check = tokio::time::interval(std::time::Duration::from_secs(30));
    auth_check.tick().await;
    loop {
        tokio::select! {
            _ = auth_check.tick() => {
                if !validate_admin_session(&state, &session_token).await {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            res = rx.recv() => {
                match res {
                    Ok(rec) => {
                        if !validate_admin_session(&state, &session_token).await {
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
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

async fn list_inflight_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let items = state.inflight.list();
    let cooldowns = state.cooldowns.list_active();
    Json(json!({
        "items": items,
        "count": items.len(),
        "cooldowns": cooldowns,
    }))
}

async fn cancel_inflight_api(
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
    blocked_command_patterns: Vec<String>,
}

async fn list_policies(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(PoliciesOverviewDto {
        policies: cfg.policies.clone(),
        max_output_bytes: cfg.security.max_output_bytes,
        shell_timeout_secs: cfg.security.shell_timeout_secs,
        blocked_command_patterns: cfg.security.blocked_command_patterns.clone(),
    })
}

#[derive(Deserialize)]
struct UpdatePolicyReq {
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(updated).into_response()
}

#[derive(Deserialize)]
struct UpdateLimitsReq {
    max_output_bytes: usize,
    shell_timeout_secs: u64,
    #[serde(default)]
    blocked_command_patterns: Option<Vec<String>>,
}

async fn update_limits(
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "saved": true })).into_response()
}

#[derive(Serialize)]
struct TokenView {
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

async fn list_tokens(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let today_start = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.with_timezone(&chrono::Utc).to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT00:00:00Z").to_string());
    let usage_map = state.db.get_token_usage_stats(&today_start);
    let cfg = state.config.read().await;
    let views: Vec<TokenView> = cfg
        .tokens
        .iter()
        .map(|t| {
            let (last_used_at, today_calls, total_calls) = usage_map
                .get(&t.name)
                .cloned()
                .unwrap_or((None, 0, 0));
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
struct CreateTokenReq {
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

fn default_low() -> String {
    "low".to_string()
}

fn normalize_and_validate_tool_profile(raw: &str) -> Result<String, String> {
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
    let allowed = ["", "full", "coding-core", "ops-readonly", "patrol-only", "desktop-rpa"];
    if !allowed.contains(&norm.as_str()) {
        return Err(format!(
            "不支持的 tool_profile '{}'（可选: full, coding-core, ops-readonly, patrol-only, desktop-rpa 或 group:<分组ID>）",
            raw
        ));
    }
    Ok(if norm == "full" { String::new() } else { norm })
}

async fn create_token(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateTokenReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "name is required" }))).into_response();
    }
    let stored_profile = match normalize_and_validate_tool_profile(&req.tool_profile) {
        Ok(p) => p,
        Err(msg) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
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
struct UpdateTokenMetaReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    app_name: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    ip_whitelist: Option<Vec<String>>,
}

async fn update_token_meta(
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
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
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
struct UpdateTokenProfileReq {
    tool_profile: String,
}

async fn update_token_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenProfileReq>,
) -> impl IntoResponse {
    let stored = match normalize_and_validate_tool_profile(&req.tool_profile) {
        Ok(p) => p,
        Err(msg) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
    };
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.tool_profile = stored.clone();
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "id": id, "tool_profile": stored })).into_response()
}

#[derive(Deserialize)]
struct UpdateTokenAuthCompatReq {
    #[serde(default)]
    allow_url_token: Option<bool>,
    #[serde(default)]
    allow_basic_auth: Option<bool>,
}

async fn update_token_auth_compat(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenAuthCompatReq>,
) -> impl IntoResponse {
    let (allow_url_token, allow_basic_auth) = {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({
        "id": id,
        "allow_url_token": allow_url_token,
        "allow_basic_auth": allow_basic_auth
    }))
    .into_response()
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

#[derive(Deserialize)]
struct UpdateTokenExpiresReq {
    expires_in_days: Option<i64>,
}

async fn update_token_expires(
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
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.expires_at = next_expires;
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "id": id, "expires_at": next_expires.map(|e| e.to_rfc3339()) })).into_response()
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

async fn restore_token(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    {
        let mut cfg = state.config.write().await;
        let Some(tok) = cfg.tokens.iter_mut().find(|t| t.id == id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "token not found" }))).into_response();
        };
        tok.revoked = false;
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "restored": id })).into_response()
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
    workspace: Option<String>,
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
        q.workspace.as_deref(),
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
    include_files: Option<bool>,
}

#[derive(Serialize)]
struct BrowseFsEntry {
    name: String,
    path: String,
    has_git: bool,
    is_dir: bool,
}

async fn browse_fs(Query(q): Query<BrowseFsQuery>) -> impl IntoResponse {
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

async fn snapshot_diff(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let db = Arc::clone(&state.db);
    let computed = tokio::task::spawn_blocking(move || -> Result<Option<serde_json::Value>, String> {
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

async fn list_oauth_clients(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let today_start = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.with_timezone(&chrono::Utc).to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT00:00:00Z").to_string());
    let usage_map = state.db.get_token_usage_stats(&today_start);
    let cfg = state.config.read().await;
    let views: Vec<OAuthClientView> = cfg
        .oauth_clients
        .iter()
        .map(|c| {
            let direct = usage_map.get(&c.name);
            let prefixed = usage_map.get(&format!("oauth:{}", c.name));
            let today_calls =
                direct.map(|x| x.1).unwrap_or(0) + prefixed.map(|x| x.1).unwrap_or(0);
            let total_calls =
                direct.map(|x| x.2).unwrap_or(0) + prefixed.map(|x| x.2).unwrap_or(0);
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

fn default_true_oauth() -> bool {
    true
}

#[derive(Deserialize)]
struct CreateOAuthClientReq {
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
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
struct UpdateOAuthClientReq {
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

async fn update_oauth_client(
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
        let Some(client) = cfg.oauth_clients.iter_mut().find(|c| c.client_id == client_id) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "oauth client not found" }))).into_response();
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
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "updated": client_id, "synced_tokens": synced_tokens })).into_response()
}

async fn delete_oauth_client(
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
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "oauth client not found" }))).into_response();
        };
        cfg.oauth_clients.retain(|c| c.client_id != client_id);
        let linked_token_name = format!("oauth:{}", name);
        let tok_before = cfg.tokens.len();
        cfg.tokens.retain(|t| t.name != linked_token_name);
        removed_tokens = tok_before - cfg.tokens.len();
    }
    if let Err(e) = state.persist_config().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response();
    }
    Json(json!({ "deleted": client_id, "removed_tokens": removed_tokens })).into_response()
}

// =========================================================================
// System Settings: Admin Account/Password, Bind Port, Password-Protected Log Purge
// =========================================================================

#[derive(Clone, Serialize)]
struct LanInterfaceInfo {
    interface: String,
    ip: String,
    prefix: u8,
    is_private: bool,
}

fn detect_lan_interfaces() -> Vec<LanInterfaceInfo> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for (iface_name, data) in networks.list() {
        for net in data.ip_networks() {
            if let std::net::IpAddr::V4(v4) = net.addr {
                if v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_multicast()
                {
                    continue;
                }
                let ip_str = v4.to_string();
                if seen.insert(ip_str.clone()) {
                    list.push(LanInterfaceInfo {
                        interface: iface_name.clone(),
                        ip: ip_str,
                        prefix: net.prefix,
                        is_private: v4.is_private(),
                    });
                }
            }
        }
    }
    list.sort_by(|a, b| {
        let rank = |item: &LanInterfaceInfo| -> u8 {
            if item.ip.starts_with("192.168.") {
                0
            } else if item.ip.starts_with("10.") {
                1
            } else if item.is_private {
                2
            } else {
                3
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.ip.cmp(&b.ip))
            .then_with(|| a.interface.cmp(&b.interface))
    });
    list
}

fn detect_lan_interfaces_cached() -> Vec<LanInterfaceInfo> {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration as StdDuration, Instant};
    type LanCache = Option<(Instant, Vec<LanInterfaceInfo>)>;
    static CACHE: OnceLock<Mutex<LanCache>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ts, ref list)) = *guard {
            if ts.elapsed() < StdDuration::from_secs(30) {
                return list.clone();
            }
        }
    }
    let fresh = detect_lan_interfaces();
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some((Instant::now(), fresh.clone()));
    fresh
}

async fn get_settings(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (
        username,
        session_ttl_hours,
        bind,
        ip_whitelist,
        db_path,
        mcp_title,
        mcp_icon_url,
    ) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.username.clone(),
            cfg.admin.session_ttl_hours,
            cfg.server.bind.clone(),
            cfg.security.ip_whitelist.clone(),
            cfg.server.db_path.clone(),
            cfg.server.mcp_title.clone(),
            cfg.server.mcp_icon_url.clone(),
        )
    };
    let (host, port) = bind
        .rsplit_once(':')
        .map(|(h, p)| (h.to_string(), p.parse::<u16>().unwrap_or(8787)))
        .unwrap_or_else(|| ("127.0.0.1".to_string(), 8787));
    let lan_interfaces = tokio::task::spawn_blocking(detect_lan_interfaces_cached)
        .await
        .unwrap_or_default();
    Json(json!({
        "username": username,
        "session_ttl_hours": session_ttl_hours,
        "bind": bind,
        "host": host,
        "port": port,
        "active_bind": state.active_bind,
        "restart_required": bind != state.active_bind,
        "ip_whitelist": ip_whitelist,
        "lan_interfaces": lan_interfaces,
        "config_path": state.config_path.to_string_lossy(),
        "db_path": db_path,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "mcp_title": mcp_title,
        "mcp_icon_url": mcp_icon_url
    }))
}

#[derive(Deserialize)]
struct UpdateAccountReq {
    current_password: String,
    #[serde(default)]
    new_username: Option<String>,
    #[serde(default)]
    new_password: Option<String>,
    #[serde(default)]
    session_ttl_hours: Option<u64>,
}

async fn update_account(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateAccountReq>,
) -> impl IntoResponse {
    let mut password_changed = false;
    let current_hash = state.config.read().await.admin.password_hash.clone();
    if !crate::crypto::verify_password_async(req.current_password.clone(), current_hash)
        .await
        .0
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "当前管理员密码不正确" })),
        )
            .into_response();
    }
    let new_hash = if let Some(pw) = req.new_password.as_deref() {
        if !pw.is_empty() {
            if pw.len() < 6 {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "新密码长度至少需要 6 位" })),
                )
                    .into_response();
            }
            Some(crate::crypto::hash_password_async(pw.to_string()).await)
        } else {
            None
        }
    } else {
        None
    };
    {
        let mut cfg = state.config.write().await;
        if let Some(u) = req.new_username.as_deref().map(str::trim) {
            if u.is_empty() || u.len() > 64 {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "管理员账号长度需为 1-64 个字符" })),
                )
                    .into_response();
            }
            cfg.admin.username = u.to_string();
        }
        if let Some(h) = new_hash {
            cfg.admin.password_hash = h;
            password_changed = true;
        }
        if let Some(ttl) = req.session_ttl_hours {
            cfg.admin.session_ttl_hours = ttl.clamp(1, 720);
        }
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    if password_changed {
        state.admin_sessions.write().await.clear();
    }

    let username = state.config.read().await.admin.username.clone();
    Json(json!({
        "saved": true,
        "username": username,
        "relogin_required": password_changed
    }))
    .into_response()
}

#[derive(Deserialize)]
struct UpdateNetworkReq {
    host: String,
    port: u16,
    #[serde(default)]
    ip_whitelist: Option<Vec<String>>,
}

async fn update_network(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateNetworkReq>,
) -> impl IntoResponse {
    let host = req.host.trim();
    if host.is_empty() || req.port == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "监听地址不能为空且端口需在 1-65535 之间" })),
        )
            .into_response();
    }
    let bind_str = if host.contains(':') && !host.starts_with('[') {
        format!("[{}]:{}", host, req.port)
    } else {
        format!("{}:{}", host, req.port)
    };
    if bind_str.parse::<std::net::SocketAddr>().is_err() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("无效的监听地址: '{}'（示例：127.0.0.1 或局域网网卡 IP）", bind_str) })),
        )
            .into_response();
    }

    let cleaned_whitelist = if let Some(raw_list) = req.ip_whitelist {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for item in raw_list {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.parse::<std::net::IpAddr>().is_err() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("无效的白名单 IP：'{}'（请输入标准 IPv4 或 IPv6 地址，如 192.168.1.50）", trimmed) })),
                )
                    .into_response();
            }
            if seen.insert(trimmed.to_string()) {
                out.push(trimmed.to_string());
            }
        }
        Some(out)
    } else {
        None
    };

    // Probe port availability if different from currently active bind
    let port_available = if bind_str == state.active_bind {
        true
    } else {
        std::net::TcpListener::bind(&bind_str).is_ok()
    };

    let saved_whitelist = {
        let mut cfg = state.config.write().await;
        cfg.server.bind = bind_str.clone();
        if let Some(wl) = cleaned_whitelist {
            cfg.security.ip_whitelist = wl;
        }
        cfg.security.ip_whitelist.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    Json(json!({
        "saved": true,
        "bind": bind_str,
        "active_bind": state.active_bind,
        "ip_whitelist": saved_whitelist,
        "port_available": port_available,
        "restart_required": bind_str != state.active_bind
    }))
    .into_response()
}

#[derive(Deserialize)]
struct UpdateMcpIdentityReq {
    #[serde(default)]
    mcp_title: Option<String>,
    #[serde(default)]
    mcp_icon_url: Option<String>,
}

async fn update_mcp_identity(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateMcpIdentityReq>,
) -> impl IntoResponse {
    let title = req
        .mcp_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if let Some(ref t) = title {
        if t.chars().count() > 64 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "MCP 默认名称长度不能超过 64 个字符" })),
            )
                .into_response();
        }
    }

    let icon_url = match req
        .mcp_icon_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw) => match crate::web::validate_mcp_icon_url(raw) {
            Ok(valid) => Some(valid),
            Err(err) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response();
            }
        },
    };

    {
        let mut cfg = state.config.write().await;
        cfg.server.mcp_title = title.clone();
        cfg.server.mcp_icon_url = icon_url.clone();
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    Json(json!({
        "saved": true,
        "mcp_title": title,
        "mcp_icon_url": icon_url
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PurgeAuditsReq {
    password: String,
    #[serde(default = "default_purge_scope")]
    scope: String, // "all" | "older_than_days"
    #[serde(default)]
    days: Option<i64>,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    include_snapshots: bool,
    #[serde(default)]
    only_rolled_back_snapshots: bool,
}

fn default_purge_scope() -> String {
    "all".to_string()
}

async fn purge_audits(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PurgeAuditsReq>,
) -> impl IntoResponse {
    let (expected_user, expected_hash) = {
        let cfg = state.config.read().await;
        (cfg.admin.username.clone(), cfg.admin.password_hash.clone())
    };
    if !crate::crypto::verify_password_async(req.password.clone(), expected_hash)
        .await
        .0
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "管理员密码验证失败，已拒绝清除日志" })),
        )
            .into_response();
    }

    let older_than = match req.scope.as_str() {
        "older_than_days" => Some(req.days.unwrap_or(7).max(1)),
        _ => None,
    };

    let db = Arc::clone(&state.db);
    let ws_owned = req.workspace.clone();
    let include_snapshots = req.include_snapshots;
    let only_rb = req.only_rolled_back_snapshots;
    let (deleted_audits, deleted_snapshots) = match tokio::task::spawn_blocking(move || {
        let deleted_audits = db.purge_audits(older_than, ws_owned.as_deref())?;
        let deleted_snapshots = if include_snapshots {
            db.purge_snapshots(only_rb).unwrap_or(0)
        } else {
            0
        };
        db.vacuum();
        Ok::<(usize, usize), anyhow::Error>((deleted_audits, deleted_snapshots))
    })
    .await
    {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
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

    // Leave a tamper-evident audit marker recording the purge action itself
    let ws_tag = req.workspace.as_deref().unwrap_or("").trim();
    let summary = format!(
        "scope={} workspace={} deleted_audits={} deleted_snapshots={}",
        req.scope,
        if ws_tag.is_empty() { "ALL" } else { ws_tag },
        deleted_audits,
        deleted_snapshots
    );
    if let Ok(rec) = state.db.insert_audit_with_workspace(
        &format!("admin:{}", expected_user),
        "admin-ui",
        ws_tag,
        "admin_purge_logs",
        &summary,
        0,
        "ok",
        None,
    ) {
        state.emit_audit(rec);
    }

    Json(json!({
        "deleted_audits": deleted_audits,
        "deleted_snapshots": deleted_snapshots
    }))
    .into_response()
}

// =========================================================================
// Agent Bundle Exporter (Direct folder write + Smart MCP JSON Merge)
// =========================================================================

#[derive(Deserialize)]
struct ExportAgentBundleReq {
    agent: String, // "claude_code" | "cursor" | "agents"
    target_dir: String,
    #[serde(default)]
    mcp_json_content: Option<String>,
    #[serde(default)]
    skill_content: Option<String>,
    #[serde(default)]
    command_content: Option<String>,
    #[serde(default)]
    include_mcp: bool,
    #[serde(default)]
    include_skills: bool,
    #[serde(default)]
    include_command: bool,
    #[serde(default = "default_conflict_mode")]
    mcp_conflict_mode: String, // "merge" | "overwrite" | "skip"
    #[serde(default)]
    dry_run: bool,
}

fn default_conflict_mode() -> String {
    "merge".to_string()
}

fn expand_user_dir(raw: &str) -> std::path::PathBuf {
    let t = raw.trim();
    if t == "~" {
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::PathBuf::from(h);
        }
    }
    if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\")) {
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::PathBuf::from(h).join(rest);
        }
    }
    std::path::PathBuf::from(t)
}

async fn export_agent_bundle(Json(req): Json<ExportAgentBundleReq>) -> impl IntoResponse {
    let base = expand_user_dir(&req.target_dir);
    if req.target_dir.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "target_dir is required" })),
        )
            .into_response();
    }

    let (mcp_rel, skill_rel, cmd_rel) = match req.agent.as_str() {
        "claude_code" => (
            ".mcp.json",
            ".claude/skills/mcp-server-box/SKILL.md",
            ".claude/commands/box.md",
        ),
        "cursor" => (
            ".cursor/mcp.json",
            ".cursor/rules/mcp-server-box.mdc",
            ".cursor/commands/box.md",
        ),
        _ => (
            ".mcp.json",
            ".agents/skills/mcp-server-box/SKILL.md",
            ".agents/workflows/box.md",
        ),
    };

    let mut plan: Vec<(&str, std::path::PathBuf, Option<String>)> = Vec::new();
    if req.include_mcp {
        plan.push(("mcp", base.join(mcp_rel), req.mcp_json_content.clone()));
    }
    if req.include_skills {
        plan.push(("skills", base.join(skill_rel), req.skill_content.clone()));
    }
    if req.include_command {
        plan.push(("command", base.join(cmd_rel), req.command_content.clone()));
    }

    if req.dry_run {
        let items: Vec<serde_json::Value> = plan
            .iter()
            .map(|(kind, p, _)| {
                json!({
                    "kind": kind,
                    "path": normalize_display_path(&p.to_string_lossy()),
                    "exists": p.exists()
                })
            })
            .collect();
        return Json(json!({ "dry_run": true, "files": items })).into_response();
    }

    let mut results = Vec::new();
    for (kind, path, content_opt) in plan {
        let Some(content) = content_opt else {
            continue;
        };
        let existed = path.exists();
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("创建目录失败 {}: {}", parent.display(), e) })),
                )
                    .into_response();
            }
        }

        let action = if kind == "mcp" && existed {
            match req.mcp_conflict_mode.as_str() {
                "skip" => "skipped",
                "overwrite" => {
                    if let Err(e) = std::fs::write(&path, content.as_bytes()) {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "error": format!("写入 {} 失败: {}", path.display(), e) })),
                        )
                            .into_response();
                    }
                    "overwritten"
                }
                _ => {
                    // Smart merge: preserve existing mcpServers entries and upsert `mcp-server-box`
                    let merged = (|| -> anyhow::Result<String> {
                        let existing_str = std::fs::read_to_string(&path)?;
                        let mut existing_val: serde_json::Value =
                            serde_json::from_str(&existing_str).unwrap_or_else(|_| json!({}));
                        let new_val: serde_json::Value = serde_json::from_str(&content)?;
                        let new_entry = new_val
                            .get("mcpServers")
                            .and_then(|s| s.get("mcp-server-box"))
                            .cloned()
                            .ok_or_else(|| anyhow::anyhow!("invalid mcpServers payload"))?;
                        if !existing_val.is_object() {
                            existing_val = json!({});
                        }
                        if let Some(root_obj) = existing_val.as_object_mut() {
                            if !root_obj.get("mcpServers").map(|v| v.is_object()).unwrap_or(false) {
                                root_obj.insert("mcpServers".to_string(), json!({}));
                            }
                            if let Some(servers) =
                                root_obj.get_mut("mcpServers").and_then(|v| v.as_object_mut())
                            {
                                servers.insert("mcp-server-box".to_string(), new_entry);
                            }
                        }
                        Ok(serde_json::to_string_pretty(&existing_val)?)
                    })();
                    let final_text = match merged {
                        Ok(s) => s,
                        Err(_) => content.clone(),
                    };
                    if let Err(e) = std::fs::write(&path, final_text.as_bytes()) {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "error": format!("合并写入 {} 失败: {}", path.display(), e) })),
                        )
                            .into_response();
                    }
                    "merged"
                }
            }
        } else {
            if let Err(e) = std::fs::write(&path, content.as_bytes()) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("写入 {} 失败: {}", path.display(), e) })),
                )
                    .into_response();
            }
            if existed { "overwritten" } else { "created" }
        };

        results.push(json!({
            "kind": kind,
            "path": normalize_display_path(&path.to_string_lossy()),
            "action": action
        }));
    }

    Json(json!({ "ok": true, "files": results })).into_response()
}

// ============================================================
// Upstream MCP Proxy Management APIs
// ============================================================

#[derive(Serialize)]
struct UpstreamView {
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

fn mask_secret_preview(raw: Option<&str>) -> (bool, Option<String>) {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let prefix: String = s.chars().take(6).collect();
            (true, Some(format!("{}***", prefix)))
        }
        None => (false, None),
    }
}

async fn build_upstream_view(state: &AppState, u: &UpstreamMcpConfig) -> UpstreamView {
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

async fn list_upstreams(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct UpsertUpstreamReq {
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

fn default_true_admin() -> bool {
    true
}

fn sanitize_upstream_ident(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn validate_upstream_cfg(u: &UpstreamMcpConfig) -> Result<(), String> {
    if u.id.is_empty() || u.id.contains("__") {
        return Err("upstream id must be non-empty alphanumeric/_/- and cannot contain '__'".to_string());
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

async fn create_upstream(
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
        url: req.url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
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

async fn update_upstream(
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
            url: req.url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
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

async fn delete_upstream(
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

async fn refresh_upstream(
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

async fn list_admin_skills(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct UpdateSkillsConfigReq {
    enabled: Option<bool>,
    paths: Option<Vec<String>>,
    disabled_skills: Option<Vec<String>>,
}

async fn update_skills_config(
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

async fn get_admin_skill_content(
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
struct SaveSkillReq {
    name: String,
    content: String,
}

async fn save_admin_skill(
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

async fn delete_admin_skill(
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

// ============================================================
// Project Markdown Tasks (.mcp-server-box/tasks/*.md)
// ============================================================

#[derive(Deserialize)]
struct WorkspaceFilesQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Serialize)]
struct WorkspaceFileEntry {
    path: String,
    size: u64,
}

async fn list_workspace_files_api(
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
            let file_name = rel_str.rsplit('/').next().unwrap_or(&rel_str).to_lowercase();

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
            scored.push((rank, rel_str.len(), WorkspaceFileEntry { path: rel_str, size }));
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
struct TaskListQuery {
    status: Option<String>,
}

async fn list_workspace_tasks_api(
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
struct CreateTaskReq {
    title: String,
    priority: Option<String>,
    task_type: Option<String>,
    branch: Option<String>,
    body: Option<String>,
}

async fn create_workspace_task_api(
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
            if let Some(tt) = req.task_type.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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

async fn get_workspace_task_api(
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
struct UpdateTaskReq {
    title: Option<String>,
    status: Option<String>,
    priority: Option<String>,
    task_type: Option<String>,
    branch: Option<String>,
    body: Option<String>,
    progress_note: Option<String>,
}

async fn update_workspace_task_api(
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

async fn delete_workspace_task_api(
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

async fn list_task_snapshots_api(
    State(state): State<Arc<AppState>>,
    Path((name, task_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let ws_name = {
        let cfg = state.config.read().await;
        cfg.find_workspace(&name)
            .map(|w| w.name.clone())
            .unwrap_or(name)
    };
    match state.db.list_snapshots_for_task(&ws_name, &task_id, 100) {
        Ok(items) => Json(json!({ "workspace": ws_name, "task_id": task_id, "snapshots": items })).into_response(),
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

async fn list_workspace_worktrees_api(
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
struct CreateWorktreeReq {
    branch: Option<String>,
    base_ref: Option<String>,
}

async fn create_task_worktree_api(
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

async fn get_task_worktree_diff_api(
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
struct DeleteWorktreeQuery {
    force: Option<bool>,
    delete_branch: Option<bool>,
}

async fn delete_task_worktree_api(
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

fn tunnel_config_dir(state: &AppState) -> std::path::PathBuf {
    state
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf()
}

#[derive(Deserialize)]
struct UpdateTunnelConfigReq {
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

async fn get_tunnel_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let cfg_dir = tunnel_config_dir(&state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    Json(snap).into_response()
}

async fn update_tunnel_config_api(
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
            if !clean.is_empty()
                && !clean.starts_with("http://")
                && !clean.starts_with("https://")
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

async fn start_tunnel_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn stop_tunnel_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct AgentLogsQuery {
    workspace: Option<String>,
    q: Option<String>,
    limit: Option<usize>,
}

async fn list_agent_logs_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AgentLogsQuery>,
) -> impl IntoResponse {
    match state
        .db
        .list_agent_conversations(q.workspace.as_deref(), q.q.as_deref(), q.limit.unwrap_or(200))
    {
        Ok(items) => Json(json!({ "logs": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_agent_log_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state.db.delete_agent_conversation(id) {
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

fn resolve_mcp_prefix(cfg: &crate::config::AppConfig) -> String {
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

async fn get_quick_phrases_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn update_quick_phrases_api(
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

async fn open_quick_phrase_picker_api() -> impl IntoResponse {
    crate::tray::open_quick_phrase_picker();
    Json(json!({ "ok": true })).into_response()
}

// --- Magpie Multi-Model Orchestration & MCP Session / Usage APIs ---

fn resolve_range_since(range: Option<&str>) -> Option<String> {
    let now = Utc::now();
    match range.unwrap_or("all").trim().to_lowercase().as_str() {
        "today" => Some(now.format("%Y-%m-%dT00:00:00Z").to_string()),
        "24h" => Some((now - Duration::hours(24)).to_rfc3339()),
        "7d" => Some((now - Duration::days(7)).to_rfc3339()),
        "30d" => Some((now - Duration::days(30)).to_rfc3339()),
        _ => None,
    }
}

async fn get_magpie_config_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let m = &cfg.magpie;
    Json(json!({
        "enabled": m.enabled,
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
struct UpdateMagpieConfigReq {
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

async fn update_magpie_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateMagpieConfigReq>,
) -> impl IntoResponse {
    let base_url = req.base_url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty() || (!base_url.starts_with("http://") && !base_url.starts_with("https://"))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Magpie 网关地址必须以 http:// 或 https:// 开头" })),
        )
            .into_response();
    }
    let has_api_key = {
        let mut cfg = state.config.write().await;
        cfg.magpie.enabled = req.enabled;
        cfg.magpie.base_url = base_url.clone();
        if req.clear_api_key {
            cfg.magpie.api_key.clear();
        } else if let Some(k) = req.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
        !cfg.magpie.api_key.trim().is_empty()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("保存 Magpie 配置失败: {}", e) })),
        )
            .into_response();
    }
    Json(json!({
        "saved": true,
        "has_api_key": has_api_key,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct TestMagpieReq {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
}

async fn test_magpie_connection_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<TestMagpieReq>>,
) -> impl IntoResponse {
    let mut cfg = state.config.read().await.magpie.clone();
    if let Some(Json(req)) = body {
        if let Some(u) = req.base_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            cfg.base_url = u.to_string();
        }
        if let Some(k) = req.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
struct ListSessionsQuery {
    workspace: Option<String>,
    q: Option<String>,
    range: Option<String>,
    with_cache: Option<bool>,
    sort_by: Option<String>,
    limit: Option<usize>,
}

async fn list_sessions_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListSessionsQuery>,
) -> impl IntoResponse {
    let since = resolve_range_since(q.range.as_deref());
    let with_cache = q.with_cache.unwrap_or(true);
    let sort_by = q.sort_by.as_deref().unwrap_or("recent");
    let limit = q.limit.unwrap_or(200);
    match state.db.list_mcp_sessions(
        q.workspace.as_deref(),
        q.q.as_deref(),
        since.as_deref(),
        with_cache,
        sort_by,
        limit,
    ) {
        Ok(sessions) => Json(json!({ "sessions": sessions })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_session_detail_api(
    State(state): State<Arc<AppState>>,
    Path(session_key): Path<String>,
) -> impl IntoResponse {
    match state.db.get_mcp_session_detail(&session_key) {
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

async fn delete_session_api(
    State(state): State<Arc<AppState>>,
    Path(session_key): Path<String>,
) -> impl IntoResponse {
    match state.db.delete_mcp_session(&session_key) {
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
struct UsageOverviewQuery {
    workspace: Option<String>,
    range: Option<String>,
    with_cache: Option<bool>,
}

async fn get_usage_overview_api(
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
struct UsageRequestsQuery {
    workspace: Option<String>,
    model: Option<String>,
    session_key: Option<String>,
    range: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    format: Option<String>,
}

fn csv_escape(s: &str) -> String {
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

async fn list_usage_requests_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<UsageRequestsQuery>,
) -> impl IntoResponse {
    let since = resolve_range_since(q.range.as_deref());
    let is_csv = q.format.as_deref() == Some("csv");
    let limit = if is_csv {
        2000
    } else {
        q.limit.unwrap_or(50)
    };
    let offset = if is_csv { 0 } else { q.offset.unwrap_or(0) };
    match state.db.list_orchestrator_calls(
        q.workspace.as_deref(),
        q.model.as_deref(),
        q.session_key.as_deref(),
        since.as_deref(),
        limit,
        offset,
    ) {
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

fn find_in_path(bin: &str) -> Option<String> {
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

fn detect_local_cli_providers() -> Vec<serde_json::Value> {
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

async fn get_chat_providers_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let magpie_cfg = state.config.read().await.magpie.clone();
    let cli_providers = tokio::task::spawn_blocking(detect_local_cli_providers)
        .await
        .unwrap_or_default();
    let (magpie_ok, magpie_error, models) = match crate::magpie::list_models(&magpie_cfg).await {
        Ok(list) => (true, None, list),
        Err(e) => {
            let fallback = state.get_magpie_models_cached(&magpie_cfg).await;
            (false, Some(e.to_string()), fallback)
        }
    };
    Json(json!({
        "magpie_enabled": magpie_cfg.enabled,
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
struct UpdateChatInstructionsReq {
    custom_instructions: String,
}

async fn update_chat_instructions_api(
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

fn chat_openai_tools(mode: &str) -> Vec<serde_json::Value> {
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

fn is_chat_readonly_tool(name: &str) -> bool {
    matches!(
        name,
        "fs_tree" | "fs_read" | "fs_search" | "task_list" | "task_get"
    )
}

fn chat_tool_risk_note(name: &str) -> &'static str {
    match name {
        "fs_patch" | "fs_write" => "将修改工作空间文件（写入前自动创建快照可回滚）",
        "shell_exec" => "将在本机项目目录执行命令（受命令白名单与危险命令拦截保护）",
        "task_create" | "task_update" => "将创建或更新项目任务 Markdown 文件",
        _ => "将执行敏感操作，请确认参数无误后批准",
    }
}

#[derive(Deserialize, Default)]
struct ChatMentions {
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    task_ids: Vec<String>,
}

#[derive(Deserialize)]
struct ChatSendReq {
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
}

fn default_chat_mode() -> String {
    "ask".to_string()
}

#[derive(Deserialize)]
struct ChatApproveReq {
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
async fn run_chat_agent_loop(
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
                None,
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
                None,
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
                let _ = state.db.insert_orchestrator_call(&crate::db::OrchestratorCallRecord {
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
                });
                return Err(err_msg);
            }
        };

        last_usage = res.usage.clone();
        last_cost = res.cost_usd;
        last_dur = res.duration_ms;
        resolved_model_out = res.resolved_model.clone();
        turn_count += 1;

        let _ = state.db.insert_orchestrator_call(&crate::db::OrchestratorCallRecord {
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
            no_cache_tokens: res.usage.input_tokens.saturating_add(res.usage.output_tokens),
        });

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
                messages_json: serde_json::to_string(&messages).unwrap_or_else(|_| "[]".to_string()),
                turn_count,
                created_at: existing_created_at,
                updated_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.upsert_orchestrator_thread(&thread_rec);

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
                    .and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(ToString::to_string))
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
                messages_json: serde_json::to_string(&messages).unwrap_or_else(|_| "[]".to_string()),
                turn_count,
                created_at: existing_created_at,
                updated_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.upsert_orchestrator_thread(&thread_rec);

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
            let mut arg_map = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
                &tc.arguments,
            )
            .unwrap_or_default();
            if !workspace.is_empty() && !arg_map.contains_key("workspace") {
                arg_map.insert("workspace".to_string(), json!(workspace));
            }
            let out_text = match crate::mcp::tools::dispatch_tool(
                state,
                &admin_client,
                &tc.name,
                &arg_map,
            )
            .await
            {
                Ok(contents) => contents
                    .into_iter()
                    .filter_map(|c| serde_json::to_value(c).ok())
                    .filter_map(|v| v.get("text").and_then(|t| t.as_str()).map(ToString::to_string))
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

async fn chat_send_api(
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

    let existing = state.db.get_orchestrator_thread(&thread_id).ok().flatten();
    let mut messages: Vec<serde_json::Value> = existing
        .as_ref()
        .and_then(|t| serde_json::from_str(&t.messages_json).ok())
        .unwrap_or_default();

    if messages.is_empty() {
        let mut sys = format!(
            "You are the built-in AI assistant inside mcp-server-box (mode: {}). Workspace: '{}'. Be concise, accurate, and reply in the user's language.",
            mode,
            if workspace.is_empty() { "none" } else { &workspace }
        );
        if mode == "ask" {
            sys.push_str(" You are in read-only Ask mode. If the user asks to edit files, run commands, or update tasks, call `request_agent_mode` with a brief reason.");
        } else {
            sys.push_str(" You are in Agent mode and may call the provided workspace tools. Mutating or shell tools will automatically pause for user approval.");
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
            if let Ok(resolved) = crate::security::resolve_workspace_path(&cfg, &workspace, r, false)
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

    let magpie_session = crate::magpie::build_magpie_session_header(&workspace, &session_key, "chat");
    let title = existing
        .as_ref()
        .map(|t| t.title.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| prompt.lines().next().unwrap_or(prompt).chars().take(60).collect());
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
        None,
    )
    .await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e })),
        )
            .into_response(),
    }
}

async fn chat_stream_api(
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

        let existing = state_bg.db.get_orchestrator_thread(&thread_id).ok().flatten();
        let mut messages: Vec<serde_json::Value> = existing
            .as_ref()
            .and_then(|t| serde_json::from_str(&t.messages_json).ok())
            .unwrap_or_default();

        if messages.is_empty() {
            let mut sys = format!(
                "You are the built-in AI assistant inside mcp-server-box (mode: {}). Workspace: '{}'. Be concise, accurate, and reply in the user's language.",
                mode,
                if workspace.is_empty() { "none" } else { &workspace }
            );
            if mode == "ask" {
                sys.push_str(" You are in read-only Ask mode. If the user asks to edit files, run commands, or update tasks, call `request_agent_mode` with a brief reason.");
            } else {
                sys.push_str(" You are in Agent mode and may call the provided workspace tools. Mutating or shell tools will automatically pause for user approval.");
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
            .unwrap_or_else(|| prompt.lines().next().unwrap_or(&prompt).chars().take(60).collect());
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

async fn chat_approve_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatApproveReq>,
) -> impl IntoResponse {
    let thread_mutex = state.thread_lock(&req.thread_id);
    let _guard = thread_mutex.lock().await;

    let Some(existing) = state.db.get_orchestrator_thread(&req.thread_id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "会话线程不存在" })),
        )
            .into_response();
    };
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
        match crate::mcp::tools::dispatch_tool(&state, &admin_client, &req.tool_name, &arg_map).await
        {
            Ok(contents) => contents
                .into_iter()
                .filter_map(|c| serde_json::to_value(c).ok())
                .filter_map(|v| v.get("text").and_then(|t| t.as_str()).map(ToString::to_string))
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
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e })),
        )
            .into_response(),
    }
}

// ============================================================================
// Magpie-compatible Plugin System HTTP Handlers
// ============================================================================

async fn list_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let plugins = state.plugins.list_plugins().await;
    let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
    Json(json!({
        "plugins": plugins,
        "mirrors_cn": mirrors_cn,
        "npm_registry": npm_registry,
    }))
}

#[derive(Deserialize)]
struct AddPluginReq {
    spec: String,
    #[serde(default)]
    options: Option<serde_json::Value>,
}

async fn add_plugin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AddPluginReq>,
) -> impl IntoResponse {
    match state.plugins.add_plugin(&req.spec, req.options).await {
        Ok(plugin) => Json(json!({ "added": true, "plugin": plugin })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn reload_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.plugins.reload().await;
    let plugins = state.plugins.list_plugins().await;
    let ext_tools = state.plugins.list_external_tools().await;
    Json(json!({
        "reloaded": true,
        "plugin_count": plugins.len(),
        "external_tool_count": ext_tools.len(),
        "plugins": plugins,
    }))
}

async fn scan_local_magpie_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.plugins.scan_local_magpie_plugins())
}

#[derive(Deserialize)]
struct PluginSettingsReq {
    #[serde(default)]
    mirrors_cn: Option<bool>,
    #[serde(default)]
    npm_registry: Option<String>,
}

async fn update_plugins_settings_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginSettingsReq>,
) -> impl IntoResponse {
    match state
        .plugins
        .update_settings(req.mirrors_cn, req.npm_registry)
        .await
    {
        Ok(()) => {
            let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
            Json(json!({
                "saved": true,
                "mirrors_cn": mirrors_cn,
                "npm_registry": npm_registry,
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

async fn discover_plugins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (items, source) = state.plugins.discover_catalog().await;
    let (mirrors_cn, npm_registry) = state.plugins.get_settings().await;
    Json(json!({
        "items": items,
        "source": source,
        "mirrors_cn": mirrors_cn,
        "npm_registry": npm_registry,
    }))
}

#[derive(Deserialize)]
struct PluginDetailQuery {
    spec: String,
}

async fn plugin_detail_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PluginDetailQuery>,
) -> impl IntoResponse {
    let detail = state.plugins.fetch_plugin_detail(&q.spec).await;
    Json(detail)
}

#[derive(Deserialize)]
struct CallPluginToolReq {
    #[serde(default)]
    args: serde_json::Value,
}

async fn call_plugin_tool_api(
    State(state): State<Arc<AppState>>,
    Path((id, tool_name)): Path<(String, String)>,
    Json(req): Json<CallPluginToolReq>,
) -> impl IntoResponse {
    match state
        .plugins
        .call_plugin_tool_by_id(&id, &tool_name, &req.args)
        .await
    {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct TogglePluginReq {
    enabled: bool,
}

async fn toggle_plugin_enabled_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<TogglePluginReq>,
) -> impl IntoResponse {
    match state.plugins.set_enabled(&id, req.enabled).await {
        Ok(plugin) => {
            // Side-effect lifecycle hooks for built-in plugins
            if plugin.spec == crate::plugins::BUILTIN_TUNNEL && !plugin.enabled {
                state.tunnel.shutdown().await;
            }
            if plugin.spec == crate::plugins::BUILTIN_RUSTXNG && !plugin.enabled {
                state.rustxng.shutdown().await;
            }
            if plugin.spec == crate::plugins::BUILTIN_QUICK_PHRASES {
                crate::tray::reload_quick_phrase_hotkey();
            }
            Json(json!({ "saved": true, "plugin": plugin })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct UpdatePluginOptionsReq {
    options: serde_json::Value,
}

async fn update_plugin_options_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePluginOptionsReq>,
) -> impl IntoResponse {
    match state.plugins.set_plugin_options(&id, req.options).await {
        Ok(options) => Json(json!({ "saved": true, "options": options })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.get_plugin_auth_status(&id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct SetPluginAuthReq {
    api_key: String,
}

async fn set_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<SetPluginAuthReq>,
) -> impl IntoResponse {
    match state.plugins.set_plugin_auth_key(&id, &req.api_key).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn delete_plugin_auth_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.delete_plugin_auth_key(&id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn remove_plugin_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.plugins.remove_plugin(&id).await {
        Ok(()) => Json(json!({ "removed": true, "id": id })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct PluginPageReadReq {
    plugin_id: String,
    name: String,
    #[serde(default)]
    params: serde_json::Value,
}

async fn plugin_pages_read_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginPageReadReq>,
) -> impl IntoResponse {
    match crate::plugins::handle_plugin_page_read(&state, &req.plugin_id, &req.name, &req.params)
        .await
    {
        Ok(data) => Json(json!({ "result": data })).into_response(),
        Err(e) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct PluginPageOptionsReq {
    plugin_id: String,
    action: String, // "get" | "set"
    #[serde(default)]
    options: Option<serde_json::Value>,
}

async fn plugin_pages_options_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PluginPageOptionsReq>,
) -> impl IntoResponse {
    match req.action.as_str() {
        "get" => match state.plugins.get_plugin_options(&req.plugin_id).await {
            Ok(opts) => Json(json!({ "options": opts })).into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        },
        "set" => {
            let opts = req.options.unwrap_or_else(|| json!({}));
            match state
                .plugins
                .set_plugin_options_rate_limited(&req.plugin_id, opts)
                .await
            {
                Ok(saved) => Json(json!({ "options": saved })).into_response(),
                Err(e) => {
                    let msg = e.to_string();
                    let code = if msg.starts_with("RATE_LIMITED:") {
                        StatusCode::TOO_MANY_REQUESTS
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    (code, Json(json!({ "error": msg }))).into_response()
                }
            }
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid action (expected get or set)" })),
        )
            .into_response(),
    }
}

async fn plugin_route_gate_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let required: Option<(&str, &str)> = if path.starts_with("/api/admin/chat") {
        Some((crate::plugins::BUILTIN_AI_CHAT, "AI 聊天"))
    } else if path.starts_with("/api/admin/sessions") || path.starts_with("/api/admin/usage") {
        Some((crate::plugins::BUILTIN_SESSIONS_USAGE, "会话与用量"))
    } else if path.starts_with("/api/admin/magpie") {
        Some((crate::plugins::BUILTIN_MAGPIE_GATEWAY, "Magpie 网关"))
    } else if path.starts_with("/api/admin/quick-phrases") {
        Some((crate::plugins::BUILTIN_QUICK_PHRASES, "常用短语"))
    } else if path.starts_with("/api/admin/tunnel") {
        Some((crate::plugins::BUILTIN_TUNNEL, "内网穿透"))
    } else if path.starts_with("/api/admin/ops-toolbox")
        && !crate::plugins::is_plugin_visible(crate::plugins::BUILTIN_OPS_TOOLBOX)
    {
        Some((crate::plugins::BUILTIN_OPS_TOOLBOX, "运维工具箱"))
    } else if path.starts_with("/api/admin/channels")
        && !crate::plugins::is_plugin_visible(crate::plugins::BUILTIN_CHANNELS)
    {
        Some((crate::plugins::BUILTIN_CHANNELS, "渠道"))
    } else {
        None
    };

    if let Some((spec, label)) = required {
        if !crate::plugins::is_plugin_visible(spec) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("PLUGIN_DEV_ONLY: 插件「{}」当前仅在 dev 模式下可用。", label),
                    "plugin_spec": spec,
                })),
            )
                .into_response();
        }
        if !state.plugins.is_enabled(spec).await {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("PLUGIN_DISABLED: 插件「{}」已停用，请在插件中心开启后再使用。", label),
                    "plugin_spec": spec,
                })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

async fn serve_plugin_panel_bridge_js(
    State(state): State<Arc<AppState>>,
    Path((token, _idx)): Path<(String, usize)>,
) -> impl IntoResponse {
    serve_plugin_bridge_js(State(state), Path(token)).await
}

async fn serve_plugin_panel_asset(
    State(state): State<Arc<AppState>>,
    Path((token, idx, rel_path)): Path<(String, usize, String)>,
) -> impl IntoResponse {
    let Some(plugin) = state.plugins.get_by_page_token(&token).await else {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    };
    match crate::plugins::resolve_plugin_panel_file(&plugin, idx, &rel_path) {
        Ok((file_path, mime)) => match tokio::fs::read(&file_path).await {
            Ok(bytes) => {
                let csp = format!(
                    "sandbox allow-scripts; default-src 'none'; script-src 'self' /_magpie/plugin/{t}/; style-src 'self' 'unsafe-inline' /_magpie/plugin/{t}/; img-src 'self' data: /_magpie/plugin/{t}/; font-src 'self' data: /_magpie/plugin/{t}/; connect-src 'none'; frame-ancestors 'self';",
                    t = token
                );
                let mut resp = (StatusCode::OK, bytes).into_response();
                if let Ok(v) = http::HeaderValue::from_str(&mime) {
                    resp.headers_mut().insert(http::header::CONTENT_TYPE, v);
                }
                if let Ok(v) = http::HeaderValue::from_str(&csp) {
                    resp.headers_mut()
                        .insert(http::header::CONTENT_SECURITY_POLICY, v);
                }
                resp.headers_mut().insert(
                    http::header::CACHE_CONTROL,
                    http::HeaderValue::from_static("no-store"),
                );
                resp
            }
            Err(_) => (StatusCode::NOT_FOUND, "panel asset read failed").into_response(),
        },
        Err(e) => (StatusCode::FORBIDDEN, e.to_string()).into_response(),
    }
}

async fn serve_plugin_bridge_js(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    if state.plugins.get_by_page_token(&token).await.is_none() {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    }
    let body = crate::plugins::bridge_js_source(&token);
    (
        StatusCode::OK,
        [
            (
                http::header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (http::header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn serve_plugin_page_asset(
    State(state): State<Arc<AppState>>,
    Path((token, rel_path)): Path<(String, String)>,
) -> impl IntoResponse {
    let Some(plugin) = state.plugins.get_by_page_token(&token).await else {
        return (StatusCode::NOT_FOUND, "plugin token not found").into_response();
    };
    match crate::plugins::resolve_plugin_page_file(&plugin, &rel_path) {
        Ok((file_path, mime)) => match tokio::fs::read(&file_path).await {
            Ok(bytes) => {
                let csp = format!(
                    "sandbox allow-scripts; default-src 'none'; script-src 'self' /_magpie/plugin/{t}/; style-src 'self' 'unsafe-inline' /_magpie/plugin/{t}/; img-src 'self' data: /_magpie/plugin/{t}/; font-src 'self' data: /_magpie/plugin/{t}/; connect-src 'none'; frame-ancestors 'self';",
                    t = token
                );
                let mut resp = (StatusCode::OK, bytes).into_response();
                if let Ok(v) = http::HeaderValue::from_str(&mime) {
                    resp.headers_mut().insert(http::header::CONTENT_TYPE, v);
                }
                if let Ok(v) = http::HeaderValue::from_str(&csp) {
                    resp.headers_mut()
                        .insert(http::header::CONTENT_SECURITY_POLICY, v);
                }
                resp.headers_mut().insert(
                    http::header::CACHE_CONTROL,
                    http::HeaderValue::from_static("no-store"),
                );
                resp
            }
            Err(_) => (StatusCode::NOT_FOUND, "asset read failed").into_response(),
        },
        Err(e) => (StatusCode::FORBIDDEN, e.to_string()).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Phase 1 (v0.15.0): Security Guards (Redaction + HITL Approval), Audit Export, Web Doctor
// ---------------------------------------------------------------------------

async fn get_security_guards(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
    Json(json!({
        "redaction": cfg.security.redaction,
        "approval": cfg.security.approval,
        "sandbox": cfg.security.sandbox,
        "sandbox_capabilities": sandbox_capabilities,
        "sandbox_proxy_events": sandbox_proxy_events,
        "sandbox_session_domains": sandbox_session_domains,
        "max_requests_per_minute": cfg.security.max_requests_per_minute,
        "allowed_hosts": cfg.server.allowed_hosts,
        "max_output_bytes": cfg.security.max_output_bytes,
        "desktop_blocked_window_keywords": desktop_blocked_window_keywords,
        "pending_approvals": pending,
        "session_approved": session_approved,
    }))
}

#[derive(Deserialize)]
struct UpdateSecurityGuardsReq {
    redaction: Option<crate::redaction::RedactionConfig>,
    approval: Option<crate::approval::ApprovalConfig>,
    sandbox: Option<crate::sandbox::SandboxConfig>,
    max_requests_per_minute: Option<u32>,
    allowed_hosts: Option<Vec<String>>,
    max_output_bytes: Option<usize>,
    desktop_blocked_window_keywords: Option<Vec<String>>,
}

async fn update_security_guards(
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
    let sync_err = state.sync_sandbox_runtime().await.err().map(|e| e.to_string());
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

async fn list_pending_approvals(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct DecideApprovalReq {
    decision: crate::approval::ApprovalDecision,
}

async fn decide_approval(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<DecideApprovalReq>,
) -> impl IntoResponse {
    match state.approvals.decide(&id, req.decision) {
        Ok(view) => Json(json!({ "ok": true, "approval": view })).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e }))).into_response(),
    }
}

async fn clear_session_approvals(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.approvals.clear_session_approved();
    state.sandbox_proxy.clear_session_domains();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct AuditExportQuery {
    format: Option<String>,
    tool: Option<String>,
    status: Option<String>,
    workspace: Option<String>,
    keyword: Option<String>,
    limit: Option<i64>,
}

async fn export_audits(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AuditExportQuery>,
) -> impl IntoResponse {
    let fmt = q
        .format
        .as_deref()
        .unwrap_or("csv")
        .trim()
        .to_lowercase();
    let limit = q.limit.unwrap_or(2000).clamp(1, 10_000);
    let rows = match state.db.query_audits(
        q.tool.as_deref(),
        q.status.as_deref(),
        q.workspace.as_deref(),
        q.keyword.as_deref(),
        limit,
    ) {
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

async fn run_doctor_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn list_tool_groups_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let groups = state.config.read().await.tool_groups.clone();
    Json(groups)
}

async fn list_tool_group_budgets_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

    let profile_names = ["full", "coding-core", "ops-readonly", "patrol-only", "desktop-rpa"];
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

fn sanitize_group_id(raw: &str) -> Result<String, String> {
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

async fn create_tool_group_api(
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

async fn update_tool_group_api(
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

async fn delete_tool_group_api(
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

async fn list_tool_pins_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let pins = state.tool_pins.list_pins();
    let tampered_count = pins.iter().filter(|p| p.tampered).count();
    Json(json!({
        "pins": pins,
        "tampered_count": tampered_count,
    }))
}

#[derive(Deserialize)]
struct ToolPinKeyReq {
    key: String,
}

async fn approve_tool_pin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToolPinKeyReq>,
) -> impl IntoResponse {
    match state.tool_pins.approve_pin(&req.key) {
        Ok(rec) => Json(json!({ "ok": true, "pin": rec })).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e }))).into_response(),
    }
}

async fn remove_tool_pin_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ToolPinKeyReq>,
) -> impl IntoResponse {
    let removed = state.tool_pins.remove_pin(&req.key);
    Json(json!({ "removed": removed })).into_response()
}

// ---------------------------------------------------------------------------
// Phase 3 (v0.17.0): One-Click Local Client Sync & Protocol Bridge REST Tools
// ---------------------------------------------------------------------------

async fn detect_local_clients_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct SyncLocalClientReq {
    client_id: String,
    #[serde(default)]
    server_name: String,
    endpoint_url: String,
    #[serde(default)]
    token: String,
}

async fn sync_local_client_api(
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

async fn discover_local_client_upstreams_api(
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
struct ImportLocalClientUpstreamsReq {
    client_id: String,
    names: Vec<String>,
}

async fn import_local_client_upstreams_api(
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
struct JsonlPromptQuery {
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    profile: Option<String>,
}

async fn export_jsonl_prompt_api(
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

async fn list_rest_bridges_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn create_rest_bridge_api(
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

async fn update_rest_bridge_api(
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

async fn delete_rest_bridge_api(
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
struct TestRestBridgeReq {
    #[serde(default)]
    arguments: serde_json::Map<String, serde_json::Value>,
}

async fn test_rest_bridge_api(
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

async fn totp_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    let is_pbkdf2 = cfg.admin.password_hash.starts_with("$pbkdf2-sha256$");
    Json(json!({
        "totp_enabled": cfg.admin.totp_enabled,
        "password_kdf": if is_pbkdf2 { "PBKDF2-HMAC-SHA256 (600k)" } else { "SHA-256 (下次登录自动升级)" },
    }))
}

async fn totp_setup_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let username = state.config.read().await.admin.username.clone();
    let secret = crate::crypto::generate_totp_secret();
    let otpauth_uri = crate::crypto::build_totp_uri(&username, &secret);
    Json(json!({
        "secret": secret,
        "otpauth_uri": otpauth_uri,
    }))
}

#[derive(Deserialize)]
struct TotpEnableReq {
    secret: String,
    code: String,
}

async fn totp_enable_api(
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
struct TotpDisableReq {
    password: String,
    #[serde(default)]
    code: String,
}

async fn totp_disable_api(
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

// ---------------------------------------------------------------------------
// Built-in RustXNG Metasearch & Grounding Plugin Admin API (`/api/admin/rustxng/*`)
// ---------------------------------------------------------------------------

async fn get_rustxng_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn update_rustxng_config_api(
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<crate::config::RustXngConfig>,
) -> impl IntoResponse {
    req.profile = crate::rustxng::RustXngSidecarManager::normalize_profile(&req.profile).to_string();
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

async fn start_rustxng_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn stop_rustxng_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct TestRustXngSearchReq {
    query: String,
    max_results: Option<u64>,
}

async fn test_rustxng_search_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TestRustXngSearchReq>,
) -> impl IntoResponse {
    let cfg = state.config.read().await.rustxng.clone();
    let mut args = rmcp::model::JsonObject::new();
    args.insert("query".to_string(), serde_json::Value::String(req.query));
    if let Some(mr) = req.max_results {
        args.insert("max_results".to_string(), serde_json::Value::Number(mr.into()));
    }
    match state.rustxng.execute_search(&cfg, "__admin_test__", &args).await {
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

async fn get_ops_overview_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let enabled = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_OPS_TOOLBOX)
        .await;
    let (tasks, smtp, webhook_url, magpie_enabled, magpie_default_model) = {
        let cfg = state.config.read().await;
        (
            cfg.ops_toolbox.tasks.clone(),
            cfg.ops_toolbox.smtp.clone(),
            cfg.ops_toolbox.webhook_url.clone(),
            cfg.magpie.enabled,
            cfg.magpie.default_model.clone(),
        )
    };
    let reports = state.db.list_ops_reports(None, 50).unwrap_or_default();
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
struct UpsertOpsTaskReq {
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

fn default_ops_true() -> bool {
    true
}

async fn create_ops_task_api(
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

async fn update_ops_task_api(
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

async fn delete_ops_task_api(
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

async fn generate_ops_script_api(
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
struct ApproveOpsScriptReq {
    approved: bool,
}

async fn approve_ops_script_api(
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
            if let Err(e) = crate::security::check_dangerous_command(&t.generated_script, &blocked) {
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

async fn run_ops_task_api(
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
struct ListOpsReportsQuery {
    task_id: Option<String>,
    limit: Option<usize>,
}

async fn list_ops_reports_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListOpsReportsQuery>,
) -> impl IntoResponse {
    let lim = q.limit.unwrap_or(50).clamp(1, 200);
    match state.db.list_ops_reports(q.task_id.as_deref(), lim) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_ops_report_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state.db.delete_ops_report(id) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct UpdateOpsNotifyReq {
    smtp: crate::config::OpsSmtpConfig,
    #[serde(default)]
    webhook_url: String,
}

async fn update_ops_notify_api(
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
struct TestOpsNotifyReq {
    channel: String, // "email" | "webhook"
    to_email: Option<String>,
}

async fn test_ops_notify_api(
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

fn mask_channel_for_ui(c: &crate::config::ChannelConfig) -> serde_json::Value {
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
        "last_status": c.last_status,
        "last_error": c.last_error,
        "last_activity_at": c.last_activity_at,
    })
}

async fn get_channels_overview_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let plugin_enabled = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_CHANNELS)
        .await;
    let (items, magpie_enabled, magpie_default_model, bind_addr, transfer_base) = {
        let cfg = state.config.read().await;
        (
            cfg.channels.items.clone(),
            cfg.magpie.enabled,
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
    let messages = state.db.list_channel_messages(None, 80).unwrap_or_default();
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
struct UpsertChannelReq {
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
}

fn default_ch_true() -> bool {
    true
}

async fn create_channel_api(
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

async fn update_channel_api(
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

async fn delete_channel_api(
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
struct SendChannelReq {
    text: String,
    target: Option<String>,
}

async fn send_channel_api(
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
struct ChannelMessagesQuery {
    channel_id: Option<String>,
    limit: Option<usize>,
}

async fn list_channel_messages_api(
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

async fn clear_channel_messages_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ChannelMessagesQuery>,
) -> impl IntoResponse {
    let deleted = state
        .db
        .clear_channel_messages(q.channel_id.as_deref())
        .unwrap_or(0);
    Json(json!({ "ok": true, "deleted": deleted }))
}

async fn get_channels_market_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

// ---------------------------------------------------------------------------
// Project Vision Document API (`/api/admin/workspaces/{name}/vision*`)
// ---------------------------------------------------------------------------

async fn get_workspace_vision_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> impl IntoResponse {
    let (ws_opt, magpie_enabled) = {
        let cfg = state.config.read().await;
        (cfg.find_workspace(&name).cloned(), cfg.magpie.enabled)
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
struct PutVisionReq {
    content: String,
}

async fn put_workspace_vision_api(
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
struct GenerateVisionReq {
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

async fn generate_workspace_vision_api(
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
        if magpie_cfg.enabled && !magpie_cfg.default_model.trim().is_empty() {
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
        if magpie_cfg.enabled && !magpie_cfg.default_model.trim().is_empty() {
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

async fn reload_config_api(State(state): State<Arc<AppState>>) -> Response {
    let outcome = crate::hot_reload::reload_now(&state, "admin_api").await;
    let code = if outcome.reloaded {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (code, Json(outcome)).into_response()
}

async fn get_reload_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.hot_reload.status())
}

#[derive(Deserialize)]
struct CreatePreviewReq {
    port: u16,
    #[serde(default)]
    ttl_secs: Option<u64>,
    #[serde(default)]
    label: Option<String>,
}

async fn list_previews_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let base = crate::transfer::resolve_transfer_base_url(&state).await;
    let items = state.port_previews.list(&base);
    Json(json!({ "items": items }))
}

async fn create_preview_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreatePreviewReq>,
) -> Response {
    let ttl = req
        .ttl_secs
        .unwrap_or(crate::port_preview::DEFAULT_PREVIEW_TTL_SECS);
    let label = req.label.unwrap_or_default();
    match state
        .port_previews
        .expose(req.port, ttl, label, "admin".to_string(), &state.active_bind)
    {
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
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn revoke_preview_api(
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

async fn list_shares_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let entries = state.expose.list();
    let mut items = Vec::with_capacity(entries.len());
    for e in &entries {
        items.push(crate::expose::build_share_view(&state, e).await);
    }
    Json(json!({ "items": items }))
}

async fn revoke_share_api(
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

async fn revoke_all_shares_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let closed = state.expose.close_all();
    for e in &closed {
        if let Some(ref pid) = e.port_preview_id {
            let _ = state.port_previews.revoke(pid);
        }
    }
    Json(json!({ "ok": true, "closed_count": closed.len() }))
}

#[derive(Deserialize)]
struct ListQuestionsQuery {
    status: Option<String>,
    workspace: Option<String>,
    limit: Option<usize>,
}

async fn list_questions_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListQuestionsQuery>,
) -> Response {
    match state.db.list_async_questions(
        q.status.as_deref(),
        q.workspace.as_deref(),
        q.limit.unwrap_or(50),
    ) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct AnswerQuestionReq {
    answer: String,
}

async fn answer_question_api(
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

async fn cancel_question_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.db.cancel_async_question(&id.to_ascii_uppercase()) {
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

async fn list_patrol_cards_api(State(state): State<Arc<AppState>>) -> Response {
    match state.db.list_patrol_cards(None, None, 100) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct UpsertPatrolCardReq {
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

async fn upsert_patrol_card_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpsertPatrolCardReq>,
) -> Response {
    let card_id = req.card_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let title = req.title.as_deref().unwrap_or("").trim();
    let check_prompt = req.check_prompt.as_deref().unwrap_or("").trim();
    if card_id.is_none() && (title.is_empty() || check_prompt.is_empty()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "新建检测卡片必须填写标题和巡检内容" })),
        )
            .into_response();
    }
    let priority = match crate::patrol::validate_card_priority(req.priority.as_deref().unwrap_or("")) {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    let status = match crate::patrol::validate_card_status(req.status.as_deref().unwrap_or("")) {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    match state.db.upsert_patrol_card(
        card_id,
        req.workspace.as_deref().unwrap_or("").trim(),
        title,
        check_prompt,
        req.cadence_hint.as_deref().unwrap_or("").trim(),
        &priority,
        &status,
        req.last_result.as_deref(),
        req.mark_checked.unwrap_or(false),
    ) {
        Ok(rec) => Json(json!({ "ok": true, "card": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_patrol_card_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_patrol_card(&id.to_ascii_uppercase()) {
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

async fn list_patrol_directives_api(State(state): State<Arc<AppState>>) -> Response {
    match state.db.list_schedule_directives(None, 50) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct CreateDirectiveReq {
    action: String,
    target_schedule: Option<String>,
    cron: Option<String>,
    trigger_description: Option<String>,
    query_override: Option<String>,
    reason: Option<String>,
    owner_account: Option<String>,
    bot_id: Option<String>,
}

async fn create_patrol_directive_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateDirectiveReq>,
) -> Response {
    let action = match crate::patrol::validate_directive_action(&req.action) {
        Ok(a) => a,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    match state.db.create_schedule_directive_scoped(
        &action,
        req.target_schedule.as_deref().unwrap_or("McpHome 总巡检").trim(),
        req.cron.as_deref().unwrap_or("").trim(),
        req.trigger_description.as_deref().unwrap_or("").trim(),
        req.query_override.as_deref().unwrap_or("").trim(),
        req.reason.as_deref().unwrap_or("").trim(),
        req.owner_account.as_deref().unwrap_or("").trim(),
        req.bot_id.as_deref().unwrap_or("").trim(),
    ) {
        Ok(rec) => Json(json!({ "ok": true, "directive": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_patrol_directive_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_schedule_directive(&id.to_ascii_uppercase()) {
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

async fn get_bot_sync_state_api(State(state): State<Arc<AppState>>) -> Response {
    match crate::bot_factory::build_sync_state(&state) {
        Ok(payload) => Json(payload).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct UpsertRemoteScheduleReq {
    peer_client: Option<String>,
    remote_id: Option<String>,
    name: String,
    cadence: Option<String>,
    status: Option<String>,
    notes: Option<String>,
    owner_account: Option<String>,
    bot_ids: Option<String>,
}

async fn upsert_remote_schedule_api(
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
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    match state.db.upsert_remote_schedule_scoped(
        req.peer_client.as_deref().unwrap_or("Web AI"),
        req.remote_id.as_deref().unwrap_or(""),
        name,
        req.cadence.as_deref().unwrap_or(""),
        &status,
        req.notes.as_deref().unwrap_or(""),
        req.owner_account.as_deref().unwrap_or(""),
        req.bot_ids.as_deref().unwrap_or(""),
    ) {
        Ok(rec) => Json(json!({ "ok": true, "schedule": rec })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_remote_schedule_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_remote_schedule(&id.to_ascii_uppercase()) {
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

async fn list_cli_workers_api(State(state): State<Arc<AppState>>) -> Response {
    match state.db.list_cli_workers(None, None, 50) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct DispatchWorkerReq {
    workspace: String,
    engine: String,
    prompt: String,
    task_id: Option<String>,
    use_worktree: Option<bool>,
    preview_port: Option<u16>,
    timeout_secs: Option<u64>,
    notify_im: Option<bool>,
}

async fn dispatch_cli_worker_api(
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
            timeout_secs: req.timeout_secs.unwrap_or(crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS),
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

async fn list_bot_templates_api() -> Response {
    Json(json!({ "templates": crate::bot_factory::builtin_bot_templates() })).into_response()
}

async fn list_bots_api(State(state): State<Arc<AppState>>) -> Response {
    match state.db.list_bot_blueprints(None, None, 100) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct UpsertBotReq {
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
}

async fn upsert_bot_api(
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
    let bot_id = req.bot_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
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
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() })))
                .into_response()
        }
    };
    let status = match crate::bot_factory::validate_bot_status(req.status.as_deref().unwrap_or("")) {
        Ok(v) => v,
        Err(e) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() })))
                .into_response()
        }
    };
    match state.db.upsert_bot_blueprint(
        bot_id,
        name,
        tpl.as_ref().map(|t| t.role).unwrap_or("custom"),
        req.workspace.as_deref().unwrap_or("").trim(),
        req.tool_profile
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| tpl.as_ref().map(|t| t.tool_profile))
            .unwrap_or(""),
        &autonomy,
        prompt,
        req.notify_condition
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| tpl.as_ref().map(|t| t.notify_condition))
            .unwrap_or(""),
        req.cadence_hint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| tpl.as_ref().map(|t| t.cadence_hint))
            .unwrap_or(""),
        req.cooldown_mins
            .or_else(|| tpl.as_ref().map(|t| t.cooldown_mins)),
        req.memory_notes.as_deref(),
        req.max_failures
            .or_else(|| tpl.as_ref().map(|t| t.max_failures)),
        &status,
    ) {
        Ok(mut bot) => {
            if let Some(ws) = req.workspace.as_deref() {
                if ws.trim().is_empty() && bot_id.is_some() {
                    if let Ok(Some(updated)) = state.db.set_bot_workspace(&bot.id, "") {
                        bot = updated;
                    }
                }
            }
            if let Some(owner) = req.owner_account.as_deref() {
                if let Ok(Some(updated)) = state.db.set_bot_owner_account(&bot.id, owner) {
                    bot = updated;
                }
            }
            Json(json!({ "ok": true, "bot": bot })).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_bot_api(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_bot_blueprint(&id.to_ascii_uppercase()) {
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

async fn gemini_api_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(crate::gemini_api::get_status(&state).await)
}

#[derive(Deserialize)]
struct UpdateGeminiApiConfigReq {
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

async fn gemini_api_update_config_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateGeminiApiConfigReq>,
) -> Response {
    let enc_key_update: Option<String> = if req.clear_api_key {
        Some(String::new())
    } else if let Some(raw_key) = req.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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

async fn gemini_api_install_api(State(state): State<Arc<AppState>>) -> Response {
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
struct InstallGeminiSkillReq {
    #[serde(default)]
    agents: Option<String>,
    #[serde(default = "default_true_flag")]
    global: bool,
    #[serde(default)]
    dry_run: bool,
}

fn default_true_flag() -> bool {
    true
}

async fn gemini_api_install_skill_api(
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

async fn gemini_web_status_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.gemini_web.clone();
    Json(state.gemini_web.status(&cfg, &state.config_path).await)
}

#[derive(Deserialize)]
struct UpdateGeminiWebConfigReq {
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

async fn gemini_web_update_config_api(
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

async fn gemini_web_install_api(State(state): State<Arc<AppState>>) -> Response {
    match crate::gemini_web::install_latest_binary(&state).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn gemini_web_start_api(State(state): State<Arc<AppState>>) -> Response {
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

async fn gemini_web_stop_api(State(state): State<Arc<AppState>>) -> Response {
    let stopped = state.gemini_web.stop().await;
    Json(json!({ "ok": true, "stopped": stopped })).into_response()
}

async fn gemini_web_models_api(State(state): State<Arc<AppState>>) -> Response {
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

async fn gemini_web_doctor_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.gemini_web.clone();
    Json(state.gemini_web.doctor(&cfg).await)
}

#[derive(Deserialize)]
struct GeminiWebKeepaliveReq {
    #[serde(default)]
    force: bool,
}

async fn gemini_web_keepalive_api(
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
struct GeminiWebChatReq {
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

async fn gemini_web_chat_api(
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
struct RevokeAllReq {
    #[serde(default)]
    revoke_oauth_tokens: bool,
}

async fn revoke_all_sessions_api(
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
struct ExportManifestsQuery {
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

async fn build_export_bundle_from_query(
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

async fn export_client_manifests_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportManifestsQuery>,
) -> Response {
    match build_export_bundle_from_query(&state, &q).await {
        Ok(bundle) => Json(bundle).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn export_client_bundle_zip_api(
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

async fn list_terminals_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let sessions = state.term_pool.list_sessions().await;
    Json(json!({ "sessions": sessions }))
}

async fn close_terminal_api(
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

async fn list_nodes_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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

async fn ping_node_api(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Response {
    match state.node_hub.ping_node(&name, 5).await {
        Ok(rtt_ms) => Json(json!({ "ok": true, "node_name": name, "rtt_ms": rtt_ms })).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn shutdown_node_api(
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

async fn list_pending_device_codes_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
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
struct ApproveDeviceReq {
    user_code: String,
    #[serde(default = "default_true_flag")]
    approve: bool,
}

async fn approve_device_code_api(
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

async fn get_wire_diag_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.wire_diag.status())
}

#[derive(Deserialize, Default)]
struct ArmWireDiagReq {
    #[serde(default)]
    note: Option<String>,
}

async fn arm_wire_diag_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<ArmWireDiagReq>>,
) -> impl IntoResponse {
    let note = body.and_then(|Json(b)| b.note);
    Json(state.wire_diag.arm(note))
}

#[derive(Deserialize, Default)]
struct DisarmWireDiagReq {
    #[serde(default)]
    clear_capture: bool,
}

async fn disarm_wire_diag_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<DisarmWireDiagReq>>,
) -> impl IntoResponse {
    let clear = body.map(|Json(b)| b.clear_capture).unwrap_or(false);
    Json(state.wire_diag.disarm(clear))
}

async fn resolve_effective_public_url_for_health(state: &AppState) -> (bool, Option<String>) {
    let (tunnel_cfg, bind) = {
        let cfg = state.config.read().await;
        (cfg.tunnel.clone(), cfg.server.bind.clone())
    };
    let mode = crate::config::normalize_tunnel_mode(&tunnel_cfg.mode);
    if mode == "local_only" {
        return (false, None);
    }
    if mode == "external" {
        let ext = tunnel_cfg.external_public_url.trim().trim_end_matches('/').to_string();
        let ok = ext.starts_with("http://") || ext.starts_with("https://");
        return (ok, if ok { Some(ext) } else { None });
    }
    let cfg_dir = tunnel_config_dir(state);
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
    let snap = state.tunnel.status(&tunnel_cfg, &cfg_dir, local_port).await;
    let fallback_origin = state
        .last_public_origin
        .lock()
        .ok()
        .and_then(|g| g.clone());
    (snap.running, snap.public_url.or(fallback_origin))
}

async fn get_dual_track_health_api(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await.clone();
    let (tunnel_running, pub_url) = resolve_effective_public_url_for_health(&state).await;
    let health =
        crate::doctor::probe_dual_track_health(&cfg, tunnel_running, pub_url.as_deref()).await;
    Json(health)
}

#[derive(Deserialize, Default)]
struct ExportDiagnosticsQuery {
    #[serde(default)]
    download: Option<u8>,
}

async fn export_sanitized_diagnostics_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExportDiagnosticsQuery>,
) -> Response {
    let cfg = state.config.read().await.clone();
    let (tunnel_running, pub_url) = resolve_effective_public_url_for_health(&state).await;
    let health =
        crate::doctor::probe_dual_track_health(&cfg, tunnel_running, pub_url.as_deref()).await;

    let cutoff = (Utc::now() - Duration::hours(24)).to_rfc3339();
    let (mut total, mut errs, mut blocked) = (0i64, 0i64, 0i64);
    if let Ok(records) = state.db.query_audits(None, None, None, None, 500) {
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
                (http::header::CONTENT_TYPE, "application/json; charset=utf-8"),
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

#[cfg(test)]
mod admin_origin_tests {
    use super::*;

    #[test]
    fn test_validate_admin_write_origin_headers() {
        assert!(validate_admin_write_origin_headers(
            &http::Method::GET,
            Some("https://evil.example"),
            Some("home.example.com")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            None,
            Some("127.0.0.1:8787")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            Some("https://home.example.com"),
            Some("home.example.com")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::DELETE,
            Some("http://localhost:5173"),
            Some("127.0.0.1:8787")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            Some("https://evil.example"),
            Some("127.0.0.1:8787")
        )
        .is_err());
    }
}
