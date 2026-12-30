use crate::security::{
    extract_client_ip, extract_request_route_info, AuthenticatedClient, RequestRouteInfo,
};
use crate::state::AppState;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rmcp::service::RequestContext;
use rmcp::RoleServer;
use std::net::SocketAddr;
use std::sync::Arc;

pub(super) fn extract_client(
    state: &AppState,
    context: &RequestContext<RoleServer>,
) -> AuthenticatedClient {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<AuthenticatedClient>())
        .cloned()
        .or_else(|| state.default_client.clone())
        .unwrap_or(AuthenticatedClient {
            token_name: "unknown".to_string(),
            client_ip: "unknown".to_string(),
            policy_id: "low".to_string(),
            allowed_workspaces: vec![],
        })
}

#[derive(Debug, Clone)]
pub struct ToolGroupScope(pub String);

#[derive(Debug, Clone)]
pub struct SoftSessionId(pub String);

pub(super) fn extract_soft_session_id(context: &RequestContext<RoleServer>) -> Option<String> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<SoftSessionId>())
        .map(|s| s.0.clone())
}

pub(super) fn extract_tool_group(context: &RequestContext<RoleServer>) -> Option<String> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<ToolGroupScope>())
        .map(|g| g.0.clone())
}

pub(super) fn extract_route_info(context: &RequestContext<RoleServer>) -> RequestRouteInfo {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<RequestRouteInfo>())
        .cloned()
        .unwrap_or_else(|| RequestRouteInfo {
            request_host: String::new(),
            forward_via: "stdio".to_string(),
        })
}

fn infer_public_origin_from_headers(headers: &http::HeaderMap) -> Option<String> {
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(http::header::HOST))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or("").trim())
        .filter(|s| !s.is_empty())?;
    let host_only = host
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or(host)
        .split(':')
        .next()
        .unwrap_or(host);
    let is_local = host_only.eq_ignore_ascii_case("localhost")
        || host_only == "127.0.0.1"
        || host_only == "::1"
        || host_only == "0.0.0.0";
    // Never poison `last_public_origin` with loopback/localhost hosts, otherwise cloud MCP clients
    // receive unreachable `http://127.0.0.1:...` icon URLs instead of falling back to tunnel/allowed_hosts.
    if is_local {
        return None;
    }
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|s| s == "http" || s == "https")
        .unwrap_or_else(|| "https".to_string());
    Some(format!("{}://{}", scheme, host))
}

pub async fn mcp_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = extract_client_ip(req.headers(), &peer_ip);
    let route_info = extract_request_route_info(req.headers(), &peer_ip);

    // DNS Rebinding defense: enforce `server.allowed_hosts` (and default loopback host guard) on `/mcp`
    {
        let (allowed_hosts_snap, bind_snap) = {
            let cfg = state.config.read().await;
            (cfg.server.allowed_hosts.clone(), cfg.server.bind.clone())
        };
        let active_tunnel_url = state.tunnel.try_cached_tray_info().1;
        if let Err(err) = crate::security::check_allowed_host_for_request(
            &allowed_hosts_snap,
            &bind_snap,
            active_tunnel_url.as_deref(),
            req.headers(),
            &peer_ip,
        ) {
            let (err_msg, diag_json) = {
                let err_msg = err.to_string();
                let hdr = |name: &str| -> Option<String> {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string())
                };
                tracing::warn!(
                    method = %req.method(),
                    path = %req.uri().path(),
                    peer_ip = %peer_ip,
                    client_ip = %client_ip,
                    host = ?hdr("host"),
                    x_forwarded_host = ?hdr("x-forwarded-host"),
                    x_forwarded_proto = ?hdr("x-forwarded-proto"),
                    error = %err_msg,
                    "MCP HTTP host guard blocked request"
                );
                let diag_json = serde_json::json!({
                    "method": req.method().as_str(),
                    "path": req.uri().path(),
                    "http_status": 403,
                    "peer_ip": peer_ip,
                    "host": hdr("host"),
                    "x_forwarded_host": hdr("x-forwarded-host"),
                    "x_forwarded_proto": hdr("x-forwarded-proto"),
                    "forwarded": hdr("forwarded"),
                    "allowed_hosts": allowed_hosts_snap,
                    "hint": "请求被 server.allowed_hosts（防 DNS Rebinding 保护）拦截。若通过 Caddy/Nginx/FRP/隧道接入，请确保透传 X-Forwarded-Host 与 X-Forwarded-Proto，或在「权限方案 → 运行时安全防护 → 传输与输出预算防护 → Host 白名单」中添加访问域名。"
                })
                .to_string();
                (err_msg, diag_json)
            };
            if state
                .rate_limiter
                .check_token_rpm(&format!("host_guard_audit:{}", client_ip), 30)
                .is_ok()
            {
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
                        "unauthenticated",
                        &client_ip,
                        "",
                        &route_info.request_host,
                        &route_info.forward_via,
                        "mcp_host_guard",
                        &diag_json,
                        0,
                        "blocked",
                        Some(&err_msg),
                    )
                    .await
                {
                    state.emit_audit(rec);
                }
            }
            return (
                StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({
                    "error": err_msg,
                })),
            )
                .into_response();
        }
    }

    // Always strip `?token=<secret>` from the request URI before verification, logging, or
    // forwarding so secrets never leak into tracing logs, diagnostic JSON, or downstream handlers.
    let (url_token, stripped_query) =
        crate::security::extract_url_token_and_strip_query(req.uri().query());
    if url_token.is_some() {
        let path_only = req.uri().path().to_string();
        let new_pq = match stripped_query {
            Some(ref q) if !q.is_empty() => format!("{}?{}", path_only, q),
            _ => path_only,
        };
        if let Ok(pq) = new_pq.parse::<http::uri::PathAndQuery>() {
            let mut parts = req.uri().clone().into_parts();
            parts.path_and_query = Some(pq);
            if let Ok(clean_uri) = http::Uri::from_parts(parts) {
                *req.uri_mut() = clean_uri;
            }
        }
    }

    let auth_header_str = req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    let (cred_token, cred_source): (Option<String>, crate::security::McpAuthSource) =
        if let Some(bearer) = auth_header_str.and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        }) {
            (
                Some(bearer.to_string()),
                crate::security::McpAuthSource::Bearer,
            )
        } else if let Some(basic_secret) =
            auth_header_str.and_then(crate::security::extract_basic_auth_secret)
        {
            (Some(basic_secret), crate::security::McpAuthSource::Basic)
        } else if let Some(utok) = url_token {
            (Some(utok), crate::security::McpAuthSource::UrlToken)
        } else {
            (None, crate::security::McpAuthSource::Bearer)
        };

    let auth_res = {
        let cfg = state.config.read().await;
        crate::security::verify_mcp_credential(&cfg, cred_token.as_deref(), cred_source, &client_ip)
    };

    match auth_res {
        Ok(client) => {
            // Only record public origin after authentication succeeds so unauthenticated callers
            // cannot poison `last_public_origin` used by transfer/share URL builders.
            if let Some(origin) = infer_public_origin_from_headers(req.headers()) {
                if let Ok(mut guard) = state.last_public_origin.lock() {
                    *guard = Some(origin);
                }
            }
            // Per-token sliding-window RPM rate limit
            let rpm_limit = state.config.read().await.security.max_requests_per_minute;
            if let Err(retry_secs) = state
                .rate_limiter
                .check_token_rpm(&client.token_name, rpm_limit)
            {
                let mut resp = (
                    StatusCode::TOO_MANY_REQUESTS,
                    axum::Json(serde_json::json!({
                        "error": format!("RATE_LIMITED: token '{}' exceeded {} requests/min (retry in {}s)", client.token_name, rpm_limit, retry_secs),
                        "retry_after_secs": retry_secs
                    })),
                )
                    .into_response();
                if let Ok(v) = http::HeaderValue::from_str(&retry_secs.to_string()) {
                    resp.headers_mut().insert(http::header::RETRY_AFTER, v);
                }
                return resp;
            }
            let method = req.method().clone();
            let path = req.uri().path().to_string();
            // Detect optional Tool Group scope from `/mcp/g/{group}` or `?group={group}`
            let group_from_path = path
                .strip_prefix("/mcp/g/")
                .map(|rest| rest.split('/').next().unwrap_or("").trim().to_string())
                .filter(|s| !s.is_empty());
            let group_from_query = req.uri().query().and_then(|q| {
                q.split('&').find_map(|pair| {
                    let (k, v) = pair.split_once('=')?;
                    if k == "group" && !v.trim().is_empty() {
                        Some(v.trim().to_string())
                    } else {
                        None
                    }
                })
            });
            if let Some(gid) = group_from_path.or(group_from_query) {
                let exists = {
                    let cfg = state.config.read().await;
                    cfg.tool_groups.iter().any(|g| g.id == gid && g.enabled)
                };
                if !exists {
                    return (
                        StatusCode::NOT_FOUND,
                        axum::Json(serde_json::json!({
                            "error": format!("Tool Group '{}' not found or disabled", gid)
                        })),
                    )
                        .into_response();
                }
                req.extensions_mut().insert(ToolGroupScope(gid));
            }
            let proto_ver = req
                .headers()
                .get("mcp-protocol-version")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-")
                .to_string();
            let token_name = client.token_name.clone();
            let incoming_session_id = req
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(ref sid) = incoming_session_id {
                let ttl_secs = state.config.read().await.server.mcp_session_ttl_secs;
                let renewed = state.touch_or_renew_mcp_session(sid, ttl_secs).await;
                if renewed {
                    tracing::info!(
                        session_id = %sid,
                        ttl_secs = ttl_secs,
                        token = %token_name,
                        "Auto-renewed MCP session via soft Mcp-Session-Id routing"
                    );
                }
                req.extensions_mut().insert(SoftSessionId(sid.clone()));
            }
            req.extensions_mut().insert(client);
            req.extensions_mut().insert(route_info.clone());
            let mut resp = next.run(req).await;
            if let Some(ref sid) = incoming_session_id {
                if !resp.headers().contains_key("mcp-session-id") {
                    if let Ok(val) = http::HeaderValue::from_str(sid) {
                        resp.headers_mut()
                            .insert(http::header::HeaderName::from_static("mcp-session-id"), val);
                    }
                }
            }
            let ct = resp
                .headers()
                .get(http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-");
            tracing::info!(
                method = %method,
                path = %path,
                status = %resp.status().as_u16(),
                content_type = %ct,
                mcp_protocol_version = %proto_ver,
                client_ip = %client_ip,
                request_host = %route_info.request_host,
                forward_via = %route_info.forward_via,
                token = %token_name,
                "MCP HTTP request"
            );
            resp
        }
        Err(err) => {
            let msg = err.to_string();
            let code = if msg.starts_with("KILL_SWITCH_ACTIVE") {
                StatusCode::SERVICE_UNAVAILABLE
            } else if msg.starts_with("IP_NOT_ALLOWED") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            };
            let bind = state.config.read().await.server.bind.clone();
            let inferred_origin = crate::oauth::infer_origin(req.headers(), &bind);
            let resource_meta_path = req
                .uri()
                .path()
                .strip_prefix("/mcp/g/")
                .map(|rest| rest.split('/').next().unwrap_or("").trim())
                .filter(|g| !g.is_empty())
                .map(|g| format!("/.well-known/oauth-protected-resource/mcp/g/{}", g))
                .unwrap_or_else(|| "/.well-known/oauth-protected-resource".to_string());
            let www_auth = if code == StatusCode::UNAUTHORIZED {
                Some(format!(
                    "Bearer resource_metadata=\"{}{}\", scope=\"mcp:low\"",
                    inferred_origin, resource_meta_path
                ))
            } else {
                None
            };

            let (diag_json, is_oauth_probe, audit_status) = {
                let hdr = |name: &str| -> Option<String> {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string())
                };
                let auth_header_desc = match req.headers().get(http::header::AUTHORIZATION) {
                    None => "missing".to_string(),
                    Some(v) => match v.to_str() {
                        Ok(s) => {
                            let scheme = s.split_whitespace().next().unwrap_or("unknown");
                            format!("{} (len={})", scheme, s.len())
                        }
                        Err(_) => "non-utf8".to_string(),
                    },
                };
                let hint = if inferred_origin.starts_with("http://127.0.0.1")
                    || inferred_origin.starts_with("http://localhost")
                {
                    Some("推断出的公网地址仍是本机 http://127.0.0.1/localhost；若通过反代/隧道接入云端 AI（如 Gemini 网页版），请确认隧道透传了原始 Host 或 X-Forwarded-Host 与 X-Forwarded-Proto=https")
                } else if auth_header_desc == "missing" {
                    Some("客户端首次探测未携带 Authorization（OAuth 2.1 握手第一步属正常现象）；若客户端随后仍提示不支持，请检查隧道是否正确转发 /.well-known/oauth-protected-resource 与 /.well-known/oauth-authorization-server")
                } else {
                    None
                };

                let diag_json = serde_json::json!({
                    "method": req.method().as_str(),
                    "path": req.uri().path(),
                    "query": req.uri().query().unwrap_or(""),
                    "http_status": code.as_u16(),
                    "host": hdr("host"),
                    "x_forwarded_host": hdr("x-forwarded-host"),
                    "x_forwarded_proto": hdr("x-forwarded-proto"),
                    "forwarded": hdr("forwarded"),
                    "origin": hdr("origin"),
                    "user_agent": hdr("user-agent"),
                    "accept": hdr("accept"),
                    "content_type": hdr("content-type"),
                    "mcp_protocol_version": hdr("mcp-protocol-version"),
                    "auth_header": auth_header_desc,
                    "inferred_origin": inferred_origin,
                    "www_authenticate": www_auth,
                    "hint": hint,
                })
                .to_string();

                let is_oauth_probe =
                    code == StatusCode::UNAUTHORIZED && auth_header_desc == "missing";
                let audit_status = if is_oauth_probe {
                    "challenge"
                } else {
                    "blocked"
                };

                if is_oauth_probe {
                    tracing::debug!(
                        method = %req.method(),
                        path = %req.uri().path(),
                        status = %code.as_u16(),
                        client_ip = %client_ip,
                        inferred_origin = %inferred_origin,
                        "MCP HTTP OAuth discovery challenge"
                    );
                } else {
                    tracing::warn!(
                        method = %req.method(),
                        path = %req.uri().path(),
                        status = %code.as_u16(),
                        client_ip = %client_ip,
                        inferred_origin = %inferred_origin,
                        auth_header = %auth_header_desc,
                        error = %msg,
                        "MCP HTTP auth blocked"
                    );
                }
                (diag_json, is_oauth_probe, audit_status)
            };
            let _ = is_oauth_probe;

            // Throttle unauthenticated 401 audit writes per IP (30/min) so scanner traffic
            // over Cloudflare Tunnel cannot saturate SQLite writes or bloat audit_logs.
            if state
                .rate_limiter
                .check_token_rpm(&format!("unauth_audit:{}", client_ip), 30)
                .is_ok()
            {
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
                        "unauthenticated",
                        &client_ip,
                        "",
                        &route_info.request_host,
                        &route_info.forward_via,
                        "mcp_http_auth",
                        &diag_json,
                        0,
                        audit_status,
                        Some(&msg),
                    )
                    .await
                {
                    state.emit_audit(rec);
                }
            }
            let mut resp = (code, axum::Json(serde_json::json!({ "error": msg }))).into_response();
            if let Some(www) = www_auth {
                if let Ok(val) = http::HeaderValue::from_str(&www) {
                    resp.headers_mut()
                        .insert(http::header::WWW_AUTHENTICATE, val);
                }
            }
            resp
        }
    }
}
