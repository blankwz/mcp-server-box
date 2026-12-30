use super::*;

pub(in crate::mcp::tools) async fn tool_fs_search(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern =
        arg_str(args, "pattern").ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let max_matches = arg_u64(args, "max_matches").unwrap_or(100).clamp(1, 500) as usize;
    let re = Regex::new(pattern).map_err(|e| anyhow!("invalid regex '{}': {}", pattern, e))?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&resolved.abs_path);
        builder
            .hidden(false)
            .git_ignore(true)
            .add_custom_ignore_filename(".mcpignore");

        let mut hits = Vec::new();
        for entry in builder.build().flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let p = entry.path();
            if is_mcpignored(&resolved.root, p, false) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
            }
            let Ok(content) = std::fs::read_to_string(p) else {
                continue;
            };
            let rel_file = p
                .strip_prefix(&resolved.root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            for (idx, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", rel_file, idx + 1, line));
                    if hits.len() >= max_matches {
                        break;
                    }
                }
            }
            if hits.len() >= max_matches {
                break;
            }
        }

        if hits.is_empty() {
            Ok("No matches found.".to_string())
        } else {
            Ok(hits.join("\n"))
        }
    })
    .await?
}

pub(super) fn glob_to_regex(glob: &str) -> Result<Regex> {
    let mut re = String::from("^");
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    re.push_str(".*");
                    i += 2;
                    continue;
                } else {
                    re.push_str("[^/]*");
                }
            }
            '?' => re.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(chars[i]);
            }
            c => re.push(c),
        }
        i += 1;
    }
    re.push('$');
    Regex::new(&re).map_err(|e| anyhow!("invalid glob '{}': {}", glob, e))
}

/// Score a fuzzy path match (higher is better; `None` means no match).
/// Supports multi-token substring matching as well as ordered subsequence matching.
pub(super) fn fuzzy_path_score(pattern: &str, rel_path: &str, file_name: &str) -> Option<i64> {
    let pat_lower = pattern.trim().to_ascii_lowercase();
    if pat_lower.is_empty() {
        return None;
    }
    let rel_lower = rel_path.to_ascii_lowercase();
    let name_lower = file_name.to_ascii_lowercase();

    // 1. Exact filename or full-path substring
    if name_lower == pat_lower {
        return Some(10_000 - rel_lower.len() as i64);
    }
    if name_lower.contains(&pat_lower) {
        return Some(6_000 - rel_lower.len() as i64);
    }
    if rel_lower.contains(&pat_lower) {
        return Some(4_000 - rel_lower.len() as i64);
    }

    // 2. Multi-token all-contained match (e.g. "mcp tools exec")
    let tokens: Vec<&str> = pat_lower.split_whitespace().collect();
    if tokens.len() > 1 && tokens.iter().all(|t| rel_lower.contains(t)) {
        let name_hits = tokens.iter().filter(|t| name_lower.contains(*t)).count() as i64;
        return Some(3_000 + name_hits * 300 - rel_lower.len() as i64);
    }

    // 3. Ordered character subsequence match across rel_path
    let mut pat_chars = pat_lower.chars().filter(|c| !c.is_whitespace()).peekable();
    let mut consecutive = 0i64;
    let mut score = 1_000i64;
    let mut prev_matched = false;
    for ch in rel_lower.chars() {
        if let Some(&target) = pat_chars.peek() {
            if ch == target {
                pat_chars.next();
                if prev_matched {
                    consecutive += 1;
                    score += consecutive * 15;
                } else {
                    consecutive = 1;
                }
                prev_matched = true;
                continue;
            }
        }
        prev_matched = false;
    }
    if pat_chars.peek().is_none() {
        Some(score - rel_lower.len() as i64)
    } else {
        None
    }
}

pub(in crate::mcp::tools) async fn tool_fs_batch_search(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    const SMART_OUTPUT_BYTES: usize = 32 * 1024;
    let ws = workspace_arg(args).to_string();
    let queries_val = args
        .get("queries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'queries'"))?;
    if queries_val.is_empty() {
        bail!("'queries' must contain at least 1 query");
    }
    if queries_val.len() > 20 {
        bail!("BATCH_LIMIT_EXCEEDED: 'queries' supports at most 20 queries per call");
    }

    struct SearchSpec {
        idx: usize,
        kind: String,
        pattern: String,
        root: PathBuf,
        abs_path: PathBuf,
    }

    #[derive(Clone)]
    struct WalkedEntry {
        abs_path: PathBuf,
        rel_path: String,
        file_name: String,
        is_dir: bool,
        size_bytes: u64,
    }

    let mut specs = Vec::with_capacity(queries_val.len());
    {
        let cfg = state.config.read().await;
        for (idx, qv) in queries_val.iter().enumerate() {
            let Some(obj) = qv.as_object() else {
                bail!("query[{}] must be an object", idx);
            };
            let kind = obj
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("literal")
                .to_ascii_lowercase();
            let pattern = obj
                .get("pattern")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("query[{}] missing 'pattern'", idx))?
                .to_string();
            let rel = obj.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let resolved = resolve_workspace_path(&cfg, &ws, rel, false)?;
            specs.push(SearchSpec {
                idx,
                kind,
                pattern,
                root: resolved.root,
                abs_path: resolved.abs_path,
            });
        }
    }

    // Deduplicate directory walks across all queries targeting the same (root, abs_path)
    let mut unique_dirs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for spec in &specs {
        let key = (spec.root.clone(), spec.abs_path.clone());
        if !unique_dirs.contains(&key) {
            unique_dirs.push(key);
        }
    }

    let walk_cache: Arc<HashMap<(PathBuf, PathBuf), Arc<Vec<WalkedEntry>>>> =
        tokio::task::spawn_blocking(move || {
            let mut map = HashMap::with_capacity(unique_dirs.len());
            for (root, abs_path) in unique_dirs {
                let mut builder = WalkBuilder::new(&abs_path);
                builder
                    .hidden(false)
                    .git_ignore(true)
                    .add_custom_ignore_filename(".mcpignore");
                let mut entries = Vec::new();
                for entry in builder.build().flatten() {
                    let p = entry.path();
                    if p == abs_path {
                        continue;
                    }
                    let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    let is_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
                    if !is_dir && !is_file {
                        continue;
                    }
                    if is_mcpignored(&root, p, is_dir) {
                        continue;
                    }
                    let rel_path = p
                        .strip_prefix(&root)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let file_name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    let size_bytes = if is_file {
                        entry.metadata().map(|m| m.len()).unwrap_or(0)
                    } else {
                        0
                    };
                    entries.push(WalkedEntry {
                        abs_path: p.to_path_buf(),
                        rel_path,
                        file_name,
                        is_dir,
                        size_bytes,
                    });
                }
                map.insert((root, abs_path), Arc::new(entries));
            }
            Arc::new(map)
        })
        .await?;

    // Shared lazy text-file cache so multiple literal/regex queries read each file at most once
    let text_cache: Arc<Mutex<HashMap<PathBuf, Option<Arc<String>>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    let mut handles = Vec::with_capacity(specs.len());
    for spec in specs {
        let entries = walk_cache
            .get(&(spec.root.clone(), spec.abs_path.clone()))
            .cloned()
            .unwrap_or_else(|| Arc::new(Vec::new()));
        let text_cache = Arc::clone(&text_cache);
        handles.push(tokio::task::spawn_blocking(move || -> (usize, String) {
            let header = format!(
                "### Query #{} [{}] `{}`\n",
                spec.idx + 1,
                spec.kind,
                spec.pattern
            );

            let mut hits = Vec::new();
            match spec.kind.as_str() {
                "glob" => {
                    let re = match glob_to_regex(&spec.pattern) {
                        Ok(r) => r,
                        Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                    };
                    for entry in entries.iter() {
                        if re.is_match(&entry.rel_path) || re.is_match(&entry.file_name) {
                            hits.push(if entry.is_dir {
                                format!("{}/", entry.rel_path)
                            } else {
                                entry.rel_path.clone()
                            });
                            if hits.len() >= 60 {
                                break;
                            }
                        }
                    }
                }
                "fuzzy" => {
                    let mut scored: Vec<(i64, String)> = Vec::new();
                    for entry in entries.iter() {
                        if let Some(score) =
                            fuzzy_path_score(&spec.pattern, &entry.rel_path, &entry.file_name)
                        {
                            let display = if entry.is_dir {
                                format!("{}/", entry.rel_path)
                            } else {
                                entry.rel_path.clone()
                            };
                            scored.push((score, display));
                        }
                    }
                    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                    scored.truncate(60);
                    hits.extend(scored.into_iter().map(|(_, p)| p));
                }
                "regex" | "literal" => {
                    let re_opt = if spec.kind == "regex" {
                        match Regex::new(&spec.pattern) {
                            Ok(r) => Some(r),
                            Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                        }
                    } else {
                        None
                    };
                    for entry in entries.iter() {
                        if entry.is_dir || entry.size_bytes > 2 * 1024 * 1024 {
                            continue;
                        }
                        let content_opt = {
                            let guard = text_cache.lock().unwrap_or_else(|e| e.into_inner());
                            guard.get(&entry.abs_path).cloned()
                        };
                        let content = match content_opt {
                            Some(Some(c)) => c,
                            Some(None) => continue,
                            None => {
                                let loaded = std::fs::read_to_string(&entry.abs_path)
                                    .ok()
                                    .map(Arc::new);
                                let mut guard =
                                    text_cache.lock().unwrap_or_else(|e| e.into_inner());
                                guard.insert(entry.abs_path.clone(), loaded.clone());
                                match loaded {
                                    Some(c) => c,
                                    None => continue,
                                }
                            }
                        };
                        for (i, line) in content.lines().enumerate() {
                            let matched = match &re_opt {
                                Some(r) => r.is_match(line),
                                None => line.contains(&spec.pattern),
                            };
                            if matched {
                                hits.push(format!("{}:{}: {}", entry.rel_path, i + 1, line.trim()));
                                if hits.len() >= 40 {
                                    break;
                                }
                            }
                        }
                        if hits.len() >= 40 {
                            break;
                        }
                    }
                }
                other => {
                    return (
                        spec.idx,
                        format!(
                            "{}ERROR: unsupported kind '{}' (use literal|regex|glob|fuzzy)\n",
                            header, other
                        ),
                    );
                }
            }

            if hits.is_empty() {
                (spec.idx, format!("{}(no matches)\n", header))
            } else {
                (spec.idx, format!("{}{}\n", header, hits.join("\n")))
            }
        }));
    }

    let mut sections = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            sections.push(item);
        }
    }
    sections.sort_by_key(|(i, _)| *i);
    let combined = sections
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n");

    Ok(format_bounded_output(
        &combined,
        SMART_OUTPUT_BYTES,
        &state.logs_dir(),
        "batch_search",
    ))
}

pub(in crate::mcp::tools) async fn tool_fs_quick_outline(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let paths_val = args
        .get("paths")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'paths'"))?;
    if paths_val.is_empty() {
        bail!("'paths' must contain at least 1 path");
    }
    if paths_val.len() > 40 {
        bail!("BATCH_LIMIT_EXCEEDED: 'paths' supports at most 40 files per call");
    }

    let mut resolved_list = Vec::with_capacity(paths_val.len());
    {
        let cfg = state.config.read().await;
        for item in paths_val {
            if let Some(rel) = item.as_str() {
                resolved_list.push((
                    rel.to_string(),
                    resolve_workspace_path(&cfg, ws, rel, false),
                ));
            }
        }
    }

    let out = tokio::task::spawn_blocking(move || -> String {
        use std::sync::OnceLock;
        static RUST_RE: OnceLock<Regex> = OnceLock::new();
        static TS_RE: OnceLock<Regex> = OnceLock::new();
        static PY_RE: OnceLock<Regex> = OnceLock::new();
        static GO_RE: OnceLock<Regex> = OnceLock::new();
        static JAVA_RE: OnceLock<Regex> = OnceLock::new();
        static MD_RE: OnceLock<Regex> = OnceLock::new();

        let rust_re = RUST_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|struct|enum|trait|impl|mod|const|type)\s+[A-Za-z_][A-Za-z0-9_<>:]*").unwrap()
        });
        let ts_re = TS_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function|class|interface|type|enum|const\s+[A-Za-z_][A-Za-z0-9_]*\s*=\s*(?:async\s*)?\()").unwrap()
        });
        let py_re = PY_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:async\s+)?(?:def|class)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let go_re = GO_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:func\s+(?:\([^)]+\)\s*)?[A-Za-z_][A-Za-z0-9_]*|type\s+[A-Za-z_][A-Za-z0-9_]*\s+(?:struct|interface))").unwrap()
        });
        let java_re = JAVA_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:public|private|protected)?\s*(?:static\s+)?(?:final\s+)?(?:abstract\s+)?(?:class|interface|enum|record)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let md_re = MD_RE.get_or_init(|| Regex::new(r"^#{1,6}\s+.+").unwrap());

        let mut buf = String::new();
        for (rel_raw, res) in resolved_list {
            match res {
                Ok(r) => {
                    let ext = r
                        .abs_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let Ok(content) = std::fs::read_to_string(&r.abs_path) else {
                        buf.push_str(&format!("## {} [unreadable]\n\n", r.rel_path));
                        continue;
                    };
                    let total_lines = content.lines().count();
                    let mut syms = Vec::new();
                    for (idx, line) in content.lines().enumerate() {
                        let matched = match ext.as_str() {
                            "rs" => rust_re.is_match(line),
                            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => ts_re.is_match(line),
                            "py" => py_re.is_match(line),
                            "go" => go_re.is_match(line),
                            "java" | "kt" => java_re.is_match(line),
                            "md" | "markdown" => md_re.is_match(line),
                            _ => rust_re.is_match(line) || ts_re.is_match(line) || py_re.is_match(line) || md_re.is_match(line),
                        };
                        if matched {
                            let snippet = line.trim();
                            let short = if snippet.len() > 100 {
                                let mut c = 100;
                                while c > 0 && !snippet.is_char_boundary(c) {
                                    c -= 1;
                                }
                                format!("{}...", &snippet[..c])
                            } else {
                                snippet.to_string()
                            };
                            syms.push(format!("  L{}: {}", idx + 1, short));
                            if syms.len() >= 120 {
                                syms.push("  ... (outline truncated at 120 items)".to_string());
                                break;
                            }
                        }
                    }
                    buf.push_str(&format!("## {} ({} lines)\n", r.rel_path, total_lines));
                    if syms.is_empty() {
                        buf.push_str("  (no top-level symbols matched)\n\n");
                    } else {
                        buf.push_str(&syms.join("\n"));
                        buf.push_str("\n\n");
                    }
                }
                Err(e) => {
                    buf.push_str(&format!("## {} [ERROR: {}]\n\n", rel_raw, e));
                }
            }
        }
        buf
    })
    .await?;

    Ok(out)
}

pub(in crate::mcp::tools) async fn tool_fs_find_files(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let query = arg_str(args, "query")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: query"))?;
    let ext = arg_str(args, "ext")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(crate::fast_find::DEFAULT_FIND_LIMIT)
        .clamp(1, crate::fast_find::MAX_FIND_LIMIT);

    let cfg = state.config.read().await.clone();
    let resolved = resolve_workspace_path(&cfg, ws, rel, false)?;
    let result = crate::fast_find::fast_find_files(crate::fast_find::FastFindOptions {
        workspace_root: resolved.root,
        search_dir: resolved.abs_path,
        query: query.to_string(),
        ext,
        limit,
        force_walk: false,
    })
    .await?;

    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "files[{}](backend={},ms={},truncated={}):",
            result.entries.len(),
            result.backend,
            result.elapsed_ms,
            result.truncated
        )];
        for e in &result.entries {
            if e.is_dir {
                lines.push(format!("{}/", e.path));
            } else {
                lines.push(e.path.clone());
            }
        }
        return Ok(lines.join("\n"));
    }

    Ok(serde_json::to_string_pretty(&result)?)
}

pub(in crate::mcp::tools) async fn tool_search_start(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern = arg_str(args, "pattern")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let max_results = arg_u64(args, "max_results").map(|v| v as usize);
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let page = state
        .search_pool
        .start_search(
            ws.to_string(),
            resolved.abs_path,
            pattern.to_string(),
            max_results,
            page_size,
        )
        .await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

pub(in crate::mcp::tools) async fn tool_search_next(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    if let Some(owner_ws) = state.search_pool.get_session_workspace(search_id).await {
        check_workspace_access(&client.allowed_workspaces, &owner_ws)?;
    }
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let page = state.search_pool.next_page(search_id, page_size).await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

pub(in crate::mcp::tools) async fn tool_search_stop(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    if let Some(owner_ws) = state.search_pool.get_session_workspace(search_id).await {
        check_workspace_access(&client.allowed_workspaces, &owner_ws)?;
    }
    let stopped = state.search_pool.stop_search(search_id).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "search_id": search_id,
        "stopped": stopped
    }))?)
}
