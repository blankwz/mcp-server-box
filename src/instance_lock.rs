use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveInstanceInfo {
    pub pid: u32,
    pub bind: String,
    pub ui_url: String,
    pub started_at: String,
    pub lock_path: String,
}

#[derive(Debug)]
pub struct InstanceLockGuard {
    path: PathBuf,
    pid: u32,
}

impl Drop for InstanceLockGuard {
    fn drop(&mut self) {
        // Only remove the lock file if it still belongs to our PID
        if let Ok(raw) = std::fs::read_to_string(&self.path) {
            if let Ok(info) = serde_json::from_str::<ActiveInstanceInfo>(&raw) {
                if info.pid == self.pid {
                    let _ = std::fs::remove_file(&self.path);
                }
            }
        }
    }
}

pub fn lock_path_for_config(config_path: &Path) -> PathBuf {
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    dir.join("mcp-server-box.lock")
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    let mut sys = System::new();
    let target = Pid::from_u32(pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[target]), true);
    sys.process(target).is_some()
}

/// Check if another live `mcp-server-box` process holds the lock for this config directory.
/// Automatically removes stale lock files whose PID no longer exists.
pub fn check_active_instance(config_path: &Path) -> Option<ActiveInstanceInfo> {
    let path = lock_path_for_config(config_path);
    let raw = std::fs::read_to_string(&path).ok()?;
    let info: ActiveInstanceInfo = match serde_json::from_str(&raw) {
        Ok(i) => i,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return None;
        }
    };
    if info.pid == std::process::id() {
        return None;
    }
    if is_pid_alive(info.pid) {
        Some(info)
    } else {
        // Stale lock from a crashed process — clean up automatically
        let _ = std::fs::remove_file(&path);
        None
    }
}

/// Acquire a single-instance lock for the given config directory.
/// Returns `Err(ActiveInstanceInfo)` if another live instance is already running.
pub fn acquire_instance_lock(
    config_path: &Path,
    bind: &str,
    ui_url: &str,
) -> Result<InstanceLockGuard, ActiveInstanceInfo> {
    if let Some(active) = check_active_instance(config_path) {
        return Err(active);
    }
    let path = lock_path_for_config(config_path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let pid = std::process::id();
    let info = ActiveInstanceInfo {
        pid,
        bind: bind.to_string(),
        ui_url: ui_url.to_string(),
        started_at: Utc::now().to_rfc3339(),
        lock_path: path.to_string_lossy().to_string(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&info) {
        let _ = std::fs::write(&path, json);
    }
    Ok(InstanceLockGuard { path, pid })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquires_and_releases_lock_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("config.toml");
        let lock_file = lock_path_for_config(&cfg);
        assert!(!lock_file.exists());
        {
            let _guard =
                acquire_instance_lock(&cfg, "127.0.0.1:8787", "http://127.0.0.1:8787/").unwrap();
            assert!(lock_file.exists());
            // Same PID does not conflict with itself
            assert!(check_active_instance(&cfg).is_none());
        }
        assert!(!lock_file.exists());
    }

    #[test]
    fn cleans_stale_lock_with_dead_pid() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("config.toml");
        let lock_file = lock_path_for_config(&cfg);
        let stale = ActiveInstanceInfo {
            pid: 999_999_991,
            bind: "127.0.0.1:8787".to_string(),
            ui_url: "http://127.0.0.1:8787/".to_string(),
            started_at: Utc::now().to_rfc3339(),
            lock_path: lock_file.to_string_lossy().to_string(),
        };
        std::fs::write(&lock_file, serde_json::to_string(&stale).unwrap()).unwrap();
        assert!(check_active_instance(&cfg).is_none());
        assert!(!lock_file.exists());
    }
}
