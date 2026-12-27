//! Built-in Loopback HTTP/HTTPS CONNECT Outbound Proxy for Sandboxed Child Processes.
//!
//! Inspired by `anthropics/sandbox-runtime`'s host-side proxy & `SandboxAskCallback`:
//! - Binds strictly to `127.0.0.1:<port>` (ephemeral or configured).
//! - Evaluates `denied_domains` -> `allowed_domains` + session-approved domains ->
//!   optional real-time Approval / IM flow (`ask_via_approval`).
//! - Performs DNS resolution before dialing and blocks non-global IPs (`is_non_global_ip`)
//!   to prevent SSRF / DNS-rebinding attacks against LAN/loopback/metadata endpoints.
//! - Records bounded recent decision/violation events for Web UI inspection and stderr attribution.

use crate::approval::ApprovalDecision;
use crate::sandbox::{domain_matches_pattern, format_sandbox_violation, OutboundProxyConfig};
use crate::state::AppState;
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const MAX_RECENT_EVENTS: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct ProxyViolationEvent {
    pub timestamp: DateTime<Utc>,
    pub host: String,
    pub port: u16,
    /// "denied" | "ssrf_blocked" | "approved_once" | "approved_session"
    pub decision: String,
    pub reason: String,
}

struct ActiveProxy {
    listen_addr: SocketAddr,
    configured_port: u16,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

pub struct OutboundProxyManager {
    active: Mutex<Option<ActiveProxy>>,
    session_allowed_domains: Mutex<HashSet<String>>,
    recent_events: Mutex<VecDeque<ProxyViolationEvent>>,
}

impl OutboundProxyManager {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(None),
            session_allowed_domains: Mutex::new(HashSet::new()),
            recent_events: Mutex::new(VecDeque::with_capacity(MAX_RECENT_EVENTS)),
        }
    }

    pub fn listen_addr(&self) -> Option<SocketAddr> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|a| a.listen_addr)
    }

    pub fn recent_events(&self, limit: usize) -> Vec<ProxyViolationEvent> {
        let guard = self.recent_events.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .rev()
            .take(limit.clamp(1, MAX_RECENT_EVENTS))
            .cloned()
            .collect()
    }

    pub fn session_allowed_domains(&self) -> Vec<String> {
        let mut list: Vec<String> = self
            .session_allowed_domains
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        list.sort();
        list
    }

    pub fn clear_session_domains(&self) {
        self.session_allowed_domains
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn record_event(&self, host: &str, port: u16, decision: &str, reason: &str) {
        let mut guard = self.recent_events.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_RECENT_EVENTS {
            guard.pop_front();
        }
        guard.push_back(ProxyViolationEvent {
            timestamp: Utc::now(),
            host: host.to_string(),
            port,
            decision: decision.to_string(),
            reason: reason.to_string(),
        });
    }

    /// Return structured violation lines for any denied events recorded since `since`.
    pub fn format_violations_since(&self, since: DateTime<Utc>) -> Option<String> {
        let guard = self.recent_events.lock().unwrap_or_else(|e| e.into_inner());
        let mut lines = Vec::new();
        for ev in guard.iter() {
            if ev.timestamp >= since && (ev.decision == "denied" || ev.decision == "ssrf_blocked") {
                lines.push(format_sandbox_violation(
                    if ev.decision == "ssrf_blocked" {
                        "PROXY_SSRF_BLOCKED"
                    } else {
                        "PROXY_DOMAIN_DENIED"
                    },
                    &format!("{}:{}", ev.host, ev.port),
                    &ev.reason,
                    "Add this domain to security.sandbox.outbound_proxy.allowed_domains or approve it via IM/Web UI.",
                ));
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    /// Ensure the loopback proxy matches `cfg.enabled` and `cfg.bind_port`.
    pub async fn sync_with_config(
        self: &Arc<Self>,
        state: Arc<AppState>,
        cfg: &OutboundProxyConfig,
    ) -> Result<Option<SocketAddr>> {
        if !cfg.enabled {
            self.shutdown();
            return Ok(None);
        }

        {
            let guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(active) = guard.as_ref() {
                if active.configured_port == cfg.bind_port {
                    return Ok(Some(active.listen_addr));
                }
            }
        }

        // Port changed or not started yet: stop previous listener and bind fresh
        self.shutdown();

        let bind_addr = format!("127.0.0.1:{}", cfg.bind_port);
        let listener = TcpListener::bind(&bind_addr).await.map_err(|e| {
            anyhow!(
                "failed to bind sandbox outbound proxy on {}: {}",
                bind_addr,
                e
            )
        })?;
        let local_addr = listener.local_addr()?;
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

        {
            let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(ActiveProxy {
                listen_addr: local_addr,
                configured_port: cfg.bind_port,
                shutdown_tx: Some(shutdown_tx),
            });
        }

        let mgr = Arc::clone(self);
        let conn_semaphore = Arc::new(tokio::sync::Semaphore::new(256));
        tokio::spawn(async move {
            tracing::info!("Sandbox outbound proxy listening on http://{}", local_addr);
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        tracing::info!("Sandbox outbound proxy stopped ({})", local_addr);
                        break;
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let Ok(permit) = Arc::clone(&conn_semaphore).try_acquire_owned() else {
                                    tracing::warn!("sandbox proxy connection limit (256) reached; dropping connection");
                                    drop(stream);
                                    continue;
                                };
                                let state_c = Arc::clone(&state);
                                let mgr_c = Arc::clone(&mgr);
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    if let Err(e) = handle_proxy_client(stream, state_c, mgr_c).await {
                                        tracing::debug!("sandbox proxy connection ended: {}", e);
                                    }
                                });
                            }
                            Err(e) => {
                                tracing::warn!("sandbox proxy accept error: {}", e);
                                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                            }
                        }
                    }
                }
            }
        });

        Ok(Some(local_addr))
    }

    pub fn shutdown(&self) {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut active) = guard.take() {
            if let Some(tx) = active.shutdown_tx.take() {
                let _ = tx.send(());
            }
        }
    }
}

enum PolicyCheckResult {
    Allow,
    Deny(String),
}

async fn evaluate_outbound_host(
    state: &Arc<AppState>,
    mgr: &Arc<OutboundProxyManager>,
    host: &str,
    port: u16,
) -> PolicyCheckResult {
    let (proxy_cfg, approval_cfg) = {
        let cfg = state.config.read().await;
        (
            cfg.security.sandbox.outbound_proxy.clone(),
            cfg.security.approval.clone(),
        )
    };

    let norm_host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if norm_host.is_empty() {
        return PolicyCheckResult::Deny("empty target host".to_string());
    }

    // 1. Denylist always wins
    for pat in &proxy_cfg.denied_domains {
        if domain_matches_pattern(&norm_host, pat) {
            let reason = format!(
                "domain '{}' matches denied_domains rule '{}'",
                norm_host, pat
            );
            mgr.record_event(&norm_host, port, "denied", &reason);
            return PolicyCheckResult::Deny(reason);
        }
    }

    // 2. Allowlist or session-approved domain cache
    if proxy_cfg
        .allowed_domains
        .iter()
        .any(|pat| domain_matches_pattern(&norm_host, pat))
    {
        return PolicyCheckResult::Allow;
    }
    {
        let sess = mgr
            .session_allowed_domains
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if sess.contains(&norm_host) {
            return PolicyCheckResult::Allow;
        }
    }

    // 3. Dynamic ask callback via existing ApprovalManager + IM broadcast
    if proxy_cfg.ask_via_approval {
        let state_for_im = Arc::clone(state);
        let target_label = format!("{}:{}", norm_host, port);
        let reason = format!("沙箱子进程请求访问未在白名单的外网域名 {}", target_label);
        match state
            .approvals
            .request_approval_with_hook(
                &approval_cfg,
                "sandbox-proxy",
                "127.0.0.1",
                "sandbox",
                "sandbox_network_egress",
                &target_label,
                &reason,
                move |view, timeout_secs| {
                    crate::ask_user::spawn_approval_im_broadcast(state_for_im, view, timeout_secs);
                },
            )
            .await
        {
            Ok(ApprovalDecision::ApproveOnce) => {
                mgr.record_event(
                    &norm_host,
                    port,
                    "approved_once",
                    "Approved once via HITL/IM",
                );
                return PolicyCheckResult::Allow;
            }
            Ok(ApprovalDecision::ApproveSession) => {
                mgr.session_allowed_domains
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(norm_host.clone());
                mgr.record_event(
                    &norm_host,
                    port,
                    "approved_session",
                    "Approved for session via HITL/IM",
                );
                return PolicyCheckResult::Allow;
            }
            Ok(ApprovalDecision::Deny) => {
                let deny_reason = format!("operator denied outbound access to {}", target_label);
                mgr.record_event(&norm_host, port, "denied", &deny_reason);
                return PolicyCheckResult::Deny(deny_reason);
            }
            Err(err_msg) => {
                let deny_reason = format!(
                    "approval rejected/timed out for {}: {}",
                    target_label, err_msg
                );
                mgr.record_event(&norm_host, port, "denied", &deny_reason);
                return PolicyCheckResult::Deny(deny_reason);
            }
        }
    }

    let deny_reason = format!(
        "domain '{}' is not in outbound_proxy.allowed_domains",
        norm_host
    );
    mgr.record_event(&norm_host, port, "denied", &deny_reason);
    PolicyCheckResult::Deny(deny_reason)
}

/// Resolve `(host, port)` and verify no resolved IP is private/loopback/link-local when `block_private_ips` is true.
async fn resolve_and_connect(
    host: &str,
    port: u16,
    block_private_ips: bool,
    mgr: &Arc<OutboundProxyManager>,
) -> Result<TcpStream, (u16, String)> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| {
            (
                502u16,
                format!("DNS resolution failed for '{}': {}", host, e),
            )
        })?
        .collect();

    if addrs.is_empty() {
        return Err((502, format!("no DNS addresses returned for '{}'", host)));
    }

    if block_private_ips {
        for addr in &addrs {
            if crate::security::is_non_global_ip(addr.ip()) {
                let reason = format!(
                    "resolved IP '{}' for '{}' is a non-global/private address (SSRF blocked)",
                    addr.ip(),
                    host
                );
                mgr.record_event(host, port, "ssrf_blocked", &reason);
                return Err((403, reason));
            }
        }
    }

    let mut last_err = String::new();
    for addr in addrs {
        match tokio::time::timeout(std::time::Duration::from_secs(15), TcpStream::connect(addr))
            .await
        {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_err = e.to_string(),
            Err(_) => last_err = "upstream connect timed out".to_string(),
        }
    }
    Err((
        502,
        format!("failed to connect to {}:{}: {}", host, port, last_err),
    ))
}

async fn write_error_response(
    stream: &mut TcpStream,
    status: u16,
    status_text: &str,
    reason: &str,
) -> Result<()> {
    let safe_hdr = reason.replace(['\r', '\n'], " ");
    let body = format!("{}\n", reason);
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nX-Sandbox-Deny-Reason: {}\r\nConnection: close\r\n\r\n{}",
        status,
        status_text,
        body.len(),
        safe_hdr,
        body
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

async fn read_line_limited<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
    timeout_secs: u64,
) -> Result<String> {
    let mut raw = Vec::with_capacity(256);
    tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), async {
        loop {
            let buf = reader.fill_buf().await?;
            if buf.is_empty() {
                break;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                let take = pos + 1;
                if raw.len() + take > max_bytes {
                    return Err(anyhow!(
                        "HTTP header line exceeds {} bytes limit",
                        max_bytes
                    ));
                }
                raw.extend_from_slice(&buf[..take]);
                reader.consume(take);
                break;
            }
            let take = buf.len();
            if raw.len() + take > max_bytes {
                return Err(anyhow!(
                    "HTTP header line exceeds {} bytes limit",
                    max_bytes
                ));
            }
            raw.extend_from_slice(buf);
            reader.consume(take);
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

async fn handle_proxy_client(
    stream: TcpStream,
    state: Arc<AppState>,
    mgr: Arc<OutboundProxyManager>,
) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let request_line = read_line_limited(&mut reader, 16 * 1024, 15).await?;
    if request_line.is_empty() {
        return Ok(());
    }

    // Read headers until blank line (bounded to 128 headers & 64 KiB total to prevent header flood/OOM)
    let mut headers: Vec<String> = Vec::new();
    let mut total_hdr_bytes = request_line.len();
    for _ in 0..128 {
        let line = read_line_limited(&mut reader, 16 * 1024, 10).await?;
        if line.is_empty() || line == "\r\n" || line == "\n" {
            break;
        }
        total_hdr_bytes += line.len();
        if total_hdr_bytes > 64 * 1024 {
            let mut inner = reader.into_inner();
            let _ = write_error_response(
                &mut inner,
                431,
                "Request Header Fields Too Large",
                "headers exceed 64 KiB limit",
            )
            .await;
            return Ok(());
        }
        headers.push(line);
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 3 {
        let mut inner = reader.into_inner();
        let _ = write_error_response(
            &mut inner,
            400,
            "Bad Request",
            "malformed HTTP request line",
        )
        .await;
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];
    let version = parts[2];

    let block_private = {
        let cfg = state.config.read().await;
        cfg.security.sandbox.outbound_proxy.block_private_ips
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = parse_host_port(target, 443)?;
        match evaluate_outbound_host(&state, &mgr, &host, port).await {
            PolicyCheckResult::Allow => {}
            PolicyCheckResult::Deny(reason) => {
                let mut inner = reader.into_inner();
                let _ = write_error_response(&mut inner, 403, "Forbidden", &reason).await;
                return Ok(());
            }
        }

        let mut upstream = match resolve_and_connect(&host, port, block_private, &mgr).await {
            Ok(s) => s,
            Err((code, reason)) => {
                let mut inner = reader.into_inner();
                let text = if code == 403 {
                    "Forbidden"
                } else {
                    "Bad Gateway"
                };
                let _ = write_error_response(&mut inner, code, text, &reason).await;
                return Ok(());
            }
        };

        let mut client = reader.into_inner();
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        client.flush().await?;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        return Ok(());
    }

    // Plain HTTP proxy request: `GET http://example.com/path HTTP/1.1`
    let parsed_url = url::Url::parse(target)
        .map_err(|e| anyhow!("invalid proxy target URL '{}': {}", target, e))?;
    let host = parsed_url
        .host_str()
        .ok_or_else(|| anyhow!("missing host in proxy URL"))?
        .to_string();
    let port = parsed_url.port_or_known_default().unwrap_or(80);

    match evaluate_outbound_host(&state, &mgr, &host, port).await {
        PolicyCheckResult::Allow => {}
        PolicyCheckResult::Deny(reason) => {
            let mut inner = reader.into_inner();
            let _ = write_error_response(&mut inner, 403, "Forbidden", &reason).await;
            return Ok(());
        }
    }

    let mut upstream = match resolve_and_connect(&host, port, block_private, &mgr).await {
        Ok(s) => s,
        Err((code, reason)) => {
            let mut inner = reader.into_inner();
            let text = if code == 403 {
                "Forbidden"
            } else {
                "Bad Gateway"
            };
            let _ = write_error_response(&mut inner, code, text, &reason).await;
            return Ok(());
        }
    };

    let path_and_query = match parsed_url.query() {
        Some(q) => format!("{}?{}", parsed_url.path(), q),
        None => parsed_url.path().to_string(),
    };
    let mut out_req = format!("{} {} {}\r\n", method, path_and_query, version);
    for h in &headers {
        let lower = h.to_ascii_lowercase();
        if lower.starts_with("proxy-connection:") || lower.starts_with("proxy-authorization:") {
            continue;
        }
        out_req.push_str(h);
    }
    out_req.push_str("\r\n");
    upstream.write_all(out_req.as_bytes()).await?;

    // Forward any already-buffered body bytes from BufReader before bidirectional copy
    let buffered = reader.buffer().to_vec();
    if !buffered.is_empty() {
        upstream.write_all(&buffered).await?;
    }
    let mut client = reader.into_inner();
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

fn parse_host_port(authority: &str, default_port: u16) -> Result<(String, u16)> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| anyhow!("invalid IPv6 authority '{}'", authority))?;
        let host = rest[..end].to_string();
        let after = &rest[end + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>()?
        } else {
            default_port
        };
        return Ok((host, port));
    }
    if let Some((h, p)) = trimmed.rsplit_once(':') {
        let port = p.parse::<u16>()?;
        Ok((h.to_string(), port))
    } else {
        Ok((trimmed.to_string(), default_port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::db::Database;

    #[tokio::test]
    async fn proxy_blocks_denied_and_private_ip_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("config.toml");
        let db = Arc::new(Database::open(&tmp.path().join("test.db")).unwrap());
        let mut cfg = AppConfig::new_default("admin123", "tok_test", tmp.path());
        cfg.security.sandbox.outbound_proxy.enabled = true;
        cfg.security.sandbox.outbound_proxy.bind_port = 0;
        cfg.security.sandbox.outbound_proxy.ask_via_approval = false;
        cfg.security.sandbox.outbound_proxy.allowed_domains = vec!["127.0.0.1".to_string()];
        cfg.security.sandbox.outbound_proxy.denied_domains = vec!["evil.example.com".to_string()];
        cfg.security.sandbox.outbound_proxy.block_private_ips = true;
        let state = AppState::new(cfg_path, cfg.clone(), db);

        let addr = state
            .sandbox_proxy
            .sync_with_config(Arc::clone(&state), &cfg.security.sandbox.outbound_proxy)
            .await
            .unwrap()
            .expect("proxy should start");

        // 1. Denied domain returns 403
        let mut s1 = TcpStream::connect(addr).await.unwrap();
        s1.write_all(
            b"CONNECT evil.example.com:443 HTTP/1.1\r\nHost: evil.example.com:443\r\n\r\n",
        )
        .await
        .unwrap();
        let mut buf1 = vec![0u8; 512];
        let n1 = tokio::io::AsyncReadExt::read(&mut s1, &mut buf1)
            .await
            .unwrap();
        let resp1 = String::from_utf8_lossy(&buf1[..n1]);
        assert!(resp1.contains("403 Forbidden"), "got: {}", resp1);
        assert!(resp1.contains("X-Sandbox-Deny-Reason:"), "got: {}", resp1);

        // 2. Private IP (127.0.0.1) even if in allowed_domains is blocked by SSRF guard
        let mut s2 = TcpStream::connect(addr).await.unwrap();
        s2.write_all(b"CONNECT 127.0.0.1:80 HTTP/1.1\r\nHost: 127.0.0.1:80\r\n\r\n")
            .await
            .unwrap();
        let mut buf2 = vec![0u8; 512];
        let n2 = tokio::io::AsyncReadExt::read(&mut s2, &mut buf2)
            .await
            .unwrap();
        let resp2 = String::from_utf8_lossy(&buf2[..n2]);
        assert!(resp2.contains("403 Forbidden"), "got: {}", resp2);
        assert!(resp2.contains("SSRF blocked"), "got: {}", resp2);

        state.sandbox_proxy.shutdown();
    }
}
