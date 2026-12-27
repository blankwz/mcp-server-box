use super::*;

pub fn detect_eol(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let lf_total = text.matches('\n').count();
    if crlf > 0 && crlf * 2 >= lf_total {
        "\r\n"
    } else {
        "\n"
    }
}

pub fn normalize_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

pub fn restore_eol(text_lf: &str, eol: &str) -> String {
    if eol == "\r\n" {
        text_lf.replace('\n', "\r\n")
    } else {
        text_lf.to_string()
    }
}

/// Apply one EOL-normalized replacement hunk and return `(updated_with_original_eol, occurrences, diff)`.
pub fn apply_eol_normalized_patch(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
) -> Result<(String, usize, String)> {
    let (updated, occ, diff, _) = apply_eol_normalized_patch_fuzzy(
        original,
        rel_path,
        old_str,
        new_str,
        replace_all,
        expected,
        false,
    )?;
    Ok((updated, occ, diff))
}

/// Apply one EOL-normalized replacement hunk with optional unique high-confidence fuzzy fallback (>= 90% similarity).
pub fn apply_eol_normalized_patch_fuzzy(
    original: &str,
    rel_path: &str,
    old_str: &str,
    new_str: &str,
    replace_all: bool,
    expected: Option<usize>,
    fuzzy: bool,
) -> Result<(String, usize, String, Option<f32>)> {
    let eol = detect_eol(original);
    let orig_lf = normalize_lf(original);
    let old_lf = normalize_lf(old_str);
    let new_lf = normalize_lf(new_str);

    let occurrences = orig_lf.matches(&old_lf).count();
    if occurrences == 0 {
        if fuzzy && !replace_all && expected.unwrap_or(1) == 1 {
            if let Some((start_line, end_line, score)) = find_unique_fuzzy_block(&orig_lf, &old_lf)
            {
                let mut lines: Vec<&str> = orig_lf.split('\n').collect();
                let had_trailing_nl = orig_lf.ends_with('\n');
                if had_trailing_nl {
                    lines.pop();
                }
                let replacement_lines: Vec<&str> = if new_lf.is_empty() {
                    Vec::new()
                } else {
                    new_lf.trim_end_matches('\n').split('\n').collect()
                };
                let mut rebuilt: Vec<&str> = Vec::with_capacity(lines.len());
                rebuilt.extend_from_slice(&lines[..start_line]);
                rebuilt.extend_from_slice(&replacement_lines);
                rebuilt.extend_from_slice(&lines[end_line..]);
                let mut updated_lf = rebuilt.join("\n");
                if had_trailing_nl {
                    updated_lf.push('\n');
                }
                let updated = restore_eol(&updated_lf, eol);
                let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
                    .unified_diff()
                    .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
                    .to_string();
                return Ok((updated, 1, diff, Some(score)));
            }
        }
        if let Some(hint) = find_closest_context(&orig_lf, &old_lf) {
            bail!(
                "PATCH_FAILED: 'old_str' not found in '{}'.\n\n{}",
                rel_path,
                hint
            );
        }
        bail!("PATCH_FAILED: 'old_str' not found in '{}'", rel_path);
    }

    let expected_count = match (expected, replace_all) {
        (Some(n), _) => Some(n),
        (None, false) => Some(1),
        (None, true) => None,
    };
    if let Some(exp) = expected_count {
        if occurrences != exp {
            bail!(
                "PATCH_FAILED: expected {} replacement(s) in '{}', but found {} occurrence(s). Narrow 'old_str' with more surrounding context or pass expected_replacements={} / replace_all=true.",
                exp,
                rel_path,
                occurrences,
                occurrences
            );
        }
    }

    let updated_lf = if replace_all || expected_count.unwrap_or(1) > 1 {
        orig_lf.replace(&old_lf, &new_lf)
    } else {
        orig_lf.replacen(&old_lf, &new_lf, 1)
    };
    let updated = restore_eol(&updated_lf, eol);

    let diff = TextDiff::from_lines(&orig_lf, &updated_lf)
        .unified_diff()
        .header(&format!("a/{}", rel_path), &format!("b/{}", rel_path))
        .to_string();

    Ok((updated, occurrences, diff, None))
}

pub(super) fn find_unique_fuzzy_block(original: &str, needle: &str) -> Option<(usize, usize, f32)> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() || needle_lines.len() > file_lines.len() {
        return None;
    }
    let window = needle_lines.len();
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut second_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            second_score = best_score;
            best_score = ratio;
            best_start = start;
        } else if ratio > second_score {
            second_score = ratio;
        }
    }
    if best_score >= 0.90 && (best_score - second_score) >= 0.05 {
        Some((best_start, best_start + window, best_score))
    } else {
        None
    }
}

/// Format inline character-level diff `{-expected-}{+actual+}` capped at 600 chars for diagnostics.
pub(super) fn format_inline_char_diff(expected: &str, actual: &str) -> String {
    let diff = TextDiff::from_chars(expected, actual);
    let mut out = String::new();
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Equal => out.push_str(change.value()),
            similar::ChangeTag::Delete => {
                out.push_str("{-");
                out.push_str(change.value());
                out.push_str("-}");
            }
            similar::ChangeTag::Insert => {
                out.push_str("{+");
                out.push_str(change.value());
                out.push_str("+}");
            }
        }
        if out.len() > 600 {
            out.push_str("...(truncated)");
            break;
        }
    }
    out
}

/// Locate the closest matching snippet (with 1-based line numbers & char-level diff) in `original` for a failed `fs_patch`.
pub fn find_closest_context(original: &str, needle: &str) -> Option<String> {
    let file_lines: Vec<&str> = original.lines().collect();
    let needle_lines: Vec<&str> = needle.lines().collect();
    if file_lines.is_empty() || needle_lines.is_empty() {
        return None;
    }
    let window = needle_lines.len().min(file_lines.len());
    let needle_norm = needle_lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");

    let mut best_score = 0.0f32;
    let mut best_start = 0usize;
    for start in 0..=file_lines.len().saturating_sub(window) {
        let cand_norm = file_lines[start..start + window]
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let ratio = TextDiff::from_chars(&needle_norm, &cand_norm).ratio();
        if ratio > best_score {
            best_score = ratio;
            best_start = start;
        }
    }
    if best_score < 0.25 {
        return None;
    }
    let ctx_start = best_start.saturating_sub(2);
    let ctx_end = (best_start + window + 2).min(file_lines.len());
    let mut snippet = format!(
        "Closest context (lines {}-{}, similarity {:.0}%):\n",
        ctx_start + 1,
        ctx_end,
        best_score * 100.0
    );
    for (i, line) in file_lines[ctx_start..ctx_end].iter().enumerate() {
        snippet.push_str(&format!("{:>5} | {}\n", ctx_start + i + 1, line));
    }
    let best_block = file_lines[best_start..best_start + window].join("\n");
    let char_diff = format_inline_char_diff(needle.trim_end_matches('\n'), &best_block);
    snippet.push_str(&format!(
        "\nCharacter diff ({{\\-expected-}}{{\\+actual+}}):\n{}\n",
        char_diff
    ));
    if best_score >= 0.90 {
        snippet.push_str("Tip: pass fuzzy=true to apply this high-confidence match automatically.");
    }
    Some(snippet)
}

pub(super) struct SingleFileEditHunk {
    pub(super) old_str: String,
    pub(super) new_str: String,
    pub(super) replace_all: bool,
    pub(super) expected: Option<usize>,
    pub(super) fuzzy: bool,
}
