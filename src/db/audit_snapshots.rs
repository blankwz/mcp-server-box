use super::*;

impl Database {
    /// Lightweight O(1) readiness probe without scanning tables.
    pub fn ping(&self) -> Result<()> {
        let conn = self.read_conn();
        let one: i64 = conn.query_row("SELECT 1", [], |r| r.get(0))?;
        if one == 1 {
            Ok(())
        } else {
            anyhow::bail!("unexpected SELECT 1 result")
        }
    }

    /// Count real blocked audit events since `since_rfc3339` (excluding unauthenticated 401 probes)
    /// via indexed SQL so `/api/admin/status` doesn't need to fetch 60 full audit rows every 10s.
    pub fn count_recent_blocked_audits(&self, since_rfc3339: &str) -> Result<u64> {
        let conn = self.read_conn();
        let mut stmt = conn.prepare_cached(
            "SELECT COUNT(*) FROM audit_logs
             WHERE status = 'blocked'
               AND timestamp >= ?1
               AND NOT (tool_name = 'mcp_http_auth' AND COALESCE(error_message, '') LIKE '%missing Bearer token%')",
        )?;
        let cnt: i64 = stmt.query_row(params![since_rfc3339], |r| r.get(0))?;
        Ok(cnt.max(0) as u64)
    }

    /// Delete expired `oauth_refresh_tokens` rows past the 300s rotation grace window.
    pub fn prune_expired_oauth_refresh_tokens(&self) -> Result<usize> {
        let cutoff = (Utc::now() - chrono::Duration::seconds(600)).to_rfc3339();
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let deleted = conn.execute(
            "DELETE FROM oauth_refresh_tokens WHERE expires_at < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    #[allow(clippy::too_many_arguments)]
    /// Aggregated per-token usage stats from `audit_logs` (accurate across full history, not truncated to 200 rows).
    pub fn get_token_usage_stats(
        &self,
        today_start_rfc3339: &str,
    ) -> std::collections::HashMap<String, (Option<String>, i64, i64)> {
        let mut out = std::collections::HashMap::new();
        let conn = self.write_conn();
        let Ok(mut stmt) = conn.prepare(
            "SELECT token_name, MAX(timestamp), SUM(CASE WHEN timestamp >= ?1 THEN 1 ELSE 0 END), COUNT(*) \
             FROM audit_logs WHERE token_name != '' GROUP BY token_name",
        ) else {
            return out;
        };
        if let Ok(rows) = stmt.query_map(params![today_start_rfc3339], |row| {
            let name: String = row.get(0)?;
            let last_used: Option<String> = row.get(1)?;
            let today_calls: i64 = row.get(2)?;
            let total_calls: i64 = row.get(3)?;
            Ok((name, last_used, today_calls, total_calls))
        }) {
            for r in rows.flatten() {
                out.insert(r.0, (r.1, r.2, r.3));
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_audit(
        &self,
        token_name: &str,
        client_ip: &str,
        tool_name: &str,
        args_summary: &str,
        duration_ms: i64,
        status: &str,
        error_message: Option<&str>,
    ) -> Result<AuditLogRecord> {
        self.insert_audit_with_workspace(
            token_name,
            client_ip,
            "",
            tool_name,
            args_summary,
            duration_ms,
            status,
            error_message,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_audit_with_workspace(
        &self,
        token_name: &str,
        client_ip: &str,
        workspace: &str,
        tool_name: &str,
        args_summary: &str,
        duration_ms: i64,
        status: &str,
        error_message: Option<&str>,
    ) -> Result<AuditLogRecord> {
        self.insert_audit_with_context(
            token_name,
            client_ip,
            workspace,
            "",
            "",
            tool_name,
            args_summary,
            duration_ms,
            status,
            error_message,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_audit_with_context(
        &self,
        token_name: &str,
        client_ip: &str,
        workspace: &str,
        request_host: &str,
        forward_via: &str,
        tool_name: &str,
        args_summary: &str,
        duration_ms: i64,
        status: &str,
        error_message: Option<&str>,
    ) -> Result<AuditLogRecord> {
        self.insert_audit_with_payload(
            token_name,
            client_ip,
            workspace,
            request_host,
            forward_via,
            tool_name,
            args_summary,
            duration_ms,
            status,
            error_message,
            0,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_audit_with_payload(
        &self,
        token_name: &str,
        client_ip: &str,
        workspace: &str,
        request_host: &str,
        forward_via: &str,
        tool_name: &str,
        args_summary: &str,
        duration_ms: i64,
        status: &str,
        error_message: Option<&str>,
        req_bytes: usize,
        resp_bytes: usize,
    ) -> Result<AuditLogRecord> {
        let timestamp = Utc::now().to_rfc3339();
        let bounded_args = crate::redaction::truncate_args_summary(args_summary);
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare_cached(
            "INSERT INTO audit_logs (timestamp, token_name, client_ip, workspace, request_host, forward_via, tool_name, args_summary, duration_ms, status, error_message, req_bytes, resp_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        )?;
        stmt.execute(params![
            timestamp,
            token_name,
            client_ip,
            workspace,
            request_host,
            forward_via,
            tool_name,
            bounded_args,
            duration_ms,
            status,
            error_message,
            req_bytes as i64,
            resp_bytes as i64,
        ])?;
        let id = conn.last_insert_rowid();
        Ok(AuditLogRecord {
            id,
            timestamp,
            token_name: token_name.to_string(),
            client_ip: client_ip.to_string(),
            workspace: workspace.to_string(),
            request_host: request_host.to_string(),
            forward_via: forward_via.to_string(),
            tool_name: tool_name.to_string(),
            args_summary: bounded_args,
            duration_ms,
            status: status.to_string(),
            error_message: error_message.map(String::from),
        })
    }

    pub fn query_audits(
        &self,
        tool_filter: Option<&str>,
        status_filter: Option<&str>,
        workspace_filter: Option<&str>,
        keyword: Option<&str>,
        limit: i64,
    ) -> Result<Vec<AuditLogRecord>> {
        let conn = self.read_conn();
        let limit = limit.clamp(1, 500);
        let tool_pat = tool_filter.unwrap_or("").trim().to_string();
        let status_pat = status_filter.unwrap_or("").trim().to_string();
        let ws_pat = workspace_filter.unwrap_or("").trim().to_string();
        let kw_trimmed = keyword.unwrap_or("").trim();
        let kw_pat = if kw_trimmed.is_empty() {
            String::new()
        } else {
            format!("%{}%", kw_trimmed)
        };

        let mut stmt = conn.prepare_cached(
            "SELECT id, timestamp, token_name, client_ip, workspace, request_host, forward_via, tool_name, args_summary, duration_ms, status, error_message
             FROM audit_logs
             WHERE (?1 = '' OR tool_name = ?1)
               AND (?2 = '' OR status = ?2)
               AND (?3 = '' OR workspace = ?3)
               AND (?4 = '' OR args_summary LIKE ?4 OR token_name LIKE ?4 OR tool_name LIKE ?4 OR workspace LIKE ?4 OR request_host LIKE ?4 OR forward_via LIKE ?4 OR COALESCE(error_message, '') LIKE ?4)
             ORDER BY id DESC
             LIMIT ?5",
        )?;

        let rows = stmt.query_map(
            params![tool_pat, status_pat, ws_pat, kw_pat, limit],
            |row| {
                Ok(AuditLogRecord {
                    id: row.get(0)?,
                    timestamp: row.get(1)?,
                    token_name: row.get(2)?,
                    client_ip: row.get(3)?,
                    workspace: row.get(4)?,
                    request_host: row.get(5)?,
                    forward_via: row.get(6)?,
                    tool_name: row.get(7)?,
                    args_summary: row.get(8)?,
                    duration_ms: row.get(9)?,
                    status: row.get(10)?,
                    error_message: row.get(11)?,
                })
            },
        )?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn purge_audits(
        &self,
        older_than_days: Option<i64>,
        workspace_filter: Option<&str>,
    ) -> Result<usize> {
        let conn = self.write_conn();
        let ws = workspace_filter.unwrap_or("").trim();
        let deleted = match (older_than_days, ws.is_empty()) {
            (Some(days), true) => {
                let cutoff = (Utc::now() - chrono::Duration::days(days.max(0))).to_rfc3339();
                conn.execute(
                    "DELETE FROM audit_logs WHERE timestamp < ?1",
                    params![cutoff],
                )?
            }
            (Some(days), false) => {
                let cutoff = (Utc::now() - chrono::Duration::days(days.max(0))).to_rfc3339();
                conn.execute(
                    "DELETE FROM audit_logs WHERE timestamp < ?1 AND workspace = ?2",
                    params![cutoff, ws],
                )?
            }
            (None, true) => conn.execute("DELETE FROM audit_logs", [])?,
            (None, false) => {
                conn.execute("DELETE FROM audit_logs WHERE workspace = ?1", params![ws])?
            }
        };
        Ok(deleted)
    }

    pub fn purge_snapshots(&self, only_rolled_back: bool) -> Result<usize> {
        let conn = self.write_conn();
        let deleted = if only_rolled_back {
            conn.execute("DELETE FROM file_snapshots WHERE rolled_back = 1", [])?
        } else {
            conn.execute("DELETE FROM file_snapshots", [])?
        };
        Ok(deleted)
    }

    pub fn vacuum(&self) {
        let conn = self.write_conn();
        let _ = conn.execute_batch("VACUUM;");
    }

    pub fn insert_oauth_refresh(
        &self,
        token_hash: &str,
        client_id: &str,
        policy_id: &str,
        allowed_workspaces: &[String],
        expires_at: &str,
    ) -> Result<()> {
        let ws_json = serde_json::to_string(allowed_workspaces)?;
        let conn = self.write_conn();
        conn.execute(
            "INSERT OR REPLACE INTO oauth_refresh_tokens (token_hash, client_id, policy_id, allowed_workspaces, expires_at, replaced_at, replaced_by_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL)",
            params![token_hash, client_id, policy_id, ws_json, expires_at],
        )?;
        Ok(())
    }

    pub fn get_oauth_refresh(&self, token_hash: &str) -> Result<Option<OAuthRefreshRow>> {
        let conn = self.read_conn();
        let mut stmt = conn.prepare_cached(
            "SELECT token_hash, client_id, policy_id, allowed_workspaces, expires_at, replaced_at, replaced_by_hash
             FROM oauth_refresh_tokens WHERE token_hash = ?1",
        )?;
        let mut rows = stmt.query_map(params![token_hash], |row| {
            let ws_json: String = row.get(3)?;
            let allowed_workspaces: Vec<String> =
                serde_json::from_str(&ws_json).unwrap_or_default();
            Ok(OAuthRefreshRow {
                token_hash: row.get(0)?,
                client_id: row.get(1)?,
                policy_id: row.get(2)?,
                allowed_workspaces,
                expires_at: row.get(4)?,
                replaced_at: row.get(5)?,
                replaced_by_hash: row.get(6)?,
            })
        })?;
        if let Some(r) = rows.next() {
            Ok(Some(r?))
        } else {
            Ok(None)
        }
    }

    pub fn mark_oauth_refresh_replaced(
        &self,
        old_hash: &str,
        new_hash: &str,
        replaced_at: &str,
    ) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "UPDATE oauth_refresh_tokens SET replaced_at = COALESCE(replaced_at, ?1), replaced_by_hash = ?2 WHERE token_hash = ?3",
            params![replaced_at, new_hash, old_hash],
        )?;
        Ok(())
    }

    pub fn delete_oauth_refresh(&self, token_hash: &str) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "DELETE FROM oauth_refresh_tokens WHERE token_hash = ?1",
            params![token_hash],
        )?;
        Ok(())
    }

    pub fn update_oauth_refresh_policy(
        &self,
        client_id: &str,
        policy_id: &str,
        allowed_workspaces: &[String],
    ) -> Result<usize> {
        let ws_json =
            serde_json::to_string(allowed_workspaces).unwrap_or_else(|_| "[]".to_string());
        let conn = self.write_conn();
        let n = conn.execute(
            "UPDATE oauth_refresh_tokens SET policy_id = ?1, allowed_workspaces = ?2 WHERE client_id = ?3",
            params![policy_id, ws_json, client_id],
        )?;
        Ok(n)
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn insert_snapshot(
        &self,
        batch_id: &str,
        token_name: &str,
        workspace: &str,
        rel_path: &str,
        abs_path: &str,
        operation: &str,
        existed: bool,
        original_blob: Option<&[u8]>,
    ) -> Result<i64> {
        self.insert_snapshot_with_task(
            batch_id,
            token_name,
            workspace,
            rel_path,
            abs_path,
            operation,
            existed,
            original_blob,
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_snapshot_with_task(
        &self,
        batch_id: &str,
        token_name: &str,
        workspace: &str,
        rel_path: &str,
        abs_path: &str,
        operation: &str,
        existed: bool,
        original_blob: Option<&[u8]>,
        task_id: &str,
    ) -> Result<i64> {
        let timestamp = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO file_snapshots (batch_id, timestamp, token_name, workspace, rel_path, abs_path, operation, existed, original_blob, rolled_back, task_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
            params![
                batch_id,
                timestamp,
                token_name,
                workspace,
                rel_path,
                abs_path,
                operation,
                if existed { 1 } else { 0 },
                original_blob,
                task_id
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_snapshots_for_task(
        &self,
        workspace: &str,
        task_id: &str,
        limit: i64,
    ) -> Result<Vec<SnapshotSummary>> {
        let conn = self.write_conn();
        let limit = limit.clamp(1, 200);
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, timestamp, token_name, workspace, rel_path, abs_path, operation, existed, COALESCE(LENGTH(original_blob), 0), rolled_back, task_id
             FROM file_snapshots
             WHERE workspace = ?1 AND task_id = ?2
             ORDER BY id DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![workspace, task_id, limit], |row| {
            Ok(SnapshotSummary {
                id: row.get(0)?,
                batch_id: row.get(1)?,
                timestamp: row.get(2)?,
                token_name: row.get(3)?,
                workspace: row.get(4)?,
                rel_path: row.get(5)?,
                abs_path: row.get(6)?,
                operation: row.get(7)?,
                existed: row.get::<_, i64>(8)? != 0,
                size_bytes: row.get::<_, i64>(9)? as usize,
                rolled_back: row.get::<_, i64>(10)? != 0,
                task_id: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_snapshots(
        &self,
        workspace: Option<&str>,
        operation: Option<&str>,
        keyword: Option<&str>,
        status: Option<&str>,
        limit: i64,
    ) -> Result<Vec<SnapshotSummary>> {
        let conn = self.write_conn();
        let limit = limit.clamp(1, 500);
        let ws_pat = workspace.unwrap_or("").trim().to_string();
        let op_pat = operation.unwrap_or("").trim().to_string();
        let kw_pat = format!("%{}%", keyword.unwrap_or("").trim());
        let rb_filter: i64 = match status.unwrap_or("").trim() {
            "pending" => 0,
            "rolled_back" => 1,
            _ => -1,
        };
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, timestamp, token_name, workspace, rel_path, abs_path, operation, existed, COALESCE(LENGTH(original_blob), 0), rolled_back, task_id
             FROM file_snapshots
             WHERE (?1 = '' OR workspace = ?1)
               AND (?2 = '' OR operation = ?2)
               AND (rel_path LIKE ?3 OR token_name LIKE ?3 OR batch_id LIKE ?3 OR task_id LIKE ?3)
               AND (?4 = -1 OR rolled_back = ?4)
             ORDER BY id DESC
             LIMIT ?5",
        )?;
        let rows = stmt.query_map(params![ws_pat, op_pat, kw_pat, rb_filter, limit], |row| {
            Ok(SnapshotSummary {
                id: row.get(0)?,
                batch_id: row.get(1)?,
                timestamp: row.get(2)?,
                token_name: row.get(3)?,
                workspace: row.get(4)?,
                rel_path: row.get(5)?,
                abs_path: row.get(6)?,
                operation: row.get(7)?,
                existed: row.get::<_, i64>(8)? != 0,
                size_bytes: row.get::<_, i64>(9)? as usize,
                rolled_back: row.get::<_, i64>(10)? != 0,
                task_id: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_snapshot_ids_by_batch(&self, batch_id: &str) -> Result<Vec<i64>> {
        let conn = self.write_conn();
        let mut stmt =
            conn.prepare("SELECT id FROM file_snapshots WHERE batch_id = ?1 ORDER BY id DESC")?;
        let rows = stmt.query_map(params![batch_id], |row| row.get::<_, i64>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_snapshot(&self, id: i64) -> Result<Option<SnapshotFull>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, timestamp, token_name, workspace, rel_path, abs_path, operation, existed, original_blob, rolled_back, task_id
             FROM file_snapshots WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], |row| {
            let blob: Option<Vec<u8>> = row.get(9)?;
            let size_bytes = blob.as_ref().map(|b| b.len()).unwrap_or(0);
            Ok(SnapshotFull {
                summary: SnapshotSummary {
                    id: row.get(0)?,
                    batch_id: row.get(1)?,
                    timestamp: row.get(2)?,
                    token_name: row.get(3)?,
                    workspace: row.get(4)?,
                    rel_path: row.get(5)?,
                    abs_path: row.get(6)?,
                    operation: row.get(7)?,
                    existed: row.get::<_, i64>(8)? != 0,
                    size_bytes,
                    rolled_back: row.get::<_, i64>(10)? != 0,
                    task_id: row.get(11)?,
                },
                original_blob: blob,
            })
        })?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    pub fn mark_snapshot_rolled_back(&self, id: i64) -> Result<()> {
        let conn = self.write_conn();
        conn.execute(
            "UPDATE file_snapshots SET rolled_back = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn insert_agent_conversation(
        &self,
        workspace: &str,
        source_agent: &str,
        token_name: &str,
        session_key: &str,
        direction: &str,
        summary: &str,
        content: &str,
    ) -> Result<AgentConversationRecord> {
        self.insert_agent_conversation_with_task(
            workspace,
            source_agent,
            token_name,
            session_key,
            direction,
            summary,
            content,
            "auto",
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_agent_conversation_with_task(
        &self,
        workspace: &str,
        source_agent: &str,
        token_name: &str,
        session_key: &str,
        direction: &str,
        summary: &str,
        content: &str,
        task_mode: &str,
        task_id: &str,
    ) -> Result<AgentConversationRecord> {
        let now = Utc::now().to_rfc3339();
        let conn = self.write_conn();
        conn.execute(
            "INSERT INTO agent_conversations
                (timestamp, workspace, source_agent, token_name, session_key, direction, summary, content, task_mode, task_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                now,
                workspace,
                source_agent,
                token_name,
                session_key,
                direction,
                summary,
                content,
                task_mode,
                task_id
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(AgentConversationRecord {
            id,
            timestamp: now,
            workspace: workspace.to_string(),
            source_agent: source_agent.to_string(),
            token_name: token_name.to_string(),
            session_key: session_key.to_string(),
            direction: direction.to_string(),
            summary: summary.to_string(),
            content: content.to_string(),
            task_mode: task_mode.to_string(),
            task_id: task_id.to_string(),
        })
    }

    /// Look up the latest `(task_mode, task_id)` recorded for a given `(workspace, session_key)`.
    pub fn find_session_task_link(
        &self,
        workspace: &str,
        session_key: &str,
    ) -> Result<Option<(String, String)>> {
        if session_key.trim().is_empty() {
            return Ok(None);
        }
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT task_mode, task_id FROM agent_conversations
             WHERE workspace = ?1 AND session_key = ?2
             ORDER BY id DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![workspace, session_key])?;
        if let Some(row) = rows.next()? {
            let mode: String = row.get(0)?;
            let tid: String = row.get(1)?;
            return Ok(Some((mode, tid)));
        }
        Ok(None)
    }

    pub fn list_agent_conversations(
        &self,
        workspace: Option<&str>,
        keyword: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AgentConversationRecord>> {
        let conn = self.write_conn();
        let mut sql = String::from(
            "SELECT id, timestamp, workspace, source_agent, token_name, session_key, direction, summary, content, task_mode, task_id
             FROM agent_conversations WHERE 1=1",
        );
        let mut bind_vals: Vec<String> = Vec::new();
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            bind_vals.push(ws.to_string());
            sql.push_str(&format!(" AND workspace = ?{}", bind_vals.len()));
        }
        if let Some(kw) = keyword.map(str::trim).filter(|s| !s.is_empty()) {
            let like = format!("%{}%", kw);
            bind_vals.push(like.clone());
            let p1 = bind_vals.len();
            bind_vals.push(like.clone());
            let p2 = bind_vals.len();
            bind_vals.push(like);
            let p3 = bind_vals.len();
            sql.push_str(&format!(
                " AND (summary LIKE ?{} OR content LIKE ?{} OR source_agent LIKE ?{})",
                p1, p2, p3
            ));
        }
        let lim = limit.clamp(1, 500) as i64;
        sql.push_str(&format!(" ORDER BY id DESC LIMIT {}", lim));

        let mut stmt = conn.prepare(&sql)?;
        let params_refs: Vec<&dyn rusqlite::ToSql> = bind_vals
            .iter()
            .map(|s| s as &dyn rusqlite::ToSql)
            .collect();
        let rows = stmt.query_map(params_refs.as_slice(), |row| {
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
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_agent_conversation(&self, id: i64) -> Result<bool> {
        let conn = self.write_conn();
        let affected =
            conn.execute("DELETE FROM agent_conversations WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }
}
