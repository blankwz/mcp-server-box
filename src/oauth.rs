use crate::config::{generate_secret, sha256_hex, OAuthClientConfig, TokenConfig};
use crate::state::{AppState, OAuthAuthCode};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;

/// OAuth 2.1 JSON/API & discovery endpoints (permitted cross-origin via CORS).
pub fn oauth_api_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp/g/{group}",
            get(protected_group_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route(
            "/.well-known/openid-configuration",
            get(authorization_server_metadata),
        )
        .route("/oauth/register", post(dynamic_client_register))
        .route("/oauth/device/code", post(device_code_endpoint))
        .route("/oauth/token", post(token_endpoint))
        .route("/oauth/revoke", post(revoke_endpoint))
        .with_state(state)
}

/// OAuth 2.1 interactive HTML consent pages (must NOT carry wildcard CORS).
pub fn oauth_html_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/oauth/authorize", get(authorize_get).post(authorize_post))
        .route(
            "/oauth/device",
            get(device_verify_get).post(device_verify_post),
        )
        .with_state(state)
}

fn is_local_host(host: &str) -> bool {
    let trimmed = host.trim();
    let host_only = if trimmed.starts_with('[') {
        trimmed
            .split(']')
            .next()
            .map(|s| s.trim_start_matches('['))
            .unwrap_or(trimmed)
    } else {
        trimmed.split(':').next().unwrap_or(trimmed)
    };
    matches!(
        host_only.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1" | "0.0.0.0"
    )
}

fn parse_forwarded_param(headers: &HeaderMap, key: &str) -> Option<String> {
    let raw = headers.get("forwarded")?.to_str().ok()?;
    let first = raw.split(',').next()?;
    for part in first.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let k = kv.next()?.trim();
        let v = kv.next()?.trim().trim_matches('"');
        if k.eq_ignore_ascii_case(key) && !v.is_empty() {
            return Some(v.to_string());
        }
    }
    None
}

/// Infer the public origin (scheme + host) from reverse-proxy headers (Cloudflare Tunnel / Nginx) or Host header.
pub fn infer_origin(headers: &HeaderMap, fallback_bind: &str) -> String {
    let forwarded_host =
        parse_forwarded_param(headers, "host").filter(|s| crate::web::is_valid_host_authority(s));
    let host_owned = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| crate::web::is_valid_host_authority(s))
        .map(str::to_string)
        .or(forwarded_host)
        .or_else(|| {
            headers
                .get(http::header::HOST)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(',').next())
                .map(str::trim)
                .filter(|s| crate::web::is_valid_host_authority(s))
                .map(str::to_string)
        })
        .unwrap_or_else(|| fallback_bind.to_string());
    let host = host_owned.as_str();

    let normalize_proto = |s: &str| -> Option<String> {
        let lower = s.trim().to_ascii_lowercase();
        if lower == "http" || lower == "https" {
            Some(lower)
        } else {
            None
        }
    };

    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .and_then(normalize_proto)
        .or_else(|| parse_forwarded_param(headers, "proto").and_then(|s| normalize_proto(&s)))
        .or_else(|| {
            headers
                .get("cf-visitor")
                .and_then(|v| v.to_str().ok())
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                .and_then(|val| {
                    val.get("scheme")
                        .and_then(|s| s.as_str())
                        .and_then(normalize_proto)
                })
        })
        .unwrap_or_else(|| {
            if is_local_host(host) {
                "http".to_string()
            } else {
                "https".to_string()
            }
        });

    format!("{}://{}", proto, host)
}

async fn protected_resource_metadata(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let (bind, title, icon_url) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.server
                .mcp_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp-server-box")
                .to_string(),
            cfg.server.mcp_icon_url.clone(),
        )
    };
    let origin = infer_origin(&headers, &bind);
    let logo_uri = crate::web::resolve_public_icon_url(&origin, icon_url.as_deref());
    Json(json!({
        "resource": format!("{}/mcp", origin),
        "resource_name": title,
        "resource_documentation": origin,
        "logo_uri": logo_uri,
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp:low", "mcp:medium", "mcp:full"]
    }))
}

async fn protected_group_resource_metadata(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(group): axum::extract::Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let (bind, title, icon_url) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.server
                .mcp_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp-server-box")
                .to_string(),
            cfg.server.mcp_icon_url.clone(),
        )
    };
    let origin = infer_origin(&headers, &bind);
    let logo_uri = crate::web::resolve_public_icon_url(&origin, icon_url.as_deref());
    Json(json!({
        "resource": format!("{}/mcp/g/{}", origin, group),
        "resource_name": title,
        "resource_documentation": origin,
        "logo_uri": logo_uri,
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp:low", "mcp:medium", "mcp:full"]
    }))
}

async fn authorization_server_metadata(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let (bind, icon_url) = {
        let cfg = state.config.read().await;
        (cfg.server.bind.clone(), cfg.server.mcp_icon_url.clone())
    };
    let origin = infer_origin(&headers, &bind);
    let logo_uri = crate::web::resolve_public_icon_url(&origin, icon_url.as_deref());
    Json(json!({
        "issuer": origin,
        "service_documentation": origin,
        "logo_uri": logo_uri,
        "authorization_endpoint": format!("{}/oauth/authorize", origin),
        "device_authorization_endpoint": format!("{}/oauth/device/code", origin),
        "token_endpoint": format!("{}/oauth/token", origin),
        "registration_endpoint": format!("{}/oauth/register", origin),
        "revocation_endpoint": format!("{}/oauth/revoke", origin),
        "response_types_supported": ["code"],
        "grant_types_supported": [
            "authorization_code",
            "refresh_token",
            "client_credentials",
            "urn:ietf:params:oauth:grant-type:device_code"
        ],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["client_secret_post", "client_secret_basic", "none"],
        "scopes_supported": ["mcp:low", "mcp:medium", "mcp:full"],
        "authorization_response_iss_parameter_supported": true
    }))
}

#[derive(Deserialize)]
struct DcrRequest {
    #[serde(default)]
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_method: Option<String>,
}

const MAX_OAUTH_CLIENTS: usize = 100;

fn is_safe_oauth_redirect_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => matches!(
            parsed.host_str().map(|h| h.to_ascii_lowercase()).as_deref(),
            Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
        ),
        _ => false,
    }
}

fn check_oauth_ip_rate_limit(
    state: &AppState,
    extensions: &http::Extensions,
    headers: &HeaderMap,
    bucket: &str,
    rpm: u32,
) -> Result<(), Response> {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(headers, &peer_ip);
    state
        .rate_limiter
        .check_token_rpm(&format!("{}:{}", bucket, client_ip), rpm)
        .map_err(|retry_secs| {
            oauth_token_response(
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "error": "too_many_requests",
                    "error_description": format!("Rate limit exceeded; retry after {}s", retry_secs)
                }),
            )
        })
}

/// RFC 7591 Dynamic Client Registration
async fn dynamic_client_register(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    Json(req): Json<DcrRequest>,
) -> impl IntoResponse {
    if let Err(resp) = check_oauth_ip_rate_limit(&state, &extensions, &headers, "oauth_dcr", 10) {
        return resp;
    }
    if req.redirect_uris.len() > 10
        || req
            .redirect_uris
            .iter()
            .any(|u| !is_safe_oauth_redirect_uri(u))
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_redirect_uri",
                "error_description": "redirect_uris must contain at most 10 valid https:// or http://localhost/127.0.0.1 URLs"
            })),
        )
            .into_response();
    }
    let client_name = req
        .client_name
        .unwrap_or_else(|| "dynamic-mcp-client".to_string())
        .chars()
        .take(128)
        .collect::<String>();
    let auth_method = req
        .token_endpoint_auth_method
        .unwrap_or_else(|| "client_secret_post".to_string());
    let is_public = auth_method == "none";

    // Deduplicate ONLY for public (PKCE, no secret) clients so an unauthenticated DCR caller
    // can never retrieve an existing confidential client's `client_secret`.
    if is_public {
        let cfg = state.config.read().await;
        if let Some(existing) = cfg.oauth_clients.iter().find(|c| {
            c.client_secret_hash.is_none()
                && c.name == client_name
                && c.redirect_uris == req.redirect_uris
        }) {
            let resp = json!({
                "client_id": existing.client_id,
                "client_name": existing.name,
                "client_id_issued_at": existing.created_at.timestamp(),
                "redirect_uris": existing.redirect_uris,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            });
            return (StatusCode::CREATED, Json(resp)).into_response();
        }
    }

    let client_id = generate_secret("mcp_cid_", 12);
    let plain_secret = if is_public {
        None
    } else {
        Some(generate_secret("mcp_sec_", 20))
    };

    let unique_client_name = {
        let mut cfg = state.config.write().await;
        if cfg.oauth_clients.len() >= MAX_OAUTH_CLIENTS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({
                    "error": "too_many_clients",
                    "error_description": format!("OAuth client registration cap ({}) reached; remove unused clients in Web UI", MAX_OAUTH_CLIENTS)
                })),
            )
                .into_response();
        }
        let mut candidate = client_name.clone();
        if cfg.oauth_clients.iter().any(|c| c.name == candidate) {
            let mut idx = 2usize;
            while cfg
                .oauth_clients
                .iter()
                .any(|c| c.name == format!("{} #{}", client_name, idx))
            {
                idx += 1;
            }
            candidate = format!("{} #{}", client_name, idx);
        }
        let entry = OAuthClientConfig {
            client_id: client_id.clone(),
            name: candidate.clone(),
            app_name: String::new(),
            account: String::new(),
            client_secret_hash: plain_secret.as_deref().map(sha256_hex),
            client_secret_prefix: plain_secret
                .as_deref()
                .map(|s| s.chars().take(12).collect()),
            client_secret: plain_secret.clone(),
            default_policy_id: "low".to_string(),
            allowed_workspaces: vec![],
            redirect_uris: req.redirect_uris.clone(),
            auto_approve: false,
            created_at: Utc::now(),
        };
        cfg.oauth_clients.push(entry);
        candidate
    };
    let entry_client_name = unique_client_name;
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "server_error", "error_description": e.to_string() })),
        )
            .into_response();
    }

    let mut resp = json!({
        "client_id": client_id,
        "client_name": entry_client_name,
        "client_id_issued_at": Utc::now().timestamp(),
        "redirect_uris": req.redirect_uris,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": auth_method,
    });
    if let Some(sec) = plain_secret {
        resp["client_secret"] = json!(sec);
        resp["client_secret_expires_at"] = json!(0);
    }
    (StatusCode::CREATED, Json(resp)).into_response()
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    client_id: String,
    redirect_uri: String,
    #[serde(default)]
    response_type: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: String,
    #[serde(default)]
    scope: String,
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1" | "[::1]"
    )
}

/// RFC 8252 §7.3 loopback redirect URI matching: when a registered URI is on loopback
/// (`http://127.0.0.1:<port>/path` or `http://localhost:<port>/path`), any ephemeral port
/// with the same scheme, loopback host, and path is permitted.
fn redirect_uri_matches(registered: &str, requested: &str) -> bool {
    if registered == requested {
        return true;
    }
    let (Ok(reg), Ok(req)) = (
        reqwest::Url::parse(registered),
        reqwest::Url::parse(requested),
    ) else {
        return false;
    };
    if reg.scheme() == "http" && req.scheme() == "http" {
        if let (Some(rh), Some(qh)) = (reg.host_str(), req.host_str()) {
            if is_loopback_host(rh) && is_loopback_host(qh) && reg.path() == req.path() {
                return true;
            }
        }
    }
    false
}

fn redirect_uri_allowed(client: &OAuthClientConfig, uri: &str) -> bool {
    if !client.redirect_uris.is_empty() {
        return client
            .redirect_uris
            .iter()
            .any(|u| redirect_uri_matches(u, uri));
    }
    if !is_safe_oauth_redirect_uri(uri) {
        return false;
    }
    // Never allow unauthenticated auto_approve open redirects to arbitrary https:// URLs
    // when redirect_uris is empty; restrict auto_approve empty-list fallback to loopback only.
    if client.auto_approve {
        return url::Url::parse(uri.trim())
            .ok()
            .and_then(|u| u.host_str().map(is_loopback_host))
            .unwrap_or(false);
    }
    true
}

async fn authorize_get(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if !q.response_type.is_empty() && q.response_type != "code" {
        return (
            StatusCode::BAD_REQUEST,
            "unsupported response_type (expected 'code')",
        )
            .into_response();
    }

    let q_client_id = q.client_id.trim();
    let (bind, client_opt, policies, totp_enabled) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.oauth_clients
                .iter()
                .find(|c| c.client_id == q_client_id)
                .cloned(),
            cfg.policies.clone(),
            cfg.admin.totp_enabled,
        )
    };

    let Some(client) = client_opt else {
        return (
            StatusCode::BAD_REQUEST,
            Html(format!(
                "<h3>未知 OAuth Client ID</h3><p>请先在 mcp-server-box 管理后台「AI 授权」中创建 OAuth 客户端，当前收到：<code>{}</code></p>",
                html_escape(&q.client_id)
            )),
        )
            .into_response();
    };

    if !redirect_uri_allowed(&client, &q.redirect_uri) {
        return (StatusCode::BAD_REQUEST, "invalid redirect_uri").into_response();
    }

    // Pre-created confidential clients with auto_approve enabled skip the secondary
    // admin password consent page and immediately redirect with a one-time auth code.
    // Security: /oauth/token still strictly enforces client_secret and PKCE verification.
    if client.auto_approve && client.client_secret_hash.is_some() && !q.redirect_uri.is_empty() {
        let code = generate_secret("mcp_code_", 24);
        let now = Utc::now();
        let code_challenge = if q.code_challenge.is_empty() {
            None
        } else {
            Some(q.code_challenge.clone())
        };
        let code_challenge_method = if q.code_challenge_method.is_empty() {
            None
        } else {
            Some(q.code_challenge_method.clone())
        };
        {
            const MAX_PENDING_OAUTH_CODES: usize = 500;
            let mut codes = state.oauth_codes.write().await;
            codes.retain(|_, rec| rec.expires_at > now);
            if codes.len() >= MAX_PENDING_OAUTH_CODES {
                if let Some(oldest_key) = codes
                    .iter()
                    .min_by_key(|(_, rec)| rec.expires_at)
                    .map(|(k, _)| k.clone())
                {
                    codes.remove(&oldest_key);
                }
            }
            codes.insert(
                code.clone(),
                OAuthAuthCode {
                    client_id: client.client_id.clone(),
                    redirect_uri: q.redirect_uri.clone(),
                    code_challenge,
                    code_challenge_method,
                    policy_id: client.default_policy_id.clone(),
                    allowed_workspaces: client.allowed_workspaces.clone(),
                    expires_at: now + Duration::minutes(5),
                },
            );
        }
        let issuer = infer_origin(&headers, &bind);
        let loc = append_query_params(
            &q.redirect_uri,
            &[("code", &code), ("state", &q.state), ("iss", &issuer)],
        );
        tracing::info!(
            client_id = %client.client_id,
            client_name = %client.name,
            "OAuth authorize auto-approved for pre-created confidential client"
        );
        return Redirect::to(&loc).into_response();
    }

    let options_html: String = policies
        .iter()
        .map(|p| {
            let selected = if p.id == client.default_policy_id {
                "selected"
            } else {
                ""
            };
            format!(
                r#"<option value="{}" {}>{} — {}</option>"#,
                html_escape(&p.id),
                selected,
                html_escape(&p.name),
                html_escape(&p.description)
            )
        })
        .collect();

    let page = format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>mcp-server-box OAuth 授权确认</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background:#f5f7fa; display:flex; align-items:center; justify-content:center; min-height:100vh; margin:0; }}
  .card {{ background:#fff; border-radius:12px; box-shadow:0 6px 24px rgba(0,0,0,.08); padding:28px; width:440px; max-width:92vw; }}
  h2 {{ margin:0 0 8px; font-size:20px; }}
  .meta {{ background:#f6f8fa; border-radius:8px; padding:12px; font-size:13px; color:#333; margin:14px 0; word-break:break-all; }}
  label {{ display:block; font-size:13px; font-weight:600; margin:14px 0 6px; }}
  input, select {{ width:100%; box-sizing:border-box; padding:10px 12px; border:1px solid #d9d9d9; border-radius:8px; font-size:14px; }}
  .btns {{ display:flex; gap:10px; margin-top:20px; }}
  button {{ flex:1; padding:11px; border:none; border-radius:8px; font-size:15px; font-weight:600; cursor:pointer; }}
  .allow {{ background:#1677ff; color:#fff; }}
  .deny {{ background:#f0f0f0; color:#333; }}
</style>
</head>
<body>
  <div class="card">
    <h2>授权远程 AI 访问 mcp-server-box</h2>
    <div class="meta">
      <div><strong>客户端名称：</strong>{client_name}</div>
      <div><strong>Client ID：</strong><code>{client_id}</code></div>
      <div><strong>回调地址：</strong><code>{redirect_uri}</code></div>
    </div>
    <form method="POST" action="/oauth/authorize">
      <input type="hidden" name="client_id" value="{client_id}" />
      <input type="hidden" name="redirect_uri" value="{redirect_uri}" />
      <input type="hidden" name="state" value="{state}" />
      <input type="hidden" name="code_challenge" value="{code_challenge}" />
      <input type="hidden" name="code_challenge_method" value="{code_challenge_method}" />
      <input type="hidden" name="scope" value="{scope}" />

      <label>为此 AI 连接命名（方便在后台「AI 授权」中一眼识别）</label>
      <input type="text" name="display_name" value="{client_name}" placeholder="例如 MacBook Cursor / 家里 Gemini" />

      <label>本次授权绑定的安全策略档位</label>
      <select name="policy_id">{options_html}</select>

      <label>管理员密码（验证你是服务器所有者）</label>
      <input type="password" name="password" required autofocus placeholder="输入管理员密码" />
{totp_html}
      <div class="btns">
        <button type="submit" name="decision" value="deny" class="deny" formnovalidate>拒绝</button>
        <button type="submit" name="decision" value="allow" class="allow">确认授权</button>
      </div>
    </form>
  </div>
</body>
</html>"#,
        client_name = html_escape(&client.name),
        client_id = html_escape(&client.client_id),
        redirect_uri = html_escape(&q.redirect_uri),
        state = html_escape(&q.state),
        code_challenge = html_escape(&q.code_challenge),
        code_challenge_method = html_escape(&q.code_challenge_method),
        scope = html_escape(&q.scope),
        options_html = options_html,
        totp_html = if totp_enabled {
            r#"
      <label>双因素动态码（TOTP 2FA）</label>
      <input type="text" name="totp_code" required maxlength="8" autocomplete="one-time-code" placeholder="输入 6 位 TOTP 验证码" />"#
        } else {
            ""
        },
    );

    Html(page).into_response()
}

fn parse_form_urlencoded(body: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(body)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn append_query_params(base: &str, params: &[(&str, &str)]) -> String {
    if let Ok(mut parsed) = reqwest::Url::parse(base) {
        {
            let mut pairs = parsed.query_pairs_mut();
            for (k, v) in params {
                if !v.is_empty() {
                    pairs.append_pair(k, v);
                }
            }
        }
        parsed.to_string()
    } else {
        base.to_string()
    }
}

async fn authorize_post(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(&headers, &peer_ip);
    if let Err(retry_secs) = state.rate_limiter.check_login_allowed(&client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Html(format!(
                "<h3>验证失败次数过多</h3><p>当前 IP 已被临时锁定，请 {} 秒后重试。</p>",
                retry_secs
            )),
        )
            .into_response();
    }

    let form = parse_form_urlencoded(&body);
    let client_id = form
        .get("client_id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let display_name = form
        .get("display_name")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let redirect_uri = form.get("redirect_uri").cloned().unwrap_or_default();
    let oauth_state = form.get("state").cloned().unwrap_or_default();
    let code_challenge = form
        .get("code_challenge")
        .cloned()
        .filter(|s| !s.is_empty());
    let code_challenge_method = form
        .get("code_challenge_method")
        .cloned()
        .filter(|s| !s.is_empty());
    let decision = form.get("decision").cloned().unwrap_or_default();
    let password = form.get("password").cloned().unwrap_or_default();
    let totp_code = form.get("totp_code").cloned().unwrap_or_default();
    let requested_policy = form
        .get("policy_id")
        .cloned()
        .unwrap_or_else(|| "low".to_string());

    let (bind, expected_pw_hash, totp_enabled, totp_secret_enc, client_opt, policy_exists) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.admin.password_hash.clone(),
            cfg.admin.totp_enabled,
            cfg.admin.totp_secret.clone(),
            cfg.oauth_clients
                .iter()
                .find(|c| c.client_id == client_id)
                .cloned(),
            cfg.get_policy(&requested_policy).is_some(),
        )
    };

    let Some(client) = client_opt else {
        return (StatusCode::BAD_REQUEST, "unknown client_id").into_response();
    };
    if !redirect_uri_allowed(&client, &redirect_uri) {
        return (StatusCode::BAD_REQUEST, "invalid redirect_uri").into_response();
    }

    let issuer = infer_origin(&headers, &bind);

    if decision != "allow" {
        let loc = append_query_params(
            &redirect_uri,
            &[
                ("error", "access_denied"),
                ("state", &oauth_state),
                ("iss", &issuer),
            ],
        );
        return Redirect::to(&loc).into_response();
    }

    let (pw_ok, needs_upgrade) =
        crate::crypto::verify_password_async(password.clone(), expected_pw_hash).await;
    if !pw_ok {
        state.rate_limiter.record_login_failure(&client_ip);
        return (
            StatusCode::UNAUTHORIZED,
            Html("<h3>管理员密码错误</h3><p>请返回上一页重新输入正确的管理员密码。</p>"),
        )
            .into_response();
    }

    if totp_enabled {
        let secret = totp_secret_enc
            .as_deref()
            .map(|s| crate::crypto::decrypt_secret(&state.config_path, s))
            .unwrap_or_default();
        if secret.is_empty() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html("<h3>TOTP 密钥解密失败</h3><p>.master.key 缺失或已损坏，请执行 <code>mcp-server-box reset-password</code> 恢复。</p>"),
            )
                .into_response();
        }
        match crate::crypto::verify_totp_step(&secret, totp_code.trim()) {
            Some(step) if state.rate_limiter.consume_totp_step(step) => {}
            _ => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Html("<h3>TOTP 验证码错误或已使用</h3><p>请返回上一页输入最新的 6 位双因素验证码。</p>"),
                )
                    .into_response();
            }
        }
    }

    state.rate_limiter.record_login_success(&client_ip);
    if needs_upgrade {
        let upgraded = crate::crypto::hash_password_async(password).await;
        {
            let mut cfg = state.config.write().await;
            cfg.admin.password_hash = upgraded;
        }
        let _ = state.persist_config().await;
    }

    let policy_id = if policy_exists {
        requested_policy
    } else {
        client.default_policy_id.clone()
    };

    // Keep oauth_client.default_policy_id and optional display_name in sync with the consent screen
    let name_changed = display_name
        .as_deref()
        .map(|n| n != client.name)
        .unwrap_or(false);
    if policy_id != client.default_policy_id || name_changed {
        {
            let mut cfg = state.config.write().await;
            if let Some(c) = cfg
                .oauth_clients
                .iter_mut()
                .find(|c| c.client_id == client.client_id)
            {
                c.default_policy_id = policy_id.clone();
                if let Some(new_name) = display_name.as_deref() {
                    let old_tok_name = format!("oauth:{}", c.name);
                    let new_tok_name = format!("oauth:{}", new_name);
                    c.name = new_name.to_string();
                    for tok in &mut cfg.tokens {
                        if tok.name == old_tok_name {
                            tok.name = new_tok_name.clone();
                        }
                    }
                }
            }
        }
        let _ = state.persist_config().await;
    }

    let code = generate_secret("mcp_code_", 24);
    let now = Utc::now();
    {
        const MAX_PENDING_OAUTH_CODES: usize = 500;
        let mut codes = state.oauth_codes.write().await;
        codes.retain(|_, rec| rec.expires_at > now);
        if codes.len() >= MAX_PENDING_OAUTH_CODES {
            if let Some(oldest_key) = codes
                .iter()
                .min_by_key(|(_, rec)| rec.expires_at)
                .map(|(k, _)| k.clone())
            {
                codes.remove(&oldest_key);
            }
        }
        codes.insert(
            code.clone(),
            OAuthAuthCode {
                client_id: client.client_id.clone(),
                redirect_uri: redirect_uri.clone(),
                code_challenge,
                code_challenge_method,
                policy_id,
                allowed_workspaces: client.allowed_workspaces.clone(),
                expires_at: now + Duration::minutes(5),
            },
        );
    }

    let loc = append_query_params(
        &redirect_uri,
        &[("code", &code), ("state", &oauth_state), ("iss", &issuer)],
    );
    Redirect::to(&loc).into_response()
}

fn extract_basic_auth(headers: &HeaderMap) -> Option<(String, String)> {
    let raw = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Basic ")
                .or_else(|| v.strip_prefix("basic "))
        })?;
    let decoded = STANDARD.decode(raw.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (id, secret) = text.split_once(':')?;
    // RFC 6749 §2.3.1: HTTP Basic client_id & client_secret may be form-urlencoded
    let dec = |s: &str| -> String {
        url::form_urlencoded::parse(format!("v={}", s).as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
            .unwrap_or_else(|| s.to_string())
    };
    Some((dec(id).trim().to_string(), dec(secret).trim().to_string()))
}

fn verify_pkce(verifier: &str, challenge: &str, method: Option<&str>) -> bool {
    match method.unwrap_or("S256") {
        "S256" => {
            let mut hasher = Sha256::new();
            hasher.update(verifier.as_bytes());
            let computed = URL_SAFE_NO_PAD.encode(hasher.finalize());
            crate::crypto::ct_eq(computed.as_bytes(), challenge.as_bytes())
        }
        _ => false,
    }
}

fn oauth_token_response(status: StatusCode, body: serde_json::Value) -> Response {
    (
        status,
        [
            (http::header::CACHE_CONTROL, "no-store"),
            (http::header::PRAGMA, "no-cache"),
        ],
        Json(body),
    )
        .into_response()
}

fn oauth_token_error(
    state: &Arc<AppState>,
    status: StatusCode,
    client_id: &str,
    grant_type: &str,
    error: &str,
    description: Option<&str>,
) -> Response {
    tracing::warn!(
        client_id = %client_id,
        grant_type = %grant_type,
        error = %error,
        description = description.unwrap_or(""),
        "OAuth token error"
    );
    let err_msg = format!(
        "OAUTH_{}: {}",
        error.to_uppercase(),
        description.unwrap_or(error)
    );
    let args_json = json!({ "grant_type": grant_type, "error": error }).to_string();
    let actor = if client_id.is_empty() {
        "oauth_unknown"
    } else {
        client_id
    }
    .to_string();
    let state_bg = Arc::clone(state);
    tokio::spawn(async move {
        let _ = state_bg
            .db
            .insert_audit_with_context_async(
                &actor,
                "",
                "oauth",
                "",
                "oauth_flow",
                "oauth_flow",
                &args_json,
                0,
                "blocked",
                Some(err_msg.as_str()),
            )
            .await;
    });
    let body = match description {
        Some(desc) => json!({ "error": error, "error_description": desc }),
        None => json!({ "error": error }),
    };
    oauth_token_response(status, body)
}

async fn token_endpoint(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = check_oauth_ip_rate_limit(&state, &extensions, &headers, "oauth_token", 60) {
        return resp;
    }
    let params: HashMap<String, String> = if headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.contains("application/json"))
        .unwrap_or(false)
    {
        serde_json::from_slice::<HashMap<String, serde_json::Value>>(&body)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
            .collect()
    } else {
        parse_form_urlencoded(&body)
    };

    let basic = extract_basic_auth(&headers);
    let client_id = params
        .get("client_id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| basic.as_ref().map(|(id, _)| id.clone()))
        .unwrap_or_default();
    let client_secret = params
        .get("client_secret")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| basic.as_ref().map(|(_, sec)| sec.clone()));
    let grant_type = params.get("grant_type").map(String::as_str).unwrap_or("");

    // RFC 8628 Device Authorization Grant (used by `mcp-server-box agent`)
    if grant_type == "urn:ietf:params:oauth:grant-type:device_code" {
        let device_code = params
            .get("device_code")
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        if device_code.is_empty() {
            return oauth_token_response(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid_request", "error_description": "missing device_code" }),
            );
        }
        let device_status = {
            let mut map = state.oauth_device_codes.write().await;
            let now = Utc::now();
            map.retain(|_, v| v.expires_at > now);
            match map.get_mut(device_code) {
                None => Err("expired_token"),
                Some(entry) if entry.status == "pending" => Err("authorization_pending"),
                Some(entry) if entry.status == "denied" => {
                    map.remove(device_code);
                    Err("access_denied")
                }
                Some(entry) if entry.status == "approved" => {
                    entry.status = "consumed".to_string();
                    let name = entry.device_name.clone();
                    map.remove(device_code);
                    Ok(name)
                }
                Some(_) => Err("expired_token"),
            }
        };
        let device_name = match device_status {
            Ok(name) => name,
            Err(err_code) => {
                return oauth_token_response(StatusCode::BAD_REQUEST, json!({ "error": err_code }));
            }
        };

        let raw_access = generate_secret("msb_dev_", 24);
        let token_hash = sha256_hex(&raw_access);
        let token_prefix: String = raw_access.chars().take(14).collect();
        let tok_name = format!("device:{}", device_name);
        {
            let mut cfg = state.config.write().await;
            cfg.tokens.retain(|t| t.name != tok_name);
            cfg.tokens.push(TokenConfig {
                id: format!("dev_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
                name: tok_name,
                app_name: "Device Agent".to_string(),
                account: String::new(),
                token_hash,
                token_prefix,
                token_value: None,
                policy_id: "full".to_string(),
                tool_profile: String::new(),
                allow_url_token: false,
                allow_basic_auth: false,
                allowed_workspaces: vec![],
                ip_whitelist: vec![],
                expires_at: None,
                revoked: false,
                created_at: Utc::now(),
            });
        }
        let _ = state.persist_config().await;

        return oauth_token_response(
            StatusCode::OK,
            json!({
                "access_token": raw_access,
                "token_type": "Bearer",
                "scope": "mcp:full",
                "device_name": device_name
            }),
        );
    }

    let client_opt = {
        let cfg = state.config.read().await;
        cfg.oauth_clients
            .iter()
            .find(|c| c.client_id == client_id)
            .cloned()
    };

    let Some(client) = client_opt else {
        return oauth_token_error(
            &state,
            StatusCode::UNAUTHORIZED,
            &client_id,
            grant_type,
            "invalid_client",
            Some("unknown client_id"),
        );
    };

    // If confidential client (has secret hash), verify client_secret
    if let Some(expected_hash) = &client.client_secret_hash {
        let provided_ok = client_secret
            .as_deref()
            .map(|s| crate::crypto::ct_eq(sha256_hex(s).as_bytes(), expected_hash.as_bytes()))
            .unwrap_or(false);
        if !provided_ok {
            return oauth_token_error(
                &state,
                StatusCode::UNAUTHORIZED,
                &client.client_id,
                grant_type,
                "invalid_client",
                Some("invalid client_secret"),
            );
        }
    }

    let mut old_refresh_hash: Option<String> = None;
    let (policy_id, allowed_workspaces) = match grant_type {
        "authorization_code" => {
            let code = params.get("code").cloned().unwrap_or_default();
            let redirect_uri = params.get("redirect_uri").cloned().unwrap_or_default();
            let code_verifier = params.get("code_verifier").cloned().unwrap_or_default();

            let auth_code = state.oauth_codes.write().await.remove(&code);
            let Some(record) = auth_code else {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("invalid or already used authorization code"),
                );
            };

            if record.expires_at < Utc::now() {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("authorization code expired"),
                );
            }
            if record.client_id != client.client_id {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("client_id mismatch"),
                );
            }
            if !record.redirect_uri.is_empty() && record.redirect_uri != redirect_uri {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("redirect_uri mismatch"),
                );
            }
            if let Some(challenge) = &record.code_challenge {
                if !verify_pkce(
                    &code_verifier,
                    challenge,
                    record.code_challenge_method.as_deref(),
                ) {
                    return oauth_token_error(
                        &state,
                        StatusCode::BAD_REQUEST,
                        &client.client_id,
                        grant_type,
                        "invalid_grant",
                        Some("PKCE code_verifier mismatch"),
                    );
                }
            } else if client.client_secret_hash.is_none() {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("PKCE code_challenge (S256) is required for public OAuth 2.1 clients"),
                );
            }
            (record.policy_id, record.allowed_workspaces)
        }
        "refresh_token" => {
            let rt = params.get("refresh_token").cloned().unwrap_or_default();
            let rt_hash = sha256_hex(&rt);
            let rt_hash_db = rt_hash.clone();
            let rec_opt = state
                .db
                .run(move |db| db.get_oauth_refresh(&rt_hash_db))
                .await
                .ok()
                .flatten();
            let Some(rec) = rec_opt else {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("invalid refresh_token"),
                );
            };
            let exp = chrono::DateTime::parse_from_rfc3339(&rec.expires_at)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now() - Duration::seconds(1));
            if exp < Utc::now() || rec.client_id != client.client_id {
                return oauth_token_error(
                    &state,
                    StatusCode::BAD_REQUEST,
                    &client.client_id,
                    grant_type,
                    "invalid_grant",
                    Some("refresh_token expired or client mismatch"),
                );
            }
            // Enforce 300s rotation grace period for concurrent Gemini Task subagents
            if let Some(replaced_at_str) = &rec.replaced_at {
                let grace_secs = state
                    .config
                    .read()
                    .await
                    .security
                    .refresh_token_grace_secs
                    .max(0);
                let within_grace = chrono::DateTime::parse_from_rfc3339(replaced_at_str)
                    .map(|dt| (Utc::now() - dt.with_timezone(&Utc)).num_seconds() <= grace_secs)
                    .unwrap_or(false);
                if !within_grace {
                    return oauth_token_error(
                        &state,
                        StatusCode::BAD_REQUEST,
                        &client.client_id,
                        grant_type,
                        "invalid_grant",
                        Some("refresh_token already rotated beyond grace period"),
                    );
                }
            }
            old_refresh_hash = Some(rt_hash);
            // Always honor the latest policy/workspaces configured on the merged OAuth client card
            (
                client.default_policy_id.clone(),
                client.allowed_workspaces.clone(),
            )
        }
        "client_credentials" => {
            // Zero-callback M2M token exchange: strictly requires a confidential client with client_secret.
            // client_secret was already verified above before entering this match.
            if client.client_secret_hash.is_none() {
                return oauth_token_error(
                    &state,
                    StatusCode::UNAUTHORIZED,
                    &client.client_id,
                    grant_type,
                    "invalid_client",
                    Some("client_credentials requires a confidential client with client_secret"),
                );
            }
            (
                client.default_policy_id.clone(),
                client.allowed_workspaces.clone(),
            )
        }
        _ => {
            return oauth_token_error(
                &state,
                StatusCode::BAD_REQUEST,
                &client.client_id,
                grant_type,
                "unsupported_grant_type",
                None,
            );
        }
    };

    // Issue real MCP Bearer access_token (persisted in config.tokens so it passes all 5 security gates & can be revoked in Web UI)
    let is_client_credentials = grant_type == "client_credentials";
    let access_token = generate_secret("mcp_oa_", 24);
    let refresh_token = if is_client_credentials {
        None
    } else {
        Some(generate_secret("mcp_rt_", 24))
    };
    let now = Utc::now();
    let expires_in_secs = 24 * 3600;
    let token_entry = TokenConfig {
        id: format!("tok_{}", uuid::Uuid::new_v4().simple()),
        name: format!("oauth:{}", client.name),
        app_name: client.app_name.clone(),
        account: client.account.clone(),
        token_hash: sha256_hex(&access_token),
        token_prefix: access_token.chars().take(14).collect(),
        token_value: Some(access_token.clone()),
        policy_id: policy_id.clone(),
        allowed_workspaces: allowed_workspaces.clone(),
        created_at: now,
        expires_at: Some(now + Duration::seconds(expires_in_secs)),
        ip_whitelist: vec![],
        tool_profile: String::new(),
        allow_url_token: false,
        allow_basic_auth: false,
        revoked: false,
    };

    {
        let mut cfg = state.config.write().await;
        // Prune only expired or revoked tokens for this client so multiple accounts
        // (e.g. two Gemini accounts sharing the same OAuth client_name) stay connected
        // simultaneously without kicking each other offline.
        cfg.tokens.retain(|t| {
            if t.name != token_entry.name {
                return true;
            }
            if t.revoked {
                return false;
            }
            t.expires_at.map(|exp| exp > now).unwrap_or(true)
        });
        cfg.tokens.push(token_entry);
    }
    let _ = state.persist_config().await;

    if let Some(ref rt) = refresh_token {
        let new_refresh_hash = sha256_hex(rt);
        let refresh_exp = (now + Duration::days(30)).to_rfc3339();
        let cid_db = client.client_id.clone();
        let pid_db = policy_id.clone();
        let ws_db = allowed_workspaces.clone();
        let now_str = now.to_rfc3339();
        let _ = state
            .db
            .run(move |db| {
                let _ = db.insert_oauth_refresh(
                    &new_refresh_hash,
                    &cid_db,
                    &pid_db,
                    &ws_db,
                    &refresh_exp,
                );
                if let Some(old_hash) = old_refresh_hash {
                    let _ = db.mark_oauth_refresh_replaced(&old_hash, &new_refresh_hash, &now_str);
                }
                Ok(())
            })
            .await;
    }

    tracing::info!(
        client_id = %client.client_id,
        client_name = %client.name,
        grant_type = %grant_type,
        policy_id = %policy_id,
        expires_in = expires_in_secs,
        "OAuth token issued"
    );

    let mut payload = json!({
        "access_token": access_token,
        "token_type": "Bearer",
        "expires_in": expires_in_secs,
        "scope": format!("mcp:{}", policy_id)
    });
    if let Some(rt) = refresh_token {
        payload["refresh_token"] = json!(rt);
    }
    oauth_token_response(StatusCode::OK, payload)
}

async fn revoke_endpoint(State(state): State<Arc<AppState>>, body: Bytes) -> impl IntoResponse {
    let params = parse_form_urlencoded(&body);
    if let Some(tok) = params.get("token") {
        let digest = sha256_hex(tok);
        let mut changed = false;
        {
            let mut cfg = state.config.write().await;
            for t in &mut cfg.tokens {
                if crate::crypto::ct_eq(t.token_hash.as_bytes(), digest.as_bytes()) && !t.revoked {
                    t.revoked = true;
                    changed = true;
                }
            }
        }
        let _ = state
            .db
            .run(move |db| db.delete_oauth_refresh(&digest))
            .await;
        if changed {
            let _ = state.persist_config().await;
        }
    }
    StatusCode::OK
}

#[derive(Deserialize)]
struct DeviceCodeRequest {
    #[serde(default)]
    device_name: Option<String>,
}

fn generate_user_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    use rand::Rng;
    let mut out = String::with_capacity(9);
    for i in 0..8 {
        if i == 4 {
            out.push('-');
        }
        let idx = rng.random_range(0..ALPHABET.len());
        out.push(ALPHABET[idx] as char);
    }
    out
}

async fn device_code_endpoint(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    Json(req): Json<DeviceCodeRequest>,
) -> impl IntoResponse {
    if let Err(resp) =
        check_oauth_ip_rate_limit(&state, &extensions, &headers, "oauth_device_code", 10)
    {
        return resp;
    }
    let bind = state.config.read().await.server.bind.clone();
    let origin = infer_origin(&headers, &bind);
    let device_name = req
        .device_name
        .unwrap_or_else(|| "remote-node".to_string())
        .trim()
        .chars()
        .take(64)
        .collect::<String>();
    let device_code = generate_secret("devcode_", 24);
    let user_code = generate_user_code();
    let now = Utc::now();
    let expires_at = now + Duration::seconds(300);

    {
        const MAX_PENDING_DEVICE_CODES: usize = 200;
        let mut map = state.oauth_device_codes.write().await;
        map.retain(|_, v| v.expires_at > now);
        if map.len() >= MAX_PENDING_DEVICE_CODES {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({
                    "error": "slow_down",
                    "error_description": "Too many pending device authorization requests; try again later"
                })),
            )
                .into_response();
        }
        map.insert(
            device_code.clone(),
            crate::state::OAuthDeviceAuth {
                device_code: device_code.clone(),
                user_code: user_code.clone(),
                device_name: device_name.clone(),
                status: "pending".to_string(),
                created_at: now,
                expires_at,
            },
        );
    }

    Json(json!({
        "device_code": device_code,
        "user_code": user_code,
        "verification_uri": format!("{}/oauth/device", origin),
        "verification_uri_complete": format!("{}/oauth/device?user_code={}", origin, user_code),
        "expires_in": 300,
        "interval": 5
    }))
    .into_response()
}

pub async fn approve_device_by_user_code(
    state: &AppState,
    user_code: &str,
    approve: bool,
) -> anyhow::Result<String> {
    let target = user_code.trim().to_ascii_uppercase();
    let now = Utc::now();
    let mut map = state.oauth_device_codes.write().await;
    map.retain(|_, v| v.expires_at > now);
    for entry in map.values_mut() {
        if entry.user_code.eq_ignore_ascii_case(&target) && entry.status == "pending" {
            entry.status = if approve {
                "approved".to_string()
            } else {
                "denied".to_string()
            };
            return Ok(entry.device_name.clone());
        }
    }
    anyhow::bail!("未找到匹配的待确认配对码或配对码已过期")
}

#[derive(Deserialize)]
struct DeviceVerifyQuery {
    #[serde(default)]
    user_code: Option<String>,
}

async fn device_verify_get(
    State(state): State<Arc<AppState>>,
    Query(q): Query<DeviceVerifyQuery>,
) -> impl IntoResponse {
    let totp_enabled = state.config.read().await.admin.totp_enabled;
    let code = q
        .user_code
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(16)
        .collect::<String>();
    let totp_field = if totp_enabled {
        r#"<label>6 位 TOTP 双因素验证码</label><input name="totp_code" inputmode="numeric" autocomplete="one-time-code" required />"#
    } else {
        ""
    };
    Html(format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><title>设备配对验证 - mcp-server-box</title>
<style>body{{font-family:system-ui,-apple-system,sans-serif;background:#f5f7fb;display:flex;justify-content:center;align-items:center;min-height:100vh;margin:0}}
.card{{background:#fff;padding:28px 32px;border-radius:12px;box-shadow:0 8px 30px rgba(0,0,0,.08);max-width:420px;width:92%}}
h2{{margin:0 0 8px;font-size:20px}}p{{color:#555;font-size:14px;line-height:1.5}}
label{{display:block;font-size:13px;font-weight:600;margin:14px 0 6px}}
input{{width:100%;padding:10px 12px;border:1px solid #d9d9d9;border-radius:8px;box-sizing:border-box;font-size:15px}}
.row{{display:flex;gap:10px;margin-top:18px}}
button{{flex:1;padding:10px;border:none;border-radius:8px;font-size:14px;font-weight:600;cursor:pointer}}
.ok{{background:#1677ff;color:#fff}}.no{{background:#f0f0f0;color:#333}}</style></head>
<body><div class="card"><h2>确认远程设备配对</h2>
<p>请核对下方配对码与目标电脑终端中显示的代码完全一致，再输入管理员密码批准。</p>
<form method="post" action="/oauth/device">
<label>配对码 (User Code)</label><input name="user_code" value="{code}" required />
<label>管理员密码</label><input name="password" type="password" required />
{totp_field}
<div class="row"><button class="ok" type="submit" name="decision" value="approve">批准设备接入</button>
<button class="no" type="submit" name="decision" value="deny">拒绝</button></div>
</form></div></body></html>"#,
        code = html_escape(&code),
        totp_field = totp_field
    ))
}

async fn device_verify_post(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(&headers, &peer_ip);
    if let Err(retry_secs) = state.rate_limiter.check_login_allowed(&client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Html(format!(
                "<h3>验证失败次数过多</h3><p>当前 IP 已被临时锁定，请 {} 秒后重试。</p>",
                retry_secs
            )),
        );
    }

    let params = parse_form_urlencoded(&body);
    let user_code = params.get("user_code").map(String::as_str).unwrap_or("");
    let password = params.get("password").cloned().unwrap_or_default();
    let totp_code = params.get("totp_code").cloned().unwrap_or_default();
    let decision = params.get("decision").map(String::as_str).unwrap_or("deny");

    let (expected_pw_hash, totp_enabled, totp_secret_enc) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.password_hash.clone(),
            cfg.admin.totp_enabled,
            cfg.admin.totp_secret.clone(),
        )
    };
    let (pwd_ok, needs_upgrade) =
        crate::crypto::verify_password_async(password.clone(), expected_pw_hash).await;
    if !pwd_ok {
        state.rate_limiter.record_login_failure(&client_ip);
        return (
            StatusCode::UNAUTHORIZED,
            Html("<h3>管理员密码错误，请返回重试。</h3>".to_string()),
        );
    }

    if totp_enabled {
        let secret = totp_secret_enc
            .as_deref()
            .map(|s| crate::crypto::decrypt_secret(&state.config_path, s))
            .unwrap_or_default();
        if secret.is_empty() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html("<h3>TOTP 密钥解密失败</h3><p>.master.key 缺失或已损坏，请执行 <code>mcp-server-box reset-password</code> 恢复。</p>".to_string()),
            );
        }
        match crate::crypto::verify_totp_step(&secret, totp_code.trim()) {
            Some(step) if state.rate_limiter.consume_totp_step(step) => {}
            _ => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Html("<h3>TOTP 验证码错误或已使用，请返回重试。</h3>".to_string()),
                );
            }
        }
    }

    state.rate_limiter.record_login_success(&client_ip);
    if needs_upgrade {
        let upgraded = crate::crypto::hash_password_async(password).await;
        {
            let mut cfg = state.config.write().await;
            cfg.admin.password_hash = upgraded;
        }
        let _ = state.persist_config().await;
    }

    let approve = decision == "approve";
    match approve_device_by_user_code(&state, user_code, approve).await {
        Ok(device_name) => {
            let safe_name = html_escape(&device_name);
            let msg = if approve {
                format!("<h3>已批准设备 {} 接入，可关闭此页面。</h3>", safe_name)
            } else {
                format!("<h3>已拒绝设备 {} 的配对请求。</h3>", safe_name)
            };
            (StatusCode::OK, Html(msg))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Html(format!(
                "<h3>操作失败：{}</h3>",
                html_escape(&e.to_string())
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn infer_origin_prefers_x_forwarded_proto_and_cf_visitor_and_https_for_public_host() {
        let mut h = HeaderMap::new();
        h.insert(
            http::header::HOST,
            HeaderValue::from_static("mcp.example.com"),
        );
        assert_eq!(
            infer_origin(&h, "127.0.0.1:8787"),
            "https://mcp.example.com"
        );

        let mut cf = HeaderMap::new();
        cf.insert(
            http::header::HOST,
            HeaderValue::from_static("mcp.example.com"),
        );
        cf.insert(
            "cf-visitor",
            HeaderValue::from_static(r#"{"scheme":"https"}"#),
        );
        assert_eq!(
            infer_origin(&cf, "127.0.0.1:8787"),
            "https://mcp.example.com"
        );

        let mut xfp = HeaderMap::new();
        xfp.insert(
            "x-forwarded-host",
            HeaderValue::from_static("tunnel.example.com"),
        );
        xfp.insert("x-forwarded-proto", HeaderValue::from_static("https, http"));
        assert_eq!(
            infer_origin(&xfp, "127.0.0.1:8787"),
            "https://tunnel.example.com"
        );

        let mut local = HeaderMap::new();
        local.insert(
            http::header::HOST,
            HeaderValue::from_static("127.0.0.1:8787"),
        );
        assert_eq!(
            infer_origin(&local, "127.0.0.1:8787"),
            "http://127.0.0.1:8787"
        );
    }

    #[test]
    fn oauth_token_response_sets_no_store_headers() {
        let resp = oauth_token_response(StatusCode::OK, json!({ "ok": true }));
        assert_eq!(
            resp.headers().get(http::header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert_eq!(
            resp.headers().get(http::header::PRAGMA).unwrap(),
            "no-cache"
        );
    }

    #[test]
    fn redirect_uri_allowed_blocks_localhost_prefix_spoofing() {
        let client = OAuthClientConfig {
            client_id: "cid".into(),
            name: "test".into(),
            app_name: String::new(),
            account: String::new(),
            client_secret_hash: None,
            client_secret_prefix: None,
            client_secret: None,
            default_policy_id: "low".into(),
            allowed_workspaces: vec![],
            redirect_uris: vec![],
            auto_approve: false,
            created_at: Utc::now(),
        };
        assert!(redirect_uri_allowed(&client, "http://localhost:8787/cb"));
        assert!(redirect_uri_allowed(&client, "http://127.0.0.1:3000/cb"));
        assert!(redirect_uri_allowed(&client, "https://example.com/cb"));
        assert!(!redirect_uri_allowed(
            &client,
            "http://localhost.evil.com/cb"
        ));
        assert!(!redirect_uri_allowed(
            &client,
            "http://127.0.0.1.evil.com/cb"
        ));
        assert!(!redirect_uri_allowed(&client, "javascript:alert(1)"));

        // auto_approve client with empty redirect_uris must reject arbitrary https:// (open redirect)
        let mut auto_client = client.clone();
        auto_client.auto_approve = true;
        assert!(redirect_uri_allowed(
            &auto_client,
            "http://127.0.0.1:3000/cb"
        ));
        assert!(!redirect_uri_allowed(
            &auto_client,
            "https://example.com/cb"
        ));
    }

    fn build_test_oauth_state(clients: Vec<OAuthClientConfig>) -> Arc<AppState> {
        let dir =
            std::env::temp_dir().join(format!("mcp_oauth_test_{}", uuid::Uuid::new_v4().simple()));
        let _ = std::fs::create_dir_all(&dir);
        let cfg_path = dir.join("config.toml");
        let db_path = dir.join("state.db");
        let mut cfg = crate::config::AppConfig::new_default("testpass", "mcp_sk_test", &dir);
        cfg.oauth_clients = clients;
        let db = Arc::new(crate::db::Database::open(&db_path).expect("open temp db"));
        AppState::new(cfg_path, cfg, db)
    }

    #[tokio::test]
    async fn client_credentials_issues_token_without_callback_and_rejects_public_client() {
        use axum::body::Body;
        use http::Request;
        use tower::ServiceExt;

        let secret = "mcp_sec_test_secret_12345";
        let confidential = OAuthClientConfig {
            client_id: "mcp_cid_conf".into(),
            name: "Precreated M2M".into(),
            app_name: "Custom".into(),
            account: String::new(),
            client_secret_hash: Some(sha256_hex(secret)),
            client_secret_prefix: Some("mcp_sec_test".into()),
            client_secret: Some(secret.into()),
            default_policy_id: "medium".into(),
            allowed_workspaces: vec!["proj_a".into()],
            redirect_uris: vec![],
            auto_approve: true,
            created_at: Utc::now(),
        };
        let public_dcr = OAuthClientConfig {
            client_id: "mcp_cid_pub".into(),
            name: "DCR Public".into(),
            app_name: String::new(),
            account: String::new(),
            client_secret_hash: None,
            client_secret_prefix: None,
            client_secret: None,
            default_policy_id: "low".into(),
            allowed_workspaces: vec![],
            redirect_uris: vec!["http://127.0.0.1:8787/cb".into()],
            auto_approve: false,
            created_at: Utc::now(),
        };
        let state = build_test_oauth_state(vec![confidential, public_dcr]);
        let app = oauth_api_router(Arc::clone(&state)).merge(oauth_html_router(Arc::clone(&state)));

        // 1) Confidential client with valid secret succeeds without refresh_token
        let req = Request::builder()
            .method("POST")
            .uri("/oauth/token")
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(Body::from(format!(
                "grant_type=client_credentials&client_id=mcp_cid_conf&client_secret={}",
                secret
            )))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(val["access_token"]
            .as_str()
            .unwrap_or("")
            .starts_with("mcp_oa_"));
        assert_eq!(val["token_type"], "Bearer");
        assert_eq!(val["scope"], "mcp:medium");
        assert!(val.get("refresh_token").is_none());

        // 2) Wrong secret rejected with 401
        let bad_req = Request::builder()
            .method("POST")
            .uri("/oauth/token")
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(Body::from(
                "grant_type=client_credentials&client_id=mcp_cid_conf&client_secret=wrong_sec",
            ))
            .unwrap();
        let bad_resp = app.clone().oneshot(bad_req).await.unwrap();
        assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);

        // 3) Public client without client_secret rejected with 401
        let pub_req = Request::builder()
            .method("POST")
            .uri("/oauth/token")
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(Body::from(
                "grant_type=client_credentials&client_id=mcp_cid_pub",
            ))
            .unwrap();
        let pub_resp = app.oneshot(pub_req).await.unwrap();
        assert_eq!(pub_resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn authorize_get_auto_approves_precreated_confidential_client_only() {
        use axum::body::Body;
        use http::Request;
        use tower::ServiceExt;

        let secret = "mcp_sec_auto_approve_999";
        let confidential = OAuthClientConfig {
            client_id: "mcp_cid_auto".into(),
            name: "Precreated Auto".into(),
            app_name: "Claude".into(),
            account: String::new(),
            client_secret_hash: Some(sha256_hex(secret)),
            client_secret_prefix: Some("mcp_sec_auto".into()),
            client_secret: Some(secret.into()),
            default_policy_id: "low".into(),
            allowed_workspaces: vec![],
            redirect_uris: vec![],
            auto_approve: true,
            created_at: Utc::now(),
        };
        let public_client = OAuthClientConfig {
            client_id: "mcp_cid_dcr".into(),
            name: "DCR Public".into(),
            app_name: String::new(),
            account: String::new(),
            client_secret_hash: None,
            client_secret_prefix: None,
            client_secret: None,
            default_policy_id: "low".into(),
            allowed_workspaces: vec![],
            redirect_uris: vec![],
            auto_approve: true, // even if true, missing secret MUST still require manual consent
            created_at: Utc::now(),
        };
        let state = build_test_oauth_state(vec![confidential, public_client]);
        let app = oauth_api_router(Arc::clone(&state)).merge(oauth_html_router(Arc::clone(&state)));

        // 1) Confidential client with auto_approve=true immediately redirects with code
        let req = Request::builder()
            .method("GET")
            .uri("/oauth/authorize?client_id=mcp_cid_auto&redirect_uri=http%3A%2F%2F127.0.0.1%3A9999%2Fcb&response_type=code&state=xyz123")
            .header(http::header::HOST, "127.0.0.1:8787")
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert!(resp.status().is_redirection());
        let loc = resp
            .headers()
            .get(http::header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(loc.starts_with("http://127.0.0.1:9999/cb?"));
        assert!(loc.contains("code=mcp_code_"));
        assert!(loc.contains("state=xyz123"));

        // 2) Public client without secret MUST render HTML consent form (200 OK), never auto-approve
        let pub_req = Request::builder()
            .method("GET")
            .uri("/oauth/authorize?client_id=mcp_cid_dcr&redirect_uri=http%3A%2F%2F127.0.0.1%3A9999%2Fcb&response_type=code&state=abc")
            .header(http::header::HOST, "127.0.0.1:8787")
            .body(Body::empty())
            .unwrap();
        let pub_resp = app.oneshot(pub_req).await.unwrap();
        assert_eq!(pub_resp.status(), StatusCode::OK);
    }
}
