use super::*;

impl PluginManager {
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
            let client = crate::state::shared_http_client();
            {
                let pkg_name = strip_npm_version(spec);
                let encoded = pkg_name.replace('/', "%2f");
                // Try npm registry metadata first
                if let Ok(resp) = client
                    .get(format!("https://registry.npmjs.org/{}", encoded))
                    .timeout(std::time::Duration::from_secs(8))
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
                    .header(
                        "User-Agent",
                        "mcp-server-box/0.14 (magpie-plugin-compatible)",
                    )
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

        (
            fallback_discover_catalog(&installed_specs),
            "内置离线目录".to_string(),
        )
    }

    pub(super) fn resolve_local_path(&self, spec: &str) -> PathBuf {
        let p = PathBuf::from(spec);
        if p.is_absolute() {
            p
        } else {
            self.config_dir.join(p)
        }
    }

    pub(super) async fn install_remote_package(
        &self,
        spec: &str,
        mirrors_cn: bool,
        custom_reg: &str,
    ) -> Result<()> {
        let spec_trimmed = spec.trim();
        if spec_trimmed.is_empty()
            || spec_trimmed.starts_with('-')
            || spec_trimmed.chars().any(|c| {
                c.is_whitespace()
                    || c.is_control()
                    || matches!(c, ';' | '&' | '|' | '`' | '$' | '>' | '<')
            })
        {
            return Err(anyhow!(
                "INVALID_PLUGIN_SPEC: 插件包名 '{}' 包含非法字符或以 '-' 开头",
                spec
            ));
        }
        if !custom_reg.trim().is_empty() {
            let parsed = url::Url::parse(custom_reg.trim())
                .map_err(|_| anyhow!("INVALID_REGISTRY_URL: 自定义镜像地址格式无效"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(anyhow!(
                    "INVALID_REGISTRY_URL: 自定义镜像仅支持 http:// 或 https://"
                ));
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
                cmd.current_dir(&self.plugins_dir).args([
                    "install",
                    "--ignore-scripts",
                    "--no-audit",
                    "--no-fund",
                ]);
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
        let mut queue: Vec<(String, PathBuf, usize)> = vec![(sparse_path, dest_root.clone(), 0)];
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

    pub(super) fn resolve_all_sync(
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
                self.load_external_plugin(
                    entry,
                    existing_tokens.get(&entry.spec).map(String::as_str),
                )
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
                    .and_then(|p| {
                        p.titles
                            .get("zh")
                            .cloned()
                            .or_else(|| Some(p.title.clone()))
                    })
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| pkg_name.clone());

        let summary_zh =
            extract_summary_zh(manifest.summary.as_ref()).unwrap_or_else(|| description.clone());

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

    pub(super) async fn refresh_external_tools(&self, loaded: &[LoadedPlugin]) {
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

    pub(super) fn ensure_host_script(&self) -> Result<PathBuf> {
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

pub(super) fn mask_secret_key(k: &str) -> String {
    let chars: Vec<char> = k.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len().max(4));
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}***{}", head, tail)
}

pub(super) fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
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

pub(super) fn community_pkg_dir_candidates(pkg_name: &str) -> Vec<String> {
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

pub(super) fn extract_repo_url(pkg: &Value) -> Option<String> {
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
