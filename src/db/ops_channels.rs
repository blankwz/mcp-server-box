use super::*;

impl Database {
    #[allow(clippy::too_many_arguments)]
    pub fn insert_ops_report(
        &self,
        task_id: &str,
        task_name: &str,
        task_kind: &str,
        scope: &str,
        trigger_source: &str,
        status: &str,
        risk_level: &str,
        summary: &str,
        rows: &[OpsReportRow],
        raw_output: &str,
        duration_ms: i64,
        notified_email: bool,
        notified_webhook: bool,
    ) -> Result<OpsReportRecord> {
        let created_at = Utc::now().to_rfc3339();
        let rows_json = serde_json::to_string(rows).unwrap_or_else(|_| "[]".to_string());
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO ops_reports (created_at, task_id, task_name, task_kind, scope, trigger_source, status, risk_level, summary, rows_json, raw_output, duration_ms, notified_email, notified_webhook)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                created_at,
                task_id,
                task_name,
                task_kind,
                scope,
                trigger_source,
                status,
                risk_level,
                summary,
                rows_json,
                raw_output,
                duration_ms,
                if notified_email { 1 } else { 0 },
                if notified_webhook { 1 } else { 0 },
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(OpsReportRecord {
            id,
            created_at,
            task_id: task_id.to_string(),
            task_name: task_name.to_string(),
            task_kind: task_kind.to_string(),
            scope: scope.to_string(),
            trigger_source: trigger_source.to_string(),
            status: status.to_string(),
            risk_level: risk_level.to_string(),
            summary: summary.to_string(),
            rows: rows.to_vec(),
            raw_output: raw_output.to_string(),
            duration_ms,
            notified_email,
            notified_webhook,
        })
    }

    pub fn list_ops_reports(
        &self,
        task_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<OpsReportRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut out = Vec::new();
        if let Some(tid) = task_id.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, task_id, task_name, task_kind, scope, trigger_source, status, risk_level, summary, rows_json, raw_output, duration_ms, notified_email, notified_webhook
                 FROM ops_reports WHERE task_id = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let iter = stmt.query_map(params![tid, lim], map_ops_report_row)?;
            for item in iter {
                out.push(item?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, task_id, task_name, task_kind, scope, trigger_source, status, risk_level, summary, rows_json, raw_output, duration_ms, notified_email, notified_webhook
                 FROM ops_reports ORDER BY id DESC LIMIT ?1",
            )?;
            let iter = stmt.query_map(params![lim], map_ops_report_row)?;
            for item in iter {
                out.push(item?);
            }
        }
        Ok(out)
    }

    pub fn delete_ops_report(&self, id: i64) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute("DELETE FROM ops_reports WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    pub fn insert_channel_message(&self, rec: &ChannelMessageRecord) -> Result<i64> {
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO channel_messages (
                created_at, channel_id, channel_name, channel_kind, direction,
                peer_id, sender_name, content, status, error_message
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                rec.created_at,
                rec.channel_id,
                rec.channel_name,
                rec.channel_kind,
                rec.direction,
                rec.peer_id,
                rec.sender_name,
                rec.content,
                rec.status,
                rec.error_message,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_channel_messages(
        &self,
        channel_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChannelMessageRecord>> {
        let conn = self.write_conn();
        let lim = limit.clamp(1, 500) as i64;
        let mut out = Vec::new();
        if let Some(cid) = channel_id.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, channel_id, channel_name, channel_kind, direction,
                        peer_id, sender_name, content, status, error_message
                 FROM channel_messages
                 WHERE channel_id = ?1
                 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![cid, lim], |row| {
                Ok(ChannelMessageRecord {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    channel_id: row.get(2)?,
                    channel_name: row.get(3)?,
                    channel_kind: row.get(4)?,
                    direction: row.get(5)?,
                    peer_id: row.get(6)?,
                    sender_name: row.get(7)?,
                    content: row.get(8)?,
                    status: row.get(9)?,
                    error_message: row.get(10)?,
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, created_at, channel_id, channel_name, channel_kind, direction,
                        peer_id, sender_name, content, status, error_message
                 FROM channel_messages
                 ORDER BY id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![lim], |row| {
                Ok(ChannelMessageRecord {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    channel_id: row.get(2)?,
                    channel_name: row.get(3)?,
                    channel_kind: row.get(4)?,
                    direction: row.get(5)?,
                    peer_id: row.get(6)?,
                    sender_name: row.get(7)?,
                    content: row.get(8)?,
                    status: row.get(9)?,
                    error_message: row.get(10)?,
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn latest_channel_message_per_channel(
        &self,
    ) -> Result<std::collections::HashMap<String, ChannelMessageRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, created_at, channel_id, channel_name, channel_kind, direction,
                    peer_id, sender_name, content, status, error_message
             FROM channel_messages
             WHERE id IN (SELECT MAX(id) FROM channel_messages GROUP BY channel_id)",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ChannelMessageRecord {
                id: row.get(0)?,
                created_at: row.get(1)?,
                channel_id: row.get(2)?,
                channel_name: row.get(3)?,
                channel_kind: row.get(4)?,
                direction: row.get(5)?,
                peer_id: row.get(6)?,
                sender_name: row.get(7)?,
                content: row.get(8)?,
                status: row.get(9)?,
                error_message: row.get(10)?,
            })
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows {
            let rec = r?;
            map.insert(rec.channel_id.clone(), rec);
        }
        Ok(map)
    }

    /// Prune old `channel_messages` rows beyond `max_age_days` or exceeding `max_keep` newest rows.
    pub fn prune_channel_messages(&self, max_keep: usize, max_age_days: i64) -> Result<usize> {
        let conn = self.write_conn();
        let mut removed = 0usize;
        if max_age_days > 0 {
            let cutoff = (Utc::now() - chrono::Duration::days(max_age_days)).to_rfc3339();
            removed += conn.execute(
                "DELETE FROM channel_messages WHERE created_at < ?1",
                params![cutoff],
            )?;
        }
        if max_keep > 0 {
            removed += conn.execute(
                "DELETE FROM channel_messages
                 WHERE id NOT IN (SELECT id FROM channel_messages ORDER BY id DESC LIMIT ?1)",
                params![max_keep as i64],
            )?;
        }
        Ok(removed)
    }

    pub fn clear_channel_messages(&self, channel_id: Option<&str>) -> Result<usize> {
        let conn = self.write_conn();
        let n = if let Some(cid) = channel_id.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "DELETE FROM channel_messages WHERE channel_id = ?1",
                params![cid],
            )?
        } else {
            conn.execute("DELETE FROM channel_messages", [])?
        };
        Ok(n)
    }

    pub fn expire_overdue_async_questions(&self) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE async_questions SET status = 'expired' WHERE status = 'pending' AND expires_at <= ?1",
            params![now],
        )?;
        Ok(n)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_async_question(
        &self,
        workspace: &str,
        task_id: &str,
        session_key: &str,
        source_agent: &str,
        question: &str,
        options: &[String],
        expires_at: &str,
    ) -> Result<AsyncQuestionRecord> {
        let conn = self.write_conn();
        let next_num: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(CAST(SUBSTR(id, 3) AS INTEGER)), 0) + 1 FROM async_questions WHERE id LIKE 'Q-%'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(1);
        let id = format!("Q-{:03}", next_num);
        let now = Utc::now().to_rfc3339();
        let options_json = serde_json::to_string(options).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO async_questions (id, workspace, task_id, session_key, source_agent, question, options_json, status, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8, ?9)",
            params![
                id,
                workspace,
                task_id,
                session_key,
                source_agent,
                question,
                options_json,
                now,
                expires_at,
            ],
        )?;
        Ok(AsyncQuestionRecord {
            id,
            workspace: workspace.to_string(),
            task_id: task_id.to_string(),
            session_key: session_key.to_string(),
            source_agent: source_agent.to_string(),
            question: question.to_string(),
            options: options.to_vec(),
            status: "pending".to_string(),
            answer: None,
            answered_by: None,
            created_at: now,
            expires_at: expires_at.to_string(),
            answered_at: None,
        })
    }

    pub fn get_async_question(&self, id: &str) -> Result<Option<AsyncQuestionRecord>> {
        let _ = self.expire_overdue_async_questions();
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, workspace, task_id, session_key, source_agent, question, options_json, status, answer, answered_by, created_at, expires_at, answered_at
             FROM async_questions WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(r) = rows.next()? {
            Ok(Some(map_async_question_row(r)?))
        } else {
            Ok(None)
        }
    }

    pub fn list_async_questions(
        &self,
        status: Option<&str>,
        workspace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AsyncQuestionRecord>> {
        let _ = self.expire_overdue_async_questions();
        let conn = self.write_conn();
        let lim = limit.clamp(1, 200) as i64;
        let mut sql = String::from(
            "SELECT id, workspace, task_id, session_key, source_agent, question, options_json, status, answer, answered_by, created_at, expires_at, answered_at FROM async_questions WHERE 1=1",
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
            binds.push(ws.to_string());
            sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
        }
        sql.push_str(&format!(" ORDER BY created_at DESC LIMIT {}", lim));

        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut rows = stmt.query(param_refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(map_async_question_row(r)?);
        }
        Ok(out)
    }

    pub fn answer_async_question(
        &self,
        id: &str,
        answer: &str,
        answered_by: &str,
    ) -> Result<Option<AsyncQuestionRecord>> {
        let _ = self.expire_overdue_async_questions();
        let now = Utc::now().to_rfc3339();
        let changed = {
            let conn = self.write_conn();
            conn.execute(
                "UPDATE async_questions SET status = 'answered', answer = ?1, answered_by = ?2, answered_at = ?3
                 WHERE id = ?4 AND status = 'pending'",
                params![answer, answered_by, now, id],
            )?
        };
        if changed == 0 {
            return Ok(None);
        }
        self.get_async_question(id)
    }

    pub fn cancel_async_question(&self, id: &str) -> Result<bool> {
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE async_questions SET status = 'cancelled' WHERE id = ?1 AND status = 'pending'",
            params![id],
        )?;
        Ok(n > 0)
    }
}

fn map_async_question_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AsyncQuestionRecord> {
    let options_json: String = row.get(6)?;
    let options: Vec<String> = serde_json::from_str(&options_json).unwrap_or_default();
    Ok(AsyncQuestionRecord {
        id: row.get(0)?,
        workspace: row.get(1)?,
        task_id: row.get(2)?,
        session_key: row.get(3)?,
        source_agent: row.get(4)?,
        question: row.get(5)?,
        options,
        status: row.get(7)?,
        answer: row.get(8)?,
        answered_by: row.get(9)?,
        created_at: row.get(10)?,
        expires_at: row.get(11)?,
        answered_at: row.get(12)?,
    })
}

fn map_ops_report_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OpsReportRecord> {
    let rows_json: String = row.get(10)?;
    let rows: Vec<OpsReportRow> = serde_json::from_str(&rows_json).unwrap_or_default();
    Ok(OpsReportRecord {
        id: row.get(0)?,
        created_at: row.get(1)?,
        task_id: row.get(2)?,
        task_name: row.get(3)?,
        task_kind: row.get(4)?,
        scope: row.get(5)?,
        trigger_source: row.get(6)?,
        status: row.get(7)?,
        risk_level: row.get(8)?,
        summary: row.get(9)?,
        rows,
        raw_output: row.get(11)?,
        duration_ms: row.get(12)?,
        notified_email: row.get::<_, i64>(13)? != 0,
        notified_webhook: row.get::<_, i64>(14)? != 0,
    })
}
