use crate::config::GeminiWebConfig;
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use axum::http::StatusCode;
use axum::Router;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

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

struct GeminiWebRuntime {
    child: Option<Child>,
    pid: Option<u32>,
    last_error: Option<String>,
    last_catalog: Vec<GeminiWebModel>,
}

pub struct GeminiWebManager {
    runtime: Mutex<GeminiWebRuntime>,
    pub(crate) http: reqwest::Client,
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
            bail!("当前已配置外部 gemini-web-bridge 地址（external_url），无需启动内置 Sidecar");
        }
        let (running, existing_pid) = self.is_sidecar_running().await;
        if running {
            if let Some(pid) = existing_pid {
                return Ok(pid);
            }
        }
        let bin = discover_binary(cfg, config_path).ok_or_else(|| {
            anyhow!("未找到 gemini-web-bridge 可执行文件，请先点击「编译本地引擎」或配置路径")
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
            .with_context(|| format!("启动 gemini-web-bridge 失败: {}", bin.display()))?;
        let pid = child.id().unwrap_or(0);

        {
            let mut rt = self.runtime.lock().await;
            rt.child = Some(child);
            rt.pid = Some(pid);
            rt.last_error = None;
        }

        // Brief readiness wait (up to 4 seconds) with early-exit crash diagnostics
        let v1_base = format!("http://{}/v1", listen);
        let accounts_probe = format!("http://{}/api/accounts", listen);
        for _ in 0..16 {
            {
                let mut rt = self.runtime.lock().await;
                if let Some(c) = rt.child.as_mut() {
                    if let Ok(Some(exit)) = c.try_wait() {
                        rt.child = None;
                        rt.pid = None;
                        let tail = read_log_tail(&log_path, 5);
                        let msg = if tail.is_empty() {
                            format!("gemini-web-bridge 启动后立即退出（{exit}），请检查端口 {port} 是否被占用")
                        } else {
                            format!("gemini-web-bridge 启动后立即退出（{exit}）: {tail}")
                        };
                        rt.last_error = Some(msg.clone());
                        bail!("{msg}");
                    }
                }
            }
            if self
                .http
                .get(&accounts_probe)
                .timeout(Duration::from_millis(500))
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false)
                || self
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
            .with_context(|| format!("无法连接本地 gemini-web-bridge ({})", v1_base))?;
        if !resp.status().is_success() {
            bail!(
                "gemini-web-bridge /v1/models 返回 HTTP {}",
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
        account_id: Option<&str>,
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
                "模型 '{}' 当前没有可用账号，请在「账号管理」区域导入或刷新账号",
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
        let mut req_builder = self
            .http
            .post(format!("{}/chat/completions", v1_base))
            .timeout(timeout)
            .json(&payload);
        if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
            req_builder = req_builder.header("X-Gemini-Web2API-Account", acc);
        }
        let resp = req_builder
            .send()
            .await
            .with_context(|| format!("请求 gemini-web-bridge 失败 ({})", v1_base))?;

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
            bail!("gemini-web-bridge 返回 HTTP {}", status.as_u16());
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
    /// `gemini-web-bridge setup --cdp <cdp_address> --output <auth_dir>` to refresh session cookies.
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
            .ok_or_else(|| anyhow!("未找到 gemini-web-bridge 二进制文件，无法执行 CDP 保活刷新"))?;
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
            .context("执行 gemini-web-bridge setup --cdp 失败")?;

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

    /// Forward a loopback account-management request to our local `gemini-web-bridge` `/api/...` endpoint.
    pub async fn proxy_bridge_api(
        &self,
        cfg: &GeminiWebConfig,
        method: reqwest::Method,
        api_subpath: &str,
        body: Option<Value>,
    ) -> Result<(StatusCode, Value)> {
        let origin = Self::effective_origin(cfg)?;
        let url = format!(
            "{}/api/{}",
            origin.trim_end_matches('/'),
            api_subpath.trim_start_matches('/')
        );
        let mut req = self
            .http
            .request(method, &url)
            .timeout(Duration::from_secs(45));
        if let Some(payload) = body {
            req = req.json(&payload);
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("无法连接本地 gemini-web-bridge ({origin})"))?;
        let status =
            StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        let text = resp.text().await.unwrap_or_default();
        let parsed =
            serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({ "raw": text }));
        Ok((status, parsed))
    }
}

pub fn default_data_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("gemini-web-bridge")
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
        "gemini-web-bridge.exe"
    } else {
        "gemini-web-bridge"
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
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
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
    None
}

fn locate_bridge_source_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("sidecar").join("gemini-web-bridge"));
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_dir.join("sidecar").join("gemini-web-bridge"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("sidecar").join("gemini-web-bridge"));
            if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(parent.join("sidecar").join("gemini-web-bridge"));
            }
        }
    }
    candidates
        .into_iter()
        .find(|p| p.join("go.mod").is_file() && p.join("cmd").join("gemini-web-bridge").is_dir())
}

/// Build our self-owned stripped-down `sidecar/gemini-web-bridge` Go binary locally.
pub async fn install_latest_binary(state: &Arc<AppState>) -> Result<GeminiWebInstallResult> {
    let src_dir = locate_bridge_source_dir().ok_or_else(|| {
        anyhow!("未找到本地桥接源码目录 sidecar/gemini-web-bridge，请确认在 mcp-server-box 仓库内运行或手动配置 bin_path")
    })?;
    let bin_dir = default_bin_dir(&state.config_path);
    std::fs::create_dir_all(&bin_dir)
        .with_context(|| format!("创建二进制目录失败: {}", bin_dir.display()))?;
    let dest_bin = bin_dir.join(binary_filename());
    let staging_bin = bin_dir.join(if cfg!(target_os = "windows") {
        "gemini-web-bridge.new.exe"
    } else {
        "gemini-web-bridge.new"
    });

    let mut cmd = Command::new("go");
    cmd.arg("build")
        .arg("-o")
        .arg(&staging_bin)
        .arg("./cmd/gemini-web-bridge")
        .current_dir(&src_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(Duration::from_secs(180), cmd.output())
        .await
        .context("编译 sidecar/gemini-web-bridge 超时（180s）")?
        .context("调用 go build 失败，请确认本机已安装 Go 工具链")?;

    if !output.status.success() {
        let _ = std::fs::remove_file(&staging_bin);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        bail!("编译本地桥接引擎失败: {stderr}");
    }

    // Stop any running managed sidecar before swapping the binary (prevents Windows exe lock).
    let was_running = state.gemini_web.stop().await;
    if let Err(e) = std::fs::rename(&staging_bin, &dest_bin) {
        let _ = std::fs::remove_file(&staging_bin);
        bail!("替换本地桥接引擎二进制失败（请确认没有外部进程占用）: {e}");
    }
    if was_running {
        let cfg = state.config.read().await.gemini_web.clone();
        let _ = state.gemini_web.start(&cfg, &state.config_path).await;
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
        tag_name: "local-self-built".to_string(),
        asset_name: "sidecar/gemini-web-bridge".to_string(),
        bin_path: dest_bin.to_string_lossy().to_string(),
    })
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

/// Mount OpenAI-compatible guarded To-API bridge routes (`/v1/gemini-web/*`,
/// `/v1/bridge/chrome/*`, `/v1/bridge/sidecar/*`).
pub fn bridge_router(state: Arc<AppState>) -> Router {
    crate::gemini_web_to_api::bridge_router(state)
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
