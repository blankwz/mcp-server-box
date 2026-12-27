use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use axum::body::{Body, Bytes};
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
            "不支持的 Data URI 图标格式（仅支持 PNG/JPEG/WebP/SVG/ICO 的 Base64 编码）".to_string(),
        );
    }
    Err("图标地址需为 http(s):// URL 或受支持的 Base64 图片 Data URI".to_string())
}

pub fn resolve_public_icon_url(origin: &str, mcp_icon_url: Option<&str>) -> String {
    let base = origin.trim_end_matches('/');
    if let Some(raw) = mcp_icon_url.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.starts_with("http://") || raw.starts_with("https://") {
            return raw.to_string();
        }
        if let Some((mime, _)) = decode_data_uri_icon(raw) {
            let ver = &crate::config::sha256_hex(raw)[..8];
            let ext = icon_ext_for_mime(&mime);
            return format!("{}/mcp-icon.{}?v={}", base, ext, ver);
        }
    }
    format!("{}/favicon.png", base)
}

/// Serve `/robots.txt` explicitly as `text/plain` instead of SPA `index.html` fallback
/// so Google Favicon Crawler (`Googlebot` / `Google Favicon`) can index `/favicon.ico` & `/favicon.png`.
pub async fn robots_txt_handler() -> Response {
    let mut res = (StatusCode::OK, "User-agent: *\nAllow: /\n").into_response();
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    res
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
            return Redirect::to(url).into_response();
        }
    }

    let custom_decoded = custom_trimmed.and_then(decode_data_uri_icon);

    match path {
        "/favicon.svg" | "/mcp-icon.svg" => {
            if let Some((ref mime, ref bytes)) = custom_decoded {
                if mime == "image/svg+xml" {
                    return serve_icon_bytes(
                        "image/svg+xml; charset=utf-8",
                        bytes.clone(),
                        &req_headers,
                    );
                }
            }
            serve_static_icon_bytes(
                "image/svg+xml; charset=utf-8",
                DEFAULT_MCP_ICON_SVG.as_bytes(),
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
                if mime == "image/jpeg" || mime == "image/webp" {
                    return serve_icon_bytes(mime, bytes.clone(), &req_headers);
                }
            }
            if let Some(file) = WebAssets::get("favicon.ico") {
                return serve_embedded_icon("image/x-icon", file, &req_headers);
            }
            static DEFAULT_ICO: OnceLock<Bytes> = OnceLock::new();
            let ico_bytes = DEFAULT_ICO
                .get_or_init(|| Bytes::from(wrap_png_as_ico(DEFAULT_MCP_ICON_PNG)))
                .clone();
            serve_bytes_with_etag("image/x-icon", ico_bytes, None, &req_headers)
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
            serve_static_icon_bytes("image/png", DEFAULT_MCP_ICON_PNG, &req_headers)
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
            serve_static_icon_bytes("image/png", DEFAULT_MCP_ICON_PNG, &req_headers)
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

fn serve_static_icon_bytes(mime: &str, bytes: &'static [u8], req_headers: &HeaderMap) -> Response {
    serve_bytes_with_etag(mime, Bytes::from_static(bytes), None, req_headers)
}

fn serve_embedded_icon(
    mime: &str,
    file: rust_embed::EmbeddedFile,
    req_headers: &HeaderMap,
) -> Response {
    let etag = format!("\"{}\"", hex::encode(&file.metadata.sha256_hash()[..8]));
    let body_bytes = match file.data {
        Cow::Borrowed(b) => Bytes::from_static(b),
        Cow::Owned(v) => Bytes::from(v),
    };
    serve_bytes_with_etag(mime, body_bytes, Some(etag), req_headers)
}

fn serve_icon_bytes(mime: &str, bytes: Vec<u8>, req_headers: &HeaderMap) -> Response {
    serve_bytes_with_etag(mime, Bytes::from(bytes), None, req_headers)
}

fn serve_bytes_with_etag(
    mime: &str,
    bytes: Bytes,
    precomputed_etag: Option<String>,
    req_headers: &HeaderMap,
) -> Response {
    use sha2::{Digest, Sha256};
    let etag = precomputed_etag.unwrap_or_else(|| {
        let digest = hex::encode(Sha256::digest(&bytes));
        format!("\"{}\"", &digest[..16])
    });

    let not_modified = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|inm| etag_matches(inm, &etag))
        .unwrap_or(false);

    let is_svg = mime.starts_with("image/svg");
    let insert_icon_security_headers = |headers: &mut HeaderMap, etag_str: &str| {
        if let Ok(et) = HeaderValue::from_str(etag_str) {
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
        if is_svg {
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
            );
        }
        headers.insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("cross-origin"),
        );
    };

    if not_modified {
        let mut res = StatusCode::NOT_MODIFIED.into_response();
        insert_icon_security_headers(res.headers_mut(), &etag);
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
    insert_icon_security_headers(headers, &etag);
    res
}

pub(crate) fn is_valid_host_authority(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 255
        && h.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

/// Serve `/.well-known/mcp.json` with compact same-origin HTTPS icon URLs for public hosts
/// (keeping handshake payload < 1 KB) and compact `data:` fallback for localhost.
pub async fn well_known_mcp_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let (bind, title, custom_icon) = {
        let cfg = state.config.read().await;
        (
            cfg.server.bind.clone(),
            cfg.server
                .mcp_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            cfg.server.mcp_icon_url.clone(),
        )
    };
    let origin = crate::oauth::infer_origin(&headers, &bind);
    let is_public_https = origin.starts_with("https://")
        && !origin.starts_with("https://localhost")
        && !origin.starts_with("https://127.0.0.1");

    let primary_icon = resolve_public_icon_url(&origin, custom_icon.as_deref());
    let icons = if custom_icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some()
    {
        serde_json::json!([
            { "src": primary_icon, "mimeType": "image/png", "sizes": ["192x192"] },
            { "src": format!("{}/favicon.png", origin), "mimeType": "image/png", "sizes": ["192x192"] }
        ])
    } else if is_public_https {
        serde_json::json!([
            { "src": format!("{}/favicon.png", origin), "mimeType": "image/png", "sizes": ["192x192"] },
            { "src": format!("{}/icon-128.png", origin), "mimeType": "image/png", "sizes": ["128x128"] },
            { "src": format!("{}/favicon.svg", origin), "mimeType": "image/svg+xml", "sizes": ["any"] }
        ])
    } else {
        serde_json::json!([
            { "src": format!("{}/icon-48.png", origin), "mimeType": "image/png", "sizes": ["48x48"] },
            { "src": format!("{}/favicon.svg", origin), "mimeType": "image/svg+xml", "sizes": ["any"] }
        ])
    };
    let mut payload = serde_json::json!({
        "name": "mcp-server-box",
        "version": env!("CARGO_PKG_VERSION"),
        "websiteUrl": origin,
        "mcp_endpoint": format!("{}/mcp", origin),
        "icons": icons
    });
    if let Some(t) = title {
        payload["title"] = serde_json::Value::String(t);
    }
    let mut resp = axum::Json(payload).into_response();
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp.headers_mut().insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    resp
}

pub async fn static_handler(uri: Uri, req_headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = WebAssets::get(target) {
        return serve_embedded_file(target, file, &req_headers);
    }

    // SPA fallback to index.html for client-side routes (skip API, MCP, assets, proxy, and well-known prefixes)
    if !target.starts_with("api/")
        && !target.starts_with("assets/")
        && !target.starts_with("mcp")
        && !target.starts_with(".well-known/")
        && !target.starts_with("_tunnel")
        && !target.starts_with("_magpie/")
        && !target.starts_with("p/")
    {
        if let Some(index) = WebAssets::get("index.html") {
            return serve_embedded_file("index.html", index, &req_headers);
        }
    }

    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn serve_embedded_file(
    path: &str,
    file: rust_embed::EmbeddedFile,
    req_headers: &HeaderMap,
) -> Response {
    let etag = format!("\"{}\"", hex::encode(&file.metadata.sha256_hash()[..8]));
    let is_immutable_asset = path.starts_with("assets/");
    let cache_control = if is_immutable_asset {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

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
            HeaderValue::from_static(cache_control),
        );
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
        return res;
    }

    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let body = match file.data {
        Cow::Borrowed(b) => Body::from(Bytes::from_static(b)),
        Cow::Owned(v) => Body::from(v),
    };
    let mut res = Response::new(body);
    *res.status_mut() = StatusCode::OK;
    let headers = res.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(mime.as_ref()) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(et) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, et);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if path.ends_with(".html") {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https: http:; font-src 'self' data:; connect-src 'self' ws: wss:; frame-src 'self' http://127.0.0.1:* http://localhost:*; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
            ),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_host_authority_against_header_injection() {
        assert!(is_valid_host_authority("example.com"));
        assert!(is_valid_host_authority("sub.example.com:8787"));
        assert!(is_valid_host_authority("[::1]:8787"));
        assert!(!is_valid_host_authority(""));
        assert!(!is_valid_host_authority("evil.com/path"));
        assert!(!is_valid_host_authority("user@evil.com"));
        assert!(!is_valid_host_authority("evil.com\r\nX-Injected: 1"));
    }

    #[tokio::test]
    async fn static_handler_emits_etag_304_and_security_headers() {
        let uri: Uri = "/".parse().unwrap();
        let resp = static_handler(uri.clone(), HeaderMap::new()).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let etag = resp
            .headers()
            .get(header::ETAG)
            .expect("ETag missing")
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(
            resp.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-cache"
        );
        assert_eq!(resp.headers().get(header::X_FRAME_OPTIONS).unwrap(), "DENY");
        let csp = resp
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .expect("CSP missing")
            .to_str()
            .unwrap();
        assert!(csp.contains("frame-src 'self' http://127.0.0.1:* http://localhost:*"));
        assert!(!csp.contains("http://[::1]:*"));

        let mut cond_headers = HeaderMap::new();
        cond_headers.insert(header::IF_NONE_MATCH, HeaderValue::from_str(&etag).unwrap());
        let resp_304 = static_handler(uri, cond_headers).await;
        assert_eq!(resp_304.status(), StatusCode::NOT_MODIFIED);
    }
}
