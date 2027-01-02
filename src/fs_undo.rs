use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_UNDO_SNAPSHOTS: usize = 30;
pub const MAX_UNDO_FILE_BYTES: u64 = 5 * 1024 * 1024; // 5 MB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoEditRecord {
    pub edit_id: String,
    pub workspace: String,
    pub path: String,
    pub abs_path: String,
    pub tool_name: String,
    pub sha256_before: String,
    pub sha256_after: String,
    pub snapshot_file: String,
    pub size_before: u64,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UndoEditOutcome {
    pub edit_id: String,
    pub workspace: String,
    pub path: String,
    pub restored_sha256: String,
    pub restored_bytes: usize,
    pub forced: bool,
}

pub struct FsUndoManager {
    snapshots_dir: PathBuf,
    index_path: PathBuf,
    records: Mutex<VecDeque<UndoEditRecord>>,
}

impl FsUndoManager {
    pub fn new(config_path: &Path) -> Self {
        let base_dir = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let snapshots_dir = base_dir.join("undo_snapshots");
        let index_path = snapshots_dir.join("index.jsonl");
        let records = Self::load_index(&index_path);
        Self {
            snapshots_dir,
            index_path,
            records: Mutex::new(records),
        }
    }

    fn load_index(index_path: &Path) -> VecDeque<UndoEditRecord> {
        let mut out = VecDeque::new();
        let Ok(raw) = std::fs::read_to_string(index_path) else {
            return out;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(rec) = serde_json::from_str::<UndoEditRecord>(trimmed) {
                out.push_back(rec);
            }
        }
        while out.len() > MAX_UNDO_SNAPSHOTS {
            out.pop_front();
        }
        out
    }

    fn persist_index_locked(&self, queue: &VecDeque<UndoEditRecord>) {
        if std::fs::create_dir_all(&self.snapshots_dir).is_err() {
            return;
        }
        let mut buf = String::new();
        for rec in queue {
            if let Ok(line) = serde_json::to_string(rec) {
                buf.push_str(&line);
                buf.push('\n');
            }
        }
        let _ = std::fs::write(&self.index_path, buf);
    }

    /// Capture a pre-edit snapshot if `abs_path` exists and is <= 5 MB.
    /// Returns `(edit_id, before_sha256, snapshot_file_name, size_before)` so the caller can
    /// finalize the record with `sha256_after` once the write succeeds.
    pub fn capture_before(&self, abs_path: &Path) -> Option<(String, String, String, u64)> {
        let meta = std::fs::metadata(abs_path).ok()?;
        if !meta.is_file() || meta.len() > MAX_UNDO_FILE_BYTES {
            return None;
        }
        let bytes = std::fs::read(abs_path).ok()?;
        let exact_sha_before = sha256_bytes_hex(&bytes);
        let edit_id = format!("ed_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let snapshot_file = format!("{}.bak", edit_id);
        std::fs::create_dir_all(&self.snapshots_dir).ok()?;
        std::fs::write(self.snapshots_dir.join(&snapshot_file), &bytes).ok()?;
        Some((edit_id, exact_sha_before, snapshot_file, bytes.len() as u64))
    }

    /// Finalize a captured snapshot after the target file has been updated on disk.
    pub fn commit_after(
        &self,
        captured: Option<(String, String, String, u64)>,
        workspace: &str,
        rel_path: &str,
        abs_path: &Path,
        tool_name: &str,
    ) -> Option<String> {
        let (edit_id, sha256_before, snapshot_file, size_before) = captured?;
        let after_bytes = std::fs::read(abs_path).ok()?;
        let sha256_after = sha256_bytes_hex(&after_bytes);
        if sha256_after == sha256_before {
            let _ = std::fs::remove_file(self.snapshots_dir.join(&snapshot_file));
            return None;
        }
        let record = UndoEditRecord {
            edit_id: edit_id.clone(),
            workspace: workspace.to_string(),
            path: rel_path.replace('\\', "/"),
            abs_path: abs_path.to_string_lossy().to_string(),
            tool_name: tool_name.to_string(),
            sha256_before,
            sha256_after,
            snapshot_file,
            size_before,
            timestamp: Utc::now().to_rfc3339(),
        };
        let mut queue = self.records.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(record);
        while queue.len() > MAX_UNDO_SNAPSHOTS {
            if let Some(old) = queue.pop_front() {
                let _ = std::fs::remove_file(self.snapshots_dir.join(&old.snapshot_file));
            }
        }
        self.persist_index_locked(&queue);
        Some(edit_id)
    }

    /// List recent undoable edit snapshots (newest first).
    #[allow(dead_code)]
    pub fn list(&self, workspace_filter: Option<&str>) -> Vec<UndoEditRecord> {
        let queue = self.records.lock().unwrap_or_else(|e| e.into_inner());
        queue
            .iter()
            .rev()
            .filter(|r| {
                workspace_filter
                    .map(|w| w.trim().is_empty() || r.workspace == w)
                    .unwrap_or(true)
            })
            .cloned()
            .collect()
    }

    /// Undo a prior edit by `edit_id` or most recent snapshot matching `(workspace, path)`.
    /// Enforces SHA-256 conflict check unless `force == true`.
    #[allow(dead_code)]
    pub fn undo(
        &self,
        workspace: &str,
        edit_id: Option<&str>,
        rel_path: Option<&str>,
        force: bool,
    ) -> Result<UndoEditOutcome> {
        self.undo_inner(None, workspace, edit_id, rel_path, force)
    }

    /// Undo a prior edit while re-validating `(workspace, path)` against active `AppConfig`
    /// workspace sandbox and write permissions.
    pub fn undo_with_config(
        &self,
        cfg: &crate::config::AppConfig,
        workspace: &str,
        edit_id: Option<&str>,
        rel_path: Option<&str>,
        force: bool,
    ) -> Result<UndoEditOutcome> {
        self.undo_inner(Some(cfg), workspace, edit_id, rel_path, force)
    }

    fn undo_inner(
        &self,
        cfg: Option<&crate::config::AppConfig>,
        workspace: &str,
        edit_id: Option<&str>,
        rel_path: Option<&str>,
        force: bool,
    ) -> Result<UndoEditOutcome> {
        let norm_path = rel_path.map(|p| p.trim().replace('\\', "/"));
        let target_rec = {
            let queue = self.records.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(id) = edit_id.map(str::trim).filter(|s| !s.is_empty()) {
                queue
                    .iter()
                    .rev()
                    .find(|r| r.edit_id == id && (workspace.is_empty() || r.workspace == workspace))
                    .cloned()
                    .ok_or_else(|| {
                        anyhow!(
                            "UNDO_NOT_FOUND: no edit snapshot found for edit_id '{}'",
                            id
                        )
                    })?
            } else if let Some(p) = norm_path.as_deref().filter(|s| !s.is_empty()) {
                queue
                    .iter()
                    .rev()
                    .find(|r| r.workspace == workspace && r.path == p)
                    .cloned()
                    .ok_or_else(|| anyhow!("UNDO_NOT_FOUND: no edit snapshot found for path '{}' in workspace '{}'", p, workspace))?
            } else {
                queue
                    .iter()
                    .rev()
                    .find(|r| workspace.is_empty() || r.workspace == workspace)
                    .cloned()
                    .ok_or_else(|| {
                        anyhow!("UNDO_NOT_FOUND: no recent edit snapshots available to undo")
                    })?
            }
        };

        let target_abs = if let Some(app_cfg) = cfg {
            let resolved = crate::security::resolve_workspace_path(
                app_cfg,
                &target_rec.workspace,
                &target_rec.path,
                true,
            )?;
            crate::sandbox::check_protected_write_path(
                &app_cfg.security.sandbox,
                &resolved.rel_path,
            )?;
            // Check symlink on the pre-canonicalized path inside workspace root
            let raw_target = resolved.root.join(&target_rec.path);
            if let Ok(meta) = std::fs::symlink_metadata(&raw_target) {
                if meta.file_type().is_symlink() {
                    bail!(
                        "PATH_ESCAPE: refusing to restore over symbolic link '{}'",
                        target_rec.path
                    );
                }
            }
            resolved.abs_path
        } else {
            let p = PathBuf::from(&target_rec.abs_path);
            if crate::security::is_server_secret_path(&p) {
                bail!(
                    "PATH_ESCAPE: refusing to undo protected server file '{}'",
                    target_rec.path
                );
            }
            p
        };
        if let Ok(meta) = std::fs::symlink_metadata(&target_abs) {
            if meta.file_type().is_symlink() {
                bail!(
                    "PATH_ESCAPE: refusing to restore over symbolic link '{}'",
                    target_rec.path
                );
            }
        }
        let current_bytes = std::fs::read(&target_abs)
            .with_context(|| format!("failed to read current target file '{}'", target_rec.path))?;
        let current_sha = sha256_bytes_hex(&current_bytes);
        if !force && current_sha != target_rec.sha256_after {
            bail!(
                "UNDO_CONFLICT: '{}' was modified externally since edit '{}' (expected sha256 {}, actual {}). Re-run with force=true to overwrite anyway.",
                target_rec.path,
                target_rec.edit_id,
                &target_rec.sha256_after[..12],
                &current_sha[..12]
            );
        }

        let snap_path = self.snapshots_dir.join(&target_rec.snapshot_file);
        let original_bytes = std::fs::read(&snap_path).with_context(|| {
            format!(
                "UNDO_SNAPSHOT_MISSING: snapshot file '{}' is no longer on disk",
                target_rec.snapshot_file
            )
        })?;
        // Write via sibling temp file + rename to avoid following symlinks or partial writes
        if let Some(parent) = target_abs.parent() {
            let tmp_name = format!(
                ".mcpbox_undo_{}.tmp",
                &uuid::Uuid::new_v4().simple().to_string()[..10]
            );
            let tmp_path = parent.join(tmp_name);
            std::fs::write(&tmp_path, &original_bytes)
                .with_context(|| format!("failed to stage undo for '{}'", target_rec.path))?;
            if std::fs::rename(&tmp_path, &target_abs).is_err() {
                #[cfg(target_os = "windows")]
                {
                    let _ = std::fs::remove_file(&target_abs);
                    std::fs::rename(&tmp_path, &target_abs).with_context(|| {
                        let _ = std::fs::remove_file(&tmp_path);
                        format!("failed to restore '{}'", target_rec.path)
                    })?;
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = std::fs::remove_file(&tmp_path);
                    bail!("failed to atomically restore '{}'", target_rec.path);
                }
            }
        } else {
            std::fs::write(&target_abs, &original_bytes)
                .with_context(|| format!("failed to restore '{}'", target_rec.path))?;
        }

        // Consume this snapshot from queue so repeated undo walks backwards cleanly
        {
            let mut queue = self.records.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = queue.iter().position(|r| r.edit_id == target_rec.edit_id) {
                queue.remove(pos);
                let _ = std::fs::remove_file(&snap_path);
                self.persist_index_locked(&queue);
            }
        }

        Ok(UndoEditOutcome {
            edit_id: target_rec.edit_id,
            workspace: target_rec.workspace,
            path: target_rec.path,
            restored_sha256: target_rec.sha256_before,
            restored_bytes: original_bytes.len(),
            forced: force && current_sha != target_rec.sha256_after,
        })
    }
}

pub fn sha256_bytes_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn undo_restores_and_blocks_external_conflict_unless_forced() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let target = dir.path().join("demo.txt");
        std::fs::write(&target, "original content").unwrap();

        let mgr = FsUndoManager::new(&cfg_path);
        let cap = mgr.capture_before(&target);
        std::fs::write(&target, "ai edited content").unwrap();
        let edit_id = mgr
            .commit_after(cap, "ws1", "demo.txt", &target, "fs_write")
            .expect("edit_id should be recorded");

        // External manual edit causes conflict
        std::fs::write(&target, "human edited content").unwrap();
        let err = mgr.undo("ws1", Some(&edit_id), None, false).unwrap_err();
        assert!(err.to_string().contains("UNDO_CONFLICT"));

        // Force undo succeeds
        let outcome = mgr.undo("ws1", Some(&edit_id), None, true).unwrap();
        assert!(outcome.forced);
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "original content"
        );
    }

    #[test]
    fn ring_buffer_evicts_oldest_over_limit() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let target = dir.path().join("ring.txt");
        std::fs::write(&target, "v0").unwrap();
        let mgr = FsUndoManager::new(&cfg_path);

        for i in 1..=(MAX_UNDO_SNAPSHOTS + 5) {
            let cap = mgr.capture_before(&target);
            std::fs::write(&target, format!("v{}", i)).unwrap();
            let _ = mgr.commit_after(cap, "ws1", "ring.txt", &target, "fs_patch");
        }
        assert_eq!(mgr.list(Some("ws1")).len(), MAX_UNDO_SNAPSHOTS);
    }
}
