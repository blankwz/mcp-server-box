use crate::config::MagpieConfig;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MagpieModelPricing {
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub completion: Option<String>,
    #[serde(default)]
    pub input_cache_read: Option<String>,
    #[serde(default)]
    pub input_cache_write: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MagpieModelInfo {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub magpie_label: String,
    #[serde(default)]
    pub owned_by: String,
    #[serde(default)]
    pub context_length: Option<u64>,
    #[serde(default)]
    pub max_output_tokens: Option<u64>,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub pricing: Option<MagpieModelPricing>,
}

/// Exclusive-bucket normalized token usage strictly following `yetone/magpie` & Langfuse semantics:
/// - `input_tokens` is strictly uncached new input tokens (cache_read / cache_write subtracted if inclusive)
/// - `all_tokens = input_tokens + output_tokens + cache_read + cache_write`
/// - `hit_rate = cache_read / (input_tokens + cache_read + cache_write)` when `!cache_unknown`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_1h: u64,
    pub reasoning_tokens: u64,
    pub cache_unknown: bool,
}

impl NormalizedUsage {
    pub fn all_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }

    pub fn hit_rate(&self) -> Option<f64> {
        if self.cache_unknown {
            return None;
        }
        let den = self
            .input_tokens
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write);
        if den == 0 {
            None
        } else {
            Some(self.cache_read as f64 / den as f64)
        }
    }
}

/// Normalize raw `usage` JSON returned by Magpie's `/v1/chat/completions` (OpenAI or Anthropic shapes)
/// into `yetone/magpie` exclusive buckets.
pub fn normalize_usage(usage: Option<&Value>) -> NormalizedUsage {
    let Some(u) = usage.and_then(Value::as_object) else {
        return NormalizedUsage {
            cache_unknown: true,
            ..Default::default()
        };
    };

    let get_u64 = |obj: &serde_json::Map<String, Value>, key: &str| -> Option<u64> {
        obj.get(key).and_then(|v| v.as_u64())
    };

    let prompt_details = u.get("prompt_tokens_details").and_then(Value::as_object);
    let completion_details = u
        .get("completion_tokens_details")
        .and_then(Value::as_object);
    let cache_creation_obj = u.get("cache_creation").and_then(Value::as_object);

    // Detect cache_read across OpenAI (`prompt_tokens_details.cached_tokens`) & Anthropic (`cache_read_input_tokens`)
    let cache_read_opt = prompt_details
        .and_then(|d| get_u64(d, "cached_tokens"))
        .or_else(|| get_u64(u, "cache_read_input_tokens"))
        .or_else(|| get_u64(u, "cached_tokens"))
        .or_else(|| get_u64(u, "prompt_cache_hit_tokens"));

    let cache_write_opt = prompt_details
        .and_then(|d| get_u64(d, "cache_creation_tokens"))
        .or_else(|| get_u64(u, "cache_creation_input_tokens"))
        .or_else(|| get_u64(u, "cache_write_input_tokens"));

    let cache_write_1h = cache_creation_obj
        .and_then(|d| get_u64(d, "ephemeral_1h_input_tokens"))
        .unwrap_or(0);

    let cache_read = cache_read_opt.unwrap_or(0);
    let cache_write = cache_write_opt.unwrap_or(0);
    let cache_unknown = u
        .get("magpie_cache_unknown")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || (cache_read_opt.is_none() && cache_write_opt.is_none());

    let reasoning_tokens = completion_details
        .and_then(|d| get_u64(d, "reasoning_tokens"))
        .or_else(|| get_u64(u, "reasoning_tokens"))
        .unwrap_or(0);

    let output_tokens = get_u64(u, "completion_tokens")
        .or_else(|| get_u64(u, "output_tokens"))
        .unwrap_or(0);

    // OpenAI-style `prompt_tokens` is INCLUSIVE of cached tokens; subtract cache buckets to get exclusive uncached input.
    // Anthropic-style `input_tokens` (without `prompt_tokens`) is EXCLUSIVE of cache_read/cache_write.
    let input_tokens = if let Some(prompt_total) = get_u64(u, "prompt_tokens") {
        prompt_total.saturating_sub(cache_read.saturating_add(cache_write))
    } else {
        get_u64(u, "input_tokens").unwrap_or_default()
    };

    NormalizedUsage {
        input_tokens,
        output_tokens,
        cache_read,
        cache_write,
        cache_write_1h,
        reasoning_tokens,
        cache_unknown,
    }
}

/// Estimate USD cost using Magpie's `/v1/models` per-token pricing fields (if available).
pub fn estimate_cost_usd(usage: &NormalizedUsage, pricing: Option<&MagpieModelPricing>) -> f64 {
    let Some(p) = pricing else {
        return 0.0;
    };
    let parse = |opt: &Option<String>| -> f64 {
        opt.as_deref()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0)
    };
    let p_in = parse(&p.prompt);
    let p_out = parse(&p.completion);
    let p_cr = parse(&p.input_cache_read);
    let p_cw = p
        .input_cache_write
        .as_deref()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(p_in);

    usage.input_tokens as f64 * p_in
        + usage.output_tokens as f64 * p_out
        + usage.cache_read as f64 * p_cr
        + usage.cache_write as f64 * p_cw
}

/// Build deterministic `X-Magpie-Session` header value scoped strictly to mcp-server-box.
pub fn build_magpie_session_header(workspace: &str, session_key: &str, role: &str) -> String {
    let ws = workspace.trim();
    let sk = session_key.trim();
    let r = role.trim();
    let ws_part = if ws.is_empty() { "global" } else { ws };
    if r.is_empty() || r == "worker" {
        format!("mcpbox:{}:{}", ws_part, sk)
    } else {
        format!("mcpbox:{}:{}:{}", ws_part, sk, r)
    }
}

pub fn build_client(timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs.clamp(10, 1200)))
        .build()
        .context("failed to build HTTP client for Magpie")
}

/// Query Magpie's `/v1/models` endpoint and filter by `cfg.allowed_models`.
pub async fn list_models(cfg: &MagpieConfig) -> Result<Vec<MagpieModelInfo>> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(anyhow!("Magpie base_url is empty"));
    }
    let url = format!("{}/v1/models", base);
    let client = build_client(15)?;
    let mut req = client.get(&url).header(
        "User-Agent",
        format!("mcp-server-box/{}", env!("CARGO_PKG_VERSION")),
    );
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req
        .send()
        .await
        .with_context(|| format!("failed to reach Magpie gateway at {}", url))?;
    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "Magpie /v1/models returned HTTP {}: {}",
            status.as_u16(),
            body_text.chars().take(300).collect::<String>()
        ));
    }
    let parsed: Value =
        serde_json::from_str(&body_text).context("failed to parse JSON from Magpie /v1/models")?;
    let arr = parsed
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut models = Vec::new();
    for item in arr {
        if let Ok(m) = serde_json::from_value::<MagpieModelInfo>(item) {
            if cfg.is_model_allowed(&m.id) {
                models.push(m);
            }
        }
    }
    Ok(models)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallItem {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone)]
pub struct ChatCallResult {
    pub content: String,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<ToolCallItem>,
    pub resolved_model: String,
    pub provider: String,
    pub usage: NormalizedUsage,
    pub cost_usd: f64,
    pub duration_ms: i64,
}

/// Execute a non-streaming OpenAI-compatible chat completion against Magpie with `X-Magpie-Session`
/// and Kill-Switch cancellation support.
#[allow(clippy::too_many_arguments)]
pub async fn chat_completion(
    cfg: &MagpieConfig,
    model: &str,
    magpie_session: &str,
    messages: &[Value],
    temperature: Option<f64>,
    max_tokens: Option<u64>,
    reasoning_effort: Option<&str>,
    pricing: Option<&MagpieModelPricing>,
    cancel_rx: broadcast::Receiver<()>,
) -> Result<ChatCallResult> {
    chat_completion_with_tools(
        cfg,
        model,
        magpie_session,
        messages,
        None,
        temperature,
        max_tokens,
        reasoning_effort,
        pricing,
        cancel_rx,
    )
    .await
}

/// Execute an OpenAI-compatible chat completion with optional function-calling `tools`.
#[allow(clippy::too_many_arguments)]
pub async fn chat_completion_with_tools(
    cfg: &MagpieConfig,
    model: &str,
    magpie_session: &str,
    messages: &[Value],
    tools: Option<&[Value]>,
    temperature: Option<f64>,
    max_tokens: Option<u64>,
    reasoning_effort: Option<&str>,
    pricing: Option<&MagpieModelPricing>,
    mut cancel_rx: broadcast::Receiver<()>,
) -> Result<ChatCallResult> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(anyhow!("Magpie base_url is empty"));
    }
    let url = format!("{}/v1/chat/completions", base);
    let client = build_client(cfg.timeout_secs)?;

    let mut payload = json!({
        "model": model,
        "messages": messages,
        "stream": false,
    });
    if let Some(t_arr) = tools.filter(|a| !a.is_empty()) {
        payload["tools"] = json!(t_arr);
        payload["tool_choice"] = json!("auto");
    }
    if let Some(t) = temperature {
        payload["temperature"] = json!(t);
    }
    if let Some(mt) = max_tokens {
        payload["max_tokens"] = json!(mt);
    }
    if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
        payload["reasoning_effort"] = json!(eff);
    }

    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("X-Magpie-Session", magpie_session)
        .header(crate::gemini_web_to_api::MCPBOX_HOP_HEADER, "1")
        .header(
            "User-Agent",
            format!("mcp-server-box/{}", env!("CARGO_PKG_VERSION")),
        )
        .json(&payload);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }

    let started = std::time::Instant::now();
    let resp = tokio::select! {
        res = req.send() => res.with_context(|| format!("failed to call Magpie at {}", url))?,
        _ = cancel_rx.recv() => {
            return Err(anyhow!("aborted: Kill Switch activated while waiting for Magpie worker model"));
        }
    };

    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let body_text = tokio::select! {
        res = resp.text() => res.unwrap_or_default(),
        _ = cancel_rx.recv() => {
            return Err(anyhow!("aborted: Kill Switch activated while reading Magpie response"));
        }
    };
    let duration_ms = started.elapsed().as_millis() as i64;

    if !status.is_success() {
        return Err(anyhow!(
            "Magpie returned HTTP {}: {}",
            status.as_u16(),
            body_text.chars().take(500).collect::<String>()
        ));
    }

    let parsed: Value = serde_json::from_str(&body_text)
        .context("failed to parse JSON from Magpie /v1/chat/completions")?;

    let choice_msg = parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"));

    let content = choice_msg
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let reasoning_content = choice_msg
        .and_then(|m| m.get("reasoning_content").or_else(|| m.get("reasoning")))
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty());

    let mut tool_calls = Vec::new();
    if let Some(tc_arr) = choice_msg
        .and_then(|m| m.get("tool_calls"))
        .and_then(Value::as_array)
    {
        for tc in tc_arr {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let func = tc.get("function");
            let name = func
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let arguments = func
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string();
            if !name.is_empty() {
                tool_calls.push(ToolCallItem {
                    id: if id.is_empty() {
                        format!("tc_{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
                    } else {
                        id
                    },
                    name,
                    arguments,
                });
            }
        }
    }

    let resolved_model = parsed
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(model)
        .to_string();

    let provider = resp_headers
        .get("x-magpie-provider")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            model
                .split_once('/')
                .map(|(p, _)| p.to_string())
                .unwrap_or_else(|| "magpie".to_string())
        });

    let usage = normalize_usage(parsed.get("usage"));
    let cost_usd = estimate_cost_usd(&usage, pricing);

    if let Some(kind) = detect_soft_error(&content, &tool_calls) {
        return Err(anyhow!(
            "MAGPIE_SOFT_ERROR ({:?}): upstream returned HTTP 200 with unusable output ({})",
            kind,
            content.trim().chars().take(120).collect::<String>()
        ));
    }

    Ok(ChatCallResult {
        content,
        reasoning_content,
        tool_calls,
        resolved_model,
        provider,
        usage,
        cost_usd,
        duration_ms,
    })
}

#[derive(Debug, Clone)]
pub enum ChatStreamDelta {
    Content(String),
    Reasoning(String),
}

/// Streaming variant of `chat_completion_with_tools`: sends `stream: true` with
/// `stream_options.include_usage = true`, emits incremental content & reasoning deltas
/// through `delta_tx`, accumulates streamed tool_calls, and falls back gracefully if
/// the upstream responds with plain JSON.
#[allow(clippy::too_many_arguments)]
pub async fn chat_completion_stream_with_tools(
    cfg: &MagpieConfig,
    model: &str,
    magpie_session: &str,
    messages: &[Value],
    tools: Option<&[Value]>,
    temperature: Option<f64>,
    max_tokens: Option<u64>,
    reasoning_effort: Option<&str>,
    pricing: Option<&MagpieModelPricing>,
    mut cancel_rx: broadcast::Receiver<()>,
    delta_tx: tokio::sync::mpsc::UnboundedSender<ChatStreamDelta>,
) -> Result<ChatCallResult> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(anyhow!("Magpie base_url is empty"));
    }
    let url = format!("{}/v1/chat/completions", base);
    let client = build_client(cfg.timeout_secs)?;

    let mut payload = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(t_arr) = tools.filter(|a| !a.is_empty()) {
        payload["tools"] = json!(t_arr);
        payload["tool_choice"] = json!("auto");
    }
    if let Some(t) = temperature {
        payload["temperature"] = json!(t);
    }
    if let Some(mt) = max_tokens {
        payload["max_tokens"] = json!(mt);
    }
    if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
        payload["reasoning_effort"] = json!(eff);
    }

    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream, application/json")
        .header("X-Magpie-Session", magpie_session)
        .header(crate::gemini_web_to_api::MCPBOX_HOP_HEADER, "1")
        .header(
            "User-Agent",
            format!("mcp-server-box/{}", env!("CARGO_PKG_VERSION")),
        )
        .json(&payload);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }

    let started = std::time::Instant::now();
    let mut resp = tokio::select! {
        res = req.send() => res.with_context(|| format!("failed to call Magpie at {}", url))?,
        _ = cancel_rx.recv() => {
            return Err(anyhow!("aborted: Kill Switch activated while waiting for Magpie worker model"));
        }
    };

    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let content_type = resp_headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        return Err(anyhow!(
            "Magpie returned HTTP {}: {}",
            status.as_u16(),
            body_text.chars().take(500).collect::<String>()
        ));
    }

    let provider = resp_headers
        .get("x-magpie-provider")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            model
                .split_once('/')
                .map(|(p, _)| p.to_string())
                .unwrap_or_else(|| "magpie".to_string())
        });

    // Fallback if upstream returned plain JSON instead of SSE
    if content_type.contains("application/json") && !content_type.contains("event-stream") {
        let body_text = resp.text().await.unwrap_or_default();
        let duration_ms = started.elapsed().as_millis() as i64;
        let parsed: Value = serde_json::from_str(&body_text)
            .context("failed to parse JSON from Magpie /v1/chat/completions")?;
        let choice_msg = parsed
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("message"));
        let content = choice_msg
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let reasoning_content = choice_msg
            .and_then(|m| m.get("reasoning_content").or_else(|| m.get("reasoning")))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty());
        if let Some(ref r) = reasoning_content {
            let _ = delta_tx.send(ChatStreamDelta::Reasoning(r.clone()));
        }
        if !content.is_empty() {
            let _ = delta_tx.send(ChatStreamDelta::Content(content.clone()));
        }
        let mut tool_calls = Vec::new();
        if let Some(tc_arr) = choice_msg
            .and_then(|m| m.get("tool_calls"))
            .and_then(Value::as_array)
        {
            for tc in tc_arr {
                let id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let func = tc.get("function");
                let name = func
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let arguments = func
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("{}")
                    .to_string();
                if !name.is_empty() {
                    tool_calls.push(ToolCallItem {
                        id: if id.is_empty() {
                            format!("tc_{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
                        } else {
                            id
                        },
                        name,
                        arguments,
                    });
                }
            }
        }
        let resolved_model = parsed
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(model)
            .to_string();
        let usage = normalize_usage(parsed.get("usage"));
        let cost_usd = estimate_cost_usd(&usage, pricing);
        return Ok(ChatCallResult {
            content,
            reasoning_content,
            tool_calls,
            resolved_model,
            provider,
            usage,
            cost_usd,
            duration_ms,
        });
    }

    // Stream SSE chunks
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut resolved_model = model.to_string();
    let mut final_usage_val: Option<Value> = None;
    let mut tc_acc: std::collections::BTreeMap<usize, (String, String, String)> =
        std::collections::BTreeMap::new();
    let mut line_buf = String::new();

    loop {
        let maybe_chunk = tokio::select! {
            res = resp.chunk() => res.context("failed reading Magpie SSE chunk")?,
            _ = cancel_rx.recv() => {
                return Err(anyhow!("aborted: Kill Switch activated while streaming Magpie response"));
            }
        };
        let Some(bytes) = maybe_chunk else {
            break;
        };
        line_buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = line_buf.find('\n') {
            let line = line_buf[..pos].trim().to_string();
            line_buf.drain(..=pos);
            if line.is_empty() || line.starts_with(':') {
                continue;
            }
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                continue;
            }
            let Ok(chunk_json) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(m) = chunk_json
                .get("model")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                resolved_model = m.to_string();
            }
            if let Some(u) = chunk_json.get("usage").filter(|v| !v.is_null()) {
                final_usage_val = Some(u.clone());
            }
            if let Some(delta) = chunk_json
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("delta"))
            {
                if let Some(r_delta) = delta
                    .get("reasoning_content")
                    .or_else(|| delta.get("reasoning"))
                    .and_then(Value::as_str)
                {
                    if !r_delta.is_empty() {
                        reasoning.push_str(r_delta);
                        let _ = delta_tx.send(ChatStreamDelta::Reasoning(r_delta.to_string()));
                    }
                }
                if let Some(c_delta) = delta.get("content").and_then(Value::as_str) {
                    if !c_delta.is_empty() {
                        content.push_str(c_delta);
                        let _ = delta_tx.send(ChatStreamDelta::Content(c_delta.to_string()));
                    }
                }
                if let Some(tc_arr) = delta.get("tool_calls").and_then(Value::as_array) {
                    for tc in tc_arr {
                        let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let entry = tc_acc
                            .entry(idx)
                            .or_insert_with(|| (String::new(), String::new(), String::new()));
                        if let Some(id) = tc.get("id").and_then(Value::as_str) {
                            if !id.is_empty() {
                                entry.0 = id.to_string();
                            }
                        }
                        if let Some(func) = tc.get("function") {
                            if let Some(name) = func.get("name").and_then(Value::as_str) {
                                entry.1.push_str(name);
                            }
                            if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                                entry.2.push_str(args);
                            }
                        }
                    }
                }
            }
        }
    }

    let duration_ms = started.elapsed().as_millis() as i64;
    let tool_calls: Vec<ToolCallItem> = tc_acc
        .into_values()
        .filter(|(_, name, _)| !name.is_empty())
        .map(|(id, name, args)| ToolCallItem {
            id: if id.is_empty() {
                format!("tc_{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
            } else {
                id
            },
            name,
            arguments: if args.trim().is_empty() {
                "{}".to_string()
            } else {
                args
            },
        })
        .collect();

    let usage = normalize_usage(final_usage_val.as_ref());
    let cost_usd = estimate_cost_usd(&usage, pricing);
    let reasoning_content = if reasoning.trim().is_empty() {
        None
    } else {
        Some(reasoning)
    };

    if let Some(kind) = detect_soft_error(&content, &tool_calls) {
        return Err(anyhow!(
            "MAGPIE_SOFT_ERROR ({:?}): upstream stream returned HTTP 200 with unusable output ({})",
            kind,
            content.trim().chars().take(120).collect::<String>()
        ));
    }

    Ok(ChatCallResult {
        content,
        reasoning_content,
        tool_calls,
        resolved_model,
        provider,
        usage,
        cost_usd,
        duration_ms,
    })
}

/// Classification of nominal HTTP 200 upstream turns that carry unusable output
/// (inspired by gemini-app2api's verified empty-turn & soft-error boilerplate guard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftErrorKind {
    EmptyResponse,
    GenericApologyBoilerplate,
}

const SOFT_ERROR_BOILERPLATE: &[&str] = &[
    "something went wrong",
    "i encountered an error",
    "an error occurred while processing",
    "service temporarily unavailable",
    "please try again later",
    "unable to process your request right now",
];

/// Detect nominal HTTP 200 turns that produced zero text and zero tool calls,
/// or only a short whole-answer generic apology boilerplate string.
pub fn detect_soft_error(content: &str, tool_calls: &[ToolCallItem]) -> Option<SoftErrorKind> {
    if !tool_calls.is_empty() {
        return None;
    }
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Some(SoftErrorKind::EmptyResponse);
    }
    if trimmed.chars().count() <= 160 {
        let lower = trimmed.to_ascii_lowercase();
        if SOFT_ERROR_BOILERPLATE.iter().any(|pat| lower.contains(pat)) {
            return Some(SoftErrorKind::GenericApologyBoilerplate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_openai_inclusive_cache() {
        let raw = json!({
            "prompt_tokens": 17903,
            "completion_tokens": 188,
            "prompt_tokens_details": {
                "cached_tokens": 17817
            }
        });
        let u = normalize_usage(Some(&raw));
        assert_eq!(u.input_tokens, 86);
        assert_eq!(u.output_tokens, 188);
        assert_eq!(u.cache_read, 17817);
        assert_eq!(u.cache_write, 0);
        assert!(!u.cache_unknown);
        assert_eq!(u.all_tokens(), 18091);
        let hr = u.hit_rate().unwrap();
        assert!((hr - (17817.0 / 17903.0)).abs() < 1e-6);
    }

    #[test]
    fn test_normalize_anthropic_exclusive_cache() {
        let raw = json!({
            "input_tokens": 12,
            "output_tokens": 250,
            "cache_read_input_tokens": 554555,
            "cache_creation_input_tokens": 1000
        });
        let u = normalize_usage(Some(&raw));
        assert_eq!(u.input_tokens, 12);
        assert_eq!(u.output_tokens, 250);
        assert_eq!(u.cache_read, 554555);
        assert_eq!(u.cache_write, 1000);
        assert!(!u.cache_unknown);
        assert_eq!(u.all_tokens(), 12 + 250 + 554555 + 1000);
        let hr = u.hit_rate().unwrap();
        assert!((hr - (554555.0 / (12.0 + 554555.0 + 1000.0))).abs() < 1e-6);
    }

    #[test]
    fn test_normalize_missing_cache_marks_unknown() {
        let raw = json!({
            "prompt_tokens": 500,
            "completion_tokens": 100
        });
        let u = normalize_usage(Some(&raw));
        assert_eq!(u.input_tokens, 500);
        assert_eq!(u.output_tokens, 100);
        assert!(u.cache_unknown);
        assert_eq!(u.hit_rate(), None);
    }

    #[test]
    fn test_magpie_session_header_prefix() {
        assert_eq!(
            build_magpie_session_header("mcp_server_box", "sess-1", "worker"),
            "mcpbox:mcp_server_box:sess-1"
        );
        assert_eq!(
            build_magpie_session_header("mcp_server_box", "sess-1", "reviewer"),
            "mcpbox:mcp_server_box:sess-1:reviewer"
        );
    }

    #[test]
    fn test_detect_soft_error_empty_and_boilerplate() {
        assert_eq!(
            detect_soft_error("   \n\t ", &[]),
            Some(SoftErrorKind::EmptyResponse)
        );
        assert_eq!(
            detect_soft_error("Sorry, something went wrong. Please try again later.", &[]),
            Some(SoftErrorKind::GenericApologyBoilerplate)
        );
        assert_eq!(
            detect_soft_error("Here is the refactored Rust function.", &[]),
            None
        );

        // Tool-call-only turns must NEVER be flagged as empty
        let tc = vec![ToolCallItem {
            id: "tc_1".to_string(),
            name: "fs_read".to_string(),
            arguments: "{}".to_string(),
        }];
        assert_eq!(detect_soft_error("", &tc), None);
    }
}
