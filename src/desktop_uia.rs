use crate::config::{DesktopExecutionMode, DesktopPolicy};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiElementInfo {
    /// Compact handle shown to AI & rendered in Set-of-Mark overlays, e.g. "#1", "#12"
    pub id: String,
    /// UIA RuntimeId serialized as comma-separated ints for reliable background re-lookup
    #[serde(default)]
    pub runtime_id: String,
    pub control_type: String,
    pub name: String,
    #[serde(default)]
    pub automation_id: String,
    pub enabled: bool,
    #[serde(default)]
    pub is_password: bool,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub patterns: Vec<String>,
    pub rect: UiRect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiTreeSnapshot {
    pub hwnd: i64,
    pub pid: u32,
    pub process: String,
    pub window_title: String,
    pub window_rect: UiRect,
    pub elements: Vec<UiElementInfo>,
}

/// In-memory cache of the most recent `desktop_ui_tree` snapshot per token/session.
#[derive(Default)]
pub struct UiElementCache {
    by_token: tokio::sync::RwLock<HashMap<String, UiTreeSnapshot>>,
}

impl UiElementCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn store(&self, token_name: &str, snap: UiTreeSnapshot) {
        const MAX_CACHED_TOKENS: usize = 64;
        let mut map = self.by_token.write().await;
        if map.len() >= MAX_CACHED_TOKENS && !map.contains_key(token_name) {
            if let Some(evict_key) = map.keys().next().cloned() {
                map.remove(&evict_key);
            }
        }
        map.insert(token_name.to_string(), snap);
    }

    pub async fn prune_excess(&self, max_entries: usize) {
        let mut map = self.by_token.write().await;
        while map.len() > max_entries {
            if let Some(k) = map.keys().next().cloned() {
                map.remove(&k);
            } else {
                break;
            }
        }
    }

    pub async fn resolve_element(
        &self,
        token_name: &str,
        element_id: &str,
    ) -> Option<(UiTreeSnapshot, UiElementInfo)> {
        let norm = normalize_element_id(element_id);
        let map = self.by_token.read().await;
        let snap = map.get(token_name)?;
        let el = snap.elements.iter().find(|e| e.id == norm)?.clone();
        Some((snap.clone(), el))
    }
}

pub fn normalize_element_id(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('#') {
        t.to_string()
    } else {
        format!("#{}", t)
    }
}

// ============================================================
// Desktop Policy & Safety Gates
// ============================================================

pub fn check_desktop_mode_ceiling(
    policy: &DesktopPolicy,
    requested: DesktopExecutionMode,
) -> Result<()> {
    if requested > policy.max_mode {
        bail!(
            "DESKTOP_MODE_DENIED: requested mode '{:?}' exceeds policy ceiling '{:?}'",
            requested,
            policy.max_mode
        );
    }
    Ok(())
}

pub fn check_desktop_app_policy(
    policy: &DesktopPolicy,
    process_name: &str,
    window_title: &str,
) -> Result<()> {
    let proc_lower = process_name.trim().to_ascii_lowercase();
    let proc_stem = proc_lower.strip_suffix(".exe").unwrap_or(&proc_lower);
    let title_lower = window_title.trim().to_lowercase();

    for ex in &policy.excluded_apps {
        let pat = ex.trim().to_lowercase();
        if pat.is_empty() {
            continue;
        }
        let pat_stem = pat.strip_suffix(".exe").unwrap_or(&pat);
        if (!proc_lower.is_empty() && (proc_lower.contains(&pat) || proc_stem == pat_stem))
            || (!title_lower.is_empty() && title_lower.contains(&pat))
        {
            bail!(
                "DESKTOP_APP_EXCLUDED: target window '{}' (process '{}') matches privacy denylist '{}'",
                window_title,
                process_name,
                ex
            );
        }
    }

    if !title_lower.is_empty() {
        for kw in &policy.blocked_window_keywords {
            let pat = kw.trim().to_lowercase();
            if !pat.is_empty() && title_lower.contains(&pat) {
                bail!(
                    "DESKTOP_SENSITIVE_WINDOW_BLOCKED: target window '{}' (process '{}') matches blocked site/window keyword '{}'",
                    window_title,
                    process_name,
                    kw.trim()
                );
            }
        }
    }

    if !policy.allowed_apps.is_empty() {
        let matched = policy.allowed_apps.iter().any(|allow| {
            let pat = allow.trim().to_ascii_lowercase();
            if pat.is_empty() {
                return false;
            }
            let pat_stem = pat.strip_suffix(".exe").unwrap_or(&pat);
            (!proc_lower.is_empty() && (proc_lower.contains(&pat) || proc_stem == pat_stem))
                || (!title_lower.is_empty() && title_lower.contains(&pat))
        });
        if !matched {
            bail!(
                "DESKTOP_APP_NOT_ALLOWED: target window '{}' (process '{}') is not in allowed_apps",
                window_title,
                process_name
            );
        }
    }

    Ok(())
}

pub fn check_sensitive_action_keywords(
    policy: &DesktopPolicy,
    label: &str,
    confirm_sensitive: bool,
) -> Result<()> {
    if confirm_sensitive {
        return Ok(());
    }
    let lower = label.trim().to_lowercase();
    if lower.is_empty() {
        return Ok(());
    }
    for kw in &policy.sensitive_action_keywords {
        let k = kw.trim().to_lowercase();
        if !k.is_empty() && lower.contains(&k) {
            bail!(
                "SENSITIVE_ACTION_BLOCKED: target '{}' matches sensitive keyword '{}'. Ask the user for explicit confirmation before retrying with confirm_sensitive=true.",
                label.trim(),
                kw.trim()
            );
        }
    }
    Ok(())
}

pub fn normalize_hotkey(raw: &str) -> String {
    let mut mods: Vec<&str> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for part in raw.split('+') {
        let p = part.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        match p.as_str() {
            "control" | "ctrl" => {
                if !mods.contains(&"ctrl") {
                    mods.push("ctrl");
                }
            }
            "alt" | "menu" | "option" => {
                if !mods.contains(&"alt") {
                    mods.push("alt");
                }
            }
            "shift" => {
                if !mods.contains(&"shift") {
                    mods.push("shift");
                }
            }
            "win" | "windows" | "meta" | "super" | "cmd" | "command" => {
                if !mods.contains(&"win") {
                    mods.push("win");
                }
            }
            "delete" => keys.push("del".to_string()),
            "escape" => keys.push("esc".to_string()),
            "return" => keys.push("enter".to_string()),
            other => keys.push(other.to_string()),
        }
    }
    mods.sort_unstable();
    let mut all: Vec<String> = mods.into_iter().map(String::from).collect();
    all.extend(keys);
    all.join("+")
}

pub fn check_blocked_hotkeys(policy: &DesktopPolicy, hotkey: &str) -> Result<()> {
    let norm = normalize_hotkey(hotkey);
    if norm.is_empty() {
        bail!("INVALID_ARGUMENT: hotkey must not be empty");
    }
    for blocked in &policy.blocked_hotkeys {
        if normalize_hotkey(blocked) == norm {
            bail!(
                "HOTKEY_BLOCKED: hotkey '{}' is blocked by desktop policy",
                hotkey
            );
        }
    }
    Ok(())
}

// ============================================================
// Drive Mode Input Action Types
// ============================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DesktopInputAction {
    /// "click" | "double_click" | "right_click" | "type" | "hotkey" | "scroll" | "sleep"
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub element_id: Option<String>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub delta: Option<i32>,
    #[serde(default)]
    pub ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedInputStep {
    pub kind: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub text: Option<String>,
    pub keys: Option<String>,
    pub delta: Option<i32>,
    pub ms: Option<u64>,
    pub summary: String,
}

/// Validate and resolve a batch of `desktop_input` actions against `DesktopPolicy` and `UiElementCache`.
pub async fn resolve_and_validate_input_actions(
    policy: &DesktopPolicy,
    cache: &UiElementCache,
    token_name: &str,
    actions: &[DesktopInputAction],
    confirm_sensitive: bool,
) -> Result<Vec<ResolvedInputStep>> {
    if actions.is_empty() {
        bail!("INVALID_ARGUMENT: 'actions' array must not be empty");
    }
    if actions.len() > 50 {
        bail!("INVALID_ARGUMENT: at most 50 actions per desktop_input call");
    }

    let mut steps = Vec::with_capacity(actions.len());
    for (idx, act) in actions.iter().enumerate() {
        let kind = act.kind.trim().to_ascii_lowercase();
        match kind.as_str() {
            "click" | "double_click" | "right_click" => {
                let (tx, ty, summary) = if let Some(eid) = act.element_id.as_deref() {
                    let (snap, el) = cache
                        .resolve_element(token_name, eid)
                        .await
                        .ok_or_else(|| {
                            anyhow!(
                                "ELEMENT_NOT_FOUND: '{}' not found in recent desktop_ui_tree cache. Call desktop_ui_tree first.",
                                eid
                            )
                        })?;
                    check_desktop_app_policy(policy, &snap.process, &snap.window_title)?;
                    check_sensitive_action_keywords(policy, &el.name, confirm_sensitive)?;
                    let cx = el.rect.x + el.rect.w / 2;
                    let cy = el.rect.y + el.rect.h / 2;
                    (
                        cx,
                        cy,
                        format!("{} {} '{}' at ({}, {})", kind, el.id, el.name, cx, cy),
                    )
                } else if let (Some(x), Some(y)) = (act.x, act.y) {
                    if !policy.allow_raw_coordinates {
                        bail!(
                            "RAW_COORDINATES_DENIED: action[{}] uses raw coordinates ({}, {}), which is disabled by policy. Call desktop_ui_tree and pass element_id instead, or enable allow_raw_coordinates in Desktop Policy.",
                            idx,
                            x,
                            y
                        );
                    }
                    (x, y, format!("{} raw ({}, {})", kind, x, y))
                } else {
                    bail!(
                        "INVALID_ARGUMENT: action[{}] '{}' requires element_id (or x,y when allow_raw_coordinates=true)",
                        idx,
                        kind
                    );
                };
                steps.push(ResolvedInputStep {
                    kind,
                    x: Some(tx),
                    y: Some(ty),
                    text: None,
                    keys: None,
                    delta: None,
                    ms: None,
                    summary,
                });
            }
            "type" => {
                let text = act.text.clone().ok_or_else(|| {
                    anyhow!("INVALID_ARGUMENT: action[{}] 'type' requires 'text'", idx)
                })?;
                let preview: String = text.chars().take(40).collect();
                steps.push(ResolvedInputStep {
                    kind,
                    x: None,
                    y: None,
                    text: Some(text),
                    keys: None,
                    delta: None,
                    ms: None,
                    summary: format!("type {:?}", preview),
                });
            }
            "hotkey" => {
                let keys = act
                    .keys
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        anyhow!("INVALID_ARGUMENT: action[{}] 'hotkey' requires 'keys'", idx)
                    })?;
                check_blocked_hotkeys(policy, keys)?;
                let norm = normalize_hotkey(keys);
                steps.push(ResolvedInputStep {
                    kind,
                    x: None,
                    y: None,
                    text: None,
                    keys: Some(norm.clone()),
                    delta: None,
                    ms: None,
                    summary: format!("hotkey {}", norm),
                });
            }
            "scroll" => {
                let delta = act.delta.unwrap_or(-120).clamp(-2400, 2400);
                let (sx, sy) = if let Some(eid) = act.element_id.as_deref() {
                    let (snap, el) = cache
                        .resolve_element(token_name, eid)
                        .await
                        .ok_or_else(|| anyhow!("ELEMENT_NOT_FOUND: '{}' not in cache", eid))?;
                    check_desktop_app_policy(policy, &snap.process, &snap.window_title)?;
                    (
                        Some(el.rect.x + el.rect.w / 2),
                        Some(el.rect.y + el.rect.h / 2),
                    )
                } else {
                    (act.x, act.y)
                };
                steps.push(ResolvedInputStep {
                    kind,
                    x: sx,
                    y: sy,
                    text: None,
                    keys: None,
                    delta: Some(delta),
                    ms: None,
                    summary: format!("scroll delta={}", delta),
                });
            }
            "sleep" => {
                let ms = act.ms.unwrap_or(200).clamp(10, 5000);
                steps.push(ResolvedInputStep {
                    kind,
                    x: None,
                    y: None,
                    text: None,
                    keys: None,
                    delta: None,
                    ms: Some(ms),
                    summary: format!("sleep {}ms", ms),
                });
            }
            other => bail!("INVALID_ARGUMENT: unsupported action type '{}'", other),
        }
    }
    Ok(steps)
}

// ============================================================
// Windows PowerShell / .NET UIA & SendInput Implementations
// ============================================================

#[cfg(target_os = "windows")]
async fn run_powershell_sta(script: &str, timeout_secs: u64) -> Result<String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let script_path = std::env::temp_dir().join(format!("mcp_uia_{}.ps1", uuid::Uuid::new_v4()));

    // Write UTF-8 with BOM so Windows PowerShell 5.1 parses Unicode & here-strings reliably via -File
    let mut bytes = Vec::with_capacity(script.len() + 128);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(
        b"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r\n$OutputEncoding = [System.Text.Encoding]::UTF8\r\n",
    );
    bytes.extend_from_slice(script.as_bytes());
    tokio::fs::write(&script_path, &bytes)
        .await
        .map_err(|e| anyhow!("failed to write temp UIA script: {}", e))?;

    let run_res = async {
        let child = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| anyhow!("failed to spawn powershell for UIA: {}", e))?;

        let output =
            tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
                .await
                .map_err(|_| {
                    anyhow!("Windows UIA operation timed out after {}s", timeout_secs)
                })??;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success() {
            bail!(
                "Windows UIA command failed (exit={}): {}",
                output.status.code().unwrap_or(-1),
                if !stderr.is_empty() { stderr } else { stdout }
            );
        }
        if stdout.is_empty() && !stderr.is_empty() {
            bail!("Windows UIA command returned empty output: {}", stderr);
        }
        Ok(stdout)
    }
    .await;

    let _ = tokio::fs::remove_file(&script_path).await;
    run_res
}

#[cfg(target_os = "windows")]
fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Read UIA control tree of a target window (or foreground window), enforcing `DesktopPolicy`.
pub async fn read_ui_tree(
    policy: &DesktopPolicy,
    window_title: Option<&str>,
    pid: Option<u32>,
    max_depth: u32,
    max_elements: u32,
    interactive_only: bool,
) -> Result<UiTreeSnapshot> {
    let max_depth = max_depth.clamp(1, 10);
    let max_elements = max_elements.clamp(1, 300);

    #[cfg(target_os = "windows")]
    {
        let title_arg = window_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ps_single_quote)
            .unwrap_or_else(|| "$null".to_string());
        let pid_arg = pid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "0".to_string());
        let redact_pw = if policy.redact_passwords {
            "$true"
        } else {
            "$false"
        };
        let interactive_flag = if interactive_only { "$true" } else { "$false" };

        let script = format!(
            r##"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class UiaWin32 {{
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
}}
"@
[UiaWin32]::SetProcessDPIAware() | Out-Null

$targetTitle = {title_arg}
$targetPid = {pid_arg}
$maxDepth = {max_depth}
$maxElements = {max_elements}
$redactPw = {redact_pw}
$interactiveOnly = {interactive_flag}

$foundHwnd = [IntPtr]::Zero
$foundPid = 0
$foundTitle = ""

if ($targetPid -gt 0 -or $null -ne $targetTitle) {{
    $cb = [UiaWin32+EnumWindowsProc]{{
        param($hWnd, $lParam)
        if (-not [UiaWin32]::IsWindowVisible($hWnd)) {{ return $true }}
        $sb = New-Object System.Text.StringBuilder 512
        [void][UiaWin32]::GetWindowText($hWnd, $sb, 512)
        $t = $sb.ToString()
        if ([string]::IsNullOrWhiteSpace($t)) {{ return $true }}
        [uint32]$p = 0
        [void][UiaWin32]::GetWindowThreadProcessId($hWnd, [ref]$p)
        $matchPid = ($targetPid -le 0) -or ($p -eq $targetPid)
        $matchTitle = ($null -eq $targetTitle) -or ($t.IndexOf($targetTitle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0)
        if ($matchPid -and $matchTitle) {{
            $script:foundHwnd = $hWnd
            $script:foundPid = $p
            $script:foundTitle = $t
            return $false
        }}
        return $true
    }}
    [void][UiaWin32]::EnumWindows($cb, [IntPtr]::Zero)
}} else {{
    $foundHwnd = [UiaWin32]::GetForegroundWindow()
    if ($foundHwnd -ne [IntPtr]::Zero) {{
        [uint32]$p = 0
        [void][UiaWin32]::GetWindowThreadProcessId($foundHwnd, [ref]$p)
        $foundPid = $p
        $sb = New-Object System.Text.StringBuilder 512
        [void][UiaWin32]::GetWindowText($foundHwnd, $sb, 512)
        $foundTitle = $sb.ToString()
    }}
}}

if ($foundHwnd -eq [IntPtr]::Zero) {{
    Write-Error "WINDOW_NOT_FOUND: no matching visible window found"
    exit 1
}}

$procName = ""
try {{ $procName = (Get-Process -Id $foundPid -ErrorAction Stop).ProcessName }} catch {{}}

$root = [System.Windows.Automation.AutomationElement]::FromHandle($foundHwnd)
$wr = $root.Current.BoundingRectangle
$wrValid = (-not [double]::IsInfinity($wr.X)) -and (-not [double]::IsNaN($wr.X)) -and (-not [double]::IsInfinity($wr.Width)) -and (-not [double]::IsNaN($wr.Width)) -and ($wr.Width -ge 0) -and ($wr.Height -ge 0)
$winRect = if ($wrValid) {{
    @{{
        x = [int][Math]::Round($wr.X)
        y = [int][Math]::Round($wr.Y)
        w = [int][Math]::Round($wr.Width)
        h = [int][Math]::Round($wr.Height)
    }}
}} else {{
    @{{ x = 0; y = 0; w = 0; h = 0 }}
}}

$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$results = New-Object System.Collections.Generic.List[object]
$queue = New-Object System.Collections.Generic.Queue[object]
$queue.Enqueue(@($root, 0))
$idx = 0

while ($queue.Count -gt 0 -and $results.Count -lt $maxElements) {{
    $pair = $queue.Dequeue()
    $el = $pair[0]
    $depth = $pair[1]

    if ($depth -gt 0) {{
        try {{
            $cur = $el.Current
            $rect = $cur.BoundingRectangle
            $validRect = (-not [double]::IsInfinity($rect.Width)) -and (-not [double]::IsNaN($rect.Width)) -and ($rect.Width -gt 1) -and ($rect.Height -gt 1) -and (-not $cur.IsOffscreen)
            if ($validRect) {{
                $ctRaw = $cur.ControlType.ProgrammaticName
                $ct = $ctRaw -replace '^ControlType\.', ''
                $name = if ($null -ne $cur.Name) {{ $cur.Name.Trim() }} else {{ "" }}
                $aid = if ($null -ne $cur.AutomationId) {{ $cur.AutomationId.Trim() }} else {{ "" }}
                $isPw = [bool]$cur.IsPassword

                $pats = New-Object System.Collections.Generic.List[string]
                $valText = $null
                $hasValue = $false
                try {{
                    foreach ($sp in $el.GetSupportedPatterns()) {{
                        if ($sp.Id -eq [System.Windows.Automation.InvokePattern]::Pattern.Id) {{ $pats.Add("invoke") }}
                        elseif ($sp.Id -eq [System.Windows.Automation.TogglePattern]::Pattern.Id) {{ $pats.Add("toggle") }}
                        elseif ($sp.Id -eq [System.Windows.Automation.SelectionItemPattern]::Pattern.Id) {{ $pats.Add("select") }}
                        elseif ($sp.Id -eq [System.Windows.Automation.ExpandCollapsePattern]::Pattern.Id) {{ $pats.Add("expand") }}
                        elseif ($sp.Id -eq [System.Windows.Automation.ValuePattern]::Pattern.Id) {{ $pats.Add("value"); $hasValue = $true }}
                    }}
                }} catch {{}}
                if ($hasValue) {{
                    if ($isPw -and $redactPw) {{
                        $valText = "[REDACTED_PASSWORD]"
                    }} else {{
                        try {{
                            $vp = $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
                            $v = $vp.Current.Value
                            if ($null -ne $v -and $v.Length -gt 120) {{ $v = $v.Substring(0, 120) + "..." }}
                            $valText = $v
                        }} catch {{}}
                    }}
                }} elseif ($isPw -and $redactPw) {{
                    $valText = "[REDACTED_PASSWORD]"
                }}

                $isInteractive = ($pats.Count -gt 0) -or ($ct -in @("Button","Edit","ComboBox","CheckBox","RadioButton","MenuItem","TabItem","Hyperlink","ListItem","TreeItem","Slider"))
                if ((-not $interactiveOnly) -or $isInteractive) {{
                    if (-not [string]::IsNullOrWhiteSpace($name) -or -not [string]::IsNullOrWhiteSpace($aid) -or $pats.Count -gt 0) {{
                        $idx++
                        $rid = ""
                        try {{
                            $arr = $el.GetRuntimeId()
                            if ($null -ne $arr) {{ $rid = ($arr -join ",") }}
                        }} catch {{}}
                        $results.Add(@{{
                            id = "#$idx"
                            runtime_id = $rid
                            control_type = $ct
                            name = $name
                            automation_id = $aid
                            enabled = [bool]$cur.IsEnabled
                            is_password = $isPw
                            value = $valText
                            patterns = $pats.ToArray()
                            rect = @{{
                                x = [int][Math]::Round($rect.X)
                                y = [int][Math]::Round($rect.Y)
                                w = [int][Math]::Round($rect.Width)
                                h = [int][Math]::Round($rect.Height)
                            }}
                        }})
                    }}
                }}
            }}
        }} catch {{}}
    }}

    if ($depth -lt $maxDepth) {{
        try {{
            $child = $walker.GetFirstChild($el)
            while ($null -ne $child) {{
                $queue.Enqueue(@($child, ($depth + 1)))
                $child = $walker.GetNextSibling($child)
            }}
        }} catch {{}}
    }}
}}

$out = @{{
    hwnd = $foundHwnd.ToInt64()
    pid = [uint32]$foundPid
    process = $procName
    window_title = $foundTitle
    window_rect = $winRect
    elements = $results.ToArray()
}}
$out | ConvertTo-Json -Depth 6 -Compress
"##
        );

        let stdout = run_powershell_sta(&script, 25).await?;
        let snap: UiTreeSnapshot = serde_json::from_str(&stdout).map_err(|e| {
            anyhow!(
                "failed to parse UIA tree JSON: {} (raw: {})",
                e,
                stdout.chars().take(200).collect::<String>()
            )
        })?;

        // Enforce DesktopPolicy app allow/exclude list BEFORE returning to AI
        check_desktop_app_policy(policy, &snap.process, &snap.window_title)?;
        Ok(snap)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            policy,
            window_title,
            pid,
            max_depth,
            max_elements,
            interactive_only,
        );
        bail!("UNSUPPORTED_OS: native desktop_ui_tree is currently implemented for Windows (on macOS, mount Freefall via Upstream MCP Proxy)")
    }
}

/// Execute a Background-mode UIA action on a cached element without moving the mouse cursor.
pub async fn execute_ui_act(
    policy: &DesktopPolicy,
    snap: &UiTreeSnapshot,
    el: &UiElementInfo,
    action: &str,
    value: Option<&str>,
    dry_run: bool,
    confirm_sensitive: bool,
) -> Result<String> {
    let required_mode = if dry_run {
        DesktopExecutionMode::DryRun
    } else {
        DesktopExecutionMode::Background
    };
    check_desktop_mode_ceiling(policy, required_mode)?;
    check_desktop_app_policy(policy, &snap.process, &snap.window_title)?;

    let act = action.trim().to_ascii_lowercase();
    if !matches!(
        act.as_str(),
        "invoke" | "set_value" | "focus" | "toggle" | "select" | "expand" | "collapse"
    ) {
        bail!(
            "INVALID_ARGUMENT: action must be one of invoke, set_value, focus, toggle, select, expand, collapse"
        );
    }

    if act == "set_value" && value.is_none() {
        bail!("INVALID_ARGUMENT: 'value' is required for set_value action");
    }
    if el.is_password && act == "set_value" && !confirm_sensitive {
        bail!(
            "SENSITIVE_ACTION_BLOCKED: refusing to write into password field '{}' without confirm_sensitive=true",
            el.id
        );
    }
    if act != "focus" {
        check_sensitive_action_keywords(policy, &el.name, confirm_sensitive)?;
    }

    if dry_run {
        return Ok(format!(
            "DRY_RUN: would execute UIA '{}' on {} ({} '{}') in window '{}' (process={}, hwnd={})",
            act, el.id, el.control_type, el.name, snap.window_title, snap.process, snap.hwnd
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let rid_arg = ps_single_quote(&el.runtime_id);
        let name_arg = ps_single_quote(&el.name);
        let aid_arg = ps_single_quote(&el.automation_id);
        let act_arg = ps_single_quote(&act);
        let val_arg = ps_single_quote(value.unwrap_or(""));
        let hwnd_val = snap.hwnd;

        let script = format!(
            r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$hwnd = [IntPtr]::new([int64]{hwnd_val})
$targetRid = {rid_arg}
$targetName = {name_arg}
$targetAid = {aid_arg}
$act = {act_arg}
$val = {val_arg}

$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
if ($null -eq $root) {{
    Write-Error "WINDOW_NOT_FOUND: cached window handle is no longer valid"
    exit 1
}}

$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$queue = New-Object System.Collections.Generic.Queue[object]
$queue.Enqueue($root)
$target = $null

while ($queue.Count -gt 0) {{
    $cur = $queue.Dequeue()
    try {{
        $rid = ($cur.GetRuntimeId() -join ",")
        if (-not [string]::IsNullOrEmpty($targetRid) -and $rid -eq $targetRid) {{
            $target = $cur
            break
        }}
        if ([string]::IsNullOrEmpty($targetRid)) {{
            $c = $cur.Current
            if ((-not [string]::IsNullOrEmpty($targetAid) -and $c.AutomationId -eq $targetAid) -or (-not [string]::IsNullOrEmpty($targetName) -and $c.Name -eq $targetName)) {{
                $target = $cur
                break
            }}
        }}
        $child = $walker.GetFirstChild($cur)
        while ($null -ne $child) {{
            $queue.Enqueue($child)
            $child = $walker.GetNextSibling($child)
        }}
    }} catch {{}}
}}

if ($null -eq $target) {{
    Write-Error "ELEMENT_NOT_FOUND: element no longer exists in target window; call desktop_ui_tree to refresh"
    exit 1
}}

[object]$pObj = $null
switch ($act) {{
    "invoke" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pObj)) {{
            $pObj.Invoke()
        }} elseif ($target.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pObj)) {{
            $pObj.Select()
        }} elseif ($target.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pObj)) {{
            $pObj.Toggle()
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support Invoke/Select/Toggle"
            exit 1
        }}
    }}
    "set_value" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pObj)) {{
            $pObj.SetValue($val)
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support ValuePattern"
            exit 1
        }}
    }}
    "focus" {{
        $target.SetFocus()
    }}
    "toggle" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pObj)) {{
            $pObj.Toggle()
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support TogglePattern"
            exit 1
        }}
    }}
    "select" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pObj)) {{
            $pObj.Select()
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support SelectionItemPattern"
            exit 1
        }}
    }}
    "expand" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pObj)) {{
            $pObj.Expand()
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support ExpandCollapsePattern"
            exit 1
        }}
    }}
    "collapse" {{
        if ($target.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pObj)) {{
            $pObj.Collapse()
        }} else {{
            Write-Error "PATTERN_UNSUPPORTED: element does not support ExpandCollapsePattern"
            exit 1
        }}
    }}
}}
Write-Output "OK"
"#
        );

        let _ = run_powershell_sta(&script, 15).await?;
        Ok(format!(
            "OK (Background UIA): executed '{}' on {} ({} '{}') in '{}' without moving mouse cursor",
            act, el.id, el.control_type, el.name, snap.window_title
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        bail!("UNSUPPORTED_OS: native desktop_ui_act is currently implemented for Windows")
    }
}

/// Overlay Set-of-Mark numbered boxes (`#1`, `#2`, ...) and/or opaque privacy masks onto a JPEG screenshot (Windows).
#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
pub async fn postprocess_windows_screenshot(
    base64_jpeg: &str,
    quality: u8,
    origin_x: i32,
    origin_y: i32,
    src_w: i32,
    src_h: i32,
    elements: &[UiElementInfo],
    excluded_apps: &[String],
    mask_excluded_fullscreen: bool,
) -> Result<String> {
    if elements.is_empty() && (!mask_excluded_fullscreen || excluded_apps.is_empty()) {
        return Ok(base64_jpeg.to_string());
    }

    let tmp_in =
        std::env::temp_dir().join(format!("mcp_som_in_{}.jpg", uuid::Uuid::new_v4().simple()));
    let tmp_out =
        std::env::temp_dir().join(format!("mcp_som_out_{}.jpg", uuid::Uuid::new_v4().simple()));
    let raw_bytes =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, base64_jpeg)?;
    tokio::fs::write(&tmp_in, &raw_bytes).await?;

    let elems_json = serde_json::to_string(elements)?;
    let ex_json = serde_json::to_string(excluded_apps)?;
    let mask_flag = if mask_excluded_fullscreen {
        "$true"
    } else {
        "$false"
    };

    let script = format!(
        r#"
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class MaskWin32 {{
    [StructLayout(LayoutKind.Sequential)] public struct RECT {{ public int Left; public int Top; public int Right; public int Bottom; }}
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
}}
"@
[MaskWin32]::SetProcessDPIAware() | Out-Null

$inPath = {in_path}
$outPath = {out_path}
$originX = {origin_x}
$originY = {origin_y}
$srcW = {src_w}
$srcH = {src_h}
$quality = {quality}
$maskFullscreen = {mask_flag}
$elems = {elems_json} | ConvertFrom-Json
$excluded = {ex_json} | ConvertFrom-Json

$img = [System.Drawing.Image]::FromFile($inPath)
$bmp = New-Object System.Drawing.Bitmap($img.Width, $img.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.DrawImage($img, 0, 0, $img.Width, $img.Height)
$img.Dispose()

$scaleX = if ($srcW -gt 0) {{ $bmp.Width / [double]$srcW }} else {{ 1.0 }}
$scaleY = if ($srcH -gt 0) {{ $bmp.Height / [double]$srcH }} else {{ 1.0 }}

if ($maskFullscreen -and $excluded.Count -gt 0) {{
    $blackBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 18, 18, 22))
    $maskFont = New-Object System.Drawing.Font("Segoe UI", 12, [System.Drawing.FontStyle]::Bold)
    $whiteBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
    $cb = [MaskWin32+EnumWindowsProc]{{
        param($hWnd, $lParam)
        if (-not [MaskWin32]::IsWindowVisible($hWnd) -or [MaskWin32]::IsIconic($hWnd)) {{ return $true }}
        $sb = New-Object System.Text.StringBuilder 256
        [void][MaskWin32]::GetWindowText($hWnd, $sb, 256)
        $t = $sb.ToString()
        [uint32]$p = 0
        [void][MaskWin32]::GetWindowThreadProcessId($hWnd, [ref]$p)
        $pn = ""
        try {{ $pn = (Get-Process -Id $p -ErrorAction Stop).ProcessName }} catch {{}}
        $hit = $false
        foreach ($ex in $excluded) {{
            $e = $ex.ToLowerInvariant().Replace(".exe","")
            if ([string]::IsNullOrWhiteSpace($e)) {{ continue }}
            if (($pn.ToLowerInvariant().Contains($e)) -or ($t.ToLowerInvariant().Contains($e))) {{ $hit = $true; break }}
        }}
        if ($hit) {{
            $r = New-Object MaskWin32+RECT
            if ([MaskWin32]::GetWindowRect($hWnd, [ref]$r)) {{
                $rx = [int](($r.Left - $originX) * $scaleX)
                $ry = [int](($r.Top - $originY) * $scaleY)
                $rw = [int](($r.Right - $r.Left) * $scaleX)
                $rh = [int](($r.Bottom - $r.Top) * $scaleY)
                if ($rw -gt 4 -and $rh -gt 4) {{
                    $g.FillRectangle($blackBrush, $rx, $ry, $rw, $rh)
                    $g.DrawString("[PRIVACY MASKED]", $maskFont, $whiteBrush, [float]($rx + 8), [float]($ry + 8))
                }}
            }}
        }}
        return $true
    }}
    [void][MaskWin32]::EnumWindows($cb, [IntPtr]::Zero)
    $blackBrush.Dispose(); $maskFont.Dispose(); $whiteBrush.Dispose()
}}

if ($elems.Count -gt 0) {{
    $pen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(220, 239, 68, 68), 2)
    $bgBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(230, 220, 38, 38))
    $txtBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
    $font = New-Object System.Drawing.Font("Consolas", 9, [System.Drawing.FontStyle]::Bold)
    foreach ($el in $elems) {{
        $rx = [int](($el.rect.x - $originX) * $scaleX)
        $ry = [int](($el.rect.y - $originY) * $scaleY)
        $rw = [int]($el.rect.w * $scaleX)
        $rh = [int]($el.rect.h * $scaleY)
        if ($rw -lt 4 -or $rh -lt 4) {{ continue }}
        if ($rx -ge $bmp.Width -or $ry -ge $bmp.Height -or ($rx + $rw) -le 0 -or ($ry + $rh) -le 0) {{ continue }}
        $g.DrawRectangle($pen, $rx, $ry, $rw, $rh)
        $label = $el.id
        $sz = $g.MeasureString($label, $font)
        $bx = [Math]::Max(0, $rx)
        $by = [Math]::Max(0, $ry - [int]$sz.Height)
        $g.FillRectangle($bgBrush, $bx, $by, [int]$sz.Width + 2, [int]$sz.Height)
        $g.DrawString($label, $font, $txtBrush, [float]($bx + 1), [float]$by)
    }}
    $pen.Dispose(); $bgBrush.Dispose(); $txtBrush.Dispose(); $font.Dispose()
}}

$g.Dispose()
$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object {{ $_.MimeType -eq 'image/jpeg' }} | Select-Object -First 1
$ep = New-Object System.Drawing.Imaging.EncoderParameters(1)
$ep.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, [long]$quality)
$bmp.Save($outPath, $codec, $ep)
$bmp.Dispose()
Write-Output "OK"
"#,
        in_path = ps_single_quote(&tmp_in.to_string_lossy()),
        out_path = ps_single_quote(&tmp_out.to_string_lossy()),
        elems_json = ps_single_quote(&elems_json),
        ex_json = ps_single_quote(&ex_json),
    );

    let res = run_powershell_sta(&script, 20).await;
    let out_b64 = if res.is_ok() && tmp_out.exists() {
        let out_bytes = tokio::fs::read(&tmp_out).await?;
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &out_bytes)
    } else {
        base64_jpeg.to_string()
    };
    let _ = tokio::fs::remove_file(&tmp_in).await;
    let _ = tokio::fs::remove_file(&tmp_out).await;
    Ok(out_b64)
}

/// Execute a validated batch of `desktop_input` steps in Drive mode (Windows `SendInput`) with user-takeover detection.
pub async fn execute_drive_input_steps(
    state: &Arc<AppState>,
    steps: &[ResolvedInputStep],
) -> Result<String> {
    if state.config.read().await.security.kill_switch {
        bail!("KILLED_BY_KILL_SWITCH: kill switch is active");
    }

    #[cfg(target_os = "windows")]
    {
        let steps_json = serde_json::to_string(steps)?;
        let script = format!(
            r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Threading;
public class DriveInput {{
    [StructLayout(LayoutKind.Sequential)] public struct POINT {{ public int X; public int Y; }}
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT lpPoint);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vKey);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);

    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT {{
        public uint type;
        public INPUTUNION u;
    }}
    [StructLayout(LayoutKind.Explicit)]
    public struct INPUTUNION {{
        [FieldOffset(0)] public KEYBDINPUT ki;
    }}
    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT {{
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint time;
        public IntPtr dwExtraInfo;
    }}
    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

    public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
    public const uint MOUSEEVENTF_LEFTUP = 0x0004;
    public const uint MOUSEEVENTF_RIGHTDOWN = 0x0008;
    public const uint MOUSEEVENTF_RIGHTUP = 0x0010;
    public const uint MOUSEEVENTF_WHEEL = 0x0800;
    public const uint KEYEVENTF_KEYUP = 0x0002;
    public const uint KEYEVENTF_UNICODE = 0x0004;

    public static bool EscPressed() {{
        return (GetAsyncKeyState(0x1B) & 0x8000) != 0;
    }}

    public static void SendUnicodeString(string text) {{
        foreach (char c in text) {{
            INPUT[] inputs = new INPUT[2];
            inputs[0].type = 1;
            inputs[0].u.ki.wScan = (ushort)c;
            inputs[0].u.ki.dwFlags = KEYEVENTF_UNICODE;
            inputs[1].type = 1;
            inputs[1].u.ki.wScan = (ushort)c;
            inputs[1].u.ki.dwFlags = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;
            SendInput(2, inputs, Marshal.SizeOf(typeof(INPUT)));
            Thread.Sleep(5);
        }}
    }}
}}
"@
[DriveInput]::SetProcessDPIAware() | Out-Null

function Resolve-Vk([string]$k) {{
    switch ($k.ToLowerInvariant()) {{
        "ctrl" {{ return [byte]0x11 }}
        "alt" {{ return [byte]0x12 }}
        "shift" {{ return [byte]0x10 }}
        "win" {{ return [byte]0x5B }}
        "enter" {{ return [byte]0x0D }}
        "tab" {{ return [byte]0x09 }}
        "esc" {{ return [byte]0x1B }}
        "space" {{ return [byte]0x20 }}
        "backspace" {{ return [byte]0x08 }}
        "del" {{ return [byte]0x2E }}
        "up" {{ return [byte]0x26 }}
        "down" {{ return [byte]0x28 }}
        "left" {{ return [byte]0x25 }}
        "right" {{ return [byte]0x27 }}
        "home" {{ return [byte]0x24 }}
        "end" {{ return [byte]0x23 }}
        "pageup" {{ return [byte]0x21 }}
        "pagedown" {{ return [byte]0x22 }}
        default {{
            if ($k -match '^f([1-9]|1[0-2])$') {{ return [byte](0x6F + [int]$Matches[1]) }}
            if ($k.Length -eq 1) {{ return [byte][char]$k.ToUpperInvariant() }}
            return [byte]0
        }}
    }}
}}

$steps = {steps_json} | ConvertFrom-Json
$expectedSet = $false
$expectedX = 0
$expectedY = 0
$done = 0

foreach ($s in $steps) {{
    if ([DriveInput]::EscPressed()) {{
        Write-Output "INTERRUPTED_BY_USER: Esc pressed after $done step(s)"
        exit 0
    }}
    if ($expectedSet) {{
        $pt = New-Object DriveInput+POINT
        [void][DriveInput]::GetCursorPos([ref]$pt)
        if ([Math]::Abs($pt.X - $expectedX) -gt 25 -or [Math]::Abs($pt.Y - $expectedY) -gt 25) {{
            Write-Output "INTERRUPTED_BY_USER: user moved mouse after $done step(s)"
            exit 0
        }}
    }}

    switch ($s.kind) {{
        "click" {{
            [void][DriveInput]::SetCursorPos([int]$s.x, [int]$s.y)
            Start-Sleep -Milliseconds 30
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            $expectedSet = $true; $expectedX = [int]$s.x; $expectedY = [int]$s.y
        }}
        "double_click" {{
            [void][DriveInput]::SetCursorPos([int]$s.x, [int]$s.y)
            Start-Sleep -Milliseconds 30
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 50
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            $expectedSet = $true; $expectedX = [int]$s.x; $expectedY = [int]$s.y
        }}
        "right_click" {{
            [void][DriveInput]::SetCursorPos([int]$s.x, [int]$s.y)
            Start-Sleep -Milliseconds 30
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, [UIntPtr]::Zero)
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_RIGHTUP, 0, 0, 0, [UIntPtr]::Zero)
            $expectedSet = $true; $expectedX = [int]$s.x; $expectedY = [int]$s.y
        }}
        "type" {{
            [DriveInput]::SendUnicodeString([string]$s.text)
        }}
        "hotkey" {{
            $parts = ([string]$s.keys).Split("+")
            $vks = @()
            foreach ($p in $parts) {{
                $vk = Resolve-Vk $p
                if ($vk -ne 0) {{ $vks += $vk }}
            }}
            foreach ($vk in $vks) {{ [DriveInput]::keybd_event($vk, 0, 0, [UIntPtr]::Zero) }}
            Start-Sleep -Milliseconds 25
            for ($i = $vks.Count - 1; $i -ge 0; $i--) {{
                [DriveInput]::keybd_event($vks[$i], 0, [DriveInput]::KEYEVENTF_KEYUP, [UIntPtr]::Zero)
            }}
        }}
        "scroll" {{
            if ($null -ne $s.x -and $null -ne $s.y) {{
                [void][DriveInput]::SetCursorPos([int]$s.x, [int]$s.y)
                $expectedSet = $true; $expectedX = [int]$s.x; $expectedY = [int]$s.y
            }}
            [DriveInput]::mouse_event([DriveInput]::MOUSEEVENTF_WHEEL, 0, 0, [int]$s.delta, [UIntPtr]::Zero)
        }}
        "sleep" {{
            Start-Sleep -Milliseconds ([int]$s.ms)
        }}
    }}
    $done++
    Start-Sleep -Milliseconds 30
}}
Write-Output "OK: executed $done/$($steps.Count) drive input step(s)"
"#,
            steps_json = ps_single_quote(&steps_json),
        );

        let out = run_powershell_sta(&script, 30).await?;
        if out.starts_with("INTERRUPTED_BY_USER:") {
            bail!("{}", out);
        }
        Ok(out)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = steps;
        bail!(
            "UNSUPPORTED_OS: native desktop_input Drive mode is currently implemented for Windows"
        )
    }
}

// ============================================================
// Physical Emergency Stop: Double-Esc -> Kill Switch (Windows)
// ============================================================

#[cfg(target_os = "windows")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
}

/// Spawn a lightweight background monitor on Windows that triggers Kill Switch
/// when the user presses `Esc` twice within 800ms (rising-edge detection).
pub fn spawn_double_esc_watcher(state: Arc<AppState>) {
    #[cfg(target_os = "windows")]
    {
        tokio::spawn(async move {
            const VK_ESCAPE: i32 = 0x1B;
            const WINDOW_MS: u128 = 800;
            let mut was_down = false;
            let mut last_press: Option<std::time::Instant> = None;

            loop {
                tokio::time::sleep(Duration::from_millis(30)).await;
                let is_down = unsafe { (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0 };
                if is_down && !was_down {
                    let now = std::time::Instant::now();
                    if let Some(prev) = last_press {
                        if now.duration_since(prev).as_millis() <= WINDOW_MS {
                            last_press = None;
                            let already_active = state.config.read().await.security.kill_switch;
                            if !already_active {
                                tracing::warn!(
                                    "EMERGENCY_STOP: Double-Esc detected within {}ms — activating Kill Switch!",
                                    WINDOW_MS
                                );
                                match state.trigger_kill_switch(true).await {
                                    Ok(killed) => {
                                        tracing::warn!(
                                            "Kill Switch activated by Double-Esc (terminated {} managed process/terminal/upstream sessions)",
                                            killed
                                        );
                                    }
                                    Err(e) => {
                                        tracing::error!("Double-Esc Kill Switch error: {}", e);
                                    }
                                }
                            }
                        } else {
                            last_press = Some(now);
                        }
                    } else {
                        last_press = Some(now);
                    }
                }
                was_down = is_down;
            }
        });
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = state;
    }
}

#[cfg(test)]
mod sensitive_window_tests {
    use super::*;

    #[test]
    fn blocked_window_keywords_guard_banking_and_incognito_tabs() {
        let policy = DesktopPolicy::default();
        assert!(check_desktop_app_policy(&policy, "chrome.exe", "GitHub - rust-lang/rust").is_ok());
        let err_cn =
            check_desktop_app_policy(&policy, "chrome.exe", "招商银行个人网上银行 - Chrome")
                .unwrap_err()
                .to_string();
        assert!(err_cn.contains("DESKTOP_SENSITIVE_WINDOW_BLOCKED"));
        let err_en = check_desktop_app_policy(&policy, "msedge.exe", "Checkout - Payment Gateway")
            .unwrap_err()
            .to_string();
        assert!(err_en.contains("DESKTOP_SENSITIVE_WINDOW_BLOCKED"));
        let err_inc = check_desktop_app_policy(&policy, "chrome.exe", "New Tab - Incognito")
            .unwrap_err()
            .to_string();
        assert!(err_inc.contains("DESKTOP_SENSITIVE_WINDOW_BLOCKED"));
        assert!(policy
            .all_privacy_block_patterns()
            .iter()
            .any(|p| p == "网银"));
    }
}

#[cfg(all(test, target_os = "windows"))]
mod win_live_tests {
    use super::*;

    #[tokio::test]
    #[ignore = "Requires active Windows desktop session"]
    async fn test_read_ui_tree_live_windows() {
        let mut policy = DesktopPolicy::default();
        policy.excluded_apps.clear(); // allow inspecting foreground Chrome/IDE in live test
        let snap = read_ui_tree(&policy, None, None, 6, 30, true)
            .await
            .expect("read_ui_tree should succeed on foreground window");
        println!(
            "window={} process={} pid={} rect=({},{},{}x{}) elements={}",
            snap.window_title,
            snap.process,
            snap.pid,
            snap.window_rect.x,
            snap.window_rect.y,
            snap.window_rect.w,
            snap.window_rect.h,
            snap.elements.len()
        );
        for el in snap.elements.iter().take(10) {
            println!(
                "  {} [{}] name={:?} patterns={:?} rect=({},{},{}x{})",
                el.id,
                el.control_type,
                el.name,
                el.patterns,
                el.rect.x,
                el.rect.y,
                el.rect.w,
                el.rect.h
            );
        }
        assert!(!snap.window_title.is_empty());
        assert!(!snap.elements.is_empty());
    }
}
