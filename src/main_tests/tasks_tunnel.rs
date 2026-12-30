use super::*;

#[test]
fn test_local_skills_discovery_read_jail_and_disable() {
    let tmp = tempfile::tempdir().unwrap();
    let skills_root = tmp.path().join("skills");
    let ws_root = tmp.path().join("my_project");
    let ws_skill_dir = ws_root.join(".claude").join("skills").join("proj-helper");
    std::fs::create_dir_all(&ws_skill_dir).unwrap();
    std::fs::write(
            ws_skill_dir.join("SKILL.md"),
            "---\nname: proj-helper\ndescription: >-\n  Project-specific multiline\n  helper workflow.\n---\n# Project Skill\n",
        )
        .unwrap();

    let workspaces = vec![crate::config::WorkspaceConfig {
        name: "my_project".to_string(),
        path: ws_root.to_string_lossy().to_string(),
        permission: crate::config::WorkspacePermission::Rw,
        description: String::new(),
        aliases: vec![],
    }];

    let cfg = crate::config::SkillsConfig {
        enabled: true,
        paths: vec![skills_root.to_string_lossy().to_string()],
        disabled_skills: vec![],
        ..Default::default()
    };

    let content = "---\nname: deploy-check\ndescription: Verify release build and version bump.\n---\n# Steps\n1. Run cargo test\n";
    let saved = crate::skills::save_local_skill(&cfg, "deploy-check", content).unwrap();
    assert!(saved.is_file());

    // Add a bundled reference file inside the skill directory
    let ref_dir = skills_root.join("deploy-check").join("references");
    std::fs::create_dir_all(&ref_dir).unwrap();
    std::fs::write(ref_dir.join("checklist.md"), "Check icon and version").unwrap();

    let list = crate::skills::discover_local_skills(&cfg, &workspaces);
    assert_eq!(list.len(), 2);
    // Project skill sorted first with unfolded multiline YAML description
    assert_eq!(list[0].name, "proj-helper");
    assert_eq!(list[0].workspace.as_deref(), Some("my_project"));
    assert_eq!(
        list[0].description,
        "Project-specific multiline helper workflow."
    );
    assert_eq!(list[1].name, "deploy-check");
    assert!(list[1].files.iter().any(|f| f == "SKILL.md"));
    assert!(list[1].files.iter().any(|f| f == "references/checklist.md"));

    let (_sk, file, body) = crate::skills::read_skill_file(
        &cfg,
        &workspaces,
        "deploy-check",
        Some("references/checklist.md"),
        false,
    )
    .unwrap();
    assert_eq!(file, "references/checklist.md");
    assert!(body.contains("Check icon"));

    // Path traversal must be rejected
    assert!(crate::skills::read_skill_file(
        &cfg,
        &workspaces,
        "deploy-check",
        Some("../secret.txt"),
        false
    )
    .is_err());

    // Tool hint includes both project and global skills
    let hint = crate::skills::format_skills_tool_hint(&cfg, &workspaces);
    assert!(hint.contains("proj-helper"));
    assert!(hint.contains("deploy-check"));

    // Disabling hides it from MCP discovery
    let mut cfg_disabled = cfg.clone();
    cfg_disabled
        .disabled_skills
        .push("deploy-check".to_string());
    assert_eq!(
        crate::skills::discover_local_skills(&cfg_disabled, &workspaces).len(),
        1
    );
    assert_eq!(
        crate::skills::discover_local_skills_all(&cfg_disabled, &workspaces).len(),
        2
    );

    // Cleanup via delete_local_skill
    crate::skills::delete_local_skill(&cfg, "deploy-check").unwrap();
    assert_eq!(
        crate::skills::discover_local_skills_all(&cfg, &workspaces).len(),
        1
    );
}

#[test]
fn test_project_markdown_tasks_crud_and_progress_log() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    // Empty workspace returns no tasks
    assert!(crate::tasks::list_workspace_tasks(root, None)
        .unwrap()
        .is_empty());

    // Create two tasks -> auto-increment T-001, T-002
    let t1 = crate::tasks::create_workspace_task(
        root,
        "实现登录限流",
        Some("high"),
        Some("## 需求说明\n\n按 IP 限流"),
        Some("feat/rate-limit"),
    )
    .unwrap();
    assert_eq!(t1.id, "T-001");
    assert_eq!(t1.status, "todo");
    assert_eq!(t1.priority, "high");
    assert!(root.join(".mcp-server-box/tasks/T-001.md").is_file());

    let t2 =
        crate::tasks::create_workspace_task(root, "补充单测", Some("low"), None, None).unwrap();
    assert_eq!(t2.id, "T-002");

    // Update T-001 -> in_progress + progress_note
    let updated = crate::tasks::update_workspace_task(
        root,
        "T-001",
        crate::tasks::TaskUpdatePatch {
            status: Some("in_progress".to_string()),
            progress_note: Some("已开始改造限流中间件".to_string()),
            actor: Some("ai:gemini".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(updated.status, "in_progress");
    assert!(updated.body.contains("## 进展记录"));
    assert!(updated
        .body
        .contains("(ai:gemini) [in_progress]: 已开始改造限流中间件"));

    // Filter by status
    let in_prog = crate::tasks::list_workspace_tasks(root, Some("in_progress")).unwrap();
    assert_eq!(in_prog.len(), 1);
    assert_eq!(in_prog[0].id, "T-001");

    // Invalid task_id path traversal rejected
    assert!(crate::tasks::get_workspace_task(root, "../secret").is_err());

    // Delete T-002
    crate::tasks::delete_workspace_task(root, "T-002").unwrap();
    assert_eq!(
        crate::tasks::list_workspace_tasks(root, None)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn test_git_worktree_create_diff_and_remove_lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("demo_repo");
    std::fs::create_dir_all(&repo).unwrap();

    // Initialize a tiny git repo with one commit
    let run = |args: &[&str]| {
        let st = std::process::Command::new("git")
            .current_dir(&repo)
            .args(args)
            .status()
            .unwrap();
        assert!(st.success(), "git {:?} failed", args);
    };
    run(&["init"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "# demo\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);

    // Create worktree for T-001
    let (wt_path, branch) =
        crate::worktree::create_task_worktree(&repo, "demo", "T-001", None, None).unwrap();
    assert_eq!(branch, "task/T-001");
    assert!(wt_path.join("README.md").is_file());

    // List worktrees finds main + T-001
    let (is_git, list) = crate::worktree::list_worktrees(&repo).unwrap();
    assert!(is_git);
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|w| w.task_id.as_deref() == Some("T-001")));

    // Modify a file inside worktree and verify diff summary
    std::fs::write(wt_path.join("README.md"), "# demo updated\n").unwrap();
    let diff = crate::worktree::get_worktree_diff_summary(&wt_path).unwrap();
    assert_eq!(diff.branch, "task/T-001");
    assert!(diff.status_short.contains("README.md"));

    // Remove worktree with force & delete branch
    crate::worktree::remove_task_worktree(&repo, &wt_path, true, Some(&branch)).unwrap();
    assert!(!wt_path.exists());
    let (_, list_after) = crate::worktree::list_worktrees(&repo).unwrap();
    assert_eq!(list_after.len(), 1);
}

#[test]
fn test_worktree_finish_safe_merge_dirty_guard_and_conflict_abort() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("demo_finish");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |dir: &std::path::Path, args: &[&str]| {
        let st = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .expect("git");
        assert!(st.success(), "git {:?} failed", args);
    };
    git(&repo, &["init"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    git(&repo, &["config", "user.name", "Test"]);
    std::fs::write(repo.join("app.txt"), "line1\n").unwrap();
    std::fs::write(repo.join(".env"), "SECRET=123\n").unwrap();
    git(&repo, &["add", "app.txt"]);
    git(&repo, &["commit", "-m", "init"]);

    // 1. Clean concurrency report -> recommends main_workspace (ignoring untracked .env? wait .env is untracked so main_dirty=true; add .gitignore)
    std::fs::write(repo.join(".gitignore"), ".env\n").unwrap();
    git(&repo, &["add", ".gitignore"]);
    git(&repo, &["commit", "-m", "ignore env"]);
    let r0 = crate::worktree::inspect_workspace_concurrency(&repo).unwrap();
    assert_eq!(r0.recommended_mode, "main_workspace");

    // 2. Create worktree & verify idempotent reuse
    let (wt1, b1) =
        crate::worktree::create_task_worktree(&repo, "demo", "T-010", None, None).unwrap();
    let (wt1_again, b1_again) =
        crate::worktree::create_task_worktree(&repo, "demo", "T-010", None, None).unwrap();
    assert_eq!(wt1, wt1_again);
    assert_eq!(b1, b1_again);

    // 3. Edit inside worktree, dirty main -> finish_task_worktree defers cleanly without touching main
    std::fs::write(wt1.join("feature.txt"), "hello feature\n").unwrap();
    std::fs::write(repo.join("app.txt"), "dirty main\n").unwrap();
    let res_dirty =
        crate::worktree::finish_task_worktree(&repo, "demo", "T-010", Some("feat: T-010"), true)
            .unwrap();
    assert_eq!(res_dirty.status, "deferred_main_dirty");
    assert!(res_dirty.committed_in_worktree);
    assert!(!res_dirty.merged);
    assert!(wt1.exists());

    // 4. Clean main -> retry finish_task_worktree -> merges & removes worktree + branch
    git(&repo, &["checkout", "--", "app.txt"]);
    let res_ok = crate::worktree::finish_task_worktree(&repo, "demo", "T-010", None, true).unwrap();
    assert_eq!(res_ok.status, "merged_and_cleaned");
    assert!(res_ok.merged);
    assert!(res_ok.cleaned);
    assert!(!wt1.exists());
    assert!(repo.join("feature.txt").is_file());
    // .env must NOT have been committed
    let out = std::process::Command::new("git")
        .current_dir(&repo)
        .args(["ls-files", ".env"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).trim().is_empty());

    // 5. Conflict scenario -> auto-aborts merge, keeps main clean and preserves task branch
    let (wt2, _b2) =
        crate::worktree::create_task_worktree(&repo, "demo", "T-011", None, None).unwrap();
    std::fs::write(wt2.join("app.txt"), "from task branch\n").unwrap();
    std::fs::write(repo.join("app.txt"), "from main branch\n").unwrap();
    git(&repo, &["add", "app.txt"]);
    git(&repo, &["commit", "-m", "main edit"]);

    let res_conflict =
        crate::worktree::finish_task_worktree(&repo, "demo", "T-011", Some("task edit"), true)
            .unwrap();
    assert_eq!(res_conflict.status, "conflict_aborted");
    assert!(!res_conflict.merged);
    assert!(wt2.exists());
    // Main must still be clean (merge aborted cleanly)
    let r_after = crate::worktree::inspect_workspace_concurrency(&repo).unwrap();
    assert!(!r_after.main_dirty);
    assert!(!r_after.main_in_merge_or_rebase);
}

#[test]
fn test_tunnel_handshake_parsing_and_node_port_patch() {
    assert!(crate::tunnel::parse_handshake_line("starting server...").is_none());
    let line = r#"{"ready":true,"pid":456,"host":"127.0.0.1","port":54321,"url":"http://127.0.0.1:54321","apiBase":"http://127.0.0.1:54321/api/v1","embedUrl":"http://127.0.0.1:54321/?embed=1&token=abc","token":"abc","dataDir":"./tunnel-data"}"#;
    let hs = crate::tunnel::parse_handshake_line(line).expect("valid handshake");
    assert!(hs.ready);
    assert_eq!(hs.pid, 456);
    assert_eq!(hs.port, 54321);
    assert_eq!(hs.token, "abc");
    assert!(hs.embed_url.contains("embed=1"));

    let mut cfg = serde_json::json!({ "nodes": [{ "name": "default", "port": 3000 }] });
    assert!(crate::tunnel::patch_default_node_port(&mut cfg, 8787));
    assert_eq!(cfg["nodes"][0]["port"], 8787);
    assert_eq!(cfg["nodes"][0]["host"], "127.0.0.1");
    // Idempotent when already matching
    assert!(!crate::tunnel::patch_default_node_port(&mut cfg, 8787));
}

#[tokio::test]
async fn test_tunnel_sync_default_local_port_over_http() {
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::{Json, Router};
    use std::sync::Arc;
    use tokio::sync::Mutex;

    let store = Arc::new(Mutex::new(serde_json::json!({
        "nodes": [{ "name": "app", "host": "127.0.0.1", "port": 3000 }]
    })));
    let store_get = Arc::clone(&store);
    let store_put = Arc::clone(&store);

    let app = Router::new().route(
        "/api/v1/config",
        get(move |headers: HeaderMap| {
            let s = Arc::clone(&store_get);
            async move {
                if headers.get("authorization").and_then(|v| v.to_str().ok())
                    != Some("Bearer secret-tok")
                {
                    return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({}))).into_response();
                }
                Json(s.lock().await.clone()).into_response()
            }
        })
        .put(
            move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let s = Arc::clone(&store_put);
                async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer secret-tok")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({})))
                            .into_response();
                    }
                    *s.lock().await = body;
                    Json(serde_json::json!({ "ok": true })).into_response()
                }
            },
        ),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let api_base = format!("http://{}/api/v1", addr);
    let changed = crate::tunnel::sync_default_local_port(&client, &api_base, "secret-tok", 8787)
        .await
        .unwrap();
    assert!(changed);
    assert_eq!(store.lock().await["nodes"][0]["port"], 8787);

    let changed_again =
        crate::tunnel::sync_default_local_port(&client, &api_base, "secret-tok", 8787)
            .await
            .unwrap();
    assert!(!changed_again);
}

#[test]
fn test_agent_conversation_logs_crud_and_filter() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::Database::open(&dir.path().join("test.db")).unwrap();

    let u = db
        .insert_agent_conversation(
            "mcp_server_box",
            "Gemini 网页版",
            "oauth:Gemini",
            "turn-001",
            "user_input",
            "增加 mcp 对话日志",
            "请帮我增加 mcp 对话日志，支持时间线展示",
        )
        .unwrap();
    let a = db
        .insert_agent_conversation(
            "mcp_server_box",
            "Gemini 网页版",
            "oauth:Gemini",
            "turn-001",
            "agent_output",
            "已完成对话日志功能",
            "已新增 agent_log 工具与时间线视图",
        )
        .unwrap();
    let _other = db
        .insert_agent_conversation(
            "ssafe",
            "Claude Code",
            "tok:claude",
            "turn-002",
            "user_input",
            "检查规则",
            "检查全部 22 条安全规则",
        )
        .unwrap();

    let box_logs = db
        .list_agent_conversations(Some("mcp_server_box"), None, 50)
        .unwrap();
    assert_eq!(box_logs.len(), 2);
    assert_eq!(box_logs[0].id, a.id);
    assert_eq!(box_logs[1].id, u.id);

    let kw_logs = db
        .list_agent_conversations(None, Some("安全规则"), 50)
        .unwrap();
    assert_eq!(kw_logs.len(), 1);
    assert_eq!(kw_logs[0].workspace, "ssafe");

    assert!(db.delete_agent_conversation(u.id).unwrap());
    let after = db
        .list_agent_conversations(Some("mcp_server_box"), None, 50)
        .unwrap();
    assert_eq!(after.len(), 1);
}

#[test]
fn test_tunnel_version_detection_and_checklist_count() {
    assert!(crate::tunnel::is_tunnel_gui_filename(
        "Tunnel-GUI-v1.2.0-Windows-amd64.exe"
    ));
    assert!(crate::tunnel::is_tunnel_gui_filename("tunnel-gui.exe"));
    assert!(!crate::tunnel::is_tunnel_gui_filename(
        "Tunnel-GUI-v1.2.0-Windows-amd64.zip"
    ));

    assert_eq!(
        crate::tunnel::extract_semver_from_filename("Tunnel-GUI-v1.2.0-Windows-amd64.exe"),
        Some((1, 2, 0))
    );
    assert_eq!(
        crate::tunnel::extract_semver_from_filename("Tunnel-GUI-v1.1.9-Windows-amd64.exe"),
        Some((1, 1, 9))
    );

    let dir = tempfile::tempdir().unwrap();
    let old_bin = dir.path().join("Tunnel-GUI-v1.1.0-Windows-amd64.exe");
    let new_bin = dir.path().join("Tunnel-GUI-v1.2.0-Windows-amd64.exe");
    let newer_bin = dir.path().join("Tunnel-GUI-v1.3.1-Windows-amd64.exe");
    std::fs::write(&old_bin, b"old").unwrap();
    std::fs::write(&new_bin, b"v12").unwrap();
    std::fs::write(&newer_bin, b"v13").unwrap();

    let candidates = crate::tunnel::TunnelSidecarManager::discover_binaries("", dir.path());
    let c_old = candidates
        .iter()
        .find(|c| c.file_name == "Tunnel-GUI-v1.1.0-Windows-amd64.exe")
        .unwrap();
    assert!(!c_old.compatible);
    let c_new = candidates
        .iter()
        .find(|c| c.file_name == "Tunnel-GUI-v1.2.0-Windows-amd64.exe")
        .unwrap();
    assert!(c_new.compatible);
    let c_newer = candidates
        .iter()
        .find(|c| c.file_name == "Tunnel-GUI-v1.3.1-Windows-amd64.exe")
        .unwrap();
    assert!(c_newer.compatible);

    // Auto-resolve picks newest compatible (v1.3.1)
    let resolved = crate::tunnel::TunnelSidecarManager::resolve_bin_path("", dir.path()).unwrap();
    assert!(resolved
        .file_name()
        .unwrap()
        .to_string_lossy()
        .contains("1.3.1"));

    // Explicit old version (< 1.2.0) is rejected
    assert!(crate::tunnel::TunnelSidecarManager::resolve_bin_path(
        &old_bin.to_string_lossy(),
        dir.path()
    )
    .is_none());

    // Checklist counter
    let body = "## 拆解子任务\n- [x] 子任务1\n- [ ] 子任务2\n- [X] 子任务3\n";
    assert_eq!(crate::tasks::count_markdown_checklist(body), (3, 2));
}

#[test]
fn test_remote_agent_task_and_snapshot_attribution() {
    let dir = tempfile::tempdir().unwrap();
    let ws_root = dir.path();

    // 1. user_input creates an in_progress remote task with source + session_key
    let t1 = crate::tasks::upsert_remote_agent_task(
        ws_root,
        "Gemini 网页版",
        "sess-001",
        "user_input",
        "优化移动端设置页",
        "请隐藏移动端内网穿透并优化布局",
    )
    .unwrap()
    .expect("task created");
    assert_eq!(t1.status, "in_progress");
    assert_eq!(t1.source, "Gemini 网页版");
    assert_eq!(t1.session_key, "sess-001");

    // 2. Active in_progress task lookup finds t1
    assert_eq!(
        crate::tasks::find_active_in_progress_task_id(ws_root),
        Some(t1.id.clone())
    );

    // 3. Snapshot attribution binds file changes to t1.id
    let db_path = dir.path().join("test_attr.db");
    let db = crate::db::Database::open(&db_path).unwrap();
    let snap_id = db
        .insert_snapshot_with_task(
            "batch-1",
            "tok:gemini",
            "mcp_server_box",
            "web/src/pages/SettingsPage.tsx",
            "G:\\repo\\web\\src\\pages\\SettingsPage.tsx",
            "patch",
            true,
            Some(b"old"),
            &t1.id,
        )
        .unwrap();
    assert!(snap_id > 0);
    let task_snaps = db
        .list_snapshots_for_task("mcp_server_box", &t1.id, 50)
        .unwrap();
    assert_eq!(task_snaps.len(), 1);
    assert_eq!(task_snaps[0].task_id, t1.id);
    assert_eq!(task_snaps[0].rel_path, "web/src/pages/SettingsPage.tsx");

    // 4. agent_output advances the task to in_review and appends reply
    let t2 = crate::tasks::upsert_remote_agent_task(
        ws_root,
        "Gemini 网页版",
        "sess-001",
        "agent_output",
        "已完成",
        "已隐藏移动端内网穿透并完成布局适配。",
    )
    .unwrap()
    .expect("task updated");
    assert_eq!(t2.id, t1.id);
    assert_eq!(t2.status, "in_review");
    assert!(t2.body.contains("## AI 交付回复"));
    assert!(t2.body.contains("已隐藏移动端内网穿透"));

    // 5. Idempotency: replaying the same agent_output must NOT duplicate body,
    //    and a human-accepted `done` task must NEVER be reverted to `in_review`.
    let t2_dup = crate::tasks::upsert_remote_agent_task(
        ws_root,
        "Gemini 网页版",
        "sess-001",
        "agent_output",
        "已完成",
        "已隐藏移动端内网穿透并完成布局适配。",
    )
    .unwrap()
    .expect("idempotent replay");
    assert_eq!(t2_dup.body, t2.body);

    let _done = crate::tasks::update_workspace_task(
        ws_root,
        &t1.id,
        crate::tasks::TaskUpdatePatch {
            status: Some("done".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let after_replay = crate::tasks::upsert_remote_agent_task(
        ws_root,
        "Gemini 网页版",
        "sess-001",
        "agent_output",
        "已完成",
        "另一段回复内容",
    )
    .unwrap()
    .expect("done task preserved");
    assert_eq!(after_replay.status, "done");
}

#[test]
fn test_remote_agent_task_three_tier_routing() {
    let dir = tempfile::tempdir().unwrap();
    let ws_root = dir.path();

    // 1. Explicit log_only must NEVER create a task
    let out_log = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-log-1",
        "user_input",
        "查一下日志",
        "帮我看下最新日志",
        "帮我看下最新日志",
        crate::tasks::AgentTaskMode::LogOnly,
        None,
    )
    .unwrap();
    assert_eq!(out_log.applied_mode, "log_only");
    assert!(out_log.task.is_none());
    assert!(crate::tasks::list_workspace_tasks(ws_root, None)
        .unwrap()
        .is_empty());

    // 2. Auto fallback skips pure packaging one-liners ("@McpHome 可以，发布包")
    let out_pkg = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-pkg-1",
        "user_input",
        "发布包",
        "### 原用户的话\n\n@McpHome 可以，发布包\n\n### AI 复述理解\n\n构建 release 包",
        "@McpHome 可以，发布包",
        crate::tasks::AgentTaskMode::Auto,
        None,
    )
    .unwrap();
    assert_eq!(out_pkg.applied_mode, "log_only");
    assert!(out_pkg.task.is_none());

    // 3. Auto fallback skips orphan short continuation ("继续") when no active task exists
    let out_orphan = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-cont-0",
        "user_input",
        "继续",
        "继续",
        "继续",
        crate::tasks::AgentTaskMode::Auto,
        None,
    )
    .unwrap();
    assert_eq!(out_orphan.applied_mode, "log_only");
    assert!(out_orphan.task.is_none());

    // 4. Substantive request creates a new task (T-001) and agent_output moves it to in_review
    let out_new = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-feat-1",
        "user_input",
        "移除待办任务分支按钮",
        "1. 移除待办任务里的分支按钮 2. 优化任务同步逻辑",
        "1. 移除待办任务里的分支按钮 2. 优化任务同步逻辑",
        crate::tasks::AgentTaskMode::NewTask,
        None,
    )
    .unwrap();
    assert_eq!(out_new.applied_mode, "new_task");
    let t1 = out_new.task.expect("T-001 created");
    assert_eq!(t1.status, "in_progress");

    let out_rev = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-feat-1",
        "agent_output",
        "给出方案",
        "已移除按钮并提出三档分流方案，请确认。",
        "已移除按钮并提出三档分流方案，请确认。",
        crate::tasks::AgentTaskMode::NewTask,
        Some(&t1.id),
    )
    .unwrap();
    assert_eq!(out_rev.task.as_ref().unwrap().status, "in_review");

    // 5. Short continuation ("继续") with a DIFFERENT session_key auto-merges into active T-001
    //    and moves it back from in_review -> in_progress without creating T-002!
    let out_cont = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-cont-2",
        "user_input",
        "继续",
        "继续",
        "继续",
        crate::tasks::AgentTaskMode::Auto,
        None,
    )
    .unwrap();
    assert_eq!(out_cont.applied_mode, "continue_task");
    let merged = out_cont.task.expect("merged into T-001");
    assert_eq!(merged.id, t1.id);
    assert_eq!(merged.status, "in_progress");
    assert!(merged.body.contains("### 续聊补充"));
    assert_eq!(
        crate::tasks::list_workspace_tasks(ws_root, None)
            .unwrap()
            .len(),
        1
    );

    // 6. agent_output with explicit_task_id advances T-001 back to in_review
    let out_done = crate::tasks::upsert_remote_agent_task_with_mode(
        ws_root,
        "Gemini",
        "sess-cont-2",
        "agent_output",
        "升级完成",
        "已完成三档分流升级。",
        "已完成三档分流升级。",
        crate::tasks::AgentTaskMode::ContinueTask,
        Some(&t1.id),
    )
    .unwrap();
    let final_t = out_done.task.expect("T-001 updated");
    assert_eq!(final_t.id, t1.id);
    assert_eq!(final_t.status, "in_review");
    assert!(final_t.body.contains("已完成三档分流升级"));
}

#[test]
fn test_quick_phrases_hotkey_and_expansion() {
    assert_eq!(
        crate::tray::parse_phrase_hotkey("Alt+Q"),
        Some((0x0001 | 0x4000, b'Q' as u32))
    );
    assert_eq!(
        crate::tray::parse_phrase_hotkey("Ctrl+Shift+P"),
        Some((0x0002 | 0x0004 | 0x4000, b'P' as u32))
    );
    assert_eq!(
        crate::tray::parse_phrase_hotkey("Alt+Space"),
        Some((0x0001 | 0x4000, 0x20))
    );
    assert_eq!(crate::tray::parse_phrase_hotkey(""), None);
    assert_eq!(crate::tray::parse_phrase_hotkey("disabled"), None);

    assert_eq!(
        crate::tray::expand_phrase_text("@McpHome", true),
        "@McpHome "
    );
    assert_eq!(
        crate::tray::expand_phrase_text("@McpHome ", true),
        "@McpHome "
    );
    assert_eq!(
        crate::tray::expand_phrase_text("@McpHome", false),
        "@McpHome"
    );
    let expanded = crate::tray::expand_phrase_text("日期 {{date}} {{time}}", true);
    assert!(!expanded.contains("{{date}}"));
    assert!(!expanded.contains("{{time}}"));

    // Auto-split multi-requirement task body into checklist subtasks
    let multi = "1、支持默认 @MCP 前缀\n2、自动拆分多需求为子任务\n3、内置复述与拷问规则\n";
    let split = crate::tasks::auto_split_subtasks_in_body(multi);
    assert!(split.contains("## 拆解子任务"));
    assert_eq!(crate::tasks::count_markdown_checklist(&split), (3, 0));
    // Idempotent when already split
    assert_eq!(crate::tasks::auto_split_subtasks_in_body(&split), split);
    // Single requirement is not split
    let single = "1、只做一件事\n";
    assert!(!crate::tasks::auto_split_subtasks_in_body(single).contains("## 拆解子任务"));
}

#[test]
fn test_script_file_static_precheck() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path();

    // 1. Block Python script containing shutil.rmtree / os.remove
    let bad_py = ws.join("clean.py");
    std::fs::write(&bad_py, "import shutil\nshutil.rmtree('data')\n").unwrap();
    let err = crate::security::check_script_file_safety(ws, "python clean.py", None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("SCRIPT_STATIC_PRECHECK_BLOCKED"), "got: {err}");

    let bad_py2 = ws.join("del_one.py");
    std::fs::write(&bad_py2, "import os\nos.remove('a.txt')\n").unwrap();
    assert!(crate::security::check_script_file_safety(
        ws,
        "python3",
        Some(&["del_one.py".to_string()])
    )
    .is_err());

    // 2. Block JS script containing fs.rmSync
    let bad_js = ws.join("wipe.js");
    std::fs::write(
        &bad_js,
        "const fs = require('fs');\nfs.rmSync('./dist', { recursive: true });\n",
    )
    .unwrap();
    assert!(crate::security::check_script_file_safety(ws, "node wipe.js", None).is_err());

    // 3. Block subprocess + destructive keyword
    let bad_sub = ws.join("run_rm.py");
    std::fs::write(
        &bad_sub,
        "import subprocess\nsubprocess.run('rm -rf /tmp/x', shell=True)\n",
    )
    .unwrap();
    assert!(crate::security::check_script_file_safety(ws, "python run_rm.py", None).is_err());

    // 4. Allow benign Python & JS scripts
    let ok_py = ws.join("hello.py");
    std::fs::write(&ok_py, "# format the greeting\nprint('hello world')\n").unwrap();
    assert!(crate::security::check_script_file_safety(ws, "python hello.py", None).is_ok());

    let ok_js = ws.join("build.js");
    std::fs::write(&ok_js, "console.log('build ok');\n").unwrap();
    assert!(
        crate::security::check_script_file_safety(ws, "node", Some(&["build.js".to_string()]))
            .is_ok()
    );

    // 5. HARD_DENY_PATTERNS blocks rd /s and del /q
    assert!(crate::security::check_dangerous_command("cmd /c rd /s /q build", &[]).is_err());
    assert!(crate::security::check_dangerous_command("cmd /c del /q *.log", &[]).is_err());
}

#[test]
fn test_format_browser_ui_url_never_uses_unspecified() {
    assert_eq!(
        format_browser_ui_url("0.0.0.0:8787"),
        "http://127.0.0.1:8787/"
    );
    assert_eq!(format_browser_ui_url("[::]:8787"), "http://[::1]:8787/");
    assert_eq!(
        format_browser_ui_url("127.0.0.1:8787"),
        "http://127.0.0.1:8787/"
    );
    assert_eq!(
        format_browser_ui_url("192.168.1.50:9090"),
        "http://192.168.1.50:9090/"
    );
    assert_eq!(
        crate::tray::sanitize_browser_url("http://0.0.0.0:8787/#/activity"),
        "http://127.0.0.1:8787/#/activity"
    );
    assert_eq!(
        crate::tray::sanitize_browser_url("http://[::]:8787/"),
        "http://[::1]:8787/"
    );
}
