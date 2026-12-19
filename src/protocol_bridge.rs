use crate::config::SecurityMode;
use crate::mcp::tools;
use crate::security::{check_tool_gate, extract_client_ip, verify_mcp_bearer};
use crate::state::AppState;
use anyhow::{anyhow, Result};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use rmcp::model::{JsonObject, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn default_true() -> bool {
    true
}

fn default_method() -> String {
    "GET".to_string()
}

fn default_timeout_secs() -> u64 {
    20
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestBridgeToolConfig {
    /// Slug used as `rest__<id>` in MCP tools/list
    pub id: String,
    /// Human-readable description shown to LLMs
    #[serde(default)]
    pub description: String,
    /// HTTP method: GET, POST, PUT, PATCH, DELETE
    #[serde(default = "default_method")]
    pub method: String,
    /// URL template supporting `{param}` placeholders (e.g. `http://127.0.0.1:8080/items/{id}`)
    pub url_template: String,
    /// Optional static headers (e.g. Authorization, X-Api-Key)
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Optional parameter names exposed in tool inputSchema (auto-detected from `{param}` in url_template too)
    #[serde(default)]
    pub params: Vec<String>,
    /// Optional JSON body template for POST/PUT/PATCH (supports `{param}` substitution)
    #[serde(default)]
    pub body_template: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub read_only_hint: bool,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
}

impl RestBridgeToolConfig {
    pub fn mcp_tool_name(&self) -> String {
        format!("rest__{}", self.id.trim())
    }

    /// Extract all `{param}` placeholders from `url_template` and `body_template` plus explicit `params`.
    pub fn all_param_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for p in &self.params {
            let trimmed = p.trim();
            if !trimmed.is_empty() && !names.iter().any(|x| x == trimmed) {
                names.push(trimmed.to_string());
            }
        }
        let re = regex::Regex::new(r"\{([a-zA-Z0-9_]+)\}").unwrap();
        for src in [&self.url_template, &self.body_template] {
            for cap in re.captures_iter(src) {
                if let Some(m) = cap.get(1) {
                    let s = m.as_str().to_string();
                    if !names.iter().any(|x| x == &s) {
                        names.push(s);
                    }
                }
            }
        }
        names
    }

    pub fn to_mcp_tool(&self) -> Tool {
        let mut props = Map::new();
        let params = self.all_param_names();
        for p in &params {
            props.insert(
                p.clone(),
                json!({ "type": "string", "description": format!("Parameter '{}'", p) }),
            );
        }
        let schema = json!({
            "type": "object",
            "properties": props,
        });
        let desc = if self.description.trim().is_empty() {
            format!("REST Bridge: {} {}", self.method.to_uppercase(), self.url_template)
        } else {
            format!(
                "{} [REST Bridge: {} {}]",
                self.description.trim(),
                self.method.to_uppercase(),
                self.url_template
            )
        };
        let mut t = Tool::new(
            self.mcp_tool_name(),
            desc,
            Arc::new(schema.as_object().cloned().unwrap_or_default()),
        );
        tools::sanitize_tool_schema_for_gemini(&mut t);
        t
    }
}

fn percent_encode_param(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn substitute_header_template(template: &str, args: &JsonObject) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        let val_str = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let safe_val: String = val_str
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect();
        out = out.replace(&format!("{{{}}}", k), &safe_val);
    }
    out.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
        .collect()
}

/// Safely substitute `{param}` placeholders into a JSON body template by JSON-escaping
/// string values so untrusted LLM arguments cannot break out of quotes and inject fields.
fn substitute_json_body_template(template: &str, args: &JsonObject) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        let escaped_val = match v {
            Value::String(s) => {
                let quoted = serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string());
                quoted[1..quoted.len().saturating_sub(1)].to_string()
            }
            other => other.to_string(),
        };
        out = out.replace(&format!("{{{}}}", k), &escaped_val);
    }
    out
}

fn substitute_url_template(template: &str, args: &JsonObject) -> Result<String> {
    let mut out = template.to_string();
    for (k, v) in args {
        let raw_val = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let encoded = percent_encode_param(&raw_val);
        out = out.replace(&format!("{{{}}}", k), &encoded);
    }
    let parsed = url::Url::parse(&out)
        .map_err(|e| anyhow!("INVALID_URL: rendered REST bridge URL '{}' is invalid: {}", out, e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(anyhow!(
            "INVALID_URL_SCHEME: REST bridge only allows http:// or https:// (got '{}')",
            parsed.scheme()
        ));
    }
    Ok(parsed.to_string())
}

pub async fn execute_rest_bridge_tool_detailed(
    cfg: &RestBridgeToolConfig,
    args: &JsonObject,
) -> Result<(String, u16, String)> {
    let url = substitute_url_template(&cfg.url_template, args)?;
    let method_str = cfg.method.trim().to_uppercase();
    let method = reqwest::Method::from_bytes(method_str.as_bytes())
        .map_err(|_| anyhow!("invalid HTTP method '{}'", method_str))?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(cfg.timeout_secs.clamp(3, 120)))
        .build()?;

    let mut req = client.request(method, &url);
    let mut has_content_type = false;
    for (k, v) in &cfg.headers {
        let key = k.trim();
        if !key.is_empty() {
            if key.eq_ignore_ascii_case("content-type") {
                has_content_type = true;
            }
            req = req.header(key, substitute_header_template(v, args));
        }
    }

    if !cfg.body_template.trim().is_empty() {
        let rendered_body = substitute_json_body_template(&cfg.body_template, args);
        if !has_content_type {
            req = req.header(reqwest::header::CONTENT_TYPE, "application/json");
        }
        req = req.body(rendered_body);
    }

    let mut resp = req.send().await?;
    let status = resp.status();
    // Stream response body with a strict 256 KiB cap to prevent OOM on large endpoints
    const MAX_BRIDGE_BYTES: usize = 256 * 1024;
    let mut buf = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        let remaining = MAX_BRIDGE_BYTES.saturating_sub(buf.len());
        if chunk.len() > remaining {
            buf.extend_from_slice(&chunk[..remaining]);
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&buf);
    let truncated: String = text.chars().take(16_000).collect();
    if status.is_success() {
        Ok((url, status.as_u16(), truncated))
    } else {
        Err(anyhow!("HTTP {} ({}): {}", status.as_u16(), url, truncated))
    }
}

pub async fn execute_rest_bridge_tool(
    cfg: &RestBridgeToolConfig,
    args: &JsonObject,
) -> Result<String> {
    let (_, _, body) = execute_rest_bridge_tool_detailed(cfg, args).await?;
    Ok(body)
}

// ---------------------------------------------------------------------------
// MCP -> OpenAPI 3.1.0 REST Bridge (`/api/openapi/*`)
// ---------------------------------------------------------------------------

pub fn openapi_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/openapi/docs", get(openapi_docs_html))
        .route("/api/openapi/openapi.json", get(openapi_spec_handler))
        .route("/api/openapi/tools/{tool_name}", post(openapi_call_tool_handler))
        .with_state(state)
}

async fn check_bridge_enabled(state: &AppState) -> Result<(), (StatusCode, Json<Value>)> {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "PLUGIN_DISABLED: 插件「协议桥接网关」未启用，请在 Web 控制台插件中心开启后再访问 OpenAPI 桥接。"
            })),
        ));
    }
    Ok(())
}

async fn authenticate_openapi(
    state: &AppState,
    headers: &HeaderMap,
    peer_ip: &str,
) -> Result<crate::security::AuthenticatedClient, (StatusCode, Json<Value>)> {
    let client_ip = extract_client_ip(headers, peer_ip);
    let bearer = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")));
    let cfg = state.config.read().await;
    verify_mcp_bearer(&cfg, bearer, &client_ip)
        .map_err(|e| (StatusCode::UNAUTHORIZED, Json(json!({ "error": e.to_string() }))))
}

async fn openapi_spec_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(resp) = check_bridge_enabled(&state).await {
        return resp.into_response();
    }
    let client = match authenticate_openapi(&state, &headers, &addr.ip().to_string()).await {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };

    let magpie_plugin_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
        .await;
    let cfg = state.config.read().await;
    let mut paths = Map::new();

    for t in tools::all_tool_definitions() {
        let name = t.name.as_ref();
        if !magpie_plugin_on && matches!(name, "model_list" | "model_ask" | "session_list") {
            continue;
        }
        if !cfg.is_tool_enabled_for_policy(&client.policy_id, name) {
            continue;
        }
        let path_key = format!("/api/openapi/tools/{}", t.name);
        paths.insert(
            path_key,
            json!({
                "post": {
                    "operationId": t.name,
                    "summary": t.description.as_deref().unwrap_or(""),
                    "requestBody": {
                        "required": false,
                        "content": {
                            "application/json": {
                                "schema": t.input_schema
                            }
                        }
                    },
                    "responses": {
                        "200": {
                            "description": "Tool execution result",
                            "content": {
                                "application/json": {
                                    "schema": { "type": "object" }
                                }
                            }
                        }
                    }
                }
            }),
        );
    }

    let is_readonly = cfg.security.mode == SecurityMode::Readonly;
    for rb in cfg
        .rest_bridges
        .iter()
        .filter(|r| r.enabled && (!is_readonly || r.read_only_hint))
    {
        let t = rb.to_mcp_tool();
        let path_key = format!("/api/openapi/tools/{}", t.name);
        paths.insert(
            path_key,
            json!({
                "post": {
                    "operationId": t.name,
                    "summary": t.description.as_deref().unwrap_or(""),
                    "requestBody": {
                        "required": false,
                        "content": {
                            "application/json": {
                                "schema": t.input_schema
                            }
                        }
                    },
                    "responses": {
                        "200": { "description": "REST Bridge execution result" }
                    }
                }
            }),
        );
    }

    let spec = json!({
        "openapi": "3.1.0",
        "info": {
            "title": "mcp-server-box OpenAPI Bridge",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Auto-generated OpenAPI 3.1 REST endpoints for enabled MCP tools (Bearer token protected)."
        },
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer"
                }
            }
        },
        "security": [{ "bearerAuth": [] }],
        "paths": paths
    });
    Json(spec).into_response()
}

async fn openapi_call_tool_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(tool_name): Path<String>,
    body: Option<Json<Value>>,
) -> impl IntoResponse {
    if let Err(resp) = check_bridge_enabled(&state).await {
        return resp.into_response();
    }
    let client = match authenticate_openapi(&state, &headers, &addr.ip().to_string()).await {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let rpm_limit = state.config.read().await.security.max_requests_per_minute;
    if let Err(retry_secs) = state
        .rate_limiter
        .check_token_rpm(&client.token_name, rpm_limit)
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": format!("RATE_LIMITED: exceeded {} requests/min (retry in {}s)", rpm_limit, retry_secs),
                "retry_after_secs": retry_secs
            })),
        )
            .into_response();
    }
    let args = body
        .and_then(|Json(v)| v.as_object().cloned())
        .unwrap_or_default();
    let args_summary = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string());
    let started = Instant::now();

    // Check REST bridge tool first
    let rest_match = {
        let cfg = state.config.read().await;
        cfg.rest_bridges
            .iter()
            .find(|r| r.enabled && r.mcp_tool_name() == tool_name)
            .cloned()
    };

    if let Some(rb) = rest_match {
        {
            let cfg = state.config.read().await;
            if let Err(e) = crate::security::check_kill_switch(&cfg) {
                return (StatusCode::FORBIDDEN, Json(json!({ "error": e.to_string() })))
                    .into_response();
            }
            if cfg.security.mode == SecurityMode::Readonly && !rb.read_only_hint {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "READONLY_MODE: mutating REST bridge blocked" })),
                )
                    .into_response();
            }
        }
        let approval_cfg = state.config.read().await.security.approval.clone();
        if let Some(reason) = state.approvals.check_requires_approval(
            &approval_cfg,
            &client.token_name,
            &tool_name,
            &args_summary,
        ) {
            if let Err(msg) = state
                .approvals
                .request_approval(
                    &approval_cfg,
                    &client.token_name,
                    &client.client_ip,
                    "openapi:protocol-bridge",
                    &tool_name,
                    &args_summary,
                    &reason,
                )
                .await
            {
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = state.db.insert_audit_with_context(
                    &client.token_name,
                    &client.client_ip,
                    "openapi:protocol-bridge",
                    "",
                    "OpenAPI Bridge",
                    &tool_name,
                    &args_summary,
                    dur,
                    "blocked",
                    Some(&msg),
                ) {
                    state.emit_audit(rec);
                }
                return (StatusCode::FORBIDDEN, Json(json!({ "error": msg }))).into_response();
            }
        }
        match execute_rest_bridge_tool(&rb, &args).await {
            Ok(raw_text) => {
                let redaction_cfg = state.config.read().await.security.redaction.clone();
                let (text, hits) = crate::redaction::redact_text(&raw_text, &redaction_cfg);
                let final_summary = if hits > 0 {
                    format!("{} [redacted:{}]", args_summary, hits)
                } else {
                    args_summary.clone()
                };
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = state.db.insert_audit_with_context(
                    &client.token_name,
                    &client.client_ip,
                    "openapi:protocol-bridge",
                    "",
                    "OpenAPI Bridge",
                    &tool_name,
                    &final_summary,
                    dur,
                    "ok",
                    None,
                ) {
                    state.emit_audit(rec);
                }
                return Json(json!({
                    "ok": true,
                    "tool": tool_name,
                    "redacted_hits": hits,
                    "duration_ms": dur,
                    "result": text,
                }))
                .into_response();
            }
            Err(e) => {
                let msg = e.to_string();
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = state.db.insert_audit_with_context(
                    &client.token_name,
                    &client.client_ip,
                    "openapi:protocol-bridge",
                    "",
                    "OpenAPI Bridge",
                    &tool_name,
                    &args_summary,
                    dur,
                    "error",
                    Some(&msg),
                ) {
                    state.emit_audit(rec);
                }
                return (StatusCode::BAD_GATEWAY, Json(json!({ "error": msg })))
                    .into_response();
            }
        }
    }

    // Plugin gate for built-in Magpie Gateway tools
    if matches!(tool_name.as_str(), "model_list" | "model_ask" | "session_list")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
            .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "PLUGIN_DISABLED: 插件「Magpie 网关」已停用，请在插件中心开启后再调用。"
            })),
        )
            .into_response();
    }

    let audit_ws = args
        .get("workspace")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("openapi")
        .to_string();

    // Built-in tool execution with policy gate, HITL approval, and redaction
    let gate_res = {
        let cfg = state.config.read().await;
        check_tool_gate(&cfg, &client.policy_id, &tool_name)
    };
    if let Err(e) = gate_res {
        let msg = e.to_string();
        let dur = started.elapsed().as_millis() as i64;
        if let Ok(rec) = state.db.insert_audit_with_context(
            &client.token_name,
            &client.client_ip,
            &audit_ws,
            "",
            "OpenAPI Bridge",
            &tool_name,
            &args_summary,
            dur,
            "blocked",
            Some(&msg),
        ) {
            state.emit_audit(rec);
        }
        return (StatusCode::FORBIDDEN, Json(json!({ "error": msg }))).into_response();
    }

    let approval_cfg = state.config.read().await.security.approval.clone();
    if let Some(reason) = state.approvals.check_requires_approval(
        &approval_cfg,
        &client.token_name,
        &tool_name,
        &args_summary,
    ) {
        if let Err(msg) = state
            .approvals
            .request_approval(
                &approval_cfg,
                &client.token_name,
                &client.client_ip,
                &audit_ws,
                &tool_name,
                &args_summary,
                &reason,
            )
            .await
        {
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = state.db.insert_audit_with_context(
                &client.token_name,
                &client.client_ip,
                &audit_ws,
                "",
                "OpenAPI Bridge",
                &tool_name,
                &args_summary,
                dur,
                "blocked",
                Some(&msg),
            ) {
                state.emit_audit(rec);
            }
            return (StatusCode::FORBIDDEN, Json(json!({ "error": msg }))).into_response();
        }
    }

    match tools::dispatch_tool(&state, &client, &tool_name, &args).await {
        Ok(mut contents) => {
            let redaction_cfg = state.config.read().await.security.redaction.clone();
            let hits = crate::redaction::redact_contents(&mut contents, &redaction_cfg);
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = state.db.insert_audit_with_context(
                &client.token_name,
                &client.client_ip,
                &audit_ws,
                "",
                "OpenAPI Bridge",
                &tool_name,
                &args_summary,
                dur,
                "ok",
                None,
            ) {
                state.emit_audit(rec);
            }
            Json(json!({
                "ok": true,
                "tool": tool_name,
                "redacted_hits": hits,
                "duration_ms": dur,
                "content": contents,
            }))
            .into_response()
        }
        Err(e) => {
            let msg = e.to_string();
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = state.db.insert_audit_with_context(
                &client.token_name,
                &client.client_ip,
                &audit_ws,
                "",
                "OpenAPI Bridge",
                &tool_name,
                &args_summary,
                dur,
                "error",
                Some(&msg),
            ) {
                state.emit_audit(rec);
            }
            (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    }
}

async fn openapi_docs_html(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if let Err(resp) = check_bridge_enabled(&state).await {
        return resp.into_response();
    }
    Html(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>mcp-server-box OpenAPI Bridge Docs</title>
<style>
  body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; margin: 0; padding: 24px; background: #0f172a; color: #e2e8f0; }
  .wrap { max-width: 980px; margin: 0 auto; }
  h1 { margin: 0 0 8px; font-size: 22px; }
  .sub { color: #94a3b8; font-size: 13px; margin-bottom: 18px; }
  .bar { display: flex; gap: 8px; margin-bottom: 18px; }
  input, textarea { background: #1e293b; border: 1px solid #334155; color: #f8fafc; border-radius: 6px; padding: 8px 10px; font-family: monospace; }
  input { flex: 1; }
  button { background: #2563eb; color: #fff; border: 0; border-radius: 6px; padding: 8px 14px; cursor: pointer; font-weight: 600; }
  button:hover { background: #1d4ed8; }
  .card { background: #1e293b; border: 1px solid #334155; border-radius: 8px; padding: 12px 14px; margin-bottom: 10px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .badge { background: #0ea5e9; color: #0f172a; font-weight: 700; font-size: 11px; padding: 2px 6px; border-radius: 4px; }
  pre { background: #020617; padding: 10px; border-radius: 6px; overflow: auto; font-size: 12px; max-height: 240px; }
</style>
</head>
<body>
<div class="wrap">
  <h1>mcp-server-box OpenAPI 3.1 Bridge</h1>
  <div class="sub">将已授权 MCP 工具映射为标准 REST 接口（适配 Open WebUI / Dify / 快捷指令）。输入 MCP Bearer Token 加载工具列表并在线调试。</div>
  <div class="bar">
    <input id="tok" type="password" placeholder="粘贴 MCP Bearer Token (mcp_live_...)" />
    <button onclick="loadSpec()">加载 OpenAPI Schema</button>
  </div>
  <div id="list"></div>
</div>
<script>
window.addEventListener('DOMContentLoaded', () => {
  const hash = window.location.hash || '';
  if (hash.startsWith('#token=')) {
    const t = decodeURIComponent(hash.slice('#token='.length));
    if (t) {
      document.getElementById('tok').value = t;
      history.replaceState(null, '', window.location.pathname);
      loadSpec();
    }
  }
});
async function loadSpec() {
  const tok = document.getElementById('tok').value.trim();
  const list = document.getElementById('list');
  list.innerHTML = '加载中...';
  const res = await fetch('/api/openapi/openapi.json', { headers: { Authorization: 'Bearer ' + tok } });
  const data = await res.json();
  if (!res.ok) { list.innerHTML = '<pre>' + JSON.stringify(data, null, 2) + '</pre>'; return; }
  list.textContent = '';
  for (const [path, item] of Object.entries(data.paths || {})) {
    const op = item.post || {};
    const div = document.createElement('div');
    div.className = 'card';

    const head = document.createElement('div');
    head.className = 'head';

    const titleWrap = document.createElement('div');
    const badge = document.createElement('span');
    badge.className = 'badge';
    badge.textContent = 'POST';
    const codeEl = document.createElement('code');
    codeEl.style.marginLeft = '6px';
    codeEl.textContent = path;
    titleWrap.appendChild(badge);
    titleWrap.appendChild(codeEl);

    const btn = document.createElement('button');
    btn.textContent = '执行';

    head.appendChild(titleWrap);
    head.appendChild(btn);

    const sub = document.createElement('div');
    sub.className = 'sub';
    sub.style.margin = '6px 0 8px';
    sub.textContent = op.summary || '';

    const ta = document.createElement('textarea');
    ta.rows = 3;
    ta.style.width = '100%';
    ta.style.boxSizing = 'border-box';
    ta.value = '{}';

    const pre = document.createElement('pre');
    pre.style.display = 'none';
    pre.style.marginTop = '8px';

    btn.addEventListener('click', () => runTool(path, ta, pre));

    div.appendChild(head);
    div.appendChild(sub);
    div.appendChild(ta);
    div.appendChild(pre);
    list.appendChild(div);
  }
}
async function runTool(path, ta, out) {
  const tok = document.getElementById('tok').value.trim();
  out.style.display = 'block';
  out.textContent = '执行中...';
  try {
    const body = JSON.parse(ta.value || '{}');
    const res = await fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + tok },
      body: JSON.stringify(body)
    });
    const data = await res.json();
    out.textContent = JSON.stringify(data, null, 2);
  } catch (e) {
    out.textContent = '错误: ' + e.message;
  }
}
</script>
</body>
</html>"#,
    )
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_template_encodes_traversal_and_blocks_non_http_schemes() {
        let mut args = JsonObject::new();
        args.insert("id".to_string(), json!("../../admin/secret?x=1"));
        let rendered =
            substitute_url_template("http://127.0.0.1:8080/items/{id}", &args).unwrap();
        assert!(!rendered.contains("/../"));
        assert!(rendered.contains("%2F"));

        let err = substitute_url_template("file:///etc/passwd", &JsonObject::new());
        assert!(err.is_err());
    }

    #[test]
    fn json_body_template_escapes_injection_and_header_strips_crlf() {
        let mut args = JsonObject::new();
        args.insert(
            "title".to_string(),
            json!("hi\", \"role\": \"admin\", \"x\": \"y"),
        );
        let body = substitute_json_body_template(
            r#"{"title": "{title}", "role": "user"}"#,
            &args,
        );
        let parsed: Value = serde_json::from_str(&body).expect("must remain valid JSON");
        assert_eq!(parsed["role"], "user");
        assert_eq!(parsed["title"], "hi\", \"role\": \"admin\", \"x\": \"y");

        let mut hargs = JsonObject::new();
        hargs.insert("tok".to_string(), json!("abc\r\nX-Evil: 1"));
        let hdr = substitute_header_template("Bearer {tok}", &hargs);
        assert!(!hdr.contains('\r') && !hdr.contains('\n'));
    }
}
