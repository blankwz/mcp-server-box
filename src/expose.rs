use crate::config::SecurityMode;
use crate::crypto::ct_eq;
use crate::security::{check_allowed_host_for_request, check_kill_switch, is_mcpignored};
use crate::state::AppState;
use crate::transfer::resolve_transfer_base_url;
use anyhow::{anyhow, bail, Result};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

pub const DEFAULT_SHARE_TTL_SECS: u64 = 1800; // 30 minutes
pub const MIN_SHARE_TTL_SECS: u64 = 60;
pub const MAX_SHARE_TTL_SECS: u64 = 14_400; // 4 hours
pub const MAX_ACTIVE_SHARES: usize = 20;
pub const STREAM_CHUNK_BYTES: usize = 64 * 1024; // 64 KB zero-bloat streaming buffer
pub const MAX_OUT_OF_BAND_UPLOAD_BYTES: usize = 100 * 1024 * 1024; // 100 MB

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareMode {
    File,
    Folder,
    Site,
    Port,
}

impl ShareMode {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "file" => Ok(ShareMode::File),
            "folder" | "dir" => Ok(ShareMode::Folder),
            "site" | "static" => Ok(ShareMode::Site),
            "port" => Ok(ShareMode::Port),
            other => bail!(
                "INVALID_SHARE_MODE: unsupported mode '{}' (use file | folder | site | port)",
                other
            ),
        }
    }

    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            ShareMode::File => "file",
            ShareMode::Folder => "folder",
            ShareMode::Site => "site",
            ShareMode::Port => "port",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShareEntry {
    pub id: String,
    pub token: String,
    pub mode: ShareMode,
    pub workspace: String,
    pub rel_path: String,
    pub abs_path: Option<PathBuf>,
    pub port: Option<u16>,
    pub port_preview_id: Option<String>,
    pub allow_upload: bool,
    pub label: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub hits: Arc<AtomicU64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShareView {
    pub id: String,
    pub token: String,
    pub mode: ShareMode,
    pub workspace: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub allow_upload: bool,
    pub label: String,
    pub created_by: String,
    pub created_at: String,
    pub expires_at: String,
    pub remaining_secs: i64,
    pub hits: u64,
    pub share_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload_url: Option<String>,
}

pub struct ExposeManager {
    entries: Mutex<HashMap<String, ShareEntry>>,
}

impl ExposeManager {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_fs_share(
        &self,
        mode: ShareMode,
        workspace: String,
        rel_path: String,
        abs_path: PathBuf,
        ttl_secs: u64,
        allow_upload: bool,
        label: String,
        created_by: String,
    ) -> Result<ShareEntry> {
        let ttl = ttl_secs.clamp(MIN_SHARE_TTL_SECS, MAX_SHARE_TTL_SECS);
        let now = Utc::now();
        let expires_at = now + Duration::seconds(ttl as i64);

        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        if map.len() >= MAX_ACTIVE_SHARES {
            bail!(
                "SHARE_LIMIT_EXCEEDED: at most {} active shares allowed; close an existing share first",
                MAX_ACTIVE_SHARES
            );
        }

        let id = format!("sh_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let token = format!(
            "{}{}",
            &uuid::Uuid::new_v4().simple().to_string()[..16],
            &uuid::Uuid::new_v4().simple().to_string()[..16]
        );
        let display_label = if label.trim().is_empty() {
            rel_path.clone()
        } else {
            label.trim().to_string()
        };
        let entry = ShareEntry {
            id: id.clone(),
            token,
            mode,
            workspace,
            rel_path,
            abs_path: Some(abs_path),
            port: None,
            port_preview_id: None,
            allow_upload,
            label: display_label,
            created_by,
            created_at: now,
            expires_at,
            hits: Arc::new(AtomicU64::new(0)),
        };
        map.insert(id, entry.clone());
        Ok(entry)
    }

    pub fn register_port_share(
        &self,
        port: u16,
        port_preview_id: String,
        ttl_secs: u64,
        label: String,
        created_by: String,
    ) -> Result<ShareEntry> {
        let ttl = ttl_secs.clamp(MIN_SHARE_TTL_SECS, MAX_SHARE_TTL_SECS);
        let now = Utc::now();
        let expires_at = now + Duration::seconds(ttl as i64);

        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        let id = format!("sh_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let token = format!("port_{}", port_preview_id);
        let entry = ShareEntry {
            id: id.clone(),
            token,
            mode: ShareMode::Port,
            workspace: String::new(),
            rel_path: format!("127.0.0.1:{}", port),
            abs_path: None,
            port: Some(port),
            port_preview_id: Some(port_preview_id),
            allow_upload: false,
            label: if label.trim().is_empty() {
                format!("localhost:{}", port)
            } else {
                label.trim().to_string()
            },
            created_by,
            created_at: now,
            expires_at,
            hits: Arc::new(AtomicU64::new(0)),
        };
        map.insert(id, entry.clone());
        Ok(entry)
    }

    pub fn get_by_token(&self, token: &str) -> Option<ShareEntry> {
        let now = Utc::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        map.values()
            .find(|e| ct_eq(e.token.as_bytes(), token.as_bytes()))
            .cloned()
    }

    pub fn list(&self) -> Vec<ShareEntry> {
        let now = Utc::now();
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, e| e.expires_at > now);
        let mut out: Vec<ShareEntry> = map.values().cloned().collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.created_at));
        out
    }

    pub fn close(&self, id_or_token: &str) -> Option<ShareEntry> {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(removed) = map.remove(id_or_token) {
            return Some(removed);
        }
        let found_key = map
            .iter()
            .find(|(_, e)| ct_eq(e.token.as_bytes(), id_or_token.as_bytes()))
            .map(|(k, _)| k.clone());
        found_key.and_then(|k| map.remove(&k))
    }

    pub fn close_all(&self) -> Vec<ShareEntry> {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.drain().map(|(_, v)| v).collect()
    }
}

pub async fn build_share_view(state: &Arc<AppState>, entry: &ShareEntry) -> ShareView {
    let base = resolve_transfer_base_url(state).await;
    let remaining_secs = (entry.expires_at - Utc::now()).num_seconds().max(0);
    let share_url = match entry.mode {
        ShareMode::Port => {
            if let Some(pid) = &entry.port_preview_id {
                if let Some(pv) = state
                    .port_previews
                    .list(&base)
                    .into_iter()
                    .find(|p| p.id == *pid)
                {
                    pv.preview_url
                } else {
                    format!("{}/share/{}/", base, entry.token)
                }
            } else {
                format!("{}/share/{}/", base, entry.token)
            }
        }
        ShareMode::File => format!("{}/share/{}/", base, entry.token),
        ShareMode::Folder | ShareMode::Site => format!("{}/share/{}/", base, entry.token),
    };
    let upload_url = if entry.allow_upload {
        Some(format!("{}/share/{}/upload", base, entry.token))
    } else {
        None
    };
    ShareView {
        id: entry.id.clone(),
        token: entry.token.clone(),
        mode: entry.mode,
        workspace: entry.workspace.clone(),
        path: entry.rel_path.clone(),
        port: entry.port,
        allow_upload: entry.allow_upload,
        label: entry.label.clone(),
        created_by: entry.created_by.clone(),
        created_at: entry.created_at.to_rfc3339(),
        expires_at: entry.expires_at.to_rfc3339(),
        remaining_secs,
        hits: entry.hits.load(Ordering::Relaxed),
        share_url,
        upload_url,
    }
}

/// Parse single byte-range header `Range: bytes=start-end` (RFC 9110).
/// Returns `Ok(Some((start, end_inclusive)))`, `Ok(None)` if no Range header,
/// or `Err(())` if unsatisfiable (416).
pub fn parse_http_range(
    range_header: Option<&str>,
    total_len: u64,
) -> std::result::Result<Option<(u64, u64)>, ()> {
    let Some(raw) = range_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let Some(spec) = raw.strip_prefix("bytes=") else {
        return Err(());
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_s, end_s)) = first.split_once('-') else {
        return Err(());
    };
    if total_len == 0 {
        return Err(());
    }
    if start_s.is_empty() {
        // Suffix range: bytes=-N
        let suffix: u64 = end_s.parse().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let start = total_len.saturating_sub(suffix);
        return Ok(Some((start, total_len - 1)));
    }
    let start: u64 = start_s.parse().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        let parsed_end: u64 = end_s.parse().map_err(|_| ())?;
        if parsed_end < start {
            return Err(());
        }
        parsed_end.min(total_len - 1)
    };
    Ok(Some((start, end)))
}

fn sanitize_subpath(raw: &str) -> Result<PathBuf> {
    let mut out = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("PATH_TRAVERSAL_BLOCKED");
            }
        }
    }
    Ok(out)
}

fn resolve_contained_path(root: &Path, sub: &str) -> Result<PathBuf> {
    let clean_sub = sanitize_subpath(sub)?;
    let candidate = if clean_sub.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(&clean_sub)
    };
    let canon_root = dunce::canonicalize(root)?;
    let canon_target = dunce::canonicalize(&candidate)?;
    if !canon_target.starts_with(&canon_root) {
        bail!("PATH_TRAVERSAL_BLOCKED");
    }
    Ok(canon_target)
}

/// Stream a file with full HTTP 206 Range support using 64KB chunked reads.
pub async fn serve_file_with_range(
    path: &Path,
    headers: &HeaderMap,
    force_download: bool,
) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) if m.is_file() => m,
        _ => return (StatusCode::NOT_FOUND, "File not found").into_response(),
    };
    let total_len = meta.len();
    let range_hdr = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let range = match parse_http_range(range_hdr, total_len) {
        Ok(r) => r,
        Err(()) => {
            let mut resp =
                (StatusCode::RANGE_NOT_SATISFIABLE, "Range Not Satisfiable").into_response();
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{}", total_len)) {
                resp.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return resp;
        }
    };

    let (status, start, end) = match range {
        Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
        None => (StatusCode::OK, 0, total_len.saturating_sub(1)),
    };
    let content_len = if total_len == 0 { 0 } else { end - start + 1 };

    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to open file").into_response()
        }
    };
    if start > 0 && file.seek(io::SeekFrom::Start(start)).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Seek failed").into_response();
    }

    let body_stream = stream::unfold((file, content_len), |(mut f, mut rem)| async move {
        if rem == 0 {
            return None;
        }
        let to_read = (rem as usize).min(STREAM_CHUNK_BYTES);
        let mut buf = vec![0u8; to_read];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                rem = rem.saturating_sub(n as u64);
                Some((Ok::<Bytes, io::Error>(Bytes::from(buf)), (f, rem)))
            }
            Err(e) => Some((Err(e), (f, 0))),
        }
    });

    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut resp = Response::builder().status(status);
    resp = resp
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string())
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("Cross-Origin-Resource-Policy", "cross-origin");
    if status == StatusCode::PARTIAL_CONTENT {
        resp = resp.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", start, end, total_len),
        );
    }
    if force_download {
        let fname: String = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("download.bin")
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| match c {
                '"' | '\\' => '_',
                _ => c,
            })
            .collect();
        let fname = if fname.is_empty() {
            "download.bin".to_string()
        } else {
            fname
        };
        resp = resp.header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", fname),
        );
    }
    resp.body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Stream a directory as a ZIP archive using a temporary spool file + constant 64KB chunked reads
/// so memory stays O(64KB) regardless of folder size while preserving full ZIP compatibility.
pub fn stream_directory_as_zip(dir_path: PathBuf, archive_name: &str) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, io::Error>>(4);
    tokio::task::spawn_blocking(move || {
        let tmp_path = std::env::temp_dir().join(format!(
            "mcp_box_share_{}.zip",
            uuid::Uuid::new_v4().simple()
        ));
        let build_res = (|| -> io::Result<()> {
            let file = std::fs::File::create(&tmp_path)?;
            let mut zip_writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let mut walker = ignore::WalkBuilder::new(&dir_path);
            walker.hidden(false).git_ignore(false).follow_links(false);
            let mut io_buf = vec![0u8; STREAM_CHUNK_BYTES];
            const MAX_ZIP_FILES: usize = 10_000;
            const MAX_ZIP_TOTAL_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB safety cap
            let mut file_count = 0usize;
            let mut total_bytes = 0u64;

            for entry in walker.build().flatten() {
                if entry.path_is_symlink() {
                    continue;
                }
                let p = entry.path();
                if p == dir_path {
                    continue;
                }
                let Ok(rel) = p.strip_prefix(&dir_path) else {
                    continue;
                };
                if rel.components().any(|c| {
                    matches!(c, Component::Normal(seg) if seg.to_string_lossy().eq_ignore_ascii_case(".git"))
                }) {
                    continue;
                }
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if rel_str.is_empty() {
                    continue;
                }
                if is_mcpignored(
                    &dir_path,
                    p,
                    entry.file_type().map(|t| t.is_dir()).unwrap_or(false),
                ) {
                    continue;
                }
                if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    file_count += 1;
                    if file_count > MAX_ZIP_FILES {
                        return Err(io::Error::other(
                            "ZIP archive exceeds maximum file count limit (10,000)",
                        ));
                    }
                    zip_writer
                        .start_file(&rel_str, options)
                        .map_err(|e| io::Error::other(e.to_string()))?;
                    if let Ok(mut f) = std::fs::File::open(p) {
                        loop {
                            match f.read(&mut io_buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    total_bytes += n as u64;
                                    if total_bytes > MAX_ZIP_TOTAL_BYTES {
                                        return Err(io::Error::other(
                                            "ZIP archive exceeds maximum 1 GiB size limit",
                                        ));
                                    }
                                    zip_writer.write_all(&io_buf[..n])?;
                                }
                                Err(e) => return Err(e),
                            }
                        }
                    }
                }
            }
            zip_writer
                .finish()
                .map_err(|e| io::Error::other(e.to_string()))?;
            Ok(())
        })();

        if let Err(e) = build_res {
            let _ = std::fs::remove_file(&tmp_path);
            let _ = tx.blocking_send(Err(e));
            return;
        }

        if let Ok(mut rf) = std::fs::File::open(&tmp_path) {
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            loop {
                match rf.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx
                            .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        break;
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_path);
    });

    let body_stream = stream::unfold(
        rx,
        |mut r| async move { r.recv().await.map(|item| (item, r)) },
    );
    let safe_name = archive_name.replace('"', "_");
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}.zip\"", safe_name),
        )
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render_file_preview_html(
    token: &str,
    rel_file: &str,
    raw_url: &str,
    prev_url: Option<&str>,
    next_url: Option<&str>,
    parent_url: Option<&str>,
) -> String {
    let mime = mime_guess::from_path(rel_file).first_or_octet_stream();
    let mime_str = mime.as_ref();
    let title = html_escape(rel_file);
    let viewer = if mime_str.starts_with("video/") {
        format!(
            "<video controls preload=\"metadata\" style=\"max-width:100%;max-height:78vh;border-radius:8px;background:#000\" src=\"{}\"></video>",
            html_escape(raw_url)
        )
    } else if mime_str.starts_with("audio/") {
        format!(
            "<audio controls style=\"width:100%\" src=\"{}\"></audio>",
            html_escape(raw_url)
        )
    } else if mime_str.starts_with("image/") {
        format!(
            "<img style=\"max-width:100%;max-height:80vh;border-radius:8px\" src=\"{}\" alt=\"{}\"/>",
            html_escape(raw_url),
            title
        )
    } else if mime_str == "application/pdf" {
        format!(
            "<iframe style=\"width:100%;height:80vh;border:1px solid #333;border-radius:8px\" src=\"{}\"></iframe>",
            html_escape(raw_url)
        )
    } else {
        format!(
            "<p>MIME: <code>{}</code></p><a class=\"btn\" href=\"{}?download=1\">Download File</a>",
            html_escape(mime_str),
            html_escape(raw_url)
        )
    };
    let nav_parent = parent_url
        .map(|u| {
            format!(
                "<a class=\"btn\" href=\"{}\">Back to Folder</a>",
                html_escape(u)
            )
        })
        .unwrap_or_default();
    let nav_prev = prev_url
        .map(|u| {
            format!(
                "<a id=\"prev\" class=\"btn\" href=\"{}\">&larr; Prev</a>",
                html_escape(u)
            )
        })
        .unwrap_or_default();
    let nav_next = next_url
        .map(|u| {
            format!(
                "<a id=\"next\" class=\"btn\" href=\"{}\">Next &rarr;</a>",
                html_escape(u)
            )
        })
        .unwrap_or_default();
    let _ = token;
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>body{{font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:20px}} .bar{{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:16px}} .btn{{background:#1e293b;color:#f8fafc;padding:6px 12px;border-radius:6px;text-decoration:none;border:1px solid #334155}} .btn:hover{{background:#334155}}</style>
</head><body><div class="bar"><strong>{title}</strong>{nav_parent}{nav_prev}{nav_next}<a class="btn" href="{raw}?download=1">Download</a></div><div>{viewer}</div>
<script>document.addEventListener('keydown',e=>{{if(e.key==='ArrowLeft')document.getElementById('prev')?.click();if(e.key==='ArrowRight')document.getElementById('next')?.click();}});</script>
</body></html>"#,
        title = title,
        nav_parent = nav_parent,
        nav_prev = nav_prev,
        nav_next = nav_next,
        raw = html_escape(raw_url),
        viewer = viewer
    )
}

fn render_folder_html(token: &str, sub_rel: &str, dir_path: &Path) -> String {
    let mut rows = String::new();
    let mut entries: Vec<(String, bool, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir_path) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let size = if is_dir {
                0
            } else {
                e.metadata().map(|m| m.len()).unwrap_or(0)
            };
            entries.push((name, is_dir, size));
        }
    }
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });

    let prefix = if sub_rel.is_empty() {
        format!("/share/{}/", token)
    } else {
        let encoded_sub: String = sub_rel
            .trim_matches('/')
            .split('/')
            .filter(|seg| !seg.is_empty())
            .map(urlencoding_segment)
            .collect::<Vec<_>>()
            .join("/");
        format!("/share/{}/{}/", token, encoded_sub)
    };
    for (name, is_dir, size) in entries {
        let href = format!("{}{}", prefix, urlencoding_segment(&name));
        let kind = if is_dir { "DIR" } else { "FILE" };
        let size_s = if is_dir {
            "-".to_string()
        } else {
            format!("{} B", size)
        };
        rows.push_str(&format!(
            "<tr><td>{}</td><td><a href=\"{}\">{}</a></td><td>{}</td></tr>",
            kind,
            html_escape(&href),
            html_escape(&name),
            size_s
        ));
    }
    let zip_href = format!("{}?zip=1", prefix.trim_end_matches('/'));
    let crumb = if sub_rel.is_empty() { "/" } else { sub_rel };
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Share: {crumb}</title>
<style>body{{font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:20px}} a{{color:#38bdf8;text-decoration:none}} table{{width:100%;border-collapse:collapse;margin-top:12px}} th,td{{text-align:left;padding:8px 10px;border-bottom:1px solid #1e293b}} .btn{{background:#2563eb;color:#fff;padding:6px 12px;border-radius:6px;margin-left:12px}}</style>
</head><body><div><strong>Path: {crumb}</strong><a class="btn" href="{zip}">Download ZIP</a></div>
<table><thead><tr><th>Type</th><th>Name</th><th>Size</th></tr></thead><tbody>{rows}</tbody></table></body></html>"#,
        crumb = html_escape(crumb),
        zip = html_escape(&zip_href),
        rows = rows
    )
}

fn urlencoding_segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[derive(Deserialize, Default)]
struct ShareQuery {
    #[serde(default)]
    raw: Option<u8>,
    #[serde(default)]
    download: Option<u8>,
    #[serde(default)]
    zip: Option<u8>,
    #[serde(default)]
    filename: Option<String>,
}

async fn handle_share_root(
    State(state): State<Arc<AppState>>,
    AxumPath(token): AxumPath<String>,
    Query(q): Query<ShareQuery>,
    extensions: http::Extensions,
    headers: HeaderMap,
) -> Response {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    handle_share_inner(state, token, String::new(), q, headers, peer_ip).await
}

async fn handle_share_subpath(
    State(state): State<Arc<AppState>>,
    AxumPath((token, subpath)): AxumPath<(String, String)>,
    Query(q): Query<ShareQuery>,
    extensions: http::Extensions,
    headers: HeaderMap,
) -> Response {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    handle_share_inner(state, token, subpath, q, headers, peer_ip).await
}

async fn handle_share_inner(
    state: Arc<AppState>,
    token: String,
    subpath: String,
    q: ShareQuery,
    headers: HeaderMap,
    peer_ip: String,
) -> Response {
    {
        let cfg = state.config.read().await;
        if check_kill_switch(&cfg).is_err() {
            return (StatusCode::SERVICE_UNAVAILABLE, "Kill switch active").into_response();
        }
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            &headers,
            &peer_ip,
        )
        .is_err()
        {
            return (StatusCode::FORBIDDEN, "Host not allowed").into_response();
        }
    }

    let Some(entry) = state.expose.get_by_token(&token) else {
        return (StatusCode::NOT_FOUND, "Share not found or expired").into_response();
    };
    entry.hits.fetch_add(1, Ordering::Relaxed);

    let Some(root_path) = entry.abs_path.as_ref() else {
        return (StatusCode::BAD_REQUEST, "Not a filesystem share").into_response();
    };

    match entry.mode {
        ShareMode::File => {
            if q.raw == Some(1) || q.download == Some(1) || headers.contains_key(header::RANGE) {
                serve_file_with_range(root_path, &headers, q.download == Some(1)).await
            } else {
                let raw_url = format!("/share/{}/?raw=1", token);
                Html(render_file_preview_html(
                    &token,
                    &entry.rel_path,
                    &raw_url,
                    None,
                    None,
                    None,
                ))
                .into_response()
            }
        }
        ShareMode::Site => {
            let target_rel = if subpath.trim().is_empty() {
                "index.html".to_string()
            } else {
                subpath
            };
            match resolve_contained_path(root_path, &target_rel) {
                Ok(p) if p.is_file() => serve_file_with_range(&p, &headers, false).await,
                Ok(p) if p.is_dir() => {
                    let idx = p.join("index.html");
                    if idx.is_file() {
                        serve_file_with_range(&idx, &headers, false).await
                    } else {
                        (StatusCode::NOT_FOUND, "index.html not found").into_response()
                    }
                }
                _ => (StatusCode::NOT_FOUND, "Not found").into_response(),
            }
        }
        ShareMode::Folder => {
            let target = match resolve_contained_path(root_path, &subpath) {
                Ok(p) => p,
                Err(_) => return (StatusCode::NOT_FOUND, "Not found").into_response(),
            };
            if target.is_dir() {
                if q.zip == Some(1) {
                    let name = target
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("archive")
                        .to_string();
                    return stream_directory_as_zip(target, &name);
                }
                return Html(render_folder_html(&token, &subpath, &target)).into_response();
            }
            if target.is_file() {
                if q.raw == Some(1) || q.download == Some(1) || headers.contains_key(header::RANGE)
                {
                    return serve_file_with_range(&target, &headers, q.download == Some(1)).await;
                }
                let raw_url = format!("/share/{}/{}?raw=1", token, subpath.trim_start_matches('/'));
                let parent_sub = Path::new(&subpath)
                    .parent()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let parent_url = if parent_sub.is_empty() {
                    format!("/share/{}/", token)
                } else {
                    format!("/share/{}/{}/", token, parent_sub)
                };
                // Compute sibling prev/next file links for keyboard navigation
                let (prev_url, next_url) = compute_sibling_nav(&token, &target, &parent_sub);
                return Html(render_file_preview_html(
                    &token,
                    &subpath,
                    &raw_url,
                    prev_url.as_deref(),
                    next_url.as_deref(),
                    Some(&parent_url),
                ))
                .into_response();
            }
            (StatusCode::NOT_FOUND, "Not found").into_response()
        }
        ShareMode::Port => (StatusCode::BAD_REQUEST, "Use port preview URL").into_response(),
    }
}

fn compute_sibling_nav(
    token: &str,
    target_file: &Path,
    parent_sub: &str,
) -> (Option<String>, Option<String>) {
    let Some(parent_dir) = target_file.parent() else {
        return (None, None);
    };
    let Some(curr_name) = target_file.file_name().and_then(|s| s.to_str()) else {
        return (None, None);
    };
    let mut files: Vec<String> = std::fs::read_dir(parent_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    files.sort_by_key(|a| a.to_lowercase());
    let Some(pos) = files.iter().position(|n| n == curr_name) else {
        return (None, None);
    };
    let make_url = |name: &str| {
        if parent_sub.is_empty() {
            format!("/share/{}/{}", token, urlencoding_segment(name))
        } else {
            format!(
                "/share/{}/{}/{}",
                token,
                parent_sub.trim_matches('/'),
                urlencoding_segment(name)
            )
        }
    };
    let prev = if pos > 0 {
        Some(make_url(&files[pos - 1]))
    } else {
        None
    };
    let next = if pos + 1 < files.len() {
        Some(make_url(&files[pos + 1]))
    } else {
        None
    };
    (prev, next)
}

/// Zero-token out-of-band HTTP binary upload endpoint (`POST /share/{token}/upload?filename=...`).
async fn handle_share_upload(
    State(state): State<Arc<AppState>>,
    AxumPath(token): AxumPath<String>,
    Query(q): Query<ShareQuery>,
    extensions: http::Extensions,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    {
        let cfg = state.config.read().await;
        if check_kill_switch(&cfg).is_err() {
            return (StatusCode::SERVICE_UNAVAILABLE, "Kill switch active").into_response();
        }
        if cfg.security.mode == SecurityMode::Readonly {
            return (
                StatusCode::FORBIDDEN,
                "Upload blocked while server is in global readonly mode",
            )
                .into_response();
        }
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            &headers,
            &peer_ip,
        )
        .is_err()
        {
            return (StatusCode::FORBIDDEN, "Host not allowed").into_response();
        }
    }
    let Some(entry) = state.expose.get_by_token(&token) else {
        return (StatusCode::NOT_FOUND, "Share not found or expired").into_response();
    };
    if !entry.allow_upload {
        return (StatusCode::FORBIDDEN, "Upload not enabled for this share").into_response();
    }
    if body.len() > MAX_OUT_OF_BAND_UPLOAD_BYTES {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Upload exceeds 100MB limit").into_response();
    }
    let Some(root) = entry.abs_path.as_ref() else {
        return (StatusCode::BAD_REQUEST, "Not a filesystem share").into_response();
    };
    let canon_root = match dunce::canonicalize(root) {
        Ok(p) => p,
        Err(_) => return (StatusCode::NOT_FOUND, "Share target missing").into_response(),
    };
    let target_path = if canon_root.is_dir() {
        let raw_name = q
            .filename
            .as_deref()
            .or_else(|| headers.get("x-filename").and_then(|v| v.to_str().ok()))
            .unwrap_or("uploaded.bin");
        if raw_name.contains('\0') || raw_name.contains(':') {
            return (StatusCode::BAD_REQUEST, "Invalid filename").into_response();
        }
        let clean = match sanitize_subpath(raw_name) {
            Ok(p) if !p.as_os_str().is_empty() => p,
            _ => return (StatusCode::BAD_REQUEST, "Invalid filename").into_response(),
        };
        if clean.components().any(|c| {
            matches!(c, Component::Normal(seg) if seg.to_string_lossy().eq_ignore_ascii_case(".git"))
        }) {
            return (StatusCode::FORBIDDEN, "Writing into .git is forbidden").into_response();
        }
        let joined = canon_root.join(&clean);
        // Reject existing or dangling symlinks at target path before resolving ancestors
        if let Ok(meta) = std::fs::symlink_metadata(&joined) {
            if meta.file_type().is_symlink() {
                return (
                    StatusCode::FORBIDDEN,
                    "Symlink upload destination is forbidden",
                )
                    .into_response();
            }
        }
        // Verify nearest existing ancestor cannot symlink-escape out of canon_root
        let mut ancestor = joined.as_path();
        while !ancestor.exists() {
            if let Ok(meta) = std::fs::symlink_metadata(ancestor) {
                if meta.file_type().is_symlink() {
                    return (
                        StatusCode::FORBIDDEN,
                        "Symlink in upload destination is forbidden",
                    )
                        .into_response();
                }
            }
            match ancestor.parent() {
                Some(p) => ancestor = p,
                None => {
                    return (StatusCode::FORBIDDEN, "Invalid upload destination").into_response()
                }
            }
        }
        match dunce::canonicalize(ancestor) {
            Ok(canon_anc) if canon_anc.starts_with(&canon_root) => {}
            _ => return (StatusCode::FORBIDDEN, "Path escapes share root").into_response(),
        }
        if is_mcpignored(&canon_root, &joined, false) {
            return (StatusCode::FORBIDDEN, "Target path excluded by .mcpignore").into_response();
        }
        joined
    } else {
        canon_root.clone()
    };
    if let Some(parent) = target_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    match tokio::fs::write(&target_path, &body).await {
        Ok(_) => {
            entry.hits.fetch_add(1, Ordering::Relaxed);
            let sha = crate::fs_undo::sha256_bytes_hex(&body);
            (
                StatusCode::OK,
                axum::Json(serde_json::json!({
                    "ok": true,
                    "bytes": body.len(),
                    "sha256": sha,
                    "saved_name": target_path.file_name().and_then(|s| s.to_str()).unwrap_or("")
                })),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Upload write failed: {}", e),
        )
            .into_response(),
    }
}

pub fn expose_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/share/{token}", get(handle_share_root))
        .route("/share/{token}/", get(handle_share_root))
        .route(
            "/share/{token}/upload",
            post(handle_share_upload).layer(DefaultBodyLimit::max(MAX_OUT_OF_BAND_UPLOAD_BYTES)),
        )
        .route("/share/{token}/{*subpath}", get(handle_share_subpath))
        .with_state(state)
}

pub fn resolve_share_target(
    ws_root: &Path,
    rel_path: &str,
    mode: ShareMode,
) -> Result<(PathBuf, String)> {
    let clean = sanitize_subpath(rel_path)?;
    let candidate = if clean.as_os_str().is_empty() {
        ws_root.to_path_buf()
    } else {
        ws_root.join(&clean)
    };
    let canon_ws = dunce::canonicalize(ws_root)?;
    let canon = dunce::canonicalize(&candidate)
        .map_err(|_| anyhow!("SHARE_PATH_NOT_FOUND: '{}' does not exist", rel_path))?;
    if !canon.starts_with(&canon_ws) {
        bail!(
            "PATH_TRAVERSAL_BLOCKED: '{}' escapes workspace root",
            rel_path
        );
    }
    match mode {
        ShareMode::File if !canon.is_file() => bail!("EXPECTED_FILE: '{}' is not a file", rel_path),
        ShareMode::Folder | ShareMode::Site if !canon.is_dir() => {
            bail!("EXPECTED_DIR: '{}' is not a directory", rel_path)
        }
        _ => {}
    }
    let norm_rel = canon
        .strip_prefix(&canon_ws)
        .unwrap_or(&canon)
        .to_string_lossy()
        .replace('\\', "/");
    Ok((canon, norm_rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_http_ranges_accurately() {
        assert_eq!(parse_http_range(None, 100), Ok(None));
        assert_eq!(parse_http_range(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
        assert_eq!(parse_http_range(Some("bytes=50-"), 100), Ok(Some((50, 99))));
        assert_eq!(parse_http_range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(
            parse_http_range(Some("bytes=50-500"), 100),
            Ok(Some((50, 99)))
        );
        assert!(parse_http_range(Some("bytes=100-120"), 100).is_err());
        assert!(parse_http_range(Some("bytes=20-10"), 100).is_err());
    }

    #[tokio::test]
    async fn serves_http_206_partial_content() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("sample.bin");
        std::fs::write(&file, b"0123456789ABCDEF").unwrap();

        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::RANGE, HeaderValue::from_static("bytes=4-9"));
        let resp = serve_file_with_range(&file, &hdrs, false).await;
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            resp.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 4-9/16"
        );
        assert_eq!(resp.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"456789");
    }

    #[tokio::test]
    async fn streams_directory_as_valid_zip() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hello world").unwrap();
        std::fs::create_dir_all(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/b.txt"), "nested content").unwrap();

        let resp = stream_directory_as_zip(dir.path().to_path_buf(), "demo");
        assert_eq!(resp.status(), StatusCode::OK);
        let zip_bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap();
        let cursor = std::io::Cursor::new(zip_bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        assert_eq!(archive.len(), 2);
        let mut content = String::new();
        archive
            .by_name("sub/b.txt")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "nested content");
    }
}
