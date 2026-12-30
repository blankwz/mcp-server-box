//! Multi-Role Bot Factory Plugin (`builtin:bot-factory`).
//!
//! Rich backend engine with zero interference to the slim core when disabled:
//! - 5 built-in open-source-inspired Bot role templates (SRE Watchdog, Nightly Coder,
//!   PM Guardian, Intel Curator, Desktop RPA)
//! - 3-tier Autonomy Levels (L1 Read-Only, L2 Propose & Approve via ask_user, L3 Isolated Worktree)
//! - Per-Bot Tool Profile binding, Cooldown deduplication, Memory notes, and Circuit Breaker

use crate::config::ChannelConfig;
use crate::db::{
    AsyncQuestionRecord, BotAccountHeartbeatRecord, BotBlueprintRecord, BotDispatchMessageRecord,
    BotHeartbeatMeta, CliWorkerRecord, PatrolCardRecord, RemoteScheduleRecord,
    ScheduleDirectiveRecord,
};
use crate::state::AppState;
use anyhow::{bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::sync::Arc;

pub const ALLOWED_AUTONOMY_LEVELS: &[&str] = &["L1", "L2", "L3"];
pub const ALLOWED_BOT_STATUSES: &[&str] = &["active", "paused", "tripped"];
pub const ALLOWED_RUN_OUTCOMES: &[&str] = &["ok", "skipped", "failed"];
pub const ALLOWED_REMOTE_SCHEDULE_STATUSES: &[&str] = &["active", "paused", "deleted", "unknown"];

#[derive(Debug, Clone, Serialize)]
pub struct BotTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub role: &'static str,
    pub bot_kind: &'static str,
    pub summary: &'static str,
    pub autonomy_level: &'static str,
    pub tool_profile: &'static str,
    pub cadence_hint: &'static str,
    pub cooldown_mins: i64,
    pub max_failures: i64,
    pub notify_condition: &'static str,
    pub default_prompt: &'static str,
}

pub fn builtin_bot_templates() -> Vec<BotTemplate> {
    vec![
        // === 流程 Bot（提示词流水线 · 按需发项目名即跑） ===
        BotTemplate {
            id: "workflow-review-fix-commit",
            name: "Review → 修复 → 提交 Bot",
            role: "workflow_review_fix",
            bot_kind: "workflow",
            summary: "收到项目名后自动执行：全量/增量代码审查 → 修复高优缺陷 → 编译与测试验证 → 规范 Git 提交。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "on-demand",
            cooldown_mins: 0,
            max_failures: 3,
            notify_condition: "按需触发，任务完成后汇报变更摘要与提交哈希",
            default_prompt: "针对指定项目按以下 4 步流水线自动执行：\n1. 【代码审查】检查最近变更与核心模块，排查逻辑缺陷、边界漏洞、错误处理缺失与安全隐患，列出高优问题清单。\n2. 【逐项修复】使用最小且干净的改动逐个修复已确认的问题，不破坏原有接口。\n3. 【编译与测试验证】运行项目对应的构建与测试命令（如 cargo check/test、npm run build 等），确保全部通过。\n4. 【规范提交】检查 git status 与 diff，确保不误提交临时文件，按规范 commit message 本地提交，并向我汇报修复项、验证结果与 commit ID。",
        },
        BotTemplate {
            id: "workflow-perf-100x",
            name: "性能 100x 优化 Bot",
            role: "workflow_perf_100x",
            bot_kind: "workflow",
            summary: "收到项目名后自动定位耗时热点、多余 IO/渲染与包体积瓶颈，逐项优化并做量化对比验证。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "on-demand",
            cooldown_mins: 0,
            max_failures: 3,
            notify_condition: "按需触发，优化完成后汇报瓶颈清单与前后对比",
            default_prompt: "针对指定项目执行深度性能优化流水线：\n1. 【热点审计】扫描启动耗时、核心接口/SQL 查询、循环分配、锁竞争、前端重复渲染与打包体积，排出 Top 5 真实瓶颈。\n2. 【精准重构】针对每个瓶颈实施高收益优化（缓存、批量合并、异步并发、懒加载、索引或数据结构升级），保持代码可读与行为等价。\n3. 【回归验证】运行测试与构建，确保功能零回归，并用可观测指标（耗时/体积/请求数）总结优化前后对比。",
        },
        BotTemplate {
            id: "workflow-ui-100x",
            name: "UI 美化 100x 重塑 Bot",
            role: "workflow_ui_100x",
            bot_kind: "workflow",
            summary: "收到项目名后自动审视前端排版、视觉层次、色彩间距、交互反馈与响应式细节，统一打磨高级质感。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "on-demand",
            cooldown_mins: 0,
            max_failures: 3,
            notify_condition: "按需触发，美化完成后汇报视觉改动清单",
            default_prompt: "针对指定项目执行 UI/UX 高级质感重塑流水线：\n1. 【界面体检】审查核心页面的信息层级、留白节奏、配色对比度、组件对齐、空状态/加载态与交互反馈，指出最影响观感的痛点。\n2. 【系统打磨】遵循项目现有设计语言与 CSS Token，统一圆角/阴影/字号/间距，优化表单与列表的扫视效率及响应式适配。\n3. 【构建验证】确保前端类型检查与生产构建零报错，并汇总视觉与体验提升点。",
        },
        BotTemplate {
            id: "workflow-root-cause-fix",
            name: "排障根因修复 Bot",
            role: "workflow_bugfix",
            bot_kind: "workflow",
            summary: "收到项目名或报错现象后，自动查日志与最近提交定位根因，最小改动修复并补齐防回归测试。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "on-demand",
            cooldown_mins: 0,
            max_failures: 3,
            notify_condition: "按需触发，定位并修复后汇报根因与验证结果",
            default_prompt: "针对指定项目的故障或报错执行排障流水线：\n1. 【根因定位】结合报错信息、日志与最近 git 提交定位直接原因与深层根因，不猜不蒙。\n2. 【精准修复】以最小影响面修复根因，避免引入副作用。\n3. 【防回归验证】补充针对性单元测试或验证步骤，跑通构建与测试后汇报根因与修复详情。",
        },
        BotTemplate {
            id: "workflow-refactor-docs",
            name: "项目整理与重构 Bot",
            role: "workflow_refactor",
            bot_kind: "workflow",
            summary: "收到项目名后自动清理死代码、拆分臃肿大文件、消除重复逻辑并补齐清晰的架构与使用文档。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "on-demand",
            cooldown_mins: 0,
            max_failures: 3,
            notify_condition: "按需触发，整理完成后汇报重构摘要",
            default_prompt: "针对指定项目执行代码整洁与文档化流水线：\n1. 【结构梳理】找出过长文件、重复逻辑、未使用代码与过时配置。\n2. 【安全重构】按职责拆分模块、消除坏味道，保持外部行为完全一致。\n3. 【验证与文档】跑通全部测试与构建，更新 README/关键注释，并汇报整理成果。",
        },
        // === 值守 Bot（定时运维 · 后台静默巡检） ===
        BotTemplate {
            id: "sre-watchdog",
            name: "运维哨兵 Bot",
            role: "sre_watchdog",
            bot_kind: "patrol",
            summary: "定时巡检主机负载、磁盘、关键端口与错误日志；正常静默，异常时自动提议重启并加密巡检频率。",
            autonomy_level: "L2",
            tool_profile: "ops-readonly",
            cadence_hint: "every 4 hours",
            cooldown_mins: 60,
            max_failures: 3,
            notify_condition: "仅当磁盘低于 15%、关键端口离线或日志出现新增 ERROR/panic 时通知",
            default_prompt: "检查主机 CPU/内存/磁盘与本地监听端口，结合最近日志判断是否有异常；若发现故障，通过 ask_user 推送根因与重启建议，并下发反向指令将巡检加密为每小时。",
        },
        BotTemplate {
            id: "nightly-coder",
            name: "夜间研发 Bot",
            role: "nightly_coder",
            bot_kind: "patrol",
            summary: "自动领取高优待办任务，在隔离 Git Worktree 中拉起无头 CLI 编码与测试，成功后暴露手机预览链接。",
            autonomy_level: "L3",
            tool_profile: "coding-core",
            cadence_hint: "daily",
            cooldown_mins: 240,
            max_failures: 3,
            notify_condition: "仅当有高优 todo 任务被领取完成或测试失败时汇报",
            default_prompt: "扫描指定工作区中 priority=high/urgent 且状态为 todo 的任务，调用 worker_dispatch 在独立 Worktree 分支中实现并运行测试，完成后回写任务状态并附上预览链接。",
        },
        BotTemplate {
            id: "pm-guardian",
            name: "项目管家 Bot",
            role: "pm_guardian",
            bot_kind: "patrol",
            summary: "对照项目 VISION.md 与任务看板，揪出超时卡住或待验收任务，把阻塞问题变成单选题推给手机拍板。",
            autonomy_level: "L1",
            tool_profile: "patrol-only",
            cadence_hint: "daily",
            cooldown_mins: 360,
            max_failures: 3,
            notify_condition: "仅当存在超过 48 小时未更新的 in_progress 任务或待验收任务时汇报",
            default_prompt: "检查工作区任务列表与 run_timeline，识别停滞任务和待验收项；若有需要人工决策的阻塞点，生成简洁的 ask_user 选择题推送给用户。",
        },
        BotTemplate {
            id: "intel-curator",
            name: "情报策展 Bot",
            role: "intel_curator",
            bot_kind: "patrol",
            summary: "按关注主题定时检索最新开源动态与技术更新，去重过滤水文并提炼 3 句话高价值摘要。",
            autonomy_level: "L1",
            tool_profile: "full",
            cadence_hint: "daily",
            cooldown_mins: 360,
            max_failures: 3,
            notify_condition: "仅当发现 memory_notes 中未记录过的高价值新动态时推送",
            default_prompt: "围绕既定技术主题检索最新进展，过滤与 memory_notes 重复的条目，提炼核心变化并更新 memory_notes 防止重复播报。",
        },
        BotTemplate {
            id: "desktop-rpa",
            name: "桌面值守 Bot",
            role: "desktop_rpa",
            bot_kind: "patrol",
            summary: "后台无感检查本机桌面软件窗口状态，不抢鼠标；仅在出现异常弹窗时截图告警等待指令。",
            autonomy_level: "L2",
            tool_profile: "desktop-rpa",
            cadence_hint: "hourly",
            cooldown_mins: 60,
            max_failures: 3,
            notify_condition: "仅当目标窗口消失或出现报错弹窗时截图告警",
            default_prompt: "通过 desktop_windows 和 desktop_ui_tree 静默检查目标应用状态，若出现错误弹窗则截屏并通过 ask_user 询问处理方式。",
        },
        BotTemplate {
            id: "daily-chief-of-staff",
            name: "晨间跨端参谋 Bot",
            role: "chief_of_staff",
            bot_kind: "patrol",
            summary: "联动本机项目任务进度、主机健康与 Gemini 原生 Google Calendar/Gmail，每天合成一份今日优先行动简报。",
            autonomy_level: "L1",
            tool_profile: "patrol-only",
            cadence_hint: "daily",
            cooldown_mins: 720,
            max_failures: 3,
            notify_condition: "每日早间存在今日日程、重要未读邮件或本机待验收/停滞任务时汇报",
            default_prompt: "直接复用 preflight_snapshots 中的本机待验收任务、停滞任务与主机健康摘要，并结合我的 Google Calendar 今日日程与重要未读 Gmail，输出一份简洁的今日行动简报（最优先 3 件事、深度编码空档与风险提醒）。",
        },
        BotTemplate {
            id: "ci-incident-responder",
            name: "CI / 告警定位 Bot",
            role: "ci_responder",
            bot_kind: "patrol",
            summary: "配合 Gemini 邮件触发器或 [McpHome-Bot-Wake] 秒级唤醒，自动读取工作区日志与最近提交定位根因并建任务卡。",
            autonomy_level: "L2",
            tool_profile: "coding-core",
            cadence_hint: "hourly",
            cooldown_mins: 60,
            max_failures: 3,
            notify_condition: "仅当收到 CI 失败告警、唤醒邮件或检测到新增阻塞故障时汇报",
            default_prompt: "结合触发告警或 preflight_snapshots，拉取对应工作区最近日志与变更定位根因；通过 task_create 记录问题单，并用 ask_user（附带白名单修复选项）推送给我一键拍板。",
        },
        BotTemplate {
            id: "dep-radar",
            name: "依赖与开源雷达 Bot",
            role: "dep_radar",
            bot_kind: "patrol",
            summary: "结合 Gemini 全网检索与本机 Cargo.toml / package.json 依赖清单，追踪上游安全补丁与破坏性大版本。",
            autonomy_level: "L1",
            tool_profile: "ops-readonly",
            cadence_hint: "daily",
            cooldown_mins: 720,
            max_failures: 3,
            notify_condition: "仅当核心依赖发布安全更新或破坏性大版本且 memory_notes 未记录时推送",
            default_prompt: "读取目标工作区的 Cargo.toml 或 package.json 核心依赖，结合最新开源动态筛选出高优先级安全更新或破坏性升级，过滤 memory_notes 已记录项并评估升级影响。",
        },
    ]
}

pub fn find_template(id: &str) -> Option<BotTemplate> {
    let norm = id.trim().to_ascii_lowercase();
    builtin_bot_templates().into_iter().find(|t| t.id == norm)
}

pub fn validate_autonomy_level(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_uppercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_AUTONOMY_LEVELS.contains(&norm.as_str()) {
        bail!(
            "INVALID_AUTONOMY_LEVEL: '{}' (expected one of: {})",
            raw,
            ALLOWED_AUTONOMY_LEVELS.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_bot_status(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok(String::new());
    }
    if !ALLOWED_BOT_STATUSES.contains(&norm.as_str()) {
        bail!(
            "INVALID_BOT_STATUS: '{}' (expected one of: {})",
            raw,
            ALLOWED_BOT_STATUSES.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_run_outcome(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !ALLOWED_RUN_OUTCOMES.contains(&norm.as_str()) {
        bail!(
            "INVALID_OUTCOME: '{}' (expected one of: {})",
            raw,
            ALLOWED_RUN_OUTCOMES.join(", ")
        );
    }
    Ok(norm)
}

pub fn validate_remote_schedule_status(raw: &str) -> Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Ok("active".to_string());
    }
    if !ALLOWED_REMOTE_SCHEDULE_STATUSES.contains(&norm.as_str()) {
        bail!(
            "INVALID_REMOTE_SCHEDULE_STATUS: '{}' (expected one of: {})",
            raw,
            ALLOWED_REMOTE_SCHEDULE_STATUSES.join(", ")
        );
    }
    Ok(norm)
}

pub fn compute_recommended_cadence(min_cooldown_mins: Option<i64>) -> (&'static str, &'static str) {
    match min_cooldown_mins {
        None => ("0 9 * * *", "已暂停（当前无运行中 Bot）"),
        Some(m) if m <= 15 => ("*/10 * * * *", "每 10 分钟一次"),
        Some(m) if m <= 45 => ("*/30 * * * *", "每 30 分钟一次"),
        Some(m) if m <= 90 => ("0 * * * *", "每小时一次（适配高频 Bot）"),
        Some(m) if m <= 240 => ("0 */4 * * *", "每 4 小时一次"),
        Some(_) => ("0 9 * * *", "每天一次（早 9 点）"),
    }
}

/// Derive a deterministic, persistent per-Bot webhook token from the server's admin password hash.
/// Automatically rotates if the admin password changes and requires zero schema migration.
pub fn compute_bot_webhook_token(admin_password_hash: &str, bot_id: &str) -> String {
    let bid = bot_id.trim().to_ascii_uppercase();
    let digest = crate::config::sha256_hex(&format!(
        "mcp-bot-webhook-v1:{}:{}",
        admin_password_hash.trim(),
        bid
    ));
    digest.chars().take(32).collect()
}

pub fn verify_bot_webhook_token(admin_password_hash: &str, bot_id: &str, provided: &str) -> bool {
    let expected = compute_bot_webhook_token(admin_password_hash, bot_id);
    let a = expected.as_bytes();
    let b = provided.trim().as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Serialize)]
pub struct BotSyncStatePayload {
    pub server_time_utc: String,
    pub heartbeat_meta: BotHeartbeatMeta,
    pub account_heartbeats: Vec<BotAccountHeartbeatRecord>,
    pub remote_schedules: Vec<RemoteScheduleRecord>,
    pub pending_directives: Vec<ScheduleDirectiveRecord>,
    pub all_directives: Vec<ScheduleDirectiveRecord>,
    pub active_bot_count: usize,
    pub total_bot_count: usize,
    pub min_cooldown_mins: Option<i64>,
    pub recommended_cron: String,
    pub recommended_cadence: String,
    pub loop_health: String,
    pub deadlock_warning: bool,
    pub room_latest_activity: std::collections::HashMap<String, String>,
    pub room_active_counts: std::collections::HashMap<String, crate::db::ActiveDispatchCount>,
    pub bot_active_counts: std::collections::HashMap<String, crate::db::ActiveDispatchCount>,
}

pub fn build_sync_state(state: &Arc<AppState>) -> Result<BotSyncStatePayload> {
    let now = Utc::now();
    let bots = state.db.list_bot_blueprints(None, None, 200)?;
    let total_bot_count = bots.len();
    let active_bots: Vec<&BotBlueprintRecord> =
        bots.iter().filter(|b| b.status == "active").collect();
    let active_bot_count = active_bots.len();
    let min_cooldown_mins = active_bots.iter().map(|b| b.cooldown_mins.max(0)).min();
    let (rec_cron, rec_cadence) = compute_recommended_cadence(min_cooldown_mins);

    let heartbeat_meta = state.db.get_bot_heartbeat_meta()?;
    let account_heartbeats = state.db.list_bot_account_heartbeats(100)?;
    let remote_schedules = state.db.list_remote_schedules(50)?;
    let all_directives = state.db.list_schedule_directives(None, 50)?;
    let pending_directives: Vec<ScheduleDirectiveRecord> = all_directives
        .iter()
        .filter(|d| d.status == "pending")
        .cloned()
        .collect();

    let has_active_remote = remote_schedules.iter().any(|s| s.status == "active");
    let has_paused_remote =
        !has_active_remote && remote_schedules.iter().any(|s| s.status == "paused");

    let stale_window_mins = min_cooldown_mins
        .unwrap_or(0)
        .saturating_mul(2)
        .saturating_add(120)
        .max(26 * 60);

    let recent_heartbeat = heartbeat_meta
        .last_heartbeat_at
        .as_deref()
        .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| now - dt.with_timezone(&Utc) <= Duration::minutes(stale_window_mins))
        .unwrap_or(false);

    let loop_health = if has_paused_remote {
        "paused"
    } else if recent_heartbeat || has_active_remote {
        if heartbeat_meta.last_heartbeat_at.is_some() && !recent_heartbeat {
            "stale"
        } else {
            "active"
        }
    } else if heartbeat_meta.last_heartbeat_at.is_some() {
        "stale"
    } else {
        "unbound"
    };

    let deadlock_warning = !pending_directives.is_empty() && loop_health != "active";
    let room_latest_activity = state
        .db
        .latest_dispatch_activity_by_workspace()
        .unwrap_or_default();
    let (room_active_counts, bot_active_counts) = state
        .db
        .active_dispatch_counts()
        .unwrap_or_default();

    Ok(BotSyncStatePayload {
        server_time_utc: now.to_rfc3339(),
        heartbeat_meta,
        account_heartbeats,
        remote_schedules,
        pending_directives,
        all_directives,
        active_bot_count,
        total_bot_count,
        min_cooldown_mins,
        recommended_cron: rec_cron.to_string(),
        recommended_cadence: rec_cadence.to_string(),
        loop_health: loop_health.to_string(),
        deadlock_warning,
        room_latest_activity,
        room_active_counts,
        bot_active_counts,
    })
}

/// Returns true if an active bot is due to run (not inside its cooldown window).
pub fn is_bot_due(bot: &BotBlueprintRecord, now: DateTime<Utc>) -> bool {
    if bot.status != "active" {
        return false;
    }
    // On-demand workflow bots never fire background scheduled patrols; they only respond to dispatches.
    if bot.bot_kind == "workflow" {
        return false;
    }
    if bot.cooldown_mins <= 0 {
        return true;
    }
    let Some(ref last) = bot.last_run_at else {
        return true;
    };
    let Ok(last_dt) = DateTime::parse_from_rfc3339(last) else {
        return true;
    };
    now >= last_dt.with_timezone(&Utc) + Duration::minutes(bot.cooldown_mins)
}

#[derive(Debug, Clone, Serialize)]
pub struct StagedPublishEntry {
    pub id: String,
    pub name: String,
    pub workspace: String,
    pub watermark: String,
    pub pending_publish: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BotHeartbeatIdentityCheck {
    pub caller_account: String,
    pub requested_owner_account: String,
    pub effective_owner_account: String,
    pub matched: bool,
    pub mismatch_reason: String,
    pub scoped_bot_ids: Vec<String>,
    pub matched_bot_ids: Vec<String>,
    pub verify_only: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BotHeartbeatOptions<'a> {
    pub workspace: Option<&'a str>,
    pub limit: usize,
    pub peer_client: Option<&'a str>,
    pub owner_account: Option<&'a str>,
    pub caller_account: Option<&'a str>,
    pub bot_ids: Vec<String>,
    pub include_global: bool,
    pub verify_only: bool,
    pub dry_run: bool,
}

/// Produce a Gmail-search-safe indivisible token (e.g. `McpHomeWake_flowpic` or `McpHomeWake_global`)
/// avoiding brackets/colons/hyphens that Gmail query tokenization may split or negate.
pub fn sanitize_ws_wake_token(workspace: &str) -> String {
    let raw = workspace.trim();
    if raw.is_empty() || raw == "__global__" {
        return "McpHomeWake_global".to_string();
    }
    let clean: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "McpHomeWake_global".to_string()
    } else {
        format!("McpHomeWake_{}", trimmed)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BotPreflightSnapshot {
    pub bot_id: String,
    pub role: String,
    pub workspace: String,
    pub triggered: bool,
    pub summary: String,
    pub metrics: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct BotHeartbeatPayload {
    pub server_time_utc: String,
    pub needs_attention: bool,
    pub attention_reasons: Vec<String>,
    pub unbound_legacy_bot_count: usize,
    pub identity_check: BotHeartbeatIdentityCheck,
    pub due_bots: Vec<BotBlueprintRecord>,
    pub pending_dispatches: Vec<BotDispatchMessageRecord>,
    pub preflight_snapshots: Vec<BotPreflightSnapshot>,
    pub staged_publish_bots: Vec<StagedPublishEntry>,
    pub active_patrol_cards: Vec<PatrolCardRecord>,
    pub cooling_down_count: usize,
    pub tripped_bots: Vec<BotBlueprintRecord>,
    pub pending_directives: Vec<ScheduleDirectiveRecord>,
    pub answered_questions: Vec<AsyncQuestionRecord>,
    pub active_workers: Vec<CliWorkerRecord>,
    pub agent_instructions: String,
}

pub fn truncate_utf8(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}... [truncated]", prefix)
    } else {
        prefix
    }
}

pub fn append_memory_timeline(
    existing: &str,
    entry: &str,
    now: DateTime<Utc>,
    max_entries: usize,
) -> String {
    let clean_entry = entry.replace(['\r', '\n'], " ").trim().to_string();
    if clean_entry.is_empty() {
        return existing.to_string();
    }
    let stamp = now.format("%Y-%m-%d %H:%M UTC");
    let line = format!("[{}] {}", stamp, truncate_utf8(&clean_entry, 240));
    let mut lines: Vec<String> = existing
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    lines.push(line);
    let cap = max_entries.clamp(1, 50);
    if lines.len() > cap {
        let drop_n = lines.len() - cap;
        lines.drain(0..drop_n);
    }
    lines.join("\n")
}

pub fn trim_active_workers(
    workers: Vec<CliWorkerRecord>,
    now: DateTime<Utc>,
) -> Vec<CliWorkerRecord> {
    let cutoff = now - Duration::hours(24);
    workers
        .into_iter()
        .filter(|w| {
            if w.status == "running" {
                return true;
            }
            let ts = w
                .finished_at
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(w.created_at.as_str());
            DateTime::parse_from_rfc3339(ts)
                .map(|dt| dt.with_timezone(&Utc) >= cutoff)
                .unwrap_or(false)
        })
        .map(|mut w| {
            w.prompt = truncate_utf8(&w.prompt, 200);
            w.output_tail = truncate_utf8(&w.output_tail, 300);
            w
        })
        .collect()
}

fn collect_sre_preflight(bot: &BotBlueprintRecord) -> BotPreflightSnapshot {
    use sysinfo::{Disks, System};
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    let used_mb = sys.used_memory() / (1024 * 1024);
    let mem_pct = if total_mb > 0 {
        (used_mb as f64 / total_mb as f64) * 100.0
    } else {
        0.0
    };
    let disks = Disks::new_with_refreshed_list();
    let mut low_disks: Vec<serde_json::Value> = Vec::new();
    for d in disks.list() {
        let total = d.total_space();
        if total == 0 {
            continue;
        }
        let avail = d.available_space();
        let free_pct = (avail as f64 / total as f64) * 100.0;
        if free_pct < 15.0 {
            low_disks.push(serde_json::json!({
                "mount": d.mount_point().to_string_lossy(),
                "avail_gb": format!("{:.2}", avail as f64 / 1_073_741_824.0),
                "total_gb": format!("{:.2}", total as f64 / 1_073_741_824.0),
                "free_pct": format!("{:.1}", free_pct),
            }));
        }
    }
    let triggered = !low_disks.is_empty() || mem_pct >= 92.0;
    let summary = if triggered {
        format!(
            "主机预检异常：内存 {:.1}% ({}/{} MB)，低空间磁盘 {} 个",
            mem_pct,
            used_mb,
            total_mb,
            low_disks.len()
        )
    } else {
        format!(
            "主机预检正常：内存 {:.1}% ({}/{} MB)，所有磁盘剩余 >= 15%",
            mem_pct, used_mb, total_mb
        )
    };
    BotPreflightSnapshot {
        bot_id: bot.id.clone(),
        role: bot.role.clone(),
        workspace: bot.workspace.clone(),
        triggered,
        summary,
        metrics: serde_json::json!({
            "memory_used_mb": used_mb,
            "memory_total_mb": total_mb,
            "memory_pct": format!("{:.1}", mem_pct),
            "low_disks": low_disks,
        }),
    }
}

fn collect_tasks_preflight(
    state: &Arc<AppState>,
    bot: &BotBlueprintRecord,
    now: DateTime<Utc>,
) -> Option<BotPreflightSnapshot> {
    let cfg = state.config.try_read().ok()?;
    let target_ws: Vec<(&str, &std::path::Path)> = if !bot.workspace.trim().is_empty() {
        cfg.find_workspace(bot.workspace.trim())
            .map(|w| vec![(w.name.as_str(), std::path::Path::new(w.path.as_str()))])
            .unwrap_or_default()
    } else {
        cfg.workspaces
            .iter()
            .take(10)
            .map(|w| (w.name.as_str(), std::path::Path::new(w.path.as_str())))
            .collect()
    };
    if target_ws.is_empty() {
        return None;
    }
    let stale_cutoff = now - Duration::hours(48);
    let mut in_review_ids: Vec<String> = Vec::new();
    let mut stale_in_progress_ids: Vec<String> = Vec::new();
    let mut high_todo_ids: Vec<String> = Vec::new();

    for (ws_name, root) in target_ws {
        let tasks_dir = root.join(".mcp-server-box").join("tasks");
        let Ok(rd) = std::fs::read_dir(&tasks_dir) else {
            continue;
        };
        for entry in rd.flatten().take(200) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut status = String::new();
            let mut priority = String::new();
            for line in text.lines().take(20) {
                let l = line.trim();
                if let Some(v) = l.strip_prefix("status:") {
                    status = v.trim().trim_matches('"').to_ascii_lowercase();
                } else if let Some(v) = l.strip_prefix("priority:") {
                    priority = v.trim().trim_matches('"').to_ascii_lowercase();
                }
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("task");
            let tag = format!("{}:{}", ws_name, stem);
            if status == "in_review" {
                in_review_ids.push(tag);
            } else if status == "in_progress" {
                let is_stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .map(|mt| DateTime::<Utc>::from(mt) < stale_cutoff)
                    .unwrap_or(false);
                if is_stale {
                    stale_in_progress_ids.push(tag);
                }
            } else if status == "todo" && (priority == "high" || priority == "urgent") {
                high_todo_ids.push(tag);
            }
        }
    }

    let triggered = if bot.role == "nightly_coder" {
        !high_todo_ids.is_empty()
    } else {
        !in_review_ids.is_empty() || !stale_in_progress_ids.is_empty()
    };
    let summary = format!(
        "任务预检：待验收 {} 项，超48h停滞 {} 项，高优待办 {} 项",
        in_review_ids.len(),
        stale_in_progress_ids.len(),
        high_todo_ids.len()
    );
    Some(BotPreflightSnapshot {
        bot_id: bot.id.clone(),
        role: bot.role.clone(),
        workspace: bot.workspace.clone(),
        triggered,
        summary,
        metrics: serde_json::json!({
            "in_review_count": in_review_ids.len(),
            "in_review_sample": in_review_ids.into_iter().take(10).collect::<Vec<_>>(),
            "stale_in_progress_count": stale_in_progress_ids.len(),
            "stale_in_progress_sample": stale_in_progress_ids.into_iter().take(10).collect::<Vec<_>>(),
            "high_todo_count": high_todo_ids.len(),
            "high_todo_sample": high_todo_ids.into_iter().take(10).collect::<Vec<_>>(),
        }),
    })
}

fn collect_local_preflight(
    state: &Arc<AppState>,
    bot: &BotBlueprintRecord,
    now: DateTime<Utc>,
) -> Option<BotPreflightSnapshot> {
    match bot.role.as_str() {
        "sre_watchdog" => Some(collect_sre_preflight(bot)),
        "pm_guardian" | "nightly_coder" | "ci_responder" => {
            collect_tasks_preflight(state, bot, now)
        }
        "chief_of_staff" => {
            let sre = collect_sre_preflight(bot);
            let tasks = collect_tasks_preflight(state, bot, now);
            let triggered = sre.triggered || tasks.as_ref().map(|t| t.triggered).unwrap_or(false);
            let summary = match &tasks {
                Some(t) => format!("{}；{}", t.summary, sre.summary),
                None => sre.summary.clone(),
            };
            Some(BotPreflightSnapshot {
                bot_id: bot.id.clone(),
                role: bot.role.clone(),
                workspace: bot.workspace.clone(),
                triggered,
                summary,
                metrics: serde_json::json!({
                    "sre": sre.metrics,
                    "tasks": tasks.map(|t| t.metrics).unwrap_or(serde_json::Value::Null),
                }),
            })
        }
        _ => None,
    }
}

/// 60-second zero-token local preflight watchdog for `builtin:bot-factory`.
/// Runs local Rust sensors (disk/memory/tasks) with zero LLM cost; when a due bot triggers
/// and exceeds its wake cooldown, optionally stages a hybrid local Magpie triage summary
/// and fires a `[McpHome-Bot-Wake]` SMTP email to wake Gemini's email-based schedule in seconds.
pub fn spawn_bot_watchdog(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut last_wake: std::collections::HashMap<String, DateTime<Utc>> =
            std::collections::HashMap::new();
        // Per-workspace auto-retry tracker for unacknowledged dispatches: (retry_count, last_retry_at)
        let mut dispatch_retry: std::collections::HashMap<String, (u32, DateTime<Utc>)> =
            std::collections::HashMap::new();
        // Skip immediate tick right at boot
        interval.tick().await;
        loop {
            interval.tick().await;
            if !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
                .await
            {
                continue;
            }
            let st_scan = Arc::clone(&state);
            let triggered_items: Vec<(BotBlueprintRecord, BotPreflightSnapshot)> =
                match tokio::task::spawn_blocking(move || {
                    let now = Utc::now();
                    let bots = st_scan
                        .db
                        .list_bot_blueprints(Some("active"), None, 100)
                        .unwrap_or_default();
                    let mut hits = Vec::new();
                    for bot in bots {
                        if !is_bot_due(&bot, now) {
                            continue;
                        }
                        if let Some(snap) = collect_local_preflight(&st_scan, &bot, now) {
                            if snap.triggered {
                                hits.push((bot, snap));
                            }
                        }
                    }
                    hits
                })
                .await
                {
                    Ok(v) => v,
                    Err(_) => continue,
                };

            let now = Utc::now();
            // Prune stale watchdog entries older than 7 days to keep memory bounded
            last_wake.retain(|_, ts| now - *ts < Duration::days(7));
            for (bot, snap) in triggered_items {
                let wake_cd_mins = bot.cooldown_mins.max(15);
                if let Some(prev) = last_wake.get(&bot.id) {
                    if now - *prev < Duration::minutes(wake_cd_mins) {
                        continue;
                    }
                }

                // Hybrid L1 triage: if Magpie is enabled and pending_publish is empty, stage compact preflight summary
                if bot.pending_publish.trim().is_empty() && state.is_magpie_enabled().await {
                    let staged = format!(
                        "[本地哨兵预检 {}] {} | {}",
                        now.format("%H:%M UTC"),
                        bot.name,
                        snap.summary
                    );
                    let bid = bot.id.clone();
                    let _ = state
                        .db
                        .run(move |db| {
                            db.update_bot_blueprint_patrol_state(&bid, None, None, Some(&staged))
                        })
                        .await;
                }

                let ws_tag = if bot.workspace.trim().is_empty() {
                    "global"
                } else {
                    bot.workspace.trim()
                };
                let hb_ws = if bot.workspace.trim().is_empty() {
                    "__global__"
                } else {
                    bot.workspace.trim()
                };
                let ws_token = sanitize_ws_wake_token(&bot.workspace);
                let subject = format!(
                    "[McpHome-Bot-Wake][WS:{}][{}] {} {}",
                    ws_tag, bot.id, ws_token, bot.name
                );
                let body = format!(
                    "McpHome 本地零 Token 哨兵检测到异常触发，请云端 AI 立即连回 McpHome 接管研判：\n\nBot ID: {}\n名称: {}\n角色: {}\n工作区: {}\n预检摘要: {}\n指标快照: {}\n\n建议动作: 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\", bot_id=\"{}\") 读取完整上下文并汇报。",
                    bot.id,
                    bot.name,
                    bot.role,
                    ws_tag,
                    snap.summary,
                    snap.metrics,
                    hb_ws,
                    bot.id
                );
                match crate::ops_toolbox::send_bot_wake_email(&state, &subject, &body).await {
                    Ok(true) => {
                        last_wake.insert(bot.id.clone(), now);
                        tracing::info!(bot_id = %bot.id, workspace = %ws_tag, "Sent [McpHome-Bot-Wake] email for triggered bot");
                        let ws_db = bot.workspace.clone();
                        let bid_db = bot.id.clone();
                        let bname_db = bot.name.clone();
                        let msg_db = format!("本地哨兵触发异常并已发送秒级唤醒邮件 ({})：{}", subject, snap.summary);
                        let _ = state
                            .db
                            .run(move |db| {
                                let did = db.next_bot_dispatch_id()?;
                                db.append_bot_dispatch_message(
                                    &did, &ws_db, &bid_db, &bname_db, "mail_sent", "system",
                                    &msg_db, "mail_sent",
                                )
                            })
                            .await;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!(bot_id = %bot.id, error = %e, "Failed to send [McpHome-Bot-Wake] email");
                    }
                }
            }

            // Self-heal orphaned `queued` dispatches whose predecessor timed out (> 30m) or disappeared
            let queued_workspaces = state
                .db
                .run(|db| db.list_queued_dispatch_workspaces())
                .await
                .unwrap_or_default();
            for q_ws in queued_workspaces {
                let ws_chk = q_ws.clone();
                let still_inflight = state
                    .db
                    .run(move |db| db.has_inflight_workspace_dispatch(&ws_chk))
                    .await
                    .unwrap_or(true);
                if !still_inflight {
                    let ws_prom = q_ws.clone();
                    if let Ok(Some(next_d)) = state
                        .db
                        .run(move |db| db.promote_next_queued_workspace_dispatch(&ws_prom))
                        .await
                    {
                        let _ = send_room_nudge_email(&state, &q_ws, &[next_d], None).await;
                    }
                }
            }

            // Auto-retry coalesced wake emails for chatroom dispatches stuck unacknowledged >= 5 mins
            // (recovers cleanly from upstream Gmail email-trigger debounce/rate-limiting)
            let pending_all = state
                .db
                .run(|db| db.list_pending_bot_dispatches(None, 50))
                .await
                .unwrap_or_default();
            let mut stuck_by_ws: std::collections::HashMap<String, Vec<BotDispatchMessageRecord>> =
                std::collections::HashMap::new();
            for d in pending_all {
                if d.status == "pending" || d.status == "mail_sent" {
                    stuck_by_ws.entry(d.workspace.clone()).or_default().push(d);
                }
            }
            // Clear retry state for workspaces that no longer have unacknowledged dispatches
            dispatch_retry.retain(|ws, _| stuck_by_ws.contains_key(ws));
            for (ws_key, items) in stuck_by_ws {
                let oldest_age_ok = items.iter().any(|d| {
                    DateTime::parse_from_rfc3339(&d.created_at)
                        .map(|t| now - t.with_timezone(&Utc) >= Duration::minutes(5))
                        .unwrap_or(false)
                });
                if !oldest_age_ok {
                    continue;
                }
                let (prev_count, prev_ts) = dispatch_retry
                    .get(&ws_key)
                    .copied()
                    .unwrap_or((0, now - Duration::hours(1)));
                if prev_count >= 3 || now - prev_ts < Duration::minutes(8) {
                    continue;
                }
                let attempt = prev_count + 1;
                if let Ok(true) = send_room_nudge_email(&state, &ws_key, &items, Some(attempt)).await {
                    dispatch_retry.insert(ws_key, (attempt, now));
                }
            }
        }
    });
}

/// Send a coalesced wake email for unacknowledged pending dispatches in a room
/// (used by both the 60s watchdog auto-retry and the manual "补发唤醒" button).
pub async fn send_room_nudge_email(
    state: &Arc<AppState>,
    workspace: &str,
    items: &[BotDispatchMessageRecord],
    auto_attempt: Option<u32>,
) -> Result<bool> {
    if items.is_empty() {
        return Ok(false);
    }
    let norm_ws = if workspace.trim() == "__global__" {
        String::new()
    } else {
        workspace.trim().to_string()
    };
    let ws_tag = if norm_ws.is_empty() {
        "global"
    } else {
        norm_ws.as_str()
    };
    let hb_ws_arg = if norm_ws.is_empty() {
        "__global__"
    } else {
        norm_ws.as_str()
    };
    let ws_token = sanitize_ws_wake_token(&norm_ws);
    // Include McpHomeWake_global when any pending dispatch targets a workflow bot so global Gemini triggers catch retries too
    let has_workflow_item = {
        let bids: Vec<String> = items
            .iter()
            .map(|d| d.bot_id.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect();
        if bids.is_empty() {
            false
        } else {
            state
                .db
                .run(move |db| {
                    for bid in bids {
                        if let Ok(Some(b)) = db.get_bot_blueprint(&bid) {
                            if b.bot_kind == "workflow" {
                                return Ok(true);
                            }
                        }
                    }
                    Ok(false)
                })
                .await
                .unwrap_or(false)
        }
    };
    let wake_tokens = if has_workflow_item && ws_token != "McpHomeWake_global" {
        format!("McpHomeWake_global {}", ws_token)
    } else {
        ws_token
    };
    let ids: Vec<&str> = items.iter().map(|d| d.dispatch_id.as_str()).collect();
    let tag = match auto_attempt {
        Some(n) => format!("Retry-{}", n),
        None => "Nudge".to_string(),
    };
    let subject = format!(
        "[McpHome-Bot-Wake][WS:{}][{}] {} 补发唤醒 ({} 条待接单: {})",
        ws_tag,
        tag,
        wake_tokens,
        items.len(),
        ids.join(",")
    );
    let mut lines = Vec::new();
    for d in items {
        lines.push(format!("- [{}] {}", d.dispatch_id, d.content));
    }
    let body = format!(
        "以下任务在 McpHome「{}」值班室仍处于待接单状态，请云端 AI 立即接管处理：\n\n{}\n\n执行步骤:\n1. 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\") 一次性领取全部待办（自动回写「已接单」）。\n2. 完成后调用 bot_record_run(dispatch_id=\"...\", outcome=\"ok\", stage=\"done\", summary=\"...\", memory_mode=\"append\") 回传结果。",
        ws_tag,
        lines.join("\n"),
        hb_ws_arg
    );
    let sent = crate::ops_toolbox::send_bot_wake_email(state, &subject, &body).await?;
    if sent {
        let first = &items[0];
        let did_db = first.dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = first.bot_id.clone();
        let bname_db = first.bot_name.clone();
        let note = match auto_attempt {
            Some(n) => format!(
                "超过 5 分钟未接单，本地哨兵已自动补发第 {} 次唤醒邮件（合并 {} 条：{}）",
                n,
                items.len(),
                ids.join("、")
            ),
            None => format!(
                "已手动补发唤醒邮件（合并 {} 条待接单：{}）",
                items.len(),
                ids.join("、")
            ),
        };
        let _ = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db, &ws_db, &bid_db, &bname_db, "mail_sent", "system", &note, "mail_sent",
                )
            })
            .await;
    }
    Ok(sent)
}

pub async fn nudge_room_dispatches(state: &Arc<AppState>, workspace: &str) -> Result<serde_json::Value> {
    let ws_query = if workspace.trim().is_empty() {
        "__global__".to_string()
    } else {
        workspace.trim().to_string()
    };
    let items: Vec<BotDispatchMessageRecord> = state
        .db
        .run(move |db| db.list_pending_bot_dispatches(Some(&ws_query), 20))
        .await?
        .into_iter()
        .filter(|d| d.status == "pending" || d.status == "mail_sent")
        .collect();
    if items.is_empty() {
        return Ok(serde_json::json!({
            "sent": false,
            "count": 0,
            "detail": "当前聊天室没有待接单任务，无需补发唤醒",
        }));
    }
    let sent = send_room_nudge_email(state, workspace, &items, None).await?;
    Ok(serde_json::json!({
        "sent": sent,
        "count": items.len(),
        "detail": if sent {
            format!("已补发唤醒邮件（合并 {} 条待接单任务）", items.len())
        } else {
            "SMTP 未启用或未配置收件人".to_string()
        },
    }))
}

/// Sync a Bot dispatch stage transition (`received`, `working`, `done`, `failed`) back into its
/// linked project Markdown task file (if any) so detailed progress lives inside the unified Tasks board.
pub async fn sync_dispatch_stage_to_task(
    state: &Arc<AppState>,
    dispatch_id: &str,
    stage: &str,
    actor: &str,
    note: &str,
) {
    let did = dispatch_id.trim().to_ascii_uppercase();
    if did.is_empty() {
        return;
    }
    let root = state
        .db
        .run(move |db| db.get_bot_dispatch_root(&did))
        .await
        .ok()
        .flatten();
    let Some(root) = root else {
        return;
    };
    let ws_name = root.workspace.trim().to_string();
    let task_id = root.task_id.trim().to_string();
    if ws_name.is_empty() {
        return;
    }
    if !task_id.is_empty() {
        let ws_root = {
            let cfg = state.config.read().await;
            cfg.workspaces
                .iter()
                .find(|w| w.name == ws_name || w.aliases.iter().any(|a| a == &ws_name))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(ws_root) = ws_root {
            let next_status = match stage.trim().to_ascii_lowercase().as_str() {
                "received" | "working" => Some("in_progress".to_string()),
                "done" => Some("in_review".to_string()),
                "failed" => Some("blocked".to_string()),
                _ => None,
            };
            let clean_note = format!("[Bot {} · {}] {}", root.dispatch_id, stage, note.trim());
            let patch = crate::tasks::TaskUpdatePatch {
                status: next_status,
                progress_note: Some(clean_note),
                actor: Some(if actor.trim().is_empty() {
                    "Bot".to_string()
                } else {
                    actor.trim().to_string()
                }),
                ..Default::default()
            };
            let _ = tokio::task::spawn_blocking(move || {
                crate::tasks::update_workspace_task(&ws_root, &task_id, patch)
            })
            .await;
        }
    }

    // Always auto-promote next queued dispatch for this workspace when the running task finishes,
    // even if the finished dispatch had no linked Markdown task_id.
    let stage_lc = stage.trim().to_ascii_lowercase();
    if stage_lc == "done" || stage_lc == "failed" {
        let ws_q = ws_name.clone();
        if let Ok(Some(next_d)) = state
            .db
            .run(move |db| {
                if db.find_running_workspace_dispatch(&ws_q)?.is_some() {
                    return Ok(None);
                }
                db.promote_next_queued_workspace_dispatch(&ws_q)
            })
            .await
        {
            let ws_token = sanitize_ws_wake_token(&next_d.workspace);
            let subject = format!(
                "[McpHome-Bot-Wake][WS:{}][{}] McpHomeWake_global {} 排队任务自动接力 ({})",
                next_d.workspace, next_d.dispatch_id, ws_token, next_d.bot_name
            );
            let body = format!(
                "项目「{}」前序任务已完成，排队任务 {} 已自动转为待执行：\n\n工作区: {}\n目标 Bot: {} ({})\n任务内容:\n{}\n\n请调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"__global__\") 或指定 workspace=\"{}\" 接管执行。",
                next_d.workspace,
                next_d.dispatch_id,
                next_d.workspace,
                next_d.bot_name,
                next_d.bot_id,
                next_d.content,
                next_d.workspace
            );
            let wake_sent = crate::ops_toolbox::send_bot_wake_email(state, &subject, &body)
                .await
                .unwrap_or(false);
            let did_n = next_d.dispatch_id.clone();
            let ws_n = next_d.workspace.clone();
            let bid_n = next_d.bot_id.clone();
            let bname_n = next_d.bot_name.clone();
            let (stage_n, status_n, note_n) = if wake_sent {
                (
                    "mail_sent",
                    "mail_sent",
                    format!("前序任务已结束，已自动将排队任务 {} 唤醒接力执行", did_n),
                )
            } else {
                (
                    "system",
                    "pending",
                    format!(
                        "前序任务已结束，排队任务 {} 已转为待执行（未发送唤醒邮件，等待定时巡检领取）",
                        did_n
                    ),
                )
            };
            let _ = state
                .db
                .run(move |db| {
                    db.append_bot_dispatch_message(
                        &did_n, &ws_n, &bid_n, &bname_n, stage_n, "system", &note_n, status_n,
                    )
                })
                .await;
        }
    }

    // Zoes-style Delegation Auto-Aggregation: if this settled dispatch is a delegated child,
    // automatically report its outcome back onto the parent dispatch timeline.
    if stage == "done" || stage == "failed" {
        notify_parent_on_child_settle(state, dispatch_id, stage, note).await;
    }
}

pub const MAX_DELEGATION_DEPTH: usize = 3;
pub const MAX_DELEGATED_CHILDREN: usize = 6;

/// Delegate a sub-task from an existing parent dispatch (`D-xxx`) to another Bot or workspace,
/// enforcing Zoes-style depth (<= 3) and fan-out (<= 6) guardrails.
pub async fn delegate_bot_subtask(
    state: &Arc<AppState>,
    parent_dispatch_id: &str,
    workspace: &str,
    bot_id: &str,
    content: &str,
    send_wake_email: bool,
) -> Result<serde_json::Value> {
    let pid = parent_dispatch_id.trim().to_ascii_uppercase();
    if pid.is_empty() {
        bail!("parent_dispatch_id 不能为空");
    }
    let pid_chk = pid.clone();
    let (parent_root, depth, existing_children) = state
        .db
        .run(move |db| {
            let root = db.get_bot_dispatch_root(&pid_chk)?;
            let depth = db.dispatch_delegation_depth(&pid_chk)?;
            let children = db.list_child_bot_dispatches(&pid_chk)?;
            Ok((root, depth, children))
        })
        .await?;
    let Some(parent_root) = parent_root else {
        bail!("主任务 {} 不存在", pid);
    };
    if depth >= MAX_DELEGATION_DEPTH {
        bail!(
            "委派深度已达上限（最大 {} 层），禁止继续嵌套委派以防死循环",
            MAX_DELEGATION_DEPTH
        );
    }
    if existing_children.len() >= MAX_DELEGATED_CHILDREN {
        bail!(
            "主任务 {} 的委派子任务数已达上限（最多 {} 个）",
            pid,
            MAX_DELEGATED_CHILDREN
        );
    }
    let target_ws = if workspace.trim().is_empty() {
        parent_root.workspace.clone()
    } else {
        workspace.trim().to_string()
    };
    if !bot_id.trim().is_empty() {
        let bid_chk = bot_id.trim().to_ascii_uppercase();
        if let Some(tb) = state.db.run(move |db| db.get_bot_blueprint(&bid_chk)).await? {
            if tb.status != "active" {
                bail!(
                    "目标 Bot '{}' ({}) 当前状态为 {}，请先启用后再委派",
                    tb.name,
                    tb.id,
                    tb.status
                );
            }
        }
    }
    let mut res = dispatch_bot_task(state, &target_ws, bot_id, content, send_wake_email, None).await?;
    let child_did = res
        .get("dispatch_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !child_did.is_empty() {
        let child_did_db = child_did.clone();
        let pid_db = pid.clone();
        let _ = state
            .db
            .run(move |db| db.set_bot_dispatch_parent_id(&child_did_db, &pid_db))
            .await;

        let child_bot_name = res
            .get("message")
            .and_then(|m| m.get("bot_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Bot")
            .to_string();
        let p_ws = parent_root.workspace.clone();
        let p_bid = parent_root.bot_id.clone();
        let p_bname = parent_root.bot_name.clone();
        let p_status = parent_root.status.clone();
        let pid_log = pid.clone();
        let ws_label = if target_ws.is_empty() || target_ws == "__global__" {
            "全局主机"
        } else {
            &target_ws
        };
        let note = format!(
            "已委派子任务 {} → {}（项目：{}）：{}",
            child_did,
            child_bot_name,
            ws_label,
            truncate_utf8(content.trim(), 120)
        );
        let _ = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &pid_log,
                    &p_ws,
                    &p_bid,
                    &p_bname,
                    "system",
                    "system",
                    &note,
                    &p_status,
                )
            })
            .await;
    }
    if let Some(obj) = res.as_object_mut() {
        obj.insert("parent_dispatch_id".to_string(), serde_json::json!(pid));
        obj.insert("delegation_depth".to_string(), serde_json::json!(depth + 1));
    }
    Ok(res)
}

/// Automatically report a settled child dispatch (`done` / `failed`) back to its parent dispatch,
/// and append a consolidated aggregation summary once all delegated children have settled.
pub async fn notify_parent_on_child_settle(
    state: &Arc<AppState>,
    child_dispatch_id: &str,
    child_stage: &str,
    child_summary: &str,
) {
    let cid = child_dispatch_id.trim().to_ascii_uppercase();
    if cid.is_empty() {
        return;
    }
    let cid_q = cid.clone();
    let Some(child_root) = state
        .db
        .run(move |db| db.get_bot_dispatch_root(&cid_q))
        .await
        .ok()
        .flatten()
    else {
        return;
    };
    let pid = child_root.parent_dispatch_id.trim().to_ascii_uppercase();
    if pid.is_empty() {
        return;
    }
    let pid_q = pid.clone();
    let Ok((Some(parent_root), siblings)) = state
        .db
        .run(move |db| {
            let p = db.get_bot_dispatch_root(&pid_q)?;
            let children = db.list_child_bot_dispatches(&pid_q)?;
            Ok((p, children))
        })
        .await
    else {
        return;
    };
    let total = siblings.len();
    let settled = siblings
        .iter()
        .filter(|s| matches!(s.status.as_str(), "done" | "failed" | "cancelled"))
        .count();
    let failed_cnt = siblings.iter().filter(|s| s.status == "failed").count();
    let cancelled_cnt = siblings.iter().filter(|s| s.status == "cancelled").count();
    let succeeded_cnt = siblings.iter().filter(|s| s.status == "done").count();
    let status_zh = match child_stage {
        "failed" => "失败",
        "cancelled" => "已取消",
        _ => "已完成",
    };
    let mut note = format!(
        "子任务 {}（{}）{}（进度 {}/{}）：{}",
        cid,
        child_root.bot_name,
        status_zh,
        settled,
        total,
        truncate_utf8(child_summary.trim(), 220)
    );
    if total > 0 && settled == total {
        if cancelled_cnt > 0 {
            note.push_str(&format!(
                "\n\n[全部委派子任务已结束] 共 {} 项，成功 {} 项，失败 {} 项，取消 {} 项。",
                total, succeeded_cnt, failed_cnt, cancelled_cnt
            ));
        } else {
            note.push_str(&format!(
                "\n\n[全部委派子任务已结束] 共 {} 项，成功 {} 项，失败 {} 项。",
                total, succeeded_cnt, failed_cnt
            ));
        }
    }
    let p_ws = parent_root.workspace.clone();
    let p_bid = parent_root.bot_id.clone();
    let p_bname = parent_root.bot_name.clone();
    let p_status = parent_root.status.clone();
    let _ = state
        .db
        .run(move |db| {
            db.append_bot_dispatch_message(
                &pid,
                &p_ws,
                &p_bid,
                &p_bname,
                "system",
                "system",
                &note,
                &p_status,
            )
        })
        .await;
}

/// Dispatch a human task directly from the Project Bot Chatroom, persist the `user_task` bubble,
/// automatically create or link a project Markdown task card so full details stay unified in Tasks,
/// immediately fire a `[McpHome-Bot-Wake][WS:<ws>][<D-xxx>]` email to wake Gemini in seconds,
/// and append a `mail_sent` receipt bubble.
pub async fn dispatch_bot_task(
    state: &Arc<AppState>,
    workspace: &str,
    bot_id: &str,
    content: &str,
    send_wake_email: bool,
    existing_task_id: Option<&str>,
) -> Result<serde_json::Value> {
    let trimmed_content = content.trim();
    if trimmed_content.is_empty() {
        bail!("任务内容不能为空");
    }
    if trimmed_content.chars().count() > 4000 {
        bail!("任务内容过长（最多 4000 字），请精简或写入项目文件后引用路径");
    }
    let norm_ws = if workspace.trim() == "__global__" {
        String::new()
    } else {
        workspace.trim().to_string()
    };
    let mut bid_upper = bot_id.trim().to_ascii_uppercase();
    let target_bot: Option<BotBlueprintRecord> = if !bid_upper.is_empty() {
        let bid_q = bid_upper.clone();
        state
            .db
            .run(move |db| db.get_bot_blueprint(&bid_q))
            .await?
    } else {
        let ws_lookup = if norm_ws.is_empty() {
            "__global__".to_string()
        } else {
            norm_ws.clone()
        };
        state
            .db
            .run(move |db| db.list_bot_blueprints(Some("active"), Some(&ws_lookup), 1))
            .await?
            .into_iter()
            .next()
    };
    let bot_name = if let Some(ref b) = target_bot {
        bid_upper = b.id.clone();
        b.name.clone()
    } else if !bid_upper.is_empty() {
        bid_upper.clone()
    } else {
        "项目值班 Bot".to_string()
    };
    let workflow_prompt_hint = target_bot
        .as_ref()
        .filter(|b| b.bot_kind == "workflow" && !b.prompt.trim().is_empty())
        .map(|b| b.prompt.trim().to_string());

    let ws_db = norm_ws.clone();
    let bid_db = bid_upper.clone();
    let bname_db = bot_name.clone();
    let content_db = trimmed_content.to_string();
    // Per-workspace concurrency guard: queue new dispatch if another task is already running on the same project
    let running_conflict: Option<BotDispatchMessageRecord> = if !norm_ws.is_empty() {
        let ws_chk = norm_ws.clone();
        state
            .db
            .run(move |db| db.find_running_workspace_dispatch(&ws_chk))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let initial_status = if running_conflict.is_some() {
        "queued"
    } else {
        "pending"
    };
    let (dispatch_id, mut task_msg) = state
        .db
        .run(move |db| {
            let did = db.next_bot_dispatch_id()?;
            let msg = db.append_bot_dispatch_message(
                &did,
                &ws_db,
                &bid_db,
                &bname_db,
                "user_task",
                "user",
                &content_db,
                initial_status,
            )?;
            Ok((did, msg))
        })
        .await?;

    // Auto-create or link a unified project Markdown task card when dispatching to a concrete workspace
    let mut linked_task_id = existing_task_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_default();
    if !norm_ws.is_empty() {
        let ws_root = {
            let cfg = state.config.read().await;
            cfg.workspaces
                .iter()
                .find(|w| w.name == norm_ws || w.aliases.iter().any(|a| a == &norm_ws))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(ws_root) = ws_root {
            if !linked_task_id.is_empty() {
                let tid_c = linked_task_id.clone();
                let note = format!(
                    "已通过 Bot 工厂派单 [{}] 给 {} ({})",
                    dispatch_id,
                    bot_name,
                    if bid_upper.is_empty() { "自动指派" } else { &bid_upper }
                );
                let updated_ok = tokio::task::spawn_blocking(move || {
                    crate::tasks::update_workspace_task(
                        &ws_root,
                        &tid_c,
                        crate::tasks::TaskUpdatePatch {
                            status: Some("in_progress".to_string()),
                            progress_note: Some(note),
                            actor: Some("Bot 工厂".to_string()),
                            ..Default::default()
                        },
                    )
                })
                .await
                .map(|r| r.is_ok())
                .unwrap_or(false);
                if !updated_ok {
                    linked_task_id.clear();
                }
            } else {
                let first_line = trimmed_content
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(trimmed_content)
                    .trim();
                let short_line: String = first_line.chars().take(52).collect();
                let title = if workflow_prompt_hint.is_some() {
                    format!("[{}] {}", bot_name, short_line)
                } else {
                    short_line
                };
                let mut md_body = format!(
                    "## Bot 派单详情\n\n- 派单号: `{}`\n- 目标 Bot: `{}` ({})\n\n### 用户指令\n\n{}\n",
                    dispatch_id,
                    bot_name,
                    if bid_upper.is_empty() { "自动指派" } else { &bid_upper },
                    trimmed_content
                );
                if let Some(ref wf) = workflow_prompt_hint {
                    md_body.push_str(&format!("\n### 绑定流程提示词\n\n{}\n", wf));
                }
                if let Ok(Ok(created)) = tokio::task::spawn_blocking(move || {
                    crate::tasks::create_workspace_task(
                        &ws_root,
                        &title,
                        Some("medium"),
                        Some(&md_body),
                        None,
                    )
                })
                .await
                {
                    linked_task_id = created.id;
                }
            }
            if !linked_task_id.is_empty() {
                let did_link = dispatch_id.clone();
                let tid_link = linked_task_id.clone();
                let _ = state
                    .db
                    .run(move |db| db.set_bot_dispatch_task_id(&did_link, &tid_link))
                    .await;
                task_msg.task_id = linked_task_id.clone();
            }
        }
    }

    let mut messages = vec![task_msg];
    let ws_tag = if norm_ws.is_empty() {
        "global"
    } else {
        norm_ws.as_str()
    };
    let mut mail_sent = false;
    let mut coalesced = false;
    let mut mail_detail = "已写入项目任务队列，等待定时拉取".to_string();
    let is_queued = running_conflict.is_some();

    let recent_wake_did: Option<String> = if !is_queued && send_wake_email {
        let ws_chk = norm_ws.clone();
        let is_wf_channel = workflow_prompt_hint.is_some();
        state
            .db
            .run(move |db| db.find_recent_inflight_wake_mail(&ws_chk, 25, is_wf_channel))
            .await
            .ok()
            .flatten()
    } else {
        None
    };

    if let Some(ref conflict) = running_conflict {
        mail_detail = format!(
            "项目「{}」当前有任务 {} 正在执行，本单已自动排队防文件冲突，前序完成后自动唤醒接力",
            ws_tag, conflict.dispatch_id
        );
        let did_db = dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = bid_upper.clone();
        let bname_db = bot_name.clone();
        let note_db = mail_detail.clone();
        if let Ok(m) = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db, "queued",
                )
            })
            .await
        {
            messages.push(m);
        }
    } else if let Some(ref inflight_did) = recent_wake_did {
        coalesced = true;
        mail_detail = format!(
            "25 秒内已有唤醒邮件在途（{}），本单已自动合并入队防触发器限流，Gemini 醒来后将一并领取",
            inflight_did
        );
        let did_db = dispatch_id.clone();
        let ws_db = norm_ws.clone();
        let bid_db = bid_upper.clone();
        let bname_db = bot_name.clone();
        let note_db = mail_detail.clone();
        if let Ok(m) = state
            .db
            .run(move |db| {
                db.append_bot_dispatch_message(
                    &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db, "pending",
                )
            })
            .await
        {
            messages.push(m);
        }
    } else if send_wake_email {
        let ws_token = sanitize_ws_wake_token(&norm_ws);
        // Workflow bots also include McpHomeWake_global so a single global Gemini trigger handles any project
        let wake_tokens = if workflow_prompt_hint.is_some() && ws_token != "McpHomeWake_global" {
            format!("McpHomeWake_global {}", ws_token)
        } else {
            ws_token
        };
        let subject = format!(
            "[McpHome-Bot-Wake][WS:{}][{}] {} 新任务下发 ({})",
            ws_tag, dispatch_id, wake_tokens, bot_name
        );
        let hb_ws_arg = if norm_ws.is_empty() {
            "__global__"
        } else {
            norm_ws.as_str()
        };
        let record_bot_hint = if bid_upper.is_empty() {
            "<你的BotID>".to_string()
        } else {
            bid_upper.clone()
        };
        let task_line = if linked_task_id.is_empty() {
            String::new()
        } else {
            format!("关联任务卡: {}\n", linked_task_id)
        };
        let workflow_section = match workflow_prompt_hint {
            Some(ref wf) => format!("\n绑定流程提示词（请严格按以下流程执行）:\n{}\n", wf),
            None => String::new(),
        };
        let body = format!(
            "你在 McpHome 项目聊天室下发了新任务，请云端 AI 立即接管执行：\n\n任务单号: {}\n{}工作区: {}\n目标 Bot: {} ({})\n任务内容:\n{}{}\n\n执行步骤:\n1. 调用 bot_heartbeat(peer_client=\"Gemini\", workspace=\"{}\"{}) 领取任务（将自动向聊天室回写「已接单」状态）。\n2. 执行完毕后调用 bot_record_run(bot_id=\"{}\", outcome=\"ok\", dispatch_id=\"{}\", stage=\"done\", summary=\"...\", memory_mode=\"append\") 回传结果（结果将自动同步回关联任务卡）。",
            dispatch_id,
            task_line,
            ws_tag,
            bot_name,
            if bid_upper.is_empty() { "自动匹配" } else { &bid_upper },
            trimmed_content,
            workflow_section,
            hb_ws_arg,
            if bid_upper.is_empty() {
                String::new()
            } else {
                format!(", bot_id=\"{}\"", bid_upper)
            },
            record_bot_hint,
            dispatch_id
        );
        match crate::ops_toolbox::send_bot_wake_email(state, &subject, &body).await {
            Ok(true) => {
                mail_sent = true;
                mail_detail = format!("已发送秒级唤醒邮件 [WS:{}][{}]，等待 Gemini 接单", ws_tag, dispatch_id);
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db, &ws_db, &bid_db, &bname_db, "mail_sent", "system", &note_db,
                            "mail_sent",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
            Ok(false) => {
                mail_detail = "SMTP 未启用，任务已入队等待 4 小时定时拉取".to_string();
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db,
                            "pending",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
            Err(e) => {
                mail_detail = format!("唤醒邮件发送失败（任务已入队）：{}", e);
                let did_db = dispatch_id.clone();
                let ws_db = norm_ws.clone();
                let bid_db = bid_upper.clone();
                let bname_db = bot_name.clone();
                let note_db = mail_detail.clone();
                if let Ok(m) = state
                    .db
                    .run(move |db| {
                        db.append_bot_dispatch_message(
                            &did_db, &ws_db, &bid_db, &bname_db, "system", "system", &note_db,
                            "pending",
                        )
                    })
                    .await
                {
                    messages.push(m);
                }
            }
        }
    }

    Ok(serde_json::json!({
        "ok": true,
        "dispatch_id": dispatch_id,
        "task_id": linked_task_id,
        "queued": is_queued,
        "coalesced": coalesced,
        "workspace": norm_ws,
        "mail_sent": mail_sent,
        "mail_detail": mail_detail,
        "messages": messages,
    }))
}

/// Send a test `[McpHome-Bot-Wake][TEST]` email using configured Ops Toolbox SMTP settings.
pub async fn send_test_wake_email(state: &Arc<AppState>) -> Result<serde_json::Value> {
    let now = Utc::now();
    let subject = "[McpHome-Bot-Wake][TEST] McpHomeWake_global 唤醒链路自检";
    let body = format!(
        "这是一封来自 mcp-server-box Bot Factory 的测试唤醒邮件（{}）。\n若你的 Gemini 邮件触发器监听了 subject:\"McpHomeWake_global\" 或 subject:\"McpHome-Bot-Wake\"，收到此邮件后将在数秒内自动唤醒并连回 McpHome。",
        now.to_rfc3339()
    );
    let sent = crate::ops_toolbox::send_bot_wake_email(state, subject, &body).await?;
    Ok(serde_json::json!({
        "sent": sent,
        "subject": subject,
        "detail": if sent {
            "已发送测试唤醒邮件，请留意 Gemini 邮件触发器在数秒内自动响应"
        } else {
            "SMTP 未启用或未配置默认收件人（请先在「运维工具箱 → 邮件通知设置」中开启并填写 SMTP）"
        }
    }))
}

/// Anti-starvation FIFO sort for due bots: never-run bots first, then oldest `last_run_at` ASC, then `id` ASC.
pub fn sort_due_bots_fifo(bots: &mut [BotBlueprintRecord]) {
    bots.sort_by(|a, b| match (&a.last_run_at, &b.last_run_at) {
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, None) => a.id.cmp(&b.id),
        (Some(ta), Some(tb)) => ta.cmp(tb).then_with(|| a.id.cmp(&b.id)),
    });
}

/// Partition bots into FIFO-ordered due bots (truncated to `limit`), slim staged-publish entries (excluding paused),
/// cooling-down count, and tripped bots.
pub fn partition_heartbeat_bots(
    all_bots: Vec<BotBlueprintRecord>,
    now: DateTime<Utc>,
    limit: usize,
) -> (
    Vec<BotBlueprintRecord>,
    Vec<StagedPublishEntry>,
    usize,
    Vec<BotBlueprintRecord>,
) {
    let mut due_bots = Vec::new();
    let mut staged_publish_bots = Vec::new();
    let mut cooling_down_count = 0usize;
    let mut tripped_bots = Vec::new();

    for b in all_bots {
        if b.status != "paused" && !b.pending_publish.trim().is_empty() {
            staged_publish_bots.push(StagedPublishEntry {
                id: b.id.clone(),
                name: b.name.clone(),
                workspace: b.workspace.clone(),
                watermark: b.watermark.clone(),
                pending_publish: b.pending_publish.clone(),
            });
        }
        if b.status == "tripped" {
            tripped_bots.push(b);
        } else if b.status == "active" {
            if is_bot_due(&b, now) {
                due_bots.push(b);
            } else {
                cooling_down_count += 1;
            }
        }
    }
    sort_due_bots_fifo(&mut due_bots);
    due_bots.truncate(limit.clamp(1, 100));
    (
        due_bots,
        staged_publish_bots,
        cooling_down_count,
        tripped_bots,
    )
}

#[allow(dead_code)]
pub fn build_bot_heartbeat(
    state: &Arc<AppState>,
    workspace: Option<&str>,
    limit: usize,
    peer_client: Option<&str>,
    owner_account: Option<&str>,
) -> Result<BotHeartbeatPayload> {
    build_bot_heartbeat_scoped(
        state,
        BotHeartbeatOptions {
            workspace,
            limit,
            peer_client,
            owner_account,
            caller_account: None,
            bot_ids: Vec::new(),
            include_global: false,
            verify_only: false,
            dry_run: false,
        },
    )
}

pub fn build_bot_heartbeat_scoped(
    state: &Arc<AppState>,
    opts: BotHeartbeatOptions<'_>,
) -> Result<BotHeartbeatPayload> {
    let now = Utc::now();
    let peer = opts.peer_client.map(str::trim).unwrap_or("");
    let requested_owner = opts.owner_account.map(str::trim).unwrap_or("");
    let caller_account = opts.caller_account.map(str::trim).unwrap_or("");

    let mut scoped_bot_ids: Vec<String> = opts
        .bot_ids
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    scoped_bot_ids.sort();
    scoped_bot_ids.dedup();

    // Strict cross-account mismatch detection: if caller authenticated as Account B
    // but the timer prompt explicitly asks for Account A's bots, reject and alert!
    if !requested_owner.is_empty()
        && !caller_account.is_empty()
        && requested_owner != caller_account
    {
        let mismatch_reason = format!(
            "ACCOUNT_MISMATCH: 当前连接的 AI 授权账号 ({}) 与定时任务指定的 owner_account ({}) 不一致，已拒绝返回其他账号的 Bot 以防错乱。",
            caller_account, requested_owner
        );
        let _ = state.db.record_bot_account_heartbeat(
            requested_owner,
            peer,
            caller_account,
            &scoped_bot_ids.join(","),
            "account_mismatch",
            &mismatch_reason,
        );
        return Ok(BotHeartbeatPayload {
            server_time_utc: now.to_rfc3339(),
            needs_attention: true,
            attention_reasons: vec!["account_mismatch".to_string()],
            unbound_legacy_bot_count: 0,
            identity_check: BotHeartbeatIdentityCheck {
                caller_account: caller_account.to_string(),
                requested_owner_account: requested_owner.to_string(),
                effective_owner_account: requested_owner.to_string(),
                matched: false,
                mismatch_reason: mismatch_reason.clone(),
                scoped_bot_ids,
                matched_bot_ids: Vec::new(),
                verify_only: opts.verify_only,
            },
            due_bots: Vec::new(),
            pending_dispatches: Vec::new(),
            preflight_snapshots: Vec::new(),
            staged_publish_bots: Vec::new(),
            active_patrol_cards: Vec::new(),
            cooling_down_count: 0,
            tripped_bots: Vec::new(),
            pending_directives: Vec::new(),
            answered_questions: Vec::new(),
            active_workers: Vec::new(),
            agent_instructions: format!(
                "{} 请立即停止并提醒用户：当前会话登录的 AI 账号与 Bot 工厂里选中的账号不是同一个，请切回对应 AI 账号重新粘贴提示词。",
                mismatch_reason
            ),
        });
    }

    let effective_owner = if !requested_owner.is_empty() {
        requested_owner
    } else if !caller_account.is_empty() {
        caller_account
    } else {
        ""
    };

    if !opts.dry_run {
        let _ = state.db.record_bot_heartbeat_meta(peer);
    }

    // Fetch full pool (up to 200) BEFORE FIFO sorting so SQL `ORDER BY updated_at DESC` never starves older bots.
    // Keep cross-project workflow bots (`bot_kind == "workflow"`) visible in every workspace so room heartbeats
    // can claim workflow dispatches without breaking per-room isolation for patrol bots.
    let raw_bots: Vec<BotBlueprintRecord> = state
        .db
        .list_bot_blueprints(None, None, 200)?
        .into_iter()
        .filter(|b| match opts.workspace.map(str::trim).filter(|s| !s.is_empty()) {
            None => true,
            Some("__global__") => b.workspace.trim().is_empty() || b.bot_kind == "workflow",
            Some(ws) => b.workspace.trim() == ws || b.bot_kind == "workflow",
        })
        .collect();
    let unbound_legacy_bot_count = if !effective_owner.is_empty() {
        raw_bots
            .iter()
            .filter(|b| b.status == "active" && b.owner_account.trim().is_empty())
            .count()
    } else {
        0
    };
    let all_bots: Vec<BotBlueprintRecord> = raw_bots
        .into_iter()
        .filter(|b| {
            let owner_ok = if !effective_owner.is_empty() {
                if opts.include_global {
                    b.owner_account.trim() == effective_owner || b.owner_account.trim().is_empty()
                } else {
                    b.owner_account.trim() == effective_owner
                }
            } else {
                true
            };
            let id_ok = if scoped_bot_ids.is_empty() {
                true
            } else {
                scoped_bot_ids
                    .iter()
                    .any(|id| id == &b.id.to_ascii_uppercase())
            };
            owner_ok && id_ok
        })
        .collect();

    let all_owned_bot_ids: Vec<String> = all_bots
        .iter()
        .map(|b| b.id.to_ascii_uppercase())
        .collect();
    let mut matched_bot_ids: Vec<String> = all_bots
        .iter()
        .filter(|b| b.status == "active")
        .map(|b| b.id.clone())
        .collect();
    matched_bot_ids.sort();

    let all_bots_snapshot = all_bots.clone();
    let (mut due_bots, staged_publish_bots, cooling_down_count, tripped_bots) =
        partition_heartbeat_bots(all_bots, now, opts.limit.clamp(1, 100));

    let verify_status = if opts.verify_only {
        if matched_bot_ids.is_empty() {
            "empty"
        } else {
            "verified"
        }
    } else {
        "ok"
    };
    let verify_note = if opts.verify_only {
        if matched_bot_ids.is_empty() {
            format!(
                "连通但命中 0 个活跃 Bot（未绑定历史 Bot: {}）",
                unbound_legacy_bot_count
            )
        } else {
            format!(
                "自检握手成功，精准命中 {} 个活跃 Bot ({})",
                matched_bot_ids.len(),
                matched_bot_ids.join(",")
            )
        }
    } else {
        String::new()
    };
    if !opts.dry_run {
        let _ = state.db.record_bot_account_heartbeat(
            effective_owner,
            peer,
            caller_account,
            &matched_bot_ids.join(","),
            verify_status,
            &verify_note,
        );
    }

    // Strictly scope pending directives to this owner_account (and bot_id if scoped)
    let pending_directives: Vec<ScheduleDirectiveRecord> = state
        .db
        .list_schedule_directives(Some("pending"), 50)?
        .into_iter()
        .filter(|d| {
            let d_owner = d.owner_account.trim();
            let owner_ok = if !effective_owner.is_empty() {
                if !d_owner.is_empty() {
                    d_owner == effective_owner
                } else if !peer.is_empty() {
                    d.target_schedule.contains(peer)
                } else {
                    false
                }
            } else {
                true
            };
            let bot_ok = if !scoped_bot_ids.is_empty() && !d.bot_id.trim().is_empty() {
                scoped_bot_ids
                    .iter()
                    .any(|id| id == &d.bot_id.trim().to_ascii_uppercase())
            } else {
                true
            };
            owner_ok && bot_ok
        })
        .collect();

    if opts.verify_only {
        let instruction = if matched_bot_ids.is_empty() {
            let legacy_hint = if unbound_legacy_bot_count > 0 {
                format!(
                    " 检测到 {} 个未绑定账号的历史 Bot，可用 bot_create(bot_id=..., owner_account='{}') 一键认领。",
                    unbound_legacy_bot_count, effective_owner
                )
            } else {
                String::new()
            };
            format!(
                "VERIFY_EMPTY_WARNING: 账号归属校验连通，但当前账号 ('{}') 下命中 0 个活跃 Bot！{} 请勿误报已开启成功，先在 Bot 工厂为本账号开启或认领至少 1 个 Bot。",
                if effective_owner.is_empty() { "global" } else { effective_owner },
                legacy_hint
            )
        } else {
            format!(
                "VERIFY_ONLY_OK: 账号归属校验通过（effective_owner='{}', 命中活跃 Bot: [{}]）。请勿执行耗时巡检，直接用 1 句话向用户确认该账号的 Bot 定时任务已成功开启并连通即可。",
                if effective_owner.is_empty() { "global" } else { effective_owner },
                matched_bot_ids.join(", ")
            )
        };
        return Ok(BotHeartbeatPayload {
            server_time_utc: now.to_rfc3339(),
            needs_attention: matched_bot_ids.is_empty() || !pending_directives.is_empty(),
            attention_reasons: if matched_bot_ids.is_empty() {
                vec!["verify_empty_bots".to_string()]
            } else {
                Vec::new()
            },
            unbound_legacy_bot_count,
            identity_check: BotHeartbeatIdentityCheck {
                caller_account: caller_account.to_string(),
                requested_owner_account: requested_owner.to_string(),
                effective_owner_account: effective_owner.to_string(),
                matched: true,
                mismatch_reason: String::new(),
                scoped_bot_ids,
                matched_bot_ids,
                verify_only: true,
            },
            due_bots: Vec::new(),
            pending_dispatches: Vec::new(),
            preflight_snapshots: Vec::new(),
            staged_publish_bots: Vec::new(),
            active_patrol_cards: Vec::new(),
            cooling_down_count,
            tripped_bots: Vec::new(),
            pending_directives,
            answered_questions: Vec::new(),
            active_workers: Vec::new(),
            agent_instructions: instruction,
        });
    }

    let non_global_ws = opts.workspace.filter(|w| w.trim() != "__global__");
    let active_patrol_cards = state
        .db
        .list_patrol_cards(Some("active"), non_global_ws, 50)?;
    let answered_questions = state
        .db
        .list_async_questions(Some("answered"), non_global_ws, 20)?;
    let raw_workers = state.db.list_cli_workers(non_global_ws, None, 10)?;
    let active_workers = trim_active_workers(raw_workers, now);
    // Global heartbeat (`workspace == "__global__"`) also claims cross-project workflow dispatches
    // so a single global Gemini trigger can serve all workflow bots across every workspace.
    let dispatch_ws_query = if opts.workspace.map(str::trim) == Some("__global__") {
        None
    } else {
        opts.workspace
    };
    let workflow_bot_ids: std::collections::HashSet<String> = all_bots_snapshot
        .iter()
        .filter(|b| b.bot_kind == "workflow")
        .map(|b| b.id.to_ascii_uppercase())
        .collect();
    let pending_dispatches: Vec<BotDispatchMessageRecord> = state
        .db
        .list_pending_bot_dispatches(dispatch_ws_query, 20)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| {
            let d_bid = d.bot_id.trim().to_ascii_uppercase();
            if opts.workspace.map(str::trim) == Some("__global__")
                && !d.workspace.trim().is_empty()
                && !workflow_bot_ids.contains(&d_bid)
            {
                return false;
            }
            if d_bid.is_empty() {
                return true;
            }
            let scope_ok = scoped_bot_ids.is_empty() || scoped_bot_ids.iter().any(|id| id == &d_bid);
            let owner_ok = effective_owner.is_empty()
                || all_owned_bot_ids.iter().any(|id| id == &d_bid);
            scope_ok && owner_ok
        })
        .collect();
    if !opts.dry_run {
        let ack_sender = if peer.is_empty() { "AI" } else { peer };
        for d in &pending_dispatches {
            if d.status == "pending" || d.status == "mail_sent" {
                let note = format!(
                    "{} 已收到任务 {} 并开始接管执行",
                    ack_sender, d.dispatch_id
                );
                let _ = state.db.append_bot_dispatch_message(
                    &d.dispatch_id,
                    &d.workspace,
                    &d.bot_id,
                    &d.bot_name,
                    "received",
                    ack_sender,
                    &note,
                    "received",
                );
                if !d.workspace.trim().is_empty() && !d.task_id.trim().is_empty() {
                    if let Ok(cfg) = state.config.try_read() {
                        if let Some(ws_cfg) = cfg.workspaces.iter().find(|w| {
                            w.name == d.workspace || w.aliases.iter().any(|a| a == &d.workspace)
                        }) {
                            let ws_root = std::path::PathBuf::from(&ws_cfg.path);
                            let _ = crate::tasks::update_workspace_task(
                                &ws_root,
                                d.task_id.trim(),
                                crate::tasks::TaskUpdatePatch {
                                    status: Some("in_progress".to_string()),
                                    progress_note: Some(format!(
                                        "[Bot {} · received] {}",
                                        d.dispatch_id, note
                                    )),
                                    actor: Some(ack_sender.to_string()),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
            }
        }
    }
    // Attach workflow bots referenced by pending_dispatches into due_bots so the AI always
    // receives their full workflow prompt even when woken by a fallback schedule or coalesced nudge.
    for d in &pending_dispatches {
        let d_bid = d.bot_id.trim().to_ascii_uppercase();
        if d_bid.is_empty() {
            continue;
        }
        if !due_bots.iter().any(|b| b.id.eq_ignore_ascii_case(&d_bid)) {
            if let Some(wf_bot) = all_bots_snapshot
                .iter()
                .find(|b| b.id.eq_ignore_ascii_case(&d_bid) && b.bot_kind == "workflow")
            {
                due_bots.push(wf_bot.clone());
            }
        }
    }
    let preflight_snapshots: Vec<BotPreflightSnapshot> = due_bots
        .iter()
        .filter_map(|b| collect_local_preflight(state, b, now))
        .collect();

    let mut attention_reasons: Vec<String> = Vec::new();
    if !pending_dispatches.is_empty() {
        attention_reasons.push(format!("pending_dispatches:{}", pending_dispatches.len()));
    }
    if !pending_directives.is_empty() {
        attention_reasons.push(format!("pending_directives:{}", pending_directives.len()));
    }
    if !staged_publish_bots.is_empty() {
        attention_reasons.push(format!("staged_publish:{}", staged_publish_bots.len()));
    }
    if !tripped_bots.is_empty() {
        attention_reasons.push(format!("tripped_bots:{}", tripped_bots.len()));
    }
    if !answered_questions.is_empty() {
        attention_reasons.push(format!("answered_questions:{}", answered_questions.len()));
    }
    if !active_patrol_cards.is_empty() {
        attention_reasons.push(format!("active_patrol_cards:{}", active_patrol_cards.len()));
    }
    let preflight_triggered_count = preflight_snapshots.iter().filter(|p| p.triggered).count();
    if preflight_triggered_count > 0 {
        attention_reasons.push(format!("preflight_triggered:{}", preflight_triggered_count));
    }
    let unpreflighted_due_count = due_bots
        .iter()
        .filter(|b| !preflight_snapshots.iter().any(|p| p.bot_id == b.id))
        .count();
    if unpreflighted_due_count > 0 {
        attention_reasons.push(format!("due_bots_need_ai:{}", unpreflighted_due_count));
    }
    let needs_attention = !attention_reasons.is_empty();

    let mut tips = Vec::new();
    if !pending_dispatches.is_empty() {
        tips.push(format!(
            "USER_DISPATCH: {} user-dispatched task(s) waiting in `pending_dispatches` (auto-marked as received in chatroom). Execute them now and report progress/completion via `bot_record_run(..., dispatch_id=\"D-xxx\", stage=\"working\"|\"done\"|\"failed\")`.",
            pending_dispatches.len()
        ));
    }
    if !pending_directives.is_empty() {
        tips.push(format!(
            "PRIORITY: {} reverse schedule directive(s) pending for this account. Apply via your native schedule tools (create/update/pause/resume/delete/create_one_off), call `patrol_directive_ack`, and report the updated schedule via `bot_schedule_sync`.",
            pending_directives.len()
        ));
    }
    if !staged_publish_bots.is_empty() {
        tips.push(format!(
            "PUBLISH_QUEUE: {} Bot(s) have staged `pending_publish` payloads ready for lightweight delivery; flush them without re-reading raw diffs and clear with `bot_record_run(..., pending_publish=\"\")`.",
            staged_publish_bots.len()
        ));
    }
    if !due_bots.is_empty() {
        tips.push(format!(
            "{} due Bot(s) ready in FIFO order for this account. Reuse `preflight_snapshots` directly to avoid redundant tool calls, honor each Bot's `watermark`, `active_window_hours`, `autonomy_level` (L1/L2/L3), and `notify_condition`, then update via `bot_record_run(..., memory_mode=\"append\")`.",
            due_bots.len()
        ));
    }
    if !active_patrol_cards.is_empty() {
        tips.push(format!(
            "{} custom active patrol card(s) attached; inspect and record via `patrol_card_upsert(..., mark_checked=true)`.",
            active_patrol_cards.len()
        ));
    }
    if !tripped_bots.is_empty() {
        tips.push(format!(
            "ALERT: {} Bot(s) tripped circuit breaker after consecutive failures and need human review.",
            tripped_bots.len()
        ));
    }
    if !needs_attention {
        tips.push("ALL_CLEAR (needs_attention=false): All bots for this account are healthy or cooling down; stay silent in conditional schedules or reply with 1 quiet line.".to_string());
    } else {
        tips.push("Keep your response ultra-brief (1-2 lines) unless a Bot's notify_condition explicitly triggers.".to_string());
    }

    Ok(BotHeartbeatPayload {
        server_time_utc: now.to_rfc3339(),
        needs_attention,
        attention_reasons,
        unbound_legacy_bot_count,
        identity_check: BotHeartbeatIdentityCheck {
            caller_account: caller_account.to_string(),
            requested_owner_account: requested_owner.to_string(),
            effective_owner_account: effective_owner.to_string(),
            matched: true,
            mismatch_reason: String::new(),
            scoped_bot_ids,
            matched_bot_ids,
            verify_only: false,
        },
        due_bots,
        pending_dispatches,
        preflight_snapshots,
        staged_publish_bots,
        active_patrol_cards,
        cooling_down_count,
        tripped_bots,
        pending_directives,
        answered_questions,
        active_workers,
        agent_instructions: tips.join(" "),
    })
}

pub async fn record_run_and_alert_if_tripped(
    state: &Arc<AppState>,
    bot_id: &str,
    outcome: &str,
    summary: &str,
    memory_notes: Option<&str>,
    watermark: Option<&str>,
    pending_publish: Option<&str>,
) -> Result<Option<(BotBlueprintRecord, bool)>> {
    let outcome = validate_run_outcome(outcome)?;
    let norm_id = bot_id.to_ascii_uppercase();
    let outcome_db = outcome.clone();
    let norm_id_db = norm_id.clone();
    let summary_db = summary.to_string();
    let memory_db = memory_notes.map(String::from);
    let wm_db = watermark.map(String::from);
    let pp_db = pending_publish.map(String::from);
    let res = state
        .db
        .run(move |db| {
            let mut r = db.record_bot_blueprint_run(
                &norm_id_db,
                &outcome_db,
                &summary_db,
                memory_db.as_deref(),
            )?;
            if let Some((ref mut bot, _)) = r {
                if wm_db.is_some() || pp_db.is_some() {
                    if let Some(updated) = db.update_bot_blueprint_patrol_state(
                        &norm_id_db,
                        wm_db.as_deref(),
                        None,
                        pp_db.as_deref(),
                    )? {
                        *bot = updated;
                    }
                }
            }
            Ok(r)
        })
        .await?;
    if let Some((ref bot, true)) = res {
        if state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_CHANNELS)
            .await
        {
            let channels: Vec<ChannelConfig> = {
                let cfg = state.config.read().await;
                cfg.channels
                    .items
                    .iter()
                    .filter(|c| c.enabled && !c.default_target.trim().is_empty())
                    .cloned()
                    .collect()
            };
            let msg = format!(
                "[Bot 熔断告警] {} ({}) 连续失败 {} 次已自动暂停(tripped)。\n最近摘要: {}",
                bot.name, bot.id, bot.consecutive_failures, summary
            );
            for ch in channels {
                let _ = crate::channels::send_channel_message(state, &ch, None, &msg).await;
            }
        }
    }
    Ok(res)
}

/// Handle allowlisted IM slash commands for the Bot Factory plugin:
/// - `/bot list`
/// - `/bot pause <B-xxx>`
/// - `/bot resume <B-xxx>`
/// - `/bot worker <workspace> <prompt>`
/// - `/bot help`
pub async fn try_handle_bot_command(
    state: &Arc<AppState>,
    ch: &crate::config::ChannelConfig,
    sender: &str,
    raw_text: &str,
) -> Option<String> {
    let trimmed = raw_text.trim();
    let rest = trimmed
        .strip_prefix("/bot")
        .or_else(|| trimmed.strip_prefix("/BOT"))?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    if ch.access_mode != crate::config::ChannelAccessMode::Allowlist
        || ch.allowed_senders.is_empty()
    {
        return Some(
            "[Bot 工厂] 安全拒绝：/bot 指令仅允许在白名单（Allowlist）模式下由授权发送者执行。"
                .to_string(),
        );
    }
    if !state
        .plugins
        .is_enabled(crate::plugins::BUILTIN_BOT_FACTORY)
        .await
    {
        return Some(
            "[Bot 工厂] 插件 builtin:bot-factory 未启用，请先在控制台插件页开启。".to_string(),
        );
    }

    let sub = rest.trim();
    let (verb_raw, arg_raw) = sub
        .split_once(char::is_whitespace)
        .map(|(v, a)| (v, a.trim()))
        .unwrap_or((sub, ""));
    let verb = verb_raw.to_ascii_lowercase();

    if verb.is_empty() || verb == "help" {
        return Some(
            "[Bot 工厂 IM 指令]\n/bot list - 查看全部 Bot 状态\n/bot pause <B-001> - 暂停指定 Bot\n/bot resume <B-001> - 恢复 Bot 并清零失败计数\n/bot worker <工作区> <需求> - 派发隔离分支无头 CLI Worker"
                .to_string(),
        );
    }

    if verb == "list" {
        match state
            .db
            .run(|db| db.list_bot_blueprints(None, None, 20))
            .await
        {
            Ok(bots) if bots.is_empty() => {
                return Some(
                    "[Bot 工厂] 暂无已启用的 Bot，请到控制台一键启用预设模板。".to_string(),
                );
            }
            Ok(bots) => {
                let mut lines = vec![format!("[Bot 工厂] 共 {} 个 Bot:", bots.len())];
                for b in bots {
                    let ws = if b.workspace.is_empty() {
                        "全局"
                    } else {
                        &b.workspace
                    };
                    lines.push(format!(
                        "- {} {} [{}|{}|{}] ({})",
                        b.id, b.name, b.autonomy_level, b.tool_profile, b.status, ws
                    ));
                }
                return Some(lines.join("\n"));
            }
            Err(e) => return Some(format!("[Bot 工厂] 查询失败: {}", e)),
        }
    }

    if verb == "pause" {
        if arg_raw.is_empty() {
            return Some("用法: /bot pause <B-001>".to_string());
        }
        let id = arg_raw.to_ascii_uppercase();
        let id_check = id.clone();
        if state
            .db
            .run(move |db| db.get_bot_blueprint(&id_check))
            .await
            .ok()
            .flatten()
            .is_none()
        {
            return Some(format!("未找到 Bot '{}'", id));
        }
        return match state
            .db
            .run(move |db| {
                db.upsert_bot_blueprint(
                    Some(&id),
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
            Ok(b) => Some(format!("已暂停 {} ({})", b.name, b.id)),
            Err(e) => Some(format!("暂停失败: {}", e)),
        };
    }

    if verb == "resume" {
        if arg_raw.is_empty() {
            return Some("用法: /bot resume <B-001>".to_string());
        }
        let id = arg_raw.to_ascii_uppercase();
        let id_check = id.clone();
        if state
            .db
            .run(move |db| db.get_bot_blueprint(&id_check))
            .await
            .ok()
            .flatten()
            .is_none()
        {
            return Some(format!("未找到 Bot '{}'", id));
        }
        return match state
            .db
            .run(move |db| {
                db.upsert_bot_blueprint(
                    Some(&id),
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
            Ok(b) => Some(format!(
                "已恢复 {} ({})，连续失败计数已清零。",
                b.name, b.id
            )),
            Err(e) => Some(format!("恢复失败: {}", e)),
        };
    }

    if verb == "worker" {
        let mut parts = arg_raw.splitn(2, char::is_whitespace);
        let ws_name = parts.next().unwrap_or("").trim();
        let prompt = parts.next().unwrap_or("").trim();
        if ws_name.is_empty() || prompt.is_empty() {
            return Some("用法: /bot worker <工作区名称> <编码任务说明>".to_string());
        }
        let (kill_switch, mode, ws_found) = {
            let cfg = state.config.read().await;
            let ws = cfg.find_workspace(ws_name).cloned();
            (cfg.security.kill_switch, cfg.security.mode, ws)
        };
        if kill_switch {
            return Some("全局 Kill Switch 已触发，拒绝通过 IM 派发 CLI Worker。".to_string());
        }
        if mode != crate::config::SecurityMode::Readwrite {
            return Some("当前服务处于全局只读模式，无法通过 IM 派发 CLI Worker。".to_string());
        }
        let Some(ws) = ws_found else {
            return Some(format!("未找到工作区 '{}'", ws_name));
        };
        if ws.permission != crate::config::WorkspacePermission::Rw {
            return Some(format!(
                "工作区 '{}' 为只读权限，无法派发 Worker。",
                ws.name
            ));
        }
        return match crate::cli_worker::dispatch_worker(
            state,
            crate::cli_worker::DispatchWorkerParams {
                workspace: ws.name.clone(),
                workspace_root: std::path::PathBuf::from(&ws.path),
                engine: "claude".to_string(),
                prompt: prompt.to_string(),
                task_id: String::new(),
                use_worktree: true,
                preview_port: None,
                timeout_secs: crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS,
                notify_im: true,
                requested_by: format!("im:{}", sender),
            },
        )
        .await
        {
            Ok(w) => Some(format!(
                "已派发无头 CLI Worker {}（项目: {}，分支: {}），完成后将自动推送摘要。",
                w.id,
                w.workspace,
                if w.branch.is_empty() {
                    "主工作区"
                } else {
                    &w.branch
                }
            )),
            Err(e) => Some(format!("派发 Worker 失败: {}", e)),
        };
    }

    Some("未知子命令。发送 /bot help 查看支持的指令。".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use tempfile::tempdir;

    #[test]
    fn bot_templates_cooldown_and_circuit_breaker_work() {
        let templates = builtin_bot_templates();
        assert_eq!(templates.len(), 13);
        assert!(find_template("workflow-review-fix-commit").is_some());
        assert!(find_template("workflow-perf-100x").is_some());
        assert!(find_template("workflow-ui-100x").is_some());
        assert!(find_template("daily-chief-of-staff").is_some());
        assert!(find_template("ci-incident-responder").is_some());
        assert!(find_template("dep-radar").is_some());
        let sre = find_template("sre-watchdog").unwrap();
        assert_eq!(sre.autonomy_level, "L2");

        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("bots.db")).unwrap();
        let bot = db
            .upsert_bot_blueprint(
                None,
                sre.name,
                sre.role,
                "mcp_server_box",
                sre.tool_profile,
                sre.autonomy_level,
                sre.default_prompt,
                sre.notify_condition,
                sre.cadence_hint,
                Some(60),
                Some(""),
                Some(2),
                "active",
            )
            .unwrap();
        assert_eq!(bot.id, "B-001");
        assert!(is_bot_due(&bot, Utc::now()));

        // First failure -> still active, cooling down
        let (after1, tripped1) = db
            .record_bot_blueprint_run(&bot.id, "failed", "timeout 1", None)
            .unwrap()
            .unwrap();
        assert!(!tripped1);
        assert_eq!(after1.status, "active");
        assert_eq!(after1.consecutive_failures, 1);
        assert!(!is_bot_due(&after1, Utc::now()));

        // Second failure -> trips circuit breaker (max_failures=2)
        let (after2, tripped2) = db
            .record_bot_blueprint_run(&bot.id, "failed", "timeout 2", None)
            .unwrap()
            .unwrap();
        assert!(tripped2);
        assert_eq!(after2.status, "tripped");
        assert_eq!(after2.consecutive_failures, 2);
    }

    #[test]
    fn bot_watermark_staged_publish_and_fifo_ordering() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("bots_fifo.db")).unwrap();

        let b1 = db
            .upsert_bot_blueprint(
                None,
                "Bot A",
                "custom",
                "ws",
                "patrol-only",
                "L1",
                "p1",
                "",
                "hourly",
                Some(0),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        let b2 = db
            .upsert_bot_blueprint(
                None,
                "Bot B",
                "custom",
                "ws",
                "patrol-only",
                "L1",
                "p2",
                "",
                "hourly",
                Some(0),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        let b3 = db
            .upsert_bot_blueprint(
                None,
                "Bot C",
                "custom",
                "ws",
                "patrol-only",
                "L1",
                "p3",
                "",
                "hourly",
                Some(0),
                None,
                Some(3),
                "active",
            )
            .unwrap();

        // Update watermark, active_window_hours, and staged pending_publish on b1
        let updated = db
            .update_bot_blueprint_patrol_state(
                &b1.id,
                Some("sha:abc123"),
                Some(24),
                Some("| item | status |\n| PR-1 | ready |"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.watermark, "sha:abc123");
        assert_eq!(updated.active_window_hours, 24);
        assert!(updated.pending_publish.contains("PR-1"));

        // Clearing pending_publish with Some("") leaves watermark & active_window_hours intact
        let cleared = db
            .update_bot_blueprint_patrol_state(&b1.id, None, None, Some(""))
            .unwrap()
            .unwrap();
        assert_eq!(cleared.watermark, "sha:abc123");
        assert_eq!(cleared.active_window_hours, 24);
        assert!(cleared.pending_publish.is_empty());

        // FIFO ordering: never-run (b2) before older-run (b1) before newer-run (b3),
        // and truncating to limit=2 preserves the oldest/never-run bots without starvation.
        let mut b1_done = cleared;
        b1_done.last_run_at = Some("2026-12-21T01:00:00Z".to_string());
        b1_done.pending_publish = "ready-active".to_string();
        let mut b2_never = b2;
        b2_never.last_run_at = None;
        let mut b3_paused = b3;
        b3_paused.status = "paused".to_string();
        b3_paused.pending_publish = "should-be-skipped-when-paused".to_string();

        let (due, staged, _, _) =
            partition_heartbeat_bots(vec![b1_done.clone(), b2_never, b3_paused], Utc::now(), 1);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].name, "Bot B");
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].id, b1_done.id);
        assert_eq!(staged[0].pending_publish, "ready-active");

        // Oversized pending_publish (> 16 KiB) is rejected
        let huge = "x".repeat(16 * 1024 + 1);
        let err = db
            .update_bot_blueprint_patrol_state(&b1_done.id, None, None, Some(&huge))
            .unwrap_err();
        assert!(err.to_string().contains("PENDING_PUBLISH_TOO_LARGE"));
    }

    #[test]
    fn remote_schedules_heartbeat_meta_and_directive_delete_roundtrip() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("sync.db")).unwrap();

        let meta0 = db.get_bot_heartbeat_meta().unwrap();
        assert_eq!(meta0.total_heartbeats, 0);
        assert!(meta0.last_heartbeat_at.is_none());

        db.record_bot_heartbeat_meta("ChatGPT Tasks").unwrap();
        db.record_bot_heartbeat_meta("").unwrap();
        let meta1 = db.get_bot_heartbeat_meta().unwrap();
        assert_eq!(meta1.total_heartbeats, 2);
        assert_eq!(meta1.last_peer_client, "ChatGPT Tasks");
        assert!(meta1.last_heartbeat_at.is_some());

        // First sync without remote_id, second sync WITH remote_id should dedup into same row
        let s1 = db
            .upsert_remote_schedule(
                "Gemini",
                "",
                "McpHome 总巡检",
                "0 * * * *",
                "active",
                "initial sync",
            )
            .unwrap();
        assert_eq!(s1.id, "S-001");
        let s1_upd = db
            .upsert_remote_schedule(
                "Gemini",
                "sched-01",
                "McpHome 总巡检",
                "0 */4 * * *",
                "paused",
                "paused by directive",
            )
            .unwrap();
        assert_eq!(s1_upd.id, "S-001");
        assert_eq!(s1_upd.remote_id, "sched-01");
        assert_eq!(s1_upd.status, "paused");
        assert_eq!(s1_upd.cadence, "0 */4 * * *");
        assert_eq!(db.list_remote_schedules(20).unwrap().len(), 1);
        assert!(db.delete_remote_schedule("S-001").unwrap());
        assert!(db.list_remote_schedules(20).unwrap().is_empty());

        // Pending directives with identical action+target+cron deduplicate cleanly
        let d1 = db
            .create_schedule_directive("delete_schedule", "McpHome 总巡检", "", "", "", "cleanup 1")
            .unwrap();
        let d2 = db
            .create_schedule_directive("delete_schedule", "McpHome 总巡检", "", "", "", "cleanup 2")
            .unwrap();
        assert_eq!(d1.id, d2.id);
        assert_eq!(d2.reason, "cleanup 2");
        assert_eq!(
            db.list_schedule_directives(Some("pending"), 10)
                .unwrap()
                .len(),
            1
        );
        assert!(db.delete_schedule_directive(&d1.id).unwrap());
        assert!(db.list_schedule_directives(None, 10).unwrap().is_empty());

        assert_eq!(compute_recommended_cadence(Some(10)).0, "*/10 * * * *");
        assert_eq!(compute_recommended_cadence(Some(30)).0, "*/30 * * * *");
        assert_eq!(compute_recommended_cadence(Some(60)).0, "0 * * * *");
        assert_eq!(compute_recommended_cadence(Some(180)).0, "0 */4 * * *");
        assert_eq!(compute_recommended_cadence(Some(360)).0, "0 9 * * *");
        assert_eq!(compute_recommended_cadence(None).0, "0 9 * * *");
    }

    #[test]
    fn bot_owner_account_isolation_and_clear_workspace_work() {
        let dir =
            std::env::temp_dir().join(format!("mcp_bot_owner_{}", uuid::Uuid::new_v4().simple()));
        let _ = std::fs::create_dir_all(&dir);
        let cfg = crate::config::AppConfig::new_default("admin", "tok", &dir);
        let db = Arc::new(crate::db::Database::open_in_memory().unwrap());
        let state = AppState::new(dir.join("config.toml"), cfg, Arc::clone(&db));

        let b_gem = db
            .upsert_bot_blueprint(
                None,
                "Gem Bot",
                "sre_watchdog",
                "proj_a",
                "ops-readonly",
                "L1",
                "p1",
                "",
                "10m",
                Some(10),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        let b_gem = db
            .set_bot_owner_account(&b_gem.id, "oauth:cid_gem")
            .unwrap()
            .unwrap();
        assert_eq!(b_gem.owner_account, "oauth:cid_gem");
        let cleared = db.set_bot_workspace(&b_gem.id, "").unwrap().unwrap();
        assert_eq!(cleared.workspace, "");

        let b_claude = db
            .upsert_bot_blueprint(
                None,
                "Claude Bot",
                "pm_guardian",
                "",
                "patrol-only",
                "L1",
                "p2",
                "",
                "1h",
                Some(60),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        db.set_bot_owner_account(&b_claude.id, "oauth:cid_claude")
            .unwrap();

        let _b_global = db
            .upsert_bot_blueprint(
                None,
                "Global Bot",
                "custom",
                "",
                "patrol-only",
                "L1",
                "p3",
                "",
                "1h",
                Some(60),
                None,
                Some(3),
                "active",
            )
            .unwrap();

        let hb_gem =
            build_bot_heartbeat(&state, None, 20, Some("Gemini"), Some("oauth:cid_gem")).unwrap();
        let gem_names: Vec<&str> = hb_gem.due_bots.iter().map(|b| b.name.as_str()).collect();
        assert!(gem_names.contains(&"Gem Bot"));
        assert!(!gem_names.contains(&"Global Bot"));
        assert!(!gem_names.contains(&"Claude Bot"));

        let hb_gem_with_global = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: None,
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: Some("oauth:cid_gem"),
                caller_account: Some("oauth:cid_gem"),
                bot_ids: Vec::new(),
                include_global: true,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        let gem_global_names: Vec<&str> = hb_gem_with_global
            .due_bots
            .iter()
            .map(|b| b.name.as_str())
            .collect();
        assert!(gem_global_names.contains(&"Gem Bot"));
        assert!(gem_global_names.contains(&"Global Bot"));
        assert!(!gem_global_names.contains(&"Claude Bot"));

        // Caller identity auto-isolation when owner_account is omitted
        let hb_claude_auto = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: None,
                limit: 20,
                peer_client: Some("Claude"),
                owner_account: None,
                caller_account: Some("oauth:cid_claude"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_claude_auto.identity_check.matched);
        assert_eq!(
            hb_claude_auto.identity_check.effective_owner_account,
            "oauth:cid_claude"
        );
        let claude_names: Vec<&str> = hb_claude_auto
            .due_bots
            .iter()
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(claude_names, vec!["Claude Bot"]);

        // Cross-account mismatch detection blocks returning other account's bots
        let hb_mismatch = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: None,
                limit: 20,
                peer_client: Some("Claude"),
                owner_account: Some("oauth:cid_gem"),
                caller_account: Some("oauth:cid_claude"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: true,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(!hb_mismatch.identity_check.matched);
        assert!(hb_mismatch.due_bots.is_empty());
        assert!(hb_mismatch
            .identity_check
            .mismatch_reason
            .contains("ACCOUNT_MISMATCH"));

        // Per-account heartbeat records remain isolated
        let hbs = db.list_bot_account_heartbeats(20).unwrap();
        let gem_hb = hbs
            .iter()
            .find(|h| h.owner_account == "oauth:cid_gem")
            .unwrap();
        let claude_hb = hbs
            .iter()
            .find(|h| h.owner_account == "oauth:cid_claude")
            .unwrap();
        assert_eq!(gem_hb.last_verify_status, "account_mismatch");
        assert_eq!(claude_hb.last_verify_status, "ok");

        // Per-account directive isolation & fine-grained bot_ids targeting
        let b_gem2 = db
            .upsert_bot_blueprint(
                None,
                "Gem Bot 2",
                "pm_guardian",
                "",
                "patrol-only",
                "L1",
                "p4",
                "",
                "1h",
                Some(60),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        db.set_bot_owner_account(&b_gem2.id, "oauth:cid_gem")
            .unwrap();
        db.create_schedule_directive_scoped(
            "pause_schedule",
            "McpHome·Gemini",
            "",
            "",
            "",
            "pause gem",
            "oauth:cid_gem",
            &b_gem.id,
        )
        .unwrap();
        db.create_schedule_directive_scoped(
            "pause_schedule",
            "McpHome·Claude",
            "",
            "",
            "",
            "pause claude",
            "oauth:cid_claude",
            "",
        )
        .unwrap();

        let hb_gem_single = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: None,
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: Some("oauth:cid_gem"),
                caller_account: Some("oauth:cid_gem"),
                bot_ids: vec![b_gem.id.clone()],
                include_global: false,
                verify_only: true,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_gem_single.identity_check.matched);
        assert_eq!(
            hb_gem_single.identity_check.matched_bot_ids,
            vec![b_gem.id.clone()]
        );
        assert_eq!(hb_gem_single.pending_directives.len(), 1);
        assert_eq!(
            hb_gem_single.pending_directives[0].owner_account,
            "oauth:cid_gem"
        );
        assert!(hb_gem_single.agent_instructions.contains("VERIFY_ONLY_OK"));

        // Per-account remote_schedules never collide even with same name
        let rs1 = db
            .upsert_remote_schedule_scoped(
                "Gemini",
                "",
                "McpHome 自动巡检",
                "*/10 * * * *",
                "active",
                "",
                "oauth:cid_gem",
                &b_gem.id,
            )
            .unwrap();
        let rs2 = db
            .upsert_remote_schedule_scoped(
                "Gemini",
                "",
                "McpHome 自动巡检",
                "0 * * * *",
                "active",
                "",
                "oauth:cid_claude",
                &b_claude.id,
            )
            .unwrap();
        assert_ne!(rs1.id, rs2.id);
        assert_eq!(rs1.owner_account, "oauth:cid_gem");
        assert_eq!(rs2.owner_account, "oauth:cid_claude");
    }

    #[test]
    fn verify_only_empty_warns_and_trims_stale_workers_and_memory_timeline() {
        let now = Utc::now();
        // Memory timeline caps to max_entries and strips newlines
        let mut notes = String::new();
        for i in 1..=12 {
            notes = append_memory_timeline(&notes, &format!("sample #{}\nextra", i), now, 10);
        }
        let lines: Vec<&str> = notes.lines().collect();
        assert_eq!(lines.len(), 10);
        assert!(lines[0].contains("sample #3 extra"));
        assert!(lines[9].contains("sample #12 extra"));

        // trim_active_workers drops workers finished >24h ago, keeps running & recent, and truncates long text
        let long_prompt = "字".repeat(400);
        let stale_worker = CliWorkerRecord {
            id: "W-OLD".to_string(),
            workspace: "w".to_string(),
            engine: "claude".to_string(),
            prompt: long_prompt.clone(),
            task_id: String::new(),
            worktree_path: String::new(),
            branch: String::new(),
            status: "completed".to_string(),
            exit_code: Some(0),
            output_tail: long_prompt.clone(),
            preview_url: String::new(),
            created_at: (now - Duration::days(7)).to_rfc3339(),
            finished_at: Some((now - Duration::days(7)).to_rfc3339()),
        };
        let running_worker = CliWorkerRecord {
            id: "W-RUN".to_string(),
            status: "running".to_string(),
            finished_at: None,
            ..stale_worker.clone()
        };
        let trimmed = trim_active_workers(vec![stale_worker, running_worker], now);
        assert_eq!(trimmed.len(), 1);
        assert_eq!(trimmed[0].id, "W-RUN");
        assert!(trimmed[0].prompt.ends_with("... [truncated]"));
        assert!(trimmed[0].output_tail.ends_with("... [truncated]"));

        // verify_only with 0 matched bots emits VERIFY_EMPTY_WARNING and reports unbound_legacy_bot_count
        let dir = tempdir().unwrap();
        let cfg = crate::config::AppConfig::new_default("admin", "tok", dir.path());
        let db = Arc::new(crate::db::Database::open_in_memory().unwrap());
        db.upsert_bot_blueprint(
            None,
            "Legacy Global Bot",
            "pm_guardian",
            "",
            "patrol-only",
            "L1",
            "check",
            "",
            "daily",
            Some(60),
            None,
            Some(3),
            "active",
        )
        .unwrap();
        let state = AppState::new(dir.path().join("config.toml"), cfg, Arc::clone(&db));
        let hb_empty = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: None,
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: Some("oauth:cid_empty"),
                caller_account: Some("oauth:cid_empty"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: true,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_empty.agent_instructions.contains("VERIFY_EMPTY_WARNING"));
        assert_eq!(hb_empty.unbound_legacy_bot_count, 1);
        assert!(hb_empty.needs_attention);
        assert!(hb_empty.due_bots.is_empty());
        assert!(hb_empty.active_workers.is_empty());

        // 5-stage chatroom dispatch lifecycle: user_task -> mail_sent -> received (auto on heartbeat) -> done
        let did = db.next_bot_dispatch_id().unwrap();
        assert_eq!(did, "D-001");
        db.append_bot_dispatch_message(
            &did, "flowpic", "B-001", "研发 Bot", "user_task", "user", "加一个 SVG 导出", "pending",
        )
        .unwrap();
        db.append_bot_dispatch_message(
            &did, "flowpic", "B-001", "研发 Bot", "mail_sent", "system", "已发邮件", "mail_sent",
        )
        .unwrap();
        assert_eq!(sanitize_ws_wake_token("flowpic"), "McpHomeWake_flowpic");
        assert_eq!(sanitize_ws_wake_token(""), "McpHomeWake_global");
        assert_eq!(sanitize_ws_wake_token("my-proj.v2"), "McpHomeWake_my_proj_v2");

        // dry_run=true must NOT mutate dispatch status or insert a received bubble
        let hb_dry = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("flowpic"),
                limit: 20,
                peer_client: Some("DryRun"),
                owner_account: None,
                caller_account: None,
                bot_ids: Vec::new(),
                include_global: true,
                verify_only: false,
                dry_run: true,
            },
        )
        .unwrap();
        assert_eq!(hb_dry.pending_dispatches.len(), 1);
        assert_eq!(
            db.list_bot_dispatch_messages(Some("flowpic"), None, 20)
                .unwrap()
                .len(),
            2
        );

        let hb_ws = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("flowpic"),
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: None,
                caller_account: None,
                bot_ids: Vec::new(),
                include_global: true,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_ws.needs_attention);
        assert_eq!(hb_ws.pending_dispatches.len(), 1);
        assert!(hb_ws.agent_instructions.contains("USER_DISPATCH"));
        let msgs = db.list_bot_dispatch_messages(Some("flowpic"), None, 20).unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2].stage, "received");
        db.append_bot_dispatch_message(
            &did, "flowpic", "B-001", "研发 Bot", "done", "Gemini", "已完成 SVG 导出", "done",
        )
        .unwrap();
        assert!(db.list_pending_bot_dispatches(Some("flowpic"), 20).unwrap().is_empty());

        // Round 4/5 regression tests: __global__ room isolation + cross-account dispatch protection
        let b_proj = db
            .upsert_bot_blueprint(
                None,
                "Flowpic Bot",
                "pm_guardian",
                "flowpic",
                "patrol-only",
                "L1",
                "check",
                "",
                "4h",
                Some(60),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        db.set_bot_owner_account(&b_proj.id, "oauth:cid_a").unwrap();
        // __global__ blueprint query must NOT return project-bound bots
        let global_only_bots = db.list_bot_blueprints(None, Some("__global__"), 50).unwrap();
        assert!(global_only_bots.iter().all(|b| b.workspace.is_empty()));

        let did2 = db.next_bot_dispatch_id().unwrap();
        db.append_bot_dispatch_message(
            &did2,
            "flowpic",
            &b_proj.id,
            &b_proj.name,
            "user_task",
            "user",
            "仅限 Account A",
            "pending",
        )
        .unwrap();
        // Global room heartbeat must NOT steal flowpic's pending dispatch
        let hb_global = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("__global__"),
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: Some("oauth:cid_a"),
                caller_account: Some("oauth:cid_a"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_global.pending_dispatches.is_empty());

        // Account B in same workspace must NOT steal Account A's targeted dispatch
        let hb_other_acct = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("flowpic"),
                limit: 20,
                peer_client: Some("Claude"),
                owner_account: Some("oauth:cid_b"),
                caller_account: Some("oauth:cid_b"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert!(hb_other_acct.pending_dispatches.is_empty());

        // Account A in flowpic DOES receive its targeted dispatch
        let hb_owner = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("flowpic"),
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: Some("oauth:cid_a"),
                caller_account: Some("oauth:cid_a"),
                bot_ids: Vec::new(),
                include_global: false,
                verify_only: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(hb_owner.pending_dispatches.len(), 1);
        assert_eq!(hb_owner.pending_dispatches[0].dispatch_id, did2);

        // Round 8 regression test: clearing Bot workspace back to global via "__global__" sentinel
        let moved_global = db
            .upsert_bot_blueprint(
                Some(&b_proj.id),
                "",
                "",
                "__global__",
                "",
                "",
                "",
                "",
                "",
                None,
                None,
                None,
                "",
            )
            .unwrap();
        assert_eq!(moved_global.workspace, "");
    }

    #[test]
    fn workflow_bot_skips_patrol_and_dispatch_task_id_and_activity_work() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("wf.db")).unwrap();
        let wf_tpl = find_template("workflow-review-fix-commit").unwrap();
        assert_eq!(wf_tpl.bot_kind, "workflow");

        let mut wf_bot = db
            .upsert_bot_blueprint(
                None,
                wf_tpl.name,
                wf_tpl.role,
                "",
                wf_tpl.tool_profile,
                wf_tpl.autonomy_level,
                wf_tpl.default_prompt,
                wf_tpl.notify_condition,
                wf_tpl.cadence_hint,
                Some(0),
                None,
                Some(3),
                "active",
            )
            .unwrap();
        wf_bot = db.set_bot_kind(&wf_bot.id, "workflow").unwrap().unwrap();
        assert_eq!(wf_bot.bot_kind, "workflow");
        assert!(!is_bot_due(&wf_bot, Utc::now()));

        // Dispatch with linked task_id -> subsequent stage messages inherit task_id
        let did = db.next_bot_dispatch_id().unwrap();
        db.append_bot_dispatch_message(
            &did,
            "fav",
            &wf_bot.id,
            &wf_bot.name,
            "user_task",
            "user",
            "fav",
            "pending",
        )
        .unwrap();
        db.set_bot_dispatch_task_id(&did, "TASK-042").unwrap();
        let done_msg = db
            .append_bot_dispatch_message(
                &did,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "done",
                "Gemini",
                "已审查并提交",
                "done",
            )
            .unwrap();
        assert_eq!(done_msg.task_id, "TASK-042");

        // Room latest activity map contains "fav"
        let act = db.latest_dispatch_activity_by_workspace().unwrap();
        assert!(act.contains_key("fav"));

        // Bot-scoped clear deletes only target bot's messages without touching other bots
        let did2 = db.next_bot_dispatch_id().unwrap();
        db.append_bot_dispatch_message(
            &did2,
            "fav",
            "BOT-OTHER",
            "Other Bot",
            "user_task",
            "user",
            "other",
            "pending",
        )
        .unwrap();
        let cleared = db
            .clear_bot_dispatch_messages(None, Some(&wf_bot.id))
            .unwrap();
        assert_eq!(cleared, 2);
        let remaining = db
            .list_bot_dispatch_messages(Some("fav"), None, 50)
            .unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].bot_id, "BOT-OTHER");

        // Heartbeat with pending dispatch to a cross-project workflow bot MUST attach that
        // workflow bot into due_bots so the AI receives its full workflow prompt, while
        // remaining silent when no dispatch is pending.
        let cfg_path = dir.path().join("config.json");
        let cfg = crate::config::AppConfig::new_default("pw", "tok", dir.path());
        let state = AppState::new(cfg_path, cfg, Arc::new(db));
        let did_wf = state.db.next_bot_dispatch_id().unwrap();
        state
            .db
            .append_bot_dispatch_message(
                &did_wf,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "user_task",
                "user",
                "fav",
                "pending",
            )
            .unwrap();
        let hb_with_dispatch = build_bot_heartbeat_scoped(
            &state,
            BotHeartbeatOptions {
                workspace: Some("fav"),
                limit: 20,
                peer_client: Some("Gemini"),
                owner_account: None,
                caller_account: None,
                bot_ids: Vec::new(),
                include_global: true,
                verify_only: false,
                dry_run: true,
            },
        )
        .unwrap();
        assert!(hb_with_dispatch.needs_attention);
        assert!(hb_with_dispatch
            .pending_dispatches
            .iter()
            .any(|d| d.dispatch_id == did_wf && d.bot_id == wf_bot.id));
        assert!(hb_with_dispatch
            .due_bots
            .iter()
            .any(|b| b.id == wf_bot.id && b.bot_kind == "workflow"));

        // Wake email debounce check: once mail_sent is recorded for did_wf, find_recent_inflight_wake_mail hits it
        state
            .db
            .append_bot_dispatch_message(
                &did_wf,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "mail_sent",
                "system",
                "wake sent",
                "mail_sent",
            )
            .unwrap();
        let inflight = state
            .db
            .find_recent_inflight_wake_mail("fav", 25, true)
            .unwrap();
        assert_eq!(inflight.as_deref(), Some(did_wf.as_str()));

        // Cross-workspace workflow debounce: another workspace ("flowpic") should also see the recent workflow mail_sent
        let cross_ws_inflight = state
            .db
            .find_recent_inflight_wake_mail("flowpic", 25, true)
            .unwrap();
        assert_eq!(cross_ws_inflight.as_deref(), Some(did_wf.as_str()));

        // Concurrency guard + queued FIFO promotion check
        state
            .db
            .append_bot_dispatch_message(
                &did_wf,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "received",
                "Gemini",
                "started",
                "received",
            )
            .unwrap();
        assert!(state
            .db
            .find_running_workspace_dispatch("fav")
            .unwrap()
            .is_some());
        let did_q = state.db.next_bot_dispatch_id().unwrap();
        state
            .db
            .append_bot_dispatch_message(
                &did_q,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "user_task",
                "user",
                "queued follow-up",
                "queued",
            )
            .unwrap();
        let promoted = state
            .db
            .promote_next_queued_workspace_dispatch("fav")
            .unwrap()
            .unwrap();
        assert_eq!(promoted.dispatch_id, did_q);
        assert_eq!(promoted.status, "pending");

        // Cancel pending dispatch -> transitions to cancelled and cannot be cancelled twice
        let cancelled = state.db.cancel_bot_dispatch(&did_q).unwrap();
        assert!(cancelled.is_some());
        assert_eq!(cancelled.unwrap().status, "cancelled");
        assert!(state.db.cancel_bot_dispatch(&did_q).unwrap().is_none());

        // Active dispatch counts reflect the still-received dispatch on `fav`
        let (by_ws, by_bot) = state.db.active_dispatch_counts().unwrap();
        assert_eq!(by_ws.get("fav").map(|c| c.running), Some(1));
        assert_eq!(by_bot.get(&wf_bot.id).map(|c| c.running), Some(1));

        // Non-force cancel rejects `received` dispatch, while force=true terminates it and frees concurrency lock
        assert!(state.db.cancel_bot_dispatch(&did_wf).unwrap().is_none());
        let forced = state
            .db
            .cancel_bot_dispatch_with_options(&did_wf, true)
            .unwrap();
        assert!(forced.is_some());
        assert_eq!(forced.unwrap().status, "cancelled");
        assert!(state
            .db
            .find_running_workspace_dispatch("fav")
            .unwrap()
            .is_none());
        let (by_ws_after, _) = state.db.active_dispatch_counts().unwrap();
        assert_eq!(by_ws_after.get("fav").map(|c| c.running).unwrap_or(0), 0);

        // Per-Bot webhook token is deterministic, isolated across bots, and verifies cleanly
        let tok_a = compute_bot_webhook_token("hash_v1", "B-001");
        let tok_a2 = compute_bot_webhook_token("hash_v1", "b-001");
        let tok_b = compute_bot_webhook_token("hash_v1", "B-002");
        assert_eq!(tok_a.len(), 32);
        assert_eq!(tok_a, tok_a2);
        assert_ne!(tok_a, tok_b);
        assert!(verify_bot_webhook_token("hash_v1", "B-001", &tok_a));
        assert!(!verify_bot_webhook_token("hash_v1", "B-001", &tok_b));
        assert!(!verify_bot_webhook_token("hash_v2", "B-001", &tok_a));

        // Parent-Child delegation linkage & depth calculation
        let child_did = state.db.next_bot_dispatch_id().unwrap();
        state
            .db
            .append_bot_dispatch_message(
                &child_did,
                "fav",
                &wf_bot.id,
                &wf_bot.name,
                "user_task",
                "user",
                "delegated child check",
                "pending",
            )
            .unwrap();
        state
            .db
            .set_bot_dispatch_parent_id(&child_did, &did_wf)
            .unwrap();
        assert_eq!(state.db.dispatch_delegation_depth(&did_wf).unwrap(), 0);
        assert_eq!(state.db.dispatch_delegation_depth(&child_did).unwrap(), 1);
        let children = state.db.list_child_bot_dispatches(&did_wf).unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].dispatch_id, child_did);
        assert_eq!(children[0].parent_dispatch_id, did_wf);
        // `has_inflight_workspace_dispatch` guards against double-promoting queued tasks while `child_did` is pending
        assert!(state.db.has_inflight_workspace_dispatch("fav").unwrap());
    }
}
