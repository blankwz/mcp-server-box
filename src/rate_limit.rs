use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LOGIN_MAX_FAILURES: usize = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
const LOGIN_LOCKOUT: Duration = Duration::from_secs(15 * 60);
const MAX_TRACKED_KEYS: usize = 10_000;

struct LoginAttemptState {
    failures: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

pub struct RateLimiter {
    login_attempts: Mutex<HashMap<String, LoginAttemptState>>,
    token_hits: Mutex<HashMap<String, VecDeque<Instant>>>,
    /// Last accepted 30s TOTP time-step counter to prevent 90s-window code replay.
    last_totp_step: Mutex<u64>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            login_attempts: Mutex::new(HashMap::new()),
            token_hits: Mutex::new(HashMap::new()),
            last_totp_step: Mutex::new(0),
        }
    }

    /// Enforce single-use TOTP per 30s time-step (prevents replay within the ±30s tolerance window).
    pub fn consume_totp_step(&self, step: u64) -> bool {
        let mut last = self
            .last_totp_step
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if step <= *last {
            return false;
        }
        *last = step;
        true
    }

    /// Check if `ip` is currently locked out from admin login. Returns `Err(retry_after_secs)`.
    pub fn check_login_allowed(&self, ip: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self
            .login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(st) = map.get_mut(ip) {
            if let Some(until) = st.locked_until {
                if until > now {
                    return Err(until.duration_since(now).as_secs().max(1));
                }
                st.locked_until = None;
                st.failures.clear();
            }
        }
        Ok(())
    }

    /// Record a failed admin login attempt for `ip`. Returns `Some(lockout_secs)` if lockout triggered.
    pub fn record_login_failure(&self, ip: &str) -> Option<u64> {
        let now = Instant::now();
        let mut map = self
            .login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_TRACKED_KEYS && !map.contains_key(ip) {
            map.retain(|_, st| {
                st.locked_until.map(|u| u > now).unwrap_or(false)
                    || st
                        .failures
                        .back()
                        .map(|&f| now.duration_since(f) <= LOGIN_WINDOW)
                        .unwrap_or(false)
            });
            if map.len() >= MAX_TRACKED_KEYS {
                if let Some(evict_key) = map.keys().next().cloned() {
                    map.remove(&evict_key);
                }
            }
        }
        let st = map
            .entry(ip.to_string())
            .or_insert_with(|| LoginAttemptState {
                failures: VecDeque::new(),
                locked_until: None,
            });
        while let Some(&front) = st.failures.front() {
            if now.duration_since(front) > LOGIN_WINDOW {
                st.failures.pop_front();
            } else {
                break;
            }
        }
        st.failures.push_back(now);
        if st.failures.len() >= LOGIN_MAX_FAILURES {
            st.locked_until = Some(now + LOGIN_LOCKOUT);
            return Some(LOGIN_LOCKOUT.as_secs());
        }
        None
    }

    /// Clear login failure history on successful authentication.
    pub fn record_login_success(&self, ip: &str) {
        self.login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(ip);
    }

    /// Sliding-window per-token RPM limiter. `limit_rpm == 0` disables rate limiting.
    pub fn check_token_rpm(&self, token_name: &str, limit_rpm: u32) -> Result<(), u64> {
        if limit_rpm == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut map = self.token_hits.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_TRACKED_KEYS && !map.contains_key(token_name) {
            map.retain(|_, q| {
                q.back()
                    .map(|&t| now.duration_since(t) < window)
                    .unwrap_or(false)
            });
            if map.len() >= MAX_TRACKED_KEYS {
                if let Some(evict_key) = map.keys().next().cloned() {
                    map.remove(&evict_key);
                }
            }
        }
        let q = map.entry(token_name.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.duration_since(front) >= window {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= limit_rpm as usize {
            let retry = q
                .front()
                .map(|&f| {
                    window
                        .saturating_sub(now.duration_since(f))
                        .as_secs()
                        .max(1)
                })
                .unwrap_or(5);
            return Err(retry);
        }
        q.push_back(now);
        Ok(())
    }

    pub fn prune_expired(&self) {
        let now = Instant::now();
        {
            let mut map = self
                .login_attempts
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            map.retain(|_, st| {
                st.locked_until.map(|u| u > now).unwrap_or(false)
                    || st
                        .failures
                        .back()
                        .map(|&f| now.duration_since(f) <= LOGIN_WINDOW)
                        .unwrap_or(false)
            });
        }
        {
            let window = Duration::from_secs(60);
            let mut map = self.token_hits.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, q| {
                q.back()
                    .map(|&t| now.duration_since(t) < window)
                    .unwrap_or(false)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_lockout_after_five_failures_and_token_rpm() {
        let rl = RateLimiter::new();
        for _ in 0..4 {
            assert!(rl.record_login_failure("10.0.0.1").is_none());
            assert!(rl.check_login_allowed("10.0.0.1").is_ok());
        }
        assert!(rl.record_login_failure("10.0.0.1").is_some());
        assert!(rl.check_login_allowed("10.0.0.1").is_err());

        rl.record_login_success("10.0.0.1");
        assert!(rl.check_login_allowed("10.0.0.1").is_ok());

        // Token RPM = 2
        assert!(rl.check_token_rpm("tok1", 2).is_ok());
        assert!(rl.check_token_rpm("tok1", 2).is_ok());
        assert!(rl.check_token_rpm("tok1", 2).is_err());

        // TOTP replay protection
        assert!(rl.consume_totp_step(100));
        assert!(!rl.consume_totp_step(100));
        assert!(!rl.consume_totp_step(99));
        assert!(rl.consume_totp_step(101));
    }
}
