use crate::config::{OpsScheduleKind, OpsSmtpConfig, OpsTaskConfig, OpsTaskKind};
use crate::db::{OpsReportRecord, OpsReportRow};
use crate::mcp::tools;
use crate::security::{check_dangerous_command, check_kill_switch, resolve_workspace_path};
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Local, Utc};
use lettre::message::{header::ContentType, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::Disks;
use tokio::process::Command;

const MAX_CONTEXT_BYTES: usize = 16 * 1024;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const SCRIPT_TIMEOUT_SECS: u64 = 60;

/// Build the 3 MCP tools exposed when `builtin:ops-toolbox` is enabled.
pub fn ops_mcp_tools() -> Vec<Tool> {
    let ro = ToolAnnotations::new()
        .read_only(true)
        .destructive(false)
        .idempotent(true)
        .open_world(false);
    let exec_ann = ToolAnnotations::new()
        .read_only(false)
        .destructive(true)
        .idempotent(false)
        .open_world(true);

    let list_schema = json!({
        "type": "object",
        "properties": {}
    });
    let run_schema = json!({
        "type": "object",
        "required": ["task_id"],
        "properties": {
            "task_id": { "type": "string", "description": "Ops task ID from ops_task_list" }
        }
    });
    let report_schema = json!({
        "type": "object",
        "properties": {
            "task_id": { "type": "string", "description": "Optional task_id filter" },
            "limit": { "type": "integer", "description": "Max reports to return (1-50, default 10)" }
        }
    });

    let mut t1 = Tool::new(
        "ops_task_list",
        "List configured Ops Toolbox tasks (prompt analysis & human-approved scheduled scripts) with approval status, scope, and schedule.",
        Arc::new(list_schema.as_object().cloned().unwrap_or_default()),
    )
    .annotate(ro.clone());

    let mut t2 = Tool::new(
        "ops_task_run",
        "Execute an Ops Toolbox task by task_id and generate a structured table report (approved scripts require script_approved=true; prompt analysis uses local Magpie LLM).",
        Arc::new(run_schema.as_object().cloned().unwrap_or_default()),
    )
    .annotate(exec_ann);

    let mut t3 = Tool::new(
        "ops_report_list",
        "Query recent structured Ops Toolbox execution reports (risk level, summary, detail table rows).",
        Arc::new(report_schema.as_object().cloned().unwrap_or_default()),
    )
    .annotate(ro);

    tools::sanitize_tool_schema_for_gemini(&mut t1);
    tools::sanitize_tool_schema_for_gemini(&mut t2);
    tools::sanitize_tool_schema_for_gemini(&mut t3);

    vec![t1, t2, t3]
}

/// Strip surrounding Markdown code fences from LLM output.
pub fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map(|idx| &rest[idx + 1..]).unwrap_or(rest);
        if let Some(end) = after_lang.rfind("```") {
            return after_lang[..end].trim().to_string();
        }
        return after_lang.trim().to_string();
    }
    trimmed.to_string()
}

/// Generate a deterministic ops script via local Magpie LLM gateway for human review & approval.
pub async fn generate_script_via_magpie(
    state: &Arc<AppState>,
    prompt: &str,
    scope: &str,
    script_lang: &str,
    model_override: &str,
) -> Result<(String, String)> {
    if !state.is_magpie_enabled().await {
        bail!(
            "Magpie 网关未启用，请先在「系统设置 → Magpie 网关」或插件中心开启本地 Magpie 服务。"
        );
    }
    let (magpie_cfg, blocked_patterns) = {
        let cfg = state.config.read().await;
        (
            cfg.magpie.clone(),
            cfg.security.blocked_command_patterns.clone(),
        )
    };
    let model = if !model_override.trim().is_empty() {
        model_override.trim().to_string()
    } else if !magpie_cfg.default_model.trim().is_empty() {
        magpie_cfg.default_model.trim().to_string()
    } else {
        bail!("未指定模型，且 Magpie 默认模型为空。请在任务中填写模型 ID 或在 Magpie 网关设置默认模型。");
    };

    let lang = match script_lang.trim().to_ascii_lowercase().as_str() {
        "bash" | "sh" => "bash",
        "python" | "python3" => "python",
        _ => "powershell",
    };
    let scope_desc = if scope.trim().is_empty() {
        "全局本机范围（只读或严格限定目标路径）"
    } else {
        scope.trim()
    };

    let sys_prompt = format!(
        "You are a senior SRE & security operations engineer. Generate a single, clean, deterministic {} script for the user's ops task.\n\
         Rules:\n\
         1. Output ONLY the raw script code without Markdown fences or explanations.\n\
         2. Keep the script safe, idempotent, non-interactive, and scoped strictly to: {}.\n\
         3. Print clear, concise human-readable findings or summary metrics to stdout.\n\
         4. Never include destructive system-wide commands (no rm -rf /, format, shutdown, registry wipes).",
        lang, scope_desc
    );

    let messages = vec![
        json!({ "role": "system", "content": sys_prompt }),
        json!({ "role": "user", "content": prompt.trim() }),
    ];

    let cancel_rx = state.magpie_cancel_tx.subscribe();
    let res = crate::magpie::chat_completion(
        &magpie_cfg,
        &model,
        &format!(
            "ops-gen-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ),
        &messages,
        Some(0.2),
        Some(2048),
        None,
        None,
        cancel_rx,
    )
    .await?;

    let script = strip_code_fences(&res.content);
    if script.is_empty() {
        bail!("AI 未生成有效脚本内容，请补充更具体的运维提示词后重试。");
    }

    // Run static safety check against hard-deny & custom blocked patterns
    if let Err(e) = check_dangerous_command(&script, &blocked_patterns) {
        bail!(
            "GENERATED_SCRIPT_BLOCKED: AI 生成的脚本触发安全拦截 ({})，已拒绝写入。",
            e
        );
    }

    Ok((script, model))
}

/// Collect bounded operational context based on `scope` (`""` = global host, `"ws"` = workspace, `"ws:rel/path"` = log file tail).
async fn collect_scope_context(state: &Arc<AppState>, scope: &str) -> String {
    let trimmed = scope.trim();
    let mut sections = Vec::new();

    // 1. Specific workspace file (`workspace:rel/path`)
    if let Some((ws_name, rel_path)) = trimmed.split_once(':') {
        let resolved_opt = {
            let cfg = state.config.read().await;
            resolve_workspace_path(&cfg, ws_name.trim(), rel_path.trim(), false).ok()
        };
        if let Some(resolved) = resolved_opt {
            if let Ok(content) = tokio::fs::read_to_string(&resolved.abs_path).await {
                let lines: Vec<&str> = content.lines().collect();
                let start = lines.len().saturating_sub(200);
                let tail = lines[start..].join("\n");
                let capped = truncate_utf8(&tail, MAX_CONTEXT_BYTES - 2048);
                sections.push(format!(
                    "=== Target Log/File ({}:{}, last {} lines) ===\n{}",
                    resolved.workspace_name,
                    resolved.rel_path,
                    lines.len() - start,
                    capped
                ));
            } else {
                sections.push(format!(
                    "=== Target File ({}:{}) ===\n[Unable to read file as UTF-8 text]",
                    resolved.workspace_name, resolved.rel_path
                ));
            }
        } else {
            sections.push(format!(
                "=== Scope '{}' ===\n[Path not found or outside workspace sandbox]",
                trimmed
            ));
        }
    } else if !trimmed.is_empty() {
        // Workspace-scoped recent audit logs
        let trimmed_db = trimmed.to_string();
        if let Ok(audits) = state
            .db
            .run(move |db| db.query_audits(None, Some(&trimmed_db), None, None, 50))
            .await
        {
            let lines: Vec<String> = audits
                .iter()
                .map(|a| {
                    format!(
                        "{} | {} | {} | {} | {} | {}",
                        a.timestamp,
                        a.client_ip,
                        a.token_name,
                        a.tool_name,
                        a.status,
                        a.args_summary
                    )
                })
                .collect();
            sections.push(format!(
                "=== Workspace '{}' Recent Audits ({}) ===\n{}",
                trimmed,
                lines.len(),
                lines.join("\n")
            ));
        }
    }

    // 2. Host overview & recent global audits when global or supplementary
    if sections.is_empty() {
        let host_info = tokio::task::spawn_blocking(|| {
            let (_cpu_cnt, cpu_usage, total_mem, used_mem, _total_swap, _used_swap) =
                crate::state::refresh_fast_cpu_and_memory();
            let total_mem_gb = total_mem as f64 / (1024.0 * 1024.0 * 1024.0);
            let used_mem_gb = used_mem as f64 / (1024.0 * 1024.0 * 1024.0);
            let disks = Disks::new_with_refreshed_list();
            let disk_lines: Vec<String> = disks
                .iter()
                .map(|d| {
                    let tot = d.total_space() as f64 / (1024.0 * 1024.0 * 1024.0);
                    let avail = d.available_space() as f64 / (1024.0 * 1024.0 * 1024.0);
                    format!(
                        "{}: {:.1}GB free / {:.1}GB total",
                        d.mount_point().display(),
                        avail,
                        tot
                    )
                })
                .collect();
            format!(
                "CPU: {:.1}% | Memory: {:.2}/{:.2} GB | Disks: {}",
                cpu_usage,
                used_mem_gb,
                total_mem_gb,
                disk_lines.join("; ")
            )
        })
        .await
        .unwrap_or_default();
        sections.push(format!("=== Global Host Overview ===\n{}", host_info));

        if let Ok(audits) = state
            .db
            .run(|db| db.query_audits(None, None, None, None, 60))
            .await
        {
            let lines: Vec<String> = audits
                .iter()
                .map(|a| {
                    format!(
                        "{} | {} | {} | {} | {} | {}",
                        a.timestamp,
                        a.client_ip,
                        a.token_name,
                        a.tool_name,
                        a.status,
                        a.args_summary
                    )
                })
                .collect();
            sections.push(format!(
                "=== Recent MCP Audits ({}) ===\n{}",
                lines.len(),
                lines.join("\n")
            ));
        }
    }

    truncate_utf8(&sections.join("\n\n"), MAX_CONTEXT_BYTES)
}

/// Parse structured JSON report from LLM response (tolerates code fences and falls back to prose row).
pub fn parse_ai_report_json(raw: &str) -> (String, String, String, Vec<OpsReportRow>) {
    let cleaned = strip_code_fences(raw);
    let candidate = if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        &cleaned[start..=end]
    } else {
        cleaned.as_str()
    };

    if let Ok(val) = serde_json::from_str::<Value>(candidate) {
        let status = match val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("ok")
            .to_ascii_lowercase()
            .as_str()
        {
            "critical" => "critical",
            "warning" => "warning",
            "error" => "error",
            _ => "ok",
        }
        .to_string();
        let risk_level = match val
            .get("risk_level")
            .and_then(|v| v.as_str())
            .unwrap_or("low")
            .to_ascii_lowercase()
            .as_str()
        {
            "critical" => "critical",
            "high" => "high",
            "medium" => "medium",
            _ => "low",
        }
        .to_string();
        let summary = val
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("运维分析完成")
            .trim()
            .to_string();
        let rows: Vec<OpsReportRow> = val
            .get("rows")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        return (status, risk_level, summary, rows);
    }

    (
        "ok".to_string(),
        "low".to_string(),
        truncate_utf8(cleaned.lines().next().unwrap_or("运维分析完成"), 200),
        vec![OpsReportRow {
            category: "分析结果".to_string(),
            target: "摘要".to_string(),
            severity: "info".to_string(),
            count: "1".to_string(),
            detail: truncate_utf8(&cleaned, 600),
            recommendation: "请查看原始输出".to_string(),
        }],
    )
}

/// Execute an Ops Toolbox task by ID, persist a structured table report, and dispatch email/webhook notifications.
pub async fn run_ops_task(
    state: &Arc<AppState>,
    task_id: &str,
    trigger_source: &str,
) -> Result<OpsReportRecord> {
    let started = Instant::now();
    let (task, magpie_cfg, ops_cfg, blocked_patterns, fallback_webhook) = {
        let cfg = state.config.read().await;
        check_kill_switch(&cfg)?;
        let task = cfg
            .ops_toolbox
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .cloned()
            .ok_or_else(|| anyhow!("OPS_TASK_NOT_FOUND: task '{}' does not exist", task_id))?;
        if trigger_source == "mcp" && !task.enabled {
            bail!("OPS_TASK_DISABLED: task '{}' is disabled", task.name);
        }
        (
            task,
            cfg.magpie.clone(),
            cfg.ops_toolbox.clone(),
            cfg.security.blocked_command_patterns.clone(),
            cfg.security.approval.webhook_url.clone(),
        )
    };

    let (status, risk_level, summary, rows, raw_output) = match task.kind {
        OpsTaskKind::PromptAnalysis => {
            if !state.is_magpie_enabled().await {
                bail!("Magpie 网关未启用，无法执行提示词分析任务。");
            }
            let model = if !task.model.trim().is_empty() {
                task.model.trim().to_string()
            } else if !magpie_cfg.default_model.trim().is_empty() {
                magpie_cfg.default_model.trim().to_string()
            } else {
                bail!("未配置模型：请在任务或 Magpie 网关中设置默认模型。");
            };

            let context = collect_scope_context(state, &task.scope).await;
            let sys_prompt = "You are a security & operations analyst. Analyze the provided logs/metrics strictly according to the user's ops task prompt.\n\
Return ONLY a valid JSON object matching this exact schema (no Markdown prose outside JSON):\n\
{\n\
  \"status\": \"ok\" | \"warning\" | \"critical\",\n\
  \"risk_level\": \"low\" | \"medium\" | \"high\",\n\
  \"summary\": \"One concise Chinese summary sentence\",\n\
  \"rows\": [\n\
    { \"category\": \"异常流量/漏扫/资源/清理\", \"target\": \"IP/路径/服务\", \"severity\": \"low|medium|high\", \"count\": \"次数或数值\", \"detail\": \"具体现象\", \"recommendation\": \"处置建议\" }\n\
  ]\n\
}";
            let user_msg = format!(
                "任务名称：{}\n作用范围：{}\n运维指令：{}\n\n待分析上下文：\n{}",
                task.name,
                if task.scope.trim().is_empty() {
                    "全局"
                } else {
                    task.scope.trim()
                },
                task.prompt,
                context
            );
            let messages = vec![
                json!({ "role": "system", "content": sys_prompt }),
                json!({ "role": "user", "content": user_msg }),
            ];
            let cancel_rx = state.magpie_cancel_tx.subscribe();
            let res = crate::magpie::chat_completion(
                &magpie_cfg,
                &model,
                &format!("ops-run-{}", task.id),
                &messages,
                Some(0.1),
                Some(2048),
                None,
                None,
                cancel_rx,
            )
            .await?;

            let (st, rl, sum, rows) = parse_ai_report_json(&res.content);
            (
                st,
                rl,
                sum,
                rows,
                truncate_utf8(&res.content, MAX_OUTPUT_BYTES),
            )
        }
        OpsTaskKind::ApprovedScript => {
            if !task.script_approved {
                bail!(
                    "SCRIPT_NOT_APPROVED: 脚本任务 '{}' 尚未经人工审核批准，禁止执行。请在运维工具箱界面审核并点击「批准脚本」。",
                    task.name
                );
            }
            let script = task.generated_script.trim();
            if script.is_empty() {
                bail!("EMPTY_SCRIPT: 脚本内容为空，请先通过 AI 生成或手动填写脚本。");
            }
            check_dangerous_command(script, &blocked_patterns)?;

            // Resolve working directory from scope if workspace name is given
            let cwd = {
                let cfg = state.config.read().await;
                let ws_name = task
                    .scope
                    .trim()
                    .split_once(':')
                    .map(|(w, _)| w.trim())
                    .unwrap_or(task.scope.trim());
                if !ws_name.is_empty() {
                    cfg.find_workspace(ws_name)
                        .map(|w| std::path::PathBuf::from(&w.path))
                } else {
                    None
                }
            };

            let (exit_ok, exit_code, combined) =
                execute_approved_script(&task.script_lang, script, cwd.as_deref()).await?;

            let st = if exit_ok { "ok" } else { "error" }.to_string();
            let rl = if exit_ok { "low" } else { "high" }.to_string();
            let sum = if exit_ok {
                format!("脚本执行成功 (exit={})", exit_code)
            } else {
                format!("脚本执行失败 (exit={})", exit_code)
            };
            let preview = truncate_utf8(&combined, 400);
            let rows = vec![OpsReportRow {
                category: "脚本执行".to_string(),
                target: if task.scope.trim().is_empty() {
                    "全局本机".to_string()
                } else {
                    task.scope.clone()
                },
                severity: if exit_ok { "low" } else { "high" }.to_string(),
                count: format!("exit={}", exit_code),
                detail: if preview.is_empty() {
                    "(无输出)".to_string()
                } else {
                    preview
                },
                recommendation: if exit_ok {
                    "执行正常".to_string()
                } else {
                    "请检查原始输出排查报错".to_string()
                },
            }];
            (
                st,
                rl,
                sum,
                rows,
                truncate_utf8(&combined, MAX_OUTPUT_BYTES),
            )
        }
    };

    let duration_ms = started.elapsed().as_millis() as i64;
    let kind_str = match task.kind {
        OpsTaskKind::PromptAnalysis => "prompt_analysis",
        OpsTaskKind::ApprovedScript => "approved_script",
    };

    // Dispatch notifications (SMTP email + Webhook) best-effort
    let mut notified_email = false;
    let to_email = if !task.notify_email.trim().is_empty() {
        task.notify_email.trim().to_string()
    } else {
        ops_cfg.smtp.default_to.trim().to_string()
    };

    let redaction_cfg = state.config.read().await.security.redaction.clone();
    let (redacted_summary, _) = crate::redaction::redact_text(&summary, &redaction_cfg);
    let (redacted_raw, _) = crate::redaction::redact_text(&raw_output, &redaction_cfg);
    let summary = redacted_summary;
    let raw_output = redacted_raw;

    let draft_report = OpsReportRecord {
        id: 0,
        created_at: Utc::now().to_rfc3339(),
        task_id: task.id.clone(),
        task_name: task.name.clone(),
        task_kind: kind_str.to_string(),
        scope: task.scope.clone(),
        trigger_source: trigger_source.to_string(),
        status: status.clone(),
        risk_level: risk_level.clone(),
        summary: summary.clone(),
        rows: rows.clone(),
        raw_output: raw_output.clone(),
        duration_ms,
        notified_email: false,
        notified_webhook: false,
    };

    if ops_cfg.smtp.enabled && !to_email.is_empty() {
        let subject = format!(
            "[运维报告][{}] {}",
            draft_report.risk_level.to_uppercase(),
            draft_report.task_name
        );
        let (html, plain) = render_report_email(&draft_report);
        if let Err(e) = send_smtp_email(
            &state.config_path,
            &ops_cfg.smtp,
            &to_email,
            &subject,
            &html,
            &plain,
        )
        .await
        {
            tracing::warn!(error = %e, task_id = %task.id, "Ops Toolbox SMTP email delivery failed");
        } else {
            notified_email = true;
        }
    }

    let mut notified_webhook = false;
    let effective_webhook = if !ops_cfg.webhook_url.trim().is_empty() {
        ops_cfg.webhook_url.trim().to_string()
    } else {
        fallback_webhook.trim().to_string()
    };
    if task.notify_webhook && !effective_webhook.is_empty() {
        if let Err(e) = send_webhook_report(&effective_webhook, &draft_report).await {
            tracing::warn!(error = %e, task_id = %task.id, "Ops Toolbox webhook delivery failed");
        } else {
            notified_webhook = true;
        }
    }

    let tid_db = task.id.clone();
    let tname_db = task.name.clone();
    let kind_db = kind_str.to_string();
    let scope_db = task.scope.clone();
    let trig_db = trigger_source.to_string();
    let st_db = status.clone();
    let risk_db = risk_level.clone();
    let sum_db = summary.clone();
    let rows_db = rows.clone();
    let raw_db = raw_output.clone();
    let report = state
        .db
        .run(move |db| {
            db.insert_ops_report(
                &tid_db,
                &tname_db,
                &kind_db,
                &scope_db,
                &trig_db,
                &st_db,
                &risk_db,
                &sum_db,
                &rows_db,
                &raw_db,
                duration_ms,
                notified_email,
                notified_webhook,
            )
        })
        .await?;

    // Update task last_run_at & last_status in config
    {
        let mut cfg = state.config.write().await;
        if let Some(t) = cfg.ops_toolbox.tasks.iter_mut().find(|t| t.id == task_id) {
            t.last_run_at = Some(Utc::now().to_rfc3339());
            t.last_status = status.clone();
        }
    }
    let _ = state.persist_config().await;

    Ok(report)
}

async fn execute_approved_script(
    lang: &str,
    script: &str,
    cwd: Option<&Path>,
) -> Result<(bool, i32, String)> {
    let ext = match lang.trim().to_ascii_lowercase().as_str() {
        "bash" | "sh" => "sh",
        "python" | "python3" => "py",
        _ => "ps1",
    };
    let tmp_file = std::env::temp_dir().join(format!(
        "mcpbox_ops_{}.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12],
        ext
    ));
    // Prepend UTF-8 BOM for PowerShell scripts so Windows PowerShell 5.1 reads UTF-8 Chinese text cleanly
    let script_bytes: Vec<u8> = if ext == "ps1" && !script.starts_with('\u{feff}') {
        let mut buf = Vec::with_capacity(script.len() + 3);
        buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        buf.extend_from_slice(script.as_bytes());
        buf
    } else {
        script.as_bytes().to_vec()
    };
    tokio::fs::write(&tmp_file, &script_bytes).await?;

    let mut cmd = match ext {
        "sh" => {
            let mut c = Command::new("bash");
            c.arg(&tmp_file);
            c
        }
        "py" => {
            let mut c = Command::new(if cfg!(target_os = "windows") {
                "python"
            } else {
                "python3"
            });
            c.arg(&tmp_file);
            c
        }
        _ => {
            let mut c = Command::new("powershell");
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&tmp_file);
            c
        }
    };
    if let Some(dir) = cwd {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out_res =
        tokio::time::timeout(Duration::from_secs(SCRIPT_TIMEOUT_SECS), cmd.output()).await;
    let _ = tokio::fs::remove_file(&tmp_file).await;

    let output = match out_res {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => bail!("执行脚本进程失败: {}", e),
        Err(_) => bail!("脚本执行超时（>{}s）", SCRIPT_TIMEOUT_SECS),
    };

    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut combined = String::new();
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push_str("\n--- stderr ---\n");
        }
        combined.push_str(stderr.trim());
    }
    Ok((output.status.success(), code, combined))
}

/// Render HTML table + plain-text email body for an OpsReportRecord.
pub fn render_report_email(report: &OpsReportRecord) -> (String, String) {
    let mut html_rows = String::new();
    let mut plain_rows = String::new();
    for r in &report.rows {
        html_rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape_html(&r.category),
            escape_html(&r.target),
            escape_html(&r.severity),
            escape_html(&r.count),
            escape_html(&r.detail),
            escape_html(&r.recommendation),
        ));
        plain_rows.push_str(&format!(
            "- [{}][{}] {} ({}): {} | 建议: {}\n",
            r.severity, r.category, r.target, r.count, r.detail, r.recommendation
        ));
    }
    let html = format!(
        "<h3>运维巡检报告：{}</h3>\
         <p><b>状态：</b>{} | <b>风险等级：</b>{} | <b>范围：</b>{} | <b>耗时：</b>{} ms</p>\
         <p><b>摘要：</b>{}</p>\
         <table border=\"1\" cellpadding=\"6\" cellspacing=\"0\" style=\"border-collapse:collapse;font-size:13px;\">\
         <thead><tr><th>类别</th><th>目标</th><th>级别</th><th>数量/指标</th><th>详情</th><th>处置建议</th></tr></thead>\
         <tbody>{}</tbody></table>",
        escape_html(&report.task_name),
        escape_html(&report.status),
        escape_html(&report.risk_level),
        escape_html(if report.scope.is_empty() { "全局" } else { &report.scope }),
        report.duration_ms,
        escape_html(&report.summary),
        html_rows
    );
    let plain = format!(
        "运维巡检报告：{}\n状态：{} | 风险等级：{} | 范围：{} | 耗时：{} ms\n摘要：{}\n\n明细：\n{}",
        report.task_name,
        report.status,
        report.risk_level,
        if report.scope.is_empty() { "全局" } else { &report.scope },
        report.duration_ms,
        report.summary,
        plain_rows
    );
    (html, plain)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Send an HTML+plain multipart email using configured SMTP settings (supports STARTTLS / TLS / plain).
pub async fn send_smtp_email(
    config_path: &Path,
    smtp: &OpsSmtpConfig,
    to_email: &str,
    subject: &str,
    html_body: &str,
    plain_body: &str,
) -> Result<()> {
    let host = smtp.host.trim();
    if host.is_empty() {
        bail!("SMTP host is empty");
    }
    let from_addr = if !smtp.from_email.trim().is_empty() {
        smtp.from_email.trim()
    } else {
        smtp.username.trim()
    };
    let recipients: Vec<&str> = to_email
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if recipients.is_empty() {
        bail!("SMTP recipient email is empty");
    }
    let clean_subject = subject.replace(['\r', '\n'], " ");
    let mut msg_builder = Message::builder()
        .from(from_addr.parse().context("invalid SMTP from_email")?)
        .subject(clean_subject);
    for rcpt in recipients {
        msg_builder = msg_builder.to(rcpt
            .parse()
            .with_context(|| format!("invalid recipient email '{}'", rcpt))?);
    }
    let email = msg_builder.multipart(
        MultiPart::alternative()
            .singlepart(
                SinglePart::builder()
                    .header(ContentType::TEXT_PLAIN)
                    .body(plain_body.to_string()),
            )
            .singlepart(
                SinglePart::builder()
                    .header(ContentType::TEXT_HTML)
                    .body(html_body.to_string()),
            ),
    )?;

    let decrypted_pass = crate::crypto::decrypt_secret(config_path, &smtp.password);

    let mut builder = if smtp.port == 465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(host)?
    } else if smtp.use_starttls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
    };
    builder = builder
        .port(smtp.port)
        .timeout(Some(Duration::from_secs(15)));

    if !smtp.username.trim().is_empty() {
        builder = builder.credentials(Credentials::new(
            smtp.username.trim().to_string(),
            decrypted_pass,
        ));
    }

    let mailer = builder.build();
    mailer.send(email).await?;
    Ok(())
}

/// Send a lightweight Bot Factory wake/alert email reusing Ops Toolbox SMTP settings.
/// Returns `Ok(false)` cleanly when SMTP is disabled or recipient is not configured.
pub async fn send_bot_wake_email(
    state: &Arc<AppState>,
    subject: &str,
    plain_body: &str,
) -> Result<bool> {
    let smtp = {
        let cfg = state.config.read().await;
        cfg.ops_toolbox.smtp.clone()
    };
    if !smtp.enabled || smtp.host.trim().is_empty() || smtp.default_to.trim().is_empty() {
        return Ok(false);
    }
    let html_body = format!(
        "<pre style=\"font-family:ui-monospace,Consolas,monospace;white-space:pre-wrap\">{}</pre>",
        escape_html(plain_body)
    );
    send_smtp_email(
        &state.config_path,
        &smtp,
        &smtp.default_to,
        subject,
        &html_body,
        plain_body,
    )
    .await?;
    Ok(true)
}

/// Send structured report summary to Feishu / DingTalk / WeCom / Slack / generic Webhook.
pub async fn send_webhook_report(webhook_url: &str, report: &OpsReportRecord) -> Result<()> {
    let url = webhook_url.trim();
    if url.is_empty() {
        bail!("Webhook URL is empty");
    }
    crate::security::validate_outbound_url_resolved(url, false)
        .await
        .context("OPS_WEBHOOK_SSRF_BLOCKED: Webhook URL 未通过安全校验")?;
    let (_, plain) = render_report_email(report);
    let lower = url.to_ascii_lowercase();
    let body = if lower.contains("feishu.cn") || lower.contains("larksuite.com") {
        json!({ "msg_type": "text", "content": { "text": plain } })
    } else if lower.contains("dingtalk.com") || lower.contains("weixin.qq.com") {
        json!({ "msgtype": "text", "text": { "content": plain } })
    } else if lower.contains("hooks.slack.com") {
        json!({ "text": plain })
    } else {
        json!({
            "event": "ops_report",
            "task_id": report.task_id,
            "task_name": report.task_name,
            "status": report.status,
            "risk_level": report.risk_level,
            "summary": report.summary,
            "rows": report.rows,
        })
    };

    let client = crate::state::shared_no_redirect_http_client();
    let resp = client
        .post(url)
        .timeout(Duration::from_secs(10))
        .json(&body)
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("Webhook returned HTTP {}", resp.status().as_u16());
    }
    Ok(())
}

/// Determine whether a scheduled ops task is due to run right now.
pub fn is_task_due(
    task: &OpsTaskConfig,
    now_local: DateTime<Local>,
    now_utc: DateTime<Utc>,
) -> bool {
    if !task.enabled {
        return false;
    }
    // Never auto-run unapproved scripts on schedule
    if task.kind == OpsTaskKind::ApprovedScript && !task.script_approved {
        return false;
    }
    let last_utc = task
        .last_run_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));

    match task.schedule_kind {
        OpsScheduleKind::Manual => false,
        OpsScheduleKind::IntervalMinutes => {
            let mins = task.interval_minutes.clamp(5, 10_080) as i64;
            match last_utc {
                None => true,
                Some(last) => (now_utc - last).num_minutes() >= mins,
            }
        }
        OpsScheduleKind::Daily => {
            let parts: Vec<&str> = task.schedule_time.trim().split(':').collect();
            if parts.len() != 2 {
                return false;
            }
            let (Ok(hh), Ok(mm)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) else {
                return false;
            };
            if hh > 23 || mm > 59 {
                return false;
            }
            let cur_mins = now_local
                .format("%H")
                .to_string()
                .parse::<u32>()
                .unwrap_or(0)
                * 60
                + now_local
                    .format("%M")
                    .to_string()
                    .parse::<u32>()
                    .unwrap_or(0);
            let target_mins = hh * 60 + mm;
            if cur_mins < target_mins {
                return false;
            }
            let today_str = now_local.format("%Y-%m-%d").to_string();
            if let Some(last) = last_utc {
                let last_local_day = last.with_timezone(&Local).format("%Y-%m-%d").to_string();
                if last_local_day == today_str {
                    return false;
                }
            }
            true
        }
    }
}

/// Spawn the background Ops Toolbox scheduler (checks every 30s).
pub fn spawn_ops_scheduler(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            if !state
                .plugins
                .is_enabled(crate::plugins::BUILTIN_OPS_TOOLBOX)
                .await
            {
                continue;
            }
            let due_ids: Vec<String> = {
                let cfg = state.config.read().await;
                if cfg.security.kill_switch {
                    continue;
                }
                let now_local = Local::now();
                let now_utc = Utc::now();
                cfg.ops_toolbox
                    .tasks
                    .iter()
                    .filter(|t| is_task_due(t, now_local, now_utc))
                    .map(|t| t.id.clone())
                    .collect()
            };
            for tid in due_ids {
                if let Err(e) = run_ops_task(&state, &tid, "schedule").await {
                    tracing::warn!(task_id = %tid, error = %e, "Scheduled ops task execution failed");
                    // Record last_run_at & error status to prevent 30-second infinite retry storm
                    let task_meta = {
                        let mut cfg = state.config.write().await;
                        if let Some(t) = cfg.ops_toolbox.tasks.iter_mut().find(|t| t.id == tid) {
                            t.last_run_at = Some(Utc::now().to_rfc3339());
                            t.last_status = "error".to_string();
                            Some((t.name.clone(), t.scope.clone(), t.kind))
                        } else {
                            None
                        }
                    };
                    if let Some((name, scope, kind)) = task_meta {
                        let kind_str = match kind {
                            OpsTaskKind::PromptAnalysis => "prompt_analysis",
                            OpsTaskKind::ApprovedScript => "approved_script",
                        };
                        let tid_db = tid.clone();
                        let name_db = name.clone();
                        let kind_db = kind_str.to_string();
                        let scope_db = scope.clone();
                        let sum_db = format!("定时任务执行异常: {}", e);
                        let raw_db = e.to_string();
                        let _ = state
                            .db
                            .run(move |db| {
                                db.insert_ops_report(
                                    &tid_db,
                                    &name_db,
                                    &kind_db,
                                    &scope_db,
                                    "schedule",
                                    "error",
                                    "high",
                                    &sum_db,
                                    &[],
                                    &raw_db,
                                    0,
                                    false,
                                    false,
                                )
                            })
                            .await;
                    }
                    let _ = state.persist_config().await;
                }
            }
        }
    });
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}...(truncated)", &s[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_due_skips_unapproved_script_and_respects_interval() {
        let now_local = Local::now();
        let now_utc = Utc::now();
        let mut task = OpsTaskConfig {
            id: "ops_1".to_string(),
            name: "Daily Clean".to_string(),
            description: String::new(),
            enabled: true,
            kind: OpsTaskKind::ApprovedScript,
            scope: String::new(),
            prompt: "clean temp".to_string(),
            model: String::new(),
            script_lang: "powershell".to_string(),
            generated_script: "Write-Host ok".to_string(),
            script_approved: false,
            approved_at: None,
            schedule_kind: OpsScheduleKind::IntervalMinutes,
            schedule_time: "03:00".to_string(),
            interval_minutes: 30,
            notify_email: String::new(),
            notify_webhook: false,
            last_run_at: None,
            last_status: "never".to_string(),
        };
        // Unapproved script must NEVER run on schedule
        assert!(!is_task_due(&task, now_local, now_utc));

        task.script_approved = true;
        assert!(is_task_due(&task, now_local, now_utc));

        // Ran 10 minutes ago -> not due for 30m interval
        task.last_run_at = Some((now_utc - chrono::Duration::minutes(10)).to_rfc3339());
        assert!(!is_task_due(&task, now_local, now_utc));

        // Ran 35 minutes ago -> due
        task.last_run_at = Some((now_utc - chrono::Duration::minutes(35)).to_rfc3339());
        assert!(is_task_due(&task, now_local, now_utc));
    }

    #[test]
    fn parse_ai_report_json_handles_fenced_json_and_prose_fallback() {
        let fenced = "```json\n{\"status\":\"warning\",\"risk_level\":\"high\",\"summary\":\"发现高频 404 漏扫\",\"rows\":[{\"category\":\"漏扫\",\"target\":\"1.2.3.4\",\"severity\":\"high\",\"count\":\"240\",\"detail\":\"高频扫描敏感路径\",\"recommendation\":\"封禁 IP\"}]}\n```";
        let (st, rl, sum, rows) = parse_ai_report_json(fenced);
        assert_eq!(st, "warning");
        assert_eq!(rl, "high");
        assert!(sum.contains("漏扫"));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].target, "1.2.3.4");

        let (st2, _, _, rows2) = parse_ai_report_json("一切正常，无异常流量。");
        assert_eq!(st2, "ok");
        assert_eq!(rows2.len(), 1);

        let (_, rl3, _, _) = parse_ai_report_json("{\"status\":\"critical\",\"risk_level\":\"critical\",\"summary\":\"磁盘已满\",\"rows\":[]}");
        assert_eq!(rl3, "critical");
    }

    #[tokio::test]
    async fn webhook_report_blocks_ssrf_loopback_target() {
        let dummy = OpsReportRecord {
            id: 0,
            created_at: Utc::now().to_rfc3339(),
            task_id: "ops_1".to_string(),
            task_name: "test".to_string(),
            task_kind: "prompt_analysis".to_string(),
            scope: String::new(),
            trigger_source: "manual".to_string(),
            status: "ok".to_string(),
            risk_level: "low".to_string(),
            summary: "ok".to_string(),
            rows: vec![],
            raw_output: String::new(),
            duration_ms: 1,
            notified_email: false,
            notified_webhook: false,
        };
        let err = send_webhook_report("http://127.0.0.1:8080/api/admin", &dummy)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("SSRF"));
    }

    #[test]
    fn ops_reports_db_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::Database::open(&dir.path().join("ops.db")).unwrap();
        let rows = vec![OpsReportRow {
            category: "异常流量".to_string(),
            target: "access.log".to_string(),
            severity: "medium".to_string(),
            count: "12".to_string(),
            detail: "短时突发 502".to_string(),
            recommendation: "检查上游服务".to_string(),
        }];
        let rec = db
            .insert_ops_report(
                "ops_1",
                "每日日志巡检",
                "prompt_analysis",
                "default:logs/access.log",
                "schedule",
                "warning",
                "medium",
                "发现 12 次 502",
                &rows,
                "raw",
                320,
                true,
                false,
            )
            .unwrap();
        assert!(rec.id > 0);
        let listed = db.list_ops_reports(Some("ops_1"), 10).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].rows[0].count, "12");
        assert!(db.delete_ops_report(rec.id).unwrap());
    }
}
