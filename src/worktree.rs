use crate::config::normalize_display_path;
use crate::tasks::validate_task_id;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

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
        bail!("INVALID_BRANCH: branch '{}' contains unsupported characters", b);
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
    if !is_git_repo(repo_root) {
        bail!("NOT_A_GIT_REPO: workspace '{}' is not a Git repository", workspace_name);
    }
    let safe_task = validate_task_id(task_id)?;
    let branch = match branch_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => validate_branch_name(b)?,
        None => format!("task/{}", safe_task),
    };

    let target_dir = compute_task_worktree_dir(repo_root, workspace_name, &safe_task)?;
    if target_dir.exists() {
        bail!(
            "WORKTREE_ALREADY_EXISTS: directory '{}' already exists",
            normalize_display_path(&target_dir.to_string_lossy())
        );
    }
    if let Some(parent) = target_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let ref_name = format!("refs/heads/{}", branch);
    let (branch_exists, _, _) = run_git(repo_root, &["show-ref", "--verify", "--quiet", &ref_name])?;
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
    if !is_git_repo(repo_root) {
        bail!("NOT_A_GIT_REPO: repository root is not a Git repository");
    }
    let canon_main = dunce::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let canon_wt = dunce::canonicalize(worktree_path).unwrap_or_else(|_| worktree_path.to_path_buf());
    if canon_wt == canon_main {
        bail!("WORKTREE_PROTECTED: refusing to remove main repository working tree");
    }

    let wt_str = canon_wt.to_string_lossy().to_string();
    let (ok, _out, err) = if force {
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
            let flag = if force { "-D" } else { "-d" };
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
pub fn finish_task_worktree(
    repo_root: &Path,
    workspace_name: &str,
    task_id: &str,
    commit_message_opt: Option<&str>,
    auto_merge: bool,
) -> Result<FinishWorktreeOutcome> {
    if !is_git_repo(repo_root) {
        bail!("NOT_A_GIT_REPO: workspace '{}' is not a Git repository", workspace_name);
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

    // 1. Commit any pending changes inside the isolated worktree
    let (_, wt_status, _) = run_git(&wt_dir, &["status", "--porcelain"])?;
    let mut committed_in_worktree = false;
    if !wt_status.trim().is_empty() {
        let (ok_add, _, err_add) = run_git(&wt_dir, &["add", "-A"])?;
        if !ok_add {
            bail!("GIT_ADD_FAILED: {}", err_add.trim());
        }
        let msg = commit_message_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("task({}): complete isolated task changes", safe_task));
        let (ok_commit, _, err_commit) = run_git(&wt_dir, &["commit", "-m", &msg])?;
        if !ok_commit {
            bail!("GIT_COMMIT_FAILED: {}", err_commit.trim());
        }
        committed_in_worktree = true;
    }

    // 2. Check if the task branch has any commits ahead of main HEAD
    let range = format!("HEAD..{}", branch);
    let (_, ahead_out, _) = run_git(repo_root, &["rev-list", "--count", &range])?;
    let ahead_count: usize = ahead_out.trim().parse().unwrap_or(0);
    if ahead_count == 0 {
        remove_task_worktree(repo_root, &wt_dir, false, Some(&branch))?;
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
            detail: format!("已在隔离分支提交 {} 个变更提交（未自动合并）。", ahead_count),
        });
    }

    // 3. Guard: never merge into a dirty main working tree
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

    // 4. Attempt safe --no-ff merge into main; abort immediately on conflict
    let merge_msg = format!("merge({}): merge branch {}", safe_task, branch);
    let (ok_merge, merge_out, merge_err) =
        run_git(repo_root, &["merge", "--no-ff", &branch, "-m", &merge_msg])?;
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

    // 5. Merge succeeded -> remove worktree & safely delete merged branch (-d)
    remove_task_worktree(repo_root, &wt_dir, false, Some(&branch))?;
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
