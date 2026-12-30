use super::*;
use crate::db::Database;
use tempfile::tempdir;

#[test]
fn bot_templates_cooldown_and_circuit_breaker_work() {
    let templates = builtin_bot_templates();
    assert_eq!(templates.len(), 13);
    assert!(find_template("workflow-review-fix-commit").is_some());
    assert!(find_template("workflow-perf-100x").is_some());
    assert!(find_template("workflow-ui-100x").is_some());
    assert!(find_template("daily-chief-of-staff").is_some());
    assert!(find_template("ci-incident-responder").is_some());
    assert!(find_template("dep-radar").is_some());
    let sre = find_template("sre-watchdog").unwrap();
    assert_eq!(sre.autonomy_level, "L2");

    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("bots.db")).unwrap();
    let bot = db
        .upsert_bot_blueprint(
            None,
            sre.name,
            sre.role,
            "mcp_server_box",
            sre.tool_profile,
            sre.autonomy_level,
            sre.default_prompt,
            sre.notify_condition,
            sre.cadence_hint,
            Some(60),
            Some(""),
            Some(2),
            "active",
        )
        .unwrap();
    assert_eq!(bot.id, "B-001");
    assert!(is_bot_due(&bot, Utc::now()));

    // First failure -> still active, cooling down
    let (after1, tripped1) = db
        .record_bot_blueprint_run(&bot.id, "failed", "timeout 1", None)
        .unwrap()
        .unwrap();
    assert!(!tripped1);
    assert_eq!(after1.status, "active");
    assert_eq!(after1.consecutive_failures, 1);
    assert!(!is_bot_due(&after1, Utc::now()));

    // Second failure -> trips circuit breaker (max_failures=2)
    let (after2, tripped2) = db
        .record_bot_blueprint_run(&bot.id, "failed", "timeout 2", None)
        .unwrap()
        .unwrap();
    assert!(tripped2);
    assert_eq!(after2.status, "tripped");
    assert_eq!(after2.consecutive_failures, 2);
}

#[test]
fn bot_watermark_staged_publish_and_fifo_ordering() {
    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("bots_fifo.db")).unwrap();

    let b1 = db
        .upsert_bot_blueprint(
            None,
            "Bot A",
            "custom",
            "ws",
            "patrol-only",
            "L1",
            "p1",
            "",
            "hourly",
            Some(0),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    let b2 = db
        .upsert_bot_blueprint(
            None,
            "Bot B",
            "custom",
            "ws",
            "patrol-only",
            "L1",
            "p2",
            "",
            "hourly",
            Some(0),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    let b3 = db
        .upsert_bot_blueprint(
            None,
            "Bot C",
            "custom",
            "ws",
            "patrol-only",
            "L1",
            "p3",
            "",
            "hourly",
            Some(0),
            None,
            Some(3),
            "active",
        )
        .unwrap();

    // Update watermark, active_window_hours, and staged pending_publish on b1
    let updated = db
        .update_bot_blueprint_patrol_state(
            &b1.id,
            Some("sha:abc123"),
            Some(24),
            Some("| item | status |\n| PR-1 | ready |"),
        )
        .unwrap()
        .unwrap();
    assert_eq!(updated.watermark, "sha:abc123");
    assert_eq!(updated.active_window_hours, 24);
    assert!(updated.pending_publish.contains("PR-1"));

    // Clearing pending_publish with Some("") leaves watermark & active_window_hours intact
    let cleared = db
        .update_bot_blueprint_patrol_state(&b1.id, None, None, Some(""))
        .unwrap()
        .unwrap();
    assert_eq!(cleared.watermark, "sha:abc123");
    assert_eq!(cleared.active_window_hours, 24);
    assert!(cleared.pending_publish.is_empty());

    // FIFO ordering: never-run (b2) before older-run (b1) before newer-run (b3),
    // and truncating to limit=2 preserves the oldest/never-run bots without starvation.
    let mut b1_done = cleared;
    b1_done.last_run_at = Some("2026-12-21T01:00:00Z".to_string());
    b1_done.pending_publish = "ready-active".to_string();
    let mut b2_never = b2;
    b2_never.last_run_at = None;
    let mut b3_paused = b3;
    b3_paused.status = "paused".to_string();
    b3_paused.pending_publish = "should-be-skipped-when-paused".to_string();

    let (due, staged, _, _) =
        partition_heartbeat_bots(vec![b1_done.clone(), b2_never, b3_paused], Utc::now(), 1);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].name, "Bot B");
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].id, b1_done.id);
    assert_eq!(staged[0].pending_publish, "ready-active");

    // Oversized pending_publish (> 16 KiB) is rejected
    let huge = "x".repeat(16 * 1024 + 1);
    let err = db
        .update_bot_blueprint_patrol_state(&b1_done.id, None, None, Some(&huge))
        .unwrap_err();
    assert!(err.to_string().contains("PENDING_PUBLISH_TOO_LARGE"));
}

#[test]
fn remote_schedules_heartbeat_meta_and_directive_delete_roundtrip() {
    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("sync.db")).unwrap();

    let meta0 = db.get_bot_heartbeat_meta().unwrap();
    assert_eq!(meta0.total_heartbeats, 0);
    assert!(meta0.last_heartbeat_at.is_none());

    db.record_bot_heartbeat_meta("ChatGPT Tasks").unwrap();
    db.record_bot_heartbeat_meta("").unwrap();
    let meta1 = db.get_bot_heartbeat_meta().unwrap();
    assert_eq!(meta1.total_heartbeats, 2);
    assert_eq!(meta1.last_peer_client, "ChatGPT Tasks");
    assert!(meta1.last_heartbeat_at.is_some());

    // First sync without remote_id, second sync WITH remote_id should dedup into same row
    let s1 = db
        .upsert_remote_schedule(
            "Gemini",
            "",
            "McpHome 总巡检",
            "0 * * * *",
            "active",
            "initial sync",
        )
        .unwrap();
    assert_eq!(s1.id, "S-001");
    let s1_upd = db
        .upsert_remote_schedule(
            "Gemini",
            "sched-01",
            "McpHome 总巡检",
            "0 */4 * * *",
            "paused",
            "paused by directive",
        )
        .unwrap();
    assert_eq!(s1_upd.id, "S-001");
    assert_eq!(s1_upd.remote_id, "sched-01");
    assert_eq!(s1_upd.status, "paused");
    assert_eq!(s1_upd.cadence, "0 */4 * * *");
    assert_eq!(db.list_remote_schedules(20).unwrap().len(), 1);
    assert!(db.delete_remote_schedule("S-001").unwrap());
    assert!(db.list_remote_schedules(20).unwrap().is_empty());

    // Pending directives with identical action+target+cron deduplicate cleanly
    let d1 = db
        .create_schedule_directive("delete_schedule", "McpHome 总巡检", "", "", "", "cleanup 1")
        .unwrap();
    let d2 = db
        .create_schedule_directive("delete_schedule", "McpHome 总巡检", "", "", "", "cleanup 2")
        .unwrap();
    assert_eq!(d1.id, d2.id);
    assert_eq!(d2.reason, "cleanup 2");
    assert_eq!(
        db.list_schedule_directives(Some("pending"), 10)
            .unwrap()
            .len(),
        1
    );
    assert!(db.delete_schedule_directive(&d1.id).unwrap());
    assert!(db.list_schedule_directives(None, 10).unwrap().is_empty());

    assert_eq!(compute_recommended_cadence(Some(10)).0, "*/10 * * * *");
    assert_eq!(compute_recommended_cadence(Some(30)).0, "*/30 * * * *");
    assert_eq!(compute_recommended_cadence(Some(60)).0, "0 * * * *");
    assert_eq!(compute_recommended_cadence(Some(180)).0, "0 */4 * * *");
    assert_eq!(compute_recommended_cadence(Some(360)).0, "0 9 * * *");
    assert_eq!(compute_recommended_cadence(None).0, "0 9 * * *");
}

#[test]
fn bot_owner_account_isolation_and_clear_workspace_work() {
    let dir = std::env::temp_dir().join(format!("mcp_bot_owner_{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&dir);
    let cfg = crate::config::AppConfig::new_default("admin", "tok", &dir);
    let db = Arc::new(crate::db::Database::open_in_memory().unwrap());
    let state = AppState::new(dir.join("config.toml"), cfg, Arc::clone(&db));

    let b_gem = db
        .upsert_bot_blueprint(
            None,
            "Gem Bot",
            "sre_watchdog",
            "proj_a",
            "ops-readonly",
            "L1",
            "p1",
            "",
            "10m",
            Some(10),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    let b_gem = db
        .set_bot_owner_account(&b_gem.id, "oauth:cid_gem")
        .unwrap()
        .unwrap();
    assert_eq!(b_gem.owner_account, "oauth:cid_gem");
    let cleared = db.set_bot_workspace(&b_gem.id, "").unwrap().unwrap();
    assert_eq!(cleared.workspace, "");

    let b_claude = db
        .upsert_bot_blueprint(
            None,
            "Claude Bot",
            "pm_guardian",
            "",
            "patrol-only",
            "L1",
            "p2",
            "",
            "1h",
            Some(60),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    db.set_bot_owner_account(&b_claude.id, "oauth:cid_claude")
        .unwrap();

    let _b_global = db
        .upsert_bot_blueprint(
            None,
            "Global Bot",
            "custom",
            "",
            "patrol-only",
            "L1",
            "p3",
            "",
            "1h",
            Some(60),
            None,
            Some(3),
            "active",
        )
        .unwrap();

    let hb_gem =
        build_bot_heartbeat(&state, None, 20, Some("Gemini"), Some("oauth:cid_gem")).unwrap();
    let gem_names: Vec<&str> = hb_gem.due_bots.iter().map(|b| b.name.as_str()).collect();
    assert!(gem_names.contains(&"Gem Bot"));
    assert!(!gem_names.contains(&"Global Bot"));
    assert!(!gem_names.contains(&"Claude Bot"));

    let hb_gem_with_global = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: None,
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: Some("oauth:cid_gem"),
            caller_account: Some("oauth:cid_gem"),
            bot_ids: Vec::new(),
            include_global: true,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    let gem_global_names: Vec<&str> = hb_gem_with_global
        .due_bots
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert!(gem_global_names.contains(&"Gem Bot"));
    assert!(gem_global_names.contains(&"Global Bot"));
    assert!(!gem_global_names.contains(&"Claude Bot"));

    // Caller identity auto-isolation when owner_account is omitted
    let hb_claude_auto = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: None,
            limit: 20,
            peer_client: Some("Claude"),
            owner_account: None,
            caller_account: Some("oauth:cid_claude"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_claude_auto.identity_check.matched);
    assert_eq!(
        hb_claude_auto.identity_check.effective_owner_account,
        "oauth:cid_claude"
    );
    let claude_names: Vec<&str> = hb_claude_auto
        .due_bots
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(claude_names, vec!["Claude Bot"]);

    // Cross-account mismatch detection blocks returning other account's bots
    let hb_mismatch = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: None,
            limit: 20,
            peer_client: Some("Claude"),
            owner_account: Some("oauth:cid_gem"),
            caller_account: Some("oauth:cid_claude"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: true,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(!hb_mismatch.identity_check.matched);
    assert!(hb_mismatch.due_bots.is_empty());
    assert!(hb_mismatch
        .identity_check
        .mismatch_reason
        .contains("ACCOUNT_MISMATCH"));

    // Per-account heartbeat records remain isolated
    let hbs = db.list_bot_account_heartbeats(20).unwrap();
    let gem_hb = hbs
        .iter()
        .find(|h| h.owner_account == "oauth:cid_gem")
        .unwrap();
    let claude_hb = hbs
        .iter()
        .find(|h| h.owner_account == "oauth:cid_claude")
        .unwrap();
    assert_eq!(gem_hb.last_verify_status, "account_mismatch");
    assert_eq!(claude_hb.last_verify_status, "ok");

    // Per-account directive isolation & fine-grained bot_ids targeting
    let b_gem2 = db
        .upsert_bot_blueprint(
            None,
            "Gem Bot 2",
            "pm_guardian",
            "",
            "patrol-only",
            "L1",
            "p4",
            "",
            "1h",
            Some(60),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    db.set_bot_owner_account(&b_gem2.id, "oauth:cid_gem")
        .unwrap();
    db.create_schedule_directive_scoped(
        "pause_schedule",
        "McpHome·Gemini",
        "",
        "",
        "",
        "pause gem",
        "oauth:cid_gem",
        &b_gem.id,
    )
    .unwrap();
    db.create_schedule_directive_scoped(
        "pause_schedule",
        "McpHome·Claude",
        "",
        "",
        "",
        "pause claude",
        "oauth:cid_claude",
        "",
    )
    .unwrap();

    let hb_gem_single = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: None,
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: Some("oauth:cid_gem"),
            caller_account: Some("oauth:cid_gem"),
            bot_ids: vec![b_gem.id.clone()],
            include_global: false,
            verify_only: true,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_gem_single.identity_check.matched);
    assert_eq!(
        hb_gem_single.identity_check.matched_bot_ids,
        vec![b_gem.id.clone()]
    );
    assert_eq!(hb_gem_single.pending_directives.len(), 1);
    assert_eq!(
        hb_gem_single.pending_directives[0].owner_account,
        "oauth:cid_gem"
    );
    assert!(hb_gem_single.agent_instructions.contains("VERIFY_ONLY_OK"));

    // Per-account remote_schedules never collide even with same name
    let rs1 = db
        .upsert_remote_schedule_scoped(
            "Gemini",
            "",
            "McpHome 自动巡检",
            "*/10 * * * *",
            "active",
            "",
            "oauth:cid_gem",
            &b_gem.id,
        )
        .unwrap();
    let rs2 = db
        .upsert_remote_schedule_scoped(
            "Gemini",
            "",
            "McpHome 自动巡检",
            "0 * * * *",
            "active",
            "",
            "oauth:cid_claude",
            &b_claude.id,
        )
        .unwrap();
    assert_ne!(rs1.id, rs2.id);
    assert_eq!(rs1.owner_account, "oauth:cid_gem");
    assert_eq!(rs2.owner_account, "oauth:cid_claude");
}

#[test]
fn verify_only_empty_warns_and_trims_stale_workers_and_memory_timeline() {
    let now = Utc::now();
    // Memory timeline caps to max_entries and strips newlines
    let mut notes = String::new();
    for i in 1..=12 {
        notes = append_memory_timeline(&notes, &format!("sample #{}\nextra", i), now, 10);
    }
    let lines: Vec<&str> = notes.lines().collect();
    assert_eq!(lines.len(), 10);
    assert!(lines[0].contains("sample #3 extra"));
    assert!(lines[9].contains("sample #12 extra"));

    // trim_active_workers drops workers finished >24h ago, keeps running & recent, and truncates long text
    let long_prompt = "字".repeat(400);
    let stale_worker = CliWorkerRecord {
        id: "W-OLD".to_string(),
        workspace: "w".to_string(),
        engine: "claude".to_string(),
        prompt: long_prompt.clone(),
        task_id: String::new(),
        worktree_path: String::new(),
        branch: String::new(),
        status: "completed".to_string(),
        exit_code: Some(0),
        output_tail: long_prompt.clone(),
        preview_url: String::new(),
        created_at: (now - Duration::days(7)).to_rfc3339(),
        finished_at: Some((now - Duration::days(7)).to_rfc3339()),
    };
    let running_worker = CliWorkerRecord {
        id: "W-RUN".to_string(),
        status: "running".to_string(),
        finished_at: None,
        ..stale_worker.clone()
    };
    let trimmed = trim_active_workers(vec![stale_worker, running_worker], now);
    assert_eq!(trimmed.len(), 1);
    assert_eq!(trimmed[0].id, "W-RUN");
    assert!(trimmed[0].prompt.ends_with("... [truncated]"));
    assert!(trimmed[0].output_tail.ends_with("... [truncated]"));

    // verify_only with 0 matched bots emits VERIFY_EMPTY_WARNING and reports unbound_legacy_bot_count
    let dir = tempdir().unwrap();
    let cfg = crate::config::AppConfig::new_default("admin", "tok", dir.path());
    let db = Arc::new(crate::db::Database::open_in_memory().unwrap());
    db.upsert_bot_blueprint(
        None,
        "Legacy Global Bot",
        "pm_guardian",
        "",
        "patrol-only",
        "L1",
        "check",
        "",
        "daily",
        Some(60),
        None,
        Some(3),
        "active",
    )
    .unwrap();
    let state = AppState::new(dir.path().join("config.toml"), cfg, Arc::clone(&db));
    let hb_empty = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: None,
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: Some("oauth:cid_empty"),
            caller_account: Some("oauth:cid_empty"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: true,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_empty.agent_instructions.contains("VERIFY_EMPTY_WARNING"));
    assert_eq!(hb_empty.unbound_legacy_bot_count, 1);
    assert!(hb_empty.needs_attention);
    assert!(hb_empty.due_bots.is_empty());
    assert!(hb_empty.active_workers.is_empty());

    // 5-stage chatroom dispatch lifecycle: user_task -> mail_sent -> received (auto on heartbeat) -> done
    let did = db.next_bot_dispatch_id().unwrap();
    assert_eq!(did, "D-001");
    db.append_bot_dispatch_message(
        &did,
        "flowpic",
        "B-001",
        "研发 Bot",
        "user_task",
        "user",
        "加一个 SVG 导出",
        "pending",
    )
    .unwrap();
    db.append_bot_dispatch_message(
        &did,
        "flowpic",
        "B-001",
        "研发 Bot",
        "mail_sent",
        "system",
        "已发邮件",
        "mail_sent",
    )
    .unwrap();
    assert_eq!(sanitize_ws_wake_token("flowpic"), "McpHomeWake_flowpic");
    assert_eq!(sanitize_ws_wake_token(""), "McpHomeWake_global");
    assert_eq!(
        sanitize_ws_wake_token("my-proj.v2"),
        "McpHomeWake_my_proj_v2"
    );

    // dry_run=true must NOT mutate dispatch status or insert a received bubble
    let hb_dry = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("flowpic"),
            limit: 20,
            peer_client: Some("DryRun"),
            owner_account: None,
            caller_account: None,
            bot_ids: Vec::new(),
            include_global: true,
            verify_only: false,
            dry_run: true,
        },
    )
    .unwrap();
    assert_eq!(hb_dry.pending_dispatches.len(), 1);
    assert_eq!(
        db.list_bot_dispatch_messages(Some("flowpic"), None, 20)
            .unwrap()
            .len(),
        2
    );

    let hb_ws = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("flowpic"),
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: None,
            caller_account: None,
            bot_ids: Vec::new(),
            include_global: true,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_ws.needs_attention);
    assert_eq!(hb_ws.pending_dispatches.len(), 1);
    assert!(hb_ws.agent_instructions.contains("USER_DISPATCH"));
    let msgs = db
        .list_bot_dispatch_messages(Some("flowpic"), None, 20)
        .unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[2].stage, "received");
    db.append_bot_dispatch_message(
        &did,
        "flowpic",
        "B-001",
        "研发 Bot",
        "done",
        "Gemini",
        "已完成 SVG 导出",
        "done",
    )
    .unwrap();
    assert!(db
        .list_pending_bot_dispatches(Some("flowpic"), 20)
        .unwrap()
        .is_empty());

    // Round 4/5 regression tests: __global__ room isolation + cross-account dispatch protection
    let b_proj = db
        .upsert_bot_blueprint(
            None,
            "Flowpic Bot",
            "pm_guardian",
            "flowpic",
            "patrol-only",
            "L1",
            "check",
            "",
            "4h",
            Some(60),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    db.set_bot_owner_account(&b_proj.id, "oauth:cid_a").unwrap();
    // __global__ blueprint query must NOT return project-bound bots
    let global_only_bots = db
        .list_bot_blueprints(None, Some("__global__"), 50)
        .unwrap();
    assert!(global_only_bots.iter().all(|b| b.workspace.is_empty()));

    let did2 = db.next_bot_dispatch_id().unwrap();
    db.append_bot_dispatch_message(
        &did2,
        "flowpic",
        &b_proj.id,
        &b_proj.name,
        "user_task",
        "user",
        "仅限 Account A",
        "pending",
    )
    .unwrap();
    // Global room heartbeat must NOT steal flowpic's pending dispatch
    let hb_global = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("__global__"),
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: Some("oauth:cid_a"),
            caller_account: Some("oauth:cid_a"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_global.pending_dispatches.is_empty());

    // Account B in same workspace must NOT steal Account A's targeted dispatch
    let hb_other_acct = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("flowpic"),
            limit: 20,
            peer_client: Some("Claude"),
            owner_account: Some("oauth:cid_b"),
            caller_account: Some("oauth:cid_b"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    assert!(hb_other_acct.pending_dispatches.is_empty());

    // Account A in flowpic DOES receive its targeted dispatch
    let hb_owner = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("flowpic"),
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: Some("oauth:cid_a"),
            caller_account: Some("oauth:cid_a"),
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
    .unwrap();
    assert_eq!(hb_owner.pending_dispatches.len(), 1);
    assert_eq!(hb_owner.pending_dispatches[0].dispatch_id, did2);

    // Round 8 regression test: clearing Bot workspace back to global via "__global__" sentinel
    let moved_global = db
        .upsert_bot_blueprint(
            Some(&b_proj.id),
            "",
            "",
            "__global__",
            "",
            "",
            "",
            "",
            "",
            None,
            None,
            None,
            "",
        )
        .unwrap();
    assert_eq!(moved_global.workspace, "");
}

#[test]
fn workflow_bot_skips_patrol_and_dispatch_task_id_and_activity_work() {
    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("wf.db")).unwrap();
    let wf_tpl = find_template("workflow-review-fix-commit").unwrap();
    assert_eq!(wf_tpl.bot_kind, "workflow");

    let mut wf_bot = db
        .upsert_bot_blueprint(
            None,
            wf_tpl.name,
            wf_tpl.role,
            "",
            wf_tpl.tool_profile,
            wf_tpl.autonomy_level,
            wf_tpl.default_prompt,
            wf_tpl.notify_condition,
            wf_tpl.cadence_hint,
            Some(0),
            None,
            Some(3),
            "active",
        )
        .unwrap();
    wf_bot = db.set_bot_kind(&wf_bot.id, "workflow").unwrap().unwrap();
    assert_eq!(wf_bot.bot_kind, "workflow");
    assert!(!is_bot_due(&wf_bot, Utc::now()));

    // Dispatch with linked task_id -> subsequent stage messages inherit task_id
    let did = db.next_bot_dispatch_id().unwrap();
    db.append_bot_dispatch_message(
        &did,
        "fav",
        &wf_bot.id,
        &wf_bot.name,
        "user_task",
        "user",
        "fav",
        "pending",
    )
    .unwrap();
    db.set_bot_dispatch_task_id(&did, "TASK-042").unwrap();
    let done_msg = db
        .append_bot_dispatch_message(
            &did,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "done",
            "Gemini",
            "已审查并提交",
            "done",
        )
        .unwrap();
    assert_eq!(done_msg.task_id, "TASK-042");

    // Room latest activity map contains "fav"
    let act = db.latest_dispatch_activity_by_workspace().unwrap();
    assert!(act.contains_key("fav"));

    // Bot-scoped clear deletes only target bot's messages without touching other bots
    let did2 = db.next_bot_dispatch_id().unwrap();
    db.append_bot_dispatch_message(
        &did2,
        "fav",
        "BOT-OTHER",
        "Other Bot",
        "user_task",
        "user",
        "other",
        "pending",
    )
    .unwrap();
    let cleared = db
        .clear_bot_dispatch_messages(None, Some(&wf_bot.id))
        .unwrap();
    assert_eq!(cleared, 2);
    let remaining = db
        .list_bot_dispatch_messages(Some("fav"), None, 50)
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].bot_id, "BOT-OTHER");

    // Heartbeat with pending dispatch to a cross-project workflow bot MUST attach that
    // workflow bot into due_bots so the AI receives its full workflow prompt, while
    // remaining silent when no dispatch is pending.
    let cfg_path = dir.path().join("config.json");
    let cfg = crate::config::AppConfig::new_default("pw", "tok", dir.path());
    let state = AppState::new(cfg_path, cfg, Arc::new(db));
    let did_wf = state.db.next_bot_dispatch_id().unwrap();
    state
        .db
        .append_bot_dispatch_message(
            &did_wf,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "user_task",
            "user",
            "fav",
            "pending",
        )
        .unwrap();
    let hb_with_dispatch = build_bot_heartbeat_scoped(
        &state,
        BotHeartbeatOptions {
            workspace: Some("fav"),
            limit: 20,
            peer_client: Some("Gemini"),
            owner_account: None,
            caller_account: None,
            bot_ids: Vec::new(),
            include_global: true,
            verify_only: false,
            dry_run: true,
        },
    )
    .unwrap();
    assert!(hb_with_dispatch.needs_attention);
    assert!(hb_with_dispatch
        .pending_dispatches
        .iter()
        .any(|d| d.dispatch_id == did_wf && d.bot_id == wf_bot.id));
    assert!(hb_with_dispatch
        .due_bots
        .iter()
        .any(|b| b.id == wf_bot.id && b.bot_kind == "workflow"));

    // Wake email debounce check: once mail_sent is recorded for did_wf, find_recent_inflight_wake_mail hits it
    state
        .db
        .append_bot_dispatch_message(
            &did_wf,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "mail_sent",
            "system",
            "wake sent",
            "mail_sent",
        )
        .unwrap();
    let inflight = state
        .db
        .find_recent_inflight_wake_mail("fav", 25, true)
        .unwrap();
    assert_eq!(inflight.as_deref(), Some(did_wf.as_str()));

    // Cross-workspace workflow debounce: another workspace ("flowpic") should also see the recent workflow mail_sent
    let cross_ws_inflight = state
        .db
        .find_recent_inflight_wake_mail("flowpic", 25, true)
        .unwrap();
    assert_eq!(cross_ws_inflight.as_deref(), Some(did_wf.as_str()));

    // Concurrency guard + queued FIFO promotion check
    state
        .db
        .append_bot_dispatch_message(
            &did_wf,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "received",
            "Gemini",
            "started",
            "received",
        )
        .unwrap();
    assert!(state
        .db
        .find_running_workspace_dispatch("fav")
        .unwrap()
        .is_some());
    let did_q = state.db.next_bot_dispatch_id().unwrap();
    state
        .db
        .append_bot_dispatch_message(
            &did_q,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "user_task",
            "user",
            "queued follow-up",
            "queued",
        )
        .unwrap();
    let promoted = state
        .db
        .promote_next_queued_workspace_dispatch("fav")
        .unwrap()
        .unwrap();
    assert_eq!(promoted.dispatch_id, did_q);
    assert_eq!(promoted.status, "pending");

    // Cancel pending dispatch -> transitions to cancelled and cannot be cancelled twice
    let cancelled = state.db.cancel_bot_dispatch(&did_q).unwrap();
    assert!(cancelled.is_some());
    assert_eq!(cancelled.unwrap().status, "cancelled");
    assert!(state.db.cancel_bot_dispatch(&did_q).unwrap().is_none());

    // Active dispatch counts reflect the still-received dispatch on `fav`
    let (by_ws, by_bot) = state.db.active_dispatch_counts().unwrap();
    assert_eq!(by_ws.get("fav").map(|c| c.running), Some(1));
    assert_eq!(by_bot.get(&wf_bot.id).map(|c| c.running), Some(1));

    // Non-force cancel rejects `received` dispatch, while force=true terminates it and frees concurrency lock
    assert!(state.db.cancel_bot_dispatch(&did_wf).unwrap().is_none());
    let forced = state
        .db
        .cancel_bot_dispatch_with_options(&did_wf, true)
        .unwrap();
    assert!(forced.is_some());
    assert_eq!(forced.unwrap().status, "cancelled");
    assert!(state
        .db
        .find_running_workspace_dispatch("fav")
        .unwrap()
        .is_none());
    let (by_ws_after, _) = state.db.active_dispatch_counts().unwrap();
    assert_eq!(by_ws_after.get("fav").map(|c| c.running).unwrap_or(0), 0);

    // Per-Bot webhook token is deterministic, isolated across bots, and verifies cleanly
    let tok_a = compute_bot_webhook_token("hash_v1", "B-001");
    let tok_a2 = compute_bot_webhook_token("hash_v1", "b-001");
    let tok_b = compute_bot_webhook_token("hash_v1", "B-002");
    assert_eq!(tok_a.len(), 32);
    assert_eq!(tok_a, tok_a2);
    assert_ne!(tok_a, tok_b);
    assert!(verify_bot_webhook_token("hash_v1", "B-001", &tok_a));
    assert!(!verify_bot_webhook_token("hash_v1", "B-001", &tok_b));
    assert!(!verify_bot_webhook_token("hash_v2", "B-001", &tok_a));

    // Parent-Child delegation linkage & depth calculation
    let child_did = state.db.next_bot_dispatch_id().unwrap();
    state
        .db
        .append_bot_dispatch_message(
            &child_did,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "user_task",
            "user",
            "delegated child check",
            "pending",
        )
        .unwrap();
    state
        .db
        .set_bot_dispatch_parent_id(&child_did, &did_wf)
        .unwrap();
    assert_eq!(state.db.dispatch_delegation_depth(&did_wf).unwrap(), 0);
    assert_eq!(state.db.dispatch_delegation_depth(&child_did).unwrap(), 1);
    let children = state.db.list_child_bot_dispatches(&did_wf).unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].dispatch_id, child_did);
    assert_eq!(children[0].parent_dispatch_id, did_wf);
    // `has_inflight_workspace_dispatch` guards against double-promoting queued tasks while `child_did` is pending
    assert!(state.db.has_inflight_workspace_dispatch("fav").unwrap());
}
