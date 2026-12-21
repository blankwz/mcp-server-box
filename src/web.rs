use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine;
use rust_embed::Embed;

use crate::state::AppState;

pub const MAX_MCP_ICON_URL_BYTES: usize = 262_144; // 256 KiB
const MAX_MCP_ICON_DECODED_BYTES: usize = 196_608; // 192 KiB

const ALLOWED_IMAGE_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/webp",
    "image/svg+xml",
    "image/x-icon",
    "image/vnd.microsoft.icon",
];

const DEFAULT_MCP_ICON_PNG: &[u8] = include_bytes!("../assets/mcp-icon-192.png");

const DEFAULT_MCP_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64"><defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#4F46E5"/><stop offset="100%" stop-color="#2563EB"/></linearGradient></defs><rect width="64" height="64" rx="16" fill="url(#bg)"/><path d="M32 14L48 23V41L32 50L16 41V23L32 14Z" fill="none" stroke="#FFFFFF" stroke-width="3.2" stroke-linejoin="round"/><path d="M32 14V32M32 32L48 23M32 32L16 23M32 32V50" stroke="#FFFFFF" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" opacity="0.9"/></svg>"##;

#[derive(Embed)]
#[folder = "web/dist"]
struct WebAssets;

/// Wrap raw PNG bytes into a standard 1-image ICO container (PNG-in-ICO, 22-byte header).
pub fn wrap_png_as_ico(png_bytes: &[u8]) -> Vec<u8> {
    let mut ico = Vec::with_capacity(22 + png_bytes.len());
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: 1 = ICO
    ico.extend_from_slice(&1u16.to_le_bytes()); // count: 1
    ico.push(0); // width (0 = 256 / PNG-in-ICO convention)
    ico.push(0); // height
    ico.push(0); // color count
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes()); // image byte size
    ico.extend_from_slice(&22u32.to_le_bytes()); // image offset
    ico.extend_from_slice(png_bytes);
    ico
}

pub fn decode_data_uri_icon(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, b64) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?.trim().to_ascii_lowercase();
    if !ALLOWED_IMAGE_MIMES.contains(&mime.as_str()) {
        return None;
    }
    let normalized_mime = if mime == "image/jpg" {
        "image/jpeg".to_string()
    } else {
        mime
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_MCP_ICON_DECODED_BYTES {
        return None;
    }
    Some((normalized_mime, bytes))
}

pub fn icon_ext_for_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        _ => "png",
    }
}

pub fn validate_mcp_icon_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_MCP_ICON_URL_BYTES {
        return Err(format!(
            "图标数据过大（上限 {} KB），请压缩或选择更小的图片",
            MAX_MCP_ICON_URL_BYTES / 1024
        ));
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("图标 URL 不能包含空白或控制字符".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("data:") {
        if decode_data_uri_icon(trimmed).is_some() {
            return Ok(trimmed.to_string());
        }
        return Err(
            "不支持的 Data URI 图标格式（仅支持 PNG/JPEG/WebP/SVG/ICO 的 Base64 编码）"
                .to_string(),
        );
    }
    Err("图标地址需为 http(s):// URL 或受支持的 Base64 图片 Data URI".to_string())
}

pub async fn mcp_icon_handler(
    State(state): State<Arc<AppState>>,
    uri: Uri,
    req_headers: HeaderMap,
) -> Response {
    let path = uri.path();
    let icon_url = state.config.read().await.server.mcp_icon_url.clone();
    let custom_trimmed = icon_url.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(url) = custom_trimmed {
        if url.starts_with("http://") || url.starts_with("https://") {
            return Redirect::temporary(url).into_response();
        }
    }

    let custom_decoded = custom_trimmed.and_then(decode_data_uri_icon);

    match path {
        "/favicon.svg" | "/mcp-icon.svg" => {
            if let Some((ref mime, ref bytes)) = custom_decoded {
                if mime == "image/svg+xml" {
                    return serve_icon_bytes("image/svg+xml; charset=utf-8", bytes.clone(), &req_headers);
                }
            }
            serve_icon_bytes(
                "image/svg+xml; charset=utf-8",
                DEFAULT_MCP_ICON_SVG.as_bytes().to_vec(),
                &req_headers,
            )
        }
        "/favicon.ico" | "/mcp-icon.ico" => {
            if let Some((ref mime, ref bytes)) = custom_decoded {
                if mime == "image/x-icon" || mime == "image/vnd.microsoft.icon" {
                    return serve_icon_bytes("image/x-icon", bytes.clone(), &req_headers);
                }
                if mime == "image/png" {
                    return serve_icon_bytes("image/x-icon", wrap_png_as_ico(bytes), &req_headers);
                }
            }
            if let Some(file) = WebAssets::get("favicon.ico") {
                return serve_icon_bytes("image/x-icon", file.data.into_owned(), &req_headers);
            }
            serve_icon_bytes("image/x-icon", wrap_png_as_ico(DEFAULT_MCP_ICON_PNG), &req_headers)
        }
        "/favicon.png"
        | "/apple-touch-icon.png"
        | "/apple-touch-icon-precomposed.png"
        | "/mcp-icon.png"
        | "/icon-48.png"
        | "/icon-128.png"
        | "/icon-192.png" => {
            if let Some((ref mime, ref bytes)) = custom_decoded {
                if mime == "image/png" || mime == "image/jpeg" || mime == "image/webp" {
                    return serve_icon_bytes(mime, bytes.clone(), &req_headers);
                }
            }
            serve_icon_bytes("image/png", DEFAULT_MCP_ICON_PNG.to_vec(), &req_headers)
        }
        _ => {
            if let Some((mime, bytes)) = custom_decoded {
                let ct = if mime == "image/svg+xml" {
                    "image/svg+xml; charset=utf-8"
                } else {
                    mime.as_str()
                };
                return serve_icon_bytes(ct, bytes, &req_headers);
            }
            serve_icon_bytes("image/png", DEFAULT_MCP_ICON_PNG.to_vec(), &req_headers)
        }
    }
}

fn etag_matches(if_none_match: &str, etag: &str) -> bool {
    let trimmed = if_none_match.trim();
    if trimmed == "*" {
        return true;
    }
    trimmed.split(',').any(|part| {
        let p = part.trim();
        let stripped = p
            .strip_prefix("W/")
            .or_else(|| p.strip_prefix("w/"))
            .unwrap_or(p);
        stripped == etag
    })
}

fn serve_icon_bytes(mime: &str, bytes: Vec<u8>, req_headers: &HeaderMap) -> Response {
    use sha2::{Digest, Sha256};
    let digest = hex::encode(Sha256::digest(&bytes));
    let etag = format!("\"{}\"", &digest[..16]);

    let not_modified = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|inm| etag_matches(inm, &etag))
        .unwrap_or(false);

    if not_modified {
        let mut res = StatusCode::NOT_MODIFIED.into_response();
        let headers = res.headers_mut();
        if let Ok(et) = HeaderValue::from_str(&etag) {
            headers.insert(header::ETAG, et);
        }
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=3600, stale-while-revalidate=86400"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("cross-origin"),
        );
        return res;
    }

    let content_len = bytes.len();
    let mut res = (StatusCode::OK, bytes).into_response();
    let headers = res.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(mime) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cl) = HeaderValue::from_str(&content_len.to_string()) {
        headers.insert(header::CONTENT_LENGTH, cl);
    }
    if let Ok(et) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, et);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600, stale-while-revalidate=86400"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    res
}

/// Serve `/.well-known/mcp.json` with compact same-origin HTTPS icon URLs for public hosts
/// (keeping handshake payload < 1 KB) and compact `data:` fallback for localhost.
pub async fn well_known_mcp_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let bind = state.config.read().await.server.bind.clone();
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("http");
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&bind);
    let is_public_https = proto.eq_ignore_ascii_case("https")
        && !host.starts_with("localhost")
        && !host.starts_with("127.0.0.1");

    let origin = format!("{}://{}", proto, host);
    let icons = if is_public_https {
        serde_json::json!([
            { "src": format!("{}/icon-128.png", origin), "mimeType": "image/png", "sizes": ["128x128"] },
            { "src": format!("{}/icon-192.png", origin), "mimeType": "image/png", "sizes": ["192x192"] },
            { "src": format!("{}/favicon.svg", origin), "mimeType": "image/svg+xml" }
        ])
    } else {
        serde_json::json!([
            { "src": format!("{}/icon-48.png", origin), "mimeType": "image/png", "sizes": ["48x48"] },
            { "src": format!("{}/favicon.svg", origin), "mimeType": "image/svg+xml" }
        ])
    };
    let payload = serde_json::json!({
        "name": "mcp-server-box",
        "version": env!("CARGO_PKG_VERSION"),
        "mcp_endpoint": format!("{}/mcp", origin),
        "icons": icons
    });
    let mut resp = axum::Json(payload).into_response();
    resp.headers_mut().insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    resp
}

pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = WebAssets::get(target) {
        return serve_file(target, file.data.into_owned());
    }

    // SPA fallback to index.html for client-side routes (skip /api/*, /mcp*, and /.well-known/*)
    if !target.starts_with("api/") && !target.starts_with("mcp") && !target.starts_with(".well-known/") {
        if let Some(index) = WebAssets::get("index.html") {
            return serve_file("index.html", index.data.into_owned());
        }
    }

    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn serve_file(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::X_FRAME_OPTIONS, "DENY".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
        ],
        bytes,
    )
        .into_response()
}
