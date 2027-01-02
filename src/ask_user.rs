use crate::approval::ApprovalDecision;
use crate::config::ChannelConfig;
use crate::db::AsyncQuestionRecord;
use crate::state::AppState;
use anyhow::{anyhow, Result};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub const DEFAULT_QUESTION_TTL_HOURS: u64 = 24;
pub const MAX_QUESTION_TTL_HOURS: u64 = 168; // 7 days

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskOptionAction {
    pub option: String,
    /// Allowed safe instant action kinds: `bot_pause`, `bot_resume`, `bot_clear_pending`
    pub kind: String,
    /// Target Bot ID (e.g. `B-001`)
    pub target: String,
}

fn option_action_registry() -> &'static Mutex<HashMap<String, Vec<AskOptionAction>>> {
    static REG: OnceLock<Mutex<HashMap<String, Vec<AskOptionAction>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn execute_bound_option_action(state: &Arc<AppState>, action: &AskOptionAction) -> String {
    if state.config.read().await.security.kill_switch {
        return "（已跳过快捷动作：全局 Kill Switch 已启用）".to_string();
    }
    let kind = action.kind.trim().to_ascii_lowercase();
    let target = action.target.trim().to_ascii_uppercase();
    if target.is_empty() {
        return "（已跳过快捷动作：target 为空）".to_string();
    }
    match kind.as_str() {
        "bot_pause" => {
            let t = target.clone();
            match state
                .db
                .run(move |db| {
                    db.upsert_bot_blueprint(
                        Some(&t),
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        None,
                        None,
                        None,
                        "paused",
                    )
                })
                .await
            {
                Ok(_) => format!(" | 已秒执行：暂停 Bot {}", target),
                Err(e) => format!(" | 快捷动作失败({})：{}", target, e),
            }
        }
        "bot_resume" => {
            let t = target.clone();
            match state
                .db
                .run(move |db| {
                    db.upsert_bot_blueprint(
                        Some(&t),
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        None,
                        None,
                        None,
                        "active",
                    )
                })
                .await
            {
                Ok(_) => format!(" | 已秒执行：恢复 Bot {}", target),
                Err(e) => format!(" | 快捷动作失败({})：{}", target, e),
            }
        }
        "bot_clear_pending" => {
            let t = target.clone();
            match state
                .db
                .run(move |db| db.update_bot_blueprint_patrol_state(&t, None, None, Some("")))
                .await
            {
                Ok(_) => format!(" | 已秒执行：清空 Bot {} 暂存发布", target),
                Err(e) => format!(" | 快捷动作失败({})：{}", target, e),
            }
        }
        other => format!("（已拦截未授权动作类型 '{}'）", other),
    }
}

#[derive(Debug, Clone, Default)]
pub struct CreateQuestionParams {
    pub workspace: String,
    pub task_id: String,
    pub session_key: String,
    pub source_agent: String,
    pub question: String,
    pub options: Vec<String>,
    pub option_actions: Vec<AskOptionAction>,
    pub ttl_hours: u64,
    pub notify_channels: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateQuestionResult {
    pub question: AsyncQuestionRecord,
    pub notified_channels: Vec<String>,
    pub reply_hint: String,
}

/// Persist an async question into SQLite immediately (non-blocking) and notify enabled IM channels.
pub async fn create_question_and_notify(
    state: &Arc<AppState>,
    params: CreateQuestionParams,
) -> Result<CreateQuestionResult> {
    let q_text = params.question.trim();
    if q_text.is_empty() {
        return Err(anyhow!("question 不能为空"));
    }
    let ttl = params.ttl_hours.clamp(1, MAX_QUESTION_TTL_HOURS);
    let now = Utc::now();
    let expires_at = (now + Duration::hours(ttl as i64)).to_rfc3339();
    let options: Vec<String> = params
        .options
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(10)
        .collect();

    let ws_db = params.workspace.trim().to_string();
    let tid_db = params.task_id.trim().to_string();
    let sk_db = params.session_key.trim().to_string();
    let src_db = params.source_agent.trim().to_string();
    let q_db = q_text.to_string();
    let opts_db = options.clone();
    let exp_db = expires_at.clone();
    let rec = state
        .db
        .run(move |db| {
            db.create_async_question(&ws_db, &tid_db, &sk_db, &src_db, &q_db, &opts_db, &exp_db)
        })
        .await?;

    if !params.option_actions.is_empty() {
        if let Ok(mut reg) = option_action_registry().lock() {
            let cleaned: Vec<AskOptionAction> = params
                .option_actions
                .into_iter()
                .filter(|a| !a.option.trim().is_empty() && !a.kind.trim().is_empty())
                .take(10)
                .collect();
            if !cleaned.is_empty() {
                reg.insert(rec.id.clone(), cleaned);
            }
        }
    }

    let reply_hint = format!("/reply {} <你的答复>", rec.id);
    let mut im_text = format!("[AI 异步提问 {}]\n{}", rec.id, rec.question);
    if !rec.workspace.is_empty() {
        im_text.push_str(&format!("\n项目: {}", rec.workspace));
    }
    if !rec.task_id.is_empty() {
        im_text.push_str(&format!(" | 任务: {}", rec.task_id));
    }
    if !rec.options.is_empty() {
        im_text.push_str("\n可选方案:");
        for (idx, opt) in rec.options.iter().enumerate() {
            im_text.push_str(&format!("\n  {}. {}", idx + 1, opt));
        }
    }
    im_text.push_str(&format!("\n\n回复方式: {}", reply_hint));

    let channels_to_notify: Vec<ChannelConfig> = if params.notify_channels.is_empty() {
        crate::channels::collect_auto_notify_channels_for(
            state,
            crate::channels::ChannelNotifyEvent::AskUser,
        )
        .await
    } else if state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_CHANNELS)
        .await
    {
        let cfg = state.config.read().await;
        cfg.channels
            .items
            .iter()
            .filter(|c| {
                c.enabled
                    && params.notify_channels.iter().any(|want| {
                        let w = want.trim();
                        c.id.eq_ignore_ascii_case(w) || c.name.eq_ignore_ascii_case(w)
                    })
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let mut notified_channels = Vec::new();
    for ch in channels_to_notify {
        if crate::channels::send_channel_message(state, &ch, None, &im_text)
            .await
            .is_ok()
        {
            notified_channels.push(ch.name);
        }
    }

    Ok(CreateQuestionResult {
        question: rec,
        notified_channels,
        reply_hint,
    })
}

/// Format a concise IM approval alert card with copyable `/approve` and `/deny` commands.
pub fn format_im_approval_message(
    view: &crate::approval::PendingApprovalView,
    timeout_secs: u64,
) -> String {
    format!(
        "[mcp-server-box 远程一次性审批]\n工具: {}\n来源: {} | 工作区: {}\n原因: {}\n内容: {}\n有效期: {} 秒\n\n批准一次: /approve {}\n拒绝本次: /deny {}",
        view.tool_name,
        view.token_name,
        if view.workspace.is_empty() { "-" } else { &view.workspace },
        view.reason,
        view.args_summary,
        timeout_secs,
        view.id,
        view.id
    )
}

/// Non-blocking broadcast of a pending approval card to all enabled IM channels with a `default_target`.
pub fn spawn_approval_im_broadcast(
    state: Arc<AppState>,
    view: crate::approval::PendingApprovalView,
    timeout_secs: u64,
) {
    tokio::spawn(async move {
        if !state.config.read().await.security.approval.notify_im {
            return;
        }
        let channels_to_notify = crate::channels::collect_auto_notify_channels_for(
            &state,
            crate::channels::ChannelNotifyEvent::Approval,
        )
        .await;
        if channels_to_notify.is_empty() {
            return;
        }
        let text = format_im_approval_message(&view, timeout_secs);
        for ch in channels_to_notify {
            let _ = crate::channels::send_channel_message(&state, &ch, None, &text).await;
        }
    });
}

/// Parse and execute inbound IM slash commands from verified allowlisted senders:
/// - `/reply <Q-xxx> <answer...>` (or `/r <Q-xxx> <answer...>`)
/// - `/approve <approval_id>`
/// - `/deny <approval_id>`
///
/// Returns `Some(reply_text)` when the message matched a control command (handled),
/// or `None` when the message should continue through normal IM chat processing.
pub async fn try_handle_inbound_command(
    state: &Arc<AppState>,
    ch: &ChannelConfig,
    sender_name: &str,
    text: &str,
) -> Option<String> {
    let trimmed = text.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let mut parts = trimmed.splitn(3, char::is_whitespace);
    let cmd = parts.next()?.to_ascii_lowercase();
    if !matches!(cmd.as_str(), "/reply" | "/r" | "/approve" | "/deny") {
        return None;
    }
    // Require explicit Allowlist mode with non-empty allowed_senders for privileged IM slash commands
    if ch.access_mode != crate::config::ChannelAccessMode::Allowlist
        || ch.allowed_senders.is_empty()
    {
        return Some(
            "安全拒绝：仅允许配置了白名单（allowlist）模式的渠道执行 /approve、/deny、/reply 指令。"
                .to_string(),
        );
    }

    match cmd.as_str() {
        "/reply" | "/r" => {
            let qid = parts.next().map(str::trim).unwrap_or("");
            let answer_raw = parts.next().map(str::trim).unwrap_or("");
            if qid.is_empty() || answer_raw.is_empty() {
                return Some("用法: /reply <问题ID，如 Q-001> <答复内容或选项序号>".to_string());
            }
            let normalized_id = qid.to_ascii_uppercase();
            let qid_lookup = normalized_id.clone();
            let existing = match state
                .db
                .run(move |db| db.get_async_question(&qid_lookup))
                .await
            {
                Ok(Some(q)) => q,
                Ok(None) => return Some(format!("未找到异步提问 '{}'", normalized_id)),
                Err(e) => return Some(format!("查询提问失败: {}", e)),
            };
            if existing.status != "pending" {
                return Some(format!(
                    "提问 '{}' 当前状态为 {}，无法重复答复",
                    normalized_id, existing.status
                ));
            }
            // Allow numeric shortcut (e.g. "1" -> option 1 text) when options exist
            let resolved_answer = if let Ok(idx) = answer_raw.parse::<usize>() {
                if idx >= 1 && idx <= existing.options.len() {
                    existing.options[idx - 1].clone()
                } else {
                    answer_raw.to_string()
                }
            } else {
                answer_raw.to_string()
            };
            let by = format!("im:{}:{}", ch.kind.as_str(), sender_name);
            let qid_ans = normalized_id.clone();
            let ans_clone = resolved_answer.clone();
            let by_clone = by.clone();
            match state
                .db
                .run(move |db| db.answer_async_question(&qid_ans, &ans_clone, &by_clone))
                .await
            {
                Ok(Some(updated)) => {
                    let bound_act = option_action_registry()
                        .lock()
                        .ok()
                        .and_then(|mut reg| reg.remove(&normalized_id))
                        .and_then(|actions| {
                            actions.into_iter().find(|a| {
                                a.option.trim().eq_ignore_ascii_case(resolved_answer.trim())
                            })
                        });
                    let action_note = match bound_act {
                        Some(act) => execute_bound_option_action(state, &act).await,
                        None => String::new(),
                    };
                    Some(format!(
                        "已记录答复 [{}]：{}{}",
                        updated.id,
                        updated.answer.unwrap_or_default(),
                        action_note
                    ))
                }
                Ok(None) => Some(format!(
                    "提问 '{}' 已处理或不存在，无法重复答复",
                    normalized_id
                )),
                Err(e) => Some(format!("保存答复失败: {}", e)),
            }
        }
        "/approve" => {
            let aid = parts.next().map(str::trim).unwrap_or("");
            if aid.is_empty() {
                return Some("用法: /approve <审批ID>".to_string());
            }
            match state.approvals.decide(aid, ApprovalDecision::ApproveOnce) {
                Ok(view) => Some(format!("已批准高危调用 [{}] ({})", view.id, view.tool_name)),
                Err(e) => Some(format!("审批失败: {}", e)),
            }
        }
        "/deny" => {
            let aid = parts.next().map(str::trim).unwrap_or("");
            if aid.is_empty() {
                return Some("用法: /deny <审批ID>".to_string());
            }
            match state.approvals.decide(aid, ApprovalDecision::Deny) {
                Ok(view) => Some(format!("已拒绝高危调用 [{}] ({})", view.id, view.tool_name)),
                Err(e) => Some(format!("拒绝失败: {}", e)),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, ChannelAccessMode, ChannelKind};
    use crate::db::Database;

    fn sample_channel(allowed_senders: Vec<String>) -> ChannelConfig {
        ChannelConfig {
            id: "ch_test".to_string(),
            name: "TestBot".to_string(),
            kind: ChannelKind::Telegram,
            enabled: true,
            access_mode: ChannelAccessMode::Allowlist,
            allowed_senders,
            auto_reply: false,
            poll_enabled: false,
            notify_events: vec![],
            default_target: String::new(),
            bot_token: String::new(),
            app_id: String::new(),
            app_secret: String::new(),
            webhook_url: String::new(),
            verify_token: String::new(),
            model: String::new(),
            system_prompt: String::new(),
            last_status: String::new(),
            last_error: None,
            last_activity_at: None,
        }
    }

    #[tokio::test]
    async fn test_async_question_lifecycle_and_im_reply_command() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let cfg = AppConfig::new_default("admin", "tok", dir.path());
        let db = Arc::new(Database::open(&dir.path().join("ask.db")).unwrap());
        let state = AppState::new(cfg_path, cfg, db);

        let created = create_question_and_notify(
            &state,
            CreateQuestionParams {
                workspace: "mcp_server_box".to_string(),
                task_id: "T-052".to_string(),
                session_key: "sess-1".to_string(),
                source_agent: "Gemini".to_string(),
                question: "是否保留旧缓存？".to_string(),
                options: vec!["保留".to_string(), "清空".to_string()],
                option_actions: vec![],
                ttl_hours: 12,
                notify_channels: vec![],
            },
        )
        .await
        .unwrap();

        assert_eq!(created.question.id, "Q-001");
        assert_eq!(created.question.status, "pending");

        // Reply via IM command with numeric option shortcut "2" -> "清空"
        let ch = sample_channel(vec!["user_ok".to_string()]);
        let reply = try_handle_inbound_command(&state, &ch, "Alice", "/reply Q-001 2")
            .await
            .unwrap();
        assert!(reply.contains("清空"));

        let loaded = state.db.get_async_question("Q-001").unwrap().unwrap();
        assert_eq!(loaded.status, "answered");
        assert_eq!(loaded.answer.as_deref(), Some("清空"));
        assert_eq!(loaded.answered_by.as_deref(), Some("im:telegram:Alice"));

        // Duplicate reply rejected cleanly
        let dup = try_handle_inbound_command(&state, &ch, "Alice", "/reply Q-001 1")
            .await
            .unwrap();
        assert!(dup.contains("无法重复答复"));

        // Bound whitelisted option_action executes immediately on /reply
        let bot = state
            .db
            .upsert_bot_blueprint(
                None,
                "Action Bot",
                "sre_watchdog",
                "",
                "ops-readonly",
                "L2",
                "check",
                "",
                "hourly",
                Some(60),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        let q2 = create_question_and_notify(
            &state,
            CreateQuestionParams {
                question: "暂停告警 Bot？".to_string(),
                options: vec!["立即暂停".to_string(), "继续运行".to_string()],
                option_actions: vec![AskOptionAction {
                    option: "立即暂停".to_string(),
                    kind: "bot_pause".to_string(),
                    target: bot.id.clone(),
                }],
                ttl_hours: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let exec_reply = try_handle_inbound_command(
            &state,
            &ch,
            "Alice",
            &format!("/reply {} 1", q2.question.id),
        )
        .await
        .unwrap();
        assert!(exec_reply.contains("已秒执行：暂停 Bot"));
        let bot_after = state.db.get_bot_blueprint(&bot.id).unwrap().unwrap();
        assert_eq!(bot_after.status, "paused");
    }

    #[tokio::test]
    async fn test_non_allowlisted_im_user_cannot_reply_or_approve() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let cfg = AppConfig::new_default("admin", "tok", dir.path());
        let db = Arc::new(Database::open(&dir.path().join("ask2.db")).unwrap());
        let state = AppState::new(cfg_path, cfg, db);

        let created = create_question_and_notify(
            &state,
            CreateQuestionParams {
                workspace: "default".to_string(),
                task_id: String::new(),
                session_key: String::new(),
                source_agent: "Gemini".to_string(),
                question: "Confirm deploy?".to_string(),
                options: vec![],
                option_actions: vec![],
                ttl_hours: 1,
                notify_channels: vec![],
            },
        )
        .await
        .unwrap();

        let ch = sample_channel(vec!["allowed_user".to_string()]);
        // Simulate inbound message from unauthorized sender via channels::process_inbound_message
        crate::channels::process_inbound_message(
            Arc::clone(&state),
            ch,
            "peer_bad".to_string(),
            "intruder".to_string(),
            "Evil".to_string(),
            format!("/reply {} yes", created.question.id),
        )
        .await;

        let still_pending = state
            .db
            .get_async_question(&created.question.id)
            .unwrap()
            .unwrap();
        assert_eq!(still_pending.status, "pending");
        assert!(still_pending.answer.is_none());
    }
}
