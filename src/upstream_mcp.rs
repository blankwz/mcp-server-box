use crate::config::{AppConfig, SecurityMode, UpstreamMcpConfig, UpstreamTransport};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use rmcp::model::{Content, Tool};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, RwLock};

pub const UPSTREAM_READONLY_SUFFIX: &str =
    " [Currently blocked by global READONLY mode; switch server to READWRITE to execute]";

#[derive(Debug, Clone, Serialize)]
pub struct UpstreamToolSummary {
    pub name: String,
    pub prefixed_name: String,
    pub description: String,
    pub read_only_hint: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpstreamRuntimeStatus {
    pub status: String, // "connected" | "error" | "disabled" | "unprobed"
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub latency_ms: Option<u64>,
    pub tools: Vec<UpstreamToolSummary>,
}

impl Default for UpstreamRuntimeStatus {
    fn default() -> Self {
        Self {
            status: "unprobed".to_string(),
            last_refreshed_at: None,
            last_error: None,
            latency_ms: None,
            tools: vec![],
        }
    }
}

#[derive(Clone)]
struct CachedUpstream {
    tools: Vec<Tool>,
    status: UpstreamRuntimeStatus,
    http_session_id: Option<String>,
}

struct StdioSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    last_used: Instant,
}

pub struct UpstreamMcpPool {
    http: reqwest::Client,
    cache: RwLock<HashMap<String, CachedUpstream>>,
    stdio_sessions: Mutex<HashMap<String, Arc<Mutex<StdioSession>>>>,
    sandbox_runtime: RwLock<(
        crate::sandbox::SandboxConfig,
        std::path::PathBuf,
        Option<std::net::SocketAddr>,
    )>,
    next_id: AtomicU64,
    last_lazy_reap_epoch: AtomicU64,
}

impl UpstreamMcpPool {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            cache: RwLock::new(HashMap::new()),
            stdio_sessions: Mutex::new(HashMap::new()),
            sandbox_runtime: RwLock::new((
                crate::sandbox::SandboxConfig::default(),
                std::env::temp_dir().join("mcp-server-box-sandbox"),
                None,
            )),
            next_id: AtomicU64::new(1),
            last_lazy_reap_epoch: AtomicU64::new(0),
        }
    }

    pub async fn set_sandbox_runtime(
        &self,
        cfg: crate::sandbox::SandboxConfig,
        profile_dir: std::path::PathBuf,
        proxy_addr: Option<std::net::SocketAddr>,
    ) {
        let mut guard = self.sandbox_runtime.write().await;
        *guard = (cfg, profile_dir, proxy_addr);
    }

    /// Request-triggered lazy cleanup of idle stdio sessions (throttled to at most once every 30s).
    /// Avoids waiting for background timers while keeping fast-path overhead to a single atomic check.
    pub async fn reap_idle_stdio_if_due(&self, max_idle_secs: u64) -> usize {
        let now_secs = Utc::now().timestamp().max(0) as u64;
        let prev = self.last_lazy_reap_epoch.load(Ordering::Relaxed);
        if now_secs.saturating_sub(prev) < 30 {
            return 0;
        }
        if self
            .last_lazy_reap_epoch
            .compare_exchange(prev, now_secs, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return 0;
        }
        self.reap_idle_stdio(max_idle_secs).await
    }

    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Return current runtime status for a given upstream ID.
    pub async fn get_status(&self, upstream_id: &str, enabled: bool) -> UpstreamRuntimeStatus {
        if !enabled {
            return UpstreamRuntimeStatus {
                status: "disabled".to_string(),
                ..Default::default()
            };
        }
        let map = self.cache.read().await;
        map.get(upstream_id)
            .map(|c| c.status.clone())
            .unwrap_or_default()
    }

    /// Remove cached state and terminate any stdio child process for an upstream.
    pub async fn remove_upstream(&self, upstream_id: &str) {
        self.cache.write().await.remove(upstream_id);
        self.shutdown_stdio(upstream_id).await;
    }

    /// Terminate a single managed stdio child process (if any).
    pub async fn shutdown_stdio(&self, upstream_id: &str) {
        let maybe_sess = self.stdio_sessions.lock().await.remove(upstream_id);
        if let Some(sess) = maybe_sess {
            let mut guard = sess.lock().await;
            crate::proc_pool::kill_process_tree(guard.child.id());
            let _ = guard.child.kill().await;
            let _ = guard.child.wait().await;
        }
    }

    /// Terminate all managed stdio upstream processes (invoked on Kill Switch).
    pub async fn shutdown_all_stdio(&self) -> usize {
        let drained: Vec<(String, Arc<Mutex<StdioSession>>)> = {
            let mut map = self.stdio_sessions.lock().await;
            map.drain().collect()
        };
        let count = drained.len();
        for (_, sess) in drained {
            let mut guard = sess.lock().await;
            crate::proc_pool::kill_process_tree(guard.child.id());
            let _ = guard.child.kill().await;
            let _ = guard.child.wait().await;
        }
        count
    }

    /// Reap idle stdio upstream processes untouched for longer than `idle_secs` (auto-sleep to save RAM).
    pub async fn reap_idle_stdio(&self, idle_secs: u64) -> usize {
        let threshold = Duration::from_secs(idle_secs.max(60));
        let candidates: Vec<(String, Arc<Mutex<StdioSession>>)> = {
            let map = self.stdio_sessions.lock().await;
            map.iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };
        let mut to_remove = Vec::new();
        for (id, sess) in candidates {
            if let Ok(guard) = sess.try_lock() {
                if guard.last_used.elapsed() >= threshold {
                    to_remove.push(id);
                }
            }
        }
        let mut reaped = 0usize;
        for id in to_remove {
            let maybe = self.stdio_sessions.lock().await.remove(&id);
            if let Some(sess) = maybe {
                let mut guard = sess.lock().await;
                crate::proc_pool::kill_process_tree(guard.child.id());
                let _ = guard.child.kill().await;
                let _ = guard.child.wait().await;
                reaped += 1;
            }
        }
        reaped
    }

    /// Refresh all enabled upstreams concurrently (best-effort; errors are captured per upstream).
    pub async fn refresh_all(&self, upstreams: &[UpstreamMcpConfig]) {
        let mut handles = Vec::new();
        for u in upstreams {
            if !u.enabled {
                continue;
            }
            let cfg = u.clone();
            // Run sequentially or via join_all; keep simple & borrow-friendly
            handles.push(cfg);
        }
        for u in handles {
            let _ = self.refresh_upstream(&u).await;
        }
    }

    /// Actively connect/probe an upstream MCP server, run `initialize` + `tools/list`, and update cache.
    pub async fn refresh_upstream(
        &self,
        upstream: &UpstreamMcpConfig,
    ) -> Result<UpstreamRuntimeStatus> {
        if !upstream.enabled {
            let st = UpstreamRuntimeStatus {
                status: "disabled".to_string(),
                ..Default::default()
            };
            self.cache.write().await.insert(
                upstream.id.clone(),
                CachedUpstream {
                    tools: vec![],
                    status: st.clone(),
                    http_session_id: None,
                },
            );
            return Ok(st);
        }

        let started = Instant::now();
        let probe_res = match upstream.transport {
            UpstreamTransport::Http => self.probe_http_tools(upstream).await,
            UpstreamTransport::Stdio => self.probe_stdio_tools(upstream).await,
        };
        let elapsed_ms = started.elapsed().as_millis() as u64;

        match probe_res {
            Ok((tools, session_id)) => {
                let prefix = upstream.effective_prefix();
                let summaries: Vec<UpstreamToolSummary> = tools
                    .iter()
                    .map(|t| UpstreamToolSummary {
                        name: t.name.to_string(),
                        prefixed_name: format!("{}__{}", prefix, t.name),
                        description: t.description.as_deref().unwrap_or("").to_string(),
                        read_only_hint: is_tool_readonly_hint(t),
                    })
                    .collect();

                let st = UpstreamRuntimeStatus {
                    status: "connected".to_string(),
                    last_refreshed_at: Some(Utc::now()),
                    last_error: None,
                    latency_ms: Some(elapsed_ms),
                    tools: summaries,
                };
                self.cache.write().await.insert(
                    upstream.id.clone(),
                    CachedUpstream {
                        tools,
                        status: st.clone(),
                        http_session_id: session_id,
                    },
                );
                Ok(st)
            }
            Err(err) => {
                let err_msg = err.to_string();
                let st = UpstreamRuntimeStatus {
                    status: "error".to_string(),
                    last_refreshed_at: Some(Utc::now()),
                    last_error: Some(err_msg.clone()),
                    latency_ms: Some(elapsed_ms),
                    tools: vec![],
                };
                self.cache.write().await.insert(
                    upstream.id.clone(),
                    CachedUpstream {
                        tools: vec![],
                        status: st,
                        http_session_id: None,
                    },
                );
                Err(anyhow!(err_msg))
            }
        }
    }

    /// Return all cached upstream tools permitted by `policy_id`, with collision-free namespace prefixes
    /// and Gemini-sanitized schemas.
    pub async fn list_tools_for_policy(&self, cfg: &AppConfig, policy_id: &str) -> Vec<Tool> {
        let Some(policy) = cfg.get_policy(policy_id) else {
            return vec![];
        };
        let mode = cfg.security.mode;
        let cache = self.cache.read().await;
        let prefix_map = compute_collision_free_prefixes(&cfg.upstreams);
        let mut out = Vec::new();

        for upstream in &cfg.upstreams {
            if !upstream.enabled {
                continue;
            }
            let Some(entry) = cache.get(&upstream.id) else {
                continue;
            };
            let prefix = prefix_map
                .get(&upstream.id)
                .cloned()
                .unwrap_or_else(|| upstream.effective_prefix().to_string());
            for tool in &entry.tools {
                let remote_name = tool.name.as_ref();
                let readonly = is_tool_readonly_hint(tool);
                if policy
                    .check_upstream_tool_allowed(&upstream.id, remote_name, readonly)
                    .is_err()
                {
                    continue;
                }
                let mut proxied = tool.clone();
                proxied.name = format!("{}__{}", prefix, remote_name).into();
                let base_desc = proxied.description.as_deref().unwrap_or("");
                let mut desc = format!(
                    "[Upstream: {} ({})] {}",
                    upstream.name, upstream.id, base_desc
                );
                if mode == SecurityMode::Readonly && !readonly {
                    desc.push_str(UPSTREAM_READONLY_SUFFIX);
                }
                proxied.description = Some(desc.into());
                crate::mcp::tools::sanitize_tool_schema_for_gemini(&mut proxied);
                out.push(proxied);
            }
        }
        out
    }

    /// Resolve a prefixed tool name `<prefix>__<remote_name>` to its upstream config, remote tool name, and readonly hint.
    /// Supports deterministic collision-free aliases when multiple enabled upstreams share a base prefix.
    pub async fn resolve_proxied_tool(
        &self,
        cfg: &AppConfig,
        prefixed_tool_name: &str,
    ) -> Option<(UpstreamMcpConfig, String, bool)> {
        let (prefix, remote_name) = prefixed_tool_name.split_once("__")?;
        if prefix.is_empty() || remote_name.is_empty() {
            return None;
        }
        let prefix_map = compute_collision_free_prefixes(&cfg.upstreams);
        let upstream = cfg
            .upstreams
            .iter()
            .find(|u| {
                u.enabled
                    && prefix_map
                        .get(&u.id)
                        .map(|p| p == prefix)
                        .unwrap_or_else(|| u.effective_prefix() == prefix)
            })?
            .clone();

        let readonly = {
            let cache = self.cache.read().await;
            cache
                .get(&upstream.id)
                .and_then(|entry| {
                    entry
                        .tools
                        .iter()
                        .find(|t| t.name.as_ref() == remote_name)
                        .map(is_tool_readonly_hint)
                })
                .unwrap_or(false)
        };

        Some((upstream, remote_name.to_string(), readonly))
    }

    /// Execute a proxied `tools/call` on the target upstream MCP server.
    pub async fn call_proxied_tool(
        &self,
        upstream: &UpstreamMcpConfig,
        remote_tool_name: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Vec<Content>> {
        // Request-triggered lazy cleanup of stale stdio children
        let _ = self.reap_idle_stdio_if_due(900).await;
        match upstream.transport {
            UpstreamTransport::Http => {
                self.call_http_tool(upstream, remote_tool_name, arguments)
                    .await
            }
            UpstreamTransport::Stdio => {
                self.call_stdio_tool(upstream, remote_tool_name, arguments)
                    .await
            }
        }
    }

    // ---- HTTP Streamable MCP client ----

    async fn probe_http_tools(
        &self,
        upstream: &UpstreamMcpConfig,
    ) -> Result<(Vec<Tool>, Option<String>)> {
        let url = upstream
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("upstream '{}' is missing HTTP url", upstream.id))?;
        let timeout = Duration::from_secs(upstream.timeout_secs.clamp(5, 180));

        // 1. initialize
        let init_payload = json!({
            "jsonrpc": "2.0",
            "id": self.alloc_id(),
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {
                    "name": "mcp-server-box-proxy",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        });
        let (_, session_id) = self
            .send_http_jsonrpc(
                url,
                upstream.auth_token.as_deref(),
                None,
                &init_payload,
                timeout,
            )
            .await
            .with_context(|| format!("upstream '{}' initialize failed", upstream.id))?;

        // 2. notifications/initialized (best-effort)
        let notif_payload = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let _ = self
            .send_http_notification(
                url,
                upstream.auth_token.as_deref(),
                session_id.as_deref(),
                &notif_payload,
                timeout,
            )
            .await;

        // 3. tools/list
        let list_payload = json!({
            "jsonrpc": "2.0",
            "id": self.alloc_id(),
            "method": "tools/list",
            "params": {}
        });
        let (list_val, latest_sid) = self
            .send_http_jsonrpc(
                url,
                upstream.auth_token.as_deref(),
                session_id.as_deref(),
                &list_payload,
                timeout,
            )
            .await
            .with_context(|| format!("upstream '{}' tools/list failed", upstream.id))?;

        let tools = parse_tools_list_result(&list_val)?;
        Ok((tools, latest_sid.or(session_id)))
    }

    async fn call_http_tool(
        &self,
        upstream: &UpstreamMcpConfig,
        remote_tool_name: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Vec<Content>> {
        let url = upstream
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("upstream '{}' is missing HTTP url", upstream.id))?;
        let timeout = Duration::from_secs(upstream.timeout_secs.clamp(5, 180));

        let cached_sid = {
            let map = self.cache.read().await;
            map.get(&upstream.id)
                .and_then(|c| c.http_session_id.clone())
        };

        let call_payload = json!({
            "jsonrpc": "2.0",
            "id": self.alloc_id(),
            "method": "tools/call",
            "params": {
                "name": remote_tool_name,
                "arguments": Value::Object(arguments.clone())
            }
        });

        let attempt = self
            .send_http_jsonrpc(
                url,
                upstream.auth_token.as_deref(),
                cached_sid.as_deref(),
                &call_payload,
                timeout,
            )
            .await;

        let (result_val, new_sid) = match attempt {
            Ok(ok) => ok,
            Err(_) => {
                // Re-initialize once in case upstream restarted and invalidated session_id
                let (_, fresh_sid) = self.probe_http_tools(upstream).await?;
                let retry_payload = json!({
                    "jsonrpc": "2.0",
                    "id": self.alloc_id(),
                    "method": "tools/call",
                    "params": {
                        "name": remote_tool_name,
                        "arguments": Value::Object(arguments.clone())
                    }
                });
                self.send_http_jsonrpc(
                    url,
                    upstream.auth_token.as_deref(),
                    fresh_sid.as_deref(),
                    &retry_payload,
                    timeout,
                )
                .await?
            }
        };

        if let Some(sid) = new_sid {
            if let Some(entry) = self.cache.write().await.get_mut(&upstream.id) {
                entry.http_session_id = Some(sid);
            }
        }

        parse_call_tool_result(&result_val)
    }

    async fn send_http_notification(
        &self,
        url: &str,
        auth_token: Option<&str>,
        session_id: Option<&str>,
        payload: &Value,
        timeout: Duration,
    ) -> Result<()> {
        let mut req = self
            .http
            .post(url)
            .timeout(timeout)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(payload);
        if let Some(tok) = auth_token.map(str::trim).filter(|s| !s.is_empty()) {
            req = req.header("Authorization", format!("Bearer {}", tok));
        }
        if let Some(sid) = session_id.filter(|s| !s.is_empty()) {
            req = req.header("Mcp-Session-Id", sid);
        }
        let _ = req.send().await?;
        Ok(())
    }

    async fn send_http_jsonrpc(
        &self,
        url: &str,
        auth_token: Option<&str>,
        session_id: Option<&str>,
        payload: &Value,
        timeout: Duration,
    ) -> Result<(Value, Option<String>)> {
        let mut req = self
            .http
            .post(url)
            .timeout(timeout)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(payload);
        if let Some(tok) = auth_token.map(str::trim).filter(|s| !s.is_empty()) {
            req = req.header("Authorization", format!("Bearer {}", tok));
        }
        if let Some(sid) = session_id.filter(|s| !s.is_empty()) {
            req = req.header("Mcp-Session-Id", sid);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let resp_sid = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        const MAX_UPSTREAM_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
        if let Some(len) = resp.content_length() {
            if len > MAX_UPSTREAM_RESPONSE_BYTES {
                bail!(
                    "UPSTREAM_RESPONSE_TOO_LARGE: upstream response ({} bytes) exceeds 16 MiB limit",
                    len
                );
            }
        }
        let mut resp = resp;
        let mut buf = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if (buf.len() as u64) + (chunk.len() as u64) > MAX_UPSTREAM_RESPONSE_BYTES {
                bail!("UPSTREAM_RESPONSE_TOO_LARGE: upstream response exceeded 16 MiB limit");
            }
            buf.extend_from_slice(&chunk);
        }
        let body = String::from_utf8_lossy(&buf).into_owned();

        if !status.is_success() {
            let preview: String = body.chars().take(240).collect();
            bail!("HTTP {} from upstream: {}", status.as_u16(), preview);
        }

        let json_val = if content_type.contains("text/event-stream") {
            extract_jsonrpc_from_sse(&body)?
        } else {
            serde_json::from_str::<Value>(&body).with_context(|| {
                format!(
                    "invalid JSON-RPC response: {}",
                    body.chars().take(200).collect::<String>()
                )
            })?
        };

        if let Some(err) = json_val.get("error") {
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("upstream JSON-RPC error");
            bail!("upstream error: {}", msg);
        }

        let result = json_val
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow!("upstream JSON-RPC response missing 'result'"))?;
        Ok((result, resp_sid))
    }

    // ---- Stdio MCP client ----

    async fn get_or_spawn_stdio(
        &self,
        upstream: &UpstreamMcpConfig,
    ) -> Result<Arc<Mutex<StdioSession>>> {
        {
            let map = self.stdio_sessions.lock().await;
            if let Some(existing) = map.get(&upstream.id) {
                let sess_arc = Arc::clone(existing);
                drop(map);
                sess_arc.lock().await.last_used = Instant::now();
                return Ok(sess_arc);
            }
        }

        let cmd_str = upstream
            .command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("upstream '{}' is missing stdio command", upstream.id))?;

        let (sandbox_cfg, profile_dir, proxy_addr) = self.sandbox_runtime.read().await.clone();
        let should_sandbox = upstream.sandbox_mode.is_some() || sandbox_cfg.apply_to_upstreams;
        let mut cmd = if should_sandbox {
            let ctx = crate::sandbox::SandboxExecContext {
                cfg: &sandbox_cfg,
                mode_override: upstream.sandbox_mode,
                profile_dir: &profile_dir,
                workspace_root: None,
                writable: false,
                extra_allowed_domains: &upstream.sandbox_allowed_domains,
                proxy_addr,
            };
            let (wrapped, label) =
                crate::sandbox::build_sandboxed_command(cmd_str, &upstream.args, &ctx)?;
            if label != "none" {
                tracing::info!(
                    upstream = %upstream.id,
                    sandbox = %label,
                    "Spawning stdio upstream MCP inside sandbox"
                );
            }
            wrapped
        } else {
            let mut c = Command::new(cmd_str);
            c.args(&upstream.args);
            c
        };
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (k, v) in &upstream.env {
            cmd.env(k, v);
        }
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn stdio upstream '{}'", cmd_str))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("failed to open stdin for upstream '{}'", upstream.id))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("failed to open stdout for upstream '{}'", upstream.id))?;

        let mut sess = StdioSession {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            last_used: Instant::now(),
        };
        let timeout = Duration::from_secs(upstream.timeout_secs.clamp(5, 180));

        // initialize handshake
        let init_id = self.alloc_id();
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {
                    "name": "mcp-server-box-proxy",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        });
        stdio_jsonrpc_roundtrip(&mut sess, init_id, &init_req, timeout).await?;

        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let line = format!("{}\n", serde_json::to_string(&notif)?);
        sess.stdin.write_all(line.as_bytes()).await?;
        sess.stdin.flush().await?;

        let arc = Arc::new(Mutex::new(sess));
        self.stdio_sessions
            .lock()
            .await
            .insert(upstream.id.clone(), Arc::clone(&arc));
        Ok(arc)
    }

    async fn probe_stdio_tools(
        &self,
        upstream: &UpstreamMcpConfig,
    ) -> Result<(Vec<Tool>, Option<String>)> {
        let sess_arc = self.get_or_spawn_stdio(upstream).await?;
        let timeout = Duration::from_secs(upstream.timeout_secs.clamp(5, 180));
        let req_id = self.alloc_id();
        let payload = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "tools/list",
            "params": {}
        });
        let res = {
            let mut guard = sess_arc.lock().await;
            stdio_jsonrpc_roundtrip(&mut guard, req_id, &payload, timeout).await
        };
        match res {
            Ok(val) => Ok((parse_tools_list_result(&val)?, None)),
            Err(e) => {
                self.shutdown_stdio(&upstream.id).await;
                Err(e)
            }
        }
    }

    async fn call_stdio_tool(
        &self,
        upstream: &UpstreamMcpConfig,
        remote_tool_name: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Vec<Content>> {
        let sess_arc = self.get_or_spawn_stdio(upstream).await?;
        let timeout = Duration::from_secs(upstream.timeout_secs.clamp(5, 180));
        let req_id = self.alloc_id();
        let payload = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "tools/call",
            "params": {
                "name": remote_tool_name,
                "arguments": Value::Object(arguments.clone())
            }
        });
        let res = {
            let mut guard = sess_arc.lock().await;
            stdio_jsonrpc_roundtrip(&mut guard, req_id, &payload, timeout).await
        };
        match res {
            Ok(val) => parse_call_tool_result(&val),
            Err(e) => {
                self.shutdown_stdio(&upstream.id).await;
                Err(e)
            }
        }
    }
}

async fn stdio_jsonrpc_roundtrip(
    sess: &mut StdioSession,
    expected_id: u64,
    payload: &Value,
    timeout: Duration,
) -> Result<Value> {
    let line = format!("{}\n", serde_json::to_string(payload)?);
    sess.stdin.write_all(line.as_bytes()).await?;
    sess.stdin.flush().await?;

    let read_fut = async {
        let mut buf = String::new();
        loop {
            buf.clear();
            let n = sess.stdout.read_line(&mut buf).await?;
            if n == 0 {
                bail!("stdio upstream closed stdout unexpectedly");
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                // Skip non-JSON diagnostic lines on stdout
                continue;
            };
            // Match JSON-RPC response by id (skip notifications)
            let matches_id = v
                .get("id")
                .and_then(|id| id.as_u64())
                .map(|id| id == expected_id)
                .unwrap_or(false);
            if !matches_id {
                continue;
            }
            if let Some(err) = v.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("stdio upstream JSON-RPC error");
                bail!("upstream error: {}", msg);
            }
            return v
                .get("result")
                .cloned()
                .ok_or_else(|| anyhow!("stdio upstream response missing 'result'"));
        }
    };

    tokio::time::timeout(timeout, read_fut).await.map_err(|_| {
        anyhow!(
            "stdio upstream request timed out after {}s",
            timeout.as_secs()
        )
    })?
}

fn extract_jsonrpc_from_sse(body: &str) -> Result<Value> {
    let mut last_val: Option<Value> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let payload = data.trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(payload) {
                if v.get("result").is_some() || v.get("error").is_some() {
                    last_val = Some(v);
                }
            }
        }
    }
    last_val.ok_or_else(|| anyhow!("no JSON-RPC payload found in SSE stream"))
}

pub fn is_tool_readonly_hint(tool: &Tool) -> bool {
    tool.annotations
        .as_ref()
        .and_then(|a| a.read_only_hint)
        .unwrap_or(false)
}

fn parse_tools_list_result(result: &Value) -> Result<Vec<Tool>> {
    let arr = result
        .get("tools")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("tools/list result missing 'tools' array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        match serde_json::from_value::<Tool>(item.clone()) {
            Ok(t) => out.push(t),
            Err(e) => {
                tracing::warn!("skipping unparseable upstream tool: {}", e);
            }
        }
    }
    Ok(out)
}

fn parse_call_tool_result(result: &Value) -> Result<Vec<Content>> {
    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut out = Vec::new();
    if let Some(arr) = result.get("content").and_then(|v| v.as_array()) {
        for item in arr {
            let kind = item.get("type").and_then(|v| v.as_str()).unwrap_or("text");
            match kind {
                "text" => {
                    if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                        out.push(Content::text(text.to_string()));
                    }
                }
                "image" => {
                    if let (Some(data), Some(mime)) = (
                        item.get("data").and_then(|v| v.as_str()),
                        item.get("mimeType").and_then(|v| v.as_str()),
                    ) {
                        out.push(Content::image(data.to_string(), mime.to_string()));
                    }
                }
                _ => {
                    out.push(Content::text(item.to_string()));
                }
            }
        }
    }
    if out.is_empty() {
        out.push(Content::text(result.to_string()));
    }
    if is_error {
        let msg = out
            .iter()
            .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "{}",
            if msg.is_empty() {
                "upstream tool returned isError=true".to_string()
            } else {
                msg
            }
        );
    }
    Ok(out)
}

/// Compute deterministic, collision-free tool namespace prefixes for enabled upstreams.
/// When a prefix is unique, it is returned unchanged; when 2+ enabled upstreams share the
/// same base prefix, each receives a stable 4-hex-char suffix derived from SHA-256(id).
pub fn compute_collision_free_prefixes(upstreams: &[UpstreamMcpConfig]) -> HashMap<String, String> {
    use sha2::{Digest, Sha256};

    let mut counts: HashMap<String, usize> = HashMap::new();
    for u in upstreams.iter().filter(|u| u.enabled) {
        *counts.entry(u.effective_prefix().to_string()).or_insert(0) += 1;
    }

    let mut out = HashMap::new();
    for u in upstreams.iter().filter(|u| u.enabled) {
        let base = u.effective_prefix().to_string();
        if counts.get(&base).copied().unwrap_or(0) <= 1 {
            out.insert(u.id.clone(), base);
        } else {
            let digest = Sha256::digest(u.id.as_bytes());
            let short_hash = format!("{:02x}{:02x}", digest[0], digest[1]);
            out.insert(u.id.clone(), format!("{}_{}", base, short_hash));
        }
    }
    out
}

/// Lock-free soft affinity selector: prefers `preferred_id` when enabled and healthy,
/// otherwise immediately falls back to the first enabled healthy candidate without blocking.
#[allow(dead_code)]
pub fn select_soft_affinity_upstream<'a>(
    candidates: &'a [UpstreamMcpConfig],
    preferred_id: Option<&str>,
    is_healthy: impl Fn(&str) -> bool,
) -> Option<&'a UpstreamMcpConfig> {
    if let Some(pref) = preferred_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = candidates
            .iter()
            .find(|u| u.enabled && u.id == pref && is_healthy(&u.id))
        {
            return Some(found);
        }
    }
    candidates.iter().find(|u| u.enabled && is_healthy(&u.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_upstream(id: &str, prefix: &str, enabled: bool) -> UpstreamMcpConfig {
        UpstreamMcpConfig {
            id: id.to_string(),
            name: id.to_string(),
            enabled,
            transport: UpstreamTransport::Http,
            url: Some("http://127.0.0.1:9999/mcp".to_string()),
            auth_token: None,
            command: None,
            args: vec![],
            env: std::collections::BTreeMap::new(),
            tool_prefix: prefix.to_string(),
            timeout_secs: 30,
            sandbox_mode: None,
            sandbox_allowed_domains: vec![],
        }
    }

    #[test]
    fn test_collision_free_prefixes_disambiguates_duplicates() {
        let upstreams = vec![
            mk_upstream("gh_work", "github", true),
            mk_upstream("gh_personal", "github", true),
            mk_upstream("linear_main", "linear", true),
        ];
        let map = compute_collision_free_prefixes(&upstreams);
        assert_eq!(map.get("linear_main").unwrap(), "linear");
        let p1 = map.get("gh_work").unwrap();
        let p2 = map.get("gh_personal").unwrap();
        assert!(p1.starts_with("github_"));
        assert!(p2.starts_with("github_"));
        assert_ne!(p1, p2);
    }

    #[test]
    fn test_soft_affinity_falls_back_immediately_when_preferred_unhealthy() {
        let upstreams = vec![mk_upstream("u1", "a", true), mk_upstream("u2", "b", true)];
        let picked = select_soft_affinity_upstream(&upstreams, Some("u2"), |id| id == "u2");
        assert_eq!(picked.unwrap().id, "u2");

        // Preferred u2 is unhealthy/cooling -> immediate failover to u1
        let fallback = select_soft_affinity_upstream(&upstreams, Some("u2"), |id| id == "u1");
        assert_eq!(fallback.unwrap().id, "u1");
    }
}
