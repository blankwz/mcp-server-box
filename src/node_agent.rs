use crate::node_hub::NodeFrame;
use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedAgentSession {
    pub hub_url: String,
    pub device_name: String,
    pub protected_token_b64: String,
    pub protection: String, // "dpapi" on Windows, "plain_0600" on Unix
    pub created_at: String,
}

#[cfg(windows)]
pub fn protect_secret_bytes(plain: &[u8]) -> Result<(Vec<u8>, &'static str)> {
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            p_prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    let mut input = plain.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            null(),
            null(),
            null_mut(),
            null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        bail!("Windows DPAPI CryptProtectData failed");
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let out = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pb_data as *mut std::ffi::c_void);
    }
    Ok((out, "dpapi"))
}

#[cfg(windows)]
pub fn unprotect_secret_bytes(protected: &[u8], protection: &str) -> Result<Vec<u8>> {
    if protection != "dpapi" {
        return Ok(protected.to_vec());
    }
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            p_prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    let mut input = protected.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: null_mut(),
    };

    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            null_mut(),
            null(),
            null_mut(),
            null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        bail!("Windows DPAPI CryptUnprotectData failed");
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let out = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pb_data as *mut std::ffi::c_void);
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn protect_secret_bytes(plain: &[u8]) -> Result<(Vec<u8>, &'static str)> {
    Ok((plain.to_vec(), "plain_0600"))
}

#[cfg(not(windows))]
pub fn unprotect_secret_bytes(protected: &[u8], _protection: &str) -> Result<Vec<u8>> {
    Ok(protected.to_vec())
}

pub fn default_agent_session_path() -> Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("cannot determine home directory for agent session"))?;
    Ok(home.join(".mcp-server-box").join("agent-session.json"))
}

pub fn normalize_hub_url(raw: &str) -> Result<String> {
    let parsed = url::Url::parse(raw.trim()).map_err(|e| anyhow!("invalid --hub URL: {}", e))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        bail!("--hub must be an http:// or https:// URL");
    }
    Ok(raw.trim().trim_end_matches('/').to_string())
}

pub fn save_agent_session_to(
    path: &Path,
    hub_url: &str,
    device_name: &str,
    access_token: &str,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let (protected, method) = protect_secret_bytes(access_token.as_bytes())?;
    let payload = SavedAgentSession {
        hub_url: normalize_hub_url(hub_url)?,
        device_name: device_name.to_string(),
        protected_token_b64: STANDARD.encode(&protected),
        protection: method.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let raw = serde_json::to_string_pretty(&payload)?;
    std::fs::write(path, raw)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_agent_session_from(
    path: &Path,
    expected_hub_url: &str,
) -> Result<Option<(SavedAgentSession, String)>> {
    if !path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path)?;
    let sess: SavedAgentSession = serde_json::from_str(&raw)?;
    let expected = normalize_hub_url(expected_hub_url)?;
    if sess.hub_url.trim_end_matches('/') != expected {
        bail!(
            "HUB_MISMATCH: saved agent session is bound to '{}', refusing to reuse or logout against '{}'",
            sess.hub_url,
            expected
        );
    }
    let cipher = STANDARD.decode(&sess.protected_token_b64)?;
    let plain = unprotect_secret_bytes(&cipher, &sess.protection)?;
    let token = String::from_utf8(plain)?;
    Ok(Some((sess, token)))
}

pub async fn run_agent_cli(
    hub: &str,
    name: Option<&str>,
    no_persist_session: bool,
    logout: bool,
) -> Result<()> {
    let hub_url = normalize_hub_url(hub)?;
    let device_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "remote-node".to_string())
        });
    let session_path = default_agent_session_path()?;
    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;

    if logout {
        let Some((_sess, token)) = load_agent_session_from(&session_path, &hub_url)? else {
            println!("No saved agent session found.");
            return Ok(());
        };
        let resp = http_client
            .post(format!("{}/oauth/revoke", hub_url))
            .form(&[("token", token.as_str())])
            .send()
            .await
            .context("failed to contact Hub /oauth/revoke; local credentials kept for retry")?;
        if !resp.status().is_success() {
            bail!(
                "Hub rejected logout revocation (HTTP {}); local credentials kept for retry",
                resp.status()
            );
        }
        let _ = std::fs::remove_file(&session_path);
        println!("Device session revoked and local credentials removed.");
        return Ok(());
    }

    let access_token = match load_agent_session_from(&session_path, &hub_url)? {
        Some((_sess, tok)) => {
            println!(
                "Loaded saved session for '{}' bound to {}",
                device_name, hub_url
            );
            tok
        }
        None => {
            // Start OAuth 2.0 Device Authorization Flow
            let start_resp: Value = http_client
                .post(format!("{}/oauth/device/code", hub_url))
                .json(&json!({ "device_name": device_name }))
                .send()
                .await
                .context("failed to start OAuth device flow")?
                .error_for_status()?
                .json()
                .await?;

            let device_code = start_resp["device_code"]
                .as_str()
                .ok_or_else(|| anyhow!("missing device_code"))?
                .to_string();
            let user_code = start_resp["user_code"].as_str().unwrap_or("");
            let verify_uri = start_resp["verification_uri_complete"]
                .as_str()
                .or_else(|| start_resp["verification_uri"].as_str())
                .unwrap_or("");
            let interval = start_resp["interval"].as_u64().unwrap_or(5).max(2);

            println!();
            println!("=== Device Pairing Required ===");
            println!("Pairing Code : {}", user_code);
            println!("Verify URL   : {}", verify_uri);
            println!("Confirm the code matches in your browser to approve this device.");
            if !verify_uri.is_empty() {
                crate::tray::open_browser(verify_uri);
            }

            let mut obtained = None;
            for _ in 0..90 {
                tokio::time::sleep(Duration::from_secs(interval)).await;
                let poll = http_client
                    .post(format!("{}/oauth/token", hub_url))
                    .form(&[
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                        ("device_code", device_code.as_str()),
                    ])
                    .send()
                    .await?;
                let status = poll.status();
                let body: Value = poll.json().await.unwrap_or_default();
                if status.is_success() {
                    if let Some(tok) = body["access_token"].as_str() {
                        obtained = Some(tok.to_string());
                        break;
                    }
                } else {
                    let err = body["error"].as_str().unwrap_or("");
                    if err == "authorization_pending" || err == "slow_down" {
                        continue;
                    }
                    bail!("Device authorization failed: {}", err);
                }
            }
            let tok = obtained.ok_or_else(|| anyhow!("Device pairing timed out"))?;
            if !no_persist_session {
                save_agent_session_to(&session_path, &hub_url, &device_name, &tok)?;
                println!("Session saved securely to {}", session_path.display());
            }
            tok
        }
    };

    let ws_url = if let Some(rest) = hub_url.strip_prefix("https://") {
        format!("wss://{}/ws/node", rest)
    } else if let Some(rest) = hub_url.strip_prefix("http://") {
        format!("ws://{}/ws/node", rest)
    } else {
        bail!("unsupported hub URL scheme");
    };

    let mut req = ws_url.as_str().into_client_request()?;
    req.headers_mut().insert(
        http::header::AUTHORIZATION,
        format!("Bearer {}", access_token).parse()?,
    );

    println!("Connecting outbound WebSocket to {} ...", ws_url);
    let (ws_stream, _) = tokio_tungstenite::connect_async(req)
        .await
        .context("failed to connect to Hub /ws/node")?;
    println!(
        "Device '{}' is ready and online. Press Ctrl+C to disconnect.",
        device_name
    );

    let (mut write, mut read) = ws_stream.split();
    let hello = serde_json::to_string(&NodeFrame::Hello {
        node_name: device_name.clone(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })?;
    write.send(WsMessage::Text(hello.into())).await?;

    while let Some(msg) = read.next().await {
        let Ok(msg) = msg else { break };
        if let WsMessage::Text(text) = msg {
            let Ok(frame) = serde_json::from_str::<NodeFrame>(&text) else {
                continue;
            };
            match frame {
                NodeFrame::Ping { ping_id } => {
                    let pong = serde_json::to_string(&NodeFrame::Pong { ping_id })?;
                    let _ = write.send(WsMessage::Text(pong.into())).await;
                }
                NodeFrame::Shutdown { reason } => {
                    println!("Shutdown requested by Hub: {}", reason);
                    break;
                }
                NodeFrame::ToolCall {
                    call_id,
                    tool,
                    args,
                } => {
                    let (ok, result, error) = execute_local_agent_tool(&tool, &args).await;
                    let resp = serde_json::to_string(&NodeFrame::ToolResult {
                        call_id,
                        ok,
                        result,
                        error,
                    })?;
                    let _ = write.send(WsMessage::Text(resp.into())).await;
                }
                _ => {}
            }
        } else if matches!(msg, WsMessage::Close(_)) {
            break;
        }
    }
    println!("Disconnected from Hub.");
    Ok(())
}

async fn execute_local_agent_tool(tool: &str, args: &Value) -> (bool, Value, Option<String>) {
    match tool {
        "sys_overview" => {
            match tokio::task::spawn_blocking(crate::state::refresh_fast_cpu_and_memory).await {
                Ok((cpu_count, _cpu_usage, total_mem, used_mem, _, _)) => (
                    true,
                    json!({
                        "os": std::env::consts::OS,
                        "arch": std::env::consts::ARCH,
                        "total_memory_mb": total_mem / (1024 * 1024),
                        "used_memory_mb": used_mem / (1024 * 1024),
                        "cpu_count": cpu_count,
                    }),
                    None,
                ),
                Err(e) => (false, Value::Null, Some(e.to_string())),
            }
        }
        "fs_read" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return (false, Value::Null, Some("missing path".to_string()));
            };
            let path_owned = path.to_string();
            match tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                let cwd = std::env::current_dir()?;
                let canon_cwd = dunce::canonicalize(&cwd)?;
                let raw = std::path::Path::new(&path_owned);
                let candidate = if raw.is_absolute() {
                    raw.to_path_buf()
                } else {
                    canon_cwd.join(raw)
                };
                let canon = dunce::canonicalize(&candidate)?;
                if !canon.starts_with(&canon_cwd) {
                    anyhow::bail!("PATH_ESCAPE: remote fs_read is confined to agent working directory");
                }
                if crate::security::is_server_secret_path(&canon) {
                    anyhow::bail!("PATH_FORBIDDEN: cannot read protected server file");
                }
                Ok(std::fs::read_to_string(&canon)?)
            })
            .await
            {
                Ok(Ok(content)) => {
                    let lines: Vec<&str> = content.lines().collect();
                    let preview: String =
                        lines.iter().take(200).copied().collect::<Vec<_>>().join("\n");
                    (
                        true,
                        json!({ "path": path, "total_lines": lines.len(), "content": preview }),
                        None,
                    )
                }
                Ok(Err(e)) => (false, Value::Null, Some(e.to_string())),
                Err(e) => (false, Value::Null, Some(e.to_string())),
            }
        }
        _ => (
            false,
            Value::Null,
            Some(format!(
                "remote node agent does not support tool '{}' yet (supported: sys_overview, fs_read)",
                tool
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_hub_url_binding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-session.json");
        save_agent_session_to(&path, "https://hub-a.example.com/", "pc-1", "tok_abc_123").unwrap();

        let (sess, tok) = load_agent_session_from(&path, "https://hub-a.example.com")
            .unwrap()
            .expect("session should load");
        assert_eq!(sess.device_name, "pc-1");
        assert_eq!(tok, "tok_abc_123");

        // Must reject different hub URL to prevent credential leakage
        let err = load_agent_session_from(&path, "https://evil-hub.example.com").unwrap_err();
        assert!(err.to_string().contains("HUB_MISMATCH"));
    }
}
