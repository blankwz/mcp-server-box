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

const GEMINI_API_DOWNLOAD_PREFIX: &str =
    "https://github.com/google-gemini/gemini-api-cli/releases/download/";

const MAX_DOWNLOAD_BYTES: usize = 150 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// Subcommands that accept `--model` and can inherit `cfg.default_model`.
const MODEL_FLAG_SUBCOMMANDS: &[&str] = &[
    "generate",
    "image",
    "tts",
    "music",
    "video",
    "analyze",
    "decide",
    "transcribe",
    "agent",
];

/// Subcommands that may write media files to cwd even without `--out`.
pub const WRITING_SUBCOMMANDS: &[&str] = &["image", "tts", "music", "video"];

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
    pub configured_bin_path: String,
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
    pub release_api_url: String,
    pub download_url: String,
    pub file_size_bytes: u64,
    pub logs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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

pub fn resolve_api_key(
    cfg: &GeminiApiConfig,
    config_path: &Path,
) -> (Option<String>, &'static str) {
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
        configured_bin_path: cfg.bin_path,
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

fn select_release_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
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
        if enclosed.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            continue;
        }
        let fname = enclosed.file_name().and_then(|s| s.to_str()).unwrap_or("");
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

fn find_binary_recursive(dir: &Path, target_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_binary_recursive(&p, target_name) {
                return Some(found);
            }
        } else if p.is_file() {
            if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                if fname.eq_ignore_ascii_case(target_name) {
                    return Some(p);
                }
            }
        }
    }
    None
}

async fn extract_binary_from_tar_gz(
    tar_bytes: &[u8],
    install_dir: &Path,
    dest_bin: &Path,
) -> Result<()> {
    let tmp_tar = install_dir.join("gemini-api.download.tar.gz");
    let extract_dir = install_dir.join(".gemini-api-extract-tmp");
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir)?;
    std::fs::write(&tmp_tar, tar_bytes)?;

    let res: Result<()> = async {
        // Inspect archive entries first to block Tar-Slip (absolute paths or `..`)
        let list_out = tokio::process::Command::new("tar")
            .args(["-tzf"])
            .arg(&tmp_tar)
            .output()
            .await
            .context("校验 tar.gz 条目失败")?;
        if !list_out.status.success() {
            bail!("无法列出 tar.gz 压缩包内容");
        }
        for line in String::from_utf8_lossy(&list_out.stdout).lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('/') || trimmed.starts_with('\\') {
                bail!("tar.gz 包含非法绝对路径条目: {}", trimmed);
            }
            if Path::new(trimmed).components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            }) {
                bail!("tar.gz 包含非法路径穿越条目: {}", trimmed);
            }
        }

        let status = tokio::process::Command::new("tar")
            .args(["-xzf"])
            .arg(&tmp_tar)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .await
            .context("解压 tar.gz 失败")?;
        if !status.success() {
            bail!("解压 tar.gz 返回非零状态");
        }

        let found = find_binary_recursive(&extract_dir, binary_filename())
            .ok_or_else(|| anyhow!("解压 tar.gz 后未找到 {}", binary_filename()))?;
        let tmp_bin = dest_bin.with_extension("download.tmp");
        std::fs::copy(&found, &tmp_bin)?;
        if dest_bin.exists() {
            let _ = std::fs::remove_file(dest_bin);
        }
        std::fs::rename(&tmp_bin, dest_bin)?;
        Ok(())
    }
    .await;

    let _ = std::fs::remove_file(&tmp_tar);
    let _ = std::fs::remove_dir_all(&extract_dir);
    res
}

/// One-click download & install latest `gemini-api` binary from official GitHub Releases
/// into `<config_dir>/bin/gemini-api(.exe)` with Zip-Slip/Tar-Slip protection, step-by-step logs,
/// and smoke verification.
pub async fn install_latest_binary_with_logs(state: &Arc<AppState>) -> GeminiApiInstallResult {
    let mut logs: Vec<String> = Vec::new();
    let push_log = |logs: &mut Vec<String>, msg: String| {
        let ts = chrono::Local::now().format("%H:%M:%S");
        logs.push(format!("[{}] {}", ts, msg));
    };

    let install_dir = default_install_dir(&state.config_path);
    let dest_bin = install_dir.join(binary_filename());
    let mut tag_name = String::new();
    let mut asset_name = String::new();
    let mut download_url = String::new();
    let mut file_size_bytes: u64 = 0;

    let fail = |logs: &mut Vec<String>,
                err: String,
                tag_name: String,
                asset_name: String,
                download_url: String,
                file_size_bytes: u64,
                dest_bin: &Path| {
        let ts = chrono::Local::now().format("%H:%M:%S");
        logs.push(format!("[{}] 错误：{}", ts, err));
        GeminiApiInstallResult {
            ok: false,
            tag_name,
            asset_name,
            bin_path: dest_bin.to_string_lossy().to_string(),
            version: None,
            release_api_url: GEMINI_API_RELEASES_API.to_string(),
            download_url,
            file_size_bytes,
            logs: logs.clone(),
            error: Some(err),
        }
    };

    push_log(
        &mut logs,
        format!(
            "开始安装 Google 官方 gemini-api CLI（目标平台：{}/{}）",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    push_log(
        &mut logs,
        format!("1/5 请求最新版本元数据：{}", GEMINI_API_RELEASES_API),
    );

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("mcp-server-box/{}", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return fail(
                &mut logs,
                format!("初始化 HTTP 客户端失败：{}", e),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    let release_resp = match client
        .get(GEMINI_API_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => match r.error_for_status() {
            Ok(ok_r) => ok_r,
            Err(e) => {
                return fail(
                    &mut logs,
                    format!("GitHub Releases API 返回错误状态：{}", e),
                    tag_name,
                    asset_name,
                    download_url,
                    file_size_bytes,
                    &dest_bin,
                );
            }
        },
        Err(e) => {
            return fail(
                &mut logs,
                format!("请求 GitHub Releases 失败（请检查本机网络或代理）：{}", e),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    let release: GithubRelease = match release_resp.json().await {
        Ok(r) => r,
        Err(e) => {
            return fail(
                &mut logs,
                format!("解析 GitHub Releases 元数据失败：{}", e),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    tag_name = release.tag_name.clone();
    push_log(
        &mut logs,
        format!(
            "已获取最新版本：{}（共 {} 个发布包资源）",
            tag_name,
            release.assets.len()
        ),
    );

    let asset = match select_release_asset(&release.assets) {
        Some(a) => a,
        None => {
            return fail(
                &mut logs,
                format!(
                    "在 {} 中未找到匹配当前系统架构的预编译包（可用资源: {} 个）",
                    release.tag_name,
                    release.assets.len()
                ),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    asset_name = asset.name.clone();
    download_url = asset.browser_download_url.clone();
    push_log(
        &mut logs,
        format!("2/5 匹配到预编译包：{}，校验官方下载域白名单", asset_name),
    );

    if !download_url.starts_with(GEMINI_API_DOWNLOAD_PREFIX) {
        return fail(
            &mut logs,
            format!("下载链接不在官方发布域白名单内: {}", download_url),
            tag_name,
            asset_name,
            download_url,
            file_size_bytes,
            &dest_bin,
        );
    }

    push_log(&mut logs, format!("3/5 开始下载：{}", download_url));

    let resp = match client.get(&download_url).send().await {
        Ok(r) => match r.error_for_status() {
            Ok(ok_r) => ok_r,
            Err(e) => {
                return fail(
                    &mut logs,
                    format!("下载发布包返回错误状态：{}", e),
                    tag_name,
                    asset_name,
                    download_url,
                    file_size_bytes,
                    &dest_bin,
                );
            }
        },
        Err(e) => {
            return fail(
                &mut logs,
                format!("下载 gemini-api 发布包失败：{}", e),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_DOWNLOAD_BYTES {
            return fail(
                &mut logs,
                format!(
                    "发布包体积异常过大（{} bytes > {} bytes 上限）",
                    len, MAX_DOWNLOAD_BYTES
                ),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    }

    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            return fail(
                &mut logs,
                format!("读取下载数据流失败：{}", e),
                tag_name,
                asset_name,
                download_url,
                file_size_bytes,
                &dest_bin,
            );
        }
    };

    file_size_bytes = bytes.len() as u64;
    if bytes.len() > MAX_DOWNLOAD_BYTES {
        return fail(
            &mut logs,
            format!("发布包体积超出上限（{} bytes）", bytes.len()),
            tag_name,
            asset_name,
            download_url,
            file_size_bytes,
            &dest_bin,
        );
    }

    push_log(
        &mut logs,
        format!(
            "下载完成（{:.2} MB），4/5 正在解压并写入：{}",
            file_size_bytes as f64 / (1024.0 * 1024.0),
            dest_bin.display()
        ),
    );

    if let Err(e) = std::fs::create_dir_all(&install_dir) {
        return fail(
            &mut logs,
            format!("创建安装目录失败：{}", e),
            tag_name,
            asset_name,
            download_url,
            file_size_bytes,
            &dest_bin,
        );
    }

    let asset_lower = asset.name.to_ascii_lowercase();
    let extract_res: Result<()> = if asset_lower.ends_with(".zip") {
        extract_binary_from_zip(&bytes, &dest_bin)
    } else if asset_lower.ends_with(".tar.gz") || asset_lower.ends_with(".tgz") {
        extract_binary_from_tar_gz(&bytes, &install_dir, &dest_bin).await
    } else {
        let tmp = dest_bin.with_extension("download.tmp");
        std::fs::write(&tmp, &bytes)
            .map_err(anyhow::Error::from)
            .and_then(|_| {
                if dest_bin.exists() {
                    let _ = std::fs::remove_file(&dest_bin);
                }
                std::fs::rename(&tmp, &dest_bin).map_err(|e| {
                    let _ = std::fs::remove_file(&tmp);
                    anyhow::Error::from(e)
                })
            })
    };

    if let Err(e) = extract_res {
        return fail(
            &mut logs,
            format!("解压或写入二进制失败：{}", e),
            tag_name,
            asset_name,
            download_url,
            file_size_bytes,
            &dest_bin,
        );
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest_bin, std::fs::Permissions::from_mode(0o755));
    }

    push_log(
        &mut logs,
        "5/5 执行 `gemini-api --version` 冒烟验证并写入配置".to_string(),
    );
    let version = probe_version(&dest_bin).await;
    push_log(
        &mut logs,
        format!(
            "版本验证完成：{}",
            version.as_deref().unwrap_or("已落盘（未返回版本号）")
        ),
    );

    // Persist discovered binary path in config so it is immediately active
    {
        let mut cfg = state.config.write().await;
        cfg.gemini_api.bin_path = dest_bin.to_string_lossy().to_string();
    }
    if let Err(e) = state.persist_config().await {
        push_log(&mut logs, format!("警告：写入 config.toml 失败：{}", e));
    } else {
        push_log(
            &mut logs,
            "安装完成，已自动持久化 bin_path 至 config.toml".to_string(),
        );
    }

    GeminiApiInstallResult {
        ok: true,
        tag_name,
        asset_name,
        bin_path: dest_bin.to_string_lossy().to_string(),
        version,
        release_api_url: GEMINI_API_RELEASES_API.to_string(),
        download_url,
        file_size_bytes,
        logs,
        error: None,
    }
}

fn looks_like_unsafe_host_path(val: &str) -> bool {
    let v = val.trim().trim_start_matches('@');
    if v.is_empty() {
        return false;
    }
    let lower = v.to_ascii_lowercase();
    // Allow remote URIs (https://, http://, gs://, files/...)
    if lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("gs://")
        || lower.starts_with("files/")
    {
        return false;
    }
    // Block Unix root paths, Windows UNC paths, home expansion, and drive-letter paths (e.g. C:\ or C:/)
    if v.starts_with('/') || v.starts_with('\\') || v.starts_with("~/") || v.starts_with("~\\") {
        return true;
    }
    let bytes = v.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    // Block parent directory traversal segments (`..`)
    v.split(['/', '\\']).any(|seg| seg == "..")
}

fn truncate_utf8(s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n... [truncated, total {} bytes]", &s[..end], s.len())
}

/// Validate subcommand & arguments for `gemini_api_run` (prevents arbitrary `--out`/file path escape and key leakage).
pub fn validate_run_args(subcommand: &str, args: &[String]) -> Result<String> {
    let sub = subcommand.trim().to_ascii_lowercase();
    if !ALLOWED_SUBCOMMANDS.contains(&sub.as_str()) {
        bail!(
            "SUBCOMMAND_NOT_ALLOWED: '{}' is not in allowed subcommands {:?}",
            sub,
            ALLOWED_SUBCOMMANDS
        );
    }

    const FILE_VALUE_FLAGS: &[&str] = &[
        "--file",
        "-f",
        "--input",
        "-i",
        "--image",
        "--audio",
        "--video",
        "--media",
        "--prompt-file",
        "--system-file",
    ];

    let mut expect_file_value = false;
    for a in args {
        let t = a.trim();
        let tl = t.to_ascii_lowercase();

        if expect_file_value {
            expect_file_value = false;
            if looks_like_unsafe_host_path(t) {
                bail!(
                    "PATH_ESCAPE_BLOCKED: file argument '{}' must be a workspace-relative path without '..' or absolute prefix",
                    t
                );
            }
            continue;
        }

        // Block raw output / config / env-file flags (including attached short form like `-o/tmp/x`)
        if tl == "--out"
            || tl == "-o"
            || tl.starts_with("--out=")
            || tl.starts_with("-o=")
            || (t.starts_with("-o") && t.len() > 2)
            || tl == "--output"
            || tl.starts_with("--output=")
            || tl == "--config"
            || tl.starts_with("--config=")
            || tl == "--env-file"
            || tl.starts_with("--env-file=")
        {
            bail!("OUT_FLAG_BLOCKED: pass 'out_rel_path' + 'workspace' instead of raw '--out'/'-o'/'--output'/'--config' in args");
        }

        // Block raw API key flags
        if tl == "--api-key"
            || tl.starts_with("--api-key=")
            || tl == "-k"
            || tl.starts_with("-k=")
            || (t.starts_with("-k") && t.len() > 2)
        {
            bail!("API_KEY_FLAG_BLOCKED: do not pass '--api-key'/'-k' in args; configure it in plugin settings or GEMINI_API_KEY");
        }

        // Check file-taking flags (`--file val`, `--file=val`, `@path`)
        if FILE_VALUE_FLAGS.iter().any(|fl| tl == *fl) {
            expect_file_value = true;
            continue;
        }
        if let Some((_, val)) = t.split_once('=') {
            let flag_part = t
                .split_once('=')
                .map(|(k, _)| k.to_ascii_lowercase())
                .unwrap_or_default();
            if FILE_VALUE_FLAGS.iter().any(|fl| flag_part == *fl)
                && looks_like_unsafe_host_path(val)
            {
                bail!(
                    "PATH_ESCAPE_BLOCKED: file argument '{}' must be a workspace-relative path without '..' or absolute prefix",
                    val
                );
            }
        } else if t.starts_with('@') && looks_like_unsafe_host_path(t) {
            bail!(
                "PATH_ESCAPE_BLOCKED: '@file' reference '{}' must be a workspace-relative path",
                t
            );
        } else if !t.starts_with('-') && looks_like_unsafe_host_path(t) {
            bail!(
                "PATH_ESCAPE_BLOCKED: positional path '{}' must be workspace-relative without '..' or absolute prefix",
                t
            );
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
    let has_explicit_model = extra_args.iter().any(|a| {
        let tl = a.trim().to_ascii_lowercase();
        tl == "--model" || tl == "-m" || tl.starts_with("--model=") || tl.starts_with("-m=")
    });
    if !has_explicit_model
        && MODEL_FLAG_SUBCOMMANDS.contains(&sub.as_str())
        && !cfg.default_model.trim().is_empty()
    {
        final_args.push("--model".to_string());
        final_args.push(cfg.default_model.trim().to_string());
    }
    final_args.extend(extra_args);
    if let Some(ref out_p) = out_abs {
        final_args.push("--out".to_string());
        final_args.push(out_p.to_string_lossy().to_string());
    }

    // Never inherit mcp-server-box's own process directory (which may hold config.toml / *.db).
    let effective_cwd = cwd.unwrap_or_else(std::env::temp_dir);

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
            cwd: Some(effective_cwd.to_string_lossy().to_string()),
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

    let timeout_secs = timeout_override.unwrap_or(cfg.timeout_secs).clamp(10, 300);

    let mut cmd = tokio::process::Command::new(&bin_path);
    cmd.args(&final_args)
        .current_dir(&effective_cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(ref key) = api_key_opt {
        cmd.env("GEMINI_API_KEY", key);
    }

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output())
        .await
        .map_err(|_| {
            anyhow!(
                "GEMINI_API_TIMEOUT: command exceeded {}s timeout",
                timeout_secs
            )
        })?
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
    stdout = truncate_utf8(stdout, MAX_OUTPUT_BYTES);
    stderr = truncate_utf8(stderr, MAX_OUTPUT_BYTES);

    Ok(GeminiApiRunResult {
        dry_run: false,
        subcommand: sub,
        command_preview,
        cwd: Some(effective_cwd.to_string_lossy().to_string()),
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
    if agent_arg.starts_with('-')
        || !agent_arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '_'))
    {
        bail!("INVALID_AGENTS: agents 参数仅允许字母、数字、逗号、连字符与下划线");
    }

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
        assert!(validate_run_args(
            "analyze",
            &["--file".to_string(), "assets/pic.png".to_string()]
        )
        .is_ok());
        assert!(validate_run_args(
            "analyze",
            &[
                "--file".to_string(),
                "https://example.com/a.png".to_string()
            ]
        )
        .is_ok());

        // Disallowed subcommands
        assert!(validate_run_args("auth", &["login".to_string()]).is_err());
        assert!(validate_run_args("configure", &[]).is_err());

        // Output & config flags (including attached short form)
        assert!(
            validate_run_args("image", &["--out".to_string(), "/tmp/x.png".to_string()]).is_err()
        );
        assert!(validate_run_args("image", &["--out=/tmp/x.png".to_string()]).is_err());
        assert!(validate_run_args("image", &["-o/tmp/x.png".to_string()]).is_err());
        assert!(validate_run_args("image", &["--output=x.png".to_string()]).is_err());
        assert!(validate_run_args("generate", &["--config=/etc/x".to_string()]).is_err());

        // API key flags
        assert!(validate_run_args("generate", &["--api-key=secret".to_string()]).is_err());
        assert!(validate_run_args("generate", &["-ksecret".to_string()]).is_err());

        // Path escape / host file exfiltration guards
        assert!(validate_run_args(
            "analyze",
            &["--file".to_string(), "/etc/passwd".to_string()]
        )
        .is_err());
        assert!(
            validate_run_args("analyze", &["--file=C:\\Windows\\win.ini".to_string()]).is_err()
        );
        assert!(validate_run_args(
            "analyze",
            &["--file".to_string(), "../secret.txt".to_string()]
        )
        .is_err());
        assert!(validate_run_args("generate", &["@../config.toml".to_string()]).is_err());
        assert!(validate_run_args("analyze", &["C:/Users/secret.txt".to_string()]).is_err());
    }

    #[test]
    fn test_truncate_utf8_respects_char_boundaries() {
        let s = "你好世界12345".to_string();
        let out = truncate_utf8(s, 7); // 6 bytes = "你好", 7 is mid-char of '世'
        assert!(out.starts_with("你好\n... [truncated"));
    }

    #[tokio::test]
    async fn test_gemini_api_dry_run_never_executes_and_redacts_key() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mut cfg = AppConfig::new_default("admin", "tok", dir.path());
        cfg.gemini_api.api_key_enc =
            encrypt_api_key_for_config(&cfg_path, "AIzaSySecretTestKey12345").unwrap();
        cfg.gemini_api.default_model = "gemini-2.5-flash".to_string();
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
        assert!(res.command_preview.contains("--model gemini-2.5-flash"));

        // Explicit --model should not duplicate default_model
        let res2 = run_gemini_api(
            &state,
            "generate",
            vec![
                "--model".to_string(),
                "gemini-2.5-pro".to_string(),
                "hi".to_string(),
            ],
            None,
            None,
            true,
            None,
        )
        .await
        .unwrap();
        assert!(res2.command_preview.contains("--model gemini-2.5-pro"));
        assert!(!res2.command_preview.contains("gemini-2.5-flash"));
    }
}
