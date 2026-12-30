use super::{arg_bool, arg_str, arg_u64, workspace_arg};
use crate::security::{check_workspace_access, resolve_workspace_path, AuthenticatedClient};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use rmcp::model::JsonObject;
use serde_json::json;
use std::sync::Arc;

pub(super) async fn tool_gemini_api_status(state: &Arc<AppState>) -> Result<String> {
    let status = crate::gemini_api::get_status(state).await;
    Ok(serde_json::to_string_pretty(&status)?)
}

pub(super) async fn tool_gemini_api_run(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let subcommand = arg_str(args, "subcommand")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: subcommand"))?;
    let extra_args: Vec<String> = args
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let timeout_override = args.get("timeout_secs").and_then(|v| v.as_u64());
    let out_rel = arg_str(args, "out_rel_path")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let ws_raw = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut cwd: Option<std::path::PathBuf> = None;
    let mut out_abs: Option<std::path::PathBuf> = None;

    if out_rel.is_some() && ws_raw.is_none() {
        bail!("INVALID_ARGUMENT: 'workspace' is required when 'out_rel_path' is provided");
    }

    if let Some(ws) = ws_raw {
        let cfg = state.config.read().await.clone();
        let canonical_ws = cfg
            .find_workspace(ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| ws.to_string());
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
        let sub_lower = subcommand.to_ascii_lowercase();
        let require_write_cwd =
            crate::gemini_api::WRITING_SUBCOMMANDS.contains(&sub_lower.as_str());
        let ws_root = resolve_workspace_path(&cfg, ws, ".", require_write_cwd)?;
        cwd = Some(ws_root.abs_path);
        if let Some(rel) = out_rel {
            let resolved_out = resolve_workspace_path(&cfg, ws, rel, true)?;
            out_abs = Some(resolved_out.abs_path);
        }
    }

    let res = crate::gemini_api::run_gemini_api(
        state,
        subcommand,
        extra_args,
        cwd,
        out_abs,
        dry_run,
        timeout_override,
    )
    .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

pub(super) async fn tool_gemini_web_status(state: &Arc<AppState>) -> Result<String> {
    let cfg = state.config.read().await.gemini_web.clone();
    if cfg.backend_mode.eq_ignore_ascii_case("extension") {
        let ext = state.gemini_web_ext.status().await;
        let cat = state.gemini_web_ext.catalog().await;
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "mode": "extension",
            "backend_mode": "extension",
            "running": ext.connected,
            "reachable": !ext.tabs.is_empty(),
            "extension_connected": ext.connected,
            "extension_tabs": ext.tabs,
            "available_models": cat.models.len(),
            "total_models": cat.models.len(),
        }))?);
    }
    let status = state.gemini_web.status(&cfg, &state.config_path).await;
    Ok(serde_json::to_string_pretty(&status)?)
}

pub(super) async fn tool_gemini_web_models(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let cfg = state.config.read().await.gemini_web.clone();
    let cat = if cfg.backend_mode.eq_ignore_ascii_case("extension") {
        state.gemini_web_ext.catalog().await
    } else {
        state.gemini_web.fetch_catalog(&cfg).await?
    };
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "gemini_web_models[{}]{{id|name|thinking|context|max_tokens|accounts}}:",
            cat.models.len()
        )];
        for m in &cat.models {
            lines.push(format!(
                "{}|{}|{}|{}|{}|{}",
                m.id,
                m.display_name,
                if m.thinking_levels.is_empty() {
                    "-".to_string()
                } else {
                    m.thinking_levels.join(",")
                },
                m.context_window
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                m.max_tokens
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                m.available_account_count
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
            ));
        }
        if !cat.unavailable.is_empty() {
            lines.push(format!("unavailable: {}", cat.unavailable.join(", ")));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&cat)?)
}

pub(super) async fn tool_gemini_web_chat(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;
    let model = arg_str(args, "model");
    let system_prompt = arg_str(args, "system_prompt");
    let reasoning_effort = arg_str(args, "reasoning_effort");
    let max_tokens = args.get("max_tokens").and_then(|v| v.as_u64());
    let temperature = args.get("temperature").and_then(|v| v.as_f64());
    let cfg = state.config.read().await.gemini_web.clone();
    let res = if cfg.backend_mode.eq_ignore_ascii_case("extension") {
        state
            .gemini_web_ext
            .chat(
                prompt,
                system_prompt,
                model,
                !cfg.continue_session,
                cfg.timeout_secs,
            )
            .await?
    } else {
        state
            .gemini_web
            .chat(
                &cfg,
                model,
                prompt,
                system_prompt,
                reasoning_effort,
                max_tokens,
                temperature,
                None,
            )
            .await?
    };
    Ok(serde_json::to_string_pretty(&res)?)
}

pub(super) async fn tool_gemini_web_keepalive(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let cfg = state.config.read().await.gemini_web.clone();
    let res = state
        .gemini_web
        .keepalive(&cfg, &state.config_path, force)
        .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

pub(super) async fn tool_preview_expose_port(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let port = args
        .get("port")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow!("missing required integer argument: port"))?;
    if port == 0 || port > u16::MAX as u64 {
        bail!("INVALID_PORT: port must be between 1 and 65535");
    }
    let ttl_secs = args
        .get("ttl_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::port_preview::DEFAULT_PREVIEW_TTL_SECS);
    let label = arg_str(args, "label").unwrap_or("").to_string();

    let entry = state.port_previews.expose(
        port as u16,
        ttl_secs,
        label,
        client.token_name.clone(),
        &state.active_bind,
    )?;
    let preview_url = crate::port_preview::build_preview_url(state, &entry).await;
    Ok(serde_json::to_string_pretty(&json!({
        "preview_id": entry.id,
        "port": entry.port,
        "label": entry.label,
        "expires_at": entry.expires_at,
        "preview_url": preview_url,
    }))?)
}

pub(super) async fn tool_preview_list(state: &Arc<AppState>) -> Result<String> {
    let base = crate::transfer::resolve_transfer_base_url(state).await;
    let items = state.port_previews.list(&base);
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

pub(super) async fn tool_preview_revoke(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let id = arg_str(args, "preview_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: preview_id"))?;
    if state.port_previews.revoke(id).is_some() {
        Ok(serde_json::to_string_pretty(&json!({
            "revoked": true,
            "preview_id": id,
        }))?)
    } else {
        bail!(
            "NOT_FOUND: port preview '{}' not found or already expired",
            id
        );
    }
}

pub(super) async fn tool_ask_user(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let question = arg_str(args, "question")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: question"))?;
    let options: Vec<String> = args
        .get("options")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let option_actions: Vec<crate::ask_user::AskOptionAction> = args
        .get("option_actions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let notify_channels: Vec<String> = args
        .get("notify_channels")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let task_id = arg_str(args, "task_id").unwrap_or("").to_string();
    let session_key = arg_str(args, "session_key").unwrap_or("").to_string();
    let ttl_hours = args
        .get("ttl_hours")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::ask_user::DEFAULT_QUESTION_TTL_HOURS);

    let res = crate::ask_user::create_question_and_notify(
        state,
        crate::ask_user::CreateQuestionParams {
            workspace,
            task_id,
            session_key,
            source_agent: client.token_name.clone(),
            question: question.to_string(),
            options,
            option_actions,
            ttl_hours,
            notify_channels,
        },
    )
    .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

pub(super) async fn tool_ask_user_status(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let qid = arg_str(args, "question_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: question_id"))?;
    let qid_upper = qid.to_ascii_uppercase();
    match state
        .db
        .run(move |db| db.get_async_question(&qid_upper))
        .await?
    {
        Some(q) => Ok(serde_json::to_string_pretty(&q)?),
        None => bail!("NOT_FOUND: async question '{}' not found", qid),
    }
}

pub(super) async fn tool_ask_user_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let status = arg_str(args, "status");
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20)
        .clamp(1, 200);
    let status_db = status.map(String::from);
    let ws_db = workspace.map(String::from);
    let items = state
        .db
        .run(move |db| db.list_async_questions(status_db.as_deref(), ws_db.as_deref(), limit))
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

pub(super) async fn tool_patrol_heartbeat(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20);
    let st = Arc::clone(state);
    let ws_owned = workspace.map(String::from);
    let payload = tokio::task::spawn_blocking(move || {
        crate::patrol::build_heartbeat(&st, ws_owned.as_deref(), limit)
    })
    .await
    .map_err(|e| anyhow!("patrol heartbeat task failed: {}", e))??;
    Ok(serde_json::to_string_pretty(&payload)?)
}

pub(super) async fn tool_patrol_card_upsert(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let card_id = arg_str(args, "card_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let title = arg_str(args, "title").unwrap_or("").trim();
    let check_prompt = arg_str(args, "check_prompt").unwrap_or("").trim();
    if card_id.is_none() && (title.is_empty() || check_prompt.is_empty()) {
        bail!("creating a new patrol card requires both 'title' and 'check_prompt'");
    }
    let cadence_hint = arg_str(args, "cadence_hint").unwrap_or("").trim();
    let priority = crate::patrol::validate_card_priority(arg_str(args, "priority").unwrap_or(""))?;
    let status = crate::patrol::validate_card_status(arg_str(args, "status").unwrap_or(""))?;
    let last_result = arg_str(args, "last_result");
    let mark_checked = args
        .get("mark_checked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let card_id_db = card_id.map(String::from);
    let ws_db = workspace.clone();
    let title_db = title.to_string();
    let prompt_db = check_prompt.to_string();
    let cadence_db = cadence_hint.to_string();
    let prio_db = priority.clone();
    let st_db = status.clone();
    let last_res_db = last_result.map(String::from);
    let rec = state
        .db
        .run(move |db| {
            db.upsert_patrol_card(
                card_id_db.as_deref(),
                &ws_db,
                &title_db,
                &prompt_db,
                &cadence_db,
                &prio_db,
                &st_db,
                last_res_db.as_deref(),
                mark_checked,
            )
        })
        .await?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

pub(super) async fn tool_patrol_directive_create(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let action_raw = arg_str(args, "action")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: action"))?;
    let action = crate::patrol::validate_directive_action(action_raw)?;
    let target_schedule = arg_str(args, "target_schedule").unwrap_or("").trim();
    let cron = arg_str(args, "cron").unwrap_or("").trim();
    let trigger_description = arg_str(args, "trigger_description").unwrap_or("").trim();
    let query_override = arg_str(args, "query_override").unwrap_or("").trim();
    let reason = arg_str(args, "reason").unwrap_or("").trim();

    let action_db = action.clone();
    let target_db = target_schedule.to_string();
    let cron_db = cron.to_string();
    let trig_db = trigger_description.to_string();
    let q_ov_db = query_override.to_string();
    let reason_db = reason.to_string();
    let rec = state
        .db
        .run(move |db| {
            db.create_schedule_directive(
                &action_db, &target_db, &cron_db, &trig_db, &q_ov_db, &reason_db,
            )
        })
        .await?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

pub(super) async fn tool_patrol_directive_ack(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let id = arg_str(args, "directive_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: directive_id"))?;
    let status = arg_str(args, "status").unwrap_or("acked").trim();
    if status != "acked" && status != "rejected" {
        bail!("INVALID_STATUS: status must be 'acked' or 'rejected'");
    }
    let ack_note = arg_str(args, "ack_note").unwrap_or("").trim();
    match state
        .db
        .ack_schedule_directive(&id.to_ascii_uppercase(), status, ack_note)?
    {
        Some(rec) => Ok(serde_json::to_string_pretty(&rec)?),
        None => bail!("NOT_FOUND: schedule directive '{}' not found", id),
    }
}

pub(super) async fn tool_worker_dispatch(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let ws_name = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: workspace"))?;
    let engine = arg_str(args, "engine")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: engine"))?;
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;

    let (canonical_ws, ws_root) = {
        let cfg = state.config.read().await;
        let ws = cfg
            .find_workspace(ws_name)
            .ok_or_else(|| anyhow!("WORKSPACE_NOT_FOUND: '{}'", ws_name))?;
        if ws.permission != crate::config::WorkspacePermission::Rw {
            bail!(
                "READ_ONLY_WORKSPACE: worker_dispatch requires RW permission on '{}'",
                ws.name
            );
        }
        (ws.name.clone(), std::path::PathBuf::from(&ws.path))
    };
    check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;

    let task_id = arg_str(args, "task_id").unwrap_or("").to_string();
    let use_worktree = args
        .get("use_worktree")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let preview_port = match args.get("preview_port").and_then(|v| v.as_u64()) {
        Some(p) if p > 0 && p <= u16::MAX as u64 => Some(p as u16),
        Some(_) => bail!("INVALID_PORT: preview_port must be between 1 and 65535"),
        None => None,
    };
    let timeout_secs = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS);
    let notify_im = args
        .get("notify_im")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let rec = crate::cli_worker::dispatch_worker(
        state,
        crate::cli_worker::DispatchWorkerParams {
            workspace: canonical_ws,
            workspace_root: ws_root,
            engine: engine.to_string(),
            prompt: prompt.to_string(),
            task_id,
            use_worktree,
            preview_port,
            timeout_secs,
            notify_im,
            requested_by: client.token_name.clone(),
        },
    )
    .await?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

pub(super) async fn tool_worker_status(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let id = arg_str(args, "worker_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: worker_id"))?;
    let id_upper = id.to_ascii_uppercase();
    match state.db.run(move |db| db.get_cli_worker(&id_upper)).await? {
        Some(rec) => {
            if !rec.workspace.trim().is_empty() {
                check_workspace_access(&client.allowed_workspaces, &rec.workspace)?;
            }
            Ok(serde_json::to_string_pretty(&rec)?)
        }
        None => bail!("NOT_FOUND: cli worker '{}' not found", id),
    }
}

pub(super) async fn tool_worker_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let status = arg_str(args, "status");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20);
    let ws_db = workspace.map(String::from);
    let st_db = status.map(String::from);
    let items = state
        .db
        .run(move |db| db.list_cli_workers(ws_db.as_deref(), st_db.as_deref(), limit))
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

pub(super) async fn tool_run_timeline(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let keyword = arg_str(args, "keyword")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(15)
        .clamp(1, 50);

    let ws_db = workspace.map(String::from);
    let kw_db = keyword.map(String::from);
    let (conversations, snapshots, workers, patrol_cards) = state
        .db
        .run(move |db| {
            let conversations =
                db.list_agent_conversations(ws_db.as_deref(), kw_db.as_deref(), limit)?;
            let snapshots =
                db.list_snapshots(ws_db.as_deref(), None, kw_db.as_deref(), None, limit as i64)?;
            let workers = db.list_cli_workers(ws_db.as_deref(), None, limit)?;
            let patrol_cards = db.list_patrol_cards(Some("active"), ws_db.as_deref(), limit)?;
            Ok((conversations, snapshots, workers, patrol_cards))
        })
        .await?;

    Ok(serde_json::to_string_pretty(&json!({
        "workspace": workspace.unwrap_or("all"),
        "keyword": keyword.unwrap_or(""),
        "conversation_count": conversations.len(),
        "snapshot_count": snapshots.len(),
        "worker_count": workers.len(),
        "active_patrol_count": patrol_cards.len(),
        "conversations": conversations,
        "snapshots": snapshots,
        "workers": workers,
        "patrol_cards": patrol_cards,
    }))?)
}

pub(super) async fn tool_bot_templates() -> Result<String> {
    let templates = crate::bot_factory::builtin_bot_templates();
    Ok(serde_json::to_string_pretty(&json!({
        "count": templates.len(),
        "templates": templates,
    }))?)
}

pub(super) async fn tool_bot_create(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let bot_id = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tpl = arg_str(args, "template_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|tid| {
            crate::bot_factory::find_template(tid)
                .ok_or_else(|| anyhow!("TEMPLATE_NOT_FOUND: '{}'", tid))
        })
        .transpose()?;

    let raw_workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    let workspace = if raw_workspace.is_empty() || raw_workspace == "__global__" {
        raw_workspace
    } else {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&raw_workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| raw_workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
        canonical_ws
    };

    // Strict cross-account ownership protection BEFORE mutating bot_blueprints
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let (Some(req_owner), Some(ref caller)) = (explicit_owner, &caller_account) {
        if req_owner != caller.as_str() {
            bail!(
                "ACCOUNT_MISMATCH: 当前连接账号 '{}' 无权将 Bot 归属设置为其他账号 '{}'。",
                caller,
                req_owner
            );
        }
    }
    if let (Some(bid), Some(ref caller)) = (bot_id, &caller_account) {
        let bid_check = bid.to_ascii_uppercase();
        if let Some(existing) = state
            .db
            .run(move |db| db.get_bot_blueprint(&bid_check))
            .await?
        {
            let b_owner = existing.owner_account.trim();
            if !b_owner.is_empty() && b_owner != caller.as_str() {
                bail!(
                    "ACCOUNT_MISMATCH: Bot '{}' 属于 AI 账号 '{}'，当前连接账号 '{}' 无权修改或接管。",
                    existing.id,
                    b_owner,
                    caller
                );
            }
        }
    }

    let name = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.name))
        .unwrap_or("");
    let role =
        tpl.as_ref()
            .map(|t| t.role)
            .unwrap_or_else(|| if bot_id.is_some() { "" } else { "custom" });
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.default_prompt))
        .unwrap_or("");
    if bot_id.is_none() && (name.is_empty() || prompt.is_empty()) {
        bail!("creating a Bot requires either 'template_id' or both 'name' and 'prompt'");
    }
    let tool_profile = arg_str(args, "tool_profile")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.tool_profile))
        .unwrap_or("");
    let autonomy_raw = arg_str(args, "autonomy_level")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.autonomy_level))
        .unwrap_or("");
    let autonomy = crate::bot_factory::validate_autonomy_level(autonomy_raw)?;
    let notify_condition = arg_str(args, "notify_condition")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.notify_condition))
        .unwrap_or("");
    let cadence_hint = tpl.as_ref().map(|t| t.cadence_hint).unwrap_or("");
    let cooldown_mins = args
        .get("cooldown_mins")
        .and_then(|v| v.as_i64())
        .or_else(|| tpl.as_ref().map(|t| t.cooldown_mins));
    let max_failures = args
        .get("max_failures")
        .and_then(|v| v.as_i64())
        .or_else(|| tpl.as_ref().map(|t| t.max_failures));
    let memory_notes = arg_str(args, "memory_notes");
    let watermark = arg_str(args, "watermark");
    let active_window_hours = args.get("active_window_hours").and_then(|v| v.as_i64());
    let status = crate::bot_factory::validate_bot_status(arg_str(args, "status").unwrap_or(""))?;

    let bot_id_db = bot_id.map(String::from);
    let name_db = name.to_string();
    let role_db = role.to_string();
    let ws_db = workspace.clone();
    let tp_db = tool_profile.to_string();
    let auto_db = autonomy.clone();
    let prompt_db = prompt.to_string();
    let nc_db = notify_condition.to_string();
    let ch_db = cadence_hint.to_string();
    let mem_db = memory_notes.map(String::from);
    let st_db = status.clone();
    let wm_db = watermark.map(String::from);
    let mut rec = state
        .db
        .run(move |db| {
            let mut rec = db.upsert_bot_blueprint(
                bot_id_db.as_deref(),
                &name_db,
                &role_db,
                &ws_db,
                &tp_db,
                &auto_db,
                &prompt_db,
                &nc_db,
                &ch_db,
                cooldown_mins,
                mem_db.as_deref(),
                max_failures,
                &st_db,
            )?;
            if wm_db.is_some() || active_window_hours.is_some() {
                if let Some(updated) = db.update_bot_blueprint_patrol_state(
                    &rec.id,
                    wm_db.as_deref(),
                    active_window_hours,
                    None,
                )? {
                    rec = updated;
                }
            }
            Ok(rec)
        })
        .await?;
    let target_owner = explicit_owner.or(caller_account.as_deref());
    if let Some(owner) = target_owner {
        if bot_id.is_none() || explicit_owner.is_some() {
            let rec_id_db = rec.id.clone();
            let owner_db = owner.to_string();
            if let Some(updated) = state
                .db
                .run(move |db| db.set_bot_owner_account(&rec_id_db, &owner_db))
                .await?
            {
                rec = updated;
            }
        }
    }
    Ok(serde_json::to_string_pretty(&rec)?)
}

pub(super) async fn tool_bot_delete(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let bot_id = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: bot_id"))?;
    let bid_upper = bot_id.to_ascii_uppercase();
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let bid_check = bid_upper.clone();
    let existing = state
        .db
        .run(move |db| db.get_bot_blueprint(&bid_check))
        .await?;
    let Some(bot) = existing else {
        bail!("NOT_FOUND: bot '{}' not found", bot_id);
    };
    if let Some(ref caller) = caller_account {
        let b_owner = bot.owner_account.trim();
        if !b_owner.is_empty() && b_owner != caller.as_str() {
            bail!(
                "ACCOUNT_MISMATCH: Bot '{}' 属于 AI 账号 '{}'，当前连接账号 '{}' 无权删除，避免跨账号误删。",
                bot.id,
                b_owner,
                caller
            );
        }
    }
    let bid_del = bid_upper.clone();
    let deleted = state
        .db
        .run(move |db| db.delete_bot_blueprint(&bid_del))
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "deleted": deleted,
        "bot_id": bid_upper,
        "name": bot.name,
    }))?)
}

fn parse_bot_ids_value(val: Option<&serde_json::Value>) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        Some(serde_json::Value::Array(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    for part in s.split(',') {
                        let t = part.trim().to_ascii_uppercase();
                        if !t.is_empty() {
                            out.push(t);
                        }
                    }
                }
            }
        }
        Some(serde_json::Value::String(s)) => {
            for part in s.split(',') {
                let t = part.trim().to_ascii_uppercase();
                if !t.is_empty() {
                    out.push(t);
                }
            }
        }
        _ => {}
    }
    out.sort();
    out.dedup();
    out
}

pub(super) async fn tool_bot_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let status = arg_str(args, "status");
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_ws: Option<String> = if let Some(ws) = workspace {
        if ws == "__global__" {
            Some("__global__".to_string())
        } else {
            let canonical_ws = {
                let cfg = state.config.read().await;
                cfg.find_workspace(ws)
                    .map(|w| w.name.clone())
                    .unwrap_or_else(|| ws.to_string())
            };
            check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
            Some(canonical_ws)
        }
    } else {
        None
    };
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(50);
    let st_db = status.map(String::from);
    let ws_db = resolved_ws;
    let mut items = state
        .db
        .run(move |db| db.list_bot_blueprints(st_db.as_deref(), ws_db.as_deref(), 200))
        .await?;
    let effective_owner = match explicit_owner {
        Some("all") | Some("*") => None,
        Some(o) => Some(o.to_string()),
        None => caller_account.clone(),
    };
    if let Some(ref owner) = effective_owner {
        items.retain(|b| b.owner_account.trim() == owner.as_str());
    }
    items.truncate(limit.clamp(1, 200));
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "caller_account": caller_account.unwrap_or_default(),
        "effective_owner_account": effective_owner.unwrap_or_else(|| "all".to_string()),
        "items": items,
    }))?)
}

pub(super) async fn tool_bot_heartbeat(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_ws: Option<String> = if let Some(ws) = workspace {
        if ws == "__global__" {
            Some("__global__".to_string())
        } else {
            let canonical_ws = {
                let cfg = state.config.read().await;
                cfg.find_workspace(ws)
                    .map(|w| w.name.clone())
                    .unwrap_or_else(|| ws.to_string())
            };
            check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
            Some(canonical_ws)
        }
    } else {
        None
    };
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(50);
    let peer_client = arg_str(args, "peer_client")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let owner_account = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let mut bot_ids = parse_bot_ids_value(args.get("bot_ids"));
    if let Some(single_id) = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        bot_ids.push(single_id.to_ascii_uppercase());
    }
    let include_global = args
        .get("include_global")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let verify_only = args
        .get("verify_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let st = Arc::clone(state);
    let ws_owned = resolved_ws;
    let peer_owned = peer_client.map(String::from);
    let owner_owned = owner_account.map(String::from);
    let caller_owned = caller_account.clone();
    let payload = tokio::task::spawn_blocking(move || {
        crate::bot_factory::build_bot_heartbeat_scoped(
            &st,
            crate::bot_factory::BotHeartbeatOptions {
                workspace: ws_owned.as_deref(),
                limit,
                peer_client: peer_owned.as_deref(),
                owner_account: owner_owned.as_deref(),
                caller_account: caller_owned.as_deref(),
                bot_ids,
                include_global,
                verify_only,
                dry_run: false,
            },
        )
    })
    .await
    .map_err(|e| anyhow!("bot heartbeat task failed: {}", e))??;
    Ok(serde_json::to_string_pretty(&payload)?)
}

pub(super) async fn tool_bot_record_run(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let bot_id_opt = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let outcome = arg_str(args, "outcome")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: outcome"))?;
    let summary = arg_str(args, "summary").unwrap_or("").trim();
    let memory_notes_raw = arg_str(args, "memory_notes");
    let memory_mode = arg_str(args, "memory_mode")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "replace".to_string());
    let watermark = arg_str(args, "watermark");
    let pending_publish = arg_str(args, "pending_publish");
    let dispatch_id = arg_str(args, "dispatch_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let dispatch_stage = arg_str(args, "stage")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // If bot_id is omitted/empty but dispatch_id is given (e.g. room without a dedicated Bot yet),
    // resolve from the dispatch root or record directly to the chatroom without crashing!
    let resolved_bot_id: Option<String> = if let Some(bid) = bot_id_opt {
        Some(bid.to_ascii_uppercase())
    } else if let Some(did) = dispatch_id {
        let did_u = did.to_ascii_uppercase();
        let root = state
            .db
            .run(move |db| db.get_bot_dispatch_root(&did_u))
            .await?;
        if let Some(r) = root {
            if !r.bot_id.trim().is_empty() {
                Some(r.bot_id.trim().to_ascii_uppercase())
            } else {
                let raw_stage = dispatch_stage.unwrap_or_else(|| {
                    if outcome.eq_ignore_ascii_case("failed") {
                        "failed"
                    } else {
                        "done"
                    }
                });
                let stage_norm = match raw_stage.trim().to_ascii_lowercase().as_str() {
                    "working" | "in_progress" | "running" => "working",
                    "done" | "completed" | "ok" => "done",
                    "failed" | "error" => "failed",
                    _ => "done",
                };
                let did_db = r.dispatch_id.clone();
                let ws_db = r.workspace.clone();
                let bname_db = if r.bot_name.trim().is_empty() {
                    "项目值班 Bot".to_string()
                } else {
                    r.bot_name.clone()
                };
                let sender_db = client.token_name.clone();
                let content_db = if summary.is_empty() {
                    format!("任务 {} 状态更新：{}", did_db, stage_norm)
                } else {
                    summary.to_string()
                };
                let stage_db = stage_norm.to_string();
                let did_sync = did_db.clone();
                let stage_sync = stage_db.clone();
                let sender_sync = sender_db.clone();
                let content_sync = content_db.clone();
                let msg = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db,
                            &ws_db,
                            "",
                            &bname_db,
                            &stage_db,
                            &sender_db,
                            &content_db,
                            &stage_db,
                        )
                    })
                    .await?;
                crate::bot_factory::sync_dispatch_stage_to_task(
                    state,
                    &did_sync,
                    &stage_sync,
                    &sender_sync,
                    &content_sync,
                )
                .await;
                return Ok(serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "dispatch_only": true,
                    "dispatch_id": msg.dispatch_id,
                    "stage": msg.stage,
                }))?);
            }
        } else {
            bail!("missing required argument: bot_id");
        }
    } else {
        bail!("missing required argument: bot_id");
    };
    let bot_id_owned = resolved_bot_id.unwrap();
    let bot_id = bot_id_owned.as_str();

    // Cross-account write protection: prevent Account B from recording runs on Account A's Bot
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let bid_upper = bot_id.to_ascii_uppercase();
    let existing_bot = state
        .db
        .run(move |db| db.get_bot_blueprint(&bid_upper))
        .await?;
    if let (Some(ref caller), Some(ref existing)) = (&caller_account, &existing_bot) {
        let b_owner = existing.owner_account.trim();
        if !b_owner.is_empty() && b_owner != caller.as_str() {
            bail!(
                "ACCOUNT_MISMATCH: Bot '{}' 属于 AI 账号 '{}'，当前连接账号 '{}' 无权回写其运行记录，避免跨账号错乱。",
                existing.id,
                b_owner,
                caller
            );
        }
    }
    let computed_memory_notes: Option<String> = match (memory_notes_raw, memory_mode.as_str()) {
        (Some(entry), "append") => {
            let prev = existing_bot
                .as_ref()
                .map(|b| b.memory_notes.as_str())
                .unwrap_or("");
            Some(crate::bot_factory::append_memory_timeline(
                prev,
                entry,
                chrono::Utc::now(),
                10,
            ))
        }
        (Some(full), _) => Some(full.to_string()),
        (None, _) => None,
    };

    match crate::bot_factory::record_run_and_alert_if_tripped(
        state,
        bot_id,
        outcome,
        summary,
        computed_memory_notes.as_deref(),
        watermark,
        pending_publish,
    )
    .await?
    {
        Some((bot, tripped)) => {
            if let Some(did) = dispatch_id {
                let raw_stage = dispatch_stage.unwrap_or_else(|| {
                    if outcome.eq_ignore_ascii_case("failed") {
                        "failed"
                    } else {
                        "done"
                    }
                });
                let stage_norm = match raw_stage.trim().to_ascii_lowercase().as_str() {
                    "working" | "in_progress" | "running" => "working",
                    "done" | "completed" | "ok" => "done",
                    "failed" | "error" => "failed",
                    _ => "done",
                };
                let did_db = did.to_ascii_uppercase();
                let did_lookup = did_db.clone();
                let root_ws = state
                    .db
                    .run(move |db| db.get_bot_dispatch_root(&did_lookup))
                    .await
                    .ok()
                    .flatten()
                    .map(|r| r.workspace);
                let ws_db = root_ws.unwrap_or_else(|| bot.workspace.clone());
                let bid_db = bot.id.clone();
                let bname_db = bot.name.clone();
                let sender_db = client.token_name.clone();
                let content_db = if summary.is_empty() {
                    format!("任务 {} 状态更新：{}", did_db, stage_norm)
                } else {
                    summary.to_string()
                };
                let stage_db = stage_norm.to_string();
                let did_sync = did_db.clone();
                let stage_sync = stage_db.clone();
                let sender_sync = sender_db.clone();
                let content_sync = content_db.clone();
                let _ = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db,
                            &ws_db,
                            &bid_db,
                            &bname_db,
                            &stage_db,
                            &sender_db,
                            &content_db,
                            &stage_db,
                        )
                    })
                    .await;
                crate::bot_factory::sync_dispatch_stage_to_task(
                    state,
                    &did_sync,
                    &stage_sync,
                    &sender_sync,
                    &content_sync,
                )
                .await;
            }
            Ok(serde_json::to_string_pretty(&json!({
                "ok": true,
                "tripped_circuit_breaker": tripped,
                "bot": bot,
            }))?)
        }
        None => bail!("NOT_FOUND: bot '{}' not found", bot_id),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub(super) async fn tool_bot_delegate(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let parent_dispatch_id = args
        .get("parent_dispatch_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing required parameter 'parent_dispatch_id'"))?;
    let content = args
        .get("content")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing required parameter 'content'"))?;
    let workspace = args
        .get("workspace")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let bot_id = args
        .get("bot_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let send_wake_email = args
        .get("send_wake_email")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    // Enforce workspace authorization & account isolation before delegating
    let caller_account = {
        let cfg = state.config.read().await;
        if !workspace.is_empty() && workspace != "__global__" {
            let resolved_ws = cfg
                .workspaces
                .iter()
                .find(|w| w.name == workspace || w.aliases.iter().any(|a| a == workspace))
                .map(|w| w.name.as_str())
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "UNKNOWN_WORKSPACE: workspace '{}' is not configured",
                        workspace
                    )
                })?;
            check_workspace_access(&client.allowed_workspaces, resolved_ws)?;
        }
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    if let Some(ref caller) = caller_account {
        let pid_chk = parent_dispatch_id.to_ascii_uppercase();
        if let Some(parent_root) = state
            .db
            .run(move |db| db.get_bot_dispatch_root(&pid_chk))
            .await?
        {
            if !parent_root.bot_id.trim().is_empty() {
                let p_bid = parent_root.bot_id.trim().to_ascii_uppercase();
                if let Some(p_bot) = state.db.run(move |db| db.get_bot_blueprint(&p_bid)).await? {
                    if !p_bot.owner_account.trim().is_empty()
                        && p_bot.owner_account.trim() != caller.as_str()
                    {
                        bail!(
                            "ACCOUNT_MISMATCH: parent dispatch '{}' belongs to another AI account",
                            parent_dispatch_id
                        );
                    }
                }
            }
        }
        if !bot_id.is_empty() {
            let bid_chk = bot_id.to_ascii_uppercase();
            if let Some(target_bot) = state
                .db
                .run(move |db| db.get_bot_blueprint(&bid_chk))
                .await?
            {
                if !target_bot.owner_account.trim().is_empty()
                    && target_bot.owner_account.trim() != caller.as_str()
                {
                    bail!(
                        "ACCOUNT_MISMATCH: bot '{}' belongs to another AI account; cross-account delegation is blocked",
                        target_bot.id
                    );
                }
            }
        }
    }

    let val = crate::bot_factory::delegate_bot_subtask(
        state,
        parent_dispatch_id,
        workspace,
        bot_id,
        content,
        send_wake_email,
    )
    .await?;
    Ok(serde_json::to_string_pretty(&val)?)
}

pub(super) async fn tool_bot_schedule_sync(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const MAX_SYNC_ITEMS: usize = 50;
    let default_peer_raw = arg_str(args, "peer_client")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Web AI");
    let default_peer = truncate_chars(default_peer_raw, 64);

    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let (Some(req_owner), Some(ref caller)) = (explicit_owner, &caller_account) {
        if req_owner != caller.as_str() {
            bail!(
                "ACCOUNT_MISMATCH: 当前连接的 AI 授权账号 ({}) 与 bot_schedule_sync 指定的 owner_account ({}) 不一致，已拒绝写入错误账号。",
                caller,
                req_owner
            );
        }
    }
    let effective_owner = explicit_owner
        .map(str::to_string)
        .or(caller_account.clone())
        .unwrap_or_default();
    let default_bot_ids = parse_bot_ids_value(args.get("bot_ids")).join(",");

    let mut synced = Vec::new();
    if let Some(arr) = args.get("schedules").and_then(|v| v.as_array()) {
        if arr.len() > MAX_SYNC_ITEMS {
            bail!(
                "TOO_MANY_SCHEDULES: max {} schedules per bot_schedule_sync call (got {})",
                MAX_SYNC_ITEMS,
                arr.len()
            );
        }
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let name = truncate_chars(
                obj.get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or(""),
                160,
            );
            if name.is_empty() {
                continue;
            }
            let peer = truncate_chars(
                obj.get("peer_client")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&default_peer),
                64,
            );
            let remote_id = truncate_chars(
                obj.get("remote_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                128,
            );
            let cadence = truncate_chars(
                obj.get("cadence")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                120,
            );
            let status_raw = obj
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("active");
            let status = crate::bot_factory::validate_remote_schedule_status(status_raw)?;
            let notes = truncate_chars(
                obj.get("notes")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                500,
            );
            let item_bot_ids = {
                let parsed = parse_bot_ids_value(obj.get("bot_ids")).join(",");
                if parsed.is_empty() {
                    default_bot_ids.clone()
                } else {
                    parsed
                }
            };
            let peer_db = peer.clone();
            let rid_db = remote_id.clone();
            let name_db = name.clone();
            let cad_db = cadence.clone();
            let st_db = status.clone();
            let notes_db = notes.clone();
            let own_db = effective_owner.clone();
            let bids_db = item_bot_ids.clone();
            let rec = state
                .db
                .run(move |db| {
                    db.upsert_remote_schedule_scoped(
                        &peer_db, &rid_db, &name_db, &cad_db, &st_db, &notes_db, &own_db, &bids_db,
                    )
                })
                .await?;
            synced.push(rec);
        }
    } else if let Some(name_raw) = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let name = truncate_chars(name_raw, 160);
        let remote_id = truncate_chars(arg_str(args, "remote_id").unwrap_or("").trim(), 128);
        let cadence = truncate_chars(arg_str(args, "cadence").unwrap_or("").trim(), 120);
        let status = crate::bot_factory::validate_remote_schedule_status(
            arg_str(args, "status").unwrap_or("active"),
        )?;
        let notes = truncate_chars(arg_str(args, "notes").unwrap_or("").trim(), 500);
        let peer_db = default_peer.clone();
        let rid_db = remote_id.clone();
        let name_db = name.clone();
        let cad_db = cadence.clone();
        let st_db = status.clone();
        let notes_db = notes.clone();
        let own_db = effective_owner.clone();
        let bids_db = default_bot_ids.clone();
        let rec = state
            .db
            .run(move |db| {
                db.upsert_remote_schedule_scoped(
                    &peer_db, &rid_db, &name_db, &cad_db, &st_db, &notes_db, &own_db, &bids_db,
                )
            })
            .await?;
        synced.push(rec);
    } else {
        bail!("missing required argument: provide either `schedules` array or top-level `name`");
    }

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "owner_account": effective_owner,
        "synced_count": synced.len(),
        "items": synced,
    }))?)
}

pub(super) async fn tool_expose_manage(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let action = arg_str(args, "action")
        .map(|s| s.trim().to_ascii_lowercase())
        .ok_or_else(|| anyhow!("missing required parameter 'action' (create | list | close)"))?;

    match action.as_str() {
        "list" => {
            let entries = state.expose.list();
            let mut views = Vec::with_capacity(entries.len());
            for e in &entries {
                views.push(crate::expose::build_share_view(state, e).await);
            }
            Ok(serde_json::to_string_pretty(&json!({
                "count": views.len(),
                "shares": views
            }))?)
        }
        "close" => {
            let id = arg_str(args, "share_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("missing required parameter 'share_id'"))?;
            let closed = state.expose.close(id);
            if let Some(ref e) = closed {
                if let Some(ref pid) = e.port_preview_id {
                    let _ = state.port_previews.revoke(pid);
                }
            }
            Ok(serde_json::to_string_pretty(&json!({
                "closed": closed.is_some(),
                "share_id": id
            }))?)
        }
        "create" => {
            let mode_str = arg_str(args, "mode").ok_or_else(|| {
                anyhow!("missing required parameter 'mode' (file | folder | site | port)")
            })?;
            let mode = crate::expose::ShareMode::parse(mode_str)?;
            let ttl_secs =
                arg_u64(args, "ttl_secs").unwrap_or(crate::expose::DEFAULT_SHARE_TTL_SECS);
            let label = arg_str(args, "label").unwrap_or("").to_string();
            let allow_upload = arg_bool(args, "allow_upload").unwrap_or(false);

            let entry = match mode {
                crate::expose::ShareMode::Port => {
                    let port = arg_u64(args, "port").ok_or_else(|| {
                        anyhow!("missing required parameter 'port' for mode='port'")
                    })? as u16;
                    let pv = state.port_previews.expose(
                        port,
                        ttl_secs,
                        label.clone(),
                        client.token_name.clone(),
                        &state.active_bind,
                    )?;
                    state.expose.register_port_share(
                        port,
                        pv.id,
                        ttl_secs,
                        label,
                        client.token_name.clone(),
                    )?
                }
                crate::expose::ShareMode::File
                | crate::expose::ShareMode::Folder
                | crate::expose::ShareMode::Site => {
                    let ws = workspace_arg(args);
                    let rel = arg_str(args, "path").unwrap_or(".");
                    let resolved = {
                        let cfg = state.config.read().await;
                        resolve_workspace_path(&cfg, ws, rel, allow_upload)?
                    };
                    let (abs_path, norm_rel) = crate::expose::resolve_share_target(
                        &resolved.root,
                        &resolved.rel_path,
                        mode,
                    )?;
                    state.expose.create_fs_share(
                        mode,
                        resolved.workspace_name,
                        norm_rel,
                        abs_path,
                        ttl_secs,
                        allow_upload,
                        label,
                        client.token_name.clone(),
                    )?
                }
            };
            let view = crate::expose::build_share_view(state, &entry).await;
            Ok(serde_json::to_string_pretty(&view)?)
        }
        other => bail!(
            "INVALID_ACTION: unsupported action '{}' (use create | list | close)",
            other
        ),
    }
}
