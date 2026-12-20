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
        println!(" mcp-server-box v{} doctor report", env!("CARGO_PKG_VERSION"));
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
                    hint: Some("Check TOML syntax or compare against config.example.toml.".to_string()),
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
                        hint: Some("Update the path in Web UI -> Workspaces or config.toml.".to_string()),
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
                    detail: format!("{} is available (server not currently running)", cfg.server.bind),
                    hint: None,
                });
            }
            Err(e) => {
                items.push(CheckItem {
                    level: CheckLevel::Warn,
                    name: "Bind port".to_string(),
                    detail: format!("{} is currently in use ({})", cfg.server.bind, e),
                    hint: Some("If mcp-server-box is already running on this port, this is expected.".to_string()),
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
    } else if total_schema_bytes > 64 * 1024 {
        items.push(CheckItem {
            level: CheckLevel::Warn,
            name: "MCP Tool Schemas".to_string(),
            detail: format!(
                "{} tools valid, total payload {:.1} KB (> 64 KB)",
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
                hint: Some("Review Desktop Policy settings in the Web UI Tools/Policies page.".to_string()),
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
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;

        // 6a. Protected Resource Metadata
        let prm_url = format!("{}/.well-known/oauth-protected-resource", base);
        match client.get(&prm_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let json_body: serde_json::Value = resp.json().await.unwrap_or_default();
                let resource = json_body.get("resource").and_then(|v| v.as_str()).unwrap_or("");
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
                        detail: format!("200 OK but resource='{}' does not match '{}'", resource, base),
                        hint: Some("Ensure reverse proxy forwards Host and X-Forwarded-Proto=https.".to_string()),
                    });
                }
            }
            Ok(resp) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Protected Resource Metadata".to_string(),
                detail: format!("{} returned HTTP {}", prm_url, resp.status()),
                hint: Some("Ensure public reverse proxy routes /.well-known/* to mcp-server-box.".to_string()),
            }),
            Err(e) => items.push(CheckItem {
                level: CheckLevel::Fail,
                name: "OAuth Protected Resource Metadata".to_string(),
                detail: format!("request to {} failed: {}", prm_url, e),
                hint: Some("Check tunnel/reverse-proxy connectivity and TLS certificate.".to_string()),
            }),
        }

        // 6b. Authorization Server Metadata
        let asm_url = format!("{}/.well-known/oauth-authorization-server", base);
        match client.get(&asm_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let json_body: serde_json::Value = resp.json().await.unwrap_or_default();
                let issuer = json_body.get("issuer").and_then(|v| v.as_str()).unwrap_or("");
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
                        hint: Some("Check X-Forwarded-Proto / CF-Visitor headers on your reverse proxy.".to_string()),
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
                if status == reqwest::StatusCode::UNAUTHORIZED && www.contains("resource_metadata=") {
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
