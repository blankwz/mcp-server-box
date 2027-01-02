use super::*;

/// Hardcoded high-risk command denylist + shell injection guard (inspired by Claude Code / Cursor command safety).
/// Runs BEFORE whitelist checks and ALSO guards persistent terminal builtins.
pub fn check_dangerous_command(command: &str, custom_blocked: &[String]) -> Result<()> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        bail!("EMPTY_COMMAND: command cannot be empty");
    }

    // 1. Block shell chaining / redirection / command substitution / PowerShell expression call metacharacters
    const FORBIDDEN_META: [&str; 17] = [
        "\0", ";", "&&", "||", "|", "`", "$(", "${", "\n", "\r", ">", "<", "&", ".(", "&(", "@(",
        "%{",
    ];
    for pat in FORBIDDEN_META {
        if trimmed.contains(pat) {
            bail!(
                "COMMAND_FORBIDDEN: shell metacharacter '{}' is not allowed",
                pat
            );
        }
    }

    // Normalize whitespace & lowercase for pattern checks
    let norm = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = norm.to_ascii_lowercase();

    // Parse argv tokens when possible so we can match executables & flags accurately without
    // false-blocking benign subcommands/args (e.g., `dotnet format`, `cargo test shutdown`, `grep passwd`).
    let (exe_name, arg_tokens): (String, Vec<String>) =
        match crate::proc_pool::split_command_argv(trimmed) {
            Ok((prog, args)) => {
                let base = Path::new(&prog)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&prog)
                    .to_ascii_lowercase();
                let base = base
                    .trim_end_matches(".exe")
                    .trim_end_matches(".com")
                    .trim_end_matches(".cmd")
                    .trim_end_matches(".bat")
                    .to_string();
                (base, args)
            }
            Err(_) => {
                let mut parts = lower.split_whitespace();
                let first = parts.next().unwrap_or("");
                let base = Path::new(first)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(first)
                    .trim_end_matches(".exe")
                    .trim_end_matches(".com")
                    .to_string();
                (base, parts.map(String::from).collect())
            }
        };
    let lower_args: Vec<String> = arg_tokens.iter().map(|s| s.to_ascii_lowercase()).collect();

    // 2a. Executable-level hard deny (prevents false positives like `dotnet format` or `cargo test shutdown`)
    const HARD_DENY_EXES: &[(&str, &str)] = &[
        ("format", "disk formatting"),
        ("diskpart", "disk partitioning"),
        ("mkfs", "filesystem formatting"),
        ("bcdedit", "boot configuration modification"),
        ("shutdown", "system shutdown"),
        ("reboot", "system reboot"),
        ("poweroff", "system poweroff"),
        ("stop-computer", "PowerShell shutdown"),
        ("restart-computer", "PowerShell reboot"),
        ("sudo", "privilege escalation (sudo)"),
        ("runas", "privilege escalation (runas)"),
        ("icacls", "Windows ACL modification"),
        ("passwd", "password modification"),
        ("chpasswd", "password modification"),
        ("invoke-expression", "PowerShell Invoke-Expression"),
        ("iex", "PowerShell IEX execution"),
        ("invoke-command", "PowerShell Invoke-Command"),
        ("icm", "PowerShell Invoke-Command alias"),
        ("start-process", "PowerShell Start-Process"),
        ("saps", "PowerShell Start-Process alias"),
        ("remove-item", "PowerShell destructive Remove-Item"),
        ("certutil", "certutil download/decode abuse"),
        ("bitsadmin", "bitsadmin download abuse"),
        ("schtasks", "scheduled task persistence"),
        ("crontab", "cron persistence"),
    ];
    for (denied_exe, reason) in HARD_DENY_EXES {
        if exe_name == *denied_exe || exe_name.starts_with("mkfs.") {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: executable '{}' is blocked ({})",
                exe_name,
                reason
            );
        }
    }

    // 2b. Token-level destructive deletion guard (catches flag splits & PowerShell aliases like
    // `rm -r -fo`, `rm --recursive --force`, `ri -r`, `erase /f`, `del /f`, `rd /s`)
    if matches!(
        exe_name.as_str(),
        "rm" | "ri" | "del" | "erase" | "rd" | "rmdir"
    ) {
        let has_recursive_or_force = lower_args.iter().any(|a| {
            matches!(
                a.as_str(),
                "-r" | "-rf"
                    | "-fr"
                    | "-f"
                    | "-fo"
                    | "-force"
                    | "-recurse"
                    | "--recursive"
                    | "--force"
                    | "/s"
                    | "/f"
                    | "/q"
            ) || (a.starts_with('-')
                && !a.starts_with("--")
                && (a.contains('r') && a.contains('f')))
        });
        if has_recursive_or_force {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: destructive deletion command '{} {}' is blocked",
                exe_name,
                lower_args.join(" ")
            );
        }
    }

    // 2c. Hardcoded multi-token destructive / RCE / sensitive-path patterns
    const HARD_DENY_PATTERNS: &[(&str, &str)] = &[
        // Destructive filesystem & disk ops
        ("rm -rf", "recursive forced deletion"),
        ("rm -fr", "recursive forced deletion"),
        ("rmdir /s", "recursive directory deletion"),
        ("rd /s", "recursive directory deletion"),
        ("del /f", "forced file deletion"),
        ("del /q", "quiet batch file deletion"),
        ("remove-item", "PowerShell destructive Remove-Item"),
        ("dd if=", "raw disk write"),
        ("cipher /w", "disk wipe"),
        ("reg delete", "Windows registry deletion"),
        // Privilege escalation & account tampering
        ("chmod 777", "overly permissive chmod 777"),
        ("chown -r", "recursive ownership change"),
        ("net user", "Windows user account modification"),
        ("net localgroup", "Windows group modification"),
        // Remote code execution / obfuscation
        ("invoke-expression", "PowerShell Invoke-Expression"),
        ("iex ", "PowerShell IEX execution"),
        ("iex(", "PowerShell IEX execution"),
        ("-encodedcommand", "encoded PowerShell command"),
        ("-enc ", "encoded PowerShell command"),
        ("nc -e", "reverse shell"),
        ("ncat -e", "reverse shell"),
        // Destructive git operations
        ("git push --force", "destructive git force push"),
        ("git push -f", "destructive git force push"),
        ("git reset --hard", "destructive git hard reset"),
        ("git clean -f", "destructive git clean"),
        ("git clean -fd", "destructive git clean"),
        ("git clean -fx", "destructive git clean"),
        ("git clean -df", "destructive git clean"),
        // Sensitive host/server secrets & system files
        (
            ".master.key",
            "access to mcp-server-box master encryption key",
        ),
        (
            "plugin-auth.json",
            "access to mcp-server-box plugin credentials",
        ),
        (
            "mcp-server-box.db",
            "access to mcp-server-box SQLite database",
        ),
        (".ssh/id_rsa", "SSH private key access"),
        (".ssh\\id_rsa", "SSH private key access"),
        (".ssh/id_ed25519", "SSH private key access"),
        (".ssh\\id_ed25519", "SSH private key access"),
        ("/etc/shadow", "system password file access"),
        ("/etc/passwd", "system passwd file access"),
        ("windows\\system32", "Windows System32 directory access"),
        ("windows/system32", "Windows System32 directory access"),
    ];

    for (pat, reason) in HARD_DENY_PATTERNS {
        if lower.contains(pat) {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: matched built-in guard '{}' ({})",
                pat,
                reason
            );
        }
    }

    // Protect mcp-server-box's config.toml against file reading/copying/exfiltration commands while
    // avoiding false positives on build tools like `cargo build --config config.toml` or `hugo --config config.toml`.
    if lower.contains("config.toml") {
        let is_safe_build_config_flag = matches!(
            exe_name.as_str(),
            "cargo" | "hugo" | "mdbook" | "nextest" | "wrangler" | "ruff" | "pytest"
        ) && lower_args
            .windows(2)
            .any(|w| (w[0] == "--config" || w[0] == "-c") && w[1].ends_with("config.toml"));
        if !is_safe_build_config_flag {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: matched built-in guard 'config.toml' (access to mcp-server-box config/secrets)"
            );
        }
    }

    // Case-sensitive check for `git branch -D` (force delete branch)
    if norm.contains("git branch -D") {
        bail!("DANGEROUS_COMMAND_BLOCKED: 'git branch -D' (force branch deletion) is blocked");
    }

    // Guard git argument-injection flags that execute arbitrary commands or override hooks/ssh/fsmonitor
    if exe_name == "git" {
        // 1) Case-sensitive global pre-subcommand scan for `-c` / `-c<key>=<val>` (allows `git -C <dir>` and subcommand `-c` like `git grep -c`)
        let mut skip_val = false;
        for raw in &arg_tokens {
            if skip_val {
                skip_val = false;
                continue;
            }
            if matches!(
                raw.as_str(),
                "-C" | "--git-dir" | "--work-tree" | "--namespace" | "--super-prefix"
            ) {
                skip_val = true;
                continue;
            }
            if raw == "-c" || raw.starts_with("-c") {
                bail!(
                    "DANGEROUS_COMMAND_BLOCKED: git config-override flag '{}' is blocked",
                    raw
                );
            }
            if !raw.starts_with('-') {
                // Reached git subcommand
                break;
            }
        }
        // 2) Full-argv scan for execution-hook flags and dangerous `git config` keys
        for (idx, arg) in lower_args.iter().enumerate() {
            if arg == "--config-env"
                || arg.starts_with("--config-env=")
                || arg == "--upload-pack"
                || arg.starts_with("--upload-pack=")
                || arg == "--receive-pack"
                || arg.starts_with("--receive-pack=")
                || arg == "--exec-path"
                || arg.starts_with("--exec-path=")
            {
                bail!(
                    "DANGEROUS_COMMAND_BLOCKED: git execution/config-override flag '{}' is blocked",
                    arg
                );
            }
            if arg == "config" {
                let tail = &lower_args[idx + 1..];
                if tail.iter().any(|t| {
                    t.contains("core.fsmonitor")
                        || t.contains("core.sshcommand")
                        || t.contains("core.hookspath")
                        || t.contains("core.pager")
                        || t.contains("core.editor")
                        || t.contains("credential.helper")
                        || t.starts_with("alias.")
                }) {
                    bail!(
                        "DANGEROUS_COMMAND_BLOCKED: modifying dangerous git config key via 'git config' is blocked"
                    );
                }
            }
        }
    }

    // 3. Guard dangerous inline interpreter one-liners (interpreter-specific & case-sensitive)
    let is_inline_script = match exe_name.as_str() {
        "python" | "python3" | "py" => arg_tokens
            .iter()
            .any(|a| a == "-c" || (a.starts_with("-c") && !a.starts_with("--") && a.len() > 2)),
        "node" => arg_tokens.iter().any(|a| {
            a == "-e"
                || a == "--eval"
                || a.starts_with("--eval=")
                || a == "-p"
                || a == "--print"
                || a.starts_with("--print=")
                || (a.starts_with("-e") && !a.starts_with("--") && a.len() > 2)
                || (a.starts_with("-p") && !a.starts_with("--") && a.len() > 2)
        }),
        _ => false,
    };
    if is_inline_script {
        const DANGEROUS_INLINE: &[&str] = &[
            "rmtree",
            "rmsync",
            "unlink",
            "os.system",
            "subprocess",
            "child_process",
            "exec(",
            "eval(",
        ];
        for pat in DANGEROUS_INLINE {
            if lower.contains(pat) {
                bail!(
                    "DANGEROUS_COMMAND_BLOCKED: dangerous inline interpreter call '{}' is blocked",
                    pat
                );
            }
        }
    }

    // 4. User-configured custom blocked patterns (case-insensitive substring match)
    for pat in custom_blocked {
        let p = pat.trim();
        if !p.is_empty() && lower.contains(&p.to_ascii_lowercase()) {
            bail!(
                "DANGEROUS_COMMAND_BLOCKED: matched custom security rule '{}'",
                p
            );
        }
    }

    Ok(())
}

/// Detect whether the current server process is running with elevated OS privileges
/// (Administrator token on Windows, root EUID 0 on Unix).
pub fn is_process_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;

        #[repr(C)]
        struct TokenElevation {
            token_is_elevated: u32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }

        #[link(name = "advapi32")]
        extern "system" {
            fn OpenProcessToken(
                process_handle: *mut c_void,
                desired_access: u32,
                token_handle: *mut *mut c_void,
            ) -> i32;
            fn GetTokenInformation(
                token_handle: *mut c_void,
                token_information_class: u32,
                token_information: *mut c_void,
                token_information_length: u32,
                return_length: *mut u32,
            ) -> i32;
        }

        unsafe {
            let mut token: *mut c_void = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0
                || token.is_null()
            {
                return false;
            }
            let mut elevation = TokenElevation {
                token_is_elevated: 0,
            };
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&mut elevation as *mut TokenElevation).cast::<c_void>(),
                std::mem::size_of::<TokenElevation>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            ok != 0 && elevation.token_is_elevated != 0
        }
    }

    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }

    #[cfg(not(any(target_os = "windows", unix)))]
    {
        false
    }
}

/// Validate command against dangerous-command denylist AND policy whitelist.
pub fn validate_command_with_denylist(
    command: &str,
    whitelist: &[String],
    custom_blocked: &[String],
) -> Result<()> {
    validate_command_with_context(
        command,
        whitelist,
        custom_blocked,
        None,
        None,
        "policy command whitelist",
    )
}

/// Validate command against dangerous-command denylist AND policy whitelist,
/// attaching actionable policy name and Web UI location hints on rejection.
pub fn validate_command_with_context(
    command: &str,
    whitelist: &[String],
    custom_blocked: &[String],
    policy_id: Option<&str>,
    policy_name: Option<&str>,
    whitelist_label: &str,
) -> Result<()> {
    check_dangerous_command(command, custom_blocked)?;

    let trimmed = command.trim();
    let first_token = match crate::proc_pool::split_command_argv(trimmed) {
        Ok((prog, _)) => prog,
        Err(_) => trimmed
            .split_whitespace()
            .next()
            .ok_or_else(|| anyhow!("EMPTY_COMMAND"))?
            .to_string(),
    };
    let has_path_sep =
        first_token.contains('/') || first_token.contains('\\') || first_token.contains(':');
    if has_path_sep {
        // Path-qualified executables (e.g. `./git.exe`, `.\cargo.exe`, `/tmp/node`) must never
        // match bare basename whitelist entries like `git` — only an explicit full-path entry.
        if !whitelist.iter().any(|allowed| allowed == &first_token) {
            bail!(
                "COMMAND_NOT_WHITELISTED: path-qualified executable '{}' is forbidden unless explicitly whitelisted by exact path",
                first_token
            );
        }
        return Ok(());
    }
    let exe_name = Path::new(&first_token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&first_token)
        .trim_end_matches(".exe");

    if !whitelist.iter().any(|allowed| allowed == exe_name) {
        if let (Some(pid), Some(pname)) = (policy_id, policy_name) {
            bail!(
                "COMMAND_NOT_WHITELISTED: '{}' is not in {} {:?} for policy '{}' (id: '{}'). Hint: open Web UI -> 权限方案 -> select policy '{}' -> 运行命令与程序 -> {} and add '{}'.",
                exe_name,
                whitelist_label,
                whitelist,
                pname,
                pid,
                pname,
                whitelist_label,
                exe_name
            );
        }
        bail!(
            "COMMAND_NOT_WHITELISTED: '{}' is not in {} {:?}",
            exe_name,
            whitelist_label,
            whitelist
        );
    }
    Ok(())
}

/// Validate command against policy whitelist and built-in dangerous command guard.
#[allow(dead_code)]
pub fn validate_command_whitelist(command: &str, whitelist: &[String]) -> Result<()> {
    validate_command_with_denylist(command, whitelist, &[])
}

/// Static pre-check for local script files executed via an interpreter
/// (`python`, `python3`, `py`, `node`, `pwsh`, `powershell`, `bash`, `sh`, `cmd`).
/// Reads up to 256 KiB of any referenced script file before spawning the process and
/// blocks destructive file deletion / wipe / shell-escape patterns.
pub fn check_script_file_safety(
    workspace_root: &Path,
    command: &str,
    explicit_args: Option<&[String]>,
) -> Result<()> {
    use std::io::Read;
    const MAX_SCAN_BYTES: u64 = 256 * 1024;

    let (exe_token, arg_tokens): (String, Vec<String>) = match explicit_args {
        Some(args) => (
            command
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_string(),
            args.iter()
                .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                .collect(),
        ),
        None => match crate::proc_pool::split_command_argv(command.trim()) {
            Ok((prog, args)) => (prog, args),
            Err(_) => {
                let mut parts = command.split_whitespace();
                let first = match parts.next() {
                    Some(tok) => tok.trim_matches(|c| c == '"' || c == '\'').to_string(),
                    None => return Ok(()),
                };
                let rest = parts
                    .map(|s| s.trim_matches(|c| c == '"' || c == '\'').to_string())
                    .collect();
                (first, rest)
            }
        },
    };

    let exe_name = Path::new(&exe_token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&exe_token)
        .to_ascii_lowercase();
    let exe_name = exe_name.trim_end_matches(".exe");

    const INTERPRETERS: &[&str] = &[
        "python",
        "python3",
        "py",
        "node",
        "pwsh",
        "powershell",
        "bash",
        "sh",
        "cmd",
    ];
    if !INTERPRETERS.contains(&exe_name) {
        return Ok(());
    }

    // Direct destructive deletion / wipe patterns inside script files
    const SCRIPT_DIRECT_DENY: &[(&str, &str)] = &[
        (
            "shutil.rmtree",
            "recursive directory deletion (shutil.rmtree)",
        ),
        (".rmtree(", "recursive directory deletion (.rmtree)"),
        ("fs.rmsync", "recursive/forced file deletion (fs.rmSync)"),
        (".rmsync(", "recursive/forced file deletion (.rmSync)"),
        ("fs.rmdirsync", "directory deletion (fs.rmdirSync)"),
        (".rmdirsync(", "directory deletion (.rmdirSync)"),
        ("fs.promises.rm", "file/dir deletion (fs.promises.rm)"),
        ("fs.promises.unlink", "file deletion (fs.promises.unlink)"),
        ("fs.unlinksync", "file deletion (fs.unlinkSync)"),
        (".unlinksync(", "file deletion (.unlinkSync)"),
        ("rimraf", "recursive deletion (rimraf)"),
        ("os.remove(", "file deletion (os.remove)"),
        ("os.unlink(", "file deletion (os.unlink)"),
        (".unlink(", "file deletion (.unlink)"),
        ("remove-item", "PowerShell destructive Remove-Item"),
        ("del /f", "forced file deletion (del /f)"),
        ("del /q", "quiet batch file deletion (del /q)"),
        ("rd /s", "recursive directory deletion (rd /s)"),
        ("rmdir /s", "recursive directory deletion (rmdir /s)"),
        ("rm -rf", "recursive forced deletion (rm -rf)"),
        ("rm -fr", "recursive forced deletion (rm -fr)"),
        ("diskpart", "disk partitioning"),
        ("cipher /w", "disk wipe"),
        ("reg delete", "Windows registry deletion"),
    ];

    const SHELL_ESCAPE_PRIMITIVES: &[&str] = &[
        "os.system(",
        "os.popen(",
        "subprocess.",
        "child_process",
        "execsync(",
        "spawnsync(",
    ];

    const DESTRUCTIVE_SHELL_KEYWORDS: &[&str] = &[
        "rm -",
        "rmdir",
        "del ",
        "erase ",
        "remove-item",
        "unlink",
        "rmtree",
        "diskpart",
        "cipher",
        "format ",
        "reg delete",
        "shutdown",
        "schtasks",
    ];

    const SCRIPT_EXTS: &[&str] = &[
        "py", "js", "mjs", "cjs", "ts", "ps1", "sh", "bash", "bat", "cmd",
    ];

    // Extra bypass rules enforced strictly on inline code flags (`python -c`, `node -e`/`--eval`/`-p`, etc.)
    // so whitelisted interpreters cannot be used to bypass `shell_whitelist` or `desktop_launch_app`.
    const INLINE_BYPASS_DENY: &[(&str, &str)] = &[
        (
            ".startfile(",
            "arbitrary executable launch via os.startfile (use desktop_launch_app instead)",
        ),
        (
            "shellexecute",
            "arbitrary ShellExecute invocation (use desktop_launch_app instead)",
        ),
        (
            "win32process.createprocess",
            "arbitrary Win32 CreateProcess invocation",
        ),
        ("ctypes.windll.shell32", "direct shell32 FFI invocation"),
        (
            "os.system(",
            "inline shell escape via os.system (use whitelisted shell_exec directly)",
        ),
        (
            ").system(",
            "inline shell escape via dynamic os.system (use whitelisted shell_exec directly)",
        ),
        (
            "os.popen(",
            "inline shell escape via os.popen (use whitelisted shell_exec directly)",
        ),
        (
            ").popen(",
            "inline shell escape via dynamic os.popen (use whitelisted shell_exec directly)",
        ),
        (
            "subprocess.popen(",
            "inline subprocess launch (use whitelisted shell_exec directly)",
        ),
        (
            "subprocess.run(",
            "inline subprocess launch (use whitelisted shell_exec directly)",
        ),
        (
            "subprocess.call(",
            "inline subprocess launch (use whitelisted shell_exec directly)",
        ),
        (
            "subprocess.check_output(",
            "inline subprocess launch (use whitelisted shell_exec directly)",
        ),
        (
            "subprocess.check_call(",
            "inline subprocess launch (use whitelisted shell_exec directly)",
        ),
        (
            "child_process",
            "inline Node child_process shell escape (use whitelisted shell_exec directly)",
        ),
        (
            "start-process",
            "inline Start-Process launch (use desktop_launch_app instead)",
        ),
    ];

    let scan_inline_payload = |flag: &str, payload: &str| -> Result<()> {
        let lower = payload.to_ascii_lowercase();
        for (pat, reason) in SCRIPT_DIRECT_DENY {
            if lower.contains(pat) {
                bail!(
                    "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) matched static safety rule '{}' ({})",
                    exe_name,
                    flag,
                    pat,
                    reason
                );
            }
        }
        for (pat, reason) in INLINE_BYPASS_DENY {
            if lower.contains(pat) {
                bail!(
                    "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) matched bypass safety rule '{}' ({})",
                    exe_name,
                    flag,
                    pat,
                    reason
                );
            }
        }
        if SHELL_ESCAPE_PRIMITIVES
            .iter()
            .any(|prim| lower.contains(prim))
        {
            for kw in DESTRUCTIVE_SHELL_KEYWORDS {
                if lower.contains(kw) {
                    bail!(
                        "INLINE_SCRIPT_PRECHECK_BLOCKED: inline code ({} {}) combines subprocess/shell execution with destructive keyword '{}'",
                        exe_name,
                        flag,
                        kw
                    );
                }
            }
        }
        Ok(())
    };

    let mut skip_next = false;
    let mut checked_positional = false;

    for (idx, tok) in arg_tokens.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let lower_tok = tok.to_ascii_lowercase();
        let attached_inline: Option<(&str, &str)> = match exe_name {
            "python" | "python3" | "py" | "bash" | "sh" => {
                if tok.len() > 2 && tok.starts_with("-c") && !tok.starts_with("--") {
                    Some(("-c", &tok[2..]))
                } else {
                    None
                }
            }
            "node" => {
                if let Some(rest) = tok.strip_prefix("--eval=") {
                    Some(("--eval=", rest))
                } else if let Some(rest) = tok.strip_prefix("-e=") {
                    Some(("-e=", rest))
                } else if let Some(rest) = tok.strip_prefix("--print=") {
                    Some(("--print=", rest))
                } else if let Some(rest) = tok.strip_prefix("-p=") {
                    Some(("-p=", rest))
                } else if tok.len() > 2 && tok.starts_with("-e") && !tok.starts_with("--") {
                    Some(("-e", &tok[2..]))
                } else if tok.len() > 2 && tok.starts_with("-p") && !tok.starts_with("--") {
                    Some(("-p", &tok[2..]))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((flag, rest)) = attached_inline {
            scan_inline_payload(flag, rest)?;
            continue;
        }
        let is_inline_flag = match exe_name {
            "python" | "python3" | "py" | "bash" | "sh" => tok == "-c",
            "node" => matches!(tok.as_str(), "-e" | "--eval" | "-p" | "--print"),
            "pwsh" | "powershell" => lower_tok == "-command" || lower_tok == "-c",
            "cmd" => lower_tok == "/c" || lower_tok == "/k",
            _ => false,
        };
        if is_inline_flag {
            if explicit_args.is_some() {
                if let Some(payload) = arg_tokens.get(idx + 1) {
                    scan_inline_payload(&lower_tok, payload)?;
                }
                skip_next = true;
                continue;
            } else {
                // Single command-line string mode: remaining tokens belong to the inline snippet
                if idx + 1 < arg_tokens.len() {
                    let joined = arg_tokens[idx + 1..].join(" ");
                    scan_inline_payload(&lower_tok, &joined)?;
                }
                break;
            }
        }
        if lower_tok == "-m" {
            skip_next = true;
            continue;
        }
        if tok.is_empty() || tok.starts_with('-') || tok.starts_with('/') {
            continue;
        }

        let p = Path::new(tok);
        let has_script_ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| SCRIPT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false);

        if !has_script_ext && checked_positional {
            continue;
        }
        checked_positional = true;

        let candidate = if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace_root.join(p)
        };
        if !candidate.is_file() {
            continue;
        }

        let file = match std::fs::File::open(&candidate) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let mut buf = Vec::new();
        if file.take(MAX_SCAN_BYTES).read_to_end(&mut buf).is_err() {
            continue;
        }
        let content_lower = String::from_utf8_lossy(&buf).to_ascii_lowercase();

        for (pat, reason) in SCRIPT_DIRECT_DENY {
            if content_lower.contains(pat) {
                bail!(
                    "SCRIPT_STATIC_PRECHECK_BLOCKED: script '{}' matched static safety rule '{}' ({})",
                    tok,
                    pat,
                    reason
                );
            }
        }

        if SHELL_ESCAPE_PRIMITIVES
            .iter()
            .any(|prim| content_lower.contains(prim))
        {
            for kw in DESTRUCTIVE_SHELL_KEYWORDS {
                if content_lower.contains(kw) {
                    bail!(
                        "SCRIPT_STATIC_PRECHECK_BLOCKED: script '{}' combines subprocess/shell execution with destructive keyword '{}'",
                        tok,
                        kw
                    );
                }
            }
        }
    }

    Ok(())
}

/// Strip ANSI CSI/OSC color & cursor escape sequences from terminal/command output.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence ends with byte in 0x40..=0x7E ('@'..='~')
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence ends with BEL (\x07) or ST (\x1b\\)
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' {
                            break;
                        }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Strip ANSI codes; if output exceeds `max_bytes` (e.g. 10 KiB), preserve head 40% + tail 60%
/// and spool the complete cleaned output to `logs_dir/<label>_<id>.log` so Gemini never misses tail errors.
pub fn format_bounded_output(raw: &str, max_bytes: usize, logs_dir: &Path, label: &str) -> String {
    let cleaned = strip_ansi_codes(raw);
    let total = cleaned.len();
    if total <= max_bytes {
        return cleaned;
    }

    let head_budget = ((max_bytes * 4) / 10).max(512);
    let tail_budget = max_bytes.saturating_sub(head_budget).max(512);

    let mut head_end = head_budget.min(total);
    while head_end > 0 && !cleaned.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = total.saturating_sub(tail_budget).max(head_end);
    while tail_start < total && !cleaned.is_char_boundary(tail_start) {
        tail_start += 1;
    }

    let omitted = tail_start.saturating_sub(head_end);
    let log_note = {
        let safe_label: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let fname = format!(
            "{}_{}.log",
            safe_label,
            &uuid::Uuid::new_v4().simple().to_string()[..10]
        );
        let full_path = logs_dir.join(fname);
        if std::fs::create_dir_all(logs_dir).is_ok()
            && std::fs::write(&full_path, cleaned.as_bytes()).is_ok()
        {
            format!(
                "full_log_path={}",
                crate::config::normalize_display_path(&full_path.to_string_lossy())
            )
        } else {
            "full_log_path=unavailable".to_string()
        }
    };

    format!(
        "{}\n\n... [output truncated: total {} bytes, omitted {} middle bytes (kept head {}B + tail {}B); {}] ...\n\n{}",
        &cleaned[..head_end],
        total,
        omitted,
        head_end,
        total - tail_start,
        log_note,
        &cleaned[tail_start..]
    )
}

/// UTF-8 safe truncation to max_bytes (default 32KB)
pub fn truncate_output(mut text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes.saturating_sub(64);
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let total = text.len();
    text.truncate(cut);
    text.push_str(&format!(
        "\n... [truncated: showing {} of {} bytes (limit {} bytes)]",
        cut, total, max_bytes
    ));
    text
}
