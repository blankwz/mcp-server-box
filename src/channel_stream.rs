//! No-Public-URL Inbound WebSocket Stream Manager for Feishu & DingTalk (`builtin:channels`).
//!
//! - **Feishu / Lark**: Official `/callback/ws/endpoint` bootstrap + binary Protobuf (`pbbp2.Frame`)
//!   long connection with client-driven Ping heartbeat and immediate 3s event ACK.
//! - **DingTalk**: Official `/v1.0/gateway/connections/open` Stream Mode JSON WebSocket with
//!   `SYSTEM` ping ACK, `CALLBACK` ACK, and `sessionWebhook` reply routing.
//!
//! Reuses `ChannelConfig.poll_enabled` + `app_id` + `app_secret` so home PCs behind NAT can
//! receive inbound IM messages and slash commands without any public domain or tunnel.

use crate::channels::{
    check_platform_json_ok, extract_inbound_event_id, is_duplicate_inbound_event,
    parse_inbound_payload, process_inbound_message, sanitize_secret_error, InboundParseResult,
};
use crate::config::{ChannelConfig, ChannelKind};
use crate::crypto;
use crate::db::ChannelMessageRecord;
use crate::plugins::BUILTIN_CHANNELS;
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

// ---------------------------------------------------------------------------
// Minimal Zero-Dependency Protobuf Codec for Feishu `pbbp2.Frame`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeishuWsFrame {
    pub seq_id: u64,
    pub log_id: u64,
    pub service: i32,
    pub method: i32, // 0 = Control, 1 = Data
    pub headers: Vec<(String, String)>,
    pub payload_encoding: String,
    pub payload_type: String,
    pub payload: Vec<u8>,
    pub log_id_new: String,
}

impl FeishuWsFrame {
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn decode_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() {
        let b = buf[*pos];
        *pos += 1;
        val |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok(val);
        }
        shift += 7;
        if shift >= 64 {
            return Err(anyhow!("protobuf varint overflow"));
        }
    }
    Err(anyhow!("unexpected EOF decoding protobuf varint"))
}

fn encode_bytes_field(field_no: u32, data: &[u8], out: &mut Vec<u8>) {
    if data.is_empty() {
        return;
    }
    encode_varint(((field_no as u64) << 3) | 2, out);
    encode_varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

fn encode_varint_field(field_no: u32, val: u64, out: &mut Vec<u8>) {
    if val == 0 {
        return;
    }
    encode_varint((field_no as u64) << 3, out);
    encode_varint(val, out);
}

pub fn encode_feishu_frame(frame: &FeishuWsFrame) -> Vec<u8> {
    let mut out = Vec::with_capacity(128 + frame.payload.len());
    encode_varint_field(1, frame.seq_id, &mut out);
    encode_varint_field(2, frame.log_id, &mut out);
    encode_varint_field(3, frame.service as u64, &mut out);
    encode_varint_field(4, frame.method as u64, &mut out);
    for (k, v) in &frame.headers {
        let mut hbuf = Vec::with_capacity(k.len() + v.len() + 8);
        encode_bytes_field(1, k.as_bytes(), &mut hbuf);
        encode_bytes_field(2, v.as_bytes(), &mut hbuf);
        encode_varint((5u64 << 3) | 2, &mut out);
        encode_varint(hbuf.len() as u64, &mut out);
        out.extend_from_slice(&hbuf);
    }
    encode_bytes_field(6, frame.payload_encoding.as_bytes(), &mut out);
    encode_bytes_field(7, frame.payload_type.as_bytes(), &mut out);
    encode_bytes_field(8, &frame.payload, &mut out);
    encode_bytes_field(9, frame.log_id_new.as_bytes(), &mut out);
    out
}

fn decode_header_pair(buf: &[u8]) -> Result<(String, String)> {
    let mut pos = 0usize;
    let mut key = String::new();
    let mut val = String::new();
    while pos < buf.len() {
        let tag = decode_varint(buf, &mut pos)?;
        let field_no = (tag >> 3) as u32;
        let wire = (tag & 0x7) as u8;
        match (field_no, wire) {
            (1, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("header key truncated"));
                }
                key = String::from_utf8_lossy(&buf[pos..pos + len]).to_string();
                pos += len;
            }
            (2, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("header value truncated"));
                }
                val = String::from_utf8_lossy(&buf[pos..pos + len]).to_string();
                pos += len;
            }
            (_, 0) => {
                let _ = decode_varint(buf, &mut pos)?;
            }
            (_, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("header field truncated"));
                }
                pos += len;
            }
            (_, 1) => pos = pos.saturating_add(8),
            (_, 5) => pos = pos.saturating_add(4),
            _ => return Err(anyhow!("unsupported protobuf wire type {}", wire)),
        }
    }
    Ok((key, val))
}

pub fn decode_feishu_frame(buf: &[u8]) -> Result<FeishuWsFrame> {
    let mut pos = 0usize;
    let mut f = FeishuWsFrame::default();
    while pos < buf.len() {
        let tag = decode_varint(buf, &mut pos)?;
        let field_no = (tag >> 3) as u32;
        let wire = (tag & 0x7) as u8;
        match (field_no, wire) {
            (1, 0) => f.seq_id = decode_varint(buf, &mut pos)?,
            (2, 0) => f.log_id = decode_varint(buf, &mut pos)?,
            (3, 0) => f.service = decode_varint(buf, &mut pos)? as i32,
            (4, 0) => f.method = decode_varint(buf, &mut pos)? as i32,
            (5, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("frame header truncated"));
                }
                f.headers.push(decode_header_pair(&buf[pos..pos + len])?);
                pos += len;
            }
            (6, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("payload_encoding truncated"));
                }
                f.payload_encoding = String::from_utf8_lossy(&buf[pos..pos + len]).to_string();
                pos += len;
            }
            (7, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("payload_type truncated"));
                }
                f.payload_type = String::from_utf8_lossy(&buf[pos..pos + len]).to_string();
                pos += len;
            }
            (8, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("payload truncated"));
                }
                f.payload = buf[pos..pos + len].to_vec();
                pos += len;
            }
            (9, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("log_id_new truncated"));
                }
                f.log_id_new = String::from_utf8_lossy(&buf[pos..pos + len]).to_string();
                pos += len;
            }
            (_, 0) => {
                let _ = decode_varint(buf, &mut pos)?;
            }
            (_, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return Err(anyhow!("unknown bytes field truncated"));
                }
                pos += len;
            }
            (_, 1) => pos = pos.saturating_add(8),
            (_, 5) => pos = pos.saturating_add(4),
            _ => return Err(anyhow!("unsupported protobuf wire type {}", wire)),
        }
    }
    Ok(f)
}

fn extract_query_i32(raw_url: &str, key: &str) -> i32 {
    let Some((_, query)) = raw_url.split_once('?') else {
        return 0;
    };
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                if let Ok(n) = v.parse::<i32>() {
                    return n;
                }
            }
        }
    }
    0
}

// ---------------------------------------------------------------------------
// Managed Stream Lifecycle Supervisor
// ---------------------------------------------------------------------------

fn stream_fingerprint(ch: &ChannelConfig) -> String {
    format!(
        "{:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}",
        ch.kind,
        ch.enabled,
        ch.poll_enabled,
        ch.app_id,
        ch.app_secret,
        ch.webhook_url,
        ch.default_target,
        ch.auto_reply,
        ch.access_mode,
        ch.allowed_senders.join(",")
    )
}

fn is_stream_eligible(ch: &ChannelConfig) -> bool {
    ch.enabled
        && ch.poll_enabled
        && matches!(ch.kind, ChannelKind::Feishu | ChannelKind::Dingtalk)
        && !ch.app_id.trim().is_empty()
        && !ch.app_secret.trim().is_empty()
}

/// Spawn background supervisor that manages WebSocket long connections for all enabled
/// Feishu and DingTalk channels with `poll_enabled == true`.
pub fn spawn_channel_stream_manager(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut active: HashMap<String, (String, JoinHandle<()>)> = HashMap::new();
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let plugin_on = state.plugins.is_enabled(BUILTIN_CHANNELS).await;
            let desired: Vec<ChannelConfig> = if plugin_on {
                let cfg = state.config.read().await;
                cfg.channels
                    .items
                    .iter()
                    .filter(|c| is_stream_eligible(c))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };

            let desired_ids: std::collections::HashSet<&str> =
                desired.iter().map(|c| c.id.as_str()).collect();
            let to_stop: Vec<String> = active
                .keys()
                .filter(|id| !desired_ids.contains(id.as_str()))
                .cloned()
                .collect();
            for id in to_stop {
                if let Some((_, handle)) = active.remove(&id) {
                    handle.abort();
                }
            }

            for ch in desired {
                let fp = stream_fingerprint(&ch);
                let needs_spawn = match active.get(&ch.id) {
                    Some((old_fp, handle)) => old_fp != &fp || handle.is_finished(),
                    None => true,
                };
                if needs_spawn {
                    if let Some((_, old_handle)) = active.remove(&ch.id) {
                        old_handle.abort();
                    }
                    let st = Arc::clone(&state);
                    let ch_id = ch.id.clone();
                    let handle = tokio::spawn(async move {
                        run_channel_stream_loop(st, ch).await;
                    });
                    active.insert(ch_id, (fp, handle));
                }
            }
        }
    });
}

async fn run_channel_stream_loop(state: Arc<AppState>, ch: ChannelConfig) {
    let mut backoff_secs = 3u64;
    loop {
        let res = match ch.kind {
            ChannelKind::Feishu => run_feishu_ws_once(&state, &ch).await,
            ChannelKind::Dingtalk => run_dingtalk_stream_once(&state, &ch).await,
            _ => return,
        };
        match res {
            Ok(()) => {
                backoff_secs = 3;
                tracing::info!(channel = %ch.id, kind = %ch.kind.as_str(), "Channel stream closed cleanly; reconnecting");
            }
            Err(e) => {
                tracing::warn!(
                    channel = %ch.id,
                    kind = %ch.kind.as_str(),
                    error = %e,
                    retry_secs = backoff_secs,
                    "Channel stream disconnected; backing off"
                );
                backoff_secs = (backoff_secs * 2).min(30);
            }
        }
        tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
    }
}

// ---------------------------------------------------------------------------
// Feishu WebSocket Long Connection (`/callback/ws/endpoint`)
// ---------------------------------------------------------------------------

async fn run_feishu_ws_once(state: &Arc<AppState>, ch: &ChannelConfig) -> Result<()> {
    let app_secret = crypto::decrypt_secret(&state.config_path, &ch.app_secret);
    let client = crate::state::shared_no_redirect_http_client();
    let resp = client
        .post("https://open.feishu.cn/callback/ws/endpoint")
        .header("locale", "zh")
        .json(&json!({
            "AppID": ch.app_id.trim(),
            "AppSecret": app_secret.trim()
        }))
        .send()
        .await
        .context("飞书长连接 bootstrap 请求失败")?;
    let val: Value = resp.json().await.context("解析飞书长连接响应失败")?;
    if val.get("code").and_then(|v| v.as_i64()).unwrap_or(-1) != 0 {
        return Err(anyhow!("飞书长连接鉴权失败: {}", val));
    }
    let ws_url = val
        .pointer("/data/URL")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("飞书长连接响应缺少 data.URL"))?
        .to_string();
    if !ws_url.starts_with("wss://") {
        return Err(anyhow!(
            "SSRF_BLOCKED: 飞书长连接仅允许 wss:// 协议 (got '{}')",
            ws_url
        ));
    }
    let mut ping_secs = val
        .pointer("/data/ClientConfig/PingInterval")
        .and_then(|v| v.as_u64())
        .unwrap_or(120)
        .clamp(15, 300);
    let service_id = extract_query_i32(&ws_url, "service_id");

    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .context("连接飞书 WebSocket 失败")?;
    let (mut write, mut read) = ws_stream.split();
    let mut ping_ticker = tokio::time::interval(Duration::from_secs(ping_secs));
    ping_ticker.tick().await; // skip immediate first tick

    tracing::info!(channel = %ch.id, "Feishu WebSocket long connection established");

    loop {
        tokio::select! {
            _ = ping_ticker.tick() => {
                let ping = FeishuWsFrame {
                    seq_id: 0,
                    log_id: 0,
                    service: service_id,
                    method: 0,
                    headers: vec![("type".to_string(), "ping".to_string())],
                    ..Default::default()
                };
                write.send(WsMessage::Binary(encode_feishu_frame(&ping).into())).await
                    .context("飞书长连接发送 ping 失败")?;
            }
            msg_opt = read.next() => {
                let Some(msg_res) = msg_opt else {
                    return Ok(());
                };
                let msg = msg_res.context("读取飞书 WebSocket 帧失败")?;
                match msg {
                    WsMessage::Binary(bytes) => {
                        let Ok(frame) = decode_feishu_frame(&bytes) else {
                            continue;
                        };
                        if frame.method == 0 {
                            // Control frame (pong may carry updated PingInterval)
                            if let Ok(cfg_json) = serde_json::from_slice::<Value>(&frame.payload) {
                                if let Some(next_ping) = cfg_json.get("PingInterval").and_then(|v| v.as_u64()) {
                                    let clamped = next_ping.clamp(15, 300);
                                    if clamped != ping_secs {
                                        ping_secs = clamped;
                                        ping_ticker = tokio::time::interval(Duration::from_secs(ping_secs));
                                        ping_ticker.tick().await;
                                    }
                                }
                            }
                            continue;
                        }
                        if frame.method == 1 {
                            // Immediately ACK event frame within 3s
                            let mut ack = frame.clone();
                            ack.payload = br#"{"code":200}"#.to_vec();
                            let _ = write.send(WsMessage::Binary(encode_feishu_frame(&ack).into())).await;

                            if frame.header("type") == Some("event") {
                                if let Ok(body) = serde_json::from_slice::<Value>(&frame.payload) {
                                    dispatch_stream_payload(state, ch, ChannelKind::Feishu, &body, None);
                                }
                            }
                        }
                    }
                    WsMessage::Ping(p) => {
                        let _ = write.send(WsMessage::Pong(p)).await;
                    }
                    WsMessage::Close(_) => return Ok(()),
                    _ => {}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DingTalk Stream Mode (`/v1.0/gateway/connections/open`)
// ---------------------------------------------------------------------------

async fn run_dingtalk_stream_once(state: &Arc<AppState>, ch: &ChannelConfig) -> Result<()> {
    let app_secret = crypto::decrypt_secret(&state.config_path, &ch.app_secret);
    let client = crate::state::shared_no_redirect_http_client();
    let resp = client
        .post("https://api.dingtalk.com/v1.0/gateway/connections/open")
        .json(&json!({
            "clientId": ch.app_id.trim(),
            "clientSecret": app_secret.trim(),
            "subscriptions": [
                { "type": "CALLBACK", "topic": "/v1.0/im/bot/messages/get" }
            ],
            "ua": "mcp-server-box"
        }))
        .send()
        .await
        .context("钉钉 Stream 连接申请失败")?;
    if !resp.status().is_success() {
        let st = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("钉钉 Stream 申请返回 {}: {}", st, body));
    }
    let val: Value = resp.json().await.context("解析钉钉 Stream 响应失败")?;
    let endpoint = val
        .get("endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("钉钉 Stream 响应缺少 endpoint"))?;
    let ticket = val
        .get("ticket")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("钉钉 Stream 响应缺少 ticket"))?;
    let sep = if endpoint.contains('?') { '&' } else { '?' };
    let ws_url = format!("{}{}ticket={}", endpoint, sep, ticket);

    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .context("连接钉钉 Stream WebSocket 失败")?;
    let (mut write, mut read) = ws_stream.split();

    tracing::info!(channel = %ch.id, "DingTalk Stream WebSocket connection established");

    while let Some(msg_res) = read.next().await {
        let msg = msg_res.context("读取钉钉 Stream 帧失败")?;
        match msg {
            WsMessage::Text(txt) => {
                let Ok(frame) = serde_json::from_str::<Value>(&txt) else {
                    continue;
                };
                let ftype = frame.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let topic = frame
                    .pointer("/headers/topic")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let message_id = frame
                    .pointer("/headers/messageId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");

                if ftype == "SYSTEM" {
                    if topic == "ping" {
                        let ack = json!({
                            "code": 200,
                            "headers": frame.get("headers").cloned().unwrap_or_else(|| json!({})),
                            "message": "OK",
                            "data": frame.get("data").cloned().unwrap_or(Value::Null)
                        });
                        let _ = write.send(WsMessage::Text(ack.to_string().into())).await;
                    } else if topic == "disconnect" {
                        return Ok(());
                    }
                    continue;
                }

                if ftype == "CALLBACK" {
                    let ack = json!({
                        "code": 200,
                        "headers": {
                            "contentType": "application/json",
                            "messageId": message_id
                        },
                        "message": "OK",
                        "data": "{\"response\":null}"
                    });
                    let _ = write.send(WsMessage::Text(ack.to_string().into())).await;

                    let data_val: Option<Value> = match frame.get("data") {
                        Some(Value::String(s)) => serde_json::from_str(s).ok(),
                        Some(v @ Value::Object(_)) => Some(v.clone()),
                        _ => None,
                    };
                    if let Some(body) = data_val {
                        let session_webhook = body
                            .get("sessionWebhook")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        dispatch_stream_payload(
                            state,
                            ch,
                            ChannelKind::Dingtalk,
                            &body,
                            session_webhook,
                        );
                    }
                }
            }
            WsMessage::Ping(p) => {
                let _ = write.send(WsMessage::Pong(p)).await;
            }
            WsMessage::Close(_) => return Ok(()),
            _ => {}
        }
    }
    Ok(())
}

fn dispatch_stream_payload(
    state: &Arc<AppState>,
    ch: &ChannelConfig,
    kind: ChannelKind,
    body: &Value,
    dingtalk_session_webhook: Option<String>,
) {
    if let InboundParseResult::Message {
        peer_id,
        sender_id,
        sender_name,
        text,
        is_bot,
    } = parse_inbound_payload(kind, body)
    {
        if is_bot {
            return;
        }
        if let Some(eid) = extract_inbound_event_id(kind, body) {
            if is_duplicate_inbound_event(&ch.id, &eid) {
                return;
            }
        }
        let mut ch_for_reply = ch.clone();
        // For DingTalk enterprise bots in Stream mode without a static group webhook_url,
        // route replies directly to the per-message `sessionWebhook` (no custom robot signing).
        if kind == ChannelKind::Dingtalk && ch_for_reply.webhook_url.trim().is_empty() {
            if let Some(sw) = dingtalk_session_webhook {
                ch_for_reply.webhook_url = sw;
                ch_for_reply.app_secret.clear();
            }
        }
        let st = Arc::clone(state);
        tokio::spawn(async move {
            process_inbound_message(st, ch_for_reply, peer_id, sender_id, sender_name, text).await;
        });
    }
}

// ---------------------------------------------------------------------------
// Outbound Chunking, Retry Classifier & Telegram Inline Keyboard Helpers
// ---------------------------------------------------------------------------

/// Safe per-platform `(max_chars, max_bytes)` message limits for outbound chunking.
fn platform_chunk_limits(kind: ChannelKind) -> (usize, usize) {
    match kind {
        ChannelKind::Telegram => (4000, 16_000),
        ChannelKind::Discord => (1950, 8_000),
        ChannelKind::Slack => (3900, 16_000),
        ChannelKind::Wecom => (1800, 2000), // WeCom text webhook enforces 2048 UTF-8 bytes
        ChannelKind::Dingtalk => (4000, 16_000),
        ChannelKind::Feishu => (4000, 16_000),
        ChannelKind::QqOnebot => (3500, 14_000),
    }
}

/// Split long outbound text into platform-safe UTF-8 chunks, preferring newline boundaries.
pub fn split_message_chunks(text: &str, kind: ChannelKind) -> Vec<String> {
    let (max_chars, max_bytes) = platform_chunk_limits(kind);
    if text.chars().count() <= max_chars && text.len() <= max_bytes {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut byte_end = 0usize;
        let mut last_newline_end: Option<usize> = None;
        for (char_count, (idx, ch)) in rest.char_indices().enumerate() {
            let next_bytes = idx + ch.len_utf8();
            if char_count + 1 > max_chars || next_bytes > max_bytes {
                break;
            }
            byte_end = next_bytes;
            if ch == '\n' {
                last_newline_end = Some(next_bytes);
            }
        }
        if byte_end == 0 {
            if let Some((_, ch)) = rest.char_indices().next() {
                byte_end = ch.len_utf8();
            } else {
                break;
            }
        }
        let split_at = if byte_end < rest.len() {
            match last_newline_end {
                Some(nl) if nl >= byte_end * 7 / 10 => nl,
                _ => byte_end,
            }
        } else {
            rest.len()
        };
        let piece = rest[..split_at].trim_end_matches('\r');
        if !piece.is_empty() {
            chunks.push(piece.to_string());
        }
        rest = rest[split_at..].trim_start_matches('\n');
    }
    if chunks.is_empty() {
        chunks.push(text.to_string());
    }
    chunks
}

/// Classify whether an outbound send error is transient (network/429/5xx) and safe to retry.
pub fn is_retryable_outbound_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    if lower.contains("未配置")
        || lower.contains("未指定")
        || lower.contains("ssrf")
        || lower.contains("业务错误")
        || lower.contains("鉴权失败")
        || lower.contains("无效的")
    {
        return false;
    }
    lower.contains("网络请求失败")
        || lower.contains("请求失败")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("429")
        || lower.contains("500")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
}

fn truncate_button_label(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Automatically build a Telegram `reply_markup` (`inline_keyboard`) when the outbound message
/// is a high-risk approval card (`/approve` & `/deny`) or an `ask_user` card with options (`/reply Q-xxx`).
pub fn build_telegram_inline_keyboard(text: &str) -> Option<Value> {
    // 1. One-shot approval card: look for `/approve <id>` and `/deny <id>`
    let mut approve_cmd: Option<String> = None;
    let mut deny_cmd: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("批准一次:") {
            let cmd = rest.trim();
            if cmd.starts_with("/approve ") && cmd.len() <= 64 {
                approve_cmd = Some(cmd.to_string());
            }
        } else if let Some(rest) = trimmed.strip_prefix("拒绝本次:") {
            let cmd = rest.trim();
            if cmd.starts_with("/deny ") && cmd.len() <= 64 {
                deny_cmd = Some(cmd.to_string());
            }
        }
    }
    if let (Some(app), Some(den)) = (approve_cmd, deny_cmd) {
        return Some(json!({
            "inline_keyboard": [[
                { "text": "✅ 批准一次", "callback_data": app },
                { "text": "❌ 拒绝本次", "callback_data": den }
            ]]
        }));
    }

    // 2. Async question (`ask_user`) card: look for `回复方式: /reply <Q-xxx>` + numbered options `  1. ...`
    let mut qid: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("/reply ") {
            let after = &trimmed[pos + 7..];
            if let Some(token) = after.split_whitespace().next() {
                if token.starts_with("Q-") || token.starts_with("q-") {
                    qid = Some(token.to_ascii_uppercase());
                    break;
                }
            }
        }
    }
    let qid = qid?;
    let mut buttons: Vec<Value> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((num_str, opt_text)) = trimmed.split_once(". ") {
            if let Ok(idx) = num_str.parse::<usize>() {
                if (1..=10).contains(&idx) {
                    let cb = format!("/reply {} {}", qid, idx);
                    if cb.len() <= 64 {
                        let label =
                            format!("{}. {}", idx, truncate_button_label(opt_text.trim(), 22));
                        buttons.push(json!({ "text": label, "callback_data": cb }));
                    }
                }
            }
        }
    }
    if buttons.is_empty() {
        return None;
    }
    let rows: Vec<Value> = buttons
        .chunks(2)
        .map(|chunk| Value::Array(chunk.to_vec()))
        .collect();
    Some(json!({ "inline_keyboard": rows }))
}

/// Parse a Telegram `callback_query` update into a standard `InboundParseResult::Message`
/// so button taps flow through the exact same allowlist & slash-command pipeline.
pub fn parse_telegram_callback_query(cq: &Value) -> InboundParseResult {
    let text = cq
        .get("data")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return InboundParseResult::Ignore;
    }
    let sender_id = cq
        .pointer("/from/id")
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    let chat_id = cq
        .pointer("/message/chat/id")
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| sender_id.clone());
    let sender_name = cq
        .pointer("/from/username")
        .or_else(|| cq.pointer("/from/first_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("telegram_user")
        .to_string();
    let is_bot = cq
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

/// Acknowledge a Telegram `callback_query` so the client immediately clears the button spinner.
pub fn spawn_answer_telegram_callback(
    state: Arc<AppState>,
    ch: ChannelConfig,
    callback_query_id: String,
) {
    tokio::spawn(async move {
        let tok = crypto::decrypt_secret(&state.config_path, &ch.bot_token);
        let tok = tok.trim();
        if tok.is_empty() || callback_query_id.trim().is_empty() {
            return;
        }
        let url = format!("https://api.telegram.org/bot{}/answerCallbackQuery", tok);
        let client = crate::state::shared_no_redirect_http_client();
        let _ = client
            .post(&url)
            .json(&json!({ "callback_query_id": callback_query_id, "text": "已收到操作" }))
            .send()
            .await;
    });
}

// ---------------------------------------------------------------------------
// Outbound Image Delivery (Telegram, Discord, Feishu App API, QQ OneBot 11)
// ---------------------------------------------------------------------------

const MAX_CHANNEL_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// Detect image MIME type from magic bytes (PNG, JPEG, GIF, WebP).
pub fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("image/png")
    } else if bytes.len() >= 3 && bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Build a zero-dependency RFC 2046 `multipart/form-data` payload.
pub fn build_multipart_form_data(
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    content_type: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let safe_filename = filename.replace(['"', '\r', '\n'], "_");
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    for (k, v) in fields {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n", k).as_bytes(),
        );
        body.extend_from_slice(v.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
            file_field, safe_filename, content_type
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
    body
}

/// Send an image file (with optional caption) to a configured IM channel and log to SQLite.
pub async fn send_channel_image(
    state: &Arc<AppState>,
    ch: &ChannelConfig,
    target_override: Option<&str>,
    image_path: &std::path::Path,
    caption: &str,
) -> Result<ChannelMessageRecord> {
    let bytes = tokio::fs::read(image_path)
        .await
        .with_context(|| format!("读取图片文件失败: {}", image_path.display()))?;
    if bytes.is_empty() {
        return Err(anyhow!("图片文件为空"));
    }
    if bytes.len() > MAX_CHANNEL_IMAGE_BYTES {
        return Err(anyhow!("图片超过 10MB 限制，请压缩后再发送"));
    }
    let mime = detect_image_mime(&bytes)
        .ok_or_else(|| anyhow!("仅支持 PNG / JPEG / GIF / WebP 格式图片"))?;
    let filename = image_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("image.png");
    let caption = caption.trim();
    let target = target_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(ch.default_target.trim());

    let bot_token = crypto::decrypt_secret(&state.config_path, &ch.bot_token);
    let app_secret = crypto::decrypt_secret(&state.config_path, &ch.app_secret);
    let client = crate::state::shared_no_redirect_http_client();
    let boundary = format!("----mcpbox{}", uuid::Uuid::new_v4().simple());

    let send_res: Result<()> = match ch.kind {
        ChannelKind::Telegram => {
            if bot_token.trim().is_empty() {
                Err(anyhow!("Telegram 渠道未配置 Bot Token"))
            } else if target.is_empty() {
                Err(anyhow!("Telegram 渠道未指定目标 chat_id"))
            } else {
                let tok = bot_token.trim();
                let url = format!("https://api.telegram.org/bot{}/sendPhoto", tok);
                let mut fields: Vec<(&str, &str)> = vec![("chat_id", target)];
                if !caption.is_empty() {
                    fields.push(("caption", caption));
                }
                let body = build_multipart_form_data(
                    &boundary, &fields, "photo", filename, mime, &bytes,
                );
                let resp = client
                    .post(&url)
                    .header(
                        "Content-Type",
                        format!("multipart/form-data; boundary={}", boundary),
                    )
                    .body(body)
                    .send()
                    .await
                    .map_err(|e| {
                        anyhow!(
                            "Telegram sendPhoto 网络请求失败: {}",
                            sanitize_secret_error(&e.to_string(), &[tok])
                        )
                    })?;
                if !resp.status().is_success() {
                    let st = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    Err(anyhow!(
                        "Telegram sendPhoto 返回 {}: {}",
                        st,
                        sanitize_secret_error(&body, &[tok])
                    ))
                } else {
                    Ok(())
                }
            }
        }
        ChannelKind::Discord => {
            let payload_json = json!({ "content": caption }).to_string();
            let fields = vec![("payload_json", payload_json.as_str())];
            let body = build_multipart_form_data(
                &boundary, &fields, "files[0]", filename, mime, &bytes,
            );
            if !ch.webhook_url.trim().is_empty() {
                crate::security::validate_outbound_url_resolved(ch.webhook_url.trim(), false)
                    .await
                    .context("Discord Webhook URL 未通过 SSRF 安全校验")?;
                let resp = client
                    .post(ch.webhook_url.trim())
                    .header(
                        "Content-Type",
                        format!("multipart/form-data; boundary={}", boundary),
                    )
                    .body(body)
                    .send()
                    .await
                    .context("Discord Webhook 发图失败")?;
                if !resp.status().is_success() {
                    let st = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    Err(anyhow!("Discord Webhook 发图返回 {}: {}", st, text))
                } else {
                    Ok(())
                }
            } else if !bot_token.trim().is_empty() && !target.is_empty() {
                let url = format!("https://discord.com/api/v10/channels/{}/messages", target);
                let resp = client
                    .post(&url)
                    .header("Authorization", format!("Bot {}", bot_token.trim()))
                    .header(
                        "Content-Type",
                        format!("multipart/form-data; boundary={}", boundary),
                    )
                    .body(body)
                    .send()
                    .await
                    .context("Discord Bot API 发图失败")?;
                if !resp.status().is_success() {
                    let st = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    Err(anyhow!("Discord Bot API 发图返回 {}: {}", st, text))
                } else {
                    Ok(())
                }
            } else {
                Err(anyhow!("Discord 渠道请配置 Webhook URL 或 Bot Token + 默认频道 ID"))
            }
        }
        ChannelKind::Feishu => {
            if ch.app_id.trim().is_empty() || app_secret.trim().is_empty() || target.is_empty() {
                Err(anyhow!(
                    "飞书发图需使用应用机器人模式（配置 App ID + App Secret + 目标 chat_id/open_id）"
                ))
            } else {
                let token_resp = client
                    .post("https://open.feishu.cn/open-apis/auth/v3/tenant_access_token/internal")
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

                let up_body = build_multipart_form_data(
                    &boundary,
                    &[("image_type", "message")],
                    "image",
                    filename,
                    mime,
                    &bytes,
                );
                let up_resp = client
                    .post("https://open.feishu.cn/open-apis/im/v1/images")
                    .bearer_auth(tenant_token)
                    .header(
                        "Content-Type",
                        format!("multipart/form-data; boundary={}", boundary),
                    )
                    .body(up_body)
                    .send()
                    .await
                    .context("飞书图片上传失败")?;
                let up_text = up_resp.text().await.unwrap_or_default();
                check_platform_json_ok("飞书图片上传", &up_text)?;
                let up_val: Value = serde_json::from_str(&up_text).unwrap_or(json!({}));
                let image_key = up_val
                    .pointer("/data/image_key")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("飞书图片上传响应缺少 image_key"))?;

                let id_type = if target.starts_with("ou_") {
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
                        "msg_type": "image",
                        "content": json!({ "image_key": image_key }).to_string()
                    }))
                    .send()
                    .await
                    .context("飞书发送图片消息失败")?;
                let body = resp.text().await.unwrap_or_default();
                check_platform_json_ok("飞书发送图片消息", &body)?;
                if !caption.is_empty() {
                    let _ = client
                        .post(&send_url)
                        .bearer_auth(tenant_token)
                        .json(&json!({
                            "receive_id": target,
                            "msg_type": "text",
                            "content": json!({ "text": caption }).to_string()
                        }))
                        .send()
                        .await;
                }
                Ok(())
            }
        }
        ChannelKind::QqOnebot => {
            if ch.webhook_url.trim().is_empty() || target.is_empty() {
                Err(anyhow!("QQ OneBot 11 发图需配置 HTTP API 基址与目标"))
            } else {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let msg = if caption.is_empty() {
                    format!("[CQ:image,file=base64://{}]", b64)
                } else {
                    format!("{}\n[CQ:image,file=base64://{}]", caption, b64)
                };
                let base = ch.webhook_url.trim().trim_end_matches('/');
                let (endpoint, payload) = if let Some(gid) = target.strip_prefix("group:") {
                    let gid_num: i64 = gid.trim().parse().map_err(|_| anyhow!("无效的 QQ 群号"))?;
                    (
                        format!("{}/send_group_msg", base),
                        json!({ "group_id": gid_num, "message": msg }),
                    )
                } else {
                    let uid = target.strip_prefix("private:").unwrap_or(target).trim();
                    let uid_num: i64 = uid.parse().map_err(|_| anyhow!("无效的 QQ 号"))?;
                    (
                        format!("{}/send_private_msg", base),
                        json!({ "user_id": uid_num, "message": msg }),
                    )
                };
                let local_client = crate::state::shared_local_http_client();
                let mut req = local_client.post(&endpoint).json(&payload);
                if !app_secret.trim().is_empty() {
                    req = req.bearer_auth(app_secret.trim());
                }
                let resp = req.send().await.context("OneBot 11 发图请求失败")?;
                if !resp.status().is_success() {
                    let st = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    Err(anyhow!("OneBot 11 发图返回 {}: {}", st, body))
                } else {
                    Ok(())
                }
            }
        }
        ChannelKind::Dingtalk | ChannelKind::Wecom | ChannelKind::Slack => Err(anyhow!(
            "当前平台 ({}) 暂不支持直接上传本地图片二进制，建议使用 Telegram / Discord / 飞书应用 / QQ OneBot，或先通过 expose_manage 生成临时链接发送",
            ch.kind.as_str()
        )),
    };

    let now = chrono::Utc::now().to_rfc3339();
    let (status_str, err_msg) = match &send_res {
        Ok(()) => ("ok".to_string(), None),
        Err(e) => ("error".to_string(), Some(e.to_string())),
    };
    let summary_content = if caption.is_empty() {
        format!("[图片: {}]", filename)
    } else {
        format!("[图片: {}] {}", filename, caption)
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
        content: summary_content,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feishu_protobuf_frame_roundtrip() {
        let orig = FeishuWsFrame {
            seq_id: 42,
            log_id: 987654321,
            service: 33554433,
            method: 1,
            headers: vec![
                ("type".to_string(), "event".to_string()),
                ("message_id".to_string(), "om_abc123".to_string()),
            ],
            payload_encoding: "utf-8".to_string(),
            payload_type: "application/json".to_string(),
            payload: br#"{"header":{"event_id":"ev_1"}}"#.to_vec(),
            log_id_new: "log-new-1".to_string(),
        };
        let encoded = encode_feishu_frame(&orig);
        let decoded = decode_feishu_frame(&encoded).unwrap();
        assert_eq!(decoded, orig);
        assert_eq!(decoded.header("type"), Some("event"));
        assert_eq!(decoded.header("message_id"), Some("om_abc123"));
    }

    #[test]
    fn extracts_service_id_from_feishu_ws_url() {
        let url = "wss://msg-frontier.feishu.cn/ws/v2?fpid=493&aid=552564&device_id=123&service_id=33554433";
        assert_eq!(extract_query_i32(url, "service_id"), 33554433);
        assert_eq!(extract_query_i32("wss://example.com/ws", "service_id"), 0);
    }

    #[test]
    fn telegram_inline_keyboard_builds_for_approval_and_ask_user_cards() {
        let approval_text = "[mcp-server-box 远程一次性审批]\n工具: shell_exec\n\n批准一次: /approve apr_991\n拒绝本次: /deny apr_991";
        let kb = build_telegram_inline_keyboard(approval_text).unwrap();
        let rows = kb["inline_keyboard"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0]["callback_data"], "/approve apr_991");
        assert_eq!(rows[0][1]["callback_data"], "/deny apr_991");

        let ask_text = "[异步提问 Q-012]\n是否继续发布？\n  1. 立即发布\n  2. 暂缓一天\n\n回复方式: /reply Q-012 <答复或序号>";
        let kb2 = build_telegram_inline_keyboard(ask_text).unwrap();
        let rows2 = kb2["inline_keyboard"].as_array().unwrap();
        assert_eq!(rows2.len(), 1);
        assert_eq!(rows2[0][0]["callback_data"], "/reply Q-012 1");
        assert_eq!(rows2[0][1]["callback_data"], "/reply Q-012 2");

        assert!(build_telegram_inline_keyboard("普通聊天消息").is_none());

        let cq = json!({
            "id": "cq_123",
            "from": { "id": 1001, "username": "alice", "is_bot": false },
            "message": { "chat": { "id": -9988 } },
            "data": "/approve apr_991"
        });
        match parse_telegram_callback_query(&cq) {
            InboundParseResult::Message {
                peer_id,
                sender_id,
                sender_name,
                text,
                is_bot,
            } => {
                assert_eq!(peer_id, "-9988");
                assert_eq!(sender_id, "1001");
                assert_eq!(sender_name, "alice");
                assert_eq!(text, "/approve apr_991");
                assert!(!is_bot);
            }
            other => panic!("unexpected parse result: {:?}", other),
        }
    }

    #[test]
    fn image_mime_detection_and_multipart_builder_work() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];
        assert_eq!(detect_image_mime(&png), Some("image/png"));
        assert_eq!(
            detect_image_mime(&[0xff, 0xd8, 0xff, 0xe0]),
            Some("image/jpeg")
        );
        assert_eq!(detect_image_mime(b"GIF89a..."), Some("image/gif"));
        assert_eq!(detect_image_mime(b"RIFF1234WEBP"), Some("image/webp"));
        assert_eq!(detect_image_mime(b"plain text"), None);

        let body = build_multipart_form_data(
            "BOUND123",
            &[("chat_id", "42"), ("caption", "hello")],
            "photo",
            "shot.png",
            "image/png",
            &png,
        );
        let as_str = String::from_utf8_lossy(&body);
        assert!(as_str.contains("--BOUND123\r\n"));
        assert!(as_str.contains("name=\"chat_id\"\r\n\r\n42\r\n"));
        assert!(as_str.contains("filename=\"shot.png\""));
        assert!(as_str.contains("Content-Type: image/png"));
        assert!(as_str.ends_with("--BOUND123--\r\n"));
    }
}
