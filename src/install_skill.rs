use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Embedded single-entry `SKILL.md` router for `mcp-server-box`.
/// Heavy workflow playbooks live in `references/*.md` and are loaded on demand to prevent context bloat.
pub const MCP_SERVER_BOX_SKILL_MD: &str = r#"---
name: mcp-server-box
description: Remote development, project task management, Git worktree isolation, fast file search, binary transfer, and safe host control via mcp-server-box MCP tools.
---

# mcp-server-box Agent Workflow Guide

You have access to a guarded `mcp-server-box` MCP server controlling authorized local workspaces.

## 0. Context-Budget Discipline (Load On Demand)
- Call `skill_list(compact=true)` when browsing skills so large skill libraries never overflow context.
- Read bundled playbooks only when the task needs them:
  - `references/code-ops.md` — low-roundtrip discovery, atomic `fs_patch`/`fs_apply_edits`, and automatic rollback.
  - `references/worktree-and-verify.md` — Git worktree concurrency, `worktree_finish`, and Prove-It-Works verification evidence.
  - `references/bot-patrol.md` — Bot Factory incremental `watermark`, `active_window_hours`, and staged `pending_publish` handoff.

## 1. Core Invariants
1. **Discover before guessing**: call `workspace_list` when unsure of workspace names/aliases; check `.mcp-server-box/VISION.md` when starting in a project.
2. **Batch over chatter**: prefer `fs_find_files(compact=true)`, `fs_read_batch`, `fs_batch_search`, and `fs_quick_outline` instead of many single-file calls.
3. **Prove It Works**: whenever moving a task to `in_review` or `done` via `task_update` (or finalizing via `worktree_finish`), pass `verification_status` (`passed`/`failed`/`unproven`) and `verification_command`. Never claim tests passed without running them.
4. **Non-blocking human decisions**: use `ask_user` when a human decision may take hours, then poll `ask_user_status`; use `preview_expose_port` to share temporary HTTPS previews for local dev servers.
"#;

pub const REF_CODE_OPS_MD: &str = r#"# Code Discovery, Atomic Edits & Rollback Playbook

## 1. Low-Roundtrip Discovery
- Filename lookup: `fs_find_files(query, workspace, compact=true)` uses Everything / Spotlight / parallel walk.
- Symbol overview: `fs_quick_outline(paths, workspace)` inspects up to 40 files in one call.
- Multi-pattern search: `fs_batch_search(queries, workspace)` runs up to 20 queries concurrently; for huge result sets use streaming `search_start` / `search_next` / `search_stop`.
- Batch reading: `fs_read_batch(paths, workspace)` reads up to 10 files per round-trip.

## 2. Safe Editing & Automatic Rollback
- Prefer `fs_patch` (single file, atomic `edits` array) or `fs_apply_edits` (multi-file atomic batch with `dry_run=true` preview and `verify_command` + `auto_rollback_on_verify_fail=true`) over full-file `fs_write`.
- Every write, patch, or delete automatically snapshots the previous content to SQLite.
- Revert a single file with `fs_undo_edit` or an entire multi-file batch with `fs_rollback_batch(batch_id)`.
"#;

pub const REF_WORKTREE_VERIFY_MD: &str = r#"# Worktree Concurrency & Prove-It-Works Verification Playbook

## 1. Concurrency Check
- Before editing a Git workspace, call `worktree_list(workspace)` and follow `recommended_mode`:
  - `main_workspace`: safe to edit directly.
  - `create_worktree`: call `worktree_create(workspace, task_id)` and pass `workspace='<ws>@<task_id>'` to all `fs_*` and `shell_exec` calls.

## 2. Verification Ladder (Prove It Works)
Before setting a task to `in_review` or `done`:
1. Run the project's build/test command via `shell_exec` (or `fs_apply_edits(verify_command=...)`).
2. Record the evidence in `task_update`:
   - `verification_status`: `"passed"` (only after a real zero-exit run), `"failed"`, or `"unproven"` (if runtime verification is genuinely unavailable).
   - `verification_command`: exact command executed (e.g. `"cargo test"`).
   - `verification_summary`: concise observed result (e.g. `"145/145 tests passed"`).
3. If you move a task to `in_review` or `done` without verification evidence, the server explicitly marks `verification_status="unproven"`.

## 3. Safe Finalization
- Call `worktree_finish(workspace, task_id, commit_message, verification_status, verification_command)` to commit (auto-excluding `.env`), merge cleanly into main (`--no-ff`, auto-aborting on conflict), clean up the temporary worktree/branch, and persist verification evidence onto the task.
"#;

pub const REF_BOT_PATROL_MD: &str = r#"# Bot Factory Incremental Patrol & Staged Publish Playbook

## 1. Heartbeat Pull & Anti-Starvation
- Call `bot_heartbeat(workspace, limit)` on scheduled runs.
- `due_bots` are ordered FIFO by oldest `last_run_at` first (never-run bots first) so no bot is starved.
- `staged_publish_bots` lists bots that already have compact `pending_publish` payloads ready for lightweight delivery without re-reading raw diffs or logs.

## 2. Incremental Watermark & Active Window
- Always read each bot's `watermark` (opaque cursor, timestamp, or commit SHA) and `active_window_hours` before scanning.
- Inspect only items newer than `watermark` (bounded by `active_window_hours` when > 0).
- Pass the new `watermark` to `bot_record_run` so the next cycle never re-scans already-processed history.

## 3. Read-Only Analysis / Publish Decoupling
- Heavy read-only analysis can stage a compact summary/table in `bot_record_run(..., pending_publish="...")`.
- The main coordinator flushes `staged_publish_bots` and clears the buffer with `bot_record_run(..., pending_publish="")`.
"#;

pub struct EmbeddedSkillFile {
    pub rel_path: &'static str,
    pub content: &'static str,
}

pub fn embedded_skill_files() -> Vec<EmbeddedSkillFile> {
    vec![
        EmbeddedSkillFile {
            rel_path: "SKILL.md",
            content: MCP_SERVER_BOX_SKILL_MD,
        },
        EmbeddedSkillFile {
            rel_path: "references/code-ops.md",
            content: REF_CODE_OPS_MD,
        },
        EmbeddedSkillFile {
            rel_path: "references/worktree-and-verify.md",
            content: REF_WORKTREE_VERIFY_MD,
        },
        EmbeddedSkillFile {
            rel_path: "references/bot-patrol.md",
            content: REF_BOT_PATROL_MD,
        },
    ]
}

const BASELINE_FILE_NAME: &str = ".baseline.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkillBaseline {
    version: String,
    files: BTreeMap<String, String>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillInstallEntry {
    pub agent: String,
    pub path: String,
    pub action: String,
    pub bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillInstallReport {
    pub dry_run: bool,
    pub global: bool,
    pub version: String,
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

    let files = embedded_skill_files();
    let version = env!("CARGO_PKG_VERSION").to_string();
    let mut entries = Vec::new();

    for agent in agents {
        let target_dir = root.join(agent_skill_rel_dir(&agent));
        let baseline_path = target_dir.join(BASELINE_FILE_NAME);
        let prev_baseline: SkillBaseline = std::fs::read_to_string(&baseline_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut next_baseline = SkillBaseline {
            version: version.clone(),
            files: prev_baseline.files.clone(),
        };

        for f in &files {
            let target_file = target_dir.join(f.rel_path);
            let new_hash = sha256_hex(f.content.as_bytes());
            let existing_bytes = std::fs::read(&target_file).ok();
            let existing_hash = existing_bytes.as_deref().map(sha256_hex);
            let baseline_hash = prev_baseline.files.get(f.rel_path).map(String::as_str);

            let (action, note) = match existing_hash.as_deref() {
                None => {
                    if dry_run {
                        ("would_create", None)
                    } else {
                        if let Some(parent) = target_file.parent() {
                            std::fs::create_dir_all(parent)
                                .with_context(|| format!("创建目录失败: {}", parent.display()))?;
                        }
                        std::fs::write(&target_file, f.content)
                            .with_context(|| format!("写入 {} 失败", target_file.display()))?;
                        next_baseline.files.insert(f.rel_path.to_string(), new_hash);
                        ("created", None)
                    }
                }
                Some(cur) if cur == new_hash => {
                    if !dry_run {
                        next_baseline.files.insert(f.rel_path.to_string(), new_hash);
                    }
                    ("unchanged", None)
                }
                Some(cur) if baseline_hash == Some(cur) => {
                    // Untouched baseline file -> safe clean upgrade
                    if dry_run {
                        ("would_update", None)
                    } else {
                        std::fs::write(&target_file, f.content)
                            .with_context(|| format!("更新 {} 失败", target_file.display()))?;
                        next_baseline.files.insert(f.rel_path.to_string(), new_hash);
                        ("updated", None)
                    }
                }
                Some(_) => {
                    // User modified this file (or pre-baseline legacy file differs) -> preserve local edit & emit `.upstream` sidecar
                    let sidecar_path = PathBuf::from(format!("{}.upstream", target_file.display()));
                    let msg = if baseline_hash.is_none() {
                        format!(
                            "检测到无基线的已有文件，为防覆盖本地定制已保留原文件，并将新版本写入 {}",
                            sidecar_path.display()
                        )
                    } else {
                        format!(
                            "检测到本地定制改动，已保留原文件并将新版本写入 {}",
                            sidecar_path.display()
                        )
                    };
                    if dry_run {
                        ("would_preserve_local_custom", Some(msg))
                    } else {
                        std::fs::write(&sidecar_path, f.content)
                            .with_context(|| format!("写入 {} 失败", sidecar_path.display()))?;
                        ("preserved_local_custom", Some(msg))
                    }
                }
            };

            entries.push(SkillInstallEntry {
                agent: agent.clone(),
                path: target_file.to_string_lossy().to_string(),
                action: action.to_string(),
                bytes: f.content.len(),
                note,
            });
        }

        if !dry_run {
            std::fs::create_dir_all(&target_dir)
                .with_context(|| format!("创建目录失败: {}", target_dir.display()))?;
            let baseline_json = serde_json::to_string_pretty(&next_baseline)?;
            std::fs::write(&baseline_path, baseline_json)
                .with_context(|| format!("写入 {} 失败", baseline_path.display()))?;
        }
    }

    Ok(SkillInstallReport {
        dry_run,
        global,
        version,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_install_skill_multifile_idempotent_and_preserves_local_custom() {
        let dir = tempfile::tempdir().unwrap();

        // 1. Dry run creates nothing on disk
        let dry =
            install_embedded_skill("claude-code,cursor", false, true, Some(dir.path())).unwrap();
        assert!(dry.dry_run);
        assert_eq!(dry.entries.len(), 2 * embedded_skill_files().len());
        assert_eq!(dry.entries[0].action, "would_create");
        assert!(!dir
            .path()
            .join(".claude/skills/mcp-server-box/SKILL.md")
            .exists());

        // 2. Real write creates SKILL.md + references/*.md + .baseline.json across all 4 agents
        let written = install_embedded_skill("all", false, false, Some(dir.path())).unwrap();
        assert_eq!(written.entries.len(), 4 * embedded_skill_files().len());
        assert!(dir
            .path()
            .join(".claude/skills/mcp-server-box/SKILL.md")
            .is_file());
        assert!(dir
            .path()
            .join(".claude/skills/mcp-server-box/references/code-ops.md")
            .is_file());
        assert!(dir
            .path()
            .join(".claude/skills/mcp-server-box/references/worktree-and-verify.md")
            .is_file());
        assert!(dir
            .path()
            .join(".claude/skills/mcp-server-box/references/bot-patrol.md")
            .is_file());
        assert!(dir
            .path()
            .join(".claude/skills/mcp-server-box/.baseline.json")
            .is_file());

        // 3. Immediate re-run reports unchanged
        let again = install_embedded_skill("claude-code", false, false, Some(dir.path())).unwrap();
        assert!(again.entries.iter().all(|e| e.action == "unchanged"));

        // 4. Local customization is preserved and new upstream is written to .upstream sidecar
        let skill_md = dir.path().join(".claude/skills/mcp-server-box/SKILL.md");
        std::fs::write(&skill_md, "# my custom local skill\n").unwrap();
        let preserved =
            install_embedded_skill("claude-code", false, false, Some(dir.path())).unwrap();
        let first = &preserved.entries[0];
        assert_eq!(first.action, "preserved_local_custom");
        assert!(first.note.is_some());
        assert_eq!(
            std::fs::read_to_string(&skill_md).unwrap(),
            "# my custom local skill\n"
        );
        let sidecar = dir
            .path()
            .join(".claude/skills/mcp-server-box/SKILL.md.upstream");
        assert!(sidecar.is_file());
        assert_eq!(
            std::fs::read_to_string(&sidecar).unwrap(),
            MCP_SERVER_BOX_SKILL_MD
        );

        // 5. Legacy pre-baseline custom file (no .baseline.json) is also preserved instead of overwritten
        let legacy_dir = tempfile::tempdir().unwrap();
        let legacy_skill_dir = legacy_dir.path().join(".claude/skills/mcp-server-box");
        std::fs::create_dir_all(&legacy_skill_dir).unwrap();
        let legacy_md = legacy_skill_dir.join("SKILL.md");
        std::fs::write(&legacy_md, "# legacy custom skill\n").unwrap();
        let legacy_res =
            install_embedded_skill("claude-code", false, false, Some(legacy_dir.path())).unwrap();
        assert_eq!(legacy_res.entries[0].action, "preserved_local_custom");
        assert_eq!(
            std::fs::read_to_string(&legacy_md).unwrap(),
            "# legacy custom skill\n"
        );
        assert!(legacy_skill_dir.join("SKILL.md.upstream").is_file());
    }
}
