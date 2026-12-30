use super::*;
use crate::config::{AppConfig, SecurityMode, WorkspacePermission};


#[tokio::test]
async fn test_binary_transfer_chunked_write_ro_guard_and_image_metadata() {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir().unwrap();
    let rw_dir = dir.path().join("rw_ws");
    let ro_dir = dir.path().join("ro_ws");
    std::fs::create_dir_all(&rw_dir).unwrap();
    std::fs::create_dir_all(&ro_dir).unwrap();

    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("Admin123!", "tok-secret-1", &rw_dir);
    cfg.security.mode = SecurityMode::Readwrite;
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.workspaces.push(crate::config::WorkspaceConfig {
        name: "readonly_ws".to_string(),
        path: ro_dir.to_string_lossy().to_string(),
        permission: WorkspacePermission::Ro,
        description: String::new(),
        aliases: vec![],
    });
    let db = Arc::new(crate::db::Database::open(&dir.path().join("test.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, cfg, db);

    let full_client = crate::security::AuthenticatedClient {
        token_name: "full-tok".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "full".to_string(),
        allowed_workspaces: vec![],
    };
    let low_client = crate::security::AuthenticatedClient {
        token_name: "low-tok".to_string(),
        client_ip: "127.0.0.1".to_string(),
        policy_id: "low".to_string(),
        allowed_workspaces: vec![],
    };

    // 1. Chunked fs_write_binary with valid SHA-256 -> writes minimal PNG
    let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&16u32.to_be_bytes());
    png.extend_from_slice(&24u32.to_be_bytes());
    png.push(8);
    png.push(2); // RGB
    png.extend_from_slice(&[0, 0, 0]);
    let full_sha = hex::encode(Sha256::digest(&png));

    let part1 = STANDARD.encode(&png[..12]);
    let part2 = STANDARD.encode(&png[12..]);

    let mut args1 = rmcp::model::JsonObject::new();
    args1.insert("workspace".into(), serde_json::json!("default"));
    args1.insert("path".into(), serde_json::json!("imgs/test.png"));
    args1.insert("data_base64".into(), serde_json::json!(part1));
    args1.insert("mode".into(), serde_json::json!("overwrite"));
    args1.insert("finalize".into(), serde_json::json!(false));
    let r1 = crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args1)
        .await
        .unwrap();
    assert!(r1[0]
        .as_text()
        .unwrap()
        .text
        .contains("\"finalized\": false"));
    assert!(!rw_dir.join("imgs/test.png").exists());

    // Mismatched SHA-256 fails and cleans up staging file
    let mut args_bad = rmcp::model::JsonObject::new();
    args_bad.insert("workspace".into(), serde_json::json!("default"));
    args_bad.insert("path".into(), serde_json::json!("imgs/test.png"));
    args_bad.insert("data_base64".into(), serde_json::json!(part2.clone()));
    args_bad.insert("mode".into(), serde_json::json!("append"));
    args_bad.insert("finalize".into(), serde_json::json!(true));
    args_bad.insert("expected_sha256".into(), serde_json::json!("0".repeat(64)));
    let bad_res =
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args_bad).await;
    assert!(bad_res.unwrap_err().to_string().contains("SHA256_MISMATCH"));

    // Re-upload part1 + part2 with exact SHA-256
    crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args1)
        .await
        .unwrap();
    args_bad.insert(
        "expected_sha256".into(),
        serde_json::json!(full_sha.clone()),
    );
    let ok_res =
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args_bad)
            .await
            .unwrap();
    assert!(ok_res[0]
        .as_text()
        .unwrap()
        .text
        .contains("\"finalized\": true"));
    assert_eq!(std::fs::read(rw_dir.join("imgs/test.png")).unwrap(), png);

    // 2. RO workspace & path traversal rejected on fs_write_binary
    let mut ro_args = rmcp::model::JsonObject::new();
    ro_args.insert("workspace".into(), serde_json::json!("readonly_ws"));
    ro_args.insert("path".into(), serde_json::json!("a.bin"));
    ro_args.insert(
        "data_base64".into(),
        serde_json::json!(STANDARD.encode(b"hi")),
    );
    assert!(
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &ro_args)
            .await
            .is_err()
    );

    let mut trav_args = rmcp::model::JsonObject::new();
    trav_args.insert("workspace".into(), serde_json::json!("default"));
    trav_args.insert("path".into(), serde_json::json!("../outside.bin"));
    trav_args.insert(
        "data_base64".into(),
        serde_json::json!(STANDARD.encode(b"hi")),
    );
    assert!(
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &trav_args)
            .await
            .is_err()
    );

    // 3. Enhanced fs_read_image returns image + metadata JSON (width/height/format/color_mode/sha256)
    let mut img_args = rmcp::model::JsonObject::new();
    img_args.insert("workspace".into(), serde_json::json!("default"));
    img_args.insert("path".into(), serde_json::json!("imgs/test.png"));
    let img_res = crate::mcp::tools::dispatch_tool(&state, &low_client, "fs_read_image", &img_args)
        .await
        .unwrap();
    assert_eq!(img_res.len(), 2);
    let meta_txt = img_res[1].as_text().unwrap().text.as_str();
    assert!(meta_txt.contains("\"width\": 16"));
    assert!(meta_txt.contains("\"height\": 24"));
    assert!(meta_txt.contains("\"color_mode\": \"RGB\""));
    assert!(meta_txt.contains(&full_sha));

    // 4. fs_create_transfer_url: low policy allows download, denies upload
    let mut dl_args = rmcp::model::JsonObject::new();
    dl_args.insert("workspace".into(), serde_json::json!("default"));
    dl_args.insert("path".into(), serde_json::json!("imgs/test.png"));
    dl_args.insert("mode".into(), serde_json::json!("download"));
    let dl_res =
        crate::mcp::tools::dispatch_tool(&state, &low_client, "fs_create_transfer_url", &dl_args)
            .await
            .unwrap();
    assert!(dl_res[0]
        .as_text()
        .unwrap()
        .text
        .contains("/api/transfer/download?nonce="));

    let mut ul_args = rmcp::model::JsonObject::new();
    ul_args.insert("workspace".into(), serde_json::json!("default"));
    ul_args.insert("path".into(), serde_json::json!("imgs/new.png"));
    ul_args.insert("mode".into(), serde_json::json!("upload"));
    assert!(crate::mcp::tools::dispatch_tool(
        &state,
        &low_client,
        "fs_create_transfer_url",
        &ul_args
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("POLICY_DENIED"));

    let ul_ok =
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_create_transfer_url", &ul_args)
            .await
            .unwrap();
    assert!(ul_ok[0]
        .as_text()
        .unwrap()
        .text
        .contains("/api/transfer/upload?nonce="));
}

#[tokio::test]
async fn test_real_backend_http_e2e_auth_oauth_cors_dns_rebinding_and_ssrf_redirects() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let mut cfg = AppConfig::new_default("AdminPass#E2E!", "mcp_live_e2e_tok_001", dir.path());
    cfg.workspaces[0].permission = WorkspacePermission::Rw;
    cfg.save(&cfg_path).unwrap();
    let loaded = AppConfig::load(&cfg_path).unwrap();
    let db = Arc::new(crate::db::Database::open(&dir.path().join("e2e.db")).unwrap());
    let state = crate::state::AppState::new(cfg_path, loaded, db);

    let app = crate::build_http_app(Arc::clone(&state));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());

    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await;
    });

    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    // 1. Live /healthz and /readyz
    let hz = client
        .get(format!("{}/healthz", base))
        .send()
        .await
        .unwrap();
    assert_eq!(hz.status(), 200);
    let rz = client.get(format!("{}/readyz", base)).send().await.unwrap();
    assert_eq!(rz.status(), 200);
    let rz_json: serde_json::Value = rz.json().await.unwrap();
    assert_eq!(rz_json["ready"], true);
    assert_eq!(rz_json["db_ok"], true);

    // 2. OAuth 2.1 metadata discovery
    let prm = client
        .get(format!("{}/.well-known/oauth-protected-resource", base))
        .send()
        .await
        .unwrap();
    assert_eq!(prm.status(), 200);
    let prm_json: serde_json::Value = prm.json().await.unwrap();
    assert!(prm_json["resource"].as_str().unwrap().contains("/mcp"));

    let asm = client
        .get(format!("{}/.well-known/oauth-authorization-server", base))
        .send()
        .await
        .unwrap();
    assert_eq!(asm.status(), 200);
    let asm_json: serde_json::Value = asm.json().await.unwrap();
    assert!(asm_json["token_endpoint"]
        .as_str()
        .unwrap()
        .contains("/oauth/token"));

    // 3. Admin login -> session token -> authenticated /api/admin/status
    let login_resp = client
        .post(format!("{}/api/admin/login", base))
        .json(&serde_json::json!({
            "username": "admin",
            "password": "AdminPass#E2E!"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(login_resp.status(), 200);
    let login_json: serde_json::Value = login_resp.json().await.unwrap();
    let admin_tok = login_json["token"].as_str().unwrap().to_string();
    assert!(!admin_tok.is_empty());

    let unauth_status = client
        .get(format!("{}/api/admin/status", base))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth_status.status(), 401);

    // MCP Bearer header must NOT authenticate admin endpoints; X-Admin-Token must succeed
    let bearer_rejected = client
        .get(format!("{}/api/admin/status", base))
        .header("Authorization", format!("Bearer {}", admin_tok))
        .send()
        .await
        .unwrap();
    assert_eq!(bearer_rejected.status(), 401);

    let auth_status = client
        .get(format!("{}/api/admin/status", base))
        .header("X-Admin-Token", &admin_tok)
        .send()
        .await
        .unwrap();
    assert_eq!(auth_status.status(), 200);

    // 4. DNS Rebinding defense on /mcp: evil Host header must return 403
    let rebind_resp = client
        .post(format!("{}/mcp", base))
        .header("Host", "evil.attacker.example")
        .header("Authorization", "Bearer mcp_live_e2e_tok_001")
        .send()
        .await
        .unwrap();
    assert_eq!(rebind_resp.status(), 403);

    // 5. CORS defense on /mcp: untrusted Origin gets no ACAO header, loopback Origin does
    let evil_cors = client
        .request(reqwest::Method::OPTIONS, format!("{}/mcp", base))
        .header("Origin", "https://evil.attacker.example")
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .unwrap();
    assert!(evil_cors
        .headers()
        .get("access-control-allow-origin")
        .is_none());

    let local_cors = client
        .request(reqwest::Method::OPTIONS, format!("{}/mcp", base))
        .header("Origin", "http://localhost:5173")
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .unwrap();
    assert_eq!(
        local_cors
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );

    // 6. Unauthenticated /mcp returns 401 with WWW-Authenticate OAuth challenge
    let mcp_unauth = client.post(format!("{}/mcp", base)).send().await.unwrap();
    assert_eq!(mcp_unauth.status(), 401);
    assert!(mcp_unauth.headers().contains_key("www-authenticate"));

    // 7. SSRF DNS-resolution check & redirect-hop guard
    assert!(
        crate::security::validate_outbound_url_resolved("http://localhost:8787/admin", false)
            .await
            .is_err()
    );
    assert!(
        crate::security::validate_outbound_url_resolved("http://127.0.0.1:8787/admin", false)
            .await
            .is_err()
    );
    // Live redirect server that attempts to pivot into 127.0.0.1 must be blocked by shared_http_client()
    let redir_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redir_addr = redir_listener.local_addr().unwrap();
    let redir_target = format!("{}/healthz", base);
    let redir_app = axum::Router::new().route(
        "/bounce",
        axum::routing::get(move || {
            let loc = redir_target.clone();
            async move { axum::response::Redirect::temporary(&loc) }
        }),
    );
    let redir_handle = tokio::spawn(async move {
        let _ = axum::serve(redir_listener, redir_app).await;
    });
    let ssrf_redir_res = crate::state::shared_http_client()
        .get(format!("http://127.0.0.1:{}/bounce", redir_addr.port()))
        .send()
        .await;
    assert!(
        ssrf_redir_res.is_err(),
        "shared_http_client must block 302 redirect targeting loopback/private IP"
    );

    redir_handle.abort();
    server_handle.abort();
}
