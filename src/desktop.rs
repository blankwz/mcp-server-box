use anyhow::{anyhow, bail, Result};
#[cfg(not(target_os = "windows"))]
use base64::engine::general_purpose::STANDARD;
#[cfg(not(target_os = "windows"))]
use base64::Engine;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Capture primary screen and return `(base64_data, mime_type, meta_description)`.
pub async fn capture_screenshot(quality: u8, max_width: u32) -> Result<(String, String, String)> {
    let quality = quality.clamp(30, 95);
    let max_width = max_width.clamp(320, 3840);

    #[cfg(target_os = "windows")]
    {
        let script = format!(
            r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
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
$ep = New-Object System.Drawing.Imaging.EncoderParameters(1)
$ep.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, [long]{qual})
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
        let mut b64_lines = Vec::new();
        for line in stdout.lines() {
            let l = line.trim();
            if let Some(m) = l.strip_prefix("META:") {
                meta = format!("primary screen ({})", m);
            } else if !l.is_empty() {
                b64_lines.push(l);
            }
        }
        let b64 = b64_lines.join("");
        if b64.is_empty() {
            bail!("screenshot produced empty image data");
        }
        Ok((b64, "image/jpeg".to_string(), meta))
    }

    #[cfg(target_os = "macos")]
    {
        let tmp = std::env::temp_dir().join(format!("mcp_shot_{}.jpg", uuid::Uuid::new_v4().simple()));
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
        Ok((
            b64,
            "image/jpeg".to_string(),
            format!("macOS primary screen ({} bytes)", bytes.len()),
        ))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (quality, max_width);
        let tmp = std::env::temp_dir().join(format!("mcp_shot_{}.png", uuid::Uuid::new_v4().simple()));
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
        Ok((
            b64,
            "image/png".to_string(),
            format!("Linux primary screen ({} bytes)", bytes.len()),
        ))
    }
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
                Command::new(bin).args(*args).stdout(Stdio::piped()).output(),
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

/// Open a URL or local file/directory with the OS default handler.
pub async fn open_with_default_app(target: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let status = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("cmd")
                .args(["/C", "start", "", target])
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .status(),
        )
        .await
        .map_err(|_| anyhow!("desktop_open timed out"))??;
        if !status.success() {
            bail!("cmd start exited with {}", status);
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
            Command::new("wmctrl").args(["-lp"]).stdout(Stdio::piped()).output(),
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
