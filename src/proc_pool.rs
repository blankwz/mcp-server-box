use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{oneshot, Mutex, RwLock};

const MAX_LOG_LINES: usize = 2000;
const MAX_FINISHED_PROCESSES: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedProcessInfo {
    pub id: String,
    pub workspace: String,
    pub command: String,
    pub pid: Option<u32>,
    pub status: String, // "running" | "exited" | "killed"
    pub exit_code: Option<i32>,
    pub started_at: DateTime<Utc>,
}

struct ManagedProcessEntry {
    info: ManagedProcessInfo,
    logs: Arc<Mutex<VecDeque<String>>>,
    kill_tx: Option<oneshot::Sender<()>>,
}

pub struct ProcessPool {
    processes: RwLock<HashMap<String, ManagedProcessEntry>>,
}

impl ProcessPool {
    pub fn new() -> Self {
        Self {
            processes: RwLock::new(HashMap::new()),
        }
    }

    pub async fn get_process_workspace(&self, proc_id: &str) -> Option<String> {
        let map = self.processes.read().await;
        map.get(proc_id).map(|e| e.info.workspace.clone())
    }

    #[allow(dead_code)]
    pub async fn start_process(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        command_line: &str,
    ) -> Result<ManagedProcessInfo> {
        let cmd = build_shell_command(command_line);
        self.spawn_command(workspace, cwd, command_line.to_string(), cmd)
            .await
    }

    #[allow(dead_code)]
    pub async fn start_process_sandboxed(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        command_line: &str,
        sandbox_ctx: Option<&crate::sandbox::SandboxExecContext<'_>>,
    ) -> Result<ManagedProcessInfo> {
        let cmd = if let Some(ctx) = sandbox_ctx {
            let (program, shell_args) = shell_program_and_args(command_line);
            let (c, _label) = crate::sandbox::build_sandboxed_command(&program, &shell_args, ctx)?;
            #[cfg(unix)]
            let mut c = c;
            #[cfg(unix)]
            c.process_group(0);
            c
        } else {
            build_shell_command(command_line)
        };
        self.spawn_command(workspace, cwd, command_line.to_string(), cmd)
            .await
    }

    /// Spawn an executable directly with explicit argv (bypasses shell quoting/PowerShell comma splitting).
    #[allow(dead_code)]
    pub async fn start_process_direct(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        program: &str,
        args: &[String],
    ) -> Result<ManagedProcessInfo> {
        self.start_process_direct_sandboxed(workspace, cwd, program, args, None)
            .await
    }

    pub async fn start_process_direct_sandboxed(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        program: &str,
        args: &[String],
        sandbox_ctx: Option<&crate::sandbox::SandboxExecContext<'_>>,
    ) -> Result<ManagedProcessInfo> {
        let resolved_program = resolve_program_for_spawn(program);
        let cmd = if let Some(ctx) = sandbox_ctx {
            let prog_str = resolved_program.to_string_lossy().to_string();
            let (c, _label) = crate::sandbox::build_sandboxed_command(&prog_str, args, ctx)?;
            c
        } else {
            let mut c = Command::new(&resolved_program);
            c.args(args);
            c
        };
        #[cfg(unix)]
        let mut cmd = cmd;
        #[cfg(unix)]
        cmd.process_group(0);
        let display = if args.is_empty() {
            program.to_string()
        } else {
            format!("{} {}", program, args.join(" "))
        };
        self.spawn_command(workspace, cwd, display, cmd).await
    }

    async fn spawn_command(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        command_display: String,
        mut cmd: Command,
    ) -> Result<ManagedProcessInfo> {
        cmd.current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .kill_on_drop(true);

        let mut child = cmd.spawn()?;
        let pid = child.id();
        let id = format!("proc_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(256)));
        let (kill_tx, mut kill_rx) = oneshot::channel::<()>();

        let info = ManagedProcessInfo {
            id: id.clone(),
            workspace,
            command: command_display,
            pid,
            status: "running".to_string(),
            exit_code: None,
            started_at: Utc::now(),
        };

        if let Some(stdout) = child.stdout.take() {
            let logs_out = Arc::clone(&logs);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let mut buf = logs_out.lock().await;
                    if buf.len() >= MAX_LOG_LINES {
                        buf.pop_front();
                    }
                    buf.push_back(format!("[stdout] {}", line));
                }
            });
        }

        if let Some(stderr) = child.stderr.take() {
            let logs_err = Arc::clone(&logs);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let mut buf = logs_err.lock().await;
                    if buf.len() >= MAX_LOG_LINES {
                        buf.pop_front();
                    }
                    buf.push_back(format!("[stderr] {}", line));
                }
            });
        }

        {
            let mut map = self.processes.write().await;
            map.insert(
                id.clone(),
                ManagedProcessEntry {
                    info: info.clone(),
                    logs: Arc::clone(&logs),
                    kill_tx: Some(kill_tx),
                },
            );
        }

        let pool = Arc::clone(self);
        let id_clone = id.clone();
        tokio::spawn(async move {
            let (status, exit_code) = tokio::select! {
                _ = &mut kill_rx => {
                    let _ = tokio::task::spawn_blocking(move || kill_process_tree(pid)).await;
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    ("killed".to_string(), None)
                }
                res = child.wait() => {
                    match res {
                        Ok(st) => ("exited".to_string(), st.code()),
                        Err(_) => ("exited".to_string(), None),
                    }
                }
            };
            let mut map = pool.processes.write().await;
            if let Some(entry) = map.get_mut(&id_clone) {
                entry.info.status = status;
                entry.info.exit_code = exit_code;
                entry.kill_tx = None;
            }
            evict_excess_finished_processes(&mut map);
        });

        Ok(info)
    }

    pub async fn get_logs(&self, id: &str, tail: usize) -> Result<(ManagedProcessInfo, String)> {
        let (info, logs_arc) = {
            let map = self.processes.read().await;
            let entry = map
                .get(id)
                .ok_or_else(|| anyhow!("process '{}' not found", id))?;
            (entry.info.clone(), Arc::clone(&entry.logs))
        };
        let buf = logs_arc.lock().await;
        let take_n = tail.clamp(1, MAX_LOG_LINES);
        let start = buf.len().saturating_sub(take_n);
        let joined = buf
            .iter()
            .skip(start)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        Ok((info, joined))
    }

    pub const MAX_WAIT_SECS: u64 = 120;

    /// Long-poll wait up to `wait_secs` (0..=120) until the process exits or timeout elapses, then return logs.
    pub async fn wait_for_logs(
        &self,
        id: &str,
        tail: usize,
        wait_secs: u64,
    ) -> Result<(ManagedProcessInfo, String)> {
        let cap = wait_secs.min(Self::MAX_WAIT_SECS);
        if cap > 0 {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(cap);
            loop {
                let running = {
                    let map = self.processes.read().await;
                    let entry = map
                        .get(id)
                        .ok_or_else(|| anyhow!("process '{}' not found", id))?;
                    entry.info.status == "running"
                };
                if !running || std::time::Instant::now() >= deadline {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
        self.get_logs(id, tail).await
    }

    pub async fn stop_process(&self, id: &str) -> Result<ManagedProcessInfo> {
        let (info, to_kill) = {
            let mut map = self.processes.write().await;
            let entry = map
                .get_mut(id)
                .ok_or_else(|| anyhow!("process '{}' not found", id))?;
            let kill_item = entry.kill_tx.take().map(|tx| {
                entry.info.status = "killed".to_string();
                (entry.info.pid, tx)
            });
            let info = entry.info.clone();
            evict_excess_finished_processes(&mut map);
            (info, kill_item)
        };
        if let Some((pid, tx)) = to_kill {
            let _ = tokio::task::spawn_blocking(move || kill_process_tree(pid)).await;
            let _ = tx.send(());
        }
        Ok(info)
    }

    pub async fn kill_all(&self) -> usize {
        let mut to_kill = Vec::new();
        {
            let mut map = self.processes.write().await;
            for entry in map.values_mut() {
                if let Some(tx) = entry.kill_tx.take() {
                    entry.info.status = "killed".to_string();
                    to_kill.push((entry.info.pid, tx));
                }
            }
            evict_excess_finished_processes(&mut map);
        }
        let count = to_kill.len();
        if !to_kill.is_empty() {
            let pids: Vec<Option<u32>> = to_kill.iter().map(|(pid, _)| *pid).collect();
            let _ = tokio::task::spawn_blocking(move || {
                for pid in pids {
                    kill_process_tree(pid);
                }
            })
            .await;
            for (_, tx) in to_kill {
                let _ = tx.send(());
            }
        }
        count
    }

    pub async fn list_processes(&self) -> Vec<ManagedProcessInfo> {
        let map = self.processes.read().await;
        let mut list: Vec<ManagedProcessInfo> = map.values().map(|e| e.info.clone()).collect();
        list.sort_by_key(|p| std::cmp::Reverse(p.started_at));
        list
    }
}

/// Evict oldest exited/killed processes once finished count exceeds `MAX_FINISHED_PROCESSES`
/// so 2,000-line log buffers never accumulate unboundedly over long server uptimes.
fn evict_excess_finished_processes(map: &mut HashMap<String, ManagedProcessEntry>) {
    let mut finished: Vec<(String, DateTime<Utc>)> = map
        .iter()
        .filter(|(_, e)| e.info.status != "running")
        .map(|(k, e)| (k.clone(), e.info.started_at))
        .collect();
    if finished.len() <= MAX_FINISHED_PROCESSES {
        return;
    }
    finished.sort_by_key(|(_, started)| *started);
    let remove_count = finished.len() - MAX_FINISHED_PROCESSES;
    for (key, _) in finished.into_iter().take(remove_count) {
        map.remove(&key);
    }
}

#[allow(dead_code)]
pub fn shell_program_and_args(command_line: &str) -> (String, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        let wrapped = format!(
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {}",
            command_line
        );
        (
            "powershell".to_string(),
            vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-Command".to_string(),
                wrapped,
            ],
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            "sh".to_string(),
            vec!["-c".to_string(), command_line.to_string()],
        )
    }
}

/// Build a shell Command isolated in its own process group (on Unix) so tree termination works cleanly.
pub fn build_shell_command(command_line: &str) -> Command {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("powershell");
        let wrapped = format!(
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {}",
            command_line
        );
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &wrapped]);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command_line]);
        #[cfg(unix)]
        cmd.process_group(0);
        cmd
    }
}

/// Terminate the entire process group/tree to prevent orphaned child processes.
pub fn kill_process_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(unix)]
    {
        // Because `process_group(0)` was set on spawn, pgid == pid.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Split a command string into `(program, args)` for direct OS process spawning without invoking
/// a shell (`powershell -Command` or `sh -c`). Supports single and double quotes plus backslash
/// escaping inside double quotes, rejects unmatched quotes, and NEVER evaluates subexpressions,
/// pipes, redirection, or variable expansion.
pub fn split_command_argv(command_line: &str) -> Result<(String, Vec<String>)> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = command_line.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                current.push(c);
            }
            continue;
        }
        if in_double {
            if c == '"' {
                in_double = false;
            } else if c == '\\' {
                if let Some(&next) = chars.peek() {
                    if next == '"' || next == '\\' {
                        current.push(chars.next().unwrap_or(next));
                    } else {
                        current.push(c);
                    }
                } else {
                    current.push(c);
                }
            } else {
                current.push(c);
            }
            continue;
        }
        match c {
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            ch if ch.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            _ => {
                current.push(c);
                has_token = true;
            }
        }
    }

    if in_single || in_double {
        anyhow::bail!("INVALID_COMMAND: unmatched quote in command line");
    }
    if has_token {
        tokens.push(current);
    }
    let mut iter = tokens.into_iter();
    let program = iter
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("EMPTY_COMMAND: command cannot be empty"))?;
    let args: Vec<String> = iter.collect();
    Ok((program, args))
}

/// Resolve a bare executable name on Windows using PATH + PATHEXT (e.g. `npm` -> `npm.cmd`, `npx` -> `npx.cmd`)
/// so `Command::new(...)` in direct-argv mode does not fail with `program not found`.
pub fn resolve_program_for_spawn(program: &str) -> std::ffi::OsString {
    #[cfg(target_os = "windows")]
    {
        if let Some(found) = resolve_program_in_path_windows(
            program,
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("PATHEXT").as_deref(),
        ) {
            return found;
        }
    }
    std::ffi::OsString::from(program)
}

#[cfg(any(target_os = "windows", test))]
fn resolve_program_in_path_windows(
    program: &str,
    path_env: Option<&std::ffi::OsStr>,
    pathext_env: Option<&std::ffi::OsStr>,
) -> Option<std::ffi::OsString> {
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Skip if already contains path separator or an explicit extension
    if trimmed.contains('\\') || trimmed.contains('/') || Path::new(trimmed).extension().is_some() {
        return None;
    }
    let path_env = path_env?;
    let exts: Vec<String> = pathext_env
        .and_then(|s| s.to_str())
        .map(|s| {
            s.split(';')
                .map(|e| e.trim().to_string())
                .filter(|e| !e.is_empty())
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                ".EXE".to_string(),
                ".CMD".to_string(),
                ".BAT".to_string(),
                ".COM".to_string(),
            ]
        });

    for dir in std::env::split_paths(path_env) {
        for ext in &exts {
            let clean_ext = ext.to_ascii_lowercase();
            let suffix = if clean_ext.starts_with('.') {
                clean_ext
            } else {
                format!(".{}", clean_ext)
            };
            let candidate = dir.join(format!("{}{}", trimmed, suffix));
            if candidate.is_file() {
                return Some(candidate.into_os_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_program_in_path_windows_finds_cmd_shim() {
        let dir = tempfile::tempdir().unwrap();
        let npm_cmd = dir.path().join("npm.cmd");
        std::fs::write(&npm_cmd, "@echo off\r\n").unwrap();

        let path_val = std::env::join_paths([dir.path()]).unwrap();
        let pathext = std::ffi::OsString::from(".EXE;.CMD;.BAT");
        let resolved =
            resolve_program_in_path_windows("npm", Some(&path_val), Some(&pathext)).unwrap();
        assert_eq!(std::path::PathBuf::from(&resolved), npm_cmd);

        // Already has extension -> skip resolution
        assert!(
            resolve_program_in_path_windows("npm.cmd", Some(&path_val), Some(&pathext)).is_none()
        );
        // Path with separator -> skip resolution
        assert!(
            resolve_program_in_path_windows("C:\\tools\\npm", Some(&path_val), Some(&pathext))
                .is_none()
        );
    }

    #[test]
    fn test_split_command_argv_parses_quotes_and_rejects_unmatched() {
        let (prog, args) =
            split_command_argv(r#"git commit -m "fix: handle \"quotes\"" 'single arg'"#).unwrap();
        assert_eq!(prog, "git");
        assert_eq!(
            args,
            vec!["commit", "-m", r#"fix: handle "quotes""#, "single arg"]
        );

        assert!(split_command_argv("git status 'unterminated").is_err());
        assert!(split_command_argv("   ").is_err());
    }
}
