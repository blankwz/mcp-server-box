use super::*;

pub(in crate::mcp::tools) async fn tool_fs_patch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;

    // Check whether multi-hunk `edits` array was provided (100% backward-compatible with old_str/new_str)
    let hunks: Vec<SingleFileEditHunk> =
        if let Some(edits_val) = args.get("edits").filter(|v| !v.is_null()) {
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
                .ok_or_else(|| {
                    anyhow!("missing required parameter 'old_str' (or provide 'edits' array)")
                })?;
            let new_str = arg_str(args, "new_str")
                .or_else(|| arg_str(args, "new_text"))
                .ok_or_else(|| {
                    anyhow!("missing required parameter 'new_str' (or provide 'edits' array)")
                })?;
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
    let snap_id = state
        .db
        .insert_snapshot_with_task_async(
            &batch_id,
            token_name,
            &resolved.workspace_name,
            &resolved.rel_path,
            &resolved.abs_path.to_string_lossy(),
            "patch",
            true,
            Some(original.as_bytes()),
            &task_id,
        )
        .await?;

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

pub(in crate::mcp::tools) async fn tool_fs_write(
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
    let snap_id = state
        .db
        .insert_snapshot_with_task_async(
            &batch_id,
            token_name,
            &resolved.workspace_name,
            &resolved.rel_path,
            &resolved.abs_path.to_string_lossy(),
            "write",
            existed,
            original_bytes.as_deref(),
            &task_id,
        )
        .await?;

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

pub(in crate::mcp::tools) async fn tool_fs_move(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let from_rel =
        arg_str(args, "from").ok_or_else(|| anyhow!("missing required parameter 'from'"))?;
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
        let id = state
            .db
            .insert_snapshot_with_task_async(
                &batch_id,
                token_name,
                &src.workspace_name,
                &src.rel_path,
                &src.abs_path.to_string_lossy(),
                "move_src",
                true,
                Some(&bytes),
                &task_id,
            )
            .await?;
        snap_ids.push(id);
    }
    if dst.abs_path.is_file() {
        let bytes = tokio::fs::read(&dst.abs_path).await?;
        let id = state
            .db
            .insert_snapshot_with_task_async(
                &batch_id,
                token_name,
                &dst.workspace_name,
                &dst.rel_path,
                &dst.abs_path.to_string_lossy(),
                "move_dst",
                true,
                Some(&bytes),
                &task_id,
            )
            .await?;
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

pub(in crate::mcp::tools) async fn tool_fs_delete(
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
        bail!(
            "DELETE_FAILED: '{}' is not an existing file",
            resolved.rel_path
        );
    }

    let original_bytes = tokio::fs::read(&resolved.abs_path).await?;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state
        .db
        .insert_snapshot_with_task_async(
            &batch_id,
            token_name,
            &resolved.workspace_name,
            &resolved.rel_path,
            &resolved.abs_path.to_string_lossy(),
            "delete",
            true,
            Some(&original_bytes),
            &task_id,
        )
        .await?;

    tokio::fs::remove_file(&resolved.abs_path).await?;
    Ok(format!(
        "Deleted '{}' (snapshot_id={}, recoverable via Web UI)",
        resolved.rel_path, snap_id
    ))
}

pub(in crate::mcp::tools) async fn tool_fs_apply_edits(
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
        let cur = staged
            .get(&it.resolved.abs_path)
            .ok_or_else(|| anyhow!("BATCH_EDIT_INTERNAL: missing staged file"))?
            .clone();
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
        let orig = originals
            .get(p)
            .ok_or_else(|| anyhow!("BATCH_EDIT_INTERNAL: missing original snapshot"))?;
        let next = staged
            .get(p)
            .ok_or_else(|| anyhow!("BATCH_EDIT_INTERNAL: missing staged content"))?;
        if orig == next {
            continue;
        }
        let (ws_name, rel_path) = meta_by_path
            .get(p)
            .ok_or_else(|| anyhow!("BATCH_EDIT_INTERNAL: missing path metadata"))?;
        let task_id = infer_active_task_id(state, &ws, ws_name).await;
        let snap_id = state
            .db
            .insert_snapshot_with_task_async(
                &batch_id,
                token_name,
                ws_name,
                rel_path,
                &p.to_string_lossy(),
                "patch",
                true,
                Some(orig.as_bytes()),
                &task_id,
            )
            .await?;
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
                    report.push_str(&format!("\n\n=== AUTO_ROLLBACK_ERROR ===\n{}", rb_err));
                }
            }
        }
    }

    Ok(report)
}

pub(super) async fn atomic_write_bytes(target: &std::path::Path, bytes: &[u8]) -> Result<()> {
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

pub(super) async fn rollback_batch_snapshots(
    state: &Arc<AppState>,
    batch_id: &str,
    allowed_workspaces: Option<&[String]>,
) -> Result<Vec<String>> {
    let bid = batch_id.to_string();
    let ids = state
        .db
        .run(move |db| db.list_snapshot_ids_by_batch(&bid))
        .await?;
    if ids.is_empty() {
        bail!("NOT_FOUND: no snapshots found for batch_id '{}'", batch_id);
    }
    let mut snaps = Vec::with_capacity(ids.len());
    for sid in ids {
        if let Some(snap) = state.db.run(move |db| db.get_snapshot(sid)).await? {
            if let Some(allowed) = allowed_workspaces {
                check_workspace_access(allowed, &snap.summary.workspace)?;
            }
            snaps.push((sid, snap));
        }
    }
    let mut restored = Vec::new();
    let cfg_snapshot = state.config.read().await.clone();
    for (sid, snap) in snaps {
        let resolved = resolve_workspace_path(
            &cfg_snapshot,
            &snap.summary.workspace,
            &snap.summary.rel_path,
            true,
        )?;
        crate::sandbox::check_protected_write_path(
            &cfg_snapshot.security.sandbox,
            &resolved.rel_path,
        )?;
        let target = resolved.abs_path;
        if snap.summary.existed {
            if let Some(blob) = snap.original_blob {
                atomic_write_bytes(&target, &blob).await?;
            }
        } else if target.exists() {
            let _ = tokio::fs::remove_file(&target).await;
        }
        let _ = state
            .db
            .run(move |db| db.mark_snapshot_rolled_back(sid))
            .await;
        restored.push(snap.summary.rel_path);
    }
    Ok(restored)
}

pub(in crate::mcp::tools) async fn tool_fs_rollback_batch(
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

pub(in crate::mcp::tools) async fn tool_fs_undo_edit(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let ws_raw = arg_str(args, "workspace").unwrap_or("default");
    let edit_id = arg_str(args, "edit_id");
    let path = arg_str(args, "path");
    let force = arg_bool(args, "force").unwrap_or(false);

    let (resolved, cfg_snapshot) = {
        let cfg = state.config.read().await;
        let r = resolve_workspace_path(&cfg, ws_raw, ".", true)?;
        (r, cfg.clone())
    };
    let canonical_ws = resolved.workspace_name;
    let base_ws = canonical_ws
        .split_once('@')
        .map(|(b, _)| b)
        .unwrap_or(&canonical_ws);
    check_workspace_access(&client.allowed_workspaces, base_ws)?;
    let outcome =
        state
            .fs_undo
            .undo_with_config(&cfg_snapshot, &canonical_ws, edit_id, path, force)?;
    Ok(serde_json::to_string_pretty(&outcome)?)
}
