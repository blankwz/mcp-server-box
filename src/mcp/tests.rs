use super::*;

#[test]
fn test_human_only_operations_never_exposed_as_mcp_tools() {
    let builtin_names: Vec<String> = tools::all_tool_definitions()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for op in HUMAN_ONLY_OPERATIONS {
        assert!(
                !builtin_names.iter().any(|n| n.eq_ignore_ascii_case(op)),
                "Human-only control-plane operation '{}' must never be registered as an LLM-callable MCP tool",
                op
            );
        assert!(is_human_only_operation(op));
    }
    assert!(!is_human_only_operation("fs_read"));
}

#[test]
fn test_agent_log_annotation_is_write_not_readonly() {
    let agent_log = tools::all_tool_definitions()
        .into_iter()
        .find(|t| t.name.as_ref() == "agent_log")
        .expect("agent_log tool must exist");
    let ann = agent_log
        .annotations
        .expect("agent_log must carry MCP ToolAnnotations");
    assert_eq!(
        ann.read_only_hint,
        Some(false),
        "agent_log mutates SQLite and task files so read_only_hint must be false"
    );
}

#[tokio::test]
async fn test_get_info_is_compact_and_does_not_leak_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = crate::config::AppConfig::new_default("admin123", "tok-test", dir.path());
    cfg.workspaces.push(crate::config::WorkspaceConfig {
        name: "top_secret_finance".to_string(),
        path: dir.path().to_string_lossy().to_string(),
        permission: crate::config::WorkspacePermission::Ro,
        aliases: vec!["secret_alias".to_string()],
        description: "Confidential payroll data".to_string(),
    });
    let db = Arc::new(crate::db::Database::open(&dir.path().join("ax.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, cfg, db);
    let handler = McpBoxHandler::new(state);

    let info = handler.get_info();
    let instr = info.instructions.expect("instructions must be set");
    assert!(
        instr.len() < 1200,
        "ServerInfo.instructions should stay compact (<1200 chars), got {} chars",
        instr.len()
    );
    assert!(
        !instr.contains("top_secret_finance") && !instr.contains("secret_alias"),
        "get_info() must never leak global workspace names/aliases before per-token auth"
    );
    assert!(
        workflows::builtin_workflow_prompts()
            .iter()
            .any(|p| p.name == "mcpbox_workflow_tasks"),
        "detailed workflows must be available on demand via built-in MCP prompts"
    );
}

#[tokio::test]
async fn test_collect_visible_tools_enforces_profile_and_cache_stability() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = crate::config::AppConfig::new_default("admin123", "tok-coding", dir.path());
    cfg.security.mode = crate::config::SecurityMode::Readonly;
    cfg.tokens[0].tool_profile = "coding-core".to_string();
    let token_name = cfg.tokens[0].name.clone();
    let db = Arc::new(crate::db::Database::open(&dir.path().join("vis.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, cfg, db);
    let handler = McpBoxHandler::new(Arc::clone(&state));

    let client = AuthenticatedClient {
        token_name,
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };
    let cfg_guard = state.config.read().await;
    let visible = handler
        .collect_visible_tools(&client, &cfg_guard, None)
        .await;
    let names: Vec<&str> = visible.iter().map(|t| t.name.as_ref()).collect();

    assert!(names.contains(&"fs_read"));
    assert!(
        !names.contains(&"desktop_screenshot"),
        "coding-core profile must exclude desktop_screenshot"
    );
    assert!(
        !names.contains(&"bot_heartbeat"),
        "coding-core profile must exclude bot_heartbeat"
    );

    // Prompt Cache stability: descriptions must not be mutated dynamically
    for t in &visible {
        let desc = t.description.as_deref().unwrap_or("");
        assert!(
            !desc.contains("Currently blocked by global READONLY mode"),
            "tool '{}' description must remain deterministic in READONLY mode for Prompt Cache",
            t.name
        );
        assert!(
            !desc.contains("Available workspaces:"),
            "tool '{}' description must not embed volatile workspace lists",
            t.name
        );
    }
}

#[tokio::test]
async fn test_daily_office_profile_exposes_safe_everyday_tools_only() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = crate::config::AppConfig::new_default("admin123", "tok-office", dir.path());
    cfg.tokens[0].tool_profile = "daily-office".to_string();
    let token_name = cfg.tokens[0].name.clone();
    let db = Arc::new(crate::db::Database::open(&dir.path().join("office.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, cfg, db);
    let handler = McpBoxHandler::new(Arc::clone(&state));

    let client = AuthenticatedClient {
        token_name,
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };
    let cfg_guard = state.config.read().await;
    let visible = handler
        .collect_visible_tools(&client, &cfg_guard, None)
        .await;
    let names: Vec<&str> = visible.iter().map(|t| t.name.as_ref()).collect();

    assert!(names.contains(&"workspace_list"));
    assert!(names.contains(&"fs_read"));
    assert!(names.contains(&"fs_undo_edit"));
    assert!(names.contains(&"expose_manage"));
    assert!(names.contains(&"desktop_screenshot"));
    assert!(
        !names.contains(&"shell_exec"),
        "daily-office profile must exclude shell_exec"
    );
    assert!(
        !names.contains(&"proc_start"),
        "daily-office profile must exclude proc_start"
    );
    assert!(
        !names.contains(&"desktop_input"),
        "daily-office profile must exclude desktop_input"
    );
    assert!(
        !names.contains(&"bot_heartbeat"),
        "daily-office profile must exclude bot_heartbeat"
    );
}
