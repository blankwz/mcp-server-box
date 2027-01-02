use regex::{Regex, RegexSet};
use rmcp::model::{Content, RawContent};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionConfig {
    /// Master switch for outbound tool-output secret & PII redaction
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Mask common API keys, tokens, PEM private keys, and .env credential assignments
    #[serde(default = "default_true")]
    pub redact_secrets: bool,
    /// Mask personal identifiable information (emails, phone numbers, credit card numbers)
    #[serde(default)]
    pub redact_pii: bool,
    /// Optional user-defined regex patterns whose matches are replaced with `[REDACTED:CUSTOM]`
    #[serde(default)]
    pub custom_patterns: Vec<String>,
    /// Optional literal substrings that should never be redacted (e.g. test fixtures)
    #[serde(default)]
    pub allowlist: Vec<String>,
}

impl Default for RedactionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            redact_secrets: true,
            redact_pii: false,
            custom_patterns: vec![],
            allowlist: vec![],
        }
    }
}

struct BuiltinRule {
    tag: &'static str,
    regex: Regex,
    /// If true, keep capture group 1 (e.g. `API_KEY=`) and mask capture group 2
    keep_group1: bool,
}

fn secret_rules() -> &'static [BuiltinRule] {
    static RULES: OnceLock<Vec<BuiltinRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            BuiltinRule {
                tag: "PRIVATE_KEY",
                regex: Regex::new(
                    r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                )
                .unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "AWS_KEY",
                regex: Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "GITHUB_TOKEN",
                regex: Regex::new(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}\b|\bgithub_pat_[A-Za-z0-9_]{20,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "OPENAI_KEY",
                regex: Regex::new(r"\bsk-(?:proj-|ant-api\d+-)?[A-Za-z0-9_-]{20,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "SLACK_TOKEN",
                regex: Regex::new(r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "GOOGLE_API_KEY",
                regex: Regex::new(r"\bAIza[0-9A-Za-z_-]{35}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "MCP_TOKEN",
                regex: Regex::new(r"\bmcp_(?:live|sec|oat|rt)_[A-Za-z0-9_-]{12,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "JWT_TOKEN",
                regex: Regex::new(r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "STRIPE_KEY",
                regex: Regex::new(r"\b(?:sk|rk)_(?:live|test)_[0-9A-Za-z]{20,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "BEARER_TOKEN",
                regex: Regex::new(r"(?i)\b(Bearer\s+)([A-Za-z0-9._~+/=-]{20,})()").unwrap(),
                keep_group1: true,
            },
            BuiltinRule {
                tag: "DB_URI_CRED",
                regex: Regex::new(
                    r"(?i)\b((?:postgres|postgresql|mysql|mongodb(?:\+srv)?|redis|rediss|amqp|amqps)://[^:/\s]+:)([^@\s]{4,})(@)",
                )
                .unwrap(),
                keep_group1: true,
            },
            BuiltinRule {
                tag: "ENV_SECRET",
                regex: Regex::new(
                    r#"(?im)^(\s*(?:export\s+)?[A-Z0-9_]*(?:API_KEY|SECRET_KEY|ACCESS_KEY|PRIVATE_KEY|CLIENT_SECRET|AUTH_TOKEN|ACCESS_TOKEN|REFRESH_TOKEN|PASSWORD|PASSWD|DB_PASS)\s*[:=]\s*["']?)([^\s"'#\r\n]{8,})(["']?)"#,
                )
                .unwrap(),
                keep_group1: true,
            },
            BuiltinRule {
                tag: "TELEGRAM_BOT_TOKEN",
                regex: Regex::new(r"\b\d{8,10}:[A-Za-z0-9_-]{35}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "WEBHOOK_SECRET_URL",
                regex: Regex::new(
                    r"https://(?:discord(?:app)?\.com/api/webhooks/\d+/[A-Za-z0-9_-]+|hooks\.slack\.com/services/[A-Za-z0-9/_-]+|open\.feishu\.cn/open-apis/bot/v2/hook/[A-Za-z0-9_-]+|oapi\.dingtalk\.com/robot/send\?access_token=[A-Za-z0-9_-]+|qyapi\.weixin\.qq\.com/cgi-bin/webhook/send\?key=[A-Za-z0-9_-]+)",
                )
                .unwrap(),
                keep_group1: false,
            },
        ]
    })
}

fn pii_rules() -> &'static [BuiltinRule] {
    static RULES: OnceLock<Vec<BuiltinRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            BuiltinRule {
                tag: "EMAIL",
                regex: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "CREDIT_CARD",
                regex: Regex::new(r"\b(?:\d[ -]*?){13,16}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "PHONE",
                regex: Regex::new(r"\b(?:\+?86[- ]?)?1[3-9]\d{9}\b|\b(?:\+?1[-.\s]?)?\(?\d{3}\)?[-.\s]\d{3}[-.\s]\d{4}\b")
                    .unwrap(),
                keep_group1: false,
            },
        ]
    })
}

fn secret_regex_set() -> &'static RegexSet {
    static SET: OnceLock<RegexSet> = OnceLock::new();
    SET.get_or_init(|| RegexSet::new(secret_rules().iter().map(|r| r.regex.as_str())).unwrap())
}

fn pii_regex_set() -> &'static RegexSet {
    static SET: OnceLock<RegexSet> = OnceLock::new();
    SET.get_or_init(|| RegexSet::new(pii_rules().iter().map(|r| r.regex.as_str())).unwrap())
}

fn cached_custom_regex(pattern: &str) -> Option<Regex> {
    if pattern.len() > 512 {
        return None;
    }
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Regex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = map.get(pattern) {
        return cached.clone();
    }
    if map.len() >= 256 {
        map.clear();
    }
    let compiled = regex::RegexBuilder::new(pattern)
        .size_limit(2 * 1024 * 1024)
        .dfa_size_limit(2 * 1024 * 1024)
        .build()
        .ok();
    map.insert(pattern.to_string(), compiled.clone());
    compiled
}

fn is_allowlisted(matched: &str, allowlist: &[String]) -> bool {
    if matched.contains("[REDACTED:") {
        return true;
    }
    allowlist
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .any(|allow| matched.contains(allow))
}

fn apply_rule<'a>(
    input: &'a str,
    rule: &BuiltinRule,
    allowlist: &[String],
) -> (Cow<'a, str>, usize) {
    let mut hits = 0usize;
    let out = rule.regex.replace_all(input, |caps: &regex::Captures| {
        if rule.keep_group1 {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let secret = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if is_allowlisted(secret, allowlist) {
                return caps.get(0).map(|m| m.as_str()).unwrap_or("").to_string();
            }
            hits += 1;
            format!("{}[REDACTED:{}]{}", prefix, rule.tag, suffix)
        } else {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            if is_allowlisted(full, allowlist) {
                return full.to_string();
            }
            hits += 1;
            format!("[REDACTED:{}]", rule.tag)
        }
    });
    if hits == 0 {
        (Cow::Borrowed(input), 0)
    } else {
        (out, hits)
    }
}

/// Zero-copy fast redaction returning `Cow<'a, str>` so clean outputs allocate 0 bytes.
pub fn redact_text_cow<'a>(input: &'a str, cfg: &RedactionConfig) -> (Cow<'a, str>, usize) {
    if !cfg.enabled || input.is_empty() {
        return (Cow::Borrowed(input), 0);
    }

    let mut current: Cow<'a, str> = Cow::Borrowed(input);
    let mut total_hits = 0usize;

    if cfg.redact_secrets {
        let matches = secret_regex_set().matches(&current);
        if matches.matched_any() {
            let rules = secret_rules();
            for idx in matches.iter() {
                let (next, hits) = apply_rule(&current, &rules[idx], &cfg.allowlist);
                if hits > 0 {
                    current = Cow::Owned(next.into_owned());
                    total_hits += hits;
                }
            }
        }
    }

    if cfg.redact_pii {
        let matches = pii_regex_set().matches(&current);
        if matches.matched_any() {
            let rules = pii_rules();
            for idx in matches.iter() {
                let (next, hits) = apply_rule(&current, &rules[idx], &cfg.allowlist);
                if hits > 0 {
                    current = Cow::Owned(next.into_owned());
                    total_hits += hits;
                }
            }
        }
    }

    for pat in &cfg.custom_patterns {
        let trimmed = pat.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(re) = cached_custom_regex(trimmed) {
            if re.is_match(&current) {
                let custom = BuiltinRule {
                    tag: "CUSTOM",
                    regex: re,
                    keep_group1: false,
                };
                let (next, hits) = apply_rule(&current, &custom, &cfg.allowlist);
                if hits > 0 {
                    current = Cow::Owned(next.into_owned());
                    total_hits += hits;
                }
            }
        }
    }

    (current, total_hits)
}

/// Redact sensitive secrets / PII from outbound text according to `RedactionConfig`.
/// Returns `(redacted_text, hit_count)`.
pub fn redact_text(input: &str, cfg: &RedactionConfig) -> (String, usize) {
    let (cow, hits) = redact_text_cow(input, cfg);
    (cow.into_owned(), hits)
}

/// Redact all text items in an MCP `Content` slice in-place. Returns total redacted matches.
pub fn redact_contents(contents: &mut [Content], cfg: &RedactionConfig) -> usize {
    if !cfg.enabled {
        return 0;
    }
    let mut total = 0usize;
    for item in contents.iter_mut() {
        if let RawContent::Text(ref mut txt) = item.raw {
            let (redacted, hits) = redact_text_cow(&txt.text, cfg);
            if hits > 0 {
                txt.text = redacted.into_owned();
                total += hits;
            }
        }
    }
    total
}

pub const DEFAULT_AUDIT_STR_MAX_CHARS: usize = 1200;
pub const DEFAULT_AUDIT_TOTAL_MAX_BYTES: usize = 8192;

/// UTF-8 safe string truncation with original char/line count annotation for audit & live event logs.
pub fn truncate_str_for_audit(raw: &str, max_chars: usize) -> String {
    if raw.len() <= max_chars {
        return raw.to_string();
    }
    let total_chars = raw.chars().count();
    if total_chars <= max_chars {
        return raw.to_string();
    }
    let total_lines = raw.lines().count().max(1);
    let prefix: String = raw.chars().take(max_chars).collect();
    format!(
        "{}... [truncated: {} chars, {} lines]",
        prefix, total_chars, total_lines
    )
}

fn truncate_json_value_recursive(
    val: &serde_json::Value,
    max_str_chars: usize,
) -> serde_json::Value {
    match val {
        serde_json::Value::String(s) => {
            serde_json::Value::String(truncate_str_for_audit(s, max_str_chars))
        }
        serde_json::Value::Array(arr) => serde_json::Value::Array(
            arr.iter()
                .map(|v| truncate_json_value_recursive(v, max_str_chars))
                .collect(),
        ),
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), truncate_json_value_recursive(v, max_str_chars));
            }
            serde_json::Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Truncate an audit args summary (JSON or plain text) so individual strings stay <= 1200 chars
/// and the total serialized payload never exceeds 8 KB (UTF-8 safe).
pub fn truncate_args_summary(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let candidate = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let pruned = truncate_json_value_recursive(&val, DEFAULT_AUDIT_STR_MAX_CHARS);
            serde_json::to_string(&pruned)
                .unwrap_or_else(|_| truncate_str_for_audit(trimmed, DEFAULT_AUDIT_STR_MAX_CHARS))
        } else {
            truncate_str_for_audit(trimmed, DEFAULT_AUDIT_STR_MAX_CHARS)
        }
    } else {
        truncate_str_for_audit(trimmed, DEFAULT_AUDIT_STR_MAX_CHARS)
    };

    if candidate.len() <= DEFAULT_AUDIT_TOTAL_MAX_BYTES {
        return candidate;
    }
    let total_chars = raw.chars().count();
    let total_lines = raw.lines().count().max(1);
    let suffix = format!(
        "... [truncated: {} chars, {} lines]",
        total_chars, total_lines
    );
    let budget = DEFAULT_AUDIT_TOTAL_MAX_BYTES.saturating_sub(suffix.len());
    let mut end = 0usize;
    for (idx, ch) in candidate.char_indices() {
        if idx + ch.len_utf8() > budget {
            break;
        }
        end = idx + ch.len_utf8();
    }
    format!("{}{}", &candidate[..end], suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_secrets_and_env_lines() {
        let cfg = RedactionConfig::default();
        let sample = "AWS=AKIA1234567890ABCDEF\nOPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz123456\nDB_PASSWORD=super_secret_pw_99\n";
        let (out, hits) = redact_text(sample, &cfg);
        assert!(hits >= 3, "expected >=3 hits, got {}", hits);
        assert!(!out.contains("AKIA1234567890ABCDEF"));
        assert!(!out.contains("sk-proj-abcdefghijklmnopqrstuvwxyz123456"));
        assert!(!out.contains("super_secret_pw_99"));
        assert!(out.contains("DB_PASSWORD=[REDACTED:ENV_SECRET]"));
    }

    #[test]
    fn respects_allowlist_and_pii_toggle() {
        let cfg = RedactionConfig {
            redact_pii: true,
            allowlist: vec!["test@example.com".to_string()],
            ..Default::default()
        };
        let sample = "safe=test@example.com real=alice@corp.io";
        let (out, hits) = redact_text(sample, &cfg);
        assert_eq!(hits, 1);
        assert!(out.contains("test@example.com"));
        assert!(!out.contains("alice@corp.io"));
        assert!(out.contains("[REDACTED:EMAIL]"));
    }

    #[test]
    fn truncates_utf8_chinese_and_large_json_payloads_safely() {
        let long_cn = "中文测试内容\n".repeat(400);
        let out = truncate_str_for_audit(&long_cn, 1200);
        assert!(out.contains("[truncated:"));
        assert!(out.contains("lines]"));

        let mut big_obj = serde_json::Map::new();
        for i in 0..20 {
            big_obj.insert(
                format!("field_{}", i),
                serde_json::Value::String("甲乙丙丁".repeat(400)),
            );
        }
        let raw_json = serde_json::Value::Object(big_obj).to_string();
        let summary = truncate_args_summary(&raw_json);
        assert!(summary.len() <= DEFAULT_AUDIT_TOTAL_MAX_BYTES);
        assert!(summary.contains("[truncated:"));
    }

    #[test]
    fn clean_text_uses_zero_copy_borrowed_cow() {
        let cfg = RedactionConfig::default();
        let clean = "normal build output without any credentials or secrets";
        let (cow, hits) = redact_text_cow(clean, &cfg);
        assert_eq!(hits, 0);
        assert!(matches!(cow, Cow::Borrowed(_)));
    }
}
