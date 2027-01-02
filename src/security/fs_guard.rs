use super::*;

/// Build `.mcpignore` matcher for a workspace root.
pub fn build_mcpignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let mcpignore = root.join(".mcpignore");
    if mcpignore.exists() {
        let _ = builder.add(mcpignore);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

/// Return a cached `Arc<Gitignore>` keyed by `(workspace_root, .mcpignore mtime + len)` so
/// directory walks and batch searches never re-read or recompile `.mcpignore` on every file.
pub fn cached_mcpignore(root: &Path) -> std::sync::Arc<Gitignore> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::SystemTime;

    type Stamp = Option<(Option<SystemTime>, u64)>;
    type IgnoreCache = HashMap<PathBuf, (Stamp, Arc<Gitignore>)>;
    static CACHE: OnceLock<Mutex<IgnoreCache>> = OnceLock::new();

    let mcpignore_path = root.join(".mcpignore");
    let stamp: Stamp = std::fs::metadata(&mcpignore_path)
        .ok()
        .map(|m| (m.modified().ok(), m.len()));

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let map = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_stamp, gi)) = map.get(root) {
            if *cached_stamp == stamp {
                return Arc::clone(gi);
            }
        }
    }

    let built = Arc::new(build_mcpignore(root));
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 128 && !map.contains_key(root) {
        map.clear();
    }
    map.insert(root.to_path_buf(), (stamp, Arc::clone(&built)));
    built
}

pub fn is_mcpignored(root: &Path, abs_path: &Path, is_dir: bool) -> bool {
    if is_server_secret_path(abs_path) {
        return true;
    }
    if let Ok(rel) = abs_path.strip_prefix(root) {
        if rel.as_os_str().is_empty() {
            return false;
        }
        let gi = cached_mcpignore(root);
        return gi.matched_path_or_any_parents(rel, is_dir).is_ignore();
    }
    false
}

/// Normalize a path for reliable case-insensitive (Windows) or exact (Unix) comparison.
fn normalize_protected_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let canon = dunce::canonicalize(&abs).unwrap_or(abs);
    #[cfg(windows)]
    {
        PathBuf::from(canon.to_string_lossy().to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        canon
    }
}

static PROTECTED_SERVER_PATHS: std::sync::OnceLock<std::sync::Mutex<Vec<PathBuf>>> =
    std::sync::OnceLock::new();
static PROTECTED_SERVER_DIRS: std::sync::OnceLock<std::sync::Mutex<Vec<PathBuf>>> =
    std::sync::OnceLock::new();

/// Register the running server's `config.toml`, master key, SQLite database, and companion
/// state files so MCP file tools can NEVER read, list, search, modify, or delete them even
/// when a configured workspace overlaps the server's data directory.
pub fn register_server_protected_paths(config_path: &Path, db_path: &Path) {
    let paths_lock = PROTECTED_SERVER_PATHS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let dirs_lock = PROTECTED_SERVER_DIRS.get_or_init(|| std::sync::Mutex::new(Vec::new()));

    let mut exact = vec![
        normalize_protected_path(config_path),
        normalize_protected_path(db_path),
    ];
    let db_str = db_path.to_string_lossy();
    for suffix in ["-wal", "-shm", "-journal"] {
        exact.push(normalize_protected_path(Path::new(&format!(
            "{}{}",
            db_str, suffix
        ))));
    }

    let config_dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let norm_dir = normalize_protected_path(&config_dir);

    for companion in [
        ".master.key",
        "plugin-auth.json",
        "plugins.json",
        "tool-pins.json",
        ".instance.lock",
        "fs_undo",
        "undo_snapshots",
        "sandbox_profiles",
    ] {
        exact.push(normalize_protected_path(&config_dir.join(companion)));
    }

    {
        let mut guard = paths_lock.lock().unwrap_or_else(|e| e.into_inner());
        for p in exact {
            if !guard.contains(&p) {
                guard.push(p);
            }
        }
    }
    {
        let mut guard = dirs_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains(&norm_dir) {
            guard.push(norm_dir);
        }
    }
}

/// Returns `true` if `abs_path` points to a protected mcp-server-box runtime/secret file
/// (master key, server config, SQLite DB, plugin credentials, undo snapshots, etc.).
pub fn is_server_secret_path(abs_path: &Path) -> bool {
    let file_name_lower = abs_path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(['.', ' ']).to_ascii_lowercase())
        .unwrap_or_default();

    // 1. Always-blocked mcp-server-box runtime/credential filenames anywhere
    if matches!(
        file_name_lower.as_str(),
        ".master.key"
            | "plugin-auth.json"
            | "mcp-server-box.db"
            | "mcp-server-box.db-wal"
            | "mcp-server-box.db-shm"
            | "mcp-server-box.db-journal"
            | ".instance.lock"
    ) || file_name_lower.starts_with("mcp-server-box.db.")
    {
        return true;
    }

    // 2. Heuristic for unregistered mcp-server-box config.toml (and backups) sitting next to
    // `.master.key` or `mcp-server-box.db`
    if file_name_lower == "config.toml"
        || (file_name_lower.starts_with("config.toml") && file_name_lower.contains(".bak"))
    {
        if let Some(parent) = abs_path.parent() {
            if parent.join(".master.key").exists()
                || parent.join("mcp-server-box.db").exists()
                || parent.join("plugin-auth.json").exists()
            {
                return true;
            }
        }
    }

    // 3. Exact or directory-scoped check against registered active server runtime paths
    let norm = normalize_protected_path(abs_path);
    if let Some(paths_lock) = PROTECTED_SERVER_PATHS.get() {
        let guard = paths_lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.iter().any(|p| norm == *p || norm.starts_with(p)) {
            return true;
        }
    }
    if let Some(dirs_lock) = PROTECTED_SERVER_DIRS.get() {
        if let Some(parent) = norm.parent() {
            let guard = dirs_lock.lock().unwrap_or_else(|e| e.into_inner());
            if guard.iter().any(|d| parent == d.as_path())
                && (file_name_lower == "config.toml"
                    || (file_name_lower.starts_with("config.toml")
                        && file_name_lower.contains(".bak"))
                    || file_name_lower.starts_with(".config.toml.tmp.")
                    || file_name_lower.ends_with(".db")
                    || file_name_lower.contains(".db-")
                    || file_name_lower.contains(".db.")
                    || matches!(
                        file_name_lower.as_str(),
                        "plugins.json"
                            | "tool-pins.json"
                            | "fs_undo"
                            | "undo_snapshots"
                            | "sandbox_profiles"
                    ))
            {
                return true;
            }
        }
    }

    false
}

/// Gate 5a: Token-level workspace allowlist check (normalizes `<workspace>@<task_id>` worktree syntax)
pub fn check_workspace_access(allowed_workspaces: &[String], workspace_name: &str) -> Result<()> {
    let base_name = workspace_name
        .split_once('@')
        .map(|(b, _)| b.trim())
        .filter(|b| !b.is_empty())
        .unwrap_or(workspace_name);
    if !allowed_workspaces.is_empty() && !allowed_workspaces.iter().any(|w| w == base_name) {
        bail!(
            "WORKSPACE_FORBIDDEN: token is not permitted to access workspace '{}'",
            workspace_name
        );
    }
    Ok(())
}

/// Gate 5b: Workspace path sandbox (canonicalize + dunce + symlink escape defense + .mcpignore)
pub fn resolve_workspace_path(
    cfg: &AppConfig,
    workspace_name: &str,
    rel_path: &str,
    require_write: bool,
) -> Result<ResolvedPath> {
    let (base_ws_query, worktree_task_id) = match workspace_name.split_once('@') {
        Some((base, tid)) if !base.trim().is_empty() && !tid.trim().is_empty() => {
            (base.trim(), Some(tid.trim()))
        }
        _ => (workspace_name, None),
    };

    let ws = cfg.find_workspace(base_ws_query).ok_or_else(|| {
        anyhow!(
            "WORKSPACE_NOT_FOUND: workspace '{}' not configured",
            workspace_name
        )
    })?;

    if require_write && ws.permission != WorkspacePermission::Rw {
        bail!(
            "WORKSPACE_READONLY: workspace '{}' is configured as RO",
            workspace_name
        );
    }

    let (effective_ws_name, root) = if let Some(tid) = worktree_task_id {
        let safe_tid = crate::tasks::validate_task_id(tid)?;
        let wt_dir =
            crate::worktree::compute_task_worktree_dir(Path::new(&ws.path), &ws.name, &safe_tid)?;
        if !wt_dir.is_dir() {
            bail!(
                "WORKTREE_NOT_FOUND: task worktree '{}@{}' does not exist (call worktree_create first)",
                ws.name,
                safe_tid
            );
        }
        let canon = dunce::canonicalize(&wt_dir)
            .map_err(|e| anyhow!("invalid worktree root '{}': {}", wt_dir.display(), e))?;
        (format!("{}@{}", ws.name, safe_tid), canon)
    } else {
        let canon = dunce::canonicalize(&ws.path)
            .map_err(|e| anyhow!("invalid workspace root '{}': {}", ws.path, e))?;
        (ws.name.clone(), canon)
    };

    let rel = rel_path.trim();
    if rel.contains('\0') {
        bail!("PATH_ESCAPE: NUL byte is forbidden in path");
    }
    #[cfg(windows)]
    if rel.contains(':') {
        bail!(
            "PATH_ESCAPE: ':' (drive prefix or NTFS alternate data stream) is forbidden ('{}')",
            rel
        );
    }
    let rel_pb = PathBuf::from(rel);

    if rel_pb.is_absolute() {
        bail!("PATH_ESCAPE: absolute paths are forbidden ('{}')", rel);
    }
    for comp in rel_pb.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::Prefix(_) | Component::RootDir
        ) {
            bail!(
                "PATH_ESCAPE: path traversal ('..') is forbidden ('{}')",
                rel
            );
        }
        #[cfg(windows)]
        if let Component::Normal(seg) = comp {
            if let Some(s) = seg.to_str() {
                if s.ends_with('.') || s.ends_with(' ') {
                    bail!(
                        "PATH_ESCAPE: trailing dot or space in path segment is forbidden on Windows ('{}')",
                        rel
                    );
                }
            }
        }
    }

    let candidate = if rel.is_empty() || rel == "." {
        root.clone()
    } else {
        root.join(&rel_pb)
    };

    // Reject dangling symlinks inside the workspace that point outside or to a non-existent target
    if let Ok(meta) = std::fs::symlink_metadata(&candidate) {
        if meta.file_type().is_symlink() && !candidate.exists() {
            bail!("PATH_ESCAPE: dangling symbolic link '{}' is forbidden", rel);
        }
    }

    let resolved = if candidate.exists() {
        dunce::canonicalize(&candidate)
            .map_err(|e| anyhow!("failed to resolve path '{}': {}", rel, e))?
    } else {
        let mut existing = candidate.as_path();
        let mut missing_parts = Vec::new();
        while !existing.exists() {
            if std::fs::symlink_metadata(existing)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                bail!(
                    "PATH_ESCAPE: dangling symbolic link ancestor in '{}' is forbidden",
                    rel
                );
            }
            if let Some(name) = existing.file_name() {
                missing_parts.push(name.to_os_string());
                existing = existing
                    .parent()
                    .ok_or_else(|| anyhow!("PATH_ESCAPE: invalid path '{}'", rel))?;
            } else {
                bail!("PATH_ESCAPE: invalid path '{}'", rel);
            }
        }
        let mut base = dunce::canonicalize(existing)?;
        for part in missing_parts.into_iter().rev() {
            base.push(part);
        }
        base
    };

    if !resolved.starts_with(&root) {
        bail!(
            "PATH_ESCAPE: resolved path escapes workspace '{}'",
            workspace_name
        );
    }

    if is_server_secret_path(&resolved) {
        bail!(
            "PATH_FORBIDDEN: '{}' is a protected mcp-server-box runtime/credential file and cannot be accessed by MCP tools",
            rel
        );
    }

    let is_dir = resolved.is_dir();
    if is_mcpignored(&root, &resolved, is_dir) {
        bail!("PATH_IGNORED: '{}' is excluded by .mcpignore", rel);
    }

    let clean_rel = resolved
        .strip_prefix(&root)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");

    if require_write {
        crate::sandbox::check_protected_write_path(&cfg.security.sandbox, &clean_rel)?;
    }

    Ok(ResolvedPath {
        workspace_name: effective_ws_name,
        root,
        abs_path: resolved,
        rel_path: clean_rel,
    })
}

/// Mandatory env var masking for sensitive keys
pub fn mask_env_value(key: &str, val: &str) -> String {
    let upper = key.to_ascii_uppercase();
    const SENSITIVE_MARKERS: [&str; 5] = ["KEY", "SECRET", "TOKEN", "PASS", "PWD"];
    if SENSITIVE_MARKERS.iter().any(|m| upper.contains(m)) {
        "***REDACTED***".to_string()
    } else {
        val.to_string()
    }
}
