use super::*;

/// Resolve safe file inside a Magpie page plugin's page directory (strict path jail).
pub fn resolve_plugin_page_file(
    plugin: &LoadedPlugin,
    rel_path: &str,
) -> Result<(PathBuf, String)> {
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

pub(super) fn resolve_jailed_asset(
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
                .run(move |db| db.get_usage_overview(None, since.as_deref(), true))
                .await?;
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
                .run(move |db| db.get_usage_overview(None, Some(&since), true))
                .await?;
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
            let magpie_on =
                state.plugins.is_enabled(BUILTIN_MAGPIE_GATEWAY).await && cfg.magpie.enabled;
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

  const PARENT_ORIGIN =
    window.location.origin && window.location.origin !== "null"
      ? window.location.origin
      : "*";

  window.addEventListener("error", (ev) => {{
    window.parent.postMessage({{ type: "magpie:error", token: TOKEN, message: ev.message || "Script error." }}, PARENT_ORIGIN);
  }});
  window.addEventListener("unhandledrejection", (ev) => {{
    const m = ev.reason && ev.reason.message ? ev.reason.message : String(ev.reason || "Unhandled rejection");
    window.parent.postMessage({{ type: "magpie:error", token: TOKEN, message: m }}, PARENT_ORIGIN);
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
      window.parent.postMessage({{ type: "magpie:openPlugin", token: TOKEN, name: String(name || "") }}, PARENT_ORIGIN);
    }},
  }};

  // Observe document height for panels
  if (typeof ResizeObserver !== "undefined") {{
    const ro = new ResizeObserver(() => {{
      const h = Math.min(2400, Math.max(80, document.documentElement.scrollHeight));
      window.parent.postMessage({{ type: "magpie:resize", token: TOKEN, height: h }}, PARENT_ORIGIN);
    }});
    if (document.documentElement) ro.observe(document.documentElement);
  }}

  window.parent.postMessage({{ type: "magpie:hello", token: TOKEN }}, PARENT_ORIGIN);
}})();
"#,
        token_json = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string())
    )
}

pub(super) const MAGPIE_TOOL_HOST_SCRIPT: &str = r#"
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

pub(super) const cache = new Map();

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

pub(super) const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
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

pub(super) fn detect_bun_bin() -> Option<String> {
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

pub(super) fn detect_js_runtime() -> Option<String> {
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

pub(super) fn is_local_spec(spec: &str) -> bool {
    spec.starts_with("./")
        || spec.starts_with("../")
        || spec.starts_with('/')
        || spec.starts_with('\\')
        || (spec.len() >= 2 && spec.as_bytes()[1] == b':')
}

pub(super) fn strip_npm_version(spec: &str) -> String {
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

pub(super) fn sanitize_plugin_id(raw: &str) -> String {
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

pub(super) fn short_plugin_name(id: &str) -> String {
    id.trim_start_matches("tools-")
        .trim_start_matches("magpie-")
        .replace('-', "_")
}

pub(super) fn extract_summary_zh(summary: Option<&Value>) -> Option<String> {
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

pub(super) fn resolve_server_entry(root: &Path, pkg: &Value) -> Option<PathBuf> {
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

pub(super) fn parse_magpie_registry(
    raw: &Value,
    installed_specs: &[String],
) -> Vec<DiscoverPluginItem> {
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

pub(super) fn fallback_discover_catalog(installed_specs: &[String]) -> Vec<DiscoverPluginItem> {
    let presets = [
        (
            "@magpie-community/page-feishu-sidebar",
            "Feishu Sidebar 飞书侧边栏",
            "page",
            "feishu",
            "Magpie 社区渠道插件：生成 AppLink 在飞书桌面端左侧边栏直接打开与使用网关。",
        ),
        (
            "@magpie-community/page-chat",
            "Magpie Chat 多模型对话",
            "page",
            "ai-chat",
            "Magpie 社区对话页面插件：支持连接本地 MCP 工具、指令与技能进行多模型流式对话。",
        ),
        (
            "@magpie-community/page-usage",
            "Usage Glance 用量速览",
            "page",
            "sessions-usage",
            "Magpie 官方页面插件：展示今日/7天/30天调用量、Token、费用与 Top 模型排行。",
        ),
        (
            "@magpie-community/page-free-tokens",
            "Free Tokens 免费额度",
            "page",
            "free-tokens",
            "Magpie 社区页面插件：汇总可用免费 Token 额度与快速配置指引。",
        ),
        (
            "@magpie-community/tools-search1api",
            "Search1API 搜索工具",
            "tools",
            "rustxng",
            "Magpie 社区工具插件：为所有 MCP 客户端提供联网搜索与网页抓取工具。",
        ),
        (
            "@magpie-community/middleware-word-guard",
            "Word Guard 敏感词过滤",
            "middleware",
            "word-guard",
            "Magpie 网关中间件插件：对请求与响应中的敏感词和正则模式进行拦截或脱敏。",
        ),
    ];
    presets
        .iter()
        .map(|(spec, name, kind, icon, zh)| DiscoverPluginItem {
            spec: (*spec).to_string(),
            name: (*name).to_string(),
            description: (*zh).to_string(),
            summary_zh: (*zh).to_string(),
            kind: (*kind).to_string(),
            icon: Some((*icon).to_string()),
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
                assert!(
                    !mgr.is_enabled(spec).await,
                    "expected dev-only {} disabled outside dev mode",
                    spec
                );
                assert!(
                    mgr.get_by_id(spec).await.is_none(),
                    "expected dev-only {} hidden outside dev mode",
                    spec
                );
                assert!(
                    mgr.set_enabled(spec, true).await.is_err(),
                    "expected set_enabled rejected for dev-only {}",
                    spec
                );
                assert!(
                    is_plugin_visible_in(spec, true),
                    "expected dev-only {} visible in dev mode",
                    spec
                );
                assert!(
                    !is_plugin_visible_in(spec, false),
                    "expected dev-only {} hidden outside dev mode",
                    spec
                );
            } else if spec == BUILTIN_BATCH_PIPELINE {
                assert!(
                    !mgr.is_enabled(spec).await,
                    "expected opt-in {} disabled by default",
                    spec
                );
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
        std::fs::write(
            panel_dir.join("ui/panel.html"),
            "<!doctype html><p>panel</p>",
        )
        .unwrap();
        std::fs::write(panel_dir.join("leak.txt"), "nope").unwrap();

        let ponly = mgr
            .add_plugin(panel_dir.to_str().unwrap(), None)
            .await
            .unwrap();
        assert!(ponly.page.is_none());
        assert_eq!(ponly.panel_urls.len(), 1);
        assert!(ponly.panel_urls[0].url.contains("/_panel/0/panel.html"));
        let (pfile, _) = resolve_plugin_panel_file(&ponly, 0, "panel.html").unwrap();
        assert!(pfile.ends_with("panel.html"));
        assert!(resolve_plugin_panel_file(&ponly, 0, "../leak.txt").is_err());

        // Options rate limit: first succeeds, immediate second returns RATE_LIMITED
        mgr.set_plugin_options_rate_limited(&ponly.id, json!({"a": 1}))
            .await
            .unwrap();
        let err = mgr
            .set_plugin_options_rate_limited(&ponly.id, json!({"a": 2}))
            .await
            .unwrap_err();
        assert!(err.to_string().starts_with("RATE_LIMITED:"));
    }

    #[tokio::test]
    async fn test_sync_builtin_enabled_sync_persists_to_plugins_json() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mgr = PluginManager::new(&cfg_path);

        // Fresh plugins.json starts with builtin:magpie-gateway enabled (off: false).
        assert!(mgr.is_enabled(BUILTIN_MAGPIE_GATEWAY).await);

        // Reconcile to config.magpie.enabled = false -> persists off: true across restarts.
        mgr.sync_builtin_enabled_sync(BUILTIN_MAGPIE_GATEWAY, false);
        assert!(!mgr.is_enabled(BUILTIN_MAGPIE_GATEWAY).await);

        let reloaded_off = PluginManager::new(&cfg_path);
        assert!(!reloaded_off.is_enabled(BUILTIN_MAGPIE_GATEWAY).await);

        // Reconcile back to config.magpie.enabled = true -> persists off: false across restarts.
        reloaded_off.sync_builtin_enabled_sync(BUILTIN_MAGPIE_GATEWAY, true);
        assert!(reloaded_off.is_enabled(BUILTIN_MAGPIE_GATEWAY).await);

        let reloaded_on = PluginManager::new(&cfg_path);
        assert!(reloaded_on.is_enabled(BUILTIN_MAGPIE_GATEWAY).await);
    }
}
