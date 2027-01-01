use super::*;
use crate::config::AppConfig;
use std::path::Path;

#[tokio::test]
async fn test_fs_read_batch_patch_tolerance_move_and_write_guard() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "alpha\nbeta\ngamma\nbeta\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "line1\nline2\nline3\n").unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Write guard blocks overwriting unread existing file unless force=true
    let mut w_args = Map::new();
    w_args.insert("path".into(), json!("b.txt"));
    w_args.insert("content".into(), json!("overwritten"));
    let err = dispatch_tool(&state, &client, "fs_write", &w_args)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("WRITE_GUARD"));

    // 2. fs_read_batch reads both files and marks them as read
    let mut b_args = Map::new();
    b_args.insert("paths".into(), json!(["a.txt", "b.txt"]));
    let res = dispatch_tool(&state, &client, "fs_read_batch", &b_args)
        .await
        .unwrap();
    let text = format!("{:?}", res);
    assert!(text.contains("a.txt") && text.contains("b.txt"));

    // Now fs_write succeeds without force because b.txt was read
    dispatch_tool(&state, &client, "fs_write", &w_args)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "overwritten"
    );

    // 3. fs_patch expected_replacements catches ambiguous matches (2 occurrences of 'beta')
    let mut p_args = Map::new();
    p_args.insert("path".into(), json!("a.txt"));
    p_args.insert("old_str".into(), json!("beta"));
    p_args.insert("new_str".into(), json!("BETA"));
    let err = dispatch_tool(&state, &client, "fs_patch", &p_args)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("expected 1 replacement"));

    // 4. fs_patch mismatch returns closest context with line numbers
    let mut p_miss = Map::new();
    p_miss.insert("path".into(), json!("a.txt"));
    p_miss.insert("old_str".into(), json!("alphX\nbeta"));
    p_miss.insert("new_str".into(), json!("fixed"));
    let err = dispatch_tool(&state, &client, "fs_patch", &p_miss)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Closest context"));

    // 5. fs_move renames file and snapshots it
    let mut m_args = Map::new();
    m_args.insert("from".into(), json!("b.txt"));
    m_args.insert("to".into(), json!("sub/b_moved.txt"));
    dispatch_tool(&state, &client, "fs_move", &m_args)
        .await
        .unwrap();
    assert!(!dir.path().join("b.txt").exists());
    assert!(dir.path().join("sub/b_moved.txt").exists());
}

#[tokio::test]
async fn test_persistent_terminal_lifecycle_and_kill_switch() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::state::AppState;

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("nested")).unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);

    let (info, _) = state
        .term_pool
        .open_session("default".to_string(), dir.path(), None)
        .await
        .unwrap();
    assert_eq!(state.term_pool.active_count().await, 1);

    let (_out, cwd, completed) = state
        .term_pool
        .send_input(&info.session_id, "cd nested", 10000)
        .await
        .unwrap();
    assert!(completed);
    assert!(cwd.to_lowercase().ends_with("nested"));

    // Kill switch terminates all active terminal sessions
    let killed = state.trigger_kill_switch(true).await.unwrap();
    assert!(killed >= 1);
    assert_eq!(state.term_pool.active_count().await, 0);
}

#[tokio::test]
async fn test_doctor_validates_config_and_schemas() {
    use crate::config::AppConfig;
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.save(&cfg_path).unwrap();

    let report = crate::doctor::run_doctor(&cfg_path, None).await.unwrap();
    assert!(
        !report.has_failures(),
        "doctor reported failures: {:?}",
        report.items
    );
    assert!(report
        .items
        .iter()
        .any(|i| i.name == "MCP Tool Schemas" && i.level == crate::doctor::CheckLevel::Pass));
}

#[test]
fn test_dangerous_command_denylist_and_custom_patterns() {
    use crate::security::{check_dangerous_command, validate_command_with_denylist};
    let wl = vec![
        "git".to_string(),
        "python".to_string(),
        "cat".to_string(),
        "docker".to_string(),
    ];

    // Normal safe commands pass
    assert!(validate_command_with_denylist("git status", &wl, &[]).is_ok());
    assert!(validate_command_with_denylist("python --version", &wl, &[]).is_ok());

    // Destructive git ops blocked even though `git` is whitelisted
    assert!(validate_command_with_denylist("git push --force origin main", &wl, &[]).is_err());
    assert!(validate_command_with_denylist("git reset --hard HEAD~1", &wl, &[]).is_err());
    assert!(validate_command_with_denylist("git branch -D main", &wl, &[]).is_err());

    // Secret/config file exfiltration via whitelisted `cat` blocked
    assert!(validate_command_with_denylist("cat config.toml", &wl, &[]).is_err());

    // Dangerous inline interpreter payload blocked
    assert!(validate_command_with_denylist(
        "python -c \"import shutil; shutil.rmtree('.')\"",
        &wl,
        &[]
    )
    .is_err());

    // Chained builtin bypass blocked
    assert!(check_dangerous_command("cd subdir && rm -rf /", &[]).is_err());

    // User-defined custom blocked pattern works
    let custom = vec!["docker rm".to_string()];
    assert!(validate_command_with_denylist("docker ps", &wl, &custom).is_ok());
    assert!(validate_command_with_denylist("docker rm -f app", &wl, &custom).is_err());
}

#[test]
fn test_admin_username_default_and_audit_purge() {
    use crate::config::AppConfig;
    use crate::db::Database;

    let dir = tempfile::tempdir().unwrap();
    let cfg = AppConfig::new_default("secret123", "tok", dir.path());
    assert_eq!(cfg.admin.username, "admin");

    let db = Database::open(&dir.path().join("purge.db")).unwrap();
    db.insert_audit_with_workspace("t1", "127.0.0.1", "proj_a", "fs_read", "a", 1, "ok", None)
        .unwrap();
    db.insert_audit_with_workspace("t1", "127.0.0.1", "proj_b", "fs_read", "b", 1, "ok", None)
        .unwrap();
    assert_eq!(
        db.query_audits(None, None, None, None, 10).unwrap().len(),
        2
    );
    assert_eq!(
        db.query_audits(None, None, Some("proj_a"), None, 10)
            .unwrap()
            .len(),
        1
    );

    // Workspace-scoped purge only removes proj_a logs
    let deleted_a = db.purge_audits(None, Some("proj_a")).unwrap();
    assert_eq!(deleted_a, 1);
    let remaining = db.query_audits(None, None, None, None, 10).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].workspace, "proj_b");

    let deleted_rest = db.purge_audits(None, None).unwrap();
    assert_eq!(deleted_rest, 1);
    assert_eq!(
        db.query_audits(None, None, None, None, 10).unwrap().len(),
        0
    );
}

#[test]
fn test_oauth_refresh_sqlite_persistence_and_grace_period() {
    use crate::config::sha256_hex;
    use crate::db::Database;
    use chrono::{Duration, Utc};

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("oauth.db");
    let h1 = sha256_hex("mcp_rt_old");
    let h2 = sha256_hex("mcp_rt_new");
    let exp = (Utc::now() + Duration::days(30)).to_rfc3339();

    // Write and reopen DB to verify persistence across restarts
    {
        let db = Database::open(&db_path).unwrap();
        db.insert_oauth_refresh(&h1, "cid_1", "full", &["default".into()], &exp)
            .unwrap();
    }
    let db = Database::open(&db_path).unwrap();
    let row = db.get_oauth_refresh(&h1).unwrap().unwrap();
    assert_eq!(row.client_id, "cid_1");
    assert!(row.replaced_at.is_none());

    // Mark rotated now -> within 300s grace period
    let now_str = Utc::now().to_rfc3339();
    db.mark_oauth_refresh_replaced(&h1, &h2, &now_str).unwrap();
    let rotated = db.get_oauth_refresh(&h1).unwrap().unwrap();
    let rep_ts = chrono::DateTime::parse_from_rfc3339(rotated.replaced_at.as_deref().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    assert!((Utc::now() - rep_ts).num_seconds() <= 300);
    assert_eq!(rotated.replaced_by_hash.as_deref(), Some(h2.as_str()));
}

#[test]
fn test_sanitize_schema_for_gemini() {
    use serde_json::json;
    let mut raw = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "$defs": { "Foo": { "type": "string" } },
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "big_num": { "type": "integer", "minimum": -999999999999i64, "maximum": 999999999999i64, "const": 1 },
            "empty_prop": {},
            "nullable_str": { "anyOf": [{ "type": "null" }, { "type": "string" }] }
        }
    });
    crate::mcp::tools::sanitize_schema_for_gemini(&mut raw);
    assert!(raw.get("$schema").is_none());
    assert!(raw.get("additionalProperties").is_none());
    assert!(raw.get("$defs").is_none());
    assert_eq!(raw["properties"]["big_num"]["maximum"], i32::MAX);
    assert_eq!(raw["properties"]["big_num"]["minimum"], i32::MIN);
    assert!(raw["properties"]["big_num"].get("const").is_none());
    assert_eq!(raw["properties"]["empty_prop"]["type"], "string");
    assert_eq!(raw["properties"]["nullable_str"]["type"], "string");
    assert!(raw["properties"]["nullable_str"].get("anyOf").is_none());
}

#[tokio::test]
async fn test_eol_normalization_and_fs_apply_edits_atomic_rollback() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    let f1 = dir.path().join("win.txt");
    let f2 = dir.path().join("unix.txt");
    std::fs::write(&f1, "line1\r\nline2\r\nline3\r\n").unwrap();
    std::fs::write(&f2, "hello\nworld\n").unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("edits.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Failing second hunk must leave BOTH files untouched (atomic rollback)
    let mut fail_args = Map::new();
    fail_args.insert(
        "edits".into(),
        json!([
            { "path": "win.txt", "old_str": "line1\nline2", "new_str": "L1\nL2" },
            { "path": "unix.txt", "old_str": "nonexistent", "new_str": "oops" }
        ]),
    );
    let err = dispatch_tool(&state, &client, "fs_apply_edits", &fail_args)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("BATCH_EDIT_FAILED"));
    assert_eq!(
        std::fs::read_to_string(&f1).unwrap(),
        "line1\r\nline2\r\nline3\r\n"
    );

    // 2. Valid batch edit matches LF needle against CRLF file and preserves CRLF on disk!
    let mut ok_args = Map::new();
    ok_args.insert(
        "edits".into(),
        json!([
            { "path": "win.txt", "old_str": "line1\nline2", "new_str": "LINE1\nLINE2" },
            { "path": "unix.txt", "old_str": "world", "new_str": "rust" }
        ]),
    );
    dispatch_tool(&state, &client, "fs_apply_edits", &ok_args)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&f1).unwrap(),
        "LINE1\r\nLINE2\r\nline3\r\n"
    );
    assert_eq!(std::fs::read_to_string(&f2).unwrap(), "hello\nrust\n");
}

#[test]
fn test_ansi_strip_and_head_tail_truncation_with_spool_log() {
    use crate::security::{format_bounded_output, strip_ansi_codes};
    let colored = "\x1b[31mERROR:\x1b[0m build failed";
    assert_eq!(strip_ansi_codes(colored), "ERROR: build failed");

    let dir = tempfile::tempdir().unwrap();
    let logs_dir = dir.path().join("logs");
    let head_marker = "HEAD_START_MARKER\n";
    let tail_marker = "\nTAIL_FINAL_ERROR_MARKER";
    let middle = "x".repeat(20_000);
    let big = format!("{}{}{}", head_marker, middle, tail_marker);

    let formatted = format_bounded_output(&big, 10 * 1024, &logs_dir, "test_cmd");
    assert!(formatted.contains("HEAD_START_MARKER"));
    assert!(formatted.contains("TAIL_FINAL_ERROR_MARKER"));
    assert!(formatted.contains("full_log_path="));
    assert!(std::fs::read_dir(&logs_dir).unwrap().count() == 1);
}

#[tokio::test]
async fn test_fs_patch_multi_hunk_atomic_and_single_snapshot() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("app.rs");
    let initial = "fn alpha() {}\r\nfn beta() {}\r\nfn gamma() {}\r\n";
    std::fs::write(&target, initial).unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("patch_multi.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, Arc::clone(&db));
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Failing second hunk must abort atomically: file untouched & 0 snapshots created
    let mut fail_args = Map::new();
    fail_args.insert("path".into(), json!("app.rs"));
    fail_args.insert(
        "edits".into(),
        json!([
            { "old_str": "fn alpha() {}", "new_str": "fn alpha_v2() {}" },
            { "old_str": "fn gammX() {}", "new_str": "fn gamma_v2() {}" }
        ]),
    );
    let err = dispatch_tool(&state, &client, "fs_patch", &fail_args)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("hunk #2 of 2"));
    assert!(err.to_string().contains("Closest context"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), initial);
    assert_eq!(
        db.list_snapshots(None, None, None, None, 10).unwrap().len(),
        0
    );

    // 2. Valid multi-hunk patch applies all hunks, preserves CRLF, and creates exactly 1 snapshot
    let mut ok_args = Map::new();
    ok_args.insert("path".into(), json!("app.rs"));
    ok_args.insert(
        "edits".into(),
        json!([
            { "old_str": "fn alpha() {}", "new_str": "fn alpha_v2() {}" },
            { "old_str": "fn gamma() {}", "new_str": "fn gamma_v2() {}" }
        ]),
    );
    let out = dispatch_tool(&state, &client, "fs_patch", &ok_args)
        .await
        .unwrap();
    let out_str = format!("{:?}", out);
    assert!(out_str.contains("hunks=2"));
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "fn alpha_v2() {}\r\nfn beta() {}\r\nfn gamma_v2() {}\r\n"
    );
    assert_eq!(
        db.list_snapshots(None, None, None, None, 10).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn test_desktop_close_window_blacklist_and_policy_gates() {
    use crate::config::{AppConfig, SecurityMode};
    use crate::desktop::{check_close_window_safety, close_desktop_window, CloseWindowOptions};
    use crate::security::check_tool_gate;

    let self_pid = std::process::id();
    // Protected system & shell processes blocked
    for proc_name in [
        "explorer",
        "EXPLORER.EXE",
        "csrss",
        "lsass",
        "wininit",
        "winlogon",
        "smss",
        "services",
        "svchost",
        "dwm",
        "cmd.exe",
        "powershell",
        "pwsh",
        "wt",
        "conhost",
        "mcp-server-box",
    ] {
        let err = check_close_window_safety(12345, proc_name, self_pid, Some(99999)).unwrap_err();
        assert!(
            err.to_string().contains("PROTECTED_PROCESS_BLOCKED"),
            "expected '{}' to be blocked, got: {}",
            proc_name,
            err
        );
    }

    // Self PID and parent PID blocked
    assert!(
        check_close_window_safety(self_pid, "my-app", self_pid, Some(99999))
            .unwrap_err()
            .to_string()
            .contains("PROTECTED_PROCESS_BLOCKED")
    );
    assert!(
        check_close_window_safety(99999, "my-app", self_pid, Some(99999))
            .unwrap_err()
            .to_string()
            .contains("PROTECTED_PROCESS_BLOCKED")
    );

    // Normal user app passes safety check
    assert!(check_close_window_safety(54321, "zt-tunnel-gui.exe", self_pid, Some(99999)).is_ok());

    // Calling close_desktop_window with self PID or protected process fails closed immediately
    let err_self = close_desktop_window(CloseWindowOptions {
        window_title: None,
        pid: Some(self_pid),
        process_name: None,
        wait_ms: Some(100),
    })
    .await
    .unwrap_err();
    assert!(err_self.to_string().contains("PROTECTED_PROCESS_BLOCKED"));

    let err_empty = close_desktop_window(CloseWindowOptions {
        window_title: None,
        pid: None,
        process_name: None,
        wait_ms: None,
    })
    .await
    .unwrap_err();
    assert!(err_empty.to_string().contains("INVALID_ARGUMENT"));

    // Policy & global mode gates: blocked in Readonly / low / medium; allowed in Readwrite + full
    let mut cfg = AppConfig::new_default("pw", "tok", Path::new("."));
    assert!(check_tool_gate(&cfg, "low", "desktop_close_window").is_err());
    assert!(check_tool_gate(&cfg, "medium", "desktop_close_window").is_err());
    assert!(check_tool_gate(&cfg, "full", "desktop_close_window").is_err()); // Readonly mode
    cfg.security.mode = SecurityMode::Readwrite;
    assert!(check_tool_gate(&cfg, "full", "desktop_close_window").is_ok());
}

#[test]
fn test_smart_hold_and_proc_logs_120s_bounds() {
    use crate::mcp::tools::{resolve_proc_wait_secs, resolve_shell_hold_secs};

    // shell_exec: default 45s when omitted, explicit up to 120s honored, >120 clamped to 120, 0 clamped to 1
    assert_eq!(resolve_shell_hold_secs(None, 45), 45);
    assert_eq!(resolve_shell_hold_secs(Some(90), 45), 90);
    assert_eq!(resolve_shell_hold_secs(Some(120), 45), 120);
    assert_eq!(resolve_shell_hold_secs(Some(300), 45), 120);
    assert_eq!(resolve_shell_hold_secs(Some(0), 45), 1);

    // proc_logs: default 0, up to 120s honored, >120 clamped to 120
    assert_eq!(resolve_proc_wait_secs(None), 0);
    assert_eq!(resolve_proc_wait_secs(Some(45)), 45);
    assert_eq!(resolve_proc_wait_secs(Some(90)), 90);
    assert_eq!(resolve_proc_wait_secs(Some(120)), 120);
    assert_eq!(resolve_proc_wait_secs(Some(500)), 120);
}

#[tokio::test]
async fn test_desktop_screenshot_validation_and_missing_window() {
    use crate::desktop::{
        capture_screenshot_with_options, validate_screenshot_options, ScreenshotOptions,
    };

    assert!(validate_screenshot_options(&ScreenshotOptions {
        quality: 75,
        max_width: 1280,
        window_title: None,
        pid: Some(0),
    })
    .is_err());

    assert!(validate_screenshot_options(&ScreenshotOptions {
        quality: 75,
        max_width: 1280,
        window_title: Some("   ".to_string()),
        pid: None,
    })
    .is_err());

    #[cfg(target_os = "windows")]
    {
        let err = capture_screenshot_with_options(ScreenshotOptions {
            quality: 75,
            max_width: 1280,
            window_title: Some("__MCP_NONEXISTENT_WINDOW_XYZ_99999__".to_string()),
            pid: None,
        })
        .await
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("WINDOW_NOT_FOUND"),
            "unexpected error: {}",
            msg
        );
        assert!(
            msg.contains("Visible windows:"),
            "expected window list hint: {}",
            msg
        );
    }
}

#[tokio::test]
async fn test_mcp_session_soft_renewal_and_doctor_keepalive() {
    use crate::config::AppConfig;
    use crate::db::Database;
    use crate::state::AppState;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("sess.db")).unwrap());
    let state = AppState::new(cfg_path.clone(), cfg, db);

    // First touch registers/renews session; second touch refreshes existing session
    assert!(state.touch_or_renew_mcp_session("sess-abc", 7200).await);
    assert!(!state.touch_or_renew_mcp_session("sess-abc", 7200).await);

    let report = crate::doctor::run_doctor(&cfg_path, None).await.unwrap();
    assert!(
        !report.has_failures(),
        "doctor reported failures: {:?}",
        report.items
    );
    let transport_item = report
        .items
        .iter()
        .find(|i| i.name == "Transport & Keepalive")
        .expect("missing Transport & Keepalive doctor check");
    assert_eq!(transport_item.level, crate::doctor::CheckLevel::Pass);
    assert!(transport_item.detail.contains("SSE keepalive=15s"));
    assert!(transport_item.detail.contains("max=120s"));
}

#[test]
fn test_mcp_icon_url_validation_and_decoding() {
    use base64::Engine;

    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"></svg>"#;
    let data_uri = format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(svg.as_bytes())
    );
    assert!(crate::web::validate_mcp_icon_url(&data_uri).is_ok());
    let (mime, bytes) = crate::web::decode_data_uri_icon(&data_uri).unwrap();
    assert_eq!(mime, "image/svg+xml");
    assert_eq!(bytes, svg.as_bytes());

    assert!(crate::web::validate_mcp_icon_url("https://example.com/icon.png").is_ok());
    assert!(crate::web::validate_mcp_icon_url("javascript:alert(1)").is_err());
    assert!(crate::web::validate_mcp_icon_url("data:text/html;base64,PGh0bWw+").is_err());
}

#[tokio::test]
async fn test_gemini_mcp_icon_routes_headers_and_server_info() {
    use axum::extract::State;
    use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
    use base64::Engine;
    use rmcp::ServerHandler;

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("admin123", "tok-icon-test", dir.path());
    cfg.server.allowed_hosts = vec!["home.example.com".to_string()];
    let db = Arc::new(crate::db::Database::open(&dir.path().join("icon.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, cfg, db);

    // 1. Default ServerInfo: ProtocolVersion::LATEST + websiteUrl + PNG first, SVG second
    let handler = crate::mcp::McpBoxHandler::new(Arc::clone(&state));
    let info = handler.get_info();
    assert_eq!(info.protocol_version, rmcp::model::ProtocolVersion::LATEST);
    assert_eq!(
        info.server_info.website_url.as_deref(),
        Some("https://home.example.com")
    );
    let icons = info
        .server_info
        .icons
        .expect("server_info.icons should be present");
    assert_eq!(icons.len(), 2);
    assert_eq!(icons[0].src, "https://home.example.com/favicon.png");
    assert_eq!(icons[0].mime_type.as_deref(), Some("image/png"));
    assert_eq!(
        icons[0].sizes.as_deref(),
        Some(&["192x192".to_string()][..])
    );
    assert_eq!(icons[1].src, "https://home.example.com/favicon.svg");
    assert_eq!(icons[1].mime_type.as_deref(), Some("image/svg+xml"));

    // 1b. /robots.txt must return plain text allowing crawlers (not SPA index.html)
    let robots_resp = crate::web::robots_txt_handler().await;
    assert_eq!(robots_resp.status(), StatusCode::OK);
    assert_eq!(
        robots_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/plain; charset=utf-8")
    );

    // 2. /favicon.png & /apple-touch-icon.png must return image/png without CSP sandbox
    let png_resp = crate::web::mcp_icon_handler(
        State(Arc::clone(&state)),
        "/favicon.png".parse::<Uri>().unwrap(),
        HeaderMap::new(),
    )
    .await;
    assert_eq!(png_resp.status(), StatusCode::OK);
    assert_eq!(
        png_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/png")
    );
    assert!(
        png_resp
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .is_none(),
        "icon response must not send Content-Security-Policy: sandbox"
    );
    assert_eq!(
        png_resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("*")
    );
    let etag = png_resp
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .expect("missing ETag")
        .to_string();
    assert!(png_resp.headers().get(header::CONTENT_LENGTH).is_some());

    // 3. Conditional GET with matching If-None-Match returns 304 Not Modified
    let mut inm_headers = HeaderMap::new();
    inm_headers.insert(header::IF_NONE_MATCH, HeaderValue::from_str(&etag).unwrap());
    let not_mod = crate::web::mcp_icon_handler(
        State(Arc::clone(&state)),
        "/favicon.png".parse::<Uri>().unwrap(),
        inm_headers,
    )
    .await;
    assert_eq!(not_mod.status(), StatusCode::NOT_MODIFIED);

    // 4. Custom PNG data URI on /favicon.ico wraps PNG inside a valid ICO header (00 00 01 00)
    let tiny_png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
    let ico_wrapped = crate::web::wrap_png_as_ico(tiny_png);
    assert_eq!(&ico_wrapped[0..4], &[0, 0, 1, 0]);
    assert_eq!(&ico_wrapped[22..], tiny_png);

    {
        let mut guard = state.config.write().await;
        guard.server.mcp_icon_url = Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(tiny_png)
        ));
    }
    let ico_resp = crate::web::mcp_icon_handler(
        State(Arc::clone(&state)),
        "/favicon.ico".parse::<Uri>().unwrap(),
        HeaderMap::new(),
    )
    .await;
    assert_eq!(ico_resp.status(), StatusCode::OK);
    assert_eq!(
        ico_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/x-icon")
    );

    // 5. /favicon.svg always returns SVG MIME
    let svg_resp = crate::web::mcp_icon_handler(
        State(Arc::clone(&state)),
        "/favicon.svg".parse::<Uri>().unwrap(),
        HeaderMap::new(),
    )
    .await;
    assert_eq!(svg_resp.status(), StatusCode::OK);
    assert_eq!(
        svg_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/svg+xml; charset=utf-8")
    );
}

#[test]
fn test_custom_tray_icon_dib_generation() {
    let dib = crate::tray::build_custom_tray_icon_dib();
    // 40-byte BITMAPINFOHEADER + 32*32*4 BGRA XOR pixels + 32*4 AND mask
    assert_eq!(dib.len(), 40 + 32 * 32 * 4 + 128);
    assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
    assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 32);
    assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 64);
    // Corner pixel (0, 0) should be fully transparent (rounded squircle)
    assert_eq!(dib[40 + 3], 0);
    // Center pixel (16, 16) should be fully opaque
    let center_offset = 40 + (16 * 32 + 16) * 4;
    assert_eq!(dib[center_offset + 3], 255);
}

#[test]
fn test_default_user_data_dir_and_route_info_extraction() {
    let dir = crate::config::default_user_data_dir();
    let dir_str = dir.to_string_lossy();
    assert!(
        dir_str.ends_with("mcp-server-box") || dir_str.ends_with(".mcp-server-box"),
        "unexpected user data dir: {}",
        dir_str
    );

    let mut cf_headers = http::HeaderMap::new();
    cf_headers.insert("host", "127.0.0.1:8787".parse().unwrap());
    cf_headers.insert("x-forwarded-host", "mcp.example.com".parse().unwrap());
    cf_headers.insert("x-forwarded-proto", "https".parse().unwrap());
    cf_headers.insert("cf-connecting-ip", "203.0.113.9".parse().unwrap());
    cf_headers.insert("cf-ray", "8abc123-LAX".parse().unwrap());
    let cf_info = crate::security::extract_request_route_info(&cf_headers, "127.0.0.1");
    assert_eq!(cf_info.request_host, "mcp.example.com");
    assert!(cf_info.forward_via.starts_with("Cloudflare Tunnel ("));
    assert!(cf_info.forward_via.contains("CF-Connecting-IP=203.0.113.9"));

    let mut direct_headers = http::HeaderMap::new();
    direct_headers.insert("host", "127.0.0.1:8787".parse().unwrap());
    let direct_info = crate::security::extract_request_route_info(&direct_headers, "127.0.0.1");
    assert_eq!(direct_info.request_host, "127.0.0.1:8787");
    assert_eq!(direct_info.forward_via, "Direct (peer=127.0.0.1)");
}

#[tokio::test]
async fn test_fs_patch_ignores_null_edits_in_single_hunk_mode() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("demo.txt"), "hello world\n").unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open_in_memory().unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    let mut args = Map::new();
    args.insert("path".into(), json!("demo.txt"));
    args.insert("old_str".into(), json!("hello"));
    args.insert("new_str".into(), json!("hi"));
    args.insert("edits".into(), serde_json::Value::Null);

    let res = dispatch_tool(&state, &client, "fs_patch", &args)
        .await
        .unwrap();
    assert!(res[0].as_text().unwrap().text.contains("replacements=1"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("demo.txt")).unwrap(),
        "hi world\n"
    );
}

#[test]
fn test_desktop_policy_and_upstream_policy_rules() {
    use crate::config::{
        default_policies, DesktopExecutionMode, UpstreamPolicyMode, UpstreamPolicyRule,
    };

    let mut policies = default_policies();
    let low = policies.iter().find(|p| p.id == "low").unwrap();
    let med = policies.iter().find(|p| p.id == "medium").unwrap();
    let full = policies.iter().find(|p| p.id == "full").unwrap();

    assert_eq!(low.desktop_policy.max_mode, DesktopExecutionMode::DryRun);
    assert_eq!(
        med.desktop_policy.max_mode,
        DesktopExecutionMode::Background
    );
    assert_eq!(full.desktop_policy.max_mode, DesktopExecutionMode::Drive);
    assert!(low.desktop_policy.max_mode < med.desktop_policy.max_mode);
    assert!(med.desktop_policy.max_mode < full.desktop_policy.max_mode);
    assert!(low.desktop_policy.redact_passwords);
    assert!(!full.desktop_policy.allow_raw_coordinates);

    // Default upstream modes
    assert!(low
        .check_upstream_tool_allowed("freefall", "observe", true)
        .is_err());
    assert!(med
        .check_upstream_tool_allowed("freefall", "observe", true)
        .is_ok());
    assert!(med
        .check_upstream_tool_allowed("freefall", "act", false)
        .is_err());
    assert!(full
        .check_upstream_tool_allowed("freefall", "act", false)
        .is_ok());

    // Per-upstream allowlist + wildcard + denied_tools precedence
    let med_mut = policies.iter_mut().find(|p| p.id == "medium").unwrap();
    med_mut.upstream_rules.insert(
        "freefall".to_string(),
        UpstreamPolicyRule {
            mode: UpstreamPolicyMode::Allowlist,
            allowed_tools: vec!["freefall_*".to_string()],
            denied_tools: vec!["freefall_act".to_string()],
        },
    );
    assert!(med_mut
        .check_upstream_tool_allowed("freefall", "freefall_observe", false)
        .is_ok());
    assert!(med_mut
        .check_upstream_tool_allowed("freefall", "freefall_act", true)
        .is_err());
    assert!(med_mut
        .check_upstream_tool_allowed("freefall", "other_tool", true)
        .is_err());
}

#[tokio::test]
async fn test_desktop_uia_safety_gates_and_dry_run_input() {
    use crate::config::{DesktopExecutionMode, DesktopPolicy};
    use crate::desktop_uia::{
        check_blocked_hotkeys, check_desktop_app_policy, check_desktop_mode_ceiling,
        check_sensitive_action_keywords, normalize_hotkey, resolve_and_validate_input_actions,
        DesktopInputAction, UiElementCache, UiElementInfo, UiRect, UiTreeSnapshot,
    };

    let mut dp = DesktopPolicy::for_level("medium");
    // Mode ceiling: medium allows DryRun & Background, blocks Drive
    assert!(check_desktop_mode_ceiling(&dp, DesktopExecutionMode::DryRun).is_ok());
    assert!(check_desktop_mode_ceiling(&dp, DesktopExecutionMode::Background).is_ok());
    assert!(check_desktop_mode_ceiling(&dp, DesktopExecutionMode::Drive).is_err());

    // App denylist & allowlist
    assert!(check_desktop_app_policy(&dp, "1Password.exe", "1Password").is_err());
    assert!(check_desktop_app_policy(&dp, "notepad.exe", "Untitled - Notepad").is_ok());
    dp.allowed_apps = vec!["Code.exe".to_string()];
    assert!(check_desktop_app_policy(&dp, "notepad.exe", "Untitled - Notepad").is_err());
    assert!(check_desktop_app_policy(&dp, "Code.exe", "main.rs - Visual Studio Code").is_ok());

    // Hotkey normalization & blocking
    assert_eq!(normalize_hotkey("Alt + F4"), "alt+f4");
    assert_eq!(normalize_hotkey("Control+Alt+Delete"), "alt+ctrl+del");
    assert!(check_blocked_hotkeys(&dp, "ALT+F4").is_err());
    assert!(check_blocked_hotkeys(&dp, "ctrl+c").is_ok());

    // Sensitive action keywords
    assert!(check_sensitive_action_keywords(&dp, "确认支付", false).is_err());
    assert!(check_sensitive_action_keywords(&dp, "确认支付", true).is_ok());
    assert!(check_sensitive_action_keywords(&dp, "Search", false).is_ok());

    // Input action validation: raw coordinates denied by default, element_id allowed
    let cache = UiElementCache::new();
    cache
        .store(
            "tok",
            UiTreeSnapshot {
                hwnd: 12345,
                pid: 999,
                process: "Code.exe".to_string(),
                window_title: "VS Code".to_string(),
                window_rect: UiRect {
                    x: 0,
                    y: 0,
                    w: 1200,
                    h: 800,
                },
                elements: vec![UiElementInfo {
                    id: "#1".to_string(),
                    runtime_id: "42,1".to_string(),
                    control_type: "Button".to_string(),
                    name: "Run".to_string(),
                    automation_id: "btnRun".to_string(),
                    enabled: true,
                    is_password: false,
                    value: None,
                    patterns: vec!["invoke".to_string()],
                    rect: UiRect {
                        x: 100,
                        y: 200,
                        w: 80,
                        h: 30,
                    },
                }],
            },
        )
        .await;

    let raw_click = vec![DesktopInputAction {
        kind: "click".to_string(),
        element_id: None,
        x: Some(10),
        y: Some(20),
        text: None,
        keys: None,
        delta: None,
        ms: None,
    }];
    assert!(
        resolve_and_validate_input_actions(&dp, &cache, "tok", &raw_click, false)
            .await
            .is_err()
    );

    let elem_click = vec![DesktopInputAction {
        kind: "click".to_string(),
        element_id: Some("#1".to_string()),
        x: None,
        y: None,
        text: None,
        keys: None,
        delta: None,
        ms: None,
    }];
    let resolved = resolve_and_validate_input_actions(&dp, &cache, "tok", &elem_click, false)
        .await
        .unwrap();
    assert_eq!(resolved[0].x, Some(140));
    assert_eq!(resolved[0].y, Some(215));
}

#[tokio::test]
async fn test_t087_fs_read_batch_slices_and_dedup() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    let a_lines: Vec<String> = (1..=30).map(|i| format!("a_line_{}", i)).collect();
    let b_lines: Vec<String> = (1..=20).map(|i| format!("b_line_{}", i)).collect();
    std::fs::write(dir.path().join("a.txt"), a_lines.join("\n")).unwrap();
    std::fs::write(dir.path().join("b.txt"), b_lines.join("\n")).unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // Slices-only call targeting two ranges of the same file + another file
    let mut args = Map::new();
    args.insert(
        "slices".into(),
        json!([
            { "path": "a.txt", "start_line": 3, "end_line": 5 },
            { "path": "a.txt", "start_line": 25, "end_line": 27 },
            { "path": "b.txt", "start_line": 10, "end_line": 12 }
        ]),
    );
    let res = dispatch_tool(&state, &client, "fs_read_batch", &args)
        .await
        .unwrap();
    let text = res[0].as_text().unwrap().text.as_str();
    assert!(text.contains("=== a.txt (lines 3-5 of 30) ==="));
    assert!(text.contains("    3 | a_line_3"));
    assert!(text.contains("    5 | a_line_5"));
    assert!(!text.contains("a_line_6"));
    assert!(text.contains("=== a.txt (lines 25-27 of 30) ==="));
    assert!(text.contains("   25 | a_line_25"));
    assert!(text.contains("=== b.txt (lines 10-12 of 20) ==="));
    assert!(text.contains("   10 | b_line_10"));

    // Files read via slices must also satisfy WRITE_GUARD
    let mut w_args = Map::new();
    w_args.insert("path".into(), json!("b.txt"));
    w_args.insert("content".into(), json!("updated"));
    assert!(dispatch_tool(&state, &client, "fs_write", &w_args)
        .await
        .is_ok());
}

#[tokio::test]
async fn test_t087_fs_batch_search_fuzzy_and_32k_inline() {
    use crate::config::AppConfig;
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src/mcp/tools")).unwrap();
    std::fs::write(
        dir.path().join("src/mcp/tools/exec_runner.rs"),
        "pub fn run_checks() { /* needle_alpha */ }\n",
    )
    .unwrap();
    // Create a file producing >10 KiB but <32 KiB of matched lines to verify raised 32 KiB inline cap
    let mut big_lines = Vec::new();
    let pad = "中".repeat(120); // 360 UTF-8 bytes per line
    for i in 0..40 {
        big_lines.push(format!("HIT_32K_{:02}: {}", i, pad));
    }
    std::fs::write(dir.path().join("src/big_utf8.txt"), big_lines.join("\n")).unwrap();

    let cfg_path = dir.path().join("config.toml");
    let cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    let mut args = Map::new();
    args.insert(
        "queries".into(),
        json!([
            { "kind": "fuzzy", "pattern": "mcp exec" },
            { "kind": "literal", "pattern": "needle_alpha" },
            { "kind": "literal", "pattern": "HIT_32K_" }
        ]),
    );
    let res = dispatch_tool(&state, &client, "fs_batch_search", &args)
        .await
        .unwrap();
    let text = res[0].as_text().unwrap().text.as_str();
    assert!(text.contains("src/mcp/tools/exec_runner.rs"));
    assert!(text.contains("HIT_32K_00"));
    assert!(text.contains("HIT_32K_39"));
    assert!(
        text.len() > 10 * 1024,
        "expected >10 KiB inline output without spooling, got {} bytes",
        text.len()
    );
    assert!(
        !text.contains("truncated"),
        "output under 32 KiB should remain fully inline"
    );
}

#[tokio::test]
async fn test_t087_run_checks_concurrent_and_whitelist_guard() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::schema::validate_gemini_schema;
    use crate::mcp::tools::{all_tool_definitions, dispatch_tool};
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    // Verify updated/new tool schemas pass Gemini validation
    for tool in all_tool_definitions() {
        if matches!(
            tool.name.as_ref(),
            "fs_read_batch" | "fs_batch_search" | "run_checks"
        ) {
            validate_gemini_schema(tool.name.as_ref(), tool.input_schema.as_ref())
                .expect("tool schema must be Gemini-compatible");
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;

    let prog = "cargo";
    let pass_args = vec!["--version"];
    let fail_args = vec!["__nonexistent_subcmd_t087__"];

    if let Some(full_pol) = cfg.policies.iter_mut().find(|p| p.id == "full") {
        if !full_pol.shell_whitelist.iter().any(|w| w == prog) {
            full_pol.shell_whitelist.push(prog.to_string());
        }
    }
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Whitelist guard rejects non-whitelisted command before spawning any check
    let mut blocked_args = Map::new();
    blocked_args.insert(
        "checks".into(),
        json!([
            { "name": "ok_one", "command": prog, "args": pass_args },
            { "name": "bad_one", "command": "non_whitelisted_binary_xyz --check" }
        ]),
    );
    assert!(dispatch_tool(&state, &client, "run_checks", &blocked_args)
        .await
        .is_err());

    // 2. Concurrent execution: passing check stays compact, failing check surfaces tail logs
    let mut args = Map::new();
    args.insert(
        "checks".into(),
        json!([
            { "name": "passing_check", "command": prog, "args": pass_args },
            { "name": "failing_check", "command": prog, "args": fail_args }
        ]),
    );
    args.insert("timeout_secs".into(), json!(30));
    let res = dispatch_tool(&state, &client, "run_checks", &args)
        .await
        .unwrap();
    let text = res[0].as_text().unwrap().text.as_str();
    assert!(
        text.contains("Checks: 1/2 passed, 1 failed, 0 running"),
        "got:\n{}",
        text
    );
    assert!(text.contains("- [PASS] passing_check"), "got:\n{}", text);
    assert!(
        !text.contains("cargo 1."),
        "passing check stdout should be suppressed into compact summary, got:\n{}",
        text
    );
    assert!(
        text.contains("- [FAIL] failing_check (exit="),
        "got:\n{}",
        text
    );
    assert!(
        text.contains("no such command") || text.contains("__nonexistent_subcmd_t087__"),
        "failing check should include error tail log, got:\n{}",
        text
    );
}

#[tokio::test]
async fn test_t088_fs_read_byte_offset_pagination_and_multimodal_media() {
    use crate::config::AppConfig;
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    // 1. UTF-8 multi-byte text file > 1024 bytes for byte_offset pagination
    let long_utf8 = "中文测试片段-".repeat(200); // ~3800 UTF-8 bytes
    std::fs::write(dir.path().join("long_utf8.txt"), &long_utf8).unwrap();
    // 2. Minimal PDF magic-byte file
    std::fs::write(
        dir.path().join("sample.pdf"),
        b"%PDF-1.4\n%fake-body\n%%EOF",
    )
    .unwrap();
    // 3. Minimal WAV magic-byte file
    std::fs::write(
        dir.path().join("sample.wav"),
        b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00",
    )
    .unwrap();
    // 4. Minimal MP3 magic-byte file (ID3 header)
    std::fs::write(
        dir.path().join("sample.mp3"),
        b"ID3\x03\x00\x00\x00\x00\x00\x00",
    )
    .unwrap();

    let cfg_path = dir.path().join("config.toml");
    let cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // Byte-offset page 1 (pass mid-character offset 1 to verify UTF-8 boundary alignment)
    let mut args = Map::new();
    args.insert("path".into(), json!("long_utf8.txt"));
    args.insert("byte_offset".into(), json!(1));
    args.insert("max_bytes".into(), json!(1024));
    let page1 = dispatch_tool(&state, &client, "fs_read", &args)
        .await
        .unwrap();
    let p1_text = page1[0].as_text().unwrap().text.as_str();
    assert!(
        p1_text.contains("bytes 3-"),
        "should align to UTF-8 char boundary: {}",
        p1_text
    );
    assert!(
        p1_text.contains("pass byte_offset="),
        "should emit continuation hint: {}",
        p1_text
    );

    // PDF inline resource block
    let mut pdf_args = Map::new();
    pdf_args.insert("path".into(), json!("sample.pdf"));
    let pdf_res = dispatch_tool(&state, &client, "fs_read", &pdf_args)
        .await
        .unwrap();
    assert_eq!(pdf_res.len(), 2);
    assert!(pdf_res[1]
        .as_text()
        .unwrap()
        .text
        .contains("application/pdf"));

    // WAV inline resource block
    let mut wav_args = Map::new();
    wav_args.insert("path".into(), json!("sample.wav"));
    let wav_res = dispatch_tool(&state, &client, "fs_read", &wav_args)
        .await
        .unwrap();
    assert_eq!(wav_res.len(), 2);
    assert!(wav_res[1].as_text().unwrap().text.contains("audio/wav"));

    // MP3 inline resource block
    let mut mp3_args = Map::new();
    mp3_args.insert("path".into(), json!("sample.mp3"));
    let mp3_res = dispatch_tool(&state, &client, "fs_read", &mp3_args)
        .await
        .unwrap();
    assert_eq!(mp3_res.len(), 2);
    assert!(mp3_res[1].as_text().unwrap().text.contains("audio/mpeg"));
}

#[test]
fn test_t088_skills_instructions_opt_in_and_deterministic_order() {
    use crate::config::AppConfig;
    use crate::db::Database;
    use crate::mcp::McpBoxHandler;
    use crate::state::AppState;
    use rmcp::ServerHandler;

    let dir = tempfile::tempdir().unwrap();
    let skills_root = dir.path().join("skills");
    std::fs::create_dir_all(skills_root.join("zeta-skill")).unwrap();
    std::fs::create_dir_all(skills_root.join("alpha-skill")).unwrap();
    std::fs::write(
        skills_root.join("zeta-skill").join("SKILL.md"),
        "---\nname: zeta-skill\ndescription: Zeta task helper\n---\n# Body\n",
    )
    .unwrap();
    std::fs::write(
        skills_root.join("alpha-skill").join("SKILL.md"),
        "---\nname: alpha-skill\ndescription: Alpha task helper\n---\n# Body\n",
    )
    .unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.skills.paths = vec![skills_root.to_string_lossy().to_string()];
    cfg.skills.inject_into_instructions = false;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path.clone(), cfg.clone(), db.clone());
    let handler = McpBoxHandler::new(state);

    // Default opt-out: instructions stay slim without local skill list
    let info_off = handler.get_info();
    let ins_off = info_off.instructions.unwrap_or_default();
    assert!(!ins_off.contains("alpha-skill"));

    // Opt-in: deterministic alphabetical order
    let mut cfg_on = cfg;
    cfg_on.skills.inject_into_instructions = true;
    let state_on = AppState::new(cfg_path, cfg_on, db);
    let handler_on = McpBoxHandler::new(state_on);
    let info_on = handler_on.get_info();
    let ins_on = info_on.instructions.unwrap_or_default();
    let pos_alpha = ins_on.find("alpha-skill").expect("alpha-skill injected");
    let pos_zeta = ins_on.find("zeta-skill").expect("zeta-skill injected");
    assert!(
        pos_alpha < pos_zeta,
        "skills must be sorted deterministically"
    );
}

#[tokio::test]
async fn test_t089_batch_pipeline_workflow_and_security_guards() {
    use crate::config::{AppConfig, SecurityMode, WorkspacePermission};
    use crate::db::Database;
    use crate::mcp::tools::dispatch_tool;
    use crate::security::AuthenticatedClient;
    use crate::state::AppState;
    use serde_json::{json, Map};

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("demo.txt"), "hello world\nsecond line\n").unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("pw", "tok", dir.path());
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();

    let db = Arc::new(Database::open(&dir.path().join("test.db")).unwrap());
    let state = AppState::new(cfg_path, cfg, db);
    let full_client = AuthenticatedClient {
        token_name: "tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Default plugin state: builtin:batch-pipeline is OFF by default
    assert!(
        !state
            .plugins
            .is_enabled(crate::plugins::BUILTIN_BATCH_PIPELINE)
            .await
    );

    // 2. End-to-end single-call pipeline: search -> read -> patch -> verify
    let mut args = Map::new();
    args.insert(
        "steps".into(),
        json!([
            {
                "id": "find",
                "tool": "fs_search",
                "args": { "pattern": "hello world" }
            },
            {
                "id": "read",
                "tool": "fs_read",
                "args": { "path": "demo.txt", "start_line": 1, "end_line": 5 }
            },
            {
                "id": "patch",
                "tool": "fs_patch",
                "args": { "path": "demo.txt", "old_str": "hello world", "new_str": "hello pipeline" }
            },
            {
                "id": "verify",
                "tool": "fs_read",
                "args": { "path": "demo.txt", "start_line": 1, "end_line": 5 }
            }
        ]),
    );
    let res = dispatch_tool(&state, &full_client, "batch_pipeline", &args)
        .await
        .unwrap();
    let text = res[0].as_text().unwrap().text.as_str();
    assert!(
        text.contains("Pipeline: 4/4 steps succeeded, 0 failed"),
        "got:\n{}",
        text
    );
    assert!(text.contains("hello pipeline"), "got:\n{}", text);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("demo.txt")).unwrap(),
        "hello pipeline\nsecond line\n"
    );

    // Verify SQLite auto-snapshot was created for the patched file
    let snaps = state.db.list_snapshots(None, None, None, None, 10).unwrap();
    assert!(
        !snaps.is_empty(),
        "pipeline fs_patch must record rollback snapshot"
    );

    // 3. Security guard: readonly (low) policy cannot escalate via batch_pipeline
    let low_client = AuthenticatedClient {
        token_name: "ro_tester".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "low".to_string(),
        allowed_workspaces: vec![],
    };
    let mut escalate_args = Map::new();
    escalate_args.insert(
        "steps".into(),
        json!([
            { "id": "w", "tool": "fs_write", "args": { "path": "pwn.txt", "content": "x" } }
        ]),
    );
    let err = dispatch_tool(&state, &low_client, "batch_pipeline", &escalate_args)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("POLICY_DENIED"));

    // 4. Security guard: recursive batch_pipeline & human-only ops are forbidden
    let mut rec_args = Map::new();
    rec_args.insert(
        "steps".into(),
        json!([{ "id": "loop", "tool": "batch_pipeline", "args": { "steps": [] } }]),
    );
    let rec_err = dispatch_tool(&state, &full_client, "batch_pipeline", &rec_args)
        .await
        .unwrap_err();
    assert!(rec_err.to_string().contains("PIPELINE_FORBIDDEN_TOOL"));
}
