use crate::config::AppConfig;
use crate::state::AppState;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// Poll interval for external `config.toml` edits.
pub const WATCH_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Debounce delay after detecting a file hash change before applying hot reload.
pub const WATCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Serialize)]
pub struct HotReloadStatus {
    pub reload_count: u64,
    pub last_reload_at: Option<DateTime<Utc>>,
    pub last_reload_source: Option<String>,
    pub last_error: Option<String>,
    pub last_warnings: Vec<String>,
    pub last_changed_sections: Vec<String>,
    pub restart_required: bool,
    pub restart_reasons: Vec<String>,
    pub last_known_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotReloadOutcome {
    pub reloaded: bool,
    pub unchanged: bool,
    pub source: String,
    pub changed_sections: Vec<String>,
    pub warnings: Vec<String>,
    pub restart_required: bool,
    pub restart_reasons: Vec<String>,
    pub error: Option<String>,
    pub status: HotReloadStatus,
}

#[derive(Debug, Default)]
struct HotReloadRuntime {
    last_known_sha256: Option<String>,
    last_known_mtime: Option<SystemTime>,
    last_known_len: Option<u64>,
    reload_count: u64,
    last_reload_at: Option<DateTime<Utc>>,
    last_reload_source: Option<String>,
    last_error: Option<String>,
    last_warnings: Vec<String>,
    last_changed_sections: Vec<String>,
    restart_required: bool,
    restart_reasons: Vec<String>,
}

pub struct HotReloadManager {
    runtime: Mutex<HotReloadRuntime>,
}

impl HotReloadManager {
    pub fn new(config_path: &Path) -> Self {
        let (mtime, len, sha) = read_file_fingerprint(config_path).unwrap_or((None, None, None));
        Self {
            runtime: Mutex::new(HotReloadRuntime {
                last_known_sha256: sha,
                last_known_mtime: mtime,
                last_known_len: len,
                ..Default::default()
            }),
        }
    }

    /// Record a self-initiated save (e.g. from Web UI `persist_config`) so the background watcher
    /// does not trigger a duplicate hot reload for our own write.
    pub fn record_self_save(&self, config_path: &Path) {
        if let Ok((mtime, len, sha)) = read_file_fingerprint(config_path) {
            if let Ok(mut rt) = self.runtime.lock() {
                rt.last_known_mtime = mtime;
                rt.last_known_len = len;
                rt.last_known_sha256 = sha;
            }
        }
    }

    /// Check whether `config.toml` has an external modification compared to the last known fingerprint.
    /// Returns `Some(new_sha256)` if modified, `None` if unchanged or unreadable.
    pub fn detect_external_change(&self, config_path: &Path) -> Option<String> {
        let meta = std::fs::metadata(config_path).ok()?;
        let mtime = meta.modified().ok();
        let len = Some(meta.len());
        let (known_mtime, known_len, known_sha) = {
            let rt = self.runtime.lock().ok()?;
            (
                rt.last_known_mtime,
                rt.last_known_len,
                rt.last_known_sha256.clone(),
            )
        };
        if known_mtime.is_some() && mtime == known_mtime && len == known_len && known_sha.is_some()
        {
            return None;
        }
        let sha = hash_file_sha256(config_path).ok()?;
        if known_sha.as_deref() == Some(sha.as_str()) {
            if let Ok(mut rt) = self.runtime.lock() {
                rt.last_known_mtime = mtime;
                rt.last_known_len = len;
            }
            return None;
        }
        Some(sha)
    }

    pub fn status(&self) -> HotReloadStatus {
        let rt = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
        HotReloadStatus {
            reload_count: rt.reload_count,
            last_reload_at: rt.last_reload_at,
            last_reload_source: rt.last_reload_source.clone(),
            last_error: rt.last_error.clone(),
            last_warnings: rt.last_warnings.clone(),
            last_changed_sections: rt.last_changed_sections.clone(),
            restart_required: rt.restart_required,
            restart_reasons: rt.restart_reasons.clone(),
            last_known_sha256: rt.last_known_sha256.clone(),
        }
    }
}

fn hash_file_sha256(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

fn read_file_fingerprint(
    path: &Path,
) -> anyhow::Result<(Option<SystemTime>, Option<u64>, Option<String>)> {
    if !path.is_file() {
        return Ok((None, None, None));
    }
    let meta = std::fs::metadata(path).ok();
    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
    let len = meta.as_ref().map(|m| m.len());
    let sha = hash_file_sha256(path).ok();
    Ok((mtime, len, sha))
}

fn is_loopback_bind(bind: &str) -> bool {
    let host = bind
        .trim()
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

fn is_valid_bind_addr(bind: &str) -> bool {
    if bind.parse::<SocketAddr>().is_ok() {
        return true;
    }
    if let Some((host, port_str)) = bind.rsplit_once(':') {
        let host_clean = host.trim();
        if !host_clean.is_empty()
            && !host_clean.contains(char::is_whitespace)
            && port_str.parse::<u16>().map(|p| p > 0).unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// Fail-closed validation for hot-reloaded configuration (reusing `check-config` rules).
/// Returns `Ok(warnings)` if valid and safe to swap into memory, or `Err(reason)` to abort reload.
pub fn validate_config_for_reload(cfg: &AppConfig) -> Result<Vec<String>, String> {
    let bind_trimmed = cfg.server.bind.trim();
    if bind_trimmed.is_empty() {
        return Err("server.bind 不能为空".to_string());
    }
    if !is_valid_bind_addr(bind_trimmed) {
        return Err(format!(
            "server.bind '{}' 不是合法的 Host:Port 监听地址",
            bind_trimmed
        ));
    }

    if let Some(icon) = cfg
        .server
        .mcp_icon_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        crate::web::validate_mcp_icon_url(icon)?;
    }

    let mut ws_names = HashSet::new();
    for ws in &cfg.workspaces {
        let name = ws.name.trim();
        if name.is_empty() {
            return Err("存在空名称的工作区（workspace.name 不能为空）".to_string());
        }
        if ws.path.trim().is_empty() {
            return Err(format!("工作区 '{}' 的 path 不能为空", name));
        }
        if !ws_names.insert(name.to_ascii_lowercase()) {
            return Err(format!("工作区名称重复：'{}'", name));
        }
    }

    let mut policy_ids = HashSet::new();
    for p in &cfg.policies {
        let pid = p.id.trim();
        if pid.is_empty() {
            return Err("存在空 ID 的安全策略（policy.id 不能为空）".to_string());
        }
        if !policy_ids.insert(pid.to_ascii_lowercase()) {
            return Err(format!("安全策略 ID 重复：'{}'", pid));
        }
    }
    if !policy_ids.is_empty() {
        for tok in &cfg.tokens {
            let pid = tok.policy_id.trim();
            if !pid.is_empty() && !policy_ids.contains(&pid.to_ascii_lowercase()) {
                return Err(format!(
                    "令牌 '{}' 引用了不存在的安全策略 '{}'",
                    tok.name, pid
                ));
            }
        }
    }

    let mut warnings = Vec::new();
    if !is_loopback_bind(bind_trimmed)
        && cfg.server.allowed_hosts.is_empty()
        && cfg.security.ip_whitelist.is_empty()
    {
        warnings.push(format!(
            "server.bind='{}' 为非本机监听且未配置 allowed_hosts 或 ip_whitelist",
            bind_trimmed
        ));
    }
    for ws in &cfg.workspaces {
        if !Path::new(&ws.path).exists() {
            warnings.push(format!("工作区 '{}' 路径当前不存在：{}", ws.name, ws.path));
        }
    }
    if cfg.tokens.iter().all(|t| t.revoked) && cfg.oauth_clients.is_empty() {
        warnings.push("当前没有活跃的 Bearer 令牌或 OAuth 客户端".to_string());
    }

    Ok(warnings)
}

fn json_changed<T: Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_value(a).ok() != serde_json::to_value(b).ok()
}

/// Compute which top-level config sections changed between `old` and `new`.
pub fn diff_config_sections(old: &AppConfig, new: &AppConfig) -> Vec<String> {
    let mut changed = Vec::new();
    if json_changed(&old.server, &new.server) {
        changed.push("server".to_string());
    }
    if json_changed(&old.admin, &new.admin) {
        changed.push("admin".to_string());
    }
    if json_changed(&old.security, &new.security) {
        changed.push("security".to_string());
    }
    if json_changed(&old.policies, &new.policies) {
        changed.push("policies".to_string());
    }
    if json_changed(&old.workspaces, &new.workspaces) {
        changed.push("workspaces".to_string());
    }
    if json_changed(&old.tokens, &new.tokens) {
        changed.push("tokens".to_string());
    }
    if json_changed(&old.oauth_clients, &new.oauth_clients) {
        changed.push("oauth_clients".to_string());
    }
    if json_changed(&old.skills, &new.skills) {
        changed.push("skills".to_string());
    }
    if json_changed(&old.upstreams, &new.upstreams) {
        changed.push("upstreams".to_string());
    }
    if json_changed(&old.tool_groups, &new.tool_groups) {
        changed.push("tool_groups".to_string());
    }
    if json_changed(&old.rest_bridges, &new.rest_bridges) {
        changed.push("rest_bridges".to_string());
    }
    if json_changed(&old.tunnel, &new.tunnel) {
        changed.push("tunnel".to_string());
    }
    if json_changed(&old.quick_phrases, &new.quick_phrases) {
        changed.push("quick_phrases".to_string());
    }
    if json_changed(&old.magpie, &new.magpie) {
        changed.push("magpie".to_string());
    }
    if json_changed(&old.rustxng, &new.rustxng) {
        changed.push("rustxng".to_string());
    }
    if json_changed(&old.transfer, &new.transfer) {
        changed.push("transfer".to_string());
    }
    if json_changed(&old.ops_toolbox, &new.ops_toolbox) {
        changed.push("ops_toolbox".to_string());
    }
    if json_changed(&old.channels, &new.channels) {
        changed.push("channels".to_string());
    }
    if json_changed(&old.gemini_api, &new.gemini_api) {
        changed.push("gemini_api".to_string());
    }
    if json_changed(&old.gemini_web, &new.gemini_web) {
        changed.push("gemini_web".to_string());
    }
    changed
}

/// Atomically reload `state.config_path` into memory without restarting the HTTP listener or tunnel.
/// Fail-closed: any parse or validation failure preserves the previous in-memory configuration.
pub async fn reload_now(state: &Arc<AppState>, source: &str) -> HotReloadOutcome {
    let started = Instant::now();
    let config_path = state.config_path.clone();

    let (mtime, file_len, file_sha) = match read_file_fingerprint(&config_path) {
        Ok((m, l, Some(s))) => (m, l, s),
        Ok((_, _, None)) => {
            let err = format!("配置文件不存在或不可读：{}", config_path.display());
            return record_reload_error(state, source, err, started).await;
        }
        Err(e) => {
            let err = format!("读取配置文件失败：{}", e);
            return record_reload_error(state, source, err, started).await;
        }
    };

    let new_cfg = match AppConfig::load(&config_path) {
        Ok(c) => c,
        Err(e) => {
            let err = format!("TOML 解析失败（已保留旧配置）：{}", e);
            return record_reload_error(state, source, err, started).await;
        }
    };

    let warnings = match validate_config_for_reload(&new_cfg) {
        Ok(w) => w,
        Err(reason) => {
            let err = format!("配置校验未通过（已保留旧配置）：{}", reason);
            return record_reload_error(state, source, err, started).await;
        }
    };

    let (changed_sections, magpie_changed, upstreams_changed) = {
        let mut cfg_guard = state.config.write().await;
        let sections = diff_config_sections(&cfg_guard, &new_cfg);
        let magpie_diff = sections.iter().any(|s| s == "magpie");
        let upstreams_diff = sections.iter().any(|s| s == "upstreams");
        *cfg_guard = new_cfg.clone();
        (sections, magpie_diff, upstreams_diff)
    };

    let mut restart_reasons = Vec::new();
    if new_cfg.server.bind.trim() != state.active_bind.trim() {
        restart_reasons.push(format!(
            "server.bind 已从 '{}' 变更为 '{}'（当前监听保持不断线，需重启服务生效）",
            state.active_bind.trim(),
            new_cfg.server.bind.trim()
        ));
    }
    let restart_required = !restart_reasons.is_empty();

    if magpie_changed {
        let mut cache = state.magpie_models_cache.lock().await;
        *cache = None;
        if state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
            .await
            != new_cfg.magpie.enabled
        {
            let _ = state
                .plugins
                .set_enabled(
                    crate::plugins::BUILTIN_MAGPIE_GATEWAY,
                    new_cfg.magpie.enabled,
                )
                .await;
        }
    }
    if upstreams_changed {
        let upstreams = new_cfg.upstreams.clone();
        let pool = Arc::clone(&state.upstream_pool);
        tokio::spawn(async move {
            pool.refresh_all(&upstreams).await;
        });
    }

    let now = Utc::now();
    let unchanged = changed_sections.is_empty();
    let status = {
        let mut rt = state
            .hot_reload
            .runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        rt.last_known_mtime = mtime;
        rt.last_known_len = file_len;
        rt.last_known_sha256 = Some(file_sha);
        rt.reload_count = rt.reload_count.saturating_add(1);
        rt.last_reload_at = Some(now);
        rt.last_reload_source = Some(source.to_string());
        rt.last_error = None;
        rt.last_warnings = warnings.clone();
        rt.last_changed_sections = changed_sections.clone();
        rt.restart_required = restart_required;
        rt.restart_reasons = restart_reasons.clone();
        HotReloadStatus {
            reload_count: rt.reload_count,
            last_reload_at: rt.last_reload_at,
            last_reload_source: rt.last_reload_source.clone(),
            last_error: None,
            last_warnings: rt.last_warnings.clone(),
            last_changed_sections: rt.last_changed_sections.clone(),
            restart_required: rt.restart_required,
            restart_reasons: rt.restart_reasons.clone(),
            last_known_sha256: rt.last_known_sha256.clone(),
        }
    };

    let summary = format!(
        "source={} sections={:?} restart_required={} warnings={}",
        source,
        changed_sections,
        restart_required,
        warnings.len()
    );
    tracing::info!(
        source = source,
        changed_sections = ?changed_sections,
        restart_required = restart_required,
        warnings = warnings.len(),
        "Hot-reloaded config.toml without interrupting listener or tunnel"
    );
    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            source,
            "127.0.0.1",
            "",
            "",
            "",
            "config_hot_reload",
            &summary,
            started.elapsed().as_millis() as i64,
            "ok",
            None,
        )
        .await
    {
        state.emit_audit(rec);
    }

    HotReloadOutcome {
        reloaded: true,
        unchanged,
        source: source.to_string(),
        changed_sections,
        warnings,
        restart_required,
        restart_reasons,
        error: None,
        status,
    }
}

async fn record_reload_error(
    state: &Arc<AppState>,
    source: &str,
    err: String,
    started: Instant,
) -> HotReloadOutcome {
    tracing::warn!(source = source, error = %err, "Config hot reload rejected (fail-closed)");
    // Update last_known_sha256 so the watcher does not spam errors every 2s for the same broken file;
    // the next edit to config.toml will have a new hash and re-trigger reload automatically.
    let (mtime, len, sha) = read_file_fingerprint(&state.config_path).unwrap_or((None, None, None));
    let status = {
        let mut rt = state
            .hot_reload
            .runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if mtime.is_some() {
            rt.last_known_mtime = mtime;
        }
        if len.is_some() {
            rt.last_known_len = len;
        }
        if sha.is_some() {
            rt.last_known_sha256 = sha;
        }
        rt.last_error = Some(err.clone());
        rt.last_reload_source = Some(source.to_string());
        HotReloadStatus {
            reload_count: rt.reload_count,
            last_reload_at: rt.last_reload_at,
            last_reload_source: rt.last_reload_source.clone(),
            last_error: rt.last_error.clone(),
            last_warnings: rt.last_warnings.clone(),
            last_changed_sections: rt.last_changed_sections.clone(),
            restart_required: rt.restart_required,
            restart_reasons: rt.restart_reasons.clone(),
            last_known_sha256: rt.last_known_sha256.clone(),
        }
    };

    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            source,
            "127.0.0.1",
            "",
            "",
            "",
            "config_hot_reload",
            &format!("source={}", source),
            started.elapsed().as_millis() as i64,
            "error",
            Some(&err),
        )
        .await
    {
        state.emit_audit(rec);
    }

    HotReloadOutcome {
        reloaded: false,
        unchanged: false,
        source: source.to_string(),
        changed_sections: Vec::new(),
        warnings: Vec::new(),
        restart_required: status.restart_required,
        restart_reasons: status.restart_reasons.clone(),
        error: Some(err),
        status,
    }
}

/// Spawn the background `config.toml` watcher (2s poll + 500ms debounce).
pub fn spawn_config_watcher(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(WATCH_POLL_INTERVAL);
        // Skip immediate initial tick since config was just loaded at startup.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if let Some(_pending_sha) = state.hot_reload.detect_external_change(&state.config_path)
            {
                tokio::time::sleep(WATCH_DEBOUNCE_DELAY).await;
                if state
                    .hot_reload
                    .detect_external_change(&state.config_path)
                    .is_some()
                {
                    let _ = reload_now(&state, "auto_watch").await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{WorkspaceConfig, WorkspacePermission};
    use crate::db::Database;

    #[tokio::test]
    async fn test_hot_reload_applies_valid_edits_and_fails_closed_on_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let cfg = AppConfig::new_default("admin123", "tok-hr", dir.path());
        cfg.save(&cfg_path).unwrap();

        let db = Arc::new(Database::open(&dir.path().join("hr.db")).unwrap());
        let state = AppState::new(cfg_path.clone(), cfg.clone(), db);

        // 1. Self-save via persist_config should NOT be detected as an external change
        {
            let mut g = state.config.write().await;
            g.server.mcp_title = Some("UI Saved Title".to_string());
        }
        state.persist_config().await.unwrap();
        assert!(
            state.hot_reload.detect_external_change(&cfg_path).is_none(),
            "persist_config must suppress self-triggered hot reload"
        );

        // 2. External edit adding a workspace & changing server.bind
        let mut edited = AppConfig::load(&cfg_path).unwrap();
        edited.workspaces.push(WorkspaceConfig {
            name: "hot_ws".to_string(),
            path: dir.path().to_string_lossy().to_string(),
            permission: WorkspacePermission::Rw,
            aliases: vec!["hw".to_string()],
            description: "Hot reloaded workspace".to_string(),
        });
        edited.server.bind = "127.0.0.1:9898".to_string();
        edited.save(&cfg_path).unwrap();

        assert!(state.hot_reload.detect_external_change(&cfg_path).is_some());
        let out = reload_now(&state, "auto_watch").await;
        assert!(out.reloaded);
        assert!(out.error.is_none());
        assert!(out.changed_sections.contains(&"workspaces".to_string()));
        assert!(out.changed_sections.contains(&"server".to_string()));
        assert!(out.restart_required);
        assert!(!out.restart_reasons.is_empty());
        assert_eq!(state.config.read().await.workspaces.len(), 2);

        // 3. Broken TOML syntax must fail-closed and preserve existing in-memory config
        std::fs::write(&cfg_path, "this is = [not valid toml").unwrap();
        let bad = reload_now(&state, "admin_api").await;
        assert!(!bad.reloaded);
        assert!(bad.error.is_some());
        assert_eq!(
            state.config.read().await.workspaces.len(),
            2,
            "previous valid config must remain active on syntax error"
        );

        // 4. Semantically invalid config (token referencing unknown policy) must fail-closed
        let mut bad_policy = edited.clone();
        bad_policy.tokens[0].policy_id = "nonexistent_policy".to_string();
        bad_policy.save(&cfg_path).unwrap();
        let bad2 = reload_now(&state, "admin_api").await;
        assert!(!bad2.reloaded);
        assert!(bad2
            .error
            .as_deref()
            .unwrap_or("")
            .contains("不存在的安全策略"));
        assert_eq!(
            state.config.read().await.tokens[0].policy_id,
            cfg.tokens[0].policy_id
        );
    }
}
