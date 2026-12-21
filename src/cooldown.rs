use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CooldownScope {
    Model,
    Gateway,
}

#[derive(Debug, Clone, Serialize)]
pub struct CooldownStatus {
    pub scope: CooldownScope,
    pub key: String,
    pub reason: String,
    pub status_code: u16,
    pub remaining_secs: i64,
    pub until: String,
}

struct CooldownEntry {
    scope: CooldownScope,
    reason: String,
    status_code: u16,
    until: DateTime<Utc>,
}

/// Fine-grained cooldown tracker inspired by Gemini-Web2API:
/// - Model-level quota / overload (429 model quota, 503/529) cools down only that model.
/// - Gateway-level auth / global rate limit (401/403, global 429) cools down the whole gateway.
pub struct CooldownTracker {
    entries: Mutex<HashMap<String, CooldownEntry>>,
}

impl CooldownTracker {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn gateway_key(gateway: &str) -> String {
        format!("gateway:{}", gateway.trim().trim_end_matches('/'))
    }

    fn model_key(gateway: &str, model: &str) -> String {
        format!(
            "model:{}::{}",
            gateway.trim().trim_end_matches('/'),
            model.trim()
        )
    }

    /// Check whether a model call is currently blocked by either gateway-level or model-level cooldown.
    pub fn check_model(&self, gateway: &str, model: &str) -> Option<CooldownStatus> {
        let now = Utc::now();
        let mut map = self.entries.lock().ok()?;
        map.retain(|_, v| v.until > now);

        for key in [Self::gateway_key(gateway), Self::model_key(gateway, model)] {
            if let Some(entry) = map.get(&key) {
                let rem = (entry.until - now).num_seconds().max(1);
                return Some(CooldownStatus {
                    scope: entry.scope.clone(),
                    key,
                    reason: entry.reason.clone(),
                    status_code: entry.status_code,
                    remaining_secs: rem,
                    until: entry.until.to_rfc3339(),
                });
            }
        }
        None
    }

    /// Record an HTTP error from an upstream model gateway and apply tiered cooldown.
    pub fn record_http_error(&self, gateway: &str, model: &str, status_code: u16, body: &str) {
        let lower = body.to_ascii_lowercase();
        let (scope, key, secs, reason) = match status_code {
            401 | 403 => (
                CooldownScope::Gateway,
                Self::gateway_key(gateway),
                30,
                format!("HTTP {} auth/permission error", status_code),
            ),
            429 => {
                // Distinguish per-model quota/RPM limit vs global account/gateway rate limit
                let is_model_specific = lower.contains("model")
                    || lower.contains("quota")
                    || lower.contains("capacity")
                    || lower.contains("overloaded");
                if is_model_specific && !model.trim().is_empty() {
                    (
                        CooldownScope::Model,
                        Self::model_key(gateway, model),
                        60,
                        "HTTP 429 model quota/rate limit".to_string(),
                    )
                } else {
                    (
                        CooldownScope::Gateway,
                        Self::gateway_key(gateway),
                        25,
                        "HTTP 429 gateway rate limit".to_string(),
                    )
                }
            }
            503 | 529 if !model.trim().is_empty() => (
                CooldownScope::Model,
                Self::model_key(gateway, model),
                30,
                format!("HTTP {} model temporarily unavailable", status_code),
            ),
            _ => return,
        };

        if let Ok(mut map) = self.entries.lock() {
            map.insert(
                key,
                CooldownEntry {
                    scope,
                    reason,
                    status_code,
                    until: Utc::now() + Duration::seconds(secs),
                },
            );
        }
    }

    /// Clear both model-level and gateway-level cooldowns after a successful call.
    pub fn record_success(&self, gateway: &str, model: &str) {
        if let Ok(mut map) = self.entries.lock() {
            map.remove(&Self::model_key(gateway, model));
            map.remove(&Self::gateway_key(gateway));
        }
    }

    pub fn list_active(&self) -> Vec<CooldownStatus> {
        let now = Utc::now();
        let mut out = Vec::new();
        if let Ok(mut map) = self.entries.lock() {
            map.retain(|_, v| v.until > now);
            for (key, entry) in map.iter() {
                out.push(CooldownStatus {
                    scope: entry.scope.clone(),
                    key: key.clone(),
                    reason: entry.reason.clone(),
                    status_code: entry.status_code,
                    remaining_secs: (entry.until - now).num_seconds().max(1),
                    until: entry.until.to_rfc3339(),
                });
            }
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_quota_cools_only_target_model() {
        let tracker = CooldownTracker::new();
        tracker.record_http_error(
            "http://127.0.0.1:4141",
            "gpt-5",
            429,
            "model quota exceeded for gpt-5",
        );
        let hit = tracker
            .check_model("http://127.0.0.1:4141", "gpt-5")
            .expect("gpt-5 should be cooled down");
        assert_eq!(hit.scope, CooldownScope::Model);
        assert!(tracker
            .check_model("http://127.0.0.1:4141", "claude-sonnet")
            .is_none());
    }

    #[test]
    fn auth_error_cools_whole_gateway() {
        let tracker = CooldownTracker::new();
        tracker.record_http_error("http://127.0.0.1:4141", "gpt-5", 401, "invalid api key");
        let hit = tracker
            .check_model("http://127.0.0.1:4141", "claude-sonnet")
            .expect("gateway should be cooled down");
        assert_eq!(hit.scope, CooldownScope::Gateway);
    }
}
