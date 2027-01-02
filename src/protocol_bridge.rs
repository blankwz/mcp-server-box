use crate::config::SecurityMode;
use crate::mcp::tools;
use crate::security::{check_tool_gate, extract_client_ip, verify_mcp_bearer};
use crate::state::AppState;
use anyhow::{anyhow, Result};
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use rmcp::model::{JsonObject, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex};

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
            format!(
                "REST Bridge: {} {}",
                self.method.to_uppercase(),
                self.url_template
            )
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
    let parsed = url::Url::parse(&out).map_err(|e| {
        anyhow!(
            "INVALID_URL: rendered REST bridge URL '{}' is invalid: {}",
            out,
            e
        )
    })?;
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

    let client = crate::state::shared_local_http_client();

    let mut req = client
        .request(method, &url)
        .timeout(Duration::from_secs(cfg.timeout_secs.clamp(3, 120)));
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
        .route(
            "/api/openapi/tools/{tool_name}",
            post(openapi_call_tool_handler),
        )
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
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        });
    let tunnel_url = state.tunnel.try_cached_tray_info().1;
    let cfg = state.config.read().await;
    if let Err(e) = crate::security::check_allowed_host_for_request(
        &cfg.server.allowed_hosts,
        &cfg.server.bind,
        tunnel_url.as_deref(),
        headers,
        peer_ip,
    ) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": e.to_string() })),
        ));
    }
    verify_mcp_bearer(&cfg, bearer, &client_ip).map_err(|e| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": e.to_string() })),
        )
    })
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
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": e.to_string() })),
                )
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
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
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
                    )
                    .await
                {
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
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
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
                    )
                    .await
                {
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
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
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
                    )
                    .await
                {
                    state.emit_audit(rec);
                }
                return (StatusCode::BAD_GATEWAY, Json(json!({ "error": msg }))).into_response();
            }
        }
    }

    // Plugin gate for built-in Magpie Gateway tools
    if matches!(
        tool_name.as_str(),
        "model_list" | "model_ask" | "session_list"
    ) && !state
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

    // Built-in tool execution with human-only, plugin, profile, policy gate, HITL approval, and redaction
    if crate::mcp::is_human_only_operation(&tool_name) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": format!("HUMAN_ONLY_OPERATION: '{}' is restricted to Admin Web UI or local CLI", tool_name)
            })),
        )
            .into_response();
    }
    if tool_name == "batch_pipeline"
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BATCH_PIPELINE)
            .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: builtin:batch-pipeline is disabled" })),
        )
            .into_response();
    }
    if tool_name.starts_with("gemini_api_")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
            .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: builtin:gemini-api is disabled" })),
        )
            .into_response();
    }
    if tool_name.starts_with("gemini_web_")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
            .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: builtin:gemini-web is disabled" })),
        )
            .into_response();
    }
    if (tool_name.starts_with("bot_")
        || tool_name.starts_with("patrol_")
        || tool_name.starts_with("worker_"))
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
            .await
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: builtin:bot-factory is disabled" })),
        )
            .into_response();
    }
    let gate_res = {
        let cfg = state.config.read().await;
        let profile = cfg.tool_profile_for_token(&client.token_name);
        if !cfg.is_tool_allowed_by_profile(&profile, &tool_name) {
            Err(anyhow!(
                "TOOL_PROFILE_BLOCKED: tool '{}' is not permitted under token profile '{}'",
                tool_name,
                profile
            ))
        } else {
            check_tool_gate(&cfg, &client.policy_id, &tool_name)
        }
    };
    if let Err(e) = gate_res {
        let msg = e.to_string();
        let dur = started.elapsed().as_millis() as i64;
        if let Ok(rec) = state
            .db
            .insert_audit_with_context_async(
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
            )
            .await
        {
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
            if let Ok(rec) = state
                .db
                .insert_audit_with_context_async(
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
                )
                .await
            {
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
            if let Ok(rec) = state
                .db
                .insert_audit_with_context_async(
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
                )
                .await
            {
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
            if let Ok(rec) = state
                .db
                .insert_audit_with_context_async(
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
                )
                .await
            {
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
        let rendered = substitute_url_template("http://127.0.0.1:8080/items/{id}", &args).unwrap();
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
        let body = substitute_json_body_template(r#"{"title": "{title}", "role": "user"}"#, &args);
        let parsed: Value = serde_json::from_str(&body).expect("must remain valid JSON");
        assert_eq!(parsed["role"], "user");
        assert_eq!(parsed["title"], "hi\", \"role\": \"admin\", \"x\": \"y");

        let mut hargs = JsonObject::new();
        hargs.insert("tok".to_string(), json!("abc\r\nX-Evil: 1"));
        let hdr = substitute_header_template("Bearer {tok}", &hargs);
        assert!(!hdr.contains('\r') && !hdr.contains('\n'));
    }

    #[test]
    fn jsonl_tool_prompt_and_token_budget_are_compact_and_valid() {
        let schema = json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "start_line": { "type": "integer" }
            },
            "required": ["path"]
        });
        let schema_obj = schema.as_object().cloned().unwrap();
        let tool = Tool::new(
            "fs_read",
            "Read file lines from workspace",
            Arc::new(schema_obj),
        );
        let bytes = estimate_tool_schema_bytes(&tool);
        let tokens = estimate_tokens_from_bytes(bytes);
        assert!(bytes > 40);
        assert!(tokens >= 10);
        assert_eq!(budget_level_for_tokens(tokens), "healthy");
        assert_eq!(budget_level_for_tokens(6000), "warn");
        assert_eq!(budget_level_for_tokens(12000), "heavy");

        let prompt = compile_jsonl_tool_prompt(&[tool], "mcp-server-box");
        assert!(prompt.contains("JSONL"));
        assert!(prompt.contains("fs_read"));
        assert!(prompt.contains("path*"));
        assert!(prompt.contains("start_line"));
    }
}

// ---------------------------------------------------------------------------
// Schema Token Budget & Compact JSONL Tool Calling Prompt Compiler (v0.32.0)
// ---------------------------------------------------------------------------

pub fn estimate_tool_schema_bytes(t: &Tool) -> usize {
    let serialized = serde_json::to_string(&json!({
        "name": t.name,
        "description": t.description.as_deref().unwrap_or(""),
        "inputSchema": t.input_schema,
    }))
    .unwrap_or_default();
    serialized.len()
}

pub fn estimate_tokens_from_bytes(bytes: usize) -> usize {
    if bytes == 0 {
        0
    } else {
        bytes.div_ceil(4)
    }
}

pub fn budget_level_for_tokens(tokens: usize) -> &'static str {
    if tokens <= 4_000 {
        "healthy"
    } else if tokens <= 10_000 {
        "warn"
    } else {
        "heavy"
    }
}

/// Compile a compact JSONL tool-calling prompt (inspired by MCP-SuperAssistant v0.5.7+)
/// so web AI chats without native MCP support can emit reliable single-line JSONL calls.
pub fn compile_jsonl_tool_prompt(tools: &[Tool], server_title: &str) -> String {
    let title = if server_title.trim().is_empty() {
        "mcp-server-box"
    } else {
        server_title.trim()
    };
    let mut out = String::new();
    out.push_str(&format!(
        "# {} — Compact JSONL Tool Calling Protocol\n\n",
        title
    ));
    out.push_str("When you need to invoke a tool, emit ONE single-line JSON object per call inside a ```jsonl fenced block (never split a JSON object across multiple lines):\n");
    out.push_str("```jsonl\n");
    out.push_str(
        "{\"type\":\"tool_call\",\"id\":\"c1\",\"name\":\"<tool_name>\",\"arguments\":{...}}\n",
    );
    out.push_str("```\n");
    out.push_str("Rules:\n");
    out.push_str("- Only call tools listed below; parameters marked with `*` are required.\n");
    out.push_str("- Wait for the tool result (`{\"type\":\"tool_result\",\"id\":\"c1\",\"output\":...}`) before continuing.\n\n");
    out.push_str(&format!("## Available Tools ({})\n", tools.len()));

    for t in tools {
        let schema_val = Value::Object((*t.input_schema).clone());
        let required: Vec<String> = schema_val
            .get("required")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let mut params = Vec::new();
        if let Some(props) = schema_val.get("properties").and_then(|v| v.as_object()) {
            for (k, _) in props {
                if required.iter().any(|r| r == k) {
                    params.push(format!("{}*", k));
                } else {
                    params.push(k.clone());
                }
            }
        }
        let desc = t
            .description
            .as_deref()
            .unwrap_or("")
            .replace(['\r', '\n'], " ");
        let short_desc: String = desc.chars().take(120).collect();
        out.push_str(&format!(
            "- `{}({})`: {}\n",
            t.name,
            params.join(", "),
            short_desc.trim()
        ));
    }
    out
}

/// Collect all currently enabled tools (built-in + cached upstreams + REST bridges)
/// optionally filtered by a Tool Group ID or built-in Tool Profile.
pub async fn collect_tools_for_scope(
    state: &AppState,
    group_id: Option<&str>,
    profile: Option<&str>,
) -> Vec<Tool> {
    let magpie_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
        .await;
    let bot_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
        .await;
    let gemini_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
        .await;
    let gemini_web_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
        .await;

    let cfg = state.config.read().await;
    let group_cfg = group_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|gid| cfg.tool_groups.iter().find(|g| g.id == gid && g.enabled))
        .cloned();
    let prof = profile.map(str::trim).unwrap_or("");

    let mut list = Vec::new();
    for t in tools::all_tool_definitions() {
        let name = t.name.as_ref();
        if !magpie_on && matches!(name, "model_list" | "model_ask" | "session_list") {
            continue;
        }
        if !bot_on && name.starts_with("bot_") {
            continue;
        }
        if !gemini_on && name.starts_with("gemini_api_") {
            continue;
        }
        if !gemini_web_on && name.starts_with("gemini_web_") {
            continue;
        }
        if !prof.is_empty() && !crate::config::tool_allowed_by_profile(prof, name) {
            continue;
        }
        if let Some(ref g) = group_cfg {
            if !g.matches_tool(name) {
                continue;
            }
        }
        list.push(t);
    }

    // Include cached upstream tools (allowlist-free preview for admin budget/prompt)
    for u in cfg.upstreams.iter().filter(|u| u.enabled) {
        let st = state.upstream_pool.get_status(&u.id, u.enabled).await;
        for summary in st.tools {
            let name = summary.prefixed_name.as_str();
            if !prof.is_empty() && !crate::config::tool_allowed_by_profile(prof, name) {
                continue;
            }
            if let Some(ref g) = group_cfg {
                if !g.matches_tool(name) {
                    continue;
                }
            }
            let schema = json!({ "type": "object", "properties": {} });
            let schema_obj = schema.as_object().cloned().unwrap_or_default();
            list.push(Tool::new(
                summary.prefixed_name,
                summary.description,
                Arc::new(schema_obj),
            ));
        }
    }

    let is_readonly = cfg.security.mode == SecurityMode::Readonly;
    for rb in cfg
        .rest_bridges
        .iter()
        .filter(|r| r.enabled && (!is_readonly || r.read_only_hint))
    {
        let t = rb.to_mcp_tool();
        let name = t.name.as_ref();
        if !prof.is_empty() && !crate::config::tool_allowed_by_profile(prof, name) {
            continue;
        }
        if let Some(ref g) = group_cfg {
            if !g.matches_tool(name) {
                continue;
            }
        }
        list.push(t);
    }

    list
}

// ---------------------------------------------------------------------------
// Legacy MCP SSE Compatibility Bridge (`/sse`, `/sse/g/{group}`, `/message`)
// ---------------------------------------------------------------------------

struct SseSession {
    tx: mpsc::Sender<String>,
    client: crate::security::AuthenticatedClient,
    group_id: Option<String>,
    created_at: Instant,
}

fn sse_sessions() -> &'static Mutex<HashMap<String, SseSession>> {
    static HUB: OnceLock<Mutex<HashMap<String, SseSession>>> = OnceLock::new();
    HUB.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn sse_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/sse", get(sse_connect_root))
        .route("/sse/g/{group}", get(sse_connect_group))
        .route("/message", post(sse_message_handler))
        .with_state(state)
}

#[derive(Deserialize, Default)]
struct SseAuthQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Deserialize)]
struct SseMessageQuery {
    #[serde(rename = "sessionId")]
    session_id: String,
}

async fn authenticate_sse(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
    peer_ip: &str,
) -> Result<crate::security::AuthenticatedClient, (StatusCode, Json<Value>)> {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
        .await
    {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "PLUGIN_DISABLED: builtin:protocol-bridge is disabled" })),
        ));
    }
    let client_ip = extract_client_ip(headers, peer_ip);
    let header_bearer = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        });
    let (token, auth_source) = if let Some(b) = header_bearer {
        (Some(b), crate::security::McpAuthSource::Bearer)
    } else {
        (
            query_token.map(str::trim).filter(|s| !s.is_empty()),
            crate::security::McpAuthSource::UrlToken,
        )
    };
    let tunnel_url = state.tunnel.try_cached_tray_info().1;
    let cfg = state.config.read().await;
    if let Err(e) = crate::security::check_allowed_host_for_request(
        &cfg.server.allowed_hosts,
        &cfg.server.bind,
        tunnel_url.as_deref(),
        headers,
        peer_ip,
    ) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": e.to_string() })),
        ));
    }
    crate::security::verify_mcp_credential(&cfg, token, auth_source, &client_ip).map_err(|e| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": e.to_string() })),
        )
    })
}

async fn sse_connect_root(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<SseAuthQuery>,
) -> impl IntoResponse {
    sse_connect_impl(state, addr, headers, q.token, None).await
}

async fn sse_connect_group(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(group): Path<String>,
    Query(q): Query<SseAuthQuery>,
) -> impl IntoResponse {
    sse_connect_impl(state, addr, headers, q.token, Some(group)).await
}

async fn sse_connect_impl(
    state: Arc<AppState>,
    addr: SocketAddr,
    headers: HeaderMap,
    query_token: Option<String>,
    group_id: Option<String>,
) -> axum::response::Response {
    let client = match authenticate_sse(
        &state,
        &headers,
        query_token.as_deref(),
        &addr.ip().to_string(),
    )
    .await
    {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };

    if let Some(ref gid) = group_id {
        let cfg = state.config.read().await;
        if !cfg.tool_groups.iter().any(|g| g.id == *gid && g.enabled) {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("tool group '{}' not found or disabled", gid) })),
            )
                .into_response();
        }
    }

    let session_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel::<String>(64);
    {
        let mut hub = sse_sessions().lock().await;
        // Opportunistically prune closed or stale (>6h) sessions
        hub.retain(|_, s| {
            !s.tx.is_closed() && s.created_at.elapsed() < Duration::from_secs(21_600)
        });
        const MAX_SSE_SESSIONS: usize = 128;
        if hub.len() >= MAX_SSE_SESSIONS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "SSE_SESSION_LIMIT_REACHED: too many active SSE sessions" })),
            )
                .into_response();
        }
        hub.insert(
            session_id.clone(),
            SseSession {
                tx,
                client,
                group_id,
                created_at: Instant::now(),
            },
        );
    }

    let endpoint_uri = format!("/message?sessionId={}", session_id);
    let sid_for_cleanup = session_id.clone();

    let stream = futures_util::stream::unfold(
        (Some(endpoint_uri), rx, sid_for_cleanup),
        |(mut init_endpoint, mut rx, sid)| async move {
            if let Some(ep) = init_endpoint.take() {
                let ev = Ok::<Event, Infallible>(Event::default().event("endpoint").data(ep));
                return Some((ev, (None, rx, sid)));
            }
            match rx.recv().await {
                Some(payload) => {
                    let ev =
                        Ok::<Event, Infallible>(Event::default().event("message").data(payload));
                    Some((ev, (None, rx, sid)))
                }
                None => {
                    sse_sessions().lock().await.remove(&sid);
                    None
                }
            }
        },
    );

    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(20))
                .text("ping"),
        )
        .into_response()
}

async fn sse_message_handler(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SseMessageQuery>,
    Json(req): Json<Value>,
) -> impl IntoResponse {
    let (tx, client, group_id) = {
        let hub = sse_sessions().lock().await;
        let Some(sess) = hub.get(&q.session_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "SSE session not found or expired" })),
            )
                .into_response();
        };
        (sess.tx.clone(), sess.client.clone(), sess.group_id.clone())
    };

    // Re-check Kill Switch and token revocation/expiry on every SSE /message request
    {
        let cfg = state.config.read().await;
        if cfg.security.kill_switch {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "KILL_SWITCH_ACTIVE: server is paused by Kill Switch" })),
            )
                .into_response();
        }
        let token_still_active = cfg.tokens.iter().any(|t| {
            t.name == client.token_name
                && !t.revoked
                && t.expires_at
                    .map(|exp| exp > chrono::Utc::now())
                    .unwrap_or(true)
        });
        if !token_still_active {
            sse_sessions().lock().await.remove(&q.session_id);
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "SSE session token has been revoked or expired" })),
            )
                .into_response();
        }
    }

    let id = req.get("id").cloned();
    let method = req
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no id) require no JSON-RPC response
    if id.is_none() || method == "notifications/initialized" {
        return StatusCode::ACCEPTED.into_response();
    }
    let rpc_id = id.unwrap();

    let response_payload = match method.as_str() {
        "initialize" => {
            let server_name = state
                .config
                .read()
                .await
                .server
                .mcp_title
                .clone()
                .unwrap_or_else(|| "mcp-server-box".to_string());
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": server_name,
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })
        }
        "ping" => json!({ "jsonrpc": "2.0", "id": rpc_id, "result": {} }),
        "tools/list" => {
            let tools_list =
                collect_sse_tools_for_client(&state, &client, group_id.as_deref()).await;
            let serialized: Vec<Value> = tools_list
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description.as_deref().unwrap_or(""),
                        "inputSchema": t.input_schema,
                    })
                })
                .collect();
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": { "tools": serialized }
            })
        }
        "tools/call" => {
            let tool_name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let args = params
                .get("arguments")
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            match execute_sse_tool_call(&state, &client, group_id.as_deref(), &tool_name, &args)
                .await
            {
                Ok(contents) => json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": {
                        "content": contents,
                        "isError": false
                    }
                }),
                Err(err_msg) => json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": {
                        "content": [{ "type": "text", "text": err_msg }],
                        "isError": true
                    }
                }),
            }
        }
        other => json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {}", other)
            }
        }),
    };

    if let Ok(line) = serde_json::to_string(&response_payload) {
        let _ = tx.send(line).await;
    }

    (StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response()
}

async fn collect_sse_tools_for_client(
    state: &AppState,
    client: &crate::security::AuthenticatedClient,
    group_id: Option<&str>,
) -> Vec<Tool> {
    let magpie_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
        .await;
    let bot_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
        .await;
    let gemini_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
        .await;
    let gemini_web_on = state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
        .await;

    let cfg = state.config.read().await;
    let group_cfg = group_id
        .and_then(|gid| cfg.tool_groups.iter().find(|g| g.id == gid && g.enabled))
        .cloned();
    let token_profile = cfg
        .tokens
        .iter()
        .find(|t| t.name == client.token_name)
        .map(|t| t.tool_profile.clone())
        .unwrap_or_default();

    let mut out = Vec::new();
    for t in tools::all_tool_definitions() {
        let name = t.name.as_ref();
        if !magpie_on && matches!(name, "model_list" | "model_ask" | "session_list") {
            continue;
        }
        if !bot_on && name.starts_with("bot_") {
            continue;
        }
        if !gemini_on && name.starts_with("gemini_api_") {
            continue;
        }
        if !gemini_web_on && name.starts_with("gemini_web_") {
            continue;
        }
        if !cfg.is_tool_enabled_for_policy(&client.policy_id, name) {
            continue;
        }
        if !token_profile.is_empty()
            && !crate::config::tool_allowed_by_profile(&token_profile, name)
        {
            continue;
        }
        if let Some(ref g) = group_cfg {
            if !g.matches_tool(name) {
                continue;
            }
        }
        out.push(t);
    }

    for t in state
        .upstream_pool
        .list_tools_for_policy(&cfg, &client.policy_id)
        .await
    {
        let name = t.name.as_ref();
        if !token_profile.is_empty()
            && !crate::config::tool_allowed_by_profile(&token_profile, name)
        {
            continue;
        }
        if let Some(ref g) = group_cfg {
            if !g.matches_tool(name) {
                continue;
            }
        }
        out.push(t);
    }

    let is_readonly = cfg.security.mode == SecurityMode::Readonly;
    for rb in cfg
        .rest_bridges
        .iter()
        .filter(|r| r.enabled && (!is_readonly || r.read_only_hint))
    {
        let t = rb.to_mcp_tool();
        let name = t.name.as_ref();
        if let Some(ref g) = group_cfg {
            if !g.matches_tool(name) {
                continue;
            }
        }
        out.push(t);
    }
    out
}

async fn execute_sse_tool_call(
    state: &Arc<AppState>,
    client: &crate::security::AuthenticatedClient,
    group_id: Option<&str>,
    tool_name: &str,
    args: &JsonObject,
) -> std::result::Result<Value, String> {
    if tool_name.is_empty() {
        return Err("INVALID_ARGUMENT: tool name is required".to_string());
    }
    if crate::mcp::is_human_only_operation(tool_name) {
        return Err(format!(
            "HUMAN_ONLY_OPERATION: '{}' is restricted to Admin Web UI or local CLI",
            tool_name
        ));
    }
    let started = Instant::now();
    let args_summary = serde_json::to_string(args).unwrap_or_else(|_| "{}".to_string());

    let rpm_limit = {
        let cfg = state.config.read().await;
        crate::security::check_kill_switch(&cfg).map_err(|e| e.to_string())?;
        let profile = cfg.tool_profile_for_token(&client.token_name);
        if !cfg.is_tool_allowed_by_profile(&profile, tool_name) {
            return Err(format!(
                "TOOL_PROFILE_BLOCKED: tool '{}' is not permitted under token profile '{}'",
                tool_name, profile
            ));
        }
        cfg.security.max_requests_per_minute
    };
    if let Err(retry_secs) = state
        .rate_limiter
        .check_token_rpm(&client.token_name, rpm_limit)
    {
        return Err(format!(
            "RATE_LIMITED: exceeded {} requests/min (retry in {}s)",
            rpm_limit, retry_secs
        ));
    }

    // Check group membership if connected via /sse/g/{group}
    if let Some(gid) = group_id {
        let cfg = state.config.read().await;
        if let Some(g) = cfg.tool_groups.iter().find(|g| g.id == gid && g.enabled) {
            if !g.matches_tool(tool_name) {
                return Err(format!(
                    "GROUP_DENIED: tool '{}' is not permitted in group '{}'",
                    tool_name, gid
                ));
            }
        }
    }

    // Check REST bridge tool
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
            crate::security::check_kill_switch(&cfg).map_err(|e| e.to_string())?;
            if !rb.read_only_hint
                && (cfg.security.mode == SecurityMode::Readonly
                    || (client.policy_id == "low"
                        && !cfg.is_tool_enabled_for_policy(&client.policy_id, tool_name)))
            {
                return Err("POLICY_DENIED: mutating REST bridge blocked".to_string());
            }
        }
        let raw = execute_rest_bridge_tool(&rb, args)
            .await
            .map_err(|e| e.to_string())?;
        let redaction_cfg = state.config.read().await.security.redaction.clone();
        let (text, _) = crate::redaction::redact_text(&raw, &redaction_cfg);
        return Ok(json!([{ "type": "text", "text": text }]));
    }

    // Check upstream proxied tool
    let upstream_match = {
        let cfg = state.config.read().await;
        state
            .upstream_pool
            .resolve_proxied_tool(&cfg, tool_name)
            .await
    };
    if let Some((upstream_cfg, remote_name, is_ro)) = upstream_match {
        {
            let cfg = state.config.read().await;
            crate::security::check_kill_switch(&cfg).map_err(|e| e.to_string())?;
            if cfg.security.mode == SecurityMode::Readonly && !is_ro {
                return Err("READONLY_MODE: mutating upstream tool blocked".to_string());
            }
            let allowed_tools = state
                .upstream_pool
                .list_tools_for_policy(&cfg, &client.policy_id)
                .await;
            if !allowed_tools.iter().any(|t| t.name.as_ref() == tool_name) {
                return Err(format!(
                    "POLICY_DENIED: upstream tool '{}' is not permitted for policy '{}'",
                    tool_name, client.policy_id
                ));
            }
        }
        let mut contents = state
            .upstream_pool
            .call_proxied_tool(&upstream_cfg, &remote_name, args)
            .await
            .map_err(|e| e.to_string())?;
        let redaction_cfg = state.config.read().await.security.redaction.clone();
        crate::redaction::redact_contents(&mut contents, &redaction_cfg);
        return serde_json::to_value(contents).map_err(|e| e.to_string());
    }

    // Enforce builtin plugin enablement gates before built-in dispatch
    if matches!(tool_name, "model_list" | "model_ask" | "session_list")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
            .await
    {
        return Err("PLUGIN_DISABLED: builtin:magpie-gateway is disabled".to_string());
    }
    if tool_name == "batch_pipeline"
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BATCH_PIPELINE)
            .await
    {
        return Err("PLUGIN_DISABLED: builtin:batch-pipeline is disabled".to_string());
    }
    if tool_name.starts_with("gemini_api_")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
            .await
    {
        return Err("PLUGIN_DISABLED: builtin:gemini-api is disabled".to_string());
    }
    if tool_name.starts_with("gemini_web_")
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
            .await
    {
        return Err("PLUGIN_DISABLED: builtin:gemini-web is disabled".to_string());
    }
    if (tool_name.starts_with("bot_")
        || tool_name.starts_with("patrol_")
        || tool_name.starts_with("worker_"))
        && !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
            .await
    {
        return Err("PLUGIN_DISABLED: builtin:bot-factory is disabled".to_string());
    }

    // Built-in tool execution with policy gate + HITL approval + redaction + audit
    {
        let cfg = state.config.read().await;
        check_tool_gate(&cfg, &client.policy_id, tool_name).map_err(|e| e.to_string())?;
    }
    let audit_ws = args
        .get("workspace")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("sse-bridge")
        .to_string();

    let approval_cfg = state.config.read().await.security.approval.clone();
    if let Some(reason) = state.approvals.check_requires_approval(
        &approval_cfg,
        &client.token_name,
        tool_name,
        &args_summary,
    ) {
        state
            .approvals
            .request_approval(
                &approval_cfg,
                &client.token_name,
                &client.client_ip,
                &audit_ws,
                tool_name,
                &args_summary,
                &reason,
            )
            .await?;
    }

    let mut contents = tools::dispatch_tool(state, client, tool_name, args)
        .await
        .map_err(|e| e.to_string())?;
    let redaction_cfg = state.config.read().await.security.redaction.clone();
    crate::redaction::redact_contents(&mut contents, &redaction_cfg);
    let dur = started.elapsed().as_millis() as i64;
    if let Ok(rec) = state
        .db
        .insert_audit_with_context_async(
            &client.token_name,
            &client.client_ip,
            &audit_ws,
            "",
            "Legacy SSE Bridge",
            tool_name,
            &args_summary,
            dur,
            "ok",
            None,
        )
        .await
    {
        state.emit_audit(rec);
    }
    serde_json::to_value(contents).map_err(|e| e.to_string())
}
