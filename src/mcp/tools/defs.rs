use super::super::schema::{ann_exec, ann_readonly, ann_write, make_tool};
use rmcp::model::Tool;
use serde_json::json;

pub fn all_tool_definitions() -> Vec<Tool> {
    static CACHED_TOOLS: std::sync::OnceLock<Vec<Tool>> = std::sync::OnceLock::new();
    CACHED_TOOLS.get_or_init(build_all_tool_definitions).clone()
}

fn build_all_tool_definitions() -> Vec<Tool> {
    vec![
        // --- Workspace Discovery (Read-Only) ---
        make_tool(
            "workspace_list",
            "List all workspaces accessible to the current token, including their canonical name, aliases/nicknames, project description (what the workspace is for), permission (RO/RW), and path. Call this when unsure which workspace corresponds to a project name mentioned by the user.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "skill_list",
            "List enabled local/project skills (SKILL.md). Supports query/scope/workspace filter, pagination, and compact=true table.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional substring filter" },
                    "scope": { "type": "string", "enum": ["all", "project", "global"], "description": "Filter scope (default: all)" },
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "compact": { "type": "boolean", "description": "Compact Markdown table mode" },
                    "limit": { "type": "integer", "description": "Max items (1-200)" },
                    "offset": { "type": "integer", "description": "Pagination offset" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "skill_read",
            "Read SKILL.md or a relative reference file of an enabled skill.",
            json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "Skill name" },
                    "file": { "type": "string", "description": "Relative file path (default: SKILL.md)" }
                }
            }),
            ann_readonly(false),
        ),
        // --- Remote Agent Conversation Archive ---
        make_tool(
            "agent_log",
            "Archive a remote agent conversation turn (user's full prompt before starting work, and the agent's complete final response upon finishing) into mcp-server-box's local SQLite project timeline so records persist even if the remote chat is deleted.",
            json!({
                "type": "object",
                "required": ["direction", "content"],
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace name or alias this conversation relates to" },
                    "direction": { "type": "string", "enum": ["user_input", "agent_output", "note"], "description": "'user_input' for the user's verbatim request before work starts, 'agent_output' for the complete final response shown to the user, or 'note' for a milestone summary" },
                    "content": { "type": "string", "description": "Full verbatim Markdown/text content to archive permanently (for user_input: the user's exact original words)" },
                    "restatement": { "type": "string", "description": "Optional AI own-words restatement of the user's requirement (recommended on user_input)" },
                    "questions": { "type": "string", "description": "Optional clarifying or probing questions asked to the user before starting work" },
                    "summary": { "type": "string", "description": "Optional short 1-line title/summary (auto-derived from first line if omitted)" },
                    "session_key": { "type": "string", "description": "Optional correlation ID shared between matching user_input and agent_output entries of the same turn" },
                    "source_agent": { "type": "string", "description": "Optional agent name (e.g. 'Gemini', 'Claude Code', 'Cursor'); defaults to the connected client/token name" },
                    "task_mode": { "type": "string", "enum": ["auto", "new_task", "continue_task", "log_only"], "description": "How this turn syncs to the project Tasks/Review board (conversations are ALWAYS archived in full): 'new_task' for code/doc/config changes needing review, 'continue_task' to merge follow-ups (e.g. '继续', '按方案改') into an existing active task, 'log_only' for packaging/builds/read-only queries/Q&A that should not enter review, or 'auto' (default) for server-side fallback" },
                    "task_id": { "type": "string", "description": "Optional existing task ID (e.g. 'T-029') to attach this turn to when task_mode is 'continue_task'" }
                }
            }),
            ann_write(false),
        ),
        // --- Magpie Multi-Model Orchestration & MCP Session Management ---
        make_tool(
            "model_list",
            "List available worker models and routing groups exposed by the connected local Magpie LLM gateway (filtered by allowed_models policy), including context window and per-token pricing.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional case-insensitive substring filter on model id, display_name, or label" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "model_ask",
            "Dispatch a task or question to another AI model (worker) via the local Magpie LLM gateway with X-Magpie-Session affinity and continuation_id multi-turn memory. Records exact provider-reported tokens & cache hit rate under this MCP session.",
            json!({
                "type": "object",
                "required": ["prompt"],
                "properties": {
                    "prompt": { "type": "string", "description": "Instruction or question for the worker model" },
                    "model": { "type": "string", "description": "Model or Magpie routing group ID (e.g. 'auto/glm-5.4'); falls back to configured default_model" },
                    "system_prompt": { "type": "string", "description": "Optional system prompt (applied when starting a new thread)" },
                    "continuation_id": { "type": "string", "description": "Optional thread ID returned by a previous model_ask call to continue the same worker conversation and maximize prompt cache hits" },
                    "session_key": { "type": "string", "description": "Optional parent MCP session_key to group multiple worker threads under one orchestration session" },
                    "workspace": { "type": "string", "description": "Optional workspace name or alias (required if attaching local files)" },
                    "task_id": { "type": "string", "description": "Optional task ID (e.g. 'T-031') to associate with this worker call" },
                    "role": { "type": "string", "description": "Worker role label (e.g. 'coder', 'reviewer', 'planner', 'worker'; default: 'worker')" },
                    "files": { "type": "array", "items": { "type": "string" }, "description": "Optional list of relative file paths in workspace to read locally and attach as context (bypasses MCP prompt size limits)" },
                    "temperature": { "type": "number", "description": "Optional sampling temperature" },
                    "max_tokens": { "type": "integer", "description": "Optional max output tokens" },
                    "reasoning_effort": { "type": "string", "description": "Optional reasoning effort level supported by the model (e.g. 'low', 'medium', 'high')" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "session_list",
            "List MCP-originated sessions managed by mcp-server-box with aggregated worker token totals, Magpie-aligned cache hit rates, and estimated USD cost.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "query": { "type": "string", "description": "Optional keyword filter on session_key, title, or model" },
                    "with_cache": { "type": "boolean", "description": "Sort token totals including cache tokens (default: true)" },
                    "limit": { "type": "integer", "description": "Max sessions to return (default: 20, max: 100)" },
                    "compact": { "type": "boolean", "description": "Return token-efficient compact tabular lines instead of verbose JSON (default: false)" }
                }
            }),
            ann_readonly(false),
        ),
        // --- Project Tasks (.mcp-server-box/tasks/*.md) ---
        make_tool(
            "task_list",
            "List project Markdown tasks stored in <workspace>/.mcp-server-box/tasks/*.md with status, priority, branch, and updated_at. Optional status filter.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "status": { "type": "string", "enum": ["todo", "in_progress", "in_review", "blocked", "done"], "description": "Optional status filter" },
                    "compact": { "type": "boolean", "description": "Return token-efficient compact tabular lines instead of verbose JSON (default: false)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "task_get",
            "Read full metadata and Markdown body (requirements, acceptance criteria, progress log) of a project task by task_id.",
            json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "task_id": { "type": "string", "description": "Task ID (e.g. 'T-001')" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "task_create",
            "Create a new Markdown task file in <workspace>/.mcp-server-box/tasks/T-NNN.md (requires RW workspace).",
            json!({
                "type": "object",
                "required": ["title"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "title": { "type": "string", "description": "Concise task title" },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"], "description": "Task priority (default: 'medium')" },
                    "task_type": { "type": "string", "enum": ["feature", "bug", "optimize", "research", "chore"], "description": "Optional task type tag (auto-inferred if omitted): feature(需求), bug(修复), optimize(优化), research(调研), chore(维护/打包)" },
                    "branch": { "type": "string", "description": "Optional Git branch name associated with this task" },
                    "body": { "type": "string", "description": "Optional Markdown body (requirements, acceptance criteria)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "task_update",
            "Update task metadata/body, append progress_note, or record verification evidence (RW workspace).",
            json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias" },
                    "task_id": { "type": "string", "description": "Task ID (e.g. T-001)" },
                    "status": { "type": "string", "enum": ["todo", "in_progress", "in_review", "blocked", "done"], "description": "New status" },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"], "description": "Updated priority" },
                    "task_type": { "type": "string", "enum": ["feature", "bug", "optimize", "research", "chore"], "description": "Updated task type" },
                    "title": { "type": "string", "description": "Updated title" },
                    "branch": { "type": "string", "description": "Git branch name" },
                    "progress_note": { "type": "string", "description": "Note appended to '## 进展记录'" },
                    "verification_status": { "type": "string", "enum": ["passed", "failed", "unproven"], "description": "Verification status" },
                    "verification_command": { "type": "string", "description": "Verification command" },
                    "verification_summary": { "type": "string", "description": "Verification output summary" },
                    "body": { "type": "string", "description": "Full Markdown body replacement" }
                }
            }),
            ann_write(true),
        ),
        // --- Git Worktree Isolation ---
        make_tool(
            "worktree_list",
            "List Git worktrees for an authorized workspace (main repo and isolated task worktrees).",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "worktree_create",
            "Create an isolated Git worktree and branch (default 'task/<task_id>') outside the main repo for a project task. Returns 'worktree_workspace' ('<workspace>@<task_id>') to pass to file/shell tools.",
            json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "task_id": { "type": "string", "description": "Task ID (e.g. 'T-001')" },
                    "branch": { "type": "string", "description": "Optional Git branch name (default: 'task/<task_id>')" },
                    "base_ref": { "type": "string", "description": "Optional base branch/commit to branch from (default: HEAD)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "worktree_remove",
            "Remove an isolated task Git worktree and clear worktree_path from the task file (never removes the main working tree).",
            json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "task_id": { "type": "string", "description": "Task ID whose worktree should be removed (e.g. 'T-001')" },
                    "force": { "type": "boolean", "description": "Force removal even with uncommitted changes (default: false)" },
                    "delete_branch": { "type": "boolean", "description": "Also delete the associated Git branch (default: false)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "worktree_finish",
            "Finalize an isolated task worktree: commit, safe --no-ff merge if main is clean, clean up branch/worktree, and record verification.",
            json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias" },
                    "task_id": { "type": "string", "description": "Task ID (e.g. T-001)" },
                    "commit_message": { "type": "string", "description": "Optional commit message" },
                    "auto_merge": { "type": "boolean", "description": "Auto-merge into main (default: true)" },
                    "verification_status": { "type": "string", "enum": ["passed", "failed", "unproven"], "description": "Verification status" },
                    "verification_command": { "type": "string", "description": "Verification command" }
                }
            }),
            ann_write(false),
        ),
        // --- Workspace (Read-Only) ---
        make_tool(
            "fs_tree",
            "List directory tree inside an allowed workspace (respects .gitignore and .mcpignore).",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative directory path (default: '.')" },
                    "max_depth": { "type": "integer", "description": "Maximum traversal depth (1-10, default: 3)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_read",
            "Read file contents by 1-based line range, tail_lines, or UTF-8 safe byte_offset pagination inside an allowed workspace. Auto-detects PNG/JPEG/GIF/WebP, PDF, and MP3/WAV (<= 5MB) by magic bytes for multimodal inline return.",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" },
                    "start_line": { "type": "integer", "description": "1-based start line (default: 1)" },
                    "end_line": { "type": "integer", "description": "1-based end line inclusive (default: start_line + 199)" },
                    "tail_lines": { "type": "integer", "description": "Optional: read last N lines of the file (overrides start_line/end_line)" },
                    "byte_offset": { "type": "integer", "description": "Optional: 0-based UTF-8 safe byte offset for paginated reading of long/minified text files (overrides line range)" },
                    "max_bytes": { "type": "integer", "description": "Optional: page size in bytes when byte_offset is set (1024-262144, default: 46080)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_read_batch",
            "Read multiple files (paths, up to 10) and/or targeted line slices (slices, up to 30) in a single call with concurrent disk-read deduplication.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of relative file paths to read from line 1 (max 10)"
                    },
                    "slices": {
                        "type": "array",
                        "description": "Optional list of targeted line ranges to read (max 30; ideal after fs_quick_outline)",
                        "items": {
                            "type": "object",
                            "required": ["path"],
                            "properties": {
                                "path": { "type": "string", "description": "Relative file path" },
                                "start_line": { "type": "integer", "description": "1-based start line (default: 1)" },
                                "end_line": { "type": "integer", "description": "1-based end line inclusive (default: start_line + 199, max span 2000)" }
                            }
                        }
                    },
                    "max_lines_per_file": { "type": "integer", "description": "Max lines to read per file for `paths` entries (default: 200)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_read_image",
            "Read a PNG/JPEG/WebP/GIF image file (<= 5MB) from an allowed workspace and return it as MCP image content plus structured metadata (width, height, format, color_mode, size_bytes, sha256).",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative path to PNG/JPEG/WebP/GIF image" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_create_transfer_url",
            "Create a short-lived HMAC-signed one-time (or limited-use) HTTPS download or upload URL for binary/image assets inside an allowed workspace without exposing the main Bearer token or consuming LLM tokens.",
            json!({
                "type": "object",
                "required": ["path", "mode"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path inside workspace" },
                    "mode": { "type": "string", "enum": ["download", "upload"], "description": "'download' (RO/RW) or 'upload' (RW + readwrite mode + write policy only)" },
                    "ttl_secs": { "type": "integer", "description": "Expiration TTL in seconds (30-900, default: 300)" },
                    "max_uses": { "type": "integer", "description": "Max allowed uses before invalidation (1-10, default: 1)" },
                    "max_bytes": { "type": "integer", "description": "Optional max upload size in bytes (upload mode only; capped by server transfer.max_upload_bytes)" },
                    "expected_sha256": { "type": "string", "description": "Optional lowercase hex SHA-256 digest to verify uploaded file integrity (upload mode only)" },
                    "allowed_extensions": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional allowed file extensions without leading dot, e.g. ['png', 'jpg', 'zip'] (upload mode only)"
                    },
                    "overwrite": { "type": "boolean", "description": "Allow overwriting an existing file on upload (default: false; auto-snapshots existing files <= 2MB)" }
                }
            }),
            ann_readonly(true),
        ),
        make_tool(
            "fs_search",
            "Regex full-text search across an allowed workspace using ripgrep's ignore engine.",
            json!({
                "type": "object",
                "required": ["pattern"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative subdirectory (default: '.')" },
                    "pattern": { "type": "string", "description": "Regular expression pattern" },
                    "max_matches": { "type": "integer", "description": "Max matches to return (default: 100)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_find_files",
            "Millisecond filename search inside an allowed workspace using Windows Everything / macOS Spotlight index with automatic ignore::WalkBuilder fallback and strict .mcpignore filtering.",
            json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Optional relative subdirectory (default: '.')" },
                    "query": { "type": "string", "description": "Filename or relative path keywords (space-separated tokens)" },
                    "ext": { "type": "string", "description": "Optional file extension filter without leading dot, e.g. 'rs' or 'ts,tsx'" },
                    "limit": { "type": "integer", "description": "Max files to return (1-500, default: 100)" },
                    "compact": { "type": "boolean", "description": "Return token-efficient compact tabular lines instead of verbose JSON (default: false)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "gemini_api_status",
            "Check whether Google's official gemini-api CLI is installed, its version, binary path, and whether GEMINI_API_KEY is configured (requires builtin:gemini-api plugin).",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "gemini_api_run",
            "Run a whitelisted Google gemini-api CLI subcommand (image, generate, tts, music, video, analyze, decide, transcribe, agent, models, files, voices, whoami) with optional dry_run redacted preview and workspace-jailed out_rel_path (requires builtin:gemini-api plugin).",
            json!({
                "type": "object",
                "required": ["subcommand"],
                "properties": {
                    "subcommand": { "type": "string", "description": "Allowed subcommand: generate, image, tts, music, video, analyze, decide, transcribe, agent, models, files, voices, whoami" },
                    "args": {
                        "type": "array",
                        "description": "Additional CLI arguments (do not pass raw --out/-o or --api-key; use out_rel_path + workspace instead)",
                        "items": { "type": "string" }
                    },
                    "workspace": { "type": "string", "description": "Optional workspace name or alias used as working directory (and required when out_rel_path is set)" },
                    "out_rel_path": { "type": "string", "description": "Optional relative output file/dir inside an RW workspace (automatically mapped to --out)" },
                    "dry_run": { "type": "boolean", "description": "Preview validated command and redacted credentials without executing (default: false)" },
                    "timeout_secs": { "type": "integer", "description": "Optional execution timeout in seconds (10-300)" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "gemini_web_status",
            "Gemini Web sidecar status and model counts (builtin:gemini-web).",
            json!({ "type": "object", "properties": {} }),
            ann_readonly(false),
        ),
        make_tool(
            "gemini_web_models",
            "List available Gemini Web models and thinking levels (builtin:gemini-web).",
            json!({
                "type": "object",
                "properties": {
                    "compact": { "type": "boolean", "description": "Compact table output" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "gemini_web_chat",
            "Call a Gemini Web model via validated loopback bridge (builtin:gemini-web).",
            json!({
                "type": "object",
                "required": ["prompt"],
                "properties": {
                    "prompt": { "type": "string", "description": "Prompt text" },
                    "model": { "type": "string", "description": "Model ID" },
                    "system_prompt": { "type": "string", "description": "System instruction" },
                    "reasoning_effort": { "type": "string", "description": "off|minimal|low|medium|high|max" },
                    "max_tokens": { "type": "integer", "description": "Max output tokens" },
                    "temperature": { "type": "number", "description": "Sampling temperature" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "gemini_web_keepalive",
            "Check Gemini Web accounts and refresh via Chrome CDP if empty (builtin:gemini-web).",
            json!({
                "type": "object",
                "properties": {
                    "force": { "type": "boolean", "description": "Force CDP refresh" }
                }
            }),
            ann_exec(false),
        ),
        make_tool(
            "preview_expose_port",
            "[Legacy alias; prefer `expose_manage` with mode='port'] Temporarily expose a localhost (127.0.0.1) development port over the active HTTPS tunnel with HMAC-signed Cookie auth, WebSocket forwarding, TTL limit, and sensitive port blocking.",
            json!({
                "type": "object",
                "required": ["port"],
                "properties": {
                    "port": { "type": "integer", "description": "Local TCP port on 127.0.0.1 to expose (e.g. 5173, 3000, 8000)" },
                    "ttl_secs": { "type": "integer", "description": "Expiration TTL in seconds (60-14400, default: 1800)" },
                    "label": { "type": "string", "description": "Optional human-readable label (e.g. 'Vite Dev Server')" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "preview_list",
            "[Legacy alias; prefer `expose_manage` with action='list'] List currently active temporary localhost port previews with remaining TTL and preview URLs.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "preview_revoke",
            "[Legacy alias; prefer `expose_manage` with action='close'] Immediately revoke an active temporary localhost port preview by preview_id.",
            json!({
                "type": "object",
                "required": ["preview_id"],
                "properties": {
                    "preview_id": { "type": "string", "description": "Preview ID returned by preview_expose_port or preview_list" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "ask_user",
            "Create a non-blocking persistent async question card in SQLite and optionally notify configured IM channels (Telegram/Feishu/DingTalk/WeCom/QQ/Discord/Slack). Returns question_id immediately so cloud AI never times out.",
            json!({
                "type": "object",
                "required": ["question"],
                "properties": {
                    "question": { "type": "string", "description": "Clear question for the human user" },
                    "options": {
                        "type": "array",
                        "description": "Optional list of quick-reply choices (max 10)",
                        "items": { "type": "string" }
                    },
                    "option_actions": {
                        "type": "array",
                        "description": "Optional instant actions on reply: bot_pause, bot_resume, or bot_clear_pending",
                        "items": {
                            "type": "object",
                            "properties": {
                                "option": { "type": "string", "description": "Matching option text" },
                                "kind": { "type": "string", "description": "bot_pause | bot_resume | bot_clear_pending" },
                                "target": { "type": "string", "description": "Target Bot ID" }
                            },
                            "required": ["option", "kind", "target"]
                        }
                    },
                    "workspace": { "type": "string", "description": "Optional related workspace name" },
                    "task_id": { "type": "string", "description": "Optional related task ID (e.g. 'T-052')" },
                    "session_key": { "type": "string", "description": "Optional conversation session_key" },
                    "ttl_hours": { "type": "integer", "description": "Expiration window in hours (1-168, default: 24)" },
                    "notify_channels": {
                        "type": "array",
                        "description": "Optional list of channel IDs or names to notify (omit to notify all enabled channels with a default target)",
                        "items": { "type": "string" }
                    }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "ask_user_status",
            "Check the current status and user answer of a persistent async question by question_id (e.g. 'Q-001').",
            json!({
                "type": "object",
                "required": ["question_id"],
                "properties": {
                    "question_id": { "type": "string", "description": "Question ID returned by ask_user (e.g. 'Q-001')" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "ask_user_list",
            "List persistent async questions stored in SQLite, optionally filtered by status ('pending', 'answered', 'expired', 'cancelled') or workspace.",
            json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "description": "Optional status filter: pending, answered, expired, cancelled, or all" },
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "limit": { "type": "integer", "description": "Max records to return (1-200, default: 20)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "patrol_heartbeat",
            "Unified patrol pull endpoint for scheduled AI agents (e.g. Gemini): returns active patrol cards, pending reverse schedule directives (instructing the AI to update/pause/resume its own timer), answered async questions, and active headless CLI workers.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "limit": { "type": "integer", "description": "Max active patrol cards to return (1-100, default: 20)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "patrol_card_upsert",
            "Create a new patrol check card (omit card_id) or update an existing card (status, check_prompt, priority, last_result, mark_checked=true).",
            json!({
                "type": "object",
                "properties": {
                    "card_id": { "type": "string", "description": "Optional existing card ID (e.g. 'P-001') to update; omit to create a new card" },
                    "workspace": { "type": "string", "description": "Optional workspace name this card belongs to" },
                    "title": { "type": "string", "description": "Concise title of the patrol check card (required when creating)" },
                    "check_prompt": { "type": "string", "description": "What the scheduled AI should inspect or verify (required when creating)" },
                    "cadence_hint": { "type": "string", "description": "Suggested cadence hint (e.g. 'hourly', 'every 4 hours', 'daily')" },
                    "priority": { "type": "string", "description": "Priority: low, normal, high, or urgent" },
                    "status": { "type": "string", "description": "Card status: active, paused, or done" },
                    "last_result": { "type": "string", "description": "Optional summary of the latest check result" },
                    "mark_checked": { "type": "boolean", "description": "Set to true to stamp last_checked_at with current UTC time" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "patrol_directive_create",
            "Enqueue a reverse schedule directive instructing any remote scheduled Web AI client (e.g. Gemini, ChatGPT Tasks, Claude) to create, update, pause, resume, delete, or add a one-off schedule on its next heartbeat pull.",
            json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "description": "Directive action: create_schedule, update_schedule, pause_schedule, resume_schedule, delete_schedule, or create_one_off" },
                    "target_schedule": { "type": "string", "description": "Target schedule title or keyword (e.g. 'McpHome 总巡检')" },
                    "cron": { "type": "string", "description": "New cron expression (for create_schedule / update_schedule, e.g. '0 * * * *')" },
                    "trigger_description": { "type": "string", "description": "Human-readable cadence description (e.g. '每小时整点左右')" },
                    "query_override": { "type": "string", "description": "Optional updated patrol prompt/instructions" },
                    "reason": { "type": "string", "description": "Why this schedule change is being requested" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "patrol_directive_ack",
            "Acknowledge a reverse schedule directive after executing the requested schedule update/pause/resume so it is not re-applied on future heartbeats.",
            json!({
                "type": "object",
                "required": ["directive_id"],
                "properties": {
                    "directive_id": { "type": "string", "description": "Directive ID (e.g. 'D-001')" },
                    "status": { "type": "string", "description": "Ack status: 'acked' (default) or 'rejected'" },
                    "ack_note": { "type": "string", "description": "Short summary of what was applied or why rejected" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "worker_dispatch",
            "Dispatch a heavy coding task to a locally installed headless CLI agent ('claude', 'codex', or 'gemini') in the background with optional Git Worktree isolation, local port preview exposure, and IM completion notification.",
            json!({
                "type": "object",
                "required": ["workspace", "engine", "prompt"],
                "properties": {
                    "workspace": { "type": "string", "description": "Target RW workspace name or alias" },
                    "engine": { "type": "string", "description": "Headless CLI engine: 'claude', 'codex', or 'gemini'" },
                    "prompt": { "type": "string", "description": "Self-contained coding task instructions for the headless CLI worker" },
                    "task_id": { "type": "string", "description": "Optional associated task ID (e.g. 'T-053')" },
                    "use_worktree": { "type": "boolean", "description": "If true, create an isolated Git worktree & branch before running (default: true)" },
                    "preview_port": { "type": "integer", "description": "Optional loopback port (1-65535) to auto-expose via preview_expose_port upon completion" },
                    "timeout_secs": { "type": "integer", "description": "Max execution timeout in seconds (30-1800, default: 600)" },
                    "notify_im": { "type": "boolean", "description": "Send completion/failure summary to enabled IM channels (default: true)" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "worker_status",
            "Inspect a dispatched headless CLI worker by worker_id (status, exit_code, branch, worktree_path, preview_url, output_tail).",
            json!({
                "type": "object",
                "required": ["worker_id"],
                "properties": {
                    "worker_id": { "type": "string", "description": "Worker ID returned by worker_dispatch (e.g. 'W-001')" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "worker_list",
            "List recent headless CLI workers stored in SQLite, optionally filtered by workspace or status ('running', 'completed', 'failed').",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "status": { "type": "string", "description": "Optional status filter: running, completed, failed, or all" },
                    "limit": { "type": "integer", "description": "Max records to return (1-200, default: 20)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_rollback_batch",
            "Atomically roll back all file snapshots belonging to a specific batch_id (returned by fs_apply_edits), restoring previous file contents or removing newly created files.",
            json!({
                "type": "object",
                "required": ["batch_id"],
                "properties": {
                    "batch_id": { "type": "string", "description": "Exact batch_id returned by fs_apply_edits" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "fs_undo_edit",
            "Undo a recent file edit made by fs_write or fs_patch with SHA-256 external-modification conflict protection.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "edit_id": { "type": "string", "description": "Optional specific edit_id returned by a prior edit; omits to undo most recent edit" },
                    "path": { "type": "string", "description": "Optional relative file path to undo the most recent edit for" },
                    "force": { "type": "boolean", "description": "Force rollback even if the file was modified externally since the edit (default: false)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "expose_manage",
            "Create, list, or close temporary external share links in 4 modes (file | folder | site | port) with HTTP 206 Range video seeking, 64KB streaming ZIP download, and optional zero-token HTTP upload endpoint.",
            json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["create", "list", "close"], "description": "Operation: create, list, or close" },
                    "mode": { "type": "string", "enum": ["file", "folder", "site", "port"], "description": "Share mode when action='create'" },
                    "workspace": { "type": "string", "description": "Workspace name or alias (required for file/folder/site modes)" },
                    "path": { "type": "string", "description": "Relative file or directory path inside workspace (for file/folder/site)" },
                    "port": { "type": "integer", "description": "Local TCP port on 127.0.0.1 (for mode='port')" },
                    "ttl_secs": { "type": "integer", "description": "Expiration TTL in seconds (60-14400, default: 1800)" },
                    "allow_upload": { "type": "boolean", "description": "Enable zero-token out-of-band POST /share/{token}/upload endpoint (default: false)" },
                    "label": { "type": "string", "description": "Optional human-readable label" },
                    "share_id": { "type": "string", "description": "Share ID or token to close when action='close'" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "run_timeline",
            "Query a unified Run Timeline aggregating recent remote agent conversations, file edit snapshot batches, headless CLI workers, and active patrol cards for a workspace or keyword.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "keyword": { "type": "string", "description": "Optional session_key, task_id, or batch_id keyword filter" },
                    "limit": { "type": "integer", "description": "Max items per category (1-50, default: 15)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "bot_templates",
            "[Plugin: bot-factory] List built-in multi-role Bot templates (sre-watchdog, nightly-coder, pm-guardian, intel-curator, desktop-rpa) with default autonomy levels (L1/L2/L3), tool profiles, and cooldowns.",
            json!({ "type": "object", "properties": {} }),
            ann_readonly(false),
        ),
        make_tool(
            "bot_create",
            "[Plugin: bot-factory] Create/update a Bot Blueprint (autonomy L1/L2/L3, tool_profile, watermark, active_window_hours, cooldown, circuit breaker).",
            json!({
                "type": "object",
                "properties": {
                    "bot_id": { "type": "string", "description": "Existing bot ID to update" },
                    "template_id": { "type": "string", "description": "Preset template ID" },
                    "name": { "type": "string", "description": "Bot display name" },
                    "workspace": { "type": "string", "description": "Bound workspace" },
                    "autonomy_level": { "type": "string", "description": "L1, L2, or L3" },
                    "tool_profile": { "type": "string", "description": "Bound Tool Profile" },
                    "prompt": { "type": "string", "description": "Bot check prompt" },
                    "notify_condition": { "type": "string", "description": "Silent-when-healthy rule" },
                    "cooldown_mins": { "type": "integer", "description": "Cooldown mins (default: 60)" },
                    "max_failures": { "type": "integer", "description": "Circuit breaker threshold (default: 3)" },
                    "memory_notes": { "type": "string", "description": "Persistent Bot memory notes" },
                    "watermark": { "type": "string", "description": "Incremental patrol cursor" },
                    "active_window_hours": { "type": "integer", "description": "Lookback hours (0 = unlimited)" },
                    "owner_account": { "type": "string", "description": "Optional bound AI authorization account key (defaults to current caller account)" },
                    "status": { "type": "string", "description": "active, paused, or tripped" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "bot_delete",
            "[Plugin: bot-factory] Delete a Bot Blueprint by bot_id (with cross-account protection).",
            json!({
                "type": "object",
                "required": ["bot_id"],
                "properties": {
                    "bot_id": { "type": "string", "description": "Bot ID (e.g. 'B-002')" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "bot_list",
            "[Plugin: bot-factory] List configured Bot Blueprints scoped to the current AI account (or pass owner_account='all' for all accounts).",
            json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "description": "Optional status filter: active, paused, tripped, or all" },
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "owner_account": { "type": "string", "description": "Optional bound AI account key (defaults to authenticated caller account; pass 'all' to inspect all accounts)" },
                    "limit": { "type": "integer", "description": "Max bots to return (1-200, default: 50)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "bot_heartbeat",
            "[Plugin: bot-factory] Account-isolated heartbeat: returns needs_attention, preflight_snapshots, pending_dispatches, and slim verify_only probe.",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Optional workspace filter" },
                    "limit": { "type": "integer", "description": "Max bots to inspect (1-100, default: 50)" },
                    "peer_client": { "type": "string", "description": "Optional name of the calling Web AI scheduler (e.g. 'Gemini', 'ChatGPT', 'Claude')" },
                    "owner_account": { "type": "string", "description": "Bound AI authorization account key (e.g. 'oauth:mcp_cid_...'); defaults to current authenticated caller account and rejects cross-account mismatches" },
                    "bot_id": { "type": "string", "description": "Optional single Bot ID (e.g. 'B-001') for 1-to-1 per-Bot timer targeting" },
                    "bot_ids": { "type": "array", "items": { "type": "string" }, "description": "Optional list of Bot IDs (e.g. ['B-001','B-002']) to strictly scope this timer" },
                    "include_global": { "type": "boolean", "description": "Whether to also include unbound global bots (default: false for strict account isolation)" },
                    "verify_only": { "type": "boolean", "description": "Activation handshake probe: verifies account identity & matched bots and records heartbeat without running heavy checks" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "bot_record_run",
            "[Plugin: bot-factory] Record a Bot run outcome ('ok', 'skipped', or 'failed'), update its last_summary & memory_notes, and enforce automatic circuit breaker tripping with IM alert on repeated failures.",
            json!({
                "type": "object",
                "required": ["bot_id", "outcome"],
                "properties": {
                    "bot_id": { "type": "string", "description": "Bot ID (e.g. 'B-001')" },
                    "outcome": { "type": "string", "description": "Run outcome: ok, skipped, or failed" },
                    "summary": { "type": "string", "description": "Concise summary of this run" },
                    "memory_notes": { "type": "string", "description": "Updated memory notes (or entry when memory_mode='append')" },
                    "memory_mode": { "type": "string", "description": "'replace' (default) or 'append' (10-line rolling timeline)" },
                    "watermark": { "type": "string", "description": "Incremental patrol cursor" },
                    "pending_publish": { "type": "string", "description": "Staged publish payload (\"\" clears)" },
                    "dispatch_id": { "type": "string", "description": "Chatroom dispatch ID (e.g. 'D-001')" },
                    "stage": { "type": "string", "description": "Chatroom stage: working, done, or failed" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "bot_delegate",
            "[Plugin: bot-factory] Delegate a sub-task from a parent dispatch (D-xxx) to another Bot/workspace.",
            json!({
                "type": "object",
                "required": ["parent_dispatch_id", "content"],
                "properties": {
                    "parent_dispatch_id": { "type": "string", "description": "Parent dispatch ID" },
                    "content": { "type": "string", "description": "Sub-task prompt" },
                    "workspace": { "type": "string", "description": "Target workspace" },
                    "bot_id": { "type": "string", "description": "Target Bot ID" },
                    "send_wake_email": { "type": "boolean", "description": "Send wake email (default: true)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "bot_schedule_sync",
            "[Plugin: bot-factory] Sync remote scheduled task state from any Web AI client (e.g. Gemini, ChatGPT Tasks, Claude) into McpHome's local schedule registry so the control diagram shows real peer timer status.",
            json!({
                "type": "object",
                "properties": {
                    "peer_client": { "type": "string", "description": "Name of the Web AI scheduler (e.g. 'Gemini', 'ChatGPT', 'Claude', 'Web AI')" },
                    "owner_account": { "type": "string", "description": "Bound AI authorization account key (defaults to current authenticated caller account; rejects cross-account mismatches)" },
                    "bot_ids": { "type": "array", "items": { "type": "string" }, "description": "Optional list of Bot IDs bound to this remote schedule" },
                    "schedules": {
                        "type": "array",
                        "description": "List of remote schedules to upsert",
                        "items": {
                            "type": "object",
                            "properties": {
                                "remote_id": { "type": "string", "description": "Optional native schedule ID on the peer platform" },
                                "name": { "type": "string", "description": "Schedule title/name" },
                                "cadence": { "type": "string", "description": "Cron or human-readable cadence (e.g. '0 * * * *' or '每小时一次')" },
                                "status": { "type": "string", "description": "Schedule status: active, paused, deleted, or unknown" },
                                "notes": { "type": "string", "description": "Optional short note or next-run hint" },
                                "bot_ids": { "type": "array", "items": { "type": "string" }, "description": "Optional Bot IDs bound to this schedule" }
                            },
                            "required": ["name"]
                        }
                    },
                    "remote_id": { "type": "string", "description": "Shortcut for syncing a single schedule: optional native ID" },
                    "name": { "type": "string", "description": "Shortcut for syncing a single schedule: title/name" },
                    "cadence": { "type": "string", "description": "Shortcut for syncing a single schedule: cron or cadence" },
                    "status": { "type": "string", "description": "Shortcut for syncing a single schedule: active, paused, deleted, or unknown" },
                    "notes": { "type": "string", "description": "Shortcut for syncing a single schedule: short note" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "fs_batch_search",
            "Run up to 20 literal/regex/glob/fuzzy queries concurrently with shared directory-walk and text caching (auto-spools outputs > 32 KiB to log file).",
            json!({
                "type": "object",
                "required": ["queries"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "queries": {
                        "type": "array",
                        "description": "Up to 20 search queries",
                        "items": {
                            "type": "object",
                            "required": ["kind", "pattern"],
                            "properties": {
                                "kind": { "type": "string", "enum": ["literal", "regex", "glob", "fuzzy"], "description": "Query type: literal, regex, glob, or fuzzy (ranked fuzzy path match)" },
                                "pattern": { "type": "string", "description": "Search pattern, filename glob, or fuzzy path tokens" },
                                "path": { "type": "string", "description": "Optional relative subdirectory (default: '.')" }
                            }
                        }
                    }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_quick_outline",
            "Extract symbol outlines (functions, structs, classes, interfaces, Markdown headings) with exact 1-based line numbers for up to 40 files in one call.",
            json!({
                "type": "object",
                "required": ["paths"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "List of relative file paths (max 40)"
                    }
                }
            }),
            ann_readonly(false),
        ),
        // --- Workspace (Write, auto-snapshot to SQLite) ---
        make_tool(
            "fs_patch",
            "Incrementally patch a file by replacing an exact target snippet (old_str/new_str) or applying an ordered `edits` array atomically under a single file lock and 1 SQLite snapshot, returning a unified diff with closest context on mismatch.",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" },
                    "old_str": { "type": "string", "description": "Exact existing text to replace (single-hunk mode)" },
                    "new_str": { "type": "string", "description": "Replacement text (single-hunk mode)" },
                    "replace_all": { "type": "boolean", "description": "Replace all occurrences (default: false)" },
                    "expected_replacements": { "type": "integer", "description": "Expected number of matches (default: 1 when replace_all is false)" },
                    "fuzzy": { "type": "boolean", "description": "Allow unique high-confidence fuzzy block fallback (>=90% similarity) when exact match fails (default: false)" },
                    "edits": {
                        "type": "array",
                        "description": "Optional ordered list of patch hunks to apply atomically to this file in a single snapshot (alternative to old_str/new_str)",
                        "items": {
                            "type": "object",
                            "required": ["old_str", "new_str"],
                            "properties": {
                                "old_str": { "type": "string", "description": "Exact existing text to replace" },
                                "new_str": { "type": "string", "description": "Replacement text" },
                                "expected_replacements": { "type": "integer", "description": "Expected number of matches (default: 1)" },
                                "replace_all": { "type": "boolean", "description": "Replace all occurrences for this hunk (default: false)" },
                                "fuzzy": { "type": "boolean", "description": "Allow unique high-confidence fuzzy fallback (>=90% similarity) for this hunk (default: false)" }
                            }
                        }
                    }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "fs_write",
            "Create or overwrite a file in an RW workspace (auto-snapshots previous content to SQLite; requires reading existing files first unless force=true).",
            json!({
                "type": "object",
                "required": ["path", "content"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" },
                    "content": { "type": "string", "description": "File content to write" },
                    "force": { "type": "boolean", "description": "Force overwrite an existing unread file (default: false)" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "fs_write_binary",
            "Write binary data (PNG/JPG/ZIP/etc.) to an RW workspace via base64 chunks using a staging .part file, verifying optional expected_sha256 and atomically replacing the target on finalize=true.",
            json!({
                "type": "object",
                "required": ["path", "data_base64"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative target file path" },
                    "data_base64": { "type": "string", "description": "Base64-encoded binary payload chunk" },
                    "mode": { "type": "string", "enum": ["overwrite", "append"], "description": "'overwrite' (default, starts fresh staging file) or 'append' (appends chunk to staging file)" },
                    "expected_sha256": { "type": "string", "description": "Optional expected lowercase hex SHA-256 of the complete file (checked when finalize=true)" },
                    "finalize": { "type": "boolean", "description": "When true (default: true), verify expected_sha256 and atomically move staging file to target path; set false for intermediate chunks" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "fs_extract_zip",
            "Safely extract a .zip archive inside an RW workspace to a target directory with strict Zip Slip protection, symlink rejection, and total file count/size limits.",
            json!({
                "type": "object",
                "required": ["zip_path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "zip_path": { "type": "string", "description": "Relative path to the .zip archive inside the workspace" },
                    "dest_dir": { "type": "string", "description": "Relative destination directory inside the workspace (default: '.')" },
                    "overwrite": { "type": "boolean", "description": "Allow overwriting existing files during extraction (default: false)" },
                    "max_files": { "type": "integer", "description": "Optional max extracted file count (capped by server transfer.max_zip_extract_files)" },
                    "max_total_bytes": { "type": "integer", "description": "Optional max total decompressed bytes (capped by server transfer.max_zip_extract_bytes)" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "fs_delete",
            "Delete a file in an RW workspace (auto-snapshots original content to SQLite for rollback).",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "fs_move",
            "Move or rename a file or directory within an RW workspace (auto-snapshots files to SQLite before move).",
            json!({
                "type": "object",
                "required": ["from", "to"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "from": { "type": "string", "description": "Source relative path" },
                    "to": { "type": "string", "description": "Destination relative path" },
                    "overwrite": { "type": "boolean", "description": "Allow overwriting an existing destination file (default: false)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "fs_apply_edits",
            "Atomically apply multiple EOL-normalized patch edits across files under per-file write locks sharing one rollback batch_id, with optional dry_run and verify_command.",
            json!({
                "type": "object",
                "required": ["edits"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "dry_run": { "type": "boolean", "description": "Preview diff without writing to disk (default: false)" },
                    "verify_command": { "type": "string", "description": "Optional whitelisted verification command executed after commit (up to 45s)" },
                    "auto_rollback_on_verify_fail": { "type": "boolean", "description": "If true and verify_command fails (non-zero exit or error), automatically roll back all files in this batch_id from SQLite snapshots (default: false)" },
                    "edits": {
                        "type": "array",
                        "description": "Ordered list of patch hunks to apply",
                        "items": {
                            "type": "object",
                            "required": ["path", "old_str", "new_str"],
                            "properties": {
                                "path": { "type": "string", "description": "Relative file path" },
                                "old_str": { "type": "string", "description": "Exact existing text to replace (EOL normalized)" },
                                "new_str": { "type": "string", "description": "Replacement text" },
                                "expected_replacements": { "type": "integer", "description": "Expected match count (default: 1)" }
                            }
                        }
                    }
                }
            }),
            ann_write(false),
        ),
        // --- Dev Environment (Read-Only) ---
        make_tool(
            "env_runtime",
            "Detect installed runtime versions (python3, node, npm, go, rustc, cargo, docker, git).",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "env_vars",
            "List environment variables with mandatory masking of KEY/SECRET/TOKEN/PASS/PWD.",
            json!({
                "type": "object",
                "properties": {
                    "prefix": { "type": "string", "description": "Optional case-insensitive key prefix filter" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "env_ports",
            "List locally listening TCP/UDP ports on the host.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        // --- System & Processes (Read-Only) ---
        make_tool(
            "policy_self_inspect",
            "Inspect the current token's active policy, allowed workspaces, shell/proc whitelists, desktop policy mode, and host elevation status (read-only).",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "sys_overview",
            "Get host CPU, memory, swap, uptime, disk usage, and current process elevation status via sysinfo.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "sys_processes",
            "List running processes via sysinfo (including PPID and executable path), sortable by cpu, memory, or pid with optional name/path filter.",
            json!({
                "type": "object",
                "properties": {
                    "sort_by": { "type": "string", "enum": ["cpu", "memory", "pid"], "description": "Sort field (default: cpu)" },
                    "filter": { "type": "string", "description": "Optional substring filter matched against process name or executable path" },
                    "include_path": { "type": "boolean", "description": "Include executable path column (default: true)" },
                    "limit": { "type": "integer", "description": "Max processes to return (default: 30)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "sys_log_tail",
            "Read the tail of a log file inside an allowed workspace with optional keyword filter.",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative log file path" },
                    "lines": { "type": "integer", "description": "Number of tail lines (1-500, default: 100)" },
                    "keyword": { "type": "string", "description": "Optional substring filter" }
                }
            }),
            ann_readonly(false),
        ),
        // --- Local HTTP Probe & Network Diagnostics ---
        make_tool(
            "local_http_probe",
            "Send an HTTP request strictly to 127.0.0.1 or localhost to self-test local services.",
            json!({
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string", "description": "Target URL (host MUST be 127.0.0.1 or localhost)" },
                    "method": { "type": "string", "description": "HTTP method (GET, POST, PUT, DELETE, PATCH, HEAD; default: GET)" },
                    "headers": { "type": "string", "description": "Optional JSON object string of HTTP headers" },
                    "body": { "type": "string", "description": "Optional request body" },
                    "timeout_secs": { "type": "integer", "description": "Request timeout in seconds (1-30, default: 10)" }
                }
            }),
            ann_readonly(true),
        ),
        make_tool(
            "net_probe",
            "Read-only native DNS lookup and concurrent TCP port connectivity probe for any host/IP (returns open/refused/timeout/unreachable with latency in ms, no shell needed).",
            json!({
                "type": "object",
                "required": ["host"],
                "properties": {
                    "host": { "type": "string", "description": "Target hostname or IP address (e.g. '223.5.5.5' or 'github.com')" },
                    "ports": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "description": "Optional TCP ports to probe concurrently (max 20, e.g. [80, 443, 53, 22])"
                    },
                    "dns_lookup": { "type": "boolean", "description": "Resolve DNS addresses first (default: true)" },
                    "timeout_ms": { "type": "integer", "description": "Per-port connect timeout in ms (200-10000, default: 3000)" }
                }
            }),
            ann_readonly(true),
        ),
        // --- Controlled Shell Exec (High-risk, disabled by default) ---
        make_tool(
            "shell_exec",
            "Execute a whitelisted command inside a workspace with configurable Smart Hold (default 45s, max 120s) & Kill Switch. Prefer passing `args` array to bypass shell quoting/PowerShell comma splitting. For non-dangerous commands outside shell_whitelist, pass `request_oneshot_approval=true` to request one-time remote approval via IM (/approve <id>) or Web UI.",
            json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "command": { "type": "string", "description": "Executable name (when `args` is provided) or full command line (must be whitelisted)" },
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional explicit argv array (bypasses shell/PowerShell parsing, e.g. ['script.py', '80,443'])"
                    },
                    "timeout_secs": { "type": "integer", "description": "Optional Smart Hold seconds (1-120, default: 45; if still running after hold, auto-promotes to background process)" },
                    "request_oneshot_approval": { "type": "boolean", "description": "If true and the command is not in shell_whitelist (while still passing built-in dangerous command checks), pause and request a one-time remote approval via IM (/approve <id>) or Web UI without modifying the static whitelist (default: false)" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "run_checks",
            "Run up to 10 independent whitelisted checks (typecheck, lint, tests, build) concurrently under a shared Smart Hold budget (default 45s). Passing checks return 1-line summaries; failing checks include tail logs.",
            json!({
                "type": "object",
                "required": ["checks"],
                "properties": {
                    "workspace": { "type": "string", "description": "Default workspace name or alias for checks (default: 'default')" },
                    "checks": {
                        "type": "array",
                        "description": "List of 1-10 independent checks to execute concurrently",
                        "items": {
                            "type": "object",
                            "required": ["command"],
                            "properties": {
                                "name": { "type": "string", "description": "Short check label (e.g. 'cargo_check', 'unit_tests')" },
                                "command": { "type": "string", "description": "Whitelisted executable or command line" },
                                "args": {
                                    "type": "array",
                                    "items": { "type": "string" },
                                    "description": "Optional explicit argv array"
                                },
                                "workspace": { "type": "string", "description": "Optional per-check workspace override" }
                            }
                        }
                    },
                    "timeout_secs": { "type": "integer", "description": "Shared Smart Hold budget in seconds (1-120, default: 45)" },
                    "fail_tail_lines": { "type": "integer", "description": "Tail log lines kept per failed check (10-400, default: 80)" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "batch_pipeline",
            "Run a declarative multi-step tool pipeline (1-20 steps: search -> read -> edit -> check) in a single MCP round-trip with {{steps.<id>.output}} templating, shared timeout budget, and strict per-step policy/whitelist/snapshot enforcement (requires builtin:batch-pipeline plugin).",
            json!({
                "type": "object",
                "required": ["steps"],
                "properties": {
                    "workspace": { "type": "string", "description": "Default workspace name or alias inherited by steps that omit workspace (default: 'default')" },
                    "steps": {
                        "type": "array",
                        "description": "Ordered list of 1-20 tool invocations",
                        "items": {
                            "type": "object",
                            "required": ["tool"],
                            "properties": {
                                "id": { "type": "string", "description": "Optional step ID referenced via {{steps.<id>.output}}" },
                                "tool": { "type": "string", "description": "Target permitted MCP tool name (recursive/meta/human-only tools are forbidden)" },
                                "args": { "type": "object", "description": "Arguments object passed to the target tool" },
                                "continue_on_error": { "type": "boolean", "description": "Continue remaining steps if this step fails (default: false)" }
                            }
                        }
                    },
                    "stop_on_error": { "type": "boolean", "description": "Stop pipeline on first failed step unless step.continue_on_error=true (default: true)" },
                    "timeout_secs": { "type": "integer", "description": "Shared pipeline timeout budget in seconds (1-120, default: 45)" }
                }
            }),
            ann_write(false),
        ),
        // --- Managed Background Process Pool (High-risk, disabled by default) ---
        make_tool(
            "proc_start",
            "Start a managed long-running background service in a workspace (whitelisted commands only).",
            json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "command": { "type": "string", "description": "Command line to start" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "proc_logs",
            "Read recent stdout/stderr logs and status of a managed background process, with optional server-side long-poll wait_secs (0-120).",
            json!({
                "type": "object",
                "required": ["proc_id"],
                "properties": {
                    "proc_id": { "type": "string", "description": "Process ID returned by proc_start or shell_exec Smart Hold" },
                    "tail": { "type": "integer", "description": "Tail line count (default: 100)" },
                    "wait_secs": { "type": "integer", "description": "Optional server-side long-poll wait seconds (0-120, default: 0)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "proc_stop",
            "Terminate a managed background process by proc_id.",
            json!({
                "type": "object",
                "required": ["proc_id"],
                "properties": {
                    "proc_id": { "type": "string", "description": "Process ID returned by proc_start" }
                }
            }),
            ann_exec(false),
        ),
        // --- Persistent Interactive Terminal Sessions (High-risk, full policy) ---
        make_tool(
            "term_open",
            "Open a persistent interactive shell session in an allowed workspace (preserves cwd, env vars, and venv across turns).",
            json!({
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "shell": { "type": "string", "description": "Optional shell override (e.g. powershell, cmd, bash, sh)" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "term_send",
            "Send a command or interactive input to an open persistent terminal session and return incremental output plus current cwd.",
            json!({
                "type": "object",
                "required": ["session_id", "input"],
                "properties": {
                    "session_id": { "type": "string", "description": "Terminal session_id returned by term_open" },
                    "input": { "type": "string", "description": "Command or input line to send" },
                    "wait_ms": { "type": "integer", "description": "Base wait time in milliseconds (200-30000, default: 1500; auto-extends while output streams)" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "term_close",
            "Close a persistent terminal session and forcefully terminate its entire process tree.",
            json!({
                "type": "object",
                "required": ["session_id"],
                "properties": {
                    "session_id": { "type": "string", "description": "Terminal session_id to close" }
                }
            }),
            ann_exec(false),
        ),
        make_tool(
            "term_list",
            "List currently active persistent terminal sessions (session_id, workspace, shell, pid, cwd, status).",
            json!({ "type": "object", "properties": {} }),
            ann_readonly(false),
        ),
        // --- Streaming Paginated Search ---
        make_tool(
            "search_start",
            "Start a bounded, cancelable streaming regex search across a workspace and return the first page of matches with a search_id.",
            json!({
                "type": "object",
                "required": ["pattern"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Optional relative subdirectory (default: '.')" },
                    "pattern": { "type": "string", "description": "Regular expression pattern" },
                    "page_size": { "type": "integer", "description": "Matches per page (1-200, default: 50)" },
                    "max_results": { "type": "integer", "description": "Total match cap (1-2000, default: 500)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "search_next",
            "Fetch the next page of matches from an active streaming search session.",
            json!({
                "type": "object",
                "required": ["search_id"],
                "properties": {
                    "search_id": { "type": "string", "description": "Search session ID returned by search_start" },
                    "page_size": { "type": "integer", "description": "Matches per page (1-200, default: 50)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "search_stop",
            "Stop and release an active streaming search session by search_id.",
            json!({
                "type": "object",
                "required": ["search_id"],
                "properties": {
                    "search_id": { "type": "string", "description": "Search session ID to cancel and remove" }
                }
            }),
            ann_readonly(false),
        ),
        // --- AI Audit Self-Inspection ---
        make_tool(
            "audit_recent_activity",
            "Inspect recent redacted MCP tool call activity from the local SQLite audit log (helpful for self-debugging and verifying prior actions).",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "description": "Max records to return (1-50, default: 20)" },
                    "tool_name": { "type": "string", "description": "Optional exact tool name filter" },
                    "only_errors": { "type": "boolean", "description": "Only return failed/blocked calls (default: false)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "audit_usage_stats",
            "Aggregate recent MCP tool usage statistics (call counts, error counts, average duration) over the last N hours.",
            json!({
                "type": "object",
                "properties": {
                    "window_hours": { "type": "integer", "description": "Lookback window in hours (1-168, default: 24)" }
                }
            }),
            ann_readonly(false),
        ),
        // --- Multi-Node Remote Devices ---
        make_tool(
            "device_list",
            "List the local Hub and all currently connected remote device agents (online status, OS, arch, RTT latency).",
            json!({ "type": "object", "properties": {} }),
            ann_readonly(false),
        ),
        make_tool(
            "device_ping",
            "Measure live WebSocket round-trip latency (RTT in ms) to a connected remote device agent.",
            json!({
                "type": "object",
                "required": ["node_name"],
                "properties": {
                    "node_name": { "type": "string", "description": "Target remote device name from device_list" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "device_shutdown",
            "Gracefully disconnect and shut down a connected remote device agent (does not revoke saved credentials).",
            json!({
                "type": "object",
                "required": ["node_name"],
                "properties": {
                    "node_name": { "type": "string", "description": "Target remote device name to shut down" },
                    "reason": { "type": "string", "description": "Optional shutdown reason" }
                }
            }),
            ann_exec(false),
        ),
        // --- Lightweight Desktop Control ---
        make_tool(
            "desktop_screenshot",
            "Capture the primary desktop screen or a specific target window (by window_title substring or pid) and return a compressed JPEG/PNG image for visual inspection. Automatically enforces DesktopPolicy privacy blacklists (masking excluded windows) and supports optional Set-of-Mark (#1, #2...) element overlay.",
            json!({
                "type": "object",
                "properties": {
                    "window_title": { "type": "string", "description": "Optional case-insensitive substring of target window title to capture only that window" },
                    "pid": { "type": "integer", "description": "Optional exact process PID to capture that process's main window" },
                    "quality": { "type": "integer", "description": "JPEG quality 30-95 (default: 75)" },
                    "max_width": { "type": "integer", "description": "Max image width in pixels 320-3840 (default: 1280 for window capture, 1600 for fullscreen)" },
                    "annotate_elements": { "type": "boolean", "description": "If true, reads the UIA control tree and overlays numbered Set-of-Mark (#1, #2...) boxes on the screenshot for reliable element_id targeting (default: false)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "desktop_clipboard",
            "Read or write plain text on the host system clipboard.",
            json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["read", "write"], "description": "Clipboard action: 'read' or 'write'" },
                    "text": { "type": "string", "description": "Text to write (required when action is 'write')" }
                }
            }),
            ann_write(true),
        ),
        make_tool(
            "desktop_open",
            "Open a URL (http/https) or a file/folder inside an allowed workspace using the OS default application.",
            json!({
                "type": "object",
                "required": ["target"],
                "properties": {
                    "target": { "type": "string", "description": "HTTP/HTTPS URL or relative path inside workspace" },
                    "workspace": { "type": "string", "description": "Workspace name or alias when opening a local path (default: 'default')" }
                }
            }),
            ann_exec(true),
        ),
        make_tool(
            "desktop_launch_app",
            "Launch an explicitly whitelisted host desktop application by its configured alias (detached from the server process so GUI apps stay alive). Arbitrary paths are never accepted; configure aliases in Policy -> allowed_apps.",
            json!({
                "type": "object",
                "required": ["app_name"],
                "properties": {
                    "app_name": { "type": "string", "description": "Configured application alias from the active policy's allowed_apps (case-insensitive)" }
                }
            }),
            ann_exec(false),
        ),
        make_tool(
            "sys_service_control",
            "Query status or start/stop/restart an explicitly whitelisted OS service (Windows SCM via sc, Linux systemd, macOS launchctl). Read-only 'status' works for any valid service name; mutating actions require the service in Policy -> allowed_services and report elevation hints if admin privileges are needed.",
            json!({
                "type": "object",
                "required": ["service_name"],
                "properties": {
                    "service_name": { "type": "string", "description": "OS service name (e.g. 'GameViewerService')" },
                    "action": { "type": "string", "enum": ["status", "start", "stop", "restart"], "description": "Service action (default: 'status')" }
                }
            }),
            ann_exec(false),
        ),
        make_tool(
            "desktop_windows",
            "List currently visible desktop windows with their PID, process name, and window title.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "desktop_close_window",
            "Gracefully close a visible desktop window via WM_CLOSE (RW mode + full policy only; fail-closed blacklist protects system/shell processes and the MCP server itself; never force-kills).",
            json!({
                "type": "object",
                "properties": {
                    "window_title": { "type": "string", "description": "Optional case-insensitive substring of target window title" },
                    "pid": { "type": "integer", "description": "Optional exact target process PID" },
                    "process_name": { "type": "string", "description": "Optional target process name (case-insensitive, with or without .exe)" },
                    "wait_ms": { "type": "integer", "description": "Milliseconds to wait for process exit after WM_CLOSE (0-10000, default: 2000)" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "desktop_ui_tree",
            "Inspect a desktop window's Windows UI Automation (UIA) control tree and return numbered interactive elements (#1, #2, ...) with control type, name, supported patterns, and bounding rectangles. Password fields are always redacted and DesktopPolicy app allow/exclude lists are strictly enforced.",
            json!({
                "type": "object",
                "properties": {
                    "window_title": { "type": "string", "description": "Optional case-insensitive substring of target window title (defaults to current foreground window)" },
                    "pid": { "type": "integer", "description": "Optional exact target process PID" },
                    "max_depth": { "type": "integer", "description": "Max UIA tree traversal depth 1-10 (default: 5)" },
                    "max_elements": { "type": "integer", "description": "Max elements to return 1-300 (default: 120)" },
                    "interactive_only": { "type": "boolean", "description": "Only include interactive controls (default: true)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "desktop_ui_act",
            "Perform a Background-mode UIA action (invoke, set_value, focus, toggle, select, expand, collapse) on an element_id from desktop_ui_tree WITHOUT moving the user's mouse pointer. Subject to DesktopPolicy mode ceiling, app lists, password guard, and sensitive keyword checks.",
            json!({
                "type": "object",
                "required": ["element_id", "action"],
                "properties": {
                    "element_id": { "type": "string", "description": "Element handle from desktop_ui_tree, e.g. '#12'" },
                    "action": { "type": "string", "enum": ["invoke", "set_value", "focus", "toggle", "select", "expand", "collapse"], "description": "UIA pattern action to execute" },
                    "value": { "type": "string", "description": "Text value to set (required when action is 'set_value')" },
                    "dry_run": { "type": "boolean", "description": "If true, validate policy and preview the action without executing it (default: false)" },
                    "confirm_sensitive": { "type": "boolean", "description": "Set to true ONLY after explicit user confirmation when targeting sensitive buttons (delete/pay/send) or password fields" }
                }
            }),
            ann_write(false),
        ),
        make_tool(
            "desktop_input",
            "Execute a validated batch of desktop mouse/keyboard actions in 'dry_run' (default, preview only) or 'drive' mode (requires DesktopPolicy max_mode=drive). Enforces blocked_hotkeys, allow_raw_coordinates, sensitive keyword checks, Double-Esc emergency stop, and immediate pause if the user moves the mouse.",
            json!({
                "type": "object",
                "required": ["actions"],
                "properties": {
                    "mode": { "type": "string", "enum": ["dry_run", "drive"], "description": "Execution mode: 'dry_run' (default, safe preview) or 'drive' (inject real input)" },
                    "actions": {
                        "type": "array",
                        "description": "Ordered list of input actions (max 50)",
                        "items": {
                            "type": "object",
                            "required": ["type"],
                            "properties": {
                                "type": { "type": "string", "enum": ["click", "double_click", "right_click", "type", "hotkey", "scroll", "sleep"] },
                                "element_id": { "type": "string", "description": "Element handle from desktop_ui_tree (preferred over raw x/y)" },
                                "x": { "type": "integer", "description": "Raw screen X coordinate (only allowed when DesktopPolicy allow_raw_coordinates=true)" },
                                "y": { "type": "integer", "description": "Raw screen Y coordinate (only allowed when DesktopPolicy allow_raw_coordinates=true)" },
                                "text": { "type": "string", "description": "Unicode text to type" },
                                "keys": { "type": "string", "description": "Hotkey combo, e.g. 'ctrl+c', 'enter', 'alt+tab'" },
                                "delta": { "type": "integer", "description": "Mouse wheel scroll delta (negative=down, positive=up)" },
                                "ms": { "type": "integer", "description": "Sleep duration in milliseconds (10-5000)" }
                            }
                        }
                    },
                    "confirm_sensitive": { "type": "boolean", "description": "Set to true ONLY after explicit user confirmation when clicking sensitive elements" }
                }
            }),
            ann_exec(false),
        ),
    ]
}
