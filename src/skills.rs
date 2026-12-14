use crate::config::SkillsConfig;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DiscoveredSkill {
    pub name: String,
    pub description: String,
    pub path: String,
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        if let Some(home) = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
        {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

/// Parse simple YAML frontmatter (`--- ... ---`) from a `SKILL.md` file to extract `name` and `description`.
pub fn parse_skill_frontmatter(content: &str) -> Option<(String, String)> {
    let trimmed = content.trim_start_matches('\u{feff}');
    let rest = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))?;
    let end_idx = rest.find("\n---").or_else(|| rest.find("\r\n---"))?;
    let yaml_block = &rest[..end_idx];

    let mut name = String::new();
    let mut desc = String::new();
    for line in yaml_block.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("name:") {
            name = unquote_yaml(v);
        } else if let Some(v) = l.strip_prefix("description:") {
            desc = unquote_yaml(v);
        }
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

pub fn discover_local_skills(cfg: &SkillsConfig) -> Vec<DiscoveredSkill> {
    if !cfg.enabled {
        return vec![];
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw_dir in &cfg.paths {
        let dir = expand_tilde(raw_dir);
        if !dir.is_dir() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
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
                if seen.insert(name.clone()) {
                    let clean_desc = if description.len() > 160 {
                        let mut cut = 160;
                        while cut > 0 && !description.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        format!("{}...", &description[..cut])
                    } else {
                        description
                    };
                    out.push(DiscoveredSkill {
                        name,
                        description: clean_desc,
                        path: crate::config::normalize_display_path(&skill_file.to_string_lossy()),
                    });
                }
            }
            if out.len() >= 40 {
                return out;
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn format_skills_instructions(cfg: &SkillsConfig) -> Option<String> {
    let skills = discover_local_skills(cfg);
    if skills.is_empty() {
        return None;
    }
    let mut buf = String::from("\n\nLocal host skills available (read the SKILL.md if relevant):");
    for s in skills {
        if s.description.is_empty() {
            buf.push_str(&format!("\n- `{}` ({})", s.name, s.path));
        } else {
            buf.push_str(&format!("\n- `{}`: {} ({})", s.name, s.description, s.path));
        }
    }
    Some(buf)
}

#[allow(dead_code)]
fn _path_check(_p: &Path) {}
