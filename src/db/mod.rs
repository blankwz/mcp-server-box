use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

pub const SCHEMA_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
PRAGMA cache_size = -16000;
PRAGMA mmap_size = 67108864;
PRAGMA journal_size_limit = 67108864;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS audit_logs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp     TEXT    NOT NULL,
    token_name    TEXT    NOT NULL,
    client_ip     TEXT    NOT NULL,
    workspace     TEXT    NOT NULL DEFAULT '',
    request_host  TEXT    NOT NULL DEFAULT '',
    forward_via   TEXT    NOT NULL DEFAULT '',
    tool_name     TEXT    NOT NULL,
    args_summary  TEXT    NOT NULL,
    duration_ms   INTEGER NOT NULL,
    status        TEXT    NOT NULL, -- "ok" | "blocked" | "error"
    error_message TEXT,
    req_bytes     INTEGER NOT NULL DEFAULT 0,
    resp_bytes    INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_timestamp ON audit_logs(timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_tool_name ON audit_logs(tool_name);
CREATE INDEX IF NOT EXISTS idx_audit_logs_workspace ON audit_logs(workspace);
CREATE INDEX IF NOT EXISTS idx_audit_logs_ws_ts     ON audit_logs(workspace, timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_ws_id     ON audit_logs(workspace, id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_status_id ON audit_logs(status, id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_token_id  ON audit_logs(token_name, id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_token_ts  ON audit_logs(token_name, timestamp DESC);

CREATE TABLE IF NOT EXISTS file_snapshots (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id      TEXT    NOT NULL,
    timestamp     TEXT    NOT NULL,
    token_name    TEXT    NOT NULL,
    workspace     TEXT    NOT NULL,
    rel_path      TEXT    NOT NULL,
    abs_path      TEXT    NOT NULL,
    operation     TEXT    NOT NULL, -- "write" | "patch" | "delete"
    existed       INTEGER NOT NULL, -- 1 if file existed before op, 0 if newly created
    original_blob BLOB,
    rolled_back   INTEGER NOT NULL DEFAULT 0,
    task_id       TEXT    NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_file_snapshots_timestamp  ON file_snapshots(timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_file_snapshots_batch_id   ON file_snapshots(batch_id);
CREATE INDEX IF NOT EXISTS idx_file_snapshots_task_id    ON file_snapshots(task_id);
CREATE INDEX IF NOT EXISTS idx_file_snapshots_ws_task_id ON file_snapshots(workspace, task_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_file_snapshots_rb_id      ON file_snapshots(rolled_back, id DESC);

CREATE TABLE IF NOT EXISTS oauth_refresh_tokens (
    token_hash         TEXT PRIMARY KEY,
    client_id          TEXT NOT NULL,
    policy_id          TEXT NOT NULL,
    allowed_workspaces TEXT NOT NULL,
    expires_at         TEXT NOT NULL,
    replaced_at        TEXT,
    replaced_by_hash   TEXT
);

CREATE INDEX IF NOT EXISTS idx_oauth_refresh_client  ON oauth_refresh_tokens(client_id);
CREATE INDEX IF NOT EXISTS idx_oauth_refresh_expires ON oauth_refresh_tokens(expires_at);

CREATE TABLE IF NOT EXISTS agent_conversations (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp    TEXT    NOT NULL,
    workspace    TEXT    NOT NULL DEFAULT '',
    source_agent TEXT    NOT NULL DEFAULT '',
    token_name   TEXT    NOT NULL DEFAULT '',
    session_key  TEXT    NOT NULL DEFAULT '',
    direction    TEXT    NOT NULL, -- "user_input" | "agent_output" | "note"
    summary      TEXT    NOT NULL DEFAULT '',
    content      TEXT    NOT NULL,
    task_mode    TEXT    NOT NULL DEFAULT 'auto',
    task_id      TEXT    NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_agent_conv_timestamp     ON agent_conversations(timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_agent_conv_workspace     ON agent_conversations(workspace);
CREATE INDEX IF NOT EXISTS idx_agent_conv_session       ON agent_conversations(session_key);
CREATE INDEX IF NOT EXISTS idx_agent_conv_ws_session_id ON agent_conversations(workspace, session_key, id DESC);

CREATE TABLE IF NOT EXISTS orchestrator_threads (
    id             TEXT PRIMARY KEY,
    session_key    TEXT    NOT NULL,
    magpie_session TEXT    NOT NULL,
    workspace      TEXT    NOT NULL DEFAULT '',
    task_id        TEXT    NOT NULL DEFAULT '',
    role           TEXT    NOT NULL DEFAULT 'worker',
    model          TEXT    NOT NULL,
    title          TEXT    NOT NULL DEFAULT '',
    messages_json  TEXT    NOT NULL DEFAULT '[]',
    turn_count     INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT    NOT NULL,
    updated_at     TEXT    NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_orch_threads_session   ON orchestrator_threads(session_key);
CREATE INDEX IF NOT EXISTS idx_orch_threads_workspace ON orchestrator_threads(workspace);
CREATE INDEX IF NOT EXISTS idx_orch_threads_updated   ON orchestrator_threads(updated_at DESC);

CREATE TABLE IF NOT EXISTS orchestrator_calls (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp        TEXT    NOT NULL,
    session_key      TEXT    NOT NULL,
    thread_id        TEXT    NOT NULL,
    magpie_session   TEXT    NOT NULL,
    workspace        TEXT    NOT NULL DEFAULT '',
    task_id          TEXT    NOT NULL DEFAULT '',
    source_agent     TEXT    NOT NULL DEFAULT '',
    role             TEXT    NOT NULL DEFAULT 'worker',
    model            TEXT    NOT NULL,
    provider         TEXT    NOT NULL DEFAULT '',
    input_tokens     INTEGER NOT NULL DEFAULT 0,
    output_tokens    INTEGER NOT NULL DEFAULT 0,
    cache_read       INTEGER NOT NULL DEFAULT 0,
    cache_write      INTEGER NOT NULL DEFAULT 0,
    cache_write_1h   INTEGER NOT NULL DEFAULT 0,
    reasoning_tokens INTEGER NOT NULL DEFAULT 0,
    cache_unknown    INTEGER NOT NULL DEFAULT 0,
    cost_usd         REAL    NOT NULL DEFAULT 0.0,
    duration_ms      INTEGER NOT NULL DEFAULT 0,
    status           TEXT    NOT NULL DEFAULT 'ok',
    error_message    TEXT,
    prompt_preview   TEXT    NOT NULL DEFAULT '',
    response_preview TEXT    NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_orch_calls_timestamp ON orchestrator_calls(timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_orch_calls_session   ON orchestrator_calls(session_key);
CREATE INDEX IF NOT EXISTS idx_orch_calls_thread    ON orchestrator_calls(thread_id);
CREATE INDEX IF NOT EXISTS idx_orch_calls_workspace ON orchestrator_calls(workspace);
CREATE INDEX IF NOT EXISTS idx_orch_calls_model     ON orchestrator_calls(model);
CREATE INDEX IF NOT EXISTS idx_orch_calls_ws_ts     ON orchestrator_calls(workspace, timestamp DESC);

CREATE TABLE IF NOT EXISTS ops_reports (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at       TEXT    NOT NULL,
    task_id          TEXT    NOT NULL,
    task_name        TEXT    NOT NULL,
    task_kind        TEXT    NOT NULL,
    scope            TEXT    NOT NULL DEFAULT '',
    trigger_source   TEXT    NOT NULL DEFAULT 'manual',
    status           TEXT    NOT NULL DEFAULT 'ok',
    risk_level       TEXT    NOT NULL DEFAULT 'low',
    summary          TEXT    NOT NULL DEFAULT '',
    rows_json        TEXT    NOT NULL DEFAULT '[]',
    raw_output       TEXT    NOT NULL DEFAULT '',
    duration_ms      INTEGER NOT NULL DEFAULT 0,
    notified_email   INTEGER NOT NULL DEFAULT 0,
    notified_webhook INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_ops_reports_created ON ops_reports(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_ops_reports_task    ON ops_reports(task_id);

CREATE TABLE IF NOT EXISTS channel_messages (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at    TEXT NOT NULL,
    channel_id    TEXT NOT NULL,
    channel_name  TEXT NOT NULL,
    channel_kind  TEXT NOT NULL,
    direction     TEXT NOT NULL,
    peer_id       TEXT NOT NULL DEFAULT '',
    sender_name   TEXT NOT NULL DEFAULT '',
    content       TEXT NOT NULL DEFAULT '',
    status        TEXT NOT NULL DEFAULT 'ok',
    error_message TEXT
);

CREATE INDEX IF NOT EXISTS idx_channel_msgs_created ON channel_messages(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_channel_msgs_channel ON channel_messages(channel_id, id DESC);

CREATE TABLE IF NOT EXISTS async_questions (
    id            TEXT PRIMARY KEY,
    workspace     TEXT NOT NULL DEFAULT '',
    task_id       TEXT NOT NULL DEFAULT '',
    session_key   TEXT NOT NULL DEFAULT '',
    source_agent  TEXT NOT NULL DEFAULT '',
    question      TEXT NOT NULL,
    options_json  TEXT NOT NULL DEFAULT '[]',
    status        TEXT NOT NULL DEFAULT 'pending',
    answer        TEXT,
    answered_by   TEXT,
    created_at    TEXT NOT NULL,
    expires_at    TEXT NOT NULL,
    answered_at   TEXT
);

CREATE INDEX IF NOT EXISTS idx_async_questions_status ON async_questions(status, created_at DESC);

CREATE TABLE IF NOT EXISTS patrol_cards (
    id              TEXT PRIMARY KEY,
    workspace       TEXT NOT NULL DEFAULT '',
    title           TEXT NOT NULL,
    check_prompt    TEXT NOT NULL,
    cadence_hint    TEXT NOT NULL DEFAULT 'hourly',
    priority        TEXT NOT NULL DEFAULT 'normal',
    status          TEXT NOT NULL DEFAULT 'active',
    last_checked_at TEXT,
    last_result     TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_patrol_cards_status ON patrol_cards(status, updated_at DESC);

CREATE TABLE IF NOT EXISTS schedule_directives (
    id                  TEXT PRIMARY KEY,
    action              TEXT NOT NULL,
    target_schedule     TEXT NOT NULL DEFAULT '',
    cron                TEXT NOT NULL DEFAULT '',
    trigger_description TEXT NOT NULL DEFAULT '',
    query_override      TEXT NOT NULL DEFAULT '',
    reason              TEXT NOT NULL DEFAULT '',
    status              TEXT NOT NULL DEFAULT 'pending',
    ack_note            TEXT,
    created_at          TEXT NOT NULL,
    acked_at            TEXT,
    owner_account       TEXT NOT NULL DEFAULT '',
    bot_id              TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_schedule_directives_status ON schedule_directives(status, created_at DESC);

CREATE TABLE IF NOT EXISTS cli_workers (
    id            TEXT PRIMARY KEY,
    workspace     TEXT NOT NULL,
    engine        TEXT NOT NULL,
    prompt        TEXT NOT NULL,
    task_id       TEXT NOT NULL DEFAULT '',
    worktree_path TEXT NOT NULL DEFAULT '',
    branch        TEXT NOT NULL DEFAULT '',
    status        TEXT NOT NULL DEFAULT 'running',
    exit_code     INTEGER,
    output_tail   TEXT NOT NULL DEFAULT '',
    preview_url   TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL,
    finished_at   TEXT
);

CREATE INDEX IF NOT EXISTS idx_cli_workers_status ON cli_workers(status, created_at DESC);

CREATE TABLE IF NOT EXISTS bot_blueprints (
    id                   TEXT PRIMARY KEY,
    name                 TEXT NOT NULL,
    role                 TEXT NOT NULL DEFAULT 'custom',
    workspace            TEXT NOT NULL DEFAULT '',
    tool_profile         TEXT NOT NULL DEFAULT 'patrol-only',
    autonomy_level       TEXT NOT NULL DEFAULT 'L1',
    prompt               TEXT NOT NULL,
    notify_condition     TEXT NOT NULL DEFAULT '',
    cadence_hint         TEXT NOT NULL DEFAULT 'every 4 hours',
    cooldown_mins        INTEGER NOT NULL DEFAULT 60,
    memory_notes         TEXT NOT NULL DEFAULT '',
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    max_failures         INTEGER NOT NULL DEFAULT 3,
    status               TEXT NOT NULL DEFAULT 'active',
    last_run_at          TEXT,
    last_outcome         TEXT,
    last_summary         TEXT,
    watermark            TEXT NOT NULL DEFAULT '',
    active_window_hours  INTEGER NOT NULL DEFAULT 0,
    pending_publish      TEXT NOT NULL DEFAULT '',
    owner_account        TEXT NOT NULL DEFAULT '',
    bot_kind             TEXT NOT NULL DEFAULT '',
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_bot_blueprints_status ON bot_blueprints(status, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_bot_blueprints_owner_status ON bot_blueprints(owner_account, status);

CREATE TABLE IF NOT EXISTS remote_schedules (
    id             TEXT PRIMARY KEY,
    peer_client    TEXT NOT NULL DEFAULT 'Web AI',
    remote_id      TEXT NOT NULL DEFAULT '',
    name           TEXT NOT NULL,
    cadence        TEXT NOT NULL DEFAULT '',
    status         TEXT NOT NULL DEFAULT 'active',
    notes          TEXT NOT NULL DEFAULT '',
    last_synced_at TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    owner_account  TEXT NOT NULL DEFAULT '',
    bot_ids        TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_remote_schedules_status ON remote_schedules(status, updated_at DESC);

CREATE TABLE IF NOT EXISTS bot_heartbeat_meta (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    last_heartbeat_at TEXT NOT NULL DEFAULT '',
    last_peer_client  TEXT NOT NULL DEFAULT '',
    total_heartbeats  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS bot_account_heartbeats (
    owner_account       TEXT PRIMARY KEY,
    last_heartbeat_at   TEXT NOT NULL DEFAULT '',
    last_peer_client    TEXT NOT NULL DEFAULT '',
    last_caller_account TEXT NOT NULL DEFAULT '',
    last_bot_ids        TEXT NOT NULL DEFAULT '',
    last_verify_status  TEXT NOT NULL DEFAULT 'ok',
    last_verify_note    TEXT NOT NULL DEFAULT '',
    total_heartbeats    INTEGER NOT NULL DEFAULT 0,
    updated_at          TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS bot_dispatch_messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    dispatch_id TEXT NOT NULL,
    workspace   TEXT NOT NULL DEFAULT '',
    bot_id      TEXT NOT NULL DEFAULT '',
    bot_name    TEXT NOT NULL DEFAULT '',
    stage       TEXT NOT NULL,
    sender      TEXT NOT NULL,
    content     TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'pending',
    task_id     TEXT NOT NULL DEFAULT '',
    parent_dispatch_id TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_bot_dispatch_ws ON bot_dispatch_messages(workspace, id DESC);
CREATE INDEX IF NOT EXISTS idx_bot_dispatch_did ON bot_dispatch_messages(dispatch_id, id ASC);
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncQuestionRecord {
    pub id: String,
    pub workspace: String,
    pub task_id: String,
    pub session_key: String,
    pub source_agent: String,
    pub question: String,
    pub options: Vec<String>,
    pub status: String,
    pub answer: Option<String>,
    pub answered_by: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    pub answered_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatrolCardRecord {
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub check_prompt: String,
    pub cadence_hint: String,
    pub priority: String,
    pub status: String,
    pub last_checked_at: Option<String>,
    pub last_result: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleDirectiveRecord {
    pub id: String,
    pub action: String,
    pub target_schedule: String,
    pub cron: String,
    pub trigger_description: String,
    pub query_override: String,
    pub reason: String,
    pub status: String,
    pub ack_note: Option<String>,
    pub created_at: String,
    pub acked_at: Option<String>,
    #[serde(default)]
    pub owner_account: String,
    #[serde(default)]
    pub bot_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliWorkerRecord {
    pub id: String,
    pub workspace: String,
    pub engine: String,
    pub prompt: String,
    pub task_id: String,
    pub worktree_path: String,
    pub branch: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output_tail: String,
    pub preview_url: String,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotBlueprintRecord {
    pub id: String,
    pub name: String,
    pub role: String,
    pub workspace: String,
    pub tool_profile: String,
    pub autonomy_level: String,
    pub prompt: String,
    pub notify_condition: String,
    pub cadence_hint: String,
    pub cooldown_mins: i64,
    pub memory_notes: String,
    pub consecutive_failures: i64,
    pub max_failures: i64,
    pub status: String,
    pub last_run_at: Option<String>,
    pub last_outcome: Option<String>,
    pub last_summary: Option<String>,
    #[serde(default)]
    pub watermark: String,
    #[serde(default)]
    pub active_window_hours: i64,
    #[serde(default)]
    pub pending_publish: String,
    #[serde(default)]
    pub owner_account: String,
    #[serde(default)]
    pub bot_kind: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteScheduleRecord {
    pub id: String,
    pub peer_client: String,
    pub remote_id: String,
    pub name: String,
    pub cadence: String,
    pub status: String,
    pub notes: String,
    pub last_synced_at: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub owner_account: String,
    #[serde(default)]
    pub bot_ids: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BotHeartbeatMeta {
    pub last_heartbeat_at: Option<String>,
    pub last_peer_client: String,
    pub total_heartbeats: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BotAccountHeartbeatRecord {
    pub owner_account: String,
    pub last_heartbeat_at: Option<String>,
    pub last_peer_client: String,
    pub last_caller_account: String,
    pub last_bot_ids: String,
    pub last_verify_status: String,
    pub last_verify_note: String,
    pub total_heartbeats: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotDispatchMessageRecord {
    pub id: i64,
    pub dispatch_id: String,
    pub workspace: String,
    pub bot_id: String,
    pub bot_name: String,
    /// One of: `user_task`, `mail_sent`, `received`, `working`, `done`, `failed`, `system`
    pub stage: String,
    /// `user`, `system`, or peer client name (e.g. `Gemini`)
    pub sender: String,
    pub content: String,
    /// Task lifecycle status: `pending`, `mail_sent`, `received`, `working`, `done`, `failed`
    pub status: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub parent_dispatch_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveDispatchCount {
    pub running: usize,
    pub waiting: usize,
    pub queued: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpsReportRow {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub count: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub recommendation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpsReportRecord {
    pub id: i64,
    pub created_at: String,
    pub task_id: String,
    pub task_name: String,
    pub task_kind: String,
    pub scope: String,
    pub trigger_source: String,
    pub status: String,
    pub risk_level: String,
    pub summary: String,
    pub rows: Vec<OpsReportRow>,
    pub raw_output: String,
    pub duration_ms: i64,
    pub notified_email: bool,
    pub notified_webhook: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelMessageRecord {
    pub id: i64,
    pub created_at: String,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_kind: String,
    pub direction: String,
    pub peer_id: String,
    pub sender_name: String,
    pub content: String,
    pub status: String,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRecord {
    pub id: i64,
    pub timestamp: String,
    pub token_name: String,
    pub client_ip: String,
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub request_host: String,
    #[serde(default)]
    pub forward_via: String,
    pub tool_name: String,
    pub args_summary: String,
    pub duration_ms: i64,
    pub status: String,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSummary {
    pub id: i64,
    pub batch_id: String,
    pub timestamp: String,
    pub token_name: String,
    pub workspace: String,
    pub rel_path: String,
    pub abs_path: String,
    pub operation: String,
    pub existed: bool,
    pub size_bytes: usize,
    pub rolled_back: bool,
    #[serde(default)]
    pub task_id: String,
}

#[derive(Debug, Clone)]
pub struct SnapshotFull {
    pub summary: SnapshotSummary,
    pub original_blob: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConversationRecord {
    pub id: i64,
    pub timestamp: String,
    pub workspace: String,
    pub source_agent: String,
    pub token_name: String,
    pub session_key: String,
    pub direction: String,
    pub summary: String,
    pub content: String,
    #[serde(default)]
    pub task_mode: String,
    #[serde(default)]
    pub task_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestratorThreadRecord {
    pub id: String,
    pub session_key: String,
    pub magpie_session: String,
    pub workspace: String,
    pub task_id: String,
    pub role: String,
    pub model: String,
    pub title: String,
    pub messages_json: String,
    pub turn_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestratorCallRecord {
    pub id: i64,
    pub timestamp: String,
    pub session_key: String,
    pub thread_id: String,
    pub magpie_session: String,
    pub workspace: String,
    pub task_id: String,
    pub source_agent: String,
    pub role: String,
    pub model: String,
    pub provider: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_1h: u64,
    pub reasoning_tokens: u64,
    pub cache_unknown: bool,
    pub cost_usd: f64,
    pub duration_ms: i64,
    pub status: String,
    pub error_message: Option<String>,
    pub prompt_preview: String,
    pub response_preview: String,
    /// Magpie-aligned single-call cache hit rate (`None` when `cache_unknown` or prompt denominator is 0)
    pub hit_rate: Option<f64>,
    pub all_tokens: u64,
    pub no_cache_tokens: u64,
}

/// Magpie-aligned exclusive-bucket token totals & cache hit rate.
/// - `all_tokens = input + output + cache_read + cache_write`
/// - `no_cache_tokens = input + output`
/// - `hit_rate = cache_read / (input + cache_read + cache_write)` computed ONLY over calls with `cache_unknown == false`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenTotals {
    pub calls: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_1h: u64,
    pub reasoning_tokens: u64,
    pub all_tokens: u64,
    pub no_cache_tokens: u64,
    pub cache_covered_calls: u64,
    pub cache_unknown_calls: u64,
    pub hit_rate: Option<f64>,
    pub cost_usd: f64,
    #[serde(skip)]
    hit_num: u64,
    #[serde(skip)]
    hit_den: u64,
}

impl TokenTotals {
    #[allow(clippy::too_many_arguments)]
    pub fn add_call(
        &mut self,
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        cache_write_1h: u64,
        reasoning: u64,
        cache_unknown: bool,
        cost_usd: f64,
        is_error: bool,
    ) {
        self.calls += 1;
        if is_error {
            self.errors += 1;
        }
        self.input_tokens = self.input_tokens.saturating_add(input);
        self.output_tokens = self.output_tokens.saturating_add(output);
        self.cache_read = self.cache_read.saturating_add(cache_read);
        self.cache_write = self.cache_write.saturating_add(cache_write);
        self.cache_write_1h = self.cache_write_1h.saturating_add(cache_write_1h);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(reasoning);
        self.all_tokens = self
            .input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write);
        self.no_cache_tokens = self.input_tokens.saturating_add(self.output_tokens);
        self.cost_usd += cost_usd;
        if cache_unknown {
            self.cache_unknown_calls += 1;
        } else {
            let prompt_den = input.saturating_add(cache_read).saturating_add(cache_write);
            if prompt_den > 0 {
                self.cache_covered_calls += 1;
                self.hit_num = self.hit_num.saturating_add(cache_read);
                self.hit_den = self.hit_den.saturating_add(prompt_den);
            } else {
                self.cache_unknown_calls += 1;
            }
        }
        self.hit_rate = if self.hit_den > 0 {
            Some(self.hit_num as f64 / self.hit_den as f64)
        } else {
            None
        };
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpSessionSummary {
    pub session_key: String,
    pub title: String,
    pub workspace: String,
    pub task_id: String,
    pub source_agent: String,
    pub thread_count: u64,
    pub conversation_count: u64,
    pub models: Vec<String>,
    pub totals: TokenTotals,
    /// Objective MCP tool calls attributed to this session's workspace & time window (excluding agent_log)
    pub mcp_tool_calls: u64,
    /// Objective cumulative duration (ms) of attributed MCP tool calls
    pub mcp_tool_duration_ms: u64,
    /// Objective cumulative req_bytes + resp_bytes recorded on attributed MCP tool calls
    pub mcp_payload_bytes: u64,
    /// Coarse estimated tokens for pure MCP sessions (conversation text + tool I/O payload; clearly labeled as estimate)
    pub est_mcp_tokens: u64,
    pub first_at: String,
    pub last_at: String,
}

/// Estimate token count for mixed Chinese/English text (~1.5 CJK chars/tok, ~4 ASCII chars/tok).
pub fn estimate_text_tokens(text: &str) -> u64 {
    let mut ascii = 0u64;
    let mut non_ascii = 0u64;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ascii.div_ceil(4) + (non_ascii * 2).div_ceil(3)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpSessionDetail {
    pub summary: McpSessionSummary,
    pub conversations: Vec<AgentConversationRecord>,
    pub threads: Vec<OrchestratorThreadRecord>,
    pub calls: Vec<OrchestratorCallRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUsageRow {
    pub model: String,
    pub provider: String,
    pub totals: TokenTotals,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyUsageRow {
    pub day: String,
    pub totals: TokenTotals,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageOverview {
    pub totals: TokenTotals,
    pub session_count: u64,
    pub thread_count: u64,
    pub by_model: Vec<ModelUsageRow>,
    pub top_sessions: Vec<McpSessionSummary>,
    pub daily: Vec<DailyUsageRow>,
}

#[derive(Debug, Clone)]
pub struct OAuthRefreshRow {
    #[allow(dead_code)]
    pub token_hash: String,
    pub client_id: String,
    #[allow(dead_code)]
    pub policy_id: String,
    #[allow(dead_code)]
    pub allowed_workspaces: Vec<String>,
    pub expires_at: String,
    pub replaced_at: Option<String>,
    #[allow(dead_code)]
    pub replaced_by_hash: Option<String>,
}

pub struct Database {
    conn: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    reader_idx: std::sync::atomic::AtomicUsize,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open SQLite database at {}", path.display()))?;
        conn.set_prepared_statement_cache_capacity(128);
        Self::migrate_schema(&conn)?;
        conn.execute_batch(SCHEMA_SQL)
            .context("failed to initialize SQLite schema")?;

        let mut readers = Vec::with_capacity(4);
        let ro_flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        for _ in 0..4 {
            if let Ok(rconn) = Connection::open_with_flags(path, ro_flags) {
                rconn.set_prepared_statement_cache_capacity(128);
                let _ = rconn.execute_batch(
                    "PRAGMA query_only = ON; PRAGMA busy_timeout = 5000; PRAGMA temp_store = MEMORY; PRAGMA cache_size = -8000; PRAGMA mmap_size = 67108864;",
                );
                readers.push(Mutex::new(rconn));
            }
        }

        Ok(Self {
            conn: Mutex::new(conn),
            readers,
            reader_idx: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    /// Run a blocking SQLite operation on Tokio's dedicated blocking thread pool so
    /// mutex contention or disk fsync never stalls async runtime worker threads.
    pub async fn run<T, F>(self: &std::sync::Arc<Self>, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Database) -> Result<T> + Send + 'static,
    {
        let db = std::sync::Arc::clone(self);
        tokio::task::spawn_blocking(move || f(&db))
            .await
            .map_err(|e| anyhow::anyhow!("database blocking task failed: {}", e))?
    }

    /// Non-blocking async wrapper for `insert_snapshot_with_task` (offloads SQLite blob write to blocking pool).
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_snapshot_with_task_async(
        self: &std::sync::Arc<Self>,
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
        let batch_id = batch_id.to_string();
        let token_name = token_name.to_string();
        let workspace = workspace.to_string();
        let rel_path = rel_path.to_string();
        let abs_path = abs_path.to_string();
        let operation = operation.to_string();
        let original_blob = original_blob.map(|b| b.to_vec());
        let task_id = task_id.to_string();
        self.run(move |db| {
            db.insert_snapshot_with_task(
                &batch_id,
                &token_name,
                &workspace,
                &rel_path,
                &abs_path,
                &operation,
                existed,
                original_blob.as_deref(),
                &task_id,
            )
        })
        .await
    }

    /// Non-blocking async wrapper for `insert_audit_with_context`.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_audit_with_context_async(
        self: &std::sync::Arc<Self>,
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
        let token_name = token_name.to_string();
        let client_ip = client_ip.to_string();
        let workspace = workspace.to_string();
        let request_host = request_host.to_string();
        let forward_via = forward_via.to_string();
        let tool_name = tool_name.to_string();
        let args_summary = args_summary.to_string();
        let status = status.to_string();
        let error_message = error_message.map(String::from);
        self.run(move |db| {
            db.insert_audit_with_context(
                &token_name,
                &client_ip,
                &workspace,
                &request_host,
                &forward_via,
                &tool_name,
                &args_summary,
                duration_ms,
                &status,
                error_message.as_deref(),
            )
        })
        .await
    }

    /// Non-blocking async wrapper for `insert_audit_with_payload`.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_audit_with_payload_async(
        self: &std::sync::Arc<Self>,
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
        let token_name = token_name.to_string();
        let client_ip = client_ip.to_string();
        let workspace = workspace.to_string();
        let request_host = request_host.to_string();
        let forward_via = forward_via.to_string();
        let tool_name = tool_name.to_string();
        let args_summary = args_summary.to_string();
        let status = status.to_string();
        let error_message = error_message.map(String::from);
        self.run(move |db| {
            db.insert_audit_with_payload(
                &token_name,
                &client_ip,
                &workspace,
                &request_host,
                &forward_via,
                &tool_name,
                &args_summary,
                duration_ms,
                &status,
                error_message.as_deref(),
                req_bytes,
                resp_bytes,
            )
        })
        .await
    }

    fn write_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        if !self.readers.is_empty() {
            let idx = self
                .reader_idx
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                % self.readers.len();
            return self.readers[idx].lock().unwrap_or_else(|e| e.into_inner());
        }
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn migrate_schema(conn: &Connection) -> Result<()> {
        // Smooth migration for existing databases created before `audit_logs.workspace` existed
        let table_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='audit_logs')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if table_exists {
            let mut stmt = conn.prepare("PRAGMA table_info(audit_logs)")?;
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.iter().any(|c| c == "workspace") {
                conn.execute(
                    "ALTER TABLE audit_logs ADD COLUMN workspace TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "request_host") {
                conn.execute(
                    "ALTER TABLE audit_logs ADD COLUMN request_host TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "forward_via") {
                conn.execute(
                    "ALTER TABLE audit_logs ADD COLUMN forward_via TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "req_bytes") {
                conn.execute(
                    "ALTER TABLE audit_logs ADD COLUMN req_bytes INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "resp_bytes") {
                conn.execute(
                    "ALTER TABLE audit_logs ADD COLUMN resp_bytes INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
        }
        let snap_table_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='file_snapshots')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if snap_table_exists {
            let mut stmt = conn.prepare("PRAGMA table_info(file_snapshots)")?;
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.iter().any(|c| c == "task_id") {
                conn.execute(
                    "ALTER TABLE file_snapshots ADD COLUMN task_id TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }
        let conv_table_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='agent_conversations')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if conv_table_exists {
            let mut stmt = conn.prepare("PRAGMA table_info(agent_conversations)")?;
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.iter().any(|c| c == "task_mode") {
                conn.execute(
                    "ALTER TABLE agent_conversations ADD COLUMN task_mode TEXT NOT NULL DEFAULT 'auto'",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "task_id") {
                conn.execute(
                    "ALTER TABLE agent_conversations ADD COLUMN task_id TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }
        let bot_table_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='bot_blueprints')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if bot_table_exists {
            let mut stmt = conn.prepare("PRAGMA table_info(bot_blueprints)")?;
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.iter().any(|c| c == "watermark") {
                conn.execute(
                    "ALTER TABLE bot_blueprints ADD COLUMN watermark TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "active_window_hours") {
                conn.execute(
                    "ALTER TABLE bot_blueprints ADD COLUMN active_window_hours INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "pending_publish") {
                conn.execute(
                    "ALTER TABLE bot_blueprints ADD COLUMN pending_publish TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "owner_account") {
                conn.execute(
                    "ALTER TABLE bot_blueprints ADD COLUMN owner_account TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.iter().any(|c| c == "bot_kind") {
                conn.execute(
                    "ALTER TABLE bot_blueprints ADD COLUMN bot_kind TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }
        // Migrate bot_dispatch_messages (task_id)
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(bot_dispatch_messages)") {
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.is_empty() && !cols.iter().any(|c| c == "task_id") {
                conn.execute(
                    "ALTER TABLE bot_dispatch_messages ADD COLUMN task_id TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !cols.is_empty() && !cols.iter().any(|c| c == "parent_dispatch_id") {
                conn.execute(
                    "ALTER TABLE bot_dispatch_messages ADD COLUMN parent_dispatch_id TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }
        // Migrate schedule_directives (owner_account, bot_id)
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(schedule_directives)") {
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.is_empty() {
                if !cols.iter().any(|c| c == "owner_account") {
                    conn.execute(
                        "ALTER TABLE schedule_directives ADD COLUMN owner_account TEXT NOT NULL DEFAULT ''",
                        [],
                    )?;
                }
                if !cols.iter().any(|c| c == "bot_id") {
                    conn.execute(
                        "ALTER TABLE schedule_directives ADD COLUMN bot_id TEXT NOT NULL DEFAULT ''",
                        [],
                    )?;
                }
            }
        }
        // Migrate remote_schedules (owner_account, bot_ids)
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(remote_schedules)") {
            let cols: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .flatten()
                .collect();
            if !cols.is_empty() {
                if !cols.iter().any(|c| c == "owner_account") {
                    conn.execute(
                        "ALTER TABLE remote_schedules ADD COLUMN owner_account TEXT NOT NULL DEFAULT ''",
                        [],
                    )?;
                }
                if !cols.iter().any(|c| c == "bot_ids") {
                    conn.execute(
                        "ALTER TABLE remote_schedules ADD COLUMN bot_ids TEXT NOT NULL DEFAULT ''",
                        [],
                    )?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.set_prepared_statement_cache_capacity(128);
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self {
            conn: Mutex::new(conn),
            readers: Vec::new(),
            reader_idx: std::sync::atomic::AtomicUsize::new(0),
        })
    }
}

mod audit_snapshots;
mod ops_channels;
mod patrol_bots;
mod sessions_usage;
