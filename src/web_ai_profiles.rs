//! Configurable DOM action profiles for Web AI browser bridge (`builtin:gemini-web`).
//!
//! Allows updating selectors, click/input behaviors, and adding new Web AI sites
//! (e.g. ChatGPT, Claude, DeepSeek) via JSON configuration and hot-pushing them
//! to connected Chrome extensions without rebuilding or reinstalling the extension.

use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAiProfileSelectors {
    #[serde(default)]
    pub input: Vec<String>,
    #[serde(default)]
    pub send_button: Vec<String>,
    #[serde(default)]
    pub stop_button: Vec<String>,
    #[serde(default)]
    pub user_query: Vec<String>,
    #[serde(default)]
    pub model_response: Vec<String>,
    #[serde(default)]
    pub model_label: Vec<String>,
    #[serde(default)]
    pub model_switcher: Vec<String>,
    #[serde(default)]
    pub model_menu_items: Vec<String>,
    #[serde(default)]
    pub new_chat_button: Vec<String>,
    #[serde(default)]
    pub sidebar_toggle: Vec<String>,
    #[serde(default)]
    pub sidebar_links: Vec<String>,
    #[serde(default)]
    pub sidebar_title: Vec<String>,
    #[serde(default)]
    pub forbidden_ancestors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAiProfileBehavior {
    /// Input filling strategy: `quill_paragraphs`, `textarea`, or `contenteditable_text`.
    #[serde(default = "default_input_mode")]
    pub input_mode: String,
    #[serde(default = "default_true")]
    pub submit_fallback_enter: bool,
    #[serde(default = "default_stable_ms")]
    pub stable_ms: u64,
    #[serde(default = "default_poll_interval_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_true")]
    pub click_verify_hit: bool,
    /// Response extraction format: `markdown_dom` or `inner_text`.
    #[serde(default = "default_response_format")]
    pub response_format: String,
    /// Optional regex to exclude non-model items from model dropdown menus.
    #[serde(default)]
    pub model_filter_regex: String,
}

fn default_input_mode() -> String {
    "quill_paragraphs".to_string()
}

fn default_true() -> bool {
    true
}

fn default_stable_ms() -> u64 {
    1200
}

fn default_poll_interval_ms() -> u64 {
    400
}

fn default_response_format() -> String {
    "markdown_dom".to_string()
}

impl Default for WebAiProfileBehavior {
    fn default() -> Self {
        Self {
            input_mode: default_input_mode(),
            submit_fallback_enter: true,
            stable_ms: default_stable_ms(),
            poll_interval_ms: default_poll_interval_ms(),
            click_verify_hit: true,
            response_format: default_response_format(),
            model_filter_regex: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAiSiteProfile {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub host_patterns: Vec<String>,
    #[serde(default)]
    pub ignore_path_regex: String,
    #[serde(default)]
    pub conversation_id_regex: String,
    pub selectors: WebAiProfileSelectors,
    #[serde(default)]
    pub behavior: WebAiProfileBehavior,
    #[serde(default)]
    pub notes: String,
}

fn vec_str(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub fn default_profiles() -> Vec<WebAiSiteProfile> {
    vec![
        WebAiSiteProfile {
            id: "gemini".to_string(),
            name: "Google Gemini Web".to_string(),
            enabled: true,
            host_patterns: vec_str(&["gemini.google.com"]),
            ignore_path_regex: "/usage(?:/|$)".to_string(),
            conversation_id_regex: "/(?:u/\\d+/)?app/([a-zA-Z0-9_-]+)".to_string(),
            selectors: WebAiProfileSelectors {
                input: vec_str(&[
                    "rich-textarea .ql-editor[contenteditable=\"true\"]",
                    "div.ql-editor[contenteditable=\"true\"]",
                    "rich-textarea [contenteditable=\"true\"]",
                    "[role=\"textbox\"][contenteditable=\"true\"]",
                    "textarea[aria-label*=\"prompt\" i]",
                ]),
                send_button: vec_str(&[
                    "button.send-button",
                    "button[aria-label*=\"Send message\" i]",
                    "button[aria-label*=\"Send\" i]",
                    "button[aria-label*=\"发送\"]",
                    "button[data-test-id=\"send-button\"]",
                ]),
                stop_button: vec_str(&[
                    "button[aria-label*=\"Stop generating\" i]",
                    "button[aria-label*=\"Stop response\" i]",
                    "button[aria-label*=\"停止\"]",
                    "button.stop-button",
                    ".response-streaming",
                ]),
                user_query: vec_str(&[
                    "user-query .query-text",
                    "user-query .user-query-text",
                    "user-query",
                ]),
                model_response: vec_str(&[
                    "model-response .model-response-text",
                    "model-response message-content",
                    "model-response .markdown",
                    "message-content .markdown",
                    "model-response",
                ]),
                model_label: vec_str(&[
                    "[data-test-id=\"bard-mode-menu-button\"]",
                    "button.gds-mode-switch-button",
                    "bard-mode-switcher button",
                    "button.logo-pill-btn",
                ]),
                model_switcher: vec_str(&[
                    "[data-test-id=\"bard-mode-menu-button\"]",
                    "[data-test-id*=\"model-picker\" i]",
                    "button.gds-mode-switch-button",
                    "bard-mode-switcher button",
                    "button[aria-label*=\"Select model\" i]",
                    "button[aria-label*=\"选择模型\"]",
                    "button.logo-pill-btn",
                ]),
                model_menu_items: vec_str(&[
                    ".cdk-overlay-container button.bard-mode-list-button",
                    ".cdk-overlay-container [data-test-id^=\"bard-mode-option\"]",
                    "button.bard-mode-list-button",
                    "[data-test-id^=\"bard-mode-option\"]",
                    ".cdk-overlay-container .mat-mdc-menu-panel [role=\"menuitem\"]",
                    ".cdk-overlay-container [role=\"listbox\"] [role=\"option\"]",
                ]),
                new_chat_button: vec_str(&[
                    "[data-test-id=\"new-chat-button\"]",
                    "a[aria-label*=\"New chat\" i]",
                    "button[aria-label*=\"New chat\" i]",
                    "a[aria-label*=\"新对话\"]",
                    "button[aria-label*=\"新对话\"]",
                ]),
                sidebar_toggle: vec_str(&[
                    "[data-test-id=\"side-nav-menu-button\"]",
                    "button.side-nav-menu-button",
                    "button[aria-label*=\"Main menu\" i]",
                    "button[aria-label*=\"主菜单\"]",
                    "button[aria-label*=\"Navigation menu\" i]",
                    "button[aria-label*=\"导航菜单\"]",
                ]),
                sidebar_links: vec_str(&[
                    "side-navigation-content a[href*=\"/app/\"]",
                    "conversations-list a[href*=\"/app/\"]",
                    "bard-sidenav a[href*=\"/app/\"]",
                    "mat-sidenav a[href*=\"/app/\"]",
                    "nav a[href*=\"/app/\"]",
                    "aside a[href*=\"/app/\"]",
                ]),
                sidebar_title: vec_str(&[
                    ".conversation-title",
                    "[data-test-id=\"conversation-title\"]",
                    ".gds-label-l",
                    "span",
                ]),
                forbidden_ancestors: vec_str(&[
                    "footer",
                    "[role=\"contentinfo\"]",
                    ".side-nav-footer",
                    ".sidenav-footer",
                    ".location-footer",
                    ".account-switcher",
                    "account-switcher",
                    "[data-test-id*=\"account\" i]",
                    "[data-test-id*=\"settings\" i]",
                    "[data-test-id*=\"location\" i]",
                    "[data-test-id*=\"upgrade\" i]",
                ]),
            },
            behavior: WebAiProfileBehavior {
                input_mode: "quill_paragraphs".to_string(),
                submit_fallback_enter: true,
                stable_ms: 1200,
                poll_interval_ms: 400,
                click_verify_hit: true,
                response_format: "markdown_dom".to_string(),
                model_filter_regex: String::new(),
            },
            notes: "默认内置 Google Gemini 网页逆向配方；页面改版时可直接更新 selectors 热生效。".to_string(),
        },
        WebAiSiteProfile {
            id: "chatgpt".to_string(),
            name: "ChatGPT Web (模板)".to_string(),
            enabled: false,
            host_patterns: vec_str(&["chatgpt.com", "chat.openai.com"]),
            ignore_path_regex: "/(auth|gpts|settings)(?:/|$)".to_string(),
            conversation_id_regex: "/c/([a-zA-Z0-9_-]+)".to_string(),
            selectors: WebAiProfileSelectors {
                input: vec_str(&[
                    "#prompt-textarea",
                    "div.ProseMirror[contenteditable=\"true\"]",
                    "textarea[data-id=\"root\"]",
                ]),
                send_button: vec_str(&[
                    "button[data-testid=\"send-button\"]",
                    "button[aria-label*=\"Send prompt\" i]",
                ]),
                stop_button: vec_str(&[
                    "button[data-testid=\"stop-button\"]",
                    "button[aria-label*=\"Stop streaming\" i]",
                ]),
                user_query: vec_str(&["[data-message-author-role=\"user\"]"]),
                model_response: vec_str(&[
                    "[data-message-author-role=\"assistant\"] .markdown",
                    "[data-message-author-role=\"assistant\"]",
                ]),
                model_label: vec_str(&["button[data-testid=\"model-switcher-dropdown-button\"]"]),
                model_switcher: vec_str(&["button[data-testid=\"model-switcher-dropdown-button\"]"]),
                model_menu_items: vec_str(&["[role=\"menuitem\"]", "[role=\"option\"]"]),
                new_chat_button: vec_str(&[
                    "a[data-testid=\"create-new-chat-button\"]",
                    "button[aria-label*=\"New chat\" i]",
                ]),
                sidebar_toggle: vec_str(&["button[data-testid=\"open-sidebar-button\"]"]),
                sidebar_links: vec_str(&["nav a[href^=\"/c/\"]"]),
                sidebar_title: vec_str(&["div", "span"]),
                forbidden_ancestors: vec_str(&["footer", "[data-testid=\"profile-button\"]"]),
            },
            behavior: WebAiProfileBehavior {
                input_mode: "contenteditable_text".to_string(),
                submit_fallback_enter: true,
                stable_ms: 1400,
                poll_interval_ms: 400,
                click_verify_hit: true,
                response_format: "markdown_dom".to_string(),
                model_filter_regex: String::new(),
            },
            notes: "预置 ChatGPT 模板；启用前请确认 Chrome 扩展 manifest host_permissions 已包含对应域名。".to_string(),
        },
        WebAiSiteProfile {
            id: "claude".to_string(),
            name: "Claude Web (模板)".to_string(),
            enabled: false,
            host_patterns: vec_str(&["claude.ai"]),
            ignore_path_regex: "/(login|settings)(?:/|$)".to_string(),
            conversation_id_regex: "/chat/([a-zA-Z0-9_-]+)".to_string(),
            selectors: WebAiProfileSelectors {
                input: vec_str(&[
                    "div.ProseMirror[contenteditable=\"true\"]",
                    "[contenteditable=\"true\"][role=\"textbox\"]",
                ]),
                send_button: vec_str(&[
                    "button[aria-label*=\"Send Message\" i]",
                    "button[aria-label*=\"Send\" i]",
                ]),
                stop_button: vec_str(&["button[aria-label*=\"Stop Response\" i]"]),
                user_query: vec_str(&["[data-testid=\"user-message\"]"]),
                model_response: vec_str(&[
                    ".font-claude-message",
                    "[data-testid=\"assistant-message\"]",
                ]),
                model_label: vec_str(&["[data-testid=\"model-selector-dropdown\"]"]),
                model_switcher: vec_str(&["[data-testid=\"model-selector-dropdown\"]"]),
                model_menu_items: vec_str(&["[role=\"menuitem\"]", "[role=\"option\"]"]),
                new_chat_button: vec_str(&["a[href=\"/new\"]", "button[aria-label*=\"New chat\" i]"]),
                sidebar_toggle: vec_str(&["button[aria-label*=\"Open sidebar\" i]"]),
                sidebar_links: vec_str(&["nav a[href^=\"/chat/\"]"]),
                sidebar_title: vec_str(&["div", "span"]),
                forbidden_ancestors: vec_str(&["footer"]),
            },
            behavior: WebAiProfileBehavior {
                input_mode: "contenteditable_text".to_string(),
                submit_fallback_enter: true,
                stable_ms: 1400,
                poll_interval_ms: 400,
                click_verify_hit: true,
                response_format: "markdown_dom".to_string(),
                model_filter_regex: String::new(),
            },
            notes: "预置 Claude 模板；启用前请确认 Chrome 扩展 manifest host_permissions 已包含 claude.ai。".to_string(),
        },
        WebAiSiteProfile {
            id: "deepseek".to_string(),
            name: "DeepSeek Web (模板)".to_string(),
            enabled: false,
            host_patterns: vec_str(&["chat.deepseek.com"]),
            ignore_path_regex: "/sign_in".to_string(),
            conversation_id_regex: "/a/chat/s/([a-zA-Z0-9_-]+)".to_string(),
            selectors: WebAiProfileSelectors {
                input: vec_str(&["textarea#chat-input", "textarea"]),
                send_button: vec_str(&[
                    "div[role=\"button\"][aria-disabled=\"false\"]",
                    "button[type=\"submit\"]",
                ]),
                stop_button: vec_str(&["button[aria-label*=\"Stop\" i]", "button[aria-label*=\"停止\"]"]),
                user_query: vec_str(&[".fbb737a4"]),
                model_response: vec_str(&[".ds-markdown"]),
                model_label: vec_str(&[]),
                model_switcher: vec_str(&[]),
                model_menu_items: vec_str(&[]),
                new_chat_button: vec_str(&["[aria-label*=\"New chat\" i]", "[aria-label*=\"开启新对话\"]"]),
                sidebar_toggle: vec_str(&[]),
                sidebar_links: vec_str(&["a[href*=\"/a/chat/s/\"]"]),
                sidebar_title: vec_str(&["div", "span"]),
                forbidden_ancestors: vec_str(&["footer"]),
            },
            behavior: WebAiProfileBehavior {
                input_mode: "textarea".to_string(),
                submit_fallback_enter: true,
                stable_ms: 1400,
                poll_interval_ms: 400,
                click_verify_hit: true,
                response_format: "markdown_dom".to_string(),
                model_filter_regex: String::new(),
            },
            notes: "预置 DeepSeek 模板；启用前请确认扩展权限及最新页面 DOM 选择器。".to_string(),
        },
    ]
}

pub fn profiles_file_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("web-ai-profiles.json")
}

pub fn validate_profiles(profiles: &[WebAiSiteProfile]) -> Result<()> {
    if profiles.is_empty() {
        bail!("站点配方列表不能为空，至少保留 1 个站点配置");
    }
    let mut seen_ids = HashSet::new();
    for p in profiles {
        let id = p.id.trim();
        if id.is_empty() {
            bail!("站点配方 id 不能为空");
        }
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            bail!("站点配方 id '{id}' 仅支持字母、数字、- 和 _");
        }
        if !seen_ids.insert(id.to_ascii_lowercase()) {
            bail!("存在重复的站点配方 id: {id}");
        }
        if p.host_patterns.is_empty()
            || p.host_patterns.iter().all(|h| h.trim().is_empty())
        {
            bail!("站点配方 '{id}' 至少需要 1 个 host_patterns 域名");
        }
        if !p.ignore_path_regex.trim().is_empty() {
            Regex::new(&p.ignore_path_regex)
                .with_context(|| format!("站点 '{id}' 的 ignore_path_regex 非法"))?;
        }
        if !p.conversation_id_regex.trim().is_empty() {
            Regex::new(&p.conversation_id_regex)
                .with_context(|| format!("站点 '{id}' 的 conversation_id_regex 非法"))?;
        }
        if !p.behavior.model_filter_regex.trim().is_empty() {
            Regex::new(&p.behavior.model_filter_regex)
                .with_context(|| format!("站点 '{id}' 的 model_filter_regex 非法"))?;
        }
        if !matches!(
            p.behavior.input_mode.as_str(),
            "quill_paragraphs" | "textarea" | "contenteditable_text"
        ) {
            bail!(
                "站点 '{id}' 的 input_mode '{}' 无效（仅支持 quill_paragraphs / textarea / contenteditable_text）",
                p.behavior.input_mode
            );
        }
        if !matches!(
            p.behavior.response_format.as_str(),
            "markdown_dom" | "inner_text"
        ) {
            bail!(
                "站点 '{id}' 的 response_format '{}' 无效（仅支持 markdown_dom / inner_text）",
                p.behavior.response_format
            );
        }
        if !(100..=5000).contains(&p.behavior.poll_interval_ms) {
            bail!(
                "站点 '{id}' 的 poll_interval_ms ({}) 超出允许范围 (100-5000ms)",
                p.behavior.poll_interval_ms
            );
        }
        if !(200..=15000).contains(&p.behavior.stable_ms) {
            bail!(
                "站点 '{id}' 的 stable_ms ({}) 超出允许范围 (200-15000ms)",
                p.behavior.stable_ms
            );
        }
    }
    Ok(())
}

pub fn load_profiles(config_path: &Path) -> Vec<WebAiSiteProfile> {
    let path = profiles_file_path(config_path);
    match std::fs::read_to_string(&path) {
        Ok(raw) => match serde_json::from_str::<Vec<WebAiSiteProfile>>(&raw) {
            Ok(list) if !list.is_empty() => list,
            _ => default_profiles(),
        },
        Err(_) => default_profiles(),
    }
}

pub fn save_profiles(config_path: &Path, profiles: &[WebAiSiteProfile]) -> Result<()> {
    validate_profiles(profiles)?;
    let path = profiles_file_path(config_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(profiles)?;
    std::fs::write(&path, body).with_context(|| format!("写入站点配方失败: {}", path.display()))?;
    Ok(())
}

pub fn reset_profiles(config_path: &Path) -> Result<Vec<WebAiSiteProfile>> {
    let defaults = default_profiles();
    save_profiles(config_path, &defaults)?;
    Ok(defaults)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_profiles_valid() {
        let list = default_profiles();
        assert!(list.iter().any(|p| p.id == "gemini" && p.enabled));
        validate_profiles(&list).expect("default profiles must be valid");
    }

    #[test]
    fn test_validate_rejects_duplicate_or_bad_regex() {
        let mut list = default_profiles();
        let dup = list[0].clone();
        list.push(dup);
        assert!(validate_profiles(&list).is_err());

        let mut bad = default_profiles();
        bad[0].conversation_id_regex = "[unclosed".to_string();
        assert!(validate_profiles(&bad).is_err());

        let mut bad_poll = default_profiles();
        bad_poll[0].behavior.poll_interval_ms = 10;
        assert!(validate_profiles(&bad_poll).is_err());
    }
}
