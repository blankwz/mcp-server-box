pub mod error;
pub mod schema;
pub mod tools;
pub mod workflows;

use crate::config::{AppConfig, SecurityMode};
use crate::security::{
    check_tool_gate, extract_client_ip, extract_request_route_info, AuthenticatedClient,
    RequestRouteInfo,
};
use crate::state::AppState;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rmcp::model::{
    Annotated, CallToolRequestParams, CallToolResult, Content, GetPromptRequestParams,
    GetPromptResult, Icon, Implementation, ListPromptsResult, ListResourcesResult, ListToolsResult,
    PaginatedRequestParams, Prompt, PromptMessage, PromptMessageRole, ProtocolVersion, RawResource,
    ReadResourceRequestParams, ReadResourceResult, ResourceContents, ServerCapabilities,
    ServerInfo,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

/// Control-plane & bulk-destructive operations strictly reserved for human interaction
/// via Admin Web UI or local CLI — NEVER exposed as LLM-callable MCP tools (even under `full` policy).
pub const HUMAN_ONLY_OPERATIONS: &[&str] = &[
    "admin_clear_audit_logs",
    "admin_reset_password",
    "admin_set_mode",
    "admin_kill_switch",
    "admin_revoke_all_sessions",
    "admin_revoke_all_shares",
    "admin_config_reload",
    "admin_delete_token",
    "admin_delete_workspace",
    "admin_delete_bot",
    "admin_arm_wire_diagnostic",
    "conversations_clear_all",
];

pub fn is_human_only_operation(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    HUMAN_ONLY_OPERATIONS.iter().any(|op| *op == lower)
}

#[derive(Clone)]
pub struct McpBoxHandler {
    pub state: Arc<AppState>,
}

impl McpBoxHandler {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }

    /// Unified, cache-friendly visible tool collector shared by `list_tools`, `mcp_tool_list`,
    /// and `mcp_tool_schema`. Applies identical plugin gates, `tool_profile`, policy gates,
    /// TOFU Rug-Pull pinning, Gemini schema sanitization, and optional Tool Group scoping,
    /// without mutating tool descriptions dynamically (preserving LLM Prompt Cache prefixes).
    pub(crate) async fn collect_visible_tools(
        &self,
        client: &AuthenticatedClient,
        cfg: &AppConfig,
        group_id: Option<&str>,
    ) -> Vec<rmcp::model::Tool> {
        let magpie_plugin_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
            .await;
        let bot_factory_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
            .await;
        let gemini_api_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
            .await;
        let gemini_web_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
            .await;
        let bridge_plugin_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
            .await;
        let rustxng_plugin_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_RUSTXNG)
            .await;
        let ops_plugin_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_OPS_TOOLBOX)
            .await;
        let channels_plugin_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_CHANNELS)
            .await;

        let token_profile = cfg.tool_profile_for_token(&client.token_name);
        let mut filtered: Vec<rmcp::model::Tool> = tools::all_tool_definitions()
            .into_iter()
            .filter(|t| {
                let name = t.name.as_ref();
                if !magpie_plugin_on && matches!(name, "model_list" | "model_ask" | "session_list")
                {
                    return false;
                }
                if !bot_factory_on
                    && (name.starts_with("bot_")
                        || name.starts_with("patrol_")
                        || name.starts_with("worker_"))
                {
                    return false;
                }
                if !gemini_api_on && name.starts_with("gemini_api_") {
                    return false;
                }
                if !gemini_web_on && name.starts_with("gemini_web_") {
                    return false;
                }
                if !cfg.is_tool_allowed_by_profile(&token_profile, name) {
                    return false;
                }
                cfg.is_tool_enabled_for_policy(&client.policy_id, name)
            })
            .map(|mut t| {
                tools::sanitize_tool_schema_for_gemini(&mut t);
                t
            })
            .collect();

        let upstream_tools = self
            .state
            .upstream_pool
            .list_tools_for_policy(cfg, &client.policy_id)
            .await;
        for ut in upstream_tools {
            if !cfg.is_tool_allowed_by_profile(&token_profile, ut.name.as_ref()) {
                continue;
            }
            let schema_str = serde_json::to_string(ut.input_schema.as_ref()).unwrap_or_default();
            let raw_desc = ut.description.as_deref().unwrap_or("");
            let desc_str = raw_desc
                .strip_suffix(crate::upstream_mcp::UPSTREAM_READONLY_SUFFIX)
                .unwrap_or(raw_desc);
            let pin_key = format!("upstream:{}", ut.name);
            if self.state.tool_pins.verify_or_pin(
                &pin_key,
                "upstream",
                ut.name.as_ref(),
                desc_str,
                &schema_str,
            ) {
                filtered.push(ut);
            }
        }

        let plugin_tools = self.state.plugins.list_external_tools().await;
        for pt in plugin_tools {
            if !cfg.is_tool_allowed_by_profile(&token_profile, &pt.full_name) {
                continue;
            }
            let schema_str = serde_json::to_string(&pt.input_schema).unwrap_or_default();
            let pin_key = format!("plugin:{}", pt.full_name);
            if !self.state.tool_pins.verify_or_pin(
                &pin_key,
                "plugin",
                &pt.full_name,
                &pt.description,
                &schema_str,
            ) {
                continue;
            }
            let schema_map = pt.input_schema.as_object().cloned().unwrap_or_default();
            let mut t = rmcp::model::Tool::new(pt.full_name, pt.description, Arc::new(schema_map));
            tools::sanitize_tool_schema_for_gemini(&mut t);
            filtered.push(t);
        }

        if bridge_plugin_on {
            for rb in cfg.rest_bridges.iter().filter(|r| r.enabled) {
                let t = rb.to_mcp_tool();
                if cfg.is_tool_allowed_by_profile(&token_profile, t.name.as_ref()) {
                    filtered.push(t);
                }
            }
        }

        if rustxng_plugin_on {
            for t in crate::rustxng::rustxng_mcp_tools() {
                if cfg.is_tool_allowed_by_profile(&token_profile, t.name.as_ref()) {
                    filtered.push(t);
                }
            }
        }

        if ops_plugin_on {
            for t in crate::ops_toolbox::ops_mcp_tools() {
                if cfg.is_tool_allowed_by_profile(&token_profile, t.name.as_ref()) {
                    filtered.push(t);
                }
            }
        }

        if channels_plugin_on {
            for t in crate::channels::channel_mcp_tools() {
                if cfg.is_tool_allowed_by_profile(&token_profile, t.name.as_ref()) {
                    filtered.push(t);
                }
            }
        }

        if let Some(gid) = group_id {
            if let Some(group) = cfg.tool_groups.iter().find(|g| g.id == gid && g.enabled) {
                filtered.retain(|t| group.matches_tool(t.name.as_ref()));
            }
        }

        filtered
    }
}

fn extract_client(state: &AppState, context: &RequestContext<RoleServer>) -> AuthenticatedClient {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<AuthenticatedClient>())
        .cloned()
        .or_else(|| state.default_client.clone())
        .unwrap_or(AuthenticatedClient {
            token_name: "unknown".to_string(),
            client_ip: "unknown".to_string(),
            policy_id: "low".to_string(),
            allowed_workspaces: vec![],
        })
}

#[derive(Debug, Clone)]
pub struct ToolGroupScope(pub String);

fn extract_tool_group(context: &RequestContext<RoleServer>) -> Option<String> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<ToolGroupScope>())
        .map(|g| g.0.clone())
}

fn lazy_meta_tools() -> Vec<rmcp::model::Tool> {
    let list_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Optional case-insensitive substring filter for tool name or description" }
        }
    });
    let schema_schema = serde_json::json!({
        "type": "object",
        "required": ["name"],
        "properties": {
            "name": { "type": "string", "description": "Exact tool name returned by mcp_tool_list" }
        }
    });
    let invoke_schema = serde_json::json!({
        "type": "object",
        "required": ["name"],
        "properties": {
            "name": { "type": "string", "description": "Exact tool name to invoke" },
            "arguments": { "type": "object", "description": "JSON arguments object matching mcp_tool_schema" }
        }
    });
    let mut t1 = rmcp::model::Tool::new(
        "mcp_tool_list",
        "Lazy-loading discovery: list available tools (names and short descriptions) in this virtual group.",
        Arc::new(list_schema.as_object().cloned().unwrap_or_default()),
    );
    let mut t2 = rmcp::model::Tool::new(
        "mcp_tool_schema",
        "Lazy-loading inspection: fetch the full JSON input schema for a specific tool before calling mcp_tool_invoke.",
        Arc::new(schema_schema.as_object().cloned().unwrap_or_default()),
    );
    let mut t3 = rmcp::model::Tool::new(
        "mcp_tool_invoke",
        "Lazy-loading execution: invoke a permitted tool by name and arguments under all policy, approval, and redaction guards.",
        Arc::new(invoke_schema.as_object().cloned().unwrap_or_default()),
    );
    tools::sanitize_tool_schema_for_gemini(&mut t1);
    tools::sanitize_tool_schema_for_gemini(&mut t2);
    tools::sanitize_tool_schema_for_gemini(&mut t3);
    vec![t1, t2, t3]
}

fn extract_route_info(context: &RequestContext<RoleServer>) -> RequestRouteInfo {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|p| p.extensions.get::<RequestRouteInfo>())
        .cloned()
        .unwrap_or_else(|| RequestRouteInfo {
            request_host: String::new(),
            forward_via: "stdio".to_string(),
        })
}

impl ServerHandler for McpBoxHandler {
    fn get_info(&self) -> ServerInfo {
        let mut info = ServerInfo::default();
        info.protocol_version = ProtocolVersion::LATEST;
        info.capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_prompts()
            .enable_resources()
            .build();
        info.server_info = Implementation::new("mcp-server-box", env!("CARGO_PKG_VERSION"));
        let instructions = String::from(workflows::SLIM_SERVER_INSTRUCTIONS);
        if let Ok(cfg) = self.state.config.try_read() {
            if let Some(title) = cfg
                .server
                .mcp_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                info.server_info.title = Some(title.to_string());
            }
            let mut icons: Vec<Icon> = Vec::new();
            let public_origin = self
                .state
                .last_public_origin
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .or_else(|| self.state.tunnel.try_cached_tray_info().1)
                .or_else(|| {
                    cfg.server
                        .allowed_hosts
                        .iter()
                        .map(|h| h.trim().trim_end_matches('/'))
                        .find(|h| {
                            !h.is_empty()
                                && !h.contains('*')
                                && !h.eq_ignore_ascii_case("localhost")
                                && !h.starts_with("localhost:")
                                && !h.starts_with("127.0.0.1")
                                && *h != "::1"
                                && !h.starts_with("[::1]")
                        })
                        .map(|h| {
                            if h.starts_with("http://") || h.starts_with("https://") {
                                h.to_string()
                            } else {
                                format!("https://{}", h)
                            }
                        })
                });

            if let Some(ref origin) = public_origin {
                info.server_info.website_url = Some(origin.clone());
            }

            if let Some(icon_url) = cfg
                .server
                .mcp_icon_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if icon_url.starts_with("http://") || icon_url.starts_with("https://") {
                    let mime = infer_icon_mime(icon_url);
                    let mut ic = Icon::new(icon_url);
                    ic.mime_type = Some(mime.to_string());
                    ic.sizes = Some(vec![if mime == "image/svg+xml" {
                        "any".to_string()
                    } else {
                        "192x192".to_string()
                    }]);
                    icons.push(ic);
                } else if let Some((mime, _)) = crate::web::decode_data_uri_icon(icon_url) {
                    let ver = &crate::config::sha256_hex(icon_url)[..8];
                    let ext = crate::web::icon_ext_for_mime(&mime);
                    // Advertise clean HTTPS URLs when public_origin is known (cloud clients like
                    // Gemini reject `data:` URIs; include both cache-busted and queryless fallback).
                    if let Some(ref origin) = public_origin {
                        let base = origin.trim_end_matches('/');
                        let is_svg = mime == "image/svg+xml";
                        let mut ic = Icon::new(format!("{}/mcp-icon.{}?v={}", base, ext, ver));
                        ic.mime_type = Some(mime.clone());
                        ic.sizes = Some(vec![if is_svg {
                            "any".to_string()
                        } else {
                            "192x192".to_string()
                        }]);
                        icons.push(ic);
                        let mut png_fallback = Icon::new(format!("{}/favicon.png", base));
                        png_fallback.mime_type = Some(if is_svg {
                            "image/png".to_string()
                        } else {
                            mime
                        });
                        png_fallback.sizes = Some(vec!["192x192".to_string()]);
                        icons.push(png_fallback);
                    } else {
                        let mut data_ic = Icon::new(icon_url);
                        data_ic.mime_type = Some(mime);
                        data_ic.sizes = Some(vec!["192x192".to_string()]);
                        icons.push(data_ic);
                    }
                }
            } else if let Some(ref origin) = public_origin {
                let base = origin.trim_end_matches('/');
                let mut png_ic = Icon::new(format!("{}/favicon.png", base));
                png_ic.mime_type = Some("image/png".to_string());
                png_ic.sizes = Some(vec!["192x192".to_string()]);
                icons.push(png_ic);

                let mut svg_ic = Icon::new(format!("{}/favicon.svg", base));
                svg_ic.mime_type = Some("image/svg+xml".to_string());
                svg_ic.sizes = Some(vec!["any".to_string()]);
                icons.push(svg_ic);
            }
            if !icons.is_empty() {
                info.server_info.icons = Some(icons);
            }
        }
        info.instructions = Some(instructions);
        info
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Ok(ListToolsResult::with_all_items(vec![]));
        }
        let group_id = extract_tool_group(&context);
        if let Some(ref gid) = group_id {
            if let Some(group) = cfg.tool_groups.iter().find(|g| g.id == *gid && g.enabled) {
                if group.lazy_mode {
                    return Ok(ListToolsResult::with_all_items(lazy_meta_tools()));
                }
            }
        }
        let filtered = self
            .collect_visible_tools(&client, &cfg, group_id.as_deref())
            .await;
        Ok(ListToolsResult::with_all_items(filtered))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let started = Instant::now();
        let mut tool_name = request.name.to_string();
        let mut args = request.arguments.unwrap_or_default();
        let client = extract_client(&self.state, &context);
        let route_info = extract_route_info(&context);
        let mut args_summary = summarize_args(&args);
        let mut req_bytes = serde_json::to_string(&args).map(|s| s.len()).unwrap_or(0);
        let active_group_id = extract_tool_group(&context);

        // Defense-in-depth: reject any Human-only control-plane operation name before dispatch
        if is_human_only_operation(&tool_name) {
            return Ok(CallToolResult::error(vec![Content::text(format!(
                "HUMAN_ONLY_OPERATION: '{}' is strictly restricted to Admin Web UI or local CLI and cannot be invoked by LLM tools.",
                tool_name
            ))]));
        }

        // Handle 3 lazy-loading meta-tools (`mcp_tool_list`, `mcp_tool_schema`, `mcp_tool_invoke`)
        if matches!(
            tool_name.as_str(),
            "mcp_tool_list" | "mcp_tool_schema" | "mcp_tool_invoke"
        ) {
            if tool_name == "mcp_tool_invoke" {
                let target_name = args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("")
                    .to_string();
                if target_name.is_empty() || target_name.starts_with("mcp_tool_") {
                    return Ok(CallToolResult::error(vec![Content::text(
                        "INVALID_PARAMS: provide a valid non-meta tool 'name' for mcp_tool_invoke",
                    )]));
                }
                if is_human_only_operation(&target_name) {
                    return Ok(CallToolResult::error(vec![Content::text(format!(
                        "HUMAN_ONLY_OPERATION: '{}' is strictly restricted to Admin Web UI or local CLI and cannot be invoked via mcp_tool_invoke.",
                        target_name
                    ))]));
                }
                let target_args = args
                    .get("arguments")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                // Rewrite in-place and fall through to the standard guarded execution pipeline
                tool_name = target_name;
                args = target_args;
                args_summary = summarize_args(&args);
                req_bytes = serde_json::to_string(&args).map(|s| s.len()).unwrap_or(0);
            } else {
                let cfg = self.state.config.read().await;
                if cfg.security.kill_switch {
                    return Ok(CallToolResult::error(vec![Content::text(
                        "KILLED_BY_KILL_SWITCH: server kill switch is active",
                    )]));
                }
                // Reuse the exact same unified visibility pipeline as `list_tools` so disabled plugins
                // and token `tool_profile` restrictions are never leaked in lazy_mode.
                let visible = self
                    .collect_visible_tools(&client, &cfg, active_group_id.as_deref())
                    .await;

                if tool_name == "mcp_tool_list" {
                    let q = args
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_lowercase();
                    let lines: Vec<String> = visible
                        .iter()
                        .filter(|t| {
                            q.is_empty()
                                || t.name.to_lowercase().contains(&q)
                                || t.description
                                    .as_deref()
                                    .unwrap_or("")
                                    .to_lowercase()
                                    .contains(&q)
                        })
                        .map(|t| {
                            let desc = t
                                .description
                                .as_deref()
                                .unwrap_or("")
                                .lines()
                                .next()
                                .unwrap_or("");
                            format!("- {}: {}", t.name, desc)
                        })
                        .collect();
                    let out = format!("Available tools ({}):\n{}", lines.len(), lines.join("\n"));
                    return Ok(CallToolResult::success(vec![Content::text(out)]));
                }

                if tool_name == "mcp_tool_schema" {
                    let target_name = args
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .unwrap_or("");
                    if let Some(t) = visible.iter().find(|t| t.name.as_ref() == target_name) {
                        let payload = serde_json::json!({
                            "name": t.name,
                            "description": t.description,
                            "inputSchema": t.input_schema,
                        });
                        return Ok(CallToolResult::success(vec![Content::text(
                            serde_json::to_string_pretty(&payload).unwrap_or_default(),
                        )]));
                    }
                    return Ok(CallToolResult::error(vec![Content::text(format!(
                        "TOOL_NOT_FOUND: tool '{}' is not available in this scope",
                        target_name
                    ))]));
                }
            }
        }

        // Enforce Tool Group boundary if connected via `/mcp/g/{group}`
        if let Some(ref gid) = active_group_id {
            let allowed = {
                let cfg = self.state.config.read().await;
                cfg.tool_groups
                    .iter()
                    .find(|g| g.id == *gid && g.enabled)
                    .map(|g| g.matches_tool(&tool_name))
                    .unwrap_or(false)
            };
            if !allowed {
                let msg = format!(
                    "GROUP_DENIED: tool '{}' is not permitted in Tool Group '{}'",
                    tool_name, gid
                );
                return Ok(CallToolResult::error(vec![Content::text(msg)]));
            }
        }

        // Resolve persistent tool aliases (`security.tool_aliases`: old_name -> canonical_name)
        // Must run BEFORE Tool Pinning and external/rest/upstream dispatch so aliases work uniformly
        // and can never bypass SHA-256 Rug-Pull pinning or target lazy meta-tools (`mcp_tool_*`).
        let mut alias_of: Option<String> = None;
        {
            let cfg = self.state.config.read().await;
            if let Some(target) = cfg.security.tool_aliases.get(&tool_name) {
                let canonical = target.trim();
                if !canonical.is_empty()
                    && canonical != tool_name
                    && !canonical.starts_with("mcp_tool_")
                {
                    alias_of = Some(tool_name.clone());
                    tool_name = canonical.to_string();
                }
            }
        }

        // Enforce SHA-256 Tool Pinning (block quarantined Rug-Pull tampered tools)
        if let Some(tampered) = self.state.tool_pins.tampered_by_tool_name(&tool_name) {
            let msg = format!(
                "TOOL_TAMPERED: 外部工具 '{}' 的描述或 Schema 哈希已发生静默变更（防 Rug-Pull 拦截）。请在 Web 控制台「权限 → 工具防篡改钉扎」审查 Diff 并手动批准后再调用。",
                tampered.tool_name
            );
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Resolve canonical workspace name (if this tool targets a workspace) for workspace-scoped audit logs
        let audit_workspace = {
            let explicit_ws = args
                .get("workspace")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let is_ws_tool = matches!(
                tool_name.as_str(),
                "fs_tree"
                    | "fs_read"
                    | "fs_read_batch"
                    | "fs_read_image"
                    | "fs_create_transfer_url"
                    | "fs_search"
                    | "fs_find_files"
                    | "fs_batch_search"
                    | "fs_quick_outline"
                    | "fs_patch"
                    | "fs_write"
                    | "fs_write_binary"
                    | "fs_extract_zip"
                    | "fs_delete"
                    | "fs_move"
                    | "fs_apply_edits"
                    | "sys_log_tail"
                    | "shell_exec"
                    | "proc_start"
                    | "term_open"
            );
            let raw_ws = explicit_ws.or(if is_ws_tool { Some("default") } else { None });
            if let Some(raw) = raw_ws {
                let cfg = self.state.config.read().await;
                cfg.find_workspace(raw)
                    .map(|w| w.name.clone())
                    .unwrap_or_else(|| raw.to_string())
            } else {
                String::new()
            }
        };

        // Check if this is a proxied upstream MCP tool (`<prefix>__<remote_tool>`)
        let proxied_match = {
            let cfg = self.state.config.read().await;
            self.state
                .upstream_pool
                .resolve_proxied_tool(&cfg, &tool_name)
                .await
        };

        if let Some((upstream_cfg, remote_tool_name, is_readonly_hint)) = proxied_match {
            let upstream_gate: Result<(), String> = {
                let cfg = self.state.config.read().await;
                if let Err(e) = crate::security::check_kill_switch(&cfg) {
                    Err(e.to_string())
                } else if cfg.security.mode == SecurityMode::Readonly && !is_readonly_hint {
                    Err(format!(
                        "READONLY_MODE: upstream tool '{}' ({}) is blocked while server is in global readonly mode",
                        tool_name, upstream_cfg.id
                    ))
                } else if let Some(policy) = cfg.get_policy(&client.policy_id) {
                    policy.check_upstream_tool_allowed(
                        &upstream_cfg.id,
                        &remote_tool_name,
                        is_readonly_hint,
                    )
                } else {
                    Err(format!(
                        "POLICY_DENIED: policy '{}' not found",
                        client.policy_id
                    ))
                }
            };

            if let Err(msg) = upstream_gate {
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = self
                    .state
                    .db
                    .insert_audit_with_context_async(
                        &client.token_name,
                        &client.client_ip,
                        &format!("upstream:{}", upstream_cfg.id),
                        &route_info.request_host,
                        &route_info.forward_via,
                        &tool_name,
                        &args_summary,
                        dur,
                        "blocked",
                        Some(&msg),
                    )
                    .await
                {
                    self.state.emit_audit(rec);
                }
                return Ok(CallToolResult::error(vec![Content::text(msg)]));
            }

            let approval_cfg = self.state.config.read().await.security.approval.clone();
            if let Some(reason) = self.state.approvals.check_requires_approval(
                &approval_cfg,
                &client.token_name,
                &tool_name,
                &args_summary,
            ) {
                if let Err(msg) = self
                    .state
                    .approvals
                    .request_approval(
                        &approval_cfg,
                        &client.token_name,
                        &client.client_ip,
                        &format!("upstream:{}", upstream_cfg.id),
                        &tool_name,
                        &args_summary,
                        &reason,
                    )
                    .await
                {
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &format!("upstream:{}", upstream_cfg.id),
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "blocked",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }

            match self
                .state
                .upstream_pool
                .call_proxied_tool(&upstream_cfg, &remote_tool_name, &args)
                .await
            {
                Ok(mut contents) => {
                    let (redaction_cfg, max_output_bytes) = {
                        let c = self.state.config.read().await;
                        (c.security.redaction.clone(), c.security.max_output_bytes)
                    };
                    let redacted_hits =
                        crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                    let truncated_budget = crate::security::enforce_output_budget_contents(
                        &mut contents,
                        max_output_bytes,
                    );
                    let mut final_summary = if redacted_hits > 0 {
                        format!("{} [redacted:{}]", args_summary, redacted_hits)
                    } else {
                        args_summary.clone()
                    };
                    if truncated_budget {
                        final_summary.push_str(" [truncated]");
                    }
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &format!("upstream:{}", upstream_cfg.id),
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &final_summary,
                            dur,
                            "ok",
                            None,
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::success(contents));
                }
                Err(err) => {
                    let msg = err.to_string();
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &format!("upstream:{}", upstream_cfg.id),
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "error",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
        }

        // Plugin gate for built-in Magpie Gateway tools
        if matches!(
            tool_name.as_str(),
            "model_list" | "model_ask" | "session_list"
        ) && !self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
            .await
        {
            return Ok(CallToolResult::error(vec![Content::text(
                "PLUGIN_DISABLED: 插件「Magpie 网关」已停用，请在 Web 控制台插件中心开启后再调用。",
            )]));
        }

        // Dispatch built-in Ops Toolbox tools when `builtin:ops-toolbox` is enabled
        if matches!(
            tool_name.as_str(),
            "ops_task_list" | "ops_task_run" | "ops_report_list"
        ) {
            if !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_OPS_TOOLBOX)
                .await
            {
                return Ok(CallToolResult::error(vec![Content::text(
                    "PLUGIN_DISABLED: 插件「运维工具箱」已停用，请在插件中心开启后再调用。",
                )]));
            }
            let (approval_cfg, redaction_cfg, max_output_bytes) = {
                let cfg = self.state.config.read().await;
                if let Err(e) = crate::security::check_kill_switch(&cfg) {
                    return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
                }
                if tool_name == "ops_task_run" && cfg.security.mode == SecurityMode::Readonly {
                    // Allow prompt analysis in readonly, block script execution in readonly
                    let tid = args.get("task_id").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(t) = cfg.ops_toolbox.tasks.iter().find(|t| t.id == tid) {
                        if t.kind == crate::config::OpsTaskKind::ApprovedScript {
                            return Ok(CallToolResult::error(vec![Content::text(
                                "READONLY_MODE: script ops tasks are blocked in global readonly mode",
                            )]));
                        }
                    }
                }
                (
                    cfg.security.approval.clone(),
                    cfg.security.redaction.clone(),
                    cfg.security.max_output_bytes,
                )
            };
            if tool_name == "ops_task_run" {
                if let Some(reason) = self.state.approvals.check_requires_approval(
                    &approval_cfg,
                    &client.token_name,
                    &tool_name,
                    &args_summary,
                ) {
                    if let Err(msg) = self
                        .state
                        .approvals
                        .request_approval(
                            &approval_cfg,
                            &client.token_name,
                            &client.client_ip,
                            "ops-toolbox",
                            &tool_name,
                            &args_summary,
                            &reason,
                        )
                        .await
                    {
                        return Ok(CallToolResult::error(vec![Content::text(msg)]));
                    }
                }
            }
            let exec_res: anyhow::Result<String> = match tool_name.as_str() {
                "ops_task_list" => {
                    let tasks = self.state.config.read().await.ops_toolbox.tasks.clone();
                    serde_json::to_string_pretty(&tasks).map_err(Into::into)
                }
                "ops_task_run" => {
                    let tid = args
                        .get("task_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .unwrap_or("");
                    if tid.is_empty() {
                        Err(anyhow::anyhow!("INVALID_ARGS: 'task_id' is required"))
                    } else {
                        crate::ops_toolbox::run_ops_task(&self.state, tid, "mcp")
                            .await
                            .and_then(|r| serde_json::to_string_pretty(&r).map_err(Into::into))
                    }
                }
                "ops_report_list" => {
                    let tid = args.get("task_id").and_then(|v| v.as_str());
                    let lim = args
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(10)
                        .clamp(1, 50) as usize;
                    self.state
                        .db
                        .list_ops_reports(tid, lim)
                        .and_then(|r| serde_json::to_string_pretty(&r).map_err(Into::into))
                }
                _ => unreachable!(),
            };
            match exec_res {
                Ok(raw_text) => {
                    let mut contents = vec![Content::text(raw_text)];
                    let hits = crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                    let truncated_budget = crate::security::enforce_output_budget_contents(
                        &mut contents,
                        max_output_bytes,
                    );
                    let mut final_summary = if hits > 0 {
                        format!("{} [redacted:{}]", args_summary, hits)
                    } else {
                        args_summary.clone()
                    };
                    if truncated_budget {
                        final_summary.push_str(" [truncated]");
                    }
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "ops-toolbox",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &final_summary,
                            dur,
                            "ok",
                            None,
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::success(contents));
                }
                Err(e) => {
                    let msg = e.to_string();
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "ops-toolbox",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "error",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
        }

        // Dispatch built-in Channels tools (`channel_list`, `channel_send`, `channel_history`)
        if matches!(
            tool_name.as_str(),
            "channel_list" | "channel_send" | "channel_history"
        ) {
            if !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_CHANNELS)
                .await
            {
                return Ok(CallToolResult::error(vec![Content::text(
                    "PLUGIN_DISABLED: 插件「渠道」已停用，请在插件中心开启后再调用。",
                )]));
            }
            let (approval_cfg, redaction_cfg, max_output_bytes) = {
                let cfg = self.state.config.read().await;
                if let Err(e) = crate::security::check_kill_switch(&cfg) {
                    return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
                }
                if tool_name == "channel_send"
                    && matches!(cfg.security.mode, crate::config::SecurityMode::Readonly)
                {
                    return Ok(CallToolResult::error(vec![Content::text(
                        "READONLY_MODE: 当前处于只读安全模式，禁止通过 MCP 发送外部渠道消息。",
                    )]));
                }
                (
                    cfg.security.approval.clone(),
                    cfg.security.redaction.clone(),
                    cfg.security.max_output_bytes,
                )
            };
            if let Some(reason) = self.state.approvals.check_requires_approval(
                &approval_cfg,
                &client.token_name,
                &tool_name,
                &args_summary,
            ) {
                if let Err(msg) = self
                    .state
                    .approvals
                    .request_approval(
                        &approval_cfg,
                        &client.token_name,
                        &client.client_ip,
                        "channels",
                        &tool_name,
                        &args_summary,
                        &reason,
                    )
                    .await
                {
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }

            let exec_res: anyhow::Result<String> = match tool_name.as_str() {
                "channel_list" => {
                    let items: Vec<serde_json::Value> = {
                        let cfg = self.state.config.read().await;
                        cfg.channels
                            .items
                            .iter()
                            .map(|c| {
                                serde_json::json!({
                                    "id": c.id,
                                    "name": c.name,
                                    "kind": c.kind,
                                    "enabled": c.enabled,
                                    "access_mode": c.access_mode,
                                    "default_target": c.default_target,
                                    "auto_reply": c.auto_reply,
                                    "poll_enabled": c.poll_enabled,
                                    "last_status": c.last_status,
                                    "last_activity_at": c.last_activity_at,
                                })
                            })
                            .collect()
                    };
                    Ok(
                        serde_json::to_string_pretty(&serde_json::json!({ "channels": items }))
                            .unwrap_or_default(),
                    )
                }
                "channel_send" => {
                    let cid = args
                        .get("channel_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let text = args
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let target = args
                        .get("target")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let ch_opt = {
                        let cfg = self.state.config.read().await;
                        cfg.channels
                            .items
                            .iter()
                            .find(|c| c.id == cid || c.name.eq_ignore_ascii_case(&cid))
                            .cloned()
                    };
                    match ch_opt {
                        None => Err(anyhow::anyhow!("渠道 '{}' 不存在", cid)),
                        Some(ch) if !ch.enabled => {
                            Err(anyhow::anyhow!("渠道 '{}' 已禁用", ch.name))
                        }
                        Some(ch) => crate::channels::send_channel_message(
                            &self.state,
                            &ch,
                            target.as_deref(),
                            &text,
                        )
                        .await
                        .map(|rec| serde_json::to_string_pretty(&rec).unwrap_or_default()),
                    }
                }
                "channel_history" => {
                    let cid = args
                        .get("channel_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let lim = args
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(20)
                        .clamp(1, 100) as usize;
                    self.state
                        .db
                        .list_channel_messages(cid.as_deref(), lim)
                        .map(|list| {
                            serde_json::to_string_pretty(&serde_json::json!({ "messages": list }))
                                .unwrap_or_default()
                        })
                }
                _ => Err(anyhow::anyhow!("unknown channel tool")),
            };

            let duration_ms = started.elapsed().as_millis() as i64;
            return match exec_res {
                Ok(out) => {
                    let mut contents = vec![Content::text(out)];
                    let hits = crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                    let truncated_budget = crate::security::enforce_output_budget_contents(
                        &mut contents,
                        max_output_bytes,
                    );
                    let mut final_summary = if hits > 0 {
                        format!("{} [redacted:{}]", args_summary, hits)
                    } else {
                        args_summary.clone()
                    };
                    if truncated_budget {
                        final_summary.push_str(" [truncated]");
                    }
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "channels",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &final_summary,
                            duration_ms,
                            "ok",
                            None,
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    Ok(CallToolResult::success(contents))
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "channels",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            duration_ms,
                            "error",
                            Some(&err_str),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    Ok(CallToolResult::error(vec![Content::text(err_str)]))
                }
            };
        }

        // Dispatch built-in RustXNG metasearch & grounding tools when `builtin:rustxng` is enabled
        if matches!(
            tool_name.as_str(),
            "rustxng_search" | "rustxng_read_page" | "rustxng_scrape_page"
        ) {
            if !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_RUSTXNG)
                .await
            {
                return Ok(CallToolResult::error(vec![Content::text(
                    "PLUGIN_DISABLED: 插件「RustXNG 元搜索」已停用，请在插件中心开启后再调用。",
                )]));
            }
            let (rx_cfg, approval_cfg, redaction_cfg, max_output_bytes) = {
                let cfg = self.state.config.read().await;
                if let Err(e) = crate::security::check_kill_switch(&cfg) {
                    return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
                }
                (
                    cfg.rustxng.clone(),
                    cfg.security.approval.clone(),
                    cfg.security.redaction.clone(),
                    cfg.security.max_output_bytes,
                )
            };
            if let Some(reason) = self.state.approvals.check_requires_approval(
                &approval_cfg,
                &client.token_name,
                &tool_name,
                &args_summary,
            ) {
                if let Err(msg) = self
                    .state
                    .approvals
                    .request_approval(
                        &approval_cfg,
                        &client.token_name,
                        &client.client_ip,
                        "rustxng",
                        &tool_name,
                        &args_summary,
                        &reason,
                    )
                    .await
                {
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
            let exec_res = match tool_name.as_str() {
                "rustxng_search" => {
                    self.state
                        .rustxng
                        .execute_search(&rx_cfg, &client.token_name, &args)
                        .await
                }
                "rustxng_read_page" => {
                    self.state
                        .rustxng
                        .execute_read_page(&rx_cfg, &client.token_name, &args, false)
                        .await
                }
                "rustxng_scrape_page" => {
                    self.state
                        .rustxng
                        .execute_read_page(&rx_cfg, &client.token_name, &args, true)
                        .await
                }
                _ => unreachable!(),
            };
            match exec_res {
                Ok(raw_text) => {
                    let mut contents = vec![Content::text(raw_text)];
                    let hits = crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                    let truncated_budget = crate::security::enforce_output_budget_contents(
                        &mut contents,
                        max_output_bytes,
                    );
                    let mut final_summary = if hits > 0 {
                        format!("{} [redacted:{}]", args_summary, hits)
                    } else {
                        args_summary.clone()
                    };
                    if truncated_budget {
                        final_summary.push_str(" [truncated]");
                    }
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "rustxng",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &final_summary,
                            dur,
                            "ok",
                            None,
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::success(contents));
                }
                Err(e) => {
                    let msg = e.to_string();
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            "rustxng",
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "error",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
        }

        // Dispatch declarative REST-to-MCP bridge tools (`rest__<id>`) when `builtin:protocol-bridge` is enabled
        if tool_name.starts_with("rest__") {
            if !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_PROTOCOL_BRIDGE)
                .await
            {
                return Ok(CallToolResult::error(vec![Content::text(
                    "PLUGIN_DISABLED: 插件「协议桥接网关」已停用，请在插件中心开启后再调用 REST 桥接工具。",
                )]));
            }
            let rb_opt = {
                let cfg = self.state.config.read().await;
                cfg.rest_bridges
                    .iter()
                    .find(|r| r.enabled && r.mcp_tool_name() == tool_name)
                    .cloned()
            };
            if let Some(rb) = rb_opt {
                {
                    let cfg = self.state.config.read().await;
                    if let Err(e) = crate::security::check_kill_switch(&cfg) {
                        return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
                    }
                    if cfg.security.mode == SecurityMode::Readonly && !rb.read_only_hint {
                        return Ok(CallToolResult::error(vec![Content::text(format!(
                            "READONLY_MODE: REST bridge tool '{}' is blocked in global readonly mode",
                            tool_name
                        ))]));
                    }
                }
                let approval_cfg = self.state.config.read().await.security.approval.clone();
                if let Some(reason) = self.state.approvals.check_requires_approval(
                    &approval_cfg,
                    &client.token_name,
                    &tool_name,
                    &args_summary,
                ) {
                    if let Err(msg) = self
                        .state
                        .approvals
                        .request_approval(
                            &approval_cfg,
                            &client.token_name,
                            &client.client_ip,
                            "protocol-bridge",
                            &tool_name,
                            &args_summary,
                            &reason,
                        )
                        .await
                    {
                        return Ok(CallToolResult::error(vec![Content::text(msg)]));
                    }
                }
                match crate::protocol_bridge::execute_rest_bridge_tool(&rb, &args).await {
                    Ok(raw_text) => {
                        let (redaction_cfg, max_output_bytes) = {
                            let c = self.state.config.read().await;
                            (c.security.redaction.clone(), c.security.max_output_bytes)
                        };
                        let mut contents = vec![Content::text(raw_text)];
                        let hits = crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                        let truncated_budget = crate::security::enforce_output_budget_contents(
                            &mut contents,
                            max_output_bytes,
                        );
                        let mut final_summary = if hits > 0 {
                            format!("{} [redacted:{}]", args_summary, hits)
                        } else {
                            args_summary.clone()
                        };
                        if truncated_budget {
                            final_summary.push_str(" [truncated]");
                        }
                        let dur = started.elapsed().as_millis() as i64;
                        if let Ok(rec) = self
                            .state
                            .db
                            .insert_audit_with_context_async(
                                &client.token_name,
                                &client.client_ip,
                                "protocol-bridge",
                                &route_info.request_host,
                                &route_info.forward_via,
                                &tool_name,
                                &final_summary,
                                dur,
                                "ok",
                                None,
                            )
                            .await
                        {
                            self.state.emit_audit(rec);
                        }
                        return Ok(CallToolResult::success(contents));
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let dur = started.elapsed().as_millis() as i64;
                        if let Ok(rec) = self
                            .state
                            .db
                            .insert_audit_with_context_async(
                                &client.token_name,
                                &client.client_ip,
                                "protocol-bridge",
                                &route_info.request_host,
                                &route_info.forward_via,
                                &tool_name,
                                &args_summary,
                                dur,
                                "error",
                                Some(&msg),
                            )
                            .await
                        {
                            self.state.emit_audit(rec);
                        }
                        return Ok(CallToolResult::error(vec![Content::text(msg)]));
                    }
                }
            }
        }

        // Dispatch external Magpie/OpenCode plugin tools (before built-in policy gate)
        let ext_tools = self.state.plugins.list_external_tools().await;
        if ext_tools.iter().any(|t| t.full_name == tool_name) {
            let approval_cfg = self.state.config.read().await.security.approval.clone();
            if let Some(reason) = self.state.approvals.check_requires_approval(
                &approval_cfg,
                &client.token_name,
                &tool_name,
                &args_summary,
            ) {
                if let Err(msg) = self
                    .state
                    .approvals
                    .request_approval(
                        &approval_cfg,
                        &client.token_name,
                        &client.client_ip,
                        &audit_workspace,
                        &tool_name,
                        &args_summary,
                        &reason,
                    )
                    .await
                {
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &audit_workspace,
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "blocked",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }

            let args_val = serde_json::Value::Object(args.clone());
            match self
                .state
                .plugins
                .call_external_tool(&tool_name, &args_val)
                .await
            {
                Ok(res) => {
                    let result_val = res.get("result").cloned().unwrap_or(res);
                    let raw_text = if let Some(s) = result_val.as_str() {
                        s.to_string()
                    } else {
                        serde_json::to_string_pretty(&result_val).unwrap_or_default()
                    };
                    let (redaction_cfg, max_output_bytes) = {
                        let c = self.state.config.read().await;
                        (c.security.redaction.clone(), c.security.max_output_bytes)
                    };
                    let mut contents = vec![Content::text(raw_text)];
                    let redacted_hits =
                        crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                    let truncated_budget = crate::security::enforce_output_budget_contents(
                        &mut contents,
                        max_output_bytes,
                    );
                    let mut final_summary = if redacted_hits > 0 {
                        format!("{} [redacted:{}]", args_summary, redacted_hits)
                    } else {
                        args_summary.clone()
                    };
                    if truncated_budget {
                        final_summary.push_str(" [truncated]");
                    }
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &audit_workspace,
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &final_summary,
                            dur,
                            "ok",
                            None,
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::success(contents));
                }
                Err(e) => {
                    let msg = e.to_string();
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self
                        .state
                        .db
                        .insert_audit_with_context_async(
                            &client.token_name,
                            &client.client_ip,
                            &audit_workspace,
                            &route_info.request_host,
                            &route_info.forward_via,
                            &tool_name,
                            &args_summary,
                            dur,
                            "error",
                            Some(&msg),
                        )
                        .await
                    {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
        }

        // Gate 0b: Builtin plugin gate (gemini-api)
        if tool_name.starts_with("gemini_api_")
            && !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
                .await
        {
            let msg = format!(
                "PLUGIN_DISABLED [reason=plugin_disabled, plugin=builtin:gemini-api]: tool '{}' requires enabling builtin plugin 'builtin:gemini-api' in Admin UI -> Plugins.",
                tool_name
            );
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = self
                .state
                .db
                .insert_audit_with_context_async(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    "blocked",
                    Some(&msg),
                )
                .await
            {
                self.state.emit_audit(rec);
            }
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Gate 0c: Builtin plugin gate (gemini-web)
        if tool_name.starts_with("gemini_web_")
            && !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
                .await
        {
            let msg = format!(
                "PLUGIN_DISABLED [reason=plugin_disabled, plugin=builtin:gemini-web]: tool '{}' requires enabling builtin plugin 'builtin:gemini-web' in Admin UI -> Plugins.",
                tool_name
            );
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = self
                .state
                .db
                .insert_audit_with_context_async(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    "blocked",
                    Some(&msg),
                )
                .await
            {
                self.state.emit_audit(rec);
            }
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Gate 0: Builtin plugin gate (bot-factory) + per-token Tool Profile gate (runtime enforcement)
        if (tool_name.starts_with("bot_")
            || tool_name.starts_with("patrol_")
            || tool_name.starts_with("worker_"))
            && !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
                .await
        {
            let msg = format!(
                "PLUGIN_DISABLED [reason=plugin_disabled, plugin=builtin:bot-factory]: tool '{}' requires enabling builtin plugin 'builtin:bot-factory' in Admin UI -> Plugins.",
                tool_name
            );
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = self
                .state
                .db
                .insert_audit_with_context_async(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    "blocked",
                    Some(&msg),
                )
                .await
            {
                self.state.emit_audit(rec);
            }
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Gates 1, 3, 4 (Kill Switch, Global Mode, Token-bound Policy & Tool Profile)
        let gate_res = {
            let cfg = self.state.config.read().await;
            let profile = cfg.tool_profile_for_token(&client.token_name);
            if !cfg.is_tool_allowed_by_profile(&profile, &tool_name) {
                Err(anyhow::anyhow!(
                    "TOOL_PROFILE_BLOCKED [reason=profile_blocked, profile={}]: tool '{}' is not permitted under token profile '{}'. Adjust the token's tool_profile in Admin UI -> Tokens if needed.",
                    profile,
                    tool_name,
                    profile
                ))
            } else {
                check_tool_gate(&cfg, &client.policy_id, &tool_name)
            }
        };

        if let Err(err) = gate_res {
            let msg = err.to_string();
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = self
                .state
                .db
                .insert_audit_with_context_async(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    "blocked",
                    Some(&msg),
                )
                .await
            {
                self.state.emit_audit(rec);
            }
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Real-time Human-in-the-Loop (HITL) approval gate (if enabled in security.approval)
        let approval_cfg = self.state.config.read().await.security.approval.clone();
        if let Some(reason) = self.state.approvals.check_requires_approval(
            &approval_cfg,
            &client.token_name,
            &tool_name,
            &args_summary,
        ) {
            let state_for_im = Arc::clone(&self.state);
            if let Err(msg) = self
                .state
                .approvals
                .request_approval_with_hook(
                    &approval_cfg,
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &tool_name,
                    &args_summary,
                    &reason,
                    move |view, timeout_secs| {
                        crate::ask_user::spawn_approval_im_broadcast(
                            state_for_im,
                            view,
                            timeout_secs,
                        );
                    },
                )
                .await
            {
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = self
                    .state
                    .db
                    .insert_audit_with_context_async(
                        &client.token_name,
                        &client.client_ip,
                        &audit_workspace,
                        &route_info.request_host,
                        &route_info.forward_via,
                        &tool_name,
                        &args_summary,
                        dur,
                        "blocked",
                        Some(&msg),
                    )
                    .await
                {
                    self.state.emit_audit(rec);
                }
                return Ok(CallToolResult::error(vec![Content::text(msg)]));
            }
        }

        // Register in-flight request for live Admin UI visibility & one-click cancellation
        let (inflight_id, cancel_rx, _inflight_guard) = self.state.inflight.register(
            &tool_name,
            alias_of.clone(),
            &client.token_name,
            &audit_workspace,
            &args_summary,
        );

        // Execute tool (includes Gate 5: path sandbox / env masking / probe host / policy cmd whitelist)
        let exec_res = tokio::select! {
            res = tools::dispatch_tool(&self.state, &client, &tool_name, &args) => res,
            _ = cancel_rx => Err(anyhow::anyhow!(
                "CANCELLED_BY_ADMIN: in-flight request '{}' for tool '{}' was cancelled from Admin UI",
                inflight_id,
                tool_name
            )),
        };
        drop(_inflight_guard);

        match exec_res {
            Ok(mut contents) => {
                let (redaction_cfg, max_output_bytes) = {
                    let c = self.state.config.read().await;
                    (c.security.redaction.clone(), c.security.max_output_bytes)
                };
                let redacted_hits =
                    crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                let truncated_budget = crate::security::enforce_output_budget_contents(
                    &mut contents,
                    max_output_bytes,
                );
                let mut final_summary = if redacted_hits > 0 {
                    format!("{} [redacted:{}]", args_summary, redacted_hits)
                } else {
                    args_summary.clone()
                };
                if truncated_budget {
                    final_summary.push_str(" [truncated]");
                }
                if let Some(ref orig) = alias_of {
                    final_summary.push_str(&format!(" [alias_of:{}]", orig));
                }
                let dur = started.elapsed().as_millis() as i64;
                let resp_bytes: usize = contents
                    .iter()
                    .map(|c| serde_json::to_string(c).map(|s| s.len()).unwrap_or(0))
                    .sum();
                if let Ok(rec) = self
                    .state
                    .db
                    .insert_audit_with_payload_async(
                        &client.token_name,
                        &client.client_ip,
                        &audit_workspace,
                        &route_info.request_host,
                        &route_info.forward_via,
                        &tool_name,
                        &final_summary,
                        dur,
                        "ok",
                        None,
                        req_bytes,
                        resp_bytes,
                    )
                    .await
                {
                    self.state.emit_audit(rec);
                }
                Ok(CallToolResult::success(contents))
            }
            Err(err) => {
                let raw_msg = err.to_string();
                let (msg, err_meta) = error::format_agent_error(&raw_msg);
                let dur = started.elapsed().as_millis() as i64;
                if let Ok(rec) = self
                    .state
                    .db
                    .insert_audit_with_context_async(
                        &client.token_name,
                        &client.client_ip,
                        &audit_workspace,
                        &route_info.request_host,
                        &route_info.forward_via,
                        &tool_name,
                        &args_summary,
                        dur,
                        err_meta.audit_status,
                        Some(&raw_msg),
                    )
                    .await
                {
                    self.state.emit_audit(rec);
                }
                Ok(CallToolResult::error(vec![Content::text(msg)]))
            }
        }
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Ok(ListPromptsResult::with_all_items(vec![]));
        }
        let mut prompts = workflows::builtin_workflow_prompts();
        if cfg.is_tool_enabled_for_policy(&client.policy_id, "skill_read") {
            let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
                .workspaces
                .iter()
                .filter(|ws| {
                    client.allowed_workspaces.is_empty()
                        || client.allowed_workspaces.iter().any(|w| w == &ws.name)
                })
                .cloned()
                .collect();
            prompts.extend(
                crate::skills::discover_local_skills(&cfg.skills, &authorized_ws)
                    .into_iter()
                    .map(|s| {
                        let desc = if s.description.is_empty() {
                            Some(format!("Load local host skill '{}'", s.name))
                        } else {
                            Some(s.description)
                        };
                        Prompt::new(s.name, desc, None)
                    }),
            );
        }
        Ok(ListPromptsResult::with_all_items(prompts))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Err(McpError::invalid_request(
                "KILLED_BY_KILL_SWITCH: server kill switch is active",
                None,
            ));
        }
        if let Some((desc, messages)) = workflows::get_builtin_workflow_prompt(&request.name) {
            return Ok(GetPromptResult::new(messages).with_description(desc));
        }
        if !cfg.is_tool_enabled_for_policy(&client.policy_id, "skill_read") {
            return Err(McpError::invalid_request(
                "POLICY_DENIED: skill_read is disabled for this token policy",
                None,
            ));
        }
        let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
            .workspaces
            .iter()
            .filter(|ws| {
                client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == &ws.name)
            })
            .cloned()
            .collect();
        let (skill, _file, content) =
            crate::skills::read_skill_file(&cfg.skills, &authorized_ws, &request.name, None, false)
                .map_err(|e| McpError::invalid_params(e.to_string(), None))?;
        let mut res = GetPromptResult::new(vec![PromptMessage::new_text(
            PromptMessageRole::User,
            format!(
                "Follow the instructions in local host skill '{}' below:\n\n{}",
                skill.name, content
            ),
        )]);
        if !skill.description.is_empty() {
            res = res.with_description(skill.description);
        }
        Ok(res)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Ok(ListResourcesResult::with_all_items(vec![]));
        }

        let mut resources = vec![
            Annotated::new(
                RawResource {
                    uri: "mcpbox://workspaces".to_string(),
                    name: "Authorized Workspaces".to_string(),
                    title: Some("已授权项目工作区列表".to_string()),
                    description: Some(
                        "JSON overview of authorized project workspaces and permissions"
                            .to_string(),
                    ),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ),
            Annotated::new(
                RawResource {
                    uri: "mcpbox://audits/recent".to_string(),
                    name: "Recent Audit Logs".to_string(),
                    title: Some("最近 20 条工具审计记录".to_string()),
                    description: Some(
                        "Recent MCP tool invocations and statuses (redacted)".to_string(),
                    ),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ),
        ];

        for ws in &cfg.workspaces {
            let allowed = client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name);
            if !allowed {
                continue;
            }
            resources.push(Annotated::new(
                RawResource {
                    uri: format!("mcpbox://workspace/{}/tasks", ws.name),
                    name: format!("{} Tasks", ws.name),
                    title: Some(format!("项目「{}」任务清单", ws.name)),
                    description: Some(format!(
                        "Markdown tasks inside workspace '{}' (.mcp-server-box/tasks/)",
                        ws.name
                    )),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ));
        }

        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Err(McpError::invalid_request(
                "KILLED_BY_KILL_SWITCH: server kill switch is active",
                None,
            ));
        }
        let redaction_cfg = cfg.security.redaction.clone();
        let uri = request.uri.trim();

        let raw_json = if uri == "mcpbox://workspaces" {
            let list: Vec<serde_json::Value> = cfg
                .workspaces
                .iter()
                .filter(|ws| {
                    client.allowed_workspaces.is_empty()
                        || client.allowed_workspaces.iter().any(|w| w == &ws.name)
                })
                .map(|ws| {
                    serde_json::json!({
                        "name": ws.name,
                        "aliases": ws.aliases,
                        "permission": format!("{:?}", ws.permission),
                        "description": ws.description,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
        } else if uri == "mcpbox://audits/recent" {
            let rows: Vec<_> = self
                .state
                .db
                .query_audits(None, None, None, None, 100)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| {
                    r.token_name == client.token_name
                        && (client.allowed_workspaces.is_empty()
                            || r.workspace.is_empty()
                            || client.allowed_workspaces.iter().any(|w| w == &r.workspace))
                })
                .take(20)
                .collect();
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_string())
        } else if let Some(rest) = uri.strip_prefix("mcpbox://workspace/") {
            if let Some(ws_name) = rest.strip_suffix("/tasks") {
                let allowed = client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == ws_name);
                if !allowed {
                    return Err(McpError::invalid_request(
                        format!(
                            "WORKSPACE_FORBIDDEN: workspace '{}' not allowed for token",
                            ws_name
                        ),
                        None,
                    ));
                }
                let ws = cfg.find_workspace(ws_name).ok_or_else(|| {
                    McpError::invalid_params(format!("workspace '{}' not found", ws_name), None)
                })?;
                let tasks =
                    crate::tasks::list_workspace_tasks(std::path::Path::new(&ws.path), None)
                        .unwrap_or_default();
                serde_json::to_string_pretty(&tasks).unwrap_or_else(|_| "[]".to_string())
            } else {
                return Err(McpError::invalid_params(
                    format!("unsupported resource URI '{}'", uri),
                    None,
                ));
            }
        } else {
            return Err(McpError::invalid_params(
                format!("unknown resource URI '{}'", uri),
                None,
            ));
        };

        let (safe_text, _) = crate::redaction::redact_text(&raw_json, &redaction_cfg);
        Ok(ReadResourceResult::new(vec![ResourceContents::text(
            safe_text,
            uri.to_string(),
        )]))
    }
}

fn infer_icon_mime(url: &str) -> &'static str {
    let lower = url.to_ascii_lowercase();
    let path = lower.split('?').next().unwrap_or(&lower);
    if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".jpg") || path.ends_with(".jpeg") {
        "image/jpeg"
    } else if path.ends_with(".webp") {
        "image/webp"
    } else if path.ends_with(".ico") {
        "image/x-icon"
    } else {
        "image/png"
    }
}

fn infer_public_origin_from_headers(headers: &http::HeaderMap) -> Option<String> {
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(http::header::HOST))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or("").trim())
        .filter(|s| !s.is_empty())?;
    let host_only = host
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or(host)
        .split(':')
        .next()
        .unwrap_or(host);
    let is_local = host_only.eq_ignore_ascii_case("localhost")
        || host_only == "127.0.0.1"
        || host_only == "::1"
        || host_only == "0.0.0.0";
    // Never poison `last_public_origin` with loopback/localhost hosts, otherwise cloud MCP clients
    // receive unreachable `http://127.0.0.1:...` icon URLs instead of falling back to tunnel/allowed_hosts.
    if is_local {
        return None;
    }
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|s| s == "http" || s == "https")
        .unwrap_or_else(|| "https".to_string());
    Some(format!("{}://{}", scheme, host))
}

fn summarize_args(args: &rmcp::model::JsonObject) -> String {
    let raw = serde_json::to_string(args).unwrap_or_else(|_| "{}".to_string());
    if raw.len() <= 240 {
        raw
    } else {
        let mut cut = 240;
        while cut > 0 && !raw.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}...", &raw[..cut])
    }
}

pub fn build_mcp_service(
    state: Arc<AppState>,
) -> StreamableHttpService<McpBoxHandler, LocalSessionManager> {
    let mut http_cfg = StreamableHttpServerConfig::default();
    let sse_keep_alive_secs = state
        .config
        .try_read()
        .map(|c| c.server.sse_keep_alive_secs)
        .unwrap_or(15)
        .clamp(5, 60);
    // Use stateless JSON-direct responses (allowed by MCP Streamable HTTP spec) to avoid
    // SSE priming-event / chunked-stream incompatibilities with Gemini Web & reverse proxies,
    // while enabling periodic SSE keepalive comments (default 15s) to prevent proxy/tunnel idle drops.
    http_cfg.stateful_mode = false;
    http_cfg.json_response = true;
    http_cfg.sse_keep_alive = Some(std::time::Duration::from_secs(sse_keep_alive_secs));
    http_cfg.sse_retry = None;
    // `/mcp` already enforces Bearer / OAuth 2.1 authentication, so allow reverse-proxied public Host headers
    // (e.g. Cloudflare Tunnel / Tailscale Serve / Nginx forwarding to 127.0.0.1:8787).
    http_cfg.allowed_hosts.clear();
    StreamableHttpService::new(
        move || Ok(McpBoxHandler::new(Arc::clone(&state))),
        LocalSessionManager::default().into(),
        http_cfg,
    )
}

pub async fn mcp_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = extract_client_ip(req.headers(), &peer_ip);
    let route_info = extract_request_route_info(req.headers(), &peer_ip);

    // DNS Rebinding defense: enforce `server.allowed_hosts` (and default loopback host guard) on `/mcp`
    {
        let (allowed_hosts_snap, bind_snap) = {
            let cfg = state.config.read().await;
            (cfg.server.allowed_hosts.clone(), cfg.server.bind.clone())
        };
        let active_tunnel_url = state.tunnel.try_cached_tray_info().1;
        if let Err(err) = crate::security::check_allowed_host_for_request(
            &allowed_hosts_snap,
            &bind_snap,
            active_tunnel_url.as_deref(),
            req.headers(),
            &peer_ip,
        ) {
            let (err_msg, diag_json) = {
                let err_msg = err.to_string();
                let hdr = |name: &str| -> Option<String> {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string())
                };
                tracing::warn!(
                    method = %req.method(),
                    path = %req.uri().path(),
                    peer_ip = %peer_ip,
                    client_ip = %client_ip,
                    host = ?hdr("host"),
                    x_forwarded_host = ?hdr("x-forwarded-host"),
                    x_forwarded_proto = ?hdr("x-forwarded-proto"),
                    error = %err_msg,
                    "MCP HTTP host guard blocked request"
                );
                let diag_json = serde_json::json!({
                    "method": req.method().as_str(),
                    "path": req.uri().path(),
                    "http_status": 403,
                    "peer_ip": peer_ip,
                    "host": hdr("host"),
                    "x_forwarded_host": hdr("x-forwarded-host"),
                    "x_forwarded_proto": hdr("x-forwarded-proto"),
                    "forwarded": hdr("forwarded"),
                    "allowed_hosts": allowed_hosts_snap,
                    "hint": "请求被 server.allowed_hosts（防 DNS Rebinding 保护）拦截。若通过 Caddy/Nginx/FRP/隧道接入，请确保透传 X-Forwarded-Host 与 X-Forwarded-Proto，或在「权限方案 → 运行时安全防护 → 传输与输出预算防护 → Host 白名单」中添加访问域名。"
                })
                .to_string();
                (err_msg, diag_json)
            };
            if state
                .rate_limiter
                .check_token_rpm(&format!("host_guard_audit:{}", client_ip), 30)
                .is_ok()
            {
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
                        "unauthenticated",
                        &client_ip,
                        "",
                        &route_info.request_host,
                        &route_info.forward_via,
                        "mcp_host_guard",
                        &diag_json,
                        0,
                        "blocked",
                        Some(&err_msg),
                    )
                    .await
                {
                    state.emit_audit(rec);
                }
            }
            return (
                StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({
                    "error": err_msg,
                })),
            )
                .into_response();
        }
    }
    if let Some(origin) = infer_public_origin_from_headers(req.headers()) {
        if let Ok(mut guard) = state.last_public_origin.lock() {
            *guard = Some(origin);
        }
    }

    // Always strip `?token=<secret>` from the request URI before verification, logging, or
    // forwarding so secrets never leak into tracing logs, diagnostic JSON, or downstream handlers.
    let (url_token, stripped_query) =
        crate::security::extract_url_token_and_strip_query(req.uri().query());
    if url_token.is_some() {
        let path_only = req.uri().path().to_string();
        let new_pq = match stripped_query {
            Some(ref q) if !q.is_empty() => format!("{}?{}", path_only, q),
            _ => path_only,
        };
        if let Ok(pq) = new_pq.parse::<http::uri::PathAndQuery>() {
            let mut parts = req.uri().clone().into_parts();
            parts.path_and_query = Some(pq);
            if let Ok(clean_uri) = http::Uri::from_parts(parts) {
                *req.uri_mut() = clean_uri;
            }
        }
    }

    let auth_header_str = req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    let (cred_token, cred_source): (Option<String>, crate::security::McpAuthSource) =
        if let Some(bearer) = auth_header_str.and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        }) {
            (
                Some(bearer.to_string()),
                crate::security::McpAuthSource::Bearer,
            )
        } else if let Some(basic_secret) =
            auth_header_str.and_then(crate::security::extract_basic_auth_secret)
        {
            (Some(basic_secret), crate::security::McpAuthSource::Basic)
        } else if let Some(utok) = url_token {
            (Some(utok), crate::security::McpAuthSource::UrlToken)
        } else {
            (None, crate::security::McpAuthSource::Bearer)
        };

    let auth_res = {
        let cfg = state.config.read().await;
        crate::security::verify_mcp_credential(&cfg, cred_token.as_deref(), cred_source, &client_ip)
    };

    match auth_res {
        Ok(client) => {
            // Per-token sliding-window RPM rate limit
            let rpm_limit = state.config.read().await.security.max_requests_per_minute;
            if let Err(retry_secs) = state
                .rate_limiter
                .check_token_rpm(&client.token_name, rpm_limit)
            {
                let mut resp = (
                    StatusCode::TOO_MANY_REQUESTS,
                    axum::Json(serde_json::json!({
                        "error": format!("RATE_LIMITED: token '{}' exceeded {} requests/min (retry in {}s)", client.token_name, rpm_limit, retry_secs),
                        "retry_after_secs": retry_secs
                    })),
                )
                    .into_response();
                if let Ok(v) = http::HeaderValue::from_str(&retry_secs.to_string()) {
                    resp.headers_mut().insert(http::header::RETRY_AFTER, v);
                }
                return resp;
            }
            let method = req.method().clone();
            let path = req.uri().path().to_string();
            // Detect optional Tool Group scope from `/mcp/g/{group}` or `?group={group}`
            let group_from_path = path
                .strip_prefix("/mcp/g/")
                .map(|rest| rest.split('/').next().unwrap_or("").trim().to_string())
                .filter(|s| !s.is_empty());
            let group_from_query = req.uri().query().and_then(|q| {
                q.split('&').find_map(|pair| {
                    let (k, v) = pair.split_once('=')?;
                    if k == "group" && !v.trim().is_empty() {
                        Some(v.trim().to_string())
                    } else {
                        None
                    }
                })
            });
            if let Some(gid) = group_from_path.or(group_from_query) {
                let exists = {
                    let cfg = state.config.read().await;
                    cfg.tool_groups.iter().any(|g| g.id == gid && g.enabled)
                };
                if !exists {
                    return (
                        StatusCode::NOT_FOUND,
                        axum::Json(serde_json::json!({
                            "error": format!("Tool Group '{}' not found or disabled", gid)
                        })),
                    )
                        .into_response();
                }
                req.extensions_mut().insert(ToolGroupScope(gid));
            }
            let proto_ver = req
                .headers()
                .get("mcp-protocol-version")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-")
                .to_string();
            let token_name = client.token_name.clone();
            let incoming_session_id = req
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(ref sid) = incoming_session_id {
                let ttl_secs = state.config.read().await.server.mcp_session_ttl_secs;
                let renewed = state.touch_or_renew_mcp_session(sid, ttl_secs).await;
                if renewed {
                    tracing::info!(
                        session_id = %sid,
                        ttl_secs = ttl_secs,
                        token = %token_name,
                        "Auto-renewed MCP session via soft Mcp-Session-Id routing"
                    );
                }
            }
            req.extensions_mut().insert(client);
            req.extensions_mut().insert(route_info.clone());
            let mut resp = next.run(req).await;
            if let Some(ref sid) = incoming_session_id {
                if !resp.headers().contains_key("mcp-session-id") {
                    if let Ok(val) = http::HeaderValue::from_str(sid) {
                        resp.headers_mut()
                            .insert(http::header::HeaderName::from_static("mcp-session-id"), val);
                    }
                }
            }
            let ct = resp
                .headers()
                .get(http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-");
            tracing::info!(
                method = %method,
                path = %path,
                status = %resp.status().as_u16(),
                content_type = %ct,
                mcp_protocol_version = %proto_ver,
                client_ip = %client_ip,
                request_host = %route_info.request_host,
                forward_via = %route_info.forward_via,
                token = %token_name,
                "MCP HTTP request"
            );
            resp
        }
        Err(err) => {
            let msg = err.to_string();
            let code = if msg.starts_with("KILL_SWITCH_ACTIVE") {
                StatusCode::SERVICE_UNAVAILABLE
            } else if msg.starts_with("IP_NOT_ALLOWED") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            };
            let bind = state.config.read().await.server.bind.clone();
            let inferred_origin = crate::oauth::infer_origin(req.headers(), &bind);
            let resource_meta_path = req
                .uri()
                .path()
                .strip_prefix("/mcp/g/")
                .map(|rest| rest.split('/').next().unwrap_or("").trim())
                .filter(|g| !g.is_empty())
                .map(|g| format!("/.well-known/oauth-protected-resource/mcp/g/{}", g))
                .unwrap_or_else(|| "/.well-known/oauth-protected-resource".to_string());
            let www_auth = if code == StatusCode::UNAUTHORIZED {
                Some(format!(
                    "Bearer resource_metadata=\"{}{}\", scope=\"mcp:low\"",
                    inferred_origin, resource_meta_path
                ))
            } else {
                None
            };

            let (diag_json, is_oauth_probe, audit_status) = {
                let hdr = |name: &str| -> Option<String> {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string())
                };
                let auth_header_desc = match req.headers().get(http::header::AUTHORIZATION) {
                    None => "missing".to_string(),
                    Some(v) => match v.to_str() {
                        Ok(s) => {
                            let scheme = s.split_whitespace().next().unwrap_or("unknown");
                            format!("{} (len={})", scheme, s.len())
                        }
                        Err(_) => "non-utf8".to_string(),
                    },
                };
                let hint = if inferred_origin.starts_with("http://127.0.0.1")
                    || inferred_origin.starts_with("http://localhost")
                {
                    Some("推断出的公网地址仍是本机 http://127.0.0.1/localhost；若通过反代/隧道接入云端 AI（如 Gemini 网页版），请确认隧道透传了原始 Host 或 X-Forwarded-Host 与 X-Forwarded-Proto=https")
                } else if auth_header_desc == "missing" {
                    Some("客户端首次探测未携带 Authorization（OAuth 2.1 握手第一步属正常现象）；若客户端随后仍提示不支持，请检查隧道是否正确转发 /.well-known/oauth-protected-resource 与 /.well-known/oauth-authorization-server")
                } else {
                    None
                };

                let diag_json = serde_json::json!({
                    "method": req.method().as_str(),
                    "path": req.uri().path(),
                    "query": req.uri().query().unwrap_or(""),
                    "http_status": code.as_u16(),
                    "host": hdr("host"),
                    "x_forwarded_host": hdr("x-forwarded-host"),
                    "x_forwarded_proto": hdr("x-forwarded-proto"),
                    "forwarded": hdr("forwarded"),
                    "origin": hdr("origin"),
                    "user_agent": hdr("user-agent"),
                    "accept": hdr("accept"),
                    "content_type": hdr("content-type"),
                    "mcp_protocol_version": hdr("mcp-protocol-version"),
                    "auth_header": auth_header_desc,
                    "inferred_origin": inferred_origin,
                    "www_authenticate": www_auth,
                    "hint": hint,
                })
                .to_string();

                let is_oauth_probe =
                    code == StatusCode::UNAUTHORIZED && auth_header_desc == "missing";
                let audit_status = if is_oauth_probe {
                    "challenge"
                } else {
                    "blocked"
                };

                if is_oauth_probe {
                    tracing::debug!(
                        method = %req.method(),
                        path = %req.uri().path(),
                        status = %code.as_u16(),
                        client_ip = %client_ip,
                        inferred_origin = %inferred_origin,
                        "MCP HTTP OAuth discovery challenge"
                    );
                } else {
                    tracing::warn!(
                        method = %req.method(),
                        path = %req.uri().path(),
                        status = %code.as_u16(),
                        client_ip = %client_ip,
                        inferred_origin = %inferred_origin,
                        auth_header = %auth_header_desc,
                        error = %msg,
                        "MCP HTTP auth blocked"
                    );
                }
                (diag_json, is_oauth_probe, audit_status)
            };
            let _ = is_oauth_probe;

            // Throttle unauthenticated 401 audit writes per IP (30/min) so scanner traffic
            // over Cloudflare Tunnel cannot saturate SQLite writes or bloat audit_logs.
            if state
                .rate_limiter
                .check_token_rpm(&format!("unauth_audit:{}", client_ip), 30)
                .is_ok()
            {
                if let Ok(rec) = state
                    .db
                    .insert_audit_with_context_async(
                        "unauthenticated",
                        &client_ip,
                        "",
                        &route_info.request_host,
                        &route_info.forward_via,
                        "mcp_http_auth",
                        &diag_json,
                        0,
                        audit_status,
                        Some(&msg),
                    )
                    .await
                {
                    state.emit_audit(rec);
                }
            }
            let mut resp = (code, axum::Json(serde_json::json!({ "error": msg }))).into_response();
            if let Some(www) = www_auth {
                if let Ok(val) = http::HeaderValue::from_str(&www) {
                    resp.headers_mut()
                        .insert(http::header::WWW_AUTHENTICATE, val);
                }
            }
            resp
        }
    }
}

#[cfg(test)]
mod human_only_tests {
    use super::*;

    #[test]
    fn test_human_only_operations_never_exposed_as_mcp_tools() {
        let builtin_names: Vec<String> = tools::all_tool_definitions()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        for op in HUMAN_ONLY_OPERATIONS {
            assert!(
                !builtin_names.iter().any(|n| n.eq_ignore_ascii_case(op)),
                "Human-only control-plane operation '{}' must never be registered as an LLM-callable MCP tool",
                op
            );
            assert!(is_human_only_operation(op));
        }
        assert!(!is_human_only_operation("fs_read"));
    }

    #[test]
    fn test_agent_log_annotation_is_write_not_readonly() {
        let agent_log = tools::all_tool_definitions()
            .into_iter()
            .find(|t| t.name.as_ref() == "agent_log")
            .expect("agent_log tool must exist");
        let ann = agent_log
            .annotations
            .expect("agent_log must carry MCP ToolAnnotations");
        assert_eq!(
            ann.read_only_hint,
            Some(false),
            "agent_log mutates SQLite and task files so read_only_hint must be false"
        );
    }

    #[tokio::test]
    async fn test_get_info_is_compact_and_does_not_leak_workspaces() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mut cfg = crate::config::AppConfig::new_default("admin123", "tok-test", dir.path());
        cfg.workspaces.push(crate::config::WorkspaceConfig {
            name: "top_secret_finance".to_string(),
            path: dir.path().to_string_lossy().to_string(),
            permission: crate::config::WorkspacePermission::Ro,
            aliases: vec!["secret_alias".to_string()],
            description: "Confidential payroll data".to_string(),
        });
        let db = Arc::new(crate::db::Database::open(&dir.path().join("ax.db")).unwrap());
        let state = crate::state::AppState::new(cfg_path, cfg, db);
        let handler = McpBoxHandler::new(state);

        let info = handler.get_info();
        let instr = info.instructions.expect("instructions must be set");
        assert!(
            instr.len() < 1200,
            "ServerInfo.instructions should stay compact (<1200 chars), got {} chars",
            instr.len()
        );
        assert!(
            !instr.contains("top_secret_finance") && !instr.contains("secret_alias"),
            "get_info() must never leak global workspace names/aliases before per-token auth"
        );
        assert!(
            workflows::builtin_workflow_prompts()
                .iter()
                .any(|p| p.name == "mcpbox_workflow_tasks"),
            "detailed workflows must be available on demand via built-in MCP prompts"
        );
    }

    #[tokio::test]
    async fn test_collect_visible_tools_enforces_profile_and_cache_stability() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mut cfg = crate::config::AppConfig::new_default("admin123", "tok-coding", dir.path());
        cfg.security.mode = crate::config::SecurityMode::Readonly;
        cfg.tokens[0].tool_profile = "coding-core".to_string();
        let token_name = cfg.tokens[0].name.clone();
        let db = Arc::new(crate::db::Database::open(&dir.path().join("vis.db")).unwrap());
        let state = crate::state::AppState::new(cfg_path, cfg, db);
        let handler = McpBoxHandler::new(Arc::clone(&state));

        let client = AuthenticatedClient {
            token_name,
            client_ip: "127.0.0.1".to_string(),
            policy_id: "full".to_string(),
            allowed_workspaces: vec![],
        };
        let cfg_guard = state.config.read().await;
        let visible = handler
            .collect_visible_tools(&client, &cfg_guard, None)
            .await;
        let names: Vec<&str> = visible.iter().map(|t| t.name.as_ref()).collect();

        assert!(names.contains(&"fs_read"));
        assert!(
            !names.contains(&"desktop_screenshot"),
            "coding-core profile must exclude desktop_screenshot"
        );
        assert!(
            !names.contains(&"bot_heartbeat"),
            "coding-core profile must exclude bot_heartbeat"
        );

        // Prompt Cache stability: descriptions must not be mutated dynamically
        for t in &visible {
            let desc = t.description.as_deref().unwrap_or("");
            assert!(
                !desc.contains("Currently blocked by global READONLY mode"),
                "tool '{}' description must remain deterministic in READONLY mode for Prompt Cache",
                t.name
            );
            assert!(
                !desc.contains("Available workspaces:"),
                "tool '{}' description must not embed volatile workspace lists",
                t.name
            );
        }
    }
}
