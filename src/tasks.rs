use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const TASKS_REL_DIR: &str = ".mcp-server-box/tasks";

pub const VALID_STATUSES: [&str; 5] = ["todo", "in_progress", "in_review", "blocked", "done"];
pub const VALID_PRIORITIES: [&str; 4] = ["low", "medium", "high", "urgent"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectTaskSummary {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub branch: String,
    #[serde(default)]
    pub worktree_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub session_key: String,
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
    pub branch: String,
    #[serde(default)]
    pub worktree_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub session_key: String,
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
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub body: Option<String>,
    pub progress_note: Option<String>,
    pub actor: Option<String>,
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
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))) {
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
    let clean = v.replace('\r', " ").replace('\n', " ");
    let escaped = clean.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped)
}

fn parse_task_markdown(fallback_id: &str, rel_path: String, raw: &str) -> ProjectTask {
    let normalized = raw.replace("\r\n", "\n");
    let mut id = fallback_id.to_string();
    let mut title = fallback_id.to_string();
    let mut status = "todo".to_string();
    let mut priority = "medium".to_string();
    let mut branch = String::new();
    let mut worktree_path = String::new();
    let mut source = String::new();
    let mut session_key = String::new();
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
                        "branch" => branch = val,
                        "worktree_path" => worktree_path = val,
                        "source" => source = val,
                        "session_key" => session_key = val,
                        "created_at" => created_at = val,
                        "updated_at" => updated_at = val,
                        _ => {}
                    }
                }
            }
        }
    }

    ProjectTask {
        id,
        title,
        status,
        priority,
        branch,
        worktree_path,
        source,
        session_key,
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
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("md")) != Some(true)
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
            branch: task.branch,
            worktree_path: task.worktree_path,
            source: task.source,
            session_key: task.session_key,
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
        bail!("TASK_NOT_FOUND: task '{}' not found in {}", safe_id, TASKS_REL_DIR);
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
            if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("md"))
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
        Some(b) => auto_split_subtasks_in_body(b),
        None => "## 需求说明\n\n（待补充）\n".to_string(),
    };

    let task = ProjectTask {
        id: id.clone(),
        title: clean_title.to_string(),
        status: "todo".to_string(),
        priority: norm_priority,
        branch: branch.unwrap_or("").trim().to_string(),
        worktree_path: String::new(),
        source: String::new(),
        session_key: String::new(),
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
    if let Some(status) = patch.status {
        task.status = normalize_status(&status)?;
    }
    if let Some(priority) = patch.priority {
        task.priority = normalize_priority(&priority)?;
    }
    if let Some(branch) = patch.branch {
        task.branch = branch.trim().to_string();
    }
    if let Some(wt) = patch.worktree_path {
        task.worktree_path = wt.trim().to_string();
    }
    if let Some(body) = patch.body {
        task.body = body.replace("\r\n", "\n");
    }

    let now_iso = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let now_short = Utc::now().format("%Y-%m-%d %H:%M").to_string();
    task.updated_at = now_iso;

    if let Some(note) = patch.progress_note {
        let clean_note = note.trim();
        if !clean_note.is_empty() {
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
        bail!("TASK_NOT_FOUND: task '{}' not found in {}", safe_id, TASKS_REL_DIR);
    }
    std::fs::remove_file(&path)?;
    Ok(())
}

/// Automatically create or advance a project task when a remote agent archives a direct user
/// conversation via `agent_log`, so ad-hoc remote requests also appear in the Tasks board and
/// go through human review (`in_progress` -> `in_review` -> `done`).
pub fn upsert_remote_agent_task(
    workspace_root: &Path,
    source_agent: &str,
    session_key: &str,
    direction: &str,
    summary: &str,
    content: &str,
) -> Result<Option<ProjectTask>> {
    let clean_session = session_key.trim();
    let clean_source = if source_agent.trim().is_empty() {
        "远端 Agent"
    } else {
        source_agent.trim()
    };

    let existing_id = if !clean_session.is_empty() {
        list_workspace_tasks(workspace_root, None)?
            .into_iter()
            .find(|t| t.session_key == clean_session)
            .map(|t| t.id)
    } else {
        None
    };

    match direction {
        "user_input" => {
            if let Some(id) = existing_id {
                return Ok(Some(get_workspace_task(workspace_root, &id)?));
            }
            let dir = tasks_dir(workspace_root);
            std::fs::create_dir_all(&dir)?;
            let id = next_task_id(&dir);
            let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
            let title = if summary.trim().is_empty() {
                "远端 Agent 需求".to_string()
            } else {
                summary.trim().to_string()
            };
            let raw_body = format!("## 需求说明（来自 {}）\n\n{}\n", clean_source, content.trim());
            let body = auto_split_subtasks_in_body(&raw_body);
            let task = ProjectTask {
                id: id.clone(),
                title,
                status: "in_progress".to_string(),
                priority: "medium".to_string(),
                branch: String::new(),
                worktree_path: String::new(),
                source: clean_source.to_string(),
                session_key: clean_session.to_string(),
                created_at: now.clone(),
                updated_at: now,
                rel_path: format!("{}/{}.md", TASKS_REL_DIR, id),
                body,
            };
            let path = dir.join(format!("{}.md", id));
            std::fs::write(&path, render_task_markdown(&task))?;
            Ok(Some(task))
        }
        "agent_output" => {
            if let Some(id) = existing_id {
                let mut task = get_workspace_task(workspace_root, &id)?;
                let clean_reply = content.trim();
                // Idempotency guard: never revert a human-accepted `done` task back to `in_review`,
                // and never append duplicate replies when historical logs are replayed on startup.
                if task.status == "done" || (!clean_reply.is_empty() && task.body.contains(clean_reply)) {
                    return Ok(Some(task));
                }
                task.status = "in_review".to_string();
                task.updated_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
                let trimmed = task.body.trim_end();
                let reply_section = format!("## AI 交付回复\n\n{}\n", clean_reply);
                if !trimmed.contains("## AI 交付回复") {
                    task.body = format!("{}\n\n{}", trimmed, reply_section);
                } else {
                    task.body = format!("{}\n\n---\n\n{}", trimmed, clean_reply);
                }
                let path = task_file_path(workspace_root, &task.id)?;
                std::fs::write(&path, render_task_markdown(&task))?;
                Ok(Some(task))
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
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
