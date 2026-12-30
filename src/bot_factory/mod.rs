//! Multi-Role Bot Factory Plugin (`builtin:bot-factory`).
//!
//! Rich backend engine with zero interference to the slim core when disabled:
//! - 5 built-in open-source-inspired Bot role templates (SRE Watchdog, Nightly Coder,
//!   PM Guardian, Intel Curator, Desktop RPA)
//! - 3-tier Autonomy Levels (L1 Read-Only, L2 Propose & Approve via ask_user, L3 Isolated Worktree)
//! - Per-Bot Tool Profile binding, Cooldown deduplication, Memory notes, and Circuit Breaker

use crate::config::ChannelConfig;
use crate::db::{
    AsyncQuestionRecord, BotAccountHeartbeatRecord, BotBlueprintRecord, BotDispatchMessageRecord,
    BotHeartbeatMeta, CliWorkerRecord, PatrolCardRecord, RemoteScheduleRecord,
    ScheduleDirectiveRecord,
};
use crate::state::AppState;
use anyhow::{bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::sync::Arc;

pub const ALLOWED_AUTONOMY_LEVELS: &[&str] = &["L1", "L2", "L3"];
pub const ALLOWED_BOT_STATUSES: &[&str] = &["active", "paused", "tripped"];
pub const ALLOWED_RUN_OUTCOMES: &[&str] = &["ok", "skipped", "failed"];
pub const ALLOWED_REMOTE_SCHEDULE_STATUSES: &[&str] = &["active", "paused", "deleted", "unknown"];


mod dispatch;
mod heartbeat;
mod preflight;
mod templates;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use dispatch::{
    delegate_bot_subtask, dispatch_bot_task, notify_parent_on_child_settle, nudge_room_dispatches,
    send_room_nudge_email, send_test_wake_email, sync_dispatch_stage_to_task,
    MAX_DELEGATED_CHILDREN, MAX_DELEGATION_DEPTH,
};
#[allow(unused_imports)]
pub use heartbeat::{
    build_bot_heartbeat, build_bot_heartbeat_scoped, build_sync_state, partition_heartbeat_bots,
    record_run_and_alert_if_tripped, sort_due_bots_fifo, try_handle_bot_command,
    BotSyncStatePayload,
};
pub use preflight::spawn_bot_watchdog;
#[allow(unused_imports)]
pub use templates::{builtin_bot_templates, find_template, BotTemplate};

pub fn validate_autonomy_level(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_uppercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_AUTONOMY_LEVELS.contains(&norm.as_str()) {
        bail!(
            "INVALID_AUTONOMY_LEVEL: '{}' (expected one of: {})",
            raw,
            ALLOWED_AUTONOMY_LEVELS.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_bot_status(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_BOT_STATUSES.contains(&norm.as_str()) {
        bail!(
            "INVALID_BOT_STATUS: '{}' (expected one of: {})",
            raw,
            ALLOWED_BOT_STATUSES.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_run_outcome(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !ALLOWED_RUN_OUTCOMES.contains(&norm.as_str()) {
        bail!(
            "INVALID_OUTCOME: '{}' (expected one of: {})",
            raw,
            ALLOWED_RUN_OUTCOMES.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_remote_schedule_status(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok("active".to_string());
    }
    if !ALLOWED_REMOTE_SCHEDULE_STATUSES.contains(&norm.as_str()) {
        bail!(
            "INVALID_REMOTE_SCHEDULE_STATUS: '{}' (expected one of: {})",
            raw,
            ALLOWED_REMOTE_SCHEDULE_STATUSES.join(", ")
        );
    }
    Ok(norm)
}

pub fn compute_recommended_cadence(min_cooldown_mins: Option<i64>) -> (&'static str, &'static str) {
    match min_cooldown_mins {
        None => ("0 9 * * *", "已暂停（当前无运行中 Bot）"),
        Some(m) if m <= 15 => ("*/10 * * * *", "每 10 分钟一次"),
        Some(m) if m <= 45 => ("*/30 * * * *", "每 30 分钟一次"),
        Some(m) if m <= 90 => ("0 * * * *", "每小时一次（适配高频 Bot）"),
        Some(m) if m <= 240 => ("0 */4 * * *", "每 4 小时一次"),
        Some(_) => ("0 9 * * *", "每天一次（早 9 点）"),
    }
}

/// Derive a deterministic, persistent per-Bot webhook token from the server's admin password hash.
/// Automatically rotates if the admin password changes and requires zero schema migration.
pub fn compute_bot_webhook_token(admin_password_hash: &str, bot_id: &str) -> String {
    let bid = bot_id.trim().to_ascii_uppercase();
    let digest = crate::config::sha256_hex(&format!(
        "mcp-bot-webhook-v1:{}:{}",
        admin_password_hash.trim(),
        bid
    ));
    digest.chars().take(32).collect()
}

pub fn verify_bot_webhook_token(admin_password_hash: &str, bot_id: &str, provided: &str) -> bool {
    let expected = compute_bot_webhook_token(admin_password_hash, bot_id);
    let a = expected.as_bytes();
    let b = provided.trim().as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Returns true if an active bot is due to run (not inside its cooldown window).
pub fn is_bot_due(bot: &BotBlueprintRecord, now: DateTime<Utc>) -> bool {
    if bot.status != "active" {
        return false;
    }
    // On-demand workflow bots never fire background scheduled patrols; they only respond to dispatches.
    if bot.bot_kind == "workflow" {
        return false;
    }
    if bot.cooldown_mins <= 0 {
        return true;
    }
    let Some(ref last) = bot.last_run_at else {
        return true;
    };
    let Ok(last_dt) = DateTime::parse_from_rfc3339(last) else {
        return true;
    };
    now >= last_dt.with_timezone(&Utc) + Duration::minutes(bot.cooldown_mins)
}

#[derive(Debug, Clone, Serialize)]
pub struct StagedPublishEntry {
    pub id: String,
    pub name: String,
    pub workspace: String,
    pub watermark: String,
    pub pending_publish: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BotHeartbeatIdentityCheck {
    pub caller_account: String,
    pub requested_owner_account: String,
    pub effective_owner_account: String,
    pub matched: bool,
    pub mismatch_reason: String,
    pub scoped_bot_ids: Vec<String>,
    pub matched_bot_ids: Vec<String>,
    pub verify_only: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BotHeartbeatOptions<'a> {
    pub workspace: Option<&'a str>,
    pub limit: usize,
    pub peer_client: Option<&'a str>,
    pub owner_account: Option<&'a str>,
    pub caller_account: Option<&'a str>,
    pub bot_ids: Vec<String>,
    pub include_global: bool,
    pub verify_only: bool,
    pub dry_run: bool,
}

/// Produce a Gmail-search-safe indivisible token (e.g. `McpHomeWake_flowpic` or `McpHomeWake_global`)
/// avoiding brackets/colons/hyphens that Gmail query tokenization may split or negate.
pub fn sanitize_ws_wake_token(workspace: &str) -> String {
    let raw = workspace.trim();
    if raw.is_empty() || raw == "__global__" {
        return "McpHomeWake_global".to_string();
    }
    let clean: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "McpHomeWake_global".to_string()
    } else {
        format!("McpHomeWake_{}", trimmed)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BotPreflightSnapshot {
    pub bot_id: String,
    pub role: String,
    pub workspace: String,
    pub triggered: bool,
    pub summary: String,
    pub metrics: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct BotHeartbeatPayload {
    pub server_time_utc: String,
    pub needs_attention: bool,
    pub attention_reasons: Vec<String>,
    pub unbound_legacy_bot_count: usize,
    pub identity_check: BotHeartbeatIdentityCheck,
    pub due_bots: Vec<BotBlueprintRecord>,
    pub pending_dispatches: Vec<BotDispatchMessageRecord>,
    pub preflight_snapshots: Vec<BotPreflightSnapshot>,
    pub staged_publish_bots: Vec<StagedPublishEntry>,
    pub active_patrol_cards: Vec<PatrolCardRecord>,
    pub cooling_down_count: usize,
    pub tripped_bots: Vec<BotBlueprintRecord>,
    pub pending_directives: Vec<ScheduleDirectiveRecord>,
    pub answered_questions: Vec<AsyncQuestionRecord>,
    pub active_workers: Vec<CliWorkerRecord>,
    pub agent_instructions: String,
}

pub fn truncate_utf8(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}... [truncated]", prefix)
    } else {
        prefix
    }
}

pub fn append_memory_timeline(
    existing: &str,
    entry: &str,
    now: DateTime<Utc>,
    max_entries: usize,
) -> String {
    let clean_entry = entry.replace(['\r', '\n'], " ").trim().to_string();
    if clean_entry.is_empty() {
        return existing.to_string();
    }
    let stamp = now.format("%Y-%m-%d %H:%M UTC");
    let line = format!("[{}] {}", stamp, truncate_utf8(&clean_entry, 240));
    let mut lines: Vec<String> = existing
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    lines.push(line);
    let cap = max_entries.clamp(1, 50);
    if lines.len() > cap {
        let drop_n = lines.len() - cap;
        lines.drain(0..drop_n);
    }
    lines.join("\n")
}

pub fn trim_active_workers(
    workers: Vec<CliWorkerRecord>,
    now: DateTime<Utc>,
) -> Vec<CliWorkerRecord> {
    let cutoff = now - Duration::hours(24);
    workers
        .into_iter()
        .filter(|w| {
            if w.status == "running" {
                return true;
            }
            let ts = w
                .finished_at
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(w.created_at.as_str());
            DateTime::parse_from_rfc3339(ts)
                .map(|dt| dt.with_timezone(&Utc) >= cutoff)
                .unwrap_or(false)
        })
        .map(|mut w| {
            w.prompt = truncate_utf8(&w.prompt, 200);
            w.output_tail = truncate_utf8(&w.output_tail, 300);
            w
        })
        .collect()
}

