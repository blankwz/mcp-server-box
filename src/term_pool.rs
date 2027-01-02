use crate::proc_pool::kill_process_tree;
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, RwLock};

const MAX_TERM_BUFFER_BYTES: usize = 256 * 1024;
pub const MAX_ACTIVE_TERMINALS: usize = 10;
pub const DEFAULT_IDLE_REAP_SECS: u64 = 30 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalSessionInfo {
    pub session_id: String,
    pub workspace: String,
    pub shell: String,
    pub pid: Option<u32>,
    pub cwd: String,
    pub status: String, // "running" | "closed"
    pub created_at: DateTime<Utc>,
}

struct SharedOutput {
    buf: String,
    last_activity: Instant,
    exited: bool,
}

struct TerminalEntry {
    info: TerminalSessionInfo,
    is_powershell: bool,
    stdin: Arc<Mutex<ChildStdin>>,
    output: Arc<Mutex<SharedOutput>>,
    child: Arc<Mutex<Child>>,
    last_used_at: Instant,
}

pub struct TerminalPool {
    sessions: RwLock<HashMap<String, Arc<Mutex<TerminalEntry>>>>,
}

impl TerminalPool {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    pub async fn open_session(
        &self,
        workspace: String,
        cwd: &Path,
        shell_override: Option<&str>,
    ) -> Result<(TerminalSessionInfo, String)> {
        // Proactively reap idle sessions before enforcing the concurrency cap
        self.reap_idle(DEFAULT_IDLE_REAP_SECS).await;
        if self.sessions.read().await.len() >= MAX_ACTIVE_TERMINALS {
            bail!(
                "TERM_LIMIT_REACHED: maximum active terminal sessions ({}) reached; close unused sessions via term_close",
                MAX_ACTIVE_TERMINALS
            );
        }

        let (program, args, is_powershell) = resolve_shell(shell_override);
        let mut cmd = Command::new(&program);
        cmd.args(&args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("failed to spawn shell '{}': {}", program, e))?;
        let pid = child.id();
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("failed to capture shell stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("failed to capture shell stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("failed to capture shell stderr"))?;

        // Ensure UTF-8 encoding on Windows PowerShell/cmd
        if is_powershell {
            let _ = stdin
                .write_all(b"[Console]::InputEncoding = [System.Text.Encoding]::UTF8; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8\n")
                .await;
            let _ = stdin.flush().await;
        }

        let output = Arc::new(Mutex::new(SharedOutput {
            buf: String::new(),
            last_activity: Instant::now(),
            exited: false,
        }));

        spawn_reader(stdout, Arc::clone(&output));
        spawn_reader(stderr, Arc::clone(&output));

        // Give the shell a short moment to emit any startup banner
        tokio::time::sleep(Duration::from_millis(200)).await;
        let initial_output = {
            let mut out = output.lock().await;
            std::mem::take(&mut out.buf)
        };

        let session_id = format!("term_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let info = TerminalSessionInfo {
            session_id: session_id.clone(),
            workspace,
            shell: program,
            pid,
            cwd: crate::config::normalize_display_path(&cwd.to_string_lossy()),
            status: "running".to_string(),
            created_at: Utc::now(),
        };

        let entry = TerminalEntry {
            info: info.clone(),
            is_powershell,
            stdin: Arc::new(Mutex::new(stdin)),
            output,
            child: Arc::new(Mutex::new(child)),
            last_used_at: Instant::now(),
        };

        self.sessions
            .write()
            .await
            .insert(session_id, Arc::new(Mutex::new(entry)));

        Ok((info, initial_output.trim().to_string()))
    }

    pub async fn send_input(
        &self,
        session_id: &str,
        input: &str,
        wait_ms: u64,
    ) -> Result<(String, String, bool)> {
        let entry_arc = {
            let map = self.sessions.read().await;
            map.get(session_id)
                .cloned()
                .ok_or_else(|| anyhow!("terminal session '{}' not found", session_id))?
        };

        let mut entry = entry_arc.lock().await;
        if entry.info.status != "running" {
            bail!("terminal session '{}' is already closed", session_id);
        }
        entry.last_used_at = Instant::now();

        // Clear any leftover unread bytes before sending
        let pre_buf = {
            let mut out = entry.output.lock().await;
            out.last_activity = Instant::now();
            std::mem::take(&mut out.buf)
        };

        let marker = format!(
            "__MCP_TERM_DONE_{}__",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let trimmed = input.trim_end_matches(&['\r', '\n'][..]);
        let payload = if entry.is_powershell {
            format!(
                "{}\nWrite-Output (\"{}\" + (Get-Location).Path)\n",
                trimmed, marker
            )
        } else {
            #[cfg(target_os = "windows")]
            {
                format!("{}\r\necho {}%CD%\r\n", trimmed, marker)
            }
            #[cfg(not(target_os = "windows"))]
            {
                format!("{}\nprintf '\\n%s%s\\n' '{}' \"$PWD\"\n", trimmed, marker)
            }
        };

        {
            let mut stdin = entry.stdin.lock().await;
            stdin
                .write_all(payload.as_bytes())
                .await
                .map_err(|e| anyhow!("failed to write to terminal stdin: {}", e))?;
            stdin.flush().await?;
        }

        // Smart waiting: return immediately when marker arrives; if output is still actively streaming,
        // extend up to a generous cap (max(wait_ms * 2, wait_ms + 3000), capped at 30s).
        let base_wait = wait_ms.clamp(200, 30_000);
        let max_wait = (base_wait.saturating_mul(2))
            .max(base_wait + 3000)
            .min(30_000);
        let started = Instant::now();
        let mut completed = false;
        let mut collected = pre_buf;

        loop {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let (chunk, last_act, exited) = {
                let mut out = entry.output.lock().await;
                let c = std::mem::take(&mut out.buf);
                (c, out.last_activity, out.exited)
            };
            if !chunk.is_empty() {
                collected.push_str(&chunk);
            }
            if collected.contains(&marker) {
                completed = true;
                break;
            }
            if exited {
                entry.info.status = "closed".to_string();
                break;
            }
            let elapsed_ms = started.elapsed().as_millis() as u64;
            if elapsed_ms >= max_wait {
                break;
            }
            // If we passed base_wait and there has been no new output for 400ms, stop waiting
            if elapsed_ms >= base_wait && last_act.elapsed() >= Duration::from_millis(400) {
                break;
            }
        }

        // Parse marker & updated CWD from collected output
        let mut clean_lines = Vec::new();
        for line in collected.lines() {
            let line_clean = line.trim_end_matches('\r');
            if let Some(idx) = line_clean.find(&marker) {
                let before = line_clean[..idx].trim();
                if !before.is_empty() {
                    clean_lines.push(before.to_string());
                }
                let cwd_part = line_clean[idx + marker.len()..].trim();
                if !cwd_part.is_empty() {
                    entry.info.cwd = crate::config::normalize_display_path(cwd_part);
                }
            } else {
                // Skip PowerShell prompt echo lines if any
                clean_lines.push(line_clean.to_string());
            }
        }

        let output_text = clean_lines.join("\n").trim().to_string();
        Ok((output_text, entry.info.cwd.clone(), completed))
    }

    pub async fn close_session(&self, session_id: &str) -> Result<TerminalSessionInfo> {
        let entry_arc = self
            .sessions
            .write()
            .await
            .remove(session_id)
            .ok_or_else(|| anyhow!("terminal session '{}' not found", session_id))?;

        let mut entry = entry_arc.lock().await;
        kill_process_tree(entry.info.pid);
        {
            let mut child = entry.child.lock().await;
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        entry.info.status = "closed".to_string();
        Ok(entry.info.clone())
    }

    pub async fn kill_all(&self) -> usize {
        let entries: Vec<Arc<Mutex<TerminalEntry>>> = {
            let mut map = self.sessions.write().await;
            map.drain().map(|(_, v)| v).collect()
        };
        let count = entries.len();
        for entry_arc in entries {
            let mut entry = entry_arc.lock().await;
            kill_process_tree(entry.info.pid);
            {
                let mut child = entry.child.lock().await;
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            entry.info.status = "closed".to_string();
        }
        count
    }

    pub async fn get_session_workspace(&self, session_id: &str) -> Option<String> {
        let entry_arc = {
            let map = self.sessions.read().await;
            map.get(session_id).cloned()?
        };
        let entry = entry_arc.lock().await;
        Some(entry.info.workspace.clone())
    }

    #[allow(dead_code)]
    pub async fn active_count(&self) -> usize {
        self.sessions.read().await.len()
    }

    pub async fn list_sessions(&self) -> Vec<TerminalSessionInfo> {
        self.reap_idle(DEFAULT_IDLE_REAP_SECS).await;
        let entries: Vec<Arc<Mutex<TerminalEntry>>> =
            self.sessions.read().await.values().cloned().collect();
        let mut out = Vec::with_capacity(entries.len());
        for entry in entries {
            let guard = entry.lock().await;
            out.push(guard.info.clone());
        }
        out.sort_by_key(|s| s.created_at);
        out
    }

    /// Reap and forcefully terminate terminal sessions idle longer than `idle_secs`.
    pub async fn reap_idle(&self, idle_secs: u64) -> usize {
        let threshold = Duration::from_secs(idle_secs);
        let mut stale_ids = Vec::new();
        {
            let map = self.sessions.read().await;
            for (id, entry_arc) in map.iter() {
                if let Ok(entry) = entry_arc.try_lock() {
                    if entry.last_used_at.elapsed() >= threshold {
                        stale_ids.push(id.clone());
                    }
                }
            }
        }
        let mut reaped = 0usize;
        for id in stale_ids {
            if self.close_session(&id).await.is_ok() {
                reaped += 1;
            }
        }
        if reaped > 0 {
            tracing::info!(reaped = reaped, "Reaped idle persistent terminal sessions");
        }
        reaped
    }
}

fn spawn_reader<R>(mut reader: R, output: Arc<Mutex<SharedOutput>>)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) => {
                    let mut out = output.lock().await;
                    out.exited = true;
                    break;
                }
                Ok(n) => {
                    let text = String::from_utf8_lossy(&chunk[..n]);
                    let mut out = output.lock().await;
                    out.buf.push_str(&text);
                    if out.buf.len() > MAX_TERM_BUFFER_BYTES {
                        let excess = out.buf.len() - MAX_TERM_BUFFER_BYTES;
                        let mut cut = excess;
                        while cut < out.buf.len() && !out.buf.is_char_boundary(cut) {
                            cut += 1;
                        }
                        out.buf.drain(..cut);
                    }
                    out.last_activity = Instant::now();
                }
                Err(_) => {
                    let mut out = output.lock().await;
                    out.exited = true;
                    break;
                }
            }
        }
    });
}

fn resolve_shell(override_shell: Option<&str>) -> (String, Vec<String>, bool) {
    #[cfg(target_os = "windows")]
    {
        match override_shell
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("cmd") | Some("cmd.exe") => ("cmd.exe".to_string(), vec!["/Q".to_string()], false),
            Some("pwsh") => (
                "pwsh".to_string(),
                vec![
                    "-NoProfile".to_string(),
                    "-NoLogo".to_string(),
                    "-Command".to_string(),
                    "-".to_string(),
                ],
                true,
            ),
            _ => (
                "powershell".to_string(),
                vec![
                    "-NoProfile".to_string(),
                    "-NoLogo".to_string(),
                    "-Command".to_string(),
                    "-".to_string(),
                ],
                true,
            ),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        match override_shell
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("bash") | Some("/bin/bash") => ("/bin/bash".to_string(), vec![], false),
            Some("sh") | Some("/bin/sh") => ("/bin/sh".to_string(), vec![], false),
            Some("zsh") | Some("/bin/zsh") => ("/bin/zsh".to_string(), vec![], false),
            Some("fish") | Some("/usr/bin/fish") => ("/usr/bin/fish".to_string(), vec![], false),
            _ => {
                if Path::new("/bin/bash").exists() {
                    ("/bin/bash".to_string(), vec![], false)
                } else {
                    ("/bin/sh".to_string(), vec![], false)
                }
            }
        }
    }
}

/// Builtin shell navigation/env commands allowed inside persistent sessions in addition to `shell_whitelist`.
/// Note: `source` and `.` are intentionally excluded because they execute arbitrary scripts.
/// Dangerous loader/runtime env vars (`LD_PRELOAD`, `PATH`, `NODE_OPTIONS`, etc.) and live shell
/// expression evaluation chars (`(`, `)`, `[`, `]`, `^`, `%`) are also blocked.
pub fn is_term_builtin_command(input: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.contains(['(', ')', '[', ']', '^', '%']) {
        return false;
    }
    let mut parts = trimmed.split_whitespace();
    let first = parts.next().unwrap_or("").to_ascii_lowercase();
    if matches!(first.as_str(), "export" | "set") {
        const BLOCKED_ENV_VARS: &[&str] = &[
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "DYLD_INSERT_LIBRARIES",
            "DYLD_LIBRARY_PATH",
            "PATH",
            "PATHEXT",
            "NODE_OPTIONS",
            "PYTHONSTARTUP",
            "PYTHONPATH",
            "BASH_ENV",
            "ENV",
            "GIT_SSH_COMMAND",
            "GIT_EXEC_PATH",
            "GIT_EXTERNAL_DIFF",
            "COMSPEC",
        ];
        for tok in parts {
            // Reject backslash-escaped variable names (e.g. `export PA\TH=...`)
            if tok.contains('\\') {
                return false;
            }
            let var_name = tok
                .split_once('=')
                .map(|(k, _)| k)
                .unwrap_or(tok)
                .trim_end_matches('+')
                .trim_matches(|c| c == '"' || c == '\'')
                .to_ascii_uppercase();
            if BLOCKED_ENV_VARS.contains(&var_name.as_str()) {
                return false;
            }
        }
    }
    matches!(
        first.as_str(),
        "cd" | "pwd"
            | "pushd"
            | "popd"
            | "export"
            | "unset"
            | "set"
            | "echo"
            | "set-location"
            | "get-location"
            | "write-output"
            | "clear"
            | "cls"
            | "dir"
            | "ls"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn term_builtins_exclude_script_sourcing_commands() {
        assert!(is_term_builtin_command("cd src"));
        assert!(is_term_builtin_command("pwd"));
        assert!(!is_term_builtin_command("source evil.sh"));
        assert!(!is_term_builtin_command(". ./evil.ps1"));
        assert!(!is_term_builtin_command("rm -rf /"));
    }
}
