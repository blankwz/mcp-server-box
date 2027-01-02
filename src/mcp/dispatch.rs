use super::auth::{
    extract_client, extract_route_info, extract_soft_session_id, extract_tool_group,
};
use super::{error, is_human_only_operation, tools, McpBoxHandler};
use crate::config::SecurityMode;
use crate::security::check_tool_gate;
use rmcp::model::{CallToolRequestParams, CallToolResult, Content};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer};
use std::sync::Arc;
use std::time::Instant;

impl McpBoxHandler {
    pub(super) async fn handle_call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let started = Instant::now();
        let mut tool_name = request.name.to_string();
        let mut args = request.arguments.unwrap_or_default();
        let client = extract_client(&self.state, &context);
        let route_info = extract_route_info(&context);
        let soft_session_id = extract_soft_session_id(&context);
        let format_summary_with_sid = |base: String| -> String {
            if let Some(ref sid) = soft_session_id {
                let short_sid: String = sid.chars().take(16).collect();
                if base.is_empty() {
                    format!("[sid:{}]", short_sid)
                } else {
                    format!("[sid:{}] {}", short_sid, base)
                }
            } else {
                base
            }
        };
        let mut args_summary = format_summary_with_sid(summarize_args(&args));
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
                args_summary = format_summary_with_sid(summarize_args(&args));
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

        // Resolve persistent tool aliases (`security.tool_aliases`: old_name -> canonical_name)
        // Must run BEFORE human-only guard, Tool Group boundary, Tool Pinning, and dispatch so
        // aliases can never bypass Tool Group boundaries, human-only restrictions, or SHA-256
        // Rug-Pull pinning, and can never target lazy meta-tools (`mcp_tool_*`).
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
        if is_human_only_operation(&tool_name) {
            return Ok(CallToolResult::error(vec![Content::text(format!(
                "HUMAN_ONLY_OPERATION: '{}' is strictly restricted to Admin Web UI or local CLI and cannot be invoked by LLM tools.",
                tool_name
            ))]));
        }

        // Enforce Tool Group boundary if connected via `/mcp/g/{group}` (on resolved canonical name)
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

        // Enforce SHA-256 Tool Pinning (block quarantined Rug-Pull tampered tools)
        if let Some(tampered) = self.state.tool_pins.tampered_by_tool_name(&tool_name) {
            let msg = format!(
                "TOOL_TAMPERED: 外部工具 '{}' 的描述或 Schema 哈希已发生静默变更（防 Rug-Pull 拦截）。请在 Web 控制台「权限 → 工具防篡改钉扎」审查 Diff 并手动批准后再调用。",
                tampered.tool_name
            );
            return Ok(CallToolResult::error(vec![Content::text(msg)]));
        }

        // Global Kill Switch & per-token Tool Profile gate before ANY dispatch branch
        // (covers proxied upstreams, ops-toolbox, channels, rustxng, REST bridges, external plugins, and built-in tools)
        let approval_args_full = {
            let cfg = self.state.config.read().await;
            if let Err(e) = crate::security::check_kill_switch(&cfg) {
                return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
            }
            let profile = cfg.tool_profile_for_token(&client.token_name);
            if !cfg.is_tool_allowed_by_profile(&profile, &tool_name) {
                let msg = format!(
                    "TOOL_PROFILE_BLOCKED [reason=profile_blocked, profile={}]: tool '{}' is not permitted under token profile '{}'. Adjust the token's tool_profile in Admin UI -> Tokens if needed.",
                    profile, tool_name, profile
                );
                return Ok(CallToolResult::error(vec![Content::text(msg)]));
            }
            let raw_full = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string());
            let (redacted_summary, _) =
                crate::redaction::redact_text(&args_summary, &cfg.security.redaction);
            args_summary = redacted_summary;
            if raw_full.len() <= 64 * 1024 {
                raw_full
            } else {
                let mut cut = 64 * 1024;
                while cut > 0 && !raw_full.is_char_boundary(cut) {
                    cut -= 1;
                }
                raw_full[..cut].to_string()
            }
        };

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
                    | "run_checks"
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
                &approval_args_full,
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
                if tool_name == "ops_task_run"
                    && (cfg.security.mode == SecurityMode::Readonly
                        || (client.policy_id == "low"
                            && !cfg.is_tool_enabled_for_policy(&client.policy_id, &tool_name)))
                {
                    // Allow prompt analysis in readonly, block script execution in readonly or low policy
                    let tid = args
                        .get("task_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .unwrap_or("");
                    let is_allowed_prompt_only = cfg
                        .ops_toolbox
                        .tasks
                        .iter()
                        .find(|t| t.id == tid)
                        .map(|t| t.kind == crate::config::OpsTaskKind::PromptAnalysis)
                        .unwrap_or(false);
                    if !is_allowed_prompt_only {
                        return Ok(CallToolResult::error(vec![Content::text(
                            "POLICY_DENIED: script ops tasks are blocked in readonly mode or read-only policy 'low'",
                        )]));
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
                    &approval_args_full,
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
                    && (matches!(cfg.security.mode, crate::config::SecurityMode::Readonly)
                        || (client.policy_id == "low"
                            && !cfg.is_tool_enabled_for_policy(&client.policy_id, &tool_name)))
                {
                    return Ok(CallToolResult::error(vec![Content::text(
                        "POLICY_DENIED: 当前处于只读模式或只读策略 'low'，禁止通过 MCP 发送外部渠道消息。",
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
                &approval_args_full,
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
                                    "notify_events": c.notify_events,
                                    "auto_notify_ready": crate::channels::is_channel_auto_notify_ready(c),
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
                    let image_path_arg = args
                        .get("image_path")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let image_ws = args
                        .get("workspace")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("default");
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
                        Some(ch) => {
                            if let Some(rel_img) = image_path_arg {
                                let resolved_res = {
                                    let cfg = self.state.config.read().await;
                                    let canonical_ws = cfg
                                        .find_workspace(image_ws)
                                        .map(|w| w.name.clone())
                                        .unwrap_or_else(|| image_ws.to_string());
                                    crate::security::check_workspace_access(
                                        &client.allowed_workspaces,
                                        &canonical_ws,
                                    )
                                    .and_then(|_| {
                                        crate::security::resolve_workspace_path(
                                            &cfg,
                                            &canonical_ws,
                                            &rel_img,
                                            false,
                                        )
                                    })
                                };
                                match resolved_res {
                                    Ok(resolved) => crate::channel_stream::send_channel_image(
                                        &self.state,
                                        &ch,
                                        target.as_deref(),
                                        &resolved.abs_path,
                                        &text,
                                    )
                                    .await
                                    .map(|rec| {
                                        serde_json::to_string_pretty(&rec).unwrap_or_default()
                                    }),
                                    Err(e) => Err(e),
                                }
                            } else {
                                crate::channels::send_channel_message(
                                    &self.state,
                                    &ch,
                                    target.as_deref(),
                                    &text,
                                )
                                .await
                                .map(|rec| serde_json::to_string_pretty(&rec).unwrap_or_default())
                            }
                        }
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
                &approval_args_full,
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
                    if !rb.read_only_hint
                        && (cfg.security.mode == SecurityMode::Readonly
                            || (client.policy_id == "low"
                                && !cfg.is_tool_enabled_for_policy(&client.policy_id, &tool_name)))
                    {
                        return Ok(CallToolResult::error(vec![Content::text(format!(
                            "POLICY_DENIED: mutating REST bridge tool '{}' is blocked in readonly mode or read-only policy 'low'",
                            tool_name
                        ))]));
                    }
                }
                let approval_cfg = self.state.config.read().await.security.approval.clone();
                if let Some(reason) = self.state.approvals.check_requires_approval(
                    &approval_cfg,
                    &client.token_name,
                    &tool_name,
                    &approval_args_full,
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

        // Dispatch external Magpie/OpenCode plugin tools (enforce Readonly & low-policy guard)
        let ext_tools = self.state.plugins.list_external_tools().await;
        if ext_tools.iter().any(|t| t.full_name == tool_name) {
            let approval_cfg = {
                let cfg = self.state.config.read().await;
                if let Err(e) = crate::security::check_kill_switch(&cfg) {
                    return Ok(CallToolResult::error(vec![Content::text(e.to_string())]));
                }
                if cfg.security.mode == SecurityMode::Readonly {
                    return Ok(CallToolResult::error(vec![Content::text(format!(
                        "READONLY_MODE: external plugin tool '{}' is blocked in global Readonly mode",
                        tool_name
                    ))]));
                }
                if client.policy_id == "low"
                    && !cfg.is_tool_enabled_for_policy(&client.policy_id, &tool_name)
                {
                    return Ok(CallToolResult::error(vec![Content::text(format!(
                        "POLICY_DENIED: external plugin tool '{}' is not permitted under read-only policy 'low'",
                        tool_name
                    ))]));
                }
                cfg.security.approval.clone()
            };
            if let Some(reason) = self.state.approvals.check_requires_approval(
                &approval_cfg,
                &client.token_name,
                &tool_name,
                &approval_args_full,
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

        // Gate 0c: Builtin plugin gate (batch-pipeline)
        if tool_name == "batch_pipeline"
            && !self
                .state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_BATCH_PIPELINE)
                .await
        {
            let msg = "PLUGIN_DISABLED [reason=plugin_disabled, plugin=builtin:batch-pipeline]: tool 'batch_pipeline' requires enabling builtin plugin 'builtin:batch-pipeline' in Admin UI -> Plugins.".to_string();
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
            &approval_args_full,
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
            res = async {
                if tool_name == "batch_pipeline" {
                    let out = tools::pipeline::tool_batch_pipeline(
                        &self.state,
                        &client,
                        &args,
                        active_group_id.as_deref(),
                    )
                    .await?;
                    Ok(vec![Content::text(out)])
                } else {
                    tools::dispatch_tool(&self.state, &client, &tool_name, &args).await
                }
            } => res,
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
