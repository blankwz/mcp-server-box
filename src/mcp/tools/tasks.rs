use super::{arg_bool, arg_str, arg_u64, workspace_arg};
use crate::security::{check_workspace_access, resolve_workspace_path, AuthenticatedClient};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use rmcp::model::JsonObject;
use serde_json::{json, Value};
use std::sync::Arc;

#[allow(clippy::too_many_arguments)]
pub(super) fn format_skill_list_output(
    enabled: bool,
    skills: Vec<crate::skills::DiscoveredSkill>,
    query: Option<&str>,
    scope_filter: Option<&str>,
    ws_filter: Option<&str>,
    compact: bool,
    limit: usize,
    offset: usize,
) -> Result<String> {
    let total = skills.len();
    let q_norm = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let sc_norm = scope_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");
    let ws_norm = ws_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let filtered: Vec<_> = skills
        .into_iter()
        .filter(|s| {
            if let Some(ref sc) = sc_norm {
                let is_proj = s.workspace.is_some();
                if (sc == "project" && !is_proj) || (sc == "global" && is_proj) {
                    return false;
                }
            }
            if let Some(ref wf) = ws_norm {
                let matches_ws = s
                    .workspace
                    .as_deref()
                    .map(|w| w.to_lowercase() == *wf || w.to_lowercase().contains(wf))
                    .unwrap_or(false);
                if !matches_ws {
                    return false;
                }
            }
            match &q_norm {
                None => true,
                Some(q) => {
                    s.name.to_lowercase().contains(q)
                        || s.description.to_lowercase().contains(q)
                        || s.workspace
                            .as_deref()
                            .map(|w| w.to_lowercase().contains(q))
                            .unwrap_or(false)
                }
            }
        })
        .collect();
    let matched = filtered.len();
    let page: Vec<_> = filtered.into_iter().skip(offset).take(limit).collect();

    if compact {
        let mut lines = Vec::with_capacity(page.len() + 4);
        lines.push(format!(
            "# Skills (enabled={}, total={}, matched={}, showing={}..{})",
            enabled,
            total,
            matched,
            offset,
            offset + page.len()
        ));
        lines.push("| name | scope | files | description |".to_string());
        lines.push("| --- | --- | ---: | --- |".to_string());
        for s in &page {
            let scope = s
                .workspace
                .as_deref()
                .map(|w| format!("project:{}", w))
                .unwrap_or_else(|| "global".to_string());
            let desc: String = s
                .description
                .replace(['\r', '\n', '|'], " ")
                .chars()
                .take(72)
                .collect();
            lines.push(format!(
                "| {} | {} | {} | {} |",
                s.name,
                scope,
                s.files.len(),
                desc
            ));
        }
        return Ok(lines.join("\n"));
    }

    let items: Vec<Value> = page
        .into_iter()
        .map(|s| {
            let short_desc: String = s.description.chars().take(120).collect();
            json!({
                "name": s.name,
                "description": short_desc,
                "scope": if s.workspace.is_some() { "project" } else { "global" },
                "workspace": s.workspace,
                "source_dir": s.source_dir,
                "file_count": s.files.len(),
            })
        })
        .collect();
    let mut payload = json!({
        "enabled": enabled,
        "total": total,
        "matched": matched,
        "count": items.len(),
        "offset": offset,
        "skills": items,
    });
    if items.len() > 40 {
        payload["hint"] = json!("Tip: pass compact=true, scope='project'|'global', workspace, or query to avoid large JSON output truncation.");
    }
    Ok(serde_json::to_string_pretty(&payload)?)
}

pub(super) async fn tool_skill_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let query = arg_str(args, "query");
    let scope_filter = arg_str(args, "scope");
    let ws_filter = arg_str(args, "workspace");
    let compact = arg_bool(args, "compact").unwrap_or(false);
    let limit = arg_u64(args, "limit").unwrap_or(200).clamp(1, 200) as usize;
    let offset = arg_u64(args, "offset").unwrap_or(0) as usize;

    let cfg = state.config.read().await;
    let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .cloned()
        .collect();
    let skills = crate::skills::discover_local_skills(&cfg.skills, &authorized_ws);
    format_skill_list_output(
        cfg.skills.enabled,
        skills,
        query,
        scope_filter,
        ws_filter,
        compact,
        limit,
        offset,
    )
}

pub(super) async fn tool_skill_read(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let name = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'name' is required"))?;
    let rel_file = arg_str(args, "file");
    let cfg = state.config.read().await;
    let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .cloned()
        .collect();
    let (skill, file, content) =
        crate::skills::read_skill_file(&cfg.skills, &authorized_ws, name, rel_file, false)?;
    let scope_label = skill
        .workspace
        .as_deref()
        .map(|w| format!("project:{}", w))
        .unwrap_or_else(|| "global".to_string());
    Ok(format!(
        "# Skill: {} ({}, scope={})\nAvailable files: {}\n\n{}",
        skill.name,
        file,
        scope_label,
        skill.files.join(", "),
        content
    ))
}

pub(super) async fn tool_agent_log(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let direction_raw = arg_str(args, "direction")
        .ok_or_else(|| anyhow!("MISSING_PARAM: 'direction' is required"))?;
    let direction = match direction_raw.trim().to_lowercase().as_str() {
        "user_input" | "input" | "user" => "user_input",
        "agent_output" | "output" | "assistant" | "agent" => "agent_output",
        "note" | "summary" => "note",
        other => bail!(
            "INVALID_DIRECTION: '{}' (expected 'user_input', 'agent_output', or 'note')",
            other
        ),
    };
    let content =
        arg_str(args, "content").ok_or_else(|| anyhow!("MISSING_PARAM: 'content' is required"))?;
    if content.trim().is_empty() {
        bail!("INVALID_CONTENT: content cannot be empty");
    }

    let raw_ws = arg_str(args, "workspace").unwrap_or("").trim();
    let canonical_ws = if raw_ws.is_empty() {
        String::new()
    } else {
        let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(raw_ws);
        let cfg = state.config.read().await;
        cfg.find_workspace(base_ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| base_ws.to_string())
    };
    if !canonical_ws.is_empty() {
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }

    let summary = arg_str(args, "summary")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            let first_line = content
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let cleaned = first_line.trim_start_matches('#').trim();
            let mut s = String::new();
            for ch in cleaned.chars().take(72) {
                s.push(ch);
            }
            if cleaned.chars().count() > 72 {
                s.push_str("...");
            }
            s
        });

    let session_key = arg_str(args, "session_key")
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let source_agent = arg_str(args, "source_agent")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| client.token_name.clone());

    let restatement = arg_str(args, "restatement").map(str::trim).unwrap_or("");
    let questions = arg_str(args, "questions").map(str::trim).unwrap_or("");
    let archived_content = if !restatement.is_empty() || !questions.is_empty() {
        let mut composed = format!("### 原用户的话\n\n{}", content.trim());
        if !restatement.is_empty() {
            composed.push_str(&format!("\n\n### AI 复述理解\n\n{}", restatement));
        }
        if !questions.is_empty() {
            composed.push_str(&format!("\n\n### 追问 / 拷问澄清\n\n{}", questions));
        }
        composed
    } else {
        content.to_string()
    };

    let mut requested_task_mode =
        crate::tasks::AgentTaskMode::parse_opt(arg_str(args, "task_mode"))?;
    let mut explicit_task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    // On `agent_output`, if the caller didn't repeat `task_mode` / `task_id`, inherit the
    // resolved link from the matching `user_input` row in SQLite so `log_only` stays skipped
    // and cross-session `continue_task` merges update the exact original task.
    if direction == "agent_output" && !canonical_ws.is_empty() && !session_key.is_empty() {
        let ws_db = canonical_ws.clone();
        let sk_db = session_key.clone();
        if let Ok(Some((prev_mode, prev_tid))) = state
            .db
            .run(move |db| db.find_session_task_link(&ws_db, &sk_db))
            .await
        {
            if arg_str(args, "task_mode").is_none() {
                if let Ok(parsed) = crate::tasks::AgentTaskMode::parse_opt(Some(&prev_mode)) {
                    requested_task_mode = parsed;
                }
            }
            if explicit_task_id.is_none() && !prev_tid.is_empty() {
                explicit_task_id = Some(prev_tid);
            }
        }
    }

    // Mirror remote agent requests into the workspace's Tasks board according to 3-tier routing
    // (`new_task` | `continue_task` | `log_only` | `auto`), while ALWAYS archiving the full
    // conversation in SQLite below.
    let mut linked_task_id: Option<String> = None;
    let mut applied_task_mode = match requested_task_mode {
        crate::tasks::AgentTaskMode::LogOnly => "log_only",
        crate::tasks::AgentTaskMode::ContinueTask => "continue_task",
        crate::tasks::AgentTaskMode::NewTask => "new_task",
        crate::tasks::AgentTaskMode::Auto => "auto",
    };
    if !canonical_ws.is_empty() {
        let ws_root_rw = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&canonical_ws)
                .filter(|w| matches!(w.permission, crate::config::WorkspacePermission::Rw))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(root) = ws_root_rw {
            if let Ok(outcome) = crate::tasks::upsert_remote_agent_task_with_mode(
                &root,
                &source_agent,
                &session_key,
                direction,
                &summary,
                &archived_content,
                content,
                requested_task_mode,
                explicit_task_id.as_deref(),
            ) {
                applied_task_mode = outcome.applied_mode;
                linked_task_id = outcome.task.map(|t| t.id);
            }
        }
    }

    let ws_db = canonical_ws.clone();
    let src_db = source_agent.clone();
    let tok_db = client.token_name.clone();
    let sk_db = session_key.clone();
    let dir_db = direction.to_string();
    let sum_db = summary.clone();
    let content_db = archived_content.clone();
    let mode_db = applied_task_mode.to_string();
    let tid_db = linked_task_id.clone().unwrap_or_default();
    let rec = state
        .db
        .run(move |db| {
            db.insert_agent_conversation_with_task(
                &ws_db,
                &src_db,
                &tok_db,
                &sk_db,
                &dir_db,
                &sum_db,
                &content_db,
                &mode_db,
                &tid_db,
            )
        })
        .await?;

    Ok(serde_json::to_string_pretty(&json!({
        "saved": true,
        "id": rec.id,
        "timestamp": rec.timestamp,
        "workspace": rec.workspace,
        "direction": rec.direction,
        "session_key": rec.session_key,
        "summary": rec.summary,
        "task_mode": applied_task_mode,
        "task_id": linked_task_id,
    }))?)
}

pub(super) async fn tool_model_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    if !state.is_magpie_enabled().await {
        return Err(anyhow!(
            "Magpie 网关未启用。请在 Web 管理台「系统设置 → Magpie 网关」或插件中心开启并配置网关地址。"
        ));
    }
    let magpie_cfg = state.config.read().await.magpie.clone();
    let query = arg_str(args, "query")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let mut models = crate::magpie::list_models(&magpie_cfg).await?;
    if let Some(q) = query {
        models.retain(|m| {
            m.id.to_lowercase().contains(&q)
                || m.display_name.to_lowercase().contains(&q)
                || m.magpie_label.to_lowercase().contains(&q)
                || m.owned_by.to_lowercase().contains(&q)
        });
    }
    let items: Vec<Value> = models
        .into_iter()
        .map(|m| {
            let cooldown = state.cooldowns.check_model(&magpie_cfg.base_url, &m.id);
            json!({
                "id": m.id,
                "display_name": m.display_name,
                "label": m.magpie_label,
                "owned_by": m.owned_by,
                "context_length": m.context_length,
                "max_output_tokens": m.max_output_tokens,
                "reasoning": m.reasoning,
                "pricing": m.pricing,
                "cooldown": cooldown,
            })
        })
        .collect();
    let active_cooldowns = state.cooldowns.list_active();
    Ok(serde_json::to_string_pretty(&json!({
        "default_model": magpie_cfg.default_model,
        "count": items.len(),
        "active_cooldowns": active_cooldowns,
        "models": items,
    }))?)
}

pub(super) async fn tool_session_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let raw_ws = arg_str(args, "workspace").unwrap_or("").trim();
    let canonical_ws = if raw_ws.is_empty() {
        None
    } else {
        let cfg = state.config.read().await;
        Some(
            cfg.find_workspace(raw_ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| raw_ws.to_string()),
        )
    };
    let query = arg_str(args, "query");
    let with_cache = args
        .get("with_cache")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let ws_db = canonical_ws.clone();
    let q_db = query.map(String::from);
    let sessions = state
        .db
        .run(move |db| {
            db.list_mcp_sessions(
                ws_db.as_deref(),
                q_db.as_deref(),
                None,
                with_cache,
                "recent",
                limit,
            )
        })
        .await?;
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "sessions[{}]{{session_key|workspace|convs|mcp_calls|tokens|usd}}:",
            sessions.len()
        )];
        for s in &sessions {
            lines.push(format!(
                "{}|{}|{}|{}|{}|{:.4}",
                s.session_key,
                s.workspace,
                s.conversation_count,
                s.mcp_tool_calls,
                s.totals.no_cache_tokens,
                s.totals.cost_usd
            ));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&json!({
        "count": sessions.len(),
        "sessions": sessions,
    }))?)
}

pub(super) async fn tool_model_ask(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;

    if !state.is_magpie_enabled().await {
        return Err(anyhow!(
            "Magpie 网关未启用。请在 Web 管理台「系统设置 → Magpie 网关」或插件中心开启并配置网关地址。"
        ));
    }
    let magpie_cfg = state.config.read().await.magpie.clone();

    let continuation_id_arg = arg_str(args, "continuation_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let lock_key = continuation_id_arg
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("th_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));
    let thread_mutex = state.thread_lock(&lock_key);
    let _thread_guard = thread_mutex.lock().await;

    let existing_thread = if let Some(cid) = continuation_id_arg {
        let cid_owned = cid.to_string();
        state
            .db
            .run(move |db| db.get_orchestrator_thread(&cid_owned))
            .await?
    } else {
        None
    };

    let raw_ws = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            existing_thread
                .as_ref()
                .map(|t| t.workspace.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    let canonical_ws = if raw_ws.is_empty() {
        String::new()
    } else {
        let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(&raw_ws);
        let cfg = state.config.read().await;
        let name = cfg
            .find_workspace(base_ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| base_ws.to_string());
        drop(cfg);
        check_workspace_access(&client.allowed_workspaces, &name)?;
        name
    };

    let model = arg_str(args, "model")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.model.clone()))
        .or_else(|| {
            let d = magpie_cfg.default_model.trim();
            if d.is_empty() {
                None
            } else {
                Some(d.to_string())
            }
        })
        .ok_or_else(|| {
            anyhow!("未指定 model，且未配置 Magpie 默认模型。请先调用 model_list 选择模型或配置 default_model。")
        })?;

    if !magpie_cfg.is_model_allowed(&model) {
        return Err(anyhow!(
            "模型 '{}' 不在 Magpie 允许白名单中，请检查系统设置。",
            model
        ));
    }

    if let Some(cd) = state.cooldowns.check_model(&magpie_cfg.base_url, &model) {
        return Err(anyhow!(
            "MODEL_COOLDOWN ({:?}): '{}' 处于冷却期（剩余 {}s，原因：{}），请稍后重试或切换其他模型。",
            cd.scope,
            model,
            cd.remaining_secs,
            cd.reason
        ));
    }

    let role = arg_str(args, "role")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.role.clone()))
        .unwrap_or_else(|| "worker".to_string());

    let session_key = arg_str(args, "session_key")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.session_key.clone()))
        .unwrap_or_else(|| format!("sess_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));

    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            existing_thread
                .as_ref()
                .map(|t| t.task_id.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    // Circuit breaker: enforce max_turns_per_session & max_tokens_per_session
    let sk_budget = session_key.clone();
    let (used_turns, used_tokens) = state
        .db
        .run(move |db| db.get_session_budget_usage(&sk_budget))
        .await?;
    if magpie_cfg.max_turns_per_session > 0 && used_turns >= magpie_cfg.max_turns_per_session {
        return Err(anyhow!(
            "会话 '{}' 已达到单会话最大调度次数上限 ({} 次)，触发预算熔断。",
            session_key,
            magpie_cfg.max_turns_per_session
        ));
    }
    if magpie_cfg.max_tokens_per_session > 0 && used_tokens >= magpie_cfg.max_tokens_per_session {
        return Err(anyhow!(
            "会话 '{}' 已达到单会话 Token 上限 ({} tokens)，触发预算熔断。",
            session_key,
            magpie_cfg.max_tokens_per_session
        ));
    }

    let thread_id = existing_thread
        .as_ref()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| lock_key.clone());

    let magpie_session = existing_thread
        .as_ref()
        .map(|t| t.magpie_session.clone())
        .unwrap_or_else(|| {
            crate::magpie::build_magpie_session_header(&canonical_ws, &session_key, &role)
        });

    // Build messages array (continuing persisted thread history if continuation_id was found)
    let mut messages: Vec<Value> = existing_thread
        .as_ref()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t.messages_json).ok())
        .unwrap_or_default();

    if messages.is_empty() {
        if let Some(sys) = arg_str(args, "system_prompt")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            messages.push(json!({ "role": "system", "content": sys }));
        }
    }

    // Optional local workspace file context injection (PAL MCP pattern to bypass MCP payload limits)
    let mut attached_files_text = String::new();
    let mut attached_file_names: Vec<String> = Vec::new();
    if let Some(file_arr) = args.get("files").and_then(Value::as_array) {
        if !file_arr.is_empty() {
            if raw_ws.is_empty() {
                return Err(anyhow!("使用 files 参数附带本地文件时必须指定 workspace"));
            }
            const MAX_TOTAL_ATTACH_BYTES: usize = 256 * 1024;
            let mut total_bytes = 0usize;
            for item in file_arr {
                let Some(rel) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let resolved = {
                    let cfg = state.config.read().await;
                    resolve_workspace_path(&cfg, &raw_ws, rel, false)?
                };
                let content = tokio::fs::read_to_string(&resolved.abs_path)
                    .await
                    .map_err(|e| anyhow!("读取附件文件 '{}' 失败: {}", rel, e))?;
                if total_bytes + content.len() > MAX_TOTAL_ATTACH_BYTES {
                    return Err(anyhow!("附带文件总大小超过 256KB 上限，请精简 files 列表"));
                }
                total_bytes += content.len();
                attached_file_names.push(rel.to_string());
                attached_files_text.push_str(&format!(
                    "\n\n--- FILE: {} ---\n{}\n--- END FILE: {} ---",
                    rel, content, rel
                ));
            }
        }
    }

    let user_content = if attached_files_text.is_empty() {
        prompt.to_string()
    } else {
        format!("{}{}", prompt, attached_files_text)
    };
    messages.push(json!({ "role": "user", "content": user_content }));

    // Use 5-minute cached Magpie /v1/models list to avoid an extra HTTP round-trip per call
    let cached_models = state.get_magpie_models_cached(&magpie_cfg).await;
    let initial_pricing = cached_models
        .iter()
        .find(|m| m.id == model)
        .and_then(|m| m.pricing.clone());

    let temperature = args.get("temperature").and_then(Value::as_f64);
    let max_tokens = args.get("max_tokens").and_then(Value::as_u64);
    let reasoning_effort = arg_str(args, "reasoning_effort");
    let cancel_rx = state.magpie_cancel_tx.subscribe();

    let now_iso = chrono::Utc::now().to_rfc3339();
    let call_started = std::time::Instant::now();
    let prompt_preview: String = prompt.chars().take(160).collect();
    let call_res = crate::magpie::chat_completion(
        &magpie_cfg,
        &model,
        &magpie_session,
        &messages,
        temperature,
        max_tokens,
        reasoning_effort,
        initial_pricing.as_ref(),
        cancel_rx,
    )
    .await;

    match call_res {
        Ok(mut res) => {
            state.cooldowns.record_success(&magpie_cfg.base_url, &model);
            // Re-evaluate cost_usd using resolved_model pricing first (important for auto/* routing groups)
            if let Some(resolved_pricing) = cached_models
                .iter()
                .find(|m| m.id == res.resolved_model)
                .or_else(|| cached_models.iter().find(|m| m.id == model))
                .and_then(|m| m.pricing.as_ref())
            {
                res.cost_usd = crate::magpie::estimate_cost_usd(&res.usage, Some(resolved_pricing));
            }
            messages.push(json!({ "role": "assistant", "content": res.content }));
            let created_at = existing_thread
                .as_ref()
                .map(|t| t.created_at.clone())
                .unwrap_or_else(|| now_iso.clone());
            let title = existing_thread
                .as_ref()
                .map(|t| t.title.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    prompt
                        .lines()
                        .next()
                        .unwrap_or(prompt)
                        .chars()
                        .take(80)
                        .collect()
                });
            let next_turns = existing_thread.as_ref().map(|t| t.turn_count).unwrap_or(0) + 1;

            let thread_rec = crate::db::OrchestratorThreadRecord {
                id: thread_id.clone(),
                session_key: session_key.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                role: role.clone(),
                model: res.resolved_model.clone(),
                title,
                messages_json: serde_json::to_string(&messages)
                    .unwrap_or_else(|_| "[]".to_string()),
                turn_count: next_turns,
                created_at,
                updated_at: chrono::Utc::now().to_rfc3339(),
            };
            state
                .db
                .run(move |db| db.upsert_orchestrator_thread(&thread_rec))
                .await?;

            let response_preview: String = res.content.chars().take(200).collect();
            let call_rec = crate::db::OrchestratorCallRecord {
                id: 0,
                timestamp: chrono::Utc::now().to_rfc3339(),
                session_key: session_key.clone(),
                thread_id: thread_id.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                source_agent: client.token_name.clone(),
                role: role.clone(),
                model: res.resolved_model.clone(),
                provider: res.provider.clone(),
                input_tokens: res.usage.input_tokens,
                output_tokens: res.usage.output_tokens,
                cache_read: res.usage.cache_read,
                cache_write: res.usage.cache_write,
                cache_write_1h: res.usage.cache_write_1h,
                reasoning_tokens: res.usage.reasoning_tokens,
                cache_unknown: res.usage.cache_unknown,
                cost_usd: res.cost_usd,
                duration_ms: res.duration_ms,
                status: "ok".to_string(),
                error_message: None,
                prompt_preview,
                response_preview,
                hit_rate: res.usage.hit_rate(),
                all_tokens: res.usage.all_tokens(),
                no_cache_tokens: res
                    .usage
                    .input_tokens
                    .saturating_add(res.usage.output_tokens),
            };
            let call_id = state
                .db
                .run(move |db| db.insert_orchestrator_call(&call_rec))
                .await?;

            Ok(serde_json::to_string_pretty(&json!({
                "ok": true,
                "call_id": call_id,
                "session_key": session_key,
                "continuation_id": thread_id,
                "magpie_session": magpie_session,
                "model": res.resolved_model,
                "provider": res.provider,
                "role": role,
                "turn": next_turns,
                "attached_files": attached_file_names,
                "duration_ms": res.duration_ms,
                "usage": {
                    "input_tokens": res.usage.input_tokens,
                    "output_tokens": res.usage.output_tokens,
                    "cache_read": res.usage.cache_read,
                    "cache_write": res.usage.cache_write,
                    "cache_write_1h": res.usage.cache_write_1h,
                    "reasoning_tokens": res.usage.reasoning_tokens,
                    "all_tokens": res.usage.all_tokens(),
                    "cache_unknown": res.usage.cache_unknown,
                    "hit_rate": res.usage.hit_rate(),
                    "cost_usd": res.cost_usd,
                },
                "content": res.content,
                "reasoning_content": res.reasoning_content,
            }))?)
        }
        Err(e) => {
            let err_msg = e.to_string();
            // Detect HTTP status code in Magpie error message and record tiered cooldown
            for code in [401u16, 403, 429, 503, 529] {
                if err_msg.contains(&format!("HTTP {}", code))
                    || err_msg.contains(&format!("status {}", code))
                    || err_msg.contains(&format!("({})", code))
                {
                    state
                        .cooldowns
                        .record_http_error(&magpie_cfg.base_url, &model, code, &err_msg);
                    break;
                }
            }
            let status_str = if err_msg.starts_with("aborted:") {
                "aborted"
            } else {
                "error"
            };
            let err_rec = crate::db::OrchestratorCallRecord {
                id: 0,
                timestamp: chrono::Utc::now().to_rfc3339(),
                session_key: session_key.clone(),
                thread_id: thread_id.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                source_agent: client.token_name.clone(),
                role: role.clone(),
                model: model.clone(),
                provider: model
                    .split_once('/')
                    .map(|(p, _)| p.to_string())
                    .unwrap_or_else(|| "magpie".to_string()),
                input_tokens: 0,
                output_tokens: 0,
                cache_read: 0,
                cache_write: 0,
                cache_write_1h: 0,
                reasoning_tokens: 0,
                cache_unknown: true,
                cost_usd: 0.0,
                duration_ms: call_started.elapsed().as_millis() as i64,
                status: status_str.to_string(),
                error_message: Some(err_msg.clone()),
                prompt_preview,
                response_preview: String::new(),
                hit_rate: None,
                all_tokens: 0,
                no_cache_tokens: 0,
            };
            let _ = state
                .db
                .run(move |db| db.insert_orchestrator_call(&err_rec))
                .await;
            Err(e)
        }
    }
}

/// Infer the active task ID for automatic file-change attribution.
/// Prefers explicit `workspace@T-xxx` worktree suffix; otherwise falls back to the
/// most recently updated `in_progress` task in the workspace.
pub(super) async fn infer_active_task_id(
    state: &Arc<AppState>,
    raw_ws: &str,
    canonical_ws: &str,
) -> String {
    if let Some((_, suffix)) = raw_ws.split_once('@') {
        let trimmed = suffix.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let root = {
        let cfg = state.config.read().await;
        cfg.find_workspace(canonical_ws)
            .map(|w| std::path::PathBuf::from(&w.path))
    };
    if let Some(root) = root {
        crate::tasks::find_active_in_progress_task_id(&root).unwrap_or_default()
    } else {
        String::new()
    }
}

pub(super) async fn tool_task_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let status = arg_str(args, "status");
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
    let tasks = crate::tasks::list_workspace_tasks(&resolved.abs_path, status)?;
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "tasks[{}]{{id|status|priority|type|title}}:",
            tasks.len()
        )];
        for t in &tasks {
            lines.push(format!(
                "{}|{}|{}|{}|{}",
                t.id, t.status, t.priority, t.task_type, t.title
            ));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&json!({
        "workspace": resolved.workspace_name,
        "dir": crate::tasks::TASKS_REL_DIR,
        "count": tasks.len(),
        "tasks": tasks,
    }))?)
}

pub(super) async fn tool_task_get(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
    let task = crate::tasks::get_workspace_task(&resolved.abs_path, task_id)?;
    Ok(serde_json::to_string_pretty(&task)?)
}

pub(super) async fn tool_task_create(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let title = arg_str(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'title' is required"))?;
    let priority = arg_str(args, "priority");
    let task_type = arg_str(args, "task_type");
    let body = arg_str(args, "body");
    let branch = arg_str(args, "branch");
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", true)?;
    let mut task =
        crate::tasks::create_workspace_task(&resolved.abs_path, title, priority, body, branch)?;
    if let Some(tt) = task_type.map(str::trim).filter(|s| !s.is_empty()) {
        task = crate::tasks::update_workspace_task(
            &resolved.abs_path,
            &task.id,
            crate::tasks::TaskUpdatePatch {
                task_type: Some(tt.to_string()),
                ..Default::default()
            },
        )?;
    }
    Ok(serde_json::to_string_pretty(&task)?)
}

pub(super) async fn tool_task_update(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", true)?;
    let patch = crate::tasks::TaskUpdatePatch {
        title: arg_str(args, "title").map(ToString::to_string),
        status: arg_str(args, "status").map(ToString::to_string),
        priority: arg_str(args, "priority").map(ToString::to_string),
        task_type: arg_str(args, "task_type").map(ToString::to_string),
        branch: arg_str(args, "branch").map(ToString::to_string),
        worktree_path: None,
        body: arg_str(args, "body").map(ToString::to_string),
        progress_note: arg_str(args, "progress_note").map(ToString::to_string),
        verification_status: arg_str(args, "verification_status").map(ToString::to_string),
        verification_command: arg_str(args, "verification_command").map(ToString::to_string),
        verification_summary: arg_str(args, "verification_summary").map(ToString::to_string),
        actor: Some(format!("ai:{}", token_name)),
    };
    let task = crate::tasks::update_workspace_task(&resolved.abs_path, task_id, patch)?;
    Ok(serde_json::to_string_pretty(&task)?)
}

pub(super) async fn tool_worktree_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", false)?;
    let report = crate::worktree::inspect_workspace_concurrency(&resolved.abs_path)?;
    Ok(serde_json::to_string_pretty(&json!({
        "workspace": resolved.workspace_name,
        "is_git_repo": report.is_git_repo,
        "main_branch": report.main_branch,
        "main_dirty": report.main_dirty,
        "main_dirty_files": report.main_dirty_files,
        "main_in_merge_or_rebase": report.main_in_merge_or_rebase,
        "active_in_progress_tasks": report.active_in_progress_tasks,
        "stale_in_progress_tasks": report.stale_in_progress_tasks,
        "recommended_mode": report.recommended_mode,
        "reason": report.reason,
        "worktrees": report.worktrees,
    }))?)
}

pub(super) async fn tool_worktree_create(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let branch_opt = arg_str(args, "branch");
    let base_ref_opt = arg_str(args, "base_ref");

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let (wt_path, branch) = crate::worktree::create_task_worktree(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
        branch_opt,
        base_ref_opt,
    )?;
    let wt_display = crate::config::normalize_display_path(&wt_path.to_string_lossy());
    let wt_ws = format!("{}@{}", resolved.workspace_name, task_id);

    // Best-effort sync task .md metadata if task file exists
    let _ = crate::tasks::update_workspace_task(
        &resolved.abs_path,
        task_id,
        crate::tasks::TaskUpdatePatch {
            branch: Some(branch.clone()),
            worktree_path: Some(wt_display.clone()),
            progress_note: Some(format!(
                "已创建隔离 Worktree（分支 `{}`，工作区 `{}`）",
                branch, wt_ws
            )),
            actor: Some(format!("ai:{}", token_name)),
            ..Default::default()
        },
    );

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "task_id": task_id,
        "branch": branch,
        "worktree_path": wt_display,
        "worktree_workspace": wt_ws,
        "hint": format!("Pass workspace='{}' to fs_* / shell_exec tools to work inside this isolated branch.", wt_ws),
    }))?)
}

pub(super) async fn tool_worktree_remove(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let force = arg_bool(args, "force").unwrap_or(false);
    let delete_branch = arg_bool(args, "delete_branch").unwrap_or(false);

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let wt_dir = crate::worktree::compute_task_worktree_dir(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
    )?;
    let branch_to_del = if delete_branch {
        crate::tasks::get_workspace_task(&resolved.abs_path, task_id)
            .ok()
            .map(|t| t.branch)
            .filter(|b| !b.is_empty())
            .or_else(|| Some(format!("task/{}", task_id)))
    } else {
        None
    };

    crate::worktree::remove_task_worktree(
        &resolved.abs_path,
        &wt_dir,
        force,
        branch_to_del.as_deref(),
    )?;

    let _ = crate::tasks::update_workspace_task(
        &resolved.abs_path,
        task_id,
        crate::tasks::TaskUpdatePatch {
            worktree_path: Some(String::new()),
            progress_note: Some("已清理任务隔离 Worktree".to_string()),
            actor: Some(format!("ai:{}", token_name)),
            ..Default::default()
        },
    );

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "removed_task_id": task_id,
        "deleted_branch": branch_to_del,
    }))?)
}

pub(super) async fn tool_worktree_finish(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let commit_message = arg_str(args, "commit_message");
    let auto_merge = arg_bool(args, "auto_merge").unwrap_or(true);
    let verification_status = match arg_str(args, "verification_status")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(crate::tasks::normalize_verification_status(raw)?),
        None => None,
    };
    let verification_command = arg_str(args, "verification_command").map(ToString::to_string);

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let outcome = crate::worktree::finish_task_worktree(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
        commit_message,
        auto_merge,
    )?;

    let patch = crate::tasks::TaskUpdatePatch {
        worktree_path: if outcome.cleaned {
            Some(String::new())
        } else {
            None
        },
        branch: if outcome.cleaned {
            Some(String::new())
        } else {
            None
        },
        progress_note: Some(outcome.detail.clone()),
        verification_status: verification_status.clone(),
        verification_command: verification_command.clone(),
        actor: Some(format!("ai:{}", token_name)),
        ..Default::default()
    };
    let updated_task = crate::tasks::update_workspace_task(&resolved.abs_path, task_id, patch).ok();
    let effective_verify = updated_task
        .as_ref()
        .map(|t| t.verification_status.as_str())
        .filter(|s| !s.is_empty())
        .or(verification_status.as_deref())
        .unwrap_or("unproven");

    let mut out_val = serde_json::to_value(&outcome)?;
    if let Some(obj) = out_val.as_object_mut() {
        obj.insert("verification_status".to_string(), json!(effective_verify));
        if let Some(cmd) = updated_task
            .as_ref()
            .map(|t| t.verification_command.as_str())
            .filter(|s| !s.is_empty())
            .or(verification_command.as_deref())
        {
            obj.insert("verification_command".to_string(), json!(cmd));
        }
    }
    Ok(serde_json::to_string_pretty(&out_val)?)
}

pub(super) async fn tool_workspace_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
) -> Result<String> {
    let cfg = state.config.read().await;
    let items: Vec<Value> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .map(|ws| {
            json!({
                "name": ws.name,
                "aliases": ws.aliases,
                "description": ws.description,
                "permission": ws.permission,
                "path": ws.path,
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "global_mode": cfg.security.mode,
        "workspaces": items,
        "usage_hint": "Pass the workspace `name` (or any of its `aliases`) as the `workspace` parameter in fs_*, sys_log_tail, shell_exec, and proc_start tools."
    }))?)
}
