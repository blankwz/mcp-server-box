use crate::crypto::{ct_eq, derive_transfer_signing_key, hmac_sha256_hex};
use crate::security::{check_allowed_host_for_request, check_kill_switch};
use crate::state::AppState;
use crate::transfer::resolve_transfer_base_url;
use anyhow::{bail, Result};
use axum::body::Body;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::any;
use axum::Router;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path as StdPath;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const DEFAULT_PREVIEW_TTL_SECS: u64 = 1800; // 30 minutes
pub const MIN_PREVIEW_TTL_SECS: u64 = 60;
pub const MAX_PREVIEW_TTL_SECS: u64 = 14_400; // 4 hours
pub const MAX_ACTIVE_PREVIEWS: usize = 5;

/// Sensitive system/database ports blocked from port preview by default.
pub const BLOCKED_SENSITIVE_PORTS: &[u16] = &[
    21, 22, 23, 25, 53, 135, 139, 445, 1433, 1521, 3306, 3389, 5432, 5900, 6379, 27017,
];

#[derive(Debug, Clone, Serialize)]
pub struct PortPreviewEntry {
    pub id: String,
    pub port: u16,
    pub label: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub token: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PortPreviewView {
    pub id: String,
    pub port: u16,
    pub label: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub remaining_secs: i64,
    pub preview_url: String,
}

pub struct PortPreviewManager {
    signing_key: [u8; 32],
    entries: Mutex<HashMap<String, PortPreviewEntry>>,
    http: reqwest::Client,
}

impl PortPreviewManager {
    pub fn new(config_path: &StdPath) -> Self {
        let signing_key = derive_transfer_signing_key(config_path);
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            signing_key,
            entries: Mutex::new(HashMap::new()),
            http,
        }
    }

    fn compute_token(&self, id: &str, port: u16, exp_ts: i64) -> String {
        let payload = format!("preview:v1|{}|{}|{}", id, port, exp_ts);
        let full = hmac_sha256_hex(&self.signing_key, payload.as_bytes());
        full[..32].to_string()
    }

    fn parse_self_port(active_bind: &str) -> Option<u16> {
        active_bind.trim().rsplit(':').next()?.parse::<u16>().ok()
    }

    pub fn validate_target_port(port: u16, active_bind: &str) -> Result<()> {
        if port == 0 {
            bail!("INVALID_PORT: port must be between 1 and 65535");
        }
        if Self::parse_self_port(active_bind) == Some(port) {
            bail!(
                "BLOCKED_SELF_PORT: refusing to expose mcp-server-box's own listening port ({}) to prevent proxy loop",
                port
            );
        }
        if BLOCKED_SENSITIVE_PORTS.contains(&port) {
            bail!(
                "BLOCKED_SENSITIVE_PORT: port {} is a protected system/database port and cannot be exposed",
                port
            );
        }
        Ok(())
    }

    pub fn expose(
        &self,
        port: u16,
        ttl_secs: u64,
        label: String,
        created_by: String,
        active_bind: &str,
    ) -> Result<PortPreviewEntry> {
        Self::validate_target_port(port, active_bind)?;
        let ttl = ttl_secs.clamp(MIN_PREVIEW_TTL_SECS, MAX_PREVIEW_TTL_SECS);
        let now = Utc::now();
        let expires_at = now + Duration::seconds(ttl as i64);

        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);

        // Reuse existing entry for the same port if already active (refresh TTL & label)
        if let Some(existing) = map.values_mut().find(|e| e.port == port) {
            existing.expires_at = expires_at;
            if !label.trim().is_empty() {
                existing.label = label.trim().to_string();
            }
            existing.token = self.compute_token(&existing.id, port, expires_at.timestamp());
            return Ok(existing.clone());
        }

        if map.len() >= MAX_ACTIVE_PREVIEWS {
            bail!(
                "PREVIEW_LIMIT_EXCEEDED: at most {} concurrent port previews are allowed; revoke an existing preview first",
                MAX_ACTIVE_PREVIEWS
            );
        }

        let id = format!("pv_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let token = self.compute_token(&id, port, expires_at.timestamp());
        let entry = PortPreviewEntry {
            id: id.clone(),
            port,
            label: if label.trim().is_empty() {
                format!("localhost:{}", port)
            } else {
                label.trim().to_string()
            },
            created_by,
            created_at: now,
            expires_at,
            token,
        };
        map.insert(id, entry.clone());
        Ok(entry)
    }

    pub fn list(&self, base_url: &str) -> Vec<PortPreviewView> {
        let now = Utc::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        let base = base_url.trim_end_matches('/');
        let mut out: Vec<PortPreviewView> = map
            .values()
            .map(|e| PortPreviewView {
                id: e.id.clone(),
                port: e.port,
                label: e.label.clone(),
                created_by: e.created_by.clone(),
                created_at: e.created_at,
                expires_at: e.expires_at,
                remaining_secs: (e.expires_at - now).num_seconds().max(0),
                preview_url: format!("{}/p/{}/?token={}", base, e.id, e.token),
            })
            .collect();
        out.sort_by_key(|v| v.created_at);
        out
    }

    pub fn revoke(&self, id: &str) -> Option<PortPreviewEntry> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
    }

    pub fn verify_access(&self, id: &str, candidate_token: &str) -> Option<PortPreviewEntry> {
        let now = Utc::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        let entry = map.get(id)?;
        if ct_eq(entry.token.as_bytes(), candidate_token.as_bytes()) {
            Some(entry.clone())
        } else {
            None
        }
    }
}

pub fn preview_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/p/{id}", any(preview_root_handler))
        .route("/p/{id}/", any(preview_slash_handler))
        .route("/p/{id}/{*rest}", any(preview_path_handler))
        .with_state(state)
}

#[derive(Deserialize)]
struct PreviewQuery {
    token: Option<String>,
}

fn cookie_name(id: &str) -> String {
    format!("mcp_preview_{}", id)
}

fn extract_preview_cookie(headers: &HeaderMap, id: &str) -> Option<String> {
    let target = cookie_name(id);
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == target {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

async fn preview_root_handler(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<PreviewQuery>,
    req: Request,
) -> Response {
    if let Some(tok) = q.token.as_deref() {
        let rest_query = strip_token_from_query(req.uri().query());
        let loc = if rest_query.is_empty() {
            format!("/p/{}/?token={}", id, tok)
        } else {
            format!("/p/{}/?token={}&{}", id, tok, rest_query)
        };
        return Redirect::temporary(&loc).into_response();
    }
    handle_preview_request(state, id, String::new(), None, req).await
}

async fn preview_slash_handler(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<PreviewQuery>,
    req: Request,
) -> Response {
    handle_preview_request(state, id, String::new(), q.token, req).await
}

async fn preview_path_handler(
    State(state): State<Arc<AppState>>,
    Path((id, rest)): Path<(String, String)>,
    Query(q): Query<PreviewQuery>,
    req: Request,
) -> Response {
    handle_preview_request(state, id, rest, q.token, req).await
}

fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailers"
            | "transfer-encoding"
            | "upgrade"
            | "host"
            | "cookie"
            | "authorization"
    )
}

fn strip_token_from_query(query: Option<&str>) -> String {
    let Some(q) = query else {
        return String::new();
    };
    q.split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !key.is_empty() && key != "token"
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("https")
        })
        .unwrap_or(false)
}

fn sanitize_ws_path(path: &str) -> Result<String> {
    if path.bytes().any(|b| b < 0x20 || b == 0x7F || b == b' ') {
        bail!("INVALID_WS_PATH: WebSocket path contains illegal control or whitespace characters");
    }
    if !path.starts_with('/') {
        return Ok(format!("/{}", path));
    }
    Ok(path.to_string())
}

async fn handle_preview_request(
    state: Arc<AppState>,
    id: String,
    rest: String,
    query_token: Option<String>,
    req: Request,
) -> Response {
    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    {
        let cfg = state.config.read().await;
        if let Err(e) = check_kill_switch(&cfg) {
            return (StatusCode::SERVICE_UNAVAILABLE, e.to_string()).into_response();
        }
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if let Err(e) = check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            req.headers(),
            &peer_ip,
        ) {
            return (StatusCode::FORBIDDEN, e.to_string()).into_response();
        }
    }

    // 1. Token in query string -> verify, set HttpOnly scoped Cookie, and 302 strip token from URL
    if let Some(tok) = query_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some(entry) = state.port_previews.verify_access(&id, tok) else {
            return (
                StatusCode::UNAUTHORIZED,
                "Invalid or expired port preview token",
            )
                .into_response();
        };
        let remaining = (entry.expires_at - Utc::now()).num_seconds().max(1);
        let secure_attr = if is_https_request(req.headers()) {
            "; Secure"
        } else {
            ""
        };
        let cookie = format!(
            "{}={}; HttpOnly; SameSite=Lax{}; Path=/p/{}; Max-Age={}",
            cookie_name(&id),
            entry.token,
            secure_attr,
            id,
            remaining
        );
        let kept_query = strip_token_from_query(req.uri().query());
        let base_loc = if rest.is_empty() {
            format!("/p/{}/", id)
        } else {
            format!("/p/{}/{}", id, rest)
        };
        let target_loc = if kept_query.is_empty() {
            base_loc
        } else {
            format!("{}?{}", base_loc, kept_query)
        };
        let mut resp = Redirect::temporary(&target_loc).into_response();
        if let Ok(v) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
        return resp;
    }

    // 2. Authenticate via preview-scoped HttpOnly Cookie
    let Some(cookie_tok) = extract_preview_cookie(req.headers(), &id) else {
        return (
            StatusCode::UNAUTHORIZED,
            "Missing port preview authentication",
        )
            .into_response();
    };
    let Some(entry) = state.port_previews.verify_access(&id, &cookie_tok) else {
        return (
            StatusCode::UNAUTHORIZED,
            "Invalid or expired port preview session",
        )
            .into_response();
    };

    // 3. Check for WebSocket upgrade
    let is_ws = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);

    let orig_query = req.uri().query().map(String::from);
    if is_ws {
        // CSWSH defense: when Origin is present on a cookie-authenticated WS upgrade,
        // verify its host matches the request's trusted host.
        if let Some(origin_str) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            let peer_ip = req
                .extensions()
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .map(|ci| ci.0.ip().to_string())
                .unwrap_or_else(|| "127.0.0.1".to_string());
            let trusted = crate::security::extract_trusted_request_host(req.headers(), &peer_ip);
            let req_host = trusted
                .trim()
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let origin_host = url::Url::parse(origin_str.trim())
                .ok()
                .and_then(|u| {
                    u.host_str().map(|h| {
                        h.trim_start_matches('[')
                            .trim_end_matches(']')
                            .to_ascii_lowercase()
                    })
                })
                .unwrap_or_default();
            if origin_host.is_empty() || (!req_host.is_empty() && origin_host != req_host) {
                return (StatusCode::FORBIDDEN, "WebSocket Origin mismatch").into_response();
            }
        }
        let raw_target_path = build_upstream_path(&rest, orig_query.as_deref());
        let target_path = match sanitize_ws_path(&raw_target_path) {
            Ok(p) => p,
            Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        };
        let port = entry.port;
        use axum::extract::FromRequestParts;
        let (mut parts, _body) = req.into_parts();
        return match WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            Ok(ws) => ws
                .on_upgrade(move |socket| proxy_websocket_to_local(socket, port, target_path))
                .into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                format!("WebSocket upgrade failed: {}", e),
            )
                .into_response(),
        };
    }

    // 4. Standard HTTP reverse proxy (strictly 127.0.0.1, stripping main console cookies & Authorization)
    let method = req.method().clone();
    let req_headers = req.headers().clone();
    let upstream_path = build_upstream_path(&rest, orig_query.as_deref());
    let upstream_url = format!("http://127.0.0.1:{}{}", entry.port, upstream_path);

    let body_bytes = match axum::body::to_bytes(req.into_body(), 16 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("Request body too large or unreadable: {}", e),
            )
                .into_response()
        }
    };

    let reqwest_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::METHOD_NOT_ALLOWED, "Unsupported method").into_response(),
    };
    let mut upstream_req = state
        .port_previews
        .http
        .request(reqwest_method, &upstream_url);
    for (k, v) in &req_headers {
        if is_hop_by_hop(k.as_str()) {
            continue;
        }
        upstream_req = upstream_req.header(k.as_str(), v.as_bytes());
    }
    if !body_bytes.is_empty() {
        upstream_req = upstream_req.body(body_bytes);
    }

    let upstream_resp = match upstream_req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("Failed to reach local port {}: {}", entry.port, e),
            )
                .into_response()
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut resp_headers = HeaderMap::new();
    for (k, v) in upstream_resp.headers() {
        let name = k.as_str().to_ascii_lowercase();
        if is_hop_by_hop(&name) || name == "set-cookie" {
            continue;
        }
        // Rewrite root-relative Location redirects so local apps stay scoped under /p/{id}
        if name == "location" {
            if let Ok(loc) = v.to_str() {
                if loc.starts_with('/')
                    && !loc.starts_with("//")
                    && !loc.starts_with(&format!("/p/{}", id))
                {
                    let rewritten = format!("/p/{}{}", id, loc);
                    if let Ok(hv) = HeaderValue::from_str(&rewritten) {
                        resp_headers.append(header::LOCATION, hv);
                        continue;
                    }
                }
            }
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(k.as_str().as_bytes()),
            HeaderValue::from_bytes(v.as_bytes()),
        ) {
            resp_headers.append(hn, hv);
        }
    }

    resp_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );

    let mut response = Response::new(Body::from_stream(upstream_resp.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = resp_headers;
    response
}

fn build_upstream_path(rest: &str, query: Option<&str>) -> String {
    let clean = rest.trim_start_matches('/');
    match query {
        Some(q) if !q.is_empty() => format!("/{}?{}", clean, q),
        _ => format!("/{}", clean),
    }
}

/// Minimal pure-Rust RFC 6455 client-side WebSocket bridge to `127.0.0.1:<port>` (zero extra crates).
pub(crate) async fn proxy_websocket_to_local(mut client_ws: WebSocket, port: u16, path: String) {
    let mut tcp = match TcpStream::connect(("127.0.0.1", port)).await {
        Ok(s) => s,
        Err(_) => {
            let _ = client_ws.close().await;
            return;
        }
    };

    let mut key_bytes = [0u8; 16];
    rand::rng().fill(&mut key_bytes);
    let ws_key = B64.encode(key_bytes);
    let handshake = format!(
        "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
        path, port, ws_key
    );
    if tcp.write_all(handshake.as_bytes()).await.is_err() {
        let _ = client_ws.close().await;
        return;
    }

    // Read HTTP 101 response header
    let mut hdr_buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while hdr_buf.len() < 8192 {
        if tcp.read_exact(&mut byte).await.is_err() {
            let _ = client_ws.close().await;
            return;
        }
        hdr_buf.push(byte[0]);
        if hdr_buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let hdr_str = String::from_utf8_lossy(&hdr_buf);
    if !hdr_str.starts_with("HTTP/1.1 101") && !hdr_str.starts_with("HTTP/1.0 101") {
        let _ = client_ws.close().await;
        return;
    }

    let (mut tcp_r, mut tcp_w) = tcp.into_split();
    let (mut ws_tx, mut ws_rx) = client_ws.split();

    let c2s = tokio::spawn(async move {
        while let Some(Ok(msg)) = ws_rx.next().await {
            let (opcode, payload) = match msg {
                WsMessage::Text(t) => (0x1u8, t.as_bytes().to_vec()),
                WsMessage::Binary(b) => (0x2u8, b.to_vec()),
                WsMessage::Ping(p) => (0x9u8, p.to_vec()),
                WsMessage::Pong(p) => (0xAu8, p.to_vec()),
                WsMessage::Close(_) => {
                    let _ = write_masked_ws_frame(&mut tcp_w, 0x8, &[]).await;
                    break;
                }
            };
            if write_masked_ws_frame(&mut tcp_w, opcode, &payload)
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let s2c = tokio::spawn(async move {
        while let Ok((opcode, payload)) = read_ws_frame(&mut tcp_r).await {
            let send_res = match opcode {
                0x1 => {
                    ws_tx
                        .send(WsMessage::Text(
                            String::from_utf8_lossy(&payload).into_owned().into(),
                        ))
                        .await
                }
                0x2 => ws_tx.send(WsMessage::Binary(payload.into())).await,
                0x9 => ws_tx.send(WsMessage::Ping(payload.into())).await,
                0xA => ws_tx.send(WsMessage::Pong(payload.into())).await,
                0x8 => {
                    let _ = ws_tx.send(WsMessage::Close(None)).await;
                    break;
                }
                _ => continue,
            };
            if send_res.is_err() {
                break;
            }
        }
    });

    let mut c2s = c2s;
    let mut s2c = s2c;
    tokio::select! {
        _ = &mut c2s => { s2c.abort(); }
        _ = &mut s2c => { c2s.abort(); }
    }
}

async fn write_masked_ws_frame<W: AsyncWriteExt + Unpin>(
    w: &mut W,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0F)); // FIN=1
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8)); // MASK=1
    } else if len <= u16::MAX as usize {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    rand::rng().fill(&mut mask);
    header.extend_from_slice(&mask);
    w.write_all(&header).await?;

    let mut masked = payload.to_vec();
    for (i, b) in masked.iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
    w.write_all(&masked).await?;
    w.flush().await
}

async fn read_ws_frame<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    r.read_exact(&mut h).await?;
    let opcode = h[0] & 0x0F;
    let masked = (h[1] & 0x80) != 0;
    let mut len = (h[1] & 0x7F) as u64;
    if len == 126 {
        let mut ext = [0u8; 2];
        r.read_exact(&mut ext).await?;
        len = u16::from_be_bytes(ext) as u64;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        r.read_exact(&mut ext).await?;
        len = u64::from_be_bytes(ext);
    }
    if len > 16 * 1024 * 1024 {
        bail!("WebSocket frame exceeds 16 MiB limit");
    }
    let mut mask = [0u8; 4];
    if masked {
        r.read_exact(&mut mask).await?;
    }
    let mut payload = vec![0u8; len as usize];
    r.read_exact(&mut payload).await?;
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok((opcode, payload))
}

pub async fn build_preview_url(state: &AppState, entry: &PortPreviewEntry) -> String {
    let base = resolve_transfer_base_url(state).await;
    format!(
        "{}/p/{}/?token={}",
        base.trim_end_matches('/'),
        entry.id,
        entry.token
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::db::Database;
    use axum::routing::get;

    #[test]
    fn test_port_validation_blocks_self_and_sensitive_ports() {
        assert!(PortPreviewManager::validate_target_port(0, "127.0.0.1:8787").is_err());
        assert!(PortPreviewManager::validate_target_port(8787, "127.0.0.1:8787").is_err());
        assert!(PortPreviewManager::validate_target_port(22, "127.0.0.1:8787").is_err());
        assert!(PortPreviewManager::validate_target_port(3306, "127.0.0.1:8787").is_err());
        assert!(PortPreviewManager::validate_target_port(5173, "127.0.0.1:8787").is_ok());

        // WS path sanitization blocks CRLF & space injection
        assert!(sanitize_ws_path("/ws?foo=1").is_ok());
        assert!(sanitize_ws_path("/ws\r\nX-Injected: 1").is_err());
        assert!(sanitize_ws_path("/ws HTTP/1.1").is_err());
        assert_eq!(strip_token_from_query(Some("a=1&token=abc&b=2")), "a=1&b=2");
    }

    #[tokio::test]
    async fn test_port_preview_cookie_auth_proxy_and_cookie_isolation() {
        // Start a local echo server that returns whether it saw any Cookie header
        let upstream_app = Router::new().route(
            "/hello",
            get(|headers: HeaderMap| async move {
                let saw_cookie = headers.get(header::COOKIE).is_some();
                format!("ok:cookie={}", saw_cookie)
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(listener, upstream_app).await;
        });

        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let cfg = AppConfig::new_default("admin", "tok", dir.path());
        let db = Arc::new(Database::open(&dir.path().join("pv.db")).unwrap());
        let state = AppState::new(cfg_path, cfg, db);

        let entry = state
            .port_previews
            .expose(
                port,
                600,
                "demo".to_string(),
                "test".to_string(),
                &state.active_bind,
            )
            .unwrap();

        // 1. Unauthenticated request must return 401
        let unauth_req = Request::builder()
            .uri(format!("/p/{}/hello", entry.id))
            .header(header::HOST, "127.0.0.1:8787")
            .body(Body::empty())
            .unwrap();
        let unauth_resp = handle_preview_request(
            Arc::clone(&state),
            entry.id.clone(),
            "hello".to_string(),
            None,
            unauth_req,
        )
        .await;
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Query token request returns 302 with scoped HttpOnly cookie
        let tok_req = Request::builder()
            .uri(format!("/p/{}/?token={}", entry.id, entry.token))
            .header(header::HOST, "127.0.0.1:8787")
            .body(Body::empty())
            .unwrap();
        let tok_resp = handle_preview_request(
            Arc::clone(&state),
            entry.id.clone(),
            String::new(),
            Some(entry.token.clone()),
            tok_req,
        )
        .await;
        assert_eq!(tok_resp.status(), StatusCode::TEMPORARY_REDIRECT);
        let set_cookie = tok_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains(&format!("Path=/p/{}", entry.id)));

        // 3. Authenticated proxy request strips admin Cookie before forwarding to local port
        let auth_req = Request::builder()
            .uri(format!("/p/{}/hello", entry.id))
            .header(header::HOST, "127.0.0.1:8787")
            .header(
                header::COOKIE,
                format!(
                    "mcp_admin_session=SECRET; {}={}",
                    cookie_name(&entry.id),
                    entry.token
                ),
            )
            .body(Body::empty())
            .unwrap();
        let auth_resp = handle_preview_request(
            Arc::clone(&state),
            entry.id.clone(),
            "hello".to_string(),
            None,
            auth_req,
        )
        .await;
        assert_eq!(auth_resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(auth_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(std::str::from_utf8(&body).unwrap(), "ok:cookie=false");

        // 4. Revoke invalidates immediately
        assert!(state.port_previews.revoke(&entry.id).is_some());
        assert!(state
            .port_previews
            .verify_access(&entry.id, &entry.token)
            .is_none());
    }
}
