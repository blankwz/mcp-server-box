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
        let ro_flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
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

    fn write_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        if !self.readers.is_empty() {
            let idx = self
                .reader_idx
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                % self.readers.len();
            return self.readers[idx]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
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

        let rows = stmt.query_map(params![tool_pat, status_pat, ws_pat, kw_pat, limit], |row| {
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
        })?;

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
                conn.execute("DELETE FROM audit_logs WHERE timestamp < ?1", params![cutoff])?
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
        let ws_json = serde_json::to_string(allowed_workspaces).unwrap_or_else(|_| "[]".to_string());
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
        let mut stmt = conn.prepare(
            "SELECT id FROM file_snapshots WHERE batch_id = ?1 ORDER BY id DESC",
        )?;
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
        let params_refs: Vec<&dyn rusqlite::ToSql> =
            bind_vals.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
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
        let affected = conn.execute("DELETE FROM agent_conversations WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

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

    pub fn get_orchestrator_thread(&self, thread_id: &str) -> Result<Option<OrchestratorThreadRecord>> {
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
        let (calls, tokens): (i64, i64) = stmt.query_row(params![session_key], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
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

        let params_refs: Vec<&dyn rusqlite::ToSql> =
            bind_vals.iter().map(|s| s as &dyn rusqlite::ToSql).collect();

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
                let (sk, tid, ts, ws, task_id, agent, model, inp, out, cr, cw, cw1h, reas, cu, cost, status, preview) = r?;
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
                acc.totals.add_call(
                    inp,
                    out,
                    cr,
                    cw,
                    cw1h,
                    reas,
                    cu,
                    cost,
                    status != "ok",
                );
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
                acc.est_conv_tokens = acc.est_conv_tokens.saturating_add(estimate_text_tokens(&content));
                if dir == "user_input" && !summary.trim().is_empty() && acc.title.is_empty() {
                    acc.title = summary.trim().to_string();
                }
            }
        }

        let kw = keyword.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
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
            let params_refs: Vec<&dyn rusqlite::ToSql> =
                bind_vals.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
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
                entry.1.add_call(inp, out, cr, cw, cw1h, reas, cu, cost, is_err);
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
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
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
            let checked_at = if mark_checked { Some(now.clone()) } else { None };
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
            let checked_at = if mark_checked { Some(now.clone()) } else { None };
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
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            binds.push(ws.to_string());
            sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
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
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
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
        Ok(Some(stmt.query_row(params![id], map_schedule_directive_row)?))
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

    pub fn list_bot_account_heartbeats(&self, limit: usize) -> Result<Vec<BotAccountHeartbeatRecord>> {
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

    pub fn upsert_remote_schedule(
        &self,
        peer_client: &str,
        remote_id: &str,
        name: &str,
        cadence: &str,
        status: &str,
        notes: &str,
    ) -> Result<RemoteScheduleRecord> {
        self.upsert_remote_schedule_scoped(peer_client, remote_id, name, cadence, status, notes, "", "")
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
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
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
                     workspace = CASE WHEN ?3 != '' THEN ?3 ELSE workspace END,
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
                    workspace,
                    if tool_profile.is_empty() { "patrol-only" } else { tool_profile },
                    if autonomy_level.is_empty() { "L1" } else { autonomy_level },
                    prompt,
                    notify_condition,
                    if cadence_hint.is_empty() { "every 4 hours" } else { cadence_hint },
                    cooldown_mins.unwrap_or(60).clamp(0, 10080),
                    memory_notes.unwrap_or(""),
                    max_failures.unwrap_or(3).clamp(1, 20),
                    if status.is_empty() { "active" } else { status },
                    now
                ],
            )?;
        }
        let mut stmt = conn.prepare(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![id], map_bot_blueprint_row)?)
    }

    #[allow(dead_code)]
    pub fn get_bot_blueprint(&self, id: &str) -> Result<Option<BotBlueprintRecord>> {
        let conn = self.write_conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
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
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account FROM bot_blueprints WHERE 1=1",
        );
        let mut binds: Vec<String> = Vec::new();
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            binds.push(st.to_string());
            sql.push_str(&format!(" AND status = ?{}", binds.len()));
        }
        if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
            binds.push(ws.to_string());
            sql.push_str(&format!(" AND workspace = ?{}", binds.len()));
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
            params![next_fail, next_status, now, outcome, summary, memory_notes, id],
        )?;
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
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
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn set_bot_owner_account(&self, id: &str, owner_account: &str) -> Result<Option<BotBlueprintRecord>> {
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
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
             FROM bot_blueprints WHERE id = ?1",
        )?;
        Ok(Some(stmt.query_row(params![id], map_bot_blueprint_row)?))
    }

    pub fn set_bot_workspace(&self, id: &str, workspace: &str) -> Result<Option<BotBlueprintRecord>> {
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
            "SELECT id, name, role, workspace, tool_profile, autonomy_level, prompt, notify_condition, cadence_hint, cooldown_mins, memory_notes, consecutive_failures, max_failures, status, last_run_at, last_outcome, last_summary, watermark, active_window_hours, pending_publish, created_at, updated_at, owner_account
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
    Ok(BotBlueprintRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        role: row.get(2)?,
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

fn map_remote_schedule_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<RemoteScheduleRecord> {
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
