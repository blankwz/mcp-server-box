use super::*;

/// Send a coalesced wake email for unacknowledged pending dispatches in a room
/// (used by both the 60s watchdog auto-retry and the manual "补发唤醒" button).
pub async fn send_room_nudge_email(
    state: &Arc<AppState>,
    workspace: &str,
    items: &[BotDispatchMessageRecord],
    auto_attempt: Option<u32>,
) -> Result<bool> {
    if items.is_empty() {
        return Ok(false);
    }
    let norm_ws = if workspace.trim() == "__global__" {
        String::new()
    } else {
        workspace.trim().to_string()
    };
    let ws_tag = if norm_ws.is_empty() {
        "global"
    } else {
        norm_ws.as_str()
    };
    let hb_ws_arg = if norm_ws.is_empty() {
        "__global__"
    } else {
        norm_ws.as_str()
    };
    let ws_token = sanitize_ws_wake_token(&norm_ws);
    // Include McpHomeWake_global when any pending dispatch targets a workflow bot so global Gemini triggers catch retries too
    let has_workflow_item = {
        let bids: Vec<String> = items
            .iter()
            .map(|d| d.bot_id.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect();
        if bids.is_empty() {
            false
        } else {
            state
                .db
                .run(move |db| {
                    for bid in bids {
                        if let Ok(Some(b)) = db.get_bot_blueprint(&bid) {
                            if b.bot_kind == "workflow" {
                                return Ok(true);
                            }
                        }
                    }
                    Ok(false)
                })
                .await
                .unwrap_or(false)
        }
    };
    let wake_tokens = if has_workflow_item && ws_token != "McpHomeWake_global" {
        format!("McpHomeWake_global {}", ws_token)
    } else {
        ws_token
    };
    let ids: Vec<&str> = items.iter().map(|d| d.dispatch_id.as_str()).collect();
    let tag = match auto_attempt {
        Some(n) => format!("Retry-{}", n),
        None => "Nudge".to_string(),
    };
    let subject = format!(
        "[McpHome-Bot-Wake][WS:{}][{}] {} 补发唤醒 ({} 条待接单: {})",
        ws_tag,
        tag,
        wake_tokens,
        items.len(),
        ids.join(",")
    );
    let mut lines = Vec::new();
    for d in items {
        lines.push(format!("- [{}] {}", d.dispatch_id, d.content));
    }
    let body = format!(
        "以下任务在 McpHome「{}」值班室仍处于待接单状态，请云端 AI 立即接管处理：\n\n{}\n\n执行步骤:\n1. 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\") 一次性领取全部待办（自动回写「已接单」）。\n2. 完成后调用 bot_record_run(dispatch_id=\"...\", outcome=\"ok\", stage=\"done\", summary=\"...\", memory_mode=\"append\") 回传结果。",
        ws_tag,
        lines.join("\n"),
        hb_ws_arg
    );
    let sent = crate::ops_toolbox::send_bot_wake_email(state, &subject, &body).await?;
    if sent {
        let first = &items[0];
        let did_db = first.dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = first.bot_id.clone();
        let bname_db = first.bot_name.clone();
        let note = match auto_attempt {
            Some(n) => format!(
                "超过 5 分钟未接单，本地哨兵已自动补发第 {} 次唤醒邮件（合并 {} 条：{}）",
                n,
                items.len(),
                ids.join("、")
            ),
            None => format!(
                "已手动补发唤醒邮件（合并 {} 条待接单：{}）",
                items.len(),
                ids.join("、")
            ),
        };
        let _ = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db,
                    &ws_db,
                    &bid_db,
                    &bname_db,
                    "mail_sent",
                    "system",
                    &note,
                    "mail_sent",
                )
            })
            .await;
    }
    Ok(sent)
}

pub async fn nudge_room_dispatches(
    state: &Arc<AppState>,
    workspace: &str,
) -> Result<serde_json::Value> {
    let ws_query = if workspace.trim().is_empty() {
        "__global__".to_string()
    } else {
        workspace.trim().to_string()
    };
    let items: Vec<BotDispatchMessageRecord> = state
        .db
        .run(move |db| db.list_pending_bot_dispatches(Some(&ws_query), 20))
        .await?
        .into_iter()
        .filter(|d| d.status == "pending" || d.status == "mail_sent")
        .collect();
    if items.is_empty() {
        return Ok(serde_json::json!({
            "sent": false,
            "count": 0,
            "detail": "当前聊天室没有待接单任务，无需补发唤醒",
        }));
    }
    let sent = send_room_nudge_email(state, workspace, &items, None).await?;
    Ok(serde_json::json!({
        "sent": sent,
        "count": items.len(),
        "detail": if sent {
            format!("已补发唤醒邮件（合并 {} 条待接单任务）", items.len())
        } else {
            "SMTP 未启用或未配置收件人".to_string()
        },
    }))
}

/// Sync a Bot dispatch stage transition (`received`, `working`, `done`, `failed`) back into its
/// linked project Markdown task file (if any) so detailed progress lives inside the unified Tasks board.
pub async fn sync_dispatch_stage_to_task(
    state: &Arc<AppState>,
    dispatch_id: &str,
    stage: &str,
    actor: &str,
    note: &str,
) {
    let did = dispatch_id.trim().to_ascii_uppercase();
    if did.is_empty() {
        return;
    }
    let root = state
        .db
        .run(move |db| db.get_bot_dispatch_root(&did))
        .await
        .ok()
        .flatten();
    let Some(root) = root else {
        return;
    };
    let ws_name = root.workspace.trim().to_string();
    let task_id = root.task_id.trim().to_string();
    if ws_name.is_empty() {
        return;
    }
    if !task_id.is_empty() {
        let ws_root = {
            let cfg = state.config.read().await;
            cfg.workspaces
                .iter()
                .find(|w| w.name == ws_name || w.aliases.iter().any(|a| a == &ws_name))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(ws_root) = ws_root {
            let next_status = match stage.trim().to_ascii_lowercase().as_str() {
                "received" | "working" => Some("in_progress".to_string()),
                "done" => Some("in_review".to_string()),
                "failed" => Some("blocked".to_string()),
                _ => None,
            };
            let clean_note = format!("[Bot {} · {}] {}", root.dispatch_id, stage, note.trim());
            let patch = crate::tasks::TaskUpdatePatch {
                status: next_status,
                progress_note: Some(clean_note),
                actor: Some(if actor.trim().is_empty() {
                    "Bot".to_string()
                } else {
                    actor.trim().to_string()
                }),
                ..Default::default()
            };
            let _ = tokio::task::spawn_blocking(move || {
                crate::tasks::update_workspace_task(&ws_root, &task_id, patch)
            })
            .await;
        }
    }

    // Always auto-promote next queued dispatch for this workspace when the running task finishes,
    // even if the finished dispatch had no linked Markdown task_id.
    let stage_lc = stage.trim().to_ascii_lowercase();
    if stage_lc == "done" || stage_lc == "failed" {
        let ws_q = ws_name.clone();
        if let Ok(Some(next_d)) = state
            .db
            .run(move |db| {
                if db.find_running_workspace_dispatch(&ws_q)?.is_some() {
                    return Ok(None);
                }
                db.promote_next_queued_workspace_dispatch(&ws_q)
            })
            .await
        {
            let ws_token = sanitize_ws_wake_token(&next_d.workspace);
            let subject = format!(
                "[McpHome-Bot-Wake][WS:{}][{}] McpHomeWake_global {} 排队任务自动接力 ({})",
                next_d.workspace, next_d.dispatch_id, ws_token, next_d.bot_name
            );
            let body = format!(
                "项目「{}」前序任务已完成，排队任务 {} 已自动转为待执行：\n\n工作区: {}\n目标 Bot: {} ({})\n任务内容:\n{}\n\n请调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"__global__\") 或指定 workspace=\"{}\" 接管执行。",
                next_d.workspace,
                next_d.dispatch_id,
                next_d.workspace,
                next_d.bot_name,
                next_d.bot_id,
                next_d.content,
                next_d.workspace
            );
            let wake_sent = crate::ops_toolbox::send_bot_wake_email(state, &subject, &body)
                .await
                .unwrap_or(false);
            let did_n = next_d.dispatch_id.clone();
            let ws_n = next_d.workspace.clone();
            let bid_n = next_d.bot_id.clone();
            let bname_n = next_d.bot_name.clone();
            let (stage_n, status_n, note_n) = if wake_sent {
                (
                    "mail_sent",
                    "mail_sent",
                    format!("前序任务已结束，已自动将排队任务 {} 唤醒接力执行", did_n),
                )
            } else {
                (
                    "system",
                    "pending",
                    format!(
                        "前序任务已结束，排队任务 {} 已转为待执行（未发送唤醒邮件，等待定时巡检领取）",
                        did_n
                    ),
                )
            };
            let _ = state
                .db
                .run(move |db| {
                    db.append_bot_dispatch_message(
                        &did_n, &ws_n, &bid_n, &bname_n, stage_n, "system", &note_n, status_n,
                    )
                })
                .await;
        }
    }

    // Zoes-style Delegation Auto-Aggregation: if this settled dispatch is a delegated child,
    // automatically report its outcome back onto the parent dispatch timeline.
    if stage == "done" || stage == "failed" {
        notify_parent_on_child_settle(state, dispatch_id, stage, note).await;
    }
}

pub const MAX_DELEGATION_DEPTH: usize = 3;
pub const MAX_DELEGATED_CHILDREN: usize = 6;

/// Delegate a sub-task from an existing parent dispatch (`D-xxx`) to another Bot or workspace,
/// enforcing Zoes-style depth (<= 3) and fan-out (<= 6) guardrails.
pub async fn delegate_bot_subtask(
    state: &Arc<AppState>,
    parent_dispatch_id: &str,
    workspace: &str,
    bot_id: &str,
    content: &str,
    send_wake_email: bool,
) -> Result<serde_json::Value> {
    let pid = parent_dispatch_id.trim().to_ascii_uppercase();
    if pid.is_empty() {
        bail!("parent_dispatch_id 不能为空");
    }
    let pid_chk = pid.clone();
    let (parent_root, depth, existing_children) = state
        .db
        .run(move |db| {
            let root = db.get_bot_dispatch_root(&pid_chk)?;
            let depth = db.dispatch_delegation_depth(&pid_chk)?;
            let children = db.list_child_bot_dispatches(&pid_chk)?;
            Ok((root, depth, children))
        })
        .await?;
    let Some(parent_root) = parent_root else {
        bail!("主任务 {} 不存在", pid);
    };
    if depth >= MAX_DELEGATION_DEPTH {
        bail!(
            "委派深度已达上限（最大 {} 层），禁止继续嵌套委派以防死循环",
            MAX_DELEGATION_DEPTH
        );
    }
    if existing_children.len() >= MAX_DELEGATED_CHILDREN {
        bail!(
            "主任务 {} 的委派子任务数已达上限（最多 {} 个）",
            pid,
            MAX_DELEGATED_CHILDREN
        );
    }
    let target_ws = if workspace.trim().is_empty() {
        parent_root.workspace.clone()
    } else {
        workspace.trim().to_string()
    };
    if !bot_id.trim().is_empty() {
        let bid_chk = bot_id.trim().to_ascii_uppercase();
        if let Some(tb) = state
            .db
            .run(move |db| db.get_bot_blueprint(&bid_chk))
            .await?
        {
            if tb.status != "active" {
                bail!(
                    "目标 Bot '{}' ({}) 当前状态为 {}，请先启用后再委派",
                    tb.name,
                    tb.id,
                    tb.status
                );
            }
        }
    }
    let mut res =
        dispatch_bot_task(state, &target_ws, bot_id, content, send_wake_email, None).await?;
    let child_did = res
        .get("dispatch_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !child_did.is_empty() {
        let child_did_db = child_did.clone();
        let pid_db = pid.clone();
        let _ = state
            .db
            .run(move |db| db.set_bot_dispatch_parent_id(&child_did_db, &pid_db))
            .await;

        let child_bot_name = res
            .get("message")
            .and_then(|m| m.get("bot_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Bot")
            .to_string();
        let p_ws = parent_root.workspace.clone();
        let p_bid = parent_root.bot_id.clone();
        let p_bname = parent_root.bot_name.clone();
        let p_status = parent_root.status.clone();
        let pid_log = pid.clone();
        let ws_label = if target_ws.is_empty() || target_ws == "__global__" {
            "全局主机"
        } else {
            &target_ws
        };
        let note = format!(
            "已委派子任务 {} → {}（项目：{}）：{}",
            child_did,
            child_bot_name,
            ws_label,
            truncate_utf8(content.trim(), 120)
        );
        let _ = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &pid_log, &p_ws, &p_bid, &p_bname, "system", "system", &note, &p_status,
                )
            })
            .await;
    }
    if let Some(obj) = res.as_object_mut() {
        obj.insert("parent_dispatch_id".to_string(), serde_json::json!(pid));
        obj.insert("delegation_depth".to_string(), serde_json::json!(depth + 1));
    }
    Ok(res)
}

/// Automatically report a settled child dispatch (`done` / `failed`) back to its parent dispatch,
/// and append a consolidated aggregation summary once all delegated children have settled.
pub async fn notify_parent_on_child_settle(
    state: &Arc<AppState>,
    child_dispatch_id: &str,
    child_stage: &str,
    child_summary: &str,
) {
    let cid = child_dispatch_id.trim().to_ascii_uppercase();
    if cid.is_empty() {
        return;
    }
    let cid_q = cid.clone();
    let Some(child_root) = state
        .db
        .run(move |db| db.get_bot_dispatch_root(&cid_q))
        .await
        .ok()
        .flatten()
    else {
        return;
    };
    let pid = child_root.parent_dispatch_id.trim().to_ascii_uppercase();
    if pid.is_empty() {
        return;
    }
    let pid_q = pid.clone();
    let Ok((Some(parent_root), siblings)) = state
        .db
        .run(move |db| {
            let p = db.get_bot_dispatch_root(&pid_q)?;
            let children = db.list_child_bot_dispatches(&pid_q)?;
            Ok((p, children))
        })
        .await
    else {
        return;
    };
    let total = siblings.len();
    let settled = siblings
        .iter()
        .filter(|s| matches!(s.status.as_str(), "done" | "failed" | "cancelled"))
        .count();
    let failed_cnt = siblings.iter().filter(|s| s.status == "failed").count();
    let cancelled_cnt = siblings.iter().filter(|s| s.status == "cancelled").count();
    let succeeded_cnt = siblings.iter().filter(|s| s.status == "done").count();
    let status_zh = match child_stage {
        "failed" => "失败",
        "cancelled" => "已取消",
        _ => "已完成",
    };
    let mut note = format!(
        "子任务 {}（{}）{}（进度 {}/{}）：{}",
        cid,
        child_root.bot_name,
        status_zh,
        settled,
        total,
        truncate_utf8(child_summary.trim(), 220)
    );
    if total > 0 && settled == total {
        if cancelled_cnt > 0 {
            note.push_str(&format!(
                "\n\n[全部委派子任务已结束] 共 {} 项，成功 {} 项，失败 {} 项，取消 {} 项。",
                total, succeeded_cnt, failed_cnt, cancelled_cnt
            ));
        } else {
            note.push_str(&format!(
                "\n\n[全部委派子任务已结束] 共 {} 项，成功 {} 项，失败 {} 项。",
                total, succeeded_cnt, failed_cnt
            ));
        }
    }
    let p_ws = parent_root.workspace.clone();
    let p_bid = parent_root.bot_id.clone();
    let p_bname = parent_root.bot_name.clone();
    let p_status = parent_root.status.clone();
    let _ = state
        .db
        .run(move |db| {
            db.append_bot_dispatch_message(
                &pid, &p_ws, &p_bid, &p_bname, "system", "system", &note, &p_status,
            )
        })
        .await;
}

/// Dispatch a human task directly from the Project Bot Chatroom, persist the `user_task` bubble,
/// automatically create or link a project Markdown task card so full details stay unified in Tasks,
/// immediately fire a `[McpHome-Bot-Wake][WS:<ws>][<D-xxx>]` email to wake Gemini in seconds,
/// and append a `mail_sent` receipt bubble.
pub async fn dispatch_bot_task(
    state: &Arc<AppState>,
    workspace: &str,
    bot_id: &str,
    content: &str,
    send_wake_email: bool,
    existing_task_id: Option<&str>,
) -> Result<serde_json::Value> {
    let trimmed_content = content.trim();
    if trimmed_content.is_empty() {
        bail!("任务内容不能为空");
    }
    if trimmed_content.chars().count() > 4000 {
        bail!("任务内容过长（最多 4000 字），请精简或写入项目文件后引用路径");
    }
    let norm_ws = if workspace.trim() == "__global__" {
        String::new()
    } else {
        workspace.trim().to_string()
    };
    let mut bid_upper = bot_id.trim().to_ascii_uppercase();
    let target_bot: Option<BotBlueprintRecord> = if !bid_upper.is_empty() {
        let bid_q = bid_upper.clone();
        state.db.run(move |db| db.get_bot_blueprint(&bid_q)).await?
    } else {
        let ws_lookup = if norm_ws.is_empty() {
            "__global__".to_string()
        } else {
            norm_ws.clone()
        };
        state
            .db
            .run(move |db| db.list_bot_blueprints(Some("active"), Some(&ws_lookup), 1))
            .await?
            .into_iter()
            .next()
    };
    let bot_name = if let Some(ref b) = target_bot {
        bid_upper = b.id.clone();
        b.name.clone()
    } else if !bid_upper.is_empty() {
        bid_upper.clone()
    } else {
        "项目值班 Bot".to_string()
    };
    let workflow_prompt_hint = target_bot
        .as_ref()
        .filter(|b| b.bot_kind == "workflow" && !b.prompt.trim().is_empty())
        .map(|b| b.prompt.trim().to_string());

    let ws_db = norm_ws.clone();
    let bid_db = bid_upper.clone();
    let bname_db = bot_name.clone();
    let content_db = trimmed_content.to_string();
    // Per-workspace concurrency guard: queue new dispatch if another task is already running on the same project
    let running_conflict: Option<BotDispatchMessageRecord> = if !norm_ws.is_empty() {
        let ws_chk = norm_ws.clone();
        state
            .db
            .run(move |db| db.find_running_workspace_dispatch(&ws_chk))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let initial_status = if running_conflict.is_some() {
        "queued"
    } else {
        "pending"
    };
    let (dispatch_id, mut task_msg) = state
        .db
        .run(move |db| {
            let did = db.next_bot_dispatch_id()?;
            let msg = db.append_bot_dispatch_message(
                &did,
                &ws_db,
                &bid_db,
                &bname_db,
                "user_task",
                "user",
                &content_db,
                initial_status,
            )?;
            Ok((did, msg))
        })
        .await?;

    // Auto-create or link a unified project Markdown task card when dispatching to a concrete workspace
    let mut linked_task_id = existing_task_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_default();
    if !norm_ws.is_empty() {
        let ws_root = {
            let cfg = state.config.read().await;
            cfg.workspaces
                .iter()
                .find(|w| w.name == norm_ws || w.aliases.iter().any(|a| a == &norm_ws))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(ws_root) = ws_root {
            if !linked_task_id.is_empty() {
                let tid_c = linked_task_id.clone();
                let note = format!(
                    "已通过 Bot 工厂派单 [{}] 给 {} ({})",
                    dispatch_id,
                    bot_name,
                    if bid_upper.is_empty() {
                        "自动指派"
                    } else {
                        &bid_upper
                    }
                );
                let updated_ok = tokio::task::spawn_blocking(move || {
                    crate::tasks::update_workspace_task(
                        &ws_root,
                        &tid_c,
                        crate::tasks::TaskUpdatePatch {
                            status: Some("in_progress".to_string()),
                            progress_note: Some(note),
                            actor: Some("Bot 工厂".to_string()),
                            ..Default::default()
                        },
                    )
                })
                .await
                .map(|r| r.is_ok())
                .unwrap_or(false);
                if !updated_ok {
                    linked_task_id.clear();
                }
            } else {
                let first_line = trimmed_content
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(trimmed_content)
                    .trim();
                let short_line: String = first_line.chars().take(52).collect();
                let title = if workflow_prompt_hint.is_some() {
                    format!("[{}] {}", bot_name, short_line)
                } else {
                    short_line
                };
                let mut md_body = format!(
                    "## Bot 派单详情\n\n- 派单号: `{}`\n- 目标 Bot: `{}` ({})\n\n### 用户指令\n\n{}\n",
                    dispatch_id,
                    bot_name,
                    if bid_upper.is_empty() { "自动指派" } else { &bid_upper },
                    trimmed_content
                );
                if let Some(ref wf) = workflow_prompt_hint {
                    md_body.push_str(&format!("\n### 绑定流程提示词\n\n{}\n", wf));
                }
                if let Ok(Ok(created)) = tokio::task::spawn_blocking(move || {
                    crate::tasks::create_workspace_task(
                        &ws_root,
                        &title,
                        Some("medium"),
                        Some(&md_body),
                        None,
                    )
                })
                .await
                {
                    linked_task_id = created.id;
                }
            }
            if !linked_task_id.is_empty() {
                let did_link = dispatch_id.clone();
                let tid_link = linked_task_id.clone();
                let _ = state
                    .db
                    .run(move |db| db.set_bot_dispatch_task_id(&did_link, &tid_link))
                    .await;
                task_msg.task_id = linked_task_id.clone();
            }
        }
    }

    let mut messages = vec![task_msg];
    let ws_tag = if norm_ws.is_empty() {
        "global"
    } else {
        norm_ws.as_str()
    };
    let mut mail_sent = false;
    let mut coalesced = false;
    let mut mail_detail = "已写入项目任务队列，等待定时拉取".to_string();
    let is_queued = running_conflict.is_some();

    let recent_wake_did: Option<String> = if !is_queued && send_wake_email {
        let ws_chk = norm_ws.clone();
        let is_wf_channel = workflow_prompt_hint.is_some();
        state
            .db
            .run(move |db| db.find_recent_inflight_wake_mail(&ws_chk, 25, is_wf_channel))
            .await
            .ok()
            .flatten()
    } else {
        None
    };

    if let Some(ref conflict) = running_conflict {
        mail_detail = format!(
            "项目「{}」当前有任务 {} 正在执行，本单已自动排队防文件冲突，前序完成后自动唤醒接力",
            ws_tag, conflict.dispatch_id
        );
        let did_db = dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = bid_upper.clone();
        let bname_db = bot_name.clone();
        let note_db = mail_detail.clone();
        if let Ok(m) = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db, "queued",
                )
            })
            .await
        {
            messages.push(m);
        }
    } else if let Some(ref inflight_did) = recent_wake_did {
        coalesced = true;
        mail_detail = format!(
            "25 秒内已有唤醒邮件在途（{}），本单已自动合并入队防触发器限流，Gemini 醒来后将一并领取",
            inflight_did
        );
        let did_db = dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = bid_upper.clone();
        let bname_db = bot_name.clone();
        let note_db = mail_detail.clone();
        if let Ok(m) = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db, "pending",
                )
            })
            .await
        {
            messages.push(m);
        }
    } else if send_wake_email {
        let ws_token = sanitize_ws_wake_token(&norm_ws);
        // Workflow bots also include McpHomeWake_global so a single global Gemini trigger handles any project
        let wake_tokens = if workflow_prompt_hint.is_some() && ws_token != "McpHomeWake_global" {
            format!("McpHomeWake_global {}", ws_token)
        } else {
            ws_token
        };
        let subject = format!(
            "[McpHome-Bot-Wake][WS:{}][{}] {} 新任务下发 ({})",
            ws_tag, dispatch_id, wake_tokens, bot_name
        );
        let hb_ws_arg = if norm_ws.is_empty() {
            "__global__"
        } else {
            norm_ws.as_str()
        };
        let record_bot_hint = if bid_upper.is_empty() {
            "<你的BotID>".to_string()
        } else {
            bid_upper.clone()
        };
        let task_line = if linked_task_id.is_empty() {
            String::new()
        } else {
            format!("关联任务卡: {}\n", linked_task_id)
        };
        let workflow_section = match workflow_prompt_hint {
            Some(ref wf) => format!("\n绑定流程提示词（请严格按以下流程执行）:\n{}\n", wf),
            None => String::new(),
        };
        let body = format!(
            "你在 McpHome 项目聊天室下发了新任务，请云端 AI 立即接管执行：\n\n任务单号: {}\n{}工作区: {}\n目标 Bot: {} ({})\n任务内容:\n{}{}\n\n执行步骤:\n1. 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\"{}) 领取任务（将自动向聊天室回写「已接单」状态）。\n2. 执行完毕后调用 bot_record_run(bot_id=\"{}\", outcome=\"ok\", dispatch_id=\"{}\", stage=\"done\", summary=\"...\", memory_mode=\"append\") 回传结果（结果将自动同步回关联任务卡）。",
            dispatch_id,
            task_line,
            ws_tag,
            bot_name,
            if bid_upper.is_empty() { "自动匹配" } else { &bid_upper },
            trimmed_content,
            workflow_section,
            hb_ws_arg,
            if bid_upper.is_empty() {
                String::new()
            } else {
                format!(", bot_id=\"{}\"", bid_upper)
            },
            record_bot_hint,
            dispatch_id
        );
        match crate::ops_toolbox::send_bot_wake_email(state, &subject, &body).await {
            Ok(true) => {
                mail_sent = true;
                mail_detail = format!(
                    "已发送秒级唤醒邮件 [WS:{}][{}]，等待 Gemini 接单",
                    ws_tag, dispatch_id
                );
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db,
                            &ws_db,
                            &bid_db,
                            &bname_db,
                            "mail_sent",
                            "system",
                            &note_db,
                            "mail_sent",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
            Ok(false) => {
                mail_detail = "SMTP 未启用，任务已入队等待 4 小时定时拉取".to_string();
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db,
                            "pending",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
            Err(e) => {
                mail_detail = format!("唤醒邮件发送失败（任务已入队）：{}", e);
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db,
                            "pending",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
        }
    }

    Ok(serde_json::json!({
        "ok": true,
        "dispatch_id": dispatch_id,
        "task_id": linked_task_id,
        "queued": is_queued,
        "coalesced": coalesced,
        "workspace": norm_ws,
        "mail_sent": mail_sent,
        "mail_detail": mail_detail,
        "messages": messages,
    }))
}

/// Send a test `[McpHome-Bot-Wake][TEST]` email using configured Ops Toolbox SMTP settings.
pub async fn send_test_wake_email(state: &Arc<AppState>) -> Result<serde_json::Value> {
    let now = Utc::now();
    let subject = "[McpHome-Bot-Wake][TEST] McpHomeWake_global 唤醒链路自检";
    let body = format!(
        "这是一封来自 mcp-server-box Bot Factory 的测试唤醒邮件（{}）。\n若你的 Gemini 邮件触发器监听了 subject:\"McpHomeWake_global\" 或 subject:\"McpHome-Bot-Wake\"，收到此邮件后将在数秒内自动唤醒并连回 McpHome。",
        now.to_rfc3339()
    );
    let sent = crate::ops_toolbox::send_bot_wake_email(state, subject, &body).await?;
    Ok(serde_json::json!({
        "sent": sent,
        "subject": subject,
        "detail": if sent {
            "已发送测试唤醒邮件，请留意 Gemini 邮件触发器在数秒内自动响应"
        } else {
            "SMTP 未启用或未配置默认收件人（请先在「运维工具箱 → 邮件通知设置」中开启并填写 SMTP）"
        }
    }))
}
