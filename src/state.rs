use crate::approval::ApprovalManager;
use crate::config::AppConfig;
use crate::cooldown::CooldownTracker;
use crate::db::{AuditLogRecord, Database};
use crate::desktop_uia::UiElementCache;
use crate::expose::ExposeManager;
use crate::fs_undo::FsUndoManager;
use crate::gemini_web::GeminiWebManager;
use crate::gemini_web_ext::GeminiWebExtHub;
use crate::hot_reload::HotReloadManager;
use crate::inflight::InflightTracker;
use crate::node_hub::NodeHub;
use crate::plugins::PluginManager;
use crate::port_preview::PortPreviewManager;
use crate::proc_pool::ProcessPool;
use crate::rate_limit::RateLimiter;
use crate::rustxng::RustXngSidecarManager;
use crate::sandbox_proxy::OutboundProxyManager;
use crate::search_pool::SearchSessionPool;
use crate::security::AuthenticatedClient;
use crate::term_pool::TerminalPool;
use crate::tool_pinning::ToolPinManager;
use crate::transfer::TransferManager;
use crate::tunnel::TunnelSidecarManager;
use crate::upstream_mcp::UpstreamMcpPool;
use crate::wire_diag::WireDiagnosticSentinel;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use tokio::sync::{broadcast, Mutex as AsyncMutex, RwLock};

#[derive(Debug, Clone)]
pub struct OAuthAuthCode {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub policy_id: String,
    pub allowed_workspaces: Vec<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct OAuthDeviceAuth {
    pub device_code: String,
    pub user_code: String,
    pub device_name: String,
    pub status: String, // "pending" | "approved" | "denied" | "consumed"
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RevokeAllReport {
    pub cancelled_inflight: usize,
    pub killed_processes: usize,
    pub cleared_mcp_sessions: usize,
    pub cleared_searches: usize,
    pub disconnected_nodes: usize,
    pub revoked_oauth_tokens: usize,
}

type MagpieModelsCacheEntry = (DateTime<Utc>, String, Vec<crate::magpie::MagpieModelInfo>);

pub struct AppState {
    pub config_path: PathBuf,
    pub config: RwLock<AppConfig>,
    pub db: Arc<Database>,
    pub proc_pool: Arc<ProcessPool>,
    pub term_pool: Arc<TerminalPool>,
    pub search_pool: Arc<SearchSessionPool>,
    pub node_hub: Arc<NodeHub>,
    pub upstream_pool: Arc<UpstreamMcpPool>,
    pub tunnel: Arc<TunnelSidecarManager>,
    pub rustxng: Arc<RustXngSidecarManager>,
    pub sandbox_proxy: Arc<OutboundProxyManager>,
    pub gemini_web: Arc<GeminiWebManager>,
    pub gemini_web_ext: Arc<GeminiWebExtHub>,
    pub plugins: Arc<PluginManager>,
    pub approvals: Arc<ApprovalManager>,
    pub tool_pins: Arc<ToolPinManager>,
    pub transfer: Arc<TransferManager>,
    pub port_previews: Arc<PortPreviewManager>,
    pub expose: Arc<ExposeManager>,
    pub fs_undo: Arc<FsUndoManager>,
    pub hot_reload: Arc<HotReloadManager>,
    pub rate_limiter: Arc<RateLimiter>,
    pub inflight: Arc<InflightTracker>,
    pub cooldowns: Arc<CooldownTracker>,
    pub wire_diag: Arc<WireDiagnosticSentinel>,
    pub ui_cache: Arc<UiElementCache>,
    pub read_files: RwLock<HashMap<String, u64>>,
    pub read_files_seq: AtomicU64,
    pub file_locks: StdMutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
    pub thread_locks: StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    pub magpie_models_cache: AsyncMutex<Option<MagpieModelsCacheEntry>>,
    pub audit_tx: broadcast::Sender<AuditLogRecord>,
    pub magpie_cancel_tx: broadcast::Sender<()>,
    pub admin_sessions: RwLock<HashMap<String, DateTime<Utc>>>,
    pub oauth_codes: RwLock<HashMap<String, OAuthAuthCode>>,
    pub oauth_device_codes: RwLock<HashMap<String, OAuthDeviceAuth>>,
    pub mcp_sessions: RwLock<HashMap<String, DateTime<Utc>>>,
    pub default_client: Option<AuthenticatedClient>,
    pub started_at: DateTime<Utc>,
    pub active_bind: String,
    pub last_public_origin: StdMutex<Option<String>>,
}

impl AppState {
    pub fn new(config_path: PathBuf, config: AppConfig, db: Arc<Database>) -> Arc<Self> {
        Self::new_with_default_client(config_path, config, db, None)
    }

    pub fn new_with_default_client(
        config_path: PathBuf,
        config: AppConfig,
        db: Arc<Database>,
        default_client: Option<AuthenticatedClient>,
    ) -> Arc<Self> {
        let (audit_tx, _) = broadcast::channel(256);
        let (magpie_cancel_tx, _) = broadcast::channel(16);
        crate::security::register_server_protected_paths(
            &config_path,
            &config.resolve_db_path(&config_path),
        );
        let active_bind = config.server.bind.clone();
        let plugins = Arc::new(PluginManager::new(&config_path));
        // Keep builtin:magpie-gateway in plugins.json strictly aligned with persisted config.magpie.enabled
        plugins.sync_builtin_enabled_sync(
            crate::plugins::BUILTIN_MAGPIE_GATEWAY,
            config.magpie.enabled,
        );
        let tool_pins = Arc::new(ToolPinManager::new(&config_path));
        let transfer = Arc::new(TransferManager::new(&config_path));
        let port_previews = Arc::new(PortPreviewManager::new(&config_path));
        let expose = Arc::new(ExposeManager::new());
        let fs_undo = Arc::new(FsUndoManager::new(&config_path));
        let hot_reload = Arc::new(HotReloadManager::new(&config_path));
        Arc::new(Self {
            config_path,
            config: RwLock::new(config),
            db,
            proc_pool: Arc::new(ProcessPool::new()),
            term_pool: Arc::new(TerminalPool::new()),
            search_pool: Arc::new(SearchSessionPool::new()),
            node_hub: Arc::new(NodeHub::new()),
            upstream_pool: Arc::new(UpstreamMcpPool::new()),
            tunnel: Arc::new(TunnelSidecarManager::new()),
            rustxng: Arc::new(RustXngSidecarManager::new()),
            sandbox_proxy: Arc::new(OutboundProxyManager::new()),
            gemini_web: Arc::new(GeminiWebManager::new()),
            gemini_web_ext: Arc::new(GeminiWebExtHub::new()),
            plugins,
            approvals: Arc::new(ApprovalManager::new()),
            tool_pins,
            transfer,
            port_previews,
            expose,
            fs_undo,
            hot_reload,
            rate_limiter: Arc::new(RateLimiter::new()),
            inflight: Arc::new(InflightTracker::new()),
            cooldowns: Arc::new(CooldownTracker::new()),
            wire_diag: Arc::new(WireDiagnosticSentinel::new()),
            ui_cache: Arc::new(UiElementCache::new()),
            read_files: RwLock::new(HashMap::new()),
            read_files_seq: AtomicU64::new(1),
            file_locks: StdMutex::new(HashMap::new()),
            thread_locks: StdMutex::new(HashMap::new()),
            magpie_models_cache: AsyncMutex::new(None),
            audit_tx,
            magpie_cancel_tx,
            admin_sessions: RwLock::new(HashMap::new()),
            oauth_codes: RwLock::new(HashMap::new()),
            oauth_device_codes: RwLock::new(HashMap::new()),
            mcp_sessions: RwLock::new(HashMap::new()),
            default_client,
            started_at: Utc::now(),
            active_bind,
            last_public_origin: StdMutex::new(None),
        })
    }

    /// Directory for generated OS sandbox profiles (`seatbelt-*.sb`, `srt-settings-*.json`).
    pub fn sandbox_profiles_dir(&self) -> PathBuf {
        self.config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("sandbox_profiles")
    }

    /// Synchronize the built-in loopback outbound proxy and upstream sandbox runtime snapshot
    /// with the latest `cfg.security.sandbox` configuration.
    pub async fn sync_sandbox_runtime(
        self: &Arc<Self>,
    ) -> anyhow::Result<Option<std::net::SocketAddr>> {
        let sandbox_cfg = self.config.read().await.security.sandbox.clone();
        let addr = self
            .sandbox_proxy
            .sync_with_config(Arc::clone(self), &sandbox_cfg.outbound_proxy)
            .await?;
        self.upstream_pool
            .set_sandbox_runtime(sandbox_cfg, self.sandbox_profiles_dir(), addr)
            .await;
        Ok(addr)
    }

    /// Obtain an exclusive per-file async mutex keyed by normalized absolute path.
    pub fn file_lock(&self, abs_path: &Path) -> Arc<AsyncMutex<()>> {
        let key = PathBuf::from(crate::config::normalize_display_path(
            &abs_path.to_string_lossy(),
        ));
        let mut map = self.file_locks.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 1024 && !map.contains_key(&key) {
            map.retain(|_, v| Arc::strong_count(v) > 1);
        }
        Arc::clone(
            map.entry(key)
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }

    /// Obtain an exclusive per-thread async mutex keyed by `continuation_id` to prevent concurrent
    /// `model_ask` calls on the same worker thread from overwriting each other's message history.
    pub fn thread_lock(&self, thread_id: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.thread_locks.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 1024 && !map.contains_key(thread_id) {
            map.retain(|_, v| Arc::strong_count(v) > 1);
        }
        Arc::clone(
            map.entry(thread_id.to_string())
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }

    /// Unified single source of truth for Magpie availability across AI Chat, MCP model_* tools,
    /// Ops Toolbox, Channels AI summaries, Project Vision, and Plugin Bridge.
    pub async fn is_magpie_enabled(&self) -> bool {
        let cfg_enabled = self.config.read().await.magpie.enabled;
        cfg_enabled
            && self
                .plugins
                .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
                .await
    }

    /// Best-effort cached fetch of Magpie `/v1/models` (5-minute TTL per base_url) for pricing lookup.
    pub async fn get_magpie_models_cached(
        &self,
        cfg: &crate::config::MagpieConfig,
    ) -> Vec<crate::magpie::MagpieModelInfo> {
        let now = Utc::now();
        let base_key = cfg.base_url.trim().trim_end_matches('/').to_string();
        {
            let guard = self.magpie_models_cache.lock().await;
            if let Some((fetched_at, cached_base, models)) = guard.as_ref() {
                if *cached_base == base_key && (now - *fetched_at).num_seconds() < 300 {
                    return models.clone();
                }
            }
        }
        let mut probe_cfg = cfg.clone();
        probe_cfg.allowed_models.clear();
        match crate::magpie::list_models(&probe_cfg).await {
            Ok(models) => {
                let mut guard = self.magpie_models_cache.lock().await;
                *guard = Some((Utc::now(), base_key, models.clone()));
                models
            }
            Err(_) => {
                let guard = self.magpie_models_cache.lock().await;
                guard
                    .as_ref()
                    .map(|(_, _, m)| m.clone())
                    .unwrap_or_default()
            }
        }
    }

    /// Directory under state folder where full oversized command/search outputs are spooled.
    pub fn logs_dir(&self) -> PathBuf {
        self.config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("logs")
    }

    pub async fn mark_file_read(&self, token_name: &str, abs_path: &std::path::Path) {
        const MAX_READ_FILES: usize = 50_000;
        let key = format!(
            "{}:{}",
            token_name,
            crate::config::normalize_display_path(&abs_path.to_string_lossy())
        );
        let seq = self.read_files_seq.fetch_add(1, AtomicOrdering::Relaxed);
        let mut map = self.read_files.write().await;
        if map.len() >= MAX_READ_FILES && !map.contains_key(&key) {
            // Evict oldest 20% entries instead of wiping all active sessions' read history
            let mut entries: Vec<(String, u64)> =
                map.iter().map(|(k, &v)| (k.clone(), v)).collect();
            entries.sort_unstable_by_key(|(_, s)| *s);
            for (old_key, _) in entries.into_iter().take(MAX_READ_FILES / 5) {
                map.remove(&old_key);
            }
        }
        map.insert(key, seq);
    }

    pub async fn has_read_file(&self, token_name: &str, abs_path: &std::path::Path) -> bool {
        let key = format!(
            "{}:{}",
            token_name,
            crate::config::normalize_display_path(&abs_path.to_string_lossy())
        );
        self.read_files.read().await.contains_key(&key)
    }

    /// Touch an MCP session ID (sliding TTL) or auto-renew/create it if missing or expired.
    /// Returns `true` if the session was newly created or renewed after expiry.
    pub async fn touch_or_renew_mcp_session(&self, session_id: &str, ttl_secs: u64) -> bool {
        const MAX_MCP_SESSIONS: usize = 10_000;
        let now = Utc::now();
        let effective_ttl_secs = ttl_secs.max(60) as i64;
        // Fast path under shared read lock: skip exclusive write lock if expiry was refreshed < 30s ago
        let skip_threshold = now + chrono::Duration::seconds((effective_ttl_secs - 30).max(30));
        {
            let sessions = self.mcp_sessions.read().await;
            if let Some(exp) = sessions.get(session_id) {
                if *exp > skip_threshold {
                    return false;
                }
            }
        }

        let ttl = chrono::Duration::seconds(effective_ttl_secs);
        let mut sessions = self.mcp_sessions.write().await;
        let was_missing_or_expired = match sessions.get(session_id) {
            Some(exp) => *exp <= now,
            None => true,
        };
        if !sessions.contains_key(session_id) && sessions.len() >= MAX_MCP_SESSIONS {
            sessions.retain(|_, exp| *exp > now);
            if sessions.len() >= MAX_MCP_SESSIONS {
                if let Some(oldest_key) = sessions
                    .iter()
                    .min_by_key(|(_, exp)| *exp)
                    .map(|(k, _)| k.clone())
                {
                    sessions.remove(&oldest_key);
                }
            }
        }
        sessions.insert(session_id.to_string(), now + ttl);
        was_missing_or_expired
    }

    /// Remove expired MCP sessions from memory.
    pub async fn reap_expired_mcp_sessions(&self) {
        let now = Utc::now();
        self.mcp_sessions.write().await.retain(|_, exp| *exp > now);
    }

    pub async fn persist_config(&self) -> anyhow::Result<()> {
        let cfg = self.config.read().await.clone();
        cfg.save(&self.config_path)?;
        self.hot_reload.record_self_save(&self.config_path);
        Ok(())
    }

    pub async fn trigger_kill_switch(&self, enable: bool) -> anyhow::Result<usize> {
        {
            let mut cfg = self.config.write().await;
            cfg.security.kill_switch = enable;
        }
        self.persist_config().await?;
        let killed = if enable {
            let _ = self.magpie_cancel_tx.send(());
            let _ = self.inflight.cancel_all();
            let _ = self.search_pool.clear_all().await;
            let _ = self.node_hub.disconnect_all().await;
            let p = self.proc_pool.kill_all().await;
            let t = self.term_pool.kill_all().await;
            let u = self.upstream_pool.shutdown_all_stdio().await;
            p + t + u
        } else {
            0
        };
        Ok(killed)
    }

    pub async fn revoke_all_sessions(
        &self,
        revoke_oauth_tokens: bool,
    ) -> anyhow::Result<RevokeAllReport> {
        let _ = self.magpie_cancel_tx.send(());
        let cancelled_inflight = self.inflight.cancel_all();
        let p = self.proc_pool.kill_all().await;
        let t = self.term_pool.kill_all().await;
        let u = self.upstream_pool.shutdown_all_stdio().await;
        let cleared_searches = self.search_pool.clear_all().await;
        let disconnected_nodes = self.node_hub.disconnect_all().await;

        let cleared_mcp_sessions = {
            let mut m = self.mcp_sessions.write().await;
            let c = m.len();
            m.clear();
            c
        };
        self.oauth_codes.write().await.clear();
        self.oauth_device_codes.write().await.clear();

        let mut revoked_oauth_tokens = 0;
        if revoke_oauth_tokens {
            {
                let mut cfg = self.config.write().await;
                for tok in &mut cfg.tokens {
                    if !tok.revoked
                        && (tok.name.starts_with("oauth:") || tok.name.starts_with("device:"))
                    {
                        tok.revoked = true;
                        revoked_oauth_tokens += 1;
                    }
                }
            }
            if revoked_oauth_tokens > 0 {
                self.persist_config().await?;
            }
        }

        Ok(RevokeAllReport {
            cancelled_inflight,
            killed_processes: p + t + u,
            cleared_mcp_sessions,
            cleared_searches,
            disconnected_nodes,
            revoked_oauth_tokens,
        })
    }

    pub fn emit_audit(&self, rec: AuditLogRecord) {
        let _ = self.audit_tx.send(rec);
    }
}

/// Shared pooled HTTP client for general outbound requests (reuses TLS root certs and TCP keep-alive pool).
/// Enforces SSRF redirect-hop checks so no redirect chain can pivot into loopback or private IPs.
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
            .dns_resolver(Arc::new(crate::security::SsrfSafeDnsResolver))
            .pool_max_idle_per_host(16)
            .tcp_keepalive(std::time::Duration::from_secs(60))
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    attempt.error("too many redirects")
                } else if let Err(e) =
                    crate::security::validate_outbound_url(attempt.url().as_str(), false)
                {
                    attempt.error(e.to_string())
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Shared pooled HTTP client with redirects disabled (for SSRF-sensitive webhooks and diagnostics).
pub fn shared_no_redirect_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
            .dns_resolver(Arc::new(crate::security::SsrfSafeDnsResolver))
            .pool_max_idle_per_host(16)
            .tcp_keepalive(std::time::Duration::from_secs(60))
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Shared pooled HTTP client with redirects disabled and standard OS DNS resolution,
/// intended strictly for admin-configured local/LAN/Tailscale endpoints (e.g. OneBot 11,
/// local REST bridges, and `doctor --public-url`).
pub fn shared_local_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
            .pool_max_idle_per_host(16)
            .tcp_keepalive(std::time::Duration::from_secs(60))
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Shared loopback-only HTTP client (`no_proxy` + no redirects) for `local_http_probe` and local bridges.
pub fn shared_loopback_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
            .no_proxy()
            .pool_max_idle_per_host(8)
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Fast, shared CPU + memory snapshot (`<2 ms` on Windows) that reuses a single `sysinfo::System`
/// instance instead of enumerating all OS processes/WMI twice via `System::new_all()` + `refresh_all()`.
pub fn refresh_fast_cpu_and_memory() -> (usize, f32, u64, u64, u64, u64) {
    static SYS: OnceLock<StdMutex<sysinfo::System>> = OnceLock::new();
    let mutex = SYS.get_or_init(|| {
        let mut s = sysinfo::System::new();
        s.refresh_cpu_usage();
        s.refresh_memory();
        StdMutex::new(s)
    });
    let mut sys = mutex.lock().unwrap_or_else(|e| e.into_inner());
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    (
        sys.cpus().len(),
        sys.global_cpu_usage(),
        sys.total_memory(),
        sys.used_memory(),
        sys.total_swap(),
        sys.used_swap(),
    )
}
