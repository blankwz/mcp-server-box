use super::*;

impl Database {
    pub fn upsert_orchestrator_thread(&self, thread: &OrchestratorThreadRecord) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO orchestrator_threads
                (id, session_key, magpie_session, workspace, task_id, role, model, title, messages_json, turn_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                model = excluded.model,
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE orchestrator_threads.title END,
                messages_json = excluded.messages_json,
                turn_count = excluded.turn_count,
                updated_at = excluded.updated_at",
            params![
                thread.id,
                thread.session_key,
                thread.magpie_session,
                thread.workspace,
                thread.task_id,
                thread.role,
                thread.model,
                thread.title,
                thread.messages_json,
                thread.turn_count,
                thread.created_at,
                thread.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_orchestrator_thread(
        &self,
        thread_id: &str,
    ) -> Result<Option<OrchestratorThreadRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, session_key, magpie_session, workspace, task_id, role, model, title, messages_json, turn_count, created_at, updated_at
             FROM orchestrator_threads WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![thread_id])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(OrchestratorThreadRecord {
                id: row.get(0)?,
                session_key: row.get(1)?,
                magpie_session: row.get(2)?,
                workspace: row.get(3)?,
                task_id: row.get(4)?,
                role: row.get(5)?,
                model: row.get(6)?,
                title: row.get(7)?,
                messages_json: row.get(8)?,
                turn_count: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            }));
        }
        Ok(None)
    }

    pub fn list_chat_threads(&self, limit: usize) -> Result<Vec<OrchestratorThreadRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 100) as i64;
        let mut stmt = conn.prepare(
            "SELECT id, session_key, magpie_session, workspace, task_id, role, model, title, messages_json, turn_count, created_at, updated_at
             FROM orchestrator_threads
             WHERE role LIKE 'chat-%'
             ORDER BY updated_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![lim], |row| {
            Ok(OrchestratorThreadRecord {
                id: row.get(0)?,
                session_key: row.get(1)?,
                magpie_session: row.get(2)?,
                workspace: row.get(3)?,
                task_id: row.get(4)?,
                role: row.get(5)?,
                model: row.get(6)?,
                title: row.get(7)?,
                messages_json: row.get(8)?,
                turn_count: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn rename_orchestrator_thread(&self, thread_id: &str, title: &str) -> Result<bool> {
        let conn = self.write_conn();
        let changed = conn.execute(
            "UPDATE orchestrator_threads SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![thread_id, title.trim(), Utc::now().to_rfc3339()],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_orchestrator_thread(&self, thread_id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let changed = conn.execute(
            "DELETE FROM orchestrator_threads WHERE id = ?1",
            params![thread_id],
        )?;
        Ok(changed > 0)
    }

    pub fn insert_orchestrator_call(&self, rec: &OrchestratorCallRecord) -> Result<i64> {
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO orchestrator_calls
                (timestamp, session_key, thread_id, magpie_session, workspace, task_id, source_agent, role, model, provider,
                 input_tokens, output_tokens, cache_read, cache_write, cache_write_1h, reasoning_tokens,
                 cache_unknown, cost_usd, duration_ms, status, error_message, prompt_preview, response_preview)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)",
            params![
                rec.timestamp,
                rec.session_key,
                rec.thread_id,
                rec.magpie_session,
                rec.workspace,
                rec.task_id,
                rec.source_agent,
                rec.role,
                rec.model,
                rec.provider,
                rec.input_tokens as i64,
                rec.output_tokens as i64,
                rec.cache_read as i64,
                rec.cache_write as i64,
                rec.cache_write_1h as i64,
                rec.reasoning_tokens as i64,
                if rec.cache_unknown { 1i64 } else { 0i64 },
                rec.cost_usd,
                rec.duration_ms,
                rec.status,
                rec.error_message,
                rec.prompt_preview,
                rec.response_preview,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn get_session_budget_usage(&self, session_key: &str) -> Result<(u32, u64)> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT COUNT(*),
                    COALESCE(SUM(input_tokens + output_tokens + cache_read + cache_write), 0)
             FROM orchestrator_calls
             WHERE session_key = ?1",
        )?;
        let (calls, tokens): (i64, i64) =
            stmt.query_row(params![session_key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok((calls.max(0) as u32, tokens.max(0) as u64))
    }

    fn row_to_call(row: &rusqlite::Row<'_>) -> rusqlite::Result<OrchestratorCallRecord> {
        let input = row.get::<_, i64>(11)?.max(0) as u64;
        let output = row.get::<_, i64>(12)?.max(0) as u64;
        let cache_read = row.get::<_, i64>(13)?.max(0) as u64;
        let cache_write = row.get::<_, i64>(14)?.max(0) as u64;
        let cache_write_1h = row.get::<_, i64>(15)?.max(0) as u64;
        let reasoning = row.get::<_, i64>(16)?.max(0) as u64;
        let cache_unknown = row.get::<_, i64>(17)? != 0;
        let prompt_den = input.saturating_add(cache_read).saturating_add(cache_write);
        let hit_rate = if !cache_unknown && prompt_den > 0 {
            Some(cache_read as f64 / prompt_den as f64)
        } else {
            None
        };
        Ok(OrchestratorCallRecord {
            id: row.get(0)?,
            timestamp: row.get(1)?,
            session_key: row.get(2)?,
            thread_id: row.get(3)?,
            magpie_session: row.get(4)?,
            workspace: row.get(5)?,
            task_id: row.get(6)?,
            source_agent: row.get(7)?,
            role: row.get(8)?,
            model: row.get(9)?,
            provider: row.get(10)?,
            input_tokens: input,
            output_tokens: output,
            cache_read,
            cache_write,
            cache_write_1h,
            reasoning_tokens: reasoning,
            cache_unknown,
            cost_usd: row.get(18)?,
            duration_ms: row.get(19)?,
            status: row.get(20)?,
            error_message: row.get(21)?,
            prompt_preview: row.get(22)?,
            response_preview: row.get(23)?,
            hit_rate,
            all_tokens: input
                .saturating_add(output)
                .saturating_add(cache_read)
                .saturating_add(cache_write),
            no_cache_tokens: input.saturating_add(output),
        })
    }

    pub fn list_orchestrator_calls(
        &self,
        workspace: Option<&str>,
        model: Option<&str>,
        session_key: Option<&str>,
        since_iso: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<OrchestratorCallRecord>, usize)> {
        let conn = self.write_conn();
        let mut where_sql = String::from(" WHERE 1=1");
        let mut bind_vals: Vec<String> = Vec::new();
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            bind_vals.push(ws.to_string());
            where_sql.push_str(&format!(" AND workspace = ?{}", bind_vals.len()));
        }
        if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
            bind_vals.push(m.to_string());
            where_sql.push_str(&format!(" AND model = ?{}", bind_vals.len()));
        }
        if let Some(sk) = session_key.map(str::trim).filter(|s| !s.is_empty()) {
            bind_vals.push(sk.to_string());
            where_sql.push_str(&format!(" AND session_key = ?{}", bind_vals.len()));
        }
        if let Some(since) = since_iso.map(str::trim).filter(|s| !s.is_empty()) {
            bind_vals.push(since.to_string());
            where_sql.push_str(&format!(" AND timestamp >= ?{}", bind_vals.len()));
        }

        let params_refs: Vec<&dyn rusqlite::ToSql> = bind_vals
            .iter()
            .map(|s| s as &dyn rusqlite::ToSql)
            .collect();

        let count_sql = format!("SELECT COUNT(*) FROM orchestrator_calls{}", where_sql);
        let total: i64 = conn.query_row(&count_sql, params_refs.as_slice(), |r| r.get(0))?;

        let lim = limit.clamp(1, 2000) as i64;
        let off = offset as i64;
        let query_sql = format!(
            "SELECT id, timestamp, session_key, thread_id, magpie_session, workspace, task_id, source_agent, role, model, provider,
                    input_tokens, output_tokens, cache_read, cache_write, cache_write_1h, reasoning_tokens,
                    cache_unknown, cost_usd, duration_ms, status, error_message, prompt_preview, response_preview
             FROM orchestrator_calls{} ORDER BY id DESC LIMIT {} OFFSET {}",
            where_sql, lim, off
        );
        let mut stmt = conn.prepare(&query_sql)?;
        let rows = stmt.query_map(params_refs.as_slice(), Self::row_to_call)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok((out, total.max(0) as usize))
    }

    pub fn list_mcp_sessions(
        &self,
        workspace: Option<&str>,
        keyword: Option<&str>,
        since_iso: Option<&str>,
        with_cache: bool,
        sort_by: &str,
        limit: usize,
    ) -> Result<Vec<McpSessionSummary>> {
        use std::collections::{BTreeMap, BTreeSet};

        let conn = self.read_conn();
        let ws_filter = workspace.map(str::trim).filter(|s| !s.is_empty());
        let since_filter = since_iso.map(str::trim).filter(|s| !s.is_empty());
        let ws_param = ws_filter.unwrap_or("");
        let since_param = since_filter.unwrap_or("");

        struct Acc {
            title: String,
            workspace: String,
            task_id: String,
            source_agent: String,
            thread_ids: BTreeSet<String>,
            conversation_count: u64,
            est_conv_tokens: u64,
            models: BTreeSet<String>,
            totals: TokenTotals,
            first_at: String,
            last_at: String,
        }
        let mut map: BTreeMap<String, Acc> = BTreeMap::new();

        fn touch<'a>(
            map: &'a mut BTreeMap<String, Acc>,
            sk: &str,
            ts: &str,
            ws: &str,
            tid: &str,
            agent: &str,
        ) -> &'a mut Acc {
            let entry = map.entry(sk.to_string()).or_insert_with(|| Acc {
                title: String::new(),
                workspace: ws.to_string(),
                task_id: tid.to_string(),
                source_agent: agent.to_string(),
                thread_ids: BTreeSet::new(),
                conversation_count: 0,
                est_conv_tokens: 0,
                models: BTreeSet::new(),
                totals: TokenTotals::default(),
                first_at: ts.to_string(),
                last_at: ts.to_string(),
            });
            if entry.workspace.is_empty() && !ws.is_empty() {
                entry.workspace = ws.to_string();
            }
            if entry.task_id.is_empty() && !tid.is_empty() {
                entry.task_id = tid.to_string();
            }
            if entry.source_agent.is_empty() && !agent.is_empty() {
                entry.source_agent = agent.to_string();
            }
            if !ts.is_empty() {
                if entry.first_at.is_empty() || ts < entry.first_at.as_str() {
                    entry.first_at = ts.to_string();
                }
                if entry.last_at.is_empty() || ts > entry.last_at.as_str() {
                    entry.last_at = ts.to_string();
                }
            }
            entry
        }

        // 1. Fold orchestrator_calls (Magpie worker calls initiated via MCP)
        {
            let mut stmt = conn.prepare_cached(
                "SELECT session_key, thread_id, timestamp, workspace, task_id, source_agent, model,
                        input_tokens, output_tokens, cache_read, cache_write, cache_write_1h, reasoning_tokens,
                        cache_unknown, cost_usd, status, prompt_preview
                 FROM orchestrator_calls
                 WHERE session_key != ''
                   AND (?1 = '' OR workspace = ?1)
                   AND (?2 = '' OR timestamp >= ?2)
                 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map(params![ws_param, since_param], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?.max(0) as u64,
                    r.get::<_, i64>(8)?.max(0) as u64,
                    r.get::<_, i64>(9)?.max(0) as u64,
                    r.get::<_, i64>(10)?.max(0) as u64,
                    r.get::<_, i64>(11)?.max(0) as u64,
                    r.get::<_, i64>(12)?.max(0) as u64,
                    r.get::<_, i64>(13)? != 0,
                    r.get::<_, f64>(14)?,
                    r.get::<_, String>(15)?,
                    r.get::<_, String>(16)?,
                ))
            })?;
            for r in rows {
                let (
                    sk,
                    tid,
                    ts,
                    ws,
                    task_id,
                    agent,
                    model,
                    inp,
                    out,
                    cr,
                    cw,
                    cw1h,
                    reas,
                    cu,
                    cost,
                    status,
                    preview,
                ) = r?;
                if sk.trim().is_empty() {
                    continue;
                }
                if let Some(wf) = ws_filter {
                    if ws != wf {
                        continue;
                    }
                }
                if let Some(sf) = since_filter {
                    if ts.as_str() < sf {
                        continue;
                    }
                }
                let acc = touch(&mut map, &sk, &ts, &ws, &task_id, &agent);
                if !tid.is_empty() {
                    acc.thread_ids.insert(tid);
                }
                if !model.is_empty() {
                    acc.models.insert(model);
                }
                if acc.title.is_empty() && !preview.trim().is_empty() {
                    acc.title = preview.trim().to_string();
                }
                acc.totals
                    .add_call(inp, out, cr, cw, cw1h, reas, cu, cost, status != "ok");
            }
        }

        // 2. Fold agent_conversations (remote MCP commander turns)
        {
            let mut stmt = conn.prepare_cached(
                "SELECT session_key, timestamp, workspace, task_id, source_agent, direction, summary, content
                 FROM agent_conversations
                 WHERE session_key != ''
                   AND (?1 = '' OR workspace = ?1)
                   AND (?2 = '' OR timestamp >= ?2)
                 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map(params![ws_param, since_param], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })?;
            for r in rows {
                let (sk, ts, ws, task_id, agent, dir, summary, content) = r?;
                if let Some(wf) = ws_filter {
                    if ws != wf {
                        continue;
                    }
                }
                if let Some(sf) = since_filter {
                    if ts.as_str() < sf {
                        continue;
                    }
                }
                let acc = touch(&mut map, &sk, &ts, &ws, &task_id, &agent);
                acc.conversation_count += 1;
                acc.est_conv_tokens = acc
                    .est_conv_tokens
                    .saturating_add(estimate_text_tokens(&content));
                if dir == "user_input" && !summary.trim().is_empty() && acc.title.is_empty() {
                    acc.title = summary.trim().to_string();
                }
            }
        }

        let kw = keyword
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let needs_metrics_for_sort = sort_by == "tokens";
        let mut out: Vec<(McpSessionSummary, u64)> = map
            .into_iter()
            .filter_map(|(sk, acc)| {
                let title = if !acc.title.is_empty() {
                    acc.title
                } else if !acc.workspace.is_empty() {
                    format!("{} ({})", acc.workspace, sk)
                } else {
                    sk.clone()
                };
                if let Some(ref k) = kw {
                    let hay = format!(
                        "{} {} {} {} {}",
                        sk,
                        title,
                        acc.workspace,
                        acc.source_agent,
                        acc.models.iter().cloned().collect::<Vec<_>>().join(" ")
                    )
                    .to_lowercase();
                    if !hay.contains(k) {
                        return None;
                    }
                }
                let (mcp_tool_calls, mcp_tool_duration_ms, eff_payload, est_mcp_tokens) =
                    if needs_metrics_for_sort && acc.totals.calls == 0 {
                        let (calls, dur, payload, fallback) = Self::query_session_audit_metrics(
                            &conn,
                            &acc.workspace,
                            &acc.first_at,
                            &acc.last_at,
                        );
                        let eff = if payload > 0 { payload } else { fallback };
                        let est = acc.est_conv_tokens.saturating_add(eff.div_ceil(4));
                        (calls, dur, eff, est)
                    } else {
                        (0, 0, 0, acc.est_conv_tokens)
                    };
                Some((
                    McpSessionSummary {
                        session_key: sk,
                        title,
                        workspace: acc.workspace,
                        task_id: acc.task_id,
                        source_agent: if acc.source_agent.is_empty() {
                            "MCP".to_string()
                        } else {
                            acc.source_agent
                        },
                        thread_count: acc.thread_ids.len() as u64,
                        conversation_count: acc.conversation_count,
                        models: acc.models.into_iter().collect(),
                        totals: acc.totals,
                        mcp_tool_calls,
                        mcp_tool_duration_ms,
                        mcp_payload_bytes: eff_payload,
                        est_mcp_tokens,
                        first_at: acc.first_at,
                        last_at: acc.last_at,
                    },
                    acc.est_conv_tokens,
                ))
            })
            .collect();

        match sort_by {
            "tokens" => out.sort_by(|(a, _), (b, _)| {
                let ta = if a.totals.calls > 0 {
                    if with_cache {
                        a.totals.all_tokens
                    } else {
                        a.totals.no_cache_tokens
                    }
                } else {
                    a.est_mcp_tokens
                };
                let tb = if b.totals.calls > 0 {
                    if with_cache {
                        b.totals.all_tokens
                    } else {
                        b.totals.no_cache_tokens
                    }
                } else {
                    b.est_mcp_tokens
                };
                tb.cmp(&ta).then_with(|| b.last_at.cmp(&a.last_at))
            }),
            "cost" => out.sort_by(|(a, _), (b, _)| {
                b.totals
                    .cost_usd
                    .partial_cmp(&a.totals.cost_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.last_at.cmp(&a.last_at))
            }),
            "hit_rate" => out.sort_by(|(a, _), (b, _)| {
                let ha = a.totals.hit_rate.unwrap_or(-1.0);
                let hb = b.totals.hit_rate.unwrap_or(-1.0);
                hb.partial_cmp(&ha)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.last_at.cmp(&a.last_at))
            }),
            _ => out.sort_by(|(a, _), (b, _)| b.last_at.cmp(&a.last_at)),
        }

        out.truncate(limit.clamp(1, 500));
        let mut final_out = Vec::with_capacity(out.len());
        for (mut item, est_conv_tokens) in out {
            if !(needs_metrics_for_sort && item.totals.calls == 0) {
                let (calls, dur, payload, fallback) = Self::query_session_audit_metrics(
                    &conn,
                    &item.workspace,
                    &item.first_at,
                    &item.last_at,
                );
                let eff = if payload > 0 { payload } else { fallback };
                item.mcp_tool_calls = calls;
                item.mcp_tool_duration_ms = dur;
                item.mcp_payload_bytes = eff;
                item.est_mcp_tokens = est_conv_tokens.saturating_add(eff.div_ceil(4));
            }
            final_out.push(item);
        }
        Ok(final_out)
    }

    pub fn get_mcp_session_detail(&self, session_key: &str) -> Result<Option<McpSessionDetail>> {
        use std::collections::BTreeSet;

        let conn = self.write_conn();
        let mut conv_stmt = conn.prepare(
            "SELECT id, timestamp, workspace, source_agent, token_name, session_key, direction, summary, content, task_mode, task_id
             FROM agent_conversations WHERE session_key = ?1 ORDER BY id ASC",
        )?;
        let conversations = conv_stmt
            .query_map(params![session_key], |row| {
                Ok(AgentConversationRecord {
                    id: row.get(0)?,
                    timestamp: row.get(1)?,
                    workspace: row.get(2)?,
                    source_agent: row.get(3)?,
                    token_name: row.get(4)?,
                    session_key: row.get(5)?,
                    direction: row.get(6)?,
                    summary: row.get(7)?,
                    content: row.get(8)?,
                    task_mode: row.get(9)?,
                    task_id: row.get(10)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut th_stmt = conn.prepare(
            "SELECT id, session_key, magpie_session, workspace, task_id, role, model, title, messages_json, turn_count, created_at, updated_at
             FROM orchestrator_threads WHERE session_key = ?1 ORDER BY updated_at DESC",
        )?;
        let threads = th_stmt
            .query_map(params![session_key], |row| {
                Ok(OrchestratorThreadRecord {
                    id: row.get(0)?,
                    session_key: row.get(1)?,
                    magpie_session: row.get(2)?,
                    workspace: row.get(3)?,
                    task_id: row.get(4)?,
                    role: row.get(5)?,
                    model: row.get(6)?,
                    title: row.get(7)?,
                    messages_json: row.get(8)?,
                    turn_count: row.get(9)?,
                    created_at: row.get(10)?,
                    updated_at: row.get(11)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut call_stmt = conn.prepare(
            "SELECT id, timestamp, session_key, thread_id, magpie_session, workspace, task_id, source_agent, role, model, provider,
                    input_tokens, output_tokens, cache_read, cache_write, cache_write_1h, reasoning_tokens,
                    cache_unknown, cost_usd, duration_ms, status, error_message, prompt_preview, response_preview
             FROM orchestrator_calls WHERE session_key = ?1 ORDER BY id DESC",
        )?;
        let calls = call_stmt
            .query_map(params![session_key], Self::row_to_call)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        if conversations.is_empty() && threads.is_empty() && calls.is_empty() {
            return Ok(None);
        }

        let mut workspace = String::new();
        let mut task_id = String::new();
        let mut source_agent = String::new();
        let mut title = String::new();
        let mut first_at = String::new();
        let mut last_at = String::new();
        let mut models: BTreeSet<String> = BTreeSet::new();
        let mut thread_ids: BTreeSet<String> = BTreeSet::new();
        let mut totals = TokenTotals::default();

        for th in &threads {
            thread_ids.insert(th.id.clone());
            if workspace.is_empty() && !th.workspace.is_empty() {
                workspace = th.workspace.clone();
            }
            if task_id.is_empty() && !th.task_id.is_empty() {
                task_id = th.task_id.clone();
            }
            if title.is_empty() && !th.title.trim().is_empty() {
                title = th.title.trim().to_string();
            }
            if !th.model.is_empty() {
                models.insert(th.model.clone());
            }
        }
        for c in calls.iter().rev() {
            if !c.thread_id.is_empty() {
                thread_ids.insert(c.thread_id.clone());
            }
            if workspace.is_empty() && !c.workspace.is_empty() {
                workspace = c.workspace.clone();
            }
            if task_id.is_empty() && !c.task_id.is_empty() {
                task_id = c.task_id.clone();
            }
            if source_agent.is_empty() && !c.source_agent.is_empty() {
                source_agent = c.source_agent.clone();
            }
            if title.is_empty() && !c.prompt_preview.trim().is_empty() {
                title = c.prompt_preview.trim().to_string();
            }
            if !c.model.is_empty() {
                models.insert(c.model.clone());
            }
            if first_at.is_empty() || c.timestamp < first_at {
                first_at = c.timestamp.clone();
            }
            if last_at.is_empty() || c.timestamp > last_at {
                last_at = c.timestamp.clone();
            }
            totals.add_call(
                c.input_tokens,
                c.output_tokens,
                c.cache_read,
                c.cache_write,
                c.cache_write_1h,
                c.reasoning_tokens,
                c.cache_unknown,
                c.cost_usd,
                c.status != "ok",
            );
        }
        let mut est_conv_tokens = 0u64;
        for conv in &conversations {
            est_conv_tokens = est_conv_tokens.saturating_add(estimate_text_tokens(&conv.content));
            if workspace.is_empty() && !conv.workspace.is_empty() {
                workspace = conv.workspace.clone();
            }
            if task_id.is_empty() && !conv.task_id.is_empty() {
                task_id = conv.task_id.clone();
            }
            if source_agent.is_empty() && !conv.source_agent.is_empty() {
                source_agent = conv.source_agent.clone();
            }
            if conv.direction == "user_input" && title.is_empty() && !conv.summary.trim().is_empty()
            {
                title = conv.summary.trim().to_string();
            }
            if first_at.is_empty() || conv.timestamp < first_at {
                first_at = conv.timestamp.clone();
            }
            if last_at.is_empty() || conv.timestamp > last_at {
                last_at = conv.timestamp.clone();
            }
        }
        if title.is_empty() {
            title = if !workspace.is_empty() {
                format!("{} ({})", workspace, session_key)
            } else {
                session_key.to_string()
            };
        }

        let (mcp_tool_calls, mcp_tool_duration_ms, mcp_payload_bytes, fallback_bytes) =
            Self::query_session_audit_metrics(&conn, &workspace, &first_at, &last_at);
        let eff_payload = if mcp_payload_bytes > 0 {
            mcp_payload_bytes
        } else {
            fallback_bytes
        };
        let est_mcp_tokens = est_conv_tokens.saturating_add((eff_payload.saturating_add(3)) / 4);

        let summary = McpSessionSummary {
            session_key: session_key.to_string(),
            title,
            workspace,
            task_id,
            source_agent: if source_agent.is_empty() {
                "MCP".to_string()
            } else {
                source_agent
            },
            thread_count: thread_ids.len() as u64,
            conversation_count: conversations.len() as u64,
            models: models.into_iter().collect(),
            totals,
            mcp_tool_calls,
            mcp_tool_duration_ms,
            mcp_payload_bytes: eff_payload,
            est_mcp_tokens,
            first_at,
            last_at,
        };

        Ok(Some(McpSessionDetail {
            summary,
            conversations,
            threads,
            calls,
        }))
    }

    fn query_session_audit_metrics(
        conn: &Connection,
        workspace: &str,
        first_at: &str,
        last_at: &str,
    ) -> (u64, u64, u64, u64) {
        if first_at.trim().is_empty() || last_at.trim().is_empty() {
            return (0, 0, 0, 0);
        }
        let pad = chrono::Duration::seconds(120);
        let start_iso = chrono::DateTime::parse_from_rfc3339(first_at)
            .map(|dt| (dt.with_timezone(&Utc) - pad).to_rfc3339())
            .unwrap_or_else(|_| first_at.to_string());
        let end_iso = chrono::DateTime::parse_from_rfc3339(last_at)
            .map(|dt| (dt.with_timezone(&Utc) + pad).to_rfc3339())
            .unwrap_or_else(|_| last_at.to_string());

        let ws = workspace.trim();
        let res: rusqlite::Result<(i64, i64, i64, i64)> = if ws.is_empty() {
            conn.query_row(
                "SELECT COUNT(*),
                        COALESCE(SUM(duration_ms), 0),
                        COALESCE(SUM(req_bytes + resp_bytes), 0),
                        COALESCE(SUM(LENGTH(args_summary)), 0)
                 FROM audit_logs
                 WHERE tool_name != 'agent_log' AND timestamp >= ?1 AND timestamp <= ?2",
                params![start_iso, end_iso],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
        } else {
            conn.query_row(
                "SELECT COUNT(*),
                        COALESCE(SUM(duration_ms), 0),
                        COALESCE(SUM(req_bytes + resp_bytes), 0),
                        COALESCE(SUM(LENGTH(args_summary)), 0)
                 FROM audit_logs
                 WHERE tool_name != 'agent_log'
                   AND (workspace = ?1 OR workspace = '')
                   AND timestamp >= ?2 AND timestamp <= ?3",
                params![ws, start_iso, end_iso],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
        };
        match res {
            Ok((cnt, dur, payload, fallback)) => (
                cnt.max(0) as u64,
                dur.max(0) as u64,
                payload.max(0) as u64,
                fallback.max(0) as u64,
            ),
            Err(_) => (0, 0, 0, 0),
        }
    }

    pub fn delete_mcp_session(&self, session_key: &str) -> Result<(usize, usize, usize)> {
        let conn = self.write_conn();
        let c1 = conn.execute(
            "DELETE FROM orchestrator_calls WHERE session_key = ?1",
            params![session_key],
        )?;
        let c2 = conn.execute(
            "DELETE FROM orchestrator_threads WHERE session_key = ?1",
            params![session_key],
        )?;
        let c3 = conn.execute(
            "DELETE FROM agent_conversations WHERE session_key = ?1",
            params![session_key],
        )?;
        Ok((c1, c2, c3))
    }

    pub fn get_usage_overview(
        &self,
        workspace: Option<&str>,
        since_iso: Option<&str>,
        with_cache: bool,
    ) -> Result<UsageOverview> {
        use std::collections::{BTreeMap, BTreeSet};

        let mut totals = TokenTotals::default();
        let mut by_model_map: BTreeMap<String, (String, TokenTotals)> = BTreeMap::new();
        let mut daily_map: BTreeMap<String, TokenTotals> = BTreeMap::new();
        let mut thread_ids: BTreeSet<String> = BTreeSet::new();

        // Stream all matching orchestrator_calls without artificial 2000-row truncation
        {
            let conn = self.write_conn();
            let mut sql = String::from(
                "SELECT timestamp, thread_id, model, provider,
                        input_tokens, output_tokens, cache_read, cache_write, cache_write_1h, reasoning_tokens,
                        cache_unknown, cost_usd, status
                 FROM orchestrator_calls WHERE 1=1",
            );
            let mut bind_vals: Vec<String> = Vec::new();
            if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
                bind_vals.push(ws.to_string());
                sql.push_str(&format!(" AND workspace = ?{}", bind_vals.len()));
            }
            if let Some(since) = since_iso.map(str::trim).filter(|s| !s.is_empty()) {
                bind_vals.push(since.to_string());
                sql.push_str(&format!(" AND timestamp >= ?{}", bind_vals.len()));
            }
            let params_refs: Vec<&dyn rusqlite::ToSql> = bind_vals
                .iter()
                .map(|s| s as &dyn rusqlite::ToSql)
                .collect();
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_refs.as_slice(), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?.max(0) as u64,
                    r.get::<_, i64>(5)?.max(0) as u64,
                    r.get::<_, i64>(6)?.max(0) as u64,
                    r.get::<_, i64>(7)?.max(0) as u64,
                    r.get::<_, i64>(8)?.max(0) as u64,
                    r.get::<_, i64>(9)?.max(0) as u64,
                    r.get::<_, i64>(10)? != 0,
                    r.get::<_, f64>(11)?,
                    r.get::<_, String>(12)?,
                ))
            })?;
            for r in rows {
                let (ts, tid, model, provider, inp, out, cr, cw, cw1h, reas, cu, cost, status) = r?;
                let is_err = status != "ok";
                totals.add_call(inp, out, cr, cw, cw1h, reas, cu, cost, is_err);
                if !tid.is_empty() {
                    thread_ids.insert(tid);
                }
                let entry = by_model_map
                    .entry(model)
                    .or_insert_with(|| (provider, TokenTotals::default()));
                entry
                    .1
                    .add_call(inp, out, cr, cw, cw1h, reas, cu, cost, is_err);
                let day = ts.get(0..10).unwrap_or("unknown").to_string();
                daily_map
                    .entry(day)
                    .or_default()
                    .add_call(inp, out, cr, cw, cw1h, reas, cu, cost, is_err);
            }
        }

        let mut by_model: Vec<ModelUsageRow> = by_model_map
            .into_iter()
            .map(|(model, (provider, totals))| ModelUsageRow {
                model,
                provider,
                totals,
            })
            .collect();
        by_model.sort_by(|a, b| {
            let ta = if with_cache {
                a.totals.all_tokens
            } else {
                a.totals.no_cache_tokens
            };
            let tb = if with_cache {
                b.totals.all_tokens
            } else {
                b.totals.no_cache_tokens
            };
            tb.cmp(&ta)
        });

        let daily: Vec<DailyUsageRow> = daily_map
            .into_iter()
            .map(|(day, totals)| DailyUsageRow { day, totals })
            .collect();

        let all_sessions =
            self.list_mcp_sessions(workspace, None, since_iso, with_cache, "tokens", 500)?;
        let session_count = all_sessions.len() as u64;
        let top_sessions: Vec<McpSessionSummary> = all_sessions.into_iter().take(12).collect();

        Ok(UsageOverview {
            totals,
            session_count,
            thread_count: thread_ids.len() as u64,
            by_model,
            top_sessions,
            daily,
        })
    }
}
