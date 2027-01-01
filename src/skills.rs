use crate::config::{SkillsConfig, WorkspaceConfig};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

const MAX_SKILL_FILE_BYTES: u64 = 256 * 1024;
const MAX_SKILL_FILES_PER_DIR: usize = 50;
const MAX_DISCOVERED_SKILLS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredSkill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub source_dir: String,
    /// Optional workspace name if discovered inside a project workspace (`.claude/skills`, `.agents/skills`, `.mcp-server-box/skills`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub files: Vec<String>,
    pub enabled: bool,
    pub managed: bool,
    #[serde(skip)]
    pub dir_path: PathBuf,
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
        {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

/// Primary managed skills directory (first configured path, defaulting to `~/.mcp-server-box/skills`).
pub fn primary_managed_skills_dir(cfg: &SkillsConfig) -> PathBuf {
    cfg.paths
        .first()
        .map(|p| expand_tilde(p))
        .unwrap_or_else(|| expand_tilde("~/.mcp-server-box/skills"))
}

/// Parse YAML frontmatter (`--- ... ---`) from a `SKILL.md` file to extract `name` and `description`.
/// Supports single-line values (quoted or plain) as well as YAML block scalars (`>`, `>-`, `|`, `|-`).
pub fn parse_skill_frontmatter(content: &str) -> Option<(String, String)> {
    let trimmed = content.trim_start_matches('\u{feff}');
    let rest = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))?;
    let end_idx = rest.find("\n---").or_else(|| rest.find("\r\n---"))?;
    let yaml_block = &rest[..end_idx];

    let lines: Vec<&str> = yaml_block.lines().collect();
    let mut name = String::new();
    let mut desc = String::new();
    let mut i = 0usize;

    while i < lines.len() {
        let raw_line = lines[i];
        let trimmed_line = raw_line.trim();
        // Only treat non-indented lines as top-level YAML keys
        let is_top_level = !raw_line.starts_with(' ') && !raw_line.starts_with('\t');
        if is_top_level {
            if let Some(v) = trimmed_line.strip_prefix("name:") {
                name = unquote_yaml(v);
            } else if let Some(v) = trimmed_line.strip_prefix("description:") {
                let val = v.trim();
                if matches!(val, ">" | ">-" | ">+" | "|" | "|-" | "|+") || val.is_empty() {
                    let mut block_lines = Vec::new();
                    i += 1;
                    while i < lines.len() {
                        let next_line = lines[i];
                        if next_line.trim().is_empty() {
                            if !block_lines.is_empty() {
                                block_lines.push(String::new());
                            }
                            i += 1;
                            continue;
                        }
                        if next_line.starts_with(' ') || next_line.starts_with('\t') {
                            block_lines.push(next_line.trim().to_string());
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    // Trim trailing blank lines and join cleanly
                    while block_lines.last().map(|s| s.is_empty()).unwrap_or(false) {
                        block_lines.pop();
                    }
                    desc = block_lines
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    continue;
                } else {
                    desc = unquote_yaml(val);
                }
            }
        }
        i += 1;
    }

    if name.is_empty() {
        return None;
    }
    Some((name, desc))
}

fn unquote_yaml(raw: &str) -> String {
    let t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t[1..t.len() - 1].trim().to_string()
    } else {
        t.to_string()
    }
}

fn collect_skill_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    collect_skill_files_rec(root, root, 0, &mut out);
    out.sort();
    out
}

fn collect_skill_files_rec(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 4 || out.len() >= MAX_SKILL_FILES_PER_DIR {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_SKILL_FILES_PER_DIR {
            break;
        }
        let path = entry.path();
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.starts_with('.')
            || fname == "node_modules"
            || fname == "target"
            || fname == "__pycache__"
        {
            continue;
        }
        if path.is_dir() {
            collect_skill_files_rec(root, &path, depth + 1, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_skills_dir(
    dir: &Path,
    source_label: &str,
    workspace: Option<&str>,
    is_managed: bool,
    global_enabled: bool,
    disabled_set: &HashSet<String>,
    seen: &mut HashSet<String>,
    out: &mut Vec<DiscoveredSkill>,
) {
    if !dir.is_dir() || out.len() >= MAX_DISCOVERED_SKILLS {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_DISCOVERED_SKILLS {
            break;
        }
        let sub = entry.path();
        if !sub.is_dir() {
            continue;
        }
        let skill_file = sub.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&skill_file) else {
            continue;
        };
        if let Some((name, description)) = parse_skill_frontmatter(&content) {
            let key = name.to_ascii_lowercase();
            if seen.insert(key.clone()) {
                let clean_desc = if description.len() > 220 {
                    let mut cut = 220;
                    while cut > 0 && !description.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    format!("{}...", &description[..cut])
                } else {
                    description
                };
                let files = collect_skill_files(&sub);
                let enabled = global_enabled && !disabled_set.contains(&key);
                out.push(DiscoveredSkill {
                    name,
                    description: clean_desc,
                    path: crate::config::normalize_display_path(&skill_file.to_string_lossy()),
                    source_dir: source_label.to_string(),
                    workspace: workspace.map(String::from),
                    files,
                    enabled,
                    managed: is_managed,
                    dir_path: sub,
                });
            }
        }
    }
}

/// Discover all local skills across project workspaces AND configured global paths (including disabled ones, for Admin UI).
/// Project-level skills (`<workspace>/.mcp-server-box/skills`, `.claude/skills`, `.agents/skills`) are scanned first
/// so project conventions take precedence over global skills of the same name.
pub fn discover_local_skills_all(
    cfg: &SkillsConfig,
    workspaces: &[WorkspaceConfig],
) -> Vec<DiscoveredSkill> {
    let disabled_set: HashSet<String> = cfg
        .disabled_skills
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let managed_root = primary_managed_skills_dir(cfg);
    let managed_canon = dunce::canonicalize(&managed_root).ok();

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    // 1. Project-level skills inside each configured workspace
    const WS_SKILL_SUBDIRS: [&str; 3] =
        [".mcp-server-box/skills", ".claude/skills", ".agents/skills"];
    for ws in workspaces {
        let ws_root = PathBuf::from(&ws.path);
        if !ws_root.is_dir() {
            continue;
        }
        for rel in WS_SKILL_SUBDIRS {
            let dir = ws_root.join(rel);
            let label = format!("{}/{}", ws.name, rel);
            scan_skills_dir(
                &dir,
                &label,
                Some(&ws.name),
                false,
                cfg.enabled,
                &disabled_set,
                &mut seen,
                &mut out,
            );
        }
    }

    // 2. Global host skills directories
    for raw_dir in &cfg.paths {
        let dir = expand_tilde(raw_dir);
        let is_managed = match (&managed_canon, dunce::canonicalize(&dir).ok()) {
            (Some(a), Some(b)) => a == &b,
            _ => dir == managed_root,
        };
        scan_skills_dir(
            &dir,
            raw_dir,
            None,
            is_managed,
            cfg.enabled,
            &disabled_set,
            &mut seen,
            &mut out,
        );
    }

    // Sort project skills first, then alphabetical by name
    out.sort_by(|a, b| {
        b.workspace
            .is_some()
            .cmp(&a.workspace.is_some())
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });
    out
}

/// Discover enabled local skills only (for MCP exposure, tools, and prompts).
pub fn discover_local_skills(
    cfg: &SkillsConfig,
    workspaces: &[WorkspaceConfig],
) -> Vec<DiscoveredSkill> {
    if !cfg.enabled {
        return vec![];
    }
    discover_local_skills_all(cfg, workspaces)
        .into_iter()
        .filter(|s| s.enabled)
        .collect()
}

/// Safely read `SKILL.md` or a bundled relative file inside an enabled local or project skill directory.
pub fn read_skill_file(
    cfg: &SkillsConfig,
    workspaces: &[WorkspaceConfig],
    name: &str,
    rel_file: Option<&str>,
    allow_disabled: bool,
) -> Result<(DiscoveredSkill, String, String)> {
    let q = name.trim();
    if q.is_empty() {
        bail!("INVALID_ARGUMENT: skill 'name' cannot be empty");
    }
    let pool = if allow_disabled {
        discover_local_skills_all(cfg, workspaces)
    } else {
        discover_local_skills(cfg, workspaces)
    };
    let skill = pool
        .into_iter()
        .find(|s| s.name == q || s.name.eq_ignore_ascii_case(q))
        .ok_or_else(|| {
            anyhow!(
                "SKILL_NOT_FOUND: no enabled local skill matching '{}'. Call skill_list to inspect available skills.",
                q
            )
        })?;

    let rel_raw = rel_file
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("SKILL.md");

    let rel_path = Path::new(rel_raw);
    if rel_path.is_absolute() {
        bail!("PATH_ESCAPED: skill file path must be relative to the skill directory");
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            bail!("PATH_ESCAPED: skill file path cannot traverse outside the skill directory");
        }
    }

    let root_canon = dunce::canonicalize(&skill.dir_path)
        .map_err(|e| anyhow!("failed to resolve skill directory: {}", e))?;
    let target = root_canon.join(rel_path);
    let target_canon = dunce::canonicalize(&target).map_err(|_| {
        anyhow!(
            "SKILL_FILE_NOT_FOUND: '{}' not found in skill '{}'",
            rel_raw,
            skill.name
        )
    })?;
    if !target_canon.starts_with(&root_canon) {
        bail!("PATH_ESCAPED: symlink or path escapes skill directory");
    }
    let meta = std::fs::metadata(&target_canon)?;
    if !meta.is_file() {
        bail!("INVALID_ARGUMENT: '{}' is not a regular file", rel_raw);
    }
    if meta.len() > MAX_SKILL_FILE_BYTES {
        bail!(
            "FILE_TOO_LARGE: skill file '{}' is {} bytes (max {} bytes)",
            rel_raw,
            meta.len(),
            MAX_SKILL_FILE_BYTES
        );
    }
    let content = std::fs::read_to_string(&target_canon)
        .map_err(|e| anyhow!("failed to read UTF-8 skill file '{}': {}", rel_raw, e))?;
    let rel_norm = rel_raw.replace('\\', "/");
    Ok((skill, rel_norm, content))
}

/// Validate a skill identifier (`[a-zA-Z0-9_-]`, 1..=64 chars).
pub fn validate_skill_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("Skill name must be 1-64 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("Skill name may only contain letters, digits, '-' and '_'");
    }
    Ok(trimmed.to_string())
}

/// Create or update a managed local skill under `primary_managed_skills_dir(cfg)/<name>/SKILL.md`.
pub fn save_local_skill(cfg: &SkillsConfig, name: &str, content: &str) -> Result<PathBuf> {
    let safe_name = validate_skill_name(name)?;
    if parse_skill_frontmatter(content).is_none() {
        bail!("SKILL.md must begin with valid YAML frontmatter containing at least `name:` (between --- lines)");
    }
    let root = primary_managed_skills_dir(cfg);
    let dir = root.join(&safe_name);
    std::fs::create_dir_all(&dir)?;
    let skill_file = dir.join("SKILL.md");
    std::fs::write(&skill_file, content)?;
    Ok(skill_file)
}

/// Delete a managed local skill directory (strictly inside `primary_managed_skills_dir`).
pub fn delete_local_skill(cfg: &SkillsConfig, name: &str) -> Result<()> {
    let safe_name = validate_skill_name(name)?;
    let root = primary_managed_skills_dir(cfg);
    let target = root.join(&safe_name);
    if !target.is_dir() {
        bail!(
            "Managed skill '{}' not found in {}",
            safe_name,
            root.display()
        );
    }
    let root_canon = dunce::canonicalize(&root)?;
    let target_canon = dunce::canonicalize(&target)?;
    if !target_canon.starts_with(&root_canon) || target_canon == root_canon {
        bail!("PATH_ESCAPED: refusing to delete outside managed skills directory");
    }
    std::fs::remove_dir_all(&target_canon)?;
    Ok(())
}

/// Format deterministic, length-bounded skill index for MCP `ServerInfo.instructions`
/// when `skills.inject_into_instructions` is enabled.
pub fn format_skills_instructions(
    cfg: &SkillsConfig,
    workspaces: &[WorkspaceConfig],
) -> Option<String> {
    const MAX_TOTAL_BYTES: usize = 4096;
    let mut skills = discover_local_skills(cfg, workspaces);
    if skills.is_empty() {
        return None;
    }
    // Stable sort guarantees deterministic prompt prefix across reconnects (Prompt Cache friendly)
    skills.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.workspace.cmp(&b.workspace))
    });
    let max_items = cfg.max_injected_skills.clamp(1, 40);
    let mut buf = String::from(
        "\n\nLocal & project skills available (call `skill_read(name)` when a request matches):",
    );
    let mut included = 0usize;
    for s in skills.iter().take(max_items) {
        let ws_tag = s
            .workspace
            .as_deref()
            .map(|w| format!(" [project:{}]", w))
            .unwrap_or_default();
        let line = if s.description.is_empty() {
            format!("\n- `{}`{}", s.name, ws_tag)
        } else {
            let short_desc: String = s.description.chars().take(120).collect();
            format!("\n- `{}`{}: {}", s.name, ws_tag, short_desc)
        };
        if buf.len() + line.len() + 80 > MAX_TOTAL_BYTES {
            break;
        }
        buf.push_str(&line);
        included += 1;
    }
    if skills.len() > included {
        buf.push_str(&format!(
            "\n- ... (+{} more; call `skill_list` to search all)",
            skills.len() - included
        ));
    }
    Some(buf)
}

/// Format compact skill catalog hint injected dynamically into `skill_read`'s tool description
/// so MCP clients that don't surface `ServerInfo.instructions` still auto-discover and load local & project skills.
#[allow(dead_code)]
pub fn format_skills_tool_hint(cfg: &SkillsConfig, workspaces: &[WorkspaceConfig]) -> String {
    let skills = discover_local_skills(cfg, workspaces);
    if skills.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    let mut total_len = 0usize;
    const MAX_LEN: usize = 950;
    for s in &skills {
        let ws_prefix = s
            .workspace
            .as_deref()
            .map(|w| format!("[{}] ", w))
            .unwrap_or_default();
        let entry = if s.description.is_empty() {
            format!("{}{}", ws_prefix, s.name)
        } else {
            let short_desc: String = s.description.chars().take(55).collect();
            format!("{}{} ({})", ws_prefix, s.name, short_desc)
        };
        if total_len + entry.len() + 2 > MAX_LEN {
            parts.push(format!(
                "... (+{} more; call skill_list)",
                skills.len() - parts.len()
            ));
            break;
        }
        total_len += entry.len() + 2;
        parts.push(entry);
    }
    format!(
        " Automatically call this when a task matches a host or project skill. Available skills: {}.",
        parts.join("; ")
    )
}
