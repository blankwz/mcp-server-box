use crate::config::GeminiApiConfig;
use crate::crypto::{decrypt_secret, encrypt_secret};
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

pub const GEMINI_API_RELEASES_API: &str =
    "https://api.github.com/repos/google-gemini/gemini-api-cli/releases/latest";

/// Safe, non-interactive `gemini-api` subcommands allowed via MCP `gemini_api_run`.
pub const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "generate",
    "image",
    "tts",
    "music",
    "video",
    "analyze",
    "decide",
    "transcribe",
    "agent",
    "models",
    "files",
    "voices",
    "whoami",
];

#[derive(Debug, Clone, Serialize)]
pub struct GeminiApiStatus {
    pub installed: bool,
    pub bin_path: Option<String>,
    pub version: Option<String>,
    pub api_key_configured: bool,
    pub api_key_source: String,
    pub default_model: String,
    pub timeout_secs: u64,
    pub install_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiApiInstallResult {
    pub ok: bool,
    pub tag_name: String,
    pub asset_name: String,
    pub bin_path: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeminiApiRunResult {
    pub dry_run: bool,
    pub subcommand: String,
    pub command_preview: String,
    pub cwd: Option<String>,
    pub out_path: Option<String>,
    pub api_key_source: String,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub fn default_install_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("bin")
}

fn binary_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "gemini-api.exe"
    } else {
        "gemini-api"
    }
}

pub fn discover_binary(cfg: &GeminiApiConfig, config_path: &Path) -> Option<PathBuf> {
    let configured = cfg.bin_path.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = binary_filename();
    let local_bin = default_install_dir(config_path).join(bin_name);
    if local_bin.is_file() {
        return Some(local_bin);
    }

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home_pb = PathBuf::from(home);
        for rel in [
            home_pb.join(".local").join("bin").join(bin_name),
            home_pb.join("go").join("bin").join(bin_name),
            home_pb.join(".gemini-api").join("bin").join(bin_name),
        ] {
            if rel.is_file() {
                return Some(rel);
            }
        }
    }

    #[cfg(target_os = "windows")]
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let cand = PathBuf::from(local_app)
            .join("Programs")
            .join("gemini-api")
            .join(bin_name);
        if cand.is_file() {
            return Some(cand);
        }
    }

    None
}

pub fn resolve_api_key(cfg: &GeminiApiConfig, config_path: &Path) -> (Option<String>, &'static str) {
    let enc = cfg.api_key_enc.trim();
    if !enc.is_empty() {
        let plain = decrypt_secret(config_path, enc);
        let trimmed = plain.trim().to_string();
        if !trimmed.is_empty() {
            return (Some(trimmed), "config");
        }
    }
    if let Ok(env_key) = std::env::var("GEMINI_API_KEY") {
        let trimmed = env_key.trim().to_string();
        if !trimmed.is_empty() {
            return (Some(trimmed), "env");
        }
    }
    (None, "none")
}

pub fn encrypt_api_key_for_config(config_path: &Path, plain: &str) -> Result<String> {
    let trimmed = plain.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    Ok(encrypt_secret(config_path, trimmed))
}

pub async fn probe_version(bin: &Path) -> Option<String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(5), cmd.output())
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !text.is_empty() {
        Some(text.lines().next().unwrap_or(&text).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !err.is_empty() {
            Some(err.lines().next().unwrap_or(&err).trim().to_string())
        } else {
            None
        }
    }
}

pub async fn get_status(state: &AppState) -> GeminiApiStatus {
    let cfg = state.config.read().await.gemini_api.clone();
    let bin = discover_binary(&cfg, &state.config_path);
    let version = match &bin {
        Some(p) => probe_version(p).await,
        None => None,
    };
    let (key, source) = resolve_api_key(&cfg, &state.config_path);
    GeminiApiStatus {
        installed: bin.is_some(),
        bin_path: bin.map(|p| p.to_string_lossy().to_string()),
        version,
        api_key_configured: key.is_some(),
        api_key_source: source.to_string(),
        default_model: cfg.default_model,
        timeout_secs: cfg.timeout_secs.clamp(10, 300),
        install_dir: default_install_dir(&state.config_path)
            .to_string_lossy()
            .to_string(),
    }
}

fn select_release_asset<'a>(assets: &'a [GithubAsset]) -> Option<&'a GithubAsset> {
    let os_tokens: &[&str] = if cfg!(target_os = "windows") {
        &["windows", "win"]
    } else if cfg!(target_os = "macos") {
        &["darwin", "macos", "osx"]
    } else {
        &["linux"]
    };
    let arch_tokens: &[&str] = if cfg!(target_arch = "aarch64") {
        &["arm64", "aarch64"]
    } else {
        &["amd64", "x86_64", "x64"]
    };

    assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        if name.ends_with(".sha256") || name.ends_with(".txt") || name.ends_with(".sig") {
            return false;
        }
        let os_ok = os_tokens.iter().any(|t| name.contains(t));
        let arch_ok = arch_tokens.iter().any(|t| name.contains(t));
        let archive_ok = name.ends_with(".zip")
            || name.ends_with(".tar.gz")
            || name.ends_with(".tgz")
            || name.ends_with(".exe");
        os_ok && arch_ok && archive_ok
    })
}

fn extract_binary_from_zip(zip_bytes: &[u8], dest_bin: &Path) -> Result<()> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).context("打开 ZIP 压缩包失败")?;
    let target_name = binary_filename();

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.is_dir() {
            continue;
        }
        let enclosed = file
            .enclosed_name()
            .ok_or_else(|| anyhow!("ZIP 包含非法路径条目"))?;
        if enclosed
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            continue;
        }
        let fname = enclosed
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if fname.eq_ignore_ascii_case(target_name) {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)?;
            if buf.is_empty() {
                bail!("压缩包中的 {} 为空文件", target_name);
            }
            let tmp = dest_bin.with_extension("download.tmp");
            std::fs::write(&tmp, &buf)?;
            if dest_bin.exists() {
                let _ = std::fs::remove_file(dest_bin);
            }
            std::fs::rename(&tmp, dest_bin)?;
            return Ok(());
        }
    }
    bail!("压缩包中未找到 {}", target_name)
}

/// One-click download & install latest `gemini-api` binary from official GitHub Releases
/// into `<config_dir>/bin/gemini-api(.exe)` with Zip-Slip protection and smoke verification.
pub async fn install_latest_binary(state: &Arc<AppState>) -> Result<GeminiApiInstallResult> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("mcp-server-box/{}", env!("CARGO_PKG_VERSION")))
        .build()?;

    let release: GithubRelease = client
        .get(GEMINI_API_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("请求 GitHub Releases 失败（请检查本机网络或代理）")?
        .error_for_status()
        .context("GitHub Releases API 返回错误状态")?
        .json()
        .await
        .context("解析 GitHub Releases 元数据失败")?;

    let asset = select_release_asset(&release.assets).ok_or_else(|| {
        anyhow!(
            "在 {} 中未找到匹配当前系统架构的预编译包（可用资源: {} 个）",
            release.tag_name,
            release.assets.len()
        )
    })?;

    let bytes = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .context("下载 gemini-api 发布包失败")?
        .error_for_status()
        .context("下载发布包返回错误状态")?
        .bytes()
        .await?;

    let install_dir = default_install_dir(&state.config_path);
    std::fs::create_dir_all(&install_dir)?;
    let dest_bin = install_dir.join(binary_filename());

    let asset_lower = asset.name.to_ascii_lowercase();
    if asset_lower.ends_with(".zip") {
        extract_binary_from_zip(&bytes, &dest_bin)?;
    } else if asset_lower.ends_with(".tar.gz") || asset_lower.ends_with(".tgz") {
        let tmp_tar = install_dir.join("gemini-api.download.tar.gz");
        std::fs::write(&tmp_tar, &bytes)?;
        let status = tokio::process::Command::new("tar")
            .args(["-xzf"])
            .arg(&tmp_tar)
            .arg("-C")
            .arg(&install_dir)
            .status()
            .await
            .context("解压 tar.gz 失败")?;
        let _ = std::fs::remove_file(&tmp_tar);
        if !status.success() || !dest_bin.is_file() {
            bail!("解压 tar.gz 后未找到 {}", dest_bin.display());
        }
    } else {
        let tmp = dest_bin.with_extension("download.tmp");
        std::fs::write(&tmp, &bytes)?;
        if dest_bin.exists() {
            let _ = std::fs::remove_file(&dest_bin);
        }
        std::fs::rename(&tmp, &dest_bin)?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest_bin, std::fs::Permissions::from_mode(0o755));
    }

    let version = probe_version(&dest_bin).await;

    // Persist discovered binary path in config so it is immediately active
    {
        let mut cfg = state.config.write().await;
        cfg.gemini_api.bin_path = dest_bin.to_string_lossy().to_string();
    }
    let _ = state.persist_config().await;

    Ok(GeminiApiInstallResult {
        ok: true,
        tag_name: release.tag_name,
        asset_name: asset.name.clone(),
        bin_path: dest_bin.to_string_lossy().to_string(),
        version,
    })
}

/// Validate subcommand & arguments for `gemini_api_run` (prevents arbitrary `--out` path escape).
pub fn validate_run_args(subcommand: &str, args: &[String]) -> Result<String> {
    let sub = subcommand.trim().to_ascii_lowercase();
    if !ALLOWED_SUBCOMMANDS.contains(&sub.as_str()) {
        bail!(
            "SUBCOMMAND_NOT_ALLOWED: '{}' is not in allowed subcommands {:?}",
            sub,
            ALLOWED_SUBCOMMANDS
        );
    }
    for a in args {
        let t = a.trim();
        if t == "--out" || t == "-o" || t.starts_with("--out=") || t.starts_with("-o=") {
            bail!("OUT_FLAG_BLOCKED: pass 'out_rel_path' + 'workspace' instead of raw '--out'/'-o' in args");
        }
        if t.eq_ignore_ascii_case("--api-key") || t.to_ascii_lowercase().starts_with("--api-key=") {
            bail!("API_KEY_FLAG_BLOCKED: do not pass '--api-key' in args; configure it in plugin settings or GEMINI_API_KEY");
        }
    }
    Ok(sub)
}

/// Run a whitelisted `gemini-api` subcommand with optional `dry_run` redacted preview.
pub async fn run_gemini_api(
    state: &Arc<AppState>,
    subcommand: &str,
    extra_args: Vec<String>,
    cwd: Option<PathBuf>,
    out_abs: Option<PathBuf>,
    dry_run: bool,
    timeout_override: Option<u64>,
) -> Result<GeminiApiRunResult> {
    let sub = validate_run_args(subcommand, &extra_args)?;
    let cfg = state.config.read().await.gemini_api.clone();
    let (api_key_opt, api_key_source) = resolve_api_key(&cfg, &state.config_path);
    let bin = discover_binary(&cfg, &state.config_path);

    let mut final_args: Vec<String> = vec![sub.clone()];
    final_args.extend(extra_args);
    if let Some(ref out_p) = out_abs {
        final_args.push("--out".to_string());
        final_args.push(out_p.to_string_lossy().to_string());
    }

    let bin_display = bin
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| binary_filename().to_string());
    let command_preview = format!("{} {}", bin_display, final_args.join(" "));

    if dry_run {
        return Ok(GeminiApiRunResult {
            dry_run: true,
            subcommand: sub,
            command_preview,
            cwd: cwd.map(|p| p.to_string_lossy().to_string()),
            out_path: out_abs.map(|p| p.to_string_lossy().to_string()),
            api_key_source: api_key_source.to_string(),
            exit_code: None,
            stdout: json!({
                "dry_run": true,
                "installed": bin.is_some(),
                "api_key_configured": api_key_opt.is_some(),
                "api_key_redacted": if api_key_opt.is_some() { "***REDACTED***" } else { "(missing)" },
                "args": final_args,
            })
            .to_string(),
            stderr: String::new(),
        });
    }

    let Some(bin_path) = bin else {
        bail!("GEMINI_API_NOT_INSTALLED: gemini-api binary not found; click '一键安装' in the Gemini API plugin page first");
    };

    let timeout_secs = timeout_override
        .unwrap_or(cfg.timeout_secs)
        .clamp(10, 300);

    let mut cmd = tokio::process::Command::new(&bin_path);
    cmd.args(&final_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(ref dir) = cwd {
        cmd.current_dir(dir);
    }
    if let Some(ref key) = api_key_opt {
        cmd.env("GEMINI_API_KEY", key);
    }

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output())
        .await
        .map_err(|_| anyhow!("GEMINI_API_TIMEOUT: command exceeded {}s timeout", timeout_secs))?
        .context("启动 gemini-api 进程失败")?;

    let mut stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let mut stderr = String::from_utf8_lossy(&output.stderr).to_string();
    // Scrub API key defensively from any output
    if let Some(ref key) = api_key_opt {
        if key.len() >= 8 {
            stdout = stdout.replace(key, "***REDACTED***");
            stderr = stderr.replace(key, "***REDACTED***");
        }
    }

    Ok(GeminiApiRunResult {
        dry_run: false,
        subcommand: sub,
        command_preview,
        cwd: cwd.map(|p| p.to_string_lossy().to_string()),
        out_path: out_abs.map(|p| p.to_string_lossy().to_string()),
        api_key_source: api_key_source.to_string(),
        exit_code: output.status.code(),
        stdout,
        stderr,
    })
}

/// Invoke `gemini-api install-skill` to install its embedded skill into local agent directories.
pub async fn install_gemini_skill(
    state: &Arc<AppState>,
    agents: &str,
    global: bool,
    dry_run: bool,
) -> Result<serde_json::Value> {
    let cfg = state.config.read().await.gemini_api.clone();
    let Some(bin_path) = discover_binary(&cfg, &state.config_path) else {
        bail!("gemini-api 尚未安装，请先点击「一键安装」");
    };
    let agent_clean = agents.trim();
    let agent_arg = if agent_clean.is_empty() {
        "all"
    } else {
        agent_clean
    };

    let mut args = vec![
        "install-skill".to_string(),
        "--agent".to_string(),
        agent_arg.to_string(),
    ];
    if global {
        args.push("--global".to_string());
    }
    if dry_run {
        args.push("--dry-run".to_string());
    }

    let mut cmd = tokio::process::Command::new(&bin_path);
    cmd.args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| anyhow!("install-skill 执行超时"))?
        .context("执行 gemini-api install-skill 失败")?;

    Ok(json!({
        "ok": output.status.success(),
        "dry_run": dry_run,
        "exit_code": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout).trim().to_string(),
        "stderr": String::from_utf8_lossy(&output.stderr).trim().to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::db::Database;

    #[test]
    fn test_validate_run_args_blocks_disallowed_subcommands_and_raw_out_flags() {
        assert!(validate_run_args("image", &["a robot".to_string()]).is_ok());
        assert!(validate_run_args("generate", &["hello".to_string()]).is_ok());
        assert!(validate_run_args("auth", &["login".to_string()]).is_err());
        assert!(validate_run_args("configure", &[]).is_err());
        assert!(validate_run_args("image", &["--out".to_string(), "/tmp/x.png".to_string()]).is_err());
        assert!(validate_run_args("image", &["--out=/tmp/x.png".to_string()]).is_err());
        assert!(validate_run_args("generate", &["--api-key=secret".to_string()]).is_err());
    }

    #[tokio::test]
    async fn test_gemini_api_dry_run_never_executes_and_redacts_key() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mut cfg = AppConfig::new_default("admin", "tok", dir.path());
        cfg.gemini_api.api_key_enc =
            encrypt_api_key_for_config(&cfg_path, "AIzaSySecretTestKey12345").unwrap();
        let db = Arc::new(Database::open(&dir.path().join("g.db")).unwrap());
        let state = AppState::new(cfg_path, cfg, db);

        let res = run_gemini_api(
            &state,
            "image",
            vec!["a friendly mascot".to_string()],
            Some(dir.path().to_path_buf()),
            Some(dir.path().join("assets").join("mascot.png")),
            true,
            None,
        )
        .await
        .unwrap();

        assert!(res.dry_run);
        assert_eq!(res.subcommand, "image");
        assert_eq!(res.api_key_source, "config");
        assert!(res.stdout.contains("***REDACTED***"));
        assert!(!res.stdout.contains("AIzaSySecretTestKey12345"));
    }
}
