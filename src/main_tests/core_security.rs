use super::*;
use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
use crate::security::{
    check_tool_gate, check_workspace_access, mask_env_value, resolve_workspace_path,
    truncate_output, validate_command_whitelist, validate_local_probe_url, verify_mcp_bearer,
};
use std::path::Path;

#[test]
fn test_config_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let cfg = AppConfig::new_default("admin123", "mcp_live_testtoken", Path::new("."));
    cfg.save(&cfg_path).unwrap();
    let loaded = AppConfig::load(&cfg_path).unwrap();
    assert_eq!(loaded.server.bind, "127.0.0.1:8787");
    assert_eq!(loaded.security.mode, SecurityMode::Readonly);
    assert!(!loaded.is_tool_enabled_for_policy("low", "fs_write"));
    assert!(loaded.is_tool_enabled_for_policy("low", "fs_read"));
    assert!(loaded.is_tool_enabled_for_policy("medium", "fs_write"));
    assert!(!loaded.is_tool_enabled_for_policy("medium", "shell_exec"));
    assert!(loaded.is_tool_enabled_for_policy("full", "shell_exec"));
}

#[test]
fn test_path_traversal_and_symlink_escape() {
    let ws = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let secret_file = outside.path().join("secret.txt");
    std::fs::write(&secret_file, "top secret").unwrap();
    std::fs::write(ws.path().join("ok.txt"), "hello").unwrap();
    std::fs::write(ws.path().join(".mcpignore"), "*.secret\nignored_dir/\n").unwrap();
    std::fs::write(ws.path().join("private.secret"), "nope").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret_file, ws.path().join("evil_link.txt")).unwrap();

    let mut cfg = AppConfig::new_default("admin", "tok", ws.path());
    cfg.workspaces[0].permission = WorkspacePermission::Rw;

    // Valid path succeeds
    let ok = resolve_workspace_path(&cfg, "default", "ok.txt", false).unwrap();
    assert_eq!(ok.rel_path, "ok.txt");

    // ../ traversal blocked
    let err1 = resolve_workspace_path(&cfg, "default", "../secret.txt", false).unwrap_err();
    assert!(err1.to_string().contains("PATH_ESCAPE"));

    // Absolute path blocked
    let err2 = resolve_workspace_path(&cfg, "default", "/etc/passwd", false).unwrap_err();
    assert!(err2.to_string().contains("PATH_ESCAPE"));

    // Symlink escape blocked
    #[cfg(unix)]
    {
        let err3 = resolve_workspace_path(&cfg, "default", "evil_link.txt", false).unwrap_err();
        assert!(err3.to_string().contains("PATH_ESCAPE"));
    }

    // .mcpignore blocked
    let err4 = resolve_workspace_path(&cfg, "default", "private.secret", false).unwrap_err();
    assert!(err4.to_string().contains("PATH_IGNORED"));

    // RO workspace blocks write
    cfg.workspaces[0].permission = WorkspacePermission::Ro;
    let err5 = resolve_workspace_path(&cfg, "default", "ok.txt", true).unwrap_err();
    assert!(err5.to_string().contains("WORKSPACE_READONLY"));
}

#[test]
fn test_token_workspace_allowlist() {
    assert!(check_workspace_access(&[], "default").is_ok());
    let allowed = vec!["backend-api".to_string()];
    assert!(check_workspace_access(&allowed, "backend-api").is_ok());
    let err = check_workspace_access(&allowed, "default").unwrap_err();
    assert!(err.to_string().contains("WORKSPACE_FORBIDDEN"));
}

#[test]
fn test_env_masking() {
    assert_eq!(
        mask_env_value("OPENAI_API_KEY", "sk-12345"),
        "***REDACTED***"
    );
    assert_eq!(mask_env_value("db_password", "hunter2"), "***REDACTED***");
    assert_eq!(mask_env_value("MY_SECRET_VAL", "abc"), "***REDACTED***");
    assert_eq!(mask_env_value("AUTH_TOKEN", "xyz"), "***REDACTED***");
    assert_eq!(mask_env_value("ADMIN_PWD", "999"), "***REDACTED***");
    assert_eq!(mask_env_value("RUST_LOG", "info"), "info");
}

#[test]
fn test_local_probe_and_command_whitelist() {
    assert!(validate_local_probe_url("http://127.0.0.1:8080/health").is_ok());
    assert!(validate_local_probe_url("http://localhost:3000/api").is_ok());
    assert!(validate_local_probe_url("http://169.254.169.254/latest").is_err());
    assert!(validate_local_probe_url("https://example.com").is_err());

    let wl = vec!["git".to_string(), "cargo".to_string()];
    assert!(validate_command_whitelist("git status", &wl).is_ok());
    assert!(validate_command_whitelist("rm -rf /", &wl).is_err());
    assert!(validate_command_whitelist("git status && rm -rf /", &wl).is_err());
}

#[tokio::test]
async fn test_kill_switch_blocks_and_kills_processes() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let token = "mcp_live_unittest123";
    let mut cfg = AppConfig::new_default("admin", token, dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.tokens[0].policy_id = "full".to_string();
    cfg.save(&cfg_path).unwrap();

    let database = Arc::new(db::Database::open_in_memory().unwrap());
    let app_state = state::AppState::new(cfg_path, cfg, database);

    // Before kill switch: bearer auth & per-policy tool gate pass for 'full', blocked for 'low'
    {
        let guard = app_state.config.read().await;
        let client = verify_mcp_bearer(&guard, Some(token), "127.0.0.1").unwrap();
        assert_eq!(client.policy_id, "full");
        assert!(check_tool_gate(&guard, &client.policy_id, "proc_start").is_ok());
        assert!(check_tool_gate(&guard, "low", "fs_write").is_err());
        assert!(check_tool_gate(&guard, "medium", "fs_write").is_ok());
        assert!(check_tool_gate(&guard, "medium", "shell_exec").is_err());
    }

    // Start a background process
    #[cfg(not(target_os = "windows"))]
    let cmd = "sleep 30";
    #[cfg(target_os = "windows")]
    let cmd = "Start-Sleep -Seconds 30";

    let proc_info = app_state
        .proc_pool
        .start_process("default".to_string(), dir.path(), cmd)
        .await
        .unwrap();
    assert_eq!(proc_info.status, "running");

    // Trigger Kill Switch -> kills running process and blocks all MCP calls
    let killed = app_state.trigger_kill_switch(true).await.unwrap();
    assert!(killed >= 1);

    {
        let guard = app_state.config.read().await;
        let err = verify_mcp_bearer(&guard, Some(token), "127.0.0.1").unwrap_err();
        assert!(err.to_string().contains("KILL_SWITCH_ACTIVE"));
        let err2 = check_tool_gate(&guard, "full", "fs_read").unwrap_err();
        assert!(err2.to_string().contains("KILL_SWITCH_ACTIVE"));
    }

    // Verify output truncation works safely
    let big = "a".repeat(50_000);
    let truncated = truncate_output(big, 32 * 1024);
    assert!(truncated.len() <= 32 * 1024 + 128);
    assert!(truncated.contains("[truncated:"));
}

#[test]
fn test_extract_client_ip_and_windows_path_and_workspace_aliases() {
    use crate::config::{normalize_display_path, WorkspaceConfig, WorkspacePermission};
    use crate::security::extract_client_ip;
    use http::{HeaderMap, HeaderValue};

    // 1. Real client IP extraction across Cloudflare / XFF / X-Real-IP / fallback
    let mut h = HeaderMap::new();
    h.insert(
        "cf-connecting-ip",
        HeaderValue::from_static("198.51.100.42"),
    );
    h.insert("cf-ray", HeaderValue::from_static("8a1b2c3d4e5f-SJC"));
    h.insert(
        "x-forwarded-for",
        HeaderValue::from_static("203.0.113.9, 10.0.0.1"),
    );
    assert_eq!(extract_client_ip(&h, "127.0.0.1"), "198.51.100.42");

    // Spoofed CF-Connecting-IP without CF-Ray must not override X-Forwarded-For
    let mut spoofed_cf = HeaderMap::new();
    spoofed_cf.insert(
        "cf-connecting-ip",
        HeaderValue::from_static("198.51.100.42"),
    );
    spoofed_cf.insert(
        "x-forwarded-for",
        HeaderValue::from_static("203.0.113.9, 10.0.0.1"),
    );
    assert_eq!(extract_client_ip(&spoofed_cf, "127.0.0.1"), "203.0.113.9");

    let mut xff = HeaderMap::new();
    xff.insert(
        "x-forwarded-for",
        HeaderValue::from_static("203.0.113.9, 10.0.0.1"),
    );
    assert_eq!(extract_client_ip(&xff, "127.0.0.1"), "203.0.113.9");

    let mut xri = HeaderMap::new();
    xri.insert("x-real-ip", HeaderValue::from_static("::ffff:192.0.2.55"));
    assert_eq!(extract_client_ip(&xri, "127.0.0.1"), "192.0.2.55");

    assert_eq!(
        extract_client_ip(&HeaderMap::new(), "127.0.0.1"),
        "127.0.0.1"
    );

    // Spoofed forwarding headers from a non-loopback LAN peer must be ignored
    assert_eq!(extract_client_ip(&h, "192.168.1.99"), "192.168.1.99");
    assert_eq!(
        extract_client_ip(&xff, "::ffff:192.168.1.88"),
        "192.168.1.88"
    );
    assert_eq!(extract_client_ip(&xff, "::1"), "203.0.113.9");

    // 2. Windows extended-length path stripping
    assert_eq!(
        normalize_display_path(r"\\?\G:\AICODE\nonexistent_demo_dir"),
        r"G:\AICODE\nonexistent_demo_dir"
    );
    assert_eq!(
        normalize_display_path(r"\\?\UNC\server\share\repo"),
        r"\\server\share\repo"
    );

    // 3. Workspace alias matching
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.workspaces.push(WorkspaceConfig {
        name: "202603_gTool".to_string(),
        path: dir.path().to_string_lossy().to_string(),
        permission: WorkspacePermission::Rw,
        description: "Windows efficiency toolkit".to_string(),
        aliases: vec!["gTool".to_string(), "工具箱项目".to_string()],
    });
    assert_eq!(cfg.find_workspace("gtool").unwrap().name, "202603_gTool");
    assert_eq!(
        cfg.find_workspace("工具箱项目").unwrap().name,
        "202603_gTool"
    );
}

#[test]
fn test_tool_profile_filtering_and_watchdog_threshold() {
    assert!(crate::config::tool_allowed_by_profile(
        "",
        "desktop_screenshot"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "full",
        "desktop_screenshot"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "coding-core",
        "fs_apply_edits"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "coding-core",
        "fs_rollback_batch"
    ));
    assert!(!crate::config::tool_allowed_by_profile(
        "coding-core",
        "desktop_screenshot"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "ops-readonly",
        "sys_overview"
    ));
    assert!(!crate::config::tool_allowed_by_profile(
        "ops-readonly",
        "fs_write"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "patrol-only",
        "patrol_heartbeat"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "patrol-only",
        "bot_heartbeat"
    ));
    assert!(crate::config::tool_allowed_by_profile(
        "patrol-only",
        "bot_create"
    ));
    assert!(!crate::config::tool_allowed_by_profile(
        "patrol-only",
        "shell_exec"
    ));

    // Verify all new mutating/exec tools are blocked in global Readonly mode
    assert!(crate::security::is_mutating_or_exec_tool(
        "fs_rollback_batch"
    ));
    assert!(crate::security::is_mutating_or_exec_tool("worker_dispatch"));
    assert!(crate::security::is_mutating_or_exec_tool("bot_create"));
    assert!(crate::security::is_mutating_or_exec_tool("bot_delete"));
    assert!(crate::security::is_mutating_or_exec_tool("bot_record_run"));
    assert!(crate::security::is_mutating_or_exec_tool("bot_delegate"));
    assert!(crate::security::is_mutating_or_exec_tool(
        "bot_schedule_sync"
    ));
    assert!(crate::security::is_mutating_or_exec_tool(
        "patrol_card_upsert"
    ));
    assert!(!crate::security::is_mutating_or_exec_tool("bot_heartbeat"));
    assert!(!crate::security::is_mutating_or_exec_tool("run_timeline"));

    assert!(!crate::tunnel::should_trigger_watchdog_restart(1, true));
    assert!(crate::tunnel::should_trigger_watchdog_restart(2, true));
    assert!(crate::tunnel::should_trigger_watchdog_restart(0, false));
}

#[test]
fn test_all_tools_have_annotations_and_valid_gemini_schemas() {
    let tools = crate::mcp::tools::all_tool_definitions();
    assert_eq!(tools.len(), 99);
    let full_policy = crate::config::default_policies()
        .into_iter()
        .find(|p| p.id == "full")
        .expect("full policy");
    for mut t in tools {
        assert!(
            full_policy
                .enabled_tools
                .get(t.name.as_ref())
                .copied()
                .unwrap_or(false),
            "tool '{}' is missing from default full policy (build_tool_map in config.rs)",
            t.name
        );
        assert!(
            t.annotations.is_some(),
            "tool '{}' is missing ToolAnnotations",
            t.name
        );
        crate::mcp::tools::sanitize_tool_schema_for_gemini(&mut t);
        crate::mcp::tools::validate_gemini_schema(t.name.as_ref(), t.input_schema.as_ref())
            .unwrap_or_else(|e| panic!("schema validation failed: {}", e));
    }
}

#[test]
fn test_mcp_sessions_and_magpie_usage_aggregation() {
    let tmp = tempfile::tempdir().unwrap();
    let db = crate::db::Database::open(&tmp.path().join("test.db")).unwrap();

    // Session A: high cache hit, small uncached input/output
    db.insert_orchestrator_call(&crate::db::OrchestratorCallRecord {
        id: 0,
        timestamp: "2026-12-18T01:00:00Z".to_string(),
        session_key: "sess-cached".to_string(),
        thread_id: "th-a".to_string(),
        magpie_session: "mcpbox:demo:sess-cached".to_string(),
        workspace: "demo".to_string(),
        task_id: "T-001".to_string(),
        source_agent: "Gemini".to_string(),
        role: "coder".to_string(),
        model: "auto/glm-5.4".to_string(),
        provider: "zhipu".to_string(),
        input_tokens: 100,
        output_tokens: 50,
        cache_read: 9900,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning_tokens: 0,
        cache_unknown: false,
        cost_usd: 0.01,
        duration_ms: 1200,
        status: "ok".to_string(),
        error_message: None,
        prompt_preview: "cached prompt".to_string(),
        response_preview: "ok".to_string(),
        hit_rate: Some(0.99),
        all_tokens: 10050,
        no_cache_tokens: 150,
    })
    .unwrap();

    // Session B: larger uncached input/output, cache_unknown=true (must NOT dilute HitRate!)
    db.insert_orchestrator_call(&crate::db::OrchestratorCallRecord {
        id: 0,
        timestamp: "2026-12-18T02:00:00Z".to_string(),
        session_key: "sess-nocache".to_string(),
        thread_id: "th-b".to_string(),
        magpie_session: "mcpbox:demo:sess-nocache".to_string(),
        workspace: "demo".to_string(),
        task_id: String::new(),
        source_agent: "Gemini".to_string(),
        role: "reviewer".to_string(),
        model: "omlx/Qwen3".to_string(),
        provider: "omlx".to_string(),
        input_tokens: 800,
        output_tokens: 200,
        cache_read: 0,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning_tokens: 0,
        cache_unknown: true,
        cost_usd: 0.0,
        duration_ms: 800,
        status: "ok".to_string(),
        error_message: None,
        prompt_preview: "uncached prompt".to_string(),
        response_preview: "ok".to_string(),
        hit_rate: None,
        all_tokens: 1000,
        no_cache_tokens: 1000,
    })
    .unwrap();

    // With cache enabled, sess-cached (10050) ranks #1
    let with_cache = db.get_usage_overview(Some("demo"), None, true).unwrap();
    assert_eq!(with_cache.top_sessions[0].session_key, "sess-cached");
    // Global hit rate excludes cache_unknown call -> stays 9900 / 10000 = 0.99 (1/2 covered)
    assert_eq!(with_cache.totals.cache_covered_calls, 1);
    assert_eq!(with_cache.totals.cache_unknown_calls, 1);
    assert!((with_cache.totals.hit_rate.unwrap() - 0.99).abs() < 1e-6);

    // Without cache, sess-nocache (1000) ranks #1 over sess-cached (150)
    let without_cache = db.get_usage_overview(Some("demo"), None, false).unwrap();
    assert_eq!(without_cache.top_sessions[0].session_key, "sess-nocache");

    // Detail & delete roundtrip
    let detail = db.get_mcp_session_detail("sess-cached").unwrap().unwrap();
    assert_eq!(detail.calls.len(), 1);
    let (c_del, _, _) = db.delete_mcp_session("sess-cached").unwrap();
    assert_eq!(c_del, 1);
    assert!(db.get_mcp_session_detail("sess-cached").unwrap().is_none());
}
