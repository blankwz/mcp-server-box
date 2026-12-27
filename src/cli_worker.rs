//! Headless CLI Worker Orchestrator (`worker_*` tools).
//!
//! Dispatches heavy coding tasks to locally installed headless AI coding CLIs
//! (`claude`, `codex`, `gemini`) with optional Git Worktree isolation, captures
//! bounded stdout/stderr tail into SQLite (`cli_workers`), optionally exposes a
//! local preview port via `port_preview`, and sends IM completion summaries.

use crate::config::ChannelConfig;
use crate::db::CliWorkerRecord;
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub const ALLOWED_CLI_ENGINES: &[&str] = &["claude", "codex", "gemini"];
pub const DEFAULT_WORKER_TIMEOUT_SECS: u64 = 600;
pub const MAX_WORKER_TIMEOUT_SECS: u64 = 1800;
const MAX_OUTPUT_TAIL_CHARS: usize = 16_000;
const MAX_INJECTED_TASK_MD_BYTES: usize = 32_768;

#[derive(Debug, Clone)]
pub struct DispatchWorkerParams {
    pub workspace: String,
    pub workspace_root: PathBuf,
    pub engine: String,
    pub prompt: String,
    pub task_id: String,
    pub use_worktree: bool,
    pub preview_port: Option<u16>,
    pub timeout_secs: u64,
    pub notify_im: bool,
    pub requested_by: String,
}

pub fn validate_engine(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !ALLOWED_CLI_ENGINES.contains(&norm.as_str()) {
        bail!(
            "INVALID_ENGINE: '{}' is not allowed (expected one of: {})",
            raw,
            ALLOWED_CLI_ENGINES.join(", ")
        );
    }
    Ok(norm)
}

/// Resolve CLI binary name on Windows (prefers `.cmd`/`.exe` shims in PATH for npm-installed CLIs).
pub fn resolve_cli_program(engine: &str) -> String {
    #[cfg(windows)]
    {
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                for ext in ["exe", "cmd", "bat"] {
                    let candidate = dir.join(format!("{}.{}", engine, ext));
                    if candidate.is_file() {
                        return candidate.to_string_lossy().to_string();
                    }
                }
            }
        }
    }
    engine.to_string()
}

/// Build safe headless CLI argv for each supported coding agent engine.
/// Prompts are ALWAYS delivered via `stdin` rather than CLI arguments so long/multi-line
/// prompts never trigger Windows `.cmd` batch argument errors (CVE-2024-24576 / 8191-char limit).
pub fn build_cli_args(
    engine: &str,
    use_worktree: bool,
    main_workspace_root: Option<&Path>,
) -> Vec<String> {
    match engine {
        "claude" => {
            let mut args = vec![
                "-p".to_string(),
                "--output-format".to_string(),
                "text".to_string(),
                "--permission-mode".to_string(),
                "acceptEdits".to_string(),
            ];
            if use_worktree {
                if let Some(root) = main_workspace_root {
                    let norm = root.to_string_lossy().replace('\\', "/");
                    if !norm.trim().is_empty() {
                        args.push("--add-dir".to_string());
                        args.push(norm);
                    }
                }
            }
            args
        }
        "codex" => vec!["exec".to_string(), "-".to_string()],
        "gemini" => vec!["-p".to_string(), "".to_string()],
        _ => vec!["-p".to_string()],
    }
}

/// Compose the full stdin payload for a headless worker. When `task_id` matches an existing
/// `.mcp-server-box/tasks/<task_id>.md` file in the main repo, its content is embedded directly
/// into stdin so isolated worktree workers never get blocked trying to read untracked task cards.
pub fn compose_worker_stdin_prompt(prompt: &str, task_id: &str, workspace_root: &Path) -> String {
    let tid = task_id.trim();
    if tid.is_empty() || tid.contains('/') || tid.contains('\\') || tid.contains("..") {
        return prompt.to_string();
    }
    let task_file = workspace_root
        .join(".mcp-server-box")
        .join("tasks")
        .join(format!("{}.md", tid));
    let Ok(raw) = std::fs::read_to_string(&task_file) else {
        return prompt.to_string();
    };
    let trimmed_md = raw.trim();
    if trimmed_md.is_empty() {
        return prompt.to_string();
    }
    let bounded_md = if trimmed_md.len() > MAX_INJECTED_TASK_MD_BYTES {
        let mut end = 0usize;
        for (idx, ch) in trimmed_md.char_indices() {
            if idx + ch.len_utf8() > MAX_INJECTED_TASK_MD_BYTES {
                break;
            }
            end = idx + ch.len_utf8();
        }
        format!("{}\n... [task card truncated]", &trimmed_md[..end])
    } else {
        trimmed_md.to_string()
    };
    format!(
        "{}\n\n---\n## 关联任务卡 ({}.md)\n{}\n",
        prompt.trim(),
        tid,
        bounded_md
    )
}

fn truncate_tail(raw: &str, max_chars: usize) -> String {
    let count = raw.chars().count();
    if count <= max_chars {
        raw.to_string()
    } else {
        raw.chars().skip(count - max_chars).collect()
    }
}

/// Dispatch a headless CLI worker in the background and return its persisted record immediately.
pub async fn dispatch_worker(
    state: &Arc<AppState>,
    params: DispatchWorkerParams,
) -> Result<CliWorkerRecord> {
    let engine = validate_engine(&params.engine)?;
    let prompt = params.prompt.trim();
    if prompt.is_empty() {
        return Err(anyhow!("prompt 不能为空"));
    }

    let mut workdir = params.workspace_root.clone();
    let mut worktree_path_str = String::new();
    let mut branch_str = String::new();

    if params.use_worktree {
        let tid = if params.task_id.trim().is_empty() {
            format!("W{}", chrono::Utc::now().timestamp() % 100000)
        } else {
            params.task_id.trim().to_string()
        };
        let (wt_path, branch) = crate::worktree::create_task_worktree(
            &params.workspace_root,
            &params.workspace,
            &tid,
            None,
            None,
        )?;
        workdir = wt_path.clone();
        worktree_path_str = wt_path.to_string_lossy().to_string();
        branch_str = branch;
    }

    let ws_db = params.workspace.clone();
    let eng_db = engine.clone();
    let prompt_db = prompt.to_string();
    let tid_db = params.task_id.trim().to_string();
    let wt_db = worktree_path_str.clone();
    let br_db = branch_str.clone();
    let record = state
        .db
        .run(move |db| db.create_cli_worker(&ws_db, &eng_db, &prompt_db, &tid_db, &wt_db, &br_db))
        .await?;

    let worker_id = record.id.clone();
    let state_bg = Arc::clone(state);
    let timeout_secs = params.timeout_secs.clamp(30, MAX_WORKER_TIMEOUT_SECS);
    let argv = build_cli_args(&engine, params.use_worktree, Some(&params.workspace_root));
    let stdin_payload =
        compose_worker_stdin_prompt(prompt, &params.task_id, &params.workspace_root);
    let preview_port = params.preview_port;
    let notify_im = params.notify_im;
    let requested_by = params.requested_by.clone();
    let workspace = params.workspace.clone();
    let task_id = params.task_id.trim().to_string();
    let branch_for_msg = branch_str.clone();

    tokio::spawn(async move {
        let started_at = chrono::Utc::now();
        let bin_name = resolve_cli_program(&engine);
        let sandbox_cfg = state_bg.config.read().await.security.sandbox.clone();
        let proxy_addr = state_bg.sandbox_proxy.listen_addr();
        let mut cmd = if sandbox_cfg.apply_to_workers
            && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some())
        {
            let profile_dir = state_bg.sandbox_profiles_dir();
            let ctx = crate::sandbox::SandboxExecContext {
                cfg: &sandbox_cfg,
                mode_override: None,
                profile_dir: &profile_dir,
                workspace_root: Some(&workdir),
                writable: true,
                extra_allowed_domains: &[],
                proxy_addr,
            };
            match crate::sandbox::build_sandboxed_command(&bin_name, &argv, &ctx) {
                Ok((c, label)) => {
                    tracing::info!(worker = %worker_id, sandbox = %label, "Spawning CLI worker inside sandbox");
                    c
                }
                Err(e) => {
                    tracing::warn!(worker = %worker_id, error = %e, "Sandbox wrapper failed, falling back to direct spawn");
                    let mut c = Command::new(&bin_name);
                    c.args(&argv);
                    c
                }
            }
        } else {
            let mut c = Command::new(&bin_name);
            c.args(&argv);
            c
        };
        cmd.current_dir(&workdir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let spawn_and_run = async {
            let mut child = cmd.spawn()?;
            if let Some(mut child_stdin) = child.stdin.take() {
                let _ = child_stdin.write_all(stdin_payload.as_bytes()).await;
                let _ = child_stdin.shutdown().await;
            }
            child.wait_with_output().await
        };

        let exec_res = tokio::time::timeout(Duration::from_secs(timeout_secs), spawn_and_run).await;
        let (status, exit_code, output_tail) = match exec_res {
            Ok(Ok(out)) => {
                let mut combined = String::new();
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                if !stdout.is_empty() {
                    combined.push_str(&stdout);
                }
                if !stderr.is_empty() {
                    if !combined.is_empty() {
                        combined.push_str("\n--- STDERR ---\n");
                    }
                    combined.push_str(&stderr);
                }
                if sandbox_cfg.structured_violation_feedback {
                    if let Some(v) = state_bg.sandbox_proxy.format_violations_since(started_at) {
                        combined.push_str("\n--- SANDBOX VIOLATIONS ---\n");
                        combined.push_str(&v);
                    }
                }
                let code = out.status.code();
                let st = if out.status.success() {
                    "completed"
                } else {
                    "failed"
                };
                (
                    st.to_string(),
                    code,
                    truncate_tail(&combined, MAX_OUTPUT_TAIL_CHARS),
                )
            }
            Ok(Err(e)) => (
                "failed".to_string(),
                None,
                format!("SPAWN_FAILED: failed to launch '{}': {}", engine, e),
            ),
            Err(_) => (
                "failed".to_string(),
                None,
                format!("TIMEOUT: worker exceeded {}s limit", timeout_secs),
            ),
        };

        // Optionally expose local preview port for instant phone review
        let mut preview_url = String::new();
        if status == "completed" {
            if let Some(port) = preview_port {
                if let Ok(entry) = state_bg.port_previews.expose(
                    port,
                    crate::port_preview::DEFAULT_PREVIEW_TTL_SECS,
                    format!("worker-{}", worker_id),
                    requested_by,
                    &state_bg.active_bind,
                ) {
                    preview_url = crate::port_preview::build_preview_url(&state_bg, &entry).await;
                }
            }
        }

        let wid_db = worker_id.clone();
        let st_db = status.clone();
        let tail_db = output_tail.clone();
        let pv_db = preview_url.clone();
        let _ = state_bg
            .db
            .run(move |db| db.finish_cli_worker(&wid_db, &st_db, exit_code, &tail_db, &pv_db))
            .await;

        // Notify enabled IM channels if requested
        if notify_im
            && state_bg
                .plugins
                .is_enabled(crate::plugins::BUILTIN_CHANNELS)
                .await
        {
            let channels: Vec<ChannelConfig> = {
                let cfg = state_bg.config.read().await;
                cfg.channels
                    .items
                    .iter()
                    .filter(|c| c.enabled && !c.default_target.trim().is_empty())
                    .cloned()
                    .collect()
            };
            let mut msg = format!(
                "[CLI Worker {} · {}]\n项目: {} | 引擎: {}",
                worker_id, status, workspace, engine
            );
            if !task_id.is_empty() {
                msg.push_str(&format!(" | 任务: {}", task_id));
            }
            if !branch_for_msg.is_empty() {
                msg.push_str(&format!("\n分支: {}", branch_for_msg));
            }
            if !preview_url.is_empty() {
                msg.push_str(&format!("\n预览链接: {}", preview_url));
            }
            let snippet = truncate_tail(output_tail.trim(), 500);
            if !snippet.is_empty() {
                msg.push_str(&format!("\n\n输出摘要:\n{}", snippet));
            }
            for ch in channels {
                let _ = crate::channels::send_channel_message(&state_bg, &ch, None, &msg).await;
            }
        }
    });

    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use tempfile::tempdir;

    #[test]
    fn engine_allowlist_and_args_work() {
        assert_eq!(validate_engine("Claude").unwrap(), "claude");
        assert_eq!(validate_engine("codex").unwrap(), "codex");
        assert_eq!(validate_engine("gemini").unwrap(), "gemini");
        assert!(validate_engine("bash").is_err());

        // Main workspace mode: stdin-based prompt (no prompt in argv), controlled acceptEdits
        assert_eq!(
            build_cli_args("claude", false, Some(Path::new("G:/repo"))),
            vec![
                "-p",
                "--output-format",
                "text",
                "--permission-mode",
                "acceptEdits"
            ]
        );
        // Isolated worktree mode: automatically grants --add-dir for main repo visibility
        assert_eq!(
            build_cli_args("claude", true, Some(Path::new("G:\\AICODE\\repo"))),
            vec![
                "-p",
                "--output-format",
                "text",
                "--permission-mode",
                "acceptEdits",
                "--add-dir",
                "G:/AICODE/repo"
            ]
        );
        assert_eq!(build_cli_args("codex", false, None), vec!["exec", "-"]);
        assert_eq!(build_cli_args("gemini", false, None), vec!["-p", ""]);
    }

    #[test]
    fn composes_stdin_prompt_with_embedded_task_card() {
        let dir = tempdir().unwrap();
        let tasks_dir = dir.path().join(".mcp-server-box").join("tasks");
        std::fs::create_dir_all(&tasks_dir).unwrap();
        std::fs::write(
            tasks_dir.join("T-099.md"),
            "## 拆解子任务\n- [ ] 实现功能 A\n",
        )
        .unwrap();

        let composed = compose_worker_stdin_prompt("按任务卡执行\n第二行", "T-099", dir.path());
        assert!(composed.contains("按任务卡执行\n第二行"));
        assert!(composed.contains("关联任务卡 (T-099.md)"));
        assert!(composed.contains("实现功能 A"));
    }

    #[test]
    fn cli_worker_db_lifecycle_roundtrip() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("workers.db")).unwrap();
        let w = db
            .create_cli_worker("Seeflow", "claude", "run tests", "T-001", "", "task/T-001")
            .unwrap();
        assert_eq!(w.id, "W-001");
        assert_eq!(w.status, "running");

        let done = db
            .finish_cli_worker(
                &w.id,
                "completed",
                Some(0),
                "all green",
                "https://example/p/1",
            )
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "completed");
        assert_eq!(done.exit_code, Some(0));
        assert_eq!(done.preview_url, "https://example/p/1");
    }
}
