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
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

pub const ALLOWED_CLI_ENGINES: &[&str] = &["claude", "codex", "gemini"];
pub const DEFAULT_WORKER_TIMEOUT_SECS: u64 = 600;
pub const MAX_WORKER_TIMEOUT_SECS: u64 = 1800;
const MAX_OUTPUT_TAIL_CHARS: usize = 16_000;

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
pub fn build_cli_args(engine: &str, prompt: &str) -> Vec<String> {
    match engine {
        "claude" => vec![
            "-p".to_string(),
            prompt.to_string(),
            "--output-format".to_string(),
            "text".to_string(),
        ],
        "codex" => vec!["exec".to_string(), prompt.to_string()],
        "gemini" => vec!["-p".to_string(), prompt.to_string()],
        _ => vec!["-p".to_string(), prompt.to_string()],
    }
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

    let record = state.db.create_cli_worker(
        &params.workspace,
        &engine,
        prompt,
        params.task_id.trim(),
        &worktree_path_str,
        &branch_str,
    )?;

    let worker_id = record.id.clone();
    let state_bg = Arc::clone(state);
    let timeout_secs = params.timeout_secs.clamp(30, MAX_WORKER_TIMEOUT_SECS);
    let argv = build_cli_args(&engine, prompt);
    let preview_port = params.preview_port;
    let notify_im = params.notify_im;
    let requested_by = params.requested_by.clone();
    let workspace = params.workspace.clone();
    let task_id = params.task_id.trim().to_string();
    let branch_for_msg = branch_str.clone();

    tokio::spawn(async move {
        let bin_name = resolve_cli_program(&engine);
        let mut cmd = Command::new(&bin_name);
        cmd.args(&argv)
            .current_dir(&workdir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let exec_res = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output()).await;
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
                let code = out.status.code();
                let st = if out.status.success() {
                    "completed"
                } else {
                    "failed"
                };
                (st.to_string(), code, truncate_tail(&combined, MAX_OUTPUT_TAIL_CHARS))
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

        let _ = state_bg.db.finish_cli_worker(
            &worker_id,
            &status,
            exit_code,
            &output_tail,
            &preview_url,
        );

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

        assert_eq!(
            build_cli_args("claude", "fix tests"),
            vec!["-p", "fix tests", "--output-format", "text"]
        );
        assert_eq!(build_cli_args("codex", "fix tests"), vec!["exec", "fix tests"]);
        assert_eq!(build_cli_args("gemini", "fix tests"), vec!["-p", "fix tests"]);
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
            .finish_cli_worker(&w.id, "completed", Some(0), "all green", "https://example/p/1")
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "completed");
        assert_eq!(done.exit_code, Some(0));
        assert_eq!(done.preview_url, "https://example/p/1");
    }
}
