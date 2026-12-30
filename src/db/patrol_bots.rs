use super::*;

impl Database {
    // ── Patrol Cards & Reverse Schedule Directives ─────────────────────────────

    fn next_seq_id(conn: &Connection, table: &str, prefix: &str) -> Result<String> {
        let sql = format!("SELECT id FROM {} WHERE id LIKE ?1", table);
        let mut stmt = conn.prepare(&sql)?;
        let pattern = format!("{}-%", prefix);
        let mut max_num: u64 = 0;
        let rows = stmt.query_map(params![pattern], |r| r.get::<_, String>(0))?;
        for r in rows.flatten() {
            if let Some(rest) = r.strip_prefix(&format!("{}-", prefix)) {
                if let Ok(n) = rest.parse::<u64>() {
                    if n > max_num {
                        max_num = n;
                    }
                }
            }
        }
        Ok(format!("{}-{:03}", prefix, max_num + 1))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_patrol_card(
        &self,
        card_id: Option<&str>,
        workspace: &str,
        title: &str,
        check_prompt: &str,
        cadence_hint: &str,
        priority: &str,
        status: &str,
        last_result: Option<&str>,
        mark_checked: bool,
    ) -> Result<PatrolCardRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let id = match card_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(existing) => existing.to_ascii_uppercase(),
            None => Self::next_seq_id(&conn, "patrol_cards", "P")?,
        };
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM patrol_cards WHERE id = ?1",
                params![id],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            let checked_at = if mark_checked {
                Some(now.clone())
            } else {
                None
            };
            conn.execute(
                "UPDATE patrol_cards
                 SET workspace = CASE WHEN ?1 != '' THEN ?1 ELSE workspace END,
                     title = CASE WHEN ?2 != '' THEN ?2 ELSE title END,
                     check_prompt = CASE WHEN ?3 != '' THEN ?3 ELSE check_prompt END,
                     cadence_hint = CASE WHEN ?4 != '' THEN ?4 ELSE cadence_hint END,
                     priority = CASE WHEN ?5 != '' THEN ?5 ELSE priority END,
                     status = CASE WHEN ?6 != '' THEN ?6 ELSE status END,
                     last_result = COALESCE(?7, last_result),
                     last_checked_at = COALESCE(?8, last_checked_at),
                     updated_at = ?9
                 WHERE id = ?10",
                params![
                    workspace,
                    title,
                    check_prompt,
                    cadence_hint,
                    priority,
                    status,
                    last_result,
                    checked_at,
                    now,
                    id
                ],
            )?;
        } else {
            let checked_at = if mark_checked {
                Some(now.clone())
            } else {
                None
            };
            conn.execute(
                "INSERT INTO patrol_cards (id, workspace, title, check_prompt, cadence_hint, priority, status, last_checked_at, last_result, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                params![
                    id,
                    workspace,
                    title,
                    check_prompt,
                    if cadence_hint.is_empty() { "hourly" } else { cadence_hint },
                    if priority.is_empty() { "normal" } else { priority },
                    if status.is_empty() { "active" } else { status },
                    checked_at,
                    last_result,
                    now
                ],
            )?;
        }
        let mut stmt = conn.prepare(
            "SELECT id, workspace, title, check_prompt, cadence_hint, priority, status, last_checked_at, last_result, created_at, updated_at
             FROM patrol_cards WHERE id = ?1",
        )?;
        let rec = stmt.query_row(params![id], map_patrol_card_row)?;
        Ok(rec)
    }

    pub fn list_patrol_cards(
        &self,
        status: Option<&str>,
        workspace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<PatrolCardRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, workspace, title, check_prompt, cadence_hint, priority, status, last_checked_at, last_result, created_at, updated_at FROM patrol_cards WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(st) = status
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            if ws == "__global__" {
                sql.push_str(" AND workspace = ''");
            } else {
                binds.push(ws.to_string());
                sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
            }
        }
        sql.push_str(&format!(" ORDER BY updated_at DESC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(param_refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_patrol_card_row(r)?);
        }
        Ok(out)
    }

    pub fn delete_patrol_card(&self, id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute("DELETE FROM patrol_cards WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    pub fn create_schedule_directive(
        &self,
        action: &str,
        target_schedule: &str,
        cron: &str,
        trigger_description: &str,
        query_override: &str,
        reason: &str,
    ) -> Result<ScheduleDirectiveRecord> {
        self.create_schedule_directive_scoped(
            action,
            target_schedule,
            cron,
            trigger_description,
            query_override,
            reason,
            "",
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_schedule_directive_scoped(
        &self,
        action: &str,
        target_schedule: &str,
        cron: &str,
        trigger_description: &str,
        query_override: &str,
        reason: &str,
        owner_account: &str,
        bot_id: &str,
    ) -> Result<ScheduleDirectiveRecord> {
        let now = Utc::now().to_rfc3339();
        let owner = owner_account.trim();
        let bid = bot_id.trim().to_ascii_uppercase();
        let conn = self.write_conn();
        // Deduplicate identical pending directives (same owner_account + bot_id + action + target_schedule + cron)
        let existing_pending: Option<String> = conn
            .query_row(
                "SELECT id FROM schedule_directives
                 WHERE status = 'pending' AND owner_account = ?1 AND bot_id = ?2 AND action = ?3 AND lower(target_schedule) = lower(?4) AND cron = ?5
                 ORDER BY created_at DESC LIMIT 1",
                params![owner, bid, action, target_schedule, cron],
                |r| r.get(0),
            )
            .ok();
        let id = if let Some(eid) = existing_pending {
            conn.execute(
                "UPDATE schedule_directives
                 SET trigger_description = CASE WHEN ?1 != '' THEN ?1 ELSE trigger_description END,
                     query_override = CASE WHEN ?2 != '' THEN ?2 ELSE query_override END,
                     reason = CASE WHEN ?3 != '' THEN ?3 ELSE reason END,
                     created_at = ?4
                 WHERE id = ?5",
                params![trigger_description, query_override, reason, now, eid],
            )?;
            eid
        } else {
            let new_id = Self::next_seq_id(&conn, "schedule_directives", "D")?;
            conn.execute(
                "INSERT INTO schedule_directives (id, action, target_schedule, cron, trigger_description, query_override, reason, status, created_at, owner_account, bot_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8, ?9, ?10)",
                params![
                    new_id,
                    action,
                    target_schedule,
                    cron,
                    trigger_description,
                    query_override,
                    reason,
                    now,
                    owner,
                    bid
                ],
            )?;
            new_id
        };
        let mut stmt = conn.prepare(
            "SELECT id, action, target_schedule, cron, trigger_description, query_override, reason, status, ack_note, created_at, acked_at, owner_account, bot_id
             FROM schedule_directives WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![id], map_schedule_directive_row)?)
    }

    pub fn list_schedule_directives(
        &self,
        status: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ScheduleDirectiveRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, action, target_schedule, cron, trigger_description, query_override, reason, status, ack_note, created_at, acked_at, owner_account, bot_id FROM schedule_directives WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(st) = status
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        sql.push_str(&format!(" ORDER BY created_at DESC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(param_refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_schedule_directive_row(r)?);
        }
        Ok(out)
    }

    pub fn ack_schedule_directive(
        &self,
        id: &str,
        status: &str,
        ack_note: &str,
    ) -> Result<Option<ScheduleDirectiveRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE schedule_directives SET status = ?1, ack_note = ?2, acked_at = ?3 WHERE id = ?4",
            params![status, ack_note, now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare(
            "SELECT id, action, target_schedule, cron, trigger_description, query_override, reason, status, ack_note, created_at, acked_at, owner_account, bot_id
             FROM schedule_directives WHERE id = ?1",
        )?;
        Ok(Some(
            stmt.query_row(params![id], map_schedule_directive_row)?,
        ))
    }

    pub fn delete_schedule_directive(&self, id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute("DELETE FROM schedule_directives WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    // ── Remote Peer Schedule Registry & Heartbeat Meta ────────────────────────

    pub fn record_bot_heartbeat_meta(&self, peer_client: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let peer = peer_client.trim();
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO bot_heartbeat_meta (id, last_heartbeat_at, last_peer_client, total_heartbeats)
             VALUES (1, ?1, ?2, 1)
             ON CONFLICT(id) DO UPDATE SET
               last_heartbeat_at = excluded.last_heartbeat_at,
               last_peer_client = CASE WHEN excluded.last_peer_client != '' THEN excluded.last_peer_client ELSE bot_heartbeat_meta.last_peer_client END,
               total_heartbeats = bot_heartbeat_meta.total_heartbeats + 1",
            params![now, peer],
        )?;
        Ok(())
    }

    pub fn get_bot_heartbeat_meta(&self) -> Result<BotHeartbeatMeta> {
        let conn = self.write_conn();
        let res = conn.query_row(
            "SELECT last_heartbeat_at, last_peer_client, total_heartbeats FROM bot_heartbeat_meta WHERE id = 1",
            [],
            |r| {
                let ts: String = r.get(0)?;
                Ok(BotHeartbeatMeta {
                    last_heartbeat_at: if ts.trim().is_empty() { None } else { Some(ts) },
                    last_peer_client: r.get(1)?,
                    total_heartbeats: r.get(2)?,
                })
            },
        );
        match res {
            Ok(m) => Ok(m),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(BotHeartbeatMeta::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn record_bot_account_heartbeat(
        &self,
        owner_account: &str,
        peer_client: &str,
        caller_account: &str,
        bot_ids: &str,
        verify_status: &str,
        verify_note: &str,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let key = if owner_account.trim().is_empty() {
            "__global__"
        } else {
            owner_account.trim()
        };
        let peer = peer_client.trim();
        let caller = caller_account.trim();
        let bids = bot_ids.trim();
        let vst = if verify_status.trim().is_empty() {
            "ok"
        } else {
            verify_status.trim()
        };
        let vnote = verify_note.trim();
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO bot_account_heartbeats
               (owner_account, last_heartbeat_at, last_peer_client, last_caller_account, last_bot_ids, last_verify_status, last_verify_note, total_heartbeats, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?2)
             ON CONFLICT(owner_account) DO UPDATE SET
               last_heartbeat_at = excluded.last_heartbeat_at,
               last_peer_client = CASE WHEN excluded.last_peer_client != '' THEN excluded.last_peer_client ELSE bot_account_heartbeats.last_peer_client END,
               last_caller_account = CASE WHEN excluded.last_caller_account != '' THEN excluded.last_caller_account ELSE bot_account_heartbeats.last_caller_account END,
               last_bot_ids = excluded.last_bot_ids,
               last_verify_status = excluded.last_verify_status,
               last_verify_note = excluded.last_verify_note,
               total_heartbeats = bot_account_heartbeats.total_heartbeats + 1,
               updated_at = excluded.updated_at",
            params![key, now, peer, caller, bids, vst, vnote],
        )?;
        Ok(())
    }

    pub fn list_bot_account_heartbeats(
        &self,
        limit: usize,
    ) -> Result<Vec<BotAccountHeartbeatRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut stmt = conn.prepare(
            "SELECT owner_account, last_heartbeat_at, last_peer_client, last_caller_account, last_bot_ids, last_verify_status, last_verify_note, total_heartbeats, updated_at
             FROM bot_account_heartbeats ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![lim])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let ts: String = r.get(1)?;
            out.push(BotAccountHeartbeatRecord {
                owner_account: r.get(0)?,
                last_heartbeat_at: if ts.trim().is_empty() { None } else { Some(ts) },
                last_peer_client: r.get(2)?,
                last_caller_account: r.get(3)?,
                last_bot_ids: r.get(4)?,
                last_verify_status: r.get(5)?,
                last_verify_note: r.get(6)?,
                total_heartbeats: r.get(7)?,
                updated_at: r.get(8)?,
            });
        }
        Ok(out)
    }

    #[allow(dead_code)]
    pub fn upsert_remote_schedule(
        &self,
        peer_client: &str,
        remote_id: &str,
        name: &str,
        cadence: &str,
        status: &str,
        notes: &str,
    ) -> Result<RemoteScheduleRecord> {
        self.upsert_remote_schedule_scoped(
            peer_client,
            remote_id,
            name,
            cadence,
            status,
            notes,
            "",
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_remote_schedule_scoped(
        &self,
        peer_client: &str,
        remote_id: &str,
        name: &str,
        cadence: &str,
        status: &str,
        notes: &str,
        owner_account: &str,
        bot_ids: &str,
    ) -> Result<RemoteScheduleRecord> {
        let now = Utc::now().to_rfc3339();
        let peer = if peer_client.trim().is_empty() {
            "Web AI"
        } else {
            peer_client.trim()
        };
        let rid = remote_id.trim();
        let nm = name.trim();
        let cad = cadence.trim();
        let st = if status.trim().is_empty() {
            "active"
        } else {
            status.trim()
        };
        let nt = notes.trim();
        let owner = owner_account.trim();
        let bids = bot_ids.trim();
        let conn = self.write_conn();

        let existing_id: Option<String> = if !rid.is_empty() {
            conn.query_row(
                "SELECT id FROM remote_schedules WHERE remote_id = ?1 AND owner_account = ?2 LIMIT 1",
                params![rid, owner],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                conn.query_row(
                    "SELECT id FROM remote_schedules WHERE owner_account = ?1 AND lower(peer_client) = lower(?2) AND lower(name) = lower(?3) LIMIT 1",
                    params![owner, peer, nm],
                    |r| r.get(0),
                )
                .ok()
            })
        } else {
            conn.query_row(
                "SELECT id FROM remote_schedules WHERE owner_account = ?1 AND lower(peer_client) = lower(?2) AND lower(name) = lower(?3) LIMIT 1",
                params![owner, peer, nm],
                |r| r.get(0),
            )
            .ok()
        };

        let target_id = if let Some(eid) = existing_id {
            conn.execute(
                "UPDATE remote_schedules SET
                   peer_client = ?1,
                   remote_id = CASE WHEN ?2 != '' THEN ?2 ELSE remote_id END,
                   name = CASE WHEN ?3 != '' THEN ?3 ELSE name END,
                   cadence = CASE WHEN ?4 != '' THEN ?4 ELSE cadence END,
                   status = ?5,
                   notes = CASE WHEN ?6 != '' THEN ?6 ELSE notes END,
                   owner_account = CASE WHEN ?7 != '' THEN ?7 ELSE owner_account END,
                   bot_ids = CASE WHEN ?8 != '' THEN ?8 ELSE bot_ids END,
                   last_synced_at = ?9,
                   updated_at = ?9
                 WHERE id = ?10",
                params![peer, rid, nm, cad, st, nt, owner, bids, now, eid],
            )?;
            eid
        } else {
            let new_id = Self::next_seq_id(&conn, "remote_schedules", "S")?;
            conn.execute(
                "INSERT INTO remote_schedules (id, peer_client, remote_id, name, cadence, status, notes, last_synced_at, created_at, updated_at, owner_account, bot_ids)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?8, ?9, ?10)",
                params![new_id, peer, rid, nm, cad, st, nt, now, owner, bids],
            )?;
            new_id
        };

        let mut stmt = conn.prepare(
            "SELECT id, peer_client, remote_id, name, cadence, status, notes, last_synced_at, created_at, updated_at, owner_account, bot_ids
             FROM remote_schedules WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![target_id], map_remote_schedule_row)?)
    }

    pub fn list_remote_schedules(&self, limit: usize) -> Result<Vec<RemoteScheduleRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut stmt = conn.prepare(
            "SELECT id, peer_client, remote_id, name, cadence, status, notes, last_synced_at, created_at, updated_at, owner_account, bot_ids
             FROM remote_schedules ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![lim])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_remote_schedule_row(r)?);
        }
        Ok(out)
    }

    pub fn delete_remote_schedule(&self, id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute("DELETE FROM remote_schedules WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    // ── Headless CLI Workers ──────────────────────────────────────────────────

    pub fn create_cli_worker(
        &self,
        workspace: &str,
        engine: &str,
        prompt: &str,
        task_id: &str,
        worktree_path: &str,
        branch: &str,
    ) -> Result<CliWorkerRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let id = Self::next_seq_id(&conn, "cli_workers", "W")?;
        conn.execute(
            "INSERT INTO cli_workers (id, workspace, engine, prompt, task_id, worktree_path, branch, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'running', ?8)",
            params![id, workspace, engine, prompt, task_id, worktree_path, branch, now],
        )?;
        let mut stmt = conn.prepare(
            "SELECT id, workspace, engine, prompt, task_id, worktree_path, branch, status, exit_code, output_tail, preview_url, created_at, finished_at
             FROM cli_workers WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![id], map_cli_worker_row)?)
    }

    pub fn finish_cli_worker(
        &self,
        id: &str,
        status: &str,
        exit_code: Option<i32>,
        output_tail: &str,
        preview_url: &str,
    ) -> Result<Option<CliWorkerRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE cli_workers SET status = ?1, exit_code = ?2, output_tail = ?3, preview_url = ?4, finished_at = ?5 WHERE id = ?6",
            params![status, exit_code, output_tail, preview_url, now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare(
            "SELECT id, workspace, engine, prompt, task_id, worktree_path, branch, status, exit_code, output_tail, preview_url, created_at, finished_at
             FROM cli_workers WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_cli_worker_row)?))
    }

    pub fn get_cli_worker(&self, id: &str) -> Result<Option<CliWorkerRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, workspace, engine, prompt, task_id, worktree_path, branch, status, exit_code, output_tail, preview_url, created_at, finished_at
             FROM cli_workers WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(r) = rows.next()? {
            Ok(Some(map_cli_worker_row(r)?))
        } else {
            Ok(None)
        }
    }

    pub fn list_cli_workers(
        &self,
        workspace: Option<&str>,
        status: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CliWorkerRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, workspace, engine, prompt, task_id, worktree_path, branch, status, exit_code, output_tail, preview_url, created_at, finished_at FROM cli_workers WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            binds.push(ws.to_string());
            sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
        }
        if let Some(st) = status
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        sql.push_str(&format!(" ORDER BY created_at DESC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(param_refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_cli_worker_row(r)?);
        }
        Ok(out)
    }

    // ── Bot Blueprints (builtin:bot-factory plugin) ───────────────────────────

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_bot_blueprint(
        &self,
        bot_id: Option<&str>,
        name: &str,
        role: &str,
        workspace: &str,
        tool_profile: &str,
        autonomy_level: &str,
        prompt: &str,
        notify_condition: &str,
        cadence_hint: &str,
        cooldown_mins: Option<i64>,
        memory_notes: Option<&str>,
        max_failures: Option<i64>,
        status: &str,
    ) -> Result<BotBlueprintRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let id = match bot_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(existing) => existing.to_ascii_uppercase(),
            None => Self::next_seq_id(&conn, "bot_blueprints", "B")?,
        };
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM bot_blueprints WHERE id = ?1",
                params![id],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            let reset_fail: i64 = if status == "active" { 0 } else { -1 };
            conn.execute(
                "UPDATE bot_blueprints
                 SET name = CASE WHEN ?1 != '' THEN ?1 ELSE name END,
                     role = CASE WHEN ?2 != '' THEN ?2 ELSE role END,
                     workspace = CASE WHEN ?3 = '__global__' THEN '' WHEN ?3 != '' THEN ?3 ELSE workspace END,
                     tool_profile = CASE WHEN ?4 != '' THEN ?4 ELSE tool_profile END,
                     autonomy_level = CASE WHEN ?5 != '' THEN ?5 ELSE autonomy_level END,
                     prompt = CASE WHEN ?6 != '' THEN ?6 ELSE prompt END,
                     notify_condition = CASE WHEN ?7 != '' THEN ?7 ELSE notify_condition END,
                     cadence_hint = CASE WHEN ?8 != '' THEN ?8 ELSE cadence_hint END,
                     cooldown_mins = COALESCE(?9, cooldown_mins),
                     memory_notes = COALESCE(?10, memory_notes),
                     max_failures = COALESCE(?11, max_failures),
                     status = CASE WHEN ?12 != '' THEN ?12 ELSE status END,
                     consecutive_failures = CASE WHEN ?13 = 0 THEN 0 ELSE consecutive_failures END,
                     updated_at = ?14
                 WHERE id = ?15",
                params![
                    name,
                    role,
                    workspace,
                    tool_profile,
                    autonomy_level,
                    prompt,
                    notify_condition,
                    cadence_hint,
                    cooldown_mins,
                    memory_notes,
                    max_failures,
                    status,
                    reset_fail,
                    now,
                    id
                ],
            )?;
        } else {
            conn.execute(
                "INSERT INTO bot_blueprints (
                    id, name, role, workspace, tool_profile, autonomy_level, prompt,
                    notify_condition, cadence_hint, cooldown_mins, memory_notes,
                    consecutive_failures, max_failures, status, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?14, ?14)",
                params![
                    id,
                    name,
                    if role.is_empty() { "custom" } else { role },
                    if workspace == "__global__" {
                        ""
                    } else {
                        workspace
                    },
                    if tool_profile.is_empty() {
                        "patrol-only"
                    } else {
                        tool_profile
                    },
                    if autonomy_level.is_empty() {
                        "L1"
                    } else {
                        autonomy_level
                    },
                    prompt,
                    notify_condition,
                    if cadence_hint.is_empty() {
                        "every 4 hours"
                    } else {
                        cadence_hint
                    },
                    cooldown_mins.unwrap_or(60).clamp(0, 10080),
                    memory_notes.unwrap_or(""),
                    max_failures.unwrap_or(3).clamp(1, 20),
                    if status.is_empty() { "active" } else { status },
                    now
                ],
            )?;
        }
        let mut stmt = conn.prepare(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![id], map_bot_blueprint_row)?)
    }

    #[allow(dead_code)]
    pub fn get_bot_blueprint(&self, id: &str) -> Result<Option<BotBlueprintRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(r) = rows.next()? {
            Ok(Some(map_bot_blueprint_row(r)?))
        } else {
            Ok(None)
        }
    }

    pub fn list_bot_blueprints(
        &self,
        status: Option<&str>,
        workspace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BotBlueprintRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind FROM bot_blueprints WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(st) = status
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            if ws == "__global__" {
                sql.push_str(" AND workspace = ''");
            } else {
                binds.push(ws.to_string());
                sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
            }
        }
        sql.push_str(&format!(" ORDER BY updated_at DESC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(param_refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_bot_blueprint_row(r)?);
        }
        Ok(out)
    }

    pub fn record_bot_blueprint_run(
        &self,
        id: &str,
        outcome: &str,
        summary: &str,
        memory_notes: Option<&str>,
    ) -> Result<Option<(BotBlueprintRecord, bool)>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let current: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT consecutive_failures, max_failures, status FROM bot_blueprints WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        let Some((cur_fail, max_fail, cur_status)) = current else {
            return Ok(None);
        };
        let (next_fail, next_status, tripped_now) = if outcome == "failed" {
            let nf = cur_fail + 1;
            if nf >= max_fail.max(1) {
                (nf, "tripped".to_string(), cur_status != "tripped")
            } else {
                (nf, cur_status, false)
            }
        } else {
            (0, cur_status, false)
        };
        conn.execute(
            "UPDATE bot_blueprints
             SET consecutive_failures = ?1,
                 status = ?2,
                 last_run_at = ?3,
                 last_outcome = ?4,
                 last_summary = ?5,
                 memory_notes = COALESCE(?6, memory_notes),
                 updated_at = ?3
             WHERE id = ?7",
            params![
                next_fail,
                next_status,
                now,
                outcome,
                summary,
                memory_notes,
                id
            ],
        )?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        let rec = stmt.query_row(params![id], map_bot_blueprint_row)?;
        Ok(Some((rec, tripped_now)))
    }

    /// Update incremental patrol state (`watermark`, `active_window_hours`, `pending_publish`) on a Bot Blueprint.
    pub fn update_bot_blueprint_patrol_state(
        &self,
        id: &str,
        watermark: Option<&str>,
        active_window_hours: Option<i64>,
        pending_publish: Option<&str>,
    ) -> Result<Option<BotBlueprintRecord>> {
        const MAX_BOT_PENDING_PUBLISH_BYTES: usize = 16 * 1024;
        if let Some(pp) = pending_publish {
            if pp.len() > MAX_BOT_PENDING_PUBLISH_BYTES {
                anyhow::bail!(
                    "PENDING_PUBLISH_TOO_LARGE: payload is {} bytes (max {} bytes); stage a compact summary/table instead of raw diffs",
                    pp.len(),
                    MAX_BOT_PENDING_PUBLISH_BYTES
                );
            }
        }
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let clamped_win = active_window_hours.map(|h| h.clamp(0, 24 * 365));
        let n = conn.execute(
            "UPDATE bot_blueprints
             SET watermark = COALESCE(?1, watermark),
                 active_window_hours = COALESCE(?2, active_window_hours),
                 pending_publish = COALESCE(?3, pending_publish),
                 updated_at = ?4
             WHERE id = ?5",
            params![watermark, clamped_win, pending_publish, now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn set_bot_owner_account(
        &self,
        id: &str,
        owner_account: &str,
    ) -> Result<Option<BotBlueprintRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE bot_blueprints SET owner_account = ?1, updated_at = ?2 WHERE id = ?3",
            params![owner_account.trim(), now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn set_bot_workspace(
        &self,
        id: &str,
        workspace: &str,
    ) -> Result<Option<BotBlueprintRecord>> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE bot_blueprints SET workspace = ?1, updated_at = ?2 WHERE id = ?3",
            params![workspace.trim(), now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn set_bot_kind(&self, id: &str, bot_kind: &str) -> Result<Option<BotBlueprintRecord>> {
        let norm = match bot_kind.trim().to_ascii_lowercase().as_str() {
            "workflow" => "workflow",
            _ => "patrol",
        };
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE bot_blueprints SET bot_kind = ?1, updated_at = ?2 WHERE id = ?3",
            params![norm, now, id],
        )?;
        if n == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account, bot_kind
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn delete_bot_blueprint(&self, id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute("DELETE FROM bot_blueprints WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }
}

fn map_bot_blueprint_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotBlueprintRecord> {
    let role: String = row.get(2)?;
    let raw_kind: String = row.get(23).unwrap_or_default();
    let bot_kind = if raw_kind.trim().is_empty() {
        if role.starts_with("workflow") {
            "workflow".to_string()
        } else {
            "patrol".to_string()
        }
    } else {
        raw_kind
    };
    Ok(BotBlueprintRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        role,
        workspace: row.get(3)?,
        tool_profile: row.get(4)?,
        autonomy_level: row.get(5)?,
        prompt: row.get(6)?,
        notify_condition: row.get(7)?,
        cadence_hint: row.get(8)?,
        cooldown_mins: row.get(9)?,
        memory_notes: row.get(10)?,
        consecutive_failures: row.get(11)?,
        max_failures: row.get(12)?,
        status: row.get(13)?,
        last_run_at: row.get(14)?,
        last_outcome: row.get(15)?,
        last_summary: row.get(16)?,
        watermark: row.get(17)?,
        active_window_hours: row.get(18)?,
        pending_publish: row.get(19)?,
        created_at: row.get(20)?,
        updated_at: row.get(21)?,
        owner_account: row.get(22).unwrap_or_default(),
        bot_kind,
    })
}

fn map_patrol_card_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PatrolCardRecord> {
    Ok(PatrolCardRecord {
        id: row.get(0)?,
        workspace: row.get(1)?,
        title: row.get(2)?,
        check_prompt: row.get(3)?,
        cadence_hint: row.get(4)?,
        priority: row.get(5)?,
        status: row.get(6)?,
        last_checked_at: row.get(7)?,
        last_result: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn map_schedule_directive_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<ScheduleDirectiveRecord> {
    Ok(ScheduleDirectiveRecord {
        id: row.get(0)?,
        action: row.get(1)?,
        target_schedule: row.get(2)?,
        cron: row.get(3)?,
        trigger_description: row.get(4)?,
        query_override: row.get(5)?,
        reason: row.get(6)?,
        status: row.get(7)?,
        ack_note: row.get(8)?,
        created_at: row.get(9)?,
        acked_at: row.get(10)?,
        owner_account: row.get(11).unwrap_or_default(),
        bot_id: row.get(12).unwrap_or_default(),
    })
}

fn map_remote_schedule_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RemoteScheduleRecord> {
    Ok(RemoteScheduleRecord {
        id: row.get(0)?,
        peer_client: row.get(1)?,
        remote_id: row.get(2)?,
        name: row.get(3)?,
        cadence: row.get(4)?,
        status: row.get(5)?,
        notes: row.get(6)?,
        last_synced_at: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        owner_account: row.get(10).unwrap_or_default(),
        bot_ids: row.get(11).unwrap_or_default(),
    })
}

fn map_cli_worker_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CliWorkerRecord> {
    Ok(CliWorkerRecord {
        id: row.get(0)?,
        workspace: row.get(1)?,
        engine: row.get(2)?,
        prompt: row.get(3)?,
        task_id: row.get(4)?,
        worktree_path: row.get(5)?,
        branch: row.get(6)?,
        status: row.get(7)?,
        exit_code: row.get(8)?,
        output_tail: row.get(9)?,
        preview_url: row.get(10)?,
        created_at: row.get(11)?,
        finished_at: row.get(12)?,
    })
}

fn map_bot_dispatch_message_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<BotDispatchMessageRecord> {
    Ok(BotDispatchMessageRecord {
        id: row.get(0)?,
        dispatch_id: row.get(1)?,
        workspace: row.get(2)?,
        bot_id: row.get(3)?,
        bot_name: row.get(4)?,
        stage: row.get(5)?,
        sender: row.get(6)?,
        content: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
        task_id: row.get(10).unwrap_or_default(),
        parent_dispatch_id: row.get(11).unwrap_or_default(),
    })
}

impl Database {
    pub fn next_bot_dispatch_id(&self) -> Result<String> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT dispatch_id FROM bot_dispatch_messages WHERE dispatch_id LIKE 'D-%'",
        )?;
        let mut max_num: u64 = 0;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for r in rows.flatten() {
            if let Some(rest) = r.strip_prefix("D-") {
                if let Ok(n) = rest.parse::<u64>() {
                    if n > max_num {
                        max_num = n;
                    }
                }
            }
        }
        Ok(format!("D-{:03}", max_num + 1))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_bot_dispatch_message(
        &self,
        dispatch_id: &str,
        workspace: &str,
        bot_id: &str,
        bot_name: &str,
        stage: &str,
        sender: &str,
        content: &str,
        status: &str,
    ) -> Result<BotDispatchMessageRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        // Inherit existing task_id & parent_dispatch_id for this dispatch_id if already linked
        let inherited_task_id: String = conn
            .query_row(
                "SELECT task_id FROM bot_dispatch_messages WHERE dispatch_id = ?1 AND task_id != '' ORDER BY id ASC LIMIT 1",
                params![dispatch_id.trim()],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default();
        let inherited_parent_id: String = conn
            .query_row(
                "SELECT parent_dispatch_id FROM bot_dispatch_messages WHERE dispatch_id = ?1 AND parent_dispatch_id != '' ORDER BY id ASC LIMIT 1",
                params![dispatch_id.trim()],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default();
        conn.execute(
            "INSERT INTO bot_dispatch_messages (dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, task_id, parent_dispatch_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                dispatch_id.trim(),
                workspace.trim(),
                bot_id.trim(),
                bot_name.trim(),
                stage.trim(),
                sender.trim(),
                content.trim(),
                status.trim(),
                inherited_task_id,
                inherited_parent_id,
                now
            ],
        )?;
        let row_id = conn.last_insert_rowid();
        // Sync latest status onto the root user_task row for fast pending queries
        conn.execute(
            "UPDATE bot_dispatch_messages SET status = ?1 WHERE dispatch_id = ?2 AND stage = 'user_task'",
            params![status.trim(), dispatch_id.trim()],
        )?;
        let mut stmt = conn.prepare(
            "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
             FROM bot_dispatch_messages WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![row_id], map_bot_dispatch_message_row)?)
    }

    pub fn set_bot_dispatch_task_id(&self, dispatch_id: &str, task_id: &str) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "UPDATE bot_dispatch_messages SET task_id = ?1 WHERE UPPER(dispatch_id) = ?2",
            params![task_id.trim(), dispatch_id.trim().to_ascii_uppercase()],
        )?;
        Ok(())
    }

    pub fn set_bot_dispatch_parent_id(
        &self,
        dispatch_id: &str,
        parent_dispatch_id: &str,
    ) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "UPDATE bot_dispatch_messages SET parent_dispatch_id = ?1 WHERE UPPER(dispatch_id) = ?2",
            params![
                parent_dispatch_id.trim().to_ascii_uppercase(),
                dispatch_id.trim().to_ascii_uppercase()
            ],
        )?;
        Ok(())
    }

    pub fn list_child_bot_dispatches(
        &self,
        parent_dispatch_id: &str,
    ) -> Result<Vec<BotDispatchMessageRecord>> {
        let pid = parent_dispatch_id.trim().to_ascii_uppercase();
        if pid.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
             FROM bot_dispatch_messages
             WHERE UPPER(parent_dispatch_id) = ?1 AND stage = 'user_task'
             ORDER BY id ASC",
        )?;
        let mut rows = stmt.query(params![pid])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_bot_dispatch_message_row(r)?);
        }
        Ok(out)
    }

    pub fn dispatch_delegation_depth(&self, dispatch_id: &str) -> Result<usize> {
        let mut cur = dispatch_id.trim().to_ascii_uppercase();
        let mut depth = 0usize;
        let conn = self.write_conn();
        while !cur.is_empty() && depth < 10 {
            let parent: String = conn
                .query_row(
                    "SELECT parent_dispatch_id FROM bot_dispatch_messages WHERE UPPER(dispatch_id) = ?1 AND stage = 'user_task' ORDER BY id ASC LIMIT 1",
                    params![cur],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default();
            let p_clean = parent.trim().to_ascii_uppercase();
            if p_clean.is_empty() || p_clean == cur {
                break;
            }
            depth += 1;
            cur = p_clean;
        }
        Ok(depth)
    }

    pub fn latest_dispatch_activity_by_workspace(
        &self,
    ) -> Result<std::collections::HashMap<String, String>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT workspace, MAX(created_at) FROM bot_dispatch_messages GROUP BY workspace",
        )?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows.flatten() {
            let key = if r.0.trim().is_empty() {
                "__global__".to_string()
            } else {
                r.0
            };
            map.insert(key, r.1);
        }
        Ok(map)
    }

    pub fn list_bot_dispatch_messages(
        &self,
        workspace: Option<&str>,
        bot_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BotDispatchMessageRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
             FROM bot_dispatch_messages WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(ws) = workspace {
            let trimmed = ws.trim();
            if trimmed == "__global__" {
                sql.push_str(" AND workspace = ''");
            } else if !trimmed.is_empty() && trimmed != "*" {
                binds.push(trimmed.to_string());
                sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
            }
        }
        if let Some(bid) = bot_id.map(str::trim).filter(|s| !s.is_empty()) {
            binds.push(bid.to_ascii_uppercase());
            sql.push_str(&format!(" AND UPPER(bot_id) = ?{}", binds.len()));
        }
        sql.push_str(&format!(" ORDER BY id DESC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_bot_dispatch_message_row(r)?);
        }
        out.reverse();
        Ok(out)
    }

    pub fn get_bot_dispatch_root(
        &self,
        dispatch_id: &str,
    ) -> Result<Option<BotDispatchMessageRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
             FROM bot_dispatch_messages
             WHERE UPPER(dispatch_id) = ?1 AND stage = 'user_task'
             ORDER BY id ASC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![dispatch_id.trim().to_ascii_uppercase()])?;
        if let Some(r) = rows.next()? {
            Ok(Some(map_bot_dispatch_message_row(r)?))
        } else {
            Ok(None)
        }
    }

    pub fn clear_bot_dispatch_messages(
        &self,
        workspace: Option<&str>,
        bot_id: Option<&str>,
    ) -> Result<usize> {
        let conn = self.write_conn();
        if let Some(bid) = bot_id.map(str::trim).filter(|s| !s.is_empty()) {
            let n = conn.execute(
                "DELETE FROM bot_dispatch_messages WHERE UPPER(bot_id) = ?1",
                params![bid.to_ascii_uppercase()],
            )?;
            return Ok(n);
        }
        let n = match workspace.map(str::trim) {
            Some("__global__") => {
                conn.execute("DELETE FROM bot_dispatch_messages WHERE workspace = ''", [])?
            }
            Some(ws) if !ws.is_empty() && ws != "*" => conn.execute(
                "DELETE FROM bot_dispatch_messages WHERE workspace = ?1",
                params![ws],
            )?,
            _ => conn.execute("DELETE FROM bot_dispatch_messages", [])?,
        };
        Ok(n)
    }

    pub fn list_pending_bot_dispatches(
        &self,
        workspace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BotDispatchMessageRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 50) as i64;
        let mut sql = String::from(
            "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
             FROM bot_dispatch_messages
             WHERE stage = 'user_task' AND status IN ('pending', 'mail_sent', 'received', 'working')",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            if ws == "__global__" {
                sql.push_str(" AND workspace = ''");
            } else {
                binds.push(ws.to_string());
                sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
            }
        }
        sql.push_str(&format!(" ORDER BY id ASC LIMIT {}", lim));
        let mut stmt = conn.prepare(&sql)?;
        let refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_bot_dispatch_message_row(r)?);
        }
        Ok(out)
    }

    pub fn find_running_workspace_dispatch(
        &self,
        workspace: &str,
    ) -> Result<Option<BotDispatchMessageRecord>> {
        let ws = workspace.trim();
        if ws.is_empty() || ws == "__global__" {
            return Ok(None);
        }
        // Only treat a task as actively running if its latest activity is within 30 minutes,
        // preventing abandoned/disconnected sessions from deadlocking future dispatches forever.
        let active_cutoff = (Utc::now() - chrono::Duration::minutes(30)).to_rfc3339();
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT r.id, r.dispatch_id, r.workspace, r.bot_id, r.bot_name, r.stage, r.sender, r.content, r.status, r.created_at, r.task_id, r.parent_dispatch_id
             FROM bot_dispatch_messages r
             WHERE r.workspace = ?1
               AND r.stage = 'user_task'
               AND r.status IN ('received', 'working')
               AND EXISTS (
                 SELECT 1 FROM bot_dispatch_messages m
                 WHERE m.dispatch_id = r.dispatch_id AND m.created_at >= ?2
               )
             ORDER BY r.id ASC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![ws, active_cutoff])?;
        if let Some(r) = rows.next()? {
            Ok(Some(map_bot_dispatch_message_row(r)?))
        } else {
            Ok(None)
        }
    }

    /// Check whether the workspace already has an active or recently-pending (`pending` / `mail_sent` / `received` / `working`)
    /// dispatch within the 30-minute window, preventing the watchdog from double-promoting queued dispatches.
    pub fn has_inflight_workspace_dispatch(&self, workspace: &str) -> Result<bool> {
        let ws = workspace.trim();
        if ws.is_empty() || ws == "__global__" {
            return Ok(false);
        }
        let active_cutoff = (Utc::now() - chrono::Duration::minutes(30)).to_rfc3339();
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT 1
             FROM bot_dispatch_messages r
             WHERE r.workspace = ?1
               AND r.stage = 'user_task'
               AND r.status IN ('pending', 'mail_sent', 'received', 'working')
               AND EXISTS (
                 SELECT 1 FROM bot_dispatch_messages m
                 WHERE m.dispatch_id = r.dispatch_id AND m.created_at >= ?2
               )
             LIMIT 1",
        )?;
        let mut rows = stmt.query(params![ws, active_cutoff])?;
        Ok(rows.next()?.is_some())
    }

    pub fn promote_next_queued_workspace_dispatch(
        &self,
        workspace: &str,
    ) -> Result<Option<BotDispatchMessageRecord>> {
        let ws = workspace.trim();
        if ws.is_empty() || ws == "__global__" {
            return Ok(None);
        }
        let conn = self.write_conn();
        let next_opt = {
            let mut stmt = conn.prepare(
                "SELECT id, dispatch_id, workspace, bot_id, bot_name, stage, sender, content, status, created_at, task_id, parent_dispatch_id
                 FROM bot_dispatch_messages
                 WHERE workspace = ?1 AND stage = 'user_task' AND status = 'queued'
                 ORDER BY id ASC LIMIT 1",
            )?;
            let mut rows = stmt.query(params![ws])?;
            if let Some(r) = rows.next()? {
                Some(map_bot_dispatch_message_row(r)?)
            } else {
                None
            }
        };
        if let Some(mut rec) = next_opt {
            conn.execute(
                "UPDATE bot_dispatch_messages SET status = 'pending' WHERE dispatch_id = ?1 AND stage = 'user_task'",
                params![rec.dispatch_id],
            )?;
            rec.status = "pending".to_string();
            Ok(Some(rec))
        } else {
            Ok(None)
        }
    }

    /// Check if a wake email (`stage = 'mail_sent'`) was already sent for the same workspace
    /// (or global channel) within `within_secs` seconds and its root task is still unacknowledged.
    /// Used to coalesce rapid consecutive dispatches and avoid Gmail/Gemini trigger rate-limiting.
    pub fn find_recent_inflight_wake_mail(
        &self,
        workspace: &str,
        within_secs: i64,
        include_global_channel: bool,
    ) -> Result<Option<String>> {
        let cutoff = (Utc::now() - chrono::Duration::seconds(within_secs.max(1))).to_rfc3339();
        let ws = workspace.trim();
        let conn = self.write_conn();
        let sql = if include_global_channel {
            "SELECT m.dispatch_id
             FROM bot_dispatch_messages m
             JOIN bot_dispatch_messages root
               ON root.dispatch_id = m.dispatch_id AND root.stage = 'user_task'
             LEFT JOIN bot_blueprints b
               ON UPPER(b.id) = UPPER(m.bot_id)
             WHERE m.stage = 'mail_sent'
               AND m.created_at >= ?2
               AND root.status IN ('pending', 'mail_sent')
               AND (m.workspace = ?1 OR m.workspace = '' OR b.bot_kind = 'workflow')
             ORDER BY m.id DESC
             LIMIT 1"
        } else {
            "SELECT m.dispatch_id
             FROM bot_dispatch_messages m
             JOIN bot_dispatch_messages root
               ON root.dispatch_id = m.dispatch_id AND root.stage = 'user_task'
             WHERE m.stage = 'mail_sent'
               AND m.workspace = ?1
               AND m.created_at >= ?2
               AND root.status IN ('pending', 'mail_sent')
             ORDER BY m.id DESC
             LIMIT 1"
        };
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query(params![ws, cutoff])?;
        if let Some(r) = rows.next()? {
            Ok(Some(r.get::<_, String>(0)?))
        } else {
            Ok(None)
        }
    }

    /// Return distinct non-empty workspaces that currently have `queued` dispatches.
    pub fn list_queued_dispatch_workspaces(&self) -> Result<Vec<String>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT workspace FROM bot_dispatch_messages
             WHERE stage = 'user_task' AND status = 'queued' AND workspace != ''",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().collect())
    }

    /// Aggregate currently active (non-terminal) `user_task` dispatches by workspace and by bot_id.
    pub fn active_dispatch_counts(
        &self,
    ) -> Result<(
        std::collections::HashMap<String, ActiveDispatchCount>,
        std::collections::HashMap<String, ActiveDispatchCount>,
    )> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT workspace, bot_id, status FROM bot_dispatch_messages
             WHERE stage = 'user_task'
               AND status IN ('pending', 'mail_sent', 'queued', 'received', 'working')",
        )?;
        let mut by_ws: std::collections::HashMap<String, ActiveDispatchCount> =
            std::collections::HashMap::new();
        let mut by_bot: std::collections::HashMap<String, ActiveDispatchCount> =
            std::collections::HashMap::new();
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows.flatten() {
            let (ws_raw, bot_raw, status) = row;
            let ws_key = if ws_raw.trim().is_empty() {
                "__global__".to_string()
            } else {
                ws_raw.trim().to_string()
            };
            let ws_entry = by_ws.entry(ws_key).or_default();
            match status.as_str() {
                "received" | "working" => ws_entry.running += 1,
                "pending" | "mail_sent" => ws_entry.waiting += 1,
                "queued" => ws_entry.queued += 1,
                _ => {}
            }
            let bot_key = bot_raw.trim().to_string();
            if !bot_key.is_empty() {
                let bot_entry = by_bot.entry(bot_key).or_default();
                match status.as_str() {
                    "received" | "working" => bot_entry.running += 1,
                    "pending" | "mail_sent" => bot_entry.waiting += 1,
                    "queued" => bot_entry.queued += 1,
                    _ => {}
                }
            }
        }
        Ok((by_ws, by_bot))
    }

    /// Cancel a pending/mail_sent/queued dispatch so Gemini will no longer claim it.
    /// Returns the cancelled root record if cancellable, or None if not found / already terminal.
    #[allow(dead_code)]
    pub fn cancel_bot_dispatch(
        &self,
        dispatch_id: &str,
    ) -> Result<Option<BotDispatchMessageRecord>> {
        self.cancel_bot_dispatch_with_options(dispatch_id, false)
    }

    /// Cancel a dispatch; when `force` is true, also allows forcefully terminating a stuck
    /// `received` or `working` dispatch so the workspace concurrency lock can be released immediately.
    pub fn cancel_bot_dispatch_with_options(
        &self,
        dispatch_id: &str,
        force: bool,
    ) -> Result<Option<BotDispatchMessageRecord>> {
        let did = dispatch_id.trim().to_ascii_uppercase();
        if did.is_empty() {
            return Ok(None);
        }
        let Some(root) = self.get_bot_dispatch_root(&did)? else {
            return Ok(None);
        };
        let allowed = if force {
            matches!(
                root.status.as_str(),
                "pending" | "mail_sent" | "queued" | "received" | "working"
            )
        } else {
            matches!(root.status.as_str(), "pending" | "mail_sent" | "queued")
        };
        if !allowed {
            return Ok(None);
        }
        let note = if matches!(root.status.as_str(), "received" | "working") {
            format!("用户已强制终止执行中任务 {}，已释放并发锁", did)
        } else {
            format!("用户已手动取消待执行任务 {}", did)
        };
        let rec = self.append_bot_dispatch_message(
            &did,
            &root.workspace,
            &root.bot_id,
            &root.bot_name,
            "cancelled",
            "user",
            &note,
            "cancelled",
        )?;
        Ok(Some(rec))
    }
}
