use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Embedded official `SKILL.md` for `mcp-server-box` (inspired by `gemini-api-cli`'s self-contained `install-skill`).
pub const MCP_SERVER_BOX_SKILL_MD: &str = r#"---
name: mcp-server-box
description: Remote development, project task management, Git worktree isolation, fast file search, binary transfer, and safe host control via mcp-server-box MCP tools.
---

# mcp-server-box Agent Workflow Guide

You have access to a guarded `mcp-server-box` MCP server controlling authorized local workspaces.

## 1. Workspace Discovery & Low-Roundtrip Reading
- Call `workspace_list` first when unsure of the exact workspace name/alias.
- Prefer batch and indexed tools to minimize remote round-trips and tokens:
  - `fs_find_files(query, workspace, compact=true)` for millisecond filename lookup (Everything / Spotlight / walk).
  - `fs_read_batch` / `fs_batch_search` / `fs_quick_outline` instead of many single-file calls.
  - Pass `compact=true` on `task_list`, `fs_find_files`, and `session_list` when you only need concise summaries.

## 2. Safe Editing & Automatic Rollback
- Prefer `fs_patch` or `fs_apply_edits` (with `dry_run=true` preview or `verify_command` + `auto_rollback_on_verify_fail=true`) over full-file `fs_write`.
- Every write/patch/delete creates an automatic SQLite snapshot; use `fs_rollback_batch` if a multi-file change needs reverting.

## 3. Project Tasks, Vision & Worktree Concurrency
- Check `.mcp-server-box/VISION.md` when starting in a project to understand its goals.
- Manage tasks via `task_list` -> `task_get` -> `task_update` (`in_progress` -> `in_review`).
- Before editing a Git workspace, call `worktree_list(workspace)` and follow `recommended_mode`.

## 4. Long-Running & Async Collaboration
- Use `ask_user` (non-blocking) when you need a human decision that may take hours, then check `ask_user_status`.
- Use `preview_expose_port` to share a temporary HTTPS preview link for local dev servers (`127.0.0.1:<port>`).
"#;

#[derive(Debug, Clone, Serialize)]
pub struct SkillInstallEntry {
    pub agent: String,
    pub path: String,
    pub action: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillInstallReport {
    pub dry_run: bool,
    pub global: bool,
    pub entries: Vec<SkillInstallEntry>,
}

fn supported_agents() -> &'static [&'static str] {
    &["claude-code", "cursor", "codex", "antigravity"]
}

fn normalize_agent_list(raw: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let a = part.trim().to_ascii_lowercase();
        if a.is_empty() {
            continue;
        }
        if a == "all" {
            return Ok(supported_agents().iter().map(|s| s.to_string()).collect());
        }
        let canonical = match a.as_str() {
            "claude" | "claude-code" | "claudecode" => "claude-code",
            "cursor" => "cursor",
            "codex" => "codex",
            "antigravity" | "agents" => "antigravity",
            other => bail!(
                "不支持的 agent '{}'（可选：claude-code, cursor, codex, antigravity, all）",
                other
            ),
        };
        if !out.iter().any(|x| x == canonical) {
            out.push(canonical.to_string());
        }
    }
    if out.is_empty() {
        out.push("claude-code".to_string());
    }
    Ok(out)
}

fn agent_skill_rel_dir(agent: &str) -> &'static str {
    match agent {
        "claude-code" => ".claude/skills/mcp-server-box",
        "cursor" => ".cursor/skills/mcp-server-box",
        "codex" => ".codex/skills/mcp-server-box",
        "antigravity" => ".agents/skills/mcp-server-box",
        _ => ".agents/skills/mcp-server-box",
    }
}

pub fn install_embedded_skill(
    agents_csv: &str,
    global: bool,
    dry_run: bool,
    base_dir_override: Option<&Path>,
) -> Result<SkillInstallReport> {
    let agents = normalize_agent_list(agents_csv)?;
    let root: PathBuf = if let Some(b) = base_dir_override {
        b.to_path_buf()
    } else if global {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .ok_or_else(|| anyhow::anyhow!("无法定位用户主目录（HOME / USERPROFILE 未设置）"))?;
        PathBuf::from(home)
    } else {
        std::env::current_dir().context("无法获取当前工作目录")?
    };

    let bytes = MCP_SERVER_BOX_SKILL_MD.len();
    let mut entries = Vec::new();
    for agent in agents {
        let target_dir = root.join(agent_skill_rel_dir(&agent));
        let target_file = target_dir.join("SKILL.md");
        let existed = target_file.exists();
        let action = if dry_run {
            if existed {
                "would_update"
            } else {
                "would_create"
            }
        } else {
            std::fs::create_dir_all(&target_dir)
                .with_context(|| format!("创建目录失败: {}", target_dir.display()))?;
            std::fs::write(&target_file, MCP_SERVER_BOX_SKILL_MD)
                .with_context(|| format!("写入 SKILL.md 失败: {}", target_file.display()))?;
            if existed {
                "updated"
            } else {
                "created"
            }
        };
        entries.push(SkillInstallEntry {
            agent,
            path: target_file.to_string_lossy().to_string(),
            action: action.to_string(),
            bytes,
        });
    }

    Ok(SkillInstallReport {
        dry_run,
        global,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_install_skill_dry_run_and_write_idempotent() {
        let dir = tempfile::tempdir().unwrap();

        // Dry run creates nothing on disk
        let dry = install_embedded_skill("claude-code,cursor", false, true, Some(dir.path())).unwrap();
        assert!(dry.dry_run);
        assert_eq!(dry.entries.len(), 2);
        assert_eq!(dry.entries[0].action, "would_create");
        assert!(!dir.path().join(".claude/skills/mcp-server-box/SKILL.md").exists());

        // Real write creates files
        let written = install_embedded_skill("all", false, false, Some(dir.path())).unwrap();
        assert_eq!(written.entries.len(), 4);
        assert!(dir.path().join(".claude/skills/mcp-server-box/SKILL.md").is_file());
        assert!(dir.path().join(".cursor/skills/mcp-server-box/SKILL.md").is_file());
        assert!(dir.path().join(".codex/skills/mcp-server-box/SKILL.md").is_file());
        assert!(dir.path().join(".agents/skills/mcp-server-box/SKILL.md").is_file());

        // Second run reports updated
        let again = install_embedded_skill("claude-code", false, false, Some(dir.path())).unwrap();
        assert_eq!(again.entries[0].action, "updated");
    }
}
