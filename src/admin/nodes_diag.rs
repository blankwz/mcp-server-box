use super::*;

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
