use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex as AsyncMutex, RwLock};

pub const BUILTIN_AI_CHAT: &str = "builtin:ai-chat";
pub const BUILTIN_SESSIONS_USAGE: &str = "builtin:sessions-usage";
pub const BUILTIN_MAGPIE_GATEWAY: &str = "builtin:magpie-gateway";
pub const BUILTIN_QUICK_PHRASES: &str = "builtin:quick-phrases";
pub const BUILTIN_TUNNEL: &str = "builtin:tunnel";
pub const BUILTIN_PROTOCOL_BRIDGE: &str = "builtin:protocol-bridge";
pub const BUILTIN_RUSTXNG: &str = "builtin:rustxng";
pub const BUILTIN_OPS_TOOLBOX: &str = "builtin:ops-toolbox";
pub const BUILTIN_CHANNELS: &str = "builtin:channels";
pub const BUILTIN_BOT_FACTORY: &str = "builtin:bot-factory";
pub const BUILTIN_GEMINI_API: &str = "builtin:gemini-api";
pub const BUILTIN_GEMINI_WEB: &str = "builtin:gemini-web";

pub const ALL_BUILTINS: &[&str] = &[
    BUILTIN_AI_CHAT,
    BUILTIN_SESSIONS_USAGE,
    BUILTIN_MAGPIE_GATEWAY,
    BUILTIN_QUICK_PHRASES,
    BUILTIN_TUNNEL,
    BUILTIN_PROTOCOL_BRIDGE,
    BUILTIN_RUSTXNG,
    BUILTIN_OPS_TOOLBOX,
    BUILTIN_CHANNELS,
    BUILTIN_BOT_FACTORY,
    BUILTIN_GEMINI_API,
    BUILTIN_GEMINI_WEB,
];

/// Built-in plugins temporarily hidden outside `dev` mode until testing completes.
pub const DEV_ONLY_BUILTINS: &[&str] = &[
    BUILTIN_AI_CHAT,
    BUILTIN_OPS_TOOLBOX,
    BUILTIN_CHANNELS,
];

/// Returns true if the given plugin id or spec is restricted to `dev` mode.
pub fn is_dev_only_plugin(id_or_spec: &str) -> bool {
    let trimmed = id_or_spec.trim();
    DEV_ONLY_BUILTINS.iter().any(|&spec| {
        spec == trimmed || spec.strip_prefix("builtin:") == Some(trimmed)
    })
}

/// Evaluates whether a plugin should be visible/active under the given `dev_mode` flag.
pub fn is_plugin_visible_in(id_or_spec: &str, dev_mode: bool) -> bool {
    !is_dev_only_plugin(id_or_spec) || dev_mode
}

/// Evaluates whether a plugin is visible/active in the current runtime mode.
pub fn is_plugin_visible(id_or_spec: &str) -> bool {
    is_plugin_visible_in(id_or_spec, crate::is_dev_mode())
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Exact Magpie `plugins.json` file schema (`~/.config/magpie/plugins.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginsFile {
    #[serde(default)]
    pub plugins: Vec<PluginEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
    #[serde(default)]
    pub mirrors_cn: bool,
    #[serde(default)]
    pub npm_registry: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEntry {
    pub spec: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoupdate: Option<String>,
}

/// `magpie.page` manifest block inside `package.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MagpiePageManifest {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub replaces: Option<String>,
}

/// `magpie.panels[]` manifest item inside `package.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MagpiePanelManifest {
    #[serde(default)]
    pub slot: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
}

/// `magpie.actions[]` manifest item inside `package.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MagpieActionManifest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub menu: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
}

/// `package.json` -> `"magpie": { ... }` object.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MagpieManifest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub summary: Option<Value>,
    #[serde(default)]
    pub page: Option<MagpiePageManifest>,
    #[serde(default)]
    pub panels: Vec<MagpiePanelManifest>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub options: Option<Value>,
    #[serde(default)]
    pub actions: Vec<MagpieActionManifest>,
    #[serde(default)]
    pub middleware: Option<String>,
    #[serde(default)]
    pub gateway: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default, rename = "privacyModels")]
    pub privacy_models: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalPluginTool {
    pub plugin_id: String,
    pub tool_name: String,
    pub full_name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginPanelRuntime {
    pub index: usize,
    pub slot: String,
    pub title: String,
    pub titles: BTreeMap<String, String>,
    pub url: String,
}

/// Resolved runtime descriptor of an installed plugin (built-in or external Magpie/OpenCode package).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedPlugin {
    pub id: String,
    pub spec: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub summary_zh: String,
    pub kind: String, // "page" | "tools" | "middleware" | "provider" | "agent" | "privacy"
    pub builtin: bool,
    pub enabled: bool,
    pub icon: Option<String>,
    pub page: Option<MagpiePageManifest>,
    pub panels: Vec<MagpiePanelManifest>,
    #[serde(default)]
    pub panel_urls: Vec<PluginPanelRuntime>,
    pub permissions: Vec<String>,
    pub actions: Vec<MagpieActionManifest>,
    pub options: Value,
    pub default_options: Value,
    pub page_token: Option<String>,
    pub page_url: Option<String>,
    pub tools: Vec<String>,
    pub source_type: String, // "builtin" | "local" | "npm" | "git"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_error: Option<String>,
    #[serde(skip)]
    pub root_dir: Option<PathBuf>,
    #[serde(skip)]
    pub server_entry: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverPluginItem {
    pub spec: String,
    pub name: String,
    pub description: String,
    pub summary_zh: String,
    pub kind: String,
    pub icon: Option<String>,
    pub installed: bool,
    pub official: bool,
    pub repo_url: Option<String>,
}

struct PersistentToolHost {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    stdout: BufReader<tokio::process::ChildStdout>,
    next_id: u64,
}

impl PersistentToolHost {
    async fn spawn(runtime: &str, script: &Path) -> Result<Self> {
        let mut cmd = tokio::process::Command::new(runtime);
        cmd.arg(script)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let mut child = cmd.spawn().context("启动常驻插件宿主进程失败")?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow!("missing host stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("missing host stdout"))?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        })
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let line = serde_json::to_string(&json!({ "id": id, "method": method, "params": params }))?;
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;

        let mut resp_line = String::new();
        let n = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            self.stdout.read_line(&mut resp_line),
        )
        .await
        .map_err(|_| anyhow!("插件宿主响应超时（30s）"))??;
        if n == 0 {
            return Err(anyhow!("插件宿主进程已退出"));
        }
        let parsed: Value = serde_json::from_str(resp_line.trim())
            .with_context(|| format!("插件宿主 JSON-RPC 响应解析失败: {}", resp_line.trim()))?;
        if let Some(err) = parsed.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("插件执行失败");
            return Err(anyhow!("{}", msg));
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn kill(&mut self) {
        crate::proc_pool::kill_process_tree(self.child.id());
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

pub struct PluginManager {
    config_dir: PathBuf,
    file_path: PathBuf,
    auth_file_path: PathBuf,
    plugins_dir: PathBuf,
    state: RwLock<PluginsFile>,
    loaded: RwLock<Vec<LoadedPlugin>>,
    token_map: RwLock<HashMap<String, String>>, // page_token -> plugin_id
    external_tools: RwLock<Vec<ExternalPluginTool>>,
    tool_host: AsyncMutex<Option<PersistentToolHost>>,
    options_last_write: StdMutex<HashMap<String, Instant>>,
}

impl PluginManager {
    pub fn new(config_path: &Path) -> Self {
        let config_dir = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let file_path = config_dir.join("plugins.json");
        let auth_file_path = config_dir.join("plugin-auth.json");
        let plugins_dir = config_dir.join("plugins");

        let mut pf = if file_path.exists() {
            std::fs::read_to_string(&file_path)
                .ok()
                .and_then(|s| serde_json::from_str::<PluginsFile>(&s).ok())
                .unwrap_or_default()
        } else {
            PluginsFile::default()
        };

        let mut changed = false;
        for &builtin_spec in ALL_BUILTINS {
            if !pf.plugins.iter().any(|p| p.spec == builtin_spec) {
                pf.plugins.push(PluginEntry {
                    spec: builtin_spec.to_string(),
                    off: false,
                    options: None,
                    autoupdate: None,
                });
                changed = true;
            }
        }
        if changed || !file_path.exists() {
            let _ = Self::write_file_sync(&file_path, &pf);
        }

        let mut mgr = Self {
            config_dir,
            file_path,
            auth_file_path,
            plugins_dir,
            state: RwLock::new(pf.clone()),
            loaded: RwLock::new(Vec::new()),
            token_map: RwLock::new(HashMap::new()),
            external_tools: RwLock::new(Vec::new()),
            tool_host: AsyncMutex::new(None),
            options_last_write: StdMutex::new(HashMap::new()),
        };

        // Resolve initial metadata directly without blocking Tokio runtime locks
        let empty_tokens = HashMap::new();
        let (loaded, tmap) = mgr.resolve_all_sync(&pf, &empty_tokens);
        mgr.loaded = RwLock::new(loaded);
        mgr.token_map = RwLock::new(tmap);
        mgr
    }

    fn write_file_sync(path: &Path, pf: &PluginsFile) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(pf)?;
        std::fs::write(path, body)?;
        Ok(())
    }

    pub async fn shutdown_tool_host(&self) {
        if let Some(mut host) = self.tool_host.lock().await.take() {
            host.kill().await;
        }
    }

    pub async fn reload(&self) {
        // Restart persistent tool host on reload (matching Magpie's lifecycle)
        self.shutdown_tool_host().await;
        // Preserve existing page tokens for already-enabled plugins so open iframes don't break
        let existing_tokens: HashMap<String, String> = self
            .loaded
            .read()
            .await
            .iter()
            .filter_map(|p| p.page_token.as_ref().map(|t| (p.spec.clone(), t.clone())))
            .collect();
        let pf = self.state.read().await.clone();
        let (loaded, tmap) = self.resolve_all_sync(&pf, &existing_tokens);
        *self.loaded.write().await = loaded.clone();
        *self.token_map.write().await = tmap;
        self.refresh_external_tools(&loaded).await;
    }

    pub async fn is_enabled(&self, plugin_id_or_spec: &str) -> bool {
        if !is_plugin_visible(plugin_id_or_spec) {
            return false;
        }
        let loaded = self.loaded.read().await;
        loaded
            .iter()
            .find(|p| p.id == plugin_id_or_spec || p.spec == plugin_id_or_spec)
            .map(|p| p.enabled)
            .unwrap_or(false)
    }

    /// Non-blocking enabled check for OS tray/UI thread; returns true if lock is contended.
    pub fn try_is_enabled(&self, plugin_id_or_spec: &str) -> bool {
        if !is_plugin_visible(plugin_id_or_spec) {
            return false;
        }
        if let Ok(loaded) = self.loaded.try_read() {
            loaded
                .iter()
                .find(|p| p.id == plugin_id_or_spec || p.spec == plugin_id_or_spec)
                .map(|p| p.enabled)
                .unwrap_or(false)
        } else {
            true
        }
    }

    pub async fn list_plugins(&self) -> Vec<LoadedPlugin> {
        self.loaded
            .read()
            .await
            .iter()
            .filter(|p| is_plugin_visible(&p.spec))
            .cloned()
            .collect()
    }

    pub async fn get_settings(&self) -> (bool, String) {
        let pf = self.state.read().await;
        (pf.mirrors_cn, pf.npm_registry.clone())
    }

    pub async fn update_settings(&self, mirrors_cn: Option<bool>, npm_registry: Option<String>) -> Result<()> {
        let mut pf = self.state.write().await;
        if let Some(m) = mirrors_cn {
            pf.mirrors_cn = m;
        }
        if let Some(reg) = npm_registry {
            pf.npm_registry = reg.trim().to_string();
        }
        Self::write_file_sync(&self.file_path, &pf)?;
        Ok(())
    }

    pub async fn set_enabled(&self, id_or_spec: &str, enabled: bool) -> Result<LoadedPlugin> {
        if !is_plugin_visible(id_or_spec) {
            return Err(anyhow!("该插件仅在 dev 模式下可用: {}", id_or_spec));
        }
        {
            let mut pf = self.state.write().await;
            let loaded = self.loaded.read().await;
            let target_spec = loaded
                .iter()
                .find(|p| p.id == id_or_spec || p.spec == id_or_spec)
                .map(|p| p.spec.clone())
                .ok_or_else(|| anyhow!("插件未找到: {}", id_or_spec))?;
            drop(loaded);

            let entry = pf
                .plugins
                .iter_mut()
                .find(|p| p.spec == target_spec)
                .ok_or_else(|| anyhow!("plugins.json 中未找到条目: {}", target_spec))?;
            entry.off = !enabled;
            Self::write_file_sync(&self.file_path, &pf)?;
        }
        self.reload().await;
        let loaded = self.loaded.read().await;
        loaded
            .iter()
            .find(|p| p.id == id_or_spec || p.spec == id_or_spec)
            .cloned()
            .ok_or_else(|| anyhow!("重载后未找到插件"))
    }

    pub async fn get_plugin_options(&self, id_or_spec: &str) -> Result<Value> {
        let loaded = self.loaded.read().await;
        let plugin = loaded
            .iter()
            .find(|p| p.id == id_or_spec || p.spec == id_or_spec)
            .ok_or_else(|| anyhow!("插件未找到: {}", id_or_spec))?;
        Ok(plugin.options.clone())
    }

    pub async fn set_plugin_options(&self, id_or_spec: &str, opts: Value) -> Result<Value> {
        if !opts.is_object() {
            return Err(anyhow!("options 必须是 JSON 对象"));
        }
        let (target_spec, has_server_entry) = {
            let loaded = self.loaded.read().await;
            let p = loaded
                .iter()
                .find(|p| p.id == id_or_spec || p.spec == id_or_spec)
                .ok_or_else(|| anyhow!("插件未找到: {}", id_or_spec))?;
            (p.spec.clone(), p.server_entry.is_some())
        };
        {
            let mut pf = self.state.write().await;
            let entry = pf
                .plugins
                .iter_mut()
                .find(|p| p.spec == target_spec)
                .ok_or_else(|| anyhow!("plugins.json 中未找到条目"))?;
            entry.options = Some(opts.clone());
            Self::write_file_sync(&self.file_path, &pf)?;
        }
        // Update options in-place so open page iframes keep their live token & session without flickering
        {
            let mut loaded = self.loaded.write().await;
            if let Some(p) = loaded.iter_mut().find(|p| p.spec == target_spec) {
                p.options = opts.clone();
            }
        }
        if has_server_entry {
            self.reload().await;
        }
        Ok(opts)
    }

    pub async fn set_plugin_options_rate_limited(&self, id_or_spec: &str, opts: Value) -> Result<Value> {
        {
            let mut map = self.options_last_write.lock().unwrap();
            let now = Instant::now();
            if let Some(prev) = map.get(id_or_spec) {
                if now.duration_since(*prev).as_millis() < 900 {
                    return Err(anyhow!(
                        "RATE_LIMITED: magpie.options.set 每秒最多调用一次，请稍后重试"
                    ));
                }
            }
            map.insert(id_or_spec.to_string(), now);
        }
        self.set_plugin_options(id_or_spec, opts).await
    }

    pub async fn add_plugin(&self, raw_spec: &str, options: Option<Value>) -> Result<LoadedPlugin> {
        let spec = raw_spec.trim();
        if spec.is_empty() {
            return Err(anyhow!("插件标识（本地路径 / npm 包名 / Git 仓库）不能为空"));
        }
        if spec.starts_with("builtin:") {
            return Err(anyhow!("内置插件无需重复安装"));
        }

        let is_local = is_local_spec(spec);
        if is_local {
            let p = self.resolve_local_path(spec);
            if !p.exists() {
                return Err(anyhow!("本地插件路径不存在: {}", p.display()));
            }
        } else {
            // Install npm or git package into <config_dir>/plugins/ using bun or npm (--ignore-scripts)
            let (mirrors_cn, custom_reg) = self.get_settings().await;
            self.install_remote_package(spec, mirrors_cn, &custom_reg)
                .await?;
        }

        {
            let mut pf = self.state.write().await;
            if let Some(existing) = pf.plugins.iter_mut().find(|p| p.spec == spec) {
                existing.off = false;
                if let Some(o) = options {
                    existing.options = Some(o);
                }
            } else {
                pf.plugins.push(PluginEntry {
                    spec: spec.to_string(),
                    off: false,
                    options,
                    autoupdate: None,
                });
            }
            Self::write_file_sync(&self.file_path, &pf)?;
        }

        self.reload().await;
        let loaded = self.loaded.read().await;
        loaded
            .iter()
            .find(|p| p.spec == spec)
            .cloned()
            .ok_or_else(|| anyhow!("插件添加后加载失败: {}", spec))
    }

    pub async fn remove_plugin(&self, id_or_spec: &str) -> Result<()> {
        let target = {
            let loaded = self.loaded.read().await;
            loaded
                .iter()
                .find(|p| p.id == id_or_spec || p.spec == id_or_spec)
                .cloned()
                .ok_or_else(|| anyhow!("插件未找到: {}", id_or_spec))?
        };
        if target.builtin {
            return Err(anyhow!("内置插件不支持卸载，请直接关闭开关停用"));
        }
        {
            let mut pf = self.state.write().await;
            pf.plugins.retain(|p| p.spec != target.spec);
            Self::write_file_sync(&self.file_path, &pf)?;
        }
        // Prune removed remote package from plugins/package.json so stale deps never poison future installs
        if !is_local_spec(&target.spec) {
            let pkg_json_path = self.plugins_dir.join("package.json");
            if let Ok(raw) = std::fs::read_to_string(&pkg_json_path) {
                if let Ok(mut v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(deps) = v.get_mut("dependencies").and_then(Value::as_object_mut) {
                        let pkg_name = strip_npm_version(&target.spec);
                        deps.remove(&pkg_name);
                        deps.retain(|_, dv| dv.as_str() != Some(target.spec.as_str()));
                        if let Ok(updated) = serde_json::to_string_pretty(&v) {
                            let _ = std::fs::write(&pkg_json_path, updated);
                        }
                    }
                }
            }
        }
        self.reload().await;
        Ok(())
    }

    pub async fn get_by_page_token(&self, token: &str) -> Option<LoadedPlugin> {
        let pid = self.token_map.read().await.get(token).cloned()?;
        let loaded = self.loaded.read().await;
        loaded.iter().find(|p| p.id == pid && p.enabled).cloned()
    }

    pub async fn get_by_id(&self, id: &str) -> Option<LoadedPlugin> {
        self.loaded
            .read()
            .await
            .iter()
            .find(|p| (p.id == id || p.spec == id) && is_plugin_visible(&p.spec))
            .cloned()
    }

    pub async fn list_external_tools(&self) -> Vec<ExternalPluginTool> {
        self.external_tools.read().await.clone()
    }

    pub async fn call_external_tool(&self, full_name: &str, args: &Value) -> Result<Value> {
        let tool = {
            let list = self.external_tools.read().await;
            list.iter()
                .find(|t| t.full_name == full_name)
                .cloned()
                .ok_or_else(|| anyhow!("未找到外部插件工具: {}", full_name))?
        };
        let plugin = self
            .get_by_id(&tool.plugin_id)
            .await
            .filter(|p| p.enabled)
            .ok_or_else(|| anyhow!("插件 {} 未启用", tool.plugin_id))?;
        let entry = plugin
            .server_entry
            .ok_or_else(|| anyhow!("插件 {} 缺少服务端入口文件", plugin.id))?;
        let res = self
            .rpc_tool_host(
                "call_tool",
                json!({
                    "entry": entry.to_string_lossy(),
                    "tool": tool.tool_name,
                    "args": args,
                    "options": plugin.options,
                    "auth_file": self.auth_file_path.to_string_lossy(),
                    "auth_key_id": short_plugin_name(&plugin.id),
                }),
            )
            .await?;
        Ok(json!({ "result": res }))
    }

    async fn rpc_tool_host(&self, method: &str, params: Value) -> Result<Value> {
        let runtime = detect_js_runtime()
            .ok_or_else(|| anyhow!("未检测到 Bun 或 Node.js 运行时，无法执行外部工具插件"))?;
        let host_script = self.ensure_host_script()?;
        let mut guard = self.tool_host.lock().await;
        if guard.is_none() {
            *guard = Some(PersistentToolHost::spawn(&runtime, &host_script).await?);
        }
        let first = guard.as_mut().unwrap().call(method, params.clone()).await;
        match first {
            Ok(v) => Ok(v),
            Err(_) => {
                // Auto-respawn once on broken pipe / crash
                if let Some(mut old) = guard.take() {
                    old.kill().await;
                }
                *guard = Some(PersistentToolHost::spawn(&runtime, &host_script).await?);
                guard.as_mut().unwrap().call(method, params).await
            }
        }
    }

    /// Read masked API-key auth status from Magpie-compatible `plugin-auth.json`.
    pub async fn get_plugin_auth_status(&self, plugin_id: &str) -> Result<Value> {
        let plugin = self
            .get_by_id(plugin_id)
            .await
            .ok_or_else(|| anyhow!("插件未找到: {}", plugin_id))?;
        let key_id = short_plugin_name(&plugin.id);
        let map = self.read_auth_map();
        let entry = map.get(&key_id).or_else(|| map.get(&plugin.id));
        let (configured, masked_key, auth_type) = match entry {
            Some(v) => {
                let k = v.get("key").and_then(Value::as_str).unwrap_or("");
                let t = v.get("type").and_then(Value::as_str).unwrap_or("api");
                (
                    !k.is_empty(),
                    mask_secret_key(k),
                    t.to_string(),
                )
            }
            None => (false, String::new(), "api".to_string()),
        };
        Ok(json!({
            "plugin_id": plugin.id,
            "auth_key_id": key_id,
            "configured": configured,
            "masked_key": masked_key,
            "type": auth_type,
        }))
    }

    /// Save API key into Magpie/OpenCode-compatible `plugin-auth.json` and reload tool host.
    pub async fn set_plugin_auth_key(&self, plugin_id: &str, api_key: &str) -> Result<Value> {
        let plugin = self
            .get_by_id(plugin_id)
            .await
            .ok_or_else(|| anyhow!("插件未找到: {}", plugin_id))?;
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(anyhow!("API Key 不能为空"));
        }
        let key_id = short_plugin_name(&plugin.id);
        let mut map = self.read_auth_map();
        map.insert(
            key_id.clone(),
            json!({ "type": "api", "key": trimmed }),
        );
        self.write_auth_map(&map)?;
        self.reload().await;
        self.get_plugin_auth_status(&plugin.id).await
    }

    /// Remove API key from `plugin-auth.json` and reload tool host.
    pub async fn delete_plugin_auth_key(&self, plugin_id: &str) -> Result<Value> {
        let plugin = self
            .get_by_id(plugin_id)
            .await
            .ok_or_else(|| anyhow!("插件未找到: {}", plugin_id))?;
        let key_id = short_plugin_name(&plugin.id);
        let mut map = self.read_auth_map();
        map.remove(&key_id);
        map.remove(&plugin.id);
        self.write_auth_map(&map)?;
        self.reload().await;
        self.get_plugin_auth_status(&plugin.id).await
    }

    fn read_auth_map(&self) -> serde_json::Map<String, Value> {
        std::fs::read_to_string(&self.auth_file_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    fn write_auth_map(&self, map: &serde_json::Map<String, Value>) -> Result<()> {
        if let Some(parent) = self.auth_file_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(&Value::Object(map.clone()))?;
        std::fs::write(&self.auth_file_path, body)?;
        Ok(())
    }

    pub async fn call_plugin_tool_by_id(
        &self,
        plugin_id: &str,
        tool_name: &str,
        args: &Value,
    ) -> Result<Value> {
        let plugin = self
            .get_by_id(plugin_id)
            .await
            .filter(|p| p.enabled)
            .ok_or_else(|| anyhow!("插件 {} 未启用或不存在", plugin_id))?;
        let entry = plugin
            .server_entry
            .ok_or_else(|| anyhow!("插件 {} 缺少服务端入口文件", plugin.id))?;
        let short = short_plugin_name(&plugin.id);
        let raw_tool = tool_name
            .strip_prefix(&format!("{}_", short))
            .unwrap_or(tool_name);
        self.rpc_tool_host(
            "call_tool",
            json!({
                "entry": entry.to_string_lossy(),
                "tool": raw_tool,
                "args": args,
                "options": plugin.options,
                "auth_file": self.auth_file_path.to_string_lossy(),
                "auth_key_id": short,
            }),
        )
        .await
    }

    pub async fn list_plugin_tools_for_id(&self, plugin_id: &str) -> Vec<ExternalPluginTool> {
        self.external_tools
            .read()
            .await
            .iter()
            .filter(|t| t.plugin_id == plugin_id)
            .cloned()
            .collect()
    }

    /// Fetch rich details + README for any installed or Discover-market plugin.
    pub async fn fetch_plugin_detail(&self, spec: &str) -> Value {
        let spec = spec.trim();
        let installed = self
            .loaded
            .read()
            .await
            .iter()
            .find(|p| p.spec == spec || p.id == spec)
            .cloned();

        let mut readme = String::new();
        let mut homepage: Option<String> = None;
        let mut repo_url: Option<String> = None;
        let mut version = installed
            .as_ref()
            .map(|p| p.version.clone())
            .unwrap_or_default();
        let mut description = installed
            .as_ref()
            .map(|p| p.description.clone())
            .unwrap_or_default();
        let mut permissions = installed
            .as_ref()
            .map(|p| p.permissions.clone())
            .unwrap_or_default();
        let mut default_options = installed
            .as_ref()
            .map(|p| p.default_options.clone())
            .unwrap_or_else(|| json!({}));
        let mut tool_defs: Vec<ExternalPluginTool> = if let Some(ref p) = installed {
            self.list_plugin_tools_for_id(&p.id).await
        } else {
            vec![]
        };

        // 1. Read local README.md & package.json if installed on disk
        if let Some(ref p) = installed {
            if let Some(ref root) = p.root_dir {
                for cand in ["README.md", "readme.md", "README.zh-CN.md"] {
                    if let Ok(txt) = tokio::fs::read_to_string(root.join(cand)).await {
                        readme = txt;
                        break;
                    }
                }
                if let Ok(raw_pkg) = tokio::fs::read_to_string(root.join("package.json")).await {
                    if let Ok(pkg) = serde_json::from_str::<Value>(&raw_pkg) {
                        homepage = pkg
                            .get("homepage")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        repo_url = extract_repo_url(&pkg);
                    }
                }
            }
        }

        // 2. If README or metadata is missing and it's a remote package, fetch from npm or GitHub
        if readme.is_empty() && !spec.starts_with("builtin:") && !is_local_spec(spec) {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(8))
                .build()
                .ok();
            if let Some(client) = client {
                let pkg_name = strip_npm_version(spec);
                let encoded = pkg_name.replace('/', "%2f");
                // Try npm registry metadata first
                if let Ok(resp) = client
                    .get(format!("https://registry.npmjs.org/{}", encoded))
                    .header("User-Agent", "mcp-server-box/0.14")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(v) = resp.json::<Value>().await {
                            if let Some(r) = v.get("readme").and_then(Value::as_str) {
                                if !r.trim().is_empty() {
                                    readme = r.to_string();
                                }
                            }
                            if let Some(latest_ver) = v
                                .get("dist-tags")
                                .and_then(|d| d.get("latest"))
                                .and_then(Value::as_str)
                            {
                                if version.is_empty() {
                                    version = latest_ver.to_string();
                                }
                                if let Some(ver_obj) =
                                    v.get("versions").and_then(|vs| vs.get(latest_ver))
                                {
                                    if description.is_empty() {
                                        description = ver_obj
                                            .get("description")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                    }
                                    if homepage.is_none() {
                                        homepage = ver_obj
                                            .get("homepage")
                                            .and_then(Value::as_str)
                                            .map(str::to_string);
                                    }
                                    if repo_url.is_none() {
                                        repo_url = extract_repo_url(ver_obj);
                                    }
                                    if let Some(mp) = ver_obj.get("magpie") {
                                        if permissions.is_empty() {
                                            if let Some(arr) =
                                                mp.get("permissions").and_then(Value::as_array)
                                            {
                                                permissions = arr
                                                    .iter()
                                                    .filter_map(Value::as_str)
                                                    .map(str::to_string)
                                                    .collect();
                                            }
                                        }
                                        if default_options == json!({}) {
                                            if let Some(opts) = mp.get("options") {
                                                default_options = opts.clone();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Fallback to magpie-community/plugins GitHub monorepo for @magpie-community/*
                if readme.is_empty() && pkg_name.starts_with("@magpie-community/") {
                    let (mirrors_cn, _) = self.get_settings().await;
                    'outer: for dir_name in community_pkg_dir_candidates(&pkg_name) {
                        let bases = if mirrors_cn {
                            vec![
                                format!("https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/packages/{}", dir_name),
                                format!("https://raw.githubusercontent.com/magpie-community/plugins/main/packages/{}", dir_name),
                            ]
                        } else {
                            vec![
                                format!("https://raw.githubusercontent.com/magpie-community/plugins/main/packages/{}", dir_name),
                                format!("https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/packages/{}", dir_name),
                            ]
                        };
                        for base in bases {
                            if let Ok(r_pkg) = client
                                .get(format!("{}/package.json", base))
                                .header("User-Agent", "mcp-server-box/0.14")
                                .send()
                                .await
                            {
                                if r_pkg.status().is_success() {
                                    if let Ok(pkg) = r_pkg.json::<Value>().await {
                                        if version.is_empty() {
                                            version = pkg
                                                .get("version")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string();
                                        }
                                        if description.is_empty() {
                                            description = pkg
                                                .get("description")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string();
                                        }
                                        if homepage.is_none() {
                                            homepage = pkg
                                                .get("homepage")
                                                .and_then(Value::as_str)
                                                .map(str::to_string);
                                        }
                                        if repo_url.is_none() {
                                            repo_url = Some(format!(
                                                "https://github.com/magpie-community/plugins/tree/main/packages/{}",
                                                dir_name
                                            ));
                                        }
                                        if let Some(mp) = pkg.get("magpie") {
                                            if permissions.is_empty() {
                                                if let Some(arr) =
                                                    mp.get("permissions").and_then(Value::as_array)
                                                {
                                                    permissions = arr
                                                        .iter()
                                                        .filter_map(Value::as_str)
                                                        .map(str::to_string)
                                                        .collect();
                                                }
                                            }
                                            if default_options == json!({}) {
                                                if let Some(opts) = mp.get("options") {
                                                    default_options = opts.clone();
                                                }
                                            }
                                        }
                                    }
                                    if let Ok(r_md) = client
                                        .get(format!("{}/README.md", base))
                                        .header("User-Agent", "mcp-server-box/0.14")
                                        .send()
                                        .await
                                    {
                                        if r_md.status().is_success() {
                                            if let Ok(txt) = r_md.text().await {
                                                readme = txt;
                                            }
                                        }
                                    }
                                    break 'outer;
                                }
                            }
                        }
                    }
                }
            }
        }

        // Clip extremely long READMEs for UI responsiveness
        if readme.len() > 24000 {
            let mut end = 24000;
            while !readme.is_char_boundary(end) && end > 0 {
                end -= 1;
            }
            readme.truncate(end);
            readme.push_str("\n\n...(文档过长已截断)");
        }

        // For built-in Magpie gateway, also list its built-in MCP tools
        if let Some(ref p) = installed {
            if p.builtin && tool_defs.is_empty() && !p.tools.is_empty() {
                tool_defs = p
                    .tools
                    .iter()
                    .map(|t| ExternalPluginTool {
                        plugin_id: p.id.clone(),
                        tool_name: t.clone(),
                        full_name: t.clone(),
                        description: "内置插件暴露的 MCP 工具".to_string(),
                        input_schema: json!({"type": "object", "properties": {}}),
                    })
                    .collect();
            }
        }

        json!({
            "spec": spec,
            "installed": installed.is_some(),
            "plugin": installed,
            "version": version,
            "description": description,
            "homepage": homepage,
            "repo_url": repo_url,
            "permissions": permissions,
            "default_options": default_options,
            "tools": tool_defs,
            "readme": readme,
        })
    }

    /// Fetch Magpie community registry.json (with jsDelivr China mirror support and offline fallback).
    pub async fn discover_catalog(&self) -> (Vec<DiscoverPluginItem>, String) {
        let (mirrors_cn, _) = self.get_settings().await;
        let urls: Vec<(&str, &str)> = if mirrors_cn {
            vec![
                (
                    "jsDelivr 中国镜像",
                    "https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/registry.json",
                ),
                (
                    "GitHub 官方",
                    "https://raw.githubusercontent.com/magpie-community/plugins/main/registry.json",
                ),
            ]
        } else {
            vec![
                (
                    "GitHub 官方",
                    "https://raw.githubusercontent.com/magpie-community/plugins/main/registry.json",
                ),
                (
                    "jsDelivr 镜像",
                    "https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/registry.json",
                ),
            ]
        };

        let installed_specs: Vec<String> = self
            .loaded
            .read()
            .await
            .iter()
            .map(|p| p.spec.clone())
            .collect();

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .ok();

        if let Some(client) = client {
            for (label, url) in urls {
                if let Ok(resp) = client
                    .get(url)
                    .header("User-Agent", "mcp-server-box/0.14 (magpie-plugin-compatible)")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(raw) = resp.json::<Value>().await {
                            let items = parse_magpie_registry(&raw, &installed_specs);
                            if !items.is_empty() {
                                return (items, label.to_string());
                            }
                        }
                    }
                }
            }
        }

        (fallback_discover_catalog(&installed_specs), "内置离线目录".to_string())
    }

    fn resolve_local_path(&self, spec: &str) -> PathBuf {
        let p = PathBuf::from(spec);
        if p.is_absolute() {
            p
        } else {
            self.config_dir.join(p)
        }
    }

    async fn install_remote_package(
        &self,
        spec: &str,
        mirrors_cn: bool,
        custom_reg: &str,
    ) -> Result<()> {
        let spec_trimmed = spec.trim();
        if spec_trimmed.is_empty()
            || spec_trimmed.starts_with('-')
            || spec_trimmed
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ';' | '&' | '|' | '`' | '$' | '>' | '<'))
        {
            return Err(anyhow!("INVALID_PLUGIN_SPEC: 插件包名 '{}' 包含非法字符或以 '-' 开头", spec));
        }
        if !custom_reg.trim().is_empty() {
            let parsed = url::Url::parse(custom_reg.trim())
                .map_err(|_| anyhow!("INVALID_REGISTRY_URL: 自定义镜像地址格式无效"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(anyhow!("INVALID_REGISTRY_URL: 自定义镜像仅支持 http:// 或 https://"));
            }
        }
        tokio::fs::create_dir_all(&self.plugins_dir).await?;
        let pkg_json = self.plugins_dir.join("package.json");
        if !pkg_json.exists() {
            tokio::fs::write(
                &pkg_json,
                r#"{"name":"mcp-server-box-plugins","private":true,"dependencies":{}}"#,
            )
            .await?;
        }

        let mut last_err = String::new();
        let mut registries_to_try: Vec<Option<String>> = Vec::new();
        if !custom_reg.trim().is_empty() {
            registries_to_try.push(Some(custom_reg.trim().to_string()));
        } else if mirrors_cn {
            registries_to_try.push(Some("https://registry.npmmirror.com".to_string()));
            registries_to_try.push(Some("https://registry.npmjs.org".to_string()));
        } else {
            registries_to_try.push(None);
        }

        if let Some(bun) = detect_bun_bin() {
            for reg in &registries_to_try {
                let mut cmd = tokio::process::Command::new(&bun);
                cmd.current_dir(&self.plugins_dir)
                    .arg("add")
                    .arg("--ignore-scripts");
                if let Some(r) = reg {
                    cmd.arg("--registry").arg(r);
                }
                cmd.arg("--").arg(spec_trimmed);
                let out = cmd.output().await.context("执行 bun add 失败")?;
                if out.status.success() {
                    return Ok(());
                }
                last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            }
        } else {
            let npm_bin = if cfg!(windows) { "npm.cmd" } else { "npm" };
            for reg in &registries_to_try {
                let mut cmd = tokio::process::Command::new(npm_bin);
                cmd.current_dir(&self.plugins_dir)
                    .args(["install", "--ignore-scripts", "--no-audit", "--no-fund"]);
                if let Some(r) = reg {
                    cmd.arg(format!("--registry={}", r));
                }
                cmd.arg("--").arg(spec_trimmed);
                let out = cmd
                    .output()
                    .await
                    .context("未找到 bun 且执行 npm install 失败，请先安装 Bun 或 Node.js")?;
                if out.status.success() {
                    return Ok(());
                }
                last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            }
        }

        // Fallback: if @magpie-community/* returned 404 on npm (not published to npm yet),
        // fetch the package directly from github.com/magpie-community/plugins/packages/<dir>
        let pkg_name = strip_npm_version(spec);
        if pkg_name.starts_with("@magpie-community/")
            && (last_err.contains("404") || last_err.to_lowercase().contains("not found"))
        {
            if let Ok(()) = self
                .install_community_pkg_from_github(&pkg_name, mirrors_cn)
                .await
            {
                return Ok(());
            }
            return Err(anyhow!(
                "包 {} 在 npm 仓库尚未发布（404），且从 magpie-community/plugins GitHub 仓库拉取失败。原始错误：{}",
                spec,
                last_err
            ));
        }

        Err(anyhow!("安装插件 {} 失败: {}", spec, last_err))
    }

    async fn install_community_pkg_from_github(
        &self,
        pkg_name: &str,
        mirrors_cn: bool,
    ) -> Result<()> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;

        // 1. Probe via raw.githubusercontent / jsDelivr (zero GitHub API rate limit)
        let mut matched_dir: Option<String> = None;
        for dir_name in community_pkg_dir_candidates(pkg_name) {
            let probe_urls = if mirrors_cn {
                vec![
                    format!(
                        "https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/packages/{}/package.json",
                        dir_name
                    ),
                    format!(
                        "https://raw.githubusercontent.com/magpie-community/plugins/main/packages/{}/package.json",
                        dir_name
                    ),
                ]
            } else {
                vec![
                    format!(
                        "https://raw.githubusercontent.com/magpie-community/plugins/main/packages/{}/package.json",
                        dir_name
                    ),
                    format!(
                        "https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/packages/{}/package.json",
                        dir_name
                    ),
                ]
            };
            for probe_url in probe_urls {
                if let Ok(resp) = client
                    .get(&probe_url)
                    .header("User-Agent", "mcp-server-box/0.14")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        matched_dir = Some(dir_name.clone());
                        break;
                    }
                }
            }
            if matched_dir.is_some() {
                break;
            }
        }

        let dir_name = matched_dir
            .ok_or_else(|| anyhow!("GitHub magpie-community/plugins 中未找到 {}", pkg_name))?;
        let dest_root = self.plugins_dir.join("node_modules").join(pkg_name);
        tokio::fs::create_dir_all(&dest_root).await?;

        // 2. Try sparse git clone first (no 60/hr GitHub API rate limit, preserves full directory tree)
        let tmp_clone = self
            .plugins_dir
            .join(format!("_tmp_clone_{}", uuid::Uuid::new_v4().simple()));
        let sparse_path = format!("packages/{}", dir_name);
        let git_bin = if cfg!(windows) { "git.exe" } else { "git" };
        let clone_ok = async {
            let out1 = tokio::process::Command::new(git_bin)
                .args([
                    "clone",
                    "--depth",
                    "1",
                    "--filter=blob:none",
                    "--sparse",
                    "https://github.com/magpie-community/plugins.git",
                ])
                .arg(&tmp_clone)
                .output()
                .await
                .ok()?;
            if !out1.status.success() {
                return None;
            }
            let out2 = tokio::process::Command::new(git_bin)
                .current_dir(&tmp_clone)
                .args(["sparse-checkout", "set", &sparse_path])
                .output()
                .await
                .ok()?;
            if !out2.status.success() {
                return None;
            }
            let src_pkg = tmp_clone.join("packages").join(&dir_name);
            if !src_pkg.join("package.json").exists() {
                return None;
            }
            copy_dir_recursive(&src_pkg, &dest_root).ok()?;
            Some(())
        }
        .await
        .is_some();
        let _ = tokio::fs::remove_dir_all(&tmp_clone).await;
        if clone_ok {
            return Ok(());
        }

        // 3. Fallback: GitHub Contents API recursive download
        let mut queue: Vec<(String, PathBuf, usize)> = vec![(
            sparse_path,
            dest_root.clone(),
            0,
        )];
        let mut file_count = 0usize;
        while let Some((repo_path, local_dir, depth)) = queue.pop() {
            if depth > 4 {
                continue;
            }
            let api_url = format!(
                "https://api.github.com/repos/magpie-community/plugins/contents/{}",
                repo_path
            );
            let resp = client
                .get(&api_url)
                .header("User-Agent", "mcp-server-box/0.14")
                .send()
                .await?;
            if !resp.status().is_success() {
                return Err(anyhow!("GitHub API {} 返回 {}", api_url, resp.status()));
            }
            let entries: Vec<Value> = resp.json().await?;
            tokio::fs::create_dir_all(&local_dir).await?;
            for entry in entries {
                let etype = entry.get("type").and_then(Value::as_str).unwrap_or("");
                let ename = entry.get("name").and_then(Value::as_str).unwrap_or("");
                let epath = entry.get("path").and_then(Value::as_str).unwrap_or("");
                if ename.is_empty() || ename == "node_modules" || ename.starts_with('.') {
                    continue;
                }
                if etype == "dir" {
                    queue.push((epath.to_string(), local_dir.join(ename), depth + 1));
                } else if etype == "file" {
                    let dl_url = if mirrors_cn {
                        format!(
                            "https://cdn.jsdelivr.net/gh/magpie-community/plugins@main/{}",
                            epath
                        )
                    } else {
                        entry
                            .get("download_url")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                format!(
                                    "https://raw.githubusercontent.com/magpie-community/plugins/main/{}",
                                    epath
                                )
                            })
                    };
                    let bytes = client
                        .get(&dl_url)
                        .header("User-Agent", "mcp-server-box/0.14")
                        .send()
                        .await?
                        .bytes()
                        .await?;
                    tokio::fs::write(local_dir.join(ename), &bytes).await?;
                    file_count += 1;
                }
            }
        }

        if file_count == 0 || !dest_root.join("package.json").exists() {
            let _ = tokio::fs::remove_dir_all(&dest_root).await;
            return Err(anyhow!("下载的文件不完整，缺少 package.json"));
        }
        Ok(())
    }

    fn resolve_all_sync(
        &self,
        pf: &PluginsFile,
        existing_tokens: &HashMap<String, String>,
    ) -> (Vec<LoadedPlugin>, HashMap<String, String>) {
        let mut out = Vec::new();
        let mut tmap = HashMap::new();
        for entry in &pf.plugins {
            let plugin = if entry.spec.starts_with("builtin:") {
                build_builtin_plugin(entry)
            } else {
                self.load_external_plugin(entry, existing_tokens.get(&entry.spec).map(String::as_str))
            };
            if let Some(ref tok) = plugin.page_token {
                tmap.insert(tok.clone(), plugin.id.clone());
            }
            out.push(plugin);
        }
        (out, tmap)
    }

    fn load_external_plugin(
        &self,
        entry: &PluginEntry,
        existing_token: Option<&str>,
    ) -> LoadedPlugin {
        let enabled = !entry.off;
        let is_local = is_local_spec(&entry.spec);
        let source_type = if is_local {
            "local".to_string()
        } else if entry.spec.starts_with("github:") || entry.spec.starts_with("git+") {
            "git".to_string()
        } else {
            "npm".to_string()
        };

        let root_dir = if is_local {
            let p = self.resolve_local_path(&entry.spec);
            if p.is_file() {
                p.parent().map(Path::to_path_buf)
            } else {
                Some(p)
            }
        } else {
            let pkg_name = strip_npm_version(&entry.spec);
            let direct = self.plugins_dir.join("node_modules").join(&pkg_name);
            if direct.exists() {
                Some(direct)
            } else {
                // Resolve github:/git+ specs via plugins/package.json dependencies map
                self.resolve_installed_git_pkg_dir(&entry.spec)
                    .or(Some(direct))
            }
        };

        let fallback_id = sanitize_plugin_id(&entry.spec);
        let Some(root) = root_dir.filter(|p| p.exists() && p.join("package.json").is_file()) else {
            return LoadedPlugin {
                id: fallback_id.clone(),
                spec: entry.spec.clone(),
                name: fallback_id,
                version: "0.0.0".to_string(),
                description: String::new(),
                summary_zh: String::new(),
                kind: "page".to_string(),
                builtin: false,
                enabled,
                icon: None,
                page: None,
                panels: vec![],
                panel_urls: vec![],
                permissions: vec![],
                actions: vec![],
                options: entry.options.clone().unwrap_or_else(|| json!({})),
                default_options: json!({}),
                page_token: None,
                page_url: None,
                tools: vec![],
                source_type,
                load_error: Some("插件目录不存在或尚未安装完成".to_string()),
                root_dir: None,
                server_entry: None,
            };
        };

        let pkg_path = root.join("package.json");
        let pkg_val: Value = std::fs::read_to_string(&pkg_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}));

        let pkg_name = pkg_val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&fallback_id)
            .to_string();
        let version = pkg_val
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.1.0")
            .to_string();
        let description = pkg_val
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let manifest: MagpieManifest = pkg_val
            .get("magpie")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();

        let id = sanitize_plugin_id(&pkg_name);
        let display_name = manifest
            .name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                manifest
                    .page
                    .as_ref()
                    .and_then(|p| p.titles.get("zh").cloned().or_else(|| Some(p.title.clone())))
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| pkg_name.clone());

        let summary_zh = extract_summary_zh(manifest.summary.as_ref())
            .unwrap_or_else(|| description.clone());

        let server_entry = resolve_server_entry(&root, &pkg_val);

        let kind = if manifest.page.is_some() || !manifest.panels.is_empty() {
            "page".to_string()
        } else if manifest.privacy_models.is_some() {
            "privacy".to_string()
        } else if manifest.middleware.is_some() || manifest.gateway.is_some() {
            "middleware".to_string()
        } else if manifest.agent.is_some() {
            "agent".to_string()
        } else if pkg_name.contains("-auth") || pkg_name.starts_with("opencode-") {
            "provider".to_string()
        } else if pkg_name.contains("tools") || server_entry.is_some() {
            "tools".to_string()
        } else {
            "provider".to_string()
        };

        let default_options = manifest.options.clone().unwrap_or_else(|| json!({}));
        let options = entry
            .options
            .clone()
            .unwrap_or_else(|| default_options.clone());

        let panels: Vec<MagpiePanelManifest> = manifest.panels.into_iter().take(8).collect();
        let has_ui = manifest.page.is_some() || !panels.is_empty();
        let (page_token, page_url, panel_urls) = if has_ui && enabled {
            let tok = existing_token
                .map(str::to_string)
                .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
            let url = manifest.page.as_ref().map(|p| {
                let file_name = Path::new(&p.file)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or("index.html");
                format!("/_magpie/plugin/{}/{}", tok, file_name)
            });
            let p_urls: Vec<PluginPanelRuntime> = panels
                .iter()
                .enumerate()
                .map(|(idx, pm)| {
                    let file_name = Path::new(&pm.file)
                        .file_name()
                        .and_then(|f| f.to_str())
                        .unwrap_or("index.html");
                    PluginPanelRuntime {
                        index: idx,
                        slot: pm.slot.clone(),
                        title: pm.title.clone(),
                        titles: pm.titles.clone(),
                        url: format!("/_magpie/plugin/{}/_panel/{}/{}", tok, idx, file_name),
                    }
                })
                .collect();
            (Some(tok), url, p_urls)
        } else {
            (None, None, vec![])
        };

        LoadedPlugin {
            id,
            spec: entry.spec.clone(),
            name: display_name,
            version,
            description,
            summary_zh,
            kind,
            builtin: false,
            enabled,
            icon: manifest.icon.clone(),
            page: manifest.page,
            panels,
            panel_urls,
            permissions: manifest.permissions,
            actions: manifest.actions.into_iter().take(8).collect(),
            options,
            default_options,
            page_token,
            page_url,
            tools: vec![],
            source_type,
            load_error: None,
            root_dir: Some(root),
            server_entry,
        }
    }

    async fn refresh_external_tools(&self, loaded: &[LoadedPlugin]) {
        let mut discovered = Vec::new();
        if detect_js_runtime().is_none() || self.ensure_host_script().is_err() {
            *self.external_tools.write().await = discovered;
            return;
        }

        let mut tool_errors: HashMap<String, String> = HashMap::new();
        for p in loaded.iter().filter(|p| !p.builtin && p.enabled) {
            let Some(ref entry) = p.server_entry else {
                continue;
            };
            let payload = json!({
                "entry": entry.to_string_lossy(),
                "options": p.options,
                "auth_file": self.auth_file_path.to_string_lossy(),
                "auth_key_id": short_plugin_name(&p.id),
            });
            match self.rpc_tool_host("list_tools", payload).await {
                Ok(res) => {
                    if let Some(arr) = res.get("tools").and_then(Value::as_array) {
                        let short = short_plugin_name(&p.id);
                        for item in arr {
                            let Some(tname) = item.get("name").and_then(Value::as_str) else {
                                continue;
                            };
                            let desc = item
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let schema = item
                                .get("inputSchema")
                                .cloned()
                                .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                            discovered.push(ExternalPluginTool {
                                plugin_id: p.id.clone(),
                                tool_name: tname.to_string(),
                                full_name: format!("{}_{}", short, tname),
                                description: desc,
                                input_schema: schema,
                            });
                        }
                    }
                }
                Err(e) => {
                    tool_errors.insert(p.id.clone(), format!("工具宿主加载失败：{}", e));
                }
            }
        }

        // Sync tool names & any load errors back onto loaded plugin descriptors
        let mut loaded_w = self.loaded.write().await;
        for p in loaded_w.iter_mut() {
            if !p.builtin {
                p.tools = discovered
                    .iter()
                    .filter(|t| t.plugin_id == p.id)
                    .map(|t| t.full_name.clone())
                    .collect();
                if let Some(err) = tool_errors.get(&p.id) {
                    if p.load_error.is_none() {
                        p.load_error = Some(err.clone());
                    }
                }
            }
        }
        *self.external_tools.write().await = discovered;
    }

    /// Detect plugins installed in the user's local `yetone/magpie` config directory for one-click import.
    pub fn scan_local_magpie_plugins(&self) -> Value {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                candidates.push(PathBuf::from(xdg).join("magpie").join("plugins.json"));
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let h = PathBuf::from(home);
            candidates.push(h.join(".config").join("magpie").join("plugins.json"));
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            candidates.push(PathBuf::from(appdata).join("magpie").join("plugins.json"));
        }

        for path in candidates {
            if path.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    if let Ok(pf) = serde_json::from_str::<PluginsFile>(&raw) {
                        let specs: Vec<Value> = pf
                            .plugins
                            .into_iter()
                            .filter(|p| !p.spec.starts_with("builtin:"))
                            .map(|p| {
                                json!({
                                    "spec": p.spec,
                                    "off": p.off,
                                    "options": p.options.unwrap_or_else(|| json!({})),
                                })
                            })
                            .collect();
                        return json!({
                            "found": true,
                            "path": path.to_string_lossy(),
                            "plugins": specs,
                        });
                    }
                }
            }
        }

        json!({
            "found": false,
            "path": null,
            "plugins": [],
        })
    }

    fn ensure_host_script(&self) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.plugins_dir)?;
        let path = self.plugins_dir.join("_mcpbox_host.mjs");
        std::fs::write(&path, MAGPIE_TOOL_HOST_SCRIPT)?;
        Ok(path)
    }

    fn resolve_installed_git_pkg_dir(&self, spec: &str) -> Option<PathBuf> {
        let raw = std::fs::read_to_string(self.plugins_dir.join("package.json")).ok()?;
        let v: Value = serde_json::from_str(&raw).ok()?;
        let deps = v.get("dependencies")?.as_object()?;
        for (pkg_name, dep_val) in deps {
            if let Some(dv) = dep_val.as_str() {
                if dv == spec || dv.contains(spec) || spec.contains(dv) {
                    let cand = self.plugins_dir.join("node_modules").join(pkg_name);
                    if cand.exists() {
                        return Some(cand);
                    }
                }
            }
        }
        None
    }
}

fn mask_secret_key(k: &str) -> String {
    let chars: Vec<char> = k.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len().max(4));
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}***{}", head, tail)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" || name == "node_modules" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if from.is_file() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn community_pkg_dir_candidates(pkg_name: &str) -> Vec<String> {
    let leaf = pkg_name
        .strip_prefix("@magpie-community/")
        .unwrap_or(pkg_name);
    let mut cands = Vec::new();
    let stripped = leaf
        .strip_prefix("tools-")
        .or_else(|| leaf.strip_prefix("page-"))
        .or_else(|| leaf.strip_prefix("middleware-"))
        .or_else(|| leaf.strip_prefix("gateway-"))
        .or_else(|| leaf.strip_prefix("agent-"))
        .or_else(|| leaf.strip_prefix("opencode-"))
        .unwrap_or(leaf);
    let stripped_auth = stripped.strip_suffix("-auth").unwrap_or(stripped);
    for c in [stripped_auth, stripped, leaf] {
        if !c.is_empty() && !cands.iter().any(|x| x == c) {
            cands.push(c.to_string());
        }
    }
    cands
}

fn extract_repo_url(pkg: &Value) -> Option<String> {
    let repo = pkg.get("repository")?;
    let raw = if let Some(s) = repo.as_str() {
        s
    } else {
        repo.get("url")?.as_str()?
    };
    let cleaned = raw
        .trim()
        .trim_start_matches("git+")
        .trim_end_matches(".git");
    if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
        Some(cleaned.to_string())
    } else {
        None
    }
}

fn build_builtin_plugin(entry: &PluginEntry) -> LoadedPlugin {
    let enabled = !entry.off;
    let ver = env!("CARGO_PKG_VERSION").to_string();
    let opts = entry.options.clone().unwrap_or_else(|| json!({}));
    match entry.spec.as_str() {
        BUILTIN_AI_CHAT => LoadedPlugin {
            id: "ai-chat".to_string(),
            spec: BUILTIN_AI_CHAT.to_string(),
            name: "AI 聊天".to_string(),
            version: ver,
            description: "Claude Desktop-style 3-column AI chat workbench with SSE streaming, workspace file tree, and MCP tool approval gate.".to_string(),
            summary_zh: "三栏式 AI 聊天工作台，支持 SSE 实时流式对话、左侧工作区文件树与右侧 MCP 工具面板。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("robot".to_string()),
            page: Some(MagpiePageManifest {
                title: "AI Chat".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "AI 聊天".to_string())]),
                file: "builtin://ai-chat".to_string(),
                icon: Some("robot".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec!["providers:list".to_string()],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_SESSIONS_USAGE => LoadedPlugin {
            id: "sessions-usage".to_string(),
            spec: BUILTIN_SESSIONS_USAGE.to_string(),
            name: "会话与用量".to_string(),
            version: ver,
            description: "MCP sessions, token usage, prompt cache hit-rate analytics, and request inspector.".to_string(),
            summary_zh: "追踪多模型编排会话、Token 消耗、Prompt Cache 命中率与每次调用的成本明细。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("bar-chart".to_string()),
            page: Some(MagpiePageManifest {
                title: "Sessions & Usage".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "会话与用量".to_string())]),
                file: "builtin://sessions-usage".to_string(),
                icon: Some("bar-chart".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec!["usage:summary".to_string(), "usage:day".to_string()],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_MAGPIE_GATEWAY => LoadedPlugin {
            id: "magpie-gateway".to_string(),
            spec: BUILTIN_MAGPIE_GATEWAY.to_string(),
            name: "Magpie 网关".to_string(),
            version: ver,
            description: "Local Magpie LLM gateway integration exposing model_list, model_ask, and session_list MCP tools.".to_string(),
            summary_zh: "连接本地 Magpie LLM 网关，向 AI 暴露 model_list / model_ask / session_list 多模型编排工具。".to_string(),
            kind: "tools".to_string(),
            builtin: true,
            enabled,
            icon: Some("cloud-server".to_string()),
            page: Some(MagpiePageManifest {
                title: "Magpie Gateway".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "Magpie 网关".to_string())]),
                file: "builtin://magpie-gateway".to_string(),
                icon: Some("cloud-server".to_string()),
                replaces: None,
            }),
            panels: vec![MagpiePanelManifest {
                slot: "settings".to_string(),
                file: "builtin://magpie-gateway".to_string(),
                title: "Magpie Gateway".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "Magpie 网关".to_string())]),
            }],
            panel_urls: vec![],
            permissions: vec!["providers:list".to_string()],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "model_list".to_string(),
                "model_ask".to_string(),
                "session_list".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_QUICK_PHRASES => LoadedPlugin {
            id: "quick-phrases".to_string(),
            spec: BUILTIN_QUICK_PHRASES.to_string(),
            name: "常用短语".to_string(),
            version: ver,
            description: "Global hotkey floating picker (Alt+Q) and reusable prompt snippets with @McpHome prefixing.".to_string(),
            summary_zh: "管理常用提示词短语与全局快捷键（Alt+Q）浮窗，支持自动添加 @McpHome 前缀。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("copy".to_string()),
            page: Some(MagpiePageManifest {
                title: "Quick Phrases".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "常用短语".to_string())]),
                file: "builtin://quick-phrases".to_string(),
                icon: Some("copy".to_string()),
                replaces: None,
            }),
            panels: vec![MagpiePanelManifest {
                slot: "settings".to_string(),
                file: "builtin://quick-phrases".to_string(),
                title: "Quick Phrases".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "常用短语".to_string())]),
            }],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_TUNNEL => LoadedPlugin {
            id: "tunnel".to_string(),
            spec: BUILTIN_TUNNEL.to_string(),
            name: "内网穿透".to_string(),
            version: ver,
            description: "Embedded tunnel-gui sidecar manager for exposing local MCP server via public HTTPS.".to_string(),
            summary_zh: "内嵌 tunnel-gui 边车，一键启动与管理 Cloudflare 内网穿透并同步公网 HTTPS 地址。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("global".to_string()),
            page: Some(MagpiePageManifest {
                title: "Tunnel".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "内网穿透".to_string())]),
                file: "builtin://tunnel".to_string(),
                icon: Some("global".to_string()),
                replaces: None,
            }),
            panels: vec![MagpiePanelManifest {
                slot: "settings".to_string(),
                file: "builtin://tunnel".to_string(),
                title: "Tunnel".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "内网穿透".to_string())]),
            }],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_PROTOCOL_BRIDGE => LoadedPlugin {
            id: "protocol-bridge".to_string(),
            spec: BUILTIN_PROTOCOL_BRIDGE.to_string(),
            name: "协议桥接网关".to_string(),
            version: ver,
            description: "Bidirectional MCP <-> OpenAPI 3.1 REST bridge (/api/openapi/docs) and declarative REST-to-MCP tool mapper.".to_string(),
            summary_zh: "双向协议桥接：将 MCP 工具自动转为 OpenAPI 3.1 REST (/api/openapi/docs)，并支持零代码把外部 REST 接口包装为 MCP 工具。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("api".to_string()),
            page: Some(MagpiePageManifest {
                title: "Protocol Bridge".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "协议桥接".to_string())]),
                file: "builtin://protocol-bridge".to_string(),
                icon: Some("api".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_RUSTXNG => LoadedPlugin {
            id: "rustxng".to_string(),
            spec: BUILTIN_RUSTXNG.to_string(),
            name: "RustXNG 元搜索".to_string(),
            version: ver,
            description: "Self-hosted metasearch & web grounding sidecar plugin based on RustXNG (exposes rustxng_search, rustxng_read_page, rustxng_scrape_page with SSRF & session URL guards).".to_string(),
            summary_zh: "自托管元搜索与网页正文提取插件：管理本地 RustXNG 边车或连接外部实例，向 AI 提供只读搜索、分页读页与 Markdown 抓取（内置 SSRF 与会话 URL 白名单防护）。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("search".to_string()),
            page: Some(MagpiePageManifest {
                title: "RustXNG Search".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "RustXNG 元搜索".to_string())]),
                file: "builtin://rustxng".to_string(),
                icon: Some("search".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "rustxng_search".to_string(),
                "rustxng_read_page".to_string(),
                "rustxng_scrape_page".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_OPS_TOOLBOX => LoadedPlugin {
            id: "ops-toolbox".to_string(),
            spec: BUILTIN_OPS_TOOLBOX.to_string(),
            name: "运维工具箱".to_string(),
            version: ver,
            description: "Scheduled ops automation & AI log security analyzer (Magpie LLM prompt analysis + human-approved AI-generated scripts, structured table reports, SMTP email & Webhook alerts).".to_string(),
            summary_zh: "自动化运维巡检与定时任务中心：支持接入本地 Magpie 实时分析日志异常流量/漏扫/攻击，或由 AI 生成脚本经人工批准后定时执行，每次产出结构化表格报告并支持 SMTP 邮件与 Webhook 双通道推送。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("tool".to_string()),
            page: Some(MagpiePageManifest {
                title: "Ops Toolbox".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "运维工具箱".to_string())]),
                file: "builtin://ops-toolbox".to_string(),
                icon: Some("tool".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "ops_task_list".to_string(),
                "ops_task_run".to_string(),
                "ops_report_list".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_CHANNELS => LoadedPlugin {
            id: "channels".to_string(),
            spec: BUILTIN_CHANNELS.to_string(),
            name: "渠道".to_string(),
            version: ver,
            description: "Unified multi-channel IM gateway (Telegram, Feishu/Lark, DingTalk, WeCom, Discord, Slack, QQ OneBot 11) with embedded Magpie channel plugin marketplace.".to_string(),
            summary_zh: "原生多渠道 IM 网关（支持 Telegram 双向长轮询、飞书/Lark、钉钉、企业微信、Discord、Slack、QQ OneBot 11）与内嵌 Magpie 渠道插件市场：一站式搜索、安装、配置并进入渠道插件。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("message".to_string()),
            page: Some(MagpiePageManifest {
                title: "Channels".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "渠道".to_string())]),
                file: "builtin://channels".to_string(),
                icon: Some("message".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "channel_list".to_string(),
                "channel_send".to_string(),
                "channel_history".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_GEMINI_API => LoadedPlugin {
            id: "gemini-api".to_string(),
            spec: BUILTIN_GEMINI_API.to_string(),
            name: "Gemini API CLI".to_string(),
            version: ver,
            description: "One-click installer and guarded MCP bridge for Google's official gemini-api-cli (image, TTS, music, video, multimodal file analysis, transcribe, and background managed agents) with dry-run redaction.".to_string(),
            summary_zh: "Google 官方 gemini-api-cli 一键安装插件：支持自动下载安装官方单文件 CLI、加密托管 API Key、一键安装官方 Skill，并通过受控 MCP 工具（带 dry-run 脱敏预演与工作区输出隔离）为 AI 提供生图、配音、作曲、视频与多模态文件理解能力。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("thunderbolt".to_string()),
            page: Some(MagpiePageManifest {
                title: "Gemini API CLI".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "Gemini API CLI".to_string())]),
                file: "builtin://gemini-api".to_string(),
                icon: Some("thunderbolt".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "gemini_api_status".to_string(),
                "gemini_api_run".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_GEMINI_WEB => LoadedPlugin {
            id: "gemini-web".to_string(),
            spec: BUILTIN_GEMINI_WEB.to_string(),
            name: "Gemini Web 逆向桥接".to_string(),
            version: ver,
            description: "One-click Gemini-Web2API sidecar manager, loopback OpenAI-compatible bridge with streamed tool-call validation & context-overflow normalization, CDP keepalive, and direct Gemini Web model control MCP tools.".to_string(),
            summary_zh: "Gemini Web 逆向与模型直控插件：支持一键下载并托管 Gemini-Web2API 本地边车（或接入已有环回实例），提供带流式 Tool Call 校验与上下文溢出标准化的 OpenAI 兼容桥接端点（/v1/gemini-web/*）、CDP 会话保活以及 gemini_web_* 直控 MCP 工具。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("api".to_string()),
            page: Some(MagpiePageManifest {
                title: "Gemini Web 逆向桥接".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "Gemini Web 逆向桥接".to_string())]),
                file: "builtin://gemini-web".to_string(),
                icon: Some("api".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "gemini_web_status".to_string(),
                "gemini_web_models".to_string(),
                "gemini_web_chat".to_string(),
                "gemini_web_keepalive".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        BUILTIN_BOT_FACTORY => LoadedPlugin {
            id: "bot-factory".to_string(),
            spec: BUILTIN_BOT_FACTORY.to_string(),
            name: "Bot 工厂".to_string(),
            version: ver,
            description: "Pluginized multi-role Bot Factory (5 preset templates, L1/L2/L3 autonomy levels, cooldown deduplication, circuit breaker, reverse schedule directives, and headless CLI workers) without cluttering the slim core.".to_string(),
            summary_zh: "插件化的多角色 Bot 工厂：内置 5 套角色模板（运维哨兵 / 夜间研发 / 项目管家 / 情报策展 / 桌面值守），支持 L1/L2/L3 自治等级、冷却去重、失败熔断、反向控制 Gemini 定时器与无头 CLI Worker 托管；关闭插件即可保持核心极简。".to_string(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: Some("robot".to_string()),
            page: Some(MagpiePageManifest {
                title: "Bot Factory".to_string(),
                titles: BTreeMap::from([("zh".to_string(), "Bot 工厂".to_string())]),
                file: "builtin://bot-factory".to_string(),
                icon: Some("robot".to_string()),
                replaces: None,
            }),
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![
                "bot_templates".to_string(),
                "bot_create".to_string(),
                "bot_list".to_string(),
                "bot_heartbeat".to_string(),
                "bot_record_run".to_string(),
                "bot_schedule_sync".to_string(),
                "patrol_heartbeat".to_string(),
                "patrol_card_upsert".to_string(),
                "patrol_directive_create".to_string(),
                "patrol_directive_ack".to_string(),
                "worker_dispatch".to_string(),
                "worker_status".to_string(),
                "worker_list".to_string(),
            ],
            source_type: "builtin".to_string(),
            load_error: None,
            root_dir: None,
            server_entry: None,
        },
        other => LoadedPlugin {
            id: sanitize_plugin_id(other),
            spec: other.to_string(),
            name: other.to_string(),
            version: ver,
            description: String::new(),
            summary_zh: String::new(),
            kind: "page".to_string(),
            builtin: true,
            enabled,
            icon: None,
            page: None,
            panels: vec![],
            panel_urls: vec![],
            permissions: vec![],
            actions: vec![],
            options: opts,
            default_options: json!({}),
            page_token: None,
            page_url: None,
            tools: vec![],
            source_type: "builtin".to_string(),
            load_error: Some("未知内置插件".to_string()),
            root_dir: None,
            server_entry: None,
        },
    }
}

/// Resolve safe file inside a Magpie page plugin's page directory (strict path jail).
pub fn resolve_plugin_page_file(plugin: &LoadedPlugin, rel_path: &str) -> Result<(PathBuf, String)> {
    let root = plugin
        .root_dir
        .as_ref()
        .ok_or_else(|| anyhow!("plugin has no root directory"))?;
    let page = plugin
        .page
        .as_ref()
        .ok_or_else(|| anyhow!("plugin has no page manifest"))?;
    resolve_jailed_asset(root, &page.file, rel_path)
}

/// Resolve safe file inside a Magpie panel's own directory (works even when plugin has no `page`).
pub fn resolve_plugin_panel_file(
    plugin: &LoadedPlugin,
    panel_idx: usize,
    rel_path: &str,
) -> Result<(PathBuf, String)> {
    let root = plugin
        .root_dir
        .as_ref()
        .ok_or_else(|| anyhow!("plugin has no root directory"))?;
    let panel = plugin
        .panels
        .get(panel_idx)
        .ok_or_else(|| anyhow!("plugin panel index out of range: {}", panel_idx))?;
    resolve_jailed_asset(root, &panel.file, rel_path)
}

fn resolve_jailed_asset(
    root: &Path,
    entry_file: &str,
    rel_path: &str,
) -> Result<(PathBuf, String)> {
    let entry = Path::new(entry_file);
    let base_dir = match entry.parent() {
        Some(p) if !p.as_os_str().is_empty() => root.join(p),
        _ => root.to_path_buf(),
    };
    let canon_dir = std::fs::canonicalize(&base_dir)
        .with_context(|| format!("plugin asset dir not found: {}", base_dir.display()))?;

    let cleaned = rel_path.trim_start_matches('/');
    let rel = if cleaned.is_empty() {
        entry
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("index.html")
    } else {
        cleaned
    };

    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(anyhow!("forbidden path traversal in plugin asset")),
        }
    }

    let candidate = canon_dir.join(rel);
    let canon_file = std::fs::canonicalize(&candidate)
        .with_context(|| format!("plugin asset not found: {}", rel))?;
    if !canon_file.starts_with(&canon_dir) || !canon_file.is_file() {
        return Err(anyhow!("plugin asset escapes asset directory"));
    }
    let mime = mime_guess::from_path(&canon_file)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    Ok((canon_file, mime))
}

/// Execute a Magpie `magpie.read(name, params)` bridge call with strict `magpie.permissions` enforcement.
pub async fn handle_plugin_page_read(
    state: &Arc<AppState>,
    plugin_id: &str,
    read_name: &str,
    params: &Value,
) -> Result<Value> {
    let plugin = state
        .plugins
        .get_by_id(plugin_id)
        .await
        .filter(|p| p.enabled)
        .ok_or_else(|| anyhow!("插件未启用或不存在: {}", plugin_id))?;

    if !plugin.permissions.iter().any(|p| p == read_name) {
        return Err(anyhow!(
            "权限不足：插件「{}」未在 package.json 的 magpie.permissions 中声明「{}」",
            plugin.name,
            read_name
        ));
    }

    match read_name {
        "usage:summary" => {
            let period = params
                .get("period")
                .and_then(Value::as_str)
                .unwrap_or("today");
            let since = match period {
                "7d" => Some((Utc::now() - Duration::days(7)).to_rfc3339()),
                "30d" => Some((Utc::now() - Duration::days(30)).to_rfc3339()),
                _ => {
                    let now = Utc::now();
                    Some(now.format("%Y-%m-%dT00:00:00Z").to_string())
                }
            };
            let ov = state
                .db
                .get_usage_overview(None, since.as_deref(), true)?;
            let models: Vec<Value> = ov
                .by_model
                .iter()
                .take(20)
                .map(|m| {
                    json!({
                        "model": m.model,
                        "provider": m.provider,
                        "calls": m.totals.calls,
                        "errors": m.totals.errors,
                        "tokens": m.totals.all_tokens,
                        "inputTokens": m.totals.input_tokens,
                        "outputTokens": m.totals.output_tokens,
                        "cacheRead": m.totals.cache_read,
                        "cacheWrite": m.totals.cache_write,
                        "cost": m.totals.cost_usd,
                    })
                })
                .collect();
            Ok(json!({
                "period": period,
                "calls": ov.totals.calls,
                "errors": ov.totals.errors,
                "tokens": ov.totals.all_tokens,
                "inputTokens": ov.totals.input_tokens,
                "outputTokens": ov.totals.output_tokens,
                "cacheRead": ov.totals.cache_read,
                "cacheWrite": ov.totals.cache_write,
                "cost": ov.totals.cost_usd,
                "models": models,
            }))
        }
        "usage:day" => {
            let since = (Utc::now() - Duration::days(30)).to_rfc3339();
            let ov = state
                .db
                .get_usage_overview(None, Some(&since), true)?;
            let days: Vec<Value> = ov
                .daily
                .iter()
                .map(|d| {
                    json!({
                        "day": d.day,
                        "calls": d.totals.calls,
                        "errors": d.totals.errors,
                        "tokens": d.totals.all_tokens,
                        "cost": d.totals.cost_usd,
                    })
                })
                .collect();
            Ok(json!({ "days": days }))
        }
        "providers:list" => {
            let cfg = state.config.read().await;
            let magpie_on = state.plugins.is_enabled(BUILTIN_MAGPIE_GATEWAY).await && cfg.magpie.enabled;
            let mut providers = Vec::new();
            if magpie_on {
                providers.push(json!({
                    "id": "magpie",
                    "name": "Magpie Gateway",
                }));
            }
            Ok(json!({ "providers": providers }))
        }
        other => Err(anyhow!("不支持的只读数据域: {}", other)),
    }
}

/// Magpie-compatible `_magpie/bridge.js` served at `/_magpie/plugin/<token>/_magpie/bridge.js`.
pub fn bridge_js_source(token: &str) -> String {
    format!(
        r#"(function () {{
  if (window.magpie) return;
  const TOKEN = {token_json};
  let seq = 1;
  const pending = new Map();
  const themeListeners = new Set();
  const actionListeners = new Set();
  const queuedActions = [];
  let currentTheme = {{ dark: false, lang: "zh", tokens: {{}} }};
  let resolveReady;
  const ready = new Promise((r) => {{ resolveReady = r; }});
  let readyResolved = false;
  let lastOptSet = 0;

  // Inject zero-specificity :where() base styles matching Magpie's convention
  const baseStyle = document.createElement("style");
  baseStyle.textContent = `
    :where(html, body) {{
      margin: 0;
      padding: 0;
      background: var(--magpie-bg, #ffffff);
      color: var(--magpie-fg, #1f2937);
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "PingFang SC", "Microsoft YaHei", sans-serif;
      font-size: 14px;
      line-height: 1.5;
    }}
    :where(body) {{ padding: 16px; box-sizing: border-box; }}
    :where(button) {{
      background: var(--magpie-surface, #f3f4f6);
      color: var(--magpie-fg, #1f2937);
      border: 1px solid var(--magpie-border, #e5e7eb);
      border-radius: 6px;
      padding: 6px 12px;
      cursor: pointer;
      font: inherit;
    }}
    :where(button:hover) {{ border-color: var(--magpie-accent, #1677ff); }}
    :where(input, select, textarea) {{
      background: var(--magpie-surface, #ffffff);
      color: var(--magpie-fg, #1f2937);
      border: 1px solid var(--magpie-border, #d1d5db);
      border-radius: 6px;
      padding: 6px 10px;
      font: inherit;
    }}
    :where(table) {{ width: 100%; border-collapse: collapse; }}
    :where(th, td) {{
      text-align: left;
      padding: 8px 10px;
      border-bottom: 1px solid var(--magpie-border, #e5e7eb);
    }}
  `;
  (document.head || document.documentElement).appendChild(baseStyle);

  function applyTheme(theme) {{
    currentTheme = theme || currentTheme;
    const root = document.documentElement;
    root.dataset.theme = currentTheme.dark ? "dark" : "light";
    root.lang = currentTheme.lang || "zh";
    root.style.colorScheme = currentTheme.dark ? "dark" : "light";
    const tokens = currentTheme.tokens || {{}};
    for (const [k, v] of Object.entries(tokens)) {{
      root.style.setProperty(k.startsWith("--") ? k : ("--magpie-" + k), String(v));
    }}
    if (!readyResolved) {{
      readyResolved = true;
      resolveReady(currentTheme);
    }}
    for (const fn of themeListeners) {{
      try {{ fn(currentTheme); }} catch (_) {{}}
    }}
  }}

  function rpc(type, payload) {{
    return new Promise((resolve, reject) => {{
      const id = seq++;
      pending.set(id, {{ resolve, reject }});
      window.parent.postMessage(Object.assign({{ type, id, token: TOKEN }}, payload || {{}}), "*");
    }});
  }}

  window.addEventListener("message", (ev) => {{
    const msg = ev.data;
    if (!msg || typeof msg !== "object") return;
    if (msg.type === "magpie:theme") {{
      applyTheme(msg.theme);
    }} else if (msg.type === "magpie:reply") {{
      const p = pending.get(msg.id);
      if (p) {{
        pending.delete(msg.id);
        if (msg.error) p.reject(new Error(String(msg.error)));
        else p.resolve(msg.result);
      }}
    }} else if (msg.type === "magpie:action") {{
      if (actionListeners.size === 0) queuedActions.push(msg.payload);
      else for (const fn of actionListeners) {{ try {{ fn(msg.payload); }} catch (_) {{}} }}
    }} else if (msg.type === "magpie:context") {{
      window.magpie.context = msg.context || {{}};
    }}
  }});

  window.addEventListener("error", (ev) => {{
    window.parent.postMessage({{ type: "magpie:error", token: TOKEN, message: ev.message || "Script error." }}, "*");
  }});
  window.addEventListener("unhandledrejection", (ev) => {{
    const m = ev.reason && ev.reason.message ? ev.reason.message : String(ev.reason || "Unhandled rejection");
    window.parent.postMessage({{ type: "magpie:error", token: TOKEN, message: m }}, "*");
  }});

  window.magpie = {{
    ready,
    get theme() {{ return currentTheme; }},
    context: {{}},
    onTheme(fn) {{
      themeListeners.add(fn);
      return () => themeListeners.delete(fn);
    }},
    onAction(fn) {{
      actionListeners.add(fn);
      while (queuedActions.length > 0) {{
        try {{ fn(queuedActions.shift()); }} catch (_) {{}}
      }}
      return () => actionListeners.delete(fn);
    }},
    read(name, params) {{
      return rpc("magpie:read", {{ name, params: params || {{}} }});
    }},
    options: {{
      get() {{ return rpc("magpie:options:get"); }},
      set(obj) {{
        const now = Date.now();
        if (now - lastOptSet < 950) {{
          return Promise.reject(new Error("magpie.options.set can be called at most once a second"));
        }}
        lastOptSet = now;
        return rpc("magpie:options:set", {{ options: obj }});
      }},
    }},
    openPlugin(name) {{
      window.parent.postMessage({{ type: "magpie:openPlugin", token: TOKEN, name: String(name || "") }}, "*");
    }},
  }};

  // Observe document height for panels
  if (typeof ResizeObserver !== "undefined") {{
    const ro = new ResizeObserver(() => {{
      const h = Math.min(2400, Math.max(80, document.documentElement.scrollHeight));
      window.parent.postMessage({{ type: "magpie:resize", token: TOKEN, height: h }}, "*");
    }});
    if (document.documentElement) ro.observe(document.documentElement);
  }}

  window.parent.postMessage({{ type: "magpie:hello", token: TOKEN }}, "*");
}})();
"#,
        token_json = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string())
    )
}

const MAGPIE_TOOL_HOST_SCRIPT: &str = r#"
import fs from "node:fs";
import readline from "node:readline";
import { pathToFileURL } from "node:url";

// Redirect plugin console output to stderr so stdout stays pure JSON-RPC (Magpie host protocol)
console.log = (...a) => console.error("[plugin]", ...a);

function readAuth(authFile, keyId) {
  if (!authFile) return undefined;
  try {
    const raw = fs.readFileSync(authFile, "utf8");
    const obj = JSON.parse(raw);
    if (keyId && obj[keyId]) return obj[keyId];
    return undefined;
  } catch (_) {
    return undefined;
  }
}

function toJsonSchema(args) {
  if (!args || typeof args !== "object") return { type: "object", properties: {} };
  if (args.type === "object" && args.properties) return args;
  const props = {};
  const required = [];
  for (const [k, v] of Object.entries(args)) {
    if (v && typeof v === "object") {
      if (v._def) {
        const typeName = v._def.typeName || "";
        const desc = v._def.description || v.description || "";
        let t = "string";
        if (typeName.includes("Number")) t = "number";
        else if (typeName.includes("Boolean")) t = "boolean";
        else if (typeName.includes("Array")) t = "array";
        else if (typeName.includes("Object")) t = "object";
        props[k] = desc ? { type: t, description: desc } : { type: t };
        if (!typeName.includes("Optional")) required.push(k);
      } else if (v.type) {
        props[k] = v;
      } else {
        props[k] = { type: "string" };
      }
    }
  }
  return { type: "object", properties: props, ...(required.length ? { required } : {}) };
}

const cache = new Map();

async function loadTools(entryPath, options, authFile, authKeyId) {
  const key = entryPath + "::" + JSON.stringify(options || {}) + "::" + (authKeyId || "");
  if (cache.has(key)) return cache.get(key);
  const mod = await import(pathToFileURL(entryPath).href);
  const fns = [];
  if (mod.default && typeof mod.default === "object" && typeof mod.default.server === "function") {
    fns.push(mod.default.server);
  } else {
    for (const [k, v] of Object.entries(mod)) {
      if (k === "_internal") continue;
      if (typeof v === "function") fns.push(v);
      else if (v && typeof v === "object" && typeof v.server === "function") fns.push(v.server);
    }
  }
  const allTools = {};
  const client = {
    auth: {
      get: async (id) => readAuth(authFile, id || authKeyId),
    },
  };
  for (const fn of fns) {
    const hooks = await fn({ client, directory: process.cwd(), worktree: process.cwd() }, options);
    if (hooks && hooks.tool && typeof hooks.tool === "object") {
      Object.assign(allTools, hooks.tool);
    }
  }
  cache.set(key, allTools);
  return allTools;
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", async (line) => {
  if (!line.trim()) return;
  let req;
  try {
    req = JSON.parse(line);
  } catch (e) {
    process.stdout.write(JSON.stringify({ id: null, error: { message: "invalid json" } }) + "\n");
    return;
  }
  const { id, method, params = {} } = req;
  try {
    const tools = await loadTools(params.entry, params.options, params.auth_file, params.auth_key_id);
    if (method === "list_tools") {
      const list = Object.entries(tools).map(([name, def]) => ({
        name,
        description: def?.description || "",
        inputSchema: toJsonSchema(def?.args),
      }));
      process.stdout.write(JSON.stringify({ id, result: { tools: list } }) + "\n");
    } else if (method === "call_tool") {
      const def = tools[params.tool];
      if (!def || typeof def.execute !== "function") {
        process.stdout.write(JSON.stringify({ id, error: { message: "tool not found: " + params.tool } }) + "\n");
        return;
      }
      const ac = new AbortController();
      const out = await def.execute(params.args || {}, { agent: "mcp-server-box", abort: ac.signal });
      process.stdout.write(JSON.stringify({ id, result: out }) + "\n");
    } else {
      process.stdout.write(JSON.stringify({ id, error: { message: "unknown method: " + method } }) + "\n");
    }
  } catch (e) {
    process.stdout.write(JSON.stringify({ id, error: { message: e && e.message ? e.message : String(e) } }) + "\n");
  }
});
"#;

fn detect_bun_bin() -> Option<String> {
    let candidates: Vec<PathBuf> = [
        Some(PathBuf::from(if cfg!(windows) { "bun.exe" } else { "bun" })),
        std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".bun/bin/bun.exe")),
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".bun/bin/bun")),
    ]
    .into_iter()
    .flatten()
    .collect();

    for c in candidates {
        if c.is_absolute() && c.exists() {
            return Some(c.to_string_lossy().to_string());
        }
        if !c.is_absolute() {
            if let Ok(st) = std::process::Command::new(&c)
                .arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
            {
                if st.success() {
                    return Some(c.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

fn detect_js_runtime() -> Option<String> {
    if let Some(b) = detect_bun_bin() {
        return Some(b);
    }
    let node = if cfg!(windows) { "node.exe" } else { "node" };
    if let Ok(st) = std::process::Command::new(node)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        if st.success() {
            return Some(node.to_string());
        }
    }
    None
}

fn is_local_spec(spec: &str) -> bool {
    spec.starts_with("./")
        || spec.starts_with("../")
        || spec.starts_with('/')
        || spec.starts_with('\\')
        || (spec.len() >= 2 && spec.as_bytes()[1] == b':')
}

fn strip_npm_version(spec: &str) -> String {
    if let Some(rest) = spec.strip_prefix('@') {
        if let Some(idx) = rest.rfind('@') {
            if rest[..idx].contains('/') {
                return format!("@{}", &rest[..idx]);
            }
        }
        return spec.to_string();
    }
    match spec.rfind('@') {
        Some(idx) if idx > 0 => spec[..idx].to_string(),
        _ => spec.to_string(),
    }
}

fn sanitize_plugin_id(raw: &str) -> String {
    let base = raw
        .trim_start_matches("builtin:")
        .trim_start_matches("@magpie-community/")
        .trim_end_matches(['/', '\\']);
    let leaf = Path::new(base)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(base);
    leaf.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn short_plugin_name(id: &str) -> String {
    id.trim_start_matches("tools-")
        .trim_start_matches("magpie-")
        .replace('-', "_")
}

fn extract_summary_zh(summary: Option<&Value>) -> Option<String> {
    let v = summary?;
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    v.get("zh")
        .or_else(|| v.get("zh-CN"))
        .or_else(|| v.get("en"))
        .and_then(Value::as_str)
        .map(|s| s.to_string())
}

fn resolve_server_entry(root: &Path, pkg: &Value) -> Option<PathBuf> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(exp) = pkg.get("exports") {
        if let Some(s) = exp.get("./server").and_then(Value::as_str) {
            candidates.push(s.to_string());
        }
        if let Some(s) = exp.get(".").and_then(Value::as_str) {
            candidates.push(s.to_string());
        }
        if let Some(s) = exp.as_str() {
            candidates.push(s.to_string());
        }
    }
    if let Some(m) = pkg.get("main").and_then(Value::as_str) {
        candidates.push(m.to_string());
    }
    for def in ["index.ts", "index.js", "index.mjs", "index.cjs"] {
        candidates.push(def.to_string());
    }
    for c in candidates {
        let p = root.join(c.trim_start_matches("./"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn parse_magpie_registry(raw: &Value, installed_specs: &[String]) -> Vec<DiscoverPluginItem> {
    let arr = raw
        .as_array()
        .or_else(|| raw.get("plugins").and_then(Value::as_array))
        .or_else(|| raw.get("packages").and_then(Value::as_array));
    let Some(list) = arr else {
        return vec![];
    };
    let mut out = Vec::new();
    for item in list {
        let spec = item
            .get("package")
            .or_else(|| item.get("spec"))
            .or_else(|| item.get("npm"))
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if spec.is_empty() {
            continue;
        }
        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                if item.get("providers").is_some() {
                    "provider"
                } else {
                    "page"
                }
            })
            .to_string();
        let name = item
            .get("title")
            .or_else(|| item.get("displayName"))
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(spec)
            .to_string();
        let desc = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let summary_zh = extract_summary_zh(item.get("summary")).unwrap_or_else(|| desc.clone());
        let icon = item.get("icon").and_then(Value::as_str).map(str::to_string);
        let repo_url = item
            .get("repo")
            .or_else(|| item.get("homepage"))
            .and_then(Value::as_str)
            .map(str::to_string);
        out.push(DiscoverPluginItem {
            spec: spec.to_string(),
            name,
            description: desc,
            summary_zh,
            kind,
            icon,
            installed: installed_specs.iter().any(|s| s == spec),
            official: spec.starts_with("@magpie-community/"),
            repo_url,
        });
    }
    out
}

fn fallback_discover_catalog(installed_specs: &[String]) -> Vec<DiscoverPluginItem> {
    let presets = [
        (
            "@magpie-community/page-feishu-sidebar",
            "Feishu Sidebar 飞书侧边栏",
            "page",
            "Magpie 社区渠道插件：生成 AppLink 在飞书桌面端左侧边栏直接打开与使用网关。",
        ),
        (
            "@magpie-community/page-chat",
            "Magpie Chat 多模型对话",
            "page",
            "Magpie 社区对话页面插件：支持连接本地 MCP 工具、指令与技能进行多模型流式对话。",
        ),
        (
            "@magpie-community/page-usage",
            "Usage Glance 用量速览",
            "page",
            "Magpie 官方页面插件：展示今日/7天/30天调用量、Token、费用与 Top 模型排行。",
        ),
        (
            "@magpie-community/page-free-tokens",
            "Free Tokens 免费额度",
            "page",
            "Magpie 社区页面插件：汇总可用免费 Token 额度与快速配置指引。",
        ),
        (
            "@magpie-community/tools-search1api",
            "Search1API 搜索工具",
            "tools",
            "Magpie 社区工具插件：为所有 MCP 客户端提供联网搜索与网页抓取工具。",
        ),
        (
            "@magpie-community/middleware-word-guard",
            "Word Guard 敏感词过滤",
            "middleware",
            "Magpie 网关中间件插件：对请求与响应中的敏感词和正则模式进行拦截或脱敏。",
        ),
    ];
    presets
        .iter()
        .map(|(spec, name, kind, zh)| DiscoverPluginItem {
            spec: (*spec).to_string(),
            name: (*name).to_string(),
            description: (*zh).to_string(),
            summary_zh: (*zh).to_string(),
            kind: (*kind).to_string(),
            icon: None,
            installed: installed_specs.iter().any(|s| s == spec),
            official: true,
            repo_url: Some("https://github.com/magpie-community/plugins".to_string()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_builtin_plugins_lifecycle_and_magpie_external_page() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mgr = PluginManager::new(&cfg_path);

        // 1. Non-dev builtins are registered and enabled by default; dev-only builtins are hidden
        let list = mgr.list_plugins().await;
        let expected_visible = ALL_BUILTINS
            .iter()
            .filter(|&&spec| !is_dev_only_plugin(spec))
            .count();
        assert_eq!(list.len(), expected_visible);
        for &spec in ALL_BUILTINS {
            if is_dev_only_plugin(spec) {
                assert!(!mgr.is_enabled(spec).await, "expected dev-only {} disabled outside dev mode", spec);
                assert!(mgr.get_by_id(spec).await.is_none(), "expected dev-only {} hidden outside dev mode", spec);
                assert!(mgr.set_enabled(spec, true).await.is_err(), "expected set_enabled rejected for dev-only {}", spec);
                assert!(is_plugin_visible_in(spec, true), "expected dev-only {} visible in dev mode", spec);
                assert!(!is_plugin_visible_in(spec, false), "expected dev-only {} hidden outside dev mode", spec);
            } else {
                assert!(mgr.is_enabled(spec).await, "expected {} enabled", spec);
            }
        }

        // 2. Toggle a visible built-in plugin OFF and verify persistence in plugins.json
        mgr.set_enabled("sessions-usage", false).await.unwrap();
        assert!(!mgr.is_enabled(BUILTIN_SESSIONS_USAGE).await);
        let raw = std::fs::read_to_string(dir.path().join("plugins.json")).unwrap();
        assert!(raw.contains("\"off\": true"));

        // 3. Create a real Magpie-format external page plugin in a local folder
        let ext_dir = dir.path().join("my-usage-glance");
        let page_dir = ext_dir.join("page");
        std::fs::create_dir_all(&page_dir).unwrap();
        std::fs::write(
            ext_dir.join("package.json"),
            r#"{
              "name": "magpie-usage-glance-test",
              "version": "0.1.0",
              "magpie": {
                "name": "测试用量速览",
                "page": {
                  "title": "Usage Glance",
                  "titles": { "zh": "用量速览测试" },
                  "file": "page/index.html"
                },
                "permissions": ["usage:summary"],
                "options": { "period": "7d" }
              }
            }"#,
        )
        .unwrap();
        std::fs::write(
            page_dir.join("index.html"),
            r#"<!doctype html><script src="_magpie/bridge.js"></script><p>ok</p>"#,
        )
        .unwrap();
        std::fs::write(ext_dir.join("secret.txt"), "top-secret").unwrap();

        let added = mgr
            .add_plugin(ext_dir.to_str().unwrap(), None)
            .await
            .unwrap();
        assert_eq!(added.kind, "page");
        assert_eq!(added.permissions, vec!["usage:summary".to_string()]);
        assert!(added.page_token.is_some());
        assert!(added
            .page_url
            .as_deref()
            .unwrap()
            .starts_with("/_magpie/plugin/"));

        // 4. Verify safe page asset resolution & path traversal blocking
        let (ok_file, mime) = resolve_plugin_page_file(&added, "index.html").unwrap();
        assert!(ok_file.ends_with("index.html"));
        assert!(mime.contains("html"));
        assert!(resolve_plugin_page_file(&added, "../secret.txt").is_err());

        // 5. Verify bridge.js source & options update
        let bridge = bridge_js_source(added.page_token.as_deref().unwrap());
        assert!(bridge.contains("window.magpie"));
        assert!(bridge.contains("magpie:hello"));
        let saved_opts = mgr
            .set_plugin_options(&added.id, json!({ "period": "30d" }))
            .await
            .unwrap();
        assert_eq!(saved_opts["period"], "30d");

        // 6. Remove external plugin (while built-in removal is rejected)
        assert!(mgr.remove_plugin("ai-chat").await.is_err());
        mgr.remove_plugin(&added.id).await.unwrap();
        assert!(mgr.get_by_id(&added.id).await.is_none());

        // 7. Panels-only Magpie plugin (no `page`, only `panels: [{ slot: "settings" }]`) + options rate-limit
        let panel_dir = dir.path().join("panels-only-plugin");
        std::fs::create_dir_all(panel_dir.join("ui")).unwrap();
        std::fs::write(
            panel_dir.join("package.json"),
            r#"{
              "name": "magpie-settings-panel-only",
              "version": "0.1.0",
              "magpie": {
                "panels": [{ "slot": "settings", "file": "ui/panel.html", "title": "My Panel" }]
              }
            }"#,
        )
        .unwrap();
        std::fs::write(panel_dir.join("ui/panel.html"), "<!doctype html><p>panel</p>").unwrap();
        std::fs::write(panel_dir.join("leak.txt"), "nope").unwrap();

        let ponly = mgr.add_plugin(panel_dir.to_str().unwrap(), None).await.unwrap();
        assert!(ponly.page.is_none());
        assert_eq!(ponly.panel_urls.len(), 1);
        assert!(ponly.panel_urls[0].url.contains("/_panel/0/panel.html"));
        let (pfile, _) = resolve_plugin_panel_file(&ponly, 0, "panel.html").unwrap();
        assert!(pfile.ends_with("panel.html"));
        assert!(resolve_plugin_panel_file(&ponly, 0, "../leak.txt").is_err());

        // Options rate limit: first succeeds, immediate second returns RATE_LIMITED
        mgr.set_plugin_options_rate_limited(&ponly.id, json!({"a": 1})).await.unwrap();
        let err = mgr
            .set_plugin_options_rate_limited(&ponly.id, json!({"a": 2}))
            .await
            .unwrap_err();
        assert!(err.to_string().starts_with("RATE_LIMITED:"));
    }
}
