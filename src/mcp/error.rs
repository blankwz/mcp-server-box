/// Structured classification for MCP tool execution errors.
/// Replaces scattered `msg.starts_with(...)` prefix checks with a single source of truth
/// for audit status (`blocked` vs `error`), retryability, and agent recovery hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolErrorMeta {
    pub audit_status: &'static str,
    pub code: &'static str,
    pub retryable: bool,
    pub recovery_hint: Option<&'static str>,
}

const BLOCKED_RULES: &[(&str, bool, Option<&'static str>)] = &[
    (
        "KILLED_BY_KILL_SWITCH",
        false,
        Some("Server Kill Switch is active; wait for the user to disable it in Admin UI or system tray."),
    ),
    (
        "POLICY_READONLY",
        false,
        Some("Server is in READONLY mode; switch to READWRITE in Admin UI before retrying mutating tools."),
    ),
    (
        "POLICY_",
        false,
        Some("Call `policy_self_inspect` to inspect your token's permitted tools and command whitelists."),
    ),
    (
        "TOOL_PROFILE_BLOCKED",
        false,
        Some("This tool is outside the token's active tool_profile; adjust it in Admin UI -> Tokens if needed."),
    ),
    (
        "WORKSPACE_",
        false,
        Some("Call `workspace_list` to verify the exact authorized workspace name and permission (RO/RW)."),
    ),
    (
        "PATH_",
        false,
        Some("Verify the path is relative to the workspace root and not excluded by `.mcpignore`."),
    ),
    (
        "COMMAND_",
        false,
        Some("Call `policy_self_inspect` to check `shell_whitelist`, or retry with `request_oneshot_approval: true`."),
    ),
    (
        "DANGEROUS_COMMAND_BLOCKED",
        false,
        Some("Reformulate the command without forbidden shell metacharacters or destructive patterns."),
    ),
    (
        "HOST_FORBIDDEN",
        false,
        Some("Target host is outside allowed loopback/network rules."),
    ),
    (
        "WRITE_GUARD",
        true,
        Some("Read the target file with `fs_read` first before overwriting, or pass `force: true` if intentional."),
    ),
    ("PROTECTED_PROCESS_BLOCKED", false, None),
    ("PERMISSION_DENIED", false, None),
    ("DESKTOP_", false, None),
    ("SENSITIVE_ACTION_BLOCKED", false, None),
    ("HOTKEY_BLOCKED", false, None),
    ("RAW_COORDINATES_DENIED", false, None),
    ("INTERRUPTED_BY_USER", false, None),
    ("CANCELLED_BY_ADMIN", false, None),
    ("HUMAN_ONLY_OPERATION", false, None),
    ("GROUP_DENIED", false, None),
];

pub fn classify_tool_error(msg: &str) -> ToolErrorMeta {
    for &(prefix, retryable, hint) in BLOCKED_RULES {
        if msg.starts_with(prefix) {
            return ToolErrorMeta {
                audit_status: "blocked",
                code: prefix.trim_end_matches('_'),
                retryable,
                recovery_hint: hint,
            };
        }
    }
    let code = msg
        .split([':', ' ', '['])
        .next()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
        .unwrap_or("TOOL_ERROR");
    ToolErrorMeta {
        audit_status: "error",
        code: if code == "TOOL_ERROR" {
            "TOOL_ERROR"
        } else {
            "EXECUTION_ERROR"
        },
        retryable: matches!(code, "TIMEOUT" | "PATCH_MISMATCH" | "CONFLICT"),
        recovery_hint: None,
    }
}

/// Append a concise recovery hint when the error message does not already include one.
/// Preserves the original leading error code verbatim for backwards compatibility.
pub fn format_agent_error(msg: &str) -> (String, ToolErrorMeta) {
    let meta = classify_tool_error(msg);
    if let Some(hint) = meta.recovery_hint {
        if !msg.contains("Hint:") && !msg.contains("hint:") {
            return (format!("{}\nHint: {}", msg, hint), meta);
        }
    }
    (msg.to_string(), meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_blocked_and_runtime_errors_accurately() {
        let b = classify_tool_error("WORKSPACE_FORBIDDEN: workspace 'secret' not allowed");
        assert_eq!(b.audit_status, "blocked");
        assert_eq!(b.code, "WORKSPACE");
        assert!(!b.retryable);
        assert!(b.recovery_hint.is_some());

        let wg = classify_tool_error("WRITE_GUARD: read file before overwriting");
        assert_eq!(wg.audit_status, "blocked");
        assert!(wg.retryable);

        let e = classify_tool_error("failed to parse JSON argument");
        assert_eq!(e.audit_status, "error");
        assert_eq!(e.code, "TOOL_ERROR");
        assert!(e.recovery_hint.is_none());
    }

    #[test]
    fn format_agent_error_preserves_prefix_and_avoids_duplicate_hints() {
        let (formatted, meta) = format_agent_error("PATH_DENIED: outside workspace");
        assert_eq!(meta.audit_status, "blocked");
        assert!(formatted.starts_with("PATH_DENIED: outside workspace"));
        assert!(formatted.contains("Hint: "));

        let (already, _) = format_agent_error("PATH_DENIED: bad path. Hint: custom");
        assert_eq!(already, "PATH_DENIED: bad path. Hint: custom");
    }
}
