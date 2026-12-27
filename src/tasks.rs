use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const TASKS_REL_DIR: &str = ".mcp-server-box/tasks";

pub const VALID_STATUSES: [&str; 5] = ["todo", "in_progress", "in_review", "blocked", "done"];
pub const VALID_PRIORITIES: [&str; 4] = ["low", "medium", "high", "urgent"];
pub const VALID_TASK_TYPES: [&str; 5] = ["feature", "bug", "optimize", "research", "chore"];
pub const VALID_VERIFICATION_STATUSES: [&str; 3] = ["passed", "failed", "unproven"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectTaskSummary {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    #[serde(default)]
    pub task_type: String,
    pub branch: String,
    #[serde(default)]
    pub worktree_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub session_key: String,
    #[serde(default)]
    pub verification_status: String,
    #[serde(default)]
    pub verification_command: String,
    #[serde(default)]
    pub verified_at: String,
    #[serde(default)]
    pub checklist_total: usize,
    #[serde(default)]
    pub checklist_done: usize,
    pub created_at: String,
    pub updated_at: String,
    pub rel_path: String,
}

pub fn count_markdown_checklist(body: &str) -> (usize, usize) {
    let mut total = 0usize;
    let mut done = 0usize;
    for line in body.lines() {
        let t = line.trim_start();
        if t.starts_with("- [ ] ") || t.starts_with("* [ ] ") {
            total += 1;
        } else if t.starts_with("- [x] ")
            || t.starts_with("- [X] ")
            || t.starts_with("* [x] ")
            || t.starts_with("* [X] ")
        {
            total += 1;
            done += 1;
        }
    }
    (total, done)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectTask {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    #[serde(default)]
    pub task_type: String,
    pub branch: String,
    #[serde(default)]
    pub worktree_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub session_key: String,
    #[serde(default)]
    pub verification_status: String,
    #[serde(default)]
    pub verification_command: String,
    #[serde(default)]
    pub verified_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub rel_path: String,
    pub body: String,
}

#[derive(Debug, Default)]
pub struct TaskUpdatePatch {
    pub title: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub task_type: Option<String>,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub body: Option<String>,
    pub progress_note: Option<String>,
    pub verification_status: Option<String>,
    pub verification_command: Option<String>,
    pub verification_summary: Option<String>,
    pub actor: Option<String>,
}

pub fn normalize_verification_status(raw: &str) -> Result<String> {
    let s = raw.trim().to_lowercase();
    if VALID_VERIFICATION_STATUSES.contains(&s.as_str()) {
        Ok(s)
    } else {
        bail!(
            "INVALID_VERIFICATION_STATUS: '{}' (expected one of: {})",
            raw,
            VALID_VERIFICATION_STATUSES.join(", ")
        )
    }
}

pub fn normalize_status(raw: &str) -> Result<String> {
    let s = raw.trim().to_lowercase();
    if VALID_STATUSES.contains(&s.as_str()) {
        Ok(s)
    } else {
        bail!(
            "INVALID_TASK_STATUS: '{}' (expected one of: {})",
            raw,
            VALID_STATUSES.join(", ")
        )
    }
}

pub fn normalize_priority(raw: &str) -> Result<String> {
    let p = raw.trim().to_lowercase();
    if VALID_PRIORITIES.contains(&p.as_str()) {
        Ok(p)
    } else {
        bail!(
            "INVALID_TASK_PRIORITY: '{}' (expected one of: {})",
            raw,
            VALID_PRIORITIES.join(", ")
        )
    }
}

pub fn normalize_task_type(raw: &str) -> Result<String> {
    let t = raw.trim().to_lowercase();
    match t.as_str() {
        "feature" | "feat" | "需求" | "新需求" | "功能" | "新功能" => {
            Ok("feature".to_string())
        }
        "bug" | "fix" | "bugfix" | "修复" | "修复bug" | "缺陷" | "故障" => {
            Ok("bug".to_string())
        }
        "optimize" | "opt" | "perf" | "refactor" | "优化" | "重构" | "改进" | "体验" => {
            Ok("optimize".to_string())
        }
        "research" | "study" | "docs" | "学习" | "调研" | "评估" | "文档" | "研究" => {
            Ok("research".to_string())
        }
        "chore" | "build" | "ci" | "release" | "维护" | "打包" | "发布" | "配置" => {
            Ok("chore".to_string())
        }
        _ => bail!(
            "INVALID_TASK_TYPE: '{}' (expected one of: {})",
            raw,
            VALID_TASK_TYPES.join(", ")
        ),
    }
}

/// Automatically classify task type from title + body when not explicitly specified.
pub fn infer_task_type(title: &str, body: &str) -> String {
    let combined = format!("{} {}", title, body).to_lowercase();
    if combined.contains("bug")
        || combined.contains("修复")
        || combined.contains("无效")
        || combined.contains("报错")
        || combined.contains("失败")
        || combined.contains("异常")
        || combined.contains("丢失")
        || combined.contains("崩溃")
        || combined.contains("闪退")
        || combined.contains("fix")
    {
        "bug".to_string()
    } else if combined.contains("学习")
        || combined.contains("调研")
        || combined.contains("评估")
        || combined.contains("分析")
        || combined.contains("研究")
        || combined.contains("借鉴")
        || combined.contains("research")
    {
        "research".to_string()
    } else if combined.contains("优化")
        || combined.contains("重构")
        || combined.contains("改进")
        || combined.contains("提速")
        || combined.contains("简化")
        || combined.contains("移除")
        || combined.contains("beautify")
        || combined.contains("refactor")
        || combined.contains("optimize")
    {
        "optimize".to_string()
    } else if combined.contains("打包")
        || combined.contains("发布")
        || combined.contains("版本号")
        || combined.contains("构建")
        || combined.contains("部署")
        || combined.contains("chore")
        || combined.contains("ci")
    {
        "chore".to_string()
    } else {
        "feature".to_string()
    }
}

pub fn validate_task_id(id: &str) -> Result<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("INVALID_TASK_ID: task_id must be 1..64 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!(
            "INVALID_TASK_ID: '{}' may only contain ASCII letters, digits, '-' and '_'",
            trimmed
        );
    }
    Ok(trimmed.to_string())
}

fn tasks_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".mcp-server-box").join("tasks")
}

fn task_file_path(workspace_root: &Path, task_id: &str) -> Result<PathBuf> {
    let safe = validate_task_id(task_id)?;
    Ok(tasks_dir(workspace_root).join(format!("{}.md", safe)))
}

fn status_rank(status: &str) -> u8 {
    match status {
        "in_progress" => 0,
        "blocked" => 1,
        "in_review" => 2,
        "todo" => 3,
        "done" => 4,
        _ => 5,
    }
}

fn priority_rank(priority: &str) -> u8 {
    match priority {
        "urgent" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

fn unquote_yaml(v: &str) -> String {
    let t = v.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        let inner = &t[1..t.len() - 1];
        if t.starts_with('"') {
            inner.replace("\\\"", "\"").replace("\\\\", "\\")
        } else {
            inner.replace("''", "'")
        }
    } else {
        t.to_string()
    }
}

fn quote_yaml(v: &str) -> String {
    let clean = v.replace(['\r', '\n'], " ");
    let escaped = clean.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped)
}

fn parse_task_markdown(fallback_id: &str, rel_path: String, raw: &str) -> ProjectTask {
    let normalized = raw.replace("\r\n", "\n");
    let mut id = fallback_id.to_string();
    let mut title = fallback_id.to_string();
    let mut status = "todo".to_string();
    let mut priority = "medium".to_string();
    let mut task_type = String::new();
    let mut branch = String::new();
    let mut worktree_path = String::new();
    let mut source = String::new();
    let mut session_key = String::new();
    let mut verification_status = String::new();
    let mut verification_command = String::new();
    let mut verified_at = String::new();
    let mut created_at = String::new();
    let mut updated_at = String::new();
    let mut body = normalized.clone();

    if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end_idx) = rest.find("\n---\n").or_else(|| {
            if rest.ends_with("\n---") {
                Some(rest.len() - 4)
            } else {
                None
            }
        }) {
            let fm = &rest[..end_idx];
            let after = &rest[end_idx..];
            body = after
                .strip_prefix("\n---\n")
                .or_else(|| after.strip_prefix("\n---"))
                .unwrap_or("")
                .trim_start_matches('\n')
                .to_string();

            for line in fm.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    let val = unquote_yaml(v);
                    match key {
                        "id" if !val.is_empty() => id = val,
                        "title" if !val.is_empty() => title = val,
                        "status" if VALID_STATUSES.contains(&val.to_lowercase().as_str()) => {
                            status = val.to_lowercase();
                        }
                        "priority" if VALID_PRIORITIES.contains(&val.to_lowercase().as_str()) => {
                            priority = val.to_lowercase();
                        }
                        "task_type" | "type" => {
                            if let Ok(norm) = normalize_task_type(&val) {
                                task_type = norm;
                            }
                        }
                        "branch" => branch = val,
                        "worktree_path" => worktree_path = val,
                        "source" => source = val,
                        "session_key" => session_key = val,
                        "verification_status" => {
                            if let Ok(norm) = normalize_verification_status(&val) {
                                verification_status = norm;
                            }
                        }
                        "verification_command" => verification_command = val,
                        "verified_at" => verified_at = val,
                        "created_at" => created_at = val,
                        "updated_at" => updated_at = val,
                        _ => {}
                    }
                }
            }
        }
    }

    if task_type.is_empty() {
        task_type = infer_task_type(&title, &body);
    }

    ProjectTask {
        id,
        title,
        status,
        priority,
        task_type,
        branch,
        worktree_path,
        source,
        session_key,
        verification_status,
        verification_command,
        verified_at,
        created_at,
        updated_at,
        rel_path,
        body,
    }
}

fn render_task_markdown(task: &ProjectTask) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("id: {}\n", task.id));
    out.push_str(&format!("title: {}\n", quote_yaml(&task.title)));
    out.push_str(&format!("status: {}\n", task.status));
    out.push_str(&format!("priority: {}\n", task.priority));
    if !task.task_type.is_empty() {
        out.push_str(&format!("task_type: {}\n", task.task_type));
    }
    out.push_str(&format!("branch: {}\n", quote_yaml(&task.branch)));
    if !task.worktree_path.is_empty() {
        out.push_str(&format!(
            "worktree_path: {}\n",
            quote_yaml(&task.worktree_path)
        ));
    }
    if !task.source.is_empty() {
        out.push_str(&format!("source: {}\n", quote_yaml(&task.source)));
    }
    if !task.session_key.is_empty() {
        out.push_str(&format!("session_key: {}\n", quote_yaml(&task.session_key)));
    }
    if !task.verification_status.is_empty() {
        out.push_str(&format!(
            "verification_status: {}\n",
            task.verification_status
        ));
    }
    if !task.verification_command.is_empty() {
        out.push_str(&format!(
            "verification_command: {}\n",
            quote_yaml(&task.verification_command)
        ));
    }
    if !task.verified_at.is_empty() {
        out.push_str(&format!("verified_at: {}\n", task.verified_at));
    }
    out.push_str(&format!("created_at: {}\n", task.created_at));
    out.push_str(&format!("updated_at: {}\n", task.updated_at));
    out.push_str("---\n\n");
    let trimmed_body = task.body.trim_start_matches('\n');
    out.push_str(trimmed_body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn list_workspace_tasks(
    workspace_root: &Path,
    status_filter: Option<&str>,
) -> Result<Vec<ProjectTaskSummary>> {
    let filter_norm = match status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(normalize_status(s)?),
        None => None,
    };

    let dir = tasks_dir(workspace_root);
    if !dir.is_dir() {
        return Ok(vec![]);
    }

    let mut list = Vec::new();
    let entries = std::fs::read_dir(&dir)?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("md"))
            != Some(true)
        {
            continue;
        }
        let stem = match p.file_stem().and_then(|s| s.to_str()) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };
        let raw = match std::fs::read_to_string(&p) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let rel_path = format!("{}/{}.md", TASKS_REL_DIR, stem);
        let task = parse_task_markdown(&stem, rel_path, &raw);
        if let Some(ref wanted) = filter_norm {
            if &task.status != wanted {
                continue;
            }
        }
        let (checklist_total, checklist_done) = count_markdown_checklist(&task.body);
        list.push(ProjectTaskSummary {
            id: task.id,
            title: task.title,
            status: task.status,
            priority: task.priority,
            task_type: task.task_type,
            branch: task.branch,
            worktree_path: task.worktree_path,
            source: task.source,
            session_key: task.session_key,
            verification_status: task.verification_status,
            verification_command: task.verification_command,
            verified_at: task.verified_at,
            checklist_total,
            checklist_done,
            created_at: task.created_at,
            updated_at: task.updated_at,
            rel_path: task.rel_path,
        });
    }

    list.sort_by(|a, b| {
        status_rank(&a.status)
            .cmp(&status_rank(&b.status))
            .then_with(|| priority_rank(&a.priority).cmp(&priority_rank(&b.priority)))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(list)
}

pub fn get_workspace_task(workspace_root: &Path, task_id: &str) -> Result<ProjectTask> {
    let safe_id = validate_task_id(task_id)?;
    let path = task_file_path(workspace_root, &safe_id)?;
    if !path.is_file() {
        bail!(
            "TASK_NOT_FOUND: task '{}' not found in {}",
            safe_id,
            TASKS_REL_DIR
        );
    }
    let raw = std::fs::read_to_string(&path)?;
    let rel_path = format!("{}/{}.md", TASKS_REL_DIR, safe_id);
    Ok(parse_task_markdown(&safe_id, rel_path, &raw))
}

fn next_task_id(dir: &Path) -> String {
    let mut max_num: u32 = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("md"))
                != Some(true)
            {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if let Some(num_str) = stem.strip_prefix("T-").or_else(|| stem.strip_prefix("t-")) {
                    if let Ok(n) = num_str.parse::<u32>() {
                        if n > max_num {
                            max_num = n;
                        }
                    }
                }
            }
        }
    }
    format!("T-{:03}", max_num + 1)
}

/// Automatically detect multi-requirement numbered lists (e.g. `1、...`, `2、...` or `1. ...`, `2. ...`)
/// in a task body and append a `## 拆解子任务` Markdown checklist if one does not already exist.
#[allow(dead_code)]
pub fn auto_split_subtasks_in_body(body: &str) -> String {
    if body.contains("## 拆解子任务")
        || body.contains("- [ ]")
        || body.contains("- [x]")
        || body.contains("- [X]")
    {
        return body.to_string();
    }

    let mut extracted: Vec<String> = Vec::new();
    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Match leading digits followed by Chinese/ASCII list punctuation: 、 . ． ) ） : ：
        let digits_len = line.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len == 0 || digits_len > 2 {
            continue;
        }
        let rest = &line[digits_len..];
        let after_sep = rest
            .strip_prefix('、')
            .or_else(|| rest.strip_prefix('.'))
            .or_else(|| rest.strip_prefix('．'))
            .or_else(|| rest.strip_prefix(')'))
            .or_else(|| rest.strip_prefix('）'))
            .or_else(|| rest.strip_prefix(':'))
            .or_else(|| rest.strip_prefix('：'));
        if let Some(item_raw) = after_sep {
            let item = item_raw.trim();
            if !item.is_empty() {
                extracted.push(item.to_string());
            }
        }
    }

    if extracted.len() < 2 {
        return body.to_string();
    }

    let mut out = body.trim_end().to_string();
    out.push_str("\n\n## 拆解子任务\n\n");
    for item in extracted {
        out.push_str(&format!("- [ ] {}\n", item));
    }
    out
}

pub fn create_workspace_task(
    workspace_root: &Path,
    title: &str,
    priority: Option<&str>,
    body: Option<&str>,
    branch: Option<&str>,
) -> Result<ProjectTask> {
    let clean_title = title.trim();
    if clean_title.is_empty() {
        bail!("INVALID_TASK_TITLE: title cannot be empty");
    }
    let norm_priority = match priority.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => normalize_priority(p)?,
        None => "medium".to_string(),
    };
    let dir = tasks_dir(workspace_root);
    std::fs::create_dir_all(&dir)?;

    let id = next_task_id(&dir);
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let default_body = match body.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => format!("{}\n", b),
        None => "## 需求说明\n\n（待补充）\n".to_string(),
    };
    let inferred_type = infer_task_type(clean_title, &default_body);

    let task = ProjectTask {
        id: id.clone(),
        title: clean_title.to_string(),
        status: "todo".to_string(),
        priority: norm_priority,
        task_type: inferred_type,
        branch: branch.unwrap_or("").trim().to_string(),
        worktree_path: String::new(),
        source: String::new(),
        session_key: String::new(),
        verification_status: String::new(),
        verification_command: String::new(),
        verified_at: String::new(),
        created_at: now.clone(),
        updated_at: now,
        rel_path: format!("{}/{}.md", TASKS_REL_DIR, id),
        body: default_body,
    };

    let path = dir.join(format!("{}.md", id));
    std::fs::write(&path, render_task_markdown(&task))?;
    Ok(task)
}

pub fn update_workspace_task(
    workspace_root: &Path,
    task_id: &str,
    patch: TaskUpdatePatch,
) -> Result<ProjectTask> {
    let mut task = get_workspace_task(workspace_root, task_id)?;

    if let Some(title) = patch.title {
        let t = title.trim();
        if t.is_empty() {
            bail!("INVALID_TASK_TITLE: title cannot be empty");
        }
        task.title = t.to_string();
    }
    let status_explicit = patch.status.is_some();
    if let Some(status) = patch.status {
        task.status = normalize_status(&status)?;
    }
    if let Some(priority) = patch.priority {
        task.priority = normalize_priority(&priority)?;
    }
    if let Some(tt) = patch.task_type {
        let trimmed = tt.trim();
        if !trimmed.is_empty() {
            task.task_type = normalize_task_type(trimmed)?;
        }
    }
    if let Some(branch) = patch.branch {
        task.branch = branch.trim().to_string();
    }
    if let Some(wt) = patch.worktree_path {
        task.worktree_path = wt.trim().to_string();
    }
    if let Some(body) = patch.body {
        task.body = body.replace("\r\n", "\n");
        // Auto-advance `in_progress` -> `in_review` when all checklist items are completed
        // and caller did not explicitly lock status.
        if !status_explicit && task.status == "in_progress" {
            let (done, total) = count_markdown_checklist(&task.body);
            if total > 0 && done == total {
                task.status = "in_review".to_string();
            }
        }
    }

    let now_iso = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let now_short = Utc::now().format("%Y-%m-%d %H:%M").to_string();
    task.updated_at = now_iso.clone();

    // Prove-It-Works verification evidence tracking
    let mut verification_note_opt: Option<String> = None;
    if let Some(vs_raw) = patch.verification_status {
        let trimmed = vs_raw.trim();
        if !trimmed.is_empty() {
            let norm = normalize_verification_status(trimmed)?;
            task.verification_status = norm.clone();
            if norm == "passed" || norm == "failed" {
                task.verified_at = now_iso.clone();
            }
        }
    }
    if let Some(vcmd) = patch.verification_command {
        let trimmed = vcmd.trim();
        if !trimmed.is_empty() {
            task.verification_command = trimmed.to_string();
        }
    }
    if matches!(task.status.as_str(), "in_review" | "done") && task.verification_status.is_empty() {
        // Explicitly disclose when a task enters review/done without runtime verification evidence
        task.verification_status = "unproven".to_string();
    }
    if let Some(vsum) = patch.verification_summary {
        let clean_vsum = vsum.trim();
        if !clean_vsum.is_empty() {
            let tag = if task.verification_status.is_empty() {
                "unproven"
            } else {
                &task.verification_status
            };
            let cmd_part = if task.verification_command.is_empty() {
                String::new()
            } else {
                format!(" `{}`", task.verification_command)
            };
            verification_note_opt = Some(format!("[verify:{}]{} — {}", tag, cmd_part, clean_vsum));
        }
    }

    let combined_note = match (
        patch
            .progress_note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        verification_note_opt.as_deref(),
    ) {
        (Some(p), Some(v)) => Some(format!("{} | {}", p, v)),
        (Some(p), None) => Some(p.to_string()),
        (None, Some(v)) => Some(v.to_string()),
        (None, None) => None,
    };

    if let Some(clean_note) = combined_note {
        let actor = patch
            .actor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("ai");
        let entry = format!(
            "- [{}] ({}) [{}]: {}",
            now_short, actor, task.status, clean_note
        );
        let trimmed = task.body.trim_end();
        if trimmed.contains("## 进展记录") {
            task.body = format!("{}\n{}\n", trimmed, entry);
        } else if trimmed.is_empty() {
            task.body = format!("## 进展记录\n\n{}\n", entry);
        } else {
            task.body = format!("{}\n\n## 进展记录\n\n{}\n", trimmed, entry);
        }
    }

    let path = task_file_path(workspace_root, &task.id)?;
    if !path.parent().map(|p| p.exists()).unwrap_or(false) {
        return Err(anyhow!("TASK_DIR_MISSING: {}", TASKS_REL_DIR));
    }
    std::fs::write(&path, render_task_markdown(&task))?;
    Ok(task)
}

pub fn delete_workspace_task(workspace_root: &Path, task_id: &str) -> Result<()> {
    let safe_id = validate_task_id(task_id)?;
    let path = task_file_path(workspace_root, &safe_id)?;
    if !path.is_file() {
        bail!(
            "TASK_NOT_FOUND: task '{}' not found in {}",
            safe_id,
            TASKS_REL_DIR
        );
    }
    std::fs::remove_file(&path)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTaskMode {
    /// Server-side fallback: reuse session/explicit task, auto-merge short continuations,
    /// skip pure packaging/build one-liners, and create a task for substantive requests.
    Auto,
    /// Explicitly create a new reviewable project task (or update if session_key already exists).
    NewTask,
    /// Explicitly merge into an existing task (explicit task_id, matching session_key, or recent active task).
    ContinueTask,
    /// Archive in remote conversation timeline only; never create or modify a project task.
    LogOnly,
}

impl AgentTaskMode {
    pub fn parse_opt(raw: Option<&str>) -> Result<Self> {
        match raw.map(str::trim).unwrap_or("").to_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "new_task" | "new" | "task" => Ok(Self::NewTask),
            "continue_task" | "continue" | "merge" => Ok(Self::ContinueTask),
            "log_only" | "log" | "none" | "skip" => Ok(Self::LogOnly),
            other => bail!(
                "INVALID_TASK_MODE: '{}' (expected 'auto', 'new_task', 'continue_task', or 'log_only')",
                other
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentTaskSyncOutcome {
    pub applied_mode: &'static str,
    pub task: Option<ProjectTask>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AutoInputKind {
    NewTask,
    ShortContinuation,
    LogOnly,
}

/// Extract the original user prompt if `content` was wrapped with `### 原用户的话`.
fn extract_raw_user_text(content: &str) -> &str {
    let trimmed = content.trim();
    if let Some(rest) = trimmed.strip_prefix("### 原用户的话") {
        let body = rest.trim_start();
        if let Some(idx) = body.find("\n\n### ") {
            return body[..idx].trim();
        }
        return body.trim();
    }
    trimmed
}

/// Strip leading `@Mention` tokens and surrounding punctuation/whitespace for lightweight intent classification.
fn normalize_prompt_for_classify(raw: &str) -> String {
    let mut s = raw.trim();
    while s.starts_with('@') {
        if let Some(ws_idx) = s.find(char::is_whitespace) {
            s = s[ws_idx..].trim_start();
        } else {
            s = "";
            break;
        }
    }
    s.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | '.'
                    | '!'
                    | '?'
                    | ';'
                    | ':'
                    | '，'
                    | '。'
                    | '！'
                    | '？'
                    | '；'
                    | '：'
                    | '、'
                    | '~'
            )
    })
    .to_lowercase()
}

fn classify_auto_user_input(raw_content: &str) -> AutoInputKind {
    let cleaned = normalize_prompt_for_classify(extract_raw_user_text(raw_content));
    if cleaned.is_empty() {
        return AutoInputKind::LogOnly;
    }
    let char_len = cleaned.chars().count();

    // 1. Pure build / package / release one-liners (without code-change / bug-fix intent) -> log_only
    let has_packaging_kw = [
        "打包",
        "发布包",
        "发包",
        "打个包",
        "重新打",
        "打release",
        "编译一下",
        "build release",
    ]
    .iter()
    .any(|kw| cleaned.contains(kw));
    let has_dev_change_kw = [
        "修复",
        "修改",
        "新增",
        "添加",
        "优化",
        "重构",
        "删除",
        "移除",
        "排查",
        "诊断",
        "设计",
        "实现",
        "报错",
        "失败",
        "bug",
        "fix",
        "feature",
        "refactor",
        "改一下",
        "调整",
    ]
    .iter()
    .any(|kw| cleaned.contains(kw));
    if char_len <= 40 && has_packaging_kw && !has_dev_change_kw {
        return AutoInputKind::LogOnly;
    }

    // 2. Very short continuation / confirmation phrases -> attach to recent active task (or log_only if none)
    const SHORT_CONTINUATIONS: &[&str] = &[
        "继续",
        "继续吧",
        "继续做",
        "接着",
        "接着做",
        "接着来",
        "好的",
        "好",
        "好吧",
        "可以",
        "可以的",
        "行",
        "行吧",
        "嗯",
        "嗯嗯",
        "ok",
        "okay",
        "yes",
        "yep",
        "sure",
        "go",
        "go on",
        "continue",
        "proceed",
        "开始",
        "开始吧",
        "动手",
        "动手吧",
        "改吧",
        "做吧",
        "升级吧",
        "你来升级吧",
        "按这个来",
        "按方案来",
        "就这么办",
        "没问题",
        "同意",
        "确认",
        "再来一次",
        "重试",
    ];
    if char_len <= 14 && SHORT_CONTINUATIONS.contains(&cleaned.as_str()) {
        return AutoInputKind::ShortContinuation;
    }

    AutoInputKind::NewTask
}

/// Find the most recently updated active (`in_progress` or `in_review`) task within `max_age_hours`.
pub fn find_recent_active_task_id(workspace_root: &Path, max_age_hours: i64) -> Option<String> {
    let mut tasks = list_workspace_tasks(workspace_root, None).ok()?;
    let cutoff = Utc::now() - Duration::hours(max_age_hours.max(1));
    tasks.retain(|t| {
        if t.status != "in_progress" && t.status != "in_review" {
            return false;
        }
        DateTime::parse_from_rfc3339(&t.updated_at)
            .map(|dt| dt.with_timezone(&Utc) >= cutoff)
            .unwrap_or(true)
    });
    tasks.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    tasks.into_iter().next().map(|t| t.id)
}

/// Find the most recently updated `in_progress` task within `max_age_hours`.
pub fn find_recent_in_progress_task_id(
    workspace_root: &Path,
    max_age_hours: i64,
) -> Option<String> {
    let mut tasks = list_workspace_tasks(workspace_root, Some("in_progress")).ok()?;
    let cutoff = Utc::now() - Duration::hours(max_age_hours.max(1));
    tasks.retain(|t| {
        DateTime::parse_from_rfc3339(&t.updated_at)
            .map(|dt| dt.with_timezone(&Utc) >= cutoff)
            .unwrap_or(true)
    });
    tasks.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    tasks.into_iter().next().map(|t| t.id)
}

fn append_user_continuation_to_task(
    workspace_root: &Path,
    task_id: &str,
    clean_source: &str,
    archived_content: &str,
    raw_user_content: &str,
    allow_reopen_done: bool,
) -> Result<ProjectTask> {
    let mut task = get_workspace_task(workspace_root, task_id)?;
    let clean_text = archived_content.trim();
    if clean_text.is_empty() || task.body.contains(clean_text) {
        return Ok(task);
    }
    let trimmed = task.body.trim_end();
    task.body = format!(
        "{}\n\n### 续聊补充（来自 {}）\n\n{}\n",
        trimmed, clean_source, clean_text
    );
    // Do not revert an already-delivered `in_review` task back to `in_progress`
    // when the follow-up is only a packaging/build/read-only prompt.
    let is_non_dev_followup = classify_auto_user_input(raw_user_content) == AutoInputKind::LogOnly;
    if (task.status == "in_review" && !is_non_dev_followup)
        || task.status == "blocked"
        || (task.status == "done" && allow_reopen_done && !is_non_dev_followup)
    {
        task.status = "in_progress".to_string();
    }
    task.updated_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let path = task_file_path(workspace_root, &task.id)?;
    std::fs::write(&path, render_task_markdown(&task))?;
    Ok(task)
}

/// Automatically create or advance a project task when a remote agent archives a direct user
/// conversation via `agent_log`, respecting 3-tier task routing (`new_task`, `continue_task`,
/// `log_only`, plus `auto` server-side fallback).
#[allow(clippy::too_many_arguments)]
pub fn upsert_remote_agent_task_with_mode(
    workspace_root: &Path,
    source_agent: &str,
    session_key: &str,
    direction: &str,
    summary: &str,
    archived_content: &str,
    raw_user_content: &str,
    mode: AgentTaskMode,
    explicit_task_id: Option<&str>,
) -> Result<AgentTaskSyncOutcome> {
    if mode == AgentTaskMode::LogOnly {
        return Ok(AgentTaskSyncOutcome {
            applied_mode: "log_only",
            task: None,
        });
    }

    let clean_session = session_key.trim();
    let clean_source = if source_agent.trim().is_empty() {
        "远端 Agent"
    } else {
        source_agent.trim()
    };
    let clean_explicit_id = explicit_task_id.map(str::trim).filter(|s| !s.is_empty());

    let existing_id = if let Some(tid) = clean_explicit_id {
        if get_workspace_task(workspace_root, tid).is_ok() {
            Some(tid.to_string())
        } else {
            None
        }
    } else if !clean_session.is_empty() {
        list_workspace_tasks(workspace_root, None)?
            .into_iter()
            .find(|t| t.session_key == clean_session)
            .map(|t| t.id)
    } else {
        None
    };

    match direction {
        "user_input" => match mode {
            AgentTaskMode::LogOnly => Ok(AgentTaskSyncOutcome {
                applied_mode: "log_only",
                task: None,
            }),
            AgentTaskMode::ContinueTask => {
                let target_id =
                    existing_id.or_else(|| find_recent_active_task_id(workspace_root, 24));
                if let Some(id) = target_id {
                    let task = append_user_continuation_to_task(
                        workspace_root,
                        &id,
                        clean_source,
                        archived_content,
                        raw_user_content,
                        clean_explicit_id.is_some(),
                    )?;
                    Ok(AgentTaskSyncOutcome {
                        applied_mode: "continue_task",
                        task: Some(task),
                    })
                } else {
                    Ok(AgentTaskSyncOutcome {
                        applied_mode: "log_only",
                        task: None,
                    })
                }
            }
            AgentTaskMode::NewTask => {
                if let Some(id) = existing_id {
                    let task = append_user_continuation_to_task(
                        workspace_root,
                        &id,
                        clean_source,
                        archived_content,
                        raw_user_content,
                        false,
                    )?;
                    return Ok(AgentTaskSyncOutcome {
                        applied_mode: "continue_task",
                        task: Some(task),
                    });
                }
                let task = create_remote_task_file(
                    workspace_root,
                    clean_source,
                    clean_session,
                    summary,
                    archived_content,
                )?;
                Ok(AgentTaskSyncOutcome {
                    applied_mode: "new_task",
                    task: Some(task),
                })
            }
            AgentTaskMode::Auto => {
                if let Some(id) = existing_id {
                    let task = append_user_continuation_to_task(
                        workspace_root,
                        &id,
                        clean_source,
                        archived_content,
                        raw_user_content,
                        false,
                    )?;
                    return Ok(AgentTaskSyncOutcome {
                        applied_mode: "continue_task",
                        task: Some(task),
                    });
                }
                match classify_auto_user_input(raw_user_content) {
                    AutoInputKind::LogOnly => Ok(AgentTaskSyncOutcome {
                        applied_mode: "log_only",
                        task: None,
                    }),
                    AutoInputKind::ShortContinuation => {
                        if let Some(id) = find_recent_active_task_id(workspace_root, 4) {
                            let task = append_user_continuation_to_task(
                                workspace_root,
                                &id,
                                clean_source,
                                archived_content,
                                raw_user_content,
                                false,
                            )?;
                            Ok(AgentTaskSyncOutcome {
                                applied_mode: "continue_task",
                                task: Some(task),
                            })
                        } else {
                            Ok(AgentTaskSyncOutcome {
                                applied_mode: "log_only",
                                task: None,
                            })
                        }
                    }
                    AutoInputKind::NewTask => {
                        let task = create_remote_task_file(
                            workspace_root,
                            clean_source,
                            clean_session,
                            summary,
                            archived_content,
                        )?;
                        Ok(AgentTaskSyncOutcome {
                            applied_mode: "new_task",
                            task: Some(task),
                        })
                    }
                }
            }
        },
        "agent_output" => {
            // Always fall back to the most recent `in_progress` task when `session_key`/`task_id`
            // is omitted or changed across turns so completed turns never leave tasks stuck in `in_progress`.
            let target_id = existing_id
                .or_else(|| find_recent_in_progress_task_id(workspace_root, 24))
                .or_else(|| {
                    if mode == AgentTaskMode::ContinueTask {
                        find_recent_active_task_id(workspace_root, 24)
                    } else {
                        None
                    }
                });
            if let Some(id) = target_id {
                let mut task = get_workspace_task(workspace_root, &id)?;
                let clean_reply = archived_content.trim();
                // Idempotency guard: never revert a human-accepted `done` task back to `in_review`,
                // and never append duplicate replies when historical logs are replayed.
                // However, if the reply is already present while the task is still `in_progress`,
                // still advance the status to `in_review` without duplicating the body text.
                let applied_mode = if mode == AgentTaskMode::ContinueTask {
                    "continue_task"
                } else {
                    "new_task"
                };
                if task.status == "done" {
                    return Ok(AgentTaskSyncOutcome {
                        applied_mode,
                        task: Some(task),
                    });
                }
                let reply_already_present =
                    !clean_reply.is_empty() && task.body.contains(clean_reply);
                if reply_already_present && task.status == "in_review" {
                    return Ok(AgentTaskSyncOutcome {
                        applied_mode,
                        task: Some(task),
                    });
                }
                task.status = "in_review".to_string();
                task.updated_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
                if !reply_already_present {
                    let trimmed = task.body.trim_end();
                    let reply_section = format!("## AI 交付回复\n\n{}\n", clean_reply);
                    if !trimmed.contains("## AI 交付回复") {
                        task.body = format!("{}\n\n{}", trimmed, reply_section);
                    } else {
                        task.body = format!("{}\n\n---\n\n{}", trimmed, clean_reply);
                    }
                }
                let path = task_file_path(workspace_root, &task.id)?;
                std::fs::write(&path, render_task_markdown(&task))?;
                Ok(AgentTaskSyncOutcome {
                    applied_mode,
                    task: Some(task),
                })
            } else {
                Ok(AgentTaskSyncOutcome {
                    applied_mode: "log_only",
                    task: None,
                })
            }
        }
        _ => Ok(AgentTaskSyncOutcome {
            applied_mode: "log_only",
            task: None,
        }),
    }
}

/// Startup backfill helper: replay historical remote agent conversations (oldest-first)
/// ONLY for sessions whose task file does not already exist on disk before backfill starts.
/// Skipping pre-existing tasks prevents restarts from re-appending historical `user_input`
/// (after `task_update` rewrote the body) and reverting `in_review` tasks back to `in_progress`.
pub fn backfill_remote_agent_conversations(
    workspace_root: &Path,
    records: &[&crate::db::AgentConversationRecord],
) -> usize {
    let existing = list_workspace_tasks(workspace_root, None).unwrap_or_default();
    let preexisting_ids: HashSet<String> = existing.iter().map(|t| t.id.clone()).collect();
    let preexisting_sessions: HashSet<String> = existing
        .iter()
        .map(|t| t.session_key.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut replayed = 0usize;
    for rec in records {
        let session = rec.session_key.trim();
        if session.is_empty() {
            continue;
        }
        let parsed_mode =
            AgentTaskMode::parse_opt(Some(&rec.task_mode)).unwrap_or(AgentTaskMode::Auto);
        if parsed_mode == AgentTaskMode::LogOnly {
            continue;
        }
        let explicit_tid = rec.task_id.trim();
        if (!explicit_tid.is_empty() && preexisting_ids.contains(explicit_tid))
            || preexisting_sessions.contains(session)
        {
            continue;
        }
        if upsert_remote_agent_task_with_mode(
            workspace_root,
            &rec.source_agent,
            session,
            &rec.direction,
            &rec.summary,
            &rec.content,
            &rec.content,
            parsed_mode,
            if explicit_tid.is_empty() {
                None
            } else {
                Some(explicit_tid)
            },
        )
        .is_ok()
        {
            replayed += 1;
        }
    }
    replayed
}

fn create_remote_task_file(
    workspace_root: &Path,
    clean_source: &str,
    clean_session: &str,
    summary: &str,
    content: &str,
) -> Result<ProjectTask> {
    let dir = tasks_dir(workspace_root);
    std::fs::create_dir_all(&dir)?;
    let id = next_task_id(&dir);
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let title = if summary.trim().is_empty() {
        "远端 Agent 需求".to_string()
    } else {
        summary.trim().to_string()
    };
    let body = format!(
        "## 需求说明（来自 {}）\n\n{}\n",
        clean_source,
        content.trim()
    );
    let inferred_type = infer_task_type(&title, &body);
    let task = ProjectTask {
        id: id.clone(),
        title,
        status: "in_progress".to_string(),
        priority: "medium".to_string(),
        task_type: inferred_type,
        branch: String::new(),
        worktree_path: String::new(),
        source: clean_source.to_string(),
        session_key: clean_session.to_string(),
        verification_status: String::new(),
        verification_command: String::new(),
        verified_at: String::new(),
        created_at: now.clone(),
        updated_at: now,
        rel_path: format!("{}/{}.md", TASKS_REL_DIR, id),
        body,
    };
    let path = dir.join(format!("{}.md", id));
    std::fs::write(&path, render_task_markdown(&task))?;
    Ok(task)
}

/// Backward-compatible wrapper using `AgentTaskMode::Auto`.
#[allow(dead_code)]
pub fn upsert_remote_agent_task(
    workspace_root: &Path,
    source_agent: &str,
    session_key: &str,
    direction: &str,
    summary: &str,
    content: &str,
) -> Result<Option<ProjectTask>> {
    let outcome = upsert_remote_agent_task_with_mode(
        workspace_root,
        source_agent,
        session_key,
        direction,
        summary,
        content,
        content,
        AgentTaskMode::Auto,
        None,
    )?;
    Ok(outcome.task)
}

/// Find the currently active (`in_progress`) task ID in a workspace for automatic file-change attribution.
pub fn find_active_in_progress_task_id(workspace_root: &Path) -> Option<String> {
    let mut in_prog = list_workspace_tasks(workspace_root, Some("in_progress")).ok()?;
    if in_prog.is_empty() {
        return None;
    }
    in_prog.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Some(in_prog[0].id.clone())
}

// ---------------------------------------------------------------------------
// Project Vision Document (`.mcp-server-box/VISION.md`)
// ---------------------------------------------------------------------------

pub const VISION_REL_PATH: &str = ".mcp-server-box/VISION.md";
const MAX_VISION_BYTES: usize = 256 * 1024;

pub fn workspace_vision_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".mcp-server-box").join("VISION.md")
}

pub fn read_workspace_vision(workspace_root: &Path) -> Option<String> {
    let p = workspace_vision_path(workspace_root);
    if let Ok(meta) = std::fs::symlink_metadata(&p) {
        if meta.file_type().is_symlink() {
            return None;
        }
    }
    let raw = std::fs::read_to_string(&p).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(raw)
    }
}

pub fn write_workspace_vision(workspace_root: &Path, content: &str) -> Result<PathBuf> {
    if content.len() > MAX_VISION_BYTES {
        bail!(
            "VISION_TOO_LARGE: 愿景说明超过大小上限（{} bytes > {} bytes）",
            content.len(),
            MAX_VISION_BYTES
        );
    }
    let meta_dir = workspace_root.join(".mcp-server-box");
    if let Ok(meta) = std::fs::symlink_metadata(&meta_dir) {
        if meta.file_type().is_symlink() {
            bail!("VISION_SYMLINK_BLOCKED: .mcp-server-box 不能为符号链接");
        }
    }
    std::fs::create_dir_all(&meta_dir)?;
    let p = meta_dir.join("VISION.md");
    if let Ok(meta) = std::fs::symlink_metadata(&p) {
        if meta.file_type().is_symlink() {
            bail!("VISION_SYMLINK_BLOCKED: .mcp-server-box/VISION.md 不能为符号链接");
        }
    }
    let normalized = content.replace("\r\n", "\n");
    std::fs::write(&p, normalized)?;
    Ok(p)
}

pub fn read_workspace_readme_snippet(
    workspace_root: &Path,
    max_bytes: usize,
) -> Option<(String, String)> {
    const CANDIDATES: &[&str] = &[
        "README.md",
        "README_zh.md",
        "README.zh-CN.md",
        "readme.md",
        "README.txt",
    ];
    for name in CANDIDATES {
        let p = workspace_root.join(name);
        if p.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&p) {
                let mut cut = raw.len().min(max_bytes);
                while cut > 0 && !raw.is_char_boundary(cut) {
                    cut -= 1;
                }
                return Some(((*name).to_string(), raw[..cut].to_string()));
            }
        }
    }
    None
}

pub fn build_vision_markdown(
    project_name: &str,
    purpose: &str,
    problem: &str,
    final_form: &str,
    todos: &str,
) -> String {
    let p = if purpose.trim().is_empty() {
        "（待补充：项目诞生的初衷与核心目的）"
    } else {
        purpose.trim()
    };
    let prob = if problem.trim().is_empty() {
        "（待补充：当前要解决的核心痛点）"
    } else {
        problem.trim()
    };
    let form = if final_form.trim().is_empty() {
        "（待补充：项目演进到理想终态时的形态与体验）"
    } else {
        final_form.trim()
    };
    let todo = if todos.trim().is_empty() {
        "- [ ] 梳理近期关键里程碑与核心待办"
    } else {
        todos.trim()
    };
    format!(
        "# {} — 愿景说明\n\n\
         ## 1. 为什么会出现（项目目的）\n\n{}\n\n\
         ## 2. 解决了什么问题\n\n{}\n\n\
         ## 3. 最终形态会是什么\n\n{}\n\n\
         ## 4. 还有哪些待做的任务\n\n{}\n",
        project_name, p, prob, form, todo
    )
}

pub fn build_fallback_vision_from_readme(workspace_root: &Path, project_name: &str) -> String {
    let readme = read_workspace_readme_snippet(workspace_root, 6000);
    let open_tasks: Vec<String> = list_workspace_tasks(workspace_root, None)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.status != "done")
        .take(12)
        .map(|t| format!("- [ ] `[{}]` {}（{}）", t.id, t.title, t.status))
        .collect();

    let (purpose, problem, final_form) = if let Some((fname, content)) = readme {
        let non_empty_lines: Vec<&str> = content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("![") && !l.starts_with("[!["))
            .take(18)
            .collect();
        let excerpt = non_empty_lines.join("\n");
        (
            format!("基于 `{}` 自动提炼的项目背景与定位：\n\n{}", fname, excerpt),
            format!(
                "围绕「{}」核心使用场景，减少重复手工操作、打通工具链与自动化协作。",
                project_name
            ),
            format!(
                "成为开箱即用、稳定可控、可持续演进的「{}」完整工作台。",
                project_name
            ),
        )
    } else {
        (
            format!(
                "项目「{}」尚未包含 README.md，建议点击「AI 追问完善」补充项目初衷。",
                project_name
            ),
            "待补充：结合实际业务痛点明确要解决的核心问题。".to_string(),
            "待补充：描述项目打磨完成后的理想最终形态。".to_string(),
        )
    };

    let todos = if open_tasks.is_empty() {
        "- [ ] 暂无未完成任务，可根据新需求随时补充".to_string()
    } else {
        open_tasks.join("\n")
    };

    build_vision_markdown(project_name, &purpose, &problem, &final_form, &todos)
}

#[cfg(test)]
mod vision_and_status_tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn agent_output_without_session_key_advances_in_progress_task() {
        let dir = tempdir().unwrap();
        let out_in = upsert_remote_agent_task_with_mode(
            dir.path(),
            "Gemini",
            "",
            "user_input",
            "新增功能A",
            "新增功能A",
            "新增功能A",
            AgentTaskMode::NewTask,
            None,
        )
        .unwrap();
        let tid = out_in.task.as_ref().unwrap().id.clone();
        assert_eq!(out_in.task.unwrap().status, "in_progress");

        // agent_output with empty session_key & NewTask mode must still advance the in_progress task to in_review
        let out_done = upsert_remote_agent_task_with_mode(
            dir.path(),
            "Gemini",
            "",
            "agent_output",
            "完成功能A",
            "已完成功能A并验证通过",
            "已完成功能A并验证通过",
            AgentTaskMode::NewTask,
            None,
        )
        .unwrap();
        let updated = out_done.task.unwrap();
        assert_eq!(updated.id, tid);
        assert_eq!(updated.status, "in_review");
    }

    #[test]
    fn checklist_completion_auto_advances_in_progress_to_in_review() {
        let dir = tempdir().unwrap();
        let t = create_workspace_task(
            dir.path(),
            "测试子任务",
            Some("medium"),
            Some("- [ ] step 1\n- [ ] step 2"),
            None,
        )
        .unwrap();
        let t2 = update_workspace_task(
            dir.path(),
            &t.id,
            TaskUpdatePatch {
                status: Some("in_progress".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(t2.status, "in_progress");

        // Updating body with all items checked and no explicit status should advance to in_review
        let t3 = update_workspace_task(
            dir.path(),
            &t.id,
            TaskUpdatePatch {
                body: Some("- [x] step 1\n- [x] step 2".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(t3.status, "in_review");
    }

    #[test]
    fn workspace_vision_roundtrip_and_readme_fallback() {
        let dir = tempdir().unwrap();
        assert!(read_workspace_vision(dir.path()).is_none());
        std::fs::write(
            dir.path().join("README.md"),
            "# DemoProj\nA fast local tool.",
        )
        .unwrap();
        let generated = build_fallback_vision_from_readme(dir.path(), "DemoProj");
        assert!(generated.contains("为什么会出现"));
        assert!(generated.contains("DemoProj"));
        write_workspace_vision(dir.path(), &generated).unwrap();
        assert_eq!(read_workspace_vision(dir.path()).unwrap(), generated);

        let oversized = "x".repeat(MAX_VISION_BYTES + 1);
        assert!(write_workspace_vision(dir.path(), &oversized).is_err());
    }

    #[test]
    fn task_verification_trail_marks_unproven_and_persists_passed_evidence() {
        let dir = tempdir().unwrap();
        let t =
            create_workspace_task(dir.path(), "验证阶梯测试", Some("high"), None, None).unwrap();
        assert!(t.verification_status.is_empty());

        // Moving directly to in_review without evidence explicitly marks unproven
        let unproven = update_workspace_task(
            dir.path(),
            &t.id,
            TaskUpdatePatch {
                status: Some("in_review".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(unproven.verification_status, "unproven");

        // Recording passed evidence persists across reload
        let passed = update_workspace_task(
            dir.path(),
            &t.id,
            TaskUpdatePatch {
                status: Some("done".to_string()),
                verification_status: Some("passed".to_string()),
                verification_command: Some("cargo test".to_string()),
                verification_summary: Some("142/142 passed".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(passed.verification_status, "passed");
        assert_eq!(passed.verification_command, "cargo test");
        assert!(!passed.verified_at.is_empty());
        assert!(passed
            .body
            .contains("[verify:passed] `cargo test` — 142/142 passed"));

        let reloaded = get_workspace_task(dir.path(), &t.id).unwrap();
        assert_eq!(reloaded.verification_status, "passed");
        assert_eq!(reloaded.verification_command, "cargo test");
        assert_eq!(reloaded.verified_at, passed.verified_at);
    }

    #[test]
    fn startup_backfill_skips_existing_tasks_with_rewritten_body() {
        let dir = tempdir().unwrap();
        let ws = dir.path();

        // 1. Original user_input creates T-001
        let out_in = upsert_remote_agent_task_with_mode(
            ws,
            "Gemini",
            "sess-v031",
            "user_input",
            "实现功能 X",
            "原始用户提示词：请帮我实现功能 X",
            "原始用户提示词：请帮我实现功能 X",
            AgentTaskMode::NewTask,
            None,
        )
        .unwrap();
        let tid = out_in.task.unwrap().id;

        // 2. AI rewrites task body into structured subtasks via task_update (original prompt no longer verbatim)
        update_workspace_task(
            ws,
            &tid,
            TaskUpdatePatch {
                body: Some("## 需求概述\n结构化需求\n\n## 拆解子任务\n- [x] 子任务1".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        // 3. agent_output finishes T-001 -> in_review
        let delivered = upsert_remote_agent_task_with_mode(
            ws,
            "Gemini",
            "sess-v031",
            "agent_output",
            "完成功能 X",
            "已完成功能 X 并通过全部单测。",
            "已完成功能 X 并通过全部单测。",
            AgentTaskMode::NewTask,
            Some(&tid),
        )
        .unwrap()
        .task
        .unwrap();
        assert_eq!(delivered.status, "in_review");
        let delivered_body = delivered.body.clone();
        let delivered_updated_at = delivered.updated_at.clone();

        // 4. Simulate server restart backfill containing both the pre-existing session and a missing session
        let records = [
            crate::db::AgentConversationRecord {
                id: 1,
                timestamp: "2026-12-21T08:00:00Z".to_string(),
                workspace: "mcp_server_box".to_string(),
                source_agent: "Gemini".to_string(),
                token_name: "oauth:Gemini".to_string(),
                session_key: "sess-v031".to_string(),
                direction: "user_input".to_string(),
                summary: "实现功能 X".to_string(),
                content: "原始用户提示词：请帮我实现功能 X".to_string(),
                task_mode: "new_task".to_string(),
                task_id: tid.clone(),
            },
            crate::db::AgentConversationRecord {
                id: 2,
                timestamp: "2026-12-21T08:10:00Z".to_string(),
                workspace: "mcp_server_box".to_string(),
                source_agent: "Gemini".to_string(),
                token_name: "oauth:Gemini".to_string(),
                session_key: "sess-v031".to_string(),
                direction: "agent_output".to_string(),
                summary: "完成功能 X".to_string(),
                content: "已完成功能 X 并通过全部单测。".to_string(),
                task_mode: "new_task".to_string(),
                task_id: tid.clone(),
            },
            crate::db::AgentConversationRecord {
                id: 3,
                timestamp: "2026-12-21T09:00:00Z".to_string(),
                workspace: "mcp_server_box".to_string(),
                source_agent: "Gemini".to_string(),
                token_name: "oauth:Gemini".to_string(),
                session_key: "sess-missing".to_string(),
                direction: "user_input".to_string(),
                summary: "历史缺失任务".to_string(),
                content: "补齐一个历史上缺失的真实开发任务".to_string(),
                task_mode: "new_task".to_string(),
                task_id: String::new(),
            },
            crate::db::AgentConversationRecord {
                id: 4,
                timestamp: "2026-12-21T09:10:00Z".to_string(),
                workspace: "mcp_server_box".to_string(),
                source_agent: "Gemini".to_string(),
                token_name: "oauth:Gemini".to_string(),
                session_key: "sess-missing".to_string(),
                direction: "agent_output".to_string(),
                summary: "完成缺失任务".to_string(),
                content: "缺失任务已完成交付。".to_string(),
                task_mode: "new_task".to_string(),
                task_id: String::new(),
            },
        ];
        let refs: Vec<&crate::db::AgentConversationRecord> = records.iter().collect();
        let replayed = backfill_remote_agent_conversations(ws, &refs);
        assert_eq!(replayed, 2);

        // Pre-existing task must stay in_review with untouched body & updated_at (no zombie revert!)
        let after = get_workspace_task(ws, &tid).unwrap();
        assert_eq!(after.status, "in_review");
        assert_eq!(after.body, delivered_body);
        assert_eq!(after.updated_at, delivered_updated_at);
        assert!(!after.body.contains("### 续聊补充"));

        // Missing session was still backfilled and advanced to in_review
        let all = list_workspace_tasks(ws, None).unwrap();
        assert_eq!(all.len(), 2);
        let backfilled = all
            .into_iter()
            .find(|t| t.session_key == "sess-missing")
            .unwrap();
        assert_eq!(backfilled.status, "in_review");
    }

    #[test]
    fn duplicate_agent_output_still_advances_in_progress_to_in_review() {
        let dir = tempdir().unwrap();
        let ws = dir.path();

        let out_in = upsert_remote_agent_task_with_mode(
            ws,
            "Gemini",
            "sess-dup-reply",
            "user_input",
            "修复边界问题",
            "请修复边界问题",
            "请修复边界问题",
            AgentTaskMode::NewTask,
            None,
        )
        .unwrap();
        let tid = out_in.task.unwrap().id;

        // First agent_output advances to in_review
        upsert_remote_agent_task_with_mode(
            ws,
            "Gemini",
            "sess-dup-reply",
            "agent_output",
            "已修复",
            "修复完成，单测全部通过。",
            "修复完成，单测全部通过。",
            AgentTaskMode::NewTask,
            Some(&tid),
        )
        .unwrap();

        // Suppose task somehow got set back to in_progress while reply is still in body
        update_workspace_task(
            ws,
            &tid,
            TaskUpdatePatch {
                status: Some("in_progress".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        // Replaying the same agent_output must advance status back to in_review without duplicating reply text
        let out_again = upsert_remote_agent_task_with_mode(
            ws,
            "Gemini",
            "sess-dup-reply",
            "agent_output",
            "已修复",
            "修复完成，单测全部通过。",
            "修复完成，单测全部通过。",
            AgentTaskMode::NewTask,
            Some(&tid),
        )
        .unwrap()
        .task
        .unwrap();
        assert_eq!(out_again.status, "in_review");
        assert_eq!(
            out_again.body.matches("修复完成，单测全部通过。").count(),
            1
        );
    }
}
