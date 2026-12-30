use super::*;
use super::preflight::collect_local_preflight;

#[derive(Debug, Clone, Serialize)]
pub struct BotSyncStatePayload {
    pub server_time_utc: String,
    pub heartbeat_meta: BotHeartbeatMeta,
    pub account_heartbeats: Vec<BotAccountHeartbeatRecord>,
    pub remote_schedules: Vec<RemoteScheduleRecord>,
    pub pending_directives: Vec<ScheduleDirectiveRecord>,
    pub all_directives: Vec<ScheduleDirectiveRecord>,
    pub active_bot_count: usize,
    pub total_bot_count: usize,
    pub min_cooldown_mins: Option<i64>,
    pub recommended_cron: String,
    pub recommended_cadence: String,
    pub loop_health: String,
    pub deadlock_warning: bool,
    pub room_latest_activity: std::collections::HashMap<String, String>,
    pub room_active_counts: std::collections::HashMap<String, crate::db::ActiveDispatchCount>,
    pub bot_active_counts: std::collections::HashMap<String, crate::db::ActiveDispatchCount>,
}

pub fn build_sync_state(state: &Arc<AppState>) -> Result<BotSyncStatePayload> {
    let now = Utc::now();
    let bots = state.db.list_bot_blueprints(None, None, 200)?;
    let total_bot_count = bots.len();
    let active_bots: Vec<&BotBlueprintRecord> =
        bots.iter().filter(|b| b.status == "active").collect();
    let active_bot_count = active_bots.len();
    let min_cooldown_mins = active_bots.iter().map(|b| b.cooldown_mins.max(0)).min();
    let (rec_cron, rec_cadence) = compute_recommended_cadence(min_cooldown_mins);

    let heartbeat_meta = state.db.get_bot_heartbeat_meta()?;
    let account_heartbeats = state.db.list_bot_account_heartbeats(100)?;
    let remote_schedules = state.db.list_remote_schedules(50)?;
    let all_directives = state.db.list_schedule_directives(None, 50)?;
    let pending_directives: Vec<ScheduleDirectiveRecord> = all_directives
        .iter()
        .filter(|d| d.status == "pending")
        .cloned()
        .collect();

    let has_active_remote = remote_schedules.iter().any(|s| s.status == "active");
    let has_paused_remote =
        !has_active_remote && remote_schedules.iter().any(|s| s.status == "paused");

    let stale_window_mins = min_cooldown_mins
        .unwrap_or(0)
        .saturating_mul(2)
        .saturating_add(120)
        .max(26 * 60);

    let recent_heartbeat = heartbeat_meta
        .last_heartbeat_at
        .as_deref()
        .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| now - dt.with_timezone(&Utc) <= Duration::minutes(stale_window_mins))
        .unwrap_or(false);

    let loop_health = if has_paused_remote {
        "paused"
    } else if recent_heartbeat || has_active_remote {
        if heartbeat_meta.last_heartbeat_at.is_some() && !recent_heartbeat {
            "stale"
        } else {
            "active"
        }
    } else if heartbeat_meta.last_heartbeat_at.is_some() {
        "stale"
    } else {
        "unbound"
    };

    let deadlock_warning = !pending_directives.is_empty() && loop_health != "active";
    let room_latest_activity = state
        .db
        .latest_dispatch_activity_by_workspace()
        .unwrap_or_default();
    let (room_active_counts, bot_active_counts) = state
        .db
        .active_dispatch_counts()
        .unwrap_or_default();

    Ok(BotSyncStatePayload {
        server_time_utc: now.to_rfc3339(),
        heartbeat_meta,
        account_heartbeats,
        remote_schedules,
        pending_directives,
        all_directives,
        active_bot_count,
        total_bot_count,
        min_cooldown_mins,
        recommended_cron: rec_cron.to_string(),
        recommended_cadence: rec_cadence.to_string(),
        loop_health: loop_health.to_string(),
        deadlock_warning,
        room_latest_activity,
        room_active_counts,
        bot_active_counts,
    })
}

/// Anti-starvation FIFO sort for due bots: never-run bots first, then oldest `last_run_at` ASC, then `id` ASC.
pub fn sort_due_bots_fifo(bots: &mut [BotBlueprintRecord]) {
    bots.sort_by(|a, b| match (&a.last_run_at, &b.last_run_at) {
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, None) => a.id.cmp(&b.id),
        (Some(ta), Some(tb)) => ta.cmp(tb).then_with(|| a.id.cmp(&b.id)),
    });
}

/// Partition bots into FIFO-ordered due bots (truncated to `limit`), slim staged-publish entries (excluding paused),
/// cooling-down count, and tripped bots.
pub fn partition_heartbeat_bots(
    all_bots: Vec<BotBlueprintRecord>,
    now: DateTime<Utc>,
    limit: usize,
) -> (
    Vec<BotBlueprintRecord>,
    Vec<StagedPublishEntry>,
    usize,
    Vec<BotBlueprintRecord>,
) {
    let mut due_bots = Vec::new();
    let mut staged_publish_bots = Vec::new();
    let mut cooling_down_count = 0usize;
    let mut tripped_bots = Vec::new();

    for b in all_bots {
        if b.status != "paused" && !b.pending_publish.trim().is_empty() {
            staged_publish_bots.push(StagedPublishEntry {
                id: b.id.clone(),
                name: b.name.clone(),
                workspace: b.workspace.clone(),
                watermark: b.watermark.clone(),
                pending_publish: b.pending_publish.clone(),
            });
        }
        if b.status == "tripped" {
            tripped_bots.push(b);
        } else if b.status == "active" {
            if is_bot_due(&b, now) {
                due_bots.push(b);
            } else {
                cooling_down_count += 1;
            }
        }
    }
    sort_due_bots_fifo(&mut due_bots);
    due_bots.truncate(limit.clamp(1, 100));
    (
        due_bots,
        staged_publish_bots,
        cooling_down_count,
        tripped_bots,
    )
}

#[allow(dead_code)]
pub fn build_bot_heartbeat(
    state: &Arc<AppState>,
    workspace: Option<&str>,
    limit: usize,
    peer_client: Option<&str>,
    owner_account: Option<&str>,
) -> Result<BotHeartbeatPayload> {
    build_bot_heartbeat_scoped(
        state,
        BotHeartbeatOptions {
            workspace,
            limit,
            peer_client,
            owner_account,
            caller_account: None,
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
}

pub fn build_bot_heartbeat_scoped(
    state: &Arc<AppState>,
    opts: BotHeartbeatOptions<'_>,
) -> Result<BotHeartbeatPayload> {
    let now = Utc::now();
    let peer = opts.peer_client.map(str::trim).unwrap_or("");
    let requested_owner = opts.owner_account.map(str::trim).unwrap_or("");
    let caller_account = opts.caller_account.map(str::trim).unwrap_or("");

    let mut scoped_bot_ids: Vec<String> = opts
        .bot_ids
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    scoped_bot_ids.sort();
    scoped_bot_ids.dedup();

    // Strict cross-account mismatch detection: if caller authenticated as Account B
    // but the timer prompt explicitly asks for Account A's bots, reject and alert!
    if !requested_owner.is_empty()
        && !caller_account.is_empty()
        && requested_owner != caller_account
    {
        let mismatch_reason = format!(
            "ACCOUNT_MISMATCH: 当前连接的 AI 授权账号 ({}) 与定时任务指定的 owner_account ({}) 不一致，已拒绝返回其他账号的 Bot 以防错乱。",
            caller_account, requested_owner
        );
        let _ = state.db.record_bot_account_heartbeat(
            requested_owner,
            peer,
            caller_account,
            &scoped_bot_ids.join(","),
            "account_mismatch",
            &mismatch_reason,
        );
        return Ok(BotHeartbeatPayload {
            server_time_utc: now.to_rfc3339(),
            needs_attention: true,
            attention_reasons: vec!["account_mismatch".to_string()],
            unbound_legacy_bot_count: 0,
            identity_check: BotHeartbeatIdentityCheck {
                caller_account: caller_account.to_string(),
                requested_owner_account: requested_owner.to_string(),
                effective_owner_account: requested_owner.to_string(),
                matched: false,
                mismatch_reason: mismatch_reason.clone(),
                scoped_bot_ids,
                matched_bot_ids: Vec::new(),
                verify_only: opts.verify_only,
            },
            due_bots: Vec::new(),
            pending_dispatches: Vec::new(),
            preflight_snapshots: Vec::new(),
            staged_publish_bots: Vec::new(),
            active_patrol_cards: Vec::new(),
            cooling_down_count: 0,
            tripped_bots: Vec::new(),
            pending_directives: Vec::new(),
            answered_questions: Vec::new(),
            active_workers: Vec::new(),
            agent_instructions: format!(
                "{} 请立即停止并提醒用户：当前会话登录的 AI 账号与 Bot 工厂里选中的账号不是同一个，请切回对应 AI 账号重新粘贴提示词。",
                mismatch_reason
            ),
        });
    }

    let effective_owner = if !requested_owner.is_empty() {
        requested_owner
    } else if !caller_account.is_empty() {
        caller_account
    } else {
        ""
    };

    if !opts.dry_run {
        let _ = state.db.record_bot_heartbeat_meta(peer);
    }

    // Fetch full pool (up to 200) BEFORE FIFO sorting so SQL `ORDER BY updated_at DESC` never starves older bots.
    // Keep cross-project workflow bots (`bot_kind == "workflow"`) visible in every workspace so room heartbeats
    // can claim workflow dispatches without breaking per-room isolation for patrol bots.
    let raw_bots: Vec<BotBlueprintRecord> = state
        .db
        .list_bot_blueprints(None, None, 200)?
        .into_iter()
        .filter(|b| match opts.workspace.map(str::trim).filter(|s| !s.is_empty()) {
            None => true,
            Some("__global__") => b.workspace.trim().is_empty() || b.bot_kind == "workflow",
            Some(ws) => b.workspace.trim() == ws || b.bot_kind == "workflow",
        })
        .collect();
    let unbound_legacy_bot_count = if !effective_owner.is_empty() {
        raw_bots
            .iter()
            .filter(|b| b.status == "active" && b.owner_account.trim().is_empty())
            .count()
    } else {
        0
    };
    let all_bots: Vec<BotBlueprintRecord> = raw_bots
        .into_iter()
        .filter(|b| {
            let owner_ok = if !effective_owner.is_empty() {
                if opts.include_global {
                    b.owner_account.trim() == effective_owner || b.owner_account.trim().is_empty()
                } else {
                    b.owner_account.trim() == effective_owner
                }
            } else {
                true
            };
            let id_ok = if scoped_bot_ids.is_empty() {
                true
            } else {
                scoped_bot_ids
                    .iter()
                    .any(|id| id == &b.id.to_ascii_uppercase())
            };
            owner_ok && id_ok
        })
        .collect();

    let all_owned_bot_ids: Vec<String> = all_bots
        .iter()
        .map(|b| b.id.to_ascii_uppercase())
        .collect();
    let mut matched_bot_ids: Vec<String> = all_bots
        .iter()
        .filter(|b| b.status == "active")
        .map(|b| b.id.clone())
        .collect();
    matched_bot_ids.sort();

    let all_bots_snapshot = all_bots.clone();
    let (mut due_bots, staged_publish_bots, cooling_down_count, tripped_bots) =
        partition_heartbeat_bots(all_bots, now, opts.limit.clamp(1, 100));

    let verify_status = if opts.verify_only {
        if matched_bot_ids.is_empty() {
            "empty"
        } else {
            "verified"
        }
    } else {
        "ok"
    };
    let verify_note = if opts.verify_only {
        if matched_bot_ids.is_empty() {
            format!(
                "连通但命中 0 个活跃 Bot（未绑定历史 Bot: {}）",
                unbound_legacy_bot_count
            )
        } else {
            format!(
                "自检握手成功，精准命中 {} 个活跃 Bot ({})",
                matched_bot_ids.len(),
                matched_bot_ids.join(",")
            )
        }
    } else {
        String::new()
    };
    if !opts.dry_run {
        let _ = state.db.record_bot_account_heartbeat(
            effective_owner,
            peer,
            caller_account,
            &matched_bot_ids.join(","),
            verify_status,
            &verify_note,
        );
    }

    // Strictly scope pending directives to this owner_account (and bot_id if scoped)
    let pending_directives: Vec<ScheduleDirectiveRecord> = state
        .db
        .list_schedule_directives(Some("pending"), 50)?
        .into_iter()
        .filter(|d| {
            let d_owner = d.owner_account.trim();
            let owner_ok = if !effective_owner.is_empty() {
                if !d_owner.is_empty() {
                    d_owner == effective_owner
                } else if !peer.is_empty() {
                    d.target_schedule.contains(peer)
                } else {
                    false
                }
            } else {
                true
            };
            let bot_ok = if !scoped_bot_ids.is_empty() && !d.bot_id.trim().is_empty() {
                scoped_bot_ids
                    .iter()
                    .any(|id| id == &d.bot_id.trim().to_ascii_uppercase())
            } else {
                true
            };
            owner_ok && bot_ok
        })
        .collect();

    if opts.verify_only {
        let instruction = if matched_bot_ids.is_empty() {
            let legacy_hint = if unbound_legacy_bot_count > 0 {
                format!(
                    " 检测到 {} 个未绑定账号的历史 Bot，可用 bot_create(bot_id=..., owner_account='{}') 一键认领。",
                    unbound_legacy_bot_count, effective_owner
                )
            } else {
                String::new()
            };
            format!(
                "VERIFY_EMPTY_WARNING: 账号归属校验连通，但当前账号 ('{}') 下命中 0 个活跃 Bot！{} 请勿误报已开启成功，先在 Bot 工厂为本账号开启或认领至少 1 个 Bot。",
                if effective_owner.is_empty() { "global" } else { effective_owner },
                legacy_hint
            )
        } else {
            format!(
                "VERIFY_ONLY_OK: 账号归属校验通过（effective_owner='{}', 命中活跃 Bot: [{}]）。请勿执行耗时巡检，直接用 1 句话向用户确认该账号的 Bot 定时任务已成功开启并连通即可。",
                if effective_owner.is_empty() { "global" } else { effective_owner },
                matched_bot_ids.join(", ")
            )
        };
        return Ok(BotHeartbeatPayload {
            server_time_utc: now.to_rfc3339(),
            needs_attention: matched_bot_ids.is_empty() || !pending_directives.is_empty(),
            attention_reasons: if matched_bot_ids.is_empty() {
                vec!["verify_empty_bots".to_string()]
            } else {
                Vec::new()
            },
            unbound_legacy_bot_count,
            identity_check: BotHeartbeatIdentityCheck {
                caller_account: caller_account.to_string(),
                requested_owner_account: requested_owner.to_string(),
                effective_owner_account: effective_owner.to_string(),
                matched: true,
                mismatch_reason: String::new(),
                scoped_bot_ids,
                matched_bot_ids,
                verify_only: true,
            },
            due_bots: Vec::new(),
            pending_dispatches: Vec::new(),
            preflight_snapshots: Vec::new(),
            staged_publish_bots: Vec::new(),
            active_patrol_cards: Vec::new(),
            cooling_down_count,
            tripped_bots: Vec::new(),
            pending_directives,
            answered_questions: Vec::new(),
            active_workers: Vec::new(),
            agent_instructions: instruction,
        });
    }

    let non_global_ws = opts.workspace.filter(|w| w.trim() != "__global__");
    let active_patrol_cards = state
        .db
        .list_patrol_cards(Some("active"), non_global_ws, 50)?;
    let answered_questions = state
        .db
        .list_async_questions(Some("answered"), non_global_ws, 20)?;
    let raw_workers = state.db.list_cli_workers(non_global_ws, None, 10)?;
    let active_workers = trim_active_workers(raw_workers, now);
    // Global heartbeat (`workspace == "__global__"`) also claims cross-project workflow dispatches
    // so a single global Gemini trigger can serve all workflow bots across every workspace.
    let dispatch_ws_query = if opts.workspace.map(str::trim) == Some("__global__") {
        None
    } else {
        opts.workspace
    };
    let workflow_bot_ids: std::collections::HashSet<String> = all_bots_snapshot
        .iter()
        .filter(|b| b.bot_kind == "workflow")
        .map(|b| b.id.to_ascii_uppercase())
        .collect();
    let pending_dispatches: Vec<BotDispatchMessageRecord> = state
        .db
        .list_pending_bot_dispatches(dispatch_ws_query, 20)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| {
            let d_bid = d.bot_id.trim().to_ascii_uppercase();
            if opts.workspace.map(str::trim) == Some("__global__")
                && !d.workspace.trim().is_empty()
                && !workflow_bot_ids.contains(&d_bid)
            {
                return false;
            }
            if d_bid.is_empty() {
                return true;
            }
            let scope_ok = scoped_bot_ids.is_empty() || scoped_bot_ids.iter().any(|id| id == &d_bid);
            let owner_ok = effective_owner.is_empty()
                || all_owned_bot_ids.iter().any(|id| id == &d_bid);
            scope_ok && owner_ok
        })
        .collect();
    if !opts.dry_run {
        let ack_sender = if peer.is_empty() { "AI" } else { peer };
        for d in &pending_dispatches {
            if d.status == "pending" || d.status == "mail_sent" {
                let note = format!(
                    "{} 已收到任务 {} 并开始接管执行",
                    ack_sender, d.dispatch_id
                );
                let _ = state.db.append_bot_dispatch_message(
                    &d.dispatch_id,
                    &d.workspace,
                    &d.bot_id,
                    &d.bot_name,
                    "received",
                    ack_sender,
                    &note,
                    "received",
                );
                if !d.workspace.trim().is_empty() && !d.task_id.trim().is_empty() {
                    if let Ok(cfg) = state.config.try_read() {
                        if let Some(ws_cfg) = cfg.workspaces.iter().find(|w| {
                            w.name == d.workspace || w.aliases.iter().any(|a| a == &d.workspace)
                        }) {
                            let ws_root = std::path::PathBuf::from(&ws_cfg.path);
                            let _ = crate::tasks::update_workspace_task(
                                &ws_root,
                                d.task_id.trim(),
                                crate::tasks::TaskUpdatePatch {
                                    status: Some("in_progress".to_string()),
                                    progress_note: Some(format!(
                                        "[Bot {} · received] {}",
                                        d.dispatch_id, note
                                    )),
                                    actor: Some(ack_sender.to_string()),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
            }
        }
    }
    // Attach workflow bots referenced by pending_dispatches into due_bots so the AI always
    // receives their full workflow prompt even when woken by a fallback schedule or coalesced nudge.
    for d in &pending_dispatches {
        let d_bid = d.bot_id.trim().to_ascii_uppercase();
        if d_bid.is_empty() {
            continue;
        }
        if !due_bots.iter().any(|b| b.id.eq_ignore_ascii_case(&d_bid)) {
            if let Some(wf_bot) = all_bots_snapshot
                .iter()
                .find(|b| b.id.eq_ignore_ascii_case(&d_bid) && b.bot_kind == "workflow")
            {
                due_bots.push(wf_bot.clone());
            }
        }
    }
    let preflight_snapshots: Vec<BotPreflightSnapshot> = due_bots
        .iter()
        .filter_map(|b| collect_local_preflight(state, b, now))
        .collect();

    let mut attention_reasons: Vec<String> = Vec::new();
    if !pending_dispatches.is_empty() {
        attention_reasons.push(format!("pending_dispatches:{}", pending_dispatches.len()));
    }
    if !pending_directives.is_empty() {
        attention_reasons.push(format!("pending_directives:{}", pending_directives.len()));
    }
    if !staged_publish_bots.is_empty() {
        attention_reasons.push(format!("staged_publish:{}", staged_publish_bots.len()));
    }
    if !tripped_bots.is_empty() {
        attention_reasons.push(format!("tripped_bots:{}", tripped_bots.len()));
    }
    if !answered_questions.is_empty() {
        attention_reasons.push(format!("answered_questions:{}", answered_questions.len()));
    }
    if !active_patrol_cards.is_empty() {
        attention_reasons.push(format!("active_patrol_cards:{}", active_patrol_cards.len()));
    }
    let preflight_triggered_count = preflight_snapshots.iter().filter(|p| p.triggered).count();
    if preflight_triggered_count > 0 {
        attention_reasons.push(format!("preflight_triggered:{}", preflight_triggered_count));
    }
    let unpreflighted_due_count = due_bots
        .iter()
        .filter(|b| !preflight_snapshots.iter().any(|p| p.bot_id == b.id))
        .count();
    if unpreflighted_due_count > 0 {
        attention_reasons.push(format!("due_bots_need_ai:{}", unpreflighted_due_count));
    }
    let needs_attention = !attention_reasons.is_empty();

    let mut tips = Vec::new();
    if !pending_dispatches.is_empty() {
        tips.push(format!(
            "USER_DISPATCH: {} user-dispatched task(s) waiting in `pending_dispatches` (auto-marked as received in chatroom). Execute them now and report progress/completion via `bot_record_run(..., dispatch_id=\"D-xxx\", stage=\"working\"|\"done\"|\"failed\")`.",
            pending_dispatches.len()
        ));
    }
    if !pending_directives.is_empty() {
        tips.push(format!(
            "PRIORITY: {} reverse schedule directive(s) pending for this account. Apply via your native schedule tools (create/update/pause/resume/delete/create_one_off), call `patrol_directive_ack`, and report the updated schedule via `bot_schedule_sync`.",
            pending_directives.len()
        ));
    }
    if !staged_publish_bots.is_empty() {
        tips.push(format!(
            "PUBLISH_QUEUE: {} Bot(s) have staged `pending_publish` payloads ready for lightweight delivery; flush them without re-reading raw diffs and clear with `bot_record_run(..., pending_publish=\"\")`.",
            staged_publish_bots.len()
        ));
    }
    if !due_bots.is_empty() {
        tips.push(format!(
            "{} due Bot(s) ready in FIFO order for this account. Reuse `preflight_snapshots` directly to avoid redundant tool calls, honor each Bot's `watermark`, `active_window_hours`, `autonomy_level` (L1/L2/L3), and `notify_condition`, then update via `bot_record_run(..., memory_mode=\"append\")`.",
            due_bots.len()
        ));
    }
    if !active_patrol_cards.is_empty() {
        tips.push(format!(
            "{} custom active patrol card(s) attached; inspect and record via `patrol_card_upsert(..., mark_checked=true)`.",
            active_patrol_cards.len()
        ));
    }
    if !tripped_bots.is_empty() {
        tips.push(format!(
            "ALERT: {} Bot(s) tripped circuit breaker after consecutive failures and need human review.",
            tripped_bots.len()
        ));
    }
    if !needs_attention {
        tips.push("ALL_CLEAR (needs_attention=false): All bots for this account are healthy or cooling down; stay silent in conditional schedules or reply with 1 quiet line.".to_string());
    } else {
        tips.push("Keep your response ultra-brief (1-2 lines) unless a Bot's notify_condition explicitly triggers.".to_string());
    }

    Ok(BotHeartbeatPayload {
        server_time_utc: now.to_rfc3339(),
        needs_attention,
        attention_reasons,
        unbound_legacy_bot_count,
        identity_check: BotHeartbeatIdentityCheck {
            caller_account: caller_account.to_string(),
            requested_owner_account: requested_owner.to_string(),
            effective_owner_account: effective_owner.to_string(),
            matched: true,
            mismatch_reason: String::new(),
            scoped_bot_ids,
            matched_bot_ids,
            verify_only: false,
        },
        due_bots,
        pending_dispatches,
        preflight_snapshots,
        staged_publish_bots,
        active_patrol_cards,
        cooling_down_count,
        tripped_bots,
        pending_directives,
        answered_questions,
        active_workers,
        agent_instructions: tips.join(" "),
    })
}

pub async fn record_run_and_alert_if_tripped(
    state: &Arc<AppState>,
    bot_id: &str,
    outcome: &str,
    summary: &str,
    memory_notes: Option<&str>,
    watermark: Option<&str>,
    pending_publish: Option<&str>,
) -> Result<Option<(BotBlueprintRecord, bool)>> {
    let outcome = validate_run_outcome(outcome)?;
    let norm_id = bot_id.to_ascii_uppercase();
    let outcome_db = outcome.clone();
    let norm_id_db = norm_id.clone();
    let summary_db = summary.to_string();
    let memory_db = memory_notes.map(String::from);
    let wm_db = watermark.map(String::from);
    let pp_db = pending_publish.map(String::from);
    let res = state
        .db
        .run(move |db| {
            let mut r = db.record_bot_blueprint_run(
                &norm_id_db,
                &outcome_db,
                &summary_db,
                memory_db.as_deref(),
            )?;
            if let Some((ref mut bot, _)) = r {
                if wm_db.is_some() || pp_db.is_some() {
                    if let Some(updated) = db.update_bot_blueprint_patrol_state(
                        &norm_id_db,
                        wm_db.as_deref(),
                        None,
                        pp_db.as_deref(),
                    )? {
                        *bot = updated;
                    }
                }
            }
            Ok(r)
        })
        .await?;
    if let Some((ref bot, true)) = res {
        if state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_CHANNELS)
            .await
        {
            let channels: Vec<ChannelConfig> = {
                let cfg = state.config.read().await;
                cfg.channels
                    .items
                    .iter()
                    .filter(|c| c.enabled && !c.default_target.trim().is_empty())
                    .cloned()
                    .collect()
            };
            let msg = format!(
                "[Bot 熔断告警] {} ({}) 连续失败 {} 次已自动暂停(tripped)。\n最近摘要: {}",
                bot.name, bot.id, bot.consecutive_failures, summary
            );
            for ch in channels {
                let _ = crate::channels::send_channel_message(state, &ch, None, &msg).await;
            }
        }
    }
    Ok(res)
}

/// Handle allowlisted IM slash commands for the Bot Factory plugin:
/// - `/bot list`
/// - `/bot pause <B-xxx>`
/// - `/bot resume <B-xxx>`
/// - `/bot worker <workspace> <prompt>`
/// - `/bot help`
pub async fn try_handle_bot_command(
    state: &Arc<AppState>,
    ch: &crate::config::ChannelConfig,
    sender: &str,
    raw_text: &str,
) -> Option<String> {
    let trimmed = raw_text.trim();
    let rest = trimmed
        .strip_prefix("/bot")
        .or_else(|| trimmed.strip_prefix("/BOT"))?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    if ch.access_mode != crate::config::ChannelAccessMode::Allowlist
        || ch.allowed_senders.is_empty()
    {
        return Some(
            "[Bot 工厂] 安全拒绝：/bot 指令仅允许在白名单（Allowlist）模式下由授权发送者执行。"
                .to_string(),
        );
    }
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
        .await
    {
        return Some(
            "[Bot 工厂] 插件 builtin:bot-factory 未启用，请先在控制台插件页开启。".to_string(),
        );
    }

    let sub = rest.trim();
    let (verb_raw, arg_raw) = sub
        .split_once(char::is_whitespace)
        .map(|(v, a)| (v, a.trim()))
        .unwrap_or((sub, ""));
    let verb = verb_raw.to_ascii_lowercase();

    if verb.is_empty() || verb == "help" {
        return Some(
            "[Bot 工厂 IM 指令]\n/bot list - 查看全部 Bot 状态\n/bot pause <B-001> - 暂停指定 Bot\n/bot resume <B-001> - 恢复 Bot 并清零失败计数\n/bot worker <工作区> <需求> - 派发隔离分支无头 CLI Worker"
                .to_string(),
        );
    }

    if verb == "list" {
        match state
            .db
            .run(|db| db.list_bot_blueprints(None, None, 20))
            .await
        {
            Ok(bots) if bots.is_empty() => {
                return Some(
                    "[Bot 工厂] 暂无已启用的 Bot，请到控制台一键启用预设模板。".to_string(),
                );
            }
            Ok(bots) => {
                let mut lines = vec![format!("[Bot 工厂] 共 {} 个 Bot:", bots.len())];
                for b in bots {
                    let ws = if b.workspace.is_empty() {
                        "全局"
                    } else {
                        &b.workspace
                    };
                    lines.push(format!(
                        "- {} {} [{}|{}|{}] ({})",
                        b.id, b.name, b.autonomy_level, b.tool_profile, b.status, ws
                    ));
                }
                return Some(lines.join("\n"));
            }
            Err(e) => return Some(format!("[Bot 工厂] 查询失败: {}", e)),
        }
    }

    if verb == "pause" {
        if arg_raw.is_empty() {
            return Some("用法: /bot pause <B-001>".to_string());
        }
        let id = arg_raw.to_ascii_uppercase();
        let id_check = id.clone();
        if state
            .db
            .run(move |db| db.get_bot_blueprint(&id_check))
            .await
            .ok()
            .flatten()
            .is_none()
        {
            return Some(format!("未找到 Bot '{}'", id));
        }
        return match state
            .db
            .run(move |db| {
                db.upsert_bot_blueprint(
                    Some(&id),
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    None,
                    None,
                    None,
                    "paused",
                )
            })
            .await
        {
            Ok(b) => Some(format!("已暂停 {} ({})", b.name, b.id)),
            Err(e) => Some(format!("暂停失败: {}", e)),
        };
    }

    if verb == "resume" {
        if arg_raw.is_empty() {
            return Some("用法: /bot resume <B-001>".to_string());
        }
        let id = arg_raw.to_ascii_uppercase();
        let id_check = id.clone();
        if state
            .db
            .run(move |db| db.get_bot_blueprint(&id_check))
            .await
            .ok()
            .flatten()
            .is_none()
        {
            return Some(format!("未找到 Bot '{}'", id));
        }
        return match state
            .db
            .run(move |db| {
                db.upsert_bot_blueprint(
                    Some(&id),
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    None,
                    None,
                    None,
                    "active",
                )
            })
            .await
        {
            Ok(b) => Some(format!(
                "已恢复 {} ({})，连续失败计数已清零。",
                b.name, b.id
            )),
            Err(e) => Some(format!("恢复失败: {}", e)),
        };
    }

    if verb == "worker" {
        let mut parts = arg_raw.splitn(2, char::is_whitespace);
        let ws_name = parts.next().unwrap_or("").trim();
        let prompt = parts.next().unwrap_or("").trim();
        if ws_name.is_empty() || prompt.is_empty() {
            return Some("用法: /bot worker <工作区名称> <编码任务说明>".to_string());
        }
        let (kill_switch, mode, ws_found) = {
            let cfg = state.config.read().await;
            let ws = cfg.find_workspace(ws_name).cloned();
            (cfg.security.kill_switch, cfg.security.mode, ws)
        };
        if kill_switch {
            return Some("全局 Kill Switch 已触发，拒绝通过 IM 派发 CLI Worker。".to_string());
        }
        if mode != crate::config::SecurityMode::Readwrite {
            return Some("当前服务处于全局只读模式，无法通过 IM 派发 CLI Worker。".to_string());
        }
        let Some(ws) = ws_found else {
            return Some(format!("未找到工作区 '{}'", ws_name));
        };
        if ws.permission != crate::config::WorkspacePermission::Rw {
            return Some(format!(
                "工作区 '{}' 为只读权限，无法派发 Worker。",
                ws.name
            ));
        }
        return match crate::cli_worker::dispatch_worker(
            state,
            crate::cli_worker::DispatchWorkerParams {
                workspace: ws.name.clone(),
                workspace_root: std::path::PathBuf::from(&ws.path),
                engine: "claude".to_string(),
                prompt: prompt.to_string(),
                task_id: String::new(),
                use_worktree: true,
                preview_port: None,
                timeout_secs: crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS,
                notify_im: true,
                requested_by: format!("im:{}", sender),
            },
        )
        .await
        {
            Ok(w) => Some(format!(
                "已派发无头 CLI Worker {}（项目: {}，分支: {}），完成后将自动推送摘要。",
                w.id,
                w.workspace,
                if w.branch.is_empty() {
                    "主工作区"
                } else {
                    &w.branch
                }
            )),
            Err(e) => Some(format!("派发 Worker 失败: {}", e)),
        };
    }

    Some("未知子命令。发送 /bot help 查看支持的指令。".to_string())
}

