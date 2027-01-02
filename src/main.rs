mod admin;
mod approval;
mod ask_user;
mod bot_factory;
mod channel_stream;
mod channels;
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
mod gemini_web_ext;
mod gemini_web_ext_assets;
mod gemini_web_ext_sse;
mod gemini_web_ext_ws;
mod gemini_web_to_api;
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
mod web_ai_profiles;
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
        let needs_macos_tray =
            cli.command.is_none() || matches!(cli.command, Some(Commands::Run { tray: true, .. }));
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
                    &format!(
                        "启动过程中发生错误：\n\n{}\n\n请检查配置文件或端口占用情况。",
                        e
                    ),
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
            for companion in [
                ".master.key",
                "plugins.json",
                "plugin-auth.json",
                "tool-pins.json",
            ] {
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
                            let leg_side =
                                PathBuf::from(format!("{}{}", legacy_db.display(), suffix));
                            let tgt_side =
                                PathBuf::from(format!("{}{}", target_db.display(), suffix));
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
            tracing::info!(
                "Port {} already in use; opening existing Web UI at {}",
                cfg.server.bind,
                ui_url
            );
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
    let state =
        state::AppState::new_with_default_client(config_path, cfg, database, Some(default_client));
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
    println!(
        " Admin Web UI  : {}",
        format_browser_ui_url(&cfg.server.bind)
    );
    println!(" Admin Password: {}  (save this now!)", admin_password);
    println!(" MCP Endpoint  : http://{}/mcp", cfg.server.bind);
    println!(" MCP Token     : {}  (save this now!)", mcp_token);
    println!("============================================================");
    println!(
        "Next step: run `mcp-server-box run --config {}`",
        config_path.display()
    );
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
    let _instance_lock = match instance_lock::acquire_instance_lock(
        &config_path,
        &bind_addr,
        &ui_url,
    ) {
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
        if let Ok(mut logs) = state
            .db
            .run(|db| db.list_agent_conversations(None, None, 300))
            .await
        {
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
                    tracing::info!(
                        reaped = reaped,
                        "Auto-slept idle upstream stdio MCP processes"
                    );
                }
            }
        });
    }

    let app = build_http_app(Arc::clone(&state));

    let tcp_keepalive_secs = state
        .config
        .read()
        .await
        .server
        .tcp_keepalive_secs
        .clamp(10, 300);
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
            state_reaper.rate_limiter.prune_expired();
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
        if tunnel_cfg.auto_start
            && state_tunnel_init
                .plugins
                .is_enabled(plugins::BUILTIN_TUNNEL)
                .await
        {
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

    // Spawn 60s zero-token Bot Factory local preflight watchdog + SMTP instant wake
    bot_factory::spawn_bot_watchdog(Arc::clone(&state));

    // Discover external Magpie/OpenCode plugin tools asynchronously on startup
    let state_plugins_init = Arc::clone(&state);
    tokio::spawn(async move {
        state_plugins_init.plugins.reload().await;
    });

    // Spawn physical emergency stop monitor (Double-Esc within 800ms activates Kill Switch on Windows)
    desktop_uia::spawn_double_esc_watcher(Arc::clone(&state));

    // Hydrate channel runtime statuses from SQLite history, then spawn Telegram long-poller & Feishu/DingTalk WS streams
    channels::hydrate_channel_runtime_statuses(&state).await;
    channels::spawn_telegram_poller(Arc::clone(&state));
    channel_stream::spawn_channel_stream_manager(Arc::clone(&state));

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
        tracing::info!(
            "Shutting down mcp-server-box, terminating managed processes and terminal sessions..."
        );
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

/// Append baseline HTTP security headers across all responses without interfering with
/// route-specific headers (e.g. favicon crawler headers or port preview proxies).
async fn security_headers_middleware(
    req: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers
        .entry(axum::http::header::X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| axum::http::HeaderValue::from_static("nosniff"));
    headers
        .entry(axum::http::header::REFERRER_POLICY)
        .or_insert_with(|| axum::http::HeaderValue::from_static("no-referrer"));
    headers
        .entry(axum::http::header::X_FRAME_OPTIONS)
        .or_insert_with(|| axum::http::HeaderValue::from_static("SAMEORIGIN"));
    headers
        .entry(axum::http::header::HeaderName::from_static(
            "permissions-policy",
        ))
        .or_insert_with(|| {
            axum::http::HeaderValue::from_static("camera=(), microphone=(), geolocation=()")
        });
    resp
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
            println!(
                "[WARN] workspace '{}' path does not exist: {}",
                ws.name, ws.path
            );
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
mod main_tests;

/// Build the full production Axum HTTP router (shared by `cmd_run` and real-backend E2E tests).
pub(crate) fn build_http_app(state: Arc<state::AppState>) -> Router {
    let mcp_cors_state = Arc::clone(&state);
    let mcp_cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(
            move |origin, _| {
                let Ok(origin_str) = origin.to_str() else {
                    return false;
                };
                let active_tunnel_url = mcp_cors_state.tunnel.try_cached_tray_info().1;
                if let Ok(cfg) = mcp_cors_state.config.try_read() {
                    crate::security::is_allowed_mcp_origin(
                        origin_str,
                        &cfg.server.allowed_hosts,
                        &cfg.tunnel.allow_origin,
                        active_tunnel_url.as_deref(),
                    )
                } else {
                    crate::security::is_allowed_mcp_origin(
                        origin_str,
                        &[],
                        "",
                        active_tunnel_url.as_deref(),
                    )
                }
            },
        ))
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);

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
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024))
        .layer(middleware::from_fn(add_corp_cross_origin_header))
        .layer(mcp_cors.clone());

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

    let mut app = Router::new()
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
        .merge(tunnel::tunnel_proxy_router(Arc::clone(&state)))
        .merge(expose::expose_router(Arc::clone(&state)))
        .merge(gemini_web::bridge_router(Arc::clone(&state)))
        .merge(gemini_web_ext::ws_router(Arc::clone(&state)))
        .merge(
            protocol_bridge::openapi_router(Arc::clone(&state))
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(mcp_cors.clone()),
        )
        .merge(
            protocol_bridge::sse_router(Arc::clone(&state))
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(mcp_cors),
        )
        .merge(
            oauth::oauth_api_router(Arc::clone(&state))
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024))
                .layer(middleware::from_fn(add_corp_cross_origin_header))
                .layer(CorsLayer::permissive()),
        )
        .merge(
            oauth::oauth_html_router(Arc::clone(&state))
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/robots.txt",
            axum::routing::get(web::robots_txt_handler).head(web::robots_txt_handler),
        )
        .route(
            "/.well-known/mcp.json",
            axum::routing::get(web::well_known_mcp_handler)
                .with_state(Arc::clone(&state))
                .layer(CorsLayer::permissive()),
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
            "/api/channels/webhook/{id}",
            axum::routing::post(channels::inbound_webhook_handler)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
                .with_state(Arc::clone(&state)),
        );

    for icon_path in [
        "/icon-48.png",
        "/icon-128.png",
        "/icon-192.png",
        "/favicon.ico",
        "/favicon.png",
        "/favicon.svg",
        "/apple-touch-icon.png",
        "/apple-touch-icon-precomposed.png",
        "/mcp-icon",
        "/mcp-icon.png",
        "/mcp-icon.svg",
        "/mcp-icon.webp",
        "/mcp-icon.jpg",
        "/mcp-icon.ico",
    ] {
        app = app.route(
            icon_path,
            axum::routing::get(web::mcp_icon_handler)
                .head(web::mcp_icon_handler)
                .with_state(Arc::clone(&state)),
        );
    }

    app.fallback(axum::routing::get(web::static_handler).layer(CompressionLayer::new()))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
                let safe_path = redact_uri_query_secrets(req.uri());
                tracing::info_span!(
                    "http_request",
                    method = %req.method(),
                    uri = %safe_path,
                )
            }),
        )
}
