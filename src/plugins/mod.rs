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
pub const BUILTIN_BATCH_PIPELINE: &str = "builtin:batch-pipeline";

pub const ALL_BUILTINS: &[&str] = &[
    BUILTIN_AI_CHAT,
    BUILTIN_BOT_FACTORY,
    BUILTIN_SESSIONS_USAGE,
    BUILTIN_MAGPIE_GATEWAY,
    BUILTIN_QUICK_PHRASES,
    BUILTIN_TUNNEL,
    BUILTIN_PROTOCOL_BRIDGE,
    BUILTIN_RUSTXNG,
    BUILTIN_OPS_TOOLBOX,
    BUILTIN_CHANNELS,
    BUILTIN_GEMINI_API,
    BUILTIN_GEMINI_WEB,
    BUILTIN_BATCH_PIPELINE,
];

/// Built-in plugins temporarily hidden outside `dev` mode until testing completes.
/// All built-in plugins (including AI Chat, Ops Toolbox, and Channels) are now generally available.
pub const DEV_ONLY_BUILTINS: &[&str] = &[];

/// Returns true if the given plugin id or spec is restricted to `dev` mode.
pub fn is_dev_only_plugin(id_or_spec: &str) -> bool {
    let trimmed = id_or_spec.trim();
    DEV_ONLY_BUILTINS
        .iter()
        .any(|&spec| spec == trimmed || spec.strip_prefix("builtin:") == Some(trimmed))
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
    #[serde(default, skip_serializing_if = "is_false")]
    pub order_migrated_v48: bool,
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
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("missing host stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("missing host stdout"))?;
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
                    off: builtin_spec == BUILTIN_BATCH_PIPELINE,
                    options: None,
                    autoupdate: None,
                });
                changed = true;
            }
        }
        // One-time v0.48 migration: place builtin:bot-factory right below builtin:ai-chat
        // for existing plugins.json files without overriding subsequent manual reordering.
        if !pf.order_migrated_v48 {
            if let (Some(ai_idx), Some(bot_idx)) = (
                pf.plugins.iter().position(|p| p.spec == BUILTIN_AI_CHAT),
                pf.plugins
                    .iter()
                    .position(|p| p.spec == BUILTIN_BOT_FACTORY),
            ) {
                if bot_idx != ai_idx + 1 {
                    let bot_entry = pf.plugins.remove(bot_idx);
                    let target_idx = pf
                        .plugins
                        .iter()
                        .position(|p| p.spec == BUILTIN_AI_CHAT)
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    pf.plugins.insert(target_idx, bot_entry);
                }
            }
            pf.order_migrated_v48 = true;
            changed = true;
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

    /// Reconcile a built-in plugin's persisted `off` flag in `plugins.json` with an authoritative
    /// config flag during synchronous startup (before Tokio runtime serves requests).
    pub fn sync_builtin_enabled_sync(&self, spec: &str, enabled: bool) {
        if let Ok(mut pf) = self.state.try_write() {
            let mut changed = false;
            if let Some(entry) = pf.plugins.iter_mut().find(|p| p.spec == spec) {
                if entry.off == enabled {
                    entry.off = !enabled;
                    changed = true;
                }
            }
            if changed {
                let _ = Self::write_file_sync(&self.file_path, &pf);
                let empty_tokens = HashMap::new();
                let (loaded, tmap) = self.resolve_all_sync(&pf, &empty_tokens);
                if let Ok(mut l) = self.loaded.try_write() {
                    *l = loaded;
                }
                if let Ok(mut t) = self.token_map.try_write() {
                    *t = tmap;
                }
            }
        }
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

    pub async fn update_settings(
        &self,
        mirrors_cn: Option<bool>,
        npm_registry: Option<String>,
    ) -> Result<()> {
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

    pub async fn reorder_plugins(&self, order: &[String]) -> Result<Vec<LoadedPlugin>> {
        if order.is_empty() {
            return Ok(self.list_plugins().await);
        }
        {
            let loaded = self.loaded.read().await;
            let mut rank_map: HashMap<String, usize> = HashMap::new();
            for (idx, raw) in order.iter().enumerate() {
                let key = raw.trim();
                if key.is_empty() {
                    continue;
                }
                if let Some(p) = loaded.iter().find(|p| p.id == key || p.spec == key) {
                    rank_map.entry(p.spec.clone()).or_insert(idx);
                } else {
                    rank_map.entry(key.to_string()).or_insert(idx);
                }
            }
            drop(loaded);

            let mut pf = self.state.write().await;
            let mut indexed: Vec<(usize, usize, PluginEntry)> = pf
                .plugins
                .drain(..)
                .enumerate()
                .map(|(orig_idx, entry)| {
                    let rank = rank_map
                        .get(&entry.spec)
                        .copied()
                        .unwrap_or(usize::MAX / 2 + orig_idx);
                    (rank, orig_idx, entry)
                })
                .collect();
            indexed.sort_by_key(|(rank, orig_idx, _)| (*rank, *orig_idx));
            pf.plugins = indexed.into_iter().map(|(_, _, e)| e).collect();
            Self::write_file_sync(&self.file_path, &pf)?;
        }
        self.reload().await;
        Ok(self.list_plugins().await)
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

    pub async fn set_plugin_options_rate_limited(
        &self,
        id_or_spec: &str,
        opts: Value,
    ) -> Result<Value> {
        {
            let mut map = self
                .options_last_write
                .lock()
                .unwrap_or_else(|e| e.into_inner());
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
            return Err(anyhow!(
                "插件标识（本地路径 / npm 包名 / Git 仓库）不能为空"
            ));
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
        let first = guard
            .as_mut()
            .ok_or_else(|| anyhow!("tool host not initialized"))?
            .call(method, params.clone())
            .await;
        match first {
            Ok(v) => Ok(v),
            Err(_) => {
                // Auto-respawn once on broken pipe / crash
                if let Some(mut old) = guard.take() {
                    old.kill().await;
                }
                *guard = Some(PersistentToolHost::spawn(&runtime, &host_script).await?);
                guard
                    .as_mut()
                    .ok_or_else(|| anyhow!("tool host respawn failed"))?
                    .call(method, params)
                    .await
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
                (!k.is_empty(), mask_secret_key(k), t.to_string())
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
        map.insert(key_id.clone(), json!({ "type": "api", "key": trimmed }));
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
}

mod bridge;
mod builtins;
mod catalog;

use bridge::*;
pub use bridge::{
    bridge_js_source, handle_plugin_page_read, resolve_plugin_page_file, resolve_plugin_panel_file,
};
use builtins::*;
use catalog::*;
