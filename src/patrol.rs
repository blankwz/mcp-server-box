//! Patrol Cards & Reverse Schedule Directives (`patrol_*` tools).
//!
//! Enables a clean Pull-with-Reverse-Directives loop between ANY Web AI client
//! with native scheduled tasks (e.g. Gemini, ChatGPT Tasks, Claude) and local `mcp-server-box`:
//! - The remote Web AI runs a single periodic heartbeat that calls `bot_heartbeat` / `patrol_heartbeat`.
//! - `mcp-server-box` returns active patrol cards, recently answered `ask_user`
//!   cards, running CLI workers, AND any pending `schedule_directives`.
//! - When `pending_directives` is non-empty, the remote AI creates/updates/pauses/resumes/deletes
//!   its own schedule via its native schedule tools, calls `patrol_directive_ack`, and reports the
//!   latest state via `bot_schedule_sync`.

use crate::db::{AsyncQuestionRecord, CliWorkerRecord, PatrolCardRecord, ScheduleDirectiveRecord};
use crate::state::AppState;
use anyhow::{bail, Result};
use chrono::Utc;
use serde::Serialize;
use std::sync::Arc;

pub const ALLOWED_DIRECTIVE_ACTIONS: &[&str] = &[
    "create_schedule",
    "update_schedule",
    "pause_schedule",
    "resume_schedule",
    "delete_schedule",
    "create_one_off",
];

pub const ALLOWED_CARD_STATUSES: &[&str] = &["active", "paused", "done"];
pub const ALLOWED_CARD_PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];

#[derive(Debug, Clone, Serialize)]
pub struct PatrolHeartbeatPayload {
    pub server_time_utc: String,
    pub active_cards: Vec<PatrolCardRecord>,
    pub pending_directives: Vec<ScheduleDirectiveRecord>,
    pub answered_questions: Vec<AsyncQuestionRecord>,
    pub pending_questions: Vec<AsyncQuestionRecord>,
    pub active_workers: Vec<CliWorkerRecord>,
    pub agent_instructions: String,
}

/// Build the unified heartbeat snapshot consumed by Gemini's periodic patrol.
pub fn build_heartbeat(
    state: &Arc<AppState>,
    workspace: Option<&str>,
    limit: usize,
) -> Result<PatrolHeartbeatPayload> {
    let lim = limit.clamp(1, 100);
    let _ = state.db.record_bot_heartbeat_meta("");
    let active_cards = state.db.list_patrol_cards(Some("active"), workspace, lim)?;
    let pending_directives = state.db.list_schedule_directives(Some("pending"), 50)?;
    let answered_questions = state
        .db
        .list_async_questions(Some("answered"), workspace, 20)?;
    let pending_questions = state
        .db
        .list_async_questions(Some("pending"), workspace, 20)?;
    let active_workers = state.db.list_cli_workers(workspace, None, 10)?;

    let mut tips = Vec::new();
    if !pending_directives.is_empty() {
        tips.push(format!(
            "PRIORITY: {} pending reverse schedule directive(s) found. Execute each directive using your native schedule tools (create/update/pause/resume/delete/create_one_off), call `patrol_directive_ack` with each directive_id, and sync the updated schedule snapshot via `bot_schedule_sync`.",
            pending_directives.len()
        ));
    }
    if !active_cards.is_empty() {
        tips.push(format!(
            "Check the {} active patrol card(s) and record findings via `patrol_card_upsert(card_id=..., last_result=..., mark_checked=true)`.",
            active_cards.len()
        ));
    }
    if !answered_questions.is_empty() {
        tips.push(format!(
            "{} async question(s) have user replies ready for follow-up.",
            answered_questions.len()
        ));
    }
    if tips.is_empty() {
        tips.push("No pending directives or active patrol cards right now.".to_string());
    }

    Ok(PatrolHeartbeatPayload {
        server_time_utc: Utc::now().to_rfc3339(),
        active_cards,
        pending_directives,
        answered_questions,
        pending_questions,
        active_workers,
        agent_instructions: tips.join(" "),
    })
}

pub fn validate_directive_action(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !ALLOWED_DIRECTIVE_ACTIONS.contains(&norm.as_str()) {
        bail!(
            "INVALID_DIRECTIVE_ACTION: '{}' is not allowed (expected one of: {})",
            raw,
            ALLOWED_DIRECTIVE_ACTIONS.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_card_status(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_CARD_STATUSES.contains(&norm.as_str()) {
        bail!(
            "INVALID_STATUS: '{}' is not allowed (expected one of: {})",
            raw,
            ALLOWED_CARD_STATUSES.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_card_priority(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_CARD_PRIORITIES.contains(&norm.as_str()) {
        bail!(
            "INVALID_PRIORITY: '{}' is not allowed (expected one of: {})",
            raw,
            ALLOWED_CARD_PRIORITIES.join(", ")
        );
    }
    Ok(norm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use tempfile::tempdir;

    #[test]
    fn patrol_cards_and_reverse_directives_roundtrip() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("patrol.db")).unwrap();

        let c1 = db
            .upsert_patrol_card(
                None,
                "mcp_server_box",
                "检查测试与磁盘",
                "检查磁盘剩余空间和未完成任务",
                "hourly",
                "high",
                "active",
                None,
                false,
            )
            .unwrap();
        assert_eq!(c1.id, "P-001");
        assert_eq!(c1.status, "active");

        let c1_updated = db
            .upsert_patrol_card(
                Some(&c1.id),
                "",
                "",
                "",
                "",
                "",
                "",
                Some("磁盘剩余 120GB，无阻塞任务"),
                true,
            )
            .unwrap();
        assert_eq!(c1_updated.id, "P-001");
        assert!(c1_updated.last_checked_at.is_some());
        assert_eq!(
            c1_updated.last_result.as_deref(),
            Some("磁盘剩余 120GB，无阻塞任务")
        );

        let d1 = db
            .create_schedule_directive(
                "update_schedule",
                "定时巡检 McpHome 检测卡片",
                "0 * * * *",
                "每小时整点左右",
                "",
                "新增高优检测卡片 P-001",
            )
            .unwrap();
        assert_eq!(d1.id, "D-001");
        assert_eq!(d1.status, "pending");

        let pending = db.list_schedule_directives(Some("pending"), 10).unwrap();
        assert_eq!(pending.len(), 1);

        let acked = db
            .ack_schedule_directive(&d1.id, "acked", "已更新 Gemini 定时器为每小时")
            .unwrap()
            .unwrap();
        assert_eq!(acked.status, "acked");
        assert!(acked.acked_at.is_some());

        let pending_after = db.list_schedule_directives(Some("pending"), 10).unwrap();
        assert!(pending_after.is_empty());
    }

    #[test]
    fn directive_action_validation_rejects_unknown() {
        assert!(validate_directive_action("create_schedule").is_ok());
        assert!(validate_directive_action("update_schedule").is_ok());
        assert!(validate_directive_action("pause_schedule").is_ok());
        assert!(validate_directive_action("resume_schedule").is_ok());
        assert!(validate_directive_action("delete_schedule").is_ok());
        assert!(validate_directive_action("create_one_off").is_ok());
        assert!(validate_directive_action("rm_rf").is_err());
    }
}
