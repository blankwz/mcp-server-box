use regex::Regex;
use rmcp::model::{Content, RawContent};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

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
                regex: Regex::new(r"\bmcp_live_[A-Za-z0-9_-]{16,}\b").unwrap(),
                keep_group1: false,
            },
            BuiltinRule {
                tag: "ENV_SECRET",
                regex: Regex::new(
                    r#"(?im)^(\s*(?:export\s+)?[A-Z0-9_]*(?:API_KEY|SECRET_KEY|ACCESS_KEY|PRIVATE_KEY|CLIENT_SECRET|AUTH_TOKEN|ACCESS_TOKEN|REFRESH_TOKEN|PASSWORD|PASSWD|DB_PASS)\s*[:=]\s*["']?)([^\s"'#\r\n]{8,})(["']?)"#,
                )
                .unwrap(),
                keep_group1: true,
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

fn apply_rule(input: &str, rule: &BuiltinRule, allowlist: &[String]) -> (String, usize) {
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
    (out.into_owned(), hits)
}

/// Redact sensitive secrets / PII from outbound text according to `RedactionConfig`.
/// Returns `(redacted_text, hit_count)`.
pub fn redact_text(input: &str, cfg: &RedactionConfig) -> (String, usize) {
    if !cfg.enabled || input.is_empty() {
        return (input.to_string(), 0);
    }

    let mut current = input.to_string();
    let mut total_hits = 0usize;

    if cfg.redact_secrets {
        for rule in secret_rules() {
            let (next, hits) = apply_rule(&current, rule, &cfg.allowlist);
            current = next;
            total_hits += hits;
        }
    }

    if cfg.redact_pii {
        for rule in pii_rules() {
            let (next, hits) = apply_rule(&current, rule, &cfg.allowlist);
            current = next;
            total_hits += hits;
        }
    }

    for pat in &cfg.custom_patterns {
        let trimmed = pat.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(re) = Regex::new(trimmed) {
            let custom = BuiltinRule {
                tag: "CUSTOM",
                regex: re,
                keep_group1: false,
            };
            let (next, hits) = apply_rule(&current, &custom, &cfg.allowlist);
            current = next;
            total_hits += hits;
        }
    }

    (current, total_hits)
}

/// Redact all text items in an MCP `Content` slice in-place. Returns total redacted matches.
pub fn redact_contents(contents: &mut [Content], cfg: &RedactionConfig) -> usize {
    if !cfg.enabled {
        return 0;
    }
    let mut total = 0usize;
    for item in contents.iter_mut() {
        if let RawContent::Text(ref mut txt) = item.raw {
            let (redacted, hits) = redact_text(&txt.text, cfg);
            if hits > 0 {
                txt.text = redacted;
                total += hits;
            }
        }
    }
    total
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
        let mut cfg = RedactionConfig::default();
        cfg.redact_pii = true;
        cfg.allowlist = vec!["test@example.com".to_string()];
        let sample = "safe=test@example.com real=alice@corp.io";
        let (out, hits) = redact_text(sample, &cfg);
        assert_eq!(hits, 1);
        assert!(out.contains("test@example.com"));
        assert!(!out.contains("alice@corp.io"));
        assert!(out.contains("[REDACTED:EMAIL]"));
    }
}
