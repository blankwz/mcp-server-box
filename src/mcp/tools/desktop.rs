use super::{arg_bool, arg_str, arg_u64, workspace_arg};
use crate::config::SecurityMode;
use crate::desktop;
use crate::security::{check_workspace_access, resolve_workspace_path, AuthenticatedClient};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use rmcp::model::{Content, JsonObject};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

pub(super) async fn tool_desktop_screenshot(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<Vec<Content>> {
    let window_title = arg_str(args, "window_title").map(String::from);
    let pid = arg_u64(args, "pid").map(|v| v as u32);
    let targeting_window = window_title.is_some() || pid.is_some();
    let quality = arg_u64(args, "quality").unwrap_or(75).clamp(30, 95) as u8;
    let default_max_width = if targeting_window { 1280 } else { 1600 };
    let max_width = arg_u64(args, "max_width")
        .unwrap_or(default_max_width)
        .clamp(320, 3840) as u32;
    let annotate_elements = arg_bool(args, "annotate_elements").unwrap_or(false);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    // If targeting a specific window or annotating elements, inspect UIA tree / enforce app policy
    let mut som_snap: Option<crate::desktop_uia::UiTreeSnapshot> = None;
    if targeting_window {
        if let Some(ref t) = window_title {
            crate::desktop_uia::check_desktop_app_policy(&desktop_policy, "", t)?;
        }
    }
    if annotate_elements {
        if let Ok(snap) = crate::desktop_uia::read_ui_tree(
            &desktop_policy,
            window_title.as_deref(),
            pid,
            5,
            80,
            true,
        )
        .await
        {
            state.ui_cache.store(&client.token_name, snap.clone()).await;
            som_snap = Some(snap);
        }
    }

    let mut res = desktop::capture_screenshot_with_options(desktop::ScreenshotOptions {
        quality,
        max_width,
        window_title: window_title.clone(),
        pid,
    })
    .await?;

    if let Some(ref captured_title) = res.window_title {
        crate::desktop_uia::check_desktop_app_policy(&desktop_policy, "", captured_title)?;
    }

    #[cfg(target_os = "windows")]
    {
        let elements = som_snap
            .as_ref()
            .map(|s| s.elements.as_slice())
            .unwrap_or(&[]);
        let (ox, oy, sw, sh) = if targeting_window {
            if let Some(ref s) = som_snap {
                (
                    s.window_rect.x,
                    s.window_rect.y,
                    s.window_rect.w,
                    s.window_rect.h,
                )
            } else {
                (
                    0,
                    0,
                    res.width.unwrap_or(0) as i32,
                    res.height.unwrap_or(0) as i32,
                )
            }
        } else {
            (
                0,
                0,
                res.width.unwrap_or(0) as i32,
                res.height.unwrap_or(0) as i32,
            )
        };
        let privacy_patterns = desktop_policy.all_privacy_block_patterns();
        if !elements.is_empty() || (!targeting_window && !privacy_patterns.is_empty()) {
            if let Ok(processed) = crate::desktop_uia::postprocess_windows_screenshot(
                &res.base64,
                quality,
                ox,
                oy,
                sw,
                sh,
                elements,
                &privacy_patterns,
                !targeting_window,
            )
            .await
            {
                res.base64 = processed;
            }
        }
    }

    // Audit metadata only (never log image pixel bytes)
    tracing::info!(
        window_title = ?res.window_title,
        width = ?res.width,
        height = ?res.height,
        fallback = ?res.fallback,
        annotated = som_snap.is_some(),
        "desktop_screenshot captured"
    );

    let mut summary = format!("Captured {}", res.meta);
    if let Some(fb) = &res.fallback {
        summary.push_str(&format!(" (fallback: \"{}\")", fb));
    }
    if let Some(snap) = som_snap {
        let brief: Vec<String> = snap
            .elements
            .iter()
            .take(60)
            .map(|e| format!("{} [{}] {}", e.id, e.control_type, e.name))
            .collect();
        summary.push_str(&format!(
            "\nSet-of-Mark elements ({} cached for desktop_ui_act/desktop_input):\n{}",
            snap.elements.len(),
            brief.join("\n")
        ));
    }

    Ok(vec![
        Content::image(res.base64, res.mime_type),
        Content::text(summary),
    ])
}

pub(super) async fn tool_desktop_ui_tree(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let window_title = arg_str(args, "window_title");
    let pid = arg_u64(args, "pid").map(|v| v as u32);
    let max_depth = arg_u64(args, "max_depth").unwrap_or(5).clamp(1, 10) as u32;
    let max_elements = arg_u64(args, "max_elements").unwrap_or(120).clamp(1, 300) as u32;
    let interactive_only = arg_bool(args, "interactive_only").unwrap_or(true);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    let snap = crate::desktop_uia::read_ui_tree(
        &desktop_policy,
        window_title,
        pid,
        max_depth,
        max_elements,
        interactive_only,
    )
    .await?;

    state.ui_cache.store(&client.token_name, snap.clone()).await;
    Ok(serde_json::to_string_pretty(&snap)?)
}

pub(super) async fn tool_desktop_ui_act(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let element_id = arg_str(args, "element_id")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'element_id'"))?;
    let action = arg_str(args, "action")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'action'"))?;
    let value = arg_str(args, "value");
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);
    let confirm_sensitive = arg_bool(args, "confirm_sensitive").unwrap_or(false);

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    let (snap, el) = state
        .ui_cache
        .resolve_element(&client.token_name, element_id)
        .await
        .ok_or_else(|| {
            anyhow!(
                "ELEMENT_NOT_FOUND: '{}' not found in recent desktop_ui_tree cache. Call desktop_ui_tree first.",
                element_id
            )
        })?;

    crate::desktop_uia::execute_ui_act(
        &desktop_policy,
        &snap,
        &el,
        action,
        value,
        dry_run,
        confirm_sensitive,
    )
    .await
}

pub(super) async fn tool_desktop_input(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let mode_str = arg_str(args, "mode")
        .unwrap_or("dry_run")
        .trim()
        .to_ascii_lowercase();
    let mode = match mode_str.as_str() {
        "dry_run" => crate::config::DesktopExecutionMode::DryRun,
        "drive" => crate::config::DesktopExecutionMode::Drive,
        other => bail!(
            "INVALID_ARGUMENT: mode must be 'dry_run' or 'drive', got '{}'",
            other
        ),
    };
    let confirm_sensitive = arg_bool(args, "confirm_sensitive").unwrap_or(false);

    let raw_actions = args
        .get("actions")
        .ok_or_else(|| anyhow!("INVALID_ARGUMENT: missing required parameter 'actions'"))?;
    let actions: Vec<crate::desktop_uia::DesktopInputAction> =
        serde_json::from_value(raw_actions.clone())
            .map_err(|e| anyhow!("INVALID_ARGUMENT: invalid 'actions' array: {}", e))?;

    let desktop_policy = {
        let cfg = state.config.read().await;
        cfg.get_policy(&client.policy_id)
            .map(|p| p.desktop_policy.clone())
            .unwrap_or_default()
    };

    crate::desktop_uia::check_desktop_mode_ceiling(&desktop_policy, mode)?;
    let steps = crate::desktop_uia::resolve_and_validate_input_actions(
        &desktop_policy,
        &state.ui_cache,
        &client.token_name,
        &actions,
        confirm_sensitive,
    )
    .await?;

    if mode == crate::config::DesktopExecutionMode::DryRun {
        let lines: Vec<String> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}", i + 1, s.summary))
            .collect();
        return Ok(format!(
            "DRY_RUN ({} step(s), no OS input injected):\n{}",
            steps.len(),
            lines.join("\n")
        ));
    }

    crate::desktop_uia::execute_drive_input_steps(state, &steps).await
}

pub(super) async fn tool_desktop_close_window(args: &JsonObject) -> Result<String> {
    let opts = desktop::CloseWindowOptions {
        window_title: arg_str(args, "window_title").map(String::from),
        pid: arg_u64(args, "pid").map(|v| v as u32),
        process_name: arg_str(args, "process_name").map(String::from),
        wait_ms: arg_u64(args, "wait_ms"),
    };
    let res = desktop::close_desktop_window(opts).await?;
    Ok(serde_json::to_string_pretty(&res)?)
}

pub(super) async fn tool_desktop_clipboard(
    state: &Arc<AppState>,
    args: &JsonObject,
) -> Result<String> {
    let action = arg_str(args, "action")
        .ok_or_else(|| anyhow!("missing required parameter 'action' ('read' or 'write')"))?;
    match action {
        "read" => {
            let text = desktop::clipboard_read().await?;
            Ok(text)
        }
        "write" => {
            if state.config.read().await.security.mode == SecurityMode::Readonly {
                bail!("READONLY_MODE: desktop_clipboard write is blocked while server is in global readonly mode");
            }
            let text = arg_str(args, "text")
                .ok_or_else(|| anyhow!("missing required parameter 'text' for clipboard write"))?;
            desktop::clipboard_write(text).await?;
            Ok(format!("Wrote {} bytes to system clipboard", text.len()))
        }
        other => bail!(
            "invalid clipboard action '{}': expected 'read' or 'write'",
            other
        ),
    }
}

pub(super) async fn tool_desktop_open(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let target = arg_str(args, "target")
        .ok_or_else(|| anyhow!("missing required parameter 'target'"))?
        .trim();
    if target.is_empty() {
        bail!("'target' must not be empty");
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        let parsed =
            url::Url::parse(target).map_err(|e| anyhow!("INVALID_URL: '{}': {}", target, e))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("INVALID_URL_SCHEME: only http/https allowed");
        }
        desktop::open_with_default_app(parsed.as_str()).await?;
        return Ok(format!("Opened URL '{}'", parsed.as_str()));
    }

    // Local file/folder MUST reside inside an authorized workspace
    let ws = workspace_arg(args);
    let canonical_ws = {
        let cfg = state.config.read().await;
        cfg.find_workspace(ws)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| ws.to_string())
    };
    check_workspace_access(&client.allowed_workspaces, &canonical_ws)?;

    let resolved = {
        let cfg = state.config.read().await;
        resolve_workspace_path(&cfg, &canonical_ws, target, false)?
    };
    if !resolved.abs_path.exists() {
        bail!(
            "PATH_NOT_FOUND: '{}' does not exist in workspace '{}'",
            resolved.rel_path,
            resolved.workspace_name
        );
    }
    check_desktop_open_extension(&resolved.abs_path)?;
    let abs_str = crate::config::normalize_display_path(&resolved.abs_path.to_string_lossy());
    desktop::open_with_default_app(&abs_str).await?;
    Ok(format!(
        "Opened '{}' in workspace '{}'",
        resolved.rel_path, resolved.workspace_name
    ))
}

pub(super) async fn tool_desktop_launch_app(
    state: &Arc<AppState>,
    client: &AuthenticatedClient,
    args: &JsonObject,
) -> Result<String> {
    let app_name = arg_str(args, "app_name")
        .ok_or_else(|| anyhow!("missing required parameter 'app_name'"))?
        .trim();
    if app_name.is_empty() {
        bail!("'app_name' must not be empty");
    }

    let entry = {
        let cfg = state.config.read().await;
        let policy = cfg
            .get_policy(&client.policy_id)
            .ok_or_else(|| anyhow!("POLICY_NOT_FOUND: '{}'", client.policy_id))?;
        let found = policy
            .allowed_apps
            .iter()
            .find(|a| a.alias.eq_ignore_ascii_case(app_name))
            .cloned();
        match found {
            Some(e) => e,
            None => {
                let aliases: Vec<&str> = policy
                    .allowed_apps
                    .iter()
                    .map(|a| a.alias.as_str())
                    .collect();
                bail!(
                    "APP_NOT_WHITELISTED: '{}' is not in allowed_apps {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> 受控本机应用白名单 and register an alias + executable path.",
                    app_name,
                    aliases,
                    policy.name,
                    policy.id,
                    policy.name
                );
            }
        }
    };

    let pid = desktop::launch_whitelisted_app(&entry.path, &entry.args).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "status": "launched",
        "alias": entry.alias,
        "path": entry.path,
        "pid": pid,
    }))?)
}

const BLOCKED_DESKTOP_OPEN_EXTENSIONS: &[&str] = &[
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "msc",
    "reg",
    "scr",
    "com",
    "pif",
    "msi",
    "sh",
    "bash",
    "zsh",
    "command",
    "exe",
    "lnk",
    "url",
    "py",
    "pyw",
    "jar",
    "cpl",
    "chm",
    "inf",
    "dll",
    "appref-ms",
    "settingcontent-ms",
    "iso",
    "vhd",
    "vhdx",
];

/// Block opening executable scripts or installers via `desktop_open` so it cannot be abused
/// to bypass `shell_whitelist` by writing a temporary `.bat`/`.ps1`/`.sh` file inside a workspace.
pub(super) fn check_desktop_open_extension(path: &Path) -> Result<()> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let lower = ext.to_ascii_lowercase();
        if BLOCKED_DESKTOP_OPEN_EXTENSIONS.contains(&lower.as_str()) {
            bail!(
                "DESKTOP_OPEN_BLOCKED_EXT: opening script/installer '.{}' via desktop_open is blocked to prevent bypassing shell_whitelist. Use shell_exec with a whitelisted command instead.",
                lower
            );
        }
    }
    Ok(())
}

// =========================================================================
// High-Throughput Batch Tools (Module 5)
// =========================================================================
