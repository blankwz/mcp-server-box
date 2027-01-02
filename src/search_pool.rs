use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use ignore::WalkBuilder;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;

const MAX_ACTIVE_SEARCHES: usize = 10;
const MAX_MATCHES_PER_SESSION: usize = 2000;
const SEARCH_TTL_SECS: i64 = 600;

#[derive(Debug, Clone, Serialize)]
pub struct SearchMatchItem {
    pub file: String,
    pub line: usize,
    pub text: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub struct SearchSessionSummary {
    pub search_id: String,
    pub workspace: String,
    pub pattern: String,
    pub total_found: usize,
    pub returned_offset: usize,
    pub done: bool,
    pub cancelled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchPageResult {
    pub search_id: String,
    pub matches: Vec<SearchMatchItem>,
    pub total_found: usize,
    pub next_offset: usize,
    pub has_more: bool,
    pub done: bool,
    pub cancelled: bool,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncate_reason: Option<String>,
}

struct SearchSession {
    id: String,
    #[allow(dead_code)]
    workspace: String,
    #[allow(dead_code)]
    pattern: String,
    created_at: DateTime<Utc>,
    cancel_flag: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    truncated: Arc<AtomicBool>,
    truncate_reason: Arc<Mutex<Option<String>>>,
    matches: Arc<Mutex<Vec<SearchMatchItem>>>,
    returned_offset: Mutex<usize>,
}

pub struct SearchSessionPool {
    sessions: RwLock<HashMap<String, Arc<SearchSession>>>,
}

impl SearchSessionPool {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    pub async fn reap_expired(&self) {
        let now = Utc::now();
        let mut map = self.sessions.write().await;
        map.retain(|_, s| {
            let keep = (now - s.created_at).num_seconds() < SEARCH_TTL_SECS;
            if !keep {
                s.cancel_flag.store(true, Ordering::SeqCst);
            }
            keep
        });
    }

    pub async fn clear_all(&self) -> usize {
        let mut map = self.sessions.write().await;
        let count = map.len();
        for s in map.values() {
            s.cancel_flag.store(true, Ordering::SeqCst);
        }
        map.clear();
        count
    }

    pub async fn start_search(
        &self,
        workspace: String,
        workspace_root: PathBuf,
        root_dir: PathBuf,
        pattern: String,
        max_results: Option<usize>,
        initial_page_size: usize,
    ) -> Result<SearchPageResult> {
        self.reap_expired().await;
        if self.sessions.read().await.len() >= MAX_ACTIVE_SEARCHES {
            bail!(
                "SEARCH_LIMIT_REACHED: maximum active search sessions ({}) reached; stop old searches via search_stop",
                MAX_ACTIVE_SEARCHES
            );
        }

        let regex = Regex::new(&pattern).map_err(|e| anyhow!("invalid regex pattern: {}", e))?;
        let cap = max_results
            .unwrap_or(MAX_MATCHES_PER_SESSION)
            .clamp(1, MAX_MATCHES_PER_SESSION);
        let id = format!("srch_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let truncated = Arc::new(AtomicBool::new(false));
        let truncate_reason = Arc::new(Mutex::new(None::<String>));
        let matches = Arc::new(Mutex::new(Vec::<SearchMatchItem>::new()));

        let session = Arc::new(SearchSession {
            id: id.clone(),
            workspace,
            pattern: pattern.clone(),
            created_at: Utc::now(),
            cancel_flag: Arc::clone(&cancel_flag),
            done: Arc::clone(&done),
            truncated: Arc::clone(&truncated),
            truncate_reason: Arc::clone(&truncate_reason),
            matches: Arc::clone(&matches),
            returned_offset: Mutex::new(0),
        });

        self.sessions
            .write()
            .await
            .insert(id.clone(), Arc::clone(&session));

        let root_clone = root_dir.clone();
        let ws_root_clone = dunce::canonicalize(&workspace_root).unwrap_or(workspace_root);
        tokio::task::spawn_blocking(move || {
            let mut budget =
                crate::fs_budget::FsWalkBudget::default_budget(Some(Arc::clone(&cancel_flag)));
            let mut builder = WalkBuilder::new(&root_clone);
            builder
                .hidden(false)
                .git_ignore(true)
                .add_custom_ignore_filename(".mcpignore");
            for entry in builder.build().flatten() {
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if !budget.record_entry(is_dir) {
                    truncated.store(true, Ordering::SeqCst);
                    if let Some(reason) = budget.truncate_reason() {
                        *truncate_reason.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(reason.as_str().to_string());
                    }
                    break;
                }
                let path = entry.path();
                if crate::security::is_mcpignored(&ws_root_clone, path, is_dir) {
                    continue;
                }
                if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    continue;
                }
                // Defend against symlinks escaping workspace root
                if let Ok(canon) = dunce::canonicalize(path) {
                    if !canon.starts_with(&ws_root_clone)
                        || crate::security::is_server_secret_path(&canon)
                    {
                        continue;
                    }
                } else {
                    continue;
                }
                if let Ok(meta) = path.metadata() {
                    if meta.len() > 2 * 1024 * 1024 {
                        continue;
                    }
                }
                let Ok(content) = std::fs::read_to_string(path) else {
                    continue;
                };
                let rel = path
                    .strip_prefix(&root_clone)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");

                for (idx, line) in content.lines().enumerate() {
                    if cancel_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if regex.is_match(line) {
                        let snippet: String = line.trim().chars().take(240).collect();
                        let mut guard = matches.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.len() >= cap {
                            truncated.store(true, Ordering::SeqCst);
                            cancel_flag.store(true, Ordering::SeqCst);
                            break;
                        }
                        guard.push(SearchMatchItem {
                            file: rel.clone(),
                            line: idx + 1,
                            text: snippet,
                        });
                    }
                }
            }
            done.store(true, Ordering::SeqCst);
        });

        // Give the background walker a brief window (up to 250ms) to populate first page
        for _ in 0..10 {
            if session.done.load(Ordering::Acquire)
                || session
                    .matches
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .len()
                    >= initial_page_size
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        self.next_page(&id, initial_page_size).await
    }

    pub async fn next_page(&self, search_id: &str, page_size: usize) -> Result<SearchPageResult> {
        let session = self
            .sessions
            .read()
            .await
            .get(search_id)
            .cloned()
            .ok_or_else(|| anyhow!("search session '{}' not found", search_id))?;

        let limit = page_size.clamp(1, 200);
        let mut offset_guard = session
            .returned_offset
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let all = session.matches.lock().unwrap_or_else(|e| e.into_inner());
        let total_found = all.len();
        let start = (*offset_guard).min(total_found);
        let end = (start + limit).min(total_found);
        let page = all[start..end].to_vec();
        *offset_guard = end;
        let done = session.done.load(Ordering::Acquire);
        let cancelled = session.cancel_flag.load(Ordering::Acquire);
        let truncated = session.truncated.load(Ordering::Acquire);
        let truncate_reason = session
            .truncate_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let has_more = end < total_found || !done;

        Ok(SearchPageResult {
            search_id: session.id.clone(),
            matches: page,
            total_found,
            next_offset: end,
            has_more,
            done,
            cancelled,
            truncated,
            truncate_reason,
        })
    }

    pub async fn get_session_workspace(&self, search_id: &str) -> Option<String> {
        let map = self.sessions.read().await;
        map.get(search_id).map(|s| s.workspace.clone())
    }

    pub async fn stop_search(&self, search_id: &str) -> Result<bool> {
        let removed = self.sessions.write().await.remove(search_id);
        if let Some(s) = removed {
            s.cancel_flag.store(true, Ordering::SeqCst);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    #[allow(dead_code)]
    pub async fn list_sessions(&self) -> Vec<SearchSessionSummary> {
        self.reap_expired().await;
        let map = self.sessions.read().await;
        map.values()
            .map(|s| SearchSessionSummary {
                search_id: s.id.clone(),
                workspace: s.workspace.clone(),
                pattern: s.pattern.clone(),
                total_found: s.matches.lock().unwrap_or_else(|e| e.into_inner()).len(),
                returned_offset: *s.returned_offset.lock().unwrap_or_else(|e| e.into_inner()),
                done: s.done.load(Ordering::Acquire),
                cancelled: s.cancel_flag.load(Ordering::Acquire),
                created_at: s.created_at.to_rfc3339(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn paginated_search_and_stop() {
        let dir = tempfile::tempdir().unwrap();
        let content = (1..=30)
            .map(|i| format!("match_token line {}", i))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.path().join("sample.txt"), content).unwrap();

        let pool = SearchSessionPool::new();
        let p1 = pool
            .start_search(
                "test".to_string(),
                dir.path().to_path_buf(),
                dir.path().to_path_buf(),
                "match_token".to_string(),
                Some(100),
                10,
            )
            .await
            .unwrap();
        assert_eq!(p1.matches.len(), 10);
        assert_eq!(p1.next_offset, 10);

        let p2 = pool.next_page(&p1.search_id, 15).await.unwrap();
        assert_eq!(p2.matches.len(), 15);
        assert_eq!(p2.next_offset, 25);

        let stopped = pool.stop_search(&p1.search_id).await.unwrap();
        assert!(stopped);
        assert!(pool.list_sessions().await.is_empty());
    }
}
