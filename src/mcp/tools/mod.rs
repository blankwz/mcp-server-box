mod bot;
mod defs;
mod desktop;
mod exec;
mod fs;
pub(crate) mod pipeline;
mod tasks;

use crate::desktop as host_desktop;
use crate::security::{check_workspace_access, truncate_output, AuthenticatedClient};
use crate::state::AppState;
use anyhow::{bail, Result};
use rmcp::model::{Content, JsonObject};
use serde_json::Value;
use std::sync::Arc;

#[allow(unused_imports)]
pub use super::schema::{
    sanitize_schema_for_gemini, sanitize_tool_schema_for_gemini, validate_gemini_schema,
};
pub use defs::all_tool_definitions;
#[allow(unused_imports)]
pub use exec::{resolve_proc_wait_secs, resolve_shell_hold_secs, MAX_SMART_HOLD_SECS};
#[allow(unused_imports)]
pub use fs::{
    apply_eol_normalized_patch, apply_eol_normalized_patch_fuzzy, detect_eol, find_closest_context,
    normalize_lf, restore_eol,
};

pub(super) fn arg_str<'a>(args: &'a JsonObject, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

pub(super) fn arg_u64(args: &JsonObject, key: &str) -> Option<u64> {
    args.get(key).and_then(|v| v.as_u64())
}

pub(super) fn arg_bool(args: &JsonObject, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

pub(super) fn workspace_arg(args: &JsonObject) -> &str {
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
    if let Some(target_dev) = arg_str(args, "target_device").map(str::trim).filter(|s| {
        !s.is_empty() && !s.eq_ignore_ascii_case("local") && !s.eq_ignore_ascii_case("hub")
    }) {
        if !matches!(tool_name, "device_list" | "device_ping" | "device_shutdown") {
            if !client.allowed_workspaces.is_empty() {
                if let Some(raw_ws) = arg_str(args, "workspace")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let base_ws = raw_ws.split_once('@').map(|(b, _)| b).unwrap_or(raw_ws);
                    let canonical_ws = {
                        let cfg = state.config.read().await;
                        cfg.find_workspace(base_ws)
                            .map(|w| w.name.clone())
                            .unwrap_or_else(|| base_ws.to_string())
                    };
                    check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;
                }
            }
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
            | "fs_undo_edit"
            | "sys_log_tail"
            | "shell_exec"
            | "run_checks"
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
        return fs::tool_fs_read(state, &client.token_name, args).await;
    }
    if tool_name == "fs_read_image" {
        return fs::tool_fs_read_image(state, args).await;
    }
    if tool_name == "desktop_screenshot" {
        return desktop::tool_desktop_screenshot(state, client, args).await;
    }

    let max_bytes = state.config.read().await.security.max_output_bytes;
    let raw = match tool_name {
        "workspace_list" => tasks::tool_workspace_list(state, client).await?,
        "skill_list" => tasks::tool_skill_list(state, client, args).await?,
        "skill_read" => tasks::tool_skill_read(state, client, args).await?,
        "agent_log" => tasks::tool_agent_log(state, client, args).await?,
        "model_list" => tasks::tool_model_list(state, args).await?,
        "model_ask" => tasks::tool_model_ask(state, client, args).await?,
        "session_list" => tasks::tool_session_list(state, args).await?,
        "task_list" => tasks::tool_task_list(state, args).await?,
        "task_get" => tasks::tool_task_get(state, args).await?,
        "task_create" => tasks::tool_task_create(state, args).await?,
        "task_update" => tasks::tool_task_update(state, &client.token_name, args).await?,
        "worktree_list" => tasks::tool_worktree_list(state, args).await?,
        "worktree_create" => tasks::tool_worktree_create(state, &client.token_name, args).await?,
        "worktree_remove" => tasks::tool_worktree_remove(state, &client.token_name, args).await?,
        "worktree_finish" => tasks::tool_worktree_finish(state, &client.token_name, args).await?,
        "fs_tree" => fs::tool_fs_tree(state, args).await?,
        "fs_read_batch" => {
            fs::tool_fs_read_batch(state, &client.token_name, args, max_bytes).await?
        }
        "fs_search" => fs::tool_fs_search(state, args).await?,
        "fs_find_files" => fs::tool_fs_find_files(state, args).await?,
        "gemini_api_status" => bot::tool_gemini_api_status(state).await?,
        "gemini_api_run" => bot::tool_gemini_api_run(state, client, args).await?,
        "gemini_web_status" => bot::tool_gemini_web_status(state).await?,
        "gemini_web_models" => bot::tool_gemini_web_models(state, args).await?,
        "gemini_web_chat" => bot::tool_gemini_web_chat(state, args).await?,
        "gemini_web_keepalive" => bot::tool_gemini_web_keepalive(state, args).await?,
        "preview_expose_port" => bot::tool_preview_expose_port(state, client, args).await?,
        "preview_list" => bot::tool_preview_list(state).await?,
        "preview_revoke" => bot::tool_preview_revoke(state, args).await?,
        "ask_user" => bot::tool_ask_user(state, client, args).await?,
        "ask_user_status" => bot::tool_ask_user_status(state, args).await?,
        "ask_user_list" => bot::tool_ask_user_list(state, client, args).await?,
        "patrol_heartbeat" => bot::tool_patrol_heartbeat(state, client, args).await?,
        "patrol_card_upsert" => bot::tool_patrol_card_upsert(state, client, args).await?,
        "patrol_directive_create" => bot::tool_patrol_directive_create(state, args).await?,
        "patrol_directive_ack" => bot::tool_patrol_directive_ack(state, args).await?,
        "worker_dispatch" => bot::tool_worker_dispatch(state, client, args).await?,
        "worker_status" => bot::tool_worker_status(state, client, args).await?,
        "worker_list" => bot::tool_worker_list(state, client, args).await?,
        "fs_rollback_batch" => fs::tool_fs_rollback_batch(state, client, args).await?,
        "fs_undo_edit" => fs::tool_fs_undo_edit(state, client, args).await?,
        "expose_manage" => bot::tool_expose_manage(state, client, args).await?,
        "run_timeline" => bot::tool_run_timeline(state, client, args).await?,
        "bot_templates" => bot::tool_bot_templates().await?,
        "bot_create" => bot::tool_bot_create(state, client, args).await?,
        "bot_delete" => bot::tool_bot_delete(state, client, args).await?,
        "bot_list" => bot::tool_bot_list(state, client, args).await?,
        "bot_heartbeat" => bot::tool_bot_heartbeat(state, client, args).await?,
        "bot_record_run" => bot::tool_bot_record_run(state, client, args).await?,
        "bot_delegate" => bot::tool_bot_delegate(state, client, args).await?,
        "bot_schedule_sync" => bot::tool_bot_schedule_sync(state, client, args).await?,
        "fs_batch_search" => fs::tool_fs_batch_search(state, args).await?,
        "fs_quick_outline" => fs::tool_fs_quick_outline(state, args).await?,
        "fs_patch" => fs::tool_fs_patch(state, &client.token_name, args).await?,
        "fs_write" => fs::tool_fs_write(state, &client.token_name, args).await?,
        "fs_create_transfer_url" => fs::tool_fs_create_transfer_url(state, client, args).await?,
        "fs_write_binary" => fs::tool_fs_write_binary(state, &client.token_name, args).await?,
        "fs_extract_zip" => fs::tool_fs_extract_zip(state, args).await?,
        "fs_delete" => fs::tool_fs_delete(state, &client.token_name, args).await?,
        "fs_move" => fs::tool_fs_move(state, &client.token_name, args).await?,
        "fs_apply_edits" => fs::tool_fs_apply_edits(state, client, args).await?,
        "env_runtime" => exec::tool_env_runtime().await?,
        "env_vars" => exec::tool_env_vars(args)?,
        "env_ports" => exec::tool_env_ports().await?,
        "policy_self_inspect" => exec::tool_policy_self_inspect(state, client).await?,
        "sys_overview" => tokio::task::spawn_blocking(exec::tool_sys_overview).await??,
        "sys_processes" => {
            let args_owned = args.clone();
            tokio::task::spawn_blocking(move || exec::tool_sys_processes(&args_owned)).await??
        }
        "sys_log_tail" => exec::tool_sys_log_tail(state, args).await?,
        "local_http_probe" => exec::tool_local_http_probe(args).await?,
        "net_probe" => exec::tool_net_probe(args).await?,
        "shell_exec" => exec::tool_shell_exec(state, client, args).await?,
        "run_checks" => exec::tool_run_checks(state, client, args).await?,
        "batch_pipeline" => pipeline::tool_batch_pipeline(state, client, args, None).await?,
        "proc_start" => exec::tool_proc_start(state, &client.policy_id, args).await?,
        "proc_logs" => exec::tool_proc_logs(state, client, args).await?,
        "proc_stop" => exec::tool_proc_stop(state, client, args).await?,
        "term_open" => exec::tool_term_open(state, args).await?,
        "term_send" => exec::tool_term_send(state, client, args).await?,
        "term_close" => exec::tool_term_close(state, client, args).await?,
        "term_list" => exec::tool_term_list(state, client).await?,
        "search_start" => fs::tool_search_start(state, args).await?,
        "search_next" => fs::tool_search_next(state, client, args).await?,
        "search_stop" => fs::tool_search_stop(state, client, args).await?,
        "audit_recent_activity" => exec::tool_audit_recent_activity(state, args).await?,
        "audit_usage_stats" => exec::tool_audit_usage_stats(state, args).await?,
        "device_list" => exec::tool_device_list(state).await?,
        "device_ping" => exec::tool_device_ping(state, args).await?,
        "device_shutdown" => exec::tool_device_shutdown(state, args).await?,
        "desktop_clipboard" => desktop::tool_desktop_clipboard(state, args).await?,
        "desktop_open" => desktop::tool_desktop_open(state, client, args).await?,
        "desktop_launch_app" => desktop::tool_desktop_launch_app(state, client, args).await?,
        "sys_service_control" => exec::tool_sys_service_control(state, client, args).await?,
        "desktop_windows" => host_desktop::list_desktop_windows().await?,
        "desktop_close_window" => desktop::tool_desktop_close_window(args).await?,
        "desktop_ui_tree" => desktop::tool_desktop_ui_tree(state, client, args).await?,
        "desktop_ui_act" => desktop::tool_desktop_ui_act(state, client, args).await?,
        "desktop_input" => desktop::tool_desktop_input(state, client, args).await?,
        other => bail!("UNKNOWN_TOOL: '{}'", other),
    };
    Ok(vec![Content::text(truncate_output(raw, max_bytes))])
}

#[cfg(test)]
mod skill_list_tests {
    use super::exec::validate_service_name;
    use super::*;
    use crate::security::validate_command_with_context;
    use crate::skills::DiscoveredSkill;
    use std::path::{Path, PathBuf};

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
        let compact_out = tasks::format_skill_list_output(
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
        assert!(compact_out
            .contains("| alpha | project:mcp_server_box | 2 | Pipe   and newline desc |"));
        assert!(!compact_out.contains("beta"));
        assert!(!compact_out.contains("gamma"));

        // Global scope + offset/limit pagination in JSON mode
        let json_out =
            tasks::format_skill_list_output(true, skills, None, Some("global"), None, false, 1, 1)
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
            let err = desktop::check_desktop_open_extension(Path::new(blocked)).unwrap_err();
            assert!(
                err.to_string().contains("DESKTOP_OPEN_BLOCKED_EXT"),
                "expected {} to be blocked, got: {}",
                blocked,
                err
            );
        }
        for allowed in [
            "report.html",
            "readme.md",
            "diagram.png",
            "doc.pdf",
            "folder_no_ext",
        ] {
            assert!(
                desktop::check_desktop_open_extension(Path::new(allowed)).is_ok(),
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
