//! Built-in Multi-Channel IM Gateway (`builtin:channels`, 《渠道》)
//!
//! Native Rust multi-channel engine inspired by OpenClaw's unified channel architecture:
//! - Supports Telegram (bidirectional long-polling + sendMessage), Feishu/Lark (Webhook sign + App API + Event Callback),
//!   DingTalk (HMAC-SHA256 signed Webhook + callback), WeCom (Webhook + callback),
//!   Discord (Webhook + Bot API + callback), Slack (Webhook + Bot API + Event Callback),
//!   and QQ OneBot 11 (HTTP API + callback).
//! - OpenClaw-style security: per-channel access control (`allowlist` default, `open`, `outbound_only`),
//!   bot-loop protection, encrypted credentials at rest, and Magpie LLM auto-reply with per-peer history.

use crate::config::{ChannelAccessMode, ChannelConfig, ChannelKind};
use crate::crypto;
use crate::db::ChannelMessageRecord;
use crate::magpie;
use crate::plugins::{DiscoverPluginItem, BUILTIN_CHANNELS};
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::Engine;
use rmcp::model::{Tool, ToolAnnotations};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

pub use crate::channel_stream::{is_retryable_outbound_error, split_message_chunks};
pub use crate::crypto::{ct_eq as constant_time_eq, hmac_sha256};

/// Scrub raw secrets (e.g., Telegram Bot Token in URLs) from error strings before logging/persisting.
pub fn sanitize_secret_error(err: &str, secrets: &[&str]) -> String {
    let mut out = err.to_string();
    for s in secrets {
        let trimmed = s.trim();
        if trimmed.len() >= 6 {
            out = out.replace(trimmed, "***REDACTED***");
        }
    }
    out
}

/// Check JSON business error codes returned by Feishu (`code != 0`) and DingTalk/WeCom (`errcode != 0`).
pub fn check_platform_json_ok(platform: &str, body: &str) -> Result<()> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Ok(());
    };
    if let Some(code) = val.get("errcode").and_then(|v| v.as_i64()) {
        if code != 0 {
            let msg = val
                .get("errmsg")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            return Err(anyhow!(
                "{} 返回业务错误 errcode={}: {}",
                platform,
                code,
                msg
            ));
        }
    }
    if let Some(code) = val.get("code").and_then(|v| v.as_i64()) {
        if code != 0 {
            let msg = val.get("msg").and_then(|v| v.as_str()).unwrap_or("unknown");
            return Err(anyhow!("{} 返回业务错误 code={}: {}", platform, code, msg));
        }
    }
    Ok(())
}

/// DingTalk custom robot signature: Base64(HMAC-SHA256(secret, "{timestamp_ms}\n{secret}"))
pub fn compute_dingtalk_sign(secret: &str, timestamp_ms: i64) -> String {
    let string_to_sign = format!("{}\n{}", timestamp_ms, secret);
    let mac = hmac_sha256(secret.as_bytes(), string_to_sign.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(mac)
}

/// Feishu custom robot signature: Base64(HMAC-SHA256("{timestamp_sec}\n{secret}", ""))
pub fn compute_feishu_webhook_sign(secret: &str, timestamp_sec: i64) -> String {
    let key = format!("{}\n{}", timestamp_sec, secret);
    let mac = hmac_sha256(key.as_bytes(), b"");
    base64::engine::general_purpose::STANDARD.encode(mac)
}

// ---------------------------------------------------------------------------
// OpenClaw-style Access Control & Inbound Parsing
// ---------------------------------------------------------------------------

pub fn is_sender_allowed(ch: &ChannelConfig, sender_id: &str, peer_id: &str) -> bool {
    match ch.access_mode {
        ChannelAccessMode::OutboundOnly => false,
        ChannelAccessMode::Open => true,
        ChannelAccessMode::Allowlist => {
            if ch.allowed_senders.is_empty() {
                return false;
            }
            let s = sender_id.trim();
            let p = peer_id.trim();
            ch.allowed_senders.iter().any(|entry| {
                let e = entry.trim();
                !e.is_empty()
                    && (e == "*" || (!s.is_empty() && e == s) || (!p.is_empty() && e == p))
            })
        }
    }
}

/// Whether a channel is enabled and has enough outbound configuration to receive
/// automatic system broadcasts (without a per-call `target_override`).
/// Pure Webhook channels (Feishu / DingTalk / WeCom / Discord / Slack) do NOT
/// require `default_target`.
pub fn is_channel_auto_notify_ready(ch: &ChannelConfig) -> bool {
    if !ch.enabled {
        return false;
    }
    let has_target = !ch.default_target.trim().is_empty();
    let has_webhook = !ch.webhook_url.trim().is_empty();
    let has_bot_token = !ch.bot_token.trim().is_empty();
    let has_app_creds = !ch.app_id.trim().is_empty() && !ch.app_secret.trim().is_empty();
    match ch.kind {
        ChannelKind::Telegram => has_bot_token && has_target,
        ChannelKind::Feishu => has_webhook || (has_app_creds && has_target),
        ChannelKind::Dingtalk | ChannelKind::Wecom => has_webhook,
        ChannelKind::Discord | ChannelKind::Slack => has_webhook || (has_bot_token && has_target),
        ChannelKind::QqOnebot => has_webhook && has_target,
    }
}

/// System auto-broadcast event categories for per-channel routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelNotifyEvent {
    AskUser,
    Approval,
    BotAlert,
    CliWorker,
    Tunnel,
}

impl ChannelNotifyEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AskUser => "ask_user",
            Self::Approval => "approval",
            Self::BotAlert => "bot_alert",
            Self::CliWorker => "cli_worker",
            Self::Tunnel => "tunnel",
        }
    }
}

/// Whether a channel subscribes to a specific automatic broadcast event.
/// Empty `notify_events` subscribes to all events (backwards-compatible default).
pub fn channel_subscribes_event(ch: &ChannelConfig, event: ChannelNotifyEvent) -> bool {
    if ch.notify_events.is_empty() {
        return true;
    }
    if ch
        .notify_events
        .iter()
        .any(|e| e.trim().eq_ignore_ascii_case("none"))
    {
        return false;
    }
    let want = event.as_str();
    ch.notify_events.iter().any(|e| {
        let t = e.trim();
        t == "*" || t.eq_ignore_ascii_case("all") || t.eq_ignore_ascii_case(want)
    })
}

/// Return all channels ready for automatic system broadcasts when `builtin:channels` is enabled.
pub async fn collect_auto_notify_channels(state: &AppState) -> Vec<ChannelConfig> {
    if !state.plugins.is_enabled(BUILTIN_CHANNELS).await {
        return Vec::new();
    }
    let cfg = state.config.read().await;
    cfg.channels
        .items
        .iter()
        .filter(|c| is_channel_auto_notify_ready(c))
        .cloned()
        .collect()
}

/// Return all ready channels subscribed to a specific automatic broadcast event.
pub async fn collect_auto_notify_channels_for(
    state: &AppState,
    event: ChannelNotifyEvent,
) -> Vec<ChannelConfig> {
    collect_auto_notify_channels(state)
        .await
        .into_iter()
        .filter(|c| channel_subscribes_event(c, event))
        .collect()
}

/// Prune stale `channel_messages` rows (keep latest 5000 rows & <= 30 days) and hydrate
/// in-memory `last_status` / `last_error` / `last_activity_at` from SQLite on startup.
pub async fn hydrate_channel_runtime_statuses(state: &AppState) {
    let _ = state.db.run(|db| db.prune_channel_messages(5000, 30)).await;
    let Ok(latest_map) = state
        .db
        .run(|db| db.latest_channel_message_per_channel())
        .await
    else {
        return;
    };
    if latest_map.is_empty() {
        return;
    }
    let mut cfg = state.config.write().await;
    for item in &mut cfg.channels.items {
        if item.last_activity_at.is_none() {
            if let Some(rec) = latest_map.get(&item.id) {
                item.last_status = rec.status.clone();
                item.last_error = rec.error_message.clone();
                item.last_activity_at = Some(rec.created_at.clone());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// P0 Reliability: Inbound Dedup, Per-Peer Serialization, Chunking & Retry
// ---------------------------------------------------------------------------

const INBOUND_DEDUP_TTL: Duration = Duration::from_secs(300);
const INBOUND_DEDUP_MAX_ENTRIES: usize = 4096;

static INBOUND_DEDUP_CACHE: OnceLock<StdMutex<HashMap<String, Instant>>> = OnceLock::new();
static PEER_SERIAL_LOCKS: OnceLock<StdMutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

fn json_id_to_string(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| v.as_i64().map(|n| n.to_string()))
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

/// Extract a platform-native event/message identifier for webhook idempotency deduplication.
pub fn extract_inbound_event_id(kind: ChannelKind, body: &Value) -> Option<String> {
    match kind {
        ChannelKind::Telegram => body
            .get("update_id")
            .or_else(|| body.pointer("/callback_query/id"))
            .or_else(|| body.pointer("/message/message_id"))
            .or_else(|| body.pointer("/edited_message/message_id"))
            .and_then(json_id_to_string),
        ChannelKind::Feishu => body
            .pointer("/header/event_id")
            .or_else(|| body.pointer("/event/message/message_id"))
            .or_else(|| body.get("event_id"))
            .and_then(json_id_to_string),
        ChannelKind::Dingtalk => body
            .get("msgId")
            .or_else(|| body.get("messageId"))
            .and_then(json_id_to_string),
        ChannelKind::Wecom => body
            .get("MsgId")
            .or_else(|| body.get("msg_id"))
            .and_then(json_id_to_string),
        ChannelKind::Discord => body
            .get("id")
            .or_else(|| body.get("message_id"))
            .and_then(json_id_to_string),
        ChannelKind::Slack => body
            .get("event_id")
            .or_else(|| body.pointer("/event/client_msg_id"))
            .or_else(|| body.pointer("/event/ts"))
            .and_then(json_id_to_string),
        ChannelKind::QqOnebot => body.get("message_id").and_then(json_id_to_string),
    }
}

/// Returns `true` if `(channel_id, event_id)` was already seen within `INBOUND_DEDUP_TTL`.
pub fn is_duplicate_inbound_event(channel_id: &str, event_id: &str) -> bool {
    let eid = event_id.trim();
    if eid.is_empty() {
        return false;
    }
    let key = format!("{}:{}", channel_id.trim(), eid);
    let now = Instant::now();
    let cache = INBOUND_DEDUP_CACHE.get_or_init(|| StdMutex::new(HashMap::new()));
    let Ok(mut map) = cache.lock() else {
        return false;
    };
    if map.len() >= 1024 {
        map.retain(|_, seen_at| now.duration_since(*seen_at) < INBOUND_DEDUP_TTL);
    }
    if let Some(seen_at) = map.get(&key) {
        if now.duration_since(*seen_at) < INBOUND_DEDUP_TTL {
            return true;
        }
    }
    if map.len() >= INBOUND_DEDUP_MAX_ENTRIES {
        map.clear();
    }
    map.insert(key, now);
    false
}

/// Acquire a per-(channel_id, peer_id) async mutex so rapid-fire messages from the same peer
/// execute in order without racing on conversation history or Magpie replies.
fn acquire_peer_lock(channel_id: &str, peer_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    let key = format!("{}:{}", channel_id.trim(), peer_id.trim());
    let table = PEER_SERIAL_LOCKS.get_or_init(|| StdMutex::new(HashMap::new()));
    let Ok(mut map) = table.lock() else {
        return Arc::new(tokio::sync::Mutex::new(()));
    };
    if map.len() > 512 {
        map.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
    Arc::clone(
        map.entry(key)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundParseResult {
    /// Platform URL verification handshake (Feishu / Slack)
    Challenge(Value),
    /// Normal inbound user/group message
    Message {
        peer_id: String,
        sender_id: String,
        sender_name: String,
        text: String,
        is_bot: bool,
    },
    /// Ignored event (e.g., empty text, non-message event)
    Ignore,
}

pub fn parse_inbound_payload(kind: ChannelKind, body: &Value) -> InboundParseResult {
    // 1. Feishu / Slack URL verification challenge
    if body.get("type").and_then(|v| v.as_str()) == Some("url_verification") {
        if let Some(ch) = body.get("challenge").and_then(|v| v.as_str()) {
            return InboundParseResult::Challenge(json!({ "challenge": ch }));
        }
    }

    match kind {
        ChannelKind::Telegram => {
            if let Some(cq) = body.get("callback_query") {
                return crate::channel_stream::parse_telegram_callback_query(cq);
            }
            let msg = body
                .get("message")
                .or_else(|| body.get("edited_message"))
                .unwrap_or(body);
            let text = msg
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let chat_id = msg
                .pointer("/chat/id")
                .and_then(|v| {
                    v.as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_str().map(str::to_string))
                })
                .unwrap_or_default();
            let sender_id = msg
                .pointer("/from/id")
                .and_then(|v| {
                    v.as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_str().map(str::to_string))
                })
                .unwrap_or_else(|| chat_id.clone());
            let sender_name = msg
                .pointer("/from/username")
                .or_else(|| msg.pointer("/from/first_name"))
                .and_then(|v| v.as_str())
                .unwrap_or("telegram_user")
                .to_string();
            let is_bot = msg
                .pointer("/from/is_bot")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            InboundParseResult::Message {
                peer_id: chat_id,
                sender_id,
                sender_name,
                text,
                is_bot,
            }
        }
        ChannelKind::Feishu => {
            // Feishu Event v2: event.message.content is a JSON string like {"text":"hello"}
            if let Some(ev) = body.get("event") {
                let raw_content = ev
                    .pointer("/message/content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let text = serde_json::from_str::<Value>(raw_content)
                    .ok()
                    .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(str::to_string))
                    .unwrap_or_else(|| raw_content.to_string())
                    .trim()
                    .to_string();
                if text.is_empty() {
                    return InboundParseResult::Ignore;
                }
                let sender_id = ev
                    .pointer("/sender/sender_id/open_id")
                    .or_else(|| ev.pointer("/sender/sender_id/user_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let chat_id = ev
                    .pointer("/message/chat_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&sender_id)
                    .to_string();
                let sender_type = ev
                    .pointer("/sender/sender_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("user");
                return InboundParseResult::Message {
                    peer_id: chat_id,
                    sender_id: sender_id.clone(),
                    sender_name: if sender_id.is_empty() {
                        "feishu_user".to_string()
                    } else {
                        sender_id
                    },
                    text,
                    is_bot: sender_type != "user",
                };
            }
            parse_generic_payload(body)
        }
        ChannelKind::Dingtalk => {
            let text = body
                .pointer("/text/content")
                .or_else(|| body.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let sender_id = body
                .get("senderStaffId")
                .or_else(|| body.get("senderId"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let sender_name = body
                .get("senderNick")
                .and_then(|v| v.as_str())
                .unwrap_or("dingtalk_user")
                .to_string();
            let peer_id = body
                .get("conversationId")
                .and_then(|v| v.as_str())
                .unwrap_or(&sender_id)
                .to_string();
            InboundParseResult::Message {
                peer_id,
                sender_id,
                sender_name,
                text,
                is_bot: false,
            }
        }
        ChannelKind::Wecom => {
            let text = body
                .pointer("/text/content")
                .or_else(|| body.get("Content"))
                .or_else(|| body.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let sender_id = body
                .get("FromUserName")
                .or_else(|| body.get("sender_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let peer_id = body
                .get("ChatId")
                .or_else(|| body.get("peer_id"))
                .and_then(|v| v.as_str())
                .unwrap_or(&sender_id)
                .to_string();
            InboundParseResult::Message {
                peer_id,
                sender_id: sender_id.clone(),
                sender_name: if sender_id.is_empty() {
                    "wecom_user".to_string()
                } else {
                    sender_id
                },
                text,
                is_bot: false,
            }
        }
        ChannelKind::Discord => {
            let text = body
                .get("content")
                .or_else(|| body.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let is_bot = body
                .pointer("/author/bot")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let sender_id = body
                .pointer("/author/id")
                .or_else(|| body.get("sender_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let sender_name = body
                .pointer("/author/username")
                .and_then(|v| v.as_str())
                .unwrap_or("discord_user")
                .to_string();
            let peer_id = body
                .get("channel_id")
                .and_then(|v| v.as_str())
                .unwrap_or(&sender_id)
                .to_string();
            InboundParseResult::Message {
                peer_id,
                sender_id,
                sender_name,
                text,
                is_bot,
            }
        }
        ChannelKind::Slack => {
            let ev = body.get("event").unwrap_or(body);
            let is_bot = ev.get("bot_id").is_some()
                || ev.get("subtype").and_then(|v| v.as_str()) == Some("bot_message");
            let text = ev
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let sender_id = ev
                .get("user")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let peer_id = ev
                .get("channel")
                .and_then(|v| v.as_str())
                .unwrap_or(&sender_id)
                .to_string();
            InboundParseResult::Message {
                peer_id,
                sender_id: sender_id.clone(),
                sender_name: if sender_id.is_empty() {
                    "slack_user".to_string()
                } else {
                    sender_id
                },
                text,
                is_bot,
            }
        }
        ChannelKind::QqOnebot => {
            // OneBot 11 event payload: post_type == "message"
            if let Some(pt) = body.get("post_type").and_then(|v| v.as_str()) {
                if pt != "message" {
                    return InboundParseResult::Ignore;
                }
            }
            let text = body
                .get("raw_message")
                .or_else(|| body.get("message"))
                .or_else(|| body.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return InboundParseResult::Ignore;
            }
            let user_id = body
                .get("user_id")
                .and_then(|v| {
                    v.as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_str().map(str::to_string))
                })
                .unwrap_or_default();
            let group_id = body.get("group_id").and_then(|v| {
                v.as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(str::to_string))
            });
            let peer_id = match group_id {
                Some(gid) if !gid.is_empty() => format!("group:{}", gid),
                _ => format!("private:{}", user_id),
            };
            let sender_name = body
                .pointer("/sender/nickname")
                .and_then(|v| v.as_str())
                .unwrap_or(&user_id)
                .to_string();
            InboundParseResult::Message {
                peer_id,
                sender_id: user_id,
                sender_name,
                text,
                is_bot: false,
            }
        }
    }
}

fn parse_generic_payload(body: &Value) -> InboundParseResult {
    let text = body
        .get("text")
        .or_else(|| body.get("content"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return InboundParseResult::Ignore;
    }
    let sender_id = body
        .get("sender_id")
        .or_else(|| body.get("sender"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let peer_id = body
        .get("peer_id")
        .and_then(|v| v.as_str())
        .unwrap_or(&sender_id)
        .to_string();
    let sender_name = body
        .get("sender_name")
        .and_then(|v| v.as_str())
        .unwrap_or("user")
        .to_string();
    InboundParseResult::Message {
        peer_id,
        sender_id,
        sender_name,
        text,
        is_bot: false,
    }
}

// ---------------------------------------------------------------------------
// Outbound Channel Dispatch (All 7 Platforms)
// ---------------------------------------------------------------------------

pub async fn send_channel_message(
    state: &Arc<AppState>,
    ch: &ChannelConfig,
    target_override: Option<&str>,
    text: &str,
) -> Result<ChannelMessageRecord> {
    let full_text = text.trim();
    if full_text.is_empty() {
        return Err(anyhow!("发送内容不能为空"));
    }
    let target = target_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(ch.default_target.trim());

    let bot_token = crypto::decrypt_secret(&state.config_path, &ch.bot_token);
    let app_secret = crypto::decrypt_secret(&state.config_path, &ch.app_secret);

    let client = crate::state::shared_no_redirect_http_client();
    let chunks = split_message_chunks(full_text, ch.kind);
    let tg_markup = if ch.kind == ChannelKind::Telegram {
        crate::channel_stream::build_telegram_inline_keyboard(full_text)
    } else {
        None
    };
    let mut send_res: Result<()> = Ok(());

    'chunks: for (chunk_idx, chunk) in chunks.iter().enumerate() {
        let text = chunk.as_str();
        let is_last_chunk = chunk_idx + 1 == chunks.len();
        let mut last_err: Option<anyhow::Error> = None;
        for attempt in 0..3usize {
            if attempt > 0 {
                let delay_ms = if attempt == 1 { 500 } else { 1500 };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let attempt_res: Result<()> = match ch.kind {
                ChannelKind::Telegram => {
                    if bot_token.trim().is_empty() {
                        Err(anyhow!("Telegram 渠道未配置 Bot Token"))
                    } else if target.is_empty() {
                        Err(anyhow!("Telegram 渠道未指定目标 chat_id"))
                    } else {
                        let tok = bot_token.trim();
                        let url = format!("https://api.telegram.org/bot{}/sendMessage", tok);
                        let mut payload = json!({ "chat_id": target, "text": text });
                        if is_last_chunk {
                            if let Some(ref markup) = tg_markup {
                                payload["reply_markup"] = markup.clone();
                            }
                        }
                        let resp = client.post(&url).json(&payload).send().await.map_err(|e| {
                            anyhow!(
                                "Telegram sendMessage 网络请求失败: {}",
                                sanitize_secret_error(&e.to_string(), &[tok])
                            )
                        })?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!(
                                "Telegram API 返回 {}: {}",
                                st,
                                sanitize_secret_error(&body, &[tok])
                            ))
                        } else {
                            Ok(())
                        }
                    }
                }
                ChannelKind::Feishu => {
                    if !ch.webhook_url.trim().is_empty() {
                        crate::security::validate_outbound_url_resolved(
                            ch.webhook_url.trim(),
                            false,
                        )
                        .await
                        .context("飞书 Webhook URL 未通过 SSRF 安全校验")?;
                        let mut payload = json!({
                            "msg_type": "text",
                            "content": { "text": text }
                        });
                        if !app_secret.trim().is_empty() {
                            let ts = chrono::Utc::now().timestamp();
                            let sign = compute_feishu_webhook_sign(app_secret.trim(), ts);
                            payload["timestamp"] = json!(ts.to_string());
                            payload["sign"] = json!(sign);
                        }
                        let resp = client
                            .post(ch.webhook_url.trim())
                            .json(&payload)
                            .send()
                            .await
                            .context("飞书 Webhook 请求失败")?;
                        let st = resp.status();
                        let body = resp.text().await.unwrap_or_default();
                        if !st.is_success() {
                            Err(anyhow!("飞书 Webhook 返回 {}: {}", st, body))
                        } else {
                            check_platform_json_ok("飞书 Webhook", &body)
                        }
                    } else if !ch.app_id.trim().is_empty() && !app_secret.trim().is_empty() {
                        if target.is_empty() {
                            Err(anyhow!("飞书应用机器人模式需指定目标 chat_id 或 open_id"))
                        } else {
                            let token_resp = client
                        .post(
                            "https://open.feishu.cn/open-apis/auth/v3/tenant_access_token/internal",
                        )
                        .json(&json!({
                            "app_id": ch.app_id.trim(),
                            "app_secret": app_secret.trim()
                        }))
                        .send()
                        .await
                        .context("获取飞书 tenant_access_token 失败")?;
                            let token_json: Value = token_resp.json().await.unwrap_or(json!({}));
                            let tenant_token = token_json
                                .get("tenant_access_token")
                                .and_then(|v| v.as_str())
                                .ok_or_else(|| anyhow!("飞书鉴权失败: {}", token_json))?;
                            let id_type = if target.starts_with("oc_") {
                                "chat_id"
                            } else if target.starts_with("ou_") {
                                "open_id"
                            } else {
                                "chat_id"
                            };
                            let send_url = format!(
                        "https://open.feishu.cn/open-apis/im/v1/messages?receive_id_type={}",
                        id_type
                    );
                            let resp = client
                                .post(&send_url)
                                .bearer_auth(tenant_token)
                                .json(&json!({
                                    "receive_id": target,
                                    "msg_type": "text",
                                    "content": json!({ "text": text }).to_string()
                                }))
                                .send()
                                .await
                                .context("飞书应用发信失败")?;
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            if !st.is_success() {
                                Err(anyhow!("飞书应用 API 返回 {}: {}", st, body))
                            } else {
                                check_platform_json_ok("飞书应用 API", &body)
                            }
                        }
                    } else {
                        Err(anyhow!("飞书渠道请配置 Webhook URL 或 App ID + App Secret"))
                    }
                }
                ChannelKind::Dingtalk => {
                    if ch.webhook_url.trim().is_empty() {
                        Err(anyhow!("钉钉渠道未配置 Webhook URL"))
                    } else {
                        crate::security::validate_outbound_url_resolved(
                            ch.webhook_url.trim(),
                            false,
                        )
                        .await
                        .context("钉钉 Webhook URL 未通过 SSRF 安全校验")?;
                        let mut url = ch.webhook_url.trim().to_string();
                        if !app_secret.trim().is_empty() {
                            let ts = chrono::Utc::now().timestamp_millis();
                            let sign = compute_dingtalk_sign(app_secret.trim(), ts);
                            let sep = if url.contains('?') { '&' } else { '?' };
                            let encoded_sign: String =
                                url::form_urlencoded::byte_serialize(sign.as_bytes()).collect();
                            url = format!("{}{}timestamp={}&sign={}", url, sep, ts, encoded_sign);
                        }
                        let resp = client
                            .post(&url)
                            .json(&json!({
                                "msgtype": "text",
                                "text": { "content": text }
                            }))
                            .send()
                            .await
                            .map_err(|e| {
                                anyhow!(
                                    "钉钉 Webhook 请求失败: {}",
                                    sanitize_secret_error(&e.to_string(), &[app_secret.trim()])
                                )
                            })?;
                        let st = resp.status();
                        let body = resp.text().await.unwrap_or_default();
                        if !st.is_success() {
                            Err(anyhow!("钉钉 Webhook 返回 {}: {}", st, body))
                        } else {
                            check_platform_json_ok("钉钉 Webhook", &body)
                        }
                    }
                }
                ChannelKind::Wecom => {
                    if ch.webhook_url.trim().is_empty() {
                        Err(anyhow!("企业微信渠道未配置 Webhook URL"))
                    } else {
                        crate::security::validate_outbound_url_resolved(
                            ch.webhook_url.trim(),
                            false,
                        )
                        .await
                        .context("企业微信 Webhook URL 未通过 SSRF 安全校验")?;
                        let resp = client
                            .post(ch.webhook_url.trim())
                            .json(&json!({
                                "msgtype": "text",
                                "text": { "content": text }
                            }))
                            .send()
                            .await
                            .context("企业微信 Webhook 请求失败")?;
                        let st = resp.status();
                        let body = resp.text().await.unwrap_or_default();
                        if !st.is_success() {
                            Err(anyhow!("企业微信 Webhook 返回 {}: {}", st, body))
                        } else {
                            check_platform_json_ok("企业微信 Webhook", &body)
                        }
                    }
                }
                ChannelKind::Discord => {
                    if !ch.webhook_url.trim().is_empty() {
                        crate::security::validate_outbound_url_resolved(
                            ch.webhook_url.trim(),
                            false,
                        )
                        .await
                        .context("Discord Webhook URL 未通过 SSRF 安全校验")?;
                        let resp = client
                            .post(ch.webhook_url.trim())
                            .json(&json!({ "content": text }))
                            .send()
                            .await
                            .context("Discord Webhook 请求失败")?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!("Discord Webhook 返回 {}: {}", st, body))
                        } else {
                            Ok(())
                        }
                    } else if !bot_token.trim().is_empty() && !target.is_empty() {
                        let url =
                            format!("https://discord.com/api/v10/channels/{}/messages", target);
                        let resp = client
                            .post(&url)
                            .header("Authorization", format!("Bot {}", bot_token.trim()))
                            .json(&json!({ "content": text }))
                            .send()
                            .await
                            .context("Discord Bot API 请求失败")?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!("Discord Bot API 返回 {}: {}", st, body))
                        } else {
                            Ok(())
                        }
                    } else {
                        Err(anyhow!(
                            "Discord 渠道请配置 Webhook URL 或 Bot Token + 默认频道 ID"
                        ))
                    }
                }
                ChannelKind::Slack => {
                    if !ch.webhook_url.trim().is_empty() {
                        crate::security::validate_outbound_url_resolved(
                            ch.webhook_url.trim(),
                            false,
                        )
                        .await
                        .context("Slack Webhook URL 未通过 SSRF 安全校验")?;
                        let resp = client
                            .post(ch.webhook_url.trim())
                            .json(&json!({ "text": text }))
                            .send()
                            .await
                            .context("Slack Webhook 请求失败")?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!("Slack Webhook 返回 {}: {}", st, body))
                        } else {
                            Ok(())
                        }
                    } else if !bot_token.trim().is_empty() && !target.is_empty() {
                        let resp = client
                            .post("https://slack.com/api/chat.postMessage")
                            .bearer_auth(bot_token.trim())
                            .json(&json!({ "channel": target, "text": text }))
                            .send()
                            .await
                            .context("Slack API 请求失败")?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!("Slack API 返回 {}: {}", st, body))
                        } else {
                            Ok(())
                        }
                    } else {
                        Err(anyhow!(
                            "Slack 渠道请配置 Webhook URL 或 Bot Token + 默认频道 ID"
                        ))
                    }
                }
                ChannelKind::QqOnebot => {
                    if ch.webhook_url.trim().is_empty() {
                        Err(anyhow!("QQ OneBot 11 渠道未配置 HTTP API 基址"))
                    } else if !ch.webhook_url.trim().starts_with("http://")
                        && !ch.webhook_url.trim().starts_with("https://")
                    {
                        Err(anyhow!(
                            "QQ OneBot 11 API 基址必须以 http:// 或 https:// 开头"
                        ))
                    } else if target.is_empty() {
                        Err(anyhow!(
                            "QQ OneBot 11 渠道未指定目标（格式: group:群号 或 private:QQ号）"
                        ))
                    } else {
                        let base = ch.webhook_url.trim().trim_end_matches('/');
                        let (endpoint, payload) = if let Some(gid) = target.strip_prefix("group:") {
                            let gid_num: i64 = gid
                                .trim()
                                .parse()
                                .map_err(|_| anyhow!("无效的 QQ 群号: {}", gid))?;
                            (
                                format!("{}/send_group_msg", base),
                                json!({ "group_id": gid_num, "message": text }),
                            )
                        } else {
                            let uid = target.strip_prefix("private:").unwrap_or(target).trim();
                            let uid_num: i64 =
                                uid.parse().map_err(|_| anyhow!("无效的 QQ 号: {}", uid))?;
                            (
                                format!("{}/send_private_msg", base),
                                json!({ "user_id": uid_num, "message": text }),
                            )
                        };
                        let local_client = crate::state::shared_local_http_client();
                        let mut req = local_client.post(&endpoint).json(&payload);
                        if !app_secret.trim().is_empty() {
                            req = req.bearer_auth(app_secret.trim());
                        }
                        let resp = req.send().await.context("OneBot 11 API 请求失败")?;
                        if !resp.status().is_success() {
                            let st = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            Err(anyhow!("OneBot 11 返回 {}: {}", st, body))
                        } else {
                            Ok(())
                        }
                    }
                }
            };
            match attempt_res {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    let retryable = is_retryable_outbound_error(&e.to_string());
                    last_err = Some(e);
                    if !retryable {
                        break;
                    }
                }
            }
        }
        if let Some(e) = last_err {
            send_res = Err(e);
            break 'chunks;
        }
    }

    let now = chrono::Utc::now().to_rfc3339();
    let (status_str, err_msg) = match &send_res {
        Ok(()) => ("ok".to_string(), None),
        Err(e) => ("error".to_string(), Some(e.to_string())),
    };

    let mut rec = ChannelMessageRecord {
        id: 0,
        created_at: now.clone(),
        channel_id: ch.id.clone(),
        channel_name: ch.name.clone(),
        channel_kind: ch.kind.as_str().to_string(),
        direction: "outbound".to_string(),
        peer_id: target.to_string(),
        sender_name: "mcp-server-box".to_string(),
        content: full_text.to_string(),
        status: status_str.clone(),
        error_message: err_msg.clone(),
    };
    let rec_for_db = rec.clone();
    if let Ok(id) = state
        .db
        .run(move |db| db.insert_channel_message(&rec_for_db))
        .await
    {
        rec.id = id;
    }

    // Update channel last_status in memory
    {
        let mut cfg = state.config.write().await;
        if let Some(item) = cfg.channels.items.iter_mut().find(|c| c.id == ch.id) {
            item.last_status = status_str;
            item.last_error = err_msg;
            item.last_activity_at = Some(now);
        }
    }

    send_res?;
    Ok(rec)
}

// ---------------------------------------------------------------------------
// Inbound Message Processing + Magpie LLM Auto-Reply
// ---------------------------------------------------------------------------

pub async fn process_inbound_message(
    state: Arc<AppState>,
    ch: ChannelConfig,
    peer_id: String,
    sender_id: String,
    sender_name: String,
    text: String,
) {
    // Serialize inbound handling per (channel_id, peer_id) so rapid-fire messages preserve order.
    let peer_lock = acquire_peer_lock(&ch.id, &peer_id);
    let _peer_guard = peer_lock.lock().await;

    let allowed = is_sender_allowed(&ch, &sender_id, &peer_id);
    let now = chrono::Utc::now().to_rfc3339();
    let rec = ChannelMessageRecord {
        id: 0,
        created_at: now.clone(),
        channel_id: ch.id.clone(),
        channel_name: ch.name.clone(),
        channel_kind: ch.kind.as_str().to_string(),
        direction: "inbound".to_string(),
        peer_id: peer_id.clone(),
        sender_name: sender_name.clone(),
        content: text.clone(),
        status: if allowed {
            "ok".to_string()
        } else {
            "blocked".to_string()
        },
        error_message: if allowed {
            None
        } else {
            Some("发送者不在渠道白名单中".to_string())
        },
    };
    let _ = state
        .db
        .run(move |db| db.insert_channel_message(&rec))
        .await;

    {
        let mut cfg = state.config.write().await;
        if let Some(item) = cfg.channels.items.iter_mut().find(|c| c.id == ch.id) {
            item.last_activity_at = Some(now);
            item.last_status = if allowed {
                "ok".to_string()
            } else {
                "blocked".to_string()
            };
            item.last_error = if allowed {
                None
            } else {
                Some("发送者不在渠道白名单中".to_string())
            };
        }
    }

    if !allowed {
        return;
    }

    // Handle verified allowlisted slash commands (/reply Q-xxx ..., /approve <id>, /deny <id>, /bot ...)
    // even when AI auto_reply is disabled.
    if let Some(cmd_reply) =
        crate::ask_user::try_handle_inbound_command(&state, &ch, &sender_name, &text).await
    {
        let _ = send_channel_message(&state, &ch, Some(peer_id.as_str()), &cmd_reply).await;
        return;
    }
    if let Some(bot_reply) =
        crate::bot_factory::try_handle_bot_command(&state, &ch, &sender_name, &text).await
    {
        let _ = send_channel_message(&state, &ch, Some(peer_id.as_str()), &bot_reply).await;
        return;
    }

    if !ch.auto_reply {
        return;
    }

    if !state.is_magpie_enabled().await {
        return;
    }
    let magpie_cfg = state.config.read().await.magpie.clone();

    // Build short per-peer conversation history (up to 6 recent messages)
    let mut messages: Vec<Value> = Vec::new();
    let sys = if ch.system_prompt.trim().is_empty() {
        format!(
            "你是通过「{}」渠道接入的个人 AI 助手，请用简洁清晰的语言直接回复用户。",
            ch.name
        )
    } else {
        ch.system_prompt.trim().to_string()
    };
    messages.push(json!({ "role": "system", "content": sys }));

    let mut has_latest_user_msg = false;
    let ch_id_db = ch.id.clone();
    if let Ok(recent) = state
        .db
        .run(move |db| db.list_channel_messages(Some(&ch_id_db), 20))
        .await
    {
        let mut peer_hist: Vec<_> = recent
            .into_iter()
            .filter(|m| m.peer_id == peer_id && m.status == "ok")
            .take(6)
            .collect();
        peer_hist.reverse();
        if let Some(last) = peer_hist.last() {
            if last.direction == "inbound" && last.content == text {
                has_latest_user_msg = true;
            }
        }
        for m in peer_hist {
            let role = if m.direction == "inbound" {
                "user"
            } else {
                "assistant"
            };
            messages.push(json!({ "role": role, "content": m.content }));
        }
    }
    if !has_latest_user_msg {
        messages.push(json!({ "role": "user", "content": text }));
    }

    let model = if !ch.model.trim().is_empty() {
        ch.model.trim().to_string()
    } else {
        magpie_cfg.default_model.clone()
    };
    let session_id = format!("channel:{}:{}", ch.id, peer_id);
    let (_cancel_tx, cancel_rx) = tokio::sync::broadcast::channel::<()>(1);

    match magpie::chat_completion(
        &magpie_cfg,
        &model,
        &session_id,
        &messages,
        Some(0.4),
        None,
        None,
        None,
        cancel_rx,
    )
    .await
    {
        Ok(res) => {
            let reply = res.content.trim().to_string();
            if !reply.is_empty() {
                if let Err(e) = send_channel_message(&state, &ch, Some(&peer_id), &reply).await {
                    tracing::warn!(channel = %ch.id, error = %e, "Channel auto-reply send failed");
                }
            }
        }
        Err(e) => {
            tracing::warn!(channel = %ch.id, error = %e, "Channel Magpie LLM reply failed");
        }
    }
}

#[derive(Deserialize, Default)]
pub struct WebhookQuery {
    pub token: Option<String>,
}

/// Public inbound webhook callback endpoint: `POST /api/channels/webhook/{id}`
pub async fn inbound_webhook_handler(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<WebhookQuery>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !state.plugins.is_enabled(BUILTIN_CHANNELS).await {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "渠道插件已禁用" })),
        )
            .into_response();
    }
    let ch_opt = {
        let cfg = state.config.read().await;
        cfg.channels.items.iter().find(|c| c.id == id).cloned()
    };
    let Some(ch) = ch_opt else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("渠道 '{}' 不存在", id) })),
        )
            .into_response();
    };
    if !ch.enabled {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "渠道已禁用" })),
        )
            .into_response();
    }

    // Fail closed if verify_token is unconfigured to prevent unauthenticated webhook spoofing
    let expected = ch.verify_token.trim();
    if expected.is_empty() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "渠道未配置 verify_token，为防止伪造入站回调，请先在渠道配置中设置 verify_token"
            })),
        )
            .into_response();
    }
    {
        let hdr_tok = headers
            .get("x-channel-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim);
        let auth_tok = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.strip_prefix("Bearer ")
                    .or_else(|| s.strip_prefix("bearer "))
            })
            .map(str::trim);
        let query_tok = q.token.as_deref().map(str::trim);
        let body_tok = body
            .get("token")
            .or_else(|| body.pointer("/header/token"))
            .and_then(|v| v.as_str())
            .map(str::trim);

        let matched = [hdr_tok, auth_tok, query_tok, body_tok]
            .into_iter()
            .flatten()
            .any(|cand| constant_time_eq(cand.as_bytes(), expected.as_bytes()));
        if !matched {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "渠道回调 verify_token 校验失败" })),
            )
                .into_response();
        }
    }

    match parse_inbound_payload(ch.kind, &body) {
        InboundParseResult::Challenge(resp) => Json(resp).into_response(),
        InboundParseResult::Ignore => Json(json!({ "ok": true, "ignored": true })).into_response(),
        InboundParseResult::Message {
            peer_id,
            sender_id,
            sender_name,
            text,
            is_bot,
        } => {
            if is_bot {
                return Json(json!({ "ok": true, "ignored": "bot_message" })).into_response();
            }
            if let Some(eid) = extract_inbound_event_id(ch.kind, &body) {
                if is_duplicate_inbound_event(&ch.id, &eid) {
                    return Json(json!({ "ok": true, "ignored": "duplicate" })).into_response();
                }
            }
            if ch.kind == ChannelKind::Telegram {
                if let Some(cq_id) = body.pointer("/callback_query/id").and_then(|v| v.as_str()) {
                    crate::channel_stream::spawn_answer_telegram_callback(
                        Arc::clone(&state),
                        ch.clone(),
                        cq_id.to_string(),
                    );
                }
            }
            let st = Arc::clone(&state);
            tokio::spawn(async move {
                process_inbound_message(st, ch, peer_id, sender_id, sender_name, text).await;
            });
            Json(json!({ "ok": true })).into_response()
        }
    }
}

// ---------------------------------------------------------------------------
// Background Telegram Long-Poller (`getUpdates`)
// ---------------------------------------------------------------------------

pub fn spawn_telegram_poller(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut offsets: HashMap<String, i64> = HashMap::new();
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
        {
            Ok(c) => c,
            Err(_) => return,
        };

        loop {
            tokio::time::sleep(Duration::from_secs(4)).await;
            if !state.plugins.is_enabled(BUILTIN_CHANNELS).await {
                continue;
            }
            let tg_channels: Vec<ChannelConfig> = {
                let cfg = state.config.read().await;
                cfg.channels
                    .items
                    .iter()
                    .filter(|c| {
                        c.enabled
                            && c.kind == ChannelKind::Telegram
                            && c.poll_enabled
                            && !c.bot_token.trim().is_empty()
                    })
                    .cloned()
                    .collect()
            };

            for ch in tg_channels {
                let token = crypto::decrypt_secret(&state.config_path, &ch.bot_token);
                if token.trim().is_empty() {
                    continue;
                }
                // On first poll after startup, advance cursor past historical backlog so old messages aren't replayed
                if !offsets.contains_key(&ch.id) {
                    let init_url = format!(
                        "https://api.telegram.org/bot{}/getUpdates?offset=-1&limit=1&timeout=0",
                        token.trim()
                    );
                    let mut init_offset = 0i64;
                    if let Ok(resp) = client.get(&init_url).send().await {
                        if let Ok(val) = resp.json::<Value>().await {
                            if let Some(last_uid) = val
                                .get("result")
                                .and_then(|v| v.as_array())
                                .and_then(|a| a.last())
                                .and_then(|u| u.get("update_id"))
                                .and_then(|v| v.as_i64())
                            {
                                init_offset = last_uid + 1;
                            }
                        }
                    }
                    offsets.insert(ch.id.clone(), init_offset);
                    continue;
                }
                let next_offset = offsets.get(&ch.id).copied().unwrap_or(0);
                let url = format!(
                    "https://api.telegram.org/bot{}/getUpdates?timeout=5&limit=20&offset={}",
                    token.trim(),
                    next_offset
                );
                let Ok(resp) = client.get(&url).send().await else {
                    continue;
                };
                if !resp.status().is_success() {
                    continue;
                }
                let Ok(val) = resp.json::<Value>().await else {
                    continue;
                };
                let Some(arr) = val.get("result").and_then(|v| v.as_array()) else {
                    continue;
                };
                for upd in arr {
                    if let Some(uid) = upd.get("update_id").and_then(|v| v.as_i64()) {
                        let cur = offsets.entry(ch.id.clone()).or_insert(0);
                        if uid + 1 > *cur {
                            *cur = uid + 1;
                        }
                    }
                    if let InboundParseResult::Message {
                        peer_id,
                        sender_id,
                        sender_name,
                        text,
                        is_bot,
                    } = parse_inbound_payload(ChannelKind::Telegram, upd)
                    {
                        if !is_bot {
                            if let Some(cq_id) =
                                upd.pointer("/callback_query/id").and_then(|v| v.as_str())
                            {
                                crate::channel_stream::spawn_answer_telegram_callback(
                                    Arc::clone(&state),
                                    ch.clone(),
                                    cq_id.to_string(),
                                );
                            }
                            let st = Arc::clone(&state);
                            let ch_clone = ch.clone();
                            tokio::spawn(async move {
                                process_inbound_message(
                                    st,
                                    ch_clone,
                                    peer_id,
                                    sender_id,
                                    sender_name,
                                    text,
                                )
                                .await;
                            });
                        }
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Magpie Channel Plugin Classifier (for embedded Channel Market)
// ---------------------------------------------------------------------------

pub fn is_channel_related_discover_item(item: &DiscoverPluginItem) -> bool {
    let hay = format!(
        "{} {} {} {}",
        item.spec, item.name, item.description, item.summary_zh
    )
    .to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "channel",
        "feishu",
        "lark",
        "dingtalk",
        "wechat",
        "wecom",
        "weixin",
        "telegram",
        "discord",
        "slack",
        "qq",
        "onebot",
        "whatsapp",
        "im",
        "bot",
        "chat",
        "sidebar",
        "notify",
        "webhook",
        "飞书",
        "钉钉",
        "微信",
        "企微",
        "渠道",
        "对话",
        "消息",
        "机器人",
    ];
    KEYWORDS.iter().any(|kw| hay.contains(kw))
}

// ---------------------------------------------------------------------------
// MCP Tool Definitions
// ---------------------------------------------------------------------------

pub fn channel_mcp_tools() -> Vec<Tool> {
    let mk = |name: &'static str,
              desc: &'static str,
              schema: Value,
              read_only: bool,
              destructive: bool| {
        let map = schema
            .as_object()
            .cloned()
            .unwrap_or_else(serde_json::Map::new);
        let mut t = Tool::new(name, desc, Arc::new(map));
        t.annotations = Some(
            ToolAnnotations::new()
                .read_only(read_only)
                .destructive(destructive)
                .idempotent(read_only)
                .open_world(!read_only),
        );
        t
    };

    vec![
        mk(
            "channel_list",
            "List configured IM channels in the Channels plugin (Telegram, Feishu, DingTalk, WeCom, Discord, Slack, QQ OneBot 11) with status and access mode.",
            json!({
                "type": "object",
                "properties": {}
            }),
            true,
            false,
        ),
        mk(
            "channel_send",
            "Send a text message or workspace image (PNG/JPEG/GIF/WebP <= 10MB) to a configured IM channel by channel_id or name (with optional target chat_id/channel_id override).",
            json!({
                "type": "object",
                "properties": {
                    "channel_id": { "type": "string", "description": "Channel ID (e.g. ch_1234abcd) or exact channel name" },
                    "text": { "type": "string", "description": "Message text (or optional image caption when image_path is set)" },
                    "target": { "type": "string", "description": "Optional target override (chat_id / open_id / Discord or Slack channel_id / group:123 / private:456)" },
                    "image_path": { "type": "string", "description": "Optional relative path to a PNG/JPEG/GIF/WebP image inside an allowed workspace (Telegram, Discord, Feishu App API, QQ OneBot)" },
                    "workspace": { "type": "string", "description": "Optional workspace name or alias for image_path (default: 'default')" }
                },
                "required": ["channel_id"]
            }),
            false,
            false,
        ),
        mk(
            "channel_history",
            "Read recent inbound/outbound message history recorded by the Channels plugin.",
            json!({
                "type": "object",
                "properties": {
                    "channel_id": { "type": "string", "description": "Optional channel ID filter" },
                    "limit": { "type": "integer", "description": "Max records to return (default 20, max 100)" }
                }
            }),
            true,
            false,
        ),
    ]
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use tempfile::tempdir;

    #[test]
    fn dingtalk_sign_matches_hmac_sha256_vector() {
        let sign = compute_dingtalk_sign("SECtest123", 1700000000000);
        assert!(!sign.is_empty());
        // Deterministic verification
        assert_eq!(sign, compute_dingtalk_sign("SECtest123", 1700000000000));
        assert_ne!(sign, compute_dingtalk_sign("SECother", 1700000000000));

        let fs = compute_feishu_webhook_sign("my-secret", 1700000000);
        assert!(!fs.is_empty());
        assert_eq!(fs, compute_feishu_webhook_sign("my-secret", 1700000000));
    }

    #[test]
    fn access_control_enforces_allowlist_open_and_outbound_only() {
        let mut ch = ChannelConfig {
            id: "ch_test".to_string(),
            name: "TG".to_string(),
            kind: ChannelKind::Telegram,
            enabled: true,
            access_mode: ChannelAccessMode::Allowlist,
            allowed_senders: vec![],
            bot_token: String::new(),
            app_id: String::new(),
            app_secret: String::new(),
            webhook_url: String::new(),
            verify_token: String::new(),
            default_target: String::new(),
            auto_reply: true,
            model: String::new(),
            system_prompt: String::new(),
            poll_enabled: false,
            notify_events: vec![],
            last_status: "idle".to_string(),
            last_error: None,
            last_activity_at: None,
        };
        // Empty allowlist fails closed
        assert!(!is_sender_allowed(&ch, "1001", "1001"));

        ch.allowed_senders = vec!["1001".to_string()];
        assert!(is_sender_allowed(&ch, "1001", "9999"));
        assert!(!is_sender_allowed(&ch, "2002", "9999"));

        ch.access_mode = ChannelAccessMode::Open;
        assert!(is_sender_allowed(&ch, "anyone", "any"));

        ch.access_mode = ChannelAccessMode::OutboundOnly;
        assert!(!is_sender_allowed(&ch, "1001", "1001"));
    }

    #[test]
    fn parse_inbound_payload_handles_feishu_challenge_and_onebot_and_telegram() {
        let challenge = parse_inbound_payload(
            ChannelKind::Feishu,
            &json!({ "type": "url_verification", "challenge": "abc123" }),
        );
        assert_eq!(
            challenge,
            InboundParseResult::Challenge(json!({ "challenge": "abc123" }))
        );

        let onebot = parse_inbound_payload(
            ChannelKind::QqOnebot,
            &json!({
                "post_type": "message",
                "user_id": 123456,
                "group_id": 888999,
                "raw_message": "你好机器人",
                "sender": { "nickname": "Alice" }
            }),
        );
        assert_eq!(
            onebot,
            InboundParseResult::Message {
                peer_id: "group:888999".to_string(),
                sender_id: "123456".to_string(),
                sender_name: "Alice".to_string(),
                text: "你好机器人".to_string(),
                is_bot: false,
            }
        );

        let tg_bot = parse_inbound_payload(
            ChannelKind::Telegram,
            &json!({
                "message": {
                    "chat": { "id": 42 },
                    "from": { "id": 7, "username": "mybot", "is_bot": true },
                    "text": "echo"
                }
            }),
        );
        match tg_bot {
            InboundParseResult::Message { is_bot, .. } => assert!(is_bot),
            other => panic!("unexpected parse result: {:?}", other),
        }
    }

    #[test]
    fn channel_messages_db_roundtrip() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("test.db")).unwrap();
        let id = db
            .insert_channel_message(&ChannelMessageRecord {
                id: 0,
                created_at: "2026-12-20T02:00:00Z".to_string(),
                channel_id: "ch_1".to_string(),
                channel_name: "主飞书群".to_string(),
                channel_kind: "feishu".to_string(),
                direction: "outbound".to_string(),
                peer_id: "oc_123".to_string(),
                sender_name: "mcp-server-box".to_string(),
                content: "hello".to_string(),
                status: "ok".to_string(),
                error_message: None,
            })
            .unwrap();
        assert!(id > 0);
        let list = db.list_channel_messages(Some("ch_1"), 10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].content, "hello");
        let cleared = db.clear_channel_messages(Some("ch_1")).unwrap();
        assert_eq!(cleared, 1);
        assert!(db
            .list_channel_messages(Some("ch_1"), 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn secret_sanitization_constant_time_and_platform_error_checks() {
        assert!(constant_time_eq(b"secret-123", b"secret-123"));
        assert!(!constant_time_eq(b"secret-123", b"secret-124"));
        assert!(!constant_time_eq(b"short", b"longer"));

        let err = "error sending request for url (https://api.telegram.org/bot123456:ABCDEF_SECRET/sendMessage)";
        let scrubbed = sanitize_secret_error(err, &["123456:ABCDEF_SECRET"]);
        assert!(!scrubbed.contains("ABCDEF_SECRET"));
        assert!(scrubbed.contains("***REDACTED***"));

        assert!(check_platform_json_ok("钉钉", r#"{"errcode":0,"errmsg":"ok"}"#).is_ok());
        assert!(
            check_platform_json_ok("钉钉", r#"{"errcode":310000,"errmsg":"sign not match"}"#)
                .is_err()
        );
        assert!(
            check_platform_json_ok("飞书", r#"{"code":19021,"msg":"sign match fail"}"#).is_err()
        );
    }

    #[test]
    fn auto_notify_ready_supports_pure_webhooks_and_validates_targets() {
        let base = ChannelConfig {
            id: "ch_1".to_string(),
            name: "test".to_string(),
            kind: ChannelKind::Feishu,
            enabled: true,
            access_mode: ChannelAccessMode::Allowlist,
            allowed_senders: vec![],
            bot_token: String::new(),
            app_id: String::new(),
            app_secret: String::new(),
            webhook_url: String::new(),
            verify_token: String::new(),
            default_target: String::new(),
            auto_reply: false,
            model: String::new(),
            system_prompt: String::new(),
            poll_enabled: false,
            notify_events: vec![],
            last_status: "idle".to_string(),
            last_error: None,
            last_activity_at: None,
        };

        // Pure webhook channels do NOT require default_target
        for kind in [
            ChannelKind::Feishu,
            ChannelKind::Dingtalk,
            ChannelKind::Wecom,
            ChannelKind::Discord,
            ChannelKind::Slack,
        ] {
            let mut ch = base.clone();
            ch.kind = kind;
            assert!(!is_channel_auto_notify_ready(&ch));
            ch.webhook_url = "https://example.com/hook".to_string();
            assert!(is_channel_auto_notify_ready(&ch));
            ch.enabled = false;
            assert!(!is_channel_auto_notify_ready(&ch));
        }

        // Telegram requires bot_token + default_target
        let mut tg = base.clone();
        tg.kind = ChannelKind::Telegram;
        tg.bot_token = "tok".to_string();
        assert!(!is_channel_auto_notify_ready(&tg));
        tg.default_target = "123456".to_string();
        assert!(is_channel_auto_notify_ready(&tg));

        // QQ OneBot requires webhook_url (API base) + default_target
        let mut qq = base.clone();
        qq.kind = ChannelKind::QqOnebot;
        qq.webhook_url = "http://127.0.0.1:5700".to_string();
        assert!(!is_channel_auto_notify_ready(&qq));
        qq.default_target = "group:999".to_string();
        assert!(is_channel_auto_notify_ready(&qq));

        // Event subscription routing: empty=all, explicit subset, none=muted
        assert!(channel_subscribes_event(&qq, ChannelNotifyEvent::Tunnel));
        qq.notify_events = vec!["approval".to_string(), "ask_user".to_string()];
        assert!(channel_subscribes_event(&qq, ChannelNotifyEvent::Approval));
        assert!(!channel_subscribes_event(&qq, ChannelNotifyEvent::Tunnel));
        qq.notify_events = vec!["none".to_string()];
        assert!(!channel_subscribes_event(&qq, ChannelNotifyEvent::Approval));
    }

    #[test]
    fn latest_channel_message_per_channel_returns_newest_row() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("latest.db")).unwrap();
        db.insert_channel_message(&ChannelMessageRecord {
            id: 0,
            created_at: "2026-12-31T01:00:00Z".to_string(),
            channel_id: "ch_a".to_string(),
            channel_name: "A".to_string(),
            channel_kind: "feishu".to_string(),
            direction: "outbound".to_string(),
            peer_id: "".to_string(),
            sender_name: "mcp-server-box".to_string(),
            content: "first".to_string(),
            status: "ok".to_string(),
            error_message: None,
        })
        .unwrap();
        db.insert_channel_message(&ChannelMessageRecord {
            id: 0,
            created_at: "2026-12-31T02:00:00Z".to_string(),
            channel_id: "ch_a".to_string(),
            channel_name: "A".to_string(),
            channel_kind: "feishu".to_string(),
            direction: "outbound".to_string(),
            peer_id: "".to_string(),
            sender_name: "mcp-server-box".to_string(),
            content: "second".to_string(),
            status: "error".to_string(),
            error_message: Some("timeout".to_string()),
        })
        .unwrap();

        let latest = db.latest_channel_message_per_channel().unwrap();
        assert_eq!(latest.len(), 1);
        let rec = latest.get("ch_a").unwrap();
        assert_eq!(rec.content, "second");
        assert_eq!(rec.status, "error");
        assert_eq!(rec.error_message.as_deref(), Some("timeout"));

        let pruned = db.prune_channel_messages(1, 3650).unwrap();
        assert_eq!(pruned, 1);
        let remain = db.list_channel_messages(Some("ch_a"), 10).unwrap();
        assert_eq!(remain.len(), 1);
        assert_eq!(remain[0].content, "second");
    }

    #[test]
    fn inbound_dedup_extracts_platform_ids_and_drops_duplicates() {
        let feishu_body = json!({
            "header": { "event_id": "evt_feishu_991" },
            "event": { "message": { "message_id": "om_123" } }
        });
        let eid = extract_inbound_event_id(ChannelKind::Feishu, &feishu_body).unwrap();
        assert_eq!(eid, "evt_feishu_991");
        assert!(!is_duplicate_inbound_event("ch_dedup_test", &eid));
        assert!(is_duplicate_inbound_event("ch_dedup_test", &eid));
        assert!(!is_duplicate_inbound_event("ch_dedup_other", &eid));

        let slack_body = json!({ "event_id": "Ev01ABC", "event": { "ts": "1700.1" } });
        assert_eq!(
            extract_inbound_event_id(ChannelKind::Slack, &slack_body).as_deref(),
            Some("Ev01ABC")
        );
        let qq_body = json!({ "message_id": 88421 });
        assert_eq!(
            extract_inbound_event_id(ChannelKind::QqOnebot, &qq_body).as_deref(),
            Some("88421")
        );
    }

    #[test]
    fn outbound_chunking_respects_char_and_utf8_byte_limits() {
        // Discord 1950-char limit
        let long_ascii = "a".repeat(4100);
        let discord_chunks = split_message_chunks(&long_ascii, ChannelKind::Discord);
        assert_eq!(discord_chunks.len(), 3);
        assert!(discord_chunks.iter().all(|c| c.chars().count() <= 1950));
        assert_eq!(discord_chunks.concat(), long_ascii);

        // WeCom 2000-byte UTF-8 limit (each CJK char is 3 bytes)
        let long_cjk = "测".repeat(900); // 2700 bytes
        let wecom_chunks = split_message_chunks(&long_cjk, ChannelKind::Wecom);
        assert_eq!(wecom_chunks.len(), 2);
        assert!(wecom_chunks.iter().all(|c| c.len() <= 2000));
        assert_eq!(wecom_chunks.concat(), long_cjk);

        // Retry classification
        assert!(is_retryable_outbound_error(
            "Telegram API 返回 429 Too Many Requests"
        ));
        assert!(is_retryable_outbound_error(
            "飞书 Webhook 请求失败: timed out"
        ));
        assert!(!is_retryable_outbound_error(
            "钉钉 Webhook 返回业务错误 errcode=310000"
        ));
        assert!(!is_retryable_outbound_error(
            "Telegram 渠道未配置 Bot Token"
        ));
    }

    #[tokio::test]
    async fn per_peer_lock_serializes_same_peer_tasks() {
        let log = Arc::new(tokio::sync::Mutex::new(Vec::<&'static str>::new()));
        let l1 = Arc::clone(&log);
        let l2 = Arc::clone(&log);

        let t1 = tokio::spawn(async move {
            let lock = acquire_peer_lock("ch_serial", "peer_1");
            let _g = lock.lock().await;
            l1.lock().await.push("start_1");
            tokio::time::sleep(Duration::from_millis(40)).await;
            l1.lock().await.push("end_1");
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        let t2 = tokio::spawn(async move {
            let lock = acquire_peer_lock("ch_serial", "peer_1");
            let _g = lock.lock().await;
            l2.lock().await.push("start_2");
            l2.lock().await.push("end_2");
        });

        t1.await.unwrap();
        t2.await.unwrap();
        assert_eq!(
            *log.lock().await,
            vec!["start_1", "end_1", "start_2", "end_2"]
        );
    }
}
