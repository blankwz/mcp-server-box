//! OpenAI-compatible Server-Sent Events (SSE) streaming adapter for Chrome Extension Bridge.

use crate::gemini_web_ext::{ExtChatAttachment, GeminiWebExtHub};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl GeminiWebExtHub {
    /// Build a true OpenAI SSE `Response` backed by live `chat_delta` chunks from the Chrome extension.
    #[allow(dead_code)]
    pub async fn stream_openai_sse_response(
        self: &Arc<Self>,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
    ) -> Response {
        self.stream_openai_sse_response_with_attachments(
            prompt,
            system_prompt,
            requested_model,
            new_chat,
            timeout_secs,
            &[],
        )
        .await
    }

    pub async fn stream_openai_sse_response_with_attachments(
        self: &Arc<Self>,
        prompt: &str,
        system_prompt: Option<&str>,
        requested_model: Option<&str>,
        new_chat: bool,
        timeout_secs: u64,
        attachments: &[ExtChatAttachment],
    ) -> Response {
        let (req_id, mut delta_rx, done_rx) = match self
            .chat_stream_with_attachments(
                prompt,
                system_prompt,
                requested_model,
                new_chat,
                timeout_secs,
                attachments,
            )
            .await
        {
            Ok(tuple) => tuple,
            Err(e) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": e.to_string() } })),
                )
                    .into_response();
            }
        };
        let (out_tx, out_rx) = mpsc::unbounded_channel::<Result<String, std::io::Error>>();
        let model_label = requested_model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("gemini-web-ext")
            .to_string();
        let id = format!("chatcmpl-ext-{}", uuid::Uuid::new_v4().simple());
        let created = unix_now_secs();
        let wait_dur = Duration::from_secs(timeout_secs.clamp(15, 600));
        let hub = Arc::clone(self);

        tokio::spawn(async move {
            let role_chunk = json!({
                "id": id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model_label,
                "choices": [{
                    "index": 0,
                    "delta": { "role": "assistant" },
                    "finish_reason": Value::Null
                }]
            });
            if out_tx.send(Ok(format!("data: {role_chunk}\n\n"))).is_err() {
                hub.cancel_pending(&req_id).await;
                return;
            }
            let mut accumulated = String::new();
            let mut delta_closed = false;
            let mut done_fut = Box::pin(tokio::time::timeout(wait_dur, done_rx));
            loop {
                tokio::select! {
                    maybe_delta = delta_rx.recv(), if !delta_closed => {
                        match maybe_delta {
                            Some(delta) => {
                                accumulated.push_str(&delta);
                                let chunk = json!({
                                    "id": id,
                                    "object": "chat.completion.chunk",
                                    "created": created,
                                    "model": model_label,
                                    "choices": [{
                                        "index": 0,
                                        "delta": { "content": delta },
                                        "finish_reason": Value::Null
                                    }]
                                });
                                if out_tx.send(Ok(format!("data: {chunk}\n\n"))).is_err() {
                                    hub.cancel_pending(&req_id).await;
                                    break;
                                }
                            }
                            None => {
                                delta_closed = true;
                            }
                        }
                    }
                    finished = &mut done_fut => {
                        match finished {
                            Ok(Ok(Ok(res))) => {
                                let mut replace_content: Option<&str> = None;
                                if !res.content.is_empty() && res.content != accumulated {
                                    if let Some(tail) = res.content.strip_prefix(&accumulated) {
                                        if !tail.is_empty() {
                                            let chunk = json!({
                                                "id": id,
                                                "object": "chat.completion.chunk",
                                                "created": created,
                                                "model": res.model,
                                                "choices": [{
                                                    "index": 0,
                                                    "delta": { "content": tail },
                                                    "finish_reason": Value::Null
                                                }]
                                            });
                                            let _ = out_tx.send(Ok(format!("data: {chunk}\n\n")));
                                        }
                                    } else {
                                        replace_content = Some(res.content.as_str());
                                    }
                                }
                                let mut end_chunk = json!({
                                    "id": id,
                                    "object": "chat.completion.chunk",
                                    "created": created,
                                    "model": res.model,
                                    "choices": [{
                                        "index": 0,
                                        "delta": {},
                                        "finish_reason": "stop"
                                    }]
                                });
                                if let Some(full) = replace_content {
                                    if let Some(obj) = end_chunk.as_object_mut() {
                                        obj.insert("replace_content".to_string(), json!(full));
                                    }
                                }
                                let _ = out_tx.send(Ok(format!("data: {end_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Ok(Ok(Err(e))) => {
                                let err_chunk = json!({ "error": { "message": e.to_string() } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Ok(Err(_)) => {
                                hub.cancel_pending(&req_id).await;
                                let err_chunk = json!({ "error": { "message": "Chrome 扩展连接已断开" } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                            Err(_) => {
                                hub.cancel_pending(&req_id).await;
                                let err_chunk = json!({ "error": { "message": "Chrome 扩展流式响应超时" } });
                                let _ = out_tx.send(Ok(format!("data: {err_chunk}\n\ndata: [DONE]\n\n")));
                            }
                        }
                        break;
                    }
                }
            }
        });

        let stream = futures_util::stream::unfold(out_rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream; charset=utf-8")
            .header("cache-control", "no-cache")
            .body(axum::body::Body::from_stream(stream))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
    }
}
