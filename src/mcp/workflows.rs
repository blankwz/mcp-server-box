use rmcp::model::{Prompt, PromptMessage, PromptMessageRole};

/// Compact, cache-friendly MCP ServerInfo instructions (~180 tokens).
/// Keeps every turn's base context lean; detailed multi-step workflows are served on demand
/// via built-in MCP Prompts (`prompts/list` -> `prompts/get`) and authorized workspaces/skills
/// are discovered via `workspace_list` / `skill_list` / `resources/list` under per-token isolation.
pub const SLIM_SERVER_INSTRUCTIONS: &str = "\
mcp-server-box remote development & ops MCP server with token-bound security policies.\n\
- Discovery: Call `workspace_list` (or read `mcpbox://workspaces`) to list authorized workspaces/aliases, `skill_list` for local skills, and `policy_self_inspect` for active permissions & command whitelists.\n\
- Optional Workflows: For structured Tasks/Worktree/Vision workflows, load built-in MCP prompts (`mcpbox_workflow_tasks`, `mcpbox_workflow_worktree`, `mcpbox_workflow_vision`) on demand instead of guessing conventions.\n\
- Strict No-Autonomous-Delegation: NEVER autonomously call `worker_dispatch` or `model_ask` unless the user explicitly asks and approves the target model/engine.\n\
- Disconnect Recovery: If this MCP server disconnects mid-conversation and cannot auto-reconnect, output a fenced code block with `@<MCP server name> <user's exact original message>` for one-click retry.";

pub struct BuiltinWorkflowPrompt {
    pub name: &'static str,
    pub description: &'static str,
    pub body: &'static str,
}

pub const BUILTIN_WORKFLOW_PROMPTS: &[BuiltinWorkflowPrompt] = &[
    BuiltinWorkflowPrompt {
        name: "mcpbox_workflow_tasks",
        description: "Project Tasks & Conversation Archive workflow (.mcp-server-box/tasks/T-*.md and agent_log).",
        body: "Project Tasks Workflow:\n\
1. Projects store Markdown tasks in `.mcp-server-box/tasks/T-*.md`. Call `task_list` -> `task_get` to inspect tasks, set status to `in_progress` via `task_update` when starting, and set `in_review` (or `blocked`) with a concise `progress_note` when done.\n\
2. Acceptance criteria are optional: if omitted, define reasonable verification checks and self-test before marking `in_review`.\n\
3. For multi-step requirements, first restate the goal clearly and clarify ambiguities, then add a `## 拆解子任务` checklist (`- [ ] ...`) via `task_update` and check off items only after verification.\n\
4. Remote Agent Archive (`agent_log`): For substantive ad-hoc requests, archive `direction: \"user_input\"` before work (with `task_mode`: `new_task`, `continue_task`, or `log_only`) and `direction: \"agent_output\"` upon finishing with the same `session_key`.",
    },
    BuiltinWorkflowPrompt {
        name: "mcpbox_workflow_worktree",
        description: "Git Worktree concurrency & branch lifecycle workflow (worktree_list/create/finish/remove).",
        body: "Auto Concurrency & Branch Lifecycle:\n\
1. Before editing code in a Git workspace, call `worktree_list(workspace)` once to inspect `recommended_mode`, `active_in_progress_tasks`, `stale_in_progress_tasks`, `main_dirty`, and per-worktree `health`.\n\
2. If `recommended_mode == \"main_workspace\"`, edit directly in the main workspace without creating a branch.\n\
3. If `recommended_mode == \"create_worktree\"`, call `worktree_create(workspace, task_id)` and pass `workspace: \"<workspace>@<task_id>\"` to file/shell tools.\n\
4. Zombie/Orphan safety: Only clean worktrees with `health == \"safe_to_clean\"`; never force-delete `stale_needs_review` work—notify the user.\n\
5. After tests pass in a task worktree, call `worktree_finish(workspace, task_id, commit_message)` to commit and merge safely.",
    },
    BuiltinWorkflowPrompt {
        name: "mcpbox_workflow_vision",
        description: "Project Vision (.mcp-server-box/VISION.md) authoring and Multi-Model Magpie conventions.",
        body: "Project Vision & Multi-Model Conventions:\n\
1. Every workspace may keep `.mcp-server-box/VISION.md` with 4 sections: (1) Purpose, (2) Problems solved, (3) Ideal final form, (4) Remaining todos. If missing when onboarding a project, offer to interview the user or draft it from README.md and task history.\n\
2. Multi-Model Orchestration (`model_list`, `model_ask`, `session_list`): ONLY when explicitly instructed by the user, reuse `continuation_id` for follow-up turns, share `session_key` across worker threads, and pass local workspace paths via `files` instead of pasting large source blocks.",
    },
];

pub fn builtin_workflow_prompts() -> Vec<Prompt> {
    BUILTIN_WORKFLOW_PROMPTS
        .iter()
        .map(|p| Prompt::new(p.name, Some(p.description.to_string()), None))
        .collect()
}

pub fn get_builtin_workflow_prompt(name: &str) -> Option<(String, Vec<PromptMessage>)> {
    BUILTIN_WORKFLOW_PROMPTS
        .iter()
        .find(|p| p.name == name)
        .map(|p| {
            (
                p.description.to_string(),
                vec![PromptMessage::new_text(PromptMessageRole::User, p.body)],
            )
        })
}
