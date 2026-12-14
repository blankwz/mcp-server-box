use crate::config::AppConfig;
use crate::db::{AuditLogRecord, Database};
use crate::proc_pool::ProcessPool;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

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

#[derive(Debug, Clone)]
pub struct OAuthRefreshRecord {
    pub client_id: String,
    pub client_name: String,
    pub policy_id: String,
    pub allowed_workspaces: Vec<String>,
    pub expires_at: DateTime<Utc>,
}

pub struct AppState {
    pub config_path: PathBuf,
    pub config: RwLock<AppConfig>,
    pub db: Arc<Database>,
    pub proc_pool: Arc<ProcessPool>,
    pub audit_tx: broadcast::Sender<AuditLogRecord>,
    pub admin_sessions: RwLock<HashMap<String, DateTime<Utc>>>,
    pub oauth_codes: RwLock<HashMap<String, OAuthAuthCode>>,
    pub oauth_refresh_tokens: RwLock<HashMap<String, OAuthRefreshRecord>>,
    pub started_at: DateTime<Utc>,
}

impl AppState {
    pub fn new(config_path: PathBuf, config: AppConfig, db: Arc<Database>) -> Arc<Self> {
        let (audit_tx, _) = broadcast::channel(256);
        Arc::new(Self {
            config_path,
            config: RwLock::new(config),
            db,
            proc_pool: Arc::new(ProcessPool::new()),
            audit_tx,
            admin_sessions: RwLock::new(HashMap::new()),
            oauth_codes: RwLock::new(HashMap::new()),
            oauth_refresh_tokens: RwLock::new(HashMap::new()),
            started_at: Utc::now(),
        })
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
            self.proc_pool.kill_all().await
        } else {
            0
        };
        Ok(killed)
    }

    pub fn emit_audit(&self, rec: AuditLogRecord) {
        let _ = self.audit_tx.send(rec);
    }
}
