pub mod auth;
mod dispatch;
pub mod error;
mod resources;
pub mod schema;
pub mod tools;
pub mod workflows;

use crate::config::AppConfig;
use crate::security::AuthenticatedClient;
use crate::state::AppState;
use auth::{extract_client, extract_tool_group};
#[allow(unused_imports)]
pub use auth::{mcp_auth_middleware, ToolGroupScope};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, GetPromptRequestParams, GetPromptResult, Icon,
    Implementation, ListPromptsResult, ListResourcesResult, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams, ReadResourceResult,
    ServerCapabilities, ServerInfo,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use std::sync::Arc;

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
        let batch_pipeline_on = self
            .state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BATCH_PIPELINE)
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
                if !batch_pipeline_on && name == "batch_pipeline" {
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
            let schema_base = serde_json::to_string(ut.input_schema.as_ref()).unwrap_or_default();
            let ro_hint = ut
                .annotations
                .as_ref()
                .and_then(|a| a.read_only_hint)
                .unwrap_or(false);
            let schema_str = format!("{}|ro={}", schema_base, ro_hint);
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
        let mut instructions = String::from(workflows::SLIM_SERVER_INSTRUCTIONS);
        if let Ok(cfg) = self.state.config.try_read() {
            if cfg.skills.enabled && cfg.skills.inject_into_instructions {
                if let Some(skill_idx) =
                    crate::skills::format_skills_instructions(&cfg.skills, &cfg.workspaces)
                {
                    instructions.push_str(&skill_idx);
                }
            }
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
        self.handle_call_tool(request, context).await
    }

    async fn list_prompts(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        self.handle_list_prompts(request, context).await
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResult, McpError> {
        self.handle_get_prompt(request, context).await
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        self.handle_list_resources(request, context).await
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, McpError> {
        self.handle_read_resource(request, context).await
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

#[cfg(test)]
mod tests;
