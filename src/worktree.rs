use crate::config::normalize_display_path;
use crate::tasks::{list_workspace_tasks, validate_task_id};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// Process-wide lock serializing mutating Git worktree/merge operations so concurrent agents
/// never collide on `.git/index.lock` or race while merging into main.
fn git_op_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub path: String,
    pub head: String,
    pub branch: String,
    pub is_main: bool,
    pub is_detached: bool,
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeDiffSummary {
    pub path: String,
    pub branch: String,
    pub status_short: String,
    pub diff_stat: String,
    pub recent_commits: String,
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<(bool, String, String)> {
    let out = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(|e| anyhow!("GIT_EXEC_FAILED: failed to invoke git ({})", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    Ok((out.status.success(), stdout, stderr))
}

pub fn is_git_repo(repo_root: &Path) -> bool {
    run_git(repo_root, &["rev-parse", "--is-inside-work-tree"])
        .map(|(ok, out, _)| ok && out.trim() == "true")
        .unwrap_or(false)
}

fn sanitize_segment(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

pub fn validate_branch_name(raw: &str) -> Result<String> {
    let b = raw.trim();
    if b.is_empty() || b.len() > 120 {
        bail!("INVALID_BRANCH: branch name must be 1..120 characters");
    }
    if b.starts_with('-') || b.starts_with('/') || b.ends_with('/') || b.contains("..") {
        bail!("INVALID_BRANCH: invalid git branch name '{}'", b);
    }
    if !b
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
    {
        bail!(
            "INVALID_BRANCH: branch '{}' contains unsupported characters",
            b
        );
    }
    Ok(b.to_string())
}

/// Deterministic external worktree directory:
/// `<parent_of_repo>/.mcp-worktrees/<workspace_name>/<task_id>`
pub fn compute_task_worktree_dir(
    repo_root: &Path,
    workspace_name: &str,
    task_id: &str,
) -> Result<PathBuf> {
    let safe_task = validate_task_id(task_id)?;
    let safe_ws = sanitize_segment(workspace_name);
    let canon_root = dunce::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let base = canon_root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    Ok(base.join(".mcp-worktrees").join(safe_ws).join(safe_task))
}

fn extract_managed_task_id(path: &Path) -> Option<String> {
    // Expect .../.mcp-worktrees/<ws>/<task_id>
    let parent = path.parent()?;
    let grand = parent.parent()?;
    if grand.file_name().and_then(|n| n.to_str()) == Some(".mcp-worktrees") {
        path.file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
    } else {
        None
    }
}

pub fn list_worktrees(repo_root: &Path) -> Result<(bool, Vec<WorktreeInfo>)> {
    if !is_git_repo(repo_root) {
        return Ok((false, vec![]));
    }
    // Auto-heal stale worktree metadata if a worktree directory was deleted manually
    let _ = run_git(repo_root, &["worktree", "prune"]);
    let (ok, stdout, stderr) = run_git(repo_root, &["worktree", "list", "--porcelain"])?;
    if !ok {
        bail!("GIT_WORKTREE_LIST_FAILED: {}", stderr.trim());
    }

    let canon_main = dunce::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let mut items = Vec::new();
    let mut cur_path: Option<String> = None;
    let mut cur_head = String::new();
    let mut cur_branch = String::new();
    let mut cur_detached = false;

    let flush = |items: &mut Vec<WorktreeInfo>,
                 cur_path: &mut Option<String>,
                 cur_head: &mut String,
                 cur_branch: &mut String,
                 cur_detached: &mut bool| {
        if let Some(p) = cur_path.take() {
            let pb = PathBuf::from(&p);
            let canon_p = dunce::canonicalize(&pb).unwrap_or_else(|_| pb.clone());
            let is_main = canon_p == canon_main;
            let task_id = extract_managed_task_id(&canon_p);
            items.push(WorktreeInfo {
                path: normalize_display_path(&canon_p.to_string_lossy()),
                head: cur_head.chars().take(10).collect(),
                branch: cur_branch.clone(),
                is_main,
                is_detached: *cur_detached,
                task_id,
            });
            cur_head.clear();
            cur_branch.clear();
            *cur_detached = false;
        }
    };

    for line in stdout.lines() {
        let t = line.trim();
        if t.is_empty() {
            flush(
                &mut items,
                &mut cur_path,
                &mut cur_head,
                &mut cur_branch,
                &mut cur_detached,
            );
            continue;
        }
        if let Some(p) = t.strip_prefix("worktree ") {
            flush(
                &mut items,
                &mut cur_path,
                &mut cur_head,
                &mut cur_branch,
                &mut cur_detached,
            );
            cur_path = Some(p.trim().to_string());
        } else if let Some(h) = t.strip_prefix("HEAD ") {
            cur_head = h.trim().to_string();
        } else if let Some(b) = t.strip_prefix("branch ") {
            let raw_b = b.trim();
            cur_branch = raw_b
                .strip_prefix("refs/heads/")
                .unwrap_or(raw_b)
                .to_string();
        } else if t == "detached" {
            cur_detached = true;
        }
    }
    flush(
        &mut items,
        &mut cur_path,
        &mut cur_head,
        &mut cur_branch,
        &mut cur_detached,
    );

    Ok((true, items))
}

pub fn create_task_worktree(
    repo_root: &Path,
    workspace_name: &str,
    task_id: &str,
    branch_opt: Option<&str>,
    base_ref_opt: Option<&str>,
) -> Result<(PathBuf, String)> {
    let _guard = git_op_lock().lock().unwrap_or_else(|e| e.into_inner());
    if !is_git_repo(repo_root) {
        bail!(
            "NOT_A_GIT_REPO: workspace '{}' is not a Git repository",
            workspace_name
        );
    }
    let _ = run_git(repo_root, &["worktree", "prune"]);
    let safe_task = validate_task_id(task_id)?;
    let branch = match branch_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => validate_branch_name(b)?,
        None => format!("task/{}", safe_task),
    };

    let target_dir = compute_task_worktree_dir(repo_root, workspace_name, &safe_task)?;
    if target_dir.exists() {
        // Idempotent crash-recovery: if the directory is already a valid Git worktree, reuse it!
        if is_git_repo(&target_dir) {
            let (_, cur_b, _) = run_git(&target_dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
            let actual_branch = cur_b.trim();
            let resolved_branch = if actual_branch.is_empty() || actual_branch == "HEAD" {
                branch
            } else {
                actual_branch.to_string()
            };
            let canon = dunce::canonicalize(&target_dir).unwrap_or(target_dir);
            return Ok((canon, resolved_branch));
        }
        bail!(
            "WORKTREE_ALREADY_EXISTS: non-git directory '{}' already exists",
            normalize_display_path(&target_dir.to_string_lossy())
        );
    }
    if let Some(parent) = target_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let ref_name = format!("refs/heads/{}", branch);
    let (branch_exists, _, _) =
        run_git(repo_root, &["show-ref", "--verify", "--quiet", &ref_name])?;
    let target_str = target_dir.to_string_lossy().to_string();

    let (ok, _out, err) = if branch_exists {
        run_git(repo_root, &["worktree", "add", &target_str, &branch])?
    } else if let Some(base) = base_ref_opt.map(str::trim).filter(|s| !s.is_empty()) {
        let safe_base = validate_branch_name(base)?;
        run_git(
            repo_root,
            &["worktree", "add", "-b", &branch, &target_str, &safe_base],
        )?
    } else {
        run_git(repo_root, &["worktree", "add", "-b", &branch, &target_str])?
    };

    if !ok {
        bail!("GIT_WORKTREE_ADD_FAILED: {}", err.trim());
    }

    // Copy common untracked local env files if present (never overwrite)
    for env_file in [".env", ".env.local"] {
        let src = repo_root.join(env_file);
        let dst = target_dir.join(env_file);
        if src.is_file() && !dst.exists() {
            let _ = std::fs::copy(&src, &dst);
        }
    }

    let canon = dunce::canonicalize(&target_dir).unwrap_or(target_dir);
    Ok((canon, branch))
}

pub fn get_worktree_diff_summary(worktree_path: &Path) -> Result<WorktreeDiffSummary> {
    if !worktree_path.is_dir() {
        bail!(
            "WORKTREE_NOT_FOUND: directory '{}' does not exist",
            normalize_display_path(&worktree_path.to_string_lossy())
        );
    }
    let (_, branch_out, _) = run_git(worktree_path, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let (_, status_out, _) = run_git(worktree_path, &["status", "--short"])?;
    let (_, diff_out, _) = run_git(worktree_path, &["diff", "--stat"])?;
    let (_, log_out, _) = run_git(worktree_path, &["log", "-n", "5", "--oneline"])?;

    Ok(WorktreeDiffSummary {
        path: normalize_display_path(&worktree_path.to_string_lossy()),
        branch: branch_out.trim().to_string(),
        status_short: status_out.trim_end().to_string(),
        diff_stat: diff_out.trim_end().to_string(),
        recent_commits: log_out.trim_end().to_string(),
    })
}

pub fn remove_task_worktree(
    repo_root: &Path,
    worktree_path: &Path,
    force: bool,
    delete_branch: Option<&str>,
) -> Result<()> {
    let _guard = git_op_lock().lock().unwrap_or_else(|e| e.into_inner());
    remove_task_worktree_inner(repo_root, worktree_path, force, force, delete_branch)
}

fn remove_task_worktree_inner(
    repo_root: &Path,
    worktree_path: &Path,
    force_worktree: bool,
    force_branch: bool,
    delete_branch: Option<&str>,
) -> Result<()> {
    if !is_git_repo(repo_root) {
        bail!("NOT_A_GIT_REPO: repository root is not a Git repository");
    }
    let canon_main = dunce::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let canon_wt =
        dunce::canonicalize(worktree_path).unwrap_or_else(|_| worktree_path.to_path_buf());
    if canon_wt == canon_main {
        bail!("WORKTREE_PROTECTED: refusing to remove main repository working tree");
    }

    let wt_str = canon_wt.to_string_lossy().to_string();
    let (ok, _out, err) = if force_worktree {
        run_git(repo_root, &["worktree", "remove", "--force", &wt_str])?
    } else {
        run_git(repo_root, &["worktree", "remove", &wt_str])?
    };
    if !ok {
        bail!("GIT_WORKTREE_REMOVE_FAILED: {}", err.trim());
    }
    let _ = run_git(repo_root, &["worktree", "prune"]);

    if let Some(b) = delete_branch.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(safe_b) = validate_branch_name(b) {
            let flag = if force_branch { "-D" } else { "-d" };
            let _ = run_git(repo_root, &["branch", flag, &safe_b]);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinishWorktreeOutcome {
    /// One of: "merged_and_cleaned", "cleaned_no_changes", "deferred_main_dirty",
    /// "conflict_aborted", "committed_only"
    pub status: String,
    pub task_id: String,
    pub branch: String,
    pub main_branch: String,
    pub committed_in_worktree: bool,
    pub merged: bool,
    pub cleaned: bool,
    pub detail: String,
}

/// Safely finalize an isolated task Git worktree:
/// 1. Auto-commit any uncommitted changes inside the worktree so work is never lost.
/// 2. If there are no commits ahead of the main repo HEAD, cleanly remove the worktree & branch.
/// 3. If `auto_merge` is true:
///    - Abort/defer cleanly if the main working tree has uncommitted changes (never clobber main).
///    - Otherwise run `git merge --no-ff` in main; on success remove worktree & `-d` delete branch;
///      on conflict immediately run `git merge --abort` and keep the task branch intact.
fn is_merge_or_rebase_in_progress(repo_root: &Path) -> bool {
    let git_dir = match run_git(repo_root, &["rev-parse", "--git-dir"]) {
        Ok((true, out, _)) => {
            let p = PathBuf::from(out.trim());
            if p.is_absolute() {
                p
            } else {
                repo_root.join(p)
            }
        }
        _ => repo_root.join(".git"),
    };
    git_dir.join("MERGE_HEAD").exists()
        || git_dir.join("rebase-merge").exists()
        || git_dir.join("rebase-apply").exists()
        || git_dir.join("CHERRY_PICK_HEAD").exists()
}

fn git_has_identity(cwd: &Path) -> bool {
    let has_name = run_git(cwd, &["config", "user.name"])
        .map(|(ok, out, _)| ok && !out.trim().is_empty())
        .unwrap_or(false);
    let has_email = run_git(cwd, &["config", "user.email"])
        .map(|(ok, out, _)| ok && !out.trim().is_empty())
        .unwrap_or(false);
    has_name && has_email
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeHealthItem {
    pub path: String,
    pub head: String,
    pub branch: String,
    pub is_main: bool,
    pub is_detached: bool,
    pub task_id: Option<String>,
    pub task_status: Option<String>,
    pub dirty: bool,
    pub ahead_of_main: usize,
    pub is_stale: bool,
    /// "main" | "active" | "ready_to_merge" | "safe_to_clean" | "stale_needs_review"
    pub health: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceConcurrencyReport {
    pub is_git_repo: bool,
    pub main_branch: String,
    pub main_dirty: bool,
    pub main_dirty_files: Vec<String>,
    pub main_in_merge_or_rebase: bool,
    pub active_in_progress_tasks: Vec<String>,
    pub stale_in_progress_tasks: Vec<String>,
    pub worktrees: Vec<WorktreeHealthItem>,
    /// "main_workspace" | "create_worktree"
    pub recommended_mode: String,
    pub reason: String,
}

/// Inspect workspace Git state, active/stale in_progress tasks, and task worktree health
/// so an AI agent can deterministically decide whether to work on main or isolate in a worktree
/// and detect any orphaned/abandoned branches.
pub fn inspect_workspace_concurrency(repo_root: &Path) -> Result<WorkspaceConcurrencyReport> {
    let (is_git, raw_wts) = list_worktrees(repo_root)?;
    let tasks = list_workspace_tasks(repo_root, None).unwrap_or_default();
    let now = Utc::now();

    let mut active_in_progress = Vec::new();
    let mut stale_in_progress = Vec::new();
    let mut task_status_map = std::collections::HashMap::new();
    let mut task_updated_map = std::collections::HashMap::new();

    for t in &tasks {
        task_status_map.insert(t.id.clone(), t.status.clone());
        let age_hours = DateTime::parse_from_rfc3339(&t.updated_at)
            .map(|dt| (now - dt.with_timezone(&Utc)).num_hours())
            .unwrap_or(0);
        task_updated_map.insert(t.id.clone(), age_hours);
        if t.status == "in_progress" {
            // Tasks untouched for > 2 hours are treated as stale/interrupted, not active concurrency
            if age_hours > 2 {
                stale_in_progress.push(t.id.clone());
            } else {
                active_in_progress.push(t.id.clone());
            }
        }
    }

    if !is_git {
        return Ok(WorkspaceConcurrencyReport {
            is_git_repo: false,
            main_branch: String::new(),
            main_dirty: false,
            main_dirty_files: vec![],
            main_in_merge_or_rebase: false,
            active_in_progress_tasks: active_in_progress,
            stale_in_progress_tasks: stale_in_progress,
            worktrees: vec![],
            recommended_mode: "main_workspace".to_string(),
            reason: "当前工作空间不是 Git 仓库，直接在主目录修改。".to_string(),
        });
    }

    let (_, main_branch_out, _) = run_git(repo_root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let main_branch = main_branch_out.trim().to_string();
    let (_, main_status_out, _) = run_git(repo_root, &["status", "--porcelain"])?;
    let main_dirty_files: Vec<String> = main_status_out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(10)
        .map(ToString::to_string)
        .collect();
    let main_dirty = !main_dirty_files.is_empty();
    let main_in_merge_or_rebase = is_merge_or_rebase_in_progress(repo_root);

    let mut health_items = Vec::new();
    let mut active_task_worktrees = 0usize;

    for wt in raw_wts {
        if wt.is_main {
            health_items.push(WorktreeHealthItem {
                path: wt.path,
                head: wt.head,
                branch: wt.branch,
                is_main: true,
                is_detached: wt.is_detached,
                task_id: None,
                task_status: None,
                dirty: main_dirty,
                ahead_of_main: 0,
                is_stale: false,
                health: "main".to_string(),
            });
            continue;
        }

        let wt_pb = PathBuf::from(&wt.path);
        let dirty = run_git(&wt_pb, &["status", "--porcelain"])
            .map(|(ok, out, _)| ok && !out.trim().is_empty())
            .unwrap_or(false);
        let ahead_of_main = if !wt.branch.is_empty() {
            let range = format!("HEAD..{}", wt.branch);
            run_git(repo_root, &["rev-list", "--count", &range])
                .ok()
                .and_then(|(_, out, _)| out.trim().parse::<usize>().ok())
                .unwrap_or(0)
        } else {
            0
        };
        let task_status = wt
            .task_id
            .as_ref()
            .and_then(|id| task_status_map.get(id).cloned());
        let age_hours = wt
            .task_id
            .as_ref()
            .and_then(|id| task_updated_map.get(id).copied())
            .unwrap_or(0);
        let is_stale = age_hours >= 24;

        let health = if !dirty && ahead_of_main == 0 {
            "safe_to_clean"
        } else if !dirty
            && ahead_of_main > 0
            && matches!(task_status.as_deref(), Some("in_review") | Some("done"))
        {
            "ready_to_merge"
        } else if is_stale {
            "stale_needs_review"
        } else {
            active_task_worktrees += 1;
            "active"
        };

        health_items.push(WorktreeHealthItem {
            path: wt.path,
            head: wt.head,
            branch: wt.branch,
            is_main: false,
            is_detached: wt.is_detached,
            task_id: wt.task_id,
            task_status,
            dirty,
            ahead_of_main,
            is_stale,
            health: health.to_string(),
        });
    }

    let (recommended_mode, reason) = if !active_in_progress.is_empty() {
        (
            "create_worktree",
            format!(
                "检测到活跃进行中任务 {:?}（2小时内有更新），建议自动开启隔离 Worktree 避免冲突。",
                active_in_progress
            ),
        )
    } else if active_task_worktrees > 0 {
        (
            "create_worktree",
            format!(
                "检测到 {} 个活跃隔离 Worktree，建议开启独立 Worktree 隔离改动。",
                active_task_worktrees
            ),
        )
    } else if main_in_merge_or_rebase {
        (
            "create_worktree",
            "主工作区正处于 merge/rebase 中，建议开启隔离 Worktree 避免干扰。".to_string(),
        )
    } else if main_dirty {
        (
            "create_worktree",
            format!(
                "主工作区存在未提交改动（{} 项），若非当前任务自身改动建议开启隔离 Worktree。",
                main_dirty_files.len()
            ),
        )
    } else {
        (
            "main_workspace",
            "无其他活跃并发任务且主工作区干净，可直接在主工作区执行。".to_string(),
        )
    };

    Ok(WorkspaceConcurrencyReport {
        is_git_repo: true,
        main_branch,
        main_dirty,
        main_dirty_files,
        main_in_merge_or_rebase,
        active_in_progress_tasks: active_in_progress,
        stale_in_progress_tasks: stale_in_progress,
        worktrees: health_items,
        recommended_mode: recommended_mode.to_string(),
        reason,
    })
}

pub fn finish_task_worktree(
    repo_root: &Path,
    workspace_name: &str,
    task_id: &str,
    commit_message_opt: Option<&str>,
    auto_merge: bool,
) -> Result<FinishWorktreeOutcome> {
    let _guard = git_op_lock().lock().unwrap_or_else(|e| e.into_inner());
    if !is_git_repo(repo_root) {
        bail!(
            "NOT_A_GIT_REPO: workspace '{}' is not a Git repository",
            workspace_name
        );
    }
    let safe_task = validate_task_id(task_id)?;
    let wt_dir = compute_task_worktree_dir(repo_root, workspace_name, &safe_task)?;
    if !wt_dir.is_dir() {
        bail!(
            "WORKTREE_NOT_FOUND: task worktree '{}' does not exist",
            normalize_display_path(&wt_dir.to_string_lossy())
        );
    }

    let (_, wt_branch_out, _) = run_git(&wt_dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let branch = wt_branch_out.trim().to_string();
    let (_, main_branch_out, _) = run_git(repo_root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let main_branch = main_branch_out.trim().to_string();

    // 1. Commit any pending changes inside the isolated worktree (excluding local env/secret files)
    let (_, wt_status, _) = run_git(&wt_dir, &["status", "--porcelain"])?;
    let mut committed_in_worktree = false;
    if !wt_status.trim().is_empty() {
        let (ok_add, _, err_add) = run_git(&wt_dir, &["add", "-A"])?;
        if !ok_add {
            bail!("GIT_ADD_FAILED: {}", err_add.trim());
        }
        // Always unstage local secret/env files in case they were not in .gitignore
        for sensitive in [".env", ".env.local"] {
            let _ = run_git(&wt_dir, &["reset", "-q", "HEAD", "--", sensitive]);
        }
        // Check whether anything was actually staged (e.g. if only .env existed)
        let (nothing_staged, _, _) = run_git(&wt_dir, &["diff", "--cached", "--quiet"])?;
        if !nothing_staged {
            let msg = commit_message_opt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("task({}): complete isolated task changes", safe_task));
            let (ok_commit, _, err_commit) = if git_has_identity(&wt_dir) {
                run_git(&wt_dir, &["commit", "-m", &msg])?
            } else {
                run_git(
                    &wt_dir,
                    &[
                        "-c",
                        "user.name=mcp-server-box",
                        "-c",
                        "user.email=mcp-server-box@local",
                        "commit",
                        "-m",
                        &msg,
                    ],
                )?
            };
            if !ok_commit {
                bail!("GIT_COMMIT_FAILED: {}", err_commit.trim());
            }
            committed_in_worktree = true;
        }
    }

    // 2. Check if the task branch has any commits ahead of main HEAD
    let range = format!("HEAD..{}", branch);
    let (_, ahead_out, _) = run_git(repo_root, &["rev-list", "--count", &range])?;
    let ahead_count: usize = ahead_out.trim().parse().unwrap_or(0);
    if ahead_count == 0 {
        remove_task_worktree_inner(repo_root, &wt_dir, true, false, Some(&branch))?;
        return Ok(FinishWorktreeOutcome {
            status: "cleaned_no_changes".to_string(),
            task_id: safe_task,
            branch,
            main_branch,
            committed_in_worktree,
            merged: false,
            cleaned: true,
            detail: "隔离分支无新增提交，已自动清理临时 Worktree 与空分支。".to_string(),
        });
    }

    if !auto_merge {
        return Ok(FinishWorktreeOutcome {
            status: "committed_only".to_string(),
            task_id: safe_task,
            branch,
            main_branch,
            committed_in_worktree,
            merged: false,
            cleaned: false,
            detail: format!(
                "已在隔离分支提交 {} 个变更提交（未自动合并）。",
                ahead_count
            ),
        });
    }

    // 3. Guard: never merge into detached HEAD or in-progress merge/rebase
    if main_branch.is_empty() || main_branch == "HEAD" || is_merge_or_rebase_in_progress(repo_root)
    {
        return Ok(FinishWorktreeOutcome {
            status: "deferred_main_not_ready".to_string(),
            task_id: safe_task,
            branch: branch.clone(),
            main_branch,
            committed_in_worktree,
            merged: false,
            cleaned: false,
            detail: format!(
                "主工作区当前处于 detached HEAD 或正在 merge/rebase，已暂停自动合并并保留分支 `{}`（包含 {} 个提交）。",
                branch, ahead_count
            ),
        });
    }

    // 4. Guard: never merge into a dirty main working tree
    let (_, main_status, _) = run_git(repo_root, &["status", "--porcelain"])?;
    if !main_status.trim().is_empty() {
        return Ok(FinishWorktreeOutcome {
            status: "deferred_main_dirty".to_string(),
            task_id: safe_task,
            branch: branch.clone(),
            main_branch,
            committed_in_worktree,
            merged: false,
            cleaned: false,
            detail: format!(
                "主工作区当前有未提交改动，已暂停自动合并并保留分支 `{}`（包含 {} 个提交）。待主工作区干净后再合并。",
                branch, ahead_count
            ),
        });
    }

    // 5. Attempt safe --no-ff merge into main; abort immediately on conflict
    let merge_msg = format!("merge({}): merge branch {}", safe_task, branch);
    let (ok_merge, merge_out, merge_err) = if git_has_identity(repo_root) {
        run_git(repo_root, &["merge", "--no-ff", &branch, "-m", &merge_msg])?
    } else {
        run_git(
            repo_root,
            &[
                "-c",
                "user.name=mcp-server-box",
                "-c",
                "user.email=mcp-server-box@local",
                "merge",
                "--no-ff",
                &branch,
                "-m",
                &merge_msg,
            ],
        )?
    };
    if !ok_merge {
        let _ = run_git(repo_root, &["merge", "--abort"]);
        let reason = if !merge_err.trim().is_empty() {
            merge_err.trim().to_string()
        } else {
            merge_out.trim().to_string()
        };
        return Ok(FinishWorktreeOutcome {
            status: "conflict_aborted".to_string(),
            task_id: safe_task,
            branch: branch.clone(),
            main_branch,
            committed_in_worktree,
            merged: false,
            cleaned: false,
            detail: format!(
                "自动合并到主分支时发生冲突，已自动回滚主工作区并保留分支 `{}` 供排查：{}",
                branch, reason
            ),
        });
    }

    // 6. Merge succeeded -> remove worktree (force_worktree=true for copied untracked .env) & safely delete merged branch (-d only)
    remove_task_worktree_inner(repo_root, &wt_dir, true, false, Some(&branch))?;
    Ok(FinishWorktreeOutcome {
        status: "merged_and_cleaned".to_string(),
        task_id: safe_task,
        branch: branch.clone(),
        main_branch: main_branch.clone(),
        committed_in_worktree,
        merged: true,
        cleaned: true,
        detail: format!(
            "已将分支 `{}`（{} 个提交）安全合并至 `{}`，并自动清理临时 Worktree 与分支。",
            branch, ahead_count, main_branch
        ),
    })
}
