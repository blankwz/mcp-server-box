mod admin;
mod config;
mod db;
mod mcp;
mod oauth;
mod proc_pool;
mod security;
mod service;
mod state;
mod web;

use anyhow::{Context, Result};
use axum::middleware;
use axum::Router;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "mcp-server-box",
    version,
    about = "Cross-platform single-file HTTP MCP server with embedded Web UI"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate default config.toml with initial admin password & MCP Bearer Token
    Init {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(short, long)]
        workspace: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Run the HTTP MCP server and embedded Admin Web UI
    Run {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Install or uninstall as a native OS service (systemd / Windows Service)
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Subcommand)]
enum ServiceAction {
    Install {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    Uninstall,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Init {
            config,
            workspace,
            force,
        } => cmd_init(config, workspace, force),
        Commands::Run { config } => cmd_run(config).await,
        Commands::Service { action } => match action {
            ServiceAction::Install { config } => service::install_service(&config),
            ServiceAction::Uninstall => service::uninstall_service(),
        },
    }
}

fn cmd_init(config_path: PathBuf, workspace: Option<PathBuf>, force: bool) -> Result<()> {
    if config_path.exists() && !force {
        anyhow::bail!(
            "config file '{}' already exists (pass --force to overwrite)",
            config_path.display()
        );
    }
    let ws_dir = match workspace {
        Some(p) => p,
        None => std::env::current_dir().context("failed to get current directory")?,
    };
    let ws_abs = dunce::canonicalize(&ws_dir).unwrap_or(ws_dir);
    let admin_password = config::generate_secret("adm_", 10);
    let mcp_token = config::generate_secret("mcp_live_", 20);

    let cfg = config::AppConfig::new_default(&admin_password, &mcp_token, &ws_abs);
    cfg.save(&config_path)?;

    println!("============================================================");
    println!(" mcp-server-box initialized successfully!");
    println!("============================================================");
    println!(" Config file   : {}", config_path.display());
    println!(" Default WS    : {} (RO)", ws_abs.display());
    println!(" Bind address  : {}", cfg.server.bind);
    println!(" Admin Web UI  : http://{}/", cfg.server.bind);
    println!(" Admin Password: {}  (save this now!)", admin_password);
    println!(" MCP Endpoint  : http://{}/mcp", cfg.server.bind);
    println!(" MCP Token     : {}  (save this now!)", mcp_token);
    println!("============================================================");
    println!("Next step: run `mcp-server-box run --config {}`", config_path.display());
    Ok(())
}

async fn cmd_run(config_path: PathBuf) -> Result<()> {
    let cfg = config::AppConfig::load(&config_path)?;
    let bind_addr = cfg.server.bind.clone();
    let db_path = cfg.resolve_db_path(&config_path);
    let database = Arc::new(db::Database::open(&db_path)?);
    let state = state::AppState::new(config_path, cfg, database);

    let mcp_service = mcp::build_mcp_service(Arc::clone(&state));
    let mcp_router = Router::new()
        .nest_service("/mcp", mcp_service)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            mcp::mcp_auth_middleware,
        ));

    let app = Router::new()
        .merge(mcp_router)
        .merge(oauth::oauth_router(Arc::clone(&state)))
        .merge(admin::admin_router(Arc::clone(&state)))
        .fallback(web::static_handler)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("failed to bind to {}", bind_addr))?;

    tracing::info!("mcp-server-box listening on http://{}", bind_addr);
    tracing::info!("MCP Streamable HTTP endpoint: http://{}/mcp", bind_addr);
    tracing::info!("Embedded Admin Web UI       : http://{}/", bind_addr);

    let state_shutdown = Arc::clone(&state);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("Shutting down mcp-server-box, terminating managed processes...");
        let _ = state_shutdown.proc_pool.kill_all().await;
    })
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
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
        assert_eq!(mask_env_value("OPENAI_API_KEY", "sk-12345"), "***REDACTED***");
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
        h.insert("cf-connecting-ip", HeaderValue::from_static("198.51.100.42"));
        h.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9, 10.0.0.1"));
        assert_eq!(extract_client_ip(&h, "127.0.0.1"), "198.51.100.42");

        let mut xff = HeaderMap::new();
        xff.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9, 10.0.0.1"));
        assert_eq!(extract_client_ip(&xff, "127.0.0.1"), "203.0.113.9");

        let mut xri = HeaderMap::new();
        xri.insert("x-real-ip", HeaderValue::from_static("::ffff:192.0.2.55"));
        assert_eq!(extract_client_ip(&xri, "127.0.0.1"), "192.0.2.55");

        assert_eq!(extract_client_ip(&HeaderMap::new(), "127.0.0.1"), "127.0.0.1");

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
        assert_eq!(cfg.find_workspace("工具箱项目").unwrap().name, "202603_gTool");
    }
}
