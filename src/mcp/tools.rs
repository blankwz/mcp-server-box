use crate::config::SecurityMode;
use crate::desktop;
use crate::security::{
    check_dangerous_command, check_workspace_access, format_bounded_output, is_mcpignored,
    is_process_elevated, mask_env_value, resolve_workspace_path, strip_ansi_codes,
    truncate_output, validate_command_with_context, validate_local_probe_url, AuthenticatedClient,
};
use crate::state::AppState;
use crate::term_pool::is_term_builtin_command;
use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ignore::WalkBuilder;
use regex::Regex;
use rmcp::model::{Content, JsonObject, Tool, ToolAnnotations};
use serde_json::{json, Value};
use sha2::Digest;
use similar::TextDiff;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Disks, ProcessesToUpdate, System};

fn ann_readonly(open_world: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(true)
        .destructive(false)
        .idempotent(true)
        .open_world(open_world)
}

fn ann_write(idempotent: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(false)
        .destructive(true)
        .idempotent(idempotent)
        .open_world(false)
}

fn ann_exec(open_world: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(false)
        .destructive(true)
        .idempotent(false)
        .open_world(open_world)
}

fn make_tool(name: &str, description: &str, schema: Value, annotations: ToolAnnotations) -> Tool {
    let input_schema: JsonObject = match schema {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    Tool::new(
        name.to_string(),
        description.to_string(),
        Arc::new(input_schema),
    )
    .with_annotations(annotations)
}

/// Recursively sanitize a JSON Schema `Value` for strict Gemini Web Custom Connector compatibility:
/// - Strips `$schema`, `additionalProperties`, `$defs`, `const`
/// - Clamps `minimum`/`maximum` into signed 32-bit integer range `[i32::MIN, i32::MAX]`
/// - Flattens `anyOf`/`oneOf` and fills empty `{}` property schemas with `{"type": "string"}`
pub fn sanitize_schema_for_gemini(val: &mut Value) {
    let Some(obj) = val.as_object_mut() else {
        return;
    };
    for key in ["$schema", "additionalProperties", "$defs", "const"] {
        obj.remove(key);
    }
    for bound_key in ["minimum", "maximum"] {
        if let Some(n) = obj.get(bound_key).and_then(|v| v.as_i64()) {
            let clamped = n.clamp(i32::MIN as i64, i32::MAX as i64);
            obj.insert(bound_key.to_string(), json!(clamped));
        }
    }
    for union_key in ["anyOf", "oneOf"] {
        if let Some(arr) = obj.remove(union_key).and_then(|v| v.as_array().cloned()) {
            let picked = arr
                .into_iter()
                .find(|item| item.get("type").and_then(|t| t.as_str()) != Some("null"));
            if let Some(Value::Object(map)) = picked {
                for (k, v) in map {
                    obj.entry(k).or_insert(v);
                }
            } else {
                obj.entry("type".to_string()).or_insert(json!("string"));
            }
        }
    }
    if let Some(Value::Object(props)) = obj.get_mut("properties") {
        for (_k, prop_val) in props.iter_mut() {
            if let Some(po) = prop_val.as_object_mut() {
                if po.is_empty() {
                    po.insert("type".to_string(), json!("string"));
                }
            }
            sanitize_schema_for_gemini(prop_val);
        }
    }
    if let Some(items) = obj.get_mut("items") {
        if let Some(io) = items.as_object_mut() {
            if io.is_empty() {
                io.insert("type".to_string(), json!("string"));
            }
        }
        sanitize_schema_for_gemini(items);
    }
}

pub fn sanitize_tool_schema_for_gemini(tool: &mut Tool) {
    let mut val = Value::Object(tool.input_schema.as_ref().clone());
    sanitize_schema_for_gemini(&mut val);
    if let Value::Object(map) = val {
        tool.input_schema = Arc::new(map);
    }
}

/// Strictly validate that a tool's input_schema conforms to Gemini-compatible flat JSON Schema:
/// - No `$schema`, `anyOf`, `oneOf`, `allOf`, `$defs`, `$ref`
/// - Top-level `type` == `"object"`
/// - Every property has a non-empty `type` (no empty `{}` schema objects); arrays define `items.type`.
pub fn validate_gemini_schema(tool_name: &str, schema: &JsonObject) -> Result<()> {
    fn check_node(tool: &str, path: &str, val: &Value) -> Result<()> {
        let Some(obj) = val.as_object() else {
            return Ok(());
        };
        for forbidden in ["$schema", "anyOf", "oneOf", "allOf", "$defs", "$ref"] {
            if obj.contains_key(forbidden) {
                bail!("tool '{}' schema at '{}' contains forbidden key '{}'", tool, path, forbidden);
            }
        }
        if let Some(props) = obj.get("properties").and_then(|v| v.as_object()) {
            for (k, prop_val) in props {
                let p = format!("{}.{}", path, k);
                let Some(po) = prop_val.as_object() else {
                    bail!("tool '{}' property '{}' must be a schema object", tool, p);
                };
                if po.is_empty() {
                    bail!("tool '{}' property '{}' must not be empty {{}}", tool, p);
                }
                let ty = po.get("type").and_then(|t| t.as_str()).unwrap_or("");
                if ty.is_empty() {
                    bail!("tool '{}' property '{}' is missing 'type'", tool, p);
                }
                if ty == "array" {
                    let item_ty = po
                        .get("items")
                        .and_then(|i| i.as_object())
                        .and_then(|io| io.get("type"))
                        .and_then(|t| t.as_str())
                        .unwrap_or("");
                    if item_ty.is_empty() {
                        bail!("tool '{}' array property '{}' is missing 'items.type'", tool, p);
                    }
                }
                check_node(tool, &p, prop_val)?;
            }
        }
        if let Some(items) = obj.get("items") {
            check_node(tool, &format!("{}[]", path), items)?;
        }
        Ok(())
    }

    let top_type = schema.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if top_type != "object" {
        bail!("tool '{}' top-level schema type must be 'object', got '{}'", tool_name, top_type);
    }
    check_node(tool_name, "$", &Value::Object(schema.clone()))
}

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
            ann_readonly(false),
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
            "Read file contents by 1-based line range or tail_lines inside an allowed workspace.",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" },
                    "start_line": { "type": "integer", "description": "1-based start line (default: 1)" },
                    "end_line": { "type": "integer", "description": "1-based end line inclusive (default: start_line + 199)" },
                    "tail_lines": { "type": "integer", "description": "Optional: read last N lines of the file (overrides start_line/end_line)" }
                }
            }),
            ann_readonly(false),
        ),
        make_tool(
            "fs_read_batch",
            "Read multiple files (up to 10) in a single request to reduce remote round-trip latency.",
            json!({
                "type": "object",
                "required": ["paths"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "List of relative file paths to read (max 10)"
                    },
                    "max_lines_per_file": { "type": "integer", "description": "Max lines to read per file (default: 200)" }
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
            "Temporarily expose a localhost (127.0.0.1) development port over the active HTTPS tunnel with HMAC-signed Cookie auth, WebSocket forwarding, TTL limit, and sensitive port blocking.",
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
            "List currently active temporary localhost port previews with remaining TTL and preview URLs.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "preview_revoke",
            "Immediately revoke an active temporary localhost port preview by preview_id.",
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
            "[Plugin: bot-factory] Smart account-isolated heartbeat for any scheduled Web AI client (Gemini, ChatGPT Tasks, Claude, etc.): strictly matches the authenticated AI account (and optional bot_id/bot_ids) with cross-account mismatch protection and verify_only activation probe.",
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
                    "memory_notes": { "type": "string", "description": "Optional updated per-Bot memory notes" },
                    "watermark": { "type": "string", "description": "Optional updated incremental patrol cursor" },
                    "pending_publish": { "type": "string", "description": "Staged publish payload (empty string \"\" clears)" }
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
            "Run up to 20 literal/regex/glob queries concurrently in a single call to minimize remote round-trips (auto-spools outputs > 10 KiB to log file).",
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
                                "kind": { "type": "string", "enum": ["literal", "regex", "glob"], "description": "Query type: literal, regex, or glob" },
                                "pattern": { "type": "string", "description": "Search pattern or filename glob" },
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

fn arg_str<'a>(args: &'a JsonObject, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

fn arg_u64(args: &JsonObject, key: &str) -> Option<u64> {
    args.get(key).and_then(|v| v.as_u64())
}

fn arg_bool(args: &JsonObject, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn workspace_arg(args: &JsonObject) -> &str {
    arg_str(args, "workspace")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("default")
}

pub async fn dispatch_tool(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    tool_name: &str,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    // Transparent multi-node remote dispatch when caller specifies `target_device`
    if let Some(target_dev) = arg_str(args, "target_device")
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("local") && !s.eq_ignore_ascii_case("hub"))
    {
        if !matches!(tool_name, "device_list" | "device_ping" | "device_shutdown") {
            let max_bytes = state.config.read().await.security.max_output_bytes;
            let val = state
                .node_hub
                .call_remote_tool(target_dev, tool_name, Value::Object(args.clone()), 60)
                .await?;
            let rendered = serde_json::to_string_pretty(&val)?;
            return Ok(vec![Content::text(truncate_output(rendered, max_bytes))]);
        }
    }

    if matches!(
        tool_name,
        "task_list"
            | "task_get"
            | "task_create"
            | "task_update"
            | "worktree_list"
            | "worktree_create"
            | "worktree_remove"
            | "worktree_finish"
            | "fs_tree"
            | "fs_read"
            | "fs_read_batch"
            | "fs_read_image"
            | "fs_create_transfer_url"
            | "fs_search"
            | "search_start"
            | "fs_find_files"
            | "fs_batch_search"
            | "fs_quick_outline"
            | "fs_patch"
            | "fs_write"
            | "fs_write_binary"
            | "fs_extract_zip"
            | "fs_delete"
            | "fs_move"
            | "fs_apply_edits"
            | "sys_log_tail"
            | "shell_exec"
            | "proc_start"
            | "term_open"
    ) {
        let raw_ws = workspace_arg(args);
        let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(raw_ws);
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(base_ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| base_ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }

    // Multimodal tools return Vec<Content> directly
    if tool_name == "fs_read" {
        return tool_fs_read(state, &client.token_name, args).await;
    }
    if tool_name == "fs_read_image" {
        return tool_fs_read_image(state, args).await;
    }
    if tool_name == "desktop_screenshot" {
        return tool_desktop_screenshot(state, client, args).await;
    }

    let max_bytes = state.config.read().await.security.max_output_bytes;
    let raw = match tool_name {
        "workspace_list" => tool_workspace_list(state, client).await?,
        "skill_list" => tool_skill_list(state, client, args).await?,
        "skill_read" => tool_skill_read(state, client, args).await?,
        "agent_log" => tool_agent_log(state, client, args).await?,
        "model_list" => tool_model_list(state, args).await?,
        "model_ask" => tool_model_ask(state, client, args).await?,
        "session_list" => tool_session_list(state, args).await?,
        "task_list" => tool_task_list(state, args).await?,
        "task_get" => tool_task_get(state, args).await?,
        "task_create" => tool_task_create(state, args).await?,
        "task_update" => tool_task_update(state, &client.token_name, args).await?,
        "worktree_list" => tool_worktree_list(state, args).await?,
        "worktree_create" => tool_worktree_create(state, &client.token_name, args).await?,
        "worktree_remove" => tool_worktree_remove(state, &client.token_name, args).await?,
        "worktree_finish" => tool_worktree_finish(state, &client.token_name, args).await?,
        "fs_tree" => tool_fs_tree(state, args).await?,
        "fs_read_batch" => tool_fs_read_batch(state, &client.token_name, args, max_bytes).await?,
        "fs_search" => tool_fs_search(state, args).await?,
        "fs_find_files" => tool_fs_find_files(state, args).await?,
        "gemini_api_status" => tool_gemini_api_status(state).await?,
        "gemini_api_run" => tool_gemini_api_run(state, client, args).await?,
        "gemini_web_status" => tool_gemini_web_status(state).await?,
        "gemini_web_models" => tool_gemini_web_models(state, args).await?,
        "gemini_web_chat" => tool_gemini_web_chat(state, args).await?,
        "gemini_web_keepalive" => tool_gemini_web_keepalive(state, args).await?,
        "preview_expose_port" => tool_preview_expose_port(state, client, args).await?,
        "preview_list" => tool_preview_list(state).await?,
        "preview_revoke" => tool_preview_revoke(state, args).await?,
        "ask_user" => tool_ask_user(state, client, args).await?,
        "ask_user_status" => tool_ask_user_status(state, args).await?,
        "ask_user_list" => tool_ask_user_list(state, client, args).await?,
        "patrol_heartbeat" => tool_patrol_heartbeat(state, client, args).await?,
        "patrol_card_upsert" => tool_patrol_card_upsert(state, client, args).await?,
        "patrol_directive_create" => tool_patrol_directive_create(state, args).await?,
        "patrol_directive_ack" => tool_patrol_directive_ack(state, args).await?,
        "worker_dispatch" => tool_worker_dispatch(state, client, args).await?,
        "worker_status" => tool_worker_status(state, args).await?,
        "worker_list" => tool_worker_list(state, client, args).await?,
        "fs_rollback_batch" => tool_fs_rollback_batch(state, client, args).await?,
        "fs_undo_edit" => tool_fs_undo_edit(state, args).await?,
        "expose_manage" => tool_expose_manage(state, client, args).await?,
        "run_timeline" => tool_run_timeline(state, client, args).await?,
        "bot_templates" => tool_bot_templates().await?,
        "bot_create" => tool_bot_create(state, client, args).await?,
        "bot_list" => tool_bot_list(state, client, args).await?,
        "bot_heartbeat" => tool_bot_heartbeat(state, client, args).await?,
        "bot_record_run" => tool_bot_record_run(state, client, args).await?,
        "bot_schedule_sync" => tool_bot_schedule_sync(state, client, args).await?,
        "fs_batch_search" => tool_fs_batch_search(state, args).await?,
        "fs_quick_outline" => tool_fs_quick_outline(state, args).await?,
        "fs_patch" => tool_fs_patch(state, &client.token_name, args).await?,
        "fs_write" => tool_fs_write(state, &client.token_name, args).await?,
        "fs_create_transfer_url" => tool_fs_create_transfer_url(state, client, args).await?,
        "fs_write_binary" => tool_fs_write_binary(state, &client.token_name, args).await?,
        "fs_extract_zip" => tool_fs_extract_zip(state, args).await?,
        "fs_delete" => tool_fs_delete(state, &client.token_name, args).await?,
        "fs_move" => tool_fs_move(state, &client.token_name, args).await?,
        "fs_apply_edits" => {
            tool_fs_apply_edits(state, client, args).await?
        }
        "env_runtime" => tool_env_runtime().await?,
        "env_vars" => tool_env_vars(args)?,
        "env_ports" => tool_env_ports().await?,
        "policy_self_inspect" => tool_policy_self_inspect(state, client).await?,
        "sys_overview" => tokio::task::spawn_blocking(tool_sys_overview).await??,
        "sys_processes" => {
            let args_owned = args.clone();
            tokio::task::spawn_blocking(move || tool_sys_processes(&args_owned)).await??
        }
        "sys_log_tail" => tool_sys_log_tail(state, args).await?,
        "local_http_probe" => tool_local_http_probe(args).await?,
        "net_probe" => tool_net_probe(args).await?,
        "shell_exec" => tool_shell_exec(state, client, args).await?,
        "proc_start" => tool_proc_start(state, &client.policy_id, args).await?,
        "proc_logs" => tool_proc_logs(state, client, args).await?,
        "proc_stop" => tool_proc_stop(state, client, args).await?,
        "term_open" => tool_term_open(state, args).await?,
        "term_send" => tool_term_send(state, client, args).await?,
        "term_close" => tool_term_close(state, client, args).await?,
        "term_list" => tool_term_list(state).await?,
        "search_start" => tool_search_start(state, args).await?,
        "search_next" => tool_search_next(state, args).await?,
        "search_stop" => tool_search_stop(state, args).await?,
        "audit_recent_activity" => tool_audit_recent_activity(state, args).await?,
        "audit_usage_stats" => tool_audit_usage_stats(state, args).await?,
        "device_list" => tool_device_list(state).await?,
        "device_ping" => tool_device_ping(state, args).await?,
        "device_shutdown" => tool_device_shutdown(state, args).await?,
        "desktop_clipboard" => tool_desktop_clipboard(state, args).await?,
        "desktop_open" => tool_desktop_open(state, client, args).await?,
        "desktop_launch_app" => tool_desktop_launch_app(state, client, args).await?,
        "sys_service_control" => tool_sys_service_control(state, client, args).await?,
        "desktop_windows" => desktop::list_desktop_windows().await?,
        "desktop_close_window" => tool_desktop_close_window(args).await?,
        "desktop_ui_tree" => tool_desktop_ui_tree(state, client, args).await?,
        "desktop_ui_act" => tool_desktop_ui_act(state, client, args).await?,
        "desktop_input" => tool_desktop_input(state, client, args).await?,
        other => bail!("UNKNOWN_TOOL: '{}'", other),
    };
    Ok(vec![Content::text(truncate_output(raw, max_bytes))])
}

#[allow(clippy::too_many_arguments)]
fn format_skill_list_output(
    enabled: bool,
    skills: Vec<crate::skills::DiscoveredSkill>,
    query: Option<&str>,
    scope_filter: Option<&str>,
    ws_filter: Option<&str>,
    compact: bool,
    limit: usize,
    offset: usize,
) -> Result<String> {
    let total = skills.len();
    let q_norm = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let sc_norm = scope_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");
    let ws_norm = ws_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let filtered: Vec<_> = skills
        .into_iter()
        .filter(|s| {
            if let Some(ref sc) = sc_norm {
                let is_proj = s.workspace.is_some();
                if (sc == "project" && !is_proj) || (sc == "global" && is_proj) {
                    return false;
                }
            }
            if let Some(ref wf) = ws_norm {
                let matches_ws = s
                    .workspace
                    .as_deref()
                    .map(|w| w.to_lowercase() == *wf || w.to_lowercase().contains(wf))
                    .unwrap_or(false);
                if !matches_ws {
                    return false;
                }
            }
            match &q_norm {
                None => true,
                Some(q) => {
                    s.name.to_lowercase().contains(q)
                        || s.description.to_lowercase().contains(q)
                        || s.workspace
                            .as_deref()
                            .map(|w| w.to_lowercase().contains(q))
                            .unwrap_or(false)
                }
            }
        })
        .collect();
    let matched = filtered.len();
    let page: Vec<_> = filtered.into_iter().skip(offset).take(limit).collect();

    if compact {
        let mut lines = Vec::with_capacity(page.len() + 4);
        lines.push(format!(
            "# Skills (enabled={}, total={}, matched={}, showing={}..{})",
            enabled,
            total,
            matched,
            offset,
            offset + page.len()
        ));
        lines.push("| name | scope | files | description |".to_string());
        lines.push("| --- | --- | ---: | --- |".to_string());
        for s in &page {
            let scope = s
                .workspace
                .as_deref()
                .map(|w| format!("project:{}", w))
                .unwrap_or_else(|| "global".to_string());
            let desc: String = s
                .description
                .replace(['\r', '\n', '|'], " ")
                .chars()
                .take(72)
                .collect();
            lines.push(format!(
                "| {} | {} | {} | {} |",
                s.name,
                scope,
                s.files.len(),
                desc
            ));
        }
        return Ok(lines.join("\n"));
    }

    let items: Vec<Value> = page
        .into_iter()
        .map(|s| {
            let short_desc: String = s.description.chars().take(120).collect();
            json!({
                "name": s.name,
                "description": short_desc,
                "scope": if s.workspace.is_some() { "project" } else { "global" },
                "workspace": s.workspace,
                "source_dir": s.source_dir,
                "file_count": s.files.len(),
            })
        })
        .collect();
    let mut payload = json!({
        "enabled": enabled,
        "total": total,
        "matched": matched,
        "count": items.len(),
        "offset": offset,
        "skills": items,
    });
    if items.len() > 40 {
        payload["hint"] = json!("Tip: pass compact=true, scope='project'|'global', workspace, or query to avoid large JSON output truncation.");
    }
    Ok(serde_json::to_string_pretty(&payload)?)
}

async fn tool_skill_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let query = arg_str(args, "query");
    let scope_filter = arg_str(args, "scope");
    let ws_filter = arg_str(args, "workspace");
    let compact = arg_bool(args, "compact").unwrap_or(false);
    let limit = arg_u64(args, "limit").unwrap_or(200).clamp(1, 200) as usize;
    let offset = arg_u64(args, "offset").unwrap_or(0) as usize;

    let cfg = state.config.read().await;
    let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .cloned()
        .collect();
    let skills = crate::skills::discover_local_skills(&cfg.skills, &authorized_ws);
    format_skill_list_output(
        cfg.skills.enabled,
        skills,
        query,
        scope_filter,
        ws_filter,
        compact,
        limit,
        offset,
    )
}

async fn tool_skill_read(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let name = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'name' is required"))?;
    let rel_file = arg_str(args, "file");
    let cfg = state.config.read().await;
    let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .cloned()
        .collect();
    let (skill, file, content) =
        crate::skills::read_skill_file(&cfg.skills, &authorized_ws, name, rel_file, false)?;
    let scope_label = skill
        .workspace
        .as_deref()
        .map(|w| format!("project:{}", w))
        .unwrap_or_else(|| "global".to_string());
    Ok(format!(
        "# Skill: {} ({}, scope={})\nAvailable files: {}\n\n{}",
        skill.name,
        file,
        scope_label,
        skill.files.join(", "),
        content
    ))
}

async fn tool_agent_log(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let direction_raw = arg_str(args, "direction")
        .ok_or_else(|| anyhow!("MISSING_PARAM: 'direction' is required"))?;
    let direction = match direction_raw.trim().to_lowercase().as_str() {
        "user_input" | "input" | "user" => "user_input",
        "agent_output" | "output" | "assistant" | "agent" => "agent_output",
        "note" | "summary" => "note",
        other => bail!(
            "INVALID_DIRECTION: '{}' (expected 'user_input', 'agent_output', or 'note')",
            other
        ),
    };
    let content = arg_str(args, "content")
        .ok_or_else(|| anyhow!("MISSING_PARAM: 'content' is required"))?;
    if content.trim().is_empty() {
        bail!("INVALID_CONTENT: content cannot be empty");
    }

    let raw_ws = arg_str(args, "workspace").unwrap_or("").trim();
    let canonical_ws = if raw_ws.is_empty() {
        String::new()
    } else {
        let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(raw_ws);
        let cfg = state.config.read().await;
        cfg.find_workspace(base_ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| base_ws.to_string())
    };
    if !canonical_ws.is_empty() {
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }

    let summary = arg_str(args, "summary")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            let first_line = content
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let cleaned = first_line.trim_start_matches('#').trim();
            let mut s = String::new();
            for ch in cleaned.chars().take(72) {
                s.push(ch);
            }
            if cleaned.chars().count() > 72 {
                s.push_str("...");
            }
            s
        });

    let session_key = arg_str(args, "session_key")
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let source_agent = arg_str(args, "source_agent")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| client.token_name.clone());

    let restatement = arg_str(args, "restatement").map(str::trim).unwrap_or("");
    let questions = arg_str(args, "questions").map(str::trim).unwrap_or("");
    let archived_content = if !restatement.is_empty() || !questions.is_empty() {
        let mut composed = format!("### 原用户的话\n\n{}", content.trim());
        if !restatement.is_empty() {
            composed.push_str(&format!("\n\n### AI 复述理解\n\n{}", restatement));
        }
        if !questions.is_empty() {
            composed.push_str(&format!("\n\n### 追问 / 拷问澄清\n\n{}", questions));
        }
        composed
    } else {
        content.to_string()
    };

    let mut requested_task_mode = crate::tasks::AgentTaskMode::parse_opt(arg_str(args, "task_mode"))?;
    let mut explicit_task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    // On `agent_output`, if the caller didn't repeat `task_mode` / `task_id`, inherit the
    // resolved link from the matching `user_input` row in SQLite so `log_only` stays skipped
    // and cross-session `continue_task` merges update the exact original task.
    if direction == "agent_output" && !canonical_ws.is_empty() && !session_key.is_empty() {
        if let Ok(Some((prev_mode, prev_tid))) =
            state.db.find_session_task_link(&canonical_ws, &session_key)
        {
            if arg_str(args, "task_mode").is_none() {
                if let Ok(parsed) = crate::tasks::AgentTaskMode::parse_opt(Some(&prev_mode)) {
                    requested_task_mode = parsed;
                }
            }
            if explicit_task_id.is_none() && !prev_tid.is_empty() {
                explicit_task_id = Some(prev_tid);
            }
        }
    }

    // Mirror remote agent requests into the workspace's Tasks board according to 3-tier routing
    // (`new_task` | `continue_task` | `log_only` | `auto`), while ALWAYS archiving the full
    // conversation in SQLite below.
    let mut linked_task_id: Option<String> = None;
    let mut applied_task_mode = match requested_task_mode {
        crate::tasks::AgentTaskMode::LogOnly => "log_only",
        crate::tasks::AgentTaskMode::ContinueTask => "continue_task",
        crate::tasks::AgentTaskMode::NewTask => "new_task",
        crate::tasks::AgentTaskMode::Auto => "auto",
    };
    if !canonical_ws.is_empty() {
        let ws_root_rw = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&canonical_ws)
                .filter(|w| matches!(w.permission, crate::config::WorkspacePermission::Rw))
                .map(|w| std::path::PathBuf::from(&w.path))
        };
        if let Some(root) = ws_root_rw {
            if let Ok(outcome) = crate::tasks::upsert_remote_agent_task_with_mode(
                &root,
                &source_agent,
                &session_key,
                direction,
                &summary,
                &archived_content,
                content,
                requested_task_mode,
                explicit_task_id.as_deref(),
            ) {
                applied_task_mode = outcome.applied_mode;
                linked_task_id = outcome.task.map(|t| t.id);
            }
        }
    }

    let rec = state.db.insert_agent_conversation_with_task(
        &canonical_ws,
        &source_agent,
        &client.token_name,
        &session_key,
        direction,
        &summary,
        &archived_content,
        applied_task_mode,
        linked_task_id.as_deref().unwrap_or(""),
    )?;

    Ok(serde_json::to_string_pretty(&json!({
        "saved": true,
        "id": rec.id,
        "timestamp": rec.timestamp,
        "workspace": rec.workspace,
        "direction": rec.direction,
        "session_key": rec.session_key,
        "summary": rec.summary,
        "task_mode": applied_task_mode,
        "task_id": linked_task_id,
    }))?)
}

async fn tool_model_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let magpie_cfg = state.config.read().await.magpie.clone();
    if !magpie_cfg.enabled {
        return Err(anyhow!(
            "Magpie 网关未启用。请在 Web 管理台「系统设置 → Magpie 网关」中开启并配置网关地址。"
        ));
    }
    let query = arg_str(args, "query")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let mut models = crate::magpie::list_models(&magpie_cfg).await?;
    if let Some(q) = query {
        models.retain(|m| {
            m.id.to_lowercase().contains(&q)
                || m.display_name.to_lowercase().contains(&q)
                || m.magpie_label.to_lowercase().contains(&q)
                || m.owned_by.to_lowercase().contains(&q)
        });
    }
    let items: Vec<Value> = models
        .into_iter()
        .map(|m| {
            let cooldown = state.cooldowns.check_model(&magpie_cfg.base_url, &m.id);
            json!({
                "id": m.id,
                "display_name": m.display_name,
                "label": m.magpie_label,
                "owned_by": m.owned_by,
                "context_length": m.context_length,
                "max_output_tokens": m.max_output_tokens,
                "reasoning": m.reasoning,
                "pricing": m.pricing,
                "cooldown": cooldown,
            })
        })
        .collect();
    let active_cooldowns = state.cooldowns.list_active();
    Ok(serde_json::to_string_pretty(&json!({
        "default_model": magpie_cfg.default_model,
        "count": items.len(),
        "active_cooldowns": active_cooldowns,
        "models": items,
    }))?)
}

async fn tool_session_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let raw_ws = arg_str(args, "workspace").unwrap_or("").trim();
    let canonical_ws = if raw_ws.is_empty() {
        None
    } else {
        let cfg = state.config.read().await;
        Some(
            cfg.find_workspace(raw_ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| raw_ws.to_string()),
        )
    };
    let query = arg_str(args, "query");
    let with_cache = args
        .get("with_cache")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let sessions = state.db.list_mcp_sessions(
        canonical_ws.as_deref(),
        query,
        None,
        with_cache,
        "recent",
        limit,
    )?;
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "sessions[{}]{{session_key|workspace|convs|mcp_calls|tokens|usd}}:",
            sessions.len()
        )];
        for s in &sessions {
            lines.push(format!(
                "{}|{}|{}|{}|{}|{:.4}",
                s.session_key,
                s.workspace,
                s.conversation_count,
                s.mcp_tool_calls,
                s.totals.no_cache_tokens,
                s.totals.cost_usd
            ));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&json!({
        "count": sessions.len(),
        "sessions": sessions,
    }))?)
}

async fn tool_model_ask(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;

    let magpie_cfg = state.config.read().await.magpie.clone();
    if !magpie_cfg.enabled {
        return Err(anyhow!(
            "Magpie 网关未启用。请在 Web 管理台「系统设置 → Magpie 网关」中开启并配置网关地址。"
        ));
    }

    let continuation_id_arg = arg_str(args, "continuation_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let lock_key = continuation_id_arg
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("th_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));
    let thread_mutex = state.thread_lock(&lock_key);
    let _thread_guard = thread_mutex.lock().await;

    let existing_thread = if let Some(cid) = continuation_id_arg {
        state.db.get_orchestrator_thread(cid)?
    } else {
        None
    };

    let raw_ws = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            existing_thread
                .as_ref()
                .map(|t| t.workspace.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    let canonical_ws = if raw_ws.is_empty() {
        String::new()
    } else {
        let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(&raw_ws);
        let cfg = state.config.read().await;
        let name = cfg
            .find_workspace(base_ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| base_ws.to_string());
        drop(cfg);
        check_workspace_access(&client.allowed_workspaces, &name)?;
        name
    };

    let model = arg_str(args, "model")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.model.clone()))
        .or_else(|| {
            let d = magpie_cfg.default_model.trim();
            if d.is_empty() {
                None
            } else {
                Some(d.to_string())
            }
        })
        .ok_or_else(|| {
            anyhow!("未指定 model，且未配置 Magpie 默认模型。请先调用 model_list 选择模型或配置 default_model。")
        })?;

    if !magpie_cfg.is_model_allowed(&model) {
        return Err(anyhow!(
            "模型 '{}' 不在 Magpie 允许白名单中，请检查系统设置。",
            model
        ));
    }

    if let Some(cd) = state.cooldowns.check_model(&magpie_cfg.base_url, &model) {
        return Err(anyhow!(
            "MODEL_COOLDOWN ({:?}): '{}' 处于冷却期（剩余 {}s，原因：{}），请稍后重试或切换其他模型。",
            cd.scope,
            model,
            cd.remaining_secs,
            cd.reason
        ));
    }

    let role = arg_str(args, "role")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.role.clone()))
        .unwrap_or_else(|| "worker".to_string());

    let session_key = arg_str(args, "session_key")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| existing_thread.as_ref().map(|t| t.session_key.clone()))
        .unwrap_or_else(|| format!("sess_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));

    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            existing_thread
                .as_ref()
                .map(|t| t.task_id.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    // Circuit breaker: enforce max_turns_per_session & max_tokens_per_session
    let (used_turns, used_tokens) = state.db.get_session_budget_usage(&session_key)?;
    if magpie_cfg.max_turns_per_session > 0 && used_turns >= magpie_cfg.max_turns_per_session {
        return Err(anyhow!(
            "会话 '{}' 已达到单会话最大调度次数上限 ({} 次)，触发预算熔断。",
            session_key,
            magpie_cfg.max_turns_per_session
        ));
    }
    if magpie_cfg.max_tokens_per_session > 0 && used_tokens >= magpie_cfg.max_tokens_per_session {
        return Err(anyhow!(
            "会话 '{}' 已达到单会话 Token 上限 ({} tokens)，触发预算熔断。",
            session_key,
            magpie_cfg.max_tokens_per_session
        ));
    }

    let thread_id = existing_thread
        .as_ref()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| lock_key.clone());

    let magpie_session = existing_thread
        .as_ref()
        .map(|t| t.magpie_session.clone())
        .unwrap_or_else(|| {
            crate::magpie::build_magpie_session_header(&canonical_ws, &session_key, &role)
        });

    // Build messages array (continuing persisted thread history if continuation_id was found)
    let mut messages: Vec<Value> = existing_thread
        .as_ref()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t.messages_json).ok())
        .unwrap_or_default();

    if messages.is_empty() {
        if let Some(sys) = arg_str(args, "system_prompt")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            messages.push(json!({ "role": "system", "content": sys }));
        }
    }

    // Optional local workspace file context injection (PAL MCP pattern to bypass MCP payload limits)
    let mut attached_files_text = String::new();
    let mut attached_file_names: Vec<String> = Vec::new();
    if let Some(file_arr) = args.get("files").and_then(Value::as_array) {
        if !file_arr.is_empty() {
            if raw_ws.is_empty() {
                return Err(anyhow!("使用 files 参数附带本地文件时必须指定 workspace"));
            }
            const MAX_TOTAL_ATTACH_BYTES: usize = 256 * 1024;
            let mut total_bytes = 0usize;
            for item in file_arr {
                let Some(rel) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let resolved = {
                    let cfg = state.config.read().await;
                    resolve_workspace_path(&cfg, &raw_ws, rel, false)?
                };
                let content = tokio::fs::read_to_string(&resolved.abs_path)
                    .await
                    .map_err(|e| anyhow!("读取附件文件 '{}' 失败: {}", rel, e))?;
                if total_bytes + content.len() > MAX_TOTAL_ATTACH_BYTES {
                    return Err(anyhow!(
                        "附带文件总大小超过 256KB 上限，请精简 files 列表"
                    ));
                }
                total_bytes += content.len();
                attached_file_names.push(rel.to_string());
                attached_files_text.push_str(&format!(
                    "\n\n--- FILE: {} ---\n{}\n--- END FILE: {} ---",
                    rel, content, rel
                ));
            }
        }
    }

    let user_content = if attached_files_text.is_empty() {
        prompt.to_string()
    } else {
        format!("{}{}", prompt, attached_files_text)
    };
    messages.push(json!({ "role": "user", "content": user_content }));

    // Use 5-minute cached Magpie /v1/models list to avoid an extra HTTP round-trip per call
    let cached_models = state.get_magpie_models_cached(&magpie_cfg).await;
    let initial_pricing = cached_models
        .iter()
        .find(|m| m.id == model)
        .and_then(|m| m.pricing.clone());

    let temperature = args.get("temperature").and_then(Value::as_f64);
    let max_tokens = args.get("max_tokens").and_then(Value::as_u64);
    let reasoning_effort = arg_str(args, "reasoning_effort");
    let cancel_rx = state.magpie_cancel_tx.subscribe();

    let now_iso = chrono::Utc::now().to_rfc3339();
    let call_started = std::time::Instant::now();
    let prompt_preview: String = prompt.chars().take(160).collect();
    let call_res = crate::magpie::chat_completion(
        &magpie_cfg,
        &model,
        &magpie_session,
        &messages,
        temperature,
        max_tokens,
        reasoning_effort,
        initial_pricing.as_ref(),
        cancel_rx,
    )
    .await;

    match call_res {
        Ok(mut res) => {
            state.cooldowns.record_success(&magpie_cfg.base_url, &model);
            // Re-evaluate cost_usd using resolved_model pricing first (important for auto/* routing groups)
            if let Some(resolved_pricing) = cached_models
                .iter()
                .find(|m| m.id == res.resolved_model)
                .or_else(|| cached_models.iter().find(|m| m.id == model))
                .and_then(|m| m.pricing.as_ref())
            {
                res.cost_usd = crate::magpie::estimate_cost_usd(&res.usage, Some(resolved_pricing));
            }
            messages.push(json!({ "role": "assistant", "content": res.content }));
            let created_at = existing_thread
                .as_ref()
                .map(|t| t.created_at.clone())
                .unwrap_or_else(|| now_iso.clone());
            let title = existing_thread
                .as_ref()
                .map(|t| t.title.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| prompt.lines().next().unwrap_or(prompt).chars().take(80).collect());
            let next_turns = existing_thread.as_ref().map(|t| t.turn_count).unwrap_or(0) + 1;

            let thread_rec = crate::db::OrchestratorThreadRecord {
                id: thread_id.clone(),
                session_key: session_key.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                role: role.clone(),
                model: res.resolved_model.clone(),
                title,
                messages_json: serde_json::to_string(&messages).unwrap_or_else(|_| "[]".to_string()),
                turn_count: next_turns,
                created_at,
                updated_at: chrono::Utc::now().to_rfc3339(),
            };
            state.db.upsert_orchestrator_thread(&thread_rec)?;

            let response_preview: String = res.content.chars().take(200).collect();
            let call_rec = crate::db::OrchestratorCallRecord {
                id: 0,
                timestamp: chrono::Utc::now().to_rfc3339(),
                session_key: session_key.clone(),
                thread_id: thread_id.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                source_agent: client.token_name.clone(),
                role: role.clone(),
                model: res.resolved_model.clone(),
                provider: res.provider.clone(),
                input_tokens: res.usage.input_tokens,
                output_tokens: res.usage.output_tokens,
                cache_read: res.usage.cache_read,
                cache_write: res.usage.cache_write,
                cache_write_1h: res.usage.cache_write_1h,
                reasoning_tokens: res.usage.reasoning_tokens,
                cache_unknown: res.usage.cache_unknown,
                cost_usd: res.cost_usd,
                duration_ms: res.duration_ms,
                status: "ok".to_string(),
                error_message: None,
                prompt_preview,
                response_preview,
                hit_rate: res.usage.hit_rate(),
                all_tokens: res.usage.all_tokens(),
                no_cache_tokens: res.usage.input_tokens.saturating_add(res.usage.output_tokens),
            };
            let call_id = state.db.insert_orchestrator_call(&call_rec)?;

            Ok(serde_json::to_string_pretty(&json!({
                "ok": true,
                "call_id": call_id,
                "session_key": session_key,
                "continuation_id": thread_id,
                "magpie_session": magpie_session,
                "model": res.resolved_model,
                "provider": res.provider,
                "role": role,
                "turn": next_turns,
                "attached_files": attached_file_names,
                "duration_ms": res.duration_ms,
                "usage": {
                    "input_tokens": res.usage.input_tokens,
                    "output_tokens": res.usage.output_tokens,
                    "cache_read": res.usage.cache_read,
                    "cache_write": res.usage.cache_write,
                    "cache_write_1h": res.usage.cache_write_1h,
                    "reasoning_tokens": res.usage.reasoning_tokens,
                    "all_tokens": res.usage.all_tokens(),
                    "cache_unknown": res.usage.cache_unknown,
                    "hit_rate": res.usage.hit_rate(),
                    "cost_usd": res.cost_usd,
                },
                "content": res.content,
                "reasoning_content": res.reasoning_content,
            }))?)
        }
        Err(e) => {
            let err_msg = e.to_string();
            // Detect HTTP status code in Magpie error message and record tiered cooldown
            for code in [401u16, 403, 429, 503, 529] {
                if err_msg.contains(&format!("HTTP {}", code))
                    || err_msg.contains(&format!("status {}", code))
                    || err_msg.contains(&format!("({})", code))
                {
                    state
                        .cooldowns
                        .record_http_error(&magpie_cfg.base_url, &model, code, &err_msg);
                    break;
                }
            }
            let status_str = if err_msg.starts_with("aborted:") {
                "aborted"
            } else {
                "error"
            };
            let err_rec = crate::db::OrchestratorCallRecord {
                id: 0,
                timestamp: chrono::Utc::now().to_rfc3339(),
                session_key: session_key.clone(),
                thread_id: thread_id.clone(),
                magpie_session: magpie_session.clone(),
                workspace: canonical_ws.clone(),
                task_id: task_id.clone(),
                source_agent: client.token_name.clone(),
                role: role.clone(),
                model: model.clone(),
                provider: model
                    .split_once('/')
                    .map(|(p, _)| p.to_string())
                    .unwrap_or_else(|| "magpie".to_string()),
                input_tokens: 0,
                output_tokens: 0,
                cache_read: 0,
                cache_write: 0,
                cache_write_1h: 0,
                reasoning_tokens: 0,
                cache_unknown: true,
                cost_usd: 0.0,
                duration_ms: call_started.elapsed().as_millis() as i64,
                status: status_str.to_string(),
                error_message: Some(err_msg.clone()),
                prompt_preview,
                response_preview: String::new(),
                hit_rate: None,
                all_tokens: 0,
                no_cache_tokens: 0,
            };
            let _ = state.db.insert_orchestrator_call(&err_rec);
            Err(e)
        }
    }
}

/// Infer the active task ID for automatic file-change attribution.
/// Prefers explicit `workspace@T-xxx` worktree suffix; otherwise falls back to the
/// most recently updated `in_progress` task in the workspace.
async fn infer_active_task_id(state: &Arc<AppState>, raw_ws: &str, canonical_ws: &str) -> String {
    if let Some((_, suffix)) = raw_ws.split_once('@') {
        let trimmed = suffix.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let root = {
        let cfg = state.config.read().await;
        cfg.find_workspace(canonical_ws)
            .map(|w| std::path::PathBuf::from(&w.path))
    };
    if let Some(root) = root {
        crate::tasks::find_active_in_progress_task_id(&root).unwrap_or_default()
    } else {
        String::new()
    }
}

async fn tool_task_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let status = arg_str(args, "status");
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
    let tasks = crate::tasks::list_workspace_tasks(&resolved.abs_path, status)?;
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "tasks[{}]{{id|status|priority|type|title}}:",
            tasks.len()
        )];
        for t in &tasks {
            lines.push(format!(
                "{}|{}|{}|{}|{}",
                t.id, t.status, t.priority, t.task_type, t.title
            ));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&json!({
        "workspace": resolved.workspace_name,
        "dir": crate::tasks::TASKS_REL_DIR,
        "count": tasks.len(),
        "tasks": tasks,
    }))?)
}

async fn tool_task_get(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
    let task = crate::tasks::get_workspace_task(&resolved.abs_path, task_id)?;
    Ok(serde_json::to_string_pretty(&task)?)
}

async fn tool_task_create(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let title = arg_str(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'title' is required"))?;
    let priority = arg_str(args, "priority");
    let task_type = arg_str(args, "task_type");
    let body = arg_str(args, "body");
    let branch = arg_str(args, "branch");
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", true)?;
    let mut task = crate::tasks::create_workspace_task(
        &resolved.abs_path,
        title,
        priority,
        body,
        branch,
    )?;
    if let Some(tt) = task_type.map(str::trim).filter(|s| !s.is_empty()) {
        task = crate::tasks::update_workspace_task(
            &resolved.abs_path,
            &task.id,
            crate::tasks::TaskUpdatePatch {
                task_type: Some(tt.to_string()),
                ..Default::default()
            },
        )?;
    }
    Ok(serde_json::to_string_pretty(&task)?)
}

async fn tool_task_update(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, ws, ".", true)?;
    let patch = crate::tasks::TaskUpdatePatch {
        title: arg_str(args, "title").map(ToString::to_string),
        status: arg_str(args, "status").map(ToString::to_string),
        priority: arg_str(args, "priority").map(ToString::to_string),
        task_type: arg_str(args, "task_type").map(ToString::to_string),
        branch: arg_str(args, "branch").map(ToString::to_string),
        worktree_path: None,
        body: arg_str(args, "body").map(ToString::to_string),
        progress_note: arg_str(args, "progress_note").map(ToString::to_string),
        verification_status: arg_str(args, "verification_status").map(ToString::to_string),
        verification_command: arg_str(args, "verification_command").map(ToString::to_string),
        verification_summary: arg_str(args, "verification_summary").map(ToString::to_string),
        actor: Some(format!("ai:{}", token_name)),
    };
    let task = crate::tasks::update_workspace_task(&resolved.abs_path, task_id, patch)?;
    Ok(serde_json::to_string_pretty(&task)?)
}

async fn tool_worktree_list(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", false)?;
    let report = crate::worktree::inspect_workspace_concurrency(&resolved.abs_path)?;
    Ok(serde_json::to_string_pretty(&json!({
        "workspace": resolved.workspace_name,
        "is_git_repo": report.is_git_repo,
        "main_branch": report.main_branch,
        "main_dirty": report.main_dirty,
        "main_dirty_files": report.main_dirty_files,
        "main_in_merge_or_rebase": report.main_in_merge_or_rebase,
        "active_in_progress_tasks": report.active_in_progress_tasks,
        "stale_in_progress_tasks": report.stale_in_progress_tasks,
        "recommended_mode": report.recommended_mode,
        "reason": report.reason,
        "worktrees": report.worktrees,
    }))?)
}

async fn tool_worktree_create(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let branch_opt = arg_str(args, "branch");
    let base_ref_opt = arg_str(args, "base_ref");

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let (wt_path, branch) = crate::worktree::create_task_worktree(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
        branch_opt,
        base_ref_opt,
    )?;
    let wt_display = crate::config::normalize_display_path(&wt_path.to_string_lossy());
    let wt_ws = format!("{}@{}", resolved.workspace_name, task_id);

    // Best-effort sync task .md metadata if task file exists
    let _ = crate::tasks::update_workspace_task(
        &resolved.abs_path,
        task_id,
        crate::tasks::TaskUpdatePatch {
            branch: Some(branch.clone()),
            worktree_path: Some(wt_display.clone()),
            progress_note: Some(format!(
                "已创建隔离 Worktree（分支 `{}`，工作区 `{}`）",
                branch, wt_ws
            )),
            actor: Some(format!("ai:{}", token_name)),
            ..Default::default()
        },
    );

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "task_id": task_id,
        "branch": branch,
        "worktree_path": wt_display,
        "worktree_workspace": wt_ws,
        "hint": format!("Pass workspace='{}' to fs_* / shell_exec tools to work inside this isolated branch.", wt_ws),
    }))?)
}

async fn tool_worktree_remove(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let force = arg_bool(args, "force").unwrap_or(false);
    let delete_branch = arg_bool(args, "delete_branch").unwrap_or(false);

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let wt_dir = crate::worktree::compute_task_worktree_dir(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
    )?;
    let branch_to_del = if delete_branch {
        crate::tasks::get_workspace_task(&resolved.abs_path, task_id)
            .ok()
            .map(|t| t.branch)
            .filter(|b| !b.is_empty())
            .or_else(|| Some(format!("task/{}", task_id)))
    } else {
        None
    };

    crate::worktree::remove_task_worktree(
        &resolved.abs_path,
        &wt_dir,
        force,
        branch_to_del.as_deref(),
    )?;

    let _ = crate::tasks::update_workspace_task(
        &resolved.abs_path,
        task_id,
        crate::tasks::TaskUpdatePatch {
            worktree_path: Some(String::new()),
            progress_note: Some("已清理任务隔离 Worktree".to_string()),
            actor: Some(format!("ai:{}", token_name)),
            ..Default::default()
        },
    );

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "removed_task_id": task_id,
        "deleted_branch": branch_to_del,
    }))?)
}

async fn tool_worktree_finish(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let base_ws = ws.split_once('@').map(|(b, _)| b).unwrap_or(ws);
    let task_id = arg_str(args, "task_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: 'task_id' is required"))?;
    let commit_message = arg_str(args, "commit_message");
    let auto_merge = arg_bool(args, "auto_merge").unwrap_or(true);
    let verification_status = match arg_str(args, "verification_status")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(crate::tasks::normalize_verification_status(raw)?),
        None => None,
    };
    let verification_command = arg_str(args, "verification_command").map(ToString::to_string);

    let cfg = state.config.read().await;
    let resolved = resolve_workspace_path(&cfg, base_ws, ".", true)?;
    let outcome = crate::worktree::finish_task_worktree(
        &resolved.abs_path,
        &resolved.workspace_name,
        task_id,
        commit_message,
        auto_merge,
    )?;

    let patch = crate::tasks::TaskUpdatePatch {
        worktree_path: if outcome.cleaned { Some(String::new()) } else { None },
        branch: if outcome.cleaned { Some(String::new()) } else { None },
        progress_note: Some(outcome.detail.clone()),
        verification_status: verification_status.clone(),
        verification_command: verification_command.clone(),
        actor: Some(format!("ai:{}", token_name)),
        ..Default::default()
    };
    let updated_task = crate::tasks::update_workspace_task(&resolved.abs_path, task_id, patch).ok();
    let effective_verify = updated_task
        .as_ref()
        .map(|t| t.verification_status.as_str())
        .filter(|s| !s.is_empty())
        .or(verification_status.as_deref())
        .unwrap_or("unproven");

    let mut out_val = serde_json::to_value(&outcome)?;
    if let Some(obj) = out_val.as_object_mut() {
        obj.insert("verification_status".to_string(), json!(effective_verify));
        if let Some(cmd) = updated_task
            .as_ref()
            .map(|t| t.verification_command.as_str())
            .filter(|s| !s.is_empty())
            .or(verification_command.as_deref())
        {
            obj.insert("verification_command".to_string(), json!(cmd));
        }
    }
    Ok(serde_json::to_string_pretty(&out_val)?)
}

async fn tool_workspace_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
) -> Result<String> {
    let cfg = state.config.read().await;
    let items: Vec<Value> = cfg
        .workspaces
        .iter()
        .filter(|ws| {
            client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name)
        })
        .map(|ws| {
            json!({
                "name": ws.name,
                "aliases": ws.aliases,
                "description": ws.description,
                "permission": ws.permission,
                "path": ws.path,
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "global_mode": cfg.security.mode,
        "workspaces": items,
        "usage_hint": "Pass the workspace `name` (or any of its `aliases`) as the `workspace` parameter in fs_*, sys_log_tail, shell_exec, and proc_start tools."
    }))?)
}

async fn tool_fs_tree(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let max_depth = arg_u64(args, "max_depth").unwrap_or(3).clamp(1, 10) as usize;
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    if !resolved.abs_path.is_dir() {
        bail!("path '{}' is not a directory", rel);
    }

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&resolved.abs_path);
        builder
            .max_depth(Some(max_depth))
            .hidden(false)
            .git_ignore(true)
            .add_custom_ignore_filename(".mcpignore");

        let mut budget = crate::fs_budget::FsWalkBudget::default_budget(None);
        let mut lines = Vec::new();
        for entry in builder.build().flatten() {
            let p = entry.path();
            if p == resolved.abs_path {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if !budget.record_entry(is_dir) {
                let reason = budget
                    .truncate_reason()
                    .map(|r| r.as_str())
                    .unwrap_or("budget_exceeded");
                lines.push(format!(
                    "... [walk budget truncated: reason={}, scanned_entries={}, scanned_dirs={}]",
                    reason,
                    budget.scanned_entries(),
                    budget.scanned_dirs()
                ));
                break;
            }
            if is_mcpignored(&resolved.root, p, is_dir) {
                continue;
            }
            let rel_display = p
                .strip_prefix(&resolved.abs_path)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            if is_dir {
                lines.push(format!("{}/", rel_display));
            } else {
                lines.push(rel_display);
            }
            if lines.len() >= 1000 {
                lines.push("... [tree entry limit reached: 1000]".to_string());
                break;
            }
        }
        lines.sort();
        Ok(lines.join("\n"))
    })
    .await?
}

async fn tool_fs_read(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    const MAX_INLINE_IMAGE_BYTES: usize = 5 * 1024 * 1024;
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let tail_lines = arg_u64(args, "tail_lines").map(|v| v.clamp(1, 2000) as usize);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let bytes = tokio::fs::read(&resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    // 1. Magic-byte multimodal image detection (PNG / JPEG / GIF / WebP)
    if let Some(mime) = detect_image_mime_strict(&bytes) {
        if bytes.len() <= MAX_INLINE_IMAGE_BYTES {
            let b64 = STANDARD.encode(&bytes);
            return Ok(vec![
                Content::image(b64, mime),
                Content::text(format!(
                    "Image '{}' ({}, {} bytes; auto-detected by magic bytes)",
                    resolved.rel_path,
                    mime,
                    bytes.len()
                )),
            ]);
        } else {
            return Ok(vec![Content::text(format!(
                "Binary image '{}' ({}, {} bytes) exceeds 5MB inline limit.",
                resolved.rel_path,
                mime,
                bytes.len()
            ))]);
        }
    }

    // 2. Non-UTF8 or NUL-containing binary file guard (avoid dumping garbage to Gemini)
    let sample_len = bytes.len().min(8192);
    let has_nul = bytes[..sample_len].contains(&0);
    let content = match String::from_utf8(bytes) {
        Ok(text) if !has_nul => text,
        Ok(text) => {
            let size = text.len();
            let mime = mime_guess::from_path(&resolved.abs_path)
                .first_or_octet_stream()
                .to_string();
            return Ok(vec![Content::text(format!(
                "Binary file '{}' ({}, {} bytes) is not readable as UTF-8 text.",
                resolved.rel_path, mime, size
            ))]);
        }
        Err(e) => {
            let raw = e.into_bytes();
            let mime = mime_guess::from_path(&resolved.abs_path)
                .first_or_octet_stream()
                .to_string();
            let magic_hex: String = raw
                .iter()
                .take(12)
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(vec![Content::text(format!(
                "Binary file '{}' ({}, {} bytes, magic=[{}]) is not readable as UTF-8 text.",
                resolved.rel_path,
                mime,
                raw.len(),
                magic_hex
            ))]);
        }
    };

    let max_bytes = state.config.read().await.security.max_output_bytes;
    let all_lines: Vec<&str> = content.lines().collect();
    let total = all_lines.len();
    let (start_idx, end_idx) = if let Some(tail) = tail_lines {
        (total.saturating_sub(tail), total)
    } else if let Some(neg) = args.get("start_line").and_then(|v| v.as_i64()).filter(|n| *n < 0) {
        let tail = neg.unsigned_abs().clamp(1, 2000) as usize;
        (total.saturating_sub(tail), total)
    } else {
        let start_line = arg_u64(args, "start_line").unwrap_or(1).max(1) as usize;
        let end_line = arg_u64(args, "end_line")
            .unwrap_or((start_line + 199) as u64)
            .max(start_line as u64) as usize;
        ((start_line - 1).min(total), end_line.min(total))
    };

    let mut out = format!(
        "# {} (lines {}-{} of {})\n",
        resolved.rel_path,
        if total == 0 { 0 } else { start_idx + 1 },
        end_idx,
        total
    );
    for (i, line) in all_lines[start_idx..end_idx].iter().enumerate() {
        out.push_str(&format!("{:>5} | {}\n", start_idx + i + 1, line));
    }
    Ok(vec![Content::text(truncate_output(out, max_bytes))])
}

async fn tool_fs_read_batch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
    max_bytes: usize,
) -> Result<String> {
    let ws = workspace_arg(args);
    let paths_val = args
        .get("paths")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'paths'"))?;
    if paths_val.is_empty() {
        bail!("'paths' must contain at least 1 file path");
    }
    if paths_val.len() > 10 {
        bail!("BATCH_LIMIT_EXCEEDED: 'paths' supports at most 10 files per call (got {})", paths_val.len());
    }
    let max_lines = arg_u64(args, "max_lines_per_file").unwrap_or(200).clamp(1, 2000) as usize;

    let mut out = String::new();
    for item in paths_val {
        let Some(rel) = item.as_str() else {
            continue;
        };
        let resolved = {
            let cfg = state.config.read().await;
            resolve_workspace_path(&cfg, ws, rel, false)
        };
        match resolved {
            Ok(res) => match tokio::fs::read_to_string(&res.abs_path).await {
                Ok(content) => {
                    state.mark_file_read(token_name, &res.abs_path).await;
                    let lines: Vec<&str> = content.lines().collect();
                    let total = lines.len();
                    let take_n = total.min(max_lines);
                    out.push_str(&format!(
                        "=== {} (lines 1-{} of {}) ===\n",
                        res.rel_path, take_n, total
                    ));
                    for (i, line) in lines[..take_n].iter().enumerate() {
                        out.push_str(&format!("{:>5} | {}\n", i + 1, line));
                    }
                    if total > take_n {
                        out.push_str(&format!("... ({} more lines omitted)\n", total - take_n));
                    }
                    out.push('\n');
                }
                Err(e) => {
                    out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", rel, e));
                }
            },
            Err(e) => {
                out.push_str(&format!("=== {} [ERROR: {}] ===\n\n", rel, e));
            }
        }
        if out.len() >= max_bytes {
            break;
        }
    }
    Ok(out)
}

async fn tool_fs_read_image(state: &Arc<AppState>, args: &JsonObject) -> Result<Vec<Content>> {
    const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let meta = tokio::fs::metadata(&resolved.abs_path).await?;
    if !meta.is_file() {
        bail!("'{}' is not a file", resolved.rel_path);
    }
    if meta.len() > MAX_IMAGE_BYTES {
        bail!(
            "IMAGE_TOO_LARGE: '{}' is {} bytes (limit is 5MB)",
            resolved.rel_path,
            meta.len()
        );
    }
    let bytes = tokio::fs::read(&resolved.abs_path).await?;
    let mime = detect_image_mime(&resolved.abs_path, &bytes)
        .ok_or_else(|| anyhow!("UNSUPPORTED_IMAGE: only PNG, JPEG, WebP, and GIF images are supported"))?;
    let info = crate::transfer::inspect_image_metadata(&bytes, mime);
    let b64 = STANDARD.encode(&bytes);
    let meta_json = serde_json::to_string_pretty(&json!({
        "path": resolved.rel_path,
        "workspace": resolved.workspace_name,
        "mime": info.mime,
        "format": info.format,
        "width": info.width,
        "height": info.height,
        "color_mode": info.color_mode,
        "size_bytes": info.size_bytes,
        "sha256": info.sha256,
    }))?;
    Ok(vec![
        Content::image(b64, mime),
        Content::text(meta_json),
    ])
}

async fn tool_fs_create_transfer_url(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let mode_str = arg_str(args, "mode")
        .ok_or_else(|| anyhow!("missing required parameter 'mode' ('download' or 'upload')"))?
        .trim()
        .to_ascii_lowercase();
    let mode = match mode_str.as_str() {
        "download" => crate::transfer::TransferMode::Download,
        "upload" => crate::transfer::TransferMode::Upload,
        other => bail!("INVALID_ARGS: mode must be 'download' or 'upload' (got '{}')", other),
    };

    let (transfer_cfg, resolved) = {
        let cfg = state.config.read().await;
        if !cfg.transfer.enabled {
            bail!("TRANSFER_DISABLED: presigned transfer URLs are disabled in server config");
        }
        if mode == crate::transfer::TransferMode::Upload {
            if cfg.security.mode == crate::config::SecurityMode::Readonly {
                bail!("READONLY_MODE: upload transfer URLs are blocked in global readonly mode");
            }
            if !cfg.is_tool_enabled_for_policy(&client.policy_id, "fs_write") {
                bail!(
                    "POLICY_DENIED: policy '{}' does not permit write/upload operations",
                    client.policy_id
                );
            }
        }
        let require_write = mode == crate::transfer::TransferMode::Upload;
        let res = resolve_workspace_path(&cfg, ws, rel, require_write)?;
        (cfg.transfer.clone(), res)
    };

    if mode == crate::transfer::TransferMode::Download {
        let meta = tokio::fs::metadata(&resolved.abs_path)
            .await
            .map_err(|_| anyhow!("NOT_FOUND: '{}' does not exist", resolved.rel_path))?;
        if !meta.is_file() {
            bail!("INVALID_PATH: '{}' is not a regular file", resolved.rel_path);
        }
    }

    let ttl_secs = arg_u64(args, "ttl_secs")
        .unwrap_or(transfer_cfg.default_ttl_secs)
        .clamp(30, 900);
    let max_uses = arg_u64(args, "max_uses").unwrap_or(1).clamp(1, 10) as u32;
    let server_max_upload = transfer_cfg
        .max_upload_bytes
        .clamp(1024 * 1024, 500 * 1024 * 1024);
    let max_bytes = arg_u64(args, "max_bytes")
        .map(|n| n.clamp(1, server_max_upload))
        .unwrap_or(server_max_upload);
    let expected_sha256 = arg_str(args, "expected_sha256")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref sha) = expected_sha256 {
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("INVALID_ARGS: expected_sha256 must be a 64-character hex string");
        }
    }
    let allowed_extensions: Vec<String> = args
        .get("allowed_extensions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    if mode == crate::transfer::TransferMode::Upload {
        if !allowed_extensions.is_empty() {
            let norm_exts: Vec<String> = allowed_extensions
                .iter()
                .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect();
            let target_ext = resolved
                .abs_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !norm_exts.is_empty() && !norm_exts.iter().any(|e| e == &target_ext) {
                bail!(
                    "EXTENSION_NOT_ALLOWED: target path '{}' has extension '.{}' not in allowed_extensions {:?}",
                    resolved.rel_path,
                    target_ext,
                    norm_exts
                );
            }
        }
        if resolved.abs_path.exists() && !overwrite {
            bail!(
                "FILE_EXISTS: '{}' already exists and overwrite=false",
                resolved.rel_path
            );
        }
    }

    let (ticket, sig) = state.transfer.issue_ticket(crate::transfer::IssueTicketParams {
        mode,
        workspace: resolved.workspace_name.clone(),
        rel_path: resolved.rel_path.clone(),
        token_name: client.token_name.clone(),
        ttl_secs,
        max_uses,
        max_bytes,
        expected_sha256,
        allowed_extensions,
        overwrite,
    });

    let base_url = crate::transfer::resolve_transfer_base_url(state).await;
    let endpoint = match mode {
        crate::transfer::TransferMode::Download => "download",
        crate::transfer::TransferMode::Upload => "upload",
    };
    let url = format!(
        "{}/api/transfer/{}?nonce={}&exp={}&sig={}",
        base_url, endpoint, ticket.nonce, ticket.exp, sig
    );

    let method = match mode {
        crate::transfer::TransferMode::Download => "GET",
        crate::transfer::TransferMode::Upload => "PUT (or POST)",
    };

    Ok(serde_json::to_string_pretty(&json!({
        "url": url,
        "method": method,
        "mode": mode.as_str(),
        "workspace": ticket.workspace,
        "path": ticket.rel_path,
        "expires_at_unix": ticket.exp,
        "ttl_secs": ttl_secs,
        "max_uses": ticket.max_uses,
        "max_bytes": ticket.max_bytes,
        "overwrite": ticket.overwrite,
        "allowed_extensions": ticket.allowed_extensions,
        "expected_sha256": ticket.expected_sha256,
    }))?)
}

async fn tool_fs_write_binary(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let data_b64 = arg_str(args, "data_base64")
        .ok_or_else(|| anyhow!("missing required parameter 'data_base64'"))?;
    let mode = arg_str(args, "mode")
        .unwrap_or("overwrite")
        .trim()
        .to_ascii_lowercase();
    if !matches!(mode.as_str(), "overwrite" | "append") {
        bail!("INVALID_ARGS: mode must be 'overwrite' or 'append'");
    }
    let finalize = arg_bool(args, "finalize").unwrap_or(true);
    let expected_sha256 = arg_str(args, "expected_sha256")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let (max_chunk_b64, max_upload_bytes, resolved) = {
        let cfg = state.config.read().await;
        let max_chunk = cfg.transfer.max_chunk_base64_bytes.clamp(65_536, 8 * 1024 * 1024);
        let max_total = cfg.transfer.max_upload_bytes.clamp(1024 * 1024, 500 * 1024 * 1024);
        let res = resolve_workspace_path(&cfg, ws, rel, true)?;
        (max_chunk, max_total, res)
    };

    let cleaned_b64: String = data_b64.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned_b64.len() > max_chunk_b64 {
        bail!(
            "CHUNK_TOO_LARGE: data_base64 is {} bytes (limit {} bytes per call). Split into smaller chunks with mode='append' and finalize=false/true, or use fs_create_transfer_url.",
            cleaned_b64.len(),
            max_chunk_b64
        );
    }

    let chunk_bytes = STANDARD
        .decode(&cleaned_b64)
        .map_err(|e| anyhow!("INVALID_BASE64: failed to decode data_base64 ({})", e))?;

    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    let parent = resolved
        .abs_path
        .parent()
        .ok_or_else(|| anyhow!("INVALID_PATH: target path has no parent directory"))?;
    tokio::fs::create_dir_all(parent).await?;

    let fname = resolved
        .abs_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("INVALID_PATH: missing filename"))?;
    let staging_path = parent.join(format!(".{}.mcpbox.part", fname));

    // Reject pre-existing symlink at staging_path to prevent symlink write escape
    if let Ok(meta) = tokio::fs::symlink_metadata(&staging_path).await {
        if meta.file_type().is_symlink() {
            bail!(
                "SYMLINK_BLOCKED: staging path '{}' is a symbolic link",
                staging_path.display()
            );
        }
    }

    if mode == "overwrite" {
        if (chunk_bytes.len() as u64) > max_upload_bytes {
            bail!(
                "UPLOAD_TOO_LARGE: file exceeds max_upload_bytes ({} bytes)",
                max_upload_bytes
            );
        }
        tokio::fs::write(&staging_path, &chunk_bytes).await?;
    } else {
        let existing_len = tokio::fs::metadata(&staging_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if existing_len.saturating_add(chunk_bytes.len() as u64) > max_upload_bytes {
            bail!(
                "UPLOAD_TOO_LARGE: staged file would exceed max_upload_bytes ({} bytes)",
                max_upload_bytes
            );
        }
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&staging_path)
            .await?;
        tokio::io::AsyncWriteExt::write_all(&mut f, &chunk_bytes).await?;
        tokio::io::AsyncWriteExt::flush(&mut f).await?;
    }

    let staged_len = tokio::fs::metadata(&staging_path).await?.len();

    if !finalize {
        return Ok(serde_json::to_string_pretty(&json!({
            "finalized": false,
            "workspace": resolved.workspace_name,
            "path": resolved.rel_path,
            "chunk_bytes": chunk_bytes.len(),
            "staged_bytes": staged_len,
        }))?);
    }

    // Stream-compute SHA-256 of completed staging file in 64 KiB chunks (O(1) RAM)
    let (actual_sha256, final_size) = {
        let mut f = tokio::fs::File::open(&staging_path).await?;
        let mut hasher = sha2::Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = tokio::io::AsyncReadExt::read(&mut f, &mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total = total.saturating_add(n as u64);
        }
        (hex::encode(hasher.finalize()), total)
    };
    if let Some(ref exp) = expected_sha256 {
        if !crate::crypto::ct_eq(actual_sha256.as_bytes(), exp.as_bytes()) {
            let _ = tokio::fs::remove_file(&staging_path).await;
            bail!(
                "SHA256_MISMATCH: expected '{}', got '{}' (staging file cleaned up)",
                exp,
                actual_sha256
            );
        }
    }

    let existed = resolved.abs_path.exists();
    let mut snapshot_id: Option<i64> = None;
    if existed {
        if let Ok(meta) = tokio::fs::metadata(&resolved.abs_path).await {
            if meta.len() <= 2 * 1024 * 1024 {
                if let Ok(orig) = tokio::fs::read(&resolved.abs_path).await {
                    let batch_id = uuid::Uuid::new_v4().to_string();
                    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
                    if let Ok(sid) = state.db.insert_snapshot_with_task(
                        &batch_id,
                        token_name,
                        &resolved.workspace_name,
                        &resolved.rel_path,
                        &resolved.abs_path.to_string_lossy(),
                        "write_binary",
                        true,
                        Some(&orig),
                        &task_id,
                    ) {
                        snapshot_id = Some(sid);
                    }
                }
            }
        }
    }

    crate::transfer::atomic_replace_file(&staging_path, &resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    Ok(serde_json::to_string_pretty(&json!({
        "finalized": true,
        "workspace": resolved.workspace_name,
        "path": resolved.rel_path,
        "size_bytes": final_size,
        "sha256": actual_sha256,
        "existed": existed,
        "snapshot_id": snapshot_id,
    }))?)
}

async fn tool_fs_extract_zip(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let zip_rel = arg_str(args, "zip_path")
        .ok_or_else(|| anyhow!("missing required parameter 'zip_path'"))?;
    let dest_rel = arg_str(args, "dest_dir").unwrap_or(".");
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    let (zip_resolved, dest_resolved, max_files, max_total_bytes) = {
        let cfg = state.config.read().await;
        let zr = resolve_workspace_path(&cfg, ws, zip_rel, true)?;
        let dr = resolve_workspace_path(&cfg, ws, dest_rel, true)?;
        let cap_files = cfg.transfer.max_zip_extract_files.clamp(1, 20_000);
        let cap_bytes = cfg
            .transfer
            .max_zip_extract_bytes
            .clamp(1024 * 1024, 2 * 1024 * 1024 * 1024);
        let mf = arg_u64(args, "max_files")
            .map(|n| (n as usize).clamp(1, cap_files))
            .unwrap_or(cap_files);
        let mb = arg_u64(args, "max_total_bytes")
            .map(|n| n.clamp(1, cap_bytes))
            .unwrap_or(cap_bytes);
        (zr, dr, mf, mb)
    };

    let zip_abs = zip_resolved.abs_path.clone();
    if !zip_abs.is_file() {
        bail!("NOT_FOUND: zip archive '{}' does not exist or is not a file", zip_resolved.rel_path);
    }
    let dest_abs = dest_resolved.abs_path.clone();
    let root_abs = dest_resolved.root.clone();

    let summary = tokio::task::spawn_blocking(move || {
        crate::transfer::extract_zip_safely(
            &zip_abs,
            &dest_abs,
            &root_abs,
            overwrite,
            max_files,
            max_total_bytes,
        )
    })
    .await??;

    Ok(serde_json::to_string_pretty(&json!({
        "workspace": dest_resolved.workspace_name,
        "zip_path": zip_resolved.rel_path,
        "dest_dir": dest_resolved.rel_path,
        "file_count": summary.file_count,
        "total_bytes": summary.total_bytes,
        "files": summary.files,
    }))?)
}

fn detect_image_mime_strict(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn detect_image_mime(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    if let Some(m) = detect_image_mime_strict(bytes) {
        return Some(m);
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some("image/png"),
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
}

/// Detect dominant line ending style in a text file (`"\r\n"` vs `"\n"`).
pub fn detect_eol(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let lf_total = text.matches('\n').count();
    if crlf > 0 && crlf * 2 >= lf_total {
        "\r\n"
    } else {
        "\n"
    }
}

pub fn normalize_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

pub fn restore_eol(text_lf: &str, eol: &str) -> String {
    if eol == "\r\n" {
        text_lf.replace('\n', "\r\n")
    } else {
        text_lf.to_string()
    }
}

/// Apply one EOL-normalized replacement hunk and return `(updated_with_original_eol, occurrences, diff)`.
pub fn apply_eol_normalized_patch(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
) -> Result<(String, usize, String)> {
    let (updated, occ, diff, _) = apply_eol_normalized_patch_fuzzy(
        original,
        rel_path,
        old_str,
        new_str,
        replace_all,
        expected,
        false,
    )?;
    Ok((updated, occ, diff))
}

/// Apply one EOL-normalized replacement hunk with optional unique high-confidence fuzzy fallback (>= 90% similarity).
pub fn apply_eol_normalized_patch_fuzzy(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
    fuzzy: bool,
) -> Result<(String, usize, String, Option<f32>)> {
    let eol = detect_eol(original);
    let orig_lf = normalize_lf(original);
    let old_lf = normalize_lf(old_str);
    let new_lf = normalize_lf(new_str);

    let occurrences = orig_lf.matches(&old_lf).count();
    if occurrences == 0 {
        if fuzzy && !replace_all && expected.unwrap_or(1) == 1 {
            if let Some((start_line, end_line, score)) = find_unique_fuzzy_block(&orig_lf, &old_lf)
            {
                let mut lines: Vec<&str> = orig_lf.split('\n').collect();
                let had_trailing_nl = orig_lf.ends_with('\n');
                if had_trailing_nl {
                    lines.pop();
                }
                let replacement_lines: Vec<&str> = if new_lf.is_empty() {
                    Vec::new()
                } else {
                    new_lf.trim_end_matches('\n').split('\n').collect()
                };
                let mut rebuilt: Vec<&str> = Vec::with_capacity(lines.len());
                rebuilt.extend_from_slice(&lines[..start_line]);
                rebuilt.extend_from_slice(&replacement_lines);
                rebuilt.extend_from_slice(&lines[end_line..]);
                let mut updated_lf = rebuilt.join("\n");
                if had_trailing_nl {
                    updated_lf.push('\n');
                }
                let updated = restore_eol(&updated_lf, eol);
                let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
                    .unified_diff()
                    .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                    .to_string();
                return Ok((updated, 1, diff, Some(score)));
            }
        }
        if let Some(hint) = find_closest_context(&orig_lf, &old_lf) {
            bail!(
                "PATCH_FAILED: 'old_str' not found in '{}'.\n\n{}",
                rel_path,
                hint
            );
        }
        bail!("PATCH_FAILED: 'old_str' not found in '{}'", rel_path);
    }

    let expected_count = match (expected, replace_all) {
        (Some(n), _) => Some(n),
        (None, false) => Some(1),
        (None, true) => None,
    };
    if let Some(exp) = expected_count {
        if occurrences != exp {
            bail!(
                "PATCH_FAILED: expected {} replacement(s) in '{}', but found {} occurrence(s). Narrow 'old_str' with more surrounding context or pass expected_replacements={} / replace_all=true.",
                exp,
                rel_path,
                occurrences,
                occurrences
            );
        }
    }

    let updated_lf = if replace_all || expected_count.unwrap_or(1) > 1 {
        orig_lf.replace(&old_lf, &new_lf)
    } else {
        orig_lf.replacen(&old_lf, &new_lf, 1)
    };
    let updated = restore_eol(&updated_lf, eol);

    let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
        .unified_diff()
        .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
        .to_string();

    Ok((updated, occurrences, diff, None))
}

async fn tool_fs_search(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern =
        arg_str(args, "pattern").ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let max_matches = arg_u64(args, "max_matches").unwrap_or(100).clamp(1, 500) as usize;
    let re = Regex::new(pattern).map_err(|e| anyhow!("invalid regex '{}': {}", pattern, e))?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&resolved.abs_path);
        builder
            .hidden(false)
            .git_ignore(true)
            .add_custom_ignore_filename(".mcpignore");

        let mut hits = Vec::new();
        for entry in builder.build().flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let p = entry.path();
            if is_mcpignored(&resolved.root, p, false) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
            }
            let Ok(content) = std::fs::read_to_string(p) else {
                continue;
            };
            let rel_file = p
                .strip_prefix(&resolved.root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            for (idx, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", rel_file, idx + 1, line));
                    if hits.len() >= max_matches {
                        break;
                    }
                }
            }
            if hits.len() >= max_matches {
                break;
            }
        }

        if hits.is_empty() {
            Ok("No matches found.".to_string())
        } else {
            Ok(hits.join("\n"))
        }
    })
    .await?
}

/// Locate a unique high-confidence fuzzy block (>= 90% similarity, >= 5% margin over 2nd best).
fn find_unique_fuzzy_block(original: &str, needle: &str) -> Option<(usize, usize, f32)> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() || needle_lines.len() > file_lines.len() {
        return None;
    }
    let window = needle_lines.len();
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut second_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            second_score = best_score;
            best_score = ratio;
            best_start = start;
        } else if ratio > second_score {
            second_score = ratio;
        }
    }
    if best_score >= 0.90 && (best_score - second_score) >= 0.05 {
        Some((best_start, best_start + window, best_score))
    } else {
        None
    }
}

/// Format inline character-level diff `{-expected-}{+actual+}` capped at 600 chars for diagnostics.
fn format_inline_char_diff(expected: &str, actual: &str) -> String {
    let diff = TextDiff::from_chars(expected, actual);
    let mut out = String::new();
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Equal => out.push_str(change.value()),
            similar::ChangeTag::Delete => {
                out.push_str("{-");
                out.push_str(change.value());
                out.push_str("-}");
            }
            similar::ChangeTag::Insert => {
                out.push_str("{+");
                out.push_str(change.value());
                out.push_str("+}");
            }
        }
        if out.len() > 600 {
            out.push_str("...(truncated)");
            break;
        }
    }
    out
}

/// Locate the closest matching snippet (with 1-based line numbers & char-level diff) in `original` for a failed `fs_patch`.
pub fn find_closest_context(original: &str, needle: &str) -> Option<String> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() {
        return None;
    }
    let window = needle_lines.len().min(file_lines.len());
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            best_score = ratio;
            best_start = start;
        }
    }
    if best_score < 0.25 {
        return None;
    }
    let ctx_start = best_start.saturating_sub(2);
    let ctx_end = (best_start + window + 2).min(file_lines.len());
    let mut snippet = format!(
        "Closest context (lines {}-{}, similarity {:.0}%):\n",
        ctx_start + 1,
        ctx_end,
        best_score * 100.0
    );
    for (i, line) in file_lines[ctx_start..ctx_end].iter().enumerate() {
        snippet.push_str(&format!("{:>5} | {}\n", ctx_start + i + 1, line));
    }
    let best_block = file_lines[best_start..best_start + window].join("\n");
    let char_diff = format_inline_char_diff(needle.trim_end_matches('\n'), &best_block);
    snippet.push_str(&format!(
        "\nCharacter diff ({{\\-expected-}}{{\\+actual+}}):\n{}\n",
        char_diff
    ));
    if best_score >= 0.90 {
        snippet.push_str("Tip: pass fuzzy=true to apply this high-confidence match automatically.");
    }
    Some(snippet)
}

struct SingleFileEditHunk {
    old_str: String,
    new_str: String,
    replace_all: bool,
    expected: Option<usize>,
    fuzzy: bool,
}

async fn tool_fs_patch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;

    // Check whether multi-hunk `edits` array was provided (100% backward-compatible with old_str/new_str)
    let hunks: Vec<SingleFileEditHunk> = if let Some(edits_val) =
        args.get("edits").filter(|v| !v.is_null())
    {
        let arr = edits_val
            .as_array()
            .ok_or_else(|| anyhow!("'edits' must be an array of edit objects"))?;
        if arr.is_empty() {
            bail!("'edits' array must not be empty");
        }
        let mut parsed = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let obj = item
                .as_object()
                .ok_or_else(|| anyhow!("edits[{}] must be an object", idx))?;
            let old_s = obj
                .get("old_str")
                .or_else(|| obj.get("old_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing required 'old_str'", idx))?;
            let new_s = obj
                .get("new_str")
                .or_else(|| obj.get("new_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing required 'new_str'", idx))?;
            let rep_all = obj
                .get("replace_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let exp = obj
                .get("expected_replacements")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let hunk_fuzzy = obj
                .get("fuzzy")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| arg_bool(args, "fuzzy").unwrap_or(false));
            parsed.push(SingleFileEditHunk {
                old_str: old_s.to_string(),
                new_str: new_s.to_string(),
                replace_all: rep_all,
                expected: exp,
                fuzzy: hunk_fuzzy,
            });
        }
        parsed
    } else {
        let old_str = arg_str(args, "old_str")
            .or_else(|| arg_str(args, "old_text"))
            .ok_or_else(|| anyhow!("missing required parameter 'old_str' (or provide 'edits' array)"))?;
        let new_str = arg_str(args, "new_str")
            .or_else(|| arg_str(args, "new_text"))
            .ok_or_else(|| anyhow!("missing required parameter 'new_str' (or provide 'edits' array)"))?;
        let replace_all = arg_bool(args, "replace_all").unwrap_or(false);
        let expected = arg_u64(args, "expected_replacements").map(|v| v as usize);
        let fuzzy = arg_bool(args, "fuzzy").unwrap_or(false);
        vec![SingleFileEditHunk {
            old_str: old_str.to_string(),
            new_str: new_str.to_string(),
            replace_all,
            expected,
            fuzzy,
        }]
    };

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    let original = tokio::fs::read_to_string(&resolved.abs_path).await?;
    let eol = detect_eol(&original);
    let orig_lf = normalize_lf(&original);

    // All-or-Nothing sequential in-memory validation & dry-run before touching SQLite or disk
    let mut working_lf = orig_lf.clone();
    let mut total_occurrences = 0usize;
    let hunk_count = hunks.len();
    for (idx, hunk) in hunks.iter().enumerate() {
        let (next_lf, occ, _, _) = apply_eol_normalized_patch_fuzzy(
            &working_lf,
            &resolved.rel_path,
            &hunk.old_str,
            &hunk.new_str,
            hunk.replace_all,
            hunk.expected,
            hunk.fuzzy,
        )
        .map_err(|e| {
            if hunk_count > 1 {
                anyhow!("PATCH_FAILED (hunk #{} of {}): {}", idx + 1, hunk_count, e)
            } else {
                e
            }
        })?;
        working_lf = next_lf;
        total_occurrences += occ;
    }

    let updated = restore_eol(&working_lf, eol);
    let diff = TextDiff::from_lines(&orig_lf, &working_lf)
        .unified_diff()
        .header(
            &format!("a/{}", resolved.rel_path),
            &format!("b/{}", resolved.rel_path),
        )
        .to_string();

    // Snapshot original once before writing
    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "patch",
        true,
        Some(original.as_bytes()),
        &task_id,
    )?;

    let undo_cap = state.fs_undo.capture_before(&resolved.abs_path);
    tokio::fs::write(&resolved.abs_path, &updated).await?;
    let edit_id = state.fs_undo.commit_after(
        undo_cap,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path,
        "fs_patch",
    );
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let edit_suffix = edit_id
        .as_deref()
        .map(|id| format!(", edit_id={}", id))
        .unwrap_or_default();
    if hunk_count > 1 {
        Ok(format!(
            "Patched '{}' (hunks={}, replacements={}, snapshot_id={}{})\n\n{}",
            resolved.rel_path, hunk_count, total_occurrences, snap_id, edit_suffix, diff
        ))
    } else {
        Ok(format!(
            "Patched '{}' (replacements={}, snapshot_id={}{})\n\n{}",
            resolved.rel_path, total_occurrences, snap_id, edit_suffix, diff
        ))
    }
}

async fn tool_fs_write(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let content =
        arg_str(args, "content").ok_or_else(|| anyhow!("missing required parameter 'content'"))?;
    let force = arg_bool(args, "force").unwrap_or(false);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;

    let existed = resolved.abs_path.exists();
    if existed && !force && !state.has_read_file(token_name, &resolved.abs_path).await {
        bail!(
            "WRITE_GUARD: '{}' already exists and has not been read in this session. Call fs_read/fs_read_batch first (or prefer fs_patch), or pass force=true to overwrite.",
            resolved.rel_path
        );
    }

    let original_bytes = if existed {
        Some(tokio::fs::read(&resolved.abs_path).await?)
    } else {
        None
    };

    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "write",
        existed,
        original_bytes.as_deref(),
        &task_id,
    )?;

    let undo_cap = if existed {
        state.fs_undo.capture_before(&resolved.abs_path)
    } else {
        None
    };
    if let Some(parent) = resolved.abs_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&resolved.abs_path, content.as_bytes()).await?;
    let edit_id = state.fs_undo.commit_after(
        undo_cap,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path,
        "fs_write",
    );
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let edit_suffix = edit_id
        .as_deref()
        .map(|id| format!(", edit_id={}", id))
        .unwrap_or_default();
    Ok(format!(
        "Wrote {} bytes to '{}' (existed={}, snapshot_id={}{})",
        content.len(),
        resolved.rel_path,
        existed,
        snap_id,
        edit_suffix
    ))
}

async fn tool_fs_move(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let from_rel = arg_str(args, "from").ok_or_else(|| anyhow!("missing required parameter 'from'"))?;
    let to_rel = arg_str(args, "to").ok_or_else(|| anyhow!("missing required parameter 'to'"))?;
    let overwrite = arg_bool(args, "overwrite").unwrap_or(false);

    let (src, dst) = {
        let cfg = state.config.read().await;
        (
            resolve_workspace_path(&cfg, ws, from_rel, true)?,
            resolve_workspace_path(&cfg, ws, to_rel, true)?,
        )
    };
    // Acquire per-file locks in deterministic path order to avoid deadlocks
    let (_g1, _g2) = if src.abs_path <= dst.abs_path {
        let g1 = state.file_lock(&src.abs_path).lock_owned().await;
        let g2 = if src.abs_path != dst.abs_path {
            Some(state.file_lock(&dst.abs_path).lock_owned().await)
        } else {
            None
        };
        (g1, g2)
    } else {
        let g1 = state.file_lock(&dst.abs_path).lock_owned().await;
        let g2 = Some(state.file_lock(&src.abs_path).lock_owned().await);
        (g1, g2)
    };
    if !src.abs_path.exists() {
        bail!("MOVE_FAILED: source '{}' does not exist", src.rel_path);
    }
    if dst.abs_path.exists() && !overwrite {
        bail!(
            "MOVE_FAILED: destination '{}' already exists (pass overwrite=true to replace)",
            dst.rel_path
        );
    }

    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &src.workspace_name).await;
    let mut snap_ids = Vec::new();
    if src.abs_path.is_file() {
        let bytes = tokio::fs::read(&src.abs_path).await?;
        let id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            &src.workspace_name,
            &src.rel_path,
            &src.abs_path.to_string_lossy(),
            "move_src",
            true,
            Some(&bytes),
            &task_id,
        )?;
        snap_ids.push(id);
    }
    if dst.abs_path.is_file() {
        let bytes = tokio::fs::read(&dst.abs_path).await?;
        let id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            &dst.workspace_name,
            &dst.rel_path,
            &dst.abs_path.to_string_lossy(),
            "move_dst",
            true,
            Some(&bytes),
            &task_id,
        )?;
        snap_ids.push(id);
    }

    if let Some(parent) = dst.abs_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    if dst.abs_path.exists() && overwrite && dst.abs_path.is_file() {
        tokio::fs::remove_file(&dst.abs_path).await?;
    }
    tokio::fs::rename(&src.abs_path, &dst.abs_path).await?;

    Ok(format!(
        "Moved '{}' -> '{}' (snapshots={:?})",
        src.rel_path, dst.rel_path, snap_ids
    ))
}

async fn tool_fs_delete(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let _file_guard = state.file_lock(&resolved.abs_path).lock_owned().await;
    if !resolved.abs_path.is_file() {
        bail!("DELETE_FAILED: '{}' is not an existing file", resolved.rel_path);
    }

    let original_bytes = tokio::fs::read(&resolved.abs_path).await?;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let task_id = infer_active_task_id(state, ws, &resolved.workspace_name).await;
    let snap_id = state.db.insert_snapshot_with_task(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "delete",
        true,
        Some(&original_bytes),
        &task_id,
    )?;

    tokio::fs::remove_file(&resolved.abs_path).await?;
    Ok(format!(
        "Deleted '{}' (snapshot_id={}, recoverable via Web UI)",
        resolved.rel_path, snap_id
    ))
}

async fn probe_version(cmd: &str, args: &[&str]) -> Option<String> {
    let out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new(cmd)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    text.lines().next().map(|l| l.trim().to_string())
}

async fn tool_env_runtime() -> Result<String> {
    let probes = [
        ("python3", &["--version"][..]),
        ("python", &["--version"][..]),
        ("node", &["--version"][..]),
        ("npm", &["--version"][..]),
        ("go", &["version"][..]),
        ("rustc", &["--version"][..]),
        ("cargo", &["--version"][..]),
        ("docker", &["--version"][..]),
        ("git", &["--version"][..]),
    ];
    let mut results = serde_json::Map::new();
    for (name, args) in probes {
        let ver = probe_version(name, args).await;
        results.insert(
            name.to_string(),
            ver.map(Value::String).unwrap_or(Value::Null),
        );
    }
    Ok(serde_json::to_string_pretty(&Value::Object(results))?)
}

fn tool_env_vars(args: &JsonObject) -> Result<String> {
    let prefix = arg_str(args, "prefix").map(|s| s.to_ascii_uppercase());
    let mut vars_map = std::collections::BTreeMap::new();
    for (k, v) in std::env::vars() {
        let matched = prefix
            .as_ref()
            .map(|p| k.to_ascii_uppercase().starts_with(p))
            .unwrap_or(true);
        if matched {
            let masked = mask_env_value(&k, &v);
            vars_map.insert(k, masked);
        }
    }
    Ok(serde_json::to_string_pretty(&json!({
        "prefix": prefix.unwrap_or_default(),
        "count": vars_map.len(),
        "vars": vars_map
    }))?)
}

async fn tool_env_ports() -> Result<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = tokio::process::Command::new("ss")
            .args(["-tulnp"])
            .output()
            .await
        {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }
        // Fallback: parse /proc/net/tcp & /proc/net/tcp6 directly (no external binary required)
        let mut lines = vec!["PROTO  LOCAL_ADDRESS".to_string()];
        for (proto, file) in [("tcp", "/proc/net/tcp"), ("tcp6", "/proc/net/tcp6")] {
            if let Ok(content) = std::fs::read_to_string(file) {
                for line in content.lines().skip(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 4 && cols[3] == "0A" {
                        // 0A = TCP_LISTEN
                        if let Some((ip_hex, port_hex)) = cols[1].split_once(':') {
                            if let Ok(port) = u16::from_str_radix(port_hex, 16) {
                                lines.push(format!("{:<6} {}:{}", proto, ip_hex, port));
                            }
                        }
                    }
                }
            }
        }
        Ok(lines.join("\n"))
    }
    #[cfg(target_os = "windows")]
    {
        let out = tokio::process::Command::new("netstat")
            .args(["-ano"])
            .output()
            .await?;
        let text = String::from_utf8_lossy(&out.stdout);
        let filtered: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("LISTENING") || l.contains("Proto"))
            .collect();
        Ok(filtered.join("\n"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let out = tokio::process::Command::new("lsof")
            .args(["-iTCP", "-sTCP:LISTEN", "-P", "-n"])
            .output()
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

async fn tool_policy_self_inspect(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
) -> Result<String> {
    let cfg = state.config.read().await;
    let policy = cfg.get_policy(&client.policy_id);
    let is_elevated = is_process_elevated();
    let is_oauth = client.token_name.starts_with("oauth:");
    let display_name = client
        .token_name
        .strip_prefix("oauth:")
        .unwrap_or(&client.token_name);
    let info = json!({
        "token_name": display_name,
        "auth_type": if is_oauth { "oauth" } else { "token" },
        "security_mode": format!("{:?}", cfg.security.mode),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "is_elevated": is_elevated,
        "elevation_note": if is_elevated {
            "Current mcp-server-box process is running with elevated administrator/root privileges."
        } else {
            "Current mcp-server-box process is running with standard user privileges (recommended default). Operations requiring admin/UAC (such as stopping protected Windows services) will fail unless elevated."
        },
        "allowed_workspaces": client.allowed_workspaces,
        "policy": policy.map(|p| json!({
            "id": p.id,
            "name": p.name,
            "level": p.level,
            "shell_whitelist": p.shell_whitelist,
            "proc_whitelist": p.proc_whitelist,
            "allowed_apps": p.allowed_apps.iter().map(|a| json!({
                "alias": a.alias,
                "description": a.description,
            })).collect::<Vec<_>>(),
            "allowed_services": p.allowed_services,
            "desktop_max_mode": format!("{:?}", p.desktop_policy.max_mode),
        })),
        "remote_oneshot_approval_enabled": cfg.security.approval.allow_oneshot_whitelist_override,
        "web_ui_config_hint": "Web UI -> 权限方案 -> 选择对应策略 -> 运行命令与程序（修改 Shell/后台进程/受控应用与服务白名单）",
    });
    Ok(serde_json::to_string_pretty(&info)?)
}

fn tool_sys_overview() -> Result<String> {
    let (cpu_count, cpu_usage, total_mem, used_mem, total_swap, used_swap) =
        crate::state::refresh_fast_cpu_and_memory();
    let disks = Disks::new_with_refreshed_list();
    let disk_list: Vec<Value> = disks
        .list()
        .iter()
        .map(|d| {
            json!({
                "name": d.name().to_string_lossy(),
                "mount_point": d.mount_point().to_string_lossy(),
                "total_gb": format!("{:.2}", d.total_space() as f64 / 1e9),
                "available_gb": format!("{:.2}", d.available_space() as f64 / 1e9),
            })
        })
        .collect();

    let overview = json!({
        "os": System::long_os_version(),
        "kernel": System::kernel_version(),
        "hostname": System::host_name(),
        "is_elevated": is_process_elevated(),
        "uptime_secs": System::uptime(),
        "cpu_count": cpu_count,
        "global_cpu_usage_pct": format!("{:.1}", cpu_usage),
        "memory_total_mb": total_mem / (1024 * 1024),
        "memory_used_mb": used_mem / (1024 * 1024),
        "swap_total_mb": total_swap / (1024 * 1024),
        "swap_used_mb": used_swap / (1024 * 1024),
        "disks": disk_list,
    });
    Ok(serde_json::to_string_pretty(&overview)?)
}

fn tool_sys_processes(args: &JsonObject) -> Result<String> {
    let sort_by = arg_str(args, "sort_by").unwrap_or("cpu");
    let filter = arg_str(args, "filter").map(|s| s.to_ascii_lowercase());
    let include_path = args
        .get("include_path")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let limit = arg_u64(args, "limit").unwrap_or(30).clamp(1, 200) as usize;

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut procs: Vec<(u32, u32, String, f32, u64, String)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            let exe_path = p
                .exe()
                .map(|path| crate::config::normalize_display_path(&path.to_string_lossy()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".to_string());
            (
                pid.as_u32(),
                p.parent().map(|pp| pp.as_u32()).unwrap_or(0),
                p.name().to_string_lossy().to_string(),
                p.cpu_usage(),
                p.memory() / 1024, // KB
                exe_path,
            )
        })
        .filter(|(_, _, name, _, _, exe_path)| {
            filter
                .as_ref()
                .map(|f| {
                    name.to_ascii_lowercase().contains(f)
                        || exe_path.to_ascii_lowercase().contains(f)
                })
                .unwrap_or(true)
        })
        .collect();

    match sort_by {
        "memory" => procs.sort_by_key(|p| std::cmp::Reverse(p.4)),
        "pid" => procs.sort_by_key(|p| p.0),
        _ => procs.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal)),
    }

    procs.truncate(limit);
    let mut out = if include_path {
        format!(
            "{:>8}  {:>8}  {:>7}  {:>10}  {:<28}  {}\n",
            "PID", "PPID", "CPU%", "MEM(KB)", "NAME", "EXE_PATH"
        )
    } else {
        format!(
            "{:>8}  {:>8}  {:>7}  {:>10}  {}\n",
            "PID", "PPID", "CPU%", "MEM(KB)", "NAME"
        )
    };
    for (pid, ppid, name, cpu, mem, exe_path) in procs {
        if include_path {
            out.push_str(&format!(
                "{:>8}  {:>8}  {:>6.1}%  {:>10}  {:<28}  {}\n",
                pid, ppid, cpu, mem, name, exe_path
            ));
        } else {
            out.push_str(&format!(
                "{:>8}  {:>8}  {:>6.1}%  {:>10}  {}\n",
                pid, ppid, cpu, mem, name
            ));
        }
    }
    Ok(out)
}

async fn tool_sys_log_tail(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let max_lines = arg_u64(args, "lines").unwrap_or(100).clamp(1, 500) as usize;
    let keyword = arg_str(args, "keyword").map(|s| s.to_ascii_lowercase());

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let content = tokio::fs::read_to_string(&resolved.abs_path).await?;
    let filtered: Vec<&str> = content
        .lines()
        .filter(|l| {
            keyword
                .as_ref()
                .map(|k| l.to_ascii_lowercase().contains(k))
                .unwrap_or(true)
        })
        .collect();

    let start = filtered.len().saturating_sub(max_lines);
    Ok(filtered[start..].join("\n"))
}

async fn tool_local_http_probe(args: &JsonObject) -> Result<String> {
    let raw_url = arg_str(args, "url").ok_or_else(|| anyhow!("missing required parameter 'url'"))?;
    let url = validate_local_probe_url(raw_url)?;
    let method_str = arg_str(args, "method").unwrap_or("GET").to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method_str.as_bytes())
        .map_err(|_| anyhow!("invalid HTTP method '{}'", method_str))?;
    let timeout_secs = arg_u64(args, "timeout_secs").unwrap_or(10).clamp(1, 30);

    let client = crate::state::shared_loopback_http_client();

    let mut req = client
        .request(method, url)
        .timeout(Duration::from_secs(timeout_secs));
    match args.get("headers") {
        Some(Value::Object(hdrs)) => {
            for (k, v) in hdrs {
                if let Some(vs) = v.as_str() {
                    req = req.header(k, vs);
                }
            }
        }
        Some(Value::String(raw_hdrs)) if !raw_hdrs.trim().is_empty() => {
            if let Ok(Value::Object(hdrs)) = serde_json::from_str::<Value>(raw_hdrs) {
                for (k, v) in hdrs {
                    if let Some(vs) = v.as_str() {
                        req = req.header(k, vs);
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(body) = arg_str(args, "body") {
        req = req.body(body.to_string());
    }

    let mut resp = req.send().await?;
    let status = resp.status();
    let headers: HashMap<String, String> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    // Stream response body with a strict 512 KiB cap to prevent OOM on large/infinite endpoints
    const MAX_PROBE_BYTES: usize = 512 * 1024;
    let mut buf = Vec::new();
    let mut truncated = false;
    while let Ok(Some(chunk)) = resp.chunk().await {
        let remaining = MAX_PROBE_BYTES.saturating_sub(buf.len());
        if chunk.len() > remaining {
            buf.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    let mut body_text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        body_text.push_str("\n... [truncated at 512 KiB]");
    }

    let summary = json!({
        "status": status.as_u16(),
        "reason": status.canonical_reason().unwrap_or(""),
        "headers": headers,
        "body": body_text,
    });
    Ok(serde_json::to_string_pretty(&summary)?)
}

async fn tool_net_probe(args: &JsonObject) -> Result<String> {
    let host = arg_str(args, "host")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'host'"))?
        .to_string();
    let dns_lookup = arg_bool(args, "dns_lookup").unwrap_or(true);
    let timeout_ms = arg_u64(args, "timeout_ms").unwrap_or(3000).clamp(200, 10_000);
    let ports: Vec<u16> = args
        .get("ports")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.as_u64().and_then(|n| u16::try_from(n).ok()))
                .filter(|&p| p > 0)
                .take(20)
                .collect()
        })
        .unwrap_or_default();

    let dns_start = std::time::Instant::now();
    let mut resolved_ips: Vec<String> = Vec::new();
    let mut dns_error: Option<String> = None;
    if dns_lookup {
        let probe_port = ports.first().copied().unwrap_or(80);
        match tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            tokio::net::lookup_host((host.as_str(), probe_port)),
        )
        .await
        {
            Ok(Ok(addrs)) => {
                for sa in addrs {
                    let ip = sa.ip().to_string();
                    if !resolved_ips.contains(&ip) {
                        resolved_ips.push(ip);
                    }
                }
            }
            Ok(Err(e)) => dns_error = Some(e.to_string()),
            Err(_) => dns_error = Some(format!("DNS lookup timed out after {}ms", timeout_ms)),
        }
    }
    let dns_ms = dns_start.elapsed().as_millis() as u64;

    let mut handles = Vec::with_capacity(ports.len());
    for port in ports {
        let h = host.clone();
        handles.push(tokio::spawn(async move {
            let started = std::time::Instant::now();
            let res = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                tokio::net::TcpStream::connect((h.as_str(), port)),
            )
            .await;
            let latency_ms = started.elapsed().as_millis() as u64;
            match res {
                Ok(Ok(_stream)) => json!({
                    "port": port,
                    "status": "open",
                    "latency_ms": latency_ms
                }),
                Ok(Err(e)) => {
                    let kind = match e.kind() {
                        std::io::ErrorKind::ConnectionRefused => "refused",
                        std::io::ErrorKind::TimedOut => "timeout",
                        _ => "unreachable",
                    };
                    json!({
                        "port": port,
                        "status": kind,
                        "latency_ms": latency_ms,
                        "error": e.to_string()
                    })
                }
                Err(_) => json!({
                    "port": port,
                    "status": "timeout",
                    "latency_ms": latency_ms
                }),
            }
        }));
    }

    let mut port_results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            port_results.push(item);
        }
    }

    Ok(serde_json::to_string_pretty(&json!({
        "host": host,
        "dns": {
            "resolved_ips": resolved_ips,
            "latency_ms": dns_ms,
            "error": dns_error
        },
        "ports": port_results
    }))?)
}

pub const MAX_SMART_HOLD_SECS: u64 = 120;

/// Resolve effective Smart Hold seconds for `shell_exec`:
/// - Uses `config_default` (clamped 1..=120, default 45s) when caller omits `timeout_secs`.
/// - When caller explicitly passes `timeout_secs` (e.g. 90 or 120), clamps to 1..=120.
pub fn resolve_shell_hold_secs(requested: Option<u64>, config_default: u64) -> u64 {
    let default_hold = config_default.clamp(1, MAX_SMART_HOLD_SECS);
    requested.unwrap_or(default_hold).clamp(1, MAX_SMART_HOLD_SECS)
}

/// Resolve effective server-side long-poll wait seconds for `proc_logs` (0..=120).
pub fn resolve_proc_wait_secs(requested: Option<u64>) -> u64 {
    requested.unwrap_or(0).min(MAX_SMART_HOLD_SECS)
}

async fn tool_shell_exec(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let ws = workspace_arg(args);
    let command =
        arg_str(args, "command").ok_or_else(|| anyhow!("missing required parameter 'command'"))?;
    let explicit_args: Option<Vec<String>> = args.get("args").and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|item| item.as_str().map(String::from))
            .collect()
    });
    let ask_oneshot = args
        .get("request_oneshot_approval")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let check_line = match &explicit_args {
        Some(a) if !a.is_empty() => format!("{} {}", command, a.join(" ")),
        _ => command.to_string(),
    };

    let (resolved, hold_secs, needs_oneshot_approval) = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        // Built-in + custom dangerous command denylist can NEVER be bypassed, even by one-shot approval.
        check_dangerous_command(&check_line, &cfg.security.blocked_command_patterns)?;

        let wl_res = validate_command_with_context(
            &check_line,
            &policy.shell_whitelist,
            &cfg.security.blocked_command_patterns,
            Some(&policy.id),
            Some(&policy.name),
            "Shell 命令白名单 (shell_whitelist)",
        );
        let oneshot_ctx = match wl_res {
            Ok(()) => None,
            Err(wl_err) => {
                let approval_cfg = cfg.security.approval.clone();
                if approval_cfg.allow_oneshot_whitelist_override
                    && (ask_oneshot || approval_cfg.enabled)
                {
                    Some((
                        approval_cfg,
                        format!(
                            "命令 '{}' 不在策略 '{}' 白名单内，申请远程一次性放行",
                            command.trim(),
                            policy.name
                        ),
                    ))
                } else if approval_cfg.allow_oneshot_whitelist_override {
                    bail!(
                        "{} Or pass request_oneshot_approval=true to request a one-time remote approval via IM (/approve <id>) or Web UI.",
                        wl_err
                    );
                } else {
                    return Err(wl_err);
                }
            }
        };

        let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
        crate::security::check_script_file_safety(
            &resolved.abs_path,
            command,
            explicit_args.as_deref(),
        )?;
        let hold = resolve_shell_hold_secs(arg_u64(args, "timeout_secs"), cfg.security.smart_hold_secs);
        (resolved, hold, oneshot_ctx)
    };

    if let Some((approval_cfg, reason)) = needs_oneshot_approval {
        let state_for_im = Arc::clone(state);
        state
            .approvals
            .request_approval_with_hook(
                &approval_cfg,
                &client.token_name,
                &client.client_ip,
                &resolved.workspace_name,
                "shell_exec (one-shot whitelist override)",
                &check_line,
                &reason,
                move |view, timeout_secs| {
                    crate::ask_user::spawn_approval_im_broadcast(state_for_im, view, timeout_secs);
                },
            )
            .await
            .map_err(|e| anyhow!(e))?;
    }

    // Start via ProcessPool; when `args` array is provided, spawn executable directly (no PowerShell comma splitting!)
    let started_at = chrono::Utc::now();
    let sandbox_cfg = state.config.read().await.security.sandbox.clone();
    let proxy_addr = state.sandbox_proxy.listen_addr();
    let profile_dir = state.sandbox_profiles_dir();
    let use_sandbox = sandbox_cfg.apply_to_shell
        && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some());
    let sandbox_ctx = if use_sandbox {
        Some(crate::sandbox::SandboxExecContext {
            cfg: &sandbox_cfg,
            mode_override: None,
            profile_dir: &profile_dir,
            workspace_root: Some(&resolved.abs_path),
            writable: true,
            extra_allowed_domains: &[],
            proxy_addr,
        })
    } else {
        None
    };

    let info = if let Some(argv) = &explicit_args {
        state
            .proc_pool
            .start_process_direct_sandboxed(
                resolved.workspace_name,
                &resolved.abs_path,
                command.trim(),
                argv,
                sandbox_ctx.as_ref(),
            )
            .await?
    } else {
        state
            .proc_pool
            .start_process_sandboxed(
                resolved.workspace_name,
                &resolved.abs_path,
                command,
                sandbox_ctx.as_ref(),
            )
            .await?
    };

    let (latest, mut raw_logs) = state
        .proc_pool
        .wait_for_logs(&info.id, 2000, hold_secs)
        .await?;
    if sandbox_cfg.structured_violation_feedback {
        if let Some(v) = state.sandbox_proxy.format_violations_since(started_at) {
            raw_logs.push_str("\n--- SANDBOX VIOLATIONS ---\n");
            raw_logs.push_str(&v);
        }
    }
    let bounded = format_bounded_output(&raw_logs, SMART_OUTPUT_BYTES, &state.logs_dir(), "shell_exec");

    if latest.status == "running" {
        Ok(format!(
            "status: running (exceeded {}s Smart Hold; auto-promoted to background managed process)\nprocess_id: {}\npid: {:?}\nhint: Call proc_logs(proc_id=\"{}\", wait_secs=60) to keep waiting for completion (max wait_secs=120).\n---\n{}",
            hold_secs, latest.id, latest.pid, latest.id, bounded
        ))
    } else {
        Ok(format!(
            "status: {}\nexit_code: {}\nprocess_id: {}\n---\n{}",
            latest.status,
            latest.exit_code.unwrap_or(-1),
            latest.id,
            bounded
        ))
    }
}

async fn tool_proc_start(state: &Arc<AppState>, policy_id: &str, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let command =
        arg_str(args, "command").ok_or_else(|| anyhow!("missing required parameter 'command'"))?;

    let resolved = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", policy_id))?;
        validate_command_with_context(
            command,
            &policy.proc_whitelist,
            &cfg.security.blocked_command_patterns,
            Some(&policy.id),
            Some(&policy.name),
            "后台进程白名单 (proc_whitelist)",
        )?;
        let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
        crate::security::check_script_file_safety(&resolved.abs_path, command, None)?;
        resolved
    };

    let sandbox_cfg = state.config.read().await.security.sandbox.clone();
    let proxy_addr = state.sandbox_proxy.listen_addr();
    let profile_dir = state.sandbox_profiles_dir();
    let use_sandbox = sandbox_cfg.apply_to_shell
        && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some());
    let sandbox_ctx = if use_sandbox {
        Some(crate::sandbox::SandboxExecContext {
            cfg: &sandbox_cfg,
            mode_override: None,
            profile_dir: &profile_dir,
            workspace_root: Some(&resolved.abs_path),
            writable: true,
            extra_allowed_domains: &[],
            proxy_addr,
        })
    } else {
        None
    };

    let info = state
        .proc_pool
        .start_process_sandboxed(
            resolved.workspace_name,
            &resolved.abs_path,
            command,
            sandbox_ctx.as_ref(),
        )
        .await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

async fn tool_proc_logs(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
    if let Some(owner_ws) = state.proc_pool.get_process_workspace(proc_id).await {
        let base_ws = owner_ws.split_once('@').map(|(b, _)| b).unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let tail = arg_u64(args, "tail").unwrap_or(200) as usize;
    let wait_secs = resolve_proc_wait_secs(arg_u64(args, "wait_secs"));
    let (info, logs) = state
        .proc_pool
        .wait_for_logs(proc_id, tail, wait_secs)
        .await?;
    let bounded = format_bounded_output(&logs, SMART_OUTPUT_BYTES, &state.logs_dir(), "proc_logs");
    Ok(format!(
        "proc_id={} status={} pid={:?} exit_code={:?}\n---\n{}",
        info.id, info.status, info.pid, info.exit_code, bounded
    ))
}

async fn tool_proc_stop(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
    if let Some(owner_ws) = state.proc_pool.get_process_workspace(proc_id).await {
        let base_ws = owner_ws.split_once('@').map(|(b, _)| b).unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let info = state.proc_pool.stop_process(proc_id).await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

async fn tool_term_open(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let shell_override = arg_str(args, "shell");
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, ".", false)?
    };
    let (info, initial_output) = state
        .term_pool
        .open_session(resolved.workspace_name, &resolved.abs_path, shell_override)
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "session_id": info.session_id,
        "workspace": info.workspace,
        "shell": info.shell,
        "pid": info.pid,
        "cwd": info.cwd,
        "initial_output": initial_output
    }))?)
}

async fn tool_term_send(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    let input =
        arg_str(args, "input").ok_or_else(|| anyhow!("missing required parameter 'input'"))?;
    let wait_ms = arg_u64(args, "wait_ms").unwrap_or(1500);

    // Enforce token workspace allowlist against the terminal session's owning workspace
    if let Some(owner_ws) = state.term_pool.get_session_workspace(session_id).await {
        let base_ws = owner_ws.split_once('@').map(|(b, _)| b).unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }

    {
        let cfg = state.config.read().await;
        // Always run built-in + custom dangerous command guard even for shell builtins (prevents `cd x && rm -rf /`)
        check_dangerous_command(input, &cfg.security.blocked_command_patterns)?;
        if !is_term_builtin_command(input) {
            let policy = cfg
                .get_policy(&client.policy_id)
                .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
            validate_command_with_context(
                input,
                &policy.shell_whitelist,
                &cfg.security.blocked_command_patterns,
                Some(&policy.id),
                Some(&policy.name),
                "Shell 命令白名单 (shell_whitelist)",
            )?;
        }
    }

    let (output, cwd, completed) = state
        .term_pool
        .send_input(session_id, input, wait_ms)
        .await?;
    let cleaned = strip_ansi_codes(&output);
    Ok(serde_json::to_string_pretty(&json!({
        "session_id": session_id,
        "cwd": cwd,
        "completed": completed,
        "output": cleaned
    }))?)
}

async fn tool_term_close(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    if let Some(owner_ws) = state.term_pool.get_session_workspace(session_id).await {
        let base_ws = owner_ws.split_once('@').map(|(b, _)| b).unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let info = state.term_pool.close_session(session_id).await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

async fn tool_desktop_screenshot(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    let window_title = arg_str(args, "window_title").map(String::from);
    let pid = arg_u64(args, "pid").map(|v| v as u32);
    let targeting_window = window_title.is_some() || pid.is_some();
    let quality = arg_u64(args, "quality").unwrap_or(75).clamp(30, 95) as u8;
    let default_max_width = if targeting_window { 1280 } else { 1600 };
    let max_width = arg_u64(args, "max_width")
        .unwrap_or(default_max_width)
        .clamp(320, 3840) as u32;
    let annotate_elements = arg_bool(args, "annotate_elements").unwrap_or(false);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    // If targeting a specific window or annotating elements, inspect UIA tree / enforce app policy
    let mut som_snap: Option<crate::desktop_uia::UiTreeSnapshot> = None;
    if targeting_window {
        if let Some(ref t) = window_title {
            crate::desktop_uia::check_desktop_app_policy(&desktop_policy, "", t)?;
        }
    }
    if annotate_elements {
        if let Ok(snap) = crate::desktop_uia::read_ui_tree(
            &desktop_policy,
            window_title.as_deref(),
            pid,
            5,
            80,
            true,
        )
        .await
        {
            state.ui_cache.store(&client.token_name, snap.clone()).await;
            som_snap = Some(snap);
        }
    }

    let mut res = desktop::capture_screenshot_with_options(desktop::ScreenshotOptions {
        quality,
        max_width,
        window_title: window_title.clone(),
        pid,
    })
    .await?;

    if let Some(ref captured_title) = res.window_title {
        crate::desktop_uia::check_desktop_app_policy(&desktop_policy, "", captured_title)?;
    }

    #[cfg(target_os = "windows")]
    {
        let elements = som_snap
            .as_ref()
            .map(|s| s.elements.as_slice())
            .unwrap_or(&[]);
        let (ox, oy, sw, sh) = if targeting_window {
            if let Some(ref s) = som_snap {
                (s.window_rect.x, s.window_rect.y, s.window_rect.w, s.window_rect.h)
            } else {
                (0, 0, res.width.unwrap_or(0) as i32, res.height.unwrap_or(0) as i32)
            }
        } else {
            (0, 0, res.width.unwrap_or(0) as i32, res.height.unwrap_or(0) as i32)
        };
        let privacy_patterns = desktop_policy.all_privacy_block_patterns();
        if !elements.is_empty() || (!targeting_window && !privacy_patterns.is_empty()) {
            if let Ok(processed) = crate::desktop_uia::postprocess_windows_screenshot(
                &res.base64,
                quality,
                ox,
                oy,
                sw,
                sh,
                elements,
                &privacy_patterns,
                !targeting_window,
            )
            .await
            {
                res.base64 = processed;
            }
        }
    }

    // Audit metadata only (never log image pixel bytes)
    tracing::info!(
        window_title = ?res.window_title,
        width = ?res.width,
        height = ?res.height,
        fallback = ?res.fallback,
        annotated = som_snap.is_some(),
        "desktop_screenshot captured"
    );

    let mut summary = format!("Captured {}", res.meta);
    if let Some(fb) = &res.fallback {
        summary.push_str(&format!(" (fallback: \"{}\")", fb));
    }
    if let Some(snap) = som_snap {
        let brief: Vec<String> = snap
            .elements
            .iter()
            .take(60)
            .map(|e| format!("{} [{}] {}", e.id, e.control_type, e.name))
            .collect();
        summary.push_str(&format!(
            "\nSet-of-Mark elements ({} cached for desktop_ui_act/desktop_input):\n{}",
            snap.elements.len(),
            brief.join("\n")
        ));
    }

    Ok(vec![
        Content::image(res.base64, res.mime_type),
        Content::text(summary),
    ])
}

async fn tool_desktop_ui_tree(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let window_title = arg_str(args, "window_title");
    let pid = arg_u64(args, "pid").map(|v| v as u32);
    let max_depth = arg_u64(args, "max_depth").unwrap_or(5).clamp(1, 10) as u32;
    let max_elements = arg_u64(args, "max_elements").unwrap_or(120).clamp(1, 300) as u32;
    let interactive_only = arg_bool(args, "interactive_only").unwrap_or(true);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    let snap = crate::desktop_uia::read_ui_tree(
        &desktop_policy,
        window_title,
        pid,
        max_depth,
        max_elements,
        interactive_only,
    )
    .await?;

    state.ui_cache.store(&client.token_name, snap.clone()).await;
    Ok(serde_json::to_string_pretty(&snap)?)
}

async fn tool_desktop_ui_act(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let element_id = arg_str(args, "element_id")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'element_id'"))?;
    let action = arg_str(args, "action")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'action'"))?;
    let value = arg_str(args, "value");
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);
    let confirm_sensitive = arg_bool(args, "confirm_sensitive").unwrap_or(false);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    let (snap, el) = state
        .ui_cache
        .resolve_element(&client.token_name, element_id)
        .await
        .ok_or_else(|| {
            anyhow!(
                "ELEMENT_NOT_FOUND: '{}' not found in recent desktop_ui_tree cache. Call desktop_ui_tree first.",
                element_id
            )
        })?;

    crate::desktop_uia::execute_ui_act(
        &desktop_policy,
        &snap,
        &el,
        action,
        value,
        dry_run,
        confirm_sensitive,
    )
    .await
}

async fn tool_desktop_input(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let mode_str = arg_str(args, "mode").unwrap_or("dry_run").trim().to_ascii_lowercase();
    let mode = match mode_str.as_str() {
        "dry_run" => crate::config::DesktopExecutionMode::DryRun,
        "drive" => crate::config::DesktopExecutionMode::Drive,
        other => bail!("INVALID_ARGUMENT: mode must be 'dry_run' or 'drive', got '{}'", other),
    };
    let confirm_sensitive = arg_bool(args, "confirm_sensitive").unwrap_or(false);

    let raw_actions = args
        .get("actions")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'actions'"))?;
    let actions: Vec<crate::desktop_uia::DesktopInputAction> =
        serde_json::from_value(raw_actions.clone())
            .map_err(|e| anyhow!("INVALID_ARGUMENT: invalid 'actions' array: {}", e))?;

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    crate::desktop_uia::check_desktop_mode_ceiling(&desktop_policy, mode)?;
    let steps = crate::desktop_uia::resolve_and_validate_input_actions(
        &desktop_policy,
        &state.ui_cache,
        &client.token_name,
        &actions,
        confirm_sensitive,
    )
    .await?;

    if mode == crate::config::DesktopExecutionMode::DryRun {
        let lines: Vec<String> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}", i + 1, s.summary))
            .collect();
        return Ok(format!(
            "DRY_RUN ({} step(s), no OS input injected):\n{}",
            steps.len(),
            lines.join("\n")
        ));
    }

    crate::desktop_uia::execute_drive_input_steps(state, &steps).await
}

async fn tool_desktop_close_window(args: &JsonObject) -> Result<String> {
    let opts = desktop::CloseWindowOptions {
        window_title: arg_str(args, "window_title").map(String::from),
        pid: arg_u64(args, "pid").map(|v| v as u32),
        process_name: arg_str(args, "process_name").map(String::from),
        wait_ms: arg_u64(args, "wait_ms"),
    };
    let res = desktop::close_desktop_window(opts).await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

async fn tool_desktop_clipboard(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let action = arg_str(args, "action")
        .ok_or_else(|| anyhow!("missing required parameter 'action' ('read' or 'write')"))?;
    match action {
        "read" => {
            let text = desktop::clipboard_read().await?;
            Ok(text)
        }
        "write" => {
            if state.config.read().await.security.mode == SecurityMode::Readonly {
                bail!("READONLY_MODE: desktop_clipboard write is blocked while server is in global readonly mode");
            }
            let text = arg_str(args, "text")
                .ok_or_else(|| anyhow!("missing required parameter 'text' for clipboard write"))?;
            desktop::clipboard_write(text).await?;
            Ok(format!("Wrote {} bytes to system clipboard", text.len()))
        }
        other => bail!("invalid clipboard action '{}': expected 'read' or 'write'", other),
    }
}

async fn tool_desktop_open(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let target = arg_str(args, "target")
        .ok_or_else(|| anyhow!("missing required parameter 'target'"))?
        .trim();
    if target.is_empty() {
        bail!("'target' must not be empty");
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        let parsed = url::Url::parse(target)
            .map_err(|e| anyhow!("INVALID_URL: '{}': {}", target, e))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("INVALID_URL_SCHEME: only http/https allowed");
        }
        desktop::open_with_default_app(parsed.as_str()).await?;
        return Ok(format!("Opened URL '{}'", parsed.as_str()));
    }

    // Local file/folder MUST reside inside an authorized workspace
    let ws = workspace_arg(args);
    let canonical_ws = {
        let cfg = state.config.read().await;
        cfg.find_workspace(ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| ws.to_string())
    };
    check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, &canonical_ws, target, false)?
    };
    if !resolved.abs_path.exists() {
        bail!("PATH_NOT_FOUND: '{}' does not exist in workspace '{}'", resolved.rel_path, resolved.workspace_name);
    }
    check_desktop_open_extension(&resolved.abs_path)?;
    let abs_str = crate::config::normalize_display_path(&resolved.abs_path.to_string_lossy());
    desktop::open_with_default_app(&abs_str).await?;
    Ok(format!("Opened '{}' in workspace '{}'", resolved.rel_path, resolved.workspace_name))
}

async fn tool_desktop_launch_app(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let app_name = arg_str(args, "app_name")
        .ok_or_else(|| anyhow!("missing required parameter 'app_name'"))?
        .trim();
    if app_name.is_empty() {
        bail!("'app_name' must not be empty");
    }

    let entry = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        let found = policy
            .allowed_apps
            .iter()
            .find(|a| a.alias.eq_ignore_ascii_case(app_name))
            .cloned();
        match found {
            Some(e) => e,
            None => {
                let aliases: Vec<&str> = policy.allowed_apps.iter().map(|a| a.alias.as_str()).collect();
                bail!(
                    "APP_NOT_WHITELISTED: '{}' is not in allowed_apps {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> 受控本机应用白名单 and register an alias + executable path.",
                    app_name,
                    aliases,
                    policy.name,
                    policy.id,
                    policy.name
                );
            }
        }
    };

    let pid = desktop::launch_whitelisted_app(&entry.path, &entry.args).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "status": "launched",
        "alias": entry.alias,
        "path": entry.path,
        "pid": pid,
    }))?)
}

fn validate_service_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        bail!("INVALID_SERVICE_NAME: service_name must be 1..=128 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ' '))
    {
        bail!("INVALID_SERVICE_NAME: '{}' contains disallowed characters", trimmed);
    }
    Ok(trimmed)
}

async fn run_service_cmd(program: &str, argv: &[&str]) -> Result<(bool, i32, String)> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(argv).stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow!("service command '{}' timed out", program))??;
    let code = out.status.code().unwrap_or(-1);
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok((out.status.success(), code, text.trim().to_string()))
}

async fn tool_sys_service_control(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let raw_name = arg_str(args, "service_name")
        .ok_or_else(|| anyhow!("missing required parameter 'service_name'"))?;
    let service_name = validate_service_name(raw_name)?.to_string();
    let action = arg_str(args, "action").unwrap_or("status").trim().to_ascii_lowercase();
    if !matches!(action.as_str(), "status" | "start" | "stop" | "restart") {
        bail!("INVALID_ACTION: '{}' (expected status|start|stop|restart)", action);
    }

    if action != "status" {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        let allowed = policy.allowed_services.iter().any(|s| {
            #[cfg(target_os = "windows")]
            {
                s.eq_ignore_ascii_case(&service_name)
            }
            #[cfg(not(target_os = "windows"))]
            {
                s == &service_name
            }
        });
        if !allowed {
            bail!(
                "SERVICE_NOT_WHITELISTED: service '{}' is not in allowed_services {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> 受控本机服务白名单 and add '{}'.",
                service_name,
                policy.allowed_services,
                policy.name,
                policy.id,
                policy.name,
                service_name
            );
        }
    }

    let is_elevated = is_process_elevated();
    let (ok, exit_code, output) = {
        #[cfg(target_os = "windows")]
        {
            match action.as_str() {
                "status" => run_service_cmd("sc", &["query", &service_name]).await?,
                "start" => run_service_cmd("sc", &["start", &service_name]).await?,
                "stop" => run_service_cmd("sc", &["stop", &service_name]).await?,
                "restart" => {
                    let (stop_ok, stop_code, stop_out) =
                        run_service_cmd("sc", &["stop", &service_name]).await?;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let (start_ok, start_code, start_out) =
                        run_service_cmd("sc", &["start", &service_name]).await?;
                    (
                        start_ok,
                        if start_ok { 0 } else if !stop_ok { stop_code } else { start_code },
                        format!("[stop exit={}]\n{}\n\n[start exit={}]\n{}", stop_code, stop_out, start_code, start_out),
                    )
                }
                _ => unreachable!(),
            }
        }
        #[cfg(target_os = "linux")]
        {
            run_service_cmd("systemctl", &[&action, &service_name]).await?
        }
        #[cfg(target_os = "macos")]
        {
            match action.as_str() {
                "status" => run_service_cmd("launchctl", &["list", &service_name]).await?,
                "start" => run_service_cmd("launchctl", &["start", &service_name]).await?,
                "stop" => run_service_cmd("launchctl", &["stop", &service_name]).await?,
                "restart" => {
                    let _ = run_service_cmd("launchctl", &["stop", &service_name]).await;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    run_service_cmd("launchctl", &["start", &service_name]).await?
                }
                _ => unreachable!(),
            }
        }
    };

    let elevation_hint = if !ok && action != "status" && !is_elevated {
        if cfg!(target_os = "windows") {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），受保护的系统服务启停通常需要管理员权限（UAC）或预先调整服务 DACL。")
        } else if cfg!(target_os = "macos") {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），系统级 launchd 服务（/Library/LaunchDaemons）启停通常需要 root/sudo 权限，用户级 LaunchAgents 可直接操作。")
        } else {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），系统级 systemd 服务启停通常需要 sudo 或 polkit 授权。")
        }
    } else {
        None
    };

    Ok(serde_json::to_string_pretty(&json!({
        "service_name": service_name,
        "action": action,
        "ok": ok,
        "exit_code": exit_code,
        "is_elevated": is_elevated,
        "elevation_hint": elevation_hint,
        "output": output,
    }))?)
}

const BLOCKED_DESKTOP_OPEN_EXTENSIONS: &[&str] = &[
    "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msc",
    "reg", "scr", "com", "pif", "msi", "sh", "bash", "zsh", "command",
];

/// Block opening executable scripts or installers via `desktop_open` so it cannot be abused
/// to bypass `shell_whitelist` by writing a temporary `.bat`/`.ps1`/`.sh` file inside a workspace.
fn check_desktop_open_extension(path: &Path) -> Result<()> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let lower = ext.to_ascii_lowercase();
        if BLOCKED_DESKTOP_OPEN_EXTENSIONS.contains(&lower.as_str()) {
            bail!(
                "DESKTOP_OPEN_BLOCKED_EXT: opening script/installer '.{}' via desktop_open is blocked to prevent bypassing shell_whitelist. Use shell_exec with a whitelisted command instead.",
                lower
            );
        }
    }
    Ok(())
}

// =========================================================================
// High-Throughput Batch Tools (Module 5)
// =========================================================================

fn glob_to_regex(glob: &str) -> Result<Regex> {
    let mut re = String::from("^");
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    re.push_str(".*");
                    i += 2;
                    continue;
                } else {
                    re.push_str("[^/]*");
                }
            }
            '?' => re.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                re.push('\\');
                re.push(chars[i]);
            }
            c => re.push(c),
        }
        i += 1;
    }
    re.push('$');
    Regex::new(&re).map_err(|e| anyhow!("invalid glob '{}': {}", glob, e))
}

async fn tool_fs_batch_search(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let ws = workspace_arg(args).to_string();
    let queries_val = args
        .get("queries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'queries'"))?;
    if queries_val.is_empty() {
        bail!("'queries' must contain at least 1 query");
    }
    if queries_val.len() > 20 {
        bail!("BATCH_LIMIT_EXCEEDED: 'queries' supports at most 20 queries per call");
    }

    struct SearchSpec {
        idx: usize,
        kind: String,
        pattern: String,
        root: std::path::PathBuf,
        abs_path: std::path::PathBuf,
    }

    let mut specs = Vec::with_capacity(queries_val.len());
    {
        let cfg = state.config.read().await;
        for (idx, qv) in queries_val.iter().enumerate() {
            let Some(obj) = qv.as_object() else {
                bail!("query[{}] must be an object", idx);
            };
            let kind = obj
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("literal")
                .to_ascii_lowercase();
            let pattern = obj
                .get("pattern")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("query[{}] missing 'pattern'", idx))?
                .to_string();
            let rel = obj.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let resolved = resolve_workspace_path(&cfg, &ws, rel, false)?;
            specs.push(SearchSpec {
                idx,
                kind,
                pattern,
                root: resolved.root,
                abs_path: resolved.abs_path,
            });
        }
    }

    let mut handles = Vec::with_capacity(specs.len());
    for spec in specs {
        handles.push(tokio::task::spawn_blocking(move || -> (usize, String) {
            let header = format!("### Query #{} [{}] `{}`\n", spec.idx + 1, spec.kind, spec.pattern);
            let mut builder = WalkBuilder::new(&spec.abs_path);
            builder
                .hidden(false)
                .git_ignore(true)
                .add_custom_ignore_filename(".mcpignore");

            let mut hits = Vec::new();
            match spec.kind.as_str() {
                "glob" => {
                    let re = match glob_to_regex(&spec.pattern) {
                        Ok(r) => r,
                        Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                    };
                    for entry in builder.build().flatten() {
                        let p = entry.path();
                        if p == spec.abs_path {
                            continue;
                        }
                        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                        if is_mcpignored(&spec.root, p, is_dir) {
                            continue;
                        }
                        let rel = p
                            .strip_prefix(&spec.root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .replace('\\', "/");
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if re.is_match(&rel) || re.is_match(fname) {
                            hits.push(if is_dir { format!("{}/", rel) } else { rel });
                            if hits.len() >= 60 {
                                break;
                            }
                        }
                    }
                }
                "regex" | "literal" => {
                    let re_opt = if spec.kind == "regex" {
                        match Regex::new(&spec.pattern) {
                            Ok(r) => Some(r),
                            Err(e) => return (spec.idx, format!("{}ERROR: {}\n", header, e)),
                        }
                    } else {
                        None
                    };
                    for entry in builder.build().flatten() {
                        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                            continue;
                        }
                        let p = entry.path();
                        if is_mcpignored(&spec.root, p, false) {
                            continue;
                        }
                        if entry.metadata().map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(false) {
                            continue;
                        }
                        let Ok(content) = std::fs::read_to_string(p) else {
                            continue;
                        };
                        let rel = p
                            .strip_prefix(&spec.root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .replace('\\', "/");
                        for (i, line) in content.lines().enumerate() {
                            let matched = match &re_opt {
                                Some(r) => r.is_match(line),
                                None => line.contains(&spec.pattern),
                            };
                            if matched {
                                hits.push(format!("{}:{}: {}", rel, i + 1, line.trim()));
                                if hits.len() >= 40 {
                                    break;
                                }
                            }
                        }
                        if hits.len() >= 40 {
                            break;
                        }
                    }
                }
                other => {
                    return (
                        spec.idx,
                        format!("{}ERROR: unsupported kind '{}' (use literal|regex|glob)\n", header, other),
                    );
                }
            }

            if hits.is_empty() {
                (spec.idx, format!("{}(no matches)\n", header))
            } else {
                (spec.idx, format!("{}{}\n", header, hits.join("\n")))
            }
        }));
    }

    let mut sections = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            sections.push(item);
        }
    }
    sections.sort_by_key(|(i, _)| *i);
    let combined = sections
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n");

    Ok(format_bounded_output(
        &combined,
        SMART_OUTPUT_BYTES,
        &state.logs_dir(),
        "batch_search",
    ))
}

async fn tool_fs_quick_outline(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let paths_val = args
        .get("paths")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'paths'"))?;
    if paths_val.is_empty() {
        bail!("'paths' must contain at least 1 path");
    }
    if paths_val.len() > 40 {
        bail!("BATCH_LIMIT_EXCEEDED: 'paths' supports at most 40 files per call");
    }

    let mut resolved_list = Vec::with_capacity(paths_val.len());
    {
        let cfg = state.config.read().await;
        for item in paths_val {
            if let Some(rel) = item.as_str() {
                resolved_list.push((rel.to_string(), resolve_workspace_path(&cfg, ws, rel, false)));
            }
        }
    }

    let out = tokio::task::spawn_blocking(move || -> String {
        use std::sync::OnceLock;
        static RUST_RE: OnceLock<Regex> = OnceLock::new();
        static TS_RE: OnceLock<Regex> = OnceLock::new();
        static PY_RE: OnceLock<Regex> = OnceLock::new();
        static GO_RE: OnceLock<Regex> = OnceLock::new();
        static JAVA_RE: OnceLock<Regex> = OnceLock::new();
        static MD_RE: OnceLock<Regex> = OnceLock::new();

        let rust_re = RUST_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|struct|enum|trait|impl|mod|const|type)\s+[A-Za-z_][A-Za-z0-9_<>:]*").unwrap()
        });
        let ts_re = TS_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function|class|interface|type|enum|const\s+[A-Za-z_][A-Za-z0-9_]*\s*=\s*(?:async\s*)?\()").unwrap()
        });
        let py_re = PY_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:async\s+)?(?:def|class)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let go_re = GO_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:func\s+(?:\([^)]+\)\s*)?[A-Za-z_][A-Za-z0-9_]*|type\s+[A-Za-z_][A-Za-z0-9_]*\s+(?:struct|interface))").unwrap()
        });
        let java_re = JAVA_RE.get_or_init(|| {
            Regex::new(r"^\s*(?:public|private|protected)?\s*(?:static\s+)?(?:final\s+)?(?:abstract\s+)?(?:class|interface|enum|record)\s+[A-Za-z_][A-Za-z0-9_]*").unwrap()
        });
        let md_re = MD_RE.get_or_init(|| Regex::new(r"^#{1,6}\s+.+").unwrap());

        let mut buf = String::new();
        for (rel_raw, res) in resolved_list {
            match res {
                Ok(r) => {
                    let ext = r
                        .abs_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let Ok(content) = std::fs::read_to_string(&r.abs_path) else {
                        buf.push_str(&format!("## {} [unreadable]\n\n", r.rel_path));
                        continue;
                    };
                    let total_lines = content.lines().count();
                    let mut syms = Vec::new();
                    for (idx, line) in content.lines().enumerate() {
                        let matched = match ext.as_str() {
                            "rs" => rust_re.is_match(line),
                            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => ts_re.is_match(line),
                            "py" => py_re.is_match(line),
                            "go" => go_re.is_match(line),
                            "java" | "kt" => java_re.is_match(line),
                            "md" | "markdown" => md_re.is_match(line),
                            _ => rust_re.is_match(line) || ts_re.is_match(line) || py_re.is_match(line) || md_re.is_match(line),
                        };
                        if matched {
                            let snippet = line.trim();
                            let short = if snippet.len() > 100 {
                                let mut c = 100;
                                while c > 0 && !snippet.is_char_boundary(c) {
                                    c -= 1;
                                }
                                format!("{}...", &snippet[..c])
                            } else {
                                snippet.to_string()
                            };
                            syms.push(format!("  L{}: {}", idx + 1, short));
                            if syms.len() >= 120 {
                                syms.push("  ... (outline truncated at 120 items)".to_string());
                                break;
                            }
                        }
                    }
                    buf.push_str(&format!("## {} ({} lines)\n", r.rel_path, total_lines));
                    if syms.is_empty() {
                        buf.push_str("  (no top-level symbols matched)\n\n");
                    } else {
                        buf.push_str(&syms.join("\n"));
                        buf.push_str("\n\n");
                    }
                }
                Err(e) => {
                    buf.push_str(&format!("## {} [ERROR: {}]\n\n", rel_raw, e));
                }
            }
        }
        buf
    })
    .await?;

    Ok(out)
}

async fn tool_fs_apply_edits(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let token_name = client.token_name.as_str();
    let ws = workspace_arg(args).to_string();
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);
    let verify_cmd = arg_str(args, "verify_command")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let edits_val = args
        .get("edits")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'edits'"))?;
    if edits_val.is_empty() {
        bail!("'edits' must contain at least 1 edit hunk");
    }

    struct EditItem {
        resolved: crate::security::ResolvedPath,
        old_str: String,
        new_str: String,
        expected: Option<usize>,
    }

    let mut items = Vec::with_capacity(edits_val.len());
    {
        let cfg = state.config.read().await;
        for (i, ev) in edits_val.iter().enumerate() {
            let Some(obj) = ev.as_object() else {
                bail!("edits[{}] must be an object", i);
            };
            let rel = obj
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'path'", i))?;
            let old_str = obj
                .get("old_str")
                .or_else(|| obj.get("old_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'old_str'", i))?
                .to_string();
            let new_str = obj
                .get("new_str")
                .or_else(|| obj.get("new_text"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("edits[{}] missing 'new_str'", i))?
                .to_string();
            let expected = obj
                .get("expected_replacements")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let resolved = resolve_workspace_path(&cfg, &ws, rel, !dry_run)?;
            items.push(EditItem {
                resolved,
                old_str,
                new_str,
                expected,
            });
        }
    }

    // Acquire per-file exclusive locks in sorted unique path order (prevents deadlocks)
    let mut unique_paths: Vec<std::path::PathBuf> = items
        .iter()
        .map(|it| it.resolved.abs_path.clone())
        .collect();
    unique_paths.sort();
    unique_paths.dedup();
    let mut _guards = Vec::with_capacity(unique_paths.len());
    for p in &unique_paths {
        _guards.push(state.file_lock(p).lock_owned().await);
    }

    // Load original content per unique file and stage all hunks in memory first
    let mut originals: HashMap<std::path::PathBuf, String> = HashMap::new();
    let mut staged: HashMap<std::path::PathBuf, String> = HashMap::new();
    let mut meta_by_path: HashMap<std::path::PathBuf, (String, String)> = HashMap::new();
    for it in &items {
        if !originals.contains_key(&it.resolved.abs_path) {
            let content = tokio::fs::read_to_string(&it.resolved.abs_path).await?;
            originals.insert(it.resolved.abs_path.clone(), content.clone());
            staged.insert(it.resolved.abs_path.clone(), content);
            meta_by_path.insert(
                it.resolved.abs_path.clone(),
                (
                    it.resolved.workspace_name.clone(),
                    it.resolved.rel_path.clone(),
                ),
            );
        }
    }

    let mut all_diffs = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        let cur = staged.get(&it.resolved.abs_path).unwrap().clone();
        match apply_eol_normalized_patch(
            &cur,
            &it.resolved.rel_path,
            &it.old_str,
            &it.new_str,
            false,
            it.expected,
        ) {
            Ok((updated, _occ, diff)) => {
                staged.insert(it.resolved.abs_path.clone(), updated);
                all_diffs.push(diff);
            }
            Err(e) => {
                bail!(
                    "BATCH_EDIT_FAILED at edits[{}] ('{}') — no files were modified:\n{}",
                    idx,
                    it.resolved.rel_path,
                    e
                );
            }
        }
    }

    if dry_run {
        return Ok(format!(
            "DRY RUN succeeded ({} edit(s) across {} file(s); no files modified)\n\n{}",
            items.len(),
            unique_paths.len(),
            all_diffs.join("\n")
        ));
    }

    // Commit atomically with shared batch_id; rollback written files if any write fails
    let batch_id = uuid::Uuid::new_v4().to_string();
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut snap_ids = Vec::new();

    for p in &unique_paths {
        let orig = originals.get(p).unwrap();
        let next = staged.get(p).unwrap();
        if orig == next {
            continue;
        }
        let (ws_name, rel_path) = meta_by_path.get(p).unwrap();
        let task_id = infer_active_task_id(state, &ws, ws_name).await;
        let snap_id = state.db.insert_snapshot_with_task(
            &batch_id,
            token_name,
            ws_name,
            rel_path,
            &p.to_string_lossy(),
            "patch",
            true,
            Some(orig.as_bytes()),
            &task_id,
        )?;
        snap_ids.push(snap_id);
        if let Err(e) = tokio::fs::write(p, next.as_bytes()).await {
            // Rollback previously written files in this batch
            for wp in &written {
                if let Some(prev) = originals.get(wp) {
                    let _ = tokio::fs::write(wp, prev.as_bytes()).await;
                }
            }
            bail!(
                "BATCH_COMMIT_FAILED writing '{}': {} (rolled back {} file(s))",
                rel_path,
                e,
                written.len()
            );
        }
        written.push(p.clone());
        state.mark_file_read(token_name, p).await;
    }

    let mut report = format!(
        "Applied {} edit(s) across {} file(s) (batch_id={}, snapshots={:?})\n\n{}",
        items.len(),
        written.len(),
        batch_id,
        snap_ids,
        all_diffs.join("\n")
    );

    // Optional post-commit verification command (subject to whitelist + global readwrite mode)
    let auto_rollback = args
        .get("auto_rollback_on_verify_fail")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(cmd_str) = verify_cmd {
        let mut v_args = serde_json::Map::new();
        v_args.insert("workspace".to_string(), json!(ws));
        v_args.insert("command".to_string(), json!(cmd_str));
        let v_res = tool_shell_exec(state, client, &v_args).await;
        let verify_failed = match &v_res {
            Ok(v_out) => {
                report.push_str(&format!("\n\n=== verify_command result ===\n{}", v_out));
                // Non-zero exit code reported by shell_exec
                v_out.contains("exit_code:") && !v_out.contains("exit_code: 0")
            }
            Err(e) => {
                report.push_str(&format!("\n\n=== verify_command error ===\n{}", e));
                true
            }
        };
        if verify_failed && auto_rollback {
            match rollback_batch_snapshots(state, &batch_id, None).await {
                Ok(restored) => {
                    report.push_str(&format!(
                        "\n\n=== AUTO_ROLLBACK ===\nverify_command failed; automatically rolled back {} file(s) for batch_id={}: {:?}",
                        restored.len(),
                        batch_id,
                        restored
                    ));
                }
                Err(rb_err) => {
                    report.push_str(&format!(
                        "\n\n=== AUTO_ROLLBACK_ERROR ===\n{}",
                        rb_err
                    ));
                }
            }
        }
    }

    Ok(report)
}

async fn tool_fs_find_files(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let query = arg_str(args, "query")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: query"))?;
    let ext = arg_str(args, "ext")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(crate::fast_find::DEFAULT_FIND_LIMIT)
        .clamp(1, crate::fast_find::MAX_FIND_LIMIT);

    let cfg = state.config.read().await.clone();
    let resolved = resolve_workspace_path(&cfg, ws, rel, false)?;
    let result = crate::fast_find::fast_find_files(crate::fast_find::FastFindOptions {
        workspace_root: resolved.root,
        search_dir: resolved.abs_path,
        query: query.to_string(),
        ext,
        limit,
        force_walk: false,
    })
    .await?;

    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "files[{}](backend={},ms={},truncated={}):",
            result.entries.len(),
            result.backend,
            result.elapsed_ms,
            result.truncated
        )];
        for e in &result.entries {
            if e.is_dir {
                lines.push(format!("{}/", e.path));
            } else {
                lines.push(e.path.clone());
            }
        }
        return Ok(lines.join("\n"));
    }

    Ok(serde_json::to_string_pretty(&result)?)
}

async fn tool_gemini_api_status(state: &Arc<AppState>) -> Result<String> {
    let status = crate::gemini_api::get_status(state).await;
    Ok(serde_json::to_string_pretty(&status)?)
}

async fn tool_gemini_api_run(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let subcommand = arg_str(args, "subcommand")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: subcommand"))?;
    let extra_args: Vec<String> = args
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let timeout_override = args.get("timeout_secs").and_then(|v| v.as_u64());
    let out_rel = arg_str(args, "out_rel_path")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let ws_raw = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut cwd: Option<std::path::PathBuf> = None;
    let mut out_abs: Option<std::path::PathBuf> = None;

    if out_rel.is_some() && ws_raw.is_none() {
        bail!("INVALID_ARGUMENT: 'workspace' is required when 'out_rel_path' is provided");
    }

    if let Some(ws) = ws_raw {
        let cfg = state.config.read().await.clone();
        let canonical_ws = cfg
            .find_workspace(ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| ws.to_string());
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
        let sub_lower = subcommand.to_ascii_lowercase();
        let require_write_cwd = crate::gemini_api::WRITING_SUBCOMMANDS.contains(&sub_lower.as_str());
        let ws_root = resolve_workspace_path(&cfg, ws, ".", require_write_cwd)?;
        cwd = Some(ws_root.abs_path);
        if let Some(rel) = out_rel {
            let resolved_out = resolve_workspace_path(&cfg, ws, rel, true)?;
            out_abs = Some(resolved_out.abs_path);
        }
    }

    let res = crate::gemini_api::run_gemini_api(
        state,
        subcommand,
        extra_args,
        cwd,
        out_abs,
        dry_run,
        timeout_override,
    )
    .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

async fn tool_gemini_web_status(state: &Arc<AppState>) -> Result<String> {
    let cfg = state.config.read().await.gemini_web.clone();
    let status = state.gemini_web.status(&cfg, &state.config_path).await;
    Ok(serde_json::to_string_pretty(&status)?)
}

async fn tool_gemini_web_models(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let cfg = state.config.read().await.gemini_web.clone();
    let cat = state.gemini_web.fetch_catalog(&cfg).await?;
    let compact = args
        .get("compact")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if compact {
        let mut lines = vec![format!(
            "gemini_web_models[{}]{{id|name|thinking|context|max_tokens|accounts}}:",
            cat.models.len()
        )];
        for m in &cat.models {
            lines.push(format!(
                "{}|{}|{}|{}|{}|{}",
                m.id,
                m.display_name,
                if m.thinking_levels.is_empty() {
                    "-".to_string()
                } else {
                    m.thinking_levels.join(",")
                },
                m.context_window
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                m.max_tokens
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                m.available_account_count
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
            ));
        }
        if !cat.unavailable.is_empty() {
            lines.push(format!("unavailable: {}", cat.unavailable.join(", ")));
        }
        return Ok(lines.join("\n"));
    }
    Ok(serde_json::to_string_pretty(&cat)?)
}

async fn tool_gemini_web_chat(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;
    let model = arg_str(args, "model");
    let system_prompt = arg_str(args, "system_prompt");
    let reasoning_effort = arg_str(args, "reasoning_effort");
    let max_tokens = args.get("max_tokens").and_then(|v| v.as_u64());
    let temperature = args.get("temperature").and_then(|v| v.as_f64());
    let cfg = state.config.read().await.gemini_web.clone();
    let res = state
        .gemini_web
        .chat(
            &cfg,
            model,
            prompt,
            system_prompt,
            reasoning_effort,
            max_tokens,
            temperature,
        )
        .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

async fn tool_gemini_web_keepalive(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let cfg = state.config.read().await.gemini_web.clone();
    let res = state
        .gemini_web
        .keepalive(&cfg, &state.config_path, force)
        .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

async fn tool_preview_expose_port(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let port = args
        .get("port")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow!("missing required integer argument: port"))?;
    if port == 0 || port > u16::MAX as u64 {
        bail!("INVALID_PORT: port must be between 1 and 65535");
    }
    let ttl_secs = args
        .get("ttl_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::port_preview::DEFAULT_PREVIEW_TTL_SECS);
    let label = arg_str(args, "label").unwrap_or("").to_string();

    let entry = state.port_previews.expose(
        port as u16,
        ttl_secs,
        label,
        client.token_name.clone(),
        &state.active_bind,
    )?;
    let preview_url = crate::port_preview::build_preview_url(state, &entry).await;
    Ok(serde_json::to_string_pretty(&json!({
        "preview_id": entry.id,
        "port": entry.port,
        "label": entry.label,
        "expires_at": entry.expires_at,
        "preview_url": preview_url,
    }))?)
}

async fn tool_preview_list(state: &Arc<AppState>) -> Result<String> {
    let base = crate::transfer::resolve_transfer_base_url(state).await;
    let items = state.port_previews.list(&base);
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

async fn tool_preview_revoke(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let id = arg_str(args, "preview_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: preview_id"))?;
    if state.port_previews.revoke(id).is_some() {
        Ok(serde_json::to_string_pretty(&json!({
            "revoked": true,
            "preview_id": id,
        }))?)
    } else {
        bail!("NOT_FOUND: port preview '{}' not found or already expired", id);
    }
}

async fn tool_ask_user(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let question = arg_str(args, "question")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: question"))?;
    let options: Vec<String> = args
        .get("options")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let notify_channels: Vec<String> = args
        .get("notify_channels")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let task_id = arg_str(args, "task_id").unwrap_or("").to_string();
    let session_key = arg_str(args, "session_key").unwrap_or("").to_string();
    let ttl_hours = args
        .get("ttl_hours")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::ask_user::DEFAULT_QUESTION_TTL_HOURS);

    let res = crate::ask_user::create_question_and_notify(
        state,
        crate::ask_user::CreateQuestionParams {
            workspace,
            task_id,
            session_key,
            source_agent: client.token_name.clone(),
            question: question.to_string(),
            options,
            ttl_hours,
            notify_channels,
        },
    )
    .await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

async fn tool_ask_user_status(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let qid = arg_str(args, "question_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: question_id"))?;
    match state.db.get_async_question(&qid.to_ascii_uppercase())? {
        Some(q) => Ok(serde_json::to_string_pretty(&q)?),
        None => bail!("NOT_FOUND: async question '{}' not found", qid),
    }
}

async fn tool_ask_user_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let status = arg_str(args, "status");
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20)
        .clamp(1, 200);
    let items = state.db.list_async_questions(status, workspace, limit)?;
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

async fn tool_patrol_heartbeat(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20);
    let payload = crate::patrol::build_heartbeat(state, workspace, limit)?;
    Ok(serde_json::to_string_pretty(&payload)?)
}

async fn tool_patrol_card_upsert(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let card_id = arg_str(args, "card_id").map(str::trim).filter(|s| !s.is_empty());
    let workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let title = arg_str(args, "title").unwrap_or("").trim();
    let check_prompt = arg_str(args, "check_prompt").unwrap_or("").trim();
    if card_id.is_none() && (title.is_empty() || check_prompt.is_empty()) {
        bail!("creating a new patrol card requires both 'title' and 'check_prompt'");
    }
    let cadence_hint = arg_str(args, "cadence_hint").unwrap_or("").trim();
    let priority = crate::patrol::validate_card_priority(arg_str(args, "priority").unwrap_or(""))?;
    let status = crate::patrol::validate_card_status(arg_str(args, "status").unwrap_or(""))?;
    let last_result = arg_str(args, "last_result");
    let mark_checked = args
        .get("mark_checked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let rec = state.db.upsert_patrol_card(
        card_id,
        &workspace,
        title,
        check_prompt,
        cadence_hint,
        &priority,
        &status,
        last_result,
        mark_checked,
    )?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

async fn tool_patrol_directive_create(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let action_raw = arg_str(args, "action")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: action"))?;
    let action = crate::patrol::validate_directive_action(action_raw)?;
    let target_schedule = arg_str(args, "target_schedule").unwrap_or("").trim();
    let cron = arg_str(args, "cron").unwrap_or("").trim();
    let trigger_description = arg_str(args, "trigger_description").unwrap_or("").trim();
    let query_override = arg_str(args, "query_override").unwrap_or("").trim();
    let reason = arg_str(args, "reason").unwrap_or("").trim();

    let rec = state.db.create_schedule_directive(
        &action,
        target_schedule,
        cron,
        trigger_description,
        query_override,
        reason,
    )?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

async fn tool_patrol_directive_ack(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let id = arg_str(args, "directive_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: directive_id"))?;
    let status = arg_str(args, "status").unwrap_or("acked").trim();
    if status != "acked" && status != "rejected" {
        bail!("INVALID_STATUS: status must be 'acked' or 'rejected'");
    }
    let ack_note = arg_str(args, "ack_note").unwrap_or("").trim();
    match state
        .db
        .ack_schedule_directive(&id.to_ascii_uppercase(), status, ack_note)?
    {
        Some(rec) => Ok(serde_json::to_string_pretty(&rec)?),
        None => bail!("NOT_FOUND: schedule directive '{}' not found", id),
    }
}

async fn tool_worker_dispatch(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let ws_name = arg_str(args, "workspace")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: workspace"))?;
    let engine = arg_str(args, "engine")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: engine"))?;
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: prompt"))?;

    let (canonical_ws, ws_root) = {
        let cfg = state.config.read().await;
        let ws = cfg
            .find_workspace(ws_name)
            .ok_or_else(|| anyhow!("WORKSPACE_NOT_FOUND: '{}'", ws_name))?;
        if ws.permission != crate::config::WorkspacePermission::Rw {
            bail!(
                "READ_ONLY_WORKSPACE: worker_dispatch requires RW permission on '{}'",
                ws.name
            );
        }
        (ws.name.clone(), std::path::PathBuf::from(&ws.path))
    };
    check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;

    let task_id = arg_str(args, "task_id").unwrap_or("").to_string();
    let use_worktree = args
        .get("use_worktree")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let preview_port = match args.get("preview_port").and_then(|v| v.as_u64()) {
        Some(p) if p > 0 && p <= u16::MAX as u64 => Some(p as u16),
        Some(_) => bail!("INVALID_PORT: preview_port must be between 1 and 65535"),
        None => None,
    };
    let timeout_secs = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::cli_worker::DEFAULT_WORKER_TIMEOUT_SECS);
    let notify_im = args
        .get("notify_im")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let rec = crate::cli_worker::dispatch_worker(
        state,
        crate::cli_worker::DispatchWorkerParams {
            workspace: canonical_ws,
            workspace_root: ws_root,
            engine: engine.to_string(),
            prompt: prompt.to_string(),
            task_id,
            use_worktree,
            preview_port,
            timeout_secs,
            notify_im,
            requested_by: client.token_name.clone(),
        },
    )
    .await?;
    Ok(serde_json::to_string_pretty(&rec)?)
}

async fn tool_worker_status(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let id = arg_str(args, "worker_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: worker_id"))?;
    match state.db.get_cli_worker(&id.to_ascii_uppercase())? {
        Some(rec) => Ok(serde_json::to_string_pretty(&rec)?),
        None => bail!("NOT_FOUND: cli worker '{}' not found", id),
    }
}

async fn tool_worker_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let status = arg_str(args, "status");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(20);
    let items = state.db.list_cli_workers(workspace, status, limit)?;
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items,
    }))?)
}

async fn atomic_write_bytes(target: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = target.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let tmp_name = format!(
        ".{}.rollback.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        uuid::Uuid::new_v4().simple()
    );
    let staging = target.with_file_name(tmp_name);
    let write_res: Result<()> = async {
        let mut f = tokio::fs::File::create(&staging).await?;
        f.write_all(bytes).await?;
        f.flush().await?;
        f.sync_all().await?;
        Ok(())
    }
    .await;
    if let Err(e) = write_res {
        let _ = tokio::fs::remove_file(&staging).await;
        return Err(e);
    }
    if let Err(e) = tokio::fs::rename(&staging, target).await {
        let _ = tokio::fs::remove_file(&staging).await;
        return Err(e.into());
    }
    Ok(())
}

async fn rollback_batch_snapshots(
    state: &Arc<AppState>,
    batch_id: &str,
    allowed_workspaces: Option<&[String]>,
) -> Result<Vec<String>> {
    let ids = state.db.list_snapshot_ids_by_batch(batch_id)?;
    if ids.is_empty() {
        bail!("NOT_FOUND: no snapshots found for batch_id '{}'", batch_id);
    }
    let mut snaps = Vec::with_capacity(ids.len());
    for sid in ids {
        if let Some(snap) = state.db.get_snapshot(sid)? {
            if let Some(allowed) = allowed_workspaces {
                check_workspace_access(allowed, &snap.summary.workspace)?;
            }
            snaps.push((sid, snap));
        }
    }
    let mut restored = Vec::new();
    for (sid, snap) in snaps {
        let target = std::path::PathBuf::from(&snap.summary.abs_path);
        if snap.summary.existed {
            if let Some(blob) = snap.original_blob {
                atomic_write_bytes(&target, &blob).await?;
            }
        } else if target.exists() {
            let _ = tokio::fs::remove_file(&target).await;
        }
        let _ = state.db.mark_snapshot_rolled_back(sid);
        restored.push(snap.summary.rel_path);
    }
    Ok(restored)
}

async fn tool_fs_rollback_batch(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let batch_id = arg_str(args, "batch_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: batch_id"))?;
    let restored =
        rollback_batch_snapshots(state, batch_id, Some(&client.allowed_workspaces)).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "rolled_back": true,
        "batch_id": batch_id,
        "restored_count": restored.len(),
        "restored_files": restored,
    }))?)
}

async fn tool_run_timeline(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let keyword = arg_str(args, "keyword").map(str::trim).filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(15)
        .clamp(1, 50);

    let conversations = state
        .db
        .list_agent_conversations(workspace, keyword, limit)?;
    let snapshots = state
        .db
        .list_snapshots(workspace, None, keyword, None, limit as i64)?;
    let workers = state.db.list_cli_workers(workspace, None, limit)?;
    let patrol_cards = state.db.list_patrol_cards(Some("active"), workspace, limit)?;

    Ok(serde_json::to_string_pretty(&json!({
        "workspace": workspace.unwrap_or("all"),
        "keyword": keyword.unwrap_or(""),
        "conversation_count": conversations.len(),
        "snapshot_count": snapshots.len(),
        "worker_count": workers.len(),
        "active_patrol_count": patrol_cards.len(),
        "conversations": conversations,
        "snapshots": snapshots,
        "workers": workers,
        "patrol_cards": patrol_cards,
    }))?)
}

async fn tool_bot_templates() -> Result<String> {
    let templates = crate::bot_factory::builtin_bot_templates();
    Ok(serde_json::to_string_pretty(&json!({
        "count": templates.len(),
        "templates": templates,
    }))?)
}

async fn tool_bot_create(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let bot_id = arg_str(args, "bot_id").map(str::trim).filter(|s| !s.is_empty());
    let tpl = arg_str(args, "template_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|tid| {
            crate::bot_factory::find_template(tid)
                .ok_or_else(|| anyhow!("TEMPLATE_NOT_FOUND: '{}'", tid))
        })
        .transpose()?;

    let workspace = arg_str(args, "workspace").unwrap_or("").trim().to_string();
    if !workspace.is_empty() {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(&workspace)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| workspace.clone())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }

    let name = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.name))
        .unwrap_or("");
    let role = tpl.as_ref().map(|t| t.role).unwrap_or("custom");
    let prompt = arg_str(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.default_prompt))
        .unwrap_or("");
    if bot_id.is_none() && (name.is_empty() || prompt.is_empty()) {
        bail!("creating a Bot requires either 'template_id' or both 'name' and 'prompt'");
    }
    let tool_profile = arg_str(args, "tool_profile")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.tool_profile))
        .unwrap_or("");
    let autonomy_raw = arg_str(args, "autonomy_level")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.autonomy_level))
        .unwrap_or("");
    let autonomy = crate::bot_factory::validate_autonomy_level(autonomy_raw)?;
    let notify_condition = arg_str(args, "notify_condition")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.notify_condition))
        .unwrap_or("");
    let cadence_hint = tpl.as_ref().map(|t| t.cadence_hint).unwrap_or("");
    let cooldown_mins = args
        .get("cooldown_mins")
        .and_then(|v| v.as_i64())
        .or_else(|| tpl.as_ref().map(|t| t.cooldown_mins));
    let max_failures = args
        .get("max_failures")
        .and_then(|v| v.as_i64())
        .or_else(|| tpl.as_ref().map(|t| t.max_failures));
    let memory_notes = arg_str(args, "memory_notes");
    let watermark = arg_str(args, "watermark");
    let active_window_hours = args.get("active_window_hours").and_then(|v| v.as_i64());
    let status = crate::bot_factory::validate_bot_status(arg_str(args, "status").unwrap_or(""))?;

    let mut rec = state.db.upsert_bot_blueprint(
        bot_id,
        name,
        role,
        &workspace,
        tool_profile,
        &autonomy,
        prompt,
        notify_condition,
        cadence_hint,
        cooldown_mins,
        memory_notes,
        max_failures,
        &status,
    )?;
    if watermark.is_some() || active_window_hours.is_some() {
        if let Some(updated) = state.db.update_bot_blueprint_patrol_state(
            &rec.id,
            watermark,
            active_window_hours,
            None,
        )? {
            rec = updated;
        }
    }
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let target_owner = explicit_owner.or(caller_account.as_deref());
    if let Some(owner) = target_owner {
        if bot_id.is_none() || explicit_owner.is_some() {
            if let Some(updated) = state.db.set_bot_owner_account(&rec.id, owner)? {
                rec = updated;
            }
        }
    }
    Ok(serde_json::to_string_pretty(&rec)?)
}

fn parse_bot_ids_value(val: Option<&serde_json::Value>) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        Some(serde_json::Value::Array(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    for part in s.split(',') {
                        let t = part.trim().to_ascii_uppercase();
                        if !t.is_empty() {
                            out.push(t);
                        }
                    }
                }
            }
        }
        Some(serde_json::Value::String(s)) => {
            for part in s.split(',') {
                let t = part.trim().to_ascii_uppercase();
                if !t.is_empty() {
                    out.push(t);
                }
            }
        }
        _ => {}
    }
    out.sort();
    out.dedup();
    out
}

async fn tool_bot_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let status = arg_str(args, "status");
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(50);
    let mut items = state.db.list_bot_blueprints(status, workspace, 200)?;
    let effective_owner = match explicit_owner {
        Some("all") | Some("*") => None,
        Some(o) => Some(o.to_string()),
        None => caller_account.clone(),
    };
    if let Some(ref owner) = effective_owner {
        items.retain(|b| b.owner_account.trim() == owner.as_str());
    }
    items.truncate(limit.clamp(1, 200));
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "caller_account": caller_account.unwrap_or_default(),
        "effective_owner_account": effective_owner.unwrap_or_else(|| "all".to_string()),
        "items": items,
    }))?)
}

async fn tool_bot_heartbeat(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let workspace = arg_str(args, "workspace").map(str::trim).filter(|s| !s.is_empty());
    if let Some(ws) = workspace {
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(50);
    let peer_client = arg_str(args, "peer_client")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let owner_account = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let mut bot_ids = parse_bot_ids_value(args.get("bot_ids"));
    if let Some(single_id) = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        bot_ids.push(single_id.to_ascii_uppercase());
    }
    let include_global = args
        .get("include_global")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let verify_only = args
        .get("verify_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let payload = crate::bot_factory::build_bot_heartbeat_scoped(
        state,
        crate::bot_factory::BotHeartbeatOptions {
            workspace,
            limit,
            peer_client,
            owner_account,
            caller_account: caller_account.as_deref(),
            bot_ids,
            include_global,
            verify_only,
        },
    )?;
    Ok(serde_json::to_string_pretty(&payload)?)
}

async fn tool_bot_record_run(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let bot_id = arg_str(args, "bot_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: bot_id"))?;
    let outcome = arg_str(args, "outcome")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required argument: outcome"))?;
    let summary = arg_str(args, "summary").unwrap_or("").trim();
    let memory_notes = arg_str(args, "memory_notes");
    let watermark = arg_str(args, "watermark");
    let pending_publish = arg_str(args, "pending_publish");

    // Cross-account write protection: prevent Account B from recording runs on Account A's Bot
    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    if let Some(ref caller) = caller_account {
        if let Some(existing) = state.db.get_bot_blueprint(&bot_id.to_ascii_uppercase())? {
            let b_owner = existing.owner_account.trim();
            if !b_owner.is_empty() && b_owner != caller.as_str() {
                bail!(
                    "ACCOUNT_MISMATCH: Bot '{}' 属于 AI 账号 '{}'，当前连接账号 '{}' 无权回写其运行记录，避免跨账号错乱。",
                    existing.id,
                    b_owner,
                    caller
                );
            }
        }
    }

    match crate::bot_factory::record_run_and_alert_if_tripped(
        state,
        bot_id,
        outcome,
        summary,
        memory_notes,
        watermark,
        pending_publish,
    )
    .await?
    {
        Some((bot, tripped)) => Ok(serde_json::to_string_pretty(&json!({
            "ok": true,
            "tripped_circuit_breaker": tripped,
            "bot": bot,
        }))?),
        None => bail!("NOT_FOUND: bot '{}' not found", bot_id),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

async fn tool_bot_schedule_sync(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const MAX_SYNC_ITEMS: usize = 50;
    let default_peer_raw = arg_str(args, "peer_client")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Web AI");
    let default_peer = truncate_chars(default_peer_raw, 64);

    let caller_account = {
        let cfg = state.config.read().await;
        crate::security::resolve_caller_account_key(&cfg, client)
    };
    let explicit_owner = arg_str(args, "owner_account")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let (Some(req_owner), Some(ref caller)) = (explicit_owner, &caller_account) {
        if req_owner != caller.as_str() {
            bail!(
                "ACCOUNT_MISMATCH: 当前连接的 AI 授权账号 ({}) 与 bot_schedule_sync 指定的 owner_account ({}) 不一致，已拒绝写入错误账号。",
                caller,
                req_owner
            );
        }
    }
    let effective_owner = explicit_owner
        .map(str::to_string)
        .or(caller_account.clone())
        .unwrap_or_default();
    let default_bot_ids = parse_bot_ids_value(args.get("bot_ids")).join(",");

    let mut synced = Vec::new();
    if let Some(arr) = args.get("schedules").and_then(|v| v.as_array()) {
        if arr.len() > MAX_SYNC_ITEMS {
            bail!(
                "TOO_MANY_SCHEDULES: max {} schedules per bot_schedule_sync call (got {})",
                MAX_SYNC_ITEMS,
                arr.len()
            );
        }
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let name = truncate_chars(
                obj.get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or(""),
                160,
            );
            if name.is_empty() {
                continue;
            }
            let peer = truncate_chars(
                obj.get("peer_client")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&default_peer),
                64,
            );
            let remote_id = truncate_chars(
                obj.get("remote_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                128,
            );
            let cadence = truncate_chars(
                obj.get("cadence")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                120,
            );
            let status_raw = obj
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("active");
            let status = crate::bot_factory::validate_remote_schedule_status(status_raw)?;
            let notes = truncate_chars(
                obj.get("notes")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim(),
                500,
            );
            let item_bot_ids = {
                let parsed = parse_bot_ids_value(obj.get("bot_ids")).join(",");
                if parsed.is_empty() {
                    default_bot_ids.clone()
                } else {
                    parsed
                }
            };
            let rec = state.db.upsert_remote_schedule_scoped(
                &peer,
                &remote_id,
                &name,
                &cadence,
                &status,
                &notes,
                &effective_owner,
                &item_bot_ids,
            )?;
            synced.push(rec);
        }
    } else if let Some(name_raw) = arg_str(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let name = truncate_chars(name_raw, 160);
        let remote_id = truncate_chars(arg_str(args, "remote_id").unwrap_or("").trim(), 128);
        let cadence = truncate_chars(arg_str(args, "cadence").unwrap_or("").trim(), 120);
        let status = crate::bot_factory::validate_remote_schedule_status(
            arg_str(args, "status").unwrap_or("active"),
        )?;
        let notes = truncate_chars(arg_str(args, "notes").unwrap_or("").trim(), 500);
        let rec = state.db.upsert_remote_schedule_scoped(
            &default_peer,
            &remote_id,
            &name,
            &cadence,
            &status,
            &notes,
            &effective_owner,
            &default_bot_ids,
        )?;
        synced.push(rec);
    } else {
        bail!("missing required argument: provide either `schedules` array or top-level `name`");
    }

    Ok(serde_json::to_string_pretty(&json!({
        "ok": true,
        "owner_account": effective_owner,
        "synced_count": synced.len(),
        "items": synced,
    }))?)
}

async fn tool_term_list(state: &Arc<AppState>) -> Result<String> {
    let sessions = state.term_pool.list_sessions().await;
    Ok(serde_json::to_string_pretty(&json!({
        "count": sessions.len(),
        "sessions": sessions
    }))?)
}

async fn tool_search_start(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").unwrap_or(".");
    let pattern = arg_str(args, "pattern")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'pattern'"))?;
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let max_results = arg_u64(args, "max_results").map(|v| v as usize);
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let page = state
        .search_pool
        .start_search(
            ws.to_string(),
            resolved.abs_path,
            pattern.to_string(),
            max_results,
            page_size,
        )
        .await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

async fn tool_search_next(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    let page_size = arg_u64(args, "page_size").unwrap_or(50).clamp(1, 200) as usize;
    let page = state.search_pool.next_page(search_id, page_size).await?;
    Ok(serde_json::to_string_pretty(&page)?)
}

async fn tool_search_stop(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let search_id = arg_str(args, "search_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'search_id'"))?;
    let stopped = state.search_pool.stop_search(search_id).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "search_id": search_id,
        "stopped": stopped
    }))?)
}

async fn tool_audit_recent_activity(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let limit = arg_u64(args, "limit").unwrap_or(20).clamp(1, 50) as i64;
    let tool_filter = arg_str(args, "tool_name").map(str::trim).filter(|s| !s.is_empty());
    let only_errors = args
        .get("only_errors")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let status_filter = if only_errors { Some("error") } else { None };
    let records = state
        .db
        .query_audits(tool_filter, status_filter, None, None, limit)?;
    let redact_cfg = crate::redaction::RedactionConfig::default();
    let items: Vec<Value> = records
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "timestamp": r.timestamp,
                "tool_name": r.tool_name,
                "workspace": r.workspace,
                "status": r.status,
                "duration_ms": r.duration_ms,
                "args_summary": crate::redaction::redact_text(&r.args_summary, &redact_cfg).0,
                "error_message": r.error_message.map(|e| crate::redaction::redact_text(&e, &redact_cfg).0),
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items
    }))?)
}

async fn tool_audit_usage_stats(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let window_hours = arg_u64(args, "window_hours").unwrap_or(24).clamp(1, 168) as i64;
    let cutoff = (chrono::Utc::now() - chrono::Duration::hours(window_hours)).to_rfc3339();
    let records = state.db.query_audits(None, None, None, None, 500)?;
    let mut by_tool: std::collections::BTreeMap<String, (u64, u64, i64)> =
        std::collections::BTreeMap::new();
    let mut total_calls = 0u64;
    let mut total_errors = 0u64;
    for r in records {
        if r.timestamp < cutoff {
            continue;
        }
        total_calls += 1;
        let is_err = r.status != "ok";
        if is_err {
            total_errors += 1;
        }
        let entry = by_tool.entry(r.tool_name).or_insert((0, 0, 0));
        entry.0 += 1;
        if is_err {
            entry.1 += 1;
        }
        entry.2 += r.duration_ms;
    }
    let stats: Vec<Value> = by_tool
        .into_iter()
        .map(|(tool, (calls, errs, dur_sum))| {
            json!({
                "tool_name": tool,
                "calls": calls,
                "errors": errs,
                "avg_duration_ms": if calls > 0 { dur_sum / (calls as i64) } else { 0 }
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "window_hours": window_hours,
        "total_calls": total_calls,
        "total_errors": total_errors,
        "by_tool": stats
    }))?)
}

async fn tool_device_list(state: &Arc<AppState>) -> Result<String> {
    let remote_nodes = state.node_hub.list_nodes().await;
    Ok(serde_json::to_string_pretty(&json!({
        "local_hub": {
            "node_name": "local",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "version": env!("CARGO_PKG_VERSION"),
            "online": true
        },
        "remote_nodes": remote_nodes,
        "remote_count": remote_nodes.len()
    }))?)
}

async fn tool_device_ping(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let node_name = arg_str(args, "node_name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'node_name'"))?;
    let rtt_ms = state.node_hub.ping_node(node_name, 5).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "node_name": node_name,
        "online": true,
        "rtt_ms": rtt_ms
    }))?)
}

async fn tool_device_shutdown(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let node_name = arg_str(args, "node_name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'node_name'"))?;
    let reason = arg_str(args, "reason").unwrap_or("Shutdown requested by MCP tool");
    let stopped = state.node_hub.shutdown_node(node_name, reason).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "node_name": node_name,
        "shutdown_sent": stopped
    }))?)
}

async fn tool_fs_undo_edit(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws_raw = arg_str(args, "workspace").unwrap_or("default");
    let edit_id = arg_str(args, "edit_id");
    let path = arg_str(args, "path");
    let force = arg_bool(args, "force").unwrap_or(false);

    let canonical_ws = {
        let cfg = state.config.read().await;
        if let Ok(resolved) = resolve_workspace_path(&cfg, ws_raw, ".", true) {
            resolved.workspace_name
        } else {
            ws_raw.to_string()
        }
    };
    let outcome = state.fs_undo.undo(&canonical_ws, edit_id, path, force)?;
    Ok(serde_json::to_string_pretty(&outcome)?)
}

async fn tool_expose_manage(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let action = arg_str(args, "action")
        .map(|s| s.trim().to_ascii_lowercase())
        .ok_or_else(|| anyhow!("missing required parameter 'action' (create | list | close)"))?;

    match action.as_str() {
        "list" => {
            let entries = state.expose.list();
            let mut views = Vec::with_capacity(entries.len());
            for e in &entries {
                views.push(crate::expose::build_share_view(state, e).await);
            }
            Ok(serde_json::to_string_pretty(&json!({
                "count": views.len(),
                "shares": views
            }))?)
        }
        "close" => {
            let id = arg_str(args, "share_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("missing required parameter 'share_id'"))?;
            let closed = state.expose.close(id);
            if let Some(ref e) = closed {
                if let Some(ref pid) = e.port_preview_id {
                    let _ = state.port_previews.revoke(pid);
                }
            }
            Ok(serde_json::to_string_pretty(&json!({
                "closed": closed.is_some(),
                "share_id": id
            }))?)
        }
        "create" => {
            let mode_str = arg_str(args, "mode")
                .ok_or_else(|| anyhow!("missing required parameter 'mode' (file | folder | site | port)"))?;
            let mode = crate::expose::ShareMode::parse(mode_str)?;
            let ttl_secs = arg_u64(args, "ttl_secs").unwrap_or(crate::expose::DEFAULT_SHARE_TTL_SECS);
            let label = arg_str(args, "label").unwrap_or("").to_string();
            let allow_upload = arg_bool(args, "allow_upload").unwrap_or(false);

            let entry = match mode {
                crate::expose::ShareMode::Port => {
                    let port = arg_u64(args, "port")
                        .ok_or_else(|| anyhow!("missing required parameter 'port' for mode='port'"))?
                        as u16;
                    let pv = state.port_previews.expose(
                        port,
                        ttl_secs,
                        label.clone(),
                        client.token_name.clone(),
                        &state.active_bind,
                    )?;
                    state.expose.register_port_share(
                        port,
                        pv.id,
                        ttl_secs,
                        label,
                        client.token_name.clone(),
                    )?
                }
                crate::expose::ShareMode::File
                | crate::expose::ShareMode::Folder
                | crate::expose::ShareMode::Site => {
                    let ws = workspace_arg(args);
                    let rel = arg_str(args, "path").unwrap_or(".");
                    let resolved = {
                        let cfg = state.config.read().await;
                        resolve_workspace_path(&cfg, ws, rel, allow_upload)?
                    };
                    let (abs_path, norm_rel) =
                        crate::expose::resolve_share_target(&resolved.root, &resolved.rel_path, mode)?;
                    state.expose.create_fs_share(
                        mode,
                        resolved.workspace_name,
                        norm_rel,
                        abs_path,
                        ttl_secs,
                        allow_upload,
                        label,
                        client.token_name.clone(),
                    )?
                }
            };
            let view = crate::expose::build_share_view(state, &entry).await;
            Ok(serde_json::to_string_pretty(&view)?)
        }
        other => bail!("INVALID_ACTION: unsupported action '{}' (use create | list | close)", other),
    }
}

#[cfg(test)]
mod skill_list_tests {
    use super::*;
    use crate::skills::DiscoveredSkill;
    use std::path::PathBuf;

    fn sample_skill(name: &str, ws: Option<&str>, desc: &str) -> DiscoveredSkill {
        DiscoveredSkill {
            name: name.to_string(),
            description: desc.to_string(),
            path: format!("/tmp/{}/SKILL.md", name),
            source_dir: ws.unwrap_or("~/.claude/skills").to_string(),
            workspace: ws.map(ToString::to_string),
            files: vec!["SKILL.md".to_string(), "references/guide.md".to_string()],
            enabled: true,
            managed: false,
            dir_path: PathBuf::from(format!("/tmp/{}", name)),
        }
    }

    #[test]
    fn test_skill_list_compact_scope_workspace_and_pagination() {
        let skills = vec![
            sample_skill("alpha", Some("mcp_server_box"), "Pipe | and\nnewline desc"),
            sample_skill("beta", Some("fav"), "Bookmark helper"),
            sample_skill("gamma", None, "Global review skill"),
            sample_skill("delta", None, "Global deploy skill"),
        ];

        // Compact table sanitizes pipe/newline and respects scope + pagination
        let compact_out = format_skill_list_output(
            true,
            skills.clone(),
            None,
            Some("project"),
            Some("mcp_server_box"),
            true,
            10,
            0,
        )
        .unwrap();
        assert!(compact_out.contains("total=4, matched=1, showing=0..1"));
        assert!(compact_out.contains("| alpha | project:mcp_server_box | 2 | Pipe   and newline desc |"));
        assert!(!compact_out.contains("beta"));
        assert!(!compact_out.contains("gamma"));

        // Global scope + offset/limit pagination in JSON mode
        let json_out = format_skill_list_output(
            true,
            skills,
            None,
            Some("global"),
            None,
            false,
            1,
            1,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(v["total"], 4);
        assert_eq!(v["matched"], 2);
        assert_eq!(v["count"], 1);
        assert_eq!(v["offset"], 1);
        assert_eq!(v["skills"][0]["name"], "delta");
    }

    #[test]
    fn test_desktop_open_blocks_script_extensions() {
        for blocked in [
            "_start_uu.bat",
            "run.CMD",
            "launch.ps1",
            "hook.vbs",
            "script.sh",
            "setup.msi",
        ] {
            let err = check_desktop_open_extension(Path::new(blocked)).unwrap_err();
            assert!(
                err.to_string().contains("DESKTOP_OPEN_BLOCKED_EXT"),
                "expected {} to be blocked, got: {}",
                blocked,
                err
            );
        }
        for allowed in ["report.html", "readme.md", "diagram.png", "doc.pdf", "folder_no_ext"] {
            assert!(
                check_desktop_open_extension(Path::new(allowed)).is_ok(),
                "expected {} to be allowed",
                allowed
            );
        }
    }

    #[test]
    fn test_validate_command_with_context_includes_policy_and_ui_hint() {
        let wl = vec!["git".to_string(), "cargo".to_string()];
        let err = validate_command_with_context(
            "sc query GameViewerService",
            &wl,
            &[],
            Some("full"),
            Some("全权限 · 完整运维"),
            "Shell 命令白名单 (shell_whitelist)",
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("COMMAND_NOT_WHITELISTED"));
        assert!(err.contains("全权限 · 完整运维"));
        assert!(err.contains("id: 'full'"));
        assert!(err.contains("权限方案"));
    }

    #[test]
    fn test_validate_service_name_rejects_injection() {
        assert!(validate_service_name("GameViewerService").is_ok());
        assert!(validate_service_name("nginx.service").is_ok());
        assert!(validate_service_name("foo; rm -rf /").is_err());
        assert!(validate_service_name("foo & calc").is_err());
        assert!(validate_service_name("").is_err());
    }
}
