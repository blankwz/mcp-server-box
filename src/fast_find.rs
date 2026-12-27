use crate::security::is_mcpignored;
use anyhow::Result;
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_FIND_LIMIT: usize = 100;
pub const MAX_FIND_LIMIT: usize = 500;
const INDEX_PROBE_TIMEOUT_MS: u64 = 350;
const INDEX_CMD_TIMEOUT_SECS: u64 = 3;
const EVERYTHING_HTTP_BACKOFF_SECS: u64 = 60;

static EVERYTHING_HTTP_DEAD_UNTIL: AtomicU64 = AtomicU64::new(0);

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn shared_everything_http_client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_millis(INDEX_PROBE_TIMEOUT_MS))
                .no_proxy()
                .build()
                .ok()
        })
        .as_ref()
}

#[derive(Debug, Clone)]
pub struct FastFindOptions {
    pub workspace_root: PathBuf,
    pub search_dir: PathBuf,
    pub query: String,
    pub ext: Option<String>,
    pub limit: usize,
    pub force_walk: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FastFindEntry {
    pub path: String,
    pub is_dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FastFindResult {
    /// Canonical backend name: `"everything"` | `"spotlight"` | `"walk"`
    pub backend: String,
    /// Specific backend implementation: `"everything_http"` | `"everything_cli"` | `"spotlight"` | `"walk"`
    pub backend_detail: String,
    pub total_returned: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncate_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned_entries: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned_dirs: Option<usize>,
    pub elapsed_ms: u64,
    pub entries: Vec<FastFindEntry>,
}

#[derive(Debug, Clone)]
pub struct FastFindProbe {
    pub backend: &'static str,
    pub detail: String,
    pub indexed: bool,
}

#[derive(Debug, Deserialize)]
struct EverythingHttpResponse {
    #[serde(default)]
    results: Vec<EverythingHttpItem>,
}

#[derive(Debug, Deserialize)]
struct EverythingHttpItem {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    size: Option<String>,
}

fn normalize_exts(ext_opt: Option<&str>) -> Vec<String> {
    ext_opt
        .unwrap_or("")
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn matches_ext(path: &Path, exts: &[String]) -> bool {
    if exts.is_empty() {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            exts.iter().any(|x| x == &lower)
        })
        .unwrap_or(false)
}

fn matches_query_tokens(rel_path: &str, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let hay = rel_path.to_ascii_lowercase();
    tokens.iter().all(|tok| hay.contains(tok.as_str()))
}

fn normalize_rel_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Strictly verify that a candidate path from an external OS index (Everything / Spotlight)
/// resides inside both `canon_search_dir` and `canon_workspace_root`, is not blocked by
/// `.mcpignore`, and matches the requested extension filter.
pub fn filter_and_normalize_candidate(
    canon_workspace_root: &Path,
    canon_search_dir: &Path,
    candidate: &Path,
    known_is_dir: Option<bool>,
    known_size: Option<u64>,
    exts: &[String],
) -> Option<FastFindEntry> {
    let canon = dunce::canonicalize(candidate).ok()?;
    if !canon.starts_with(canon_workspace_root) || !canon.starts_with(canon_search_dir) {
        return None;
    }
    if canon == canon_workspace_root {
        return None;
    }
    let meta = std::fs::metadata(&canon).ok();
    let is_dir = known_is_dir.unwrap_or_else(|| meta.as_ref().map(|m| m.is_dir()).unwrap_or(false));
    if !exts.is_empty() && (is_dir || !matches_ext(&canon, exts)) {
        return None;
    }
    if is_mcpignored(canon_workspace_root, &canon, is_dir) {
        return None;
    }
    let rel = canon.strip_prefix(canon_workspace_root).ok()?;
    let rel_str = normalize_rel_path(rel);
    if rel_str.is_empty() {
        return None;
    }
    let size_bytes = if is_dir {
        None
    } else {
        known_size.or_else(|| meta.as_ref().map(|m| m.len()))
    };
    Some(FastFindEntry {
        path: rel_str,
        is_dir,
        size_bytes,
    })
}

fn everything_http_base_url() -> String {
    std::env::var("MCP_BOX_EVERYTHING_HTTP_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8080".to_string())
}

#[cfg(target_os = "windows")]
fn find_everything_es_cli() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("MCP_BOX_EVERYTHING_ES") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join("es.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let mut fallbacks = vec![
        PathBuf::from(r"C:\Program Files\Everything\es.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Everything\es.exe"),
        PathBuf::from(r"C:\Program Files\Everything 1.5a\es.exe"),
    ];
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        fallbacks.push(PathBuf::from(&local_app).join("Everything").join("es.exe"));
    }
    fallbacks.into_iter().find(|p| p.is_file())
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
fn find_everything_es_cli() -> Option<PathBuf> {
    None
}

fn sanitize_everything_query_tokens(query: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for raw in query.split_whitespace() {
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            continue;
        }
        // Reject Everything boolean/prefix operators or CLI flag-like tokens so queries cannot break out of path:"..."
        if cleaned.starts_with('-')
            || cleaned.contains('"')
            || cleaned.contains('|')
            || cleaned.contains('<')
            || cleaned.contains('>')
            || cleaned.contains(':')
        {
            return None;
        }
        out.push(cleaned.to_string());
    }
    Some(out)
}

async fn try_everything_http(
    canon_ws: &Path,
    canon_dir: &Path,
    query: &str,
    exts: &[String],
    limit: usize,
) -> Option<(Vec<FastFindEntry>, bool)> {
    let base = everything_http_base_url();
    if !(base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost")) {
        return None;
    }
    let now_secs = unix_now_secs();
    if now_secs < EVERYTHING_HTTP_DEAD_UNTIL.load(Ordering::Relaxed) {
        return None;
    }
    let safe_tokens = sanitize_everything_query_tokens(query)?;
    let mut search_expr = format!("path:\"{}\"", canon_dir.display());
    for tok in &safe_tokens {
        search_expr.push(' ');
        search_expr.push_str(tok);
    }
    if !exts.is_empty() {
        search_expr.push_str(" ext:");
        search_expr.push_str(&exts.join(";"));
    }

    let fetch_count = (limit * 3).clamp(100, 1500);
    let mut req_url = url::Url::parse(&format!("{}/", base)).ok()?;
    req_url
        .query_pairs_mut()
        .append_pair("s", &search_expr)
        .append_pair("json", "1")
        .append_pair("path_column", "1")
        .append_pair("size_column", "1")
        .append_pair("count", &fetch_count.to_string());

    let client = shared_everything_http_client()?;
    let resp = match client.get(req_url).send().await {
        Ok(r) => r,
        Err(_) => {
            EVERYTHING_HTTP_DEAD_UNTIL
                .store(now_secs + EVERYTHING_HTTP_BACKOFF_SECS, Ordering::Relaxed);
            return None;
        }
    };
    if !resp.status().is_success() {
        return None;
    }
    let parsed: EverythingHttpResponse = resp.json().await.ok()?;

    let canon_ws_owned = canon_ws.to_path_buf();
    let canon_dir_owned = canon_dir.to_path_buf();
    let exts_owned = exts.to_vec();
    tokio::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut truncated = false;
        for item in parsed.results {
            if item.name.is_empty() {
                continue;
            }
            let full = if item.path.is_empty() {
                PathBuf::from(&item.name)
            } else {
                PathBuf::from(&item.path).join(&item.name)
            };
            let known_is_dir = Some(item.kind.eq_ignore_ascii_case("folder"));
            let known_size = item.size.as_deref().and_then(|s| s.parse::<u64>().ok());
            if let Some(entry) = filter_and_normalize_candidate(
                &canon_ws_owned,
                &canon_dir_owned,
                &full,
                known_is_dir,
                known_size,
                &exts_owned,
            ) {
                if seen.insert(entry.path.clone()) {
                    if entries.len() >= limit {
                        truncated = true;
                        break;
                    }
                    entries.push(entry);
                }
            }
        }
        (entries, truncated)
    })
    .await
    .ok()
}

#[cfg(target_os = "windows")]
async fn try_everything_cli(
    canon_ws: &Path,
    canon_dir: &Path,
    query: &str,
    exts: &[String],
    limit: usize,
) -> Option<(Vec<FastFindEntry>, bool)> {
    let es_bin = find_everything_es_cli()?;
    let safe_tokens = sanitize_everything_query_tokens(query)?;
    let fetch_count = (limit * 3).clamp(100, 1500);
    let mut cmd = tokio::process::Command::new(es_bin);
    cmd.arg("-n")
        .arg(fetch_count.to_string())
        .arg("-path")
        .arg(canon_dir.as_os_str());
    for token in &safe_tokens {
        cmd.arg(token);
    }
    if !exts.is_empty() {
        cmd.arg(format!("ext:{}", exts.join(";")));
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());

    let output = tokio::time::timeout(Duration::from_secs(INDEX_CMD_TIMEOUT_SECS), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout_bytes = output.stdout;
    let canon_ws_owned = canon_ws.to_path_buf();
    let canon_dir_owned = canon_dir.to_path_buf();
    let exts_owned = exts.to_vec();
    tokio::task::spawn_blocking(move || {
        let stdout = String::from_utf8_lossy(&stdout_bytes);
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut truncated = false;
        for line in stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(entry) = filter_and_normalize_candidate(
                &canon_ws_owned,
                &canon_dir_owned,
                Path::new(trimmed),
                None,
                None,
                &exts_owned,
            ) {
                if seen.insert(entry.path.clone()) {
                    if entries.len() >= limit {
                        truncated = true;
                        break;
                    }
                    entries.push(entry);
                }
            }
        }
        (entries, truncated)
    })
    .await
    .ok()
}

#[cfg(target_os = "macos")]
async fn try_spotlight(
    canon_ws: &Path,
    canon_dir: &Path,
    query: &str,
    exts: &[String],
    limit: usize,
) -> Option<(Vec<FastFindEntry>, bool)> {
    let q = query.trim();
    if q.is_empty() || q.starts_with('-') {
        return None;
    }
    let mut cmd = tokio::process::Command::new("mdfind");
    cmd.arg("-onlyin")
        .arg(canon_dir.as_os_str())
        .arg("-name")
        .arg(q)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let output = tokio::time::timeout(Duration::from_secs(INDEX_CMD_TIMEOUT_SECS), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout_bytes = output.stdout;
    let canon_ws_owned = canon_ws.to_path_buf();
    let canon_dir_owned = canon_dir.to_path_buf();
    let exts_owned = exts.to_vec();
    tokio::task::spawn_blocking(move || {
        let stdout = String::from_utf8_lossy(&stdout_bytes);
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut truncated = false;
        for line in stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(entry) = filter_and_normalize_candidate(
                &canon_ws_owned,
                &canon_dir_owned,
                Path::new(trimmed),
                None,
                None,
                &exts_owned,
            ) {
                if seen.insert(entry.path.clone()) {
                    if entries.len() >= limit {
                        truncated = true;
                        break;
                    }
                    entries.push(entry);
                }
            }
        }
        (entries, truncated)
    })
    .await
    .ok()
}

fn run_walk_fallback(
    canon_ws: &Path,
    canon_dir: &Path,
    query: &str,
    exts: &[String],
    limit: usize,
) -> (Vec<FastFindEntry>, bool, Option<String>, usize, usize) {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let mut builder = WalkBuilder::new(canon_dir);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .add_custom_ignore_filename(".mcpignore");

    let mut budget = crate::fs_budget::FsWalkBudget::default_budget(None);
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut truncate_reason: Option<String> = None;
    for res in builder.build().flatten() {
        let p = res.path();
        if p == canon_dir || p == canon_ws {
            continue;
        }
        let is_dir = res.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        if !budget.record_entry(is_dir) {
            truncated = true;
            truncate_reason = budget.truncate_reason().map(|r| r.as_str().to_string());
            break;
        }
        if !exts.is_empty() && (is_dir || !matches_ext(p, exts)) {
            continue;
        }
        let resolved_buf;
        let resolved_path: &Path = if res.path_is_symlink() {
            resolved_buf = match dunce::canonicalize(p) {
                Ok(c) => c,
                Err(_) => continue,
            };
            if !resolved_buf.starts_with(canon_ws) || !resolved_buf.starts_with(canon_dir) {
                continue;
            }
            &resolved_buf
        } else {
            p
        };
        if is_mcpignored(canon_ws, resolved_path, is_dir) {
            continue;
        }
        let rel = match resolved_path.strip_prefix(canon_ws) {
            Ok(r) => normalize_rel_path(r),
            Err(_) => continue,
        };
        if !matches_query_tokens(&rel, &tokens) {
            continue;
        }
        if entries.len() >= limit {
            truncated = true;
            truncate_reason = Some("result_limit".to_string());
            break;
        }
        let size_bytes = if is_dir {
            None
        } else {
            res.metadata().ok().map(|m| m.len())
        };
        entries.push(FastFindEntry {
            path: rel,
            is_dir,
            size_bytes,
        });
    }
    (
        entries,
        truncated,
        truncate_reason,
        budget.scanned_entries(),
        budget.scanned_dirs(),
    )
}

/// Execute fast filename search with 3-tier platform auto-fallback and strict workspace/.mcpignore guards.
pub async fn fast_find_files(opts: FastFindOptions) -> Result<FastFindResult> {
    let started = Instant::now();
    let canon_ws = dunce::canonicalize(&opts.workspace_root)?;
    let canon_dir = dunce::canonicalize(&opts.search_dir)?;
    let limit = opts.limit.clamp(1, MAX_FIND_LIMIT);
    let exts = normalize_exts(opts.ext.as_deref());
    let disable_index = opts.force_walk
        || std::env::var("MCP_BOX_DISABLE_FAST_FIND")
            .ok()
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

    if !disable_index {
        #[cfg(target_os = "windows")]
        {
            if let Some((entries, truncated)) =
                try_everything_http(&canon_ws, &canon_dir, &opts.query, &exts, limit).await
            {
                return Ok(FastFindResult {
                    backend: "everything".to_string(),
                    backend_detail: "everything_http".to_string(),
                    total_returned: entries.len(),
                    truncated,
                    truncate_reason: if truncated {
                        Some("result_limit".to_string())
                    } else {
                        None
                    },
                    scanned_entries: None,
                    scanned_dirs: None,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    entries,
                });
            }
            if let Some((entries, truncated)) =
                try_everything_cli(&canon_ws, &canon_dir, &opts.query, &exts, limit).await
            {
                return Ok(FastFindResult {
                    backend: "everything".to_string(),
                    backend_detail: "everything_cli".to_string(),
                    total_returned: entries.len(),
                    truncated,
                    truncate_reason: if truncated {
                        Some("result_limit".to_string())
                    } else {
                        None
                    },
                    scanned_entries: None,
                    scanned_dirs: None,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    entries,
                });
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Some((entries, truncated)) =
                try_spotlight(&canon_ws, &canon_dir, &opts.query, &exts, limit).await
            {
                return Ok(FastFindResult {
                    backend: "spotlight".to_string(),
                    backend_detail: "spotlight".to_string(),
                    total_returned: entries.len(),
                    truncated,
                    truncate_reason: if truncated {
                        Some("result_limit".to_string())
                    } else {
                        None
                    },
                    scanned_entries: None,
                    scanned_dirs: None,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    entries,
                });
            }
        }
    }

    let query_owned = opts.query.clone();
    let (entries, truncated, truncate_reason, scanned_entries, scanned_dirs) =
        tokio::task::spawn_blocking(move || {
            run_walk_fallback(&canon_ws, &canon_dir, &query_owned, &exts, limit)
        })
        .await?;

    Ok(FastFindResult {
        backend: "walk".to_string(),
        backend_detail: "walk".to_string(),
        total_returned: entries.len(),
        truncated,
        truncate_reason,
        scanned_entries: Some(scanned_entries),
        scanned_dirs: Some(scanned_dirs),
        elapsed_ms: started.elapsed().as_millis() as u64,
        entries,
    })
}

/// Probe which fast file search backend is currently available on this host (used by `doctor`).
pub async fn probe_fast_find_backend() -> FastFindProbe {
    #[cfg(target_os = "windows")]
    {
        let base = everything_http_base_url();
        if base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost") {
            if let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_millis(INDEX_PROBE_TIMEOUT_MS))
                .no_proxy()
                .build()
            {
                if let Ok(resp) = client
                    .get(format!("{}/?s=test&json=1&count=1", base))
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        return FastFindProbe {
                            backend: "everything",
                            detail: format!("Everything HTTP Server ready at {}", base),
                            indexed: true,
                        };
                    }
                }
            }
        }
        if let Some(es) = find_everything_es_cli() {
            return FastFindProbe {
                backend: "everything",
                detail: format!("Everything CLI (es.exe) ready at {}", es.display()),
                indexed: true,
            };
        }
        FastFindProbe {
            backend: "walk",
            detail:
                "Everything HTTP/es.exe not detected; using built-in ignore::WalkBuilder fallback"
                    .to_string(),
            indexed: false,
        }
    }

    #[cfg(target_os = "macos")]
    {
        if Path::new("/usr/bin/mdfind").is_file() {
            return FastFindProbe {
                backend: "spotlight",
                detail: "macOS Spotlight (mdfind) ready".to_string(),
                indexed: true,
            };
        }
        FastFindProbe {
            backend: "walk",
            detail: "mdfind not found; using built-in ignore::WalkBuilder fallback".to_string(),
            indexed: false,
        }
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        FastFindProbe {
            backend: "walk",
            detail: "using built-in ignore::WalkBuilder fast traversal".to_string(),
            indexed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_fast_find_walk_fallback_filters_mcpignore_and_ext() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::create_dir_all(dir.path().join("secret_dir")).unwrap();
        std::fs::write(dir.path().join(".mcpignore"), "*.secret\nsecret_dir/\n").unwrap();
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.path().join("src/main_test.txt"), "hello").unwrap();
        std::fs::write(dir.path().join("src/main.secret"), "blocked").unwrap();
        std::fs::write(dir.path().join("secret_dir/main.rs"), "blocked").unwrap();

        let res = fast_find_files(FastFindOptions {
            workspace_root: dir.path().to_path_buf(),
            search_dir: dir.path().to_path_buf(),
            query: "main".to_string(),
            ext: Some("rs".to_string()),
            limit: 50,
            force_walk: true,
        })
        .await
        .unwrap();

        assert_eq!(res.backend, "walk");
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].path, "src/main.rs");
    }

    #[test]
    fn test_candidate_filter_blocks_outside_workspace_and_mcpignore() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(ws.path().join(".mcpignore"), "*.key\n").unwrap();
        std::fs::write(ws.path().join("ok.rs"), "ok").unwrap();
        std::fs::write(ws.path().join("private.key"), "secret").unwrap();
        std::fs::write(outside.path().join("escape.rs"), "outside").unwrap();

        let canon_ws = dunce::canonicalize(ws.path()).unwrap();
        let ok = filter_and_normalize_candidate(
            &canon_ws,
            &canon_ws,
            &ws.path().join("ok.rs"),
            Some(false),
            None,
            &[],
        );
        assert!(ok.is_some());
        assert_eq!(ok.unwrap().path, "ok.rs");

        // .mcpignore blocked
        assert!(filter_and_normalize_candidate(
            &canon_ws,
            &canon_ws,
            &ws.path().join("private.key"),
            Some(false),
            None,
            &[],
        )
        .is_none());

        // Outside workspace blocked
        assert!(filter_and_normalize_candidate(
            &canon_ws,
            &canon_ws,
            &outside.path().join("escape.rs"),
            Some(false),
            None,
            &[],
        )
        .is_none());

        // Everything query sanitizer blocks CLI flags and search operator injection
        assert!(sanitize_everything_query_tokens("main rs").is_some());
        assert!(sanitize_everything_query_tokens("-export-csv out.csv").is_none());
        assert!(sanitize_everything_query_tokens("foo | c:\\windows").is_none());
        assert!(sanitize_everything_query_tokens("path:c:\\").is_none());
    }
}
