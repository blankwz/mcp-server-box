use super::{arg_bool, arg_str, arg_u64, workspace_arg};
use crate::security::{
    check_dangerous_command, check_workspace_access, format_bounded_output, is_process_elevated,
    mask_env_value, resolve_workspace_path, strip_ansi_codes, validate_command_with_context,
    validate_local_probe_url, AuthenticatedClient,
};
use crate::state::AppState;
use crate::term_pool::is_term_builtin_command;
use anyhow::{anyhow, bail, Result};
use rmcp::model::JsonObject;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Disks, ProcessesToUpdate, System};

async fn probe_version(cmd: &str, args: &[&str]) -> Option<String> {
    let out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new(cmd)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    text.lines().next().map(|l| l.trim().to_string())
}

pub(super) async fn tool_env_runtime() -> Result<String> {
    let probes = [
        ("python3", &["--version"][..]),
        ("python", &["--version"][..]),
        ("node", &["--version"][..]),
        ("npm", &["--version"][..]),
        ("go", &["version"][..]),
        ("rustc", &["--version"][..]),
        ("cargo", &["--version"][..]),
        ("docker", &["--version"][..]),
        ("git", &["--version"][..]),
    ];
    let mut results = serde_json::Map::new();
    for (name, args) in probes {
        let ver = probe_version(name, args).await;
        results.insert(
            name.to_string(),
            ver.map(Value::String).unwrap_or(Value::Null),
        );
    }
    Ok(serde_json::to_string_pretty(&Value::Object(results))?)
}

pub(super) fn tool_env_vars(args: &JsonObject) -> Result<String> {
    let prefix = arg_str(args, "prefix").map(|s| s.to_ascii_uppercase());
    let mut vars_map = std::collections::BTreeMap::new();
    for (k, v) in std::env::vars() {
        let matched = prefix
            .as_ref()
            .map(|p| k.to_ascii_uppercase().starts_with(p))
            .unwrap_or(true);
        if matched {
            let masked = mask_env_value(&k, &v);
            vars_map.insert(k, masked);
        }
    }
    Ok(serde_json::to_string_pretty(&json!({
        "prefix": prefix.unwrap_or_default(),
        "count": vars_map.len(),
        "vars": vars_map
    }))?)
}

pub(super) async fn tool_env_ports() -> Result<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = tokio::process::Command::new("ss")
            .args(["-tulnp"])
            .output()
            .await
        {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }
        // Fallback: parse /proc/net/tcp & /proc/net/tcp6 directly (no external binary required)
        let mut lines = vec!["PROTO  LOCAL_ADDRESS".to_string()];
        for (proto, file) in [("tcp", "/proc/net/tcp"), ("tcp6", "/proc/net/tcp6")] {
            if let Ok(content) = std::fs::read_to_string(file) {
                for line in content.lines().skip(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 4 && cols[3] == "0A" {
                        // 0A = TCP_LISTEN
                        if let Some((ip_hex, port_hex)) = cols[1].split_once(':') {
                            if let Ok(port) = u16::from_str_radix(port_hex, 16) {
                                lines.push(format!("{:<6} {}:{}", proto, ip_hex, port));
                            }
                        }
                    }
                }
            }
        }
        Ok(lines.join("\n"))
    }
    #[cfg(target_os = "windows")]
    {
        let out = tokio::process::Command::new("netstat")
            .args(["-ano"])
            .output()
            .await?;
        let text = String::from_utf8_lossy(&out.stdout);
        let filtered: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("LISTENING") || l.contains("Proto"))
            .collect();
        Ok(filtered.join("\n"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let out = tokio::process::Command::new("lsof")
            .args(["-iTCP", "-sTCP:LISTEN", "-P", "-n"])
            .output()
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

pub(super) async fn tool_policy_self_inspect(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
) -> Result<String> {
    let cfg = state.config.read().await;
    let policy = cfg.get_policy(&client.policy_id);
    let is_elevated = is_process_elevated();
    let is_oauth = client.token_name.starts_with("oauth:");
    let display_name = client
        .token_name
        .strip_prefix("oauth:")
        .unwrap_or(&client.token_name);
    let info = json!({
        "token_name": display_name,
        "auth_type": if is_oauth { "oauth" } else { "token" },
        "security_mode": format!("{:?}", cfg.security.mode),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "is_elevated": is_elevated,
        "elevation_note": if is_elevated {
            "Current mcp-server-box process is running with elevated administrator/root privileges."
        } else {
            "Current mcp-server-box process is running with standard user privileges (recommended default). Operations requiring admin/UAC (such as stopping protected Windows services) will fail unless elevated."
        },
        "allowed_workspaces": client.allowed_workspaces,
        "policy": policy.map(|p| json!({
            "id": p.id,
            "name": p.name,
            "level": p.level,
            "shell_whitelist": p.shell_whitelist,
            "proc_whitelist": p.proc_whitelist,
            "allowed_apps": p.allowed_apps.iter().map(|a| json!({
                "alias": a.alias,
                "description": a.description,
            })).collect::<Vec<_>>(),
            "allowed_services": p.allowed_services,
            "desktop_max_mode": format!("{:?}", p.desktop_policy.max_mode),
        })),
        "remote_oneshot_approval_enabled": cfg.security.approval.allow_oneshot_whitelist_override,
        "web_ui_config_hint": "Web UI -> 权限方案 -> 选择对应策略 -> 运行命令与程序（修改 Shell/后台进程/受控应用与服务白名单）",
    });
    Ok(serde_json::to_string_pretty(&info)?)
}

pub(super) fn tool_sys_overview() -> Result<String> {
    let (cpu_count, cpu_usage, total_mem, used_mem, total_swap, used_swap) =
        crate::state::refresh_fast_cpu_and_memory();
    let disks = Disks::new_with_refreshed_list();
    let disk_list: Vec<Value> = disks
        .list()
        .iter()
        .map(|d| {
            json!({
                "name": d.name().to_string_lossy(),
                "mount_point": d.mount_point().to_string_lossy(),
                "total_gb": format!("{:.2}", d.total_space() as f64 / 1e9),
                "available_gb": format!("{:.2}", d.available_space() as f64 / 1e9),
            })
        })
        .collect();

    let overview = json!({
        "os": System::long_os_version(),
        "kernel": System::kernel_version(),
        "hostname": System::host_name(),
        "is_elevated": is_process_elevated(),
        "uptime_secs": System::uptime(),
        "cpu_count": cpu_count,
        "global_cpu_usage_pct": format!("{:.1}", cpu_usage),
        "memory_total_mb": total_mem / (1024 * 1024),
        "memory_used_mb": used_mem / (1024 * 1024),
        "swap_total_mb": total_swap / (1024 * 1024),
        "swap_used_mb": used_swap / (1024 * 1024),
        "disks": disk_list,
    });
    Ok(serde_json::to_string_pretty(&overview)?)
}

pub(super) fn tool_sys_processes(args: &JsonObject) -> Result<String> {
    let sort_by = arg_str(args, "sort_by").unwrap_or("cpu");
    let filter = arg_str(args, "filter").map(|s| s.to_ascii_lowercase());
    let include_path = args
        .get("include_path")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let limit = arg_u64(args, "limit").unwrap_or(30).clamp(1, 200) as usize;

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut procs: Vec<(u32, u32, String, f32, u64, String)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            let exe_path = p
                .exe()
                .map(|path| crate::config::normalize_display_path(&path.to_string_lossy()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".to_string());
            (
                pid.as_u32(),
                p.parent().map(|pp| pp.as_u32()).unwrap_or(0),
                p.name().to_string_lossy().to_string(),
                p.cpu_usage(),
                p.memory() / 1024, // KB
                exe_path,
            )
        })
        .filter(|(_, _, name, _, _, exe_path)| {
            filter
                .as_ref()
                .map(|f| {
                    name.to_ascii_lowercase().contains(f)
                        || exe_path.to_ascii_lowercase().contains(f)
                })
                .unwrap_or(true)
        })
        .collect();

    match sort_by {
        "memory" => procs.sort_by_key(|p| std::cmp::Reverse(p.4)),
        "pid" => procs.sort_by_key(|p| p.0),
        _ => procs.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal)),
    }

    procs.truncate(limit);
    let mut out = if include_path {
        format!(
            "{:>8}  {:>8}  {:>7}  {:>10}  {:<28}  {}\n",
            "PID", "PPID", "CPU%", "MEM(KB)", "NAME", "EXE_PATH"
        )
    } else {
        format!(
            "{:>8}  {:>8}  {:>7}  {:>10}  {}\n",
            "PID", "PPID", "CPU%", "MEM(KB)", "NAME"
        )
    };
    for (pid, ppid, name, cpu, mem, exe_path) in procs {
        if include_path {
            out.push_str(&format!(
                "{:>8}  {:>8}  {:>6.1}%  {:>10}  {:<28}  {}\n",
                pid, ppid, cpu, mem, name, exe_path
            ));
        } else {
            out.push_str(&format!(
                "{:>8}  {:>8}  {:>6.1}%  {:>10}  {}\n",
                pid, ppid, cpu, mem, name
            ));
        }
    }
    Ok(out)
}

pub(super) async fn tool_sys_log_tail(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let rel = arg_str(args, "path").ok_or_else(|| anyhow!("missing required parameter 'path'"))?;
    let max_lines = arg_u64(args, "lines").unwrap_or(100).clamp(1, 500) as usize;
    let keyword = arg_str(args, "keyword").map(|s| s.to_ascii_lowercase());

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, rel, false)?
    };
    let content = tokio::fs::read_to_string(&resolved.abs_path).await?;
    let filtered: Vec<&str> = content
        .lines()
        .filter(|l| {
            keyword
                .as_ref()
                .map(|k| l.to_ascii_lowercase().contains(k))
                .unwrap_or(true)
        })
        .collect();

    let start = filtered.len().saturating_sub(max_lines);
    Ok(filtered[start..].join("\n"))
}

pub(super) async fn tool_local_http_probe(args: &JsonObject) -> Result<String> {
    let raw_url =
        arg_str(args, "url").ok_or_else(|| anyhow!("missing required parameter 'url'"))?;
    let url = validate_local_probe_url(raw_url)?;
    let method_str = arg_str(args, "method")
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method_str.as_bytes())
        .map_err(|_| anyhow!("invalid HTTP method '{}'", method_str))?;
    let timeout_secs = arg_u64(args, "timeout_secs").unwrap_or(10).clamp(1, 30);

    let client = crate::state::shared_loopback_http_client();

    let mut req = client
        .request(method, url)
        .timeout(Duration::from_secs(timeout_secs));
    match args.get("headers") {
        Some(Value::Object(hdrs)) => {
            for (k, v) in hdrs {
                if let Some(vs) = v.as_str() {
                    req = req.header(k, vs);
                }
            }
        }
        Some(Value::String(raw_hdrs)) if !raw_hdrs.trim().is_empty() => {
            if let Ok(Value::Object(hdrs)) = serde_json::from_str::<Value>(raw_hdrs) {
                for (k, v) in hdrs {
                    if let Some(vs) = v.as_str() {
                        req = req.header(k, vs);
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(body) = arg_str(args, "body") {
        req = req.body(body.to_string());
    }

    let mut resp = req.send().await?;
    let status = resp.status();
    let headers: HashMap<String, String> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    // Stream response body with a strict 512 KiB cap to prevent OOM on large/infinite endpoints
    const MAX_PROBE_BYTES: usize = 512 * 1024;
    let mut buf = Vec::new();
    let mut truncated = false;
    while let Ok(Some(chunk)) = resp.chunk().await {
        let remaining = MAX_PROBE_BYTES.saturating_sub(buf.len());
        if chunk.len() > remaining {
            buf.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    let mut body_text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        body_text.push_str("\n... [truncated at 512 KiB]");
    }

    let summary = json!({
        "status": status.as_u16(),
        "reason": status.canonical_reason().unwrap_or(""),
        "headers": headers,
        "body": body_text,
    });
    Ok(serde_json::to_string_pretty(&summary)?)
}

pub(super) async fn tool_net_probe(args: &JsonObject) -> Result<String> {
    let host = arg_str(args, "host")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'host'"))?
        .to_string();
    let dns_lookup = arg_bool(args, "dns_lookup").unwrap_or(true);
    let timeout_ms = arg_u64(args, "timeout_ms")
        .unwrap_or(3000)
        .clamp(200, 10_000);
    let ports: Vec<u16> = args
        .get("ports")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.as_u64().and_then(|n| u16::try_from(n).ok()))
                .filter(|&p| p > 0)
                .take(20)
                .collect()
        })
        .unwrap_or_default();

    let dns_start = std::time::Instant::now();
    let mut resolved_ips: Vec<String> = Vec::new();
    let mut dns_error: Option<String> = None;
    if dns_lookup {
        let probe_port = ports.first().copied().unwrap_or(80);
        match tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            tokio::net::lookup_host((host.as_str(), probe_port)),
        )
        .await
        {
            Ok(Ok(addrs)) => {
                for sa in addrs {
                    let ip = sa.ip().to_string();
                    if !resolved_ips.contains(&ip) {
                        resolved_ips.push(ip);
                    }
                }
            }
            Ok(Err(e)) => dns_error = Some(e.to_string()),
            Err(_) => dns_error = Some(format!("DNS lookup timed out after {}ms", timeout_ms)),
        }
    }
    let dns_ms = dns_start.elapsed().as_millis() as u64;

    let mut handles = Vec::with_capacity(ports.len());
    for port in ports {
        let h = host.clone();
        handles.push(tokio::spawn(async move {
            let started = std::time::Instant::now();
            let res = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                tokio::net::TcpStream::connect((h.as_str(), port)),
            )
            .await;
            let latency_ms = started.elapsed().as_millis() as u64;
            match res {
                Ok(Ok(_stream)) => json!({
                    "port": port,
                    "status": "open",
                    "latency_ms": latency_ms
                }),
                Ok(Err(e)) => {
                    let kind = match e.kind() {
                        std::io::ErrorKind::ConnectionRefused => "refused",
                        std::io::ErrorKind::TimedOut => "timeout",
                        _ => "unreachable",
                    };
                    json!({
                        "port": port,
                        "status": kind,
                        "latency_ms": latency_ms,
                        "error": e.to_string()
                    })
                }
                Err(_) => json!({
                    "port": port,
                    "status": "timeout",
                    "latency_ms": latency_ms
                }),
            }
        }));
    }

    let mut port_results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            port_results.push(item);
        }
    }

    Ok(serde_json::to_string_pretty(&json!({
        "host": host,
        "dns": {
            "resolved_ips": resolved_ips,
            "latency_ms": dns_ms,
            "error": dns_error
        },
        "ports": port_results
    }))?)
}

pub const MAX_SMART_HOLD_SECS: u64 = 120;

/// Resolve effective Smart Hold seconds for `shell_exec`:
/// - Uses `config_default` (clamped 1..=120, default 45s) when caller omits `timeout_secs`.
/// - When caller explicitly passes `timeout_secs` (e.g. 90 or 120), clamps to 1..=120.
pub fn resolve_shell_hold_secs(requested: Option<u64>, config_default: u64) -> u64 {
    let default_hold = config_default.clamp(1, MAX_SMART_HOLD_SECS);
    requested
        .unwrap_or(default_hold)
        .clamp(1, MAX_SMART_HOLD_SECS)
}

/// Resolve effective server-side long-poll wait seconds for `proc_logs` (0..=120).
pub fn resolve_proc_wait_secs(requested: Option<u64>) -> u64 {
    requested.unwrap_or(0).min(MAX_SMART_HOLD_SECS)
}

pub(super) async fn tool_shell_exec(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let ws = workspace_arg(args);
    let command =
        arg_str(args, "command").ok_or_else(|| anyhow!("missing required parameter 'command'"))?;
    let explicit_args: Option<Vec<String>> =
        args.get("args").and_then(|v| v.as_array()).map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(String::from))
                .collect()
        });
    let ask_oneshot = args
        .get("request_oneshot_approval")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let check_line = match &explicit_args {
        Some(a) if !a.is_empty() => format!("{} {}", command, a.join(" ")),
        _ => command.to_string(),
    };

    let (resolved, hold_secs, needs_oneshot_approval) = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        // Built-in + custom dangerous command denylist can NEVER be bypassed, even by one-shot approval.
        check_dangerous_command(&check_line, &cfg.security.blocked_command_patterns)?;

        let wl_res = validate_command_with_context(
            &check_line,
            &policy.shell_whitelist,
            &cfg.security.blocked_command_patterns,
            Some(&policy.id),
            Some(&policy.name),
            "Shell 命令白名单 (shell_whitelist)",
        );
        let oneshot_ctx = match wl_res {
            Ok(()) => None,
            Err(wl_err) => {
                let approval_cfg = cfg.security.approval.clone();
                if approval_cfg.allow_oneshot_whitelist_override
                    && (ask_oneshot || approval_cfg.enabled)
                {
                    Some((
                        approval_cfg,
                        format!(
                            "命令 '{}' 不在策略 '{}' 白名单内，申请远程一次性放行",
                            command.trim(),
                            policy.name
                        ),
                    ))
                } else if approval_cfg.allow_oneshot_whitelist_override {
                    bail!(
                        "{} Or pass request_oneshot_approval=true to request a one-time remote approval via IM (/approve <id>) or Web UI.",
                        wl_err
                    );
                } else {
                    return Err(wl_err);
                }
            }
        };

        let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
        crate::security::check_script_file_safety(
            &resolved.abs_path,
            command,
            explicit_args.as_deref(),
        )?;
        let hold =
            resolve_shell_hold_secs(arg_u64(args, "timeout_secs"), cfg.security.smart_hold_secs);
        (resolved, hold, oneshot_ctx)
    };

    if let Some((approval_cfg, reason)) = needs_oneshot_approval {
        let state_for_im = Arc::clone(state);
        state
            .approvals
            .request_approval_with_hook(
                &approval_cfg,
                &client.token_name,
                &client.client_ip,
                &resolved.workspace_name,
                "shell_exec (one-shot whitelist override)",
                &check_line,
                &reason,
                move |view, timeout_secs| {
                    crate::ask_user::spawn_approval_im_broadcast(state_for_im, view, timeout_secs);
                },
            )
            .await
            .map_err(|e| anyhow!(e))?;
    }

    // Start via ProcessPool; when `args` array is provided, spawn executable directly (no PowerShell comma splitting!)
    let started_at = chrono::Utc::now();
    let sandbox_cfg = state.config.read().await.security.sandbox.clone();
    let proxy_addr = state.sandbox_proxy.listen_addr();
    let profile_dir = state.sandbox_profiles_dir();
    let use_sandbox = sandbox_cfg.apply_to_shell
        && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some());
    let sandbox_ctx = if use_sandbox {
        Some(crate::sandbox::SandboxExecContext {
            cfg: &sandbox_cfg,
            mode_override: None,
            profile_dir: &profile_dir,
            workspace_root: Some(&resolved.abs_path),
            writable: true,
            extra_allowed_domains: &[],
            proxy_addr,
        })
    } else {
        None
    };

    let info = if let Some(argv) = &explicit_args {
        state
            .proc_pool
            .start_process_direct_sandboxed(
                resolved.workspace_name,
                &resolved.abs_path,
                command.trim(),
                argv,
                sandbox_ctx.as_ref(),
            )
            .await?
    } else {
        // Parse into (program, argv) and spawn directly without powershell/sh shell evaluation
        // so shell subexpressions like PowerShell `(.('Remo'+'ve-Item'))` can never execute.
        let (program, parsed_args) = crate::proc_pool::split_command_argv(command)?;
        state
            .proc_pool
            .start_process_direct_sandboxed(
                resolved.workspace_name,
                &resolved.abs_path,
                &program,
                &parsed_args,
                sandbox_ctx.as_ref(),
            )
            .await?
    };

    let (latest, mut raw_logs) = state
        .proc_pool
        .wait_for_logs(&info.id, 2000, hold_secs)
        .await?;
    if sandbox_cfg.structured_violation_feedback {
        if let Some(v) = state.sandbox_proxy.format_violations_since(started_at) {
            raw_logs.push_str("\n--- SANDBOX VIOLATIONS ---\n");
            raw_logs.push_str(&v);
        }
    }
    let bounded = format_bounded_output(
        &raw_logs,
        SMART_OUTPUT_BYTES,
        &state.logs_dir(),
        "shell_exec",
    );

    if latest.status == "running" {
        Ok(format!(
            "status: running (exceeded {}s Smart Hold; auto-promoted to background managed process)\nprocess_id: {}\npid: {:?}\nhint: Call proc_logs(proc_id=\"{}\", wait_secs=60) to keep waiting for completion (max wait_secs=120).\n---\n{}",
            hold_secs, latest.id, latest.pid, latest.id, bounded
        ))
    } else {
        Ok(format!(
            "status: {}\nexit_code: {}\nprocess_id: {}\n---\n{}",
            latest.status,
            latest.exit_code.unwrap_or(-1),
            latest.id,
            bounded
        ))
    }
}

pub(super) async fn tool_run_checks(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const MAX_CHECKS: usize = 10;
    const PER_FAIL_LOG_BYTES: usize = 6 * 1024;

    let default_ws = workspace_arg(args);
    let checks_val = args
        .get("checks")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing required array parameter 'checks'"))?;
    if checks_val.is_empty() {
        bail!("'checks' must contain at least 1 check");
    }
    if checks_val.len() > MAX_CHECKS {
        bail!(
            "BATCH_LIMIT_EXCEEDED: 'checks' supports at most {} checks per call (got {})",
            MAX_CHECKS,
            checks_val.len()
        );
    }

    let fail_tail_lines = arg_u64(args, "fail_tail_lines")
        .unwrap_or(80)
        .clamp(10, 400) as usize;

    struct CheckSpec {
        idx: usize,
        name: String,
        command: String,
        explicit_args: Option<Vec<String>>,
        resolved: crate::security::ResolvedPath,
    }

    let (specs, budget_secs, sandbox_cfg) = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;

        let mut parsed = Vec::with_capacity(checks_val.len());
        for (idx, item) in checks_val.iter().enumerate() {
            let Some(obj) = item.as_object() else {
                bail!("checks[{}] must be an object", idx);
            };
            let command = obj
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("checks[{}] missing required 'command'", idx))?
                .to_string();
            let explicit_args: Option<Vec<String>> = obj
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                });
            let name = obj
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("check_{}", idx + 1));
            let item_ws = obj
                .get("workspace")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(default_ws);

            let base_ws = item_ws.split_once('@').map(|(b, _)| b).unwrap_or(item_ws);
            let canonical_ws = cfg
                .find_workspace(base_ws)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| base_ws.to_string());
            check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;

            let check_line = match &explicit_args {
                Some(a) if !a.is_empty() => format!("{} {}", command, a.join(" ")),
                _ => command.clone(),
            };
            check_dangerous_command(&check_line, &cfg.security.blocked_command_patterns)?;
            validate_command_with_context(
                &check_line,
                &policy.shell_whitelist,
                &cfg.security.blocked_command_patterns,
                Some(&policy.id),
                Some(&policy.name),
                "Shell 命令白名单 (shell_whitelist)",
            )?;

            let resolved = resolve_workspace_path(&cfg, item_ws, ".", false)?;
            crate::security::check_script_file_safety(
                &resolved.abs_path,
                &command,
                explicit_args.as_deref(),
            )?;

            parsed.push(CheckSpec {
                idx,
                name,
                command,
                explicit_args,
                resolved,
            });
        }

        let budget =
            resolve_shell_hold_secs(arg_u64(args, "timeout_secs"), cfg.security.smart_hold_secs);
        (parsed, budget, cfg.security.sandbox.clone())
    };

    let overall_start = std::time::Instant::now();
    let deadline = overall_start + Duration::from_secs(budget_secs);
    let proxy_addr = state.sandbox_proxy.listen_addr();
    let profile_dir = state.sandbox_profiles_dir();
    let use_sandbox = sandbox_cfg.apply_to_shell
        && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some());

    struct CheckOutcome {
        idx: usize,
        name: String,
        status: String,
        exit_code: Option<i32>,
        proc_id: String,
        elapsed_ms: u64,
        tail_log: String,
    }

    let mut handles = Vec::with_capacity(specs.len());
    for spec in specs {
        let state_cl = Arc::clone(state);
        let sandbox_cfg_cl = sandbox_cfg.clone();
        let profile_dir_cl = profile_dir.clone();
        handles.push(tokio::spawn(async move {
            let started = std::time::Instant::now();
            let sandbox_ctx = if use_sandbox {
                Some(crate::sandbox::SandboxExecContext {
                    cfg: &sandbox_cfg_cl,
                    mode_override: None,
                    profile_dir: &profile_dir_cl,
                    workspace_root: Some(&spec.resolved.abs_path),
                    writable: true,
                    extra_allowed_domains: &[],
                    proxy_addr,
                })
            } else {
                None
            };

            let start_res = if let Some(argv) = &spec.explicit_args {
                state_cl
                    .proc_pool
                    .start_process_direct_sandboxed(
                        spec.resolved.workspace_name.clone(),
                        &spec.resolved.abs_path,
                        spec.command.trim(),
                        argv,
                        sandbox_ctx.as_ref(),
                    )
                    .await
            } else {
                match crate::proc_pool::split_command_argv(&spec.command) {
                    Ok((program, parsed_args)) => {
                        state_cl
                            .proc_pool
                            .start_process_direct_sandboxed(
                                spec.resolved.workspace_name.clone(),
                                &spec.resolved.abs_path,
                                &program,
                                &parsed_args,
                                sandbox_ctx.as_ref(),
                            )
                            .await
                    }
                    Err(e) => Err(e),
                }
            };

            let info = match start_res {
                Ok(i) => i,
                Err(e) => {
                    return CheckOutcome {
                        idx: spec.idx,
                        name: spec.name,
                        status: "error".to_string(),
                        exit_code: Some(-1),
                        proc_id: String::new(),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        tail_log: e.to_string(),
                    };
                }
            };

            let remaining_secs = deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_secs()
                .max(1);
            let wait_res = state_cl
                .proc_pool
                .wait_for_logs(&info.id, 1000, remaining_secs)
                .await;
            let elapsed_ms = started.elapsed().as_millis() as u64;

            match wait_res {
                Ok((latest, raw_logs)) => {
                    let clean = strip_ansi_codes(&raw_logs);
                    let all_lines: Vec<&str> = clean.lines().collect();
                    let start = all_lines.len().saturating_sub(fail_tail_lines);
                    let mut tail = all_lines[start..].join("\n");
                    if tail.len() > PER_FAIL_LOG_BYTES {
                        let mut cut = tail.len() - PER_FAIL_LOG_BYTES;
                        while cut < tail.len() && !tail.is_char_boundary(cut) {
                            cut += 1;
                        }
                        tail = format!("... [earlier output truncated]\n{}", &tail[cut..]);
                    }
                    CheckOutcome {
                        idx: spec.idx,
                        name: spec.name,
                        status: latest.status,
                        exit_code: latest.exit_code,
                        proc_id: latest.id,
                        elapsed_ms,
                        tail_log: tail,
                    }
                }
                Err(e) => CheckOutcome {
                    idx: spec.idx,
                    name: spec.name,
                    status: "error".to_string(),
                    exit_code: Some(-1),
                    proc_id: info.id,
                    elapsed_ms,
                    tail_log: e.to_string(),
                },
            }
        }));
    }

    let mut outcomes = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            outcomes.push(item);
        }
    }
    outcomes.sort_by_key(|o| o.idx);

    let total = outcomes.len();
    let passed = outcomes
        .iter()
        .filter(|o| o.status != "running" && o.exit_code == Some(0))
        .count();
    let timed_out = outcomes.iter().filter(|o| o.status == "running").count();
    let failed = total.saturating_sub(passed + timed_out);

    let mut out = format!(
        "Checks: {}/{} passed, {} failed, {} running (elapsed {}ms, budget {}s)\n",
        passed,
        total,
        failed,
        timed_out,
        overall_start.elapsed().as_millis(),
        budget_secs
    );

    for o in &outcomes {
        if o.status != "running" && o.exit_code == Some(0) {
            out.push_str(&format!("- [PASS] {} ({}ms)\n", o.name, o.elapsed_ms));
        } else if o.status == "running" {
            out.push_str(&format!(
                "- [RUNNING] {} (proc_id={}, elapsed {}ms; call proc_logs or proc_stop)\n",
                o.name, o.proc_id, o.elapsed_ms
            ));
            if !o.tail_log.trim().is_empty() {
                out.push_str("  ---\n");
                for line in o.tail_log.lines() {
                    out.push_str("  ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
        } else {
            out.push_str(&format!(
                "- [FAIL] {} (exit={}, {}ms, proc_id={})\n",
                o.name,
                o.exit_code.unwrap_or(-1),
                o.elapsed_ms,
                o.proc_id
            ));
            if !o.tail_log.trim().is_empty() {
                out.push_str("  ---\n");
                for line in o.tail_log.lines() {
                    out.push_str("  ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }

    Ok(format_bounded_output(
        &out,
        32 * 1024,
        &state.logs_dir(),
        "run_checks",
    ))
}

pub(super) async fn tool_proc_start(
    state: &Arc<AppState>,
    policy_id: &str,
    args: &JsonObject,
) -> Result<String> {
    let ws = workspace_arg(args);
    let command =
        arg_str(args, "command").ok_or_else(|| anyhow!("missing required parameter 'command'"))?;

    let resolved = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", policy_id))?;
        validate_command_with_context(
            command,
            &policy.proc_whitelist,
            &cfg.security.blocked_command_patterns,
            Some(&policy.id),
            Some(&policy.name),
            "后台进程白名单 (proc_whitelist)",
        )?;
        let resolved = resolve_workspace_path(&cfg, ws, ".", false)?;
        crate::security::check_script_file_safety(&resolved.abs_path, command, None)?;
        resolved
    };

    let sandbox_cfg = state.config.read().await.security.sandbox.clone();
    let proxy_addr = state.sandbox_proxy.listen_addr();
    let profile_dir = state.sandbox_profiles_dir();
    let use_sandbox = sandbox_cfg.apply_to_shell
        && (sandbox_cfg.mode != crate::sandbox::SandboxMode::Off || proxy_addr.is_some());
    let sandbox_ctx = if use_sandbox {
        Some(crate::sandbox::SandboxExecContext {
            cfg: &sandbox_cfg,
            mode_override: None,
            profile_dir: &profile_dir,
            workspace_root: Some(&resolved.abs_path),
            writable: true,
            extra_allowed_domains: &[],
            proxy_addr,
        })
    } else {
        None
    };

    let (program, parsed_args) = crate::proc_pool::split_command_argv(command)?;
    let info = state
        .proc_pool
        .start_process_direct_sandboxed(
            resolved.workspace_name,
            &resolved.abs_path,
            &program,
            &parsed_args,
            sandbox_ctx.as_ref(),
        )
        .await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

pub(super) async fn tool_proc_logs(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    const SMART_OUTPUT_BYTES: usize = 10 * 1024;
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
    if let Some(owner_ws) = state.proc_pool.get_process_workspace(proc_id).await {
        let base_ws = owner_ws
            .split_once('@')
            .map(|(b, _)| b)
            .unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let tail = arg_u64(args, "tail").unwrap_or(200) as usize;
    let wait_secs = resolve_proc_wait_secs(arg_u64(args, "wait_secs"));
    let (info, logs) = state
        .proc_pool
        .wait_for_logs(proc_id, tail, wait_secs)
        .await?;
    let bounded = format_bounded_output(&logs, SMART_OUTPUT_BYTES, &state.logs_dir(), "proc_logs");
    Ok(format!(
        "proc_id={} status={} pid={:?} exit_code={:?}\n---\n{}",
        info.id, info.status, info.pid, info.exit_code, bounded
    ))
}

pub(super) async fn tool_proc_stop(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let proc_id =
        arg_str(args, "proc_id").ok_or_else(|| anyhow!("missing required parameter 'proc_id'"))?;
    if let Some(owner_ws) = state.proc_pool.get_process_workspace(proc_id).await {
        let base_ws = owner_ws
            .split_once('@')
            .map(|(b, _)| b)
            .unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let info = state.proc_pool.stop_process(proc_id).await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

pub(super) async fn tool_term_open(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let ws = workspace_arg(args);
    let shell_override = arg_str(args, "shell");
    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, ws, ".", false)?
    };
    let (info, initial_output) = state
        .term_pool
        .open_session(resolved.workspace_name, &resolved.abs_path, shell_override)
        .await?;
    Ok(serde_json::to_string_pretty(&json!({
        "session_id": info.session_id,
        "workspace": info.workspace,
        "shell": info.shell,
        "pid": info.pid,
        "cwd": info.cwd,
        "initial_output": initial_output
    }))?)
}

pub(super) async fn tool_term_send(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    let input =
        arg_str(args, "input").ok_or_else(|| anyhow!("missing required parameter 'input'"))?;
    let wait_ms = arg_u64(args, "wait_ms").unwrap_or(1500);

    // Enforce token workspace allowlist against the terminal session's owning workspace
    let owner_ws_opt = state.term_pool.get_session_workspace(session_id).await;
    if let Some(ref owner_ws) = owner_ws_opt {
        let base_ws = owner_ws.split_once('@').map(|(b, _)| b).unwrap_or(owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }

    {
        let cfg = state.config.read().await;
        // Always run built-in + custom dangerous command guard even for shell builtins (prevents `cd x && rm -rf /`)
        check_dangerous_command(input, &cfg.security.blocked_command_patterns)?;
        if !is_term_builtin_command(input) {
            let policy = cfg
                .get_policy(&client.policy_id)
                .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
            validate_command_with_context(
                input,
                &policy.shell_whitelist,
                &cfg.security.blocked_command_patterns,
                Some(&policy.id),
                Some(&policy.name),
                "Shell 命令白名单 (shell_whitelist)",
            )?;
        }
        if let Some(ref owner_ws) = owner_ws_opt {
            if let Ok(resolved) = resolve_workspace_path(&cfg, owner_ws, ".", false) {
                crate::security::check_script_file_safety(&resolved.abs_path, input, None)?;
            }
        }
    }

    let (output, cwd, completed) = state
        .term_pool
        .send_input(session_id, input, wait_ms)
        .await?;
    let cleaned = strip_ansi_codes(&output);
    Ok(serde_json::to_string_pretty(&json!({
        "session_id": session_id,
        "cwd": cwd,
        "completed": completed,
        "output": cleaned
    }))?)
}

pub(super) async fn tool_term_close(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let session_id = arg_str(args, "session_id")
        .ok_or_else(|| anyhow!("missing required parameter 'session_id'"))?;
    if let Some(owner_ws) = state.term_pool.get_session_workspace(session_id).await {
        let base_ws = owner_ws
            .split_once('@')
            .map(|(b, _)| b)
            .unwrap_or(&owner_ws);
        check_workspace_access(&client.allowed_workspaces, base_ws)?;
    }
    let info = state.term_pool.close_session(session_id).await?;
    Ok(serde_json::to_string_pretty(&info)?)
}

pub(super) fn validate_service_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        bail!("INVALID_SERVICE_NAME: service_name must be 1..=128 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ' '))
    {
        bail!(
            "INVALID_SERVICE_NAME: '{}' contains disallowed characters",
            trimmed
        );
    }
    Ok(trimmed)
}

async fn run_service_cmd(program: &str, argv: &[&str]) -> Result<(bool, i32, String)> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(argv).stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow!("service command '{}' timed out", program))??;
    let code = out.status.code().unwrap_or(-1);
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok((out.status.success(), code, text.trim().to_string()))
}

pub(super) async fn tool_sys_service_control(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let raw_name = arg_str(args, "service_name")
        .ok_or_else(|| anyhow!("missing required parameter 'service_name'"))?;
    let service_name = validate_service_name(raw_name)?.to_string();
    let action = arg_str(args, "action")
        .unwrap_or("status")
        .trim()
        .to_ascii_lowercase();
    if !matches!(action.as_str(), "status" | "start" | "stop" | "restart") {
        bail!(
            "INVALID_ACTION: '{}' (expected status|start|stop|restart)",
            action
        );
    }

    if action != "status" {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        let allowed = policy.allowed_services.iter().any(|s| {
            #[cfg(target_os = "windows")]
            {
                s.eq_ignore_ascii_case(&service_name)
            }
            #[cfg(not(target_os = "windows"))]
            {
                s == &service_name
            }
        });
        if !allowed {
            bail!(
                "SERVICE_NOT_WHITELISTED: service '{}' is not in allowed_services {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> 受控本机服务白名单 and add '{}'.",
                service_name,
                policy.allowed_services,
                policy.name,
                policy.id,
                policy.name,
                service_name
            );
        }
    }

    let is_elevated = is_process_elevated();
    let (ok, exit_code, output) = {
        #[cfg(target_os = "windows")]
        {
            match action.as_str() {
                "status" => run_service_cmd("sc", &["query", &service_name]).await?,
                "start" => run_service_cmd("sc", &["start", &service_name]).await?,
                "stop" => run_service_cmd("sc", &["stop", &service_name]).await?,
                "restart" => {
                    let (stop_ok, stop_code, stop_out) =
                        run_service_cmd("sc", &["stop", &service_name]).await?;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let (start_ok, start_code, start_out) =
                        run_service_cmd("sc", &["start", &service_name]).await?;
                    (
                        start_ok,
                        if start_ok {
                            0
                        } else if !stop_ok {
                            stop_code
                        } else {
                            start_code
                        },
                        format!(
                            "[stop exit={}]\n{}\n\n[start exit={}]\n{}",
                            stop_code, stop_out, start_code, start_out
                        ),
                    )
                }
                _ => unreachable!(),
            }
        }
        #[cfg(target_os = "linux")]
        {
            run_service_cmd("systemctl", &[&action, &service_name]).await?
        }
        #[cfg(target_os = "macos")]
        {
            match action.as_str() {
                "status" => run_service_cmd("launchctl", &["list", &service_name]).await?,
                "start" => run_service_cmd("launchctl", &["start", &service_name]).await?,
                "stop" => run_service_cmd("launchctl", &["stop", &service_name]).await?,
                "restart" => {
                    let _ = run_service_cmd("launchctl", &["stop", &service_name]).await;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    run_service_cmd("launchctl", &["start", &service_name]).await?
                }
                _ => unreachable!(),
            }
        }
    };

    let elevation_hint = if !ok && action != "status" && !is_elevated {
        if cfg!(target_os = "windows") {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），受保护的系统服务启停通常需要管理员权限（UAC）或预先调整服务 DACL。")
        } else if cfg!(target_os = "macos") {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），系统级 launchd 服务（/Library/LaunchDaemons）启停通常需要 root/sudo 权限，用户级 LaunchAgents 可直接操作。")
        } else {
            Some("当前 mcp-server-box 以标准用户权限运行（is_elevated=false），系统级 systemd 服务启停通常需要 sudo 或 polkit 授权。")
        }
    } else {
        None
    };

    Ok(serde_json::to_string_pretty(&json!({
        "service_name": service_name,
        "action": action,
        "ok": ok,
        "exit_code": exit_code,
        "is_elevated": is_elevated,
        "elevation_hint": elevation_hint,
        "output": output,
    }))?)
}

pub(super) async fn tool_term_list(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
) -> Result<String> {
    let sessions: Vec<_> = state
        .term_pool
        .list_sessions()
        .await
        .into_iter()
        .filter(|s| check_workspace_access(&client.allowed_workspaces, &s.workspace).is_ok())
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "count": sessions.len(),
        "sessions": sessions
    }))?)
}

pub(super) async fn tool_audit_recent_activity(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let limit = arg_u64(args, "limit").unwrap_or(20).clamp(1, 50) as i64;
    let tool_filter = arg_str(args, "tool_name")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let only_errors = args
        .get("only_errors")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let status_filter = if only_errors { Some("error") } else { None };
    let records = state
        .db
        .query_audits(tool_filter, status_filter, None, None, limit)?;
    let redact_cfg = crate::redaction::RedactionConfig::default();
    let items: Vec<Value> = records
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "timestamp": r.timestamp,
                "tool_name": r.tool_name,
                "workspace": r.workspace,
                "status": r.status,
                "duration_ms": r.duration_ms,
                "args_summary": crate::redaction::redact_text(&r.args_summary, &redact_cfg).0,
                "error_message": r.error_message.map(|e| crate::redaction::redact_text(&e, &redact_cfg).0),
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "count": items.len(),
        "items": items
    }))?)
}

pub(super) async fn tool_audit_usage_stats(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let window_hours = arg_u64(args, "window_hours").unwrap_or(24).clamp(1, 168) as i64;
    let cutoff = (chrono::Utc::now() - chrono::Duration::hours(window_hours)).to_rfc3339();
    let records = state
        .db
        .run(|db| db.query_audits(None, None, None, None, 500))
        .await?;
    let mut by_tool: std::collections::BTreeMap<String, (u64, u64, i64)> =
        std::collections::BTreeMap::new();
    let mut total_calls = 0u64;
    let mut total_errors = 0u64;
    for r in records {
        if r.timestamp < cutoff {
            continue;
        }
        total_calls += 1;
        let is_err = r.status != "ok";
        if is_err {
            total_errors += 1;
        }
        let entry = by_tool.entry(r.tool_name).or_insert((0, 0, 0));
        entry.0 += 1;
        if is_err {
            entry.1 += 1;
        }
        entry.2 += r.duration_ms;
    }
    let stats: Vec<Value> = by_tool
        .into_iter()
        .map(|(tool, (calls, errs, dur_sum))| {
            json!({
                "tool_name": tool,
                "calls": calls,
                "errors": errs,
                "avg_duration_ms": if calls > 0 { dur_sum / (calls as i64) } else { 0 }
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&json!({
        "window_hours": window_hours,
        "total_calls": total_calls,
        "total_errors": total_errors,
        "by_tool": stats
    }))?)
}

pub(super) async fn tool_device_list(state: &Arc<AppState>) -> Result<String> {
    let remote_nodes = state.node_hub.list_nodes().await;
    Ok(serde_json::to_string_pretty(&json!({
        "local_hub": {
            "node_name": "local",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "version": env!("CARGO_PKG_VERSION"),
            "online": true
        },
        "remote_nodes": remote_nodes,
        "remote_count": remote_nodes.len()
    }))?)
}

pub(super) async fn tool_device_ping(state: &Arc<AppState>, args: &JsonObject) -> Result<String> {
    let node_name = arg_str(args, "node_name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'node_name'"))?;
    let rtt_ms = state.node_hub.ping_node(node_name, 5).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "node_name": node_name,
        "online": true,
        "rtt_ms": rtt_ms
    }))?)
}

pub(super) async fn tool_device_shutdown(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let node_name = arg_str(args, "node_name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing required parameter 'node_name'"))?;
    let reason = arg_str(args, "reason").unwrap_or("Shutdown requested by MCP tool");
    let stopped = state.node_hub.shutdown_node(node_name, reason).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "node_name": node_name,
        "shutdown_sent": stopped
    }))?)
}
