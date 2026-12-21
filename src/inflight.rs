use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

struct InflightEntry {
    id: String,
    tool_name: String,
    alias_of: Option<String>,
    client_name: String,
    workspace: String,
    args_summary: String,
    started_at: DateTime<Utc>,
    cancelling: bool,
    cancel_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InflightSnapshot {
    pub id: String,
    pub tool_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias_of: Option<String>,
    pub client_name: String,
    pub workspace: String,
    pub args_summary: String,
    pub started_at: String,
    pub elapsed_ms: i64,
    pub cancelling: bool,
    pub cancellable: bool,
}

pub struct InflightTracker {
    entries: Arc<Mutex<HashMap<String, InflightEntry>>>,
}

pub struct InflightGuard {
    id: String,
    entries: Arc<Mutex<HashMap<String, InflightEntry>>>,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.entries.lock() {
            map.remove(&self.id);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelOutcome {
    NotFound,
    Cancelled,
    AlreadyCancelling,
}

impl InflightTracker {
    pub fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register(
        &self,
        tool_name: &str,
        alias_of: Option<String>,
        client_name: &str,
        workspace: &str,
        args_summary: &str,
    ) -> (String, oneshot::Receiver<()>, InflightGuard) {
        let short = &uuid::Uuid::new_v4().simple().to_string()[..10];
        let id = format!("req_{}", short);
        let (tx, rx) = oneshot::channel();
        let bounded_args = crate::redaction::truncate_args_summary(args_summary);
        let entry = InflightEntry {
            id: id.clone(),
            tool_name: tool_name.to_string(),
            alias_of,
            client_name: client_name.to_string(),
            workspace: workspace.to_string(),
            args_summary: bounded_args,
            started_at: Utc::now(),
            cancelling: false,
            cancel_tx: Some(tx),
        };
        if let Ok(mut map) = self.entries.lock() {
            map.insert(id.clone(), entry);
        }
        let guard = InflightGuard {
            id: id.clone(),
            entries: Arc::clone(&self.entries),
        };
        (id, rx, guard)
    }

    pub fn list(&self) -> Vec<InflightSnapshot> {
        let now = Utc::now();
        let mut out = Vec::new();
        if let Ok(map) = self.entries.lock() {
            for e in map.values() {
                let elapsed_ms = (now - e.started_at).num_milliseconds().max(0);
                out.push(InflightSnapshot {
                    id: e.id.clone(),
                    tool_name: e.tool_name.clone(),
                    alias_of: e.alias_of.clone(),
                    client_name: e.client_name.clone(),
                    workspace: e.workspace.clone(),
                    args_summary: e.args_summary.clone(),
                    started_at: e.started_at.to_rfc3339(),
                    elapsed_ms,
                    cancelling: e.cancelling,
                    cancellable: e.cancel_tx.is_some(),
                });
            }
        }
        out.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        out
    }

    pub fn cancel(&self, id: &str) -> CancelOutcome {
        if let Ok(mut map) = self.entries.lock() {
            if let Some(entry) = map.get_mut(id) {
                if let Some(tx) = entry.cancel_tx.take() {
                    entry.cancelling = true;
                    let _ = tx.send(());
                    return CancelOutcome::Cancelled;
                }
                return CancelOutcome::AlreadyCancelling;
            }
        }
        CancelOutcome::NotFound
    }

    pub fn cancel_all(&self) -> usize {
        let mut count = 0;
        if let Ok(mut map) = self.entries.lock() {
            for entry in map.values_mut() {
                if let Some(tx) = entry.cancel_tx.take() {
                    entry.cancelling = true;
                    let _ = tx.send(());
                    count += 1;
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn registers_cancels_and_auto_drops() {
        let tracker = InflightTracker::new();
        let (id, rx, guard) = tracker.register(
            "shell_exec",
            None,
            "default",
            "mcp_server_box",
            "command=cargo test",
        );
        let list = tracker.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert!(list[0].cancellable);

        assert_eq!(tracker.cancel(&id), CancelOutcome::Cancelled);
        assert_eq!(tracker.cancel(&id), CancelOutcome::AlreadyCancelling);
        assert!(rx.await.is_ok());

        drop(guard);
        assert!(tracker.list().is_empty());
        assert_eq!(tracker.cancel(&id), CancelOutcome::NotFound);
    }
}
