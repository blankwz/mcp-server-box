use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedClient {
    pub id: String,
    pub name: String,
    pub config_path: String,
    pub exists: bool,
    pub already_configured: bool,
    pub root_key: String, // "mcpServers" or "servers"
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn appdata_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Application Support"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".config")))
    }
}

fn client_targets() -> Vec<(&'static str, &'static str, Option<PathBuf>, &'static str)> {
    let home = home_dir();
    let appdata = appdata_dir();
    vec![
        (
            "claude_desktop",
            "Claude Desktop",
            appdata
                .as_ref()
                .map(|d| d.join("Claude").join("claude_desktop_config.json")),
            "mcpServers",
        ),
        (
            "cursor",
            "Cursor",
            home.as_ref().map(|h| h.join(".cursor").join("mcp.json")),
            "mcpServers",
        ),
        (
            "claude_code",
            "Claude Code",
            home.as_ref().map(|h| h.join(".claude.json")),
            "mcpServers",
        ),
        (
            "vscode",
            "VS Code (Copilot MCP)",
            appdata
                .as_ref()
                .map(|d| d.join("Code").join("User").join("mcp.json")),
            "servers",
        ),
    ]
}

fn has_server_entry(path: &Path, root_key: &str, server_name: &str) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    val.get(root_key)
        .and_then(|v| v.as_object())
        .map(|obj| obj.contains_key(server_name))
        .unwrap_or(false)
}

pub fn detect_local_clients(server_name: &str) -> Vec<DetectedClient> {
    let name = if server_name.trim().is_empty() {
        "mcp-server-box"
    } else {
        server_name.trim()
    };
    client_targets()
        .into_iter()
        .filter_map(|(id, label, path_opt, root_key)| {
            let path = path_opt?;
            let exists = path.is_file();
            let already_configured = exists && has_server_entry(&path, root_key, name);
            Some(DetectedClient {
                id: id.to_string(),
                name: label.to_string(),
                config_path: path.to_string_lossy().to_string(),
                exists,
                already_configured,
                root_key: root_key.to_string(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncClientResult {
    pub client_id: String,
    pub config_path: String,
    pub backup_path: Option<String>,
    pub server_name: String,
}

/// Safely merge an HTTP MCP server entry into a JSON config file, backing up any existing file first.
pub fn sync_config_to_path(
    path: &Path,
    root_key: &str,
    client_id: &str,
    server_name: &str,
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<SyncClientResult> {
    let parsed = url::Url::parse(endpoint_url.trim())
        .map_err(|e| anyhow!("endpoint_url 不是合法的 URL: {}", e))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(anyhow!(
            "endpoint_url 必须是以 http:// 或 https:// 开头的有效地址"
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create parent directory '{}'", parent.display()))?;
    }

    let mut backup_path = None;
    let mut root_val: Value = if path.is_file() {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read '{}'", path.display()))?;
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let bak = PathBuf::from(format!("{}.bak.{}", path.display(), ts));
        std::fs::write(&bak, &raw)
            .with_context(|| format!("failed to create backup '{}'", bak.display()))?;
        backup_path = Some(bak.to_string_lossy().to_string());

        if raw.trim().is_empty() {
            Value::Object(Map::new())
        } else {
            serde_json::from_str(&raw).with_context(|| {
                format!(
                    "existing config '{}' is not valid JSON (backup saved to '{}')",
                    path.display(),
                    bak.display()
                )
            })?
        }
    } else {
        Value::Object(Map::new())
    };

    let root_obj = root_val
        .as_object_mut()
        .ok_or_else(|| anyhow!("config root must be a JSON object"))?;

    let servers_val = root_obj
        .entry(root_key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let servers_obj = servers_val
        .as_object_mut()
        .ok_or_else(|| anyhow!("'{}' must be a JSON object", root_key))?;

    let mut headers = Map::new();
    if !bearer_token.trim().is_empty() {
        headers.insert(
            "Authorization".to_string(),
            Value::String(format!("Bearer {}", bearer_token.trim())),
        );
    }

    let entry = if client_id == "vscode" {
        json!({
            "type": "http",
            "url": endpoint_url.trim(),
            "headers": headers,
        })
    } else {
        json!({
            "type": "streamable-http",
            "url": endpoint_url.trim(),
            "headers": headers,
        })
    };

    servers_obj.insert(server_name.trim().to_string(), entry);

    let formatted = serde_json::to_string_pretty(&root_val)?;
    std::fs::write(path, formatted)
        .with_context(|| format!("failed to write '{}'", path.display()))?;

    Ok(SyncClientResult {
        client_id: client_id.to_string(),
        config_path: path.to_string_lossy().to_string(),
        backup_path,
        server_name: server_name.trim().to_string(),
    })
}

pub fn sync_local_client(
    client_id: &str,
    server_name: &str,
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<SyncClientResult> {
    let sname = if server_name.trim().is_empty() {
        "mcp-server-box"
    } else {
        server_name.trim()
    };
    let (_, _, path_opt, root_key) = client_targets()
        .into_iter()
        .find(|(id, _, _, _)| *id == client_id)
        .ok_or_else(|| anyhow!("unsupported client_id '{}'", client_id))?;
    let path = path_opt.ok_or_else(|| anyhow!("unable to resolve home/config directory"))?;
    sync_config_to_path(
        &path,
        root_key,
        client_id,
        sname,
        endpoint_url,
        bearer_token,
    )
}

// ---------------------------------------------------------------------------
// Reverse Import: Discover & import existing `mcpServers` from local clients
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredUpstreamServer {
    pub client_id: String,
    pub client_name: String,
    pub source_path: String,
    pub name: String,
    pub suggested_id: String,
    pub transport: crate::config::UpstreamTransport,
    pub url: Option<String>,
    pub has_auth_token: bool,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
    pub already_in_upstreams: bool,
    pub is_self_entry: bool,
}

fn sanitize_upstream_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if (ch.is_whitespace() || ch == '.' || ch == '/')
            && !out.ends_with('_')
            && !out.is_empty()
        {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "imported_mcp".to_string()
    } else if trimmed.len() > 48 {
        trimmed[..48].to_string()
    } else {
        trimmed
    }
}

fn extract_bearer_from_entry(obj: &Map<String, Value>) -> Option<String> {
    let headers = obj.get("headers").and_then(|v| v.as_object())?;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("authorization") {
            if let Some(s) = v.as_str() {
                let trimmed = s.trim();
                if let Some(tok) = trimmed
                    .strip_prefix("Bearer ")
                    .or_else(|| trimmed.strip_prefix("bearer "))
                {
                    let t = tok.trim();
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
        }
    }
    None
}

fn parse_entry_to_upstream(
    name: &str,
    entry: &Value,
) -> Option<(crate::config::UpstreamMcpConfig, Vec<String>)> {
    let obj = entry.as_object()?;
    let suggested_id = sanitize_upstream_id(name);
    let url = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let command = obj
        .get("command")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (transport, url, auth_token, command, args, env, env_keys) = if let Some(u) = url {
        let tok = extract_bearer_from_entry(obj);
        (
            crate::config::UpstreamTransport::Http,
            Some(u),
            tok,
            None,
            vec![],
            std::collections::BTreeMap::new(),
            vec![],
        )
    } else {
        let cmd = command?;
        let args: Vec<String> = obj
            .get("args")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let mut env = std::collections::BTreeMap::new();
        let mut env_keys = Vec::new();
        if let Some(env_obj) = obj.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env_obj {
                if let Some(s) = v.as_str() {
                    env.insert(k.clone(), s.to_string());
                    env_keys.push(k.clone());
                }
            }
        }
        (
            crate::config::UpstreamTransport::Stdio,
            None,
            None,
            Some(cmd),
            args,
            env,
            env_keys,
        )
    };

    let cfg = crate::config::UpstreamMcpConfig {
        id: suggested_id.clone(),
        name: name.trim().to_string(),
        enabled: true,
        transport,
        url,
        auth_token,
        command,
        args,
        env,
        tool_prefix: suggested_id,
        timeout_secs: 30,
        sandbox_mode: None,
        sandbox_allowed_domains: vec![],
    };
    Some((cfg, env_keys))
}

/// Parse discovered servers from a single JSON value (testable without filesystem paths).
pub fn parse_client_servers_from_value(
    client_id: &str,
    client_name: &str,
    source_path: &str,
    root_key: &str,
    val: &Value,
    existing_upstream_ids: &[String],
    self_server_name: &str,
) -> Vec<DiscoveredUpstreamServer> {
    let Some(servers_obj) = val.get(root_key).and_then(|v| v.as_object()) else {
        return vec![];
    };
    let mut out = Vec::new();
    for (name, entry) in servers_obj {
        let Some((cfg, env_keys)) = parse_entry_to_upstream(name, entry) else {
            continue;
        };
        let is_self_entry = name.eq_ignore_ascii_case("mcp-server-box")
            || (!self_server_name.trim().is_empty()
                && name.eq_ignore_ascii_case(self_server_name.trim()))
            || cfg
                .url
                .as_deref()
                .map(|u| {
                    u.contains("/mcp/g/") || u.ends_with("/mcp") && u.contains("127.0.0.1:8787")
                })
                .unwrap_or(false);
        let already_in_upstreams = existing_upstream_ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&cfg.id));
        out.push(DiscoveredUpstreamServer {
            client_id: client_id.to_string(),
            client_name: client_name.to_string(),
            source_path: source_path.to_string(),
            name: name.clone(),
            suggested_id: cfg.id,
            transport: cfg.transport,
            url: cfg.url,
            has_auth_token: cfg.auth_token.is_some(),
            command: cfg.command,
            args: cfg.args,
            env_keys,
            already_in_upstreams,
            is_self_entry,
        });
    }
    out
}

/// Scan all detected local AI client configs and return importable MCP server previews (no secret values leaked).
pub fn discover_local_client_servers(
    existing_upstream_ids: &[String],
    self_server_name: &str,
) -> Vec<DiscoveredUpstreamServer> {
    let mut out = Vec::new();
    for (id, label, path_opt, root_key) in client_targets() {
        let Some(path) = path_opt else { continue };
        if !path.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        out.extend(parse_client_servers_from_value(
            id,
            label,
            &path.to_string_lossy(),
            root_key,
            &val,
            existing_upstream_ids,
            self_server_name,
        ));
    }
    out
}

/// Extract selected servers from a specific local client config file into `UpstreamMcpConfig` entries.
pub fn extract_importable_upstreams_from_path(
    path: &Path,
    root_key: &str,
    selected_names: &[String],
    existing_upstream_ids: &[String],
) -> Result<(Vec<crate::config::UpstreamMcpConfig>, Vec<String>)> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read '{}'", path.display()))?;
    let val: Value = serde_json::from_str(&raw)
        .with_context(|| format!("'{}' is not valid JSON", path.display()))?;
    let servers_obj = val
        .get(root_key)
        .and_then(|v| v.as_object())
        .ok_or_else(|| anyhow!("missing '{}' object in '{}'", root_key, path.display()))?;

    let mut imported = Vec::new();
    let mut skipped = Vec::new();
    let mut used_ids: Vec<String> = existing_upstream_ids.to_vec();

    for name in selected_names {
        let Some(entry) = servers_obj.get(name) else {
            skipped.push(format!("{}（未找到）", name));
            continue;
        };
        let Some((cfg, _)) = parse_entry_to_upstream(name, entry) else {
            skipped.push(format!("{}（缺少 url 或 command）", name));
            continue;
        };
        if used_ids.iter().any(|id| id.eq_ignore_ascii_case(&cfg.id)) {
            skipped.push(format!("{}（ID '{}' 已存在）", name, cfg.id));
            continue;
        }
        used_ids.push(cfg.id.clone());
        imported.push(cfg);
    }

    Ok((imported, skipped))
}

pub fn extract_importable_upstreams(
    client_id: &str,
    selected_names: &[String],
    existing_upstream_ids: &[String],
) -> Result<(Vec<crate::config::UpstreamMcpConfig>, Vec<String>)> {
    let (_, _, path_opt, root_key) = client_targets()
        .into_iter()
        .find(|(id, _, _, _)| *id == client_id)
        .ok_or_else(|| anyhow!("unsupported client_id '{}'", client_id))?;
    let path = path_opt.ok_or_else(|| anyhow!("unable to resolve home/config directory"))?;
    extract_importable_upstreams_from_path(&path, root_key, selected_names, existing_upstream_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_preserves_existing_keys_and_creates_backup() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("mcp.json");
        std::fs::write(
            &cfg,
            r#"{"mcpServers":{"other":{"url":"http://x"}},"theme":"dark"}"#,
        )
        .unwrap();

        let res = sync_config_to_path(
            &cfg,
            "mcpServers",
            "cursor",
            "mcp-server-box",
            "http://127.0.0.1:8787/mcp",
            "mcp_live_test",
        )
        .unwrap();
        assert!(res.backup_path.is_some());
        assert!(Path::new(res.backup_path.as_ref().unwrap()).is_file());

        let parsed: Value = serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(parsed["theme"], "dark");
        assert!(parsed["mcpServers"]["other"].is_object());
        assert_eq!(
            parsed["mcpServers"]["mcp-server-box"]["url"],
            "http://127.0.0.1:8787/mcp"
        );

        let bad = sync_config_to_path(
            &cfg,
            "mcpServers",
            "cursor",
            "mcp-server-box",
            "javascript:alert(1)",
            "tok",
        );
        assert!(bad.is_err());
    }

    #[test]
    fn reverse_discover_and_import_upstreams_from_client_config() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("claude_desktop_config.json");
        std::fs::write(
            &cfg,
            r#"{
                "mcpServers": {
                    "mcp-server-box": { "url": "http://127.0.0.1:8787/mcp" },
                    "Desktop Commander": {
                        "command": "npx",
                        "args": ["-y", "@wonderwhy-er/desktop-commander"],
                        "env": { "API_SECRET": "shhh" }
                    },
                    "remote-api": {
                        "url": "https://example.com/mcp",
                        "headers": { "Authorization": "Bearer secret_tok_123" }
                    }
                }
            }"#,
        )
        .unwrap();

        let val: Value = serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        let found = parse_client_servers_from_value(
            "claude_desktop",
            "Claude Desktop",
            &cfg.to_string_lossy(),
            "mcpServers",
            &val,
            &["existing_one".to_string()],
            "mcp-server-box",
        );
        assert_eq!(found.len(), 3);
        let self_item = found.iter().find(|s| s.name == "mcp-server-box").unwrap();
        assert!(self_item.is_self_entry);
        let stdio_item = found
            .iter()
            .find(|s| s.name == "Desktop Commander")
            .unwrap();
        assert_eq!(stdio_item.suggested_id, "desktop_commander");
        assert_eq!(stdio_item.env_keys, vec!["API_SECRET"]);
        let http_item = found.iter().find(|s| s.name == "remote-api").unwrap();
        assert!(http_item.has_auth_token);

        let (imported, skipped) = extract_importable_upstreams_from_path(
            &cfg,
            "mcpServers",
            &[
                "Desktop Commander".to_string(),
                "remote-api".to_string(),
                "missing".to_string(),
            ],
            &["remote-api".to_string()],
        )
        .unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].id, "desktop_commander");
        assert_eq!(
            imported[0].env.get("API_SECRET").map(String::as_str),
            Some("shhh")
        );
        assert_eq!(skipped.len(), 2);
    }
}
