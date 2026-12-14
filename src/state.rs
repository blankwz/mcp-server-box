use crate::config::AppConfig;
use crate::db::{AuditLogRecord, Database};
use crate::proc_pool::ProcessPool;
use crate::security::AuthenticatedClient;
use crate::term_pool::TerminalPool;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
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

pub struct AppState {
    pub config_path: PathBuf,
    pub config: RwLock<AppConfig>,
    pub db: Arc<Database>,
    pub proc_pool: Arc<ProcessPool>,
    pub term_pool: Arc<TerminalPool>,
    pub read_files: RwLock<HashSet<String>>,
    pub file_locks: StdMutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
    pub audit_tx: broadcast::Sender<AuditLogRecord>,
    pub admin_sessions: RwLock<HashMap<String, DateTime<Utc>>>,
    pub oauth_codes: RwLock<HashMap<String, OAuthAuthCode>>,
    pub default_client: Option<AuthenticatedClient>,
    pub started_at: DateTime<Utc>,
    pub active_bind: String,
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
        let active_bind = config.server.bind.clone();
        Arc::new(Self {
            config_path,
            config: RwLock::new(config),
            db,
            proc_pool: Arc::new(ProcessPool::new()),
            term_pool: Arc::new(TerminalPool::new()),
            read_files: RwLock::new(HashSet::new()),
            file_locks: StdMutex::new(HashMap::new()),
            audit_tx,
            admin_sessions: RwLock::new(HashMap::new()),
            oauth_codes: RwLock::new(HashMap::new()),
            default_client,
            started_at: Utc::now(),
            active_bind,
        })
    }

    /// Obtain an exclusive per-file async mutex keyed by normalized absolute path.
    pub fn file_lock(&self, abs_path: &Path) -> Arc<AsyncMutex<()>> {
        let key = PathBuf::from(crate::config::normalize_display_path(
            &abs_path.to_string_lossy(),
        ));
        let mut map = self.file_locks.lock().unwrap();
        Arc::clone(map.entry(key).or_insert_with(|| Arc::new(AsyncMutex::new(()))))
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
        let key = format!(
            "{}:{}",
            token_name,
            crate::config::normalize_display_path(&abs_path.to_string_lossy())
        );
        self.read_files.write().await.insert(key);
    }

    pub async fn has_read_file(&self, token_name: &str, abs_path: &std::path::Path) -> bool {
        let key = format!(
            "{}:{}",
            token_name,
            crate::config::normalize_display_path(&abs_path.to_string_lossy())
        );
        self.read_files.read().await.contains(&key)
    }

    pub async fn persist_config(&self) -> anyhow::Result<()> {
        let cfg = self.config.read().await.clone();
        cfg.save(&self.config_path)
    }

    pub async fn trigger_kill_switch(&self, enable: bool) -> anyhow::Result<usize> {
        {
            let mut cfg = self.config.write().await;
            cfg.security.kill_switch = enable;
        }
        self.persist_config().await?;
        let killed = if enable {
            let p = self.proc_pool.kill_all().await;
            let t = self.term_pool.kill_all().await;
            p + t
        } else {
            0
        };
        Ok(killed)
    }

    pub fn emit_audit(&self, rec: AuditLogRecord) {
        let _ = self.audit_tx.send(rec);
    }
}
