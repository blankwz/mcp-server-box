use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::Read;
use std::time::{Duration, Instant};

fn normalize_mcp_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.ends_with("/mcp") || trimmed.contains("/mcp/g/") {
        trimmed.to_string()
    } else {
        format!("{}/mcp", trimmed)
    }
}

/// Extract all JSON-RPC objects from either a plain `application/json` body or a
/// multi-event `text/event-stream` (`data: {...}`) SSE payload in wire order.
pub fn extract_all_jsonrpc_payloads(raw_body: &str) -> Result<Vec<Value>> {
    let trimmed = raw_body.trim();
    if trimmed.starts_with('{') {
        let v = serde_json::from_str::<Value>(trimmed)
            .with_context(|| "failed to parse JSON-RPC response body")?;
        return Ok(vec![v]);
    }
    let mut frames = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("data:") {
            let candidate = rest.trim();
            if candidate.starts_with('{') {
                if let Ok(v) = serde_json::from_str::<Value>(candidate) {
                    frames.push(v);
                }
            }
        }
    }
    if frames.is_empty() {
        bail!(
            "unexpected non-JSON-RPC response body: {}",
            trimmed.chars().take(240).collect::<String>()
        );
    }
    Ok(frames)
}

/// Extract the first JSON-RPC object from either a plain `application/json` body or an
/// `text/event-stream` (`data: {...}`) SSE payload.
pub fn extract_jsonrpc_payload(raw_body: &str) -> Result<Value> {
    extract_all_jsonrpc_payloads(raw_body)?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("empty JSON-RPC payload"))
}

async fn send_mcp_jsonrpc(
    client: &reqwest::Client,
    mcp_url: &str,
    token: Option<&str>,
    session_id: Option<&str>,
    payload: &Value,
) -> Result<(u16, Option<String>, Value)> {
    let mut req = client
        .post(mcp_url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(payload);
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.bearer_auth(tok);
    }
    if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header("mcp-session-id", sid);
    }
    let resp = req
        .send()
        .await
        .with_context(|| format!("HTTP request to {} failed", mcp_url))?;
    let status = resp.status().as_u16();
    let new_sid = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let body = resp.text().await.unwrap_or_default();
    if status >= 400 {
        bail!(
            "HTTP {} from {}: {}",
            status,
            mcp_url,
            body.chars().take(300).collect::<String>()
        );
    }
    let json_val = extract_jsonrpc_payload(&body)?;
    if let Some(err) = json_val.get("error") {
        bail!("MCP JSON-RPC error: {}", err);
    }
    Ok((status, new_sid, json_val))
}

async fn initialize_session(
    client: &reqwest::Client,
    mcp_url: &str,
    token: Option<&str>,
) -> Result<(u16, Option<String>, Value)> {
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {
                "name": "mcp-server-box-cli",
                "version": env!("CARGO_PKG_VERSION")
            }
        }
    });
    let (status, sid, init_val) = send_mcp_jsonrpc(client, mcp_url, token, None, &init_req).await?;
    // Send best-effort notifications/initialized
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    let mut nreq = client
        .post(mcp_url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .json(&notif);
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        nreq = nreq.bearer_auth(tok);
    }
    if let Some(s) = sid.as_deref() {
        nreq = nreq.header("mcp-session-id", s);
    }
    let _ = nreq.send().await;
    Ok((status, sid, init_val))
}

pub async fn run_remote_ping(url: &str, token: Option<&str>) -> Result<()> {
    let mcp_url = normalize_mcp_url(url);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;
    let started = Instant::now();
    let (status, sid, init_val) = initialize_session(&client, &mcp_url, token).await?;
    let init_ms = started.elapsed().as_millis();

    let list_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });
    let (_, _, list_val) =
        send_mcp_jsonrpc(&client, &mcp_url, token, sid.as_deref(), &list_req).await?;
    let total_ms = started.elapsed().as_millis();

    let result = init_val.get("result").unwrap_or(&Value::Null);
    let server_name = result
        .pointer("/serverInfo/name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let server_version = result
        .pointer("/serverInfo/version")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let protocol_version = result
        .get("protocolVersion")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let tool_count = list_val
        .pointer("/result/tools")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);

    let summary = json!({
        "ok": true,
        "url": mcp_url,
        "http_status": status,
        "server_name": server_name,
        "server_version": server_version,
        "protocol_version": protocol_version,
        "tool_count": tool_count,
        "init_rtt_ms": init_ms,
        "total_rtt_ms": total_ms,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

pub async fn run_remote_call(
    url: &str,
    tool: &str,
    args_arg: Option<&str>,
    token: Option<&str>,
) -> Result<()> {
    let mcp_url = normalize_mcp_url(url);
    let raw_args = match args_arg {
        Some("-") => {
            let mut buf = String::new();
            std::io::stdin()
                .read_to_string(&mut buf)
                .context("failed to read JSON arguments from stdin")?;
            buf
        }
        Some(s) => s.to_string(),
        None => "{}".to_string(),
    };
    let parsed_args: Value = serde_json::from_str(raw_args.trim())
        .map_err(|e| anyhow!("invalid JSON arguments: {}", e))?;
    if !parsed_args.is_object() {
        bail!("tool arguments must be a JSON object");
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()?;
    let (_, sid, _) = initialize_session(&client, &mcp_url, token).await?;

    let call_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": tool,
            "arguments": parsed_args
        }
    });
    let (_, _, resp_val) =
        send_mcp_jsonrpc(&client, &mcp_url, token, sid.as_deref(), &call_req).await?;
    println!(
        "{}",
        serde_json::to_string_pretty(resp_val.get("result").unwrap_or(&resp_val))?
    );
    Ok(())
}

/// Build a JSON-RPC 2.0 error envelope for stdio bridge transport/HTTP failures so
/// stdio-only clients (e.g. Claude Desktop) never hang waiting for a response.
pub fn build_bridge_error_envelope(id: &Value, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": -32603,
            "message": message
        }
    })
}

/// Run a lightweight stdio <-> Streamable HTTP MCP bridge.
/// Reads newline-delimited JSON-RPC 2.0 frames from stdin, forwards them to a remote
/// `/mcp` endpoint with optional Bearer auth and automatic `mcp-session-id` tracking,
/// and writes JSON-RPC responses strictly to stdout (logs go to stderr).
pub async fn run_bridge(url: &str, token: Option<&str>) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let mcp_url = normalize_mcp_url(url);
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()?;

    let mut session_id: Option<String> = None;
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let frame: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_obj = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {}", e) }
                });
                let mut out = serde_json::to_string(&err_obj)?;
                out.push('\n');
                stdout.write_all(out.as_bytes()).await?;
                stdout.flush().await?;
                continue;
            }
        };

        let req_id = frame.get("id").cloned();
        let is_notification = req_id.is_none();

        let mut req = client
            .post(&mcp_url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .json(&frame);
        if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
            req = req.bearer_auth(tok);
        }
        if let Some(sid) = session_id.as_deref() {
            req = req.header("mcp-session-id", sid);
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if let Some(new_sid) = resp
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                {
                    session_id = Some(new_sid);
                }
                let body = resp.text().await.unwrap_or_default();
                if status == 404 && session_id.is_some() {
                    // Remote server restarted or expired the session; drop stale handle
                    session_id = None;
                }
                if is_notification {
                    continue;
                }
                let out_frames: Vec<Value> = if status >= 400 {
                    vec![build_bridge_error_envelope(
                        req_id.as_ref().unwrap_or(&Value::Null),
                        &format!(
                            "Remote MCP HTTP {}: {}",
                            status,
                            body.chars().take(240).collect::<String>()
                        ),
                    )]
                } else {
                    match extract_all_jsonrpc_payloads(&body) {
                        Ok(frames) => frames,
                        Err(e) => vec![build_bridge_error_envelope(
                            req_id.as_ref().unwrap_or(&Value::Null),
                            &format!("Invalid remote MCP response: {}", e),
                        )],
                    }
                };
                for out_val in out_frames {
                    let mut out = serde_json::to_string(&out_val)?;
                    out.push('\n');
                    stdout.write_all(out.as_bytes()).await?;
                }
                stdout.flush().await?;
            }
            Err(e) => {
                if !is_notification {
                    let out_val = build_bridge_error_envelope(
                        req_id.as_ref().unwrap_or(&Value::Null),
                        &format!("Bridge transport error: {}", e),
                    );
                    let mut out = serde_json::to_string(&out_val)?;
                    out.push('\n');
                    stdout.write_all(out.as_bytes()).await?;
                    stdout.flush().await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_mcp_urls() {
        assert_eq!(
            normalize_mcp_url("http://127.0.0.1:8787"),
            "http://127.0.0.1:8787/mcp"
        );
        assert_eq!(
            normalize_mcp_url("http://127.0.0.1:8787/mcp/"),
            "http://127.0.0.1:8787/mcp"
        );
        assert_eq!(
            normalize_mcp_url("https://home.example.com/mcp/g/dev"),
            "https://home.example.com/mcp/g/dev"
        );
    }

    #[test]
    fn extracts_json_from_plain_or_sse() {
        let plain = r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#;
        assert_eq!(
            extract_jsonrpc_payload(plain).unwrap()["result"]["ok"],
            true
        );

        let sse =
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[]}}\n\n";
        assert!(extract_jsonrpc_payload(sse).unwrap()["result"]["tools"].is_array());
    }

    #[test]
    fn builds_bridge_error_envelope_preserving_id() {
        let env = build_bridge_error_envelope(&json!(42), "upstream timeout");
        assert_eq!(env["jsonrpc"], "2.0");
        assert_eq!(env["id"], 42);
        assert_eq!(env["error"]["code"], -32603);
        assert_eq!(env["error"]["message"], "upstream timeout");
    }

    #[test]
    fn extracts_multiple_sse_frames_in_order() {
        let sse = concat!(
            "event: message\n",
            "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{\"progress\":50}}\n\n",
            "event: message\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"ok\":true}}\n\n"
        );
        let frames = extract_all_jsonrpc_payloads(sse).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0]["method"], "notifications/progress");
        assert_eq!(frames[1]["id"], 7);
    }
}
