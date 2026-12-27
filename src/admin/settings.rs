use super::*;

// =========================================================================
// System Settings: Admin Account/Password, Bind Port, Password-Protected Log Purge
// =========================================================================

#[derive(Clone, Serialize)]
pub(super) struct LanInterfaceInfo {
    interface: String,
    ip: String,
    prefix: u8,
    is_private: bool,
}

pub(super) fn detect_lan_interfaces() -> Vec<LanInterfaceInfo> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for (iface_name, data) in networks.list() {
        for net in data.ip_networks() {
            if let std::net::IpAddr::V4(v4) = net.addr {
                if v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_multicast()
                {
                    continue;
                }
                let ip_str = v4.to_string();
                if seen.insert(ip_str.clone()) {
                    list.push(LanInterfaceInfo {
                        interface: iface_name.clone(),
                        ip: ip_str,
                        prefix: net.prefix,
                        is_private: v4.is_private(),
                    });
                }
            }
        }
    }
    list.sort_by(|a, b| {
        let rank = |item: &LanInterfaceInfo| -> u8 {
            if item.ip.starts_with("192.168.") {
                0
            } else if item.ip.starts_with("10.") {
                1
            } else if item.is_private {
                2
            } else {
                3
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.ip.cmp(&b.ip))
            .then_with(|| a.interface.cmp(&b.interface))
    });
    list
}

pub(super) fn detect_lan_interfaces_cached() -> Vec<LanInterfaceInfo> {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration as StdDuration, Instant};
    type LanCache = Option<(Instant, Vec<LanInterfaceInfo>)>;
    static CACHE: OnceLock<Mutex<LanCache>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ts, ref list)) = *guard {
            if ts.elapsed() < StdDuration::from_secs(30) {
                return list.clone();
            }
        }
    }
    let fresh = detect_lan_interfaces();
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some((Instant::now(), fresh.clone()));
    fresh
}

pub(super) async fn get_settings(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (username, session_ttl_hours, bind, ip_whitelist, db_path, mcp_title, mcp_icon_url) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.username.clone(),
            cfg.admin.session_ttl_hours,
            cfg.server.bind.clone(),
            cfg.security.ip_whitelist.clone(),
            cfg.server.db_path.clone(),
            cfg.server.mcp_title.clone(),
            cfg.server.mcp_icon_url.clone(),
        )
    };
    let (host, port) = bind
        .rsplit_once(':')
        .map(|(h, p)| (h.to_string(), p.parse::<u16>().unwrap_or(8787)))
        .unwrap_or_else(|| ("127.0.0.1".to_string(), 8787));
    let lan_interfaces = tokio::task::spawn_blocking(detect_lan_interfaces_cached)
        .await
        .unwrap_or_default();
    Json(json!({
        "username": username,
        "session_ttl_hours": session_ttl_hours,
        "bind": bind,
        "host": host,
        "port": port,
        "active_bind": state.active_bind,
        "restart_required": bind != state.active_bind,
        "ip_whitelist": ip_whitelist,
        "lan_interfaces": lan_interfaces,
        "config_path": state.config_path.to_string_lossy(),
        "db_path": db_path,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "mcp_title": mcp_title,
        "mcp_icon_url": mcp_icon_url
    }))
}

#[derive(Deserialize)]
pub(super) struct UpdateAccountReq {
    current_password: String,
    #[serde(default)]
    new_username: Option<String>,
    #[serde(default)]
    new_password: Option<String>,
    #[serde(default)]
    session_ttl_hours: Option<u64>,
}

pub(super) async fn update_account(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateAccountReq>,
) -> impl IntoResponse {
    let mut password_changed = false;
    let current_hash = state.config.read().await.admin.password_hash.clone();
    if !crate::crypto::verify_password_async(req.current_password.clone(), current_hash)
        .await
        .0
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "当前管理员密码不正确" })),
        )
            .into_response();
    }
    let new_hash = if let Some(pw) = req.new_password.as_deref() {
        if !pw.is_empty() {
            if pw.len() < 6 {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "新密码长度至少需要 6 位" })),
                )
                    .into_response();
            }
            Some(crate::crypto::hash_password_async(pw.to_string()).await)
        } else {
            None
        }
    } else {
        None
    };
    {
        let mut cfg = state.config.write().await;
        if let Some(u) = req.new_username.as_deref().map(str::trim) {
            if u.is_empty() || u.len() > 64 {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "管理员账号长度需为 1-64 个字符" })),
                )
                    .into_response();
            }
            cfg.admin.username = u.to_string();
        }
        if let Some(h) = new_hash {
            cfg.admin.password_hash = h;
            password_changed = true;
        }
        if let Some(ttl) = req.session_ttl_hours {
            cfg.admin.session_ttl_hours = ttl.clamp(1, 720);
        }
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    if password_changed {
        state.admin_sessions.write().await.clear();
    }

    let username = state.config.read().await.admin.username.clone();
    Json(json!({
        "saved": true,
        "username": username,
        "relogin_required": password_changed
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateNetworkReq {
    host: String,
    port: u16,
    #[serde(default)]
    ip_whitelist: Option<Vec<String>>,
}

pub(super) async fn update_network(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateNetworkReq>,
) -> impl IntoResponse {
    let host = req.host.trim();
    if host.is_empty() || req.port == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "监听地址不能为空且端口需在 1-65535 之间" })),
        )
            .into_response();
    }
    let bind_str = if host.contains(':') && !host.starts_with('[') {
        format!("[{}]:{}", host, req.port)
    } else {
        format!("{}:{}", host, req.port)
    };
    if bind_str.parse::<std::net::SocketAddr>().is_err() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("无效的监听地址: '{}'（示例：127.0.0.1 或局域网网卡 IP）", bind_str) })),
        )
            .into_response();
    }

    let cleaned_whitelist = if let Some(raw_list) = req.ip_whitelist {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for item in raw_list {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.parse::<std::net::IpAddr>().is_err() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("无效的白名单 IP：'{}'（请输入标准 IPv4 或 IPv6 地址，如 192.168.1.50）", trimmed) })),
                )
                    .into_response();
            }
            if seen.insert(trimmed.to_string()) {
                out.push(trimmed.to_string());
            }
        }
        Some(out)
    } else {
        None
    };

    // Probe port availability if different from currently active bind
    let port_available = if bind_str == state.active_bind {
        true
    } else {
        std::net::TcpListener::bind(&bind_str).is_ok()
    };

    let saved_whitelist = {
        let mut cfg = state.config.write().await;
        cfg.server.bind = bind_str.clone();
        if let Some(wl) = cleaned_whitelist {
            cfg.security.ip_whitelist = wl;
        }
        cfg.security.ip_whitelist.clone()
    };
    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    Json(json!({
        "saved": true,
        "bind": bind_str,
        "active_bind": state.active_bind,
        "ip_whitelist": saved_whitelist,
        "port_available": port_available,
        "restart_required": bind_str != state.active_bind
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct UpdateMcpIdentityReq {
    #[serde(default)]
    mcp_title: Option<String>,
    #[serde(default)]
    mcp_icon_url: Option<String>,
}

pub(super) async fn update_mcp_identity(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdateMcpIdentityReq>,
) -> impl IntoResponse {
    let title = req
        .mcp_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if let Some(ref t) = title {
        if t.chars().count() > 64 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "MCP 默认名称长度不能超过 64 个字符" })),
            )
                .into_response();
        }
    }

    let icon_url = match req
        .mcp_icon_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw) => match crate::web::validate_mcp_icon_url(raw) {
            Ok(valid) => Some(valid),
            Err(err) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response();
            }
        },
    };

    {
        let mut cfg = state.config.write().await;
        cfg.server.mcp_title = title.clone();
        cfg.server.mcp_icon_url = icon_url.clone();
    }

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    Json(json!({
        "saved": true,
        "mcp_title": title,
        "mcp_icon_url": icon_url
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct PurgeAuditsReq {
    password: String,
    #[serde(default = "default_purge_scope")]
    scope: String, // "all" | "older_than_days"
    #[serde(default)]
    days: Option<i64>,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    include_snapshots: bool,
    #[serde(default)]
    only_rolled_back_snapshots: bool,
}

pub(super) fn default_purge_scope() -> String {
    "all".to_string()
}

pub(super) async fn purge_audits(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PurgeAuditsReq>,
) -> impl IntoResponse {
    let (expected_user, expected_hash) = {
        let cfg = state.config.read().await;
        (cfg.admin.username.clone(), cfg.admin.password_hash.clone())
    };
    if !crate::crypto::verify_password_async(req.password.clone(), expected_hash)
        .await
        .0
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "管理员密码验证失败，已拒绝清除日志" })),
        )
            .into_response();
    }

    let older_than = match req.scope.as_str() {
        "older_than_days" => Some(req.days.unwrap_or(7).max(1)),
        _ => None,
    };

    let db = Arc::clone(&state.db);
    let ws_owned = req.workspace.clone();
    let include_snapshots = req.include_snapshots;
    let only_rb = req.only_rolled_back_snapshots;
    let (deleted_audits, deleted_snapshots) = match tokio::task::spawn_blocking(move || {
        let deleted_audits = db.purge_audits(older_than, ws_owned.as_deref())?;
        let deleted_snapshots = if include_snapshots {
            db.purge_snapshots(only_rb).unwrap_or(0)
        } else {
            0
        };
        db.vacuum();
        Ok::<(usize, usize), anyhow::Error>((deleted_audits, deleted_snapshots))
    })
    .await
    {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };

    // Leave a tamper-evident audit marker recording the purge action itself
    let ws_tag = req.workspace.as_deref().unwrap_or("").trim();
    let summary = format!(
        "scope={} workspace={} deleted_audits={} deleted_snapshots={}",
        req.scope,
        if ws_tag.is_empty() { "ALL" } else { ws_tag },
        deleted_audits,
        deleted_snapshots
    );
    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            &format!("admin:{}", expected_user),
            "admin-ui",
            ws_tag,
            "",
            "",
            "admin_purge_logs",
            &summary,
            0,
            "ok",
            None,
        )
        .await
    {
        state.emit_audit(rec);
    }

    Json(json!({
        "deleted_audits": deleted_audits,
        "deleted_snapshots": deleted_snapshots
    }))
    .into_response()
}

// =========================================================================
// Agent Bundle Exporter (Direct folder write + Smart MCP JSON Merge)
// =========================================================================

#[derive(Deserialize)]
pub(super) struct ExportAgentBundleReq {
    agent: String, // "claude_code" | "cursor" | "agents"
    target_dir: String,
    #[serde(default)]
    mcp_json_content: Option<String>,
    #[serde(default)]
    skill_content: Option<String>,
    #[serde(default)]
    command_content: Option<String>,
    #[serde(default)]
    include_mcp: bool,
    #[serde(default)]
    include_skills: bool,
    #[serde(default)]
    include_command: bool,
    #[serde(default = "default_conflict_mode")]
    mcp_conflict_mode: String, // "merge" | "overwrite" | "skip"
    #[serde(default)]
    dry_run: bool,
}

pub(super) fn default_conflict_mode() -> String {
    "merge".to_string()
}

pub(super) fn expand_user_dir(raw: &str) -> std::path::PathBuf {
    let t = raw.trim();
    if t == "~" {
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::PathBuf::from(h);
        }
    }
    if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\")) {
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::PathBuf::from(h).join(rest);
        }
    }
    std::path::PathBuf::from(t)
}

pub(super) async fn export_agent_bundle(
    Json(req): Json<ExportAgentBundleReq>,
) -> impl IntoResponse {
    let base = expand_user_dir(&req.target_dir);
    if req.target_dir.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "target_dir is required" })),
        )
            .into_response();
    }

    let (mcp_rel, skill_rel, cmd_rel) = match req.agent.as_str() {
        "claude_code" => (
            ".mcp.json",
            ".claude/skills/mcp-server-box/SKILL.md",
            ".claude/commands/box.md",
        ),
        "cursor" => (
            ".cursor/mcp.json",
            ".cursor/rules/mcp-server-box.mdc",
            ".cursor/commands/box.md",
        ),
        _ => (
            ".mcp.json",
            ".agents/skills/mcp-server-box/SKILL.md",
            ".agents/workflows/box.md",
        ),
    };

    let mut plan: Vec<(&str, std::path::PathBuf, Option<String>)> = Vec::new();
    if req.include_mcp {
        plan.push(("mcp", base.join(mcp_rel), req.mcp_json_content.clone()));
    }
    if req.include_skills {
        plan.push(("skills", base.join(skill_rel), req.skill_content.clone()));
    }
    if req.include_command {
        plan.push(("command", base.join(cmd_rel), req.command_content.clone()));
    }

    if req.dry_run {
        let items: Vec<serde_json::Value> = plan
            .iter()
            .map(|(kind, p, _)| {
                json!({
                    "kind": kind,
                    "path": normalize_display_path(&p.to_string_lossy()),
                    "exists": p.exists()
                })
            })
            .collect();
        return Json(json!({ "dry_run": true, "files": items })).into_response();
    }

    let mut results = Vec::new();
    for (kind, path, content_opt) in plan {
        let Some(content) = content_opt else {
            continue;
        };
        let existed = path.exists();
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("创建目录失败 {}: {}", parent.display(), e) })),
                )
                    .into_response();
            }
        }

        let action = if kind == "mcp" && existed {
            match req.mcp_conflict_mode.as_str() {
                "skip" => "skipped",
                "overwrite" => {
                    if let Err(e) = std::fs::write(&path, content.as_bytes()) {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(
                                json!({ "error": format!("写入 {} 失败: {}", path.display(), e) }),
                            ),
                        )
                            .into_response();
                    }
                    "overwritten"
                }
                _ => {
                    // Smart merge: preserve existing mcpServers entries and upsert `mcp-server-box`
                    let merged = (|| -> anyhow::Result<String> {
                        let existing_str = std::fs::read_to_string(&path)?;
                        let mut existing_val: serde_json::Value =
                            serde_json::from_str(&existing_str).unwrap_or_else(|_| json!({}));
                        let new_val: serde_json::Value = serde_json::from_str(&content)?;
                        let new_entry = new_val
                            .get("mcpServers")
                            .and_then(|s| s.get("mcp-server-box"))
                            .cloned()
                            .ok_or_else(|| anyhow::anyhow!("invalid mcpServers payload"))?;
                        if !existing_val.is_object() {
                            existing_val = json!({});
                        }
                        if let Some(root_obj) = existing_val.as_object_mut() {
                            if !root_obj
                                .get("mcpServers")
                                .map(|v| v.is_object())
                                .unwrap_or(false)
                            {
                                root_obj.insert("mcpServers".to_string(), json!({}));
                            }
                            if let Some(servers) = root_obj
                                .get_mut("mcpServers")
                                .and_then(|v| v.as_object_mut())
                            {
                                servers.insert("mcp-server-box".to_string(), new_entry);
                            }
                        }
                        Ok(serde_json::to_string_pretty(&existing_val)?)
                    })();
                    let final_text = match merged {
                        Ok(s) => s,
                        Err(_) => content.clone(),
                    };
                    if let Err(e) = std::fs::write(&path, final_text.as_bytes()) {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "error": format!("合并写入 {} 失败: {}", path.display(), e) })),
                        )
                            .into_response();
                    }
                    "merged"
                }
            }
        } else {
            if let Err(e) = std::fs::write(&path, content.as_bytes()) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("写入 {} 失败: {}", path.display(), e) })),
                )
                    .into_response();
            }
            if existed {
                "overwritten"
            } else {
                "created"
            }
        };

        results.push(json!({
            "kind": kind,
            "path": normalize_display_path(&path.to_string_lossy()),
            "action": action
        }));
    }

    Json(json!({ "ok": true, "files": results })).into_response()
}
