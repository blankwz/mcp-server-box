use super::exec::tool_shell_exec;
use super::tasks::infer_active_task_id;
use super::{arg_bool, arg_str, arg_u64, workspace_arg};
use crate::security::{
    check_workspace_access, format_bounded_output, is_mcpignored, resolve_workspace_path,
    truncate_output, AuthenticatedClient,
};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ignore::WalkBuilder;
use regex::Regex;
use rmcp::model::{Content, JsonObject};
use serde_json::json;
use sha2::Digest;
use similar::TextDiff;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub(super) async fn tool_fs_tree(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let max_depth = arg_u64(args, "max_depth").unwrap_or(3).clamp(1, 10) as usize;
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    if !resolved.abs_path.is_dir() {
        bail!("path '{}' is not a directory", rel);
    }

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&resolved.abs_path);
        builder
            .max_depth(Some(max_depth))
            .hidden(false)
            .git_ignore(true)
            .add_custom_ignore_filename(".mcpignore");

        let mut budget = crate::fs_budget::FsWalkBudget::default_budget(None);
        let mut lines = Vec::new();
        for entry in builder.build().flatten() {
            let p = entry.path();
            if p == resolved.abs_path {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if !budget.record_entry(is_dir) {
                let reason = budget
                    .truncate_reason()
                    .map(|r| r.as_str())
                    .unwrap_or("budget_exceeded");
                lines.push(format!(
                    "... [walk budget truncated: reason={}, scanned_entries={}, scanned_dirs={}]",
                    reason,
                    budget.scanned_entries(),
                    budget.scanned_dirs()
                ));
                break;
            }
            if is_mcpignored(&resolved.root, p, is_dir) {
                continue;
            }
            let rel_display = p
                .strip_prefix(&resolved.abs_path)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            if is_dir {
                lines.push(format!("{}/", rel_display));
            } else {
                lines.push(rel_display);
            }
            if lines.len() >= 1000 {
                lines.push("... [tree entry limit reached: 1000]".to_string());
                break;
            }
        }
        lines.sort();
        Ok(lines.join("\n"))
    })
    .await?
}

fn detect_inline_media_mime_strict(bytes: &[u8]) -> Option<&'static str> {
    // PDF: %PDF-
    if bytes.len() >= 5 && &bytes[..5] == b"%PDF-" {
        return Some("application/pdf");
    }
    // WAV: RIFF....WAVE
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    // MP3: ID3 tag or MPEG audio frame sync (0xFF 0xFB / 0xF3 / 0xF2)
    if bytes.len() >= 3 && &bytes[..3] == b"ID3" {
        return Some("audio/mpeg");
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && matches!(bytes[1], 0xFB | 0xF3 | 0xF2) {
        return Some("audio/mpeg");
    }
    None
}

pub(super) async fn tool_fs_read(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    const MAX_INLINE_MEDIA_BYTES: usize = 5 * 1024 * 1024;
    const DEFAULT_BYTE_PAGE: usize = 46_080;
    const MAX_BYTE_PAGE: usize = 262_144;
    const MAX_LINES_PER_BYTE_PAGE: usize = 800;

    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let tail_lines = arg_u64(args, "tail_lines").map(|v| v.clamp(1, 2000) as usize);
    let byte_offset_arg = args
        .get("byte_offset")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let bytes = tokio::fs::read(&resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    // 1a. Magic-byte multimodal image detection (PNG / JPEG / GIF / WebP)
    if let Some(mime) = detect_image_mime_strict(&bytes) {
        if bytes.len() <= MAX_INLINE_MEDIA_BYTES {
            let b64 = STANDARD.encode(&bytes);
            return Ok(vec![
                Content::image(b64, mime),
                Content::text(format!(
                    "Image '{}' ({}, {} bytes; auto-detected by magic bytes)",
                    resolved.rel_path,
                    mime,
                    bytes.len()
                )),
            ]);
        } else {
            return Ok(vec![Content::text(format!(
                "Binary image '{}' ({}, {} bytes) exceeds 5MB inline limit.",
                resolved.rel_path,
                mime,
                bytes.len()
            ))]);
        }
    }

    // 1b. Magic-byte multimodal PDF / Audio (MP3, WAV) detection
    if let Some(mime) = detect_inline_media_mime_strict(&bytes) {
        if bytes.len() <= MAX_INLINE_MEDIA_BYTES {
            let b64 = STANDARD.encode(&bytes);
            let uri = format!(
                "mcpbox://workspace/{}/{}",
                resolved.workspace_name, resolved.rel_path
            );
            let kind_label = if mime.starts_with("audio/") {
                "Audio"
            } else {
                "Document"
            };
            return Ok(vec![
                Content::resource(rmcp::model::ResourceContents::BlobResourceContents {
                    uri,
                    mime_type: Some(mime.to_string()),
                    blob: b64,
                    meta: None,
                }),
                Content::text(format!(
                    "{} '{}' ({}, {} bytes; auto-detected by magic bytes)",
                    kind_label,
                    resolved.rel_path,
                    mime,
                    bytes.len()
                )),
            ]);
        } else {
            return Ok(vec![Content::text(format!(
                "Binary media '{}' ({}, {} bytes) exceeds 5MB inline limit.",
                resolved.rel_path,
                mime,
                bytes.len()
            ))]);
        }
    }

    // 2. Non-UTF8 or NUL-containing binary file guard (avoid dumping garbage to Gemini)
    let sample_len = bytes.len().min(8192);
    let has_nul = bytes[..sample_len].contains(&0);
    let content = match String::from_utf8(bytes) {
        Ok(text) if !has_nul => text,
        Ok(text) => {
            let size = text.len();
            let mime = mime_guess::from_path(&resolved.abs_path)
                .first_or_octet_stream()
                .to_string();
            return Ok(vec![Content::text(format!(
                "Binary file '{}' ({}, {} bytes) is not readable as UTF-8 text.",
                resolved.rel_path, mime, size
            ))]);
        }
        Err(e) => {
            let raw = e.into_bytes();
            let mime = mime_guess::from_path(&resolved.abs_path)
                .first_or_octet_stream()
                .to_string();
            let magic_hex: String = raw
                .iter()
                .take(12)
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(vec![Content::text(format!(
                "Binary file '{}' ({}, {} bytes, magic=[{}]) is not readable as UTF-8 text.",
                resolved.rel_path,
                mime,
                raw.len(),
                magic_hex
            ))]);
        }
    };

    let cfg_max_bytes = state.config.read().await.security.max_output_bytes;

    // 3. UTF-8 safe byte_offset paginated mode (handles minified/long single-line files cleanly)
    if let Some(raw_offset) = byte_offset_arg {
        let total_bytes = content.len();
        let page_budget = arg_u64(args, "max_bytes")
            .map(|v| (v as usize).clamp(1024, MAX_BYTE_PAGE))
            .unwrap_or(DEFAULT_BYTE_PAGE)
            .min(cfg_max_bytes.max(1024));
        if raw_offset >= total_bytes {
            return Ok(vec![Content::text(format!(
                "# {} (byte_offset {} >= total {} bytes; EOF)\n",
                resolved.rel_path, raw_offset, total_bytes
            ))]);
        }
        let mut start = raw_offset;
        while start < total_bytes && !content.is_char_boundary(start) {
            start += 1;
        }
        let mut end = start.saturating_add(page_budget).min(total_bytes);
        while end > start && !content.is_char_boundary(end) {
            end -= 1;
        }
        // Also cap at MAX_LINES_PER_BYTE_PAGE lines per page
        let mut chunk = &content[start..end];
        let mut line_count = 0usize;
        let mut line_capped_end = end;
        for (rel_idx, ch) in chunk.char_indices() {
            if ch == '\n' {
                line_count += 1;
                if line_count >= MAX_LINES_PER_BYTE_PAGE {
                    line_capped_end = start + rel_idx + 1;
                    break;
                }
            }
        }
        end = line_capped_end;
        chunk = &content[start..end];

        let mut out = format!(
            "# {} (bytes {}-{} of {})\n{}",
            resolved.rel_path, start, end, total_bytes, chunk
        );
        if !out.ends_with('\n') {
            out.push('\n');
        }
        if end < total_bytes {
            out.push_str(&format!(
                "... [truncated at byte {} of {}; pass byte_offset={} to continue]\n",
                end, total_bytes, end
            ));
        }
        return Ok(vec![Content::text(out)]);
    }

    let max_bytes = cfg_max_bytes;
    let all_lines: Vec<&str> = content.lines().collect();
    let total = all_lines.len();
    let (start_idx, end_idx) = if let Some(tail) = tail_lines {
        (total.saturating_sub(tail), total)
    } else if let Some(neg) = args
        .get("start_line")
        .and_then(|v| v.as_i64())
        .filter(|n| *n < 0)
    {
        let tail = neg.unsigned_abs().clamp(1, 2000) as usize;
        (total.saturating_sub(tail), total)
    } else {
        let start_line = arg_u64(args, "start_line").unwrap_or(1).max(1) as usize;
        let end_line = arg_u64(args, "end_line")
            .unwrap_or((start_line + 199) as u64)
            .max(start_line as u64) as usize;
        ((start_line - 1).min(total), end_line.min(total))
    };

    let mut out = format!(
        "# {} (lines {}-{} of {})\n",
        resolved.rel_path,
        if total == 0 { 0 } else { start_idx + 1 },
        end_idx,
        total
    );
    for (i, line) in all_lines[start_idx..end_idx].iter().enumerate() {
        out.push_str(&format!("{:>5} | {}\n", start_idx + i + 1, line));
    }
    Ok(vec![Content::text(truncate_output(out, max_bytes))])
}

pub(super) async fn tool_fs_read_batch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
    max_bytes: usize,
) -> Result<String> {
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

    let ws = workspace_arg(args);
    let paths_arr = args.get("paths").and_then(|v| v.as_array());
    let slices_arr = args.get("slices").and_then(|v| v.as_array());

    if paths_arr.is_none() && slices_arr.is_none() {
        bail!("missing required parameter: provide 'paths' and/or 'slices'");
    }

    let max_lines = arg_u64(args, "max_lines_per_file")
        .unwrap_or(200)
        .clamp(1, 2000) as usize;

    struct ReadReq {
        raw_rel: String,
        start_line: usize,
        end_line: usize,
        is_slice: bool,
        resolved: Result<crate::security::ResolvedPath>,
    }

    let mut reqs: Vec<ReadReq> = Vec::new();
    {
        let cfg = state.config.read().await;
        if let Some(paths_val) = paths_arr {
            if paths_val.len() > 10 {
                bail!(
                    "BATCH_LIMIT_EXCEEDED: 'paths' supports at most 10 files per call (got {})",
                    paths_val.len()
                );
            }
            for item in paths_val {
                let Some(rel) = item.as_str() else {
                    continue;
                };
                reqs.push(ReadReq {
                    raw_rel: rel.to_string(),
                    start_line: 1,
                    end_line: max_lines,
                    is_slice: false,
                    resolved: resolve_workspace_path(&cfg, ws, rel, false),
                });
            }
        }
        if let Some(slices_val) = slices_arr {
            if slices_val.len() > 30 {
                bail!(
                    "BATCH_LIMIT_EXCEEDED: 'slices' supports at most 30 slices per call (got {})",
                    slices_val.len()
                );
            }
            for (idx, item) in slices_val.iter().enumerate() {
                let Some(obj) = item.as_object() else {
                    bail!("slices[{}] must be an object", idx);
                };
                let rel = obj
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| anyhow!("slices[{}] missing required 'path'", idx))?;
                let start_line = obj
                    .get("start_line")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .max(1) as usize;
                let default_end = start_line.saturating_add(199);
                let end_line = obj
                    .get("end_line")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize)
                    .unwrap_or(default_end)
                    .max(start_line)
                    .min(start_line.saturating_add(1999));
                reqs.push(ReadReq {
                    raw_rel: rel.to_string(),
                    start_line,
                    end_line,
                    is_slice: true,
                    resolved: resolve_workspace_path(&cfg, ws, rel, false),
                });
            }
        }
    }

    if reqs.is_empty() {
        bail!("'paths' or 'slices' must contain at least 1 valid entry");
    }

    // Deduplicate physical disk reads across all requested paths/slices and execute concurrently
    let mut unique_paths: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for r in &reqs {
        if let Ok(ref res) = r.resolved {
            if seen.insert(res.abs_path.clone()) {
                unique_paths.push(res.abs_path.clone());
            }
        }
    }

    let mut read_handles = Vec::with_capacity(unique_paths.len());
    for abs in unique_paths {
        read_handles.push(tokio::spawn(async move {
            let res = tokio::fs::read_to_string(&abs)
                .await
                .map(Arc::new)
                .map_err(|e| e.to_string());
            (abs, res)
        }));
    }

    let mut file_cache: HashMap<PathBuf, std::result::Result<Arc<String>, String>> =
        HashMap::with_capacity(read_handles.len());
    for handle in read_handles {
        if let Ok((abs, res)) = handle.await {
            if res.is_ok() {
                state.mark_file_read(token_name, &abs).await;
            }
            file_cache.insert(abs, res);
        }
    }

    let mut out = String::new();
    for req in reqs {
        match req.resolved {
            Ok(res) => match file_cache.get(&res.abs_path) {
                Some(Ok(content)) => {
                    let lines: Vec<&str> = content.lines().collect();
                    let total = lines.len();
                    let start_idx = req.start_line.saturating_sub(1).min(total);
                    let end_idx = req.end_line.min(total);
                    let display_start = if total == 0 || start_idx >= end_idx {
                        0
                    } else {
                        start_idx + 1
                    };
                    out.push_str(&format!(
                        "=== {} (lines {}-{} of {}) ===\n",
                        res.rel_path, display_start, end_idx, total
                    ));
                    for (i, line) in lines[start_idx..end_idx].iter().enumerate() {
                        out.push_str(&format!("{:>5} | {}\n", start_idx + i + 1, line));
                    }
                    if !req.is_slice && total > end_idx {
                        out.push_str(&format!("... ({} more lines omitted)\n", total - end_idx));
                    }
                    out.push('\n');
                }
                Some(Err(e)) => {
                    out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", req.raw_rel, e));
                }
                None => {
                    out.push_str(&format!(
                        "=== {} [ERROR: read task cancelled] ===\n\n",
                        req.raw_rel
                    ));
                }
            },
            Err(e) => {
                out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", req.raw_rel, e));
            }
        }
        if out.len() >= max_bytes {
            break;
        }
    }
    Ok(truncate_output(out, max_bytes))
}

pub(super) async fn tool_fs_read_image(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let meta = tokio::fs::metadata(&resolved.abs_path).await?;
    if !meta.is_file() {
        bail!("'{}' is not a file", resolved.rel_path);
    }
    if meta.len() > MAX_IMAGE_BYTES {
        bail!(
            "IMAGE_TOO_LARGE: '{}' is {} bytes (limit is 5MB)",
            resolved.rel_path,
            meta.len()
        );
    }
    let bytes = tokio::fs::read(&resolved.abs_path).await?;
    let mime = detect_image_mime(&resolved.abs_path, &bytes).ok_or_else(|| {
        anyhow!("UNSUPPORTED_IMAGE: only PNG, JPEG, WebP, and GIF images are supported")
    })?;
    let info = crate::transfer::inspect_image_metadata(&bytes, mime);
    let b64 = STANDARD.encode(&bytes);
    let meta_json = serde_json::to_string_pretty(&json!({
        "path": resolved.rel_path,
        "workspace": resolved.workspace_name,
        "mime": info.mime,
        "format": info.format,
        "width": info.width,
        "height": info.height,
        "color_mode": info.color_mode,
        "size_bytes": info.size_bytes,
        "sha256": info.sha256,
    }))?;
    Ok(vec![Content::image(b64, mime), Content::text(meta_json)])
}

pub(super) async fn tool_fs_create_transfer_url(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let mode_str = arg_str(args, "mode")
        .ok_or_else(|| anyhow!("missing required parameter 'mode' ('download' or 'upload')"))?
        .trim()
        .to_ascii_lowercase();
    let mode = match mode_str.as_str() {
        "download" => crate::transfer::TransferMode::Download,
        "upload" => crate::transfer::TransferMode::Upload,
        other => bail!(
            "INVALID_ARGS: mode must be 'download' or 'upload' (got '{}')",
            other
        ),
    };

    let (transfer_cfg, resolved) = {
        let cfg = state.config.read().await;
        if !cfg.transfer.enabled {
            bail!("TRANSFER_DISABLED: presigned transfer URLs are disabled in server config");
        }
        if mode == crate::transfer::TransferMode::Upload {
            if cfg.security.mode == crate::config::SecurityMode::Readonly {
                bail!("READONLY_MODE: upload transfer URLs are blocked in global readonly mode");
            }
            if !cfg.is_tool_enabled_for_policy(&client.policy_id, "fs_write") {
                bail!(
                    "POLICY_DENIED: policy '{}' does not permit write/upload operations",
                    client.policy_id
                );
            }
        }
        let require_write = mode == crate::transfer::TransferMode::Upload;
        let res = resolve_workspace_path(&cfg, ws, rel, require_write)?;
        (cfg.transfer.clone(), res)
    };

    if mode == crate::transfer::TransferMode::Download {
        let meta = tokio::fs::metadata(&resolved.abs_path)
            .await
            .map_err(|_| anyhow!("NOT_FOUND: '{}' does not exist", resolved.rel_path))?;
        if !meta.is_file() {
            bail!(
                "INVALID_PATH: '{}' is not a regular file",
                resolved.rel_path
            );
        }
    }

    let ttl_secs = arg_u64(args, "ttl_secs")
        .unwrap_or(transfer_cfg.default_ttl_secs)
        .clamp(30, 900);
    let max_uses = arg_u64(args, "max_uses").unwrap_or(1).clamp(1, 10) as u32;
    let server_max_upload = transfer_cfg
        .max_upload_bytes
        .clamp(1024 * 1024, 500 * 1024 * 1024);
    let max_bytes = arg_u64(args, "max_bytes")
        .map(|n| n.clamp(1, server_max_upload))
        .unwrap_or(server_max_upload);
    let expected_sha256 = arg_str(args, "expected_sha256")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref sha) = expected_sha256 {
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("INVALID_ARGS: expected_sha256 must be a 64-character hex string");
        }
    }
    let allowed_extensions: Vec<String> = args
        .get("allowed_extensions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    if mode == crate::transfer::TransferMode::Upload {
        if !allowed_extensions.is_empty() {
            let norm_exts: Vec<String> = allowed_extensions
                .iter()
                .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect();
            let target_ext = resolved
                .abs_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !norm_exts.is_empty() && !norm_exts.iter().any(|e| e == &target_ext) {
                bail!(
                    "EXTENSION_NOT_ALLOWED: target path '{}' has extension '.{}' not in allowed_extensions {:?}",
                    resolved.rel_path,
                    target_ext,
                    norm_exts
                );
            }
        }
        if resolved.abs_path.exists() && !overwrite {
            bail!(
                "FILE_EXISTS: '{}' already exists and overwrite=false",
                resolved.rel_path
            );
        }
    }

    let (ticket, sig) = state
        .transfer
        .issue_ticket(crate::transfer::IssueTicketParams {
            mode,
            workspace: resolved.workspace_name.clone(),
            rel_path: resolved.rel_path.clone(),
            token_name: client.token_name.clone(),
            ttl_secs,
            max_uses,
            max_bytes,
            expected_sha256,
            allowed_extensions,
            overwrite,
        });

    let base_url = crate::transfer::resolve_transfer_base_url(state).await;
    let endpoint = match mode {
        crate::transfer::TransferMode::Download => "download",
        crate::transfer::TransferMode::Upload => "upload",
    };
    let url = format!(
        "{}/api/transfer/{}?nonce={}&exp={}&sig={}",
        base_url, endpoint, ticket.nonce, ticket.exp, sig
    );

    let method = match mode {
        crate::transfer::TransferMode::Download => "GET",
        crate::transfer::TransferMode::Upload => "PUT (or POST)",
    };

    Ok(serde_json::to_string_pretty(&json!({
        "url": url,
        "method": method,
        "mode": mode.as_str(),
        "workspace": ticket.workspace,
        "path": ticket.rel_path,
        "expires_at_unix": ticket.exp,
        "ttl_secs": ttl_secs,
        "max_uses": ticket.max_uses,
        "max_bytes": ticket.max_bytes,
        "overwrite": ticket.overwrite,
        "allowed_extensions": ticket.allowed_extensions,
        "expected_sha256": ticket.expected_sha256,
    }))?)
}

pub(super) async fn tool_fs_write_binary(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let data_b64 = arg_str(args, "data_base64")
        .ok_or_else(|| anyhow!("missing required parameter 'data_base64'"))?;
    let mode = arg_str(args, "mode")
        .unwrap_or("overwrite")
        .trim()
        .to_ascii_lowercase();
    if !matches!(mode.as_str(), "overwrite" | "append") {
        bail!("INVALID_ARGS: mode must be 'overwrite' or 'append'");
    }
    let finalize = arg_bool(args, "finalize").unwrap_or(true);
    let expected_sha256 = arg_str(args, "expected_sha256")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let (max_chunk_b64, max_upload_bytes, resolved) = {
        let cfg = state.config.read().await;
        let max_chunk = cfg
            .transfer
            .max_chunk_base64_bytes
            .clamp(65_536, 8 * 1024 * 1024);
        let max_total = cfg
            .transfer
            .max_upload_bytes
            .clamp(1024 * 1024, 500 * 1024 * 1024);
        let res = resolve_workspace_path(&cfg, ws, rel, true)?;
        (max_chunk, max_total, res)
    };

    let cleaned_b64: String = data_b64.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned_b64.len() > max_chunk_b64 {
        bail!(
            "CHUNK_TOO_LARGE: data_base64 is {} bytes (limit {} bytes per call). Split into smaller chunks with mode='append' and finalize=false/true, or use fs_create_transfer_url.",
            cleaned_b64.len(),
            max_chunk_b64
        );
    }

    let chunk_bytes = STANDARD
        .decode(&cleaned_b64)
        .map_err(|e| anyhow!("INVALID_BASE64: failed to decode data_base64 ({})", e))?;

    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    let parent = resolved
        .abs_path
        .parent()
        .ok_or_else(|| anyhow!("INVALID_PATH: target path has no parent directory"))?;
    tokio::fs::create_dir_all(parent).await?;

    let fname = resolved
        .abs_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("INVALID_PATH: missing filename"))?;
    let staging_path = parent.join(format!(".{}.mcpbox.part", fname));

    // Reject pre-existing symlink at staging_path to prevent symlink write escape
    if let Ok(meta) = tokio::fs::symlink_metadata(&staging_path).await {
        if meta.file_type().is_symlink() {
            bail!(
                "SYMLINK_BLOCKED: staging path '{}' is a symbolic link",
                staging_path.display()
            );
        }
    }

    if mode == "overwrite" {
        if (chunk_bytes.len() as u64) > max_upload_bytes {
            bail!(
                "UPLOAD_TOO_LARGE: file exceeds max_upload_bytes ({} bytes)",
                max_upload_bytes
            );
        }
        atomic_write_bytes(&staging_path, &chunk_bytes).await?;
    } else {
        let existing_len = tokio::fs::metadata(&staging_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if existing_len.saturating_add(chunk_bytes.len() as u64) > max_upload_bytes {
            bail!(
                "UPLOAD_TOO_LARGE: staged file would exceed max_upload_bytes ({} bytes)",
                max_upload_bytes
            );
        }
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&staging_path)
            .await?;
        tokio::io::AsyncWriteExt::write_all(&mut f, &chunk_bytes).await?;
        tokio::io::AsyncWriteExt::flush(&mut f).await?;
    }

    let staged_len = tokio::fs::metadata(&staging_path).await?.len();

    if !finalize {
        return Ok(serde_json::to_string_pretty(&json!({
            "finalized": false,
            "workspace": resolved.workspace_name,
            "path": resolved.rel_path,
            "chunk_bytes": chunk_bytes.len(),
            "staged_bytes": staged_len,
        }))?);
    }

    // Stream-compute SHA-256 of completed staging file in 64 KiB chunks (O(1) RAM)
    let (actual_sha256, final_size) = {
        let mut f = tokio::fs::File::open(&staging_path).await?;
        let mut hasher = sha2::Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = tokio::io::AsyncReadExt::read(&mut f, &mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total = total.saturating_add(n as u64);
        }
        (hex::encode(hasher.finalize()), total)
    };
    if let Some(ref exp) = expected_sha256 {
        if !crate::crypto::ct_eq(actual_sha256.as_bytes(), exp.as_bytes()) {
            let _ = tokio::fs::remove_file(&staging_path).await;
            bail!(
                "SHA256_MISMATCH: expected '{}', got '{}' (staging file cleaned up)",
                exp,
                actual_sha256
            );
        }
    }

    let existed = resolved.abs_path.exists();
    let mut snapshot_id: Option<i64> = None;
    if existed {
        if let Ok(meta) = tokio::fs::metadata(&resolved.abs_path).await {
            if meta.len() <= 2 * 1024 * 1024 {
                if let Ok(orig) = tokio::fs::read(&resolved.abs_path).await {
                    let batch_id = uuid::Uuid::new_v4().to_string();
                    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
                    if let Ok(sid) = state
                        .db
                        .insert_snapshot_with_task_async(
                            &batch_id,
                            token_name,
                            &resolved.workspace_name,
                            &resolved.rel_path,
                            &resolved.abs_path.to_string_lossy(),
                            "write_binary",
                            true,
                            Some(&orig),
                            &task_id,
                        )
                        .await
                    {
                        snapshot_id = Some(sid);
                    }
                }
            }
        }
    }

    crate::transfer::atomic_replace_file(&staging_path, &resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    Ok(serde_json::to_string_pretty(&json!({
        "finalized": true,
        "workspace": resolved.workspace_name,
        "path": resolved.rel_path,
        "size_bytes": final_size,
        "sha256": actual_sha256,
        "existed": existed,
        "snapshot_id": snapshot_id,
    }))?)
}

pub(super) async fn tool_fs_extract_zip(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let zip_rel = arg_str(args, "zip_path")
        .ok_or_else(|| anyhow!("missing required parameter 'zip_path'"))?;
    let dest_rel = arg_str(args, "dest_dir").unwrap_or(".");
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    let (zip_resolved, dest_resolved, sandbox_cfg, max_files, max_total_bytes) = {
        let cfg = state.config.read().await;
        let zr = resolve_workspace_path(&cfg, ws, zip_rel, true)?;
        let dr = resolve_workspace_path(&cfg, ws, dest_rel, true)?;
        let cap_files = cfg.transfer.max_zip_extract_files.clamp(1, 20_000);
        let cap_bytes = cfg
            .transfer
            .max_zip_extract_bytes
            .clamp(1024 * 1024, 2 * 1024 * 1024 * 1024);
        let mf = arg_u64(args, "max_files")
            .map(|n| (n as usize).clamp(1, cap_files))
            .unwrap_or(cap_files);
        let mb = arg_u64(args, "max_total_bytes")
            .map(|n| n.clamp(1, cap_bytes))
            .unwrap_or(cap_bytes);
        (zr, dr, cfg.security.sandbox.clone(), mf, mb)
    };

    let zip_abs = zip_resolved.abs_path.clone();
    if !zip_abs.is_file() {
        bail!(
            "NOT_FOUND: zip archive '{}' does not exist or is not a file",
            zip_resolved.rel_path
        );
    }
    let dest_abs = dest_resolved.abs_path.clone();
    let root_abs = dest_resolved.root.clone();

    let summary = tokio::task::spawn_blocking(move || {
        crate::transfer::extract_zip_safely_with_sandbox(
            &zip_abs,
            &dest_abs,
            &root_abs,
            &sandbox_cfg,
            overwrite,
            max_files,
            max_total_bytes,
        )
    })
    .await??;

    Ok(serde_json::to_string_pretty(&json!({
        "workspace": dest_resolved.workspace_name,
        "zip_path": zip_resolved.rel_path,
        "dest_dir": dest_resolved.rel_path,
        "file_count": summary.file_count,
        "total_bytes": summary.total_bytes,
        "files": summary.files,
    }))?)
}

fn detect_image_mime_strict(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn detect_image_mime(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    if let Some(m) = detect_image_mime_strict(bytes) {
        return Some(m);
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some("image/png"),
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
}

mod patch_helpers;
mod read_search;
mod write_ops;

use patch_helpers::SingleFileEditHunk;
pub use patch_helpers::{
    apply_eol_normalized_patch, apply_eol_normalized_patch_fuzzy, detect_eol, find_closest_context,
    normalize_lf, restore_eol,
};
pub(super) use read_search::{
    tool_fs_batch_search, tool_fs_find_files, tool_fs_quick_outline, tool_fs_search,
    tool_search_next, tool_search_start, tool_search_stop,
};
use write_ops::atomic_write_bytes;
pub(super) use write_ops::{
    tool_fs_apply_edits, tool_fs_delete, tool_fs_move, tool_fs_patch, tool_fs_rollback_batch,
    tool_fs_undo_edit, tool_fs_write,
};
