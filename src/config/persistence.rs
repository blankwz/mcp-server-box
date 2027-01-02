use super::*;

impl AppConfig {
    pub fn new_default(
        admin_password_plain: &str,
        initial_token_plain: &str,
        workspace_path: &Path,
    ) -> Self {
        let now = Utc::now();
        let token_prefix: String = initial_token_plain.chars().take(14).collect();
        Self {
            schema_version: CURRENT_CONFIG_SCHEMA_VERSION,
            server: ServerConfig {
                bind: default_bind(),
                db_path: default_db_path(),
                sse_keep_alive_secs: default_sse_keep_alive_secs(),
                mcp_session_ttl_secs: default_mcp_session_ttl_secs(),
                tcp_keepalive_secs: default_tcp_keepalive_secs(),
                mcp_title: None,
                mcp_icon_url: None,
                allowed_hosts: default_allowed_hosts(),
            },
            admin: AdminConfig {
                username: default_admin_username(),
                password_hash: crate::crypto::hash_password(admin_password_plain),
                session_ttl_hours: default_session_ttl_hours(),
                totp_enabled: false,
                totp_secret: None,
            },
            security: SecurityConfig {
                mode: SecurityMode::Readonly,
                kill_switch: false,
                ip_whitelist: vec![],
                max_output_bytes: default_max_output_bytes(),
                shell_timeout_secs: default_shell_timeout_secs(),
                smart_hold_secs: default_smart_hold_secs(),
                refresh_token_grace_secs: default_refresh_grace_secs(),
                blocked_command_patterns: vec![],
                redaction: crate::redaction::RedactionConfig::default(),
                approval: crate::approval::ApprovalConfig::default(),
                max_requests_per_minute: 0,
                tool_aliases: std::collections::BTreeMap::new(),
                sandbox: crate::sandbox::SandboxConfig::default(),
            },
            policies: default_policies(),
            workspaces: vec![WorkspaceConfig {
                name: "default".to_string(),
                path: normalize_display_path(&workspace_path.to_string_lossy()),
                permission: WorkspacePermission::Ro,
                description: String::new(),
                aliases: vec![],
            }],
            tokens: vec![TokenConfig {
                id: format!("tok_{}", uuid::Uuid::new_v4().simple()),
                name: "initial-client".to_string(),
                app_name: String::new(),
                account: String::new(),
                token_hash: sha256_hex(initial_token_plain),
                token_prefix,
                token_value: Some(initial_token_plain.to_string()),
                policy_id: "low".to_string(),
                created_at: now,
                expires_at: None,
                allowed_workspaces: vec![],
                ip_whitelist: vec![],
                tool_profile: String::new(),
                allow_url_token: false,
                allow_basic_auth: false,
                revoked: false,
            }],
            oauth_clients: vec![],
            skills: SkillsConfig::default(),
            upstreams: vec![],
            tool_groups: vec![],
            rest_bridges: vec![],
            tunnel: TunnelConfig::default(),
            quick_phrases: QuickPhrasesConfig::default(),
            magpie: MagpieConfig::default(),
            rustxng: RustXngConfig::default(),
            transfer: TransferConfig::default(),
            ops_toolbox: OpsToolboxConfig::default(),
            channels: ChannelsConfig::default(),
            gemini_api: GeminiApiConfig::default(),
            gemini_web: GeminiWebConfig::default(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;
        let mut cfg: Self = toml::from_str(&raw)
            .with_context(|| format!("failed to parse TOML config {}", path.display()))?;
        if cfg.policies.is_empty() {
            cfg.policies = default_policies();
        } else {
            for p in &mut cfg.policies {
                let (allow_medium, allow_exec) = match p.level.as_str() {
                    "full" => (true, true),
                    "medium" => (true, false),
                    _ => (false, false),
                };
                for (k, v) in build_tool_map(allow_medium, allow_exec) {
                    p.enabled_tools.entry(k).or_insert(v);
                }
            }
        }
        for ws in &mut cfg.workspaces {
            ws.path = normalize_display_path(&ws.path);
        }
        // Transparently decrypt at-rest secrets (backward-compatible with legacy plaintext values)
        // and detect whether any secret on disk is still unencrypted so we can auto-migrate it.
        let is_sensitive_key = |k: &str| {
            let u = k.to_ascii_uppercase();
            u.contains("KEY")
                || u.contains("SECRET")
                || u.contains("TOKEN")
                || u.contains("AUTH")
                || u.contains("PASS")
                || u.contains("COOKIE")
        };
        let mut had_plaintext_secrets = false;
        for tok in &mut cfg.tokens {
            if let Some(ref val) = tok.token_value {
                if !val.is_empty() {
                    if !val.starts_with("enc:v1:") {
                        had_plaintext_secrets = true;
                    }
                    let dec = crate::crypto::decrypt_secret(path, val);
                    if !dec.is_empty() {
                        tok.token_value = Some(dec);
                    }
                }
            }
        }
        if !cfg.security.approval.webhook_url.is_empty() {
            if !cfg.security.approval.webhook_url.starts_with("enc:v1:") {
                had_plaintext_secrets = true;
            }
            let dec = crate::crypto::decrypt_secret(path, &cfg.security.approval.webhook_url);
            if !dec.is_empty() {
                cfg.security.approval.webhook_url = dec;
            }
        }
        for up in &mut cfg.upstreams {
            if let Some(ref tok) = up.auth_token {
                if !tok.is_empty() {
                    if !tok.starts_with("enc:v1:") {
                        had_plaintext_secrets = true;
                    }
                    let dec = crate::crypto::decrypt_secret(path, tok);
                    if !dec.is_empty() {
                        up.auth_token = Some(dec);
                    }
                }
            }
            for (k, v) in &mut up.env {
                if v.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, v);
                    if !dec.is_empty() {
                        *v = dec;
                    }
                } else if !v.is_empty() && is_sensitive_key(k) {
                    had_plaintext_secrets = true;
                }
            }
        }
        for rb in &mut cfg.rest_bridges {
            for (k, v) in &mut rb.headers {
                if v.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, v);
                    if !dec.is_empty() {
                        *v = dec;
                    }
                } else if !v.is_empty() && is_sensitive_key(k) {
                    had_plaintext_secrets = true;
                }
            }
        }
        for oc in &mut cfg.oauth_clients {
            if let Some(ref sec) = oc.client_secret {
                if sec.starts_with("enc:v1:") {
                    let dec = crate::crypto::decrypt_secret(path, sec);
                    if !dec.is_empty() {
                        oc.client_secret = Some(dec);
                    }
                } else if !sec.is_empty() {
                    had_plaintext_secrets = true;
                }
            }
        }
        if cfg.magpie.api_key.starts_with("enc:v1:") {
            let dec = crate::crypto::decrypt_secret(path, &cfg.magpie.api_key);
            if !dec.is_empty() {
                cfg.magpie.api_key = dec;
            }
        } else if !cfg.magpie.api_key.is_empty() {
            had_plaintext_secrets = true;
        }
        if cfg.gemini_web.to_api_key.starts_with("enc:v1:") {
            let dec = crate::crypto::decrypt_secret(path, &cfg.gemini_web.to_api_key);
            if !dec.is_empty() {
                cfg.gemini_web.to_api_key = dec;
            }
        } else if !cfg.gemini_web.to_api_key.is_empty() {
            had_plaintext_secrets = true;
        }
        if cfg.ops_toolbox.webhook_url.starts_with("enc:v1:") {
            let dec = crate::crypto::decrypt_secret(path, &cfg.ops_toolbox.webhook_url);
            if !dec.is_empty() {
                cfg.ops_toolbox.webhook_url = dec;
            }
        } else if !cfg.ops_toolbox.webhook_url.is_empty() {
            had_plaintext_secrets = true;
        }
        if !cfg.ops_toolbox.smtp.password.is_empty()
            && !cfg.ops_toolbox.smtp.password.starts_with("enc:v1:")
        {
            had_plaintext_secrets = true;
        }
        for ch in &mut cfg.channels.items {
            if (!ch.bot_token.is_empty() && !ch.bot_token.starts_with("enc:v1:"))
                || (!ch.app_secret.is_empty() && !ch.app_secret.starts_with("enc:v1:"))
            {
                had_plaintext_secrets = true;
            }
            if ch.verify_token.starts_with("enc:v1:") {
                let dec = crate::crypto::decrypt_secret(path, &ch.verify_token);
                if !dec.is_empty() {
                    ch.verify_token = dec;
                }
            } else if !ch.verify_token.is_empty() {
                had_plaintext_secrets = true;
            }
            if ch.webhook_url.starts_with("enc:v1:") {
                let dec = crate::crypto::decrypt_secret(path, &ch.webhook_url);
                if !dec.is_empty() {
                    ch.webhook_url = dec;
                }
            } else if !ch.webhook_url.is_empty() {
                had_plaintext_secrets = true;
            }
        }

        // Automatically re-encrypt legacy plaintext secrets on disk so tokens/keys never linger in plaintext.
        if had_plaintext_secrets {
            match cfg.save(path) {
                Ok(()) => tracing::info!(
                    path = %path.display(),
                    "Migrated legacy plaintext secrets in config.toml to enc:v1 at-rest encryption"
                ),
                Err(e) => tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to auto-migrate legacy plaintext secrets in config.toml"
                ),
            }
        }

        crate::security::register_server_protected_paths(path, &cfg.resolve_db_path(path));
        Ok(cfg)
    }

    /// Find a workspace by exact name, case-insensitive name, or any configured alias.
    pub fn find_workspace(&self, query: &str) -> Option<&WorkspaceConfig> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        if let Some(ws) = self.workspaces.iter().find(|w| w.name == q) {
            return Some(ws);
        }
        let q_lower = q.to_lowercase();
        if let Some(ws) = self
            .workspaces
            .iter()
            .find(|w| w.name.to_lowercase() == q_lower)
        {
            return Some(ws);
        }
        self.workspaces.iter().find(|w| {
            w.aliases
                .iter()
                .any(|a| a.trim().eq_ignore_ascii_case(q) || a.trim().to_lowercase() == q_lower)
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut to_save = self.clone();
        // Backup-before-migration: if an existing on-disk config has an older schema_version
        // (or none), preserve an untouched `.bak.<timestamp>` copy before upgrading.
        let _ = backup_config_before_migration(path, CURRENT_CONFIG_SCHEMA_VERSION);
        to_save.schema_version = CURRENT_CONFIG_SCHEMA_VERSION;
        for tok in &mut to_save.tokens {
            if let Some(ref val) = tok.token_value {
                if !val.is_empty() {
                    tok.token_value = Some(crate::crypto::encrypt_secret(path, val));
                }
            }
        }
        if !to_save.security.approval.webhook_url.is_empty() {
            to_save.security.approval.webhook_url =
                crate::crypto::encrypt_secret(path, &to_save.security.approval.webhook_url);
        }
        let is_sensitive_key = |k: &str| {
            let u = k.to_ascii_uppercase();
            u.contains("KEY")
                || u.contains("SECRET")
                || u.contains("TOKEN")
                || u.contains("AUTH")
                || u.contains("PASS")
                || u.contains("COOKIE")
        };
        for up in &mut to_save.upstreams {
            if let Some(ref tok) = up.auth_token {
                if !tok.is_empty() {
                    up.auth_token = Some(crate::crypto::encrypt_secret(path, tok));
                }
            }
            for (k, v) in &mut up.env {
                if !v.is_empty() && is_sensitive_key(k) {
                    *v = crate::crypto::encrypt_secret(path, v);
                }
            }
        }
        for rb in &mut to_save.rest_bridges {
            for (k, v) in &mut rb.headers {
                if !v.is_empty() && is_sensitive_key(k) {
                    *v = crate::crypto::encrypt_secret(path, v);
                }
            }
        }
        for oc in &mut to_save.oauth_clients {
            if let Some(ref sec) = oc.client_secret {
                if !sec.is_empty() {
                    oc.client_secret = Some(crate::crypto::encrypt_secret(path, sec));
                }
            }
        }
        if !to_save.magpie.api_key.is_empty() {
            to_save.magpie.api_key = crate::crypto::encrypt_secret(path, &to_save.magpie.api_key);
        }
        if !to_save.gemini_web.to_api_key.is_empty() {
            to_save.gemini_web.to_api_key =
                crate::crypto::encrypt_secret(path, &to_save.gemini_web.to_api_key);
        }
        if !to_save.ops_toolbox.webhook_url.is_empty() {
            to_save.ops_toolbox.webhook_url =
                crate::crypto::encrypt_secret(path, &to_save.ops_toolbox.webhook_url);
        }
        if !to_save.ops_toolbox.smtp.password.is_empty() {
            to_save.ops_toolbox.smtp.password =
                crate::crypto::encrypt_secret(path, &to_save.ops_toolbox.smtp.password);
        }
        for ch in &mut to_save.channels.items {
            if !ch.bot_token.is_empty() {
                ch.bot_token = crate::crypto::encrypt_secret(path, &ch.bot_token);
            }
            if !ch.app_secret.is_empty() {
                ch.app_secret = crate::crypto::encrypt_secret(path, &ch.app_secret);
            }
            if !ch.verify_token.is_empty() {
                ch.verify_token = crate::crypto::encrypt_secret(path, &ch.verify_token);
            }
            if !ch.webhook_url.is_empty() {
                ch.webhook_url = crate::crypto::encrypt_secret(path, &ch.webhook_url);
            }
        }
        let content =
            toml::to_string_pretty(&to_save).context("failed to serialize config to TOML")?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let tmp_name = format!(
            ".{}.tmp.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.toml"),
            uuid::Uuid::new_v4().simple()
        );
        let tmp_path = path.with_file_name(tmp_name);
        {
            use std::io::Write;
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&tmp_path).with_context(|| {
                format!("failed to create temp config file {}", tmp_path.display())
            })?;
            f.write_all(content.as_bytes()).with_context(|| {
                format!("failed to write temp config file {}", tmp_path.display())
            })?;
        }
        if let Err(_rename_err) = std::fs::rename(&tmp_path, path) {
            // On Windows, rename over an existing file can fail if concurrently opened; fall back safely
            let write_res = std::fs::write(path, &content)
                .with_context(|| format!("failed to write config file {}", path.display()));
            let _ = std::fs::remove_file(&tmp_path);
            write_res?;
        }
        harden_config_permissions(path);
        Ok(())
    }

    pub fn get_policy(&self, policy_id: &str) -> Option<&PolicyProfile> {
        self.policies.iter().find(|p| p.id == policy_id)
    }

    pub fn tool_profile_for_token(&self, token_name: &str) -> String {
        self.tokens
            .iter()
            .find(|t| !t.revoked && t.name == token_name)
            .map(|t| t.tool_profile.clone())
            .unwrap_or_default()
    }

    /// Check whether `tool_name` is permitted under a built-in `tool_profile`
    /// OR a user-defined custom tool group (`group:<group_id>`).
    pub fn is_tool_allowed_by_profile(&self, profile: &str, tool_name: &str) -> bool {
        let p = profile.trim();
        if let Some(gid) = p.strip_prefix("group:") {
            return self
                .tool_groups
                .iter()
                .find(|g| g.id == gid && g.enabled)
                .map(|g| g.matches_tool(tool_name))
                .unwrap_or(false);
        }
        tool_allowed_by_profile(p, tool_name)
    }

    pub fn is_tool_enabled_for_policy(&self, policy_id: &str, tool_name: &str) -> bool {
        self.get_policy(policy_id)
            .and_then(|p| p.enabled_tools.get(tool_name).copied())
            .unwrap_or(false)
    }

    pub fn resolve_db_path(&self, config_path: &Path) -> PathBuf {
        let db = PathBuf::from(&self.server.db_path);
        if db.is_absolute() {
            db
        } else {
            config_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(db)
        }
    }
}

/// Tighten Unix permissions on the config file (`0600`) and its private parent directory (`0700`).
/// Skips system/shared parent directories such as `/`, `/tmp`, `/etc`, `/var`.
pub fn harden_config_permissions(config_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(config_path, std::fs::Permissions::from_mode(0o600));
        if let Some(parent) = config_path.parent() {
            let p_str = parent.to_string_lossy();
            let is_shared_dir = parent.as_os_str().is_empty()
                || p_str == "."
                || p_str == "/"
                || p_str == "/tmp"
                || p_str == "/var"
                || p_str == "/etc"
                || p_str == "/var/tmp";
            if !is_shared_dir && parent.is_dir() {
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = config_path;
    }
}

/// Inspect an existing on-disk config file; if its `schema_version` is missing or lower than
/// `target_version`, preserve an untouched `.bak.<timestamp>` backup copy before overwriting.
/// Returns `Ok(Some(backup_path))` when a backup was created.
pub fn backup_config_before_migration(
    config_path: &Path,
    target_version: u32,
) -> Result<Option<PathBuf>> {
    if !config_path.exists() {
        return Ok(None);
    }
    let raw = match std::fs::read_to_string(config_path) {
        Ok(s) => s,
        Err(_) => return Ok(None),
    };
    let on_disk_version: u32 = toml::from_str::<toml::Value>(&raw)
        .ok()
        .and_then(|v| v.get("schema_version").and_then(|n| n.as_integer()))
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);

    if on_disk_version >= target_version {
        return Ok(None);
    }

    let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
    let fname = config_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let backup_path =
        config_path.with_file_name(format!("{}.v{}.bak.{}", fname, on_disk_version, ts));
    std::fs::copy(config_path, &backup_path).with_context(|| {
        format!(
            "failed to back up legacy config {} -> {}",
            config_path.display(),
            backup_path.display()
        )
    })?;
    harden_config_permissions(&backup_path);
    Ok(Some(backup_path))
}

#[cfg(test)]
mod config_migration_tests {
    use super::*;

    #[test]
    fn backs_up_legacy_config_before_schema_upgrade() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("config.toml");
        let legacy_toml = "
[server]
bind = \"127.0.0.1:8787\"
";
        std::fs::write(&cfg_path, legacy_toml).unwrap();

        let bak = backup_config_before_migration(&cfg_path, CURRENT_CONFIG_SCHEMA_VERSION)
            .expect("backup ok")
            .expect("backup should be created for legacy v1 config");
        assert!(bak.exists());
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), legacy_toml);

        // Once upgraded to current schema_version, no duplicate backup is created
        let upgraded = format!(
            "schema_version = {}\n{}",
            CURRENT_CONFIG_SCHEMA_VERSION, legacy_toml
        );
        std::fs::write(&cfg_path, upgraded).unwrap();
        let bak2 = backup_config_before_migration(&cfg_path, CURRENT_CONFIG_SCHEMA_VERSION)
            .expect("backup check ok");
        assert!(bak2.is_none());
    }

    #[test]
    fn load_auto_encrypts_legacy_plaintext_tokens_on_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("config.toml");
        let mut cfg =
            AppConfig::new_default("AdminPass#1", "mcp_live_legacy_plain_1234", dir.path());
        cfg.magpie.api_key = "sk-legacy-plain-key".to_string();
        // Write raw TOML with plaintext token_value & magpie.api_key (simulating legacy config)
        let raw_toml = toml::to_string_pretty(&cfg).unwrap();
        assert!(raw_toml.contains("mcp_live_legacy_plain_1234"));
        std::fs::write(&cfg_path, raw_toml).unwrap();

        // Loading must transparently decrypt in memory AND re-encrypt on disk
        let loaded = AppConfig::load(&cfg_path).expect("load should succeed");
        assert_eq!(
            loaded.tokens[0].token_value.as_deref(),
            Some("mcp_live_legacy_plain_1234")
        );
        assert_eq!(loaded.magpie.api_key, "sk-legacy-plain-key");

        let persisted = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(
            !persisted.contains("mcp_live_legacy_plain_1234"),
            "plaintext token must not remain on disk after AppConfig::load"
        );
        assert!(
            !persisted.contains("sk-legacy-plain-key"),
            "plaintext api_key must not remain on disk after AppConfig::load"
        );
        assert!(persisted.contains("enc:v1:"));
    }

    #[test]
    fn default_config_restricts_allowed_hosts_to_loopback() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = AppConfig::new_default("AdminPass#1", "mcp_tok", dir.path());
        assert!(cfg.server.allowed_hosts.contains(&"127.0.0.1".to_string()));
        assert!(cfg.server.allowed_hosts.contains(&"localhost".to_string()));
        assert!(cfg.server.allowed_hosts.contains(&"::1".to_string()));
    }

    #[test]
    fn normalizes_tunnel_modes() {
        assert_eq!(normalize_tunnel_mode("local_only"), "local_only");
        assert_eq!(normalize_tunnel_mode("frp"), "external");
        assert_eq!(normalize_tunnel_mode("external"), "external");
        assert_eq!(normalize_tunnel_mode("sidecar"), "sidecar");
        assert_eq!(normalize_tunnel_mode("unknown"), "sidecar");
    }
}
