use crate::config::GeminiWebConfig;
use crate::security::{extract_client_ip, verify_mcp_bearer};
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, Mutex};

pub const GEMINI_WEB2API_RELEASES_API: &str =
    "https://api.github.com/repos/Mag1cFall/Gemini-Web2API/releases/latest";

const GEMINI_WEB2API_DOWNLOAD_PREFIX: &str =
    "https://github.com/Mag1cFall/Gemini-Web2API/releases/download/";

const MAX_DOWNLOAD_BYTES: usize = 150 * 1024 * 1024;
const MAX_CHAT_BODY_BYTES: usize = 16 * 1024 * 1024;

pub const VALID_THINKING_LEVELS: &[&str] = &["off", "minimal", "low", "medium", "high", "max"];

/// Sanitized OpenAI-compatible context overflow payload (never echoes upstream error text/prompts).
pub fn sanitized_context_overflow_body() -> Value {
    json!({
        "error": {
            "type": "invalid_request_error",
            "code": "context_length_exceeded",
            "message": "Your input exceeds the context window of this model."
        }
    })
}

pub fn is_context_overflow_code(err: Option<&Value>) -> bool {
    let Some(code) = err.and_then(|e| e.get("code")).and_then(Value::as_str) else {
        return false;
    };
    matches!(code, "context_length_exceeded" | "context_window_exceeded")
}

/// Strictly enforce loopback-only upstream URL (borrowed from `gemini-web-bridge`'s `localURL`).
pub fn validate_loopback_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Gemini Web 后端地址不能为空");
    }
    let parsed = url::Url::parse(trimmed).context("无效的 Gemini Web 后端 URL")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("Gemini Web 后端仅允许 http:// 或 https:// 协议");
    }
    let host = parsed.host_str().unwrap_or("");
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1") {
        bail!(
            "出于安全边界限制，Gemini Web 后端仅允许本机环回地址（127.0.0.1 / localhost / [::1]）"
        );
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        bail!("Gemini Web 后端 URL 不允许携带凭据、查询参数或锚点");
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

/// Strictly enforce loopback-only `host:port` for Chrome CDP keepalive (`setup --cdp`).
pub fn validate_loopback_host_port(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("CDP 地址不能为空");
    }
    let parsed = url::Url::parse(&format!("http://{}", trimmed))
        .context("CDP 地址格式应为 host:port（如 127.0.0.1:9222）")?;
    let host = parsed.host_str().unwrap_or("");
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1") {
        bail!("CDP 地址仅允许本机环回地址（127.0.0.1 / localhost / [::1]）");
    }
    if parsed.port().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        bail!("CDP 地址必须为纯 host:port 格式（例如 127.0.0.1:9222）");
    }
    Ok(trimmed.to_string())
}

fn read_log_tail(path: &Path, max_lines: usize) -> String {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join(" | ").trim().to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GeminiWebModel {
    pub id: String,
    pub display_name: String,
    pub thinking_levels: Vec<String>,
    pub input_modalities: Vec<String>,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub available_account_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct GeminiWebCatalog {
    pub models: Vec<GeminiWebModel>,
    pub unavailable: Vec<String>,
    pub excluded_by_limit: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiWebStatus {
    pub installed: bool,
    pub running: bool,
    pub managed_by_sidecar: bool,
    pub mode: String, // "sidecar" | "external"
    pub base_url: String,
    pub admin_ui_url: String,
    pub bridge_base_path: String,
    pub bin_path: Option<String>,
    pub configured_bin_path: String,
    pub auth_dir: String,
    pub port: u16,
    pub external_url: String,
    pub default_model: String,
    pub default_thinking_level: String,
    pub context_limit: Option<u64>,
    pub continue_session: bool,
    pub auto_start: bool,
    pub cdp_address: String,
    pub timeout_secs: u64,
    pub pid: Option<u32>,
    pub reachable: bool,
    pub total_models: usize,
    pub available_models: usize,
    pub unavailable_models: usize,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiWebInstallResult {
    pub ok: bool,
    pub tag_name: String,
    pub asset_name: String,
    pub bin_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiWebChatResult {
    pub model: String,
    pub upstream_model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub finish_reason: String,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub usage: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiWebKeepaliveResult {
    pub ok: bool,
    pub action: String, // "healthy" | "refreshed" | "failed"
    pub usable_models_before: usize,
    pub usable_models_after: usize,
    pub cdp_address: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

struct GeminiWebRuntime {
    child: Option<Child>,
    pid: Option<u32>,
    last_error: Option<String>,
    last_catalog: Vec<GeminiWebModel>,
}

pub struct GeminiWebManager {
    runtime: Mutex<GeminiWebRuntime>,
    http: reqwest::Client,
}

impl GeminiWebManager {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            runtime: Mutex::new(GeminiWebRuntime {
                child: None,
                pid: None,
                last_error: None,
                last_catalog: Vec::new(),
            }),
            http,
        }
    }

    pub fn effective_origin(cfg: &GeminiWebConfig) -> Result<String> {
        let ext = cfg.external_url.trim();
        if !ext.is_empty() {
            let clean = validate_loopback_base_url(ext)?;
            let origin = clean.strip_suffix("/v1").unwrap_or(&clean).to_string();
            return Ok(origin);
        }
        let port = if cfg.port == 0 { 18007 } else { cfg.port };
        Ok(format!("http://127.0.0.1:{}", port))
    }

    pub fn effective_v1_base(cfg: &GeminiWebConfig) -> Result<String> {
        let origin = Self::effective_origin(cfg)?;
        Ok(format!("{}/v1", origin.trim_end_matches('/')))
    }

    pub fn auth_dir_for(cfg: &GeminiWebConfig, config_path: &Path) -> PathBuf {
        let trimmed = cfg.auth_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
        default_data_dir(config_path).join("auth")
    }

    pub async fn is_sidecar_running(&self) -> (bool, Option<u32>) {
        let mut rt = self.runtime.lock().await;
        if let Some(child) = rt.child.as_mut() {
            match child.try_wait() {
                Ok(None) => return (true, rt.pid),
                Ok(Some(_)) | Err(_) => {
                    rt.child = None;
                    rt.pid = None;
                }
            }
        }
        (false, None)
    }

    pub async fn start(&self, cfg: &GeminiWebConfig, config_path: &Path) -> Result<u32> {
        if !cfg.external_url.trim().is_empty() {
            bail!("当前已配置外部 Gemini-Web2API 地址（external_url），无需启动内置 Sidecar");
        }
        let (running, existing_pid) = self.is_sidecar_running().await;
        if running {
            if let Some(pid) = existing_pid {
                return Ok(pid);
            }
        }
        let bin = discover_binary(cfg, config_path).ok_or_else(|| {
            anyhow!("未找到 gemini-web2api 可执行文件，请先点击一键下载安装或配置路径")
        })?;
        let port = if cfg.port == 0 { 18007 } else { cfg.port };
        let listen = format!("127.0.0.1:{}", port);
        let data_dir = default_data_dir(config_path);
        let auth_dir = Self::auth_dir_for(cfg, config_path);
        std::fs::create_dir_all(&data_dir)
            .with_context(|| format!("创建数据目录失败: {}", data_dir.display()))?;
        std::fs::create_dir_all(&auth_dir)
            .with_context(|| format!("创建认证目录失败: {}", auth_dir.display()))?;

        let log_path = data_dir.join("sidecar.log");
        let stderr_stdio = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());

        let mut cmd = Command::new(&bin);
        cmd.arg("--listen")
            .arg(&listen)
            .arg("--auth")
            .arg(&auth_dir)
            .current_dir(&data_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr_stdio)
            .kill_on_drop(true);

        if cfg.continue_session {
            cmd.env("GEMINI_CONTINUE_SESSION", "true");
        }

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd
            .spawn()
            .with_context(|| format!("启动 gemini-web2api 失败: {}", bin.display()))?;
        let pid = child.id().unwrap_or(0);

        {
            let mut rt = self.runtime.lock().await;
            rt.child = Some(child);
            rt.pid = Some(pid);
            rt.last_error = None;
        }

        // Brief readiness wait (up to 4 seconds) with early-exit crash diagnostics
        let v1_base = format!("http://{}/v1", listen);
        for _ in 0..16 {
            {
                let mut rt = self.runtime.lock().await;
                if let Some(c) = rt.child.as_mut() {
                    if let Ok(Some(exit)) = c.try_wait() {
                        rt.child = None;
                        rt.pid = None;
                        let tail = read_log_tail(&log_path, 5);
                        let msg = if tail.is_empty() {
                            format!("gemini-web2api 启动后立即退出（{exit}），请检查端口 {port} 是否被占用")
                        } else {
                            format!("gemini-web2api 启动后立即退出（{exit}）: {tail}")
                        };
                        rt.last_error = Some(msg.clone());
                        bail!("{msg}");
                    }
                }
            }
            if self
                .http
                .get(format!("{}/models", v1_base))
                .timeout(Duration::from_millis(500))
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        Ok(pid)
    }

    pub async fn stop(&self) -> bool {
        let mut rt = self.runtime.lock().await;
        if let Some(mut child) = rt.child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
            rt.pid = None;
            return true;
        }
        rt.pid = None;
        false
    }

    pub async fn shutdown(&self) {
        let _ = self.stop().await;
    }

    pub async fn fetch_catalog(&self, cfg: &GeminiWebConfig) -> Result<GeminiWebCatalog> {
        let v1_base = Self::effective_v1_base(cfg)?;
        let resp = self
            .http
            .get(format!("{}/models", v1_base))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .with_context(|| format!("无法连接本地 Gemini-Web2API ({})", v1_base))?;
        if !resp.status().is_success() {
            bail!(
                "Gemini-Web2API /v1/models 返回 HTTP {}",
                resp.status().as_u16()
            );
        }
        let body: Value = resp.json().await.context("解析 /v1/models JSON 失败")?;
        let cat = filter_and_normalize_catalog(&body, cfg.context_limit)?;
        {
            let mut rt = self.runtime.lock().await;
            rt.last_catalog = cat.models.clone();
            rt.last_error = None;
        }
        Ok(cat)
    }

    pub async fn status(&self, cfg: &GeminiWebConfig, config_path: &Path) -> GeminiWebStatus {
        let (sidecar_running, pid) = self.is_sidecar_running().await;
        let bin = discover_binary(cfg, config_path);
        let mode = if cfg.external_url.trim().is_empty() {
            "sidecar".to_string()
        } else {
            "external".to_string()
        };
        let origin = Self::effective_origin(cfg).unwrap_or_else(|_| {
            format!(
                "http://127.0.0.1:{}",
                if cfg.port == 0 { 18007 } else { cfg.port }
            )
        });
        let base_url = format!("{}/v1", origin.trim_end_matches('/'));
        let admin_ui_url = format!("{}/", origin.trim_end_matches('/'));

        let (reachable, total_models, available_models, unavailable_models, probe_err) =
            match self.fetch_catalog(cfg).await {
                Ok(cat) => {
                    let avail = cat.models.len();
                    let unavail = cat.unavailable.len();
                    (true, avail + unavail, avail, unavail, None)
                }
                Err(e) => (false, 0, 0, 0, Some(e.to_string())),
            };

        let last_error = if reachable {
            None
        } else {
            let rt = self.runtime.lock().await;
            rt.last_error.clone().or(probe_err)
        };

        GeminiWebStatus {
            installed: bin.is_some(),
            running: sidecar_running || reachable,
            managed_by_sidecar: sidecar_running,
            mode,
            base_url,
            admin_ui_url,
            bridge_base_path: "/v1/gemini-web".to_string(),
            bin_path: bin.map(|p| p.to_string_lossy().to_string()),
            configured_bin_path: cfg.bin_path.clone(),
            auth_dir: Self::auth_dir_for(cfg, config_path)
                .to_string_lossy()
                .to_string(),
            port: if cfg.port == 0 { 18007 } else { cfg.port },
            external_url: cfg.external_url.clone(),
            default_model: cfg.default_model.clone(),
            default_thinking_level: cfg.default_thinking_level.clone(),
            context_limit: cfg.context_limit,
            continue_session: cfg.continue_session,
            auto_start: cfg.auto_start,
            cdp_address: cfg.cdp_address.clone(),
            timeout_secs: cfg.timeout_secs.clamp(15, 600),
            pid,
            reachable,
            total_models,
            available_models,
            unavailable_models,
            last_error,
        }
    }

    /// Direct non-streaming chat completion against Gemini Web with strict metadata validation
    /// and context-overflow normalization.
    #[allow(clippy::too_many_arguments)]
    pub async fn chat(
        &self,
        cfg: &GeminiWebConfig,
        model: Option<&str>,
        prompt: &str,
        system_prompt: Option<&str>,
        reasoning_effort: Option<&str>,
        max_tokens: Option<u64>,
        temperature: Option<f64>,
    ) -> Result<GeminiWebChatResult> {
        let prompt_trimmed = prompt.trim();
        if prompt_trimmed.is_empty() {
            bail!("prompt 不能为空");
        }
        let cat = self.fetch_catalog(cfg).await?;
        let chosen_model = model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let dm = cfg.default_model.trim();
                if dm.is_empty() {
                    None
                } else {
                    Some(dm)
                }
            })
            .or_else(|| {
                cat.models
                    .iter()
                    .find(|m| m.id == "gemini-auto")
                    .or_else(|| cat.models.first())
                    .map(|m| m.id.as_str())
            })
            .ok_or_else(|| anyhow!("当前没有可用的 Gemini Web 模型，请先在管理页导入 Google 账号"))?
            .to_string();

        if cat.unavailable.iter().any(|id| id == &chosen_model) {
            bail!(
                "模型 '{}' 当前没有可用账号，请在 Gemini-Web2API 管理页导入或刷新账号",
                chosen_model
            );
        }
        let model_meta = cat
            .models
            .iter()
            .find(|m| m.id == chosen_model)
            .ok_or_else(|| {
                let avail: Vec<&str> = cat.models.iter().map(|m| m.id.as_str()).collect();
                anyhow!(
                    "模型 '{}' 不在当前可用目录中。可用模型: {}",
                    chosen_model,
                    avail.join(", ")
                )
            })?;

        let chosen_effort = reasoning_effort
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let dt = cfg.default_thinking_level.trim();
                if dt.is_empty() {
                    None
                } else {
                    Some(dt)
                }
            })
            .map(str::to_string);

        if let Some(ref eff) = chosen_effort {
            if !model_meta.thinking_levels.is_empty()
                && !model_meta.thinking_levels.iter().any(|l| l == eff)
            {
                bail!(
                    "模型 '{}' 不支持思考强度 '{}'，可选档位: {}",
                    chosen_model,
                    eff,
                    model_meta.thinking_levels.join(", ")
                );
            }
        }

        let mut messages = Vec::new();
        if let Some(sys) = system_prompt.map(str::trim).filter(|s| !s.is_empty()) {
            messages.push(json!({ "role": "system", "content": sys }));
        }
        messages.push(json!({ "role": "user", "content": prompt_trimmed }));

        let mut payload = json!({
            "model": chosen_model,
            "messages": messages,
            "stream": false,
        });
        if let Some(ref eff) = chosen_effort {
            payload["reasoning_effort"] = json!(eff);
        }
        if let Some(mt) = max_tokens {
            payload["max_tokens"] = json!(mt);
        }
        if let Some(temp) = temperature {
            payload["temperature"] = json!(temp);
        }

        let v1_base = Self::effective_v1_base(cfg)?;
        let timeout = Duration::from_secs(cfg.timeout_secs.clamp(15, 600));
        let resp = self
            .http
            .post(format!("{}/chat/completions", v1_base))
            .timeout(timeout)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("请求 Gemini-Web2API 失败 ({})", v1_base))?;

        let status = resp.status();
        if !status.is_success() {
            if matches!(status.as_u16(), 400 | 413 | 422) {
                if let Ok(detail) = resp.json::<Value>().await {
                    if is_context_overflow_code(detail.get("error")) {
                        bail!(
                            "CONTEXT_LENGTH_EXCEEDED: 输入超出模型上下文窗口，请精简上下文后重试"
                        );
                    }
                }
            }
            bail!("Gemini-Web2API 返回 HTTP {}", status.as_u16());
        }

        let reply: Value = resp.json().await.context("解析模型响应 JSON 失败")?;
        verify_response_metadata(&reply, &chosen_model, chosen_effort.as_deref())?;

        let choice = reply
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or_else(|| anyhow!("模型返回缺少 choices"))?;
        let finish_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .unwrap_or("stop")
            .to_string();
        let msg = choice.get("message").unwrap_or(&Value::Null);
        let content = msg
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let reasoning_content = msg
            .get("reasoning_content")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.is_empty());

        Ok(GeminiWebChatResult {
            model: chosen_model,
            upstream_model: reply
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_string),
            reasoning_effort: chosen_effort,
            finish_reason,
            content,
            reasoning_content,
            usage: reply.get("usage").cloned(),
        })
    }

    /// Borrowed from `gemini-web-bridge/integrations/backend/keepalive.sh`:
    /// Check whether any model has an available account; if not (or `force=true`), run
    /// `gemini-web2api setup --cdp <cdp_address> --output <auth_dir>` to refresh session cookies.
    pub async fn keepalive(
        &self,
        cfg: &GeminiWebConfig,
        config_path: &Path,
        force: bool,
    ) -> Result<GeminiWebKeepaliveResult> {
        let cdp = if cfg.cdp_address.trim().is_empty() {
            "127.0.0.1:9222".to_string()
        } else {
            cfg.cdp_address.trim().to_string()
        };
        let before = self
            .fetch_catalog(cfg)
            .await
            .map(|c| c.models.len())
            .unwrap_or(0);
        if before > 0 && !force {
            return Ok(GeminiWebKeepaliveResult {
                ok: true,
                action: "healthy".to_string(),
                usable_models_before: before,
                usable_models_after: before,
                cdp_address: cdp,
                stdout: String::new(),
                stderr: String::new(),
            });
        }

        let bin = discover_binary(cfg, config_path)
            .ok_or_else(|| anyhow!("未找到 gemini-web2api 二进制文件，无法执行 CDP 保活刷新"))?;
        let auth_dir = Self::auth_dir_for(cfg, config_path);
        std::fs::create_dir_all(&auth_dir)?;

        let mut cmd = Command::new(&bin);
        cmd.arg("setup")
            .arg("--cdp")
            .arg(&cdp)
            .arg("--output")
            .arg(&auth_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = tokio::time::timeout(Duration::from_secs(30), cmd.output())
            .await
            .context("CDP 刷新会话超时（30s）")?
            .context("执行 gemini-web2api setup --cdp 失败")?;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let after = self
            .fetch_catalog(cfg)
            .await
            .map(|c| c.models.len())
            .unwrap_or(0);

        Ok(GeminiWebKeepaliveResult {
            ok: output.status.success(),
            action: if output.status.success() {
                "refreshed".to_string()
            } else {
                "failed".to_string()
            },
            usable_models_before: before,
            usable_models_after: after,
            cdp_address: cdp,
            stdout,
            stderr,
        })
    }

    pub async fn doctor(&self, cfg: &GeminiWebConfig) -> Value {
        let cached = self.runtime.lock().await.last_catalog.clone();
        match self.fetch_catalog(cfg).await {
            Ok(live) => {
                let drift = cached != live.models && !cached.is_empty();
                json!({
                    "ok": true,
                    "drift_detected": drift,
                    "live_models": live.models.len(),
                    "unavailable_models": live.unavailable.len(),
                    "excluded_by_context_limit": live.excluded_by_limit,
                    "models": live.models,
                })
            }
            Err(e) => json!({
                "ok": false,
                "error": e.to_string(),
                "cached_models": cached.len(),
            }),
        }
    }
}

pub fn default_data_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("gemini-web2api")
}

pub fn default_bin_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("bin")
}

fn binary_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "gemini-web2api.exe"
    } else {
        "gemini-web2api"
    }
}

pub fn discover_binary(cfg: &GeminiWebConfig, config_path: &Path) -> Option<PathBuf> {
    let configured = cfg.bin_path.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        if p.is_file() {
            return Some(p);
        }
    }
    let bin_name = binary_filename();
    for cand in [
        default_bin_dir(config_path).join(bin_name),
        default_data_dir(config_path).join("bin").join(bin_name),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let cand = PathBuf::from(home)
            .join(".gemini-web2api")
            .join("bin")
            .join(bin_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn select_release_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    let os_token = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch_token = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let ext = if cfg!(target_os = "windows") {
        ".zip"
    } else {
        ".tar.gz"
    };
    assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        !lower.contains("desktop")
            && lower.starts_with("gemini-web2api-")
            && lower.contains(os_token)
            && lower.contains(arch_token)
            && lower.ends_with(ext)
    })
}

pub async fn install_latest_binary(state: &Arc<AppState>) -> Result<GeminiWebInstallResult> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("mcp-server-box/", env!("CARGO_PKG_VERSION")))
        .build()?;

    let release: GithubRelease = client
        .get(GEMINI_WEB2API_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("请求 GitHub Releases API 失败")?
        .error_for_status()
        .context("GitHub Releases API 返回异常状态")?
        .json()
        .await
        .context("解析 Release JSON 失败")?;

    let asset = select_release_asset(&release.assets).ok_or_else(|| {
        anyhow!(
            "未找到匹配当前系统的 Gemini-Web2API 预编译包 ({})",
            release.tag_name
        )
    })?;

    if !asset
        .browser_download_url
        .starts_with(GEMINI_WEB2API_DOWNLOAD_PREFIX)
    {
        bail!("拒绝非官方前缀的下载地址: {}", asset.browser_download_url);
    }

    let resp = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .context("下载 Gemini-Web2API 压缩包失败")?
        .error_for_status()?;
    let bytes = resp.bytes().await.context("读取下载内容失败")?;
    if bytes.len() > MAX_DOWNLOAD_BYTES {
        bail!("下载包超过体积上限 ({} bytes)", MAX_DOWNLOAD_BYTES);
    }

    let bin_dir = default_bin_dir(&state.config_path);
    std::fs::create_dir_all(&bin_dir)?;
    let dest_bin = bin_dir.join(binary_filename());

    if asset.name.ends_with(".zip") {
        extract_binary_from_zip(&bytes, &dest_bin)?;
    } else {
        extract_binary_from_targz(&bytes, &dest_bin)?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest_bin, std::fs::Permissions::from_mode(0o755));
    }

    {
        let mut cfg = state.config.write().await;
        cfg.gemini_web.bin_path = dest_bin.to_string_lossy().to_string();
    }
    let _ = state.persist_config().await;

    Ok(GeminiWebInstallResult {
        ok: true,
        tag_name: release.tag_name,
        asset_name: asset.name.clone(),
        bin_path: dest_bin.to_string_lossy().to_string(),
    })
}

fn extract_binary_from_zip(archive_bytes: &[u8], dest_bin: &Path) -> Result<()> {
    let cursor = std::io::Cursor::new(archive_bytes);
    let mut zip = zip::ZipArchive::new(cursor).context("打开 ZIP 压缩包失败")?;
    let target_name = binary_filename();
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let path = Path::new(&name);
        if path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
        {
            continue;
        }
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname.eq_ignore_ascii_case(target_name) {
            let mut buf = Vec::new();
            entry
                .take(MAX_DOWNLOAD_BYTES as u64 + 1)
                .read_to_end(&mut buf)?;
            if buf.len() > MAX_DOWNLOAD_BYTES {
                bail!(
                    "ZIP 内可执行文件超出体积上限 ({} bytes)",
                    MAX_DOWNLOAD_BYTES
                );
            }
            let tmp = dest_bin.with_extension("part");
            std::fs::write(&tmp, &buf)?;
            std::fs::rename(&tmp, dest_bin)?;
            return Ok(());
        }
    }
    bail!("ZIP 压缩包中未找到 {}", target_name);
}

fn extract_binary_from_targz(archive_bytes: &[u8], dest_bin: &Path) -> Result<()> {
    let tmp_dir = std::env::temp_dir().join(format!("gwb-install-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir)?;
    let tgz = tmp_dir.join("pkg.tar.gz");
    std::fs::write(&tgz, archive_bytes)?;
    let status = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(&tgz)
        .arg("-C")
        .arg(&tmp_dir)
        .status()
        .context("调用 tar 解压失败")?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        bail!("tar 解压返回非零退出码");
    }
    let target_name = binary_filename();
    let mut found = None;
    for entry in walk_shallow(&tmp_dir) {
        if entry
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| n == target_name)
            .unwrap_or(false)
        {
            found = Some(entry);
            break;
        }
    }
    let res = if let Some(src) = found {
        let tmp = dest_bin.with_extension("part");
        std::fs::copy(&src, &tmp)?;
        std::fs::rename(&tmp, dest_bin)?;
        Ok(())
    } else {
        Err(anyhow!("tar.gz 压缩包中未找到 {}", target_name))
    };
    let _ = std::fs::remove_dir_all(&tmp_dir);
    res
}

fn walk_shallow(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_file() {
            out.push(p);
        } else if p.is_dir() {
            if let Ok(sub) = std::fs::read_dir(&p) {
                for s in sub.flatten() {
                    if s.path().is_file() {
                        out.push(s.path());
                    }
                }
            }
        }
    }
    out
}

/// Filter & normalize `/v1/models` catalog (borrowed from `gemini-web-bridge/integrations/catalog.mjs`).
pub fn filter_and_normalize_catalog(
    raw: &Value,
    context_limit: Option<u64>,
) -> Result<GeminiWebCatalog> {
    let data = raw
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("无效的模型目录响应（缺少 data 数组）"))?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    let mut unavailable = Vec::new();
    let mut excluded_by_limit = Vec::new();

    for item in data {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        let avail_count = item.get("available_account_count").and_then(Value::as_u64);
        if avail_count == Some(0) {
            unavailable.push(id.to_string());
            continue;
        }
        let input_modalities: Vec<String> = item
            .get("input_modalities")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|m| matches!(*m, "text" | "image"))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["text".to_string()]);
        if !input_modalities.iter().any(|m| m == "text") {
            continue;
        }

        let raw_levels: Vec<&str> = item
            .get("thinking_levels")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let thinking_levels: Vec<String> = VALID_THINKING_LEVELS
            .iter()
            .filter(|l| raw_levels.contains(*l))
            .map(|l| (*l).to_string())
            .collect();

        let raw_window = item
            .get("context_window")
            .or_else(|| item.get("context_length"))
            .and_then(Value::as_u64);
        let max_tokens = item
            .get("max_tokens")
            .or_else(|| item.get("max_output_tokens"))
            .and_then(Value::as_u64);

        let effective_window = match (context_limit, raw_window) {
            (Some(lim), Some(win)) if lim < win => Some(lim),
            (Some(lim), None) => Some(lim),
            (_, win) => win,
        };
        if let (Some(lim), Some(mt)) = (context_limit, max_tokens) {
            if lim <= mt {
                excluded_by_limit.push(id.to_string());
                continue;
            }
        }

        let display_name = item
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(id)
            .to_string();

        models.push(GeminiWebModel {
            id: id.to_string(),
            display_name,
            thinking_levels,
            input_modalities,
            context_window: effective_window,
            max_tokens,
            available_account_count: avail_count,
        });
    }

    Ok(GeminiWebCatalog {
        models,
        unavailable,
        excluded_by_limit,
    })
}

/// Verify upstream reply `model` and `reasoning_effort` metadata against the request
/// (borrowed from `gemini-web-bridge/integrations/provider.mjs`'s `checkMetadata`).
pub fn verify_response_metadata(
    reply: &Value,
    requested_model: &str,
    requested_effort: Option<&str>,
) -> Result<()> {
    if is_context_overflow_code(reply.get("error")) {
        bail!("CONTEXT_LENGTH_EXCEEDED");
    }
    if reply.get("error").is_some() {
        bail!("上游模型返回错误");
    }
    if let Some(m) = reply.get("model").and_then(Value::as_str) {
        if !m.is_empty() && m != requested_model {
            bail!(
                "上游模型标识不匹配: 请求 '{}'，实际返回 '{}'",
                requested_model,
                m
            );
        }
    }
    if let (Some(req_eff), Some(rep_eff)) = (
        requested_effort,
        reply.get("reasoning_effort").and_then(Value::as_str),
    ) {
        if !rep_eff.is_empty() && rep_eff != req_eff {
            bail!(
                "上游思考强度不匹配: 请求 '{}'，实际返回 '{}'",
                req_eff,
                rep_eff
            );
        }
    }
    Ok(())
}

/// Validate complete tool calls before releasing buffered SSE frames or JSON replies
/// (borrowed from `gemini-web-bridge/integrations/provider.mjs`'s `validateCalls`).
pub fn validate_tool_calls_complete(
    calls: &[Value],
    finish_reason: Option<&str>,
    request: &Value,
) -> Result<()> {
    let finish = finish_reason.unwrap_or("");
    if !matches!(finish, "stop" | "length" | "content_filter" | "tool_calls") {
        bail!("响应缺少合法的 finish_reason");
    }
    if (finish == "tool_calls") != !calls.is_empty() {
        bail!("finish_reason 与 tool_calls 数量不一致（疑似流式截断）");
    }
    let allowed: HashSet<&str> = request
        .get("tools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.get("function")?.get("name")?.as_str())
                .collect()
        })
        .unwrap_or_default();
    let required_fn = request
        .get("tool_choice")
        .and_then(|tc| tc.get("function"))
        .and_then(|f| f.get("name"))
        .and_then(Value::as_str);
    let choice_str = request.get("tool_choice").and_then(Value::as_str);

    if calls.is_empty() && (required_fn.is_some() || choice_str == Some("required")) {
        bail!("请求强制要求工具调用但模型未返回 tool_calls");
    }
    let mut seen_ids = HashSet::new();
    for call in calls {
        let id = call.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let ctype = call.get("type").and_then(Value::as_str).unwrap_or("");
        let name = call
            .get("function")
            .and_then(|f| f.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let args_str = call
            .get("function")
            .and_then(|f| f.get("arguments"))
            .and_then(Value::as_str);

        if id.is_empty()
            || !seen_ids.insert(id.to_string())
            || ctype != "function"
            || name.is_empty()
            || !allowed.contains(name)
            || choice_str == Some("none")
            || required_fn.map(|r| r != name).unwrap_or(false)
        {
            bail!("非法的 tool_call 定义或不在工具白名单内: {}", name);
        }
        let Some(raw_args) = args_str else {
            bail!("tool_call '{}' 缺少 arguments 字符串", name);
        };
        let parsed: Value = serde_json::from_str(raw_args)
            .with_context(|| format!("tool_call '{}' 参数 JSON 不完整", name))?;
        if !parsed.is_object() {
            bail!("tool_call '{}' 参数必须是 JSON 对象", name);
        }
    }
    Ok(())
}

/// Validate a buffered OpenAI SSE stream payload: ensures `[DONE]` terminator, metadata match,
/// and complete JSON tool calls before forwarding to coding-agent clients.
#[allow(dead_code)]
pub fn validate_sse_stream_buffer(raw_sse: &str, request: &Value) -> Result<String> {
    let req_model = request.get("model").and_then(Value::as_str).unwrap_or("");
    let req_effort = request.get("reasoning_effort").and_then(Value::as_str);
    let mut calls: BTreeMap<usize, (String, String, String, String)> = BTreeMap::new();
    let mut finish_reason: Option<String> = None;
    let mut saw_done = false;
    let mut out = String::with_capacity(raw_sse.len());

    for line in raw_sse.lines() {
        if line == ": ping" {
            out.push_str(": ping\n\n");
            continue;
        }
        let Some(rest) = line.strip_prefix("data:") else {
            continue;
        };
        let data = rest.trim();
        if data == "[DONE]" {
            saw_done = true;
            let assembled: Vec<Value> = calls
                .values()
                .map(|(id, ctype, name, args)| {
                    json!({
                        "id": id,
                        "type": ctype,
                        "function": { "name": name, "arguments": args }
                    })
                })
                .collect();
            validate_tool_calls_complete(&assembled, finish_reason.as_deref(), request)?;
            out.push_str("data: [DONE]\n\n");
            break;
        }
        let chunk: Value = serde_json::from_str(data).context("解析 SSE data JSON 失败")?;
        verify_response_metadata(&chunk, req_model, req_effort)?;
        if let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        {
            if let Some(tcs) = choice
                .get("delta")
                .and_then(|d| d.get("tool_calls"))
                .and_then(Value::as_array)
            {
                for part in tcs {
                    let idx = part
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| anyhow!("tool_call delta 缺少 index"))?
                        as usize;
                    let entry = calls.entry(idx).or_insert_with(|| {
                        (
                            part.get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            part.get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("function")
                                .to_string(),
                            part.get("function")
                                .and_then(|f| f.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            String::new(),
                        )
                    });
                    if let Some(arg_part) = part
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(Value::as_str)
                    {
                        entry.3.push_str(arg_part);
                    }
                }
            }
            if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                if !fr.is_empty() {
                    finish_reason = Some(fr.to_string());
                }
            }
        }
        out.push_str("data: ");
        out.push_str(data);
        out.push_str("\n\n");
    }

    if !saw_done {
        bail!("上游 SSE 流在收到 [DONE] 前意外终止");
    }
    Ok(out)
}

/// Mount OpenAI-compatible guarded bridge routes (`/v1/gemini-web/models` and
/// `/v1/gemini-web/chat/completions`) protected by MCP Bearer Token, IP whitelist,
/// bound policy permission, and `builtin:gemini-web` Gate 0.
pub fn bridge_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/v1/gemini-web/models", get(bridge_models_handler))
        .route(
            "/v1/gemini-web/chat/completions",
            post(bridge_chat_completions_handler),
        )
        .layer(DefaultBodyLimit::max(MAX_CHAT_BODY_BYTES))
        .with_state(state)
}

async fn require_bridge_access(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
    required_tool: &str,
) -> Result<(), Response> {
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_GEMINI_WEB)
        .await
    {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": { "message": "builtin:gemini-web 插件未启用，请先在插件管理页开启" }
            })),
        )
            .into_response());
    }
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        });
    let client_ip = extract_client_ip(headers, &peer_addr.ip().to_string());
    let cfg = state.config.read().await;
    let client = match verify_mcp_bearer(&cfg, bearer, &client_ip) {
        Ok(c) => c,
        Err(_) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Unauthorized: invalid Bearer token or blocked IP" } })),
            )
                .into_response());
        }
    };
    if !cfg.is_tool_enabled_for_policy(&client.policy_id, required_tool) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": {
                    "message": format!(
                        "Forbidden: token policy '{}' does not allow '{}'",
                        client.policy_id, required_tool
                    )
                }
            })),
        )
            .into_response());
    }
    Ok(())
}

async fn bridge_models_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_bridge_access(&state, &headers, peer_addr, "gemini_web_models").await
    {
        return resp;
    }
    let cfg = state.config.read().await.gemini_web.clone();
    match state.gemini_web.fetch_catalog(&cfg).await {
        Ok(cat) => {
            let data: Vec<Value> = cat
                .models
                .into_iter()
                .map(|m| {
                    json!({
                        "object": "model",
                        "id": m.id,
                        "display_name": m.display_name,
                        "thinking_levels": m.thinking_levels,
                        "input_modalities": m.input_modalities,
                        "context_window": m.context_window,
                        "max_tokens": m.max_tokens,
                        "available_account_count": m.available_account_count,
                    })
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({ "object": "list", "data": data })),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": { "message": e.to_string() } })),
        )
            .into_response(),
    }
}

async fn bridge_chat_completions_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(resp) = require_bridge_access(&state, &headers, peer_addr, "gemini_web_chat").await {
        return resp;
    }
    if body.len() > MAX_CHAT_BODY_BYTES {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": { "message": "Request too large" } })),
        )
            .into_response();
    }
    let request: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "message": "Invalid JSON body" } })),
            )
                .into_response();
        }
    };
    let valid_messages = request
        .get("messages")
        .and_then(Value::as_array)
        .map(|arr| !arr.is_empty())
        .unwrap_or(false);
    let valid_n = request
        .get("n")
        .map(|n| n.as_u64() == Some(1))
        .unwrap_or(true);
    if !valid_messages || !valid_n {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "Expected non-empty messages array and n=1" } })),
        )
            .into_response();
    }
    let req_model = request.get("model").and_then(Value::as_str).unwrap_or("");
    let req_effort = request.get("reasoning_effort").and_then(Value::as_str);
    let is_stream = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let cfg = state.config.read().await.gemini_web.clone();
    let v1_base = match GeminiWebManager::effective_v1_base(&cfg) {
        Ok(u) => u,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": e.to_string() } })),
            )
                .into_response();
        }
    };

    let timeout = Duration::from_secs(cfg.timeout_secs.clamp(15, 600));
    let resp = match state
        .gemini_web
        .http
        .post(format!("{}/chat/completions", v1_base))
        .timeout(timeout)
        .header("Content-Type", "application/json")
        .body(body.to_vec())
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": format!("Upstream error: {}", e) } })),
            )
                .into_response();
        }
    };

    let status = resp.status();
    if !status.is_success() {
        if matches!(status.as_u16(), 400 | 413 | 422) {
            if let Ok(detail) = resp.json::<Value>().await {
                if is_context_overflow_code(detail.get("error")) {
                    return (status, Json(sanitized_context_overflow_body())).into_response();
                }
            }
        }
        return (
            status,
            Json(json!({ "error": { "message": format!("Model endpoint returned HTTP {}", status.as_u16()) } })),
        )
            .into_response();
    }

    if is_stream {
        let req_model_owned = req_model.to_string();
        let req_effort_owned = req_effort.map(str::to_string);
        let req_cloned = request.clone();
        let (tx, rx) = mpsc::channel::<Result<String, std::io::Error>>(32);

        let mut resp = resp;
        tokio::spawn(async move {
            let mut line_buf = String::new();
            let mut total_bytes: usize = 0;
            let mut calls: BTreeMap<usize, (String, String, String, String)> = BTreeMap::new();
            let mut pending: Vec<String> = Vec::new();
            let mut finish_reason: Option<String> = None;

            while let Ok(Some(bytes)) = resp.chunk().await {
                total_bytes = total_bytes.saturating_add(bytes.len());
                if total_bytes > MAX_CHAT_BODY_BYTES {
                    let _ = tx
                        .send(Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Upstream SSE response exceeded size limit",
                        )))
                        .await;
                    return;
                }
                line_buf.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(nl_pos) = line_buf.find('\n') {
                    let mut line = line_buf[..nl_pos].to_string();
                    line_buf.drain(..=nl_pos);
                    if line.ends_with('\r') {
                        line.pop();
                    }
                    if line == ": ping" {
                        if tx.send(Ok(": ping\n\n".to_string())).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    let Some(rest) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = rest.trim();
                    if data == "[DONE]" {
                        let assembled: Vec<Value> = calls
                            .values()
                            .map(|(id, ctype, name, args)| {
                                json!({
                                    "id": id,
                                    "type": ctype,
                                    "function": { "name": name, "arguments": args }
                                })
                            })
                            .collect();
                        if validate_tool_calls_complete(
                            &assembled,
                            finish_reason.as_deref(),
                            &req_cloned,
                        )
                        .is_err()
                        {
                            let _ = tx
                                .send(Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Stream tool_call validation failed",
                                )))
                                .await;
                            return;
                        }
                        for frame in pending.drain(..) {
                            if tx.send(Ok(format!("data: {frame}\n\n"))).await.is_err() {
                                return;
                            }
                        }
                        let _ = tx.send(Ok("data: [DONE]\n\n".to_string())).await;
                        return;
                    }
                    let chunk: Value = match serde_json::from_str(data) {
                        Ok(v) => v,
                        Err(_) => {
                            let _ = tx
                                .send(Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Invalid SSE JSON frame",
                                )))
                                .await;
                            return;
                        }
                    };
                    if let Err(e) = verify_response_metadata(
                        &chunk,
                        &req_model_owned,
                        req_effort_owned.as_deref(),
                    ) {
                        if e.to_string().contains("CONTEXT_LENGTH_EXCEEDED") {
                            let _ = tx
                                .send(Ok(format!(
                                    "data: {}\n\n",
                                    sanitized_context_overflow_body()
                                )))
                                .await;
                            return;
                        }
                        let _ = tx
                            .send(Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                e.to_string(),
                            )))
                            .await;
                        return;
                    }
                    if let Some(choice) = chunk
                        .get("choices")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                    {
                        if let Some(tcs) = choice
                            .get("delta")
                            .and_then(|d| d.get("tool_calls"))
                            .and_then(Value::as_array)
                        {
                            for part in tcs {
                                let Some(idx) = part.get("index").and_then(Value::as_u64) else {
                                    let _ = tx
                                        .send(Err(std::io::Error::new(
                                            std::io::ErrorKind::InvalidData,
                                            "tool_call delta missing index",
                                        )))
                                        .await;
                                    return;
                                };
                                let entry = calls.entry(idx as usize).or_insert_with(|| {
                                    (
                                        part.get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        part.get("type")
                                            .and_then(Value::as_str)
                                            .unwrap_or("function")
                                            .to_string(),
                                        part.get("function")
                                            .and_then(|f| f.get("name"))
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        String::new(),
                                    )
                                });
                                if let Some(arg_part) = part
                                    .get("function")
                                    .and_then(|f| f.get("arguments"))
                                    .and_then(Value::as_str)
                                {
                                    entry.3.push_str(arg_part);
                                }
                            }
                        }
                        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                            if !fr.is_empty() {
                                finish_reason = Some(fr.to_string());
                            }
                        }
                    }
                    // Plain text frames stream immediately; once tool_calls or finish_reason
                    // appear, buffer until [DONE] is validated.
                    if !calls.is_empty() || finish_reason.is_some() {
                        pending.push(data.to_string());
                    } else if tx.send(Ok(format!("data: {data}\n\n"))).await.is_err() {
                        return;
                    }
                }
            }
            let _ = tx
                .send(Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "Upstream SSE stream terminated before [DONE]",
                )))
                .await;
        });

        let out_stream = futures_util::stream::unfold(rx, |mut rx| async {
            rx.recv().await.map(|item| (item, rx))
        });
        (
            StatusCode::OK,
            [
                (axum::http::header::CONTENT_TYPE, "text/event-stream"),
                (axum::http::header::CACHE_CONTROL, "no-cache"),
            ],
            Body::from_stream(out_stream),
        )
            .into_response()
    } else {
        let reply: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": "Invalid JSON from upstream" } })),
                )
                    .into_response();
            }
        };
        if let Err(e) = verify_response_metadata(&reply, req_model, req_effort) {
            if e.to_string().contains("CONTEXT_LENGTH_EXCEEDED") {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(sanitized_context_overflow_body()),
                )
                    .into_response();
            }
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "message": e.to_string() } })),
            )
                .into_response();
        }
        if let Some(choice) = reply
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        {
            let calls = choice
                .get("message")
                .and_then(|m| m.get("tool_calls"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let finish = choice.get("finish_reason").and_then(Value::as_str);
            if let Err(e) = validate_tool_calls_complete(&calls, finish, &request) {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": { "message": e.to_string() } })),
                )
                    .into_response();
            }
        }
        (StatusCode::OK, Json(reply)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_loopback_base_url() {
        assert_eq!(
            validate_loopback_base_url("http://127.0.0.1:18007/v1/").unwrap(),
            "http://127.0.0.1:18007/v1"
        );
        assert_eq!(
            validate_loopback_base_url("http://localhost:8007").unwrap(),
            "http://localhost:8007"
        );
        assert!(validate_loopback_base_url("https://example.com/v1").is_err());
        assert!(validate_loopback_base_url("http://user:pass@127.0.0.1:18007").is_err());
        assert!(validate_loopback_base_url("http://127.0.0.1:18007/v1?foo=1").is_err());
    }

    #[test]
    fn test_filter_and_normalize_catalog_caps_and_skips_unavailable() {
        let raw = json!({
            "data": [
                {
                    "id": "gemini-neon-task",
                    "display_name": "Neon Task",
                    "available_account_count": 2,
                    "thinking_levels": ["high", "low", "unknown"],
                    "input_modalities": ["text", "image"],
                    "context_window": 1000000,
                    "max_tokens": 65536
                },
                {
                    "id": "gemini-carbon",
                    "available_account_count": 0,
                    "input_modalities": ["text"]
                },
                {
                    "id": "gemini-small-excluded",
                    "available_account_count": 1,
                    "input_modalities": ["text"],
                    "context_window": 200000,
                    "max_tokens": 131072
                }
            ]
        });
        let cat = filter_and_normalize_catalog(&raw, Some(131072)).unwrap();
        assert_eq!(cat.models.len(), 1);
        assert_eq!(cat.models[0].id, "gemini-neon-task");
        assert_eq!(cat.models[0].context_window, Some(131072));
        assert_eq!(cat.models[0].thinking_levels, vec!["low", "high"]);
        assert_eq!(cat.unavailable, vec!["gemini-carbon"]);
        assert_eq!(cat.excluded_by_limit, vec!["gemini-small-excluded"]);
    }

    #[test]
    fn test_validate_tool_calls_complete_rejects_truncated_and_unknown_tools() {
        let req = json!({
            "model": "gemini-neon-task",
            "tools": [{ "type": "function", "function": { "name": "read_file" } }]
        });
        let good = vec![json!({
            "id": "call_1",
            "type": "function",
            "function": { "name": "read_file", "arguments": "{\"path\":\"a.rs\"}" }
        })];
        assert!(validate_tool_calls_complete(&good, Some("tool_calls"), &req).is_ok());
        // Truncated by output length
        assert!(validate_tool_calls_complete(&good, Some("length"), &req).is_err());
        // Invalid JSON arguments
        let broken = vec![json!({
            "id": "call_1",
            "type": "function",
            "function": { "name": "read_file", "arguments": "{\"path\":" }
        })];
        assert!(validate_tool_calls_complete(&broken, Some("tool_calls"), &req).is_err());
        // Unknown tool name
        let unknown = vec![json!({
            "id": "call_1",
            "type": "function",
            "function": { "name": "rm_rf", "arguments": "{}" }
        })];
        assert!(validate_tool_calls_complete(&unknown, Some("tool_calls"), &req).is_err());
    }

    #[test]
    fn test_validate_sse_stream_buffer_and_metadata() {
        let req = json!({
            "model": "gemini-neon-task",
            "reasoning_effort": "high",
            "tools": [{ "type": "function", "function": { "name": "echo" } }]
        });
        let valid_sse = concat!(
            ": ping\n\n",
            "data: {\"model\":\"gemini-neon-task\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"echo\",\"arguments\":\"{\\\"x\\\":\"}}]}}]}\n\n",
            "data: {\"model\":\"gemini-neon-task\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let validated = validate_sse_stream_buffer(valid_sse, &req).unwrap();
        assert!(validated.contains(": ping"));
        assert!(validated.contains("data: [DONE]"));

        // Missing [DONE] must fail
        let truncated = "data: {\"model\":\"gemini-neon-task\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n";
        assert!(validate_sse_stream_buffer(truncated, &req).is_err());

        // Mismatched model metadata must fail
        let wrong_model = "data: {\"model\":\"other-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        assert!(validate_sse_stream_buffer(wrong_model, &req).is_err());
    }
}
