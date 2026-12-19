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
        return Err(anyhow!("endpoint_url 必须是以 http:// 或 https:// 开头的有效地址"));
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
    sync_config_to_path(&path, root_key, client_id, sname, endpoint_url, bearer_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_preserves_existing_keys_and_creates_backup() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("mcp.json");
        std::fs::write(&cfg, r#"{"mcpServers":{"other":{"url":"http://x"}},"theme":"dark"}"#)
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

        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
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
}
