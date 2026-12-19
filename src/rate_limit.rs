use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LOGIN_MAX_FAILURES: usize = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
const LOGIN_LOCKOUT: Duration = Duration::from_secs(15 * 60);

struct LoginAttemptState {
    failures: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

pub struct RateLimiter {
    login_attempts: Mutex<HashMap<String, LoginAttemptState>>,
    token_hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            login_attempts: Mutex::new(HashMap::new()),
            token_hits: Mutex::new(HashMap::new()),
        }
    }

    /// Check if `ip` is currently locked out from admin login. Returns `Err(retry_after_secs)`.
    pub fn check_login_allowed(&self, ip: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.login_attempts.lock().unwrap();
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
        let mut map = self.login_attempts.lock().unwrap();
        let st = map.entry(ip.to_string()).or_insert_with(|| LoginAttemptState {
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
        self.login_attempts.lock().unwrap().remove(ip);
    }

    /// Sliding-window per-token RPM limiter. `limit_rpm == 0` disables rate limiting.
    pub fn check_token_rpm(&self, token_name: &str, limit_rpm: u32) -> Result<(), u64> {
        if limit_rpm == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut map = self.token_hits.lock().unwrap();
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
                .map(|&f| window.saturating_sub(now.duration_since(f)).as_secs().max(1))
                .unwrap_or(5);
            return Err(retry);
        }
        q.push_back(now);
        Ok(())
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
    }
}
