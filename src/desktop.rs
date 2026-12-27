use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use std::time::Duration;
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct ScreenshotOptions {
    pub quality: u8,
    pub max_width: u32,
    pub window_title: Option<String>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ScreenshotResult {
    pub base64: String,
    pub mime_type: String,
    pub meta: String,
    pub window_title: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fallback: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopWindowInfo {
    pub pid: u32,
    pub process: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct CloseWindowOptions {
    pub window_title: Option<String>,
    pub pid: Option<u32>,
    pub process_name: Option<String>,
    pub wait_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CloseWindowResult {
    pub closed: bool,
    pub window_title: String,
    pub pid: u32,
    pub process: String,
    pub wait_ms: u64,
    pub exited: bool,
}

/// System-critical & terminal/shell processes that `desktop_close_window` MUST never close (fail-closed).
pub const PROTECTED_PROCESS_NAMES: &[&str] = &[
    "explorer",
    "csrss",
    "lsass",
    "wininit",
    "winlogon",
    "smss",
    "services",
    "svchost",
    "dwm",
    "cmd",
    "powershell",
    "pwsh",
    "wt",
    "conhost",
    "system",
    "registry",
    "sihost",
    "fontdrvhost",
    "taskmgr",
    "mcp-server-box",
    "finder",
    "dock",
    "windowserver",
    "loginwindow",
    "systemuiserver",
    "controlcenter",
    "terminal",
    "iterm2",
    "warp",
    "alacritty",
    "kitty",
];

pub fn normalize_process_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

/// Fail-closed safety gate for `desktop_close_window`: blocks system processes, shells, self PID, and parent PID.
pub fn check_close_window_safety(
    pid: u32,
    process_name: &str,
    self_pid: u32,
    parent_pid: Option<u32>,
) -> Result<()> {
    if pid == 0 || pid == 4 {
        bail!(
            "PROTECTED_PROCESS_BLOCKED: refusing to close protected system process (pid={})",
            pid
        );
    }
    if pid == self_pid {
        bail!(
            "PROTECTED_PROCESS_BLOCKED: refusing to close MCP server's own process (pid={})",
            pid
        );
    }
    if parent_pid == Some(pid) {
        bail!(
            "PROTECTED_PROCESS_BLOCKED: refusing to close MCP server's parent process (pid={})",
            pid
        );
    }
    let norm = normalize_process_name(process_name);
    if !norm.is_empty() && PROTECTED_PROCESS_NAMES.contains(&norm.as_str()) {
        bail!(
            "PROTECTED_PROCESS_BLOCKED: process '{}' is a protected system/shell process and cannot be closed",
            process_name.trim()
        );
    }
    Ok(())
}

pub fn current_self_and_parent_pid() -> (u32, Option<u32>) {
    let self_pid = std::process::id();
    let mut sys = System::new();
    let target = Pid::from_u32(self_pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[target]), true);
    let parent_pid = sys
        .process(target)
        .and_then(|p| p.parent())
        .map(|p| p.as_u32());
    (self_pid, parent_pid)
}

pub fn validate_screenshot_options(opts: &ScreenshotOptions) -> Result<()> {
    if let Some(pid) = opts.pid {
        if pid == 0 {
            bail!("INVALID_ARGUMENT: 'pid' must be greater than 0");
        }
    }
    if let Some(title) = &opts.window_title {
        if title.trim().is_empty() {
            bail!("INVALID_ARGUMENT: 'window_title' must not be empty");
        }
    }
    Ok(())
}

/// Capture primary screen or a specific target window and return `ScreenshotResult`.
pub async fn capture_screenshot_with_options(opts: ScreenshotOptions) -> Result<ScreenshotResult> {
    validate_screenshot_options(&opts)?;
    let quality = opts.quality.clamp(30, 95);
    let max_width = opts.max_width.clamp(320, 3840);
    let targeting_window = opts.window_title.is_some() || opts.pid.is_some();

    #[cfg(target_os = "windows")]
    {
        if targeting_window {
            return capture_windows_target_window(
                opts.window_title.as_deref().map(str::trim),
                opts.pid,
                quality,
                max_width,
            )
            .await;
        }
        let (b64, mime, meta, w, h) = capture_windows_fullscreen(quality, max_width).await?;
        Ok(ScreenshotResult {
            base64: b64,
            mime_type: mime,
            meta,
            window_title: None,
            width: w,
            height: h,
            fallback: None,
        })
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (quality, max_width);
        let tmp =
            std::env::temp_dir().join(format!("mcp_shot_{}.jpg", uuid::Uuid::new_v4().simple()));
        let status = tokio::time::timeout(
            Duration::from_secs(15),
            Command::new("screencapture")
                .args(["-x", "-t", "jpg", &tmp.to_string_lossy()])
                .status(),
        )
        .await
        .map_err(|_| anyhow!("screencapture timed out"))??;
        if !status.success() {
            let _ = tokio::fs::remove_file(&tmp).await;
            bail!("screencapture exited with {}", status);
        }
        let bytes = tokio::fs::read(&tmp).await?;
        let _ = tokio::fs::remove_file(&tmp).await;
        let b64 = STANDARD.encode(&bytes);
        let fallback = if targeting_window {
            Some("fullscreen".to_string())
        } else {
            None
        };
        let meta = if targeting_window {
            format!(
                "macOS primary screen ({} bytes, fallback=\"fullscreen\" - targeted window capture not yet supported on macOS)",
                bytes.len()
            )
        } else {
            format!("macOS primary screen ({} bytes)", bytes.len())
        };
        Ok(ScreenshotResult {
            base64: b64,
            mime_type: "image/jpeg".to_string(),
            meta,
            window_title: None,
            width: None,
            height: None,
            fallback,
        })
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (quality, max_width);
        let tmp =
            std::env::temp_dir().join(format!("mcp_shot_{}.png", uuid::Uuid::new_v4().simple()));
        let tmp_str = tmp.to_string_lossy().to_string();
        let candidates: &[(&str, Vec<&str>)] = &[
            ("grim", vec![&tmp_str]),
            ("gnome-screenshot", vec!["-f", &tmp_str]),
            ("scrot", vec![&tmp_str]),
            ("import", vec!["-window", "root", &tmp_str]),
        ];
        let mut ok = false;
        for (bin, args) in candidates {
            if let Ok(Ok(st)) = tokio::time::timeout(
                Duration::from_secs(15),
                Command::new(bin)
                    .args(args)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status(),
            )
            .await
            {
                if st.success() && tmp.exists() {
                    ok = true;
                    break;
                }
            }
        }
        if !ok {
            let _ = tokio::fs::remove_file(&tmp).await;
            bail!("Linux screenshot failed: install one of grim, gnome-screenshot, scrot, or imagemagick (import)");
        }
        let bytes = tokio::fs::read(&tmp).await?;
        let _ = tokio::fs::remove_file(&tmp).await;
        let b64 = STANDARD.encode(&bytes);
        let fallback = if targeting_window {
            Some("fullscreen".to_string())
        } else {
            None
        };
        let meta = if targeting_window {
            format!(
                "Linux primary screen ({} bytes, fallback=\"fullscreen\" - targeted window capture not yet supported on Linux)",
                bytes.len()
            )
        } else {
            format!("Linux primary screen ({} bytes)", bytes.len())
        };
        Ok(ScreenshotResult {
            base64: b64,
            mime_type: "image/png".to_string(),
            meta,
            window_title: None,
            width: None,
            height: None,
            fallback,
        })
    }
}

#[cfg(target_os = "windows")]
async fn capture_windows_fullscreen(
    quality: u8,
    max_width: u32,
) -> Result<(String, String, String, Option<u32>, Option<u32>)> {
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$dpiCode = @"
using System.Runtime.InteropServices;
public static class McpFullDpi {{
    [DllImport("user32.dll")]
    public static extern bool SetProcessDPIAware();
}}
"@
Add-Type -TypeDefinition $dpiCode -Language CSharp
[void][McpFullDpi]::SetProcessDPIAware()
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$g.Dispose()
$targetW = $bounds.Width
$targetH = $bounds.Height
if ($targetW -gt {max_w}) {{
    $targetH = [int]([double]$bounds.Height * {max_w} / $bounds.Width)
    $targetW = {max_w}
    $resized = New-Object System.Drawing.Bitmap($targetW, $targetH)
    $rg = [System.Drawing.Graphics]::FromImage($resized)
    $rg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $rg.DrawImage($bmp, 0, 0, $targetW, $targetH)
    $rg.Dispose()
    $bmp.Dispose()
    $bmp = $resized
}}
$ms = New-Object System.IO.MemoryStream
$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object {{ $_.MimeType -eq 'image/jpeg' }} | Select-Object -First 1
$ep = New-Object System.Drawing.EncoderParameters(1)
$ep.Param[0] = New-Object System.Drawing.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, [long]{qual})
$bmp.Save($ms, $codec, $ep)
$bmp.Dispose()
$bytes = $ms.ToArray()
$ms.Dispose()
Write-Output ("META:" + $targetW + "x" + $targetH + ":" + $bytes.Length)
Write-Output ([Convert]::ToBase64String($bytes))
"#,
        max_w = max_width,
        qual = quality
    );

    let out = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| anyhow!("screenshot timed out"))??;

    if !out.status.success() {
        bail!(
            "screenshot failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut meta = String::from("primary screen");
    let mut width = None;
    let mut height = None;
    let mut b64_lines = Vec::new();
    for line in stdout.lines() {
        let l = line.trim();
        if let Some(m) = l.strip_prefix("META:") {
            meta = format!("primary screen ({})", m);
            if let Some(dim) = m.split(':').next() {
                if let Some((ws, hs)) = dim.split_once('x') {
                    width = ws.parse().ok();
                    height = hs.parse().ok();
                }
            }
        } else if !l.is_empty() {
            b64_lines.push(l);
        }
    }
    let b64 = b64_lines.join("");
    if b64.is_empty() {
        bail!("screenshot produced empty image data");
    }
    Ok((b64, "image/jpeg".to_string(), meta, width, height))
}

#[cfg(target_os = "windows")]
async fn capture_windows_target_window(
    window_title: Option<&str>,
    pid: Option<u32>,
    quality: u8,
    max_width: u32,
) -> Result<ScreenshotResult> {
    let script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing

$targetTitle = $env:MCP_TARGET_WINDOW_TITLE
$targetPidRaw = $env:MCP_TARGET_WINDOW_PID
$hasPid = -not [string]::IsNullOrWhiteSpace($targetPidRaw)
$targetPid = 0
if ($hasPid) {{ $targetPid = [int]$targetPidRaw }}

$allWins = @(Get-Process | Where-Object {{ $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -ne '' }})

$matched = $null
foreach ($p in $allWins) {{
    $pidOk = (-not $hasPid) -or ($p.Id -eq $targetPid)
    $titleOk = [string]::IsNullOrWhiteSpace($targetTitle) -or ($p.MainWindowTitle.IndexOf($targetTitle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0)
    if ($pidOk -and $titleOk) {{
        $matched = $p
        break
    }}
}}

function Format-WinList($wins) {{
    $items = @()
    foreach ($w in ($wins | Select-Object -First 15)) {{
        $items += ("[" + $w.Id + "] " + $w.ProcessName + ": " + $w.MainWindowTitle)
    }}
    if ($items.Count -eq 0) {{ return "(no visible windows)" }}
    return ($items -join " | ")
}}

if ($null -eq $matched) {{
    $listStr = Format-WinList $allWins
    Write-Output ("ERR:NOT_FOUND:" + [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($listStr)))
    exit 0
}}

$code = @"
using System;
using System.Runtime.InteropServices;

public static class McpWinCap {{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {{
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }}

    [DllImport("user32.dll")]
    public static extern bool SetProcessDPIAware();

    [DllImport("user32.dll")]
    public static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);

    [DllImport("dwmapi.dll")]
    public static extern int DwmGetWindowAttribute(IntPtr hwnd, int dwAttribute, out RECT pvAttribute, int cbAttribute);
}}
"@
Add-Type -TypeDefinition $code -Language CSharp
[void][McpWinCap]::SetProcessDPIAware()

$hwnd = $matched.MainWindowHandle
if ([McpWinCap]::IsIconic($hwnd)) {{
    $listStr = Format-WinList $allWins
    $info = $matched.MainWindowTitle + " (pid=" + $matched.Id + ") | Available: " + $listStr
    Write-Output ("ERR:MINIMIZED:" + [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($info)))
    exit 0
}}

$rect = New-Object McpWinCap+RECT
$dwmHr = [McpWinCap]::DwmGetWindowAttribute($hwnd, 9, [ref]$rect, [System.Runtime.InteropServices.Marshal]::SizeOf($rect))
if ($dwmHr -ne 0 -or ($rect.Right - $rect.Left) -le 0 -or ($rect.Bottom - $rect.Top) -le 0) {{
    $okRect = [McpWinCap]::GetWindowRect($hwnd, [ref]$rect)
    if (-not $okRect) {{
        Write-Output "ERR:RECT:GetWindowRect failed"
        exit 0
    }}
}}

$w = $rect.Right - $rect.Left
$h = $rect.Bottom - $rect.Top
if ($w -le 0 -or $h -le 0) {{
    Write-Output ("ERR:RECT:invalid window dimensions " + $w + "x" + $h)
    exit 0
}}

$bmp = New-Object System.Drawing.Bitmap($w, $h)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$pwOk = [McpWinCap]::PrintWindow($hwnd, $hdc, 2)
$g.ReleaseHdc($hdc)
$g.Dispose()

$isAllBlack = $true
if ($pwOk) {{
    $stepX = [Math]::Max(1, [int]($w / 10))
    $stepY = [Math]::Max(1, [int]($h / 10))
    for ($y = $stepY; $y -lt $h; $y += $stepY) {{
        for ($x = $stepX; $x -lt $w; $x += $stepX) {{
            $px = $bmp.GetPixel($x, $y)
            if ($px.R -ne 0 -or $px.G -ne 0 -or $px.B -ne 0) {{
                $isAllBlack = $false
                break
            }}
        }}
        if (-not $isAllBlack) {{ break }}
    }}
}}

$method = "print_window"
if ((-not $pwOk) -or $isAllBlack) {{
    $method = "screen_crop"
    $bmp.Dispose()
    $bmp = New-Object System.Drawing.Bitmap($w, $h)
    $g2 = [System.Drawing.Graphics]::FromImage($bmp)
    $g2.CopyFromScreen($rect.Left, $rect.Top, 0, 0, (New-Object System.Drawing.Size($w, $h)))
    $g2.Dispose()
}}

$targetW = $w
$targetH = $h
if ($targetW -gt {max_w}) {{
    $targetH = [Math]::Max(1, [int]([double]$h * {max_w} / $w))
    $targetW = {max_w}
    $resized = New-Object System.Drawing.Bitmap($targetW, $targetH)
    $rg = [System.Drawing.Graphics]::FromImage($resized)
    $rg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $rg.DrawImage($bmp, 0, 0, $targetW, $targetH)
    $rg.Dispose()
    $bmp.Dispose()
    $bmp = $resized
}}

$ms = New-Object System.IO.MemoryStream
$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object {{ $_.MimeType -eq 'image/jpeg' }} | Select-Object -First 1
$ep = New-Object System.Drawing.EncoderParameters(1)
$ep.Param[0] = New-Object System.Drawing.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, [long]{qual})
$bmp.Save($ms, $codec, $ep)
$bmp.Dispose()
$bytes = $ms.ToArray()
$ms.Dispose()
$titleB64 = [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($matched.MainWindowTitle))
Write-Output ("META:" + $targetW + "x" + $targetH + ":" + $bytes.Length + ":" + $method + ":" + $matched.Id + ":" + $titleB64)
Write-Output ([Convert]::ToBase64String($bytes))
"#,
        max_w = max_width,
        qual = quality
    );

    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(t) = window_title {
        cmd.env("MCP_TARGET_WINDOW_TITLE", t);
    } else {
        cmd.env_remove("MCP_TARGET_WINDOW_TITLE");
    }
    if let Some(p) = pid {
        cmd.env("MCP_TARGET_WINDOW_PID", p.to_string());
    } else {
        cmd.env_remove("MCP_TARGET_WINDOW_PID");
    }

    let out = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| anyhow!("window screenshot timed out"))??;

    if !out.status.success() {
        bail!(
            "window screenshot failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut meta_line = None;
    let mut b64_lines = Vec::new();
    for line in stdout.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("ERR:NOT_FOUND:") {
            let decoded = STANDARD
                .decode(rest)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_else(|| "(unavailable)".to_string());
            bail!(
                "WINDOW_NOT_FOUND: no visible window matched (window_title={:?}, pid={:?}). Visible windows: {}",
                window_title,
                pid,
                decoded
            );
        }
        if let Some(rest) = l.strip_prefix("ERR:MINIMIZED:") {
            let decoded = STANDARD
                .decode(rest)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_else(|| "(minimized)".to_string());
            bail!(
                "WINDOW_MINIMIZED: target window is minimized and cannot be captured. Restore it first. {}",
                decoded
            );
        }
        if let Some(rest) = l.strip_prefix("ERR:RECT:") {
            bail!("WINDOW_CAPTURE_FAILED: {}", rest);
        }
        if let Some(m) = l.strip_prefix("META:") {
            meta_line = Some(m.to_string());
        } else if !l.is_empty() {
            b64_lines.push(l);
        }
    }

    let b64 = b64_lines.join("");
    if b64.is_empty() {
        bail!("window screenshot produced empty image data");
    }

    let mut width = None;
    let mut height = None;
    let mut matched_title = None;
    let mut meta = String::from("window");
    if let Some(m) = meta_line {
        let parts: Vec<&str> = m.splitn(5, ':').collect();
        if parts.len() == 5 {
            if let Some((ws, hs)) = parts[0].split_once('x') {
                width = ws.parse().ok();
                height = hs.parse().ok();
            }
            let title = STANDARD
                .decode(parts[4])
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_default();
            meta = format!(
                "window '{}' (pid={}, {}, {} bytes, method={})",
                title, parts[3], parts[0], parts[1], parts[2]
            );
            matched_title = Some(title);
        }
    }

    Ok(ScreenshotResult {
        base64: b64,
        mime_type: "image/jpeg".to_string(),
        meta,
        window_title: matched_title,
        width,
        height,
        fallback: None,
    })
}

/// Read text from system clipboard.
pub async fn clipboard_read() -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        let out = tokio::time::timeout(
            Duration::from_secs(5),
            Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| anyhow!("clipboard read timed out"))??;
        if !out.status.success() {
            bail!(
                "clipboard read failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    #[cfg(target_os = "macos")]
    {
        let out = tokio::time::timeout(
            Duration::from_secs(5),
            Command::new("pbpaste").stdout(Stdio::piped()).output(),
        )
        .await
        .map_err(|_| anyhow!("pbpaste timed out"))??;
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let candidates: &[(&str, &[&str])] = &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ];
        for (bin, args) in candidates {
            if let Ok(Ok(out)) = tokio::time::timeout(
                Duration::from_secs(5),
                Command::new(bin)
                    .args(*args)
                    .stdout(Stdio::piped())
                    .output(),
            )
            .await
            {
                if out.status.success() {
                    return Ok(String::from_utf8_lossy(&out.stdout).to_string());
                }
            }
        }
        bail!("Linux clipboard read failed: install wl-clipboard, xclip, or xsel")
    }
}

/// Write UTF-8 text to system clipboard.
pub async fn clipboard_write(text: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut child = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; $t = [Console]::In.ReadToEnd(); Set-Clipboard -Value $t",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).await?;
            stdin.shutdown().await?;
        }
        let out = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
            .await
            .map_err(|_| anyhow!("clipboard write timed out"))??;
        if !out.status.success() {
            bail!(
                "clipboard write failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let mut child = Command::new("pbcopy").stdin(Stdio::piped()).spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).await?;
            stdin.shutdown().await?;
        }
        let st = tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .map_err(|_| anyhow!("pbcopy timed out"))??;
        if !st.success() {
            bail!("pbcopy exited with {}", st);
        }
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let candidates: &[(&str, &[&str])] = &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ];
        for (bin, args) in candidates {
            if let Ok(mut child) = Command::new(bin)
                .args(*args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes()).await;
                    let _ = stdin.shutdown().await;
                }
                if let Ok(Ok(st)) = tokio::time::timeout(Duration::from_secs(5), child.wait()).await
                {
                    if st.success() {
                        return Ok(());
                    }
                }
            }
        }
        bail!("Linux clipboard write failed: install wl-clipboard, xclip, or xsel")
    }
}

/// Open a URL or local file/directory with the OS default handler (immune to cmd.exe metacharacter injection).
pub async fn open_with_default_app(target: &str) -> Result<()> {
    if target.trim().is_empty() || target.chars().any(|c| c.is_control()) {
        bail!("INVALID_TARGET: target must not be empty or contain control characters");
    }
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        // Pass target strictly via environment variable to PowerShell Start-Process
        // so `&`, `|`, `^`, `%VAR%`, quotes in URLs/paths can NEVER execute shell commands.
        let status = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    "Start-Process -FilePath $env:MCPBOX_OPEN_TARGET",
                ])
                .env("MCPBOX_OPEN_TARGET", target)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .status(),
        )
        .await
        .map_err(|_| anyhow!("desktop_open timed out"))??;
        if !status.success() {
            bail!("Start-Process exited with {}", status);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let status = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("open").arg(target).status(),
        )
        .await
        .map_err(|_| anyhow!("open timed out"))??;
        if !status.success() {
            bail!("open exited with {}", status);
        }
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let status = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("xdg-open")
                .arg(target)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await
        .map_err(|_| anyhow!("xdg-open timed out"))??;
        if !status.success() {
            bail!("xdg-open exited with {}", status);
        }
        Ok(())
    }
}

/// Launch an explicitly whitelisted host application detached from the MCP server process
/// so GUI clients stay alive after the tool call returns.
pub async fn launch_whitelisted_app(path: &str, args: &[String]) -> Result<Option<u32>> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        bail!("INVALID_APP_PATH: path must not be empty or contain control characters");
    }
    let target = std::path::PathBuf::from(trimmed);
    if !target.exists() {
        bail!(
            "APP_PATH_NOT_FOUND: configured executable '{}' does not exist",
            trimmed
        );
    }
    #[cfg(not(target_os = "macos"))]
    if !target.is_file() {
        bail!("INVALID_APP_PATH: '{}' is not an executable file", trimmed);
    }

    let args_owned = args.to_vec();
    tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

            let mut cmd = std::process::Command::new(&target);
            cmd.args(&args_owned)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
            if let Some(parent) = target.parent() {
                if parent.is_dir() {
                    cmd.current_dir(parent);
                }
            }
            let child = cmd.spawn()?;
            Ok(Some(child.id()))
        }
        #[cfg(target_os = "macos")]
        {
            if target.extension().and_then(|e| e.to_str()) == Some("app") {
                let mut cmd = std::process::Command::new("open");
                cmd.arg("-a").arg(&target);
                if !args_owned.is_empty() {
                    cmd.arg("--args").args(&args_owned);
                }
                let status = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()?;
                if !status.success() {
                    bail!("open -a exited with {}", status);
                }
                return Ok(None);
            }
            #[cfg(target_family = "unix")]
            use std::os::unix::process::CommandExt;
            let child = std::process::Command::new(&target)
                .args(&args_owned)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            Ok(Some(child.id()))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            #[cfg(target_family = "unix")]
            use std::os::unix::process::CommandExt;
            let child = std::process::Command::new(&target)
                .args(&args_owned)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            Ok(Some(child.id()))
        }
    })
    .await?
}

/// List currently visible desktop windows (title + process name + pid).
pub async fn list_desktop_windows() -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$wins = @(Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -ne '' } | Select-Object @{Name='pid';Expression={$_.Id}}, @{Name='process';Expression={$_.ProcessName}}, @{Name='title';Expression={$_.MainWindowTitle}})
$wins | ConvertTo-Json -Compress
"#;
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| anyhow!("desktop_windows timed out"))??;
        if !out.status.success() {
            bail!(
                "desktop_windows failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            Ok("[]".to_string())
        } else {
            Ok(text)
        }
    }

    #[cfg(target_os = "macos")]
    {
        let script = r#"tell application "System Events" to get {name, title of every window} of (every process whose visible is true)"#;
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("osascript")
                .args(["-e", script])
                .stdout(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| anyhow!("osascript timed out"))??;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(Ok(out)) = tokio::time::timeout(
            Duration::from_secs(5),
            Command::new("wmctrl")
                .args(["-lp"])
                .stdout(Stdio::piped())
                .output(),
        )
        .await
        {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
            }
        }
        bail!("Linux desktop_windows requires wmctrl (install via apt/pacman)")
    }
}

/// Gracefully close a target desktop window (Windows: `PostMessageW(WM_CLOSE)` only; never force-kills).
pub async fn close_desktop_window(opts: CloseWindowOptions) -> Result<CloseWindowResult> {
    let title_filter = opts
        .window_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let proc_filter = opts
        .process_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if title_filter.is_none() && opts.pid.is_none() && proc_filter.is_none() {
        bail!("INVALID_ARGUMENT: provide at least one of 'window_title', 'pid', or 'process_name'");
    }

    let (self_pid, parent_pid) = current_self_and_parent_pid();
    // Pre-flight fail-closed blacklist checks on explicitly provided pid / process_name
    if let Some(p) = opts.pid {
        check_close_window_safety(p, "", self_pid, parent_pid)?;
    }
    if let Some(name) = proc_filter {
        check_close_window_safety(u32::MAX, name, self_pid, parent_pid)?;
    }

    let wait_ms = opts.wait_ms.unwrap_or(2000).min(10_000);

    #[cfg(target_os = "windows")]
    {
        let raw_json = list_desktop_windows().await?;
        let windows: Vec<DesktopWindowInfo> = if raw_json.trim().starts_with('[') {
            serde_json::from_str(&raw_json).unwrap_or_default()
        } else if raw_json.trim().starts_with('{') {
            serde_json::from_str::<DesktopWindowInfo>(&raw_json)
                .map(|w| vec![w])
                .unwrap_or_default()
        } else {
            vec![]
        };

        let proc_norm = proc_filter.map(normalize_process_name);
        let matched = windows.iter().find(|w| {
            let pid_ok = opts.pid.map(|p| w.pid == p).unwrap_or(true);
            let title_ok = title_filter
                .map(|t| w.title.to_lowercase().contains(&t.to_lowercase()))
                .unwrap_or(true);
            let proc_ok = proc_norm
                .as_deref()
                .map(|n| normalize_process_name(&w.process) == n)
                .unwrap_or(true);
            pid_ok && title_ok && proc_ok
        });

        let Some(target) = matched else {
            let available: Vec<String> = windows
                .iter()
                .take(15)
                .map(|w| format!("[{}] {}: {}", w.pid, w.process, w.title))
                .collect();
            let list_str = if available.is_empty() {
                "(no visible windows)".to_string()
            } else {
                available.join(" | ")
            };
            bail!(
                "WINDOW_NOT_FOUND: no visible window matched (window_title={:?}, pid={:?}, process_name={:?}). Visible windows: {}",
                title_filter,
                opts.pid,
                proc_filter,
                list_str
            );
        };

        // Defense-in-depth: validate the resolved target window's actual PID & process name
        check_close_window_safety(target.pid, &target.process, self_pid, parent_pid)?;

        let script = format!(
            r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$code = @"
using System;
using System.Runtime.InteropServices;
public static class McpWinClose {{
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
}}
"@
Add-Type -TypeDefinition $code -Language CSharp

$p = Get-Process -Id {pid} -ErrorAction SilentlyContinue
if ($null -eq $p) {{
    Write-Output "ERR:GONE"
    exit 0
}}
$hwnd = $p.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) {{
    Write-Output "ERR:NO_HWND"
    exit 0
}}
$ok = [McpWinClose]::PostMessageW($hwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
if (-not $ok) {{
    $err = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
    Write-Output ("ERR:WIN32:" + $err)
    exit 0
}}
$deadline = [DateTime]::UtcNow.AddMilliseconds({wait_ms})
$exited = $false
while ([DateTime]::UtcNow -lt $deadline) {{
    $check = Get-Process -Id {pid} -ErrorAction SilentlyContinue
    if ($null -eq $check -or $check.HasExited) {{
        $exited = $true
        break
    }}
    Start-Sleep -Milliseconds 100
}}
if (-not $exited) {{
    $check = Get-Process -Id {pid} -ErrorAction SilentlyContinue
    if ($null -eq $check -or $check.HasExited) {{
        $exited = $true
    }}
}}
Write-Output ("OK:" + $exited.ToString().ToLowerInvariant())
"#,
            pid = target.pid,
            wait_ms = wait_ms
        );

        let timeout_secs = (wait_ms / 1000) + 10;
        let out = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| anyhow!("desktop_close_window timed out"))??;

        if !out.status.success() {
            bail!(
                "desktop_close_window failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }

        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let l = line.trim();
            if l == "ERR:GONE" {
                return Ok(CloseWindowResult {
                    closed: true,
                    window_title: target.title.clone(),
                    pid: target.pid,
                    process: target.process.clone(),
                    wait_ms,
                    exited: true,
                });
            }
            if l == "ERR:NO_HWND" {
                bail!(
                    "WINDOW_NOT_FOUND: process '{}' (pid={}) no longer has a main window handle",
                    target.process,
                    target.pid
                );
            }
            if let Some(code_str) = l.strip_prefix("ERR:WIN32:") {
                if code_str.trim() == "5" {
                    bail!(
                        "PERMISSION_DENIED: 目标窗口权限高于当前 MCP 服务，无法关闭，请手动关闭或以管理员运行服务 (pid={}, process={}, title='{}')",
                        target.pid,
                        target.process,
                        target.title
                    );
                }
                bail!(
                    "WINDOW_CLOSE_FAILED: PostMessageW(WM_CLOSE) failed with Win32 error {} (pid={}, title='{}')",
                    code_str.trim(),
                    target.pid,
                    target.title
                );
            }
            if let Some(exited_str) = l.strip_prefix("OK:") {
                let exited = exited_str.trim() == "true";
                return Ok(CloseWindowResult {
                    closed: true,
                    window_title: target.title.clone(),
                    pid: target.pid,
                    process: target.process.clone(),
                    wait_ms,
                    exited,
                });
            }
        }

        bail!(
            "WINDOW_CLOSE_FAILED: unexpected empty response from window close helper (pid={}, title='{}')",
            target.pid,
            target.title
        )
    }

    #[cfg(target_os = "macos")]
    {
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let proc_norm = proc_filter.map(normalize_process_name);
        let matched = sys.processes().iter().find_map(|(pid, proc_info)| {
            let p_u32 = pid.as_u32();
            let p_name = proc_info.name().to_string_lossy().to_string();
            let pid_ok = opts.pid.map(|p| p_u32 == p).unwrap_or(true);
            let proc_ok = proc_norm
                .as_deref()
                .map(|n| normalize_process_name(&p_name) == n)
                .unwrap_or(true);
            if (opts.pid.is_some() || proc_norm.is_some()) && pid_ok && proc_ok {
                Some(DesktopWindowInfo {
                    pid: p_u32,
                    process: p_name,
                    title: title_filter.unwrap_or("").to_string(),
                })
            } else {
                None
            }
        });

        let target = match matched {
            Some(t) => t,
            None => {
                if opts.pid.is_some() || proc_filter.is_some() {
                    bail!(
                        "WINDOW_NOT_FOUND: no running macOS process matched (window_title={:?}, pid={:?}, process_name={:?})",
                        title_filter,
                        opts.pid,
                        proc_filter
                    );
                }
                bail!(
                    "INVALID_ARGUMENT: on macOS please provide 'process_name' or 'pid' (optionally combined with 'window_title') to close a window"
                );
            }
        };

        check_close_window_safety(target.pid, &target.process, self_pid, parent_pid)?;

        const SCRIPT: &str = r#"
set targetApp to system attribute "MCPBOX_CLOSE_APP"
set targetTitle to system attribute "MCPBOX_CLOSE_TITLE"
tell application "System Events"
    set matchingProcs to (every application process whose name is targetApp)
    if (count of matchingProcs) is 0 then
        error "PROCESS_NOT_FOUND"
    end if
    set procObj to item 1 of matchingProcs
    if targetTitle is not "" then
        set closedAny to false
        repeat with w in (windows of procObj)
            try
                if (name of w) contains targetTitle then
                    click (first button of w whose subrole is "AXCloseButton")
                    set closedAny to true
                    exit repeat
                end if
            end try
        end repeat
        if not closedAny then
            tell application targetApp to close (every window whose name contains targetTitle)
        end if
    else
        tell application targetApp to close every window
    end if
end tell
return "ok"
"#;
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("osascript")
                .args(["-e", SCRIPT])
                .env("MCPBOX_CLOSE_APP", &target.process)
                .env("MCPBOX_CLOSE_TITLE", &target.title)
                .output(),
        )
        .await
        .map_err(|_| anyhow!("WINDOW_CLOSE_TIMEOUT: osascript close window timed out"))??;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            bail!(
                "WINDOW_CLOSE_FAILED: macOS graceful close failed for '{}' (pid={}): {} (Hint: grant Accessibility permission to MCP Server Box in System Settings -> Privacy & Security -> Accessibility)",
                target.process,
                target.pid,
                stderr
            );
        }

        if wait_ms > 0 {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
        let target_pid = Pid::from_u32(target.pid);
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::Some(&[target_pid]), true);
        let exited = sys.process(target_pid).is_none();

        return Ok(CloseWindowResult {
            closed: true,
            window_title: target.title.clone(),
            pid: target.pid,
            process: target.process.clone(),
            wait_ms,
            exited,
        });
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = wait_ms;
        bail!(
            "UNSUPPORTED_OS: desktop_close_window graceful close is supported on Windows and macOS"
        )
    }
}
