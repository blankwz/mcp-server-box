use super::*;

fn collect_sre_preflight(bot: &BotBlueprintRecord) -> BotPreflightSnapshot {
    use sysinfo::{Disks, System};
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    let used_mb = sys.used_memory() / (1024 * 1024);
    let mem_pct = if total_mb > 0 {
        (used_mb as f64 / total_mb as f64) * 100.0
    } else {
        0.0
    };
    let disks = Disks::new_with_refreshed_list();
    let mut low_disks: Vec<serde_json::Value> = Vec::new();
    for d in disks.list() {
        let total = d.total_space();
        if total == 0 {
            continue;
        }
        let avail = d.available_space();
        let free_pct = (avail as f64 / total as f64) * 100.0;
        if free_pct < 15.0 {
            low_disks.push(serde_json::json!({
                "mount": d.mount_point().to_string_lossy(),
                "avail_gb": format!("{:.2}", avail as f64 / 1_073_741_824.0),
                "total_gb": format!("{:.2}", total as f64 / 1_073_741_824.0),
                "free_pct": format!("{:.1}", free_pct),
            }));
        }
    }
    let triggered = !low_disks.is_empty() || mem_pct >= 92.0;
    let summary = if triggered {
        format!(
            "主机预检异常：内存 {:.1}% ({}/{} MB)，低空间磁盘 {} 个",
            mem_pct,
            used_mb,
            total_mb,
            low_disks.len()
        )
    } else {
        format!(
            "主机预检正常：内存 {:.1}% ({}/{} MB)，所有磁盘剩余 >= 15%",
            mem_pct, used_mb, total_mb
        )
    };
    BotPreflightSnapshot {
        bot_id: bot.id.clone(),
        role: bot.role.clone(),
        workspace: bot.workspace.clone(),
        triggered,
        summary,
        metrics: serde_json::json!({
            "memory_used_mb": used_mb,
            "memory_total_mb": total_mb,
            "memory_pct": format!("{:.1}", mem_pct),
            "low_disks": low_disks,
        }),
    }
}

fn collect_tasks_preflight(
    state: &Arc<AppState>,
    bot: &BotBlueprintRecord,
    now: DateTime<Utc>,
) -> Option<BotPreflightSnapshot> {
    let cfg = state.config.try_read().ok()?;
    let target_ws: Vec<(&str, &std::path::Path)> = if !bot.workspace.trim().is_empty() {
        cfg.find_workspace(bot.workspace.trim())
            .map(|w| vec![(w.name.as_str(), std::path::Path::new(w.path.as_str()))])
            .unwrap_or_default()
    } else {
        cfg.workspaces
            .iter()
            .take(10)
            .map(|w| (w.name.as_str(), std::path::Path::new(w.path.as_str())))
            .collect()
    };
    if target_ws.is_empty() {
        return None;
    }
    let stale_cutoff = now - Duration::hours(48);
    let mut in_review_ids: Vec<String> = Vec::new();
    let mut stale_in_progress_ids: Vec<String> = Vec::new();
    let mut high_todo_ids: Vec<String> = Vec::new();

    for (ws_name, root) in target_ws {
        let tasks_dir = root.join(".mcp-server-box").join("tasks");
        let Ok(rd) = std::fs::read_dir(&tasks_dir) else {
            continue;
        };
        for entry in rd.flatten().take(200) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut status = String::new();
            let mut priority = String::new();
            for line in text.lines().take(20) {
                let l = line.trim();
                if let Some(v) = l.strip_prefix("status:") {
                    status = v.trim().trim_matches('"').to_ascii_lowercase();
                } else if let Some(v) = l.strip_prefix("priority:") {
                    priority = v.trim().trim_matches('"').to_ascii_lowercase();
                }
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("task");
            let tag = format!("{}:{}", ws_name, stem);
            if status == "in_review" {
                in_review_ids.push(tag);
            } else if status == "in_progress" {
                let is_stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .map(|mt| DateTime::<Utc>::from(mt) < stale_cutoff)
                    .unwrap_or(false);
                if is_stale {
                    stale_in_progress_ids.push(tag);
                }
            } else if status == "todo" && (priority == "high" || priority == "urgent") {
                high_todo_ids.push(tag);
            }
        }
    }

    let triggered = if bot.role == "nightly_coder" {
        !high_todo_ids.is_empty()
    } else {
        !in_review_ids.is_empty() || !stale_in_progress_ids.is_empty()
    };
    let summary = format!(
        "任务预检：待验收 {} 项，超48h停滞 {} 项，高优待办 {} 项",
        in_review_ids.len(),
        stale_in_progress_ids.len(),
        high_todo_ids.len()
    );
    Some(BotPreflightSnapshot {
        bot_id: bot.id.clone(),
        role: bot.role.clone(),
        workspace: bot.workspace.clone(),
        triggered,
        summary,
        metrics: serde_json::json!({
            "in_review_count": in_review_ids.len(),
            "in_review_sample": in_review_ids.into_iter().take(10).collect::<Vec<_>>(),
            "stale_in_progress_count": stale_in_progress_ids.len(),
            "stale_in_progress_sample": stale_in_progress_ids.into_iter().take(10).collect::<Vec<_>>(),
            "high_todo_count": high_todo_ids.len(),
            "high_todo_sample": high_todo_ids.into_iter().take(10).collect::<Vec<_>>(),
        }),
    })
}

pub(super) fn collect_local_preflight(
    state: &Arc<AppState>,
    bot: &BotBlueprintRecord,
    now: DateTime<Utc>,
) -> Option<BotPreflightSnapshot> {
    match bot.role.as_str() {
        "sre_watchdog" => Some(collect_sre_preflight(bot)),
        "pm_guardian" | "nightly_coder" | "ci_responder" => {
            collect_tasks_preflight(state, bot, now)
        }
        "chief_of_staff" => {
            let sre = collect_sre_preflight(bot);
            let tasks = collect_tasks_preflight(state, bot, now);
            let triggered = sre.triggered || tasks.as_ref().map(|t| t.triggered).unwrap_or(false);
            let summary = match &tasks {
                Some(t) => format!("{}；{}", t.summary, sre.summary),
                None => sre.summary.clone(),
            };
            Some(BotPreflightSnapshot {
                bot_id: bot.id.clone(),
                role: bot.role.clone(),
                workspace: bot.workspace.clone(),
                triggered,
                summary,
                metrics: serde_json::json!({
                    "sre": sre.metrics,
                    "tasks": tasks.map(|t| t.metrics).unwrap_or(serde_json::Value::Null),
                }),
            })
        }
        _ => None,
    }
}

/// 60-second zero-token local preflight watchdog for `builtin:bot-factory`.
/// Runs local Rust sensors (disk/memory/tasks) with zero LLM cost; when a due bot triggers
/// and exceeds its wake cooldown, optionally stages a hybrid local Magpie triage summary
/// and fires a `[McpHome-Bot-Wake]` SMTP email to wake Gemini's email-based schedule in seconds.
pub fn spawn_bot_watchdog(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut last_wake: std::collections::HashMap<String, DateTime<Utc>> =
            std::collections::HashMap::new();
        // Per-workspace auto-retry tracker for unacknowledged dispatches: (retry_count, last_retry_at)
        let mut dispatch_retry: std::collections::HashMap<String, (u32, DateTime<Utc>)> =
            std::collections::HashMap::new();
        // Skip immediate tick right at boot
        interval.tick().await;
        loop {
            interval.tick().await;
            if !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
                .await
            {
                continue;
            }
            let st_scan = Arc::clone(&state);
            let triggered_items: Vec<(BotBlueprintRecord, BotPreflightSnapshot)> =
                match tokio::task::spawn_blocking(move || {
                    let now = Utc::now();
                    let bots = st_scan
                        .db
                        .list_bot_blueprints(Some("active"), None, 100)
                        .unwrap_or_default();
                    let mut hits = Vec::new();
                    for bot in bots {
                        if !is_bot_due(&bot, now) {
                            continue;
                        }
                        if let Some(snap) = collect_local_preflight(&st_scan, &bot, now) {
                            if snap.triggered {
                                hits.push((bot, snap));
                            }
                        }
                    }
                    hits
                })
                .await
                {
                    Ok(v) => v,
                    Err(_) => continue,
                };

            let now = Utc::now();
            // Prune stale watchdog entries older than 7 days to keep memory bounded
            last_wake.retain(|_, ts| now - *ts < Duration::days(7));
            for (bot, snap) in triggered_items {
                let wake_cd_mins = bot.cooldown_mins.max(15);
                if let Some(prev) = last_wake.get(&bot.id) {
                    if now - *prev < Duration::minutes(wake_cd_mins) {
                        continue;
                    }
                }

                // Hybrid L1 triage: if Magpie is enabled and pending_publish is empty, stage compact preflight summary
                if bot.pending_publish.trim().is_empty() && state.is_magpie_enabled().await {
                    let staged = format!(
                        "[本地哨兵预检 {}] {} | {}",
                        now.format("%H:%M UTC"),
                        bot.name,
                        snap.summary
                    );
                    let bid = bot.id.clone();
                    let _ = state
                        .db
                        .run(move |db| {
                            db.update_bot_blueprint_patrol_state(&bid, None, None, Some(&staged))
                        })
                        .await;
                }

                let ws_tag = if bot.workspace.trim().is_empty() {
                    "global"
                } else {
                    bot.workspace.trim()
                };
                let hb_ws = if bot.workspace.trim().is_empty() {
                    "__global__"
                } else {
                    bot.workspace.trim()
                };
                let ws_token = sanitize_ws_wake_token(&bot.workspace);
                let subject = format!(
                    "[McpHome-Bot-Wake][WS:{}][{}] {} {}",
                    ws_tag, bot.id, ws_token, bot.name
                );
                let body = format!(
                    "McpHome 本地零 Token 哨兵检测到异常触发，请云端 AI 立即连回 McpHome 接管研判：\n\nBot ID: {}\n名称: {}\n角色: {}\n工作区: {}\n预检摘要: {}\n指标快照: {}\n\n建议动作: 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\", bot_id=\"{}\") 读取完整上下文并汇报。",
                    bot.id,
                    bot.name,
                    bot.role,
                    ws_tag,
                    snap.summary,
                    snap.metrics,
                    hb_ws,
                    bot.id
                );
                match crate::ops_toolbox::send_bot_wake_email(&state, &subject, &body).await {
                    Ok(true) => {
                        last_wake.insert(bot.id.clone(), now);
                        tracing::info!(bot_id = %bot.id, workspace = %ws_tag, "Sent [McpHome-Bot-Wake] email for triggered bot");
                        let ws_db = bot.workspace.clone();
                        let bid_db = bot.id.clone();
                        let bname_db = bot.name.clone();
                        let msg_db = format!(
                            "本地哨兵触发异常并已发送秒级唤醒邮件 ({})：{}",
                            subject, snap.summary
                        );
                        let _ = state
                            .db
                            .run(move |db| {
                                let did = db.next_bot_dispatch_id()?;
                                db.append_bot_dispatch_message(
                                    &did,
                                    &ws_db,
                                    &bid_db,
                                    &bname_db,
                                    "mail_sent",
                                    "system",
                                    &msg_db,
                                    "mail_sent",
                                )
                            })
                            .await;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!(bot_id = %bot.id, error = %e, "Failed to send [McpHome-Bot-Wake] email");
                    }
                }
            }

            // Self-heal orphaned `queued` dispatches whose predecessor timed out (> 30m) or disappeared
            let queued_workspaces = state
                .db
                .run(|db| db.list_queued_dispatch_workspaces())
                .await
                .unwrap_or_default();
            for q_ws in queued_workspaces {
                let ws_chk = q_ws.clone();
                let still_inflight = state
                    .db
                    .run(move |db| db.has_inflight_workspace_dispatch(&ws_chk))
                    .await
                    .unwrap_or(true);
                if !still_inflight {
                    let ws_prom = q_ws.clone();
                    if let Ok(Some(next_d)) = state
                        .db
                        .run(move |db| db.promote_next_queued_workspace_dispatch(&ws_prom))
                        .await
                    {
                        let _ = send_room_nudge_email(&state, &q_ws, &[next_d], None).await;
                    }
                }
            }

            // Auto-retry coalesced wake emails for chatroom dispatches stuck unacknowledged >= 5 mins
            // (recovers cleanly from upstream Gmail email-trigger debounce/rate-limiting)
            let pending_all = state
                .db
                .run(|db| db.list_pending_bot_dispatches(None, 50))
                .await
                .unwrap_or_default();
            let mut stuck_by_ws: std::collections::HashMap<String, Vec<BotDispatchMessageRecord>> =
                std::collections::HashMap::new();
            for d in pending_all {
                if d.status == "pending" || d.status == "mail_sent" {
                    stuck_by_ws.entry(d.workspace.clone()).or_default().push(d);
                }
            }
            // Clear retry state for workspaces that no longer have unacknowledged dispatches
            dispatch_retry.retain(|ws, _| stuck_by_ws.contains_key(ws));
            for (ws_key, items) in stuck_by_ws {
                let oldest_age_ok = items.iter().any(|d| {
                    DateTime::parse_from_rfc3339(&d.created_at)
                        .map(|t| now - t.with_timezone(&Utc) >= Duration::minutes(5))
                        .unwrap_or(false)
                });
                if !oldest_age_ok {
                    continue;
                }
                let (prev_count, prev_ts) = dispatch_retry
                    .get(&ws_key)
                    .copied()
                    .unwrap_or((0, now - Duration::hours(1)));
                if prev_count >= 3 || now - prev_ts < Duration::minutes(8) {
                    continue;
                }
                let attempt = prev_count + 1;
                if let Ok(true) =
                    send_room_nudge_email(&state, &ws_key, &items, Some(attempt)).await
                {
                    dispatch_retry.insert(ws_key, (attempt, now));
                }
            }
        }
    });
}
