use crate::config::TunnelConfig;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelHandshake {
    pub ready: bool,
    pub pid: u32,
    pub host: String,
    pub port: u16,
    pub url: String,
    pub api_base: String,
    pub embed_url: String,
    pub token: String,
    #[serde(default)]
    pub data_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TunnelBinaryCandidate {
    pub path: String,
    pub file_name: String,
    pub version: Option<String>,
    pub compatible: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TunnelStatusSnapshot {
    pub mode: String,
    pub external_public_url: String,
    pub running: bool,
    pub configured_bin_path: String,
    pub resolved_bin_path: Option<String>,
    pub candidates: Vec<TunnelBinaryCandidate>,
    pub data_dir: String,
    pub allow_origin: String,
    pub auto_start: bool,
    pub local_port: u16,
    pub pid: Option<u32>,
    pub embed_url: Option<String>,
    pub sidecar_url: Option<String>,
    pub public_url: Option<String>,
    pub tunnel_state: Option<String>,
    pub raw_status: Option<Value>,
    pub last_error: Option<String>,
    pub configured_protocol: String,
    pub effective_protocol: String,
    pub fallback_to_http2: bool,
    pub restart_attempts: u32,
}

struct TunnelRuntime {
    child: Option<Child>,
    handshake: Option<TunnelHandshake>,
    cached_public_url: Option<String>,
    cached_tunnel_state: Option<String>,
    last_error: Option<String>,
    effective_protocol: String,
    fallback_to_http2: bool,
    restart_attempts: u32,
    #[cfg(test)]
    test_proxy_override: Option<(u16, String)>,
}

pub fn normalize_tunnel_protocol(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "quic" => "quic",
        "http2" => "http2",
        _ => "auto",
    }
}

/// Detect common cloudflared QUIC failure signatures (e.g. TUN/Fake-IP or UDP 7844 blocking).
#[allow(dead_code)]
pub fn is_quic_failure_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("failed to dial to edge with quic")
        || lower.contains("no recent network activity")
        || (lower.contains("quic") && lower.contains("context deadline exceeded"))
        || (lower.contains("quic") && lower.contains("timeout"))
}

/// Exponential backoff sequence (3s -> 6s -> 15s -> 30s -> 60s) for tunnel self-healing.
pub fn backoff_delay_secs(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 3,
        2 => 6,
        3 => 15,
        4 => 30,
        _ => 60,
    }
}

pub struct TunnelSidecarManager {
    runtime: Mutex<TunnelRuntime>,
    http: reqwest::Client,
    proxy_http: reqwest::Client,
}

impl TunnelSidecarManager {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let proxy_http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .no_proxy()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            runtime: Mutex::new(TunnelRuntime {
                child: None,
                handshake: None,
                cached_public_url: None,
                cached_tunnel_state: None,
                last_error: None,
                effective_protocol: "auto".to_string(),
                fallback_to_http2: false,
                restart_attempts: 0,
                #[cfg(test)]
                test_proxy_override: None,
            }),
            http,
            proxy_http,
        }
    }

    /// Return active sidecar `(port, token)` when the managed child process is alive.
    pub async fn active_proxy_target(&self) -> Option<(u16, String)> {
        let mut rt = self.runtime.lock().await;
        #[cfg(test)]
        if let Some(ref pair) = rt.test_proxy_override {
            return Some(pair.clone());
        }
        {
            let child = rt.child.as_mut()?;
            match child.try_wait() {
                Ok(None) => {}
                _ => {
                    rt.child = None;
                    rt.handshake = None;
                    return None;
                }
            }
        }
        rt.handshake.as_ref().map(|h| (h.port, h.token.clone()))
    }

    /// Resolve effective data directory for tunnel-gui (defaults to `<config_dir>/tunnel-data`).
    pub fn resolve_data_dir(cfg: &TunnelConfig, config_dir: &Path) -> PathBuf {
        let trimmed = cfg.data_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_absolute() {
                return p;
            }
            return config_dir.join(p);
        }
        config_dir.join("tunnel-data")
    }

    /// Non-blocking snapshot of cached runtime status for Win32 tray menu rendering.
    pub fn try_cached_tray_info(&self) -> (bool, Option<String>, Option<String>) {
        if let Ok(rt) = self.runtime.try_lock() {
            let running = rt.child.is_some() && rt.handshake.is_some();
            return (
                running,
                rt.cached_public_url.clone(),
                rt.cached_tunnel_state.clone(),
            );
        }
        (false, None, None)
    }

    /// Discover all candidate tunnel-gui executables (supports versioned names like
    /// `Tunnel-GUI-v1.2.0-Windows-amd64.exe`), marking versions < 1.2.0 as incompatible.
    pub fn discover_binaries(configured: &str, config_dir: &Path) -> Vec<TunnelBinaryCandidate> {
        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                search_dirs.push(dir.to_path_buf());
                search_dirs.push(dir.join("bin"));
            }
        }
        search_dirs.push(config_dir.to_path_buf());
        search_dirs.push(config_dir.join("bin"));
        if let Ok(cwd) = std::env::current_dir() {
            search_dirs.push(cwd.clone());
            search_dirs.push(cwd.join("bin"));
        }
        if let Ok(path_env) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_env) {
                search_dirs.push(dir);
            }
        }

        type RankedTunnelCandidate = (Option<(u32, u32, u32)>, TunnelBinaryCandidate);
        let mut seen = std::collections::HashSet::<String>::new();
        let mut found: Vec<RankedTunnelCandidate> = Vec::new();

        let mut push_path = |p: PathBuf| {
            if !p.is_file() {
                return;
            }
            let norm = dunce::canonicalize(&p).unwrap_or(p);
            let key = norm.to_string_lossy().to_lowercase();
            if !seen.insert(key) {
                return;
            }
            let file_name = norm
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let ver = extract_semver_from_filename(&file_name);
            let (compatible, reason) = match ver {
                Some((maj, min, _)) if (maj, min) < (1, 2) => (
                    false,
                    Some("需 >= v1.2.0 才支持 Sidecar 边车模式".to_string()),
                ),
                _ => (true, None),
            };
            let version_str = ver.map(|(a, b, c)| format!("v{}.{}.{}", a, b, c));
            found.push((
                ver,
                TunnelBinaryCandidate {
                    path: norm.to_string_lossy().to_string(),
                    file_name,
                    version: version_str,
                    compatible,
                    reason,
                },
            ));
        };

        let trimmed = configured.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                push_path(p);
            } else if !p.is_absolute() {
                push_path(config_dir.join(&p));
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        push_path(dir.join(&p));
                    }
                }
            }
        }

        for dir in search_dirs {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let fname = match p.file_name().and_then(|s| s.to_str()) {
                        Some(s) => s,
                        None => continue,
                    };
                    if is_tunnel_gui_filename(fname) {
                        push_path(p);
                    }
                }
            }
        }

        // Sort: compatible first, then highest SemVer descending, then filename
        found.sort_by(|(va, ca), (vb, cb)| {
            cb.compatible
                .cmp(&ca.compatible)
                .then_with(|| vb.cmp(va))
                .then_with(|| ca.file_name.cmp(&cb.file_name))
        });

        found.into_iter().map(|(_, c)| c).collect()
    }

    /// Resolve tunnel-gui executable path: configured path first (must be compatible >= v1.2.0),
    /// then newest compatible auto-discovered binary.
    pub fn resolve_bin_path(configured: &str, config_dir: &Path) -> Option<PathBuf> {
        let candidates = Self::discover_binaries(configured, config_dir);
        let trimmed = configured.trim();
        if !trimmed.is_empty() {
            let want = PathBuf::from(trimmed);
            let want_canon = dunce::canonicalize(&want).unwrap_or(want);
            let want_key = want_canon.to_string_lossy().to_lowercase();
            if let Some(matched) = candidates
                .iter()
                .find(|c| c.path.to_lowercase() == want_key)
            {
                if matched.compatible {
                    return Some(PathBuf::from(&matched.path));
                }
                return None;
            }
        }
        candidates
            .into_iter()
            .find(|c| c.compatible)
            .map(|c| PathBuf::from(c.path))
    }

    /// Extract local TCP port from `bind` string (e.g. `127.0.0.1:8787` -> `8787`).
    pub fn parse_bind_port(bind: &str) -> u16 {
        bind.rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .unwrap_or(8787)
    }

    /// Start the tunnel-gui sidecar process (idempotent if already running).
    pub async fn start(
        &self,
        cfg: &TunnelConfig,
        config_dir: &Path,
        local_port: u16,
    ) -> Result<TunnelStatusSnapshot> {
        {
            let mut rt = self.runtime.lock().await;
            if let Some(child) = rt.child.as_mut() {
                match child.try_wait() {
                    Ok(None) if rt.handshake.is_some() => {
                        drop(rt);
                        return Ok(self.status(cfg, config_dir, local_port).await);
                    }
                    _ => {
                        rt.child = None;
                        rt.handshake = None;
                    }
                }
            }
        }

        let bin_path = Self::resolve_bin_path(&cfg.bin_path, config_dir).ok_or_else(|| {
            anyhow!(
                "未找到兼容的 tunnel-gui（需 >= v1.2.0）可执行文件。请在设置中填写或选择 Tunnel-GUI-v1.2.0+ 程序路径，或将其放到程序同目录 / bin 目录中。"
            )
        })?;

        let data_dir = Self::resolve_data_dir(cfg, config_dir);
        std::fs::create_dir_all(&data_dir)
            .with_context(|| format!("failed to create tunnel data dir: {}", data_dir.display()))?;

        let allow_origin = if cfg.allow_origin.trim().is_empty() {
            "*".to_string()
        } else {
            cfg.allow_origin.trim().to_string()
        };
        let parent_pid = std::process::id().to_string();

        let configured_proto = normalize_tunnel_protocol(&cfg.protocol);
        let fallback_active = {
            let rt = self.runtime.lock().await;
            configured_proto == "auto" && rt.fallback_to_http2
        };
        let effective_proto = if configured_proto == "http2" || fallback_active {
            "http2"
        } else if configured_proto == "quic" {
            "quic"
        } else {
            "auto"
        };

        let mut cmd = Command::new(&bin_path);
        cmd.args([
            "serve",
            "--port",
            "0",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--allow-origin",
            &allow_origin,
            "--parent-pid",
            &parent_pid,
        ])
        .env("CLOUDFLARED_TRANSPORT_PROTOCOL", effective_proto)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("启动 tunnel-gui 失败 ({}): {}", bin_path.display(), e);
                self.runtime.lock().await.last_error = Some(msg.clone());
                bail!(msg);
            }
        };

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("tunnel-gui stdout pipe unavailable"))?;
        let stderr = child.stderr.take();

        if let Some(err_stream) = stderr {
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    tracing::debug!(target: "tunnel_gui_stderr", "{}", line);
                }
            });
        }

        let mut reader = BufReader::new(stdout).lines();
        let handshake_res = tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(line) = reader.next_line().await? {
                if let Some(hs) = parse_handshake_line(&line) {
                    return Ok::<TunnelHandshake, anyhow::Error>(hs);
                }
                tracing::debug!(target: "tunnel_gui_stdout", "pre-ready: {}", line);
            }
            bail!("tunnel-gui 在输出就绪 JSON 握手信息前已提前退出")
        })
        .await;

        let handshake = match handshake_res {
            Ok(Ok(hs)) => hs,
            Ok(Err(e)) => {
                let _ = child.kill().await;
                let msg = format!("tunnel-gui 握手失败: {}", e);
                self.runtime.lock().await.last_error = Some(msg.clone());
                bail!(msg);
            }
            Err(_) => {
                let _ = child.kill().await;
                let msg = "等待 tunnel-gui 就绪握手超时（15 秒）".to_string();
                self.runtime.lock().await.last_error = Some(msg.clone());
                bail!(msg);
            }
        };

        // Drain remaining stdout so the child never blocks on a full pipe buffer
        tokio::spawn(async move {
            while let Ok(Some(line)) = reader.next_line().await {
                tracing::debug!(target: "tunnel_gui_stdout", "{}", line);
            }
        });

        tracing::info!(
            pid = handshake.pid,
            port = handshake.port,
            url = %handshake.url,
            "tunnel-gui sidecar started and ready"
        );

        // Best-effort auto-prefill default local port into nodes[0].port on first init
        if let Err(e) = sync_default_local_port(
            &self.http,
            &handshake.api_base,
            &handshake.token,
            local_port,
        )
        .await
        {
            tracing::warn!(
                error = %e,
                local_port = local_port,
                "Failed to auto-prefill tunnel-gui nodes[0].port (non-fatal)"
            );
        }

        // When auto_start is enabled, also trigger POST /api/v1/tunnels/start so existing
        // configured tunnels come online automatically without manual clicks.
        if cfg.auto_start {
            let start_url = format!("{}/tunnels/start", handshake.api_base.trim_end_matches('/'));
            match self
                .http
                .post(&start_url)
                .bearer_auth(&handshake.token)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    tracing::info!("Auto-started configured tunnels via tunnel-gui sidecar");
                }
                Ok(resp) => {
                    tracing::debug!(
                        status = %resp.status(),
                        "POST /api/v1/tunnels/start returned non-2xx (may have no configured tunnel yet)"
                    );
                }
                Err(e) => {
                    tracing::warn!(error = %e, "Auto-start tunnels request failed (non-fatal)");
                }
            }
        }

        {
            let mut rt = self.runtime.lock().await;
            rt.child = Some(child);
            rt.handshake = Some(handshake);
            rt.last_error = None;
            rt.effective_protocol = effective_proto.to_string();
        }

        Ok(self.status(cfg, config_dir, local_port).await)
    }

    /// Lightweight background poll to keep cached public_url & tunnel_state fresh for header/home/tray.
    pub async fn refresh_live_cache(&self) {
        let hs = {
            let mut rt = self.runtime.lock().await;
            if let Some(child) = rt.child.as_mut() {
                match child.try_wait() {
                    Ok(None) => rt.handshake.clone(),
                    _ => {
                        rt.child = None;
                        rt.handshake = None;
                        rt.cached_public_url = None;
                        rt.cached_tunnel_state = None;
                        None
                    }
                }
            } else {
                None
            }
        };
        let Some(info) = hs else {
            return;
        };
        let status_url = format!("{}/status", info.api_base.trim_end_matches('/'));
        if let Ok(resp) = self
            .http
            .get(&status_url)
            .bearer_auth(&info.token)
            .timeout(Duration::from_secs(3))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    let public_url = val
                        .get("publicUrl")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    let tunnel_state = val.get("state").and_then(|v| v.as_str()).map(String::from);
                    let mut rt = self.runtime.lock().await;
                    rt.cached_public_url = public_url;
                    rt.cached_tunnel_state = tunnel_state;
                }
            }
        }
    }

    /// Query current sidecar process & live tunnel status from `/api/v1/status`.
    pub async fn status(
        &self,
        cfg: &TunnelConfig,
        config_dir: &Path,
        local_port: u16,
    ) -> TunnelStatusSnapshot {
        let candidates = Self::discover_binaries(&cfg.bin_path, config_dir);
        let resolved_bin = Self::resolve_bin_path(&cfg.bin_path, config_dir)
            .map(|p| p.to_string_lossy().to_string());
        let data_dir = Self::resolve_data_dir(cfg, config_dir)
            .to_string_lossy()
            .to_string();
        let allow_origin = if cfg.allow_origin.trim().is_empty() {
            "*".to_string()
        } else {
            cfg.allow_origin.trim().to_string()
        };

        let mode = crate::config::normalize_tunnel_mode(&cfg.mode).to_string();
        let external_public_url = cfg
            .external_public_url
            .trim()
            .trim_end_matches('/')
            .to_string();

        if mode == "local_only" {
            return TunnelStatusSnapshot {
                mode,
                external_public_url,
                running: false,
                configured_bin_path: cfg.bin_path.clone(),
                resolved_bin_path: resolved_bin,
                candidates,
                data_dir,
                allow_origin,
                auto_start: cfg.auto_start,
                local_port,
                pid: None,
                embed_url: None,
                sidecar_url: None,
                public_url: None,
                tunnel_state: Some("local_only".to_string()),
                raw_status: None,
                last_error: None,
                configured_protocol: normalize_tunnel_protocol(&cfg.protocol).to_string(),
                effective_protocol: "local_only".to_string(),
                fallback_to_http2: false,
                restart_attempts: 0,
            };
        }

        if mode == "external" {
            let ext_opt = if external_public_url.starts_with("http://")
                || external_public_url.starts_with("https://")
            {
                Some(external_public_url.clone())
            } else {
                None
            };
            return TunnelStatusSnapshot {
                mode,
                external_public_url,
                running: ext_opt.is_some(),
                configured_bin_path: cfg.bin_path.clone(),
                resolved_bin_path: resolved_bin,
                candidates,
                data_dir,
                allow_origin,
                auto_start: cfg.auto_start,
                local_port,
                pid: None,
                embed_url: None,
                sidecar_url: None,
                public_url: ext_opt.clone(),
                tunnel_state: Some(if ext_opt.is_some() {
                    "external".to_string()
                } else {
                    "external_unconfigured".to_string()
                }),
                raw_status: None,
                last_error: None,
                configured_protocol: normalize_tunnel_protocol(&cfg.protocol).to_string(),
                effective_protocol: "external".to_string(),
                fallback_to_http2: false,
                restart_attempts: 0,
            };
        }

        let (running, hs, last_error, effective_protocol, fallback_to_http2, restart_attempts) = {
            let mut rt = self.runtime.lock().await;
            let mut alive = false;
            if let Some(child) = rt.child.as_mut() {
                match child.try_wait() {
                    Ok(None) => alive = true,
                    Ok(Some(status)) => {
                        rt.child = None;
                        rt.handshake = None;
                        if !status.success() {
                            rt.restart_attempts = rt.restart_attempts.saturating_add(1);
                            rt.last_error = Some(format!("tunnel-gui 进程已退出 ({})", status));
                        }
                    }
                    Err(_) => {
                        rt.child = None;
                        rt.handshake = None;
                    }
                }
            }
            (
                alive,
                rt.handshake.clone(),
                rt.last_error.clone(),
                rt.effective_protocol.clone(),
                rt.fallback_to_http2,
                rt.restart_attempts,
            )
        };

        let mut public_url: Option<String> = None;
        let mut tunnel_state: Option<String> = None;
        let mut raw_status: Option<Value> = None;

        if running {
            if let Some(ref info) = hs {
                let status_url = format!("{}/status", info.api_base.trim_end_matches('/'));
                if let Ok(resp) = self
                    .http
                    .get(&status_url)
                    .bearer_auth(&info.token)
                    .timeout(Duration::from_secs(3))
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(val) = resp.json::<Value>().await {
                            public_url = val
                                .get("publicUrl")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from);
                            tunnel_state =
                                val.get("state").and_then(|v| v.as_str()).map(String::from);
                            raw_status = Some(val);
                        }
                    }
                }
            }
        }

        if running {
            let mut rt = self.runtime.lock().await;
            rt.cached_public_url = public_url.clone();
            rt.cached_tunnel_state = tunnel_state.clone();
        }

        TunnelStatusSnapshot {
            mode,
            external_public_url,
            running,
            configured_bin_path: cfg.bin_path.clone(),
            resolved_bin_path: resolved_bin,
            candidates,
            data_dir,
            allow_origin,
            auto_start: cfg.auto_start,
            local_port,
            pid: if running {
                hs.as_ref().map(|h| h.pid)
            } else {
                None
            },
            embed_url: if running {
                hs.as_ref()
                    .map(|h| build_proxied_embed_url(&h.embed_url, &h.token))
            } else {
                None
            },
            sidecar_url: if running {
                hs.as_ref().map(|h| h.url.clone())
            } else {
                None
            },
            public_url,
            tunnel_state,
            raw_status,
            last_error,
            configured_protocol: normalize_tunnel_protocol(&cfg.protocol).to_string(),
            effective_protocol,
            fallback_to_http2,
            restart_attempts,
        }
    }

    /// Gracefully shut down the tunnel-gui sidecar via `POST /api/v1/shutdown`, then clean up child.
    pub async fn shutdown(&self) {
        let (child_opt, hs_opt) = {
            let mut rt = self.runtime.lock().await;
            rt.cached_public_url = None;
            rt.cached_tunnel_state = None;
            (rt.child.take(), rt.handshake.take())
        };

        let sidecar_port = hs_opt.as_ref().map(|h| h.port);

        if let Some(hs) = hs_opt {
            let url = format!("{}/shutdown", hs.api_base.trim_end_matches('/'));
            let _ = self
                .http
                .post(&url)
                .bearer_auth(&hs.token)
                .timeout(Duration::from_secs(2))
                .send()
                .await;
        }

        if let Some(mut child) = child_opt {
            let waited = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            if waited.is_err() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            if let Some(port) = sidecar_port {
                match verify_port_released_after_stop(port, Duration::from_millis(800)) {
                    PortReleaseStatus::Released => {
                        tracing::info!(port, "tunnel-gui sidecar stopped and port released");
                    }
                    PortReleaseStatus::StillInUse => {
                        tracing::warn!(
                            port,
                            "tunnel-gui owned process exited, but port is still held by an unrelated listener; continuing shutdown without blocking"
                        );
                    }
                }
            } else {
                tracing::info!("tunnel-gui sidecar stopped");
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortReleaseStatus {
    Released,
    StillInUse,
}

/// Non-blocking port-release verification after stopping an owned process.
/// Returns `Released` as soon as `127.0.0.1:<port>` can be bound again, or `StillInUse`
/// after `timeout` so an unrelated listener never hangs shutdown.
pub fn verify_port_released_after_stop(port: u16, timeout: Duration) -> PortReleaseStatus {
    if port == 0 {
        return PortReleaseStatus::Released;
    }
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return PortReleaseStatus::Released;
        }
        if std::time::Instant::now() >= deadline {
            return PortReleaseStatus::StillInUse;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Match executable filenames such as `tunnel-gui.exe`, `Tunnel-GUI-v1.2.0-Windows-amd64.exe`,
/// `tunnel-gui-1.3.0-darwin-arm64`, etc.
pub fn is_tunnel_gui_filename(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if cfg!(target_os = "windows") && !lower.ends_with(".exe") {
        return false;
    }
    if lower.ends_with(".zip")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".dmg")
        || lower.ends_with(".msi")
        || lower.ends_with(".sha256")
    {
        return false;
    }
    lower == "tunnel-gui"
        || lower == "tunnel-gui.exe"
        || lower.starts_with("tunnel-gui-")
        || lower.starts_with("tunnel-gui_")
}

/// Extract `(major, minor, patch)` from filenames like `Tunnel-GUI-v1.2.0-Windows-amd64.exe`.
pub fn extract_semver_from_filename(file_name: &str) -> Option<(u32, u32, u32)> {
    let re = regex::Regex::new(r"(?i)(?:^|[-_v])(\d+)\.(\d+)(?:\.(\d+))?(?:[-_.]|$)").ok()?;
    let caps = re.captures(file_name)?;
    let maj = caps.get(1)?.as_str().parse::<u32>().ok()?;
    let min = caps.get(2)?.as_str().parse::<u32>().ok()?;
    let pat = caps
        .get(3)
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0);
    Some((maj, min, pat))
}

/// Parse a single stdout line into `TunnelHandshake` if it is a valid ready JSON object.
pub fn parse_handshake_line(line: &str) -> Option<TunnelHandshake> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return None;
    }
    let hs: TunnelHandshake = serde_json::from_str(trimmed).ok()?;
    if hs.ready && !hs.api_base.is_empty() && !hs.token.is_empty() {
        Some(hs)
    } else {
        None
    }
}

/// Mutate a tunnel-gui config JSON object so `nodes[0].port` matches `local_port`.
/// Returns `true` if the JSON was modified and needs `PUT /api/v1/config`.
pub fn patch_default_node_port(cfg: &mut Value, local_port: u16) -> bool {
    let Some(obj) = cfg.as_object_mut() else {
        return false;
    };
    let nodes = obj.entry("nodes").or_insert_with(|| Value::Array(vec![]));
    let Some(arr) = nodes.as_array_mut() else {
        return false;
    };

    if arr.is_empty() {
        arr.push(json!({
            "name": "mcp-server-box",
            "host": "127.0.0.1",
            "port": local_port,
        }));
        return true;
    }

    if let Some(first) = arr[0].as_object_mut() {
        let current_port = first.get("port").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        });
        if current_port == Some(local_port as u64) {
            return false;
        }
        first.insert("port".to_string(), json!(local_port));
        let host_missing = first
            .get("host")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().is_empty())
            .unwrap_or(true);
        if host_missing {
            first.insert("host".to_string(), json!("127.0.0.1"));
        }
        return true;
    }

    false
}

/// Fetch `/api/v1/config` and update `nodes[0].port` via `PUT /api/v1/config` when needed.
pub async fn sync_default_local_port(
    http: &reqwest::Client,
    api_base: &str,
    token: &str,
    local_port: u16,
) -> Result<bool> {
    let url = format!("{}/config", api_base.trim_end_matches('/'));
    let resp = http
        .get(&url)
        .bearer_auth(token)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .context("GET /api/v1/config failed")?;
    if !resp.status().is_success() {
        bail!("GET /api/v1/config returned HTTP {}", resp.status());
    }
    let mut cfg: Value = resp.json().await.context("invalid /api/v1/config JSON")?;
    if !patch_default_node_port(&mut cfg, local_port) {
        return Ok(false);
    }
    let put_resp = http
        .put(&url)
        .bearer_auth(token)
        .json(&cfg)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .context("PUT /api/v1/config failed")?;
    if !put_resp.status().is_success() {
        bail!("PUT /api/v1/config returned HTTP {}", put_resp.status());
    }
    tracing::info!(
        local_port = local_port,
        "Pre-filled tunnel-gui nodes[0].port"
    );
    Ok(true)
}

/// Pure helper: decide whether watchdog should trigger auto-restart based on
/// consecutive probe failures (requires >= 2 consecutive failures to avoid flapping).
pub fn should_trigger_watchdog_restart(consecutive_failures: u32, running: bool) -> bool {
    !running || consecutive_failures >= 2
}

/// Spawn background tunnel self-healing watchdog (checks every 60s when `tunnel.auto_start` is true).
/// - If the managed tunnel process exited or its public `/healthz` fails twice in a row,
///   sends an IM offline alert (once per outage), restarts the tunnel, and sends an IM recovery alert.
pub fn spawn_tunnel_watchdog(state: std::sync::Arc<crate::state::AppState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        // Skip immediate startup tick while tunnel is still booting
        ticker.tick().await;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_default();
        let mut consecutive_failures: u32 = 0;
        let mut outage_notified = false;

        loop {
            ticker.tick().await;
            let tunnel_cfg = {
                let cfg = state.config.read().await;
                cfg.tunnel.clone()
            };
            if !tunnel_cfg.auto_start {
                consecutive_failures = 0;
                outage_notified = false;
                continue;
            }
            let config_dir = state
                .config_path
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."));
            let local_port = TunnelSidecarManager::parse_bind_port(&state.active_bind);
            if TunnelSidecarManager::resolve_bin_path(&tunnel_cfg.bin_path, config_dir).is_none() {
                continue;
            }

            let st = state
                .tunnel
                .status(&tunnel_cfg, config_dir, local_port)
                .await;

            let mut public_ok = true;
            if st.running {
                let public_base = crate::transfer::resolve_transfer_base_url(&state).await;
                if !public_base.is_empty()
                    && !public_base.contains("127.0.0.1")
                    && !public_base.contains("localhost")
                    && (public_base.starts_with("https://") || public_base.starts_with("http://"))
                {
                    let health_url = format!("{}/healthz", public_base.trim_end_matches('/'));
                    public_ok = http
                        .get(&health_url)
                        .send()
                        .await
                        .map(|r| r.status().is_success())
                        .unwrap_or(false);
                }
            }

            if st.running && public_ok {
                if outage_notified {
                    tracing::info!("Tunnel watchdog: public tunnel recovered");
                    notify_im_watchdog(
                        &state,
                        "[隧道自愈通知] mcp-server-box 公网隧道已恢复在线。",
                    )
                    .await;
                }
                consecutive_failures = 0;
                outage_notified = false;
                continue;
            }

            consecutive_failures = consecutive_failures.saturating_add(1);
            if !should_trigger_watchdog_restart(consecutive_failures, st.running) {
                continue;
            }

            tracing::warn!(
                running = st.running,
                public_ok = public_ok,
                consecutive_failures = consecutive_failures,
                "Tunnel watchdog detected outage; attempting auto-restart"
            );

            if !outage_notified {
                notify_im_watchdog(
                    &state,
                    "[隧道告警] 检测到 mcp-server-box 内网穿透离线或 /healthz 探活连续失败，看门狗正在尝试自动重连…",
                )
                .await;
                outage_notified = true;
            }

            if tunnel_cfg.protocol.eq_ignore_ascii_case("auto") && consecutive_failures >= 2 {
                state.tunnel.trigger_http2_fallback().await;
            }
            let delay = backoff_delay_secs(consecutive_failures);
            tracing::warn!(
                delay_secs = delay,
                consecutive_failures = consecutive_failures,
                "Tunnel watchdog waiting exponential backoff before restart"
            );
            tokio::time::sleep(Duration::from_secs(delay)).await;

            state.tunnel.shutdown().await;
            match state
                .tunnel
                .start(&tunnel_cfg, config_dir, local_port)
                .await
            {
                Ok(_) => {
                    tracing::info!("Tunnel watchdog successfully restarted tunnel process");
                    consecutive_failures = 0;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "Tunnel watchdog restart attempt failed");
                }
            }
        }
    });
}

impl TunnelSidecarManager {
    pub async fn trigger_http2_fallback(&self) {
        let mut rt = self.runtime.lock().await;
        rt.fallback_to_http2 = true;
        rt.effective_protocol = "http2".to_string();
    }
}

async fn notify_im_watchdog(state: &std::sync::Arc<crate::state::AppState>, text: &str) {
    let channels = crate::channels::collect_auto_notify_channels_for(
        state,
        crate::channels::ChannelNotifyEvent::Tunnel,
    )
    .await;
    for ch in channels {
        let _ = crate::channels::send_channel_message(state, &ch, None, text).await;
    }
}

/// Rewrite a sidecar loopback `embed_url` (e.g. `http://127.0.0.1:9089/?embed=1&token=xyz`)
/// into a same-origin proxied relative path (`/_tunnel/?embed=1&token=xyz`) so the Tunnel GUI
/// loads cleanly across LAN, mobile, and HTTPS remote sessions without loopback or mixed-content blocks.
pub fn build_proxied_embed_url(raw_embed_url: &str, sidecar_token: &str) -> String {
    let trimmed = raw_embed_url.trim();
    let suffix = if let Some(after_scheme) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    {
        match after_scheme.find('/') {
            Some(idx) => &after_scheme[idx..],
            None => "/",
        }
    } else if trimmed.starts_with('/') {
        trimmed
    } else {
        "/"
    };

    let (path_part, query_part) = match suffix.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (suffix, None),
    };
    let clean_path = if path_part.is_empty() { "/" } else { path_part };

    let has_token = query_part
        .map(|q| {
            q.split('&')
                .any(|pair| pair.split('=').next().unwrap_or("") == "token")
        })
        .unwrap_or(false);

    let tok = sidecar_token.trim();
    match (query_part, has_token, tok.is_empty()) {
        (Some(q), true, _) if !q.is_empty() => format!("/_tunnel{}?{}", clean_path, q),
        (Some(q), false, false) if !q.is_empty() => {
            format!("/_tunnel{}?{}&token={}", clean_path, q, tok)
        }
        (Some(q), false, true) if !q.is_empty() => format!("/_tunnel{}?{}", clean_path, q),
        (_, _, false) => format!("/_tunnel{}?embed=1&token={}", clean_path, tok),
        _ => format!("/_tunnel{}", clean_path),
    }
}

const TUNNEL_PROXY_COOKIE: &str = "mcp_tunnel_proxy";

pub fn tunnel_proxy_router(state: std::sync::Arc<crate::state::AppState>) -> axum::Router {
    use axum::routing::any;
    axum::Router::new()
        .route("/_tunnel", any(tunnel_proxy_root_handler))
        .route("/_tunnel/", any(tunnel_proxy_slash_handler))
        .route("/_tunnel/{*rest}", any(tunnel_proxy_path_handler))
        .with_state(state)
}

#[derive(Deserialize)]
struct TunnelProxyQuery {
    token: Option<String>,
}

fn extract_tunnel_proxy_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim() == TUNNEL_PROXY_COOKIE {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn extract_bearer_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn is_tunnel_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailers"
            | "transfer-encoding"
            | "upgrade"
            | "host"
            | "cookie"
            | "authorization"
    )
}

fn is_tunnel_https_request(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("https")
        })
        .unwrap_or(false)
}

async fn tunnel_proxy_root_handler(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::state::AppState>>,
    axum::extract::Query(q): axum::extract::Query<TunnelProxyQuery>,
    req: axum::extract::Request,
) -> axum::response::Response {
    use axum::response::{IntoResponse, Redirect};
    if let Some(raw_q) = req.uri().query() {
        if !raw_q.is_empty() {
            return Redirect::temporary(&format!("/_tunnel/?{}", raw_q)).into_response();
        }
    }
    handle_tunnel_proxy_request(state, String::new(), q.token, req).await
}

async fn tunnel_proxy_slash_handler(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::state::AppState>>,
    axum::extract::Query(q): axum::extract::Query<TunnelProxyQuery>,
    req: axum::extract::Request,
) -> axum::response::Response {
    handle_tunnel_proxy_request(state, String::new(), q.token, req).await
}

async fn tunnel_proxy_path_handler(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::state::AppState>>,
    axum::extract::Path(rest): axum::extract::Path<String>,
    axum::extract::Query(q): axum::extract::Query<TunnelProxyQuery>,
    req: axum::extract::Request,
) -> axum::response::Response {
    handle_tunnel_proxy_request(state, rest, q.token, req).await
}

async fn handle_tunnel_proxy_request(
    state: std::sync::Arc<crate::state::AppState>,
    rest: String,
    query_token: Option<String>,
    req: axum::extract::Request,
) -> axum::response::Response {
    use axum::body::Body;
    use axum::extract::{FromRequestParts, WebSocketUpgrade};
    use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
    use axum::response::{IntoResponse, Response};

    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    {
        let cfg = state.config.read().await;
        if let Err(e) = crate::security::check_kill_switch(&cfg) {
            return (StatusCode::SERVICE_UNAVAILABLE, e.to_string()).into_response();
        }
        let active_tunnel = state.tunnel.try_cached_tray_info().1;
        if let Err(e) = crate::security::check_allowed_host_for_request(
            &cfg.server.allowed_hosts,
            &cfg.server.bind,
            active_tunnel.as_deref(),
            req.headers(),
            &peer_ip,
        ) {
            return (StatusCode::FORBIDDEN, e.to_string()).into_response();
        }
    }

    let Some((port, sidecar_token)) = state.tunnel.active_proxy_target().await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Tunnel GUI sidecar is not running",
        )
            .into_response();
    };

    let mut set_cookie_header: Option<HeaderValue> = None;
    let query_tok = query_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let authed = if let Some(tok) = query_tok {
        if crate::crypto::ct_eq(tok.as_bytes(), sidecar_token.as_bytes()) {
            let secure_attr = if is_tunnel_https_request(req.headers()) {
                "; Secure"
            } else {
                ""
            };
            let cookie = format!(
                "{}={}; HttpOnly; SameSite=Lax{}; Path=/_tunnel",
                TUNNEL_PROXY_COOKIE, sidecar_token, secure_attr
            );
            set_cookie_header = HeaderValue::from_str(&cookie).ok();
            true
        } else {
            false
        }
    } else if let Some(cookie_tok) = extract_tunnel_proxy_cookie(req.headers()) {
        crate::crypto::ct_eq(cookie_tok.as_bytes(), sidecar_token.as_bytes())
    } else if let Some(bearer) = extract_bearer_token(req.headers()) {
        crate::crypto::ct_eq(bearer.as_bytes(), sidecar_token.as_bytes())
    } else {
        false
    };

    if !authed {
        return (
            StatusCode::UNAUTHORIZED,
            "Invalid or missing Tunnel GUI proxy authentication",
        )
            .into_response();
    }

    let clean_rest = rest.trim_start_matches('/');
    let upstream_path = match req.uri().query() {
        Some(q) if !q.is_empty() => format!("/{}?{}", clean_rest, q),
        _ => format!("/{}", clean_rest),
    };

    let is_ws = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);

    if is_ws {
        if let Some(origin_str) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            let peer_ip = req
                .extensions()
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .map(|ci| ci.0.ip().to_string())
                .unwrap_or_else(|| "127.0.0.1".to_string());
            let trusted = crate::security::extract_trusted_request_host(req.headers(), &peer_ip);
            let req_host = trusted
                .trim()
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let origin_host = url::Url::parse(origin_str.trim())
                .ok()
                .and_then(|u| {
                    u.host_str().map(|h| {
                        h.trim_start_matches('[')
                            .trim_end_matches(']')
                            .to_ascii_lowercase()
                    })
                })
                .unwrap_or_default();
            if origin_host.is_empty() || (!req_host.is_empty() && origin_host != req_host) {
                return (StatusCode::FORBIDDEN, "WebSocket Origin mismatch").into_response();
            }
        }
        if upstream_path
            .bytes()
            .any(|b| b < 0x20 || b == 0x7F || b == b' ')
        {
            return (StatusCode::BAD_REQUEST, "Invalid WebSocket path").into_response();
        }
        let (mut parts, _body) = req.into_parts();
        return match WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            Ok(ws) => ws
                .on_upgrade(move |socket| {
                    crate::port_preview::proxy_websocket_to_local(socket, port, upstream_path)
                })
                .into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                format!("WebSocket upgrade failed: {}", e),
            )
                .into_response(),
        };
    }

    let method = req.method().clone();
    let req_headers = req.headers().clone();
    let upstream_url = format!("http://127.0.0.1:{}{}", port, upstream_path);

    let body_bytes = match axum::body::to_bytes(req.into_body(), 16 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("Request body too large or unreadable: {}", e),
            )
                .into_response()
        }
    };

    let reqwest_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::METHOD_NOT_ALLOWED, "Unsupported method").into_response(),
    };
    let mut upstream_req = state
        .tunnel
        .proxy_http
        .request(reqwest_method, &upstream_url);
    for (k, v) in &req_headers {
        let lower = k.as_str().to_ascii_lowercase();
        if is_tunnel_hop_by_hop(&lower) || lower == "accept-encoding" {
            continue;
        }
        upstream_req = upstream_req.header(k.as_str(), v.as_bytes());
    }
    if !sidecar_token.is_empty() {
        upstream_req = upstream_req.bearer_auth(&sidecar_token);
    }
    if !body_bytes.is_empty() {
        upstream_req = upstream_req.body(body_bytes);
    }

    let upstream_resp = match upstream_req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("Failed to reach Tunnel GUI sidecar on port {}: {}", port, e),
            )
                .into_response()
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut resp_headers = HeaderMap::new();
    for (k, v) in upstream_resp.headers() {
        let name = k.as_str().to_ascii_lowercase();
        if is_tunnel_hop_by_hop(&name) || name == "set-cookie" || name == "x-frame-options" {
            continue;
        }
        if name == "location" {
            if let Ok(loc) = v.to_str() {
                if loc.starts_with('/') && !loc.starts_with("//") && !loc.starts_with("/_tunnel") {
                    let rewritten = format!("/_tunnel{}", loc);
                    if let Ok(hv) = HeaderValue::from_str(&rewritten) {
                        resp_headers.append(header::LOCATION, hv);
                        continue;
                    }
                }
            }
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(k.as_str().as_bytes()),
            HeaderValue::from_bytes(v.as_bytes()),
        ) {
            resp_headers.append(hn, hv);
        }
    }

    if let Some(cookie_val) = set_cookie_header {
        resp_headers.append(header::SET_COOKIE, cookie_val);
    }
    if clean_rest.starts_with("api/") {
        resp_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );

    let is_html = upstream_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| ct.to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false);

    if is_html {
        resp_headers.remove(header::CONTENT_LENGTH);
        resp_headers.remove(header::CONTENT_ENCODING);
        let raw_bytes = match upstream_resp.bytes().await {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    format!("Failed to read Tunnel GUI HTML body: {}", e),
                )
                    .into_response()
            }
        };
        let html = String::from_utf8_lossy(&raw_bytes);
        let rewritten = rewrite_tunnel_html(&html);
        let mut response = Response::new(Body::from(rewritten));
        *response.status_mut() = status;
        *response.headers_mut() = resp_headers;
        return response;
    }

    let mut response = Response::new(Body::from_stream(upstream_resp.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = resp_headers;
    response
}

const TUNNEL_PREFIX_SHIM: &str = r#"<script>(function(){var P="/_tunnel";function rw(u){if(typeof u!=="string")return u;if(u.indexOf(P+"/")===0||u===P)return u;if(u.charAt(0)==="/"&&u.charAt(1)!=="/")return P+u;try{var p=new URL(u,location.href);if(p.host===location.host&&p.pathname.charAt(0)==="/"&&p.pathname.indexOf(P+"/")!==0&&p.pathname!==P){p.pathname=P+p.pathname;return p.toString();}}catch(e){}return u;}if(window.fetch){var _f=window.fetch.bind(window);window.fetch=function(i,init){if(typeof i==="string")return _f(rw(i),init);if(i&&typeof i.url==="string"){var nu=rw(i.url);if(nu!==i.url)return _f(new Request(nu,i),init);}return _f(i,init);};}if(window.XMLHttpRequest){var _o=XMLHttpRequest.prototype.open;XMLHttpRequest.prototype.open=function(m,u){var a=Array.prototype.slice.call(arguments);a[1]=rw(u);return _o.apply(this,a);};}if(window.EventSource){var _E=window.EventSource;window.EventSource=function(u,c){return new _E(rw(u),c);};window.EventSource.prototype=_E.prototype;}if(window.WebSocket){var _W=window.WebSocket;window.WebSocket=function(u,p){return p!==undefined?new _W(rw(u),p):new _W(rw(u));};window.WebSocket.prototype=_W.prototype;}})();</script>"#;

fn rewrite_root_attr(input: &str, attr_prefix: &str) -> String {
    let mut out = String::with_capacity(input.len() + 64);
    let mut rest = input;
    while let Some(idx) = rest.find(attr_prefix) {
        let after_idx = idx + attr_prefix.len();
        out.push_str(&rest[..after_idx]);
        let tail = &rest[after_idx..];
        if tail.starts_with('/') && !tail.starts_with("//") && !tail.starts_with("/_tunnel") {
            out.push_str("/_tunnel");
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

pub(crate) fn rewrite_tunnel_html(html: &str) -> String {
    let mut out = html.to_string();
    for attr in [
        "src=\"",
        "src='",
        "href=\"",
        "href='",
        "action=\"",
        "action='",
    ] {
        out = rewrite_root_attr(&out, attr);
    }
    if !out.contains("var P=\"/_tunnel\";") {
        if let Some(pos) = out.to_ascii_lowercase().find("<head>") {
            let insert_at = pos + "<head>".len();
            out.insert_str(insert_at, TUNNEL_PREFIX_SHIM);
        } else {
            out = format!("{}{}", TUNNEL_PREFIX_SHIM, out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_tunnel_protocol_and_detects_quic_failures() {
        assert_eq!(normalize_tunnel_protocol("AUTO"), "auto");
        assert_eq!(normalize_tunnel_protocol("quic"), "quic");
        assert_eq!(normalize_tunnel_protocol("HTTP2"), "http2");
        assert_eq!(normalize_tunnel_protocol("unknown"), "auto");

        assert!(is_quic_failure_line(
            "ERR failed to dial to edge with quic: timeout"
        ));
        assert!(is_quic_failure_line(
            "QUIC connection error: no recent network activity"
        ));
        assert!(!is_quic_failure_line(
            "Registered tunnel connection connIndex=0"
        ));

        assert_eq!(backoff_delay_secs(1), 3);
        assert_eq!(backoff_delay_secs(2), 6);
        assert_eq!(backoff_delay_secs(3), 15);
        assert_eq!(backoff_delay_secs(4), 30);
        assert_eq!(backoff_delay_secs(5), 60);
        assert_eq!(backoff_delay_secs(10), 60);
    }

    #[test]
    fn builds_same_origin_proxied_embed_url() {
        assert_eq!(
            build_proxied_embed_url("http://127.0.0.1:9089/?embed=1&token=abc123", "abc123"),
            "/_tunnel/?embed=1&token=abc123"
        );
        assert_eq!(
            build_proxied_embed_url("http://127.0.0.1:9089/?embed=1", "abc123"),
            "/_tunnel/?embed=1&token=abc123"
        );
        assert_eq!(
            build_proxied_embed_url("http://127.0.0.1:9089", "abc123"),
            "/_tunnel/?embed=1&token=abc123"
        );
        assert_eq!(
            build_proxied_embed_url("/ui/?embed=1&token=xyz", "xyz"),
            "/_tunnel/ui/?embed=1&token=xyz"
        );
    }

    #[test]
    fn rewrites_tunnel_html_assets_and_injects_prefix_shim() {
        let html = r#"<!doctype html><html><head><script type="module" crossorigin src="/assets/index-CP-QEsic.js"></script><link rel="stylesheet" crossorigin href="/assets/index-CunH7iYf.css"><link rel="icon" href="/_tunnel/favicon.ico"><script src="https://cdn.example.com/a.js"></script><script src="//cdn.example.com/b.js"></script></head><body></body></html>"#;
        let out = rewrite_tunnel_html(html);
        assert!(out.contains(r#"src="/_tunnel/assets/index-CP-QEsic.js""#));
        assert!(out.contains(r#"href="/_tunnel/assets/index-CunH7iYf.css""#));
        assert!(out.contains(r#"href="/_tunnel/favicon.ico""#));
        assert!(!out.contains(r#"/_tunnel/_tunnel/"#));
        assert!(out.contains(r#"src="https://cdn.example.com/a.js""#));
        assert!(out.contains(r#"src="//cdn.example.com/b.js""#));
        assert!(out.contains(r#"var P="/_tunnel";"#));
    }

    #[tokio::test]
    async fn tunnel_proxy_authenticates_sets_cookie_and_rewrites_location() {
        use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
        use axum::response::IntoResponse;
        use axum::routing::get;
        use axum::Router;

        let upstream = Router::new()
            .route(
                "/",
                get(|headers: HeaderMap| async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    let mut resp = (StatusCode::OK, format!("ok:{}", auth)).into_response();
                    resp.headers_mut()
                        .insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
                    resp
                }),
            )
            .route(
                "/redir",
                get(|| async {
                    let mut resp = StatusCode::FOUND.into_response();
                    resp.headers_mut()
                        .insert(header::LOCATION, HeaderValue::from_static("/dashboard"));
                    resp
                }),
            );

        let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_port = up_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(up_listener, upstream).await;
        });

        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        let db_path = tmp.path().join("state.sqlite");
        let cfg = crate::config::AppConfig::new_default("admin", "tok", tmp.path());
        let db = std::sync::Arc::new(crate::db::Database::open(&db_path).unwrap());
        let state = crate::state::AppState::new(cfg_path, cfg, db);
        {
            let mut rt = state.tunnel.runtime.lock().await;
            rt.test_proxy_override = Some((up_port, "sidecar-secret".to_string()));
        }

        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let app = tunnel_proxy_router(std::sync::Arc::clone(&state));
        tokio::spawn(async move {
            let _ = axum::serve(proxy_listener, app).await;
        });

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .unwrap();
        let base = format!("http://{}", proxy_addr);

        // 1. Missing token -> 401
        let r1 = client
            .get(format!("{}/_tunnel/", base))
            .send()
            .await
            .unwrap();
        assert_eq!(r1.status(), reqwest::StatusCode::UNAUTHORIZED);

        // 2. Wrong token -> 401
        let r2 = client
            .get(format!("{}/_tunnel/?token=wrong", base))
            .send()
            .await
            .unwrap();
        assert_eq!(r2.status(), reqwest::StatusCode::UNAUTHORIZED);

        // 3. Valid token -> 200, sets HttpOnly cookie, injects Bearer to upstream, strips X-Frame-Options
        let r3 = client
            .get(format!("{}/_tunnel/?embed=1&token=sidecar-secret", base))
            .send()
            .await
            .unwrap();
        assert_eq!(r3.status(), reqwest::StatusCode::OK);
        let set_cookie = r3
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        assert!(set_cookie.contains("mcp_tunnel_proxy=sidecar-secret"));
        assert!(set_cookie.contains("HttpOnly"));
        assert!(r3.headers().get(reqwest::header::X_FRAME_OPTIONS).is_none());
        let body3 = r3.text().await.unwrap();
        assert_eq!(body3, "ok:Bearer sidecar-secret");

        // 4. Subsequent request using Cookie only -> 302 with rewritten Location under /_tunnel
        let r4 = client
            .get(format!("{}/_tunnel/redir", base))
            .header(reqwest::header::COOKIE, "mcp_tunnel_proxy=sidecar-secret")
            .send()
            .await
            .unwrap();
        assert_eq!(r4.status(), reqwest::StatusCode::FOUND);
        assert_eq!(
            r4.headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/_tunnel/dashboard")
        );

        // 5. Stopped sidecar -> 503 Service Unavailable
        {
            let mut rt = state.tunnel.runtime.lock().await;
            rt.test_proxy_override = None;
        }
        let r5 = client
            .get(format!("{}/_tunnel/?token=sidecar-secret", base))
            .send()
            .await
            .unwrap();
        assert_eq!(r5.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
    }
}
