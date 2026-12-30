use crate::config::AppConfig;
use crate::db::Database;
use crate::mcp::tools::{all_tool_definitions, validate_gemini_schema};
use anyhow::Result;
use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckLevel {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone)]
pub struct CheckItem {
    pub level: CheckLevel,
    pub name: String,
    pub detail: String,
    pub hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DoctorReport {
    pub items: Vec<CheckItem>,
}

impl DoctorReport {
    pub fn has_failures(&self) -> bool {
        self.items.iter().any(|i| i.level == CheckLevel::Fail)
    }

    pub fn print(&self) {
        println!("============================================================");
        println!(
            " mcp-server-box v{} doctor report",
            env!("CARGO_PKG_VERSION")
        );
        println!("============================================================");
        let mut pass = 0usize;
        let mut warn = 0usize;
        let mut fail = 0usize;
        for item in &self.items {
            let tag = match item.level {
                CheckLevel::Pass => {
                    pass += 1;
                    "[PASS]"
                }
                CheckLevel::Warn => {
                    warn += 1;
                    "[WARN]"
                }
                CheckLevel::Fail => {
                    fail += 1;
                    "[FAIL]"
                }
            };
            println!("{} {} - {}", tag, item.name, item.detail);
            if let Some(hint) = &item.hint {
                println!("       Hint: {}", hint);
            }
        }
        println!("------------------------------------------------------------");
        println!("Summary: {} PASS, {} WARN, {} FAIL", pass, warn, fail);
        println!("============================================================");
    }
}

pub async fn run_doctor(config_path: &Path, public_url: Option<&str>) -> Result<DoctorReport> {
    let mut items = Vec::new();

    // 1. Config file validation
    let cfg_opt = if !config_path.exists() {
        items.push(CheckItem {
            level: CheckLevel::Fail,
            name: "Config file".to_string(),
            detail: format!("not found at '{}'", config_path.display()),
            hint: Some(format!(
                "Run `mcp-server-box init --config {} --workspace .` first.",
                config_path.display()
            )),
        });
        None
    } else {
        match AppConfig::load(config_path) {
            Ok(cfg) => {
                items.push(CheckItem {
                    level: CheckLevel::Pass,
                    name: "Config file".to_string(),
                    detail: format!(
                        "valid TOML ({} workspaces, {} tokens, {} policies)",
                        cfg.workspaces.len(),
                        cfg.tokens.len(),
                        cfg.policies.len()
                    ),
                    hint: None,
                });
                Some(cfg)
            }
            Err(e) => {
                items.push(CheckItem {
                    level: CheckLevel::Fail,
                    name: "Config file".to_string(),
                    detail: format!("failed to parse '{}': {}", config_path.display(), e),
                    hint: Some(
                        "Check TOML syntax or compare against config.example.toml.".to_string(),
                    ),
                });
                None
            }
        }
    };

    if let Some(cfg) = &cfg_opt {
        // 2. SQLite database writability
        let db_path = cfg.resolve_db_path(config_path);
        match Database::open(&db_path) {
            Ok(db) => {
                match db.insert_audit(
                    "doctor",
                    "127.0.0.1",
                    "doctor_probe",
                    "sqlite_write_check",
                    0,
                    "ok",
                    None,
                ) {
                    Ok(_) => items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: "SQLite database".to_string(),
                        detail: format!("writable at '{}'", db_path.display()),
                        hint: None,
                    }),
                    Err(e) => items.push(CheckItem {
                        level: CheckLevel::Fail,
                        name: "SQLite database".to_string(),
                        detail: format!("opened '{}' but write failed: {}", db_path.display(), e),
                        hint: Some("Check directory permissions or disk space.".to_string()),
                    }),
                }
            }
            Err(e) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "SQLite database".to_string(),
                detail: format!("failed to open '{}': {}", db_path.display(), e),
                hint: Some("Ensure parent directory exists and is writable.".to_string()),
            }),
        }

        // 3. Workspaces existence & Windows extended path prefix check
        if cfg.workspaces.is_empty() {
            items.push(CheckItem {
                level: CheckLevel::Warn,
                name: "Workspaces".to_string(),
                detail: "no workspaces configured".to_string(),
                hint: Some("Add at least one workspace in Web UI or config.toml.".to_string()),
            });
        } else {
            for ws in &cfg.workspaces {
                let p = Path::new(&ws.path);
                if p.exists() && p.is_dir() {
                    items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: format!("Workspace '{}'", ws.name),
                        detail: format!("exists ({:?}) -> {}", ws.permission, ws.path),
                        hint: None,
                    });
                } else {
                    items.push(CheckItem {
                        level: CheckLevel::Fail,
                        name: format!("Workspace '{}'", ws.name),
                        detail: format!("directory missing or inaccessible: {}", ws.path),
                        hint: Some(
                            "Update the path in Web UI -> Workspaces or config.toml.".to_string(),
                        ),
                    });
                }
            }
        }

        // 4. Bind port availability
        match TcpListener::bind(&cfg.server.bind) {
            Ok(listener) => {
                drop(listener);
                items.push(CheckItem {
                    level: CheckLevel::Pass,
                    name: "Bind port".to_string(),
                    detail: format!(
                        "{} is available (server not currently running)",
                        cfg.server.bind
                    ),
                    hint: None,
                });
            }
            Err(e) => {
                items.push(CheckItem {
                    level: CheckLevel::Warn,
                    name: "Bind port".to_string(),
                    detail: format!("{} is currently in use ({})", cfg.server.bind, e),
                    hint: Some(
                        "If mcp-server-box is already running on this port, this is expected."
                            .to_string(),
                    ),
                });
            }
        }

        // 4b. Transport keepalive, session TTL & Smart Hold limits
        let sse_ka = cfg.server.sse_keep_alive_secs;
        let sess_ttl = cfg.server.mcp_session_ttl_secs;
        let tcp_ka = cfg.server.tcp_keepalive_secs;
        let smart_hold_default = cfg
            .security
            .smart_hold_secs
            .clamp(1, crate::mcp::tools::MAX_SMART_HOLD_SECS);
        let transport_ok = sse_ka <= 30 && sess_ttl >= 7200;
        items.push(CheckItem {
            level: if transport_ok {
                CheckLevel::Pass
            } else {
                CheckLevel::Warn
            },
            name: "Transport & Keepalive".to_string(),
            detail: format!(
                "SSE keepalive={}s, MCP session TTL={}s ({:.1}h), TCP keepalive={}s, Smart Hold default={}s (max={}s)",
                sse_ka,
                sess_ttl,
                sess_ttl as f64 / 3600.0,
                tcp_ka,
                smart_hold_default,
                crate::mcp::tools::MAX_SMART_HOLD_SECS
            ),
            hint: if transport_ok {
                None
            } else {
                Some("Recommended: sse_keep_alive_secs <= 30 and mcp_session_ttl_secs >= 7200 for stable Cloudflare Tunnel / remote MCP sessions.".to_string())
            },
        });
    }

    // 5. MCP Tool JSON Schema & Annotations validation
    let tools = all_tool_definitions();
    let mut schema_errors = Vec::new();
    let mut missing_annotations = Vec::new();
    for t in &tools {
        if let Err(e) = validate_gemini_schema(t.name.as_ref(), t.input_schema.as_ref()) {
            schema_errors.push(e.to_string());
        }
        if t.annotations.is_none() {
            missing_annotations.push(t.name.to_string());
        }
    }
    let total_schema_bytes = serde_json::to_vec(&tools).map(|v| v.len()).unwrap_or(0);
    if !schema_errors.is_empty() || !missing_annotations.is_empty() {
        items.push(CheckItem {
            level: CheckLevel::Fail,
            name: "MCP Tool Schemas".to_string(),
            detail: format!(
                "{} schema errors, {} missing annotations",
                schema_errors.len(),
                missing_annotations.len()
            ),
            hint: Some(schema_errors.join("; ")),
        });
    } else if total_schema_bytes > 76 * 1024 {
        items.push(CheckItem {
            level: CheckLevel::Warn,
            name: "MCP Tool Schemas".to_string(),
            detail: format!(
                "{} tools valid, total payload {:.1} KB (> 76 KB)",
                tools.len(),
                total_schema_bytes as f64 / 1024.0
            ),
            hint: Some("Consider trimming overly long tool descriptions.".to_string()),
        });
    } else {
        items.push(CheckItem {
            level: CheckLevel::Pass,
            name: "MCP Tool Schemas".to_string(),
            detail: format!(
                "{} tools passed Gemini flat-schema & ToolAnnotations check ({:.1} KB)",
                tools.len(),
                total_schema_bytes as f64 / 1024.0
            ),
            hint: None,
        });
    }

    // 5b. Desktop Policy & Upstream MCP Proxy health check
    if let Some(cfg) = &cfg_opt {
        let mut desktop_warns = Vec::new();
        for p in &cfg.policies {
            if !p.desktop_policy.redact_passwords {
                desktop_warns.push(format!("policy '{}': redact_passwords=false", p.id));
            }
            if p.desktop_policy.excluded_apps.is_empty() {
                desktop_warns.push(format!("policy '{}': excluded_apps is empty", p.id));
            }
            if p.desktop_policy.allow_raw_coordinates {
                desktop_warns.push(format!("policy '{}': allow_raw_coordinates=true", p.id));
            }
        }
        if desktop_warns.is_empty() {
            items.push(CheckItem {
                level: CheckLevel::Pass,
                name: "Desktop Security Policy".to_string(),
                detail: format!(
                    "all {} policies enforce password redaction, privacy denylist, and element_id targeting",
                    cfg.policies.len()
                ),
                hint: None,
            });
        } else {
            items.push(CheckItem {
                level: CheckLevel::Warn,
                name: "Desktop Security Policy".to_string(),
                detail: desktop_warns.join("; "),
                hint: Some(
                    "Review Desktop Policy settings in the Web UI Tools/Policies page.".to_string(),
                ),
            });
        }

        if cfg.upstreams.is_empty() {
            items.push(CheckItem {
                level: CheckLevel::Pass,
                name: "Upstream MCP Proxy".to_string(),
                detail: "no upstream MCP servers configured".to_string(),
                hint: None,
            });
        } else {
            let pool = crate::upstream_mcp::UpstreamMcpPool::new();
            for u in &cfg.upstreams {
                if !u.enabled {
                    items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: format!("Upstream MCP ({})", u.id),
                        detail: "disabled".to_string(),
                        hint: None,
                    });
                    continue;
                }
                match pool.refresh_upstream(u).await {
                    Ok(st) => items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: format!("Upstream MCP ({})", u.id),
                        detail: format!(
                            "connected ({} tools, {}ms, prefix={}__*)",
                            st.tools.len(),
                            st.latency_ms.unwrap_or(0),
                            u.effective_prefix()
                        ),
                        hint: None,
                    }),
                    Err(e) => items.push(CheckItem {
                        level: CheckLevel::Warn,
                        name: format!("Upstream MCP ({})", u.id),
                        detail: format!("unreachable: {}", e),
                        hint: Some(
                            "Start the upstream MCP server (e.g. `freefall mcp --http 127.0.0.1:8766`) or disable it in Web UI."
                                .to_string(),
                        ),
                    }),
                }
            }
            let _ = pool.shutdown_all_stdio().await;
        }
    }

    // 6. Optional remote public URL OAuth 2.1 & MCP endpoint verification
    if let Some(raw_url) = public_url {
        let base = raw_url.trim().trim_end_matches('/');
        let client = crate::state::shared_no_redirect_http_client();

        // 6a. Protected Resource Metadata
        let prm_url = format!("{}/.well-known/oauth-protected-resource", base);
        match client.get(&prm_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let json_body: serde_json::Value = resp.json().await.unwrap_or_default();
                let resource = json_body
                    .get("resource")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if resource.starts_with(base) {
                    items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: "OAuth Protected Resource Metadata".to_string(),
                        detail: format!("200 OK (resource={})", resource),
                        hint: None,
                    });
                } else {
                    items.push(CheckItem {
                        level: CheckLevel::Warn,
                        name: "OAuth Protected Resource Metadata".to_string(),
                        detail: format!(
                            "200 OK but resource='{}' does not match '{}'",
                            resource, base
                        ),
                        hint: Some(
                            "Ensure reverse proxy forwards Host and X-Forwarded-Proto=https."
                                .to_string(),
                        ),
                    });
                }
            }
            Ok(resp) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Protected Resource Metadata".to_string(),
                detail: format!("{} returned HTTP {}", prm_url, resp.status()),
                hint: Some(
                    "Ensure public reverse proxy routes /.well-known/* to mcp-server-box."
                        .to_string(),
                ),
            }),
            Err(e) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Protected Resource Metadata".to_string(),
                detail: format!("request to {} failed: {}", prm_url, e),
                hint: Some(
                    "Check tunnel/reverse-proxy connectivity and TLS certificate.".to_string(),
                ),
            }),
        }

        // 6b. Authorization Server Metadata
        let asm_url = format!("{}/.well-known/oauth-authorization-server", base);
        match client.get(&asm_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let json_body: serde_json::Value = resp.json().await.unwrap_or_default();
                let issuer = json_body
                    .get("issuer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if issuer == base {
                    items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: "OAuth Authorization Server Metadata".to_string(),
                        detail: format!("200 OK (issuer={})", issuer),
                        hint: None,
                    });
                } else {
                    items.push(CheckItem {
                        level: CheckLevel::Warn,
                        name: "OAuth Authorization Server Metadata".to_string(),
                        detail: format!("200 OK but issuer='{}' != '{}'", issuer, base),
                        hint: Some(
                            "Check X-Forwarded-Proto / CF-Visitor headers on your reverse proxy."
                                .to_string(),
                        ),
                    });
                }
            }
            Ok(resp) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Authorization Server Metadata".to_string(),
                detail: format!("{} returned HTTP {}", asm_url, resp.status()),
                hint: None,
            }),
            Err(e) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Authorization Server Metadata".to_string(),
                detail: format!("request to {} failed: {}", asm_url, e),
                hint: None,
            }),
        }

        // 6c. Unauthenticated /mcp -> 401 + WWW-Authenticate
        let mcp_url = format!("{}/mcp", base);
        match client.get(&mcp_url).send().await {
            Ok(resp) => {
                let status = resp.status();
                let www = resp
                    .headers()
                    .get(http::header::WWW_AUTHENTICATE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if status == reqwest::StatusCode::UNAUTHORIZED && www.contains("resource_metadata=")
                {
                    items.push(CheckItem {
                        level: CheckLevel::Pass,
                        name: "MCP Auth Challenge (/mcp)".to_string(),
                        detail: format!("401 Unauthorized with WWW-Authenticate ({})", www),
                        hint: None,
                    });
                } else {
                    items.push(CheckItem {
                        level: CheckLevel::Fail,
                        name: "MCP Auth Challenge (/mcp)".to_string(),
                        detail: format!("expected 401 with resource_metadata, got {} (WWW-Authenticate='{}')", status, www),
                        hint: Some("Ensure Cloudflare/Nginx does not strip WWW-Authenticate headers or intercept /mcp.".to_string()),
                    });
                }
            }
            Err(e) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "MCP Auth Challenge (/mcp)".to_string(),
                detail: format!("request to {} failed: {}", mcp_url, e),
                hint: None,
            }),
        }

        // 6d. Google/Gemini Custom Connector hostname-binding advisory
        let parsed_host = url::Url::parse(base)
            .ok()
            .and_then(|u| u.host_str().map(String::from))
            .unwrap_or_else(|| base.to_string());
        items.push(CheckItem {
            level: CheckLevel::Pass,
            name: "Google/Gemini Connector Hostname Binding".to_string(),
            detail: format!("public hostname='{}' (1 hostname <-> 1 OAuth connector)", parsed_host),
            hint: Some(
                "Do not register a second test connector on the same hostname (even on a different port) or Google will overwrite/revoke the shared OAuth link. For local Gemini Desktop without tunnels, use `mcp-server-box stdio --config <abs_config.toml>`."
                    .to_string(),
            ),
        });
    }

    // Fast file search index probe (Everything / Spotlight / walk fallback)
    let find_probe = crate::fast_find::probe_fast_find_backend().await;
    items.push(CheckItem {
        level: CheckLevel::Pass,
        name: "Fast File Search Index".to_string(),
        detail: format!("backend={} ({})", find_probe.backend, find_probe.detail),
        hint: if !find_probe.indexed && cfg!(target_os = "windows") {
            Some("Install Voidtools Everything (enable HTTP Server or add es.exe to PATH) for millisecond filename indexing.".to_string())
        } else {
            None
        },
    });

    Ok(DoctorReport { items })
}

/// Independent Local vs Public dual-track health status.
/// Public tunnel/proxy failures never degrade or mask local loopback MCP health.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DualTrackHealth {
    pub local_ok: bool,
    pub local_port: u16,
    pub local_status: String,
    pub public_mode: String,
    pub public_configured: bool,
    pub public_tunnel_connected: bool,
    pub public_discovery_ok: Option<bool>,
    pub public_status: String,
    pub checked_at: String,
}

/// Privacy-safe check item inside a sanitized diagnostics export.
/// Strictly omits raw logs, file paths, hostnames, IPs, credentials, commands, and tool payloads.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SanitizedCheckItem {
    pub code: String,
    pub level: String,
    pub passed: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SanitizedConfigSummary {
    pub schema_version: u32,
    pub security_mode: String,
    pub kill_switch_active: bool,
    pub workspace_count: usize,
    pub token_count: usize,
    pub active_token_count: usize,
    pub url_token_enabled_count: usize,
    pub basic_auth_enabled_count: usize,
    pub oauth_client_count: usize,
    pub upstream_count: usize,
    pub tool_group_count: usize,
    pub tunnel_mode: String,
    pub tunnel_protocol: String,
    pub mcp_tool_count: usize,
    pub mcp_schema_bytes: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SanitizedAuditSummary {
    pub window_hours: i64,
    pub total_calls: i64,
    pub error_calls: i64,
    pub blocked_calls: i64,
}

/// Zero-sensitive-data diagnostics snapshot safe to attach to GitHub Issues or share with support.
/// Excludes raw logs, local paths, public URLs/IPs, credentials, commands, and tool inputs/outputs.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SanitizedDiagnosticsBundle {
    pub schema_version: String,
    pub exported_at: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub privacy_notice: String,
    pub dual_health: DualTrackHealth,
    pub config_summary: SanitizedConfigSummary,
    pub checks: Vec<SanitizedCheckItem>,
    pub audit_summary_24h: SanitizedAuditSummary,
}

/// Probe local loopback health and optional public discovery health independently.
pub async fn probe_dual_track_health(
    cfg: &AppConfig,
    tunnel_running: bool,
    effective_public_url: Option<&str>,
) -> DualTrackHealth {
    let local_port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&cfg.server.bind);
    let mode = crate::config::normalize_tunnel_mode(&cfg.tunnel.mode).to_string();
    let checked_at = chrono::Utc::now().to_rfc3339();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .ok();

    let local_ok = if let Some(ref c) = client {
        let local_url = format!("http://127.0.0.1:{}/healthz", local_port);
        match c.get(&local_url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    } else {
        true
    };
    let local_status = if local_ok {
        "healthy".to_string()
    } else {
        "unreachable".to_string()
    };

    if mode == "local_only" {
        return DualTrackHealth {
            local_ok,
            local_port,
            local_status,
            public_mode: mode,
            public_configured: false,
            public_tunnel_connected: false,
            public_discovery_ok: None,
            public_status: "local_only".to_string(),
            checked_at,
        };
    }

    let pub_base = effective_public_url
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .map(|s| s.trim_end_matches('/'));

    let public_configured = pub_base.is_some();
    let public_tunnel_connected = if mode == "external" {
        public_configured
    } else {
        tunnel_running
    };

    let public_discovery_ok = match (pub_base, &client) {
        (Some(base), Some(c)) => {
            let prm_url = format!("{}/.well-known/oauth-protected-resource", base);
            match c.get(&prm_url).send().await {
                Ok(resp) => Some(resp.status().is_success()),
                Err(_) => Some(false),
            }
        }
        _ => None,
    };

    let public_status = if !public_configured {
        if mode == "external" {
            "external_url_missing".to_string()
        } else if tunnel_running {
            "tunnel_starting".to_string()
        } else {
            "stopped".to_string()
        }
    } else if public_discovery_ok == Some(true) {
        "healthy".to_string()
    } else if public_tunnel_connected {
        "discovery_unreachable".to_string()
    } else {
        "offline".to_string()
    };

    DualTrackHealth {
        local_ok,
        local_port,
        local_status,
        public_mode: mode,
        public_configured,
        public_tunnel_connected,
        public_discovery_ok,
        public_status,
        checked_at,
    }
}

/// Build a strictly sanitized diagnostics bundle from live config, dual-track health, and aggregate counts.
pub fn build_sanitized_diagnostics_bundle(
    cfg: &AppConfig,
    dual_health: DualTrackHealth,
    audit_total_24h: i64,
    audit_errors_24h: i64,
    audit_blocked_24h: i64,
) -> SanitizedDiagnosticsBundle {
    let tools = all_tool_definitions();
    let mcp_schema_bytes = serde_json::to_vec(&tools).map(|b| b.len()).unwrap_or(0);
    let schema_valid = tools
        .iter()
        .all(|t| validate_gemini_schema(t.name.as_ref(), &t.input_schema).is_ok());
    let active_tokens = cfg
        .tokens
        .iter()
        .filter(|t| !t.revoked && t.expires_at.map(|e| e > chrono::Utc::now()).unwrap_or(true))
        .count();
    let url_token_enabled_count = cfg
        .tokens
        .iter()
        .filter(|t| !t.revoked && t.allow_url_token)
        .count();
    let basic_auth_enabled_count = cfg
        .tokens
        .iter()
        .filter(|t| !t.revoked && t.allow_basic_auth)
        .count();

    let mut checks = vec![
        SanitizedCheckItem {
            code: "local_healthz".to_string(),
            level: if dual_health.local_ok { "pass" } else { "fail" }.to_string(),
            passed: dual_health.local_ok,
        },
        SanitizedCheckItem {
            code: "workspaces_configured".to_string(),
            level: if !cfg.workspaces.is_empty() {
                "pass"
            } else {
                "warn"
            }
            .to_string(),
            passed: !cfg.workspaces.is_empty(),
        },
        SanitizedCheckItem {
            code: "active_tokens_present".to_string(),
            level: if active_tokens > 0 { "pass" } else { "warn" }.to_string(),
            passed: active_tokens > 0,
        },
        SanitizedCheckItem {
            code: "mcp_schema_valid".to_string(),
            level: if schema_valid { "pass" } else { "fail" }.to_string(),
            passed: schema_valid,
        },
        SanitizedCheckItem {
            code: "kill_switch_clear".to_string(),
            level: if !cfg.security.kill_switch {
                "pass"
            } else {
                "warn"
            }
            .to_string(),
            passed: !cfg.security.kill_switch,
        },
    ];
    if dual_health.public_mode != "local_only" {
        let pub_ok = dual_health.public_discovery_ok == Some(true);
        checks.push(SanitizedCheckItem {
            code: "public_discovery".to_string(),
            level: if pub_ok { "pass" } else { "warn" }.to_string(),
            passed: pub_ok,
        });
    }

    SanitizedDiagnosticsBundle {
        schema_version: "1.0".to_string(),
        exported_at: chrono::Utc::now().to_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        privacy_notice: "Excludes raw logs, local paths, public URLs/IPs, credentials, commands, and tool inputs/outputs.".to_string(),
        dual_health,
        config_summary: SanitizedConfigSummary {
            schema_version: cfg.schema_version,
            security_mode: format!("{:?}", cfg.security.mode).to_ascii_lowercase(),
            kill_switch_active: cfg.security.kill_switch,
            workspace_count: cfg.workspaces.len(),
            token_count: cfg.tokens.len(),
            active_token_count: active_tokens,
            url_token_enabled_count,
            basic_auth_enabled_count,
            oauth_client_count: cfg.oauth_clients.len(),
            upstream_count: cfg.upstreams.len(),
            tool_group_count: cfg.tool_groups.len(),
            tunnel_mode: crate::config::normalize_tunnel_mode(&cfg.tunnel.mode).to_string(),
            tunnel_protocol: crate::tunnel::normalize_tunnel_protocol(&cfg.tunnel.protocol).to_string(),
            mcp_tool_count: tools.len(),
            mcp_schema_bytes,
        },
        checks,
        audit_summary_24h: SanitizedAuditSummary {
            window_hours: 24,
            total_calls: audit_total_24h,
            error_calls: audit_errors_24h,
            blocked_calls: audit_blocked_24h,
        },
    }
}

#[cfg(test)]
mod sanitized_diagnostics_tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn diagnostics_export_contains_zero_sensitive_data() {
        let secret_token = "mcp_live_super_secret_token_999999";
        let secret_path = PathBuf::from("/Users/alice/private-secret-repo");
        let mut cfg = AppConfig::new_default("AdminPass#1234", secret_token, &secret_path);
        cfg.tunnel.mode = "external".to_string();
        cfg.tunnel.external_public_url = "https://secret-home.example.org".to_string();
        cfg.tokens[0].allow_url_token = true;

        let health = DualTrackHealth {
            local_ok: true,
            local_port: 8787,
            local_status: "healthy".to_string(),
            public_mode: "external".to_string(),
            public_configured: true,
            public_tunnel_connected: true,
            public_discovery_ok: Some(true),
            public_status: "healthy".to_string(),
            checked_at: "2026-12-22T00:00:00Z".to_string(),
        };

        let bundle = build_sanitized_diagnostics_bundle(&cfg, health, 42, 2, 1);
        let serialized = serde_json::to_string_pretty(&bundle).unwrap();

        assert!(!serialized.contains(secret_token));
        assert!(!serialized.contains("private-secret-repo"));
        assert!(!serialized.contains("secret-home.example.org"));
        assert!(!serialized.contains("AdminPass"));
        assert_eq!(bundle.config_summary.url_token_enabled_count, 1);
        assert_eq!(bundle.config_summary.basic_auth_enabled_count, 0);
        assert_eq!(bundle.config_summary.tunnel_mode, "external");
    }
}
