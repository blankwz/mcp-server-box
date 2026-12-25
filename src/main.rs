mod admin;
mod approval;
mod ask_user;
mod bot_factory;
mod cli_remote;
mod cli_worker;
mod client_export;
mod client_sync;
mod config;
mod cooldown;
mod crypto;
mod db;
mod desktop;
mod desktop_uia;
mod doctor;
mod expose;
mod fast_find;
mod fs_budget;
mod fs_undo;
mod gemini_api;
mod gemini_web;
mod hot_reload;
mod inflight;
mod install_skill;
mod instance_lock;
mod magpie;
mod mcp;
mod node_agent;
mod node_hub;
mod oauth;
mod ops_toolbox;
mod patrol;
mod plugins;
mod port_preview;
mod proc_pool;
mod protocol_bridge;
mod rate_limit;
mod redaction;
mod rustxng;
mod sandbox;
mod sandbox_proxy;
mod search_pool;
mod channels;
mod security;
mod service;
mod skills;
mod state;
mod tasks;
mod term_pool;
mod tool_pinning;
mod transfer;
mod tray;
mod tunnel;
mod upstream_mcp;
mod web;
mod wire_diag;
mod worktree;

use anyhow::{Context, Result};
use axum::middleware;
use axum::Router;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

pub static DEV_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_dev_mode() -> bool {
    DEV_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Parser)]
#[command(
    name = "mcp-server-box",
    version,
    about = "Cross-platform single-file HTTP MCP server with embedded Web UI"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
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
        /// Show native system tray icon (Windows)
        #[arg(long, default_value_t = false)]
        tray: bool,
        /// Automatically open the Admin Web UI in default browser
        #[arg(long, default_value_t = false)]
        open: bool,
        /// Keep the Windows console window visible when running with --tray
        #[arg(long, default_value_t = false)]
        show_console: bool,
    },
    /// Install or uninstall as a native OS service (systemd / Windows Service)
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
    /// Run health & connectivity diagnostics for config, SQLite, workspaces, schemas, and OAuth 2.1
    Doctor {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(long)]
        public_url: Option<String>,
    },
    /// Offline pre-flight validation of config.toml (syntax, bind exposure, policies, workspaces) without opening a socket
    CheckConfig {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Run as a local MCP server over stdio (stdin/stdout JSON-RPC, logs strictly on stderr)
    Stdio {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(long, default_value = "full")]
        policy: String,
    },
    /// Install embedded mcp-server-box SKILL.md into local AI coding agents (Claude Code, Cursor, Codex, Antigravity)
    InstallSkill {
        /// Comma-separated target agents: claude-code, cursor, codex, antigravity, or all
        #[arg(long, default_value = "claude-code")]
        agent: String,
        /// Install into user home directory instead of current project directory
        #[arg(long, default_value_t = false)]
        global: bool,
        /// Preview target paths without writing any files
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Reset admin password so the Web UI prompts first-run account/password setup again
    ResetPassword {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Launch an isolated Dev/Test instance (separate port 18787+ & data dir, never conflicts with production)
    Dev {
        /// Preferred local port (auto-increments if already in use)
        #[arg(short, long, default_value_t = 18787)]
        port: u16,
        /// Keep the Windows console window visible
        #[arg(long, default_value_t = false)]
        show_console: bool,
        /// Do not auto-open the browser on launch
        #[arg(long, default_value_t = false)]
        no_open: bool,
    },
    /// Push a secret/key from stdin (never in CLI args/history) to a remote mcp-server-box Admin API
    RemotePush {
        /// Remote mcp-server-box base URL (e.g. https://home.example.com)
        #[arg(long)]
        url: String,
        /// Target secret slot: gemini-api-key
        #[arg(long, default_value = "gemini-api-key")]
        target: String,
        /// Admin username for login (default: admin)
        #[arg(long, default_value = "admin")]
        username: String,
        /// Preview the request with redacted secrets without sending anything
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Run as an outbound multi-node remote device agent connecting to a Hub mcp-server-box over WSS
    Agent {
        /// Hub mcp-server-box URL (e.g. https://home.example.com or http://127.0.0.1:8787)
        #[arg(long)]
        hub: String,
        /// Device name registered on the Hub (defaults to hostname)
        #[arg(long)]
        name: Option<String>,
        /// Do not persist device credentials to disk (memory-only session)
        #[arg(long, default_value_t = false)]
        no_persist_session: bool,
        /// Revoke the saved device session on the Hub and delete local credentials
        #[arg(long, default_value_t = false)]
        logout: bool,
    },
    /// Probe a remote Streamable HTTP MCP server (initialize + tools/list latency & tool count)
    Ping {
        /// Remote MCP server base URL or /mcp endpoint (e.g. http://127.0.0.1:8787)
        url: String,
        /// Optional Bearer token for Authorization header
        #[arg(short = 'k', long)]
        token: Option<String>,
    },
    /// Invoke a single tool on a remote Streamable HTTP MCP server (pass '-' for JSON args from stdin)
    Call {
        /// Remote MCP server base URL or /mcp endpoint
        url: String,
        /// Target MCP tool name
        tool: String,
        /// Optional JSON object arguments (default '{}'; pass '-' to read from stdin)
        args: Option<String>,
        /// Optional Bearer token for Authorization header
        #[arg(short = 'k', long)]
        token: Option<String>,
    },
    /// Run a zero-dependency stdio <-> Streamable HTTP MCP bridge for stdio-only clients (e.g. Claude Desktop)
    Bridge {
        /// Remote MCP server base URL or /mcp endpoint (falls back to MCP_BOX_URL env var)
        #[arg(short = 'u', long)]
        url: Option<String>,
        /// Optional Bearer token for Authorization header (falls back to MCP_BOX_TOKEN env var)
        #[arg(short = 'k', long)]
        token: Option<String>,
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

fn main() -> Result<()> {
    let cli = Cli::parse();

    #[cfg(target_os = "macos")]
    {
        let needs_macos_tray = cli.command.is_none()
            || matches!(cli.command, Some(Commands::Run { tray: true, .. }));
        if needs_macos_tray {
            let rx = tray::init_macos_tray_channel();
            let worker = std::thread::spawn(move || {
                let res = tokio::runtime::Runtime::new()
                    .map_err(anyhow::Error::from)
                    .and_then(|rt| rt.block_on(async_main(cli)));
                tray::stop_macos_tray_loop();
                res
            });
            tray::run_macos_tray_main_loop(rx);
            return worker
                .join()
                .map_err(|_| anyhow::anyhow!("backend runtime thread panicked"))?;
        }
    }

    tokio::runtime::Runtime::new()?.block_on(async_main(cli))
}

async fn async_main(cli: Cli) -> Result<()> {
    let is_stdio = matches!(
        cli.command,
        Some(Commands::Stdio { .. }) | Some(Commands::Bridge { .. })
    );

    // In stdio mode, redirect all tracing logs strictly to stderr so stdout carries only JSON-RPC frames
    if is_stdio {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_ansi(false)
            .with_env_filter(
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
            )
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
            )
            .init();
    }

    match cli.command {
        None => {
            if let Err(e) = cmd_desktop_launch().await {
                tray::show_error_dialog(
                    "mcp-server-box 启动失败",
                    &format!("启动过程中发生错误：\n\n{}\n\n请检查配置文件或端口占用情况。", e),
                );
                return Err(e);
            }
            Ok(())
        }
        Some(Commands::Init {
            config,
            workspace,
            force,
        }) => cmd_init(config, workspace, force),
        Some(Commands::Run {
            config,
            tray,
            open,
            show_console,
        }) => {
            if tray && !show_console {
                tray::hide_console_if_owned();
            }
            cmd_run(config, tray, open).await
        }
        Some(Commands::Service { action }) => match action {
            ServiceAction::Install { config } => service::install_service(&config),
            ServiceAction::Uninstall => service::uninstall_service(),
        },
        Some(Commands::Doctor { config, public_url }) => {
            let report = doctor::run_doctor(&config, public_url.as_deref()).await?;
            report.print();
            if report.has_failures() {
                std::process::exit(1);
            }
            Ok(())
        }
        Some(Commands::CheckConfig { config }) => cmd_check_config(&config),
        Some(Commands::Stdio { config, policy }) => cmd_stdio(config, policy).await,
        Some(Commands::InstallSkill {
            agent,
            global,
            dry_run,
        }) => {
            let report = install_skill::install_embedded_skill(&agent, global, dry_run, None)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Some(Commands::ResetPassword { config }) => {
            if let Some(active) = instance_lock::check_active_instance(&config) {
                eprintln!(
                    "Warning: mcp-server-box (PID {}) is currently running at {}. Stop it or reload config after resetting password.",
                    active.pid, active.bind
                );
            }
            let mut cfg = config::AppConfig::load(&config)?;
            cfg.admin.password_hash.clear();
            cfg.admin.totp_enabled = false;
            cfg.admin.totp_secret = None;
            cfg.save(&config)?;
            println!(
                "Admin password and TOTP 2FA cleared in '{}'. Open the Web UI to set a new admin username & password.",
                config.display()
            );
            Ok(())
        }
        Some(Commands::Dev {
            port,
            show_console,
            no_open,
        }) => cmd_dev_launch(port, show_console, !no_open).await,
        Some(Commands::RemotePush {
            url,
            target,
            username,
            dry_run,
        }) => cmd_remote_push(&url, &target, &username, dry_run).await,
        Some(Commands::Agent {
            hub,
            name,
            no_persist_session,
            logout,
        }) => node_agent::run_agent_cli(&hub, name.as_deref(), no_persist_session, logout).await,
        Some(Commands::Ping { url, token }) => {
            cli_remote::run_remote_ping(&url, token.as_deref()).await
        }
        Some(Commands::Call {
            url,
            tool,
            args,
            token,
        }) => cli_remote::run_remote_call(&url, &tool, args.as_deref(), token.as_deref()).await,
        Some(Commands::Bridge { url, token }) => {
            let resolved_url = url
                .or_else(|| std::env::var("MCP_BOX_URL").ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    anyhow::anyhow!("missing remote MCP URL: pass --url <URL> or set MCP_BOX_URL")
                })?;
            let resolved_token = token
                .or_else(|| std::env::var("MCP_BOX_TOKEN").ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            cli_remote::run_bridge(&resolved_url, resolved_token.as_deref()).await
        }
    }
}

/// Isolated Dev/Test mode launch:
/// - Uses a separate user data dir (`mcp-server-box-dev`) & separate SQLite DB
/// - Auto-picks a free local loopback port starting from `preferred_port` (default 18787)
/// - On first run, copies workspaces, Magpie settings, and admin credentials from production config
/// - Forces `tunnel.auto_start = false` and disables global quick-phrase hotkey to avoid conflicts
async fn cmd_dev_launch(preferred_port: u16, show_console: bool, open_browser: bool) -> Result<()> {
    DEV_MODE.store(true, std::sync::atomic::Ordering::SeqCst);
    if !show_console {
        tray::hide_console_if_owned();
    }

    let prod_dir = config::default_user_data_dir();
    let dev_dir = prod_dir
        .parent()
        .map(|p| p.join("mcp-server-box-dev"))
        .unwrap_or_else(|| PathBuf::from(".mcp-server-box-dev"));
    std::fs::create_dir_all(&dev_dir)
        .with_context(|| format!("failed to create dev data dir '{}'", dev_dir.display()))?;
    let dev_cfg_path = dev_dir.join("config.toml");

    // Find an available loopback port starting from preferred_port
    let mut chosen_port = preferred_port;
    let mut found = false;
    for p in preferred_port..=preferred_port.saturating_add(50) {
        if let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", p)) {
            drop(l);
            chosen_port = p;
            found = true;
            break;
        }
    }
    if !found {
        anyhow::bail!(
            "No available dev port found in range {}..={}",
            preferred_port,
            preferred_port.saturating_add(50)
        );
    }
    let dev_bind = format!("127.0.0.1:{}", chosen_port);

    let mut cfg = if dev_cfg_path.exists() {
        config::AppConfig::load(&dev_cfg_path)?
    } else {
        let mcp_token = config::generate_secret("mcp_dev_", 24);
        let default_ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut fresh = config::AppConfig::new_default("", &mcp_token, &default_ws);
        fresh.admin.password_hash.clear();
        fresh.server.db_path = "mcp-server-box-dev.db".to_string();

        // Inherit workspaces, Magpie config, and admin login from production config if available
        let prod_cfg_path = prod_dir.join("config.toml");
        if prod_cfg_path.exists() {
            if let Ok(prod_cfg) = config::AppConfig::load(&prod_cfg_path) {
                fresh.workspaces = prod_cfg.workspaces;
                fresh.magpie = prod_cfg.magpie;
                fresh.admin.username = prod_cfg.admin.username;
                fresh.admin.password_hash = prod_cfg.admin.password_hash;
            }
        }
        fresh
    };

    // Always enforce isolation in Dev mode: loopback dev port, no tunnel auto-start, no global hotkey clash
    cfg.server.bind = dev_bind.clone();
    cfg.tunnel.auto_start = false;
    cfg.quick_phrases.hotkey.clear();
    cfg.save(&dev_cfg_path)?;

    tracing::info!(
        "Starting mcp-server-box in [DEV MODE] on http://{}/ (data dir: {})",
        dev_bind,
        dev_dir.display()
    );
    cmd_run(dev_cfg_path, true, open_browser).await
}

/// Zero-config desktop launch when user double-clicks the executable with no CLI arguments:
/// 1. Stores `config.toml` and SQLite DB in the OS per-user data directory (`%APPDATA%\mcp-server-box` on Windows)
///    so upgrading or moving `mcp-server-box.exe` never loses existing tokens, OAuth clients, or settings.
///    If a legacy `config.toml` exists next to the executable and the user-data dir has none yet, migrates it automatically.
/// 2. If already running on the configured port, opens the Web UI in browser instead of failing.
/// 3. Starts the HTTP MCP server, mounts the Windows system tray icon, and opens the Web UI automatically.
async fn cmd_desktop_launch() -> Result<()> {
    tray::hide_console_if_owned();

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let data_dir = config::default_user_data_dir();
    std::fs::create_dir_all(&data_dir).with_context(|| {
        format!(
            "failed to create user data directory '{}'",
            data_dir.display()
        )
    })?;
    let config_path = data_dir.join("config.toml");

    if !config_path.exists() {
        let legacy_cfg_path = exe_dir.join("config.toml");
        if legacy_cfg_path.exists() {
            // Migrate companion master key & state files before loading config so encrypted secrets remain decryptable
            for companion in [".master.key", "plugins.json", "plugin-auth.json", "tool-pins.json"] {
                let leg_file = exe_dir.join(companion);
                let tgt_file = data_dir.join(companion);
                if leg_file.is_file() && !tgt_file.exists() {
                    let _ = std::fs::copy(&leg_file, &tgt_file);
                }
            }
            std::fs::copy(&legacy_cfg_path, &config_path).with_context(|| {
                format!(
                    "failed to migrate legacy config '{}' to '{}'",
                    legacy_cfg_path.display(),
                    config_path.display()
                )
            })?;
            if let Ok(legacy_cfg) = config::AppConfig::load(&legacy_cfg_path) {
                let db_rel = PathBuf::from(&legacy_cfg.server.db_path);
                if !db_rel.is_absolute() {
                    let legacy_db = exe_dir.join(&db_rel);
                    let target_db = data_dir.join(&db_rel);
                    if legacy_db.exists() && !target_db.exists() {
                        if let Some(p) = target_db.parent() {
                            let _ = std::fs::create_dir_all(p);
                        }
                        let _ = std::fs::copy(&legacy_db, &target_db);
                        for suffix in ["-wal", "-shm"] {
                            let leg_side = PathBuf::from(format!("{}{}", legacy_db.display(), suffix));
                            let tgt_side = PathBuf::from(format!("{}{}", target_db.display(), suffix));
                            if leg_side.exists() {
                                let _ = std::fs::copy(&leg_side, &tgt_side);
                            }
                        }
                    }
                }
            }
            tracing::info!(
                "Migrated legacy config & database from '{}' to '{}'",
                exe_dir.display(),
                data_dir.display()
            );
        } else {
            let ws_abs = dunce::canonicalize(&exe_dir).unwrap_or_else(|_| exe_dir.clone());
            let mcp_token = config::generate_secret("mcp_live_", 20);
            let mut cfg = config::AppConfig::new_default("", &mcp_token, &ws_abs);
            // Leave password_hash empty so the Web UI shows the first-run setup screen (no random password!)
            cfg.admin.password_hash.clear();
            cfg.save(&config_path)?;
            tracing::info!(
                "First run detected: created '{}' awaiting Web UI admin account setup",
                config_path.display()
            );
        }
    }

    // If another live instance already owns this data directory, open its actual Web UI URL immediately.
    if let Some(active) = instance_lock::check_active_instance(&config_path) {
        tracing::info!(
            pid = active.pid,
            ui_url = %active.ui_url,
            "Active mcp-server-box instance detected via lock; opening existing Web UI"
        );
        tray::open_browser(&active.ui_url);
        return Ok(());
    }

    // If port is already occupied (AddrInUse), open browser directly instead of crashing.
    // If the configured LAN IP is no longer available (AddrNotAvailable, e.g. Wi-Fi/DHCP changed),
    // fall back to 127.0.0.1:<port> so the user can still open the console and update the NIC IP.
    let mut cfg = config::AppConfig::load(&config_path)?;
    match std::net::TcpListener::bind(&cfg.server.bind) {
        Ok(listener) => {
            drop(listener);
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            let ui_url = format_browser_ui_url(&cfg.server.bind);
            tracing::info!("Port {} already in use; opening existing Web UI at {}", cfg.server.bind, ui_url);
            tray::open_browser(&ui_url);
            return Ok(());
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => {
            let port = cfg
                .server
                .bind
                .parse::<std::net::SocketAddr>()
                .map(|sa| sa.port())
                .unwrap_or(8787);
            let fallback_bind = format!("127.0.0.1:{}", port);
            tracing::warn!(
                "Configured bind address '{}' is unavailable ({}); temporarily falling back to '{}'",
                cfg.server.bind,
                e,
                fallback_bind
            );
            cfg.server.bind = fallback_bind;
            let _ = cfg.save(&config_path);
        }
        Err(_) => {}
    }

    cmd_run(config_path, true, true).await
}

async fn cmd_stdio(config_path: PathBuf, policy: String) -> Result<()> {
    use rmcp::ServiceExt;
    let cfg = config::AppConfig::load(&config_path)?;
    if cfg.get_policy(&policy).is_none() {
        anyhow::bail!("policy '{}' not found in {}", policy, config_path.display());
    }
    let db_path = cfg.resolve_db_path(&config_path);
    let database = Arc::new(db::Database::open(&db_path)?);
    let default_client = security::AuthenticatedClient {
        token_name: format!("stdio:{}", policy),
        client_ip: "stdio-local".to_string(),
        policy_id: policy,
        allowed_workspaces: vec![],
    };
    let state = state::AppState::new_with_default_client(
        config_path,
        cfg,
        database,
        Some(default_client),
    );
    let handler = mcp::McpBoxHandler::new(Arc::clone(&state));
    tracing::info!("mcp-server-box running in stdio mode");
    let running = handler.serve(rmcp::transport::io::stdio()).await?;
    let _ = running.waiting().await;
    let _ = state.proc_pool.kill_all().await;
    let _ = state.term_pool.kill_all().await;
    let _ = state.upstream_pool.shutdown_all_stdio().await;
    state.plugins.shutdown_tool_host().await;
    Ok(())
}

/// Prune only expired or revoked `oauth:*` tokens on startup so multiple active accounts
/// sharing the same OAuth client name remain connected across restarts.
fn deduplicate_oauth_tokens(tokens: &mut Vec<config::TokenConfig>) {
    let now = chrono::Utc::now();
    tokens.retain(|t| {
        if !t.name.starts_with("oauth:") {
            return true;
        }
        if t.revoked {
            return false;
        }
        t.expires_at.map(|exp| exp > now).unwrap_or(true)
    });
}

fn cmd_init(config_path: PathBuf, workspace: Option<PathBuf>, force: bool) -> Result<()> {
    if let Some(active) = instance_lock::check_active_instance(&config_path) {
        anyhow::bail!(
            "cannot overwrite config while mcp-server-box (PID {}, bind {}) is running; stop it first.",
            active.pid,
            active.bind
        );
    }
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
    println!(" Admin Web UI  : {}", format_browser_ui_url(&cfg.server.bind));
    println!(" Admin Password: {}  (save this now!)", admin_password);
    println!(" MCP Endpoint  : http://{}/mcp", cfg.server.bind);
    println!(" MCP Token     : {}  (save this now!)", mcp_token);
    println!("============================================================");
    println!("Next step: run `mcp-server-box run --config {}`", config_path.display());
    Ok(())
}

/// Push a secret/key from stdin to a remote mcp-server-box Admin API (never passed in CLI args/history).
/// Reads two lines from stdin: line 1 = Admin password, line 2 = secret value (e.g. GEMINI_API_KEY).
async fn cmd_remote_push(url: &str, target: &str, username: &str, dry_run: bool) -> Result<()> {
    let base = url.trim().trim_end_matches('/');
    let parsed_url = url::Url::parse(base).context("invalid --url format")?;
    let scheme = parsed_url.scheme();
    if scheme != "http" && scheme != "https" {
        anyhow::bail!("--url must start with http:// or https://");
    }
    if scheme == "http" {
        let host = parsed_url.host_str().unwrap_or("");
        let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]");
        if !is_loopback {
            anyhow::bail!(
                "refusing to send credentials over plaintext http:// to non-loopback host '{}'; use https:// instead",
                host
            );
        }
    }
    let normalized_target = target.trim().to_ascii_lowercase();
    if normalized_target != "gemini-api-key" {
        anyhow::bail!(
            "unsupported --target '{}'; currently supported: gemini-api-key",
            target
        );
    }

    if dry_run {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "dry_run": true,
                "login_endpoint": format!("{}/api/admin/login", base),
                "push_endpoint": format!("{}/api/admin/gemini-api/config", base),
                "username": username,
                "target": normalized_target,
                "payload_preview": { "api_key": "<REDACTED_FROM_STDIN>" }
            }))?
        );
        return Ok(());
    }

    use std::io::BufRead;
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    eprintln!("Enter remote Admin password (line 1) and secret value (line 2) via stdin:");
    let admin_password = lines
        .next()
        .transpose()?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing Admin password on stdin line 1"))?;
    let secret_value = lines
        .next()
        .transpose()?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing secret value on stdin line 2"))?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let login_resp = client
        .post(format!("{}/api/admin/login", base))
        .json(&serde_json::json!({
            "username": username,
            "password": admin_password,
        }))
        .send()
        .await
        .context("failed to connect to remote /api/admin/login")?;
    if !login_resp.status().is_success() {
        let code = login_resp.status();
        let body = login_resp.text().await.unwrap_or_default();
        anyhow::bail!("remote admin login failed (HTTP {}): {}", code, body);
    }
    let login_json: serde_json::Value = login_resp.json().await?;
    let token = login_json
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("remote login response missing admin token"))?;

    let push_resp = client
        .put(format!("{}/api/admin/gemini-api/config", base))
        .header("x-admin-token", token)
        .json(&serde_json::json!({
            "api_key": secret_value,
        }))
        .send()
        .await
        .context("failed to push secret to remote /api/admin/gemini-api/config")?;
    if !push_resp.status().is_success() {
        let code = push_resp.status();
        let body = push_resp.text().await.unwrap_or_default();
        anyhow::bail!("remote secret push failed (HTTP {}): {}", code, body);
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "ok": true,
            "remote": base,
            "target": normalized_target,
            "secret": "<REDACTED>"
        }))?
    );
    Ok(())
}

/// Convert a server bind address into a browser-openable local UI URL.
/// Never returns `0.0.0.0` or `[::]` (which browsers reject on Windows/macOS/Linux);
/// replaces wildcard bind hosts with `127.0.0.1` (or `[::1]` for IPv6 wildcard).
fn format_browser_ui_url(bind_addr: &str) -> String {
    let trimmed = bind_addr.trim();
    if let Ok(sa) = trimmed.parse::<std::net::SocketAddr>() {
        if sa.ip().is_unspecified() {
            return match sa {
                std::net::SocketAddr::V4(_) => format!("http://127.0.0.1:{}/", sa.port()),
                std::net::SocketAddr::V6(_) => format!("http://[::1]:{}/", sa.port()),
            };
        }
        return format!("http://{}/", sa);
    }
    if let Some((host, port)) = trimmed.rsplit_once(':') {
        let h = host.trim().trim_matches(|c| c == '[' || c == ']');
        if h == "0.0.0.0" || h == "*" || h.is_empty() {
            return format!("http://127.0.0.1:{}/", port.trim());
        }
        if h == "::" {
            return format!("http://[::1]:{}/", port.trim());
        }
    }
    format!("http://{}/", trimmed)
}

async fn cmd_run(config_path: PathBuf, enable_tray: bool, open_browser: bool) -> Result<()> {
    let cfg = config::AppConfig::load(&config_path)?;
    let bind_addr = cfg.server.bind.clone();
    let ui_url = format_browser_ui_url(&bind_addr);

    // Single-instance lock per data directory: if already running, bring up existing Web UI or fail clearly.
    let _instance_lock = match instance_lock::acquire_instance_lock(&config_path, &bind_addr, &ui_url)
    {
        Ok(guard) => guard,
        Err(active) => {
            if open_browser {
                tracing::info!(
                    pid = active.pid,
                    ui_url = %active.ui_url,
                    "Existing mcp-server-box instance detected; opening Web UI instead of spawning duplicate"
                );
                tray::open_browser(&active.ui_url);
                return Ok(());
            }
            anyhow::bail!(
                "mcp-server-box is already running for this data directory (PID {}, bind {}, UI {}). Stop the existing instance or use `mcp-server-box dev` for an isolated test instance.",
                active.pid,
                active.bind,
                active.ui_url
            );
        }
    };
    let config_dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let db_path = cfg.resolve_db_path(&config_path);
    let database = Arc::new(db::Database::open(&db_path)?);
    let state = state::AppState::new(config_path, cfg, database);

    // One-time startup hygiene:
    // 1. Deduplicate any previously accumulated `oauth:*` tokens (keep newest active per client name).
    {
        let mut changed = false;
        {
            let mut cfg = state.config.write().await;
            let before = cfg.tokens.len();
            deduplicate_oauth_tokens(&mut cfg.tokens);
            if cfg.tokens.len() != before {
                changed = true;
                tracing::info!(
                    removed = before - cfg.tokens.len(),
                    "Cleaned up duplicate oauth:* tokens on startup"
                );
            }
        }
        if changed {
            let _ = state.persist_config().await;
        }
    }

    // 2. Backfill historical remote agent conversations into workspace Tasks so past sessions
    //    without task files still appear on the Tasks board, without touching pre-existing tasks.
    {
        if let Ok(mut logs) = state.db.list_agent_conversations(None, None, 300) {
            // Replay oldest-first so user_input creates task and agent_output advances it to in_review
            logs.reverse();
            let cfg = state.config.read().await;
            let mut by_root: std::collections::HashMap<PathBuf, Vec<&db::AgentConversationRecord>> =
                std::collections::HashMap::new();
            for rec in &logs {
                if rec.workspace.trim().is_empty() || rec.session_key.trim().is_empty() {
                    continue;
                }
                if let Some(ws) = cfg
                    .find_workspace(&rec.workspace)
                    .filter(|w| matches!(w.permission, config::WorkspacePermission::Rw))
                {
                    by_root
                        .entry(PathBuf::from(&ws.path))
                        .or_default()
                        .push(rec);
                }
            }
            for (root, ws_logs) in by_root {
                let _ = tasks::backfill_remote_agent_conversations(&root, &ws_logs);
            }
        }
    }

    // Background reaper for idle upstream stdio processes (auto-sleep after 15m idle)
    {
        let reaper_state = Arc::clone(&state);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                interval.tick().await;
                let reaped = reaper_state.upstream_pool.reap_idle_stdio(900).await;
                if reaped > 0 {
                    tracing::info!(reaped = reaped, "Auto-slept idle upstream stdio MCP processes");
                }
            }
        });
    }

    let mcp_service = mcp::build_mcp_service(Arc::clone(&state));
    let mcp_group_service = mcp::build_mcp_service(Arc::clone(&state));
    let mcp_router = Router::new()
        .nest_service("/mcp/g/{group}", mcp_group_service)
        .nest_service("/mcp", mcp_service)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            mcp::mcp_auth_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            wire_diag_middleware,
        ))
        .layer(middleware::from_fn(add_corp_cross_origin_header))
        .layer(CorsLayer::permissive());

    // Restrict cross-origin requests to admin endpoints strictly to local loopback origins
    // (same-origin requests via Tunnel/reverse proxy do not require permissive CORS).
    let local_admin_cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(|origin, _| {
            origin
                .to_str()
                .ok()
                .and_then(|s| url::Url::parse(s).ok())
                .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
                .map(|host| matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]"))
                .unwrap_or(false)
        }))
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);

    let app = Router::new()
        .route(
            "/healthz",
            axum::routing::get(healthz_handler).with_state(Arc::clone(&state)),
        )
        .route(
            "/readyz",
            axum::routing::get(readyz_handler).with_state(Arc::clone(&state)),
        )
        .merge(mcp_router)
        .merge(
            transfer::transfer_router(Arc::clone(&state))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(CorsLayer::permissive()),
        )
        .merge(port_preview::preview_router(Arc::clone(&state)))
        .merge(expose::expose_router(Arc::clone(&state)))
        .merge(gemini_web::bridge_router(Arc::clone(&state)))
        .merge(
            protocol_bridge::openapi_router(Arc::clone(&state))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(CorsLayer::permissive()),
        )
        .merge(
            protocol_bridge::sse_router(Arc::clone(&state))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(CorsLayer::permissive()),
        )
        .merge(
            oauth::oauth_router(Arc::clone(&state))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(CorsLayer::permissive()),
        )
        .route(
            "/robots.txt",
            axum::routing::get(web::robots_txt_handler)
                .head(web::robots_txt_handler),
        )
        .route(
            "/.well-known/mcp.json",
            axum::routing::get(web::well_known_mcp_handler)
                .with_state(Arc::clone(&state))
                .layer(CorsLayer::permissive()),
        )
        .route(
            "/icon-48.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/icon-128.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/icon-192.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/ws/node",
            axum::routing::get(node_hub::node_ws_handler).with_state(Arc::clone(&state)),
        )
        .merge(
            admin::admin_router(Arc::clone(&state))
                .layer(CompressionLayer::new())
                .layer(local_admin_cors),
        )
        .route(
            "/favicon.ico",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/favicon.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/favicon.svg",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/apple-touch-icon.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/apple-touch-icon-precomposed.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon.png",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon.svg",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon.webp",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon.jpg",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/mcp-icon.ico",
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        )
        .route(
            "/api/channels/webhook/{id}",
            axum::routing::post(channels::inbound_webhook_handler).with_state(Arc::clone(&state)),
        )
        .fallback(axum::routing::get(web::static_handler).layer(CompressionLayer::new()))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
                let safe_path = redact_uri_query_secrets(req.uri());
                tracing::info_span!(
                    "http_request",
                    method = %req.method(),
                    uri = %safe_path,
                )
            }),
        );

    let tcp_keepalive_secs = state.config.read().await.server.tcp_keepalive_secs.clamp(10, 300);
    let listener = bind_keepalive_tcp_listener(&bind_addr, tcp_keepalive_secs)
        .await
        .with_context(|| format!("failed to bind to {}", bind_addr))?;

    tracing::info!("mcp-server-box listening on http://{}", bind_addr);
    tracing::info!("MCP Streamable HTTP endpoint: http://{}/mcp", bind_addr);
    tracing::info!("Embedded Admin Web UI       : {}", ui_url);
    tracing::info!("Health & Readiness probes   : /healthz , /readyz");

    {
        let cfg = state.config.read().await;
        if !is_loopback_bind(&bind_addr)
            && cfg.server.allowed_hosts.is_empty()
            && cfg.security.ip_whitelist.is_empty()
        {
            tracing::warn!(
                bind = %bind_addr,
                "SECURITY WARNING: binding to a non-loopback address without server.allowed_hosts or security.ip_whitelist. Configure allowed_hosts in Settings/Security Guards to defend against DNS Rebinding."
            );
        }
    }

    // Spawn tunnel-preserving config.toml hot-reload watcher (2s poll + 500ms debounce)
    hot_reload::spawn_config_watcher(Arc::clone(&state));
    // Spawn tunnel self-healing watchdog (checks every 60s when tunnel.auto_start=true)
    tunnel::spawn_tunnel_watchdog(Arc::clone(&state));

    let state_reaper = Arc::clone(&state);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            ticker.tick().await;
            let _ = state_reaper
                .term_pool
                .reap_idle(term_pool::DEFAULT_IDLE_REAP_SECS)
                .await;
            state_reaper.search_pool.reap_expired().await;
            state_reaper.reap_expired_mcp_sessions().await;
            state_reaper.ui_cache.prune_excess(32).await;
            let now = chrono::Utc::now();
            state_reaper
                .admin_sessions
                .write()
                .await
                .retain(|_, exp| *exp > now);
            state_reaper
                .oauth_codes
                .write()
                .await
                .retain(|_, c| c.expires_at > now);
            state_reaper
                .oauth_device_codes
                .write()
                .await
                .retain(|_, d| d.expires_at > now);
            let db_reap = Arc::clone(&state_reaper.db);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = db_reap.prune_expired_oauth_refresh_tokens();
            })
            .await;
        }
    });

    // Best-effort startup probe of enabled upstream MCP servers so their tools are immediately available
    let state_upstream_init = Arc::clone(&state);
    tokio::spawn(async move {
        let upstreams = {
            let cfg = state_upstream_init.config.read().await;
            cfg.upstreams.clone()
        };
        if !upstreams.is_empty() {
            state_upstream_init
                .upstream_pool
                .refresh_all(&upstreams)
                .await;
        }
    });

    // Best-effort auto-start of tunnel-gui sidecar when enabled in config
    let state_tunnel_init = Arc::clone(&state);
    tokio::spawn(async move {
        let (tunnel_cfg, bind) = {
            let cfg = state_tunnel_init.config.read().await;
            (cfg.tunnel.clone(), cfg.server.bind.clone())
        };
        if tunnel_cfg.auto_start && state_tunnel_init.plugins.is_enabled(plugins::BUILTIN_TUNNEL).await {
            let cfg_dir = state_tunnel_init
                .config_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."))
                .to_path_buf();
            let local_port = tunnel::TunnelSidecarManager::parse_bind_port(&bind);
            if let Err(e) = state_tunnel_init
                .tunnel
                .start(&tunnel_cfg, &cfg_dir, local_port)
                .await
            {
                tracing::warn!(error = %e, "Auto-start tunnel-gui sidecar failed");
            }
        }
        // Keep cached tunnel public_url / state fresh every 15s for top bar, dashboard, and tray menu
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            ticker.tick().await;
            state_tunnel_init.tunnel.refresh_live_cache().await;
        }
    });

    // Sync built-in sandbox outbound proxy & upstream sandbox runtime snapshot
    let state_sandbox_init = Arc::clone(&state);
    tokio::spawn(async move {
        if let Err(e) = state_sandbox_init.sync_sandbox_runtime().await {
            tracing::warn!(error = %e, "Failed to initialize sandbox outbound proxy");
        }
    });

    // Best-effort auto-start of RustXNG sidecar when enabled in config & plugin is active
    let state_rustxng_init = Arc::clone(&state);
    tokio::spawn(async move {
        let rx_cfg = state_rustxng_init.config.read().await.rustxng.clone();
        if rx_cfg.auto_start
            && rx_cfg.external_url.trim().is_empty()
            && state_rustxng_init
                .plugins
                .is_enabled(plugins::BUILTIN_RUSTXNG)
                .await
        {
            let cfg_dir = state_rustxng_init
                .config_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."))
                .to_path_buf();
            if let Err(e) = state_rustxng_init.rustxng.start(&rx_cfg, &cfg_dir).await {
                tracing::warn!(error = %e, "Auto-start RustXNG sidecar failed");
            } else {
                tracing::info!(
                    port = rx_cfg.port,
                    profile = %rx_cfg.profile,
                    "Auto-started RustXNG sidecar"
                );
            }
        }
    });

    // Best-effort auto-start of Gemini Web sidecar when enabled in config & plugin is active
    let state_gweb_init = Arc::clone(&state);
    tokio::spawn(async move {
        let gw_cfg = state_gweb_init.config.read().await.gemini_web.clone();
        if gw_cfg.auto_start
            && gw_cfg.external_url.trim().is_empty()
            && state_gweb_init
                .plugins
                .is_enabled(plugins::BUILTIN_GEMINI_WEB)
                .await
        {
            if let Err(e) = state_gweb_init
                .gemini_web
                .start(&gw_cfg, &state_gweb_init.config_path)
                .await
            {
                tracing::warn!(error = %e, "Auto-start Gemini Web sidecar failed");
            } else {
                tracing::info!(port = gw_cfg.port, "Auto-started Gemini Web sidecar");
            }
        }
    });

    // Spawn background Ops Toolbox scheduler (checks every 30s for due tasks)
    ops_toolbox::spawn_ops_scheduler(Arc::clone(&state));

    // Discover external Magpie/OpenCode plugin tools asynchronously on startup
    let state_plugins_init = Arc::clone(&state);
    tokio::spawn(async move {
        state_plugins_init.plugins.reload().await;
    });

    // Spawn physical emergency stop monitor (Double-Esc within 800ms activates Kill Switch on Windows)
    desktop_uia::spawn_double_esc_watcher(Arc::clone(&state));

    // Spawn Telegram long-polling loop for built-in Channels plugin (`builtin:channels`)
    channels::spawn_telegram_poller(Arc::clone(&state));

    let tray_shutdown_rx =
        if (cfg!(target_os = "windows") || cfg!(target_os = "macos")) && enable_tray {
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            tray::spawn_system_tray(ui_url.clone(), config_dir, Arc::clone(&state), tx);
            Some(rx)
        } else {
            None
        };
    if open_browser {
        tray::open_browser(&ui_url);
    }

    let state_shutdown = Arc::clone(&state);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let tray_wait = async move {
            if let Some(rx) = tray_shutdown_rx {
                if rx.await.is_err() {
                    std::future::pending::<()>().await;
                }
            } else {
                std::future::pending::<()>().await;
            }
        };
        #[cfg(unix)]
        let sigterm_wait = async {
            if let Ok(mut sig) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                sig.recv().await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        #[cfg(not(unix))]
        let sigterm_wait = std::future::pending::<()>();

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = sigterm_wait => {}
            _ = tray_wait => {}
        }
        tracing::info!("Shutting down mcp-server-box, terminating managed processes and terminal sessions...");
        let _ = state_shutdown.proc_pool.kill_all().await;
        let _ = state_shutdown.term_pool.kill_all().await;
        let _ = state_shutdown.upstream_pool.shutdown_all_stdio().await;
        state_shutdown.plugins.shutdown_tool_host().await;
        state_shutdown.tunnel.shutdown().await;
        state_shutdown.rustxng.shutdown().await;
        state_shutdown.gemini_web.shutdown().await;
        state_shutdown.sandbox_proxy.shutdown();
    })
    .await?;

    Ok(())
}

/// Bind a `tokio::net::TcpListener` with TCP keepalive enabled on the socket so accepted
/// connections inherit OS-level keepalive probes (prevents tunnel/proxy idle drops).
async fn bind_keepalive_tcp_listener(
    bind_addr: &str,
    keepalive_secs: u64,
) -> Result<tokio::net::TcpListener> {
    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    let ka = socket2::TcpKeepalive::new()
        .with_time(std::time::Duration::from_secs(keepalive_secs))
        .with_interval(std::time::Duration::from_secs(10));
    if let Err(e) = socket2::SockRef::from(&listener).set_tcp_keepalive(&ka) {
        tracing::warn!(error = %e, "failed to set TCP keepalive on listener socket");
    }
    Ok(listener)
}

fn is_loopback_bind(bind_addr: &str) -> bool {
    let trimmed = bind_addr.trim();
    if let Ok(sa) = trimmed.parse::<SocketAddr>() {
        return sa.ip().is_loopback();
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("127.0.0.1:")
        || lower.starts_with("localhost:")
        || lower.starts_with("[::1]:")
}

/// Append `Cross-Origin-Resource-Policy: cross-origin` so Web MCP hosts (Gemini Web / ChatGPT)
/// can fetch icons, metadata, and MCP responses across origins under strict CORP/CSP policies.
async fn add_corp_cross_origin_header(
    req: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        axum::http::header::HeaderName::from_static("cross-origin-resource-policy"),
        axum::http::HeaderValue::from_static("cross-origin"),
    );
    resp
}

/// Default-off one-shot non-content wire diagnostic middleware for `/mcp`.
/// When disarmed, executes a single relaxed atomic load with zero allocations.
/// When armed, atomically claims the slot, records only structural metadata (method, path,
/// header keys without values, status, duration), and auto-disarms immediately.
async fn wire_diag_middleware(
    axum::extract::State(state): axum::extract::State<Arc<state::AppState>>,
    req: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    if *req.method() == axum::http::Method::OPTIONS {
        return next.run(req).await;
    }
    let Some(note) = state.wire_diag.try_claim_capture() else {
        return next.run(req).await;
    };

    let started = std::time::Instant::now();
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let mut header_names: Vec<String> = req
        .headers()
        .keys()
        .map(|k| k.as_str().to_ascii_lowercase())
        .collect();
    header_names.sort();
    header_names.dedup();
    let has_mcp_session_id = req.headers().contains_key("mcp-session-id");
    let request_content_type = req
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let request_content_length = req
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let resp = next.run(req).await;
    let status = resp.status().as_u16();
    let response_content_type = resp
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let duration_ms = started.elapsed().as_millis() as u64;

    state.wire_diag.record_capture(wire_diag::WireDiagCapture {
        captured_at: chrono::Utc::now(),
        method,
        path,
        status,
        duration_ms,
        header_names,
        has_mcp_session_id,
        request_content_type,
        response_content_type,
        request_content_length,
        note,
    });
    resp
}

/// Standard Kubernetes/Docker liveness probe (`GET /healthz`).
async fn healthz_handler(
    axum::extract::State(state): axum::extract::State<Arc<state::AppState>>,
) -> impl axum::response::IntoResponse {
    let uptime_secs = (chrono::Utc::now() - state.started_at).num_seconds().max(0);
    axum::Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": uptime_secs,
    }))
}

/// Redact secret query parameters (`token`, `sig`, `code`, `key`, `secret`) before logging URIs.
fn redact_uri_query_secrets(uri: &axum::http::Uri) -> String {
    let Some(q) = uri.query() else {
        return uri.path().to_string();
    };
    if q.is_empty() {
        return uri.path().to_string();
    }
    let redacted_pairs: Vec<String> = q
        .split('&')
        .map(|pair| {
            if let Some((k, _)) = pair.split_once('=') {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "token" | "sig" | "code" | "key" | "secret" | "access_token"
                ) {
                    return format!("{}=[REDACTED]", k);
                }
            }
            pair.to_string()
        })
        .collect();
    format!("{}?{}", uri.path(), redacted_pairs.join("&"))
}

/// Standard readiness probe (`GET /readyz`). Returns 503 if Kill Switch is active or SQLite is unreachable.
async fn readyz_handler(
    axum::extract::State(state): axum::extract::State<Arc<state::AppState>>,
) -> impl axum::response::IntoResponse {
    let cfg = state.config.read().await;
    let kill_switch = cfg.security.kill_switch;
    let workspaces = cfg.workspaces.len();
    drop(cfg);

    let db = Arc::clone(&state.db);
    let db_ok = tokio::task::spawn_blocking(move || db.ping().is_ok())
        .await
        .unwrap_or(false);
    let ready = db_ok && !kill_switch;
    let code = if ready {
        axum::http::StatusCode::OK
    } else {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        axum::Json(serde_json::json!({
            "ready": ready,
            "db_ok": db_ok,
            "kill_switch": kill_switch,
            "workspaces": workspaces,
            "version": env!("CARGO_PKG_VERSION"),
        })),
    )
}

/// Offline pre-flight configuration check (`mcp-server-box check-config`), inspired by RustXNG `--check-config`.
fn cmd_check_config(config_path: &std::path::Path) -> Result<()> {
    let cfg = config::AppConfig::load(config_path)
        .with_context(|| format!("failed to load config from '{}'", config_path.display()))?;
    println!(
        "[OK] Parsed '{}' (bind={}, workspaces={}, tokens={}, policies={})",
        config_path.display(),
        cfg.server.bind,
        cfg.workspaces.len(),
        cfg.tokens.len(),
        cfg.policies.len()
    );
    let mut warnings = 0usize;
    if !is_loopback_bind(&cfg.server.bind)
        && cfg.server.allowed_hosts.is_empty()
        && cfg.security.ip_whitelist.is_empty()
    {
        warnings += 1;
        println!(
            "[WARN] server.bind='{}' is non-loopback without server.allowed_hosts or security.ip_whitelist.",
            cfg.server.bind
        );
    }
    for ws in &cfg.workspaces {
        if !std::path::Path::new(&ws.path).exists() {
            warnings += 1;
            println!("[WARN] workspace '{}' path does not exist: {}", ws.name, ws.path);
        }
    }
    if cfg.tokens.iter().all(|t| t.revoked) && cfg.oauth_clients.is_empty() {
        warnings += 1;
        println!("[WARN] no active Bearer tokens or OAuth clients configured.");
    }
    println!(
        "Config check passed with {} warning(s) (max_output_bytes={}, allowed_hosts={:?}, rustxng_profile={}).",
        warnings, cfg.security.max_output_bytes, cfg.server.allowed_hosts, cfg.rustxng.profile
    );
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

        // Spoofed forwarding headers from a non-loopback LAN peer must be ignored
        assert_eq!(extract_client_ip(&h, "192.168.1.99"), "192.168.1.99");
        assert_eq!(extract_client_ip(&xff, "::ffff:192.168.1.88"), "192.168.1.88");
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
        assert_eq!(cfg.find_workspace("工具箱项目").unwrap().name, "202603_gTool");
    }

    #[test]
    fn test_tool_profile_filtering_and_watchdog_threshold() {
        assert!(crate::config::tool_allowed_by_profile("", "desktop_screenshot"));
        assert!(crate::config::tool_allowed_by_profile("full", "desktop_screenshot"));
        assert!(crate::config::tool_allowed_by_profile("coding-core", "fs_apply_edits"));
        assert!(crate::config::tool_allowed_by_profile("coding-core", "fs_rollback_batch"));
        assert!(!crate::config::tool_allowed_by_profile("coding-core", "desktop_screenshot"));
        assert!(crate::config::tool_allowed_by_profile("ops-readonly", "sys_overview"));
        assert!(!crate::config::tool_allowed_by_profile("ops-readonly", "fs_write"));
        assert!(crate::config::tool_allowed_by_profile("patrol-only", "patrol_heartbeat"));
        assert!(crate::config::tool_allowed_by_profile("patrol-only", "bot_heartbeat"));
        assert!(crate::config::tool_allowed_by_profile("patrol-only", "bot_create"));
        assert!(!crate::config::tool_allowed_by_profile("patrol-only", "shell_exec"));

        // Verify all new mutating/exec tools are blocked in global Readonly mode
        assert!(crate::security::is_mutating_or_exec_tool("fs_rollback_batch"));
        assert!(crate::security::is_mutating_or_exec_tool("worker_dispatch"));
        assert!(crate::security::is_mutating_or_exec_tool("bot_create"));
        assert!(crate::security::is_mutating_or_exec_tool("bot_record_run"));
        assert!(crate::security::is_mutating_or_exec_tool("bot_schedule_sync"));
        assert!(crate::security::is_mutating_or_exec_tool("patrol_card_upsert"));
        assert!(!crate::security::is_mutating_or_exec_tool("bot_heartbeat"));
        assert!(!crate::security::is_mutating_or_exec_tool("run_timeline"));

        assert!(!crate::tunnel::should_trigger_watchdog_restart(1, true));
        assert!(crate::tunnel::should_trigger_watchdog_restart(2, true));
        assert!(crate::tunnel::should_trigger_watchdog_restart(0, false));
    }

    #[test]
    fn test_all_tools_have_annotations_and_valid_gemini_schemas() {
        let tools = crate::mcp::tools::all_tool_definitions();
        assert_eq!(tools.len(), 95);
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
        assert_eq!(std::fs::read_to_string(dir.path().join("b.txt")).unwrap(), "overwritten");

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
        assert!(!report.has_failures(), "doctor reported failures: {:?}", report.items);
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
        assert!(
            validate_command_with_denylist("python -c \"import shutil; shutil.rmtree('.')\"", &wl, &[])
                .is_err()
        );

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
        assert_eq!(db.query_audits(None, None, None, None, 10).unwrap().len(), 2);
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
        assert_eq!(db.query_audits(None, None, None, None, 10).unwrap().len(), 0);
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
        assert_eq!(std::fs::read_to_string(&f1).unwrap(), "line1\r\nline2\r\nline3\r\n");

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
        assert_eq!(std::fs::read_to_string(&f1).unwrap(), "LINE1\r\nLINE2\r\nline3\r\n");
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
        assert_eq!(db.list_snapshots(None, None, None, None, 10).unwrap().len(), 0);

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
        assert_eq!(db.list_snapshots(None, None, None, None, 10).unwrap().len(), 1);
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
        assert!(check_close_window_safety(self_pid, "my-app", self_pid, Some(99999))
            .unwrap_err()
            .to_string()
            .contains("PROTECTED_PROCESS_BLOCKED"));
        assert!(check_close_window_safety(99999, "my-app", self_pid, Some(99999))
            .unwrap_err()
            .to_string()
            .contains("PROTECTED_PROCESS_BLOCKED"));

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
            assert!(msg.contains("WINDOW_NOT_FOUND"), "unexpected error: {}", msg);
            assert!(msg.contains("Visible windows:"), "expected window list hint: {}", msg);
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
        assert!(!report.has_failures(), "doctor reported failures: {:?}", report.items);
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
        assert_eq!(info.server_info.website_url.as_deref(), Some("https://home.example.com"));
        let icons = info.server_info.icons.expect("server_info.icons should be present");
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[0].src, "https://home.example.com/favicon.png");
        assert_eq!(icons[0].mime_type.as_deref(), Some("image/png"));
        assert_eq!(icons[0].sizes.as_deref(), Some(&["192x192".to_string()][..]));
        assert_eq!(icons[1].src, "https://home.example.com/favicon.svg");
        assert_eq!(icons[1].mime_type.as_deref(), Some("image/svg+xml"));

        // 1b. /robots.txt must return plain text allowing crawlers (not SPA index.html)
        let robots_resp = crate::web::robots_txt_handler().await;
        assert_eq!(robots_resp.status(), StatusCode::OK);
        assert_eq!(
            robots_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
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
            png_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert!(
            png_resp.headers().get(header::CONTENT_SECURITY_POLICY).is_none(),
            "icon response must not send Content-Security-Policy: sandbox"
        );
        assert_eq!(
            png_resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).and_then(|v| v.to_str().ok()),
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
            ico_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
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
            svg_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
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
        assert_eq!(med.desktop_policy.max_mode, DesktopExecutionMode::Background);
        assert_eq!(full.desktop_policy.max_mode, DesktopExecutionMode::Drive);
        assert!(low.desktop_policy.max_mode < med.desktop_policy.max_mode);
        assert!(med.desktop_policy.max_mode < full.desktop_policy.max_mode);
        assert!(low.desktop_policy.redact_passwords);
        assert!(!full.desktop_policy.allow_raw_coordinates);

        // Default upstream modes
        assert!(low.check_upstream_tool_allowed("freefall", "observe", true).is_err());
        assert!(med.check_upstream_tool_allowed("freefall", "observe", true).is_ok());
        assert!(med.check_upstream_tool_allowed("freefall", "act", false).is_err());
        assert!(full.check_upstream_tool_allowed("freefall", "act", false).is_ok());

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
                    window_rect: UiRect { x: 0, y: 0, w: 1200, h: 800 },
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
                        rect: UiRect { x: 100, y: 200, w: 80, h: 30 },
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
        assert_eq!(list[0].description, "Project-specific multiline helper workflow.");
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
        cfg_disabled.disabled_skills.push("deploy-check".to_string());
        assert_eq!(crate::skills::discover_local_skills(&cfg_disabled, &workspaces).len(), 1);
        assert_eq!(crate::skills::discover_local_skills_all(&cfg_disabled, &workspaces).len(), 2);

        // Cleanup via delete_local_skill
        crate::skills::delete_local_skill(&cfg, "deploy-check").unwrap();
        assert_eq!(crate::skills::discover_local_skills_all(&cfg, &workspaces).len(), 1);
    }

    #[test]
    fn test_project_markdown_tasks_crud_and_progress_log() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Empty workspace returns no tasks
        assert!(crate::tasks::list_workspace_tasks(root, None).unwrap().is_empty());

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

        let t2 = crate::tasks::create_workspace_task(root, "补充单测", Some("low"), None, None)
            .unwrap();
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
        assert!(updated.body.contains("(ai:gemini) [in_progress]: 已开始改造限流中间件"));

        // Filter by status
        let in_prog = crate::tasks::list_workspace_tasks(root, Some("in_progress")).unwrap();
        assert_eq!(in_prog.len(), 1);
        assert_eq!(in_prog[0].id, "T-001");

        // Invalid task_id path traversal rejected
        assert!(crate::tasks::get_workspace_task(root, "../secret").is_err());

        // Delete T-002
        crate::tasks::delete_workspace_task(root, "T-002").unwrap();
        assert_eq!(crate::tasks::list_workspace_tasks(root, None).unwrap().len(), 1);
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
        let (wt1, b1) = crate::worktree::create_task_worktree(&repo, "demo", "T-010", None, None).unwrap();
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
        let res_ok =
            crate::worktree::finish_task_worktree(&repo, "demo", "T-010", None, true).unwrap();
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
        let (wt2, _b2) = crate::worktree::create_task_worktree(&repo, "demo", "T-011", None, None).unwrap();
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
            .put(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let s = Arc::clone(&store_put);
                async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer secret-tok")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({}))).into_response();
                    }
                    *s.lock().await = body;
                    Json(serde_json::json!({ "ok": true })).into_response()
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let api_base = format!("http://{}/api/v1", addr);
        let changed =
            crate::tunnel::sync_default_local_port(&client, &api_base, "secret-tok", 8787)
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
        let resolved = crate::tunnel::TunnelSidecarManager::resolve_bin_path("", dir.path())
            .unwrap();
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
        assert_eq!(crate::tray::parse_phrase_hotkey("Alt+Q"), Some((0x0001 | 0x4000, b'Q' as u32)));
        assert_eq!(
            crate::tray::parse_phrase_hotkey("Ctrl+Shift+P"),
            Some((0x0002 | 0x0004 | 0x4000, b'P' as u32))
        );
        assert_eq!(crate::tray::parse_phrase_hotkey("Alt+Space"), Some((0x0001 | 0x4000, 0x20)));
        assert_eq!(crate::tray::parse_phrase_hotkey(""), None);
        assert_eq!(crate::tray::parse_phrase_hotkey("disabled"), None);

        assert_eq!(crate::tray::expand_phrase_text("@McpHome", true), "@McpHome ");
        assert_eq!(crate::tray::expand_phrase_text("@McpHome ", true), "@McpHome ");
        assert_eq!(crate::tray::expand_phrase_text("@McpHome", false), "@McpHome");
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
        assert!(
            crate::security::check_script_file_safety(
                ws,
                "python3",
                Some(&["del_one.py".to_string()])
            )
            .is_err()
        );

        // 2. Block JS script containing fs.rmSync
        let bad_js = ws.join("wipe.js");
        std::fs::write(&bad_js, "const fs = require('fs');\nfs.rmSync('./dist', { recursive: true });\n").unwrap();
        assert!(crate::security::check_script_file_safety(ws, "node wipe.js", None).is_err());

        // 3. Block subprocess + destructive keyword
        let bad_sub = ws.join("run_rm.py");
        std::fs::write(&bad_sub, "import subprocess\nsubprocess.run('rm -rf /tmp/x', shell=True)\n").unwrap();
        assert!(crate::security::check_script_file_safety(ws, "python run_rm.py", None).is_err());

        // 4. Allow benign Python & JS scripts
        let ok_py = ws.join("hello.py");
        std::fs::write(&ok_py, "# format the greeting\nprint('hello world')\n").unwrap();
        assert!(crate::security::check_script_file_safety(ws, "python hello.py", None).is_ok());

        let ok_js = ws.join("build.js");
        std::fs::write(&ok_js, "console.log('build ok');\n").unwrap();
        assert!(crate::security::check_script_file_safety(ws, "node", Some(&["build.js".to_string()])).is_ok());

        // 5. HARD_DENY_PATTERNS blocks rd /s and del /q
        assert!(crate::security::check_dangerous_command("cmd /c rd /s /q build", &[]).is_err());
        assert!(crate::security::check_dangerous_command("cmd /c del /q *.log", &[]).is_err());
    }

    #[test]
    fn test_format_browser_ui_url_never_uses_unspecified() {
        assert_eq!(format_browser_ui_url("0.0.0.0:8787"), "http://127.0.0.1:8787/");
        assert_eq!(format_browser_ui_url("[::]:8787"), "http://[::1]:8787/");
        assert_eq!(format_browser_ui_url("127.0.0.1:8787"), "http://127.0.0.1:8787/");
        assert_eq!(format_browser_ui_url("192.168.1.50:9090"), "http://192.168.1.50:9090/");
        assert_eq!(
            crate::tray::sanitize_browser_url("http://0.0.0.0:8787/#/activity"),
            "http://127.0.0.1:8787/#/activity"
        );
        assert_eq!(
            crate::tray::sanitize_browser_url("http://[::]:8787/"),
            "http://[::1]:8787/"
        );
    }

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
        assert!(r1[0].as_text().unwrap().text.contains("\"finalized\": false"));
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
            crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args_bad)
                .await;
        assert!(bad_res.unwrap_err().to_string().contains("SHA256_MISMATCH"));

        // Re-upload part1 + part2 with exact SHA-256
        crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args1)
            .await
            .unwrap();
        args_bad.insert("expected_sha256".into(), serde_json::json!(full_sha.clone()));
        let ok_res =
            crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &args_bad)
                .await
                .unwrap();
        assert!(ok_res[0].as_text().unwrap().text.contains("\"finalized\": true"));
        assert_eq!(std::fs::read(rw_dir.join("imgs/test.png")).unwrap(), png);

        // 2. RO workspace & path traversal rejected on fs_write_binary
        let mut ro_args = rmcp::model::JsonObject::new();
        ro_args.insert("workspace".into(), serde_json::json!("readonly_ws"));
        ro_args.insert("path".into(), serde_json::json!("a.bin"));
        ro_args.insert("data_base64".into(), serde_json::json!(STANDARD.encode(b"hi")));
        assert!(
            crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &ro_args)
                .await
                .is_err()
        );

        let mut trav_args = rmcp::model::JsonObject::new();
        trav_args.insert("workspace".into(), serde_json::json!("default"));
        trav_args.insert("path".into(), serde_json::json!("../outside.bin"));
        trav_args.insert("data_base64".into(), serde_json::json!(STANDARD.encode(b"hi")));
        assert!(
            crate::mcp::tools::dispatch_tool(&state, &full_client, "fs_write_binary", &trav_args)
                .await
                .is_err()
        );

        // 3. Enhanced fs_read_image returns image + metadata JSON (width/height/format/color_mode/sha256)
        let mut img_args = rmcp::model::JsonObject::new();
        img_args.insert("workspace".into(), serde_json::json!("default"));
        img_args.insert("path".into(), serde_json::json!("imgs/test.png"));
        let img_res =
            crate::mcp::tools::dispatch_tool(&state, &low_client, "fs_read_image", &img_args)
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
        let dl_res = crate::mcp::tools::dispatch_tool(
            &state,
            &low_client,
            "fs_create_transfer_url",
            &dl_args,
        )
        .await
        .unwrap();
        assert!(dl_res[0].as_text().unwrap().text.contains("/api/transfer/download?nonce="));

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

        let ul_ok = crate::mcp::tools::dispatch_tool(
            &state,
            &full_client,
            "fs_create_transfer_url",
            &ul_args,
        )
        .await
        .unwrap();
        assert!(ul_ok[0].as_text().unwrap().text.contains("/api/transfer/upload?nonce="));
    }
}
