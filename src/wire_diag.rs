use chrono::{DateTime, Utc};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Non-content wire shape snapshot captured for a single `/mcp` request.
/// Strictly excludes prompts, tool arguments, response bodies, cookies, and auth tokens.
#[derive(Debug, Clone, Serialize)]
pub struct WireDiagCapture {
    pub captured_at: DateTime<Utc>,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
    pub header_names: Vec<String>,
    pub has_mcp_session_id: bool,
    pub request_content_type: Option<String>,
    pub response_content_type: Option<String>,
    pub request_content_length: Option<u64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireDiagStatus {
    pub armed: bool,
    pub armed_at: Option<DateTime<Utc>>,
    pub note: Option<String>,
    pub last_capture: Option<WireDiagCapture>,
}

#[derive(Default)]
struct WireDiagInner {
    armed_at: Option<DateTime<Utc>>,
    note: Option<String>,
    last_capture: Option<WireDiagCapture>,
}

/// Default-off one-shot wire diagnostic sentinel.
/// Fast path when disarmed is a single relaxed atomic load (zero lock contention).
pub struct WireDiagnosticSentinel {
    armed: AtomicBool,
    inner: Mutex<WireDiagInner>,
}

impl WireDiagnosticSentinel {
    pub fn new() -> Self {
        Self {
            armed: AtomicBool::new(false),
            inner: Mutex::new(WireDiagInner::default()),
        }
    }

    pub fn arm(&self, note: Option<String>) -> WireDiagStatus {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.armed_at = Some(Utc::now());
        guard.note = note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        self.armed.store(true, Ordering::Release);
        WireDiagStatus {
            armed: true,
            armed_at: guard.armed_at,
            note: guard.note.clone(),
            last_capture: guard.last_capture.clone(),
        }
    }

    pub fn disarm(&self, clear_capture: bool) -> WireDiagStatus {
        self.armed.store(false, Ordering::Release);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.armed_at = None;
        guard.note = None;
        if clear_capture {
            guard.last_capture = None;
        }
        WireDiagStatus {
            armed: false,
            armed_at: None,
            note: None,
            last_capture: guard.last_capture.clone(),
        }
    }

    pub fn status(&self) -> WireDiagStatus {
        let armed = self.armed.load(Ordering::Acquire);
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        WireDiagStatus {
            armed,
            armed_at: guard.armed_at,
            note: guard.note.clone(),
            last_capture: guard.last_capture.clone(),
        }
    }

    /// Atomically claim the single armed capture slot and auto-disarm.
    /// Returns `Some(note)` for the winning request, `None` for all others.
    pub fn try_claim_capture(&self) -> Option<Option<String>> {
        if !self.armed.load(Ordering::Relaxed) {
            return None;
        }
        if self
            .armed
            .compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.armed_at = None;
            let note = guard.note.take();
            Some(note)
        } else {
            None
        }
    }

    pub fn record_capture(&self, capture: WireDiagCapture) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_capture = Some(capture);
    }
}

impl Default for WireDiagnosticSentinel {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wire_diag_default_off_and_one_shot_auto_disarm() {
        let sentinel = WireDiagnosticSentinel::new();
        assert!(!sentinel.status().armed);
        assert!(sentinel.try_claim_capture().is_none());

        let st = sentinel.arm(Some("check tunnel handshake".to_string()));
        assert!(st.armed);
        assert_eq!(st.note.as_deref(), Some("check tunnel handshake"));

        // First request claims and auto-disarms
        let claimed = sentinel.try_claim_capture();
        assert_eq!(claimed, Some(Some("check tunnel handshake".to_string())));
        assert!(!sentinel.status().armed);

        // Second request gets nothing
        assert!(sentinel.try_claim_capture().is_none());

        sentinel.record_capture(WireDiagCapture {
            captured_at: Utc::now(),
            method: "POST".to_string(),
            path: "/mcp".to_string(),
            status: 200,
            duration_ms: 14,
            header_names: vec!["accept".to_string(), "content-type".to_string()],
            has_mcp_session_id: true,
            request_content_type: Some("application/json".to_string()),
            response_content_type: Some("text/event-stream".to_string()),
            request_content_length: Some(128),
            note: Some("check tunnel handshake".to_string()),
        });

        let after = sentinel.status();
        assert!(!after.armed);
        assert!(after.last_capture.is_some());
        assert_eq!(after.last_capture.unwrap().status, 200);

        let cleared = sentinel.disarm(true);
        assert!(cleared.last_capture.is_none());
    }
}
