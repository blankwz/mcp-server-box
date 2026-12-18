pub mod tools;

use crate::config::{SecurityMode, WorkspacePermission};
use crate::security::{
    check_tool_gate, extract_client_ip, extract_request_route_info, is_mutating_or_exec_tool,
    verify_mcp_bearer, AuthenticatedClient, RequestRouteInfo,
};
use crate::state::AppState;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, Content, GetPromptRequestParams, GetPromptResult, Icon,
    Implementation, ListPromptsResult, ListToolsResult, PaginatedRequestParams, Prompt,
    PromptMessage, PromptMessageRole, ProtocolVersion, ServerCapabilities, ServerInfo,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone)]
pub struct McpBoxHandler {
    pub state: Arc<AppState>,
}

impl McpBoxHandler {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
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
        info.protocol_version = ProtocolVersion::V_2025_03_26;
        info.capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_prompts()
            .build();
        info.server_info = Implementation::new("mcp-server-box", env!("CARGO_PKG_VERSION"));
        let mut instructions = String::from(
            "mcp-server-box remote development & ops MCP server with token-bound security policies.\n\
             When the user mentions a project or workspace name/alias (e.g. 'XXX项目', 'XXX空间'), \
             call `workspace_list` or match against the configured workspaces below and pass the exact `workspace` name to file/shell/task tools.\n\
             Project Tasks Workflow: Projects store Markdown tasks in `.mcp-server-box/tasks/T-*.md`. \
             When asked to pick up or check project tasks, call `task_list` -> `task_get`, update status to `in_progress` via `task_update` when starting, \
             and update status to `in_review` (or `blocked` if stuck) with a concise `progress_note` upon finishing. \
             Acceptance criteria are optional in task files: if the user did not provide them, automatically determine reasonable acceptance criteria and self-test before marking `in_review`. \
             AI-Driven Subtask Breakdown (AFTER Restatement): Subtasks are NOT mechanically split by the server. ALWAYS first restate the user's requirement in your own words (and clarify any ambiguity); ONLY AFTER restatement is complete, if the task involves multiple requirements or steps, break them down yourself into an explicit `## 拆解子任务` checklist (`- [ ] ...`) via `task_update`, check off each item (`- [x]`) only after verifying it, and confirm all subtasks pass before setting `in_review`. \
             Auto Concurrency & Branch Lifecycle (Zero User Branch Setup): Users do NOT need to configure Git branches. Before editing code in a Git workspace, call `worktree_list(workspace)` once to get the deterministic concurrency report (`recommended_mode`, `active_in_progress_tasks`, `stale_in_progress_tasks`, `main_dirty`, and per-worktree `health`): \
             (1) If `recommended_mode == \"main_workspace\"`, work directly in the main workspace without creating any branch or worktree. \
             (2) If `recommended_mode == \"create_worktree\"`, automatically call `worktree_create(workspace, task_id)` (idempotent if already created) and pass `workspace: \"<workspace>@<task_id>\"` to all file/shell tools. \
             (3) Zombie/Orphan Prevention: If `worktree_list` reports any existing task worktree with `health == \"safe_to_clean\"` (0 uncommitted changes & 0 unmerged commits), you may safely clean it with `worktree_remove(..., delete_branch=true)`; if `health == \"stale_needs_review\"` or `stale_in_progress_tasks` is non-empty (>2h untouched), NEVER force-delete user work—briefly mention the stale item to the user so nothing is permanently forgotten. \
             (4) Upon finishing an isolated worktree task and passing tests, automatically call `worktree_finish(workspace, task_id, commit_message)` to safely commit (excluding `.env`/keys), merge into main when clean & conflict-free, and delete the temporary worktree & branch; if main is dirty/detached or conflicts occur, `worktree_finish` aborts safely and preserves the branch—report the status in `progress_note`.\n\
             Requirement Restatement & Probing Rule (MANDATORY on every user requirement): Whenever the user proposes a new requirement, ALWAYS first restate the requirement in your own words to confirm understanding; if any detail is unclear or ambiguous, ask sharp clarifying questions BEFORE breaking down subtasks, editing code, or running mutating actions.\n\
             Remote Agent Conversation Archive (`agent_log`): For ad-hoc user requests initiated directly in chat (not triggered from an existing task file), \
             BEFORE starting substantive work call `agent_log` with `direction: \"user_input\"`, `workspace`, a shared `session_key`, the user's full verbatim prompt in `content`, your own-words restatement in `restatement`, any clarifying/probing questions in `questions`, AND `task_mode`: \
             (1) `task_mode: \"new_task\"` for real code/config/doc modifications that produce deliverables needing human review; \
             (2) `task_mode: \"continue_task\"` (optionally with `task_id`) for follow-ups or short continuations (e.g. '继续', '按方案2改', '补边界处理') so they merge into the existing active task instead of spawning duplicate cards; \
             (3) `task_mode: \"log_only\"` for packaging/builds ('打包'/'发布包'), read-only log/status checks, or pure Q&A/discussion so they stay archived in the conversation timeline without polluting the Tasks/Review board. \
             RIGHT BEFORE sending your final answer, call `agent_log` with `direction: \"agent_output\"`, the same `workspace` & `session_key`, and the complete response shown to the user so the host keeps a permanent project timeline even if the remote chat is deleted.\n\
             Multi-Model Orchestration via Local Magpie (`model_list`, `model_ask`, `session_list`): When delegating subtasks to other models through `model_ask`, ALWAYS reuse the returned `continuation_id` for follow-up turns on the same worker thread to preserve history and maximize Prompt Cache hits, share the parent `session_key` across worker threads of the same task, and pass local workspace paths via `files` instead of pasting large source code into `prompt`.",
        );
        if let Ok(cfg) = self.state.config.try_read() {
            if let Some(title) = cfg.server.mcp_title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                info.server_info.title = Some(title.to_string());
            }
            let mut icons: Vec<Icon> = Vec::new();
            let public_origin = self
                .state
                .last_public_origin
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .or_else(|| self.state.tunnel.try_cached_tray_info().1);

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
                    ic.sizes = Some(vec!["128x128".to_string()]);
                    icons.push(ic);
                } else if let Some((mime, _)) = crate::web::decode_data_uri_icon(icon_url) {
                    let ver = &crate::config::sha256_hex(icon_url)[..8];
                    let ext = crate::web::icon_ext_for_mime(&mime);
                    // Advertise ONLY clean HTTPS URL with extension + cache-busting hash when public_origin is known
                    // (cloud clients like Gemini reject `data:` URIs or cache extensionless URLs indefinitely).
                    if let Some(ref origin) = public_origin {
                        let mut ic = Icon::new(format!(
                            "{}/mcp-icon.{}?v={}",
                            origin.trim_end_matches('/'),
                            ext,
                            ver
                        ));
                        ic.mime_type = Some(mime);
                        ic.sizes = Some(vec!["128x128".to_string()]);
                        icons.push(ic);
                    } else {
                        let mut data_ic = Icon::new(icon_url);
                        data_ic.mime_type = Some(mime);
                        data_ic.sizes = Some(vec!["128x128".to_string()]);
                        icons.push(data_ic);
                    }
                }
            } else if let Some(ref origin) = public_origin {
                let mime = crate::web::default_icon_mime();
                let ext = crate::web::icon_ext_for_mime(mime);
                let mut ic = Icon::new(format!(
                    "{}/mcp-icon.{}",
                    origin.trim_end_matches('/'),
                    ext
                ));
                ic.mime_type = Some(mime.to_string());
                ic.sizes = Some(vec!["64x64".to_string()]);
                icons.push(ic);
            }
            if !icons.is_empty() {
                info.server_info.icons = Some(icons);
            }
            if !cfg.workspaces.is_empty() {
                instructions.push_str("\n\nConfigured workspaces:");
                for ws in &cfg.workspaces {
                    let perm = match ws.permission {
                        WorkspacePermission::Ro => "RO",
                        WorkspacePermission::Rw => "RW",
                    };
                    let alias_part = if ws.aliases.is_empty() {
                        String::new()
                    } else {
                        format!(" (aliases: {})", ws.aliases.join(", "))
                    };
                    let desc_part = if ws.description.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", ws.description.trim())
                    };
                    instructions.push_str(&format!(
                        "\n- `{}` [{}]{}{}",
                        ws.name, perm, alias_part, desc_part
                    ));
                }
            }
            if let Some(skills_md) =
                crate::skills::format_skills_instructions(&cfg.skills, &cfg.workspaces)
            {
                instructions.push_str(&skills_md);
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
        let mode = cfg.security.mode;
        let visible_ws: Vec<String> = cfg
            .workspaces
            .iter()
            .filter(|ws| {
                client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == &ws.name)
            })
            .map(|ws| {
                let perm = match ws.permission {
                    WorkspacePermission::Ro => "RO",
                    WorkspacePermission::Rw => "RW",
                };
                let mut parts = vec![format!("{}[{}]", ws.name, perm)];
                if !ws.aliases.is_empty() {
                    parts.push(format!("aliases:{}", ws.aliases.join("/")));
                }
                if !ws.description.trim().is_empty() {
                    parts.push(ws.description.trim().to_string());
                }
                parts.join(" - ")
            })
            .collect();
        let ws_summary = if visible_ws.is_empty() {
            String::new()
        } else {
            format!(" Available workspaces: {}", visible_ws.join("; "))
        };
        let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
            .workspaces
            .iter()
            .filter(|ws| {
                client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == &ws.name)
            })
            .cloned()
            .collect();
        let skills_hint = crate::skills::format_skills_tool_hint(&cfg.skills, &authorized_ws);

        let mut filtered: Vec<rmcp::model::Tool> = tools::all_tool_definitions()
            .into_iter()
            .filter(|t| {
                let name = t.name.as_ref();
                // Always expose all tools enabled by the token's bound policy so switching global
                // Readonly <-> Readwrite takes effect immediately without forcing MCP clients to reconnect.
                // Runtime execution is still strictly enforced by Gate 3 (`check_tool_gate`).
                cfg.is_tool_enabled_for_policy(&client.policy_id, name)
            })
            .map(|mut t| {
                if t.name.as_ref() == "workspace_list" && !ws_summary.is_empty() {
                    let base = t.description.as_deref().unwrap_or("");
                    t.description = Some(format!("{}{}", base, ws_summary).into());
                }
                if t.name.as_ref() == "skill_read" && !skills_hint.is_empty() {
                    let base = t.description.as_deref().unwrap_or("");
                    t.description = Some(format!("{}{}", base, skills_hint).into());
                }
                if mode == SecurityMode::Readonly && is_mutating_or_exec_tool(t.name.as_ref()) {
                    let base = t.description.as_deref().unwrap_or("");
                    t.description = Some(
                        format!(
                            "{} [Currently blocked by global READONLY mode; switch server to READWRITE to execute immediately without reconnecting]",
                            base
                        )
                        .into(),
                    );
                }
                tools::sanitize_tool_schema_for_gemini(&mut t);
                t
            })
            .collect();

        let upstream_tools = self
            .state
            .upstream_pool
            .list_tools_for_policy(&cfg, &client.policy_id)
            .await;
        filtered.extend(upstream_tools);

        Ok(ListToolsResult::with_all_items(filtered))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let started = Instant::now();
        let tool_name = request.name.to_string();
        let args = request.arguments.unwrap_or_default();
        let client = extract_client(&self.state, &context);
        let route_info = extract_route_info(&context);
        let args_summary = summarize_args(&args);
        let req_bytes = serde_json::to_string(&args).map(|s| s.len()).unwrap_or(0);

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
                    | "fs_search"
                    | "fs_batch_search"
                    | "fs_quick_outline"
                    | "fs_patch"
                    | "fs_write"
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
                if let Ok(rec) = self.state.db.insert_audit_with_context(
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
                ) {
                    self.state.emit_audit(rec);
                }
                return Ok(CallToolResult::error(vec![Content::text(msg)]));
            }

            match self
                .state
                .upstream_pool
                .call_proxied_tool(&upstream_cfg, &remote_tool_name, &args)
                .await
            {
                Ok(contents) => {
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self.state.db.insert_audit_with_context(
                        &client.token_name,
                        &client.client_ip,
                        &format!("upstream:{}", upstream_cfg.id),
                        &route_info.request_host,
                        &route_info.forward_via,
                        &tool_name,
                        &args_summary,
                        dur,
                        "ok",
                        None,
                    ) {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::success(contents));
                }
                Err(err) => {
                    let msg = err.to_string();
                    let dur = started.elapsed().as_millis() as i64;
                    if let Ok(rec) = self.state.db.insert_audit_with_context(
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
                    ) {
                        self.state.emit_audit(rec);
                    }
                    return Ok(CallToolResult::error(vec![Content::text(msg)]));
                }
            }
        }

        // Gates 1, 3, 4 (Kill Switch, Global Mode, Token-bound Policy)
        let gate_res = {
            let cfg = self.state.config.read().await;
            check_tool_gate(&cfg, &client.policy_id, &tool_name)
        };

        if let Err(err) = gate_res {
            let msg = err.to_string();
            let dur = started.elapsed().as_millis() as i64;
            if let Ok(rec) = self.state.db.insert_audit_with_context(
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
            ) {
                self.state.emit_audit(rec);
            }
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Execute tool (includes Gate 5: path sandbox / env masking / probe host / policy cmd whitelist)
        match tools::dispatch_tool(&self.state, &client, &tool_name, &args).await {
            Ok(contents) => {
                let dur = started.elapsed().as_millis() as i64;
                let resp_bytes: usize = contents
                    .iter()
                    .map(|c| serde_json::to_string(c).map(|s| s.len()).unwrap_or(0))
                    .sum();
                if let Ok(rec) = self.state.db.insert_audit_with_payload(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    "ok",
                    None,
                    req_bytes,
                    resp_bytes,
                ) {
                    self.state.emit_audit(rec);
                }
                Ok(CallToolResult::success(contents))
            }
            Err(err) => {
                let msg = err.to_string();
                let dur = started.elapsed().as_millis() as i64;
                let status = if msg.starts_with("PATH_")
                    || msg.starts_with("WORKSPACE_")
                    || msg.starts_with("HOST_FORBIDDEN")
                    || msg.starts_with("COMMAND_")
                    || msg.starts_with("DANGEROUS_COMMAND_BLOCKED")
                    || msg.starts_with("WRITE_GUARD")
                    || msg.starts_with("POLICY_")
                    || msg.starts_with("KILLED_BY_KILL_SWITCH")
                    || msg.starts_with("PROTECTED_PROCESS_BLOCKED")
                    || msg.starts_with("PERMISSION_DENIED")
                    || msg.starts_with("DESKTOP_")
                    || msg.starts_with("SENSITIVE_ACTION_BLOCKED")
                    || msg.starts_with("HOTKEY_BLOCKED")
                    || msg.starts_with("RAW_COORDINATES_DENIED")
                    || msg.starts_with("INTERRUPTED_BY_USER")
                {
                    "blocked"
                } else {
                    "error"
                };
                if let Ok(rec) = self.state.db.insert_audit_with_context(
                    &client.token_name,
                    &client.client_ip,
                    &audit_workspace,
                    &route_info.request_host,
                    &route_info.forward_via,
                    &tool_name,
                    &args_summary,
                    dur,
                    status,
                    Some(&msg),
                ) {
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
        if cfg.security.kill_switch || !cfg.is_tool_enabled_for_policy(&client.policy_id, "skill_read")
        {
            return Ok(ListPromptsResult::with_all_items(vec![]));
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
        let prompts: Vec<Prompt> = crate::skills::discover_local_skills(&cfg.skills, &authorized_ws)
            .into_iter()
            .map(|s| {
                let desc = if s.description.is_empty() {
                    Some(format!("Load local host skill '{}'", s.name))
                } else {
                    Some(s.description)
                };
                Prompt::new(s.name, desc, None)
            })
            .collect();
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
    let host_only = host.split(':').next().unwrap_or(host);
    let is_local = host_only.eq_ignore_ascii_case("localhost")
        || host_only == "127.0.0.1"
        || host_only == "::1";
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or("").trim().to_ascii_lowercase())
        .filter(|s| s == "http" || s == "https")
        .unwrap_or_else(|| if is_local { "http".to_string() } else { "https".to_string() });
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
    if let Some(origin) = infer_public_origin_from_headers(req.headers()) {
        if let Ok(mut guard) = state.last_public_origin.lock() {
            *guard = Some(origin);
        }
    }

    let bearer = req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")));

    let auth_res = {
        let cfg = state.config.read().await;
        verify_mcp_bearer(&cfg, bearer, &client_ip)
    };

    match auth_res {
        Ok(client) => {
            let method = req.method().clone();
            let path = req.uri().path().to_string();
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
            let www_auth = if code == StatusCode::UNAUTHORIZED {
                Some(format!(
                    "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\", scope=\"mcp:low\"",
                    inferred_origin
                ))
            } else {
                None
            };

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

            let is_oauth_probe = code == StatusCode::UNAUTHORIZED && auth_header_desc == "missing";
            let audit_status = if is_oauth_probe { "challenge" } else { "blocked" };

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

            if let Ok(rec) = state.db.insert_audit_with_context(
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
            ) {
                state.emit_audit(rec);
            }
            let mut resp = (code, axum::Json(serde_json::json!({ "error": msg }))).into_response();
            if let Some(www) = www_auth {
                if let Ok(val) = http::HeaderValue::from_str(&www) {
                    resp.headers_mut().insert(http::header::WWW_AUTHENTICATE, val);
                }
            }
            resp
        }
    }
}
