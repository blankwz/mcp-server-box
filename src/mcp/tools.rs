use crate::config::SecurityMode;
use crate::desktop;
use crate::proc_pool::{build_shell_command, kill_process_tree};
use crate::security::{
    check_dangerous_command, check_workspace_access, is_mcpignored, mask_env_value,
    resolve_workspace_path, truncate_output, validate_command_with_denylist,
    validate_local_probe_url, AuthenticatedClient,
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
            "Read a PNG/JPEG/WebP image file (<= 5MB) from an allowed workspace and return it as MCP image content.",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative path to PNG/JPEG/WebP image" }
                }
            }),
            ann_readonly(false),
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
        // --- Workspace (Write, auto-snapshot to SQLite) ---
        make_tool(
            "fs_patch",
            "Incrementally patch a file by replacing an exact target snippet and returning a unified diff (auto-snapshots before write, verifies expected_replacements, and suggests closest context on mismatch).",
            json!({
                "type": "object",
                "required": ["path", "old_str", "new_str"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "path": { "type": "string", "description": "Relative file path" },
                    "old_str": { "type": "string", "description": "Exact existing text to replace" },
                    "new_str": { "type": "string", "description": "Replacement text" },
                    "replace_all": { "type": "boolean", "description": "Replace all occurrences (default: false)" },
                    "expected_replacements": { "type": "integer", "description": "Expected number of matches (default: 1 when replace_all is false)" }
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
            "sys_overview",
            "Get host CPU, memory, swap, uptime, and disk usage overview via sysinfo.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
        ),
        make_tool(
            "sys_processes",
            "List running processes via sysinfo, sortable by cpu or memory with optional name filter.",
            json!({
                "type": "object",
                "properties": {
                    "sort_by": { "type": "string", "enum": ["cpu", "memory", "pid"], "description": "Sort field (default: cpu)" },
                    "filter": { "type": "string", "description": "Optional substring filter on process name" },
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
        // --- Local HTTP Probe ---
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
        // --- Controlled Shell Exec (High-risk, disabled by default) ---
        make_tool(
            "shell_exec",
            "Execute a short whitelisted command inside a workspace with strict timeout & Kill Switch support.",
            json!({
                "type": "object",
                "required": ["command"],
                "properties": {
                    "workspace": { "type": "string", "description": "Workspace name or alias (default: 'default')" },
                    "command": { "type": "string", "description": "Command line to run (executable must be whitelisted)" },
                    "timeout_secs": { "type": "integer", "description": "Optional timeout override (capped at server limit)" }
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
            "Read recent stdout/stderr logs and status of a managed background process.",
            json!({
                "type": "object",
                "required": ["proc_id"],
                "properties": {
                    "proc_id": { "type": "string", "description": "Process ID returned by proc_start" },
                    "tail": { "type": "integer", "description": "Tail line count (default: 100)" }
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
        // --- Lightweight Desktop Control ---
        make_tool(
            "desktop_screenshot",
            "Capture the primary desktop screen and return a compressed JPEG/PNG image so AI can see what is on screen.",
            json!({
                "type": "object",
                "properties": {
                    "quality": { "type": "integer", "description": "JPEG quality 30-95 (default: 75)" },
                    "max_width": { "type": "integer", "description": "Max image width in pixels 320-3840 (default: 1600)" }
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
            "desktop_windows",
            "List currently visible desktop windows with their PID, process name, and window title.",
            json!({
                "type": "object",
                "properties": {}
            }),
            ann_readonly(false),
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
    if matches!(
        tool_name,
        "fs_tree"
            | "fs_read"
            | "fs_read_batch"
            | "fs_read_image"
            | "fs_search"
            | "fs_patch"
            | "fs_write"
            | "fs_delete"
            | "fs_move"
            | "sys_log_tail"
            | "shell_exec"
            | "proc_start"
            | "term_open"
    ) {
        let raw_ws = workspace_arg(args);
        let canonical_ws = {
            let cfg = state.config.read().await;
            cfg.find_workspace(raw_ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| raw_ws.to_string())
        };
        check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
    }

    // Multimodal image tools return Vec<Content> directly
    if tool_name == "fs_read_image" {
        return tool_fs_read_image(state, args).await;
    }
    if tool_name == "desktop_screenshot" {
        return tool_desktop_screenshot(args).await;
    }

    let max_bytes = state.config.read().await.security.max_output_bytes;
    let raw = match tool_name {
        "workspace_list" => tool_workspace_list(state, client).await?,
        "fs_tree" => tool_fs_tree(state, args).await?,
        "fs_read" => tool_fs_read(state, &client.token_name, args).await?,
        "fs_read_batch" => tool_fs_read_batch(state, &client.token_name, args, max_bytes).await?,
        "fs_search" => tool_fs_search(state, args).await?,
        "fs_patch" => tool_fs_patch(state, &client.token_name, args).await?,
        "fs_write" => tool_fs_write(state, &client.token_name, args).await?,
        "fs_delete" => tool_fs_delete(state, &client.token_name, args).await?,
        "fs_move" => tool_fs_move(state, &client.token_name, args).await?,
        "env_runtime" => tool_env_runtime().await?,
        "env_vars" => tool_env_vars(args)?,
        "env_ports" => tool_env_ports().await?,
        "sys_overview" => tokio::task::spawn_blocking(tool_sys_overview).await??,
        "sys_processes" => {
            let args_owned = args.clone();
            tokio::task::spawn_blocking(move || tool_sys_processes(&args_owned)).await??
        }
        "sys_log_tail" => tool_sys_log_tail(state, args).await?,
        "local_http_probe" => tool_local_http_probe(args).await?,
        "shell_exec" => tool_shell_exec(state, &client.policy_id, args).await?,
        "proc_start" => tool_proc_start(state, &client.policy_id, args).await?,
        "proc_logs" => tool_proc_logs(state, args).await?,
        "proc_stop" => tool_proc_stop(state, args).await?,
        "term_open" => tool_term_open(state, args).await?,
        "term_send" => tool_term_send(state, &client.policy_id, args).await?,
        "term_close" => tool_term_close(state, args).await?,
        "desktop_clipboard" => tool_desktop_clipboard(state, args).await?,
        "desktop_open" => tool_desktop_open(state, client, args).await?,
        "desktop_windows" => desktop::list_desktop_windows().await?,
        other => bail!("UNKNOWN_TOOL: '{}'", other),
    };
    Ok(vec![Content::text(truncate_output(raw, max_bytes))])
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

        let mut lines = Vec::new();
        for entry in builder.build().flatten() {
            let p = entry.path();
            if p == resolved.abs_path {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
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
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let tail_lines = arg_u64(args, "tail_lines").map(|v| v.clamp(1, 2000) as usize);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let content = tokio::fs::read_to_string(&resolved.abs_path).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let all_lines: Vec<&str> = content.lines().collect();
    let total = all_lines.len();
    let (start_idx, end_idx) = if let Some(tail) = tail_lines {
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
    Ok(out)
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
        .ok_or_else(|| anyhow!("UNSUPPORTED_IMAGE: only PNG, JPEG, and WebP images are supported"))?;
    let b64 = STANDARD.encode(&bytes);
    Ok(vec![
        Content::image(b64, mime),
        Content::text(format!(
            "Image '{}' ({}, {} bytes)",
            resolved.rel_path,
            mime,
            bytes.len()
        )),
    ])
}

fn detect_image_mime(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some("image/png"),
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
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

/// Locate the closest matching snippet (with 1-based line numbers) in `original` for a failed `fs_patch`.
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
    Some(snippet)
}

async fn tool_fs_patch(
    state: &Arc<AppState>,
    token_name: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let old_str = arg_str(args, "old_str")
        .or_else(|| arg_str(args, "old_text"))
        .ok_or_else(|| anyhow!("missing required parameter 'old_str'"))?;
    let new_str = arg_str(args, "new_str")
        .or_else(|| arg_str(args, "new_text"))
        .ok_or_else(|| anyhow!("missing required parameter 'new_str'"))?;
    let replace_all = arg_bool(args, "replace_all").unwrap_or(false);
    let expected = arg_u64(args, "expected_replacements").map(|v| v as usize);

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, true)?
    };
    let original = tokio::fs::read_to_string(&resolved.abs_path).await?;
    let occurrences = original.matches(old_str).count();
    if occurrences == 0 {
        if let Some(hint) = find_closest_context(&original, old_str) {
            bail!(
                "PATCH_FAILED: 'old_str' not found in '{}'.\n\n{}",
                resolved.rel_path,
                hint
            );
        }
        bail!("PATCH_FAILED: 'old_str' not found in '{}'", resolved.rel_path);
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
                resolved.rel_path,
                occurrences,
                occurrences
            );
        }
    }

    let updated = if replace_all || expected_count.unwrap_or(1) > 1 {
        original.replace(old_str, new_str)
    } else {
        original.replacen(old_str, new_str, 1)
    };

    // Snapshot original before modifying
    let batch_id = uuid::Uuid::new_v4().to_string();
    let snap_id = state.db.insert_snapshot(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "patch",
        true,
        Some(original.as_bytes()),
    )?;

    tokio::fs::write(&resolved.abs_path, &updated).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    let diff = TextDiff::from_lines(&original, &updated)
        .unified_diff()
        .header(&format!("a/{}", resolved.rel_path), &format!("b/{}", resolved.rel_path))
        .to_string();

    Ok(format!(
        "Patched '{}' (replacements={}, snapshot_id={})\n\n{}",
        resolved.rel_path, occurrences, snap_id, diff
    ))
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
    let snap_id = state.db.insert_snapshot(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "write",
        existed,
        original_bytes.as_deref(),
    )?;

    if let Some(parent) = resolved.abs_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&resolved.abs_path, content.as_bytes()).await?;
    state.mark_file_read(token_name, &resolved.abs_path).await;

    Ok(format!(
        "Wrote {} bytes to '{}' (existed={}, snapshot_id={})",
        content.len(),
        resolved.rel_path,
        existed,
        snap_id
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
    let mut snap_ids = Vec::new();
    if src.abs_path.is_file() {
        let bytes = tokio::fs::read(&src.abs_path).await?;
        let id = state.db.insert_snapshot(
            &batch_id,
            token_name,
            &src.workspace_name,
            &src.rel_path,
            &src.abs_path.to_string_lossy(),
            "move_src",
            true,
            Some(&bytes),
        )?;
        snap_ids.push(id);
    }
    if dst.abs_path.is_file() {
        let bytes = tokio::fs::read(&dst.abs_path).await?;
        let id = state.db.insert_snapshot(
            &batch_id,
            token_name,
            &dst.workspace_name,
            &dst.rel_path,
            &dst.abs_path.to_string_lossy(),
            "move_dst",
            true,
            Some(&bytes),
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
    if !resolved.abs_path.is_file() {
        bail!("DELETE_FAILED: '{}' is not an existing file", resolved.rel_path);
    }

    let original_bytes = tokio::fs::read(&resolved.abs_path).await?;
    let batch_id = uuid::Uuid::new_v4().to_string();
    let snap_id = state.db.insert_snapshot(
        &batch_id,
        token_name,
        &resolved.workspace_name,
        &resolved.rel_path,
        &resolved.abs_path.to_string_lossy(),
        "delete",
        true,
        Some(&original_bytes),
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
    let mut vars: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| {
            prefix
                .as_ref()
                .map(|p| k.to_ascii_uppercase().starts_with(p))
                .unwrap_or(true)
        })
        .map(|(k, v)| {
            let masked = mask_env_value(&k, &v);
            (k, masked)
        })
        .collect();
    vars.sort_by(|a, b| a.0.cmp(&b.0));

    let lines: Vec<String> = vars.into_iter().map(|(k, v)| format!("{}={}", k, v)).collect();
    Ok(lines.join("\n"))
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

fn tool_sys_overview() -> Result<String> {
    let mut sys = System::new_all();
    sys.refresh_all();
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
        "uptime_secs": System::uptime(),
        "cpu_count": sys.cpus().len(),
        "global_cpu_usage_pct": format!("{:.1}", sys.global_cpu_usage()),
        "memory_total_mb": sys.total_memory() / (1024 * 1024),
        "memory_used_mb": sys.used_memory() / (1024 * 1024),
        "swap_total_mb": sys.total_swap() / (1024 * 1024),
        "swap_used_mb": sys.used_swap() / (1024 * 1024),
        "disks": disk_list,
    });
    Ok(serde_json::to_string_pretty(&overview)?)
}

fn tool_sys_processes(args: &JsonObject) -> Result<String> {
    let sort_by = arg_str(args, "sort_by").unwrap_or("cpu");
    let filter = arg_str(args, "filter").map(|s| s.to_ascii_lowercase());
    let limit = arg_u64(args, "limit").unwrap_or(30).clamp(1, 200) as usize;

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut procs: Vec<(u32, String, f32, u64)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            (
                pid.as_u32(),
                p.name().to_string_lossy().to_string(),
                p.cpu_usage(),
                p.memory() / 1024, // KB
            )
        })
        .filter(|(_, name, _, _)| {
            filter
                .as_ref()
                .map(|f| name.to_ascii_lowercase().contains(f))
                .unwrap_or(true)
        })
        .collect();

    match sort_by {
        "memory" => procs.sort_by(|a, b| b.3.cmp(&a.3)),
        "pid" => procs.sort_by(|a, b| a.0.cmp(&b.0)),
        _ => procs.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal)),
    }

    procs.truncate(limit);
    let mut out = format!("{:>8}  {:>7}  {:>10}  {}\n", "PID", "CPU%", "MEM(KB)", "NAME");
    for (pid, name, cpu, mem) in procs {
        out.push_str(&format!("{:>8}  {:>6.1}%  {:>10}  {}\n", pid, cpu, mem, name));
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

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;

    let mut req = client.request(method, url);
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

    let resp = req.send().await?;
    let status = resp.status();
    let headers: HashMap<String, String> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let body_text = resp.text().await.unwrap_or_default();

    let summary = json!({
        "status": status.as_u16(),
        "reason": status.canonical_reason().unwrap_or(""),
        "headers": headers,
        "body": body_text,
    });
    Ok(serde_json::to_string_pretty(&summary)?)
}

async fn tool_shell_exec(state: &Arc<AppState>, policy_id: &str, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let command =
        arg_str(args, "command").ok_or_else(|| anyhow!("missing required parameter 'command'"))?;

    let (cwd, timeout_secs) = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", policy_id))?;
        validate_command_with_denylist(
            command,
            &policy.shell_whitelist,
            &cfg.security.blocked_command_patterns,
        )?;
        let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
        let req_timeout = arg_u64(args, "timeout_secs").unwrap_or(cfg.security.shell_timeout_secs);
        (
            resolved.abs_path,
            req_timeout.clamp(1, cfg.security.shell_timeout_secs),
        )
    };

    let (killer_id, kill_rx) = state.proc_pool.register_shell_killer().await;
    let mut cmd = build_shell_command(command);
    cmd.current_dir(Path::new(&cwd))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn()?;
    let child_pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let read_out = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::new();
        if let Some(mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut buf).await;
        }
        buf
    });
    let read_err = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::new();
        if let Some(mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut buf).await;
        }
        buf
    });

    let result = tokio::select! {
        _ = kill_rx => {
            kill_process_tree(child_pid);
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(anyhow!("KILLED_BY_KILL_SWITCH: command process tree terminated immediately"))
        }
        res = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()) => {
            match res {
                Ok(Ok(status)) => {
                    let out_bytes = read_out.await.unwrap_or_default();
                    let err_bytes = read_err.await.unwrap_or_default();
                    let stdout = String::from_utf8_lossy(&out_bytes);
                    let stderr = String::from_utf8_lossy(&err_bytes);
                    Ok(format!(
                        "exit_code: {}\n--- stdout ---\n{}\n--- stderr ---\n{}",
                        status.code().unwrap_or(-1),
                        stdout,
                        stderr
                    ))
                }
                Ok(Err(e)) => {
                    kill_process_tree(child_pid);
                    Err(anyhow!("shell execution failed: {}", e))
                }
                Err(_) => {
                    kill_process_tree(child_pid);
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    Err(anyhow!("TIMEOUT: command exceeded {}s limit and process tree was killed", timeout_secs))
                }
            }
        }
    };

    state.proc_pool.unregister_shell_killer(&killer_id).await;
    result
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
        validate_command_with_denylist(
            command,
            &policy.proc_whitelist,
            &cfg.security.blocked_command_patterns,
        )?;
        resolve_workspace_path(&cfg, ws, ".", false)?
    };

    let info = state
        .proc_pool
        .start_process(resolved.workspace_name, &resolved.abs_path, command)
        .await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

async fn tool_proc_logs(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
    let tail = arg_u64(args, "tail").unwrap_or(100) as usize;
    let (info, logs) = state.proc_pool.get_logs(proc_id, tail).await?;
    Ok(format!(
        "proc_id={} status={} pid={:?} exit_code={:?}\n---\n{}",
        info.id, info.status, info.pid, info.exit_code, logs
    ))
}

async fn tool_proc_stop(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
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
    policy_id: &str,
    args: &JsonObject,
) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    let input =
        arg_str(args, "input").ok_or_else(|| anyhow!("missing required parameter 'input'"))?;
    let wait_ms = arg_u64(args, "wait_ms").unwrap_or(1500);

    {
        let cfg = state.config.read().await;
        // Always run built-in + custom dangerous command guard even for shell builtins (prevents `cd x && rm -rf /`)
        check_dangerous_command(input, &cfg.security.blocked_command_patterns)?;
        if !is_term_builtin_command(input) {
            let policy = cfg
                .get_policy(policy_id)
                .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", policy_id))?;
            validate_command_with_denylist(
                input,
                &policy.shell_whitelist,
                &cfg.security.blocked_command_patterns,
            )?;
        }
    }

    let (output, cwd, completed) = state
        .term_pool
        .send_input(session_id, input, wait_ms)
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "session_id": session_id,
        "cwd": cwd,
        "completed": completed,
        "output": output
    }))?)
}

async fn tool_term_close(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    let info = state.term_pool.close_session(session_id).await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

async fn tool_desktop_screenshot(args: &JsonObject) -> Result<Vec<Content>> {
    let quality = arg_u64(args, "quality").unwrap_or(75).clamp(30, 95) as u8;
    let max_width = arg_u64(args, "max_width").unwrap_or(1600).clamp(320, 3840) as u32;
    let (b64, mime, meta) = desktop::capture_screenshot(quality, max_width).await?;
    Ok(vec![
        Content::image(b64, mime),
        Content::text(format!("Captured {}", meta)),
    ])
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
        desktop::open_with_default_app(target).await?;
        return Ok(format!("Opened URL '{}'", target));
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
    let abs_str = crate::config::normalize_display_path(&resolved.abs_path.to_string_lossy());
    desktop::open_with_default_app(&abs_str).await?;
    Ok(format!("Opened '{}' in workspace '{}'", resolved.rel_path, resolved.workspace_name))
}
