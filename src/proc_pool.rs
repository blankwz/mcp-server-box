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
    shell_killers: Mutex<HashMap<String, oneshot::Sender<()>>>,
}

impl ProcessPool {
    pub fn new() -> Self {
        Self {
            processes: RwLock::new(HashMap::new()),
            shell_killers: Mutex::new(HashMap::new()),
        }
    }

    pub async fn register_shell_killer(&self) -> (String, oneshot::Receiver<()>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.shell_killers.lock().await.insert(id.clone(), tx);
        (id, rx)
    }

    pub async fn unregister_shell_killer(&self, id: &str) {
        self.shell_killers.lock().await.remove(id);
    }

    pub async fn get_process_workspace(&self, proc_id: &str) -> Option<String> {
        let map = self.processes.read().await;
        map.get(proc_id).map(|e| e.info.workspace.clone())
    }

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

    /// Spawn an executable directly with explicit argv (bypasses shell quoting/PowerShell comma splitting).
    pub async fn start_process_direct(
        self: &Arc<Self>,
        workspace: String,
        cwd: &Path,
        program: &str,
        args: &[String],
    ) -> Result<ManagedProcessInfo> {
        let mut cmd = Command::new(program);
        cmd.args(args);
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
                    kill_process_tree(pid);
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
        let joined = buf.iter().skip(start).cloned().collect::<Vec<_>>().join("\n");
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
        let mut map = self.processes.write().await;
        let entry = map
            .get_mut(id)
            .ok_or_else(|| anyhow!("process '{}' not found", id))?;
        if let Some(tx) = entry.kill_tx.take() {
            kill_process_tree(entry.info.pid);
            let _ = tx.send(());
            entry.info.status = "killed".to_string();
        }
        Ok(entry.info.clone())
    }

    pub async fn kill_all(&self) -> usize {
        let mut count = 0usize;
        {
            let mut map = self.processes.write().await;
            for entry in map.values_mut() {
                if let Some(tx) = entry.kill_tx.take() {
                    kill_process_tree(entry.info.pid);
                    let _ = tx.send(());
                    entry.info.status = "killed".to_string();
                    count += 1;
                }
            }
        }
        {
            let mut killers = self.shell_killers.lock().await;
            for (_, tx) in killers.drain() {
                let _ = tx.send(());
                count += 1;
            }
        }
        count
    }

    pub async fn list_processes(&self) -> Vec<ManagedProcessInfo> {
        let map = self.processes.read().await;
        let mut list: Vec<ManagedProcessInfo> = map.values().map(|e| e.info.clone()).collect();
        list.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        list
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
