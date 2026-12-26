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

pub(super) async fn tool_fs_read(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    const MAX_INLINE_IMAGE_BYTES: usize = 5 * 1024 * 1024;
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let tail_lines = arg_u64(args, "tail_lines").map(|v| v.clamp(1, 2000) as usize);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let bytes = tokio::fs::read(&resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    // 1. Magic-byte multimodal image detection (PNG / JPEG / GIF / WebP)
    if let Some(mime) = detect_image_mime_strict(&bytes) {
        if bytes.len() <= MAX_INLINE_IMAGE_BYTES {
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

    let max_bytes = state.config.read().await.security.max_output_bytes;
    let all_lines: Vec<&str> = content.lines().collect();
    let total = all_lines.len();
    let (start_idx, end_idx) = if let Some(tail) = tail_lines {
        (total.saturating_sub(tail), total)
    } else if let Some(neg) = args.get("start_line").and_then(|v| v.as_i64()).filter(|n| *n < 0) {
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
    let ws = workspace_arg(args);
    let paths_val = args
        .get("paths")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'paths'"))?;
    if paths_val.is_empty() {
        bail!("'paths' must contain at least 1 file path");
    }
    if paths_val.len() > 10 {
        bail!("BATCH_LIMIT_EXCEEDED: 'paths' supports at most 10 files per call (got {})", paths_val.len());
    }
    let max_lines = arg_u64(args, "max_lines_per_file").unwrap_or(200).clamp(1, 2000) as usize;

    let mut out = String::new();
    for item in paths_val {
        let Some(rel) = item.as_str() else {
            continue;
        };
        let resolved = {
            let cfg = state.config.read().await;
            resolve_workspace_path(&cfg, ws, rel, false)
        };
        match resolved {
            Ok(res) => match tokio::fs::read_to_string(&res.abs_path).await {
                Ok(content) => {
                    state.mark_file_read(token_name, &res.abs_path).await;
                    let lines: Vec<&str> = content.lines().collect();
                    let total = lines.len();
                    let take_n = total.min(max_lines);
                    out.push_str(&format!(
                        "=== {} (lines 1-{} of {}) ===\n",
                        res.rel_path, take_n, total
                    ));
                    for (i, line) in lines[..take_n].iter().enumerate() {
                        out.push_str(&format!("{:>5} | {}\n", i + 1, line));
                    }
                    if total > take_n {
                        out.push_str(&format!("... ({} more lines omitted)\n", total - take_n));
                    }
                    out.push('\n');
                }
                Err(e) => {
                    out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", rel, e));
                }
            },
            Err(e) => {
                out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", rel, e));
            }
        }
        if out.len() >= max_bytes {
            break;
        }
    }
    Ok(out)
}

pub(super) async fn tool_fs_read_image(state: &Arc<AppState>, args: &JsonObject) -> Result<Vec<Content>> {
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
    let mime = detect_image_mime(&resolved.abs_path, &bytes)
        .ok_or_else(|| anyhow!("UNSUPPORTED_IMAGE: only PNG, JPEG, WebP, and GIF images are supported"))?;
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
    Ok(vec![
        Content::image(b64, mime),
        Content::text(meta_json),
    ])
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
        other => bail!("INVALID_ARGS: mode must be 'download' or 'upload' (got '{}')", other),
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
            bail!("INVALID_PATH: '{}' is not a regular file", resolved.rel_path);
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

    let (ticket, sig) = state.transfer.issue_ticket(crate::transfer::IssueTicketParams {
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
        let max_chunk = cfg.transfer.max_chunk_base64_bytes.clamp(65_536, 8 * 1024 * 1024);
        let max_total = cfg.transfer.max_upload_bytes.clamp(1024 * 1024, 500 * 1024 * 1024);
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
                    if let Ok(sid) = state.db.insert_snapshot_with_task(
                        &batch_id,
                        token_name,
                        &resolved.workspace_name,
                        &resolved.rel_path,
                        &resolved.abs_path.to_string_lossy(),
                        "write_binary",
                        true,
                        Some(&orig),
                        &task_id,
                    ) {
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

pub(super) async fn tool_fs_extract_zip(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let zip_rel = arg_str(args, "zip_path")
        .ok_or_else(|| anyhow!("missing required parameter 'zip_path'"))?;
    let dest_rel = arg_str(args, "dest_dir").unwrap_or(".");
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    let (zip_resolved, dest_resolved, max_files, max_total_bytes) = {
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
        (zr, dr, mf, mb)
    };

    let zip_abs = zip_resolved.abs_path.clone();
    if !zip_abs.is_file() {
        bail!("NOT_FOUND: zip archive '{}' does not exist or is not a file", zip_resolved.rel_path);
    }
    let dest_abs = dest_resolved.abs_path.clone();
    let root_abs = dest_resolved.root.clone();

    let summary = tokio::task::spawn_blocking(move || {
        crate::transfer::extract_zip_safely(
            &zip_abs,
            &dest_abs,
            &root_abs,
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

/// Detect dominant line ending style in a text file (`"\r\n"` vs `"\n"`).
pub fn detect_eol(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let lf_total = text.matches('\n').count();
    if crlf > 0 && crlf * 2 >= lf_total {
        "\r\n"
    } else {
        "\n"
    }
}

pub fn normalize_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

pub fn restore_eol(text_lf: &str, eol: &str) -> String {
    if eol == "\r\n" {
        text_lf.replace('\n', "\r\n")
    } else {
        text_lf.to_string()
    }
}

/// Apply one EOL-normalized replacement hunk and return `(updated_with_original_eol, occurrences, diff)`.
pub fn apply_eol_normalized_patch(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
) -> Result<(String, usize, String)> {
    let (updated, occ, diff, _) = apply_eol_normalized_patch_fuzzy(
        original,
        rel_path,
        old_str,
        new_str,
        replace_all,
        expected,
        false,
    )?;
    Ok((updated, occ, diff))
}

/// Apply one EOL-normalized replacement hunk with optional unique high-confidence fuzzy fallback (>= 90% similarity).
pub fn apply_eol_normalized_patch_fuzzy(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
    fuzzy: bool,
) -> Result<(String, usize, String, Option<f32>)> {
    let eol = detect_eol(original);
    let orig_lf = normalize_lf(original);
    let old_lf = normalize_lf(old_str);
    let new_lf = normalize_lf(new_str);

    let occurrences = orig_lf.matches(&old_lf).count();
    if occurrences == 0 {
        if fuzzy && !replace_all && expected.unwrap_or(1) == 1 {
            if let Some((start_line, end_line, score)) = find_unique_fuzzy_block(&orig_lf, &old_lf)
            {
                let mut lines: Vec<&str> = orig_lf.split('\n').collect();
                let had_trailing_nl = orig_lf.ends_with('\n');
                if had_trailing_nl {
                    lines.pop();
                }
                let replacement_lines: Vec<&str> = if new_lf.is_empty() {
                    Vec::new()
                } else {
                    new_lf.trim_end_matches('\n').split('\n').collect()
                };
                let mut rebuilt: Vec<&str> = Vec::with_capacity(lines.len());
                rebuilt.extend_from_slice(&lines[..start_line]);
                rebuilt.extend_from_slice(&replacement_lines);
                rebuilt.extend_from_slice(&lines[end_line..]);
                let mut updated_lf = rebuilt.join("\n");
                if had_trailing_nl {
                    updated_lf.push('\n');
                }
                let updated = restore_eol(&updated_lf, eol);
                let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
                    .unified_diff()
                    .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                    .to_string();
                return Ok((updated, 1, diff, Some(score)));
            }
        }
        if let Some(hint) = find_closest_context(&orig_lf, &old_lf) {
            bail!(
                "PATCH_FAILED: 'old_str' not found in '{}'.\n\n{}",
                rel_path,
                hint
            );
        }
        bail!("PATCH_FAILED: 'old_str' not found in '{}'", rel_path);
    }

    let expected_count = match (expected, replace_all) {
        (Some(n), _) => Some(n),
        (None, false) => Some(1),
        (None, true) => None,
    };
    if let Some(exp) = expected_count {
        if occurrences != exp {
            bail!(
                "PATCH_FAILED: expected {} replacement(s) in '{}', but found {} occurrence(s). Narrow 'old_str' with more surrounding context or pass expected_replacements={} / replace_all=true.",
                exp,
                rel_path,
                occurrences,
                occurrences
            );
        }
    }

    let updated_lf = if replace_all || expected_count.unwrap_or(1) > 1 {
        orig_lf.replace(&old_lf, &new_lf)
    } else {
        orig_lf.replacen(&old_lf, &new_lf, 1)
    };
    let updated = restore_eol(&updated_lf, eol);

    let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
        .unified_diff()
        .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
        .to_string();

    Ok((updated, occurrences, diff, None))
}

pub(super) async fn tool_fs_search(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern =
        arg_str(args, "pattern").ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let max_matches = arg_u64(args, "max_matches").unwrap_or(100).clamp(1, 500) as usize;
    let re = Regex::new(pattern).map_err(|e| anyhow!("invalid regex '{}': {}", pattern, e))?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&resolved.abs_path);
        builder
            .hidden(false)
            .git_ignore(true)
            .add_custom_ignore_filename(".mcpignore");

        let mut hits = Vec::new();
        for entry in builder.build().flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let p = entry.path();
            if is_mcpignored(&resolved.root, p, false) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
            }
            let Ok(content) = std::fs::read_to_string(p) else {
                continue;
            };
            let rel_file = p
                .strip_prefix(&resolved.root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            for (idx, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", rel_file, idx + 1, line));
                    if hits.len() >= max_matches {
                        break;
                    }
                }
            }
            if hits.len() >= max_matches {
                break;
            }
        }

        if hits.is_empty() {
            Ok("No matches found.".to_string())
        } else {
            Ok(hits.join("\n"))
        }
    })
    .await?
}

/// Locate a unique high-confidence fuzzy block (>= 90% similarity, >= 5% margin over 2nd best).
fn find_unique_fuzzy_block(original: &str, needle: &str) -> Option<(usize, usize, f32)> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() || needle_lines.len() > file_lines.len() {
        return None;
    }
    let window = needle_lines.len();
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut second_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            second_score = best_score;
            best_score = ratio;
            best_start = start;
        } else if ratio > second_score {
            second_score = ratio;
        }
    }
    if best_score >= 0.90 && (best_score - second_score) >= 0.05 {
        Some((best_start, best_start + window, best_score))
    } else {
        None
    }
}

/// Format inline character-level diff `{-expected-}{+actual+}` capped at 600 chars for diagnostics.
fn format_inline_char_diff(expected: &str, actual: &str) -> String {
    let diff = TextDiff::from_chars(expected, actual);
    let mut out = String::new();
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Equal => out.push_str(change.value()),
            similar::ChangeTag::Delete => {
                out.push_str("{-");
                out.push_str(change.value());
                out.push_str("-}");
            }
            similar::ChangeTag::Insert => {
                out.push_str("{+");
                out.push_str(change.value());
                out.push_str("+}");
            }
        }
        if out.len() > 600 {
            out.push_str("...(truncated)");
            break;
        }
    }
    out
}

/// Locate the closest matching snippet (with 1-based line numbers & char-level diff) in `original` for a failed `fs_patch`.
pub fn find_closest_context(original: &str, needle: &str) -> Option<String> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() {
        return None;
    }
    let window = needle_lines.len().min(file_lines.len());
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            best_score = ratio;
            best_start = start;
        }
    }
    if best_score < 0.25 {
        return None;
    }
    let ctx_start = best_start.saturating_sub(2);
    let ctx_end = (best_start + window + 2).min(file_lines.len());
    let mut snippet = format!(
        "Closest context (lines {}-{}, similarity {:.0}%):\n",
        ctx_start + 1,
        ctx_end,
        best_score * 100.0
    );
    for (i, line) in file_lines[ctx_start..ctx_end].iter().enumerate() {
        snippet.push_str(&format!("{:>5} | {}\n", ctx_start + i + 1, line));
    }
    let best_block = file_lines[best_start..best_start + window].join("\n");
    let char_diff = format_inline_char_diff(needle.trim_end_matches('\n'), &best_block);
    snippet.push_str(&format!(
        "\nCharacter diff ({{\\-expected-}}{{\\+actual+}}):\n{}\n",
        char_diff
    ));
    if best_score >= 0.90 {
        snippet.push_str("Tip: pass fuzzy=true to apply this high-confidence match automatically.");
    }
    Some(snippet)
}

struct SingleFileEditHunk {
    old_str: String,
    new_str: String,
    replace_all: bool,
    expected: Option<usize>,
    fuzzy: bool,
}

pub(super) async fn tool_fs_patch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;

    // Check whether multi-hunk `edits` array was provided (100% backward-compatible with old_str/new_str)
    let hunks: Vec<SingleFileEditHunk> = if let Some(edits_val) =
        args.get("edits").filter(|v| !v.is_null())
    {
        let arr = edits_val
            .as_array()
            .ok_or_else(|| anyhow!("'edits' must be an array of edit objects"))?;
        if arr.is_empty() {
            bail!("'edits' array must not be empty");
        }
        let mut parsed = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let obj = item
                .as_object()
                .ok_or_else(|| anyhow!("edits[{}] must be an object", idx))?;
            let old_s = obj
                .get("old_str")
                .or_else(|| obj.get("old_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing required 'old_str'", idx))?;
            let new_s = obj
                .get("new_str")
                .or_else(|| obj.get("new_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing required 'new_str'", idx))?;
            let rep_all = obj
                .get("replace_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let exp = obj
                .get("expected_replacements")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let hunk_fuzzy = obj
                .get("fuzzy")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| arg_bool(args, "fuzzy").unwrap_or(false));
            parsed.push(SingleFileEditHunk {
                old_str: old_s.to_string(),
                new_str: new_s.to_string(),
                replace_all: rep_all,
                expected: exp,
                fuzzy: hunk_fuzzy,
            });
        }
        parsed
    } else {
        let old_str = arg_str(args, "old_str")
            .or_else(|| arg_str(args, "old_text"))
            .ok_or_else(|| anyhow!("missing required parameter 'old_str' (or provide 'edits' array)"))?;
        let new_str = arg_str(args, "new_str")
            .or_else(|| arg_str(args, "new_text"))
            .ok_or_else(|| anyhow!("missing required parameter 'new_str' (or provide 'edits' array)"))?;
        let replace_all = arg_bool(args, "replace_all").unwrap_or(false);
        let expected = arg_u64(args, "expected_replacements").map(|v| v as usize);
        let fuzzy = arg_bool(args, "fuzzy").unwrap_or(false);
        vec![SingleFileEditHunk {
            old_str: old_str.to_string(),
            new_str: new_str.to_string(),
            replace_all,
            expected,
            fuzzy,
        }]
    };

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    let original = tokio::fs::read_to_string(&resolved.abs_path).await?;
    let eol = detect_eol(&original);
    let orig_lf = normalize_lf(&original);

    // All-or-Nothing sequential in-memory validation & dry-run before touching SQLite or disk
    let mut working_lf = orig_lf.clone();
    let mut total_occurrences = 0usize;
    let hunk_count = hunks.len();
    for (idx, hunk) in hunks.iter().enumerate() {
        let (next_lf, occ, _, _) = apply_eol_normalized_patch_fuzzy(
            &working_lf,
            &resolved.rel_path,
            &hunk.old_str,
            &hunk.new_str,
            hunk.replace_all,
            hunk.expected,
            hunk.fuzzy,
        )
        .map_err(|e| {
            if hunk_count > 1 {
                anyhow!("PATCH_FAILED (hunk #{} of {}): {}", idx + 1, hunk_count, e)
            } else {
                e
            }
        })?;
        working_lf = next_lf;
        total_occurrences += occ;
    }

    let updated = restore_eol(&working_lf, eol);
    let diff = TextDiff::from_lines(&orig_lf, &working_lf)
        .unified_diff()
        .header(
            &format!("a/{}", resolved.rel_path),
            &format!("b/{}", resolved.rel_path),
        )
        .to_string();

    // Snapshot original once before writing
    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "patch",
        true,
        Some(original.as_bytes()),
        &task_id,
    )?;

    let undo_cap = state.fs_undo.capture_before(&resolved.abs_path);
    atomic_write_bytes(&resolved.abs_path, updated.as_bytes()).await?;
    let edit_id = state.fs_undo.commit_after(
        undo_cap,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path,
        "fs_patch",
    );
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let edit_suffix = edit_id
        .as_deref()
        .map(|id| format!(", edit_id={}", id))
        .unwrap_or_default();
    if hunk_count > 1 {
        Ok(format!(
            "Patched '{}' (hunks={}, replacements={}, snapshot_id={}{})\n\n{}",
            resolved.rel_path, hunk_count, total_occurrences, snap_id, edit_suffix, diff
        ))
    } else {
        Ok(format!(
            "Patched '{}' (replacements={}, snapshot_id={}{})\n\n{}",
            resolved.rel_path, total_occurrences, snap_id, edit_suffix, diff
        ))
    }
}

pub(super) async fn tool_fs_write(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let content =
        arg_str(args, "content").ok_or_else(|| anyhow!("missing required parameter 'content'"))?;
    let force = arg_bool(args, "force").unwrap_or(false);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;

    let existed = resolved.abs_path.exists();
    if existed && !force && !state.has_read_file(token_name, &resolved.abs_path).await {
        bail!(
            "WRITE_GUARD: '{}' already exists and has not been read in this session. Call fs_read/fs_read_batch first (or prefer fs_patch), or pass force=true to overwrite.",
            resolved.rel_path
        );
    }

    let original_bytes = if existed {
        Some(tokio::fs::read(&resolved.abs_path).await?)
    } else {
        None
    };

    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "write",
        existed,
        original_bytes.as_deref(),
        &task_id,
    )?;

    let undo_cap = if existed {
        state.fs_undo.capture_before(&resolved.abs_path)
    } else {
        None
    };
    if let Some(parent) = resolved.abs_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    atomic_write_bytes(&resolved.abs_path, content.as_bytes()).await?;
    let edit_id = state.fs_undo.commit_after(
        undo_cap,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path,
        "fs_write",
    );
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let edit_suffix = edit_id
        .as_deref()
        .map(|id| format!(", edit_id={}", id))
        .unwrap_or_default();
    Ok(format!(
        "Wrote {} bytes to '{}' (existed={}, snapshot_id={}{})",
        content.len(),
        resolved.rel_path,
        existed,
        snap_id,
        edit_suffix
    ))
}

pub(super) async fn tool_fs_move(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let from_rel = arg_str(args, "from").ok_or_else(|| anyhow!("missing required parameter 'from'"))?;
    let to_rel = arg_str(args, "to").ok_or_else(|| anyhow!("missing required parameter 'to'"))?;
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    let (src, dst) = {
        let cfg = state.config.read().await;
        (
            resolve_workspace_path(&cfg, ws, from_rel, true)?,
            resolve_workspace_path(&cfg, ws, to_rel, true)?,
        )
    };
    // Acquire per-file locks in deterministic path order to avoid deadlocks
    let (_g1, _g2) = if src.abs_path <= dst.abs_path {
        let g1 = state.file_lock(&src.abs_path).lock_owned().await;
        let g2 = if src.abs_path != dst.abs_path {
            Some(state.file_lock(&dst.abs_path).lock_owned().await)
        } else {
            None
        };
        (g1, g2)
    } else {
        let g1 = state.file_lock(&dst.abs_path).lock_owned().await;
        let g2 = Some(state.file_lock(&src.abs_path).lock_owned().await);
        (g1, g2)
    };
    if !src.abs_path.exists() {
        bail!("MOVE_FAILED: source '{}' does not exist", src.rel_path);
    }
    if dst.abs_path.exists() && !overwrite {
        bail!(
            "MOVE_FAILED: destination '{}' already exists (pass overwrite=true to replace)",
            dst.rel_path
        );
    }

    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &src.workspace_name).await;
    let mut snap_ids = Vec::new();
    if src.abs_path.is_file() {
        let bytes = tokio::fs::read(&src.abs_path).await?;
        let id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            &src.workspace_name,
            &src.rel_path,
            &src.abs_path.to_string_lossy(),
            "move_src",
            true,
            Some(&bytes),
            &task_id,
        )?;
        snap_ids.push(id);
    }
    if dst.abs_path.is_file() {
        let bytes = tokio::fs::read(&dst.abs_path).await?;
        let id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            &dst.workspace_name,
            &dst.rel_path,
            &dst.abs_path.to_string_lossy(),
            "move_dst",
            true,
            Some(&bytes),
            &task_id,
        )?;
        snap_ids.push(id);
    }

    if let Some(parent) = dst.abs_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    if dst.abs_path.exists() && overwrite && dst.abs_path.is_file() {
        tokio::fs::remove_file(&dst.abs_path).await?;
    }
    tokio::fs::rename(&src.abs_path, &dst.abs_path).await?;

    Ok(format!(
        "Moved '{}' -> '{}' (snapshots={:?})",
        src.rel_path, dst.rel_path, snap_ids
    ))
}

pub(super) async fn tool_fs_delete(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    if !resolved.abs_path.is_file() {
        bail!("DELETE_FAILED: '{}' is not an existing file", resolved.rel_path);
    }

    let original_bytes = tokio::fs::read(&resolved.abs_path).await?;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "delete",
        true,
        Some(&original_bytes),
        &task_id,
    )?;

    tokio::fs::remove_file(&resolved.abs_path).await?;
    Ok(format!(
        "Deleted '{}' (snapshot_id={}, recoverable via Web UI)",
        resolved.rel_path, snap_id
    ))
}

fn glob_to_regex(glob: &str) -> Result<Regex> {
    let mut re = String::from("^");
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    re.push_str(".*");
                    i += 2;
                    continue;
                } else {
                    re.push_str("[^/]*");
                }
            }
            '?' => re.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(chars[i]);
            }
            c => re.push(c),
        }
        i += 1;
    }
    re.push('$');
    Regex::new(&re).map_err(|e| anyhow!("invalid glob '{}': {}", glob, e))
}

pub(super) async fn tool_fs_batch_search(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let ws = workspace_arg(args).to_string();
    let queries_val = args
        .get("queries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'queries'"))?;
    if queries_val.is_empty() {
        bail!("'queries' must contain at least 1 query");
    }
    if queries_val.len() > 20 {
        bail!("BATCH_LIMIT_EXCEEDED: 'queries' supports at most 20 queries per call");
    }

    struct SearchSpec {
        idx: usize,
        kind: String,
        pattern: String,
        root: std::path::PathBuf,
        abs_path: std::path::PathBuf,
    }

    let mut specs = Vec::with_capacity(queries_val.len());
    {
        let cfg = state.config.read().await;
        for (idx, qv) in queries_val.iter().enumerate() {
            let Some(obj) = qv.as_object() else {
                bail!("query[{}] must be an object", idx);
            };
            let kind = obj
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("literal")
                .to_ascii_lowercase();
            let pattern = obj
                .get("pattern")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("query[{}] missing 'pattern'", idx))?
                .to_string();
            let rel = obj.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let resolved = resolve_workspace_path(&cfg, &ws, rel, false)?;
            specs.push(SearchSpec {
                idx,
                kind,
                pattern,
                root: resolved.root,
                abs_path: resolved.abs_path,
            });
        }
    }

    let mut handles = Vec::with_capacity(specs.len());
    for spec in specs {
        handles.push(tokio::task::spawn_blocking(move || -> (usize, String) {
            let header = format!("### Query #{} [{}] `{}`\n", spec.idx + 1, spec.kind, spec.pattern);
            let mut builder = WalkBuilder::new(&spec.abs_path);
            builder
                .hidden(false)
                .git_ignore(true)
                .add_custom_ignore_filename(".mcpignore");

            let mut hits = Vec::new();
            match spec.kind.as_str() {
                "glob" => {
                    let re = match glob_to_regex(&spec.pattern) {
                        Ok(r) => r,
                        Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                    };
                    for entry in builder.build().flatten() {
                        let p = entry.path();
                        if p == spec.abs_path {
                            continue;
                        }
                        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                        if is_mcpignored(&spec.root, p, is_dir) {
                            continue;
                        }
                        let rel = p
                            .strip_prefix(&spec.root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .replace('\\', "/");
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if re.is_match(&rel) || re.is_match(fname) {
                            hits.push(if is_dir { format!("{}/", rel) } else { rel });
                            if hits.len() >= 60 {
                                break;
                            }
                        }
                    }
                }
                "regex" | "literal" => {
                    let re_opt = if spec.kind == "regex" {
                        match Regex::new(&spec.pattern) {
                            Ok(r) => Some(r),
                            Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                        }
                    } else {
                        None
                    };
                    for entry in builder.build().flatten() {
                        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                            continue;
                        }
                        let p = entry.path();
                        if is_mcpignored(&spec.root, p, false) {
                            continue;
                        }
                        if entry.metadata().map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(false) {
                            continue;
                        }
                        let Ok(content) = std::fs::read_to_string(p) else {
                            continue;
                        };
                        let rel = p
                            .strip_prefix(&spec.root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .replace('\\', "/");
                        for (i, line) in content.lines().enumerate() {
                            let matched = match &re_opt {
                                Some(r) => r.is_match(line),
                                None => line.contains(&spec.pattern),
                            };
                            if matched {
                                hits.push(format!("{}:{}: {}", rel, i + 1, line.trim()));
                                if hits.len() >= 40 {
                                    break;
                                }
                            }
                        }
                        if hits.len() >= 40 {
                            break;
                        }
                    }
                }
                other => {
                    return (
                        spec.idx,
                        format!("{}ERROR: unsupported kind '{}' (use literal|regex|glob)\n", header, other),
                    );
                }
            }

            if hits.is_empty() {
                (spec.idx, format!("{}(no matches)\n", header))
            } else {
                (spec.idx, format!("{}{}\n", header, hits.join("\n")))
            }
        }));
    }

    let mut sections = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            sections.push(item);
        }
    }
    sections.sort_by_key(|(i, _)| *i);
    let combined = sections
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n");

    Ok(format_bounded_output(
        &combined,
        SMART_OUTPUT_BYTES,
        &state.logs_dir(),
        "batch_search",
    ))
}

pub(super) async fn tool_fs_quick_outline(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let paths_val = args
        .get("paths")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'paths'"))?;
    if paths_val.is_empty() {
        bail!("'paths' must contain at least 1 path");
    }
    if paths_val.len() > 40 {
        bail!("BATCH_LIMIT_EXCEEDED: 'paths' supports at most 40 files per call");
    }

    let mut resolved_list = Vec::with_capacity(paths_val.len());
    {
        let cfg = state.config.read().await;
        for item in paths_val {
            if let Some(rel) = item.as_str() {
                resolved_list.push((rel.to_string(), resolve_workspace_path(&cfg, ws, rel, false)));
            }
        }
    }

    let out = tokio::task::spawn_blocking(move || -> String {
        use std::sync::OnceLock;
        static RUST_RE: OnceLock<Regex> = OnceLock::new();
        static TS_RE: OnceLock<Regex> = OnceLock::new();
        static PY_RE: OnceLock<Regex> = OnceLock::new();
        static GO_RE: OnceLock<Regex> = OnceLock::new();
        static JAVA_RE: OnceLock<Regex> = OnceLock::new();
        static MD_RE: OnceLock<Regex> = OnceLock::new();

        let rust_re = RUST_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|struct|enum|trait|impl|mod|const|type)\s+[A-Za-z_][A-Za-z0-9_<>:]*").unwrap()
        });
        let ts_re = TS_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function|class|interface|type|enum|const\s+[A-Za-z_][A-Za-z0-9_]*\s*=\s*(?:async\s*)?\()").unwrap()
        });
        let py_re = PY_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:async\s+)?(?:def|class)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let go_re = GO_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:func\s+(?:\([^)]+\)\s*)?[A-Za-z_][A-Za-z0-9_]*|type\s+[A-Za-z_][A-Za-z0-9_]*\s+(?:struct|interface))").unwrap()
        });
        let java_re = JAVA_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:public|private|protected)?\s*(?:static\s+)?(?:final\s+)?(?:abstract\s+)?(?:class|interface|enum|record)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let md_re = MD_RE.get_or_init(|| Regex::new(r"^#{1,6}\s+.+").unwrap());

        let mut buf = String::new();
        for (rel_raw, res) in resolved_list {
            match res {
                Ok(r) => {
                    let ext = r
                        .abs_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let Ok(content) = std::fs::read_to_string(&r.abs_path) else {
                        buf.push_str(&format!("## {} [unreadable]\n\n", r.rel_path));
                        continue;
                    };
                    let total_lines = content.lines().count();
                    let mut syms = Vec::new();
                    for (idx, line) in content.lines().enumerate() {
                        let matched = match ext.as_str() {
                            "rs" => rust_re.is_match(line),
                            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => ts_re.is_match(line),
                            "py" => py_re.is_match(line),
                            "go" => go_re.is_match(line),
                            "java" | "kt" => java_re.is_match(line),
                            "md" | "markdown" => md_re.is_match(line),
                            _ => rust_re.is_match(line) || ts_re.is_match(line) || py_re.is_match(line) || md_re.is_match(line),
                        };
                        if matched {
                            let snippet = line.trim();
                            let short = if snippet.len() > 100 {
                                let mut c = 100;
                                while c > 0 && !snippet.is_char_boundary(c) {
                                    c -= 1;
                                }
                                format!("{}...", &snippet[..c])
                            } else {
                                snippet.to_string()
                            };
                            syms.push(format!("  L{}: {}", idx + 1, short));
                            if syms.len() >= 120 {
                                syms.push("  ... (outline truncated at 120 items)".to_string());
                                break;
                            }
                        }
                    }
                    buf.push_str(&format!("## {} ({} lines)\n", r.rel_path, total_lines));
                    if syms.is_empty() {
                        buf.push_str("  (no top-level symbols matched)\n\n");
                    } else {
                        buf.push_str(&syms.join("\n"));
                        buf.push_str("\n\n");
                    }
                }
                Err(e) => {
                    buf.push_str(&format!("## {} [ERROR: {}]\n\n", rel_raw, e));
                }
            }
        }
        buf
    })
    .await?;

    Ok(out)
}

pub(super) async fn tool_fs_apply_edits(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let token_name = client.token_name.as_str();
    let ws = workspace_arg(args).to_string();
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);
    let verify_cmd = arg_str(args, "verify_command")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let edits_val = args
        .get("edits")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'edits'"))?;
    if edits_val.is_empty() {
        bail!("'edits' must contain at least 1 edit hunk");
    }

    struct EditItem {
        resolved: crate::security::ResolvedPath,
        old_str: String,
        new_str: String,
        expected: Option<usize>,
    }

    let mut items = Vec::with_capacity(edits_val.len());
    {
        let cfg = state.config.read().await;
        for (i, ev) in edits_val.iter().enumerate() {
            let Some(obj) = ev.as_object() else {
                bail!("edits[{}] must be an object", i);
            };
            let rel = obj
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'path'", i))?;
            let old_str = obj
                .get("old_str")
                .or_else(|| obj.get("old_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'old_str'", i))?
                .to_string();
            let new_str = obj
                .get("new_str")
                .or_else(|| obj.get("new_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'new_str'", i))?
                .to_string();
            let expected = obj
                .get("expected_replacements")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let resolved = resolve_workspace_path(&cfg, &ws, rel, !dry_run)?;
            items.push(EditItem {
                resolved,
                old_str,
                new_str,
                expected,
            });
        }
    }

    // Acquire per-file exclusive locks in sorted unique path order (prevents deadlocks)
    let mut unique_paths: Vec<std::path::PathBuf> = items
        .iter()
        .map(|it| it.resolved.abs_path.clone())
        .collect();
    unique_paths.sort();
    unique_paths.dedup();
    let mut _guards = Vec::with_capacity(unique_paths.len());
    for p in &unique_paths {
        _guards.push(state.file_lock(p).lock_owned().await);
    }

    // Load original content per unique file and stage all hunks in memory first
    let mut originals: HashMap<std::path::PathBuf, String> = HashMap::new();
    let mut staged: HashMap<std::path::PathBuf, String> = HashMap::new();
    let mut meta_by_path: HashMap<std::path::PathBuf, (String, String)> = HashMap::new();
    for it in &items {
        if !originals.contains_key(&it.resolved.abs_path) {
            let content = tokio::fs::read_to_string(&it.resolved.abs_path).await?;
            originals.insert(it.resolved.abs_path.clone(), content.clone());
            staged.insert(it.resolved.abs_path.clone(), content);
            meta_by_path.insert(
                it.resolved.abs_path.clone(),
                (
                    it.resolved.workspace_name.clone(),
                    it.resolved.rel_path.clone(),
                ),
            );
        }
    }

    let mut all_diffs = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        let cur = staged.get(&it.resolved.abs_path).unwrap().clone();
        match apply_eol_normalized_patch(
            &cur,
            &it.resolved.rel_path,
            &it.old_str,
            &it.new_str,
            false,
            it.expected,
        ) {
            Ok((updated, _occ, diff)) => {
                staged.insert(it.resolved.abs_path.clone(), updated);
                all_diffs.push(diff);
            }
            Err(e) => {
                bail!(
                    "BATCH_EDIT_FAILED at edits[{}] ('{}') — no files were modified:\n{}",
                    idx,
                    it.resolved.rel_path,
                    e
                );
            }
        }
    }

    if dry_run {
        return Ok(format!(
            "DRY RUN succeeded ({} edit(s) across {} file(s); no files modified)\n\n{}",
            items.len(),
            unique_paths.len(),
            all_diffs.join("\n")
        ));
    }

    // Commit atomically with shared batch_id; rollback written files if any write fails
    let batch_id = uuid::Uuid::new_v4().to_string();
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut snap_ids = Vec::new();

    for p in &unique_paths {
        let orig = originals.get(p).unwrap();
        let next = staged.get(p).unwrap();
        if orig == next {
            continue;
        }
        let (ws_name, rel_path) = meta_by_path.get(p).unwrap();
        let task_id = infer_active_task_id(state, &ws, ws_name).await;
        let snap_id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            ws_name,
            rel_path,
            &p.to_string_lossy(),
            "patch",
            true,
            Some(orig.as_bytes()),
            &task_id,
        )?;
        snap_ids.push(snap_id);
        if let Err(e) = atomic_write_bytes(p, next.as_bytes()).await {
            // Rollback previously written files in this batch
            for wp in &written {
                if let Some(prev) = originals.get(wp) {
                    let _ = atomic_write_bytes(wp, prev.as_bytes()).await;
                }
            }
            bail!(
                "BATCH_COMMIT_FAILED writing '{}': {} (rolled back {} file(s))",
                rel_path,
                e,
                written.len()
            );
        }
        written.push(p.clone());
        state.mark_file_read(token_name, p).await;
    }

    let mut report = format!(
        "Applied {} edit(s) across {} file(s) (batch_id={}, snapshots={:?})\n\n{}",
        items.len(),
        written.len(),
        batch_id,
        snap_ids,
        all_diffs.join("\n")
    );

    // Optional post-commit verification command (subject to whitelist + global readwrite mode)
    let auto_rollback = args
        .get("auto_rollback_on_verify_fail")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(cmd_str) = verify_cmd {
        let mut v_args = serde_json::Map::new();
        v_args.insert("workspace".to_string(), json!(ws));
        v_args.insert("command".to_string(), json!(cmd_str));
        let v_res = tool_shell_exec(state, client, &v_args).await;
        let verify_failed = match &v_res {
            Ok(v_out) => {
                report.push_str(&format!("\n\n=== verify_command result ===\n{}", v_out));
                // Non-zero exit code reported by shell_exec
                v_out.contains("exit_code:") && !v_out.contains("exit_code: 0")
            }
            Err(e) => {
                report.push_str(&format!("\n\n=== verify_command error ===\n{}", e));
                true
            }
        };
        if verify_failed && auto_rollback {
            match rollback_batch_snapshots(state, &batch_id, None).await {
                Ok(restored) => {
                    report.push_str(&format!(
                        "\n\n=== AUTO_ROLLBACK ===\nverify_command failed; automatically rolled back {} file(s) for batch_id={}: {:?}",
                        restored.len(),
                        batch_id,
                        restored
                    ));
                }
                Err(rb_err) => {
                    report.push_str(&format!(
                        "\n\n=== AUTO_ROLLBACK_ERROR ===\n{}",
                        rb_err
                    ));
                }
            }
        }
    }

    Ok(report)
}

pub(super) async fn tool_fs_find_files(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let query = arg_str(args, "query")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: query"))?;
    let ext = arg_str(args, "ext")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(crate::fast_find::DEFAULT_FIND_LIMIT)
        .clamp(1, crate::fast_find::MAX_FIND_LIMIT);

    let cfg = state.config.read().await.clone();
    let resolved = resolve_workspace_path(&cfg, ws, rel, false)?;
    let result = crate::fast_find::fast_find_files(crate::fast_find::FastFindOptions {
        workspace_root: resolved.root,
        search_dir: resolved.abs_path,
        query: query.to_string(),
        ext,
        limit,
        force_walk: false,
    })
    .await?;

    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "files[{}](backend={},ms={},truncated={}):",
            result.entries.len(),
            result.backend,
            result.elapsed_ms,
            result.truncated
        )];
        for e in &result.entries {
            if e.is_dir {
                lines.push(format!("{}/", e.path));
            } else {
                lines.push(e.path.clone());
            }
        }
        return Ok(lines.join("\n"));
    }

    Ok(serde_json::to_string_pretty(&result)?)
}

async fn atomic_write_bytes(target: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = target.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let tmp_name = format!(
        ".{}.rollback.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        uuid::Uuid::new_v4().simple()
    );
    let staging = target.with_file_name(tmp_name);
    let write_res: Result<()> = async {
        let mut f = tokio::fs::File::create(&staging).await?;
        f.write_all(bytes).await?;
        f.flush().await?;
        f.sync_all().await?;
        Ok(())
    }
    .await;
    if let Err(e) = write_res {
        let _ = tokio::fs::remove_file(&staging).await;
        return Err(e);
    }
    if let Err(e) = tokio::fs::rename(&staging, target).await {
        let _ = tokio::fs::remove_file(&staging).await;
        return Err(e.into());
    }
    Ok(())
}

async fn rollback_batch_snapshots(
    state: &Arc<AppState>,
    batch_id: &str,
    allowed_workspaces: Option<&[String]>,
) -> Result<Vec<String>> {
    let ids = state.db.list_snapshot_ids_by_batch(batch_id)?;
    if ids.is_empty() {
        bail!("NOT_FOUND: no snapshots found for batch_id '{}'", batch_id);
    }
    let mut snaps = Vec::with_capacity(ids.len());
    for sid in ids {
        if let Some(snap) = state.db.get_snapshot(sid)? {
            if let Some(allowed) = allowed_workspaces {
                check_workspace_access(allowed, &snap.summary.workspace)?;
            }
            snaps.push((sid, snap));
        }
    }
    let mut restored = Vec::new();
    for (sid, snap) in snaps {
        let target = std::path::PathBuf::from(&snap.summary.abs_path);
        if snap.summary.existed {
            if let Some(blob) = snap.original_blob {
                atomic_write_bytes(&target, &blob).await?;
            }
        } else if target.exists() {
            let _ = tokio::fs::remove_file(&target).await;
        }
        let _ = state.db.mark_snapshot_rolled_back(sid);
        restored.push(snap.summary.rel_path);
    }
    Ok(restored)
}

pub(super) async fn tool_fs_rollback_batch(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let batch_id = arg_str(args, "batch_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: batch_id"))?;
    let restored =
        rollback_batch_snapshots(state, batch_id, Some(&client.allowed_workspaces)).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "rolled_back": true,
        "batch_id": batch_id,
        "restored_count": restored.len(),
        "restored_files": restored,
    }))?)
}

pub(super) async fn tool_search_start(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern = arg_str(args, "pattern")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let max_results = arg_u64(args, "max_results").map(|v| v as usize);
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let page = state
        .search_pool
        .start_search(
            ws.to_string(),
            resolved.abs_path,
            pattern.to_string(),
            max_results,
            page_size,
        )
        .await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

pub(super) async fn tool_search_next(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let page = state.search_pool.next_page(search_id, page_size).await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

pub(super) async fn tool_search_stop(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    let stopped = state.search_pool.stop_search(search_id).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "search_id": search_id,
        "stopped": stopped
    }))?)
}

pub(super) async fn tool_fs_undo_edit(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws_raw = arg_str(args, "workspace").unwrap_or("default");
    let edit_id = arg_str(args, "edit_id");
    let path = arg_str(args, "path");
    let force = arg_bool(args, "force").unwrap_or(false);

    let canonical_ws = {
        let cfg = state.config.read().await;
        if let Ok(resolved) = resolve_workspace_path(&cfg, ws_raw, ".", true) {
            resolved.workspace_name
        } else {
            ws_raw.to_string()
        }
    };
    let outcome = state.fs_undo.undo(&canonical_ws, edit_id, path, force)?;
    Ok(serde_json::to_string_pretty(&outcome)?)
}

