use crate::config::SecurityMode;
use crate::crypto::{ct_eq, derive_transfer_signing_key, hmac_sha256_hex};
use crate::security::{
    check_allowed_host_for_request, check_kill_switch, extract_client_ip,
    extract_request_route_info, resolve_workspace_path,
};
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncWriteExt;

const MAX_TICKETS: usize = 2048;
const MAX_SNAPSHOT_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB SQLite snapshot cap for binary overwrites

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferMode {
    Download,
    Upload,
}

impl TransferMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            TransferMode::Download => "download",
            TransferMode::Upload => "upload",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransferTicket {
    pub nonce: String,
    pub mode: TransferMode,
    pub workspace: String,
    pub rel_path: String,
    pub token_name: String,
    pub exp: i64,
    pub max_uses: u32,
    pub used_count: u32,
    pub max_bytes: u64,
    pub expected_sha256: Option<String>,
    pub allowed_extensions: Vec<String>,
    pub overwrite: bool,
}

#[derive(Debug, Clone)]
pub struct IssueTicketParams {
    pub mode: TransferMode,
    pub workspace: String,
    pub rel_path: String,
    pub token_name: String,
    pub ttl_secs: u64,
    pub max_uses: u32,
    pub max_bytes: u64,
    pub expected_sha256: Option<String>,
    pub allowed_extensions: Vec<String>,
    pub overwrite: bool,
}

pub struct TransferManager {
    signing_key: [u8; 32],
    tickets: Mutex<HashMap<String, TransferTicket>>,
}

impl TransferManager {
    pub fn new(config_path: &Path) -> Self {
        let signing_key = derive_transfer_signing_key(config_path);
        Self {
            signing_key,
            tickets: Mutex::new(HashMap::new()),
        }
    }

    fn canonical_payload(
        mode: TransferMode,
        workspace: &str,
        rel_path: &str,
        exp: i64,
        nonce: &str,
    ) -> String {
        format!(
            "v1|{}|{}|{}|{}|{}",
            mode.as_str(),
            workspace,
            rel_path,
            exp,
            nonce
        )
    }

    pub fn compute_signature(
        &self,
        mode: TransferMode,
        workspace: &str,
        rel_path: &str,
        exp: i64,
        nonce: &str,
    ) -> String {
        let payload = Self::canonical_payload(mode, workspace, rel_path, exp, nonce);
        hmac_sha256_hex(&self.signing_key, payload.as_bytes())
    }

    /// Issue a signed short-lived transfer ticket bound to workspace + normalized path + mode + exp + nonce.
    pub fn issue_ticket(&self, params: IssueTicketParams) -> (TransferTicket, String) {
        let now = Utc::now().timestamp();
        let ttl = params.ttl_secs.clamp(30, 900) as i64;
        let exp = now + ttl;
        let nonce = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let max_uses = params.max_uses.clamp(1, 10);
        let allowed_extensions = params
            .allowed_extensions
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let expected_sha256 = params
            .expected_sha256
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let ticket = TransferTicket {
            nonce: nonce.clone(),
            mode: params.mode,
            workspace: params.workspace,
            rel_path: params.rel_path,
            token_name: params.token_name,
            exp,
            max_uses,
            used_count: 0,
            max_bytes: params.max_bytes,
            expected_sha256,
            allowed_extensions,
            overwrite: params.overwrite,
        };
        let sig = self.compute_signature(
            ticket.mode,
            &ticket.workspace,
            &ticket.rel_path,
            ticket.exp,
            &ticket.nonce,
        );

        let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        // Prune expired tickets older than 60s grace
        map.retain(|_, t| t.exp + 60 >= now);
        if map.len() >= MAX_TICKETS {
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, t)| t.exp)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(nonce, ticket.clone());
        (ticket, sig)
    }

    /// Verify HMAC signature, expiration, mode, and single/limited-use nonce consumption atomically.
    pub fn verify_and_consume(
        &self,
        expected_mode: TransferMode,
        nonce: &str,
        exp: i64,
        sig: &str,
    ) -> std::result::Result<TransferTicket, (StatusCode, String)> {
        let now = Utc::now().timestamp();
        let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ticket) = map.get_mut(nonce) else {
            return Err((
                StatusCode::FORBIDDEN,
                "TRANSFER_INVALID: unknown or expired transfer nonce".to_string(),
            ));
        };

        // Always verify signature first via constant-time comparison
        let expected_sig = self.compute_signature(
            expected_mode,
            &ticket.workspace,
            &ticket.rel_path,
            exp,
            nonce,
        );
        if !ct_eq(expected_sig.as_bytes(), sig.trim().as_bytes()) {
            return Err((
                StatusCode::FORBIDDEN,
                "TRANSFER_INVALID_SIGNATURE: HMAC signature mismatch".to_string(),
            ));
        }
        if ticket.mode != expected_mode || ticket.exp != exp {
            return Err((
                StatusCode::FORBIDDEN,
                "TRANSFER_INVALID_CLAIMS: mode or expiration mismatch".to_string(),
            ));
        }
        if now > ticket.exp {
            return Err((
                StatusCode::FORBIDDEN,
                "TRANSFER_EXPIRED: presigned transfer URL has expired".to_string(),
            ));
        }
        if ticket.used_count >= ticket.max_uses {
            return Err((
                StatusCode::GONE,
                "TRANSFER_CONSUMED: presigned transfer URL has already been used".to_string(),
            ));
        }

        ticket.used_count += 1;
        Ok(ticket.clone())
    }
}

/// Resolve the public base URL used to build presigned download/upload links.
pub async fn resolve_transfer_base_url(state: &AppState) -> String {
    let explicit = state
        .config
        .read()
        .await
        .transfer
        .public_base_url
        .trim()
        .trim_end_matches('/')
        .to_string();
    if !explicit.is_empty() {
        return explicit;
    }
    if let Ok(g) = state.last_public_origin.lock() {
        if let Some(ref origin) = *g {
            let trimmed = origin.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let (_, Some(pub_url), _) = state.tunnel.try_cached_tray_info() {
        let trimmed = pub_url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let bind = state.active_bind.trim();
    if let Some(rest) = bind.strip_prefix("0.0.0.0:") {
        format!("http://127.0.0.1:{}", rest)
    } else if let Some(rest) = bind.strip_prefix("[::]:") {
        format!("http://[::1]:{}", rest)
    } else {
        format!("http://{}", bind)
    }
}

#[derive(Deserialize)]
struct TransferQuery {
    nonce: String,
    exp: i64,
    sig: String,
}

pub fn transfer_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/transfer/download", get(transfer_download_handler))
        .route(
            "/api/transfer/upload",
            put(transfer_upload_handler)
                .post(transfer_upload_handler)
                .layer(DefaultBodyLimit::disable()),
        )
        .with_state(state)
}

async fn transfer_download_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<TransferQuery>,
) -> impl IntoResponse {
    let started = std::time::Instant::now();
    let peer_ip = addr.ip().to_string();
    let client_ip = extract_client_ip(&headers, &peer_ip);
    let route_info = extract_request_route_info(&headers, &peer_ip);

    {
        let cfg = state.config.read().await;
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if let Err(e) = check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            &headers,
            &peer_ip,
        ) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        if !cfg.security.ip_whitelist.is_empty()
            && !cfg.security.ip_whitelist.iter().any(|ip| ip == &client_ip)
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("IP_NOT_ALLOWED: client IP '{}' is not in global whitelist", client_ip)
                })),
            )
                .into_response();
        }
        if !cfg.transfer.enabled {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "TRANSFER_DISABLED: presigned transfer URLs are disabled" })),
            )
                .into_response();
        }
        if let Err(e) = check_kill_switch(&cfg) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    }

    let ticket =
        match state
            .transfer
            .verify_and_consume(TransferMode::Download, &q.nonce, q.exp, &q.sig)
        {
            Ok(t) => t,
            Err((code, msg)) => return (code, Json(json!({ "error": msg }))).into_response(),
        };

    let resolved = {
        let cfg = state.config.read().await;
        match resolve_workspace_path(&cfg, &ticket.workspace, &ticket.rel_path, false) {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    };

    let file = match tokio::fs::File::open(&resolved.abs_path).await {
        Ok(f) => f,
        Err(e) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("failed to open '{}': {}", resolved.rel_path, e) })),
            )
                .into_response();
        }
    };
    let file_len = match file.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("'{}' is not a regular file", resolved.rel_path) })),
            )
                .into_response();
        }
    };

    let mime = mime_guess::from_path(&resolved.abs_path)
        .first_or_octet_stream()
        .to_string();
    let fname = resolved
        .abs_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download.bin")
        .replace(['"', '\r', '\n', '\\'], "_");

    let dur = started.elapsed().as_millis() as i64;
    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            &ticket.token_name,
            &client_ip,
            &resolved.workspace_name,
            &route_info.request_host,
            &route_info.forward_via,
            "transfer_download",
            &format!("path={} bytes={}", resolved.rel_path, file_len),
            dur,
            "ok",
            None,
        )
        .await
    {
        state.emit_audit(rec);
    }

    // Stream file in 64 KiB chunks so large downloads never buffer the whole file in RAM
    let stream = futures_util::stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match tokio::io::AsyncReadExt::read(&mut f, &mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((
                    Ok::<axum::body::Bytes, std::io::Error>(axum::body::Bytes::from(buf)),
                    f,
                ))
            }
            Err(e) => Some((Err(e), f)),
        }
    });

    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&mime) {
        resp_headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&file_len.to_string()) {
        resp_headers.insert(axum::http::header::CONTENT_LENGTH, v);
    }
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", fname)) {
        resp_headers.insert(axum::http::header::CONTENT_DISPOSITION, v);
    }
    resp_headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp_headers.insert(
        axum::http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );

    (StatusCode::OK, resp_headers, Body::from_stream(stream)).into_response()
}

async fn transfer_upload_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<TransferQuery>,
    body: Body,
) -> impl IntoResponse {
    let started = std::time::Instant::now();
    let peer_ip = addr.ip().to_string();
    let client_ip = extract_client_ip(&headers, &peer_ip);
    let route_info = extract_request_route_info(&headers, &peer_ip);

    {
        let cfg = state.config.read().await;
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if let Err(e) = check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            &headers,
            &peer_ip,
        ) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        if !cfg.security.ip_whitelist.is_empty()
            && !cfg.security.ip_whitelist.iter().any(|ip| ip == &client_ip)
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("IP_NOT_ALLOWED: client IP '{}' is not in global whitelist", client_ip)
                })),
            )
                .into_response();
        }
        if !cfg.transfer.enabled {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "TRANSFER_DISABLED: presigned transfer URLs are disabled" })),
            )
                .into_response();
        }
        if let Err(e) = check_kill_switch(&cfg) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        if cfg.security.mode == SecurityMode::Readonly {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "READONLY_MODE: uploads are blocked in global readonly mode" })),
            )
                .into_response();
        }
    }

    let ticket =
        match state
            .transfer
            .verify_and_consume(TransferMode::Upload, &q.nonce, q.exp, &q.sig)
        {
            Ok(t) => t,
            Err((code, msg)) => return (code, Json(json!({ "error": msg }))).into_response(),
        };

    let resolved = {
        let cfg = state.config.read().await;
        match resolve_workspace_path(&cfg, &ticket.workspace, &ticket.rel_path, true) {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        }
    };

    // Enforce optional allowed_extensions
    if !ticket.allowed_extensions.is_empty() {
        let ext = resolved
            .abs_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !ticket
            .allowed_extensions
            .iter()
            .any(|allowed| allowed == &ext)
        {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": format!(
                        "EXTENSION_NOT_ALLOWED: '.{}' is not in allowed_extensions {:?}",
                        ext, ticket.allowed_extensions
                    )
                })),
            )
                .into_response();
        }
    }

    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    let existed = resolved.abs_path.exists();
    if existed && !ticket.overwrite {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!("FILE_EXISTS: '{}' already exists and overwrite=false", resolved.rel_path)
            })),
        )
            .into_response();
    }

    let Some(parent) = resolved.abs_path.parent() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "INVALID_PATH: target path has no parent directory" })),
        )
            .into_response();
    };
    if let Err(e) = tokio::fs::create_dir_all(parent).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("failed to create parent directory: {}", e) })),
        )
            .into_response();
    }

    let tmp_path = parent.join(format!(
        ".mcpbox-upload-{}-{}.tmp",
        ticket.nonce,
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let mut tmp_file = match tokio::fs::File::create(&tmp_path).await {
        Ok(f) => f,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("failed to create temp file: {}", e) })),
            )
                .into_response();
        }
    };

    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    let mut total_bytes: u64 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(tmp_file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("stream read error: {}", e) })),
                )
                    .into_response();
            }
        };
        total_bytes = total_bytes.saturating_add(chunk.len() as u64);
        if total_bytes > ticket.max_bytes {
            drop(tmp_file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({
                    "error": format!(
                        "UPLOAD_TOO_LARGE: payload exceeded max_bytes limit ({} bytes)",
                        ticket.max_bytes
                    )
                })),
            )
                .into_response();
        }
        hasher.update(&chunk);
        if let Err(e) = tmp_file.write_all(&chunk).await {
            drop(tmp_file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("disk write error: {}", e) })),
            )
                .into_response();
        }
    }

    if let Err(e) = tmp_file.flush().await {
        drop(tmp_file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("disk flush error: {}", e) })),
        )
            .into_response();
    }
    drop(tmp_file);

    let actual_sha256 = hex::encode(hasher.finalize());
    if let Some(ref expected) = ticket.expected_sha256 {
        if !ct_eq(actual_sha256.as_bytes(), expected.as_bytes()) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": format!(
                        "SHA256_MISMATCH: expected '{}', got '{}'",
                        expected, actual_sha256
                    )
                })),
            )
                .into_response();
        }
    }

    // Optional rollback snapshot if overwriting an existing small file (<= 2 MiB)
    let mut snapshot_id: Option<i64> = None;
    if existed {
        if let Ok(meta) = tokio::fs::metadata(&resolved.abs_path).await {
            if meta.len() <= MAX_SNAPSHOT_BYTES {
                if let Ok(orig) = tokio::fs::read(&resolved.abs_path).await {
                    let batch_id = uuid::Uuid::new_v4().to_string();
                    if let Ok(sid) = state
                        .db
                        .insert_snapshot_with_task_async(
                            &batch_id,
                            &ticket.token_name,
                            &resolved.workspace_name,
                            &resolved.rel_path,
                            &resolved.abs_path.to_string_lossy(),
                            "transfer_upload",
                            true,
                            Some(&orig),
                            "",
                        )
                        .await
                    {
                        snapshot_id = Some(sid);
                    }
                }
            }
        }
    }

    if let Err(e) = atomic_replace_file(&tmp_path, &resolved.abs_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("failed to finalize upload: {}", e) })),
        )
            .into_response();
    }

    let dur = started.elapsed().as_millis() as i64;
    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            &ticket.token_name,
            &client_ip,
            &resolved.workspace_name,
            &route_info.request_host,
            &route_info.forward_via,
            "transfer_upload",
            &format!(
                "path={} bytes={} sha256={}",
                resolved.rel_path,
                total_bytes,
                &actual_sha256[..12]
            ),
            dur,
            "ok",
            None,
        )
        .await
    {
        state.emit_audit(rec);
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "workspace": resolved.workspace_name,
            "path": resolved.rel_path,
            "size_bytes": total_bytes,
            "sha256": actual_sha256,
            "existed": existed,
            "snapshot_id": snapshot_id,
        })),
    )
        .into_response()
}

/// Atomically replace `dst` with `src` (rejects replacing a directory; handles Windows `rename` when target already exists).
pub async fn atomic_replace_file(src: &Path, dst: &Path) -> Result<()> {
    if let Ok(meta) = tokio::fs::symlink_metadata(dst).await {
        if meta.is_dir() {
            bail!(
                "INVALID_PATH: cannot overwrite directory '{}' with a file",
                dst.display()
            );
        }
        if meta.file_type().is_symlink() {
            bail!(
                "PATH_ESCAPE: refusing to overwrite symbolic link '{}'",
                dst.display()
            );
        }
    }
    match tokio::fs::rename(src, dst).await {
        Ok(()) => Ok(()),
        Err(_) => {
            #[cfg(target_os = "windows")]
            {
                if dst.exists() {
                    let _ = tokio::fs::remove_file(dst).await;
                    if tokio::fs::rename(src, dst).await.is_ok() {
                        return Ok(());
                    }
                }
            }
            tokio::fs::copy(src, dst).await?;
            let _ = tokio::fs::remove_file(src).await;
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Zero-dependency Image Metadata Inspection (PNG, JPEG, WebP, GIF)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ImageMetadata {
    pub format: String,
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub color_mode: String,
    pub size_bytes: usize,
    pub sha256: String,
}

pub fn inspect_image_metadata(bytes: &[u8], mime: &str) -> ImageMetadata {
    let sha256 = hex::encode(Sha256::digest(bytes));
    let size_bytes = bytes.len();

    // 1. PNG: 8-byte signature + IHDR chunk (width @ 16..20, height @ 20..24, bit_depth @ 24, color_type @ 25)
    if bytes.len() >= 26 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        let color_mode = match bytes[25] {
            0 => "Grayscale",
            2 => "RGB",
            3 => "Indexed",
            4 => "Grayscale+Alpha",
            6 => "RGBA",
            _ => "Unknown",
        };
        return ImageMetadata {
            format: "PNG".to_string(),
            mime: "image/png".to_string(),
            width: Some(width),
            height: Some(height),
            color_mode: color_mode.to_string(),
            size_bytes,
            sha256,
        };
    }

    // 2. GIF: "GIF87a" / "GIF89a", width @ 6..8 LE, height @ 8..10 LE
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return ImageMetadata {
            format: "GIF".to_string(),
            mime: "image/gif".to_string(),
            width: Some(width),
            height: Some(height),
            color_mode: "Indexed".to_string(),
            size_bytes,
            sha256,
        };
    }

    // 3. WebP: RIFF....WEBP + VP8 / VP8L / VP8X
    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let chunk_tag = &bytes[12..16];
        let (w, h, mode) = if chunk_tag == b"VP8X" && bytes.len() >= 30 {
            let flags = bytes[20];
            let has_alpha = (flags & 0x10) != 0;
            let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            (Some(w), Some(h), if has_alpha { "RGBA" } else { "RGB" })
        } else if chunk_tag == b"VP8L" && bytes.len() >= 25 && bytes[20] == 0x2F {
            let b0 = bytes[21] as u32;
            let b1 = bytes[22] as u32;
            let b2 = bytes[23] as u32;
            let b3 = bytes[24] as u32;
            let w = 1 + (b0 | ((b1 & 0x3F) << 8));
            let h = 1 + (((b1 & 0xC0) >> 6) | (b2 << 2) | ((b3 & 0x0F) << 10));
            let has_alpha = (b3 & 0x10) != 0;
            (Some(w), Some(h), if has_alpha { "RGBA" } else { "RGB" })
        } else if chunk_tag == b"VP8 " && bytes.len() >= 30 && bytes[23..26] == [0x9D, 0x01, 0x2A] {
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            (Some(w), Some(h), "RGB")
        } else {
            (None, None, "Unknown")
        };
        return ImageMetadata {
            format: "WEBP".to_string(),
            mime: "image/webp".to_string(),
            width: w,
            height: h,
            color_mode: mode.to_string(),
            size_bytes,
            sha256,
        };
    }

    // 4. JPEG: scan markers for SOF0..SOF3 (0xC0..=0xC3) or SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 4 <= bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            // Standalone markers without length
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            );
            if is_sof && seg_len >= 8 {
                let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let comps = bytes[i + 7];
                let color_mode = match comps {
                    1 => "Grayscale",
                    3 => "RGB",
                    4 => "CMYK",
                    _ => "Unknown",
                };
                return ImageMetadata {
                    format: "JPEG".to_string(),
                    mime: "image/jpeg".to_string(),
                    width: Some(width),
                    height: Some(height),
                    color_mode: color_mode.to_string(),
                    size_bytes,
                    sha256,
                };
            }
            i += seg_len;
        }
        return ImageMetadata {
            format: "JPEG".to_string(),
            mime: "image/jpeg".to_string(),
            width: None,
            height: None,
            color_mode: "Unknown".to_string(),
            size_bytes,
            sha256,
        };
    }

    let fmt = mime
        .strip_prefix("image/")
        .unwrap_or("UNKNOWN")
        .to_ascii_uppercase();
    ImageMetadata {
        format: fmt,
        mime: mime.to_string(),
        width: None,
        height: None,
        color_mode: "Unknown".to_string(),
        size_bytes,
        sha256,
    }
}

// ---------------------------------------------------------------------------
// Safe ZIP Extraction (Zip Slip, Symlink, File Count & Zip Bomb Defense)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ZipExtractEntry {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZipExtractSummary {
    pub file_count: usize,
    pub total_bytes: u64,
    pub files: Vec<ZipExtractEntry>,
}

/// Safely extract a `.zip` archive into `dest_dir` inside `workspace_root` with strict Zip Slip,
/// symlink, file-count, and decompression-bomb limits.
#[allow(dead_code)]
pub fn extract_zip_safely(
    zip_path: &Path,
    dest_dir: &Path,
    workspace_root: &Path,
    overwrite: bool,
    max_files: usize,
    max_total_bytes: u64,
) -> Result<ZipExtractSummary> {
    extract_zip_safely_with_sandbox(
        zip_path,
        dest_dir,
        workspace_root,
        &crate::sandbox::SandboxConfig::default(),
        overwrite,
        max_files,
        max_total_bytes,
    )
}

/// Safely extract a `.zip` archive with an explicit `SandboxConfig` for protected write paths.
pub fn extract_zip_safely_with_sandbox(
    zip_path: &Path,
    dest_dir: &Path,
    workspace_root: &Path,
    sandbox_cfg: &crate::sandbox::SandboxConfig,
    overwrite: bool,
    max_files: usize,
    max_total_bytes: u64,
) -> Result<ZipExtractSummary> {
    let file = std::fs::File::open(zip_path)
        .with_context(|| format!("failed to open zip archive '{}'", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("invalid zip archive '{}'", zip_path.display()))?;

    let max_entries = max_files.saturating_mul(2).max(256);
    if archive.len() > max_entries {
        bail!(
            "ZIP_LIMIT_EXCEEDED: archive contains {} entries (max {})",
            archive.len(),
            max_entries
        );
    }

    let canon_root = dunce::canonicalize(workspace_root)?;
    std::fs::create_dir_all(dest_dir)?;
    let canon_dest = dunce::canonicalize(dest_dir)?;
    if !canon_dest.starts_with(&canon_root) {
        bail!("ZIP_SLIP_BLOCKED: destination directory escapes workspace root");
    }

    let mut extracted_files = Vec::new();
    let mut total_bytes: u64 = 0;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let raw_name = entry.name().to_string();

        // 1. Reject raw traversal, absolute paths, drive prefixes, NTFS ADS (`:`), or NUL bytes
        let has_forbidden_colon = if cfg!(windows) {
            raw_name.contains(':')
        } else {
            raw_name.len() >= 2 && raw_name.as_bytes()[1] == b':'
        };
        if raw_name.contains('\0')
            || raw_name.starts_with('/')
            || raw_name.starts_with('\\')
            || has_forbidden_colon
        {
            bail!("ZIP_SLIP_BLOCKED: unsafe archive entry path '{}'", raw_name);
        }

        // 2. Reject symbolic links (both zip crate helper and raw Unix mode S_IFLNK = 0o120000)
        if entry.is_symlink()
            || entry
                .unix_mode()
                .map(|m| (m & 0o170000) == 0o120000)
                .unwrap_or(false)
        {
            bail!(
                "ZIP_SYMLINK_BLOCKED: symbolic link entry '{}' is forbidden",
                raw_name
            );
        }

        // 3. Validate enclosed_name & every path component
        let rel_path = entry
            .enclosed_name()
            .ok_or_else(|| {
                anyhow!(
                    "ZIP_SLIP_BLOCKED: archive entry '{}' escapes root",
                    raw_name
                )
            })?
            .to_path_buf();

        let mut clean_rel = PathBuf::new();
        for comp in rel_path.components() {
            match comp {
                Component::Normal(seg) => {
                    #[cfg(windows)]
                    if let Some(s) = seg.to_str() {
                        if s.ends_with('.') || s.ends_with(' ') {
                            bail!(
                                "ZIP_SLIP_BLOCKED: trailing dot or space in archive entry '{}' is forbidden on Windows",
                                raw_name
                            );
                        }
                    }
                    clean_rel.push(seg);
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    bail!(
                        "ZIP_SLIP_BLOCKED: disallowed path component in '{}'",
                        raw_name
                    );
                }
            }
        }
        if clean_rel.as_os_str().is_empty() {
            continue;
        }

        let target_path = canon_dest.join(&clean_rel);

        // Enforce server runtime/secret file block, .mcpignore, and protected write paths (e.g. .git/hooks)
        if crate::security::is_server_secret_path(&target_path) {
            bail!(
                "ZIP_PATH_FORBIDDEN: archive entry '{}' targets a protected mcp-server-box runtime/credential file",
                raw_name
            );
        }
        if crate::security::is_mcpignored(&canon_root, &target_path, entry.is_dir()) {
            bail!(
                "ZIP_PATH_IGNORED: archive entry '{}' is excluded by .mcpignore",
                raw_name
            );
        }
        let rel_from_root = target_path
            .strip_prefix(&canon_root)
            .unwrap_or(&clean_rel)
            .to_string_lossy()
            .replace('\\', "/");
        crate::sandbox::check_protected_write_path(sandbox_cfg, &rel_from_root)
            .map_err(|e| anyhow!("ZIP_PROTECTED_PATH: {}", e))?;

        // Verify no existing ancestor between canon_dest and target_path is a symlink
        let mut check_cur = canon_dest.clone();
        for comp in clean_rel.components() {
            check_cur.push(comp);
            if let Ok(meta) = std::fs::symlink_metadata(&check_cur) {
                if meta.file_type().is_symlink() {
                    bail!(
                        "ZIP_SYMLINK_BLOCKED: existing symlink at '{}' cannot be traversed",
                        check_cur.display()
                    );
                }
            }
        }

        if entry.is_dir() {
            std::fs::create_dir_all(&target_path)?;
            continue;
        }

        if extracted_files.len() >= max_files {
            bail!(
                "ZIP_LIMIT_EXCEEDED: archive exceeds max_files limit ({})",
                max_files
            );
        }

        if target_path.exists() && !overwrite {
            bail!(
                "FILE_EXISTS: '{}' already exists (pass overwrite=true to replace)",
                clean_rel.to_string_lossy().replace('\\', "/")
            );
        }

        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent)?;
            let canon_parent = dunce::canonicalize(parent)?;
            if !canon_parent.starts_with(&canon_dest) || !canon_parent.starts_with(&canon_root) {
                bail!(
                    "ZIP_SLIP_BLOCKED: parent directory of '{}' escapes destination",
                    raw_name
                );
            }
        }

        let mut out_file = std::fs::File::create(&target_path)?;
        let mut entry_bytes: u64 = 0;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            entry_bytes = entry_bytes.saturating_add(n as u64);
            total_bytes = total_bytes.saturating_add(n as u64);
            if total_bytes > max_total_bytes {
                drop(out_file);
                let _ = std::fs::remove_file(&target_path);
                bail!(
                    "ZIP_BOMB_BLOCKED: decompressed size exceeded limit ({} bytes)",
                    max_total_bytes
                );
            }
            std::io::Write::write_all(&mut out_file, &buf[..n])?;
        }

        extracted_files.push(ZipExtractEntry {
            path: clean_rel.to_string_lossy().replace('\\', "/"),
            bytes: entry_bytes,
        });
    }

    Ok(ZipExtractSummary {
        file_count: extracted_files.len(),
        total_bytes,
        files: extracted_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn presigned_ticket_verifies_and_rejects_tamper_expiry_and_replay() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mgr = TransferManager::new(&cfg_path);

        let (ticket, sig) = mgr.issue_ticket(IssueTicketParams {
            mode: TransferMode::Download,
            workspace: "default".to_string(),
            rel_path: "assets/logo.png".to_string(),
            token_name: "tok1".to_string(),
            ttl_secs: 120,
            max_uses: 1,
            max_bytes: 1024,
            expected_sha256: None,
            allowed_extensions: vec![],
            overwrite: false,
        });

        // 1. Tampered signature rejected
        let bad_first = if sig.starts_with('0') { '1' } else { '0' };
        let bad_sig = format!("{}{}", bad_first, &sig[1..]);
        assert!(mgr
            .verify_and_consume(TransferMode::Download, &ticket.nonce, ticket.exp, &bad_sig)
            .is_err());

        // 2. Wrong mode rejected
        assert!(mgr
            .verify_and_consume(TransferMode::Upload, &ticket.nonce, ticket.exp, &sig)
            .is_err());

        // 3. Valid single-use succeeds once, then replay fails with GONE
        assert!(mgr
            .verify_and_consume(TransferMode::Download, &ticket.nonce, ticket.exp, &sig)
            .is_ok());
        let replay =
            mgr.verify_and_consume(TransferMode::Download, &ticket.nonce, ticket.exp, &sig);
        assert_eq!(replay.unwrap_err().0, StatusCode::GONE);

        // 4. Expired ticket rejected
        let (mut exp_ticket, _) = mgr.issue_ticket(IssueTicketParams {
            mode: TransferMode::Upload,
            workspace: "default".to_string(),
            rel_path: "out.png".to_string(),
            token_name: "tok1".to_string(),
            ttl_secs: 60,
            max_uses: 1,
            max_bytes: 1024,
            expected_sha256: None,
            allowed_extensions: vec!["png".to_string()],
            overwrite: true,
        });
        exp_ticket.exp = Utc::now().timestamp() - 10;
        let exp_sig = mgr.compute_signature(
            exp_ticket.mode,
            &exp_ticket.workspace,
            &exp_ticket.rel_path,
            exp_ticket.exp,
            &exp_ticket.nonce,
        );
        mgr.tickets
            .lock()
            .unwrap()
            .insert(exp_ticket.nonce.clone(), exp_ticket.clone());
        let res = mgr.verify_and_consume(
            TransferMode::Upload,
            &exp_ticket.nonce,
            exp_ticket.exp,
            &exp_sig,
        );
        assert!(res.unwrap_err().1.contains("TRANSFER_EXPIRED"));
    }

    #[test]
    fn image_metadata_parses_png_dimensions_color_mode_and_sha256() {
        // Minimal valid 2x3 RGBA PNG header (signature + IHDR)
        let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&2u32.to_be_bytes()); // width
        png.extend_from_slice(&3u32.to_be_bytes()); // height
        png.push(8); // bit depth
        png.push(6); // color type RGBA
        png.extend_from_slice(&[0, 0, 0]);

        let meta = inspect_image_metadata(&png, "image/png");
        assert_eq!(meta.format, "PNG");
        assert_eq!(meta.width, Some(2));
        assert_eq!(meta.height, Some(3));
        assert_eq!(meta.color_mode, "RGBA");
        assert_eq!(meta.size_bytes, png.len());
        assert_eq!(meta.sha256.len(), 64);
    }

    #[test]
    fn extract_zip_safely_blocks_zip_slip_symlinks_and_bombs() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path();
        let dest = ws.join("out");

        // 1. Zip Slip attack (`../escape.txt`)
        let slip_zip = ws.join("slip.zip");
        {
            let f = std::fs::File::create(&slip_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let err = extract_zip_safely(&slip_zip, &dest, ws, true, 100, 1024 * 1024).unwrap_err();
        assert!(err.to_string().contains("ZIP_SLIP_BLOCKED"));

        // 2. Symlink entry blocked
        let sym_zip = ws.join("sym.zip");
        {
            let f = std::fs::File::create(&sym_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.add_symlink("link.txt", "target.txt", opts).unwrap();
            zw.finish().unwrap();
        }
        let err = extract_zip_safely(&sym_zip, &dest, ws, true, 100, 1024 * 1024).unwrap_err();
        assert!(err.to_string().contains("ZIP_SYMLINK_BLOCKED"));

        // 3. Valid extraction & total byte bomb cap
        let ok_zip = ws.join("ok.zip");
        {
            let f = std::fs::File::create(&ok_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("sub/hello.txt", opts).unwrap();
            zw.write_all(b"hello world 1234567890").unwrap();
            zw.finish().unwrap();
        }
        // Exceeding max_total_bytes triggers ZIP_BOMB_BLOCKED
        let bomb_err = extract_zip_safely(&ok_zip, &dest, ws, true, 100, 10).unwrap_err();
        assert!(bomb_err.to_string().contains("ZIP_BOMB_BLOCKED"));

        // Sufficient budget extracts cleanly
        let summary = extract_zip_safely(&ok_zip, &dest, ws, true, 100, 1024).unwrap();
        assert_eq!(summary.file_count, 1);
        assert_eq!(summary.files[0].path, "sub/hello.txt");
        assert_eq!(
            std::fs::read_to_string(dest.join("sub/hello.txt")).unwrap(),
            "hello world 1234567890"
        );
    }

    #[test]
    fn extract_zip_safely_blocks_server_secrets_git_hooks_and_mcpignore() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path();
        std::fs::write(ws.join(".mcpignore"), "secrets.env\n").unwrap();

        let make_zip = |name: &str, entry_name: &str| {
            let zp = ws.join(name);
            let f = std::fs::File::create(&zp).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file(entry_name, opts).unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
            zp
        };

        let key_zip = make_zip("key.zip", ".master.key");
        assert!(extract_zip_safely(&key_zip, ws, ws, true, 100, 1024)
            .unwrap_err()
            .to_string()
            .contains("ZIP_PATH_FORBIDDEN"));

        let hook_zip = make_zip("hook.zip", ".git/hooks/pre-commit");
        assert!(extract_zip_safely(&hook_zip, ws, ws, true, 100, 1024)
            .unwrap_err()
            .to_string()
            .contains("ZIP_PROTECTED_PATH"));

        let ign_zip = make_zip("ign.zip", "secrets.env");
        assert!(extract_zip_safely(&ign_zip, ws, ws, true, 100, 1024)
            .unwrap_err()
            .to_string()
            .contains("ZIP_PATH_IGNORED"));
    }
}
