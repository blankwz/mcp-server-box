use super::{arg_bool, arg_u64, dispatch_tool, workspace_arg};
use crate::config::SecurityMode;
use crate::mcp::is_human_only_operation;
use crate::security::{format_bounded_output, is_mutating_or_exec_tool, AuthenticatedClient};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use rmcp::model::{Content, JsonObject};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_PIPELINE_STEPS: usize = 20;
const MAX_STEP_OUTPUT_BYTES: usize = 4 * 1024;
const MAX_TEMPLATE_VALUE_BYTES: usize = 32 * 1024;
const MAX_PIPELINE_OUTPUT_BYTES: usize = 32 * 1024;

/// Recursively substitute `{{steps.<id>.output}}` placeholders inside JSON arguments.
fn resolve_templates(val: &Value, outputs: &HashMap<String, String>) -> Value {
    match val {
        Value::String(s) => {
            if !s.contains("{{steps.") {
                return Value::String(s.clone());
            }
            let mut out = s.clone();
            for (step_id, step_out) in outputs {
                let token = format!("{{{{steps.{}.output}}}}", step_id);
                if out.contains(&token) {
                    let bounded = if step_out.len() > MAX_TEMPLATE_VALUE_BYTES {
                        let mut cut = MAX_TEMPLATE_VALUE_BYTES;
                        while cut > 0 && !step_out.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        &step_out[..cut]
                    } else {
                        step_out.as_str()
                    };
                    out = out.replace(&token, bounded);
                }
            }
            Value::String(out)
        }
        Value::Array(arr) => {
            Value::Array(arr.iter().map(|v| resolve_templates(v, outputs)).collect())
        }
        Value::Object(map) => {
            let mut next = Map::with_capacity(map.len());
            for (k, v) in map {
                next.insert(k.clone(), resolve_templates(v, outputs));
            }
            Value::Object(next)
        }
        other => other.clone(),
    }
}

fn flatten_contents_text(contents: &[Content]) -> String {
    let mut parts = Vec::new();
    for c in contents {
        if let Some(t) = c.as_text() {
            parts.push(t.text.clone());
        } else {
            parts.push("[binary/multimodal content]".to_string());
        }
    }
    parts.join("\n")
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}\n... [step output truncated at {} of {} bytes]",
        &s[..cut],
        cut,
        s.len()
    )
}

/// Plugin-gated declarative multi-tool batch pipeline (`builtin:batch-pipeline`).
/// Collapses multi-step search -> read -> edit -> check workflows into a single MCP round-trip
/// while enforcing every security gate (Kill Switch, Readonly mode, tool_profile, policy_id,
/// workspace ACL, command whitelist, and SQLite auto-snapshots) on every individual step.
pub(crate) async fn tool_batch_pipeline(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
    active_group_id: Option<&str>,
) -> Result<String> {
    let default_ws = workspace_arg(args).to_string();
    let stop_on_error = arg_bool(args, "stop_on_error").unwrap_or(true);
    let budget_secs = arg_u64(args, "timeout_secs").unwrap_or(45).clamp(1, 120);

    let steps_val = args
        .get("steps")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'steps'"))?;
    if steps_val.is_empty() {
        bail!("'steps' must contain at least 1 step");
    }
    if steps_val.len() > MAX_PIPELINE_STEPS {
        bail!(
            "BATCH_LIMIT_EXCEEDED: 'steps' supports at most {} steps per call (got {})",
            MAX_PIPELINE_STEPS,
            steps_val.len()
        );
    }

    struct PipelineStep {
        id: String,
        tool: String,
        raw_args: JsonObject,
        continue_on_error: bool,
    }

    let mut steps = Vec::with_capacity(steps_val.len());
    for (idx, item) in steps_val.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            bail!("steps[{}] must be an object", idx);
        };
        let tool = obj
            .get("tool")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("steps[{}] missing required 'tool'", idx))?
            .to_string();
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("step_{}", idx + 1));
        let raw_args = obj
            .get("args")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let continue_on_error = obj
            .get("continue_on_error")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // Pre-validate every step's tool permission before executing any step
        if tool == "batch_pipeline" || tool.starts_with("mcp_tool_") {
            bail!(
                "PIPELINE_FORBIDDEN_TOOL: step '{}' cannot invoke recursive or meta tool '{}'",
                id,
                tool
            );
        }
        if is_human_only_operation(&tool) {
            bail!(
                "HUMAN_ONLY_OPERATION: step '{}' cannot invoke human-only operation '{}'",
                id,
                tool
            );
        }

        {
            let cfg = state.config.read().await;
            if cfg.security.kill_switch {
                bail!("KILL_SWITCH_ACTIVE: server is paused by Kill Switch");
            }
            if cfg.security.mode == SecurityMode::Readonly && is_mutating_or_exec_tool(&tool) {
                bail!(
                    "READONLY_MODE: step '{}' tool '{}' is blocked in global Readonly mode",
                    id,
                    tool
                );
            }
            let token_profile = cfg.tool_profile_for_token(&client.token_name);
            if !cfg.is_tool_allowed_by_profile(&token_profile, &tool) {
                bail!(
                    "PROFILE_DENIED: step '{}' tool '{}' is not permitted by tool_profile '{}'",
                    id,
                    tool,
                    token_profile
                );
            }
            if !cfg.is_tool_enabled_for_policy(&client.policy_id, &tool) {
                bail!(
                    "POLICY_DENIED: step '{}' tool '{}' is not permitted by policy '{}'",
                    id,
                    tool,
                    client.policy_id
                );
            }
            if let Some(gid) = active_group_id {
                let in_group = cfg
                    .tool_groups
                    .iter()
                    .find(|g| g.id == gid && g.enabled)
                    .map(|g| g.matches_tool(&tool))
                    .unwrap_or(false);
                if !in_group {
                    bail!(
                        "GROUP_DENIED: step '{}' tool '{}' is not permitted in Tool Group '{}'",
                        id,
                        tool,
                        gid
                    );
                }
            }
        }

        // Enforce builtin plugin enablement gates per step
        if matches!(tool.as_str(), "model_list" | "model_ask" | "session_list")
            && !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_MAGPIE_GATEWAY)
                .await
        {
            bail!(
                "PLUGIN_DISABLED: step '{}' tool '{}' requires builtin:magpie-gateway",
                id,
                tool
            );
        }
        if tool.starts_with("gemini_api_")
            && !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_GEMINI_API)
                .await
        {
            bail!(
                "PLUGIN_DISABLED: step '{}' tool '{}' requires builtin:gemini-api",
                id,
                tool
            );
        }
        if tool.starts_with("gemini_web_")
            && !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
                .await
        {
            bail!(
                "PLUGIN_DISABLED: step '{}' tool '{}' requires builtin:gemini-web",
                id,
                tool
            );
        }
        if (tool.starts_with("bot_") || tool.starts_with("patrol_") || tool.starts_with("worker_"))
            && !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
                .await
        {
            bail!(
                "PLUGIN_DISABLED: step '{}' tool '{}' requires builtin:bot-factory",
                id,
                tool
            );
        }

        steps.push(PipelineStep {
            id,
            tool,
            raw_args,
            continue_on_error,
        });
    }

    let overall_start = Instant::now();
    let deadline = overall_start + Duration::from_secs(budget_secs);
    let mut step_outputs: HashMap<String, String> = HashMap::new();
    let mut report_sections: Vec<String> = Vec::with_capacity(steps.len());
    let mut ok_count = 0usize;
    let mut fail_count = 0usize;
    let mut aborted_reason: Option<String> = None;

    for (idx, step) in steps.iter().enumerate() {
        // Re-check Kill Switch and shared timeout budget before each step
        if state.config.read().await.security.kill_switch {
            aborted_reason = Some(format!(
                "aborted before step '{}' because Kill Switch was activated",
                step.id
            ));
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            aborted_reason = Some(format!(
                "aborted before step '{}' (exceeded {}s pipeline budget)",
                step.id, budget_secs
            ));
            break;
        }

        // Apply template substitution and default workspace inheritance
        let resolved_val = resolve_templates(&Value::Object(step.raw_args.clone()), &step_outputs);
        let mut step_args = resolved_val.as_object().cloned().unwrap_or_default();
        if !step_args.contains_key("workspace") && !default_ws.is_empty() {
            step_args.insert("workspace".to_string(), Value::String(default_ws.clone()));
        }

        // Enforce real-time HITL approval per step on full resolved step arguments
        let (approval_cfg, redaction_cfg) = {
            let cfg = state.config.read().await;
            (
                cfg.security.approval.clone(),
                cfg.security.redaction.clone(),
            )
        };
        let step_args_full = serde_json::to_string(&step_args).unwrap_or_else(|_| "{}".to_string());
        let step_args_bounded = truncate_utf8_bytes(&step_args_full, 64 * 1024);
        if let Some(reason) = state.approvals.check_requires_approval(
            &approval_cfg,
            &client.token_name,
            &step.tool,
            &step_args_bounded,
        ) {
            let step_ws = step_args
                .get("workspace")
                .and_then(|v| v.as_str())
                .unwrap_or(&default_ws)
                .to_string();
            let (redacted_summary, _) = crate::redaction::redact_text(
                &truncate_utf8_bytes(&step_args_full, 240),
                &redaction_cfg,
            );
            let state_for_im = Arc::clone(state);
            if let Err(msg) = state
                .approvals
                .request_approval_with_hook(
                    &approval_cfg,
                    &client.token_name,
                    &client.client_ip,
                    &step_ws,
                    &step.tool,
                    &redacted_summary,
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
                fail_count += 1;
                step_outputs.insert(step.id.clone(), format!("ERROR: {}", msg));
                report_sections.push(format!(
                    "### Step {} [{}] `{}` -> BLOCKED (approval)\n{}\n",
                    idx + 1,
                    step.id,
                    step.tool,
                    msg
                ));
                if stop_on_error && !step.continue_on_error {
                    aborted_reason =
                        Some(format!("stopped after approval-blocked step '{}'", step.id));
                    break;
                }
                continue;
            }
        }

        let step_start = Instant::now();
        let fut = Box::pin(dispatch_tool(state, client, &step.tool, &step_args));
        let step_res = tokio::time::timeout(remaining, fut).await;
        let step_ms = step_start.elapsed().as_millis();

        match step_res {
            Ok(Ok(mut contents)) => {
                crate::redaction::redact_contents(&mut contents, &redaction_cfg);
                let text = flatten_contents_text(&contents);
                step_outputs.insert(step.id.clone(), text.clone());
                ok_count += 1;
                let preview = truncate_utf8_bytes(&text, MAX_STEP_OUTPUT_BYTES);
                report_sections.push(format!(
                    "### Step {} [{}] `{}` -> OK ({}ms)\n{}\n",
                    idx + 1,
                    step.id,
                    step.tool,
                    step_ms,
                    preview
                ));
            }
            Ok(Err(e)) => {
                fail_count += 1;
                let err_msg = e.to_string();
                step_outputs.insert(step.id.clone(), format!("ERROR: {}", err_msg));
                report_sections.push(format!(
                    "### Step {} [{}] `{}` -> ERROR ({}ms)\n{}\n",
                    idx + 1,
                    step.id,
                    step.tool,
                    step_ms,
                    err_msg
                ));
                if stop_on_error && !step.continue_on_error {
                    aborted_reason = Some(format!(
                        "stopped after failed step '{}' (set stop_on_error=false or step.continue_on_error=true to continue)",
                        step.id
                    ));
                    break;
                }
            }
            Err(_) => {
                fail_count += 1;
                report_sections.push(format!(
                    "### Step {} [{}] `{}` -> TIMEOUT ({}ms; exceeded {}s budget)\n",
                    idx + 1,
                    step.id,
                    step.tool,
                    step_ms,
                    budget_secs
                ));
                aborted_reason = Some(format!(
                    "step '{}' exceeded {}s pipeline timeout budget",
                    step.id, budget_secs
                ));
                break;
            }
        }
    }

    let mut out = format!(
        "Pipeline: {}/{} steps succeeded, {} failed (elapsed {}ms, budget {}s)\n",
        ok_count,
        steps.len(),
        fail_count,
        overall_start.elapsed().as_millis(),
        budget_secs
    );
    if let Some(reason) = aborted_reason {
        out.push_str(&format!("Status: {}\n", reason));
    }
    out.push('\n');
    out.push_str(&report_sections.join("\n"));

    Ok(format_bounded_output(
        &out,
        MAX_PIPELINE_OUTPUT_BYTES,
        &state.logs_dir(),
        "batch_pipeline",
    ))
}
