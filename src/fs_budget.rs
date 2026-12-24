use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const DEFAULT_WALK_TIMEOUT_SECS: u64 = 15;
pub const DEFAULT_MAX_WALK_ENTRIES: usize = 50_000;
pub const DEFAULT_MAX_WALK_DIRS: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TruncateReason {
    Timeout,
    EntryLimit,
    DirLimit,
    Cancelled,
}

impl TruncateReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            TruncateReason::Timeout => "timeout",
            TruncateReason::EntryLimit => "entry_limit",
            TruncateReason::DirLimit => "dir_limit",
            TruncateReason::Cancelled => "cancelled",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub struct FsWalkStats {
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncate_reason: Option<String>,
    pub scanned_entries: usize,
    pub scanned_dirs: usize,
    pub elapsed_ms: u64,
}

/// Hard safety budget for recursive filesystem traversals to prevent massive directory trees
/// (e.g. NTFS root, node_modules) from stalling the Tokio runtime or Web UI.
#[derive(Debug)]
pub struct FsWalkBudget {
    started: Instant,
    max_duration: Duration,
    max_entries: usize,
    max_dirs: usize,
    scanned_entries: usize,
    scanned_dirs: usize,
    reason: Option<TruncateReason>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl FsWalkBudget {
    pub fn default_budget(cancel_flag: Option<Arc<AtomicBool>>) -> Self {
        Self::new(
            Duration::from_secs(DEFAULT_WALK_TIMEOUT_SECS),
            DEFAULT_MAX_WALK_ENTRIES,
            DEFAULT_MAX_WALK_DIRS,
            cancel_flag,
        )
    }

    pub fn new(
        max_duration: Duration,
        max_entries: usize,
        max_dirs: usize,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Self {
        Self {
            started: Instant::now(),
            max_duration,
            max_entries: max_entries.max(1),
            max_dirs: max_dirs.max(1),
            scanned_entries: 0,
            scanned_dirs: 0,
            reason: None,
            cancel_flag,
        }
    }

    /// Record visiting one filesystem entry. Returns `true` if traversal may continue,
    /// or `false` if a budget ceiling or cancellation flag has been reached.
    pub fn record_entry(&mut self, is_dir: bool) -> bool {
        if self.reason.is_some() {
            return false;
        }
        if let Some(flag) = &self.cancel_flag {
            if flag.load(Ordering::Relaxed) {
                self.reason = Some(TruncateReason::Cancelled);
                return false;
            }
        }
        // Check deadline every 64 entries to avoid syscall overhead on every single item
        if (self.scanned_entries & 63) == 0 && self.started.elapsed() >= self.max_duration {
            self.reason = Some(TruncateReason::Timeout);
            return false;
        }
        if self.scanned_entries >= self.max_entries {
            self.reason = Some(TruncateReason::EntryLimit);
            return false;
        }
        if is_dir && self.scanned_dirs >= self.max_dirs {
            self.reason = Some(TruncateReason::DirLimit);
            return false;
        }
        self.scanned_entries += 1;
        if is_dir {
            self.scanned_dirs += 1;
        }
        true
    }

    #[allow(dead_code)]
    pub fn is_exhausted(&self) -> bool {
        self.reason.is_some()
    }

    pub fn truncate_reason(&self) -> Option<TruncateReason> {
        self.reason
    }

    pub fn scanned_entries(&self) -> usize {
        self.scanned_entries
    }

    pub fn scanned_dirs(&self) -> usize {
        self.scanned_dirs
    }

    #[allow(dead_code)]
    pub fn stats(&self) -> FsWalkStats {
        FsWalkStats {
            truncated: self.reason.is_some(),
            truncate_reason: self.reason.map(|r| r.as_str().to_string()),
            scanned_entries: self.scanned_entries,
            scanned_dirs: self.scanned_dirs,
            elapsed_ms: self.started.elapsed().as_millis() as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_on_entry_limit() {
        let mut b = FsWalkBudget::new(Duration::from_secs(10), 3, 10, None);
        assert!(b.record_entry(false));
        assert!(b.record_entry(false));
        assert!(b.record_entry(false));
        assert!(!b.record_entry(false));
        assert_eq!(b.truncate_reason(), Some(TruncateReason::EntryLimit));
        let st = b.stats();
        assert!(st.truncated);
        assert_eq!(st.truncate_reason.as_deref(), Some("entry_limit"));
        assert_eq!(st.scanned_entries, 3);
    }

    #[test]
    fn stops_on_dir_limit() {
        let mut b = FsWalkBudget::new(Duration::from_secs(10), 100, 2, None);
        assert!(b.record_entry(true));
        assert!(b.record_entry(false));
        assert!(b.record_entry(true));
        assert!(!b.record_entry(true));
        assert_eq!(b.truncate_reason(), Some(TruncateReason::DirLimit));
        assert_eq!(b.scanned_dirs(), 2);
    }

    #[test]
    fn stops_on_cancellation_flag() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut b = FsWalkBudget::new(Duration::from_secs(10), 100, 100, Some(Arc::clone(&cancel)));
        assert!(b.record_entry(false));
        cancel.store(true, Ordering::SeqCst);
        assert!(!b.record_entry(false));
        assert_eq!(b.truncate_reason(), Some(TruncateReason::Cancelled));
    }

    #[test]
    fn stops_on_timeout() {
        let mut b = FsWalkBudget::new(Duration::from_millis(0), 100, 100, None);
        assert!(!b.record_entry(false));
        assert_eq!(b.truncate_reason(), Some(TruncateReason::Timeout));
    }
}
