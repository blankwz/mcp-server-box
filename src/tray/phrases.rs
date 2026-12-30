/// Parse a human-readable global hotkey string such as `"Alt+Q"`, `"Ctrl+Shift+P"`, `"Ctrl+Alt+V"`,
/// or `"Alt+Space"` into Win32 `(modifiers, vk_code)` suitable for `RegisterHotKey`.
/// Returns `None` if empty, `"none"`, `"disabled"`, or invalid.
pub fn parse_phrase_hotkey(spec: &str) -> Option<(u32, u32)> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_NOREPEAT: u32 = 0x4000;

    let clean = spec.trim();
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("none")
        || clean.eq_ignore_ascii_case("disabled")
    {
        return None;
    }

    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in clean.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "space" => vk = Some(0x20),
            other if other.len() == 1 => {
                let b = other.as_bytes()[0];
                if b.is_ascii_alphabetic() {
                    vk = Some(b.to_ascii_uppercase() as u32);
                } else if b.is_ascii_digit() {
                    vk = Some(b as u32);
                }
            }
            _ => {}
        }
    }
    if mods == 0 {
        return None;
    }
    vk.map(|k| (mods | MOD_NOREPEAT, k))
}

/// Expand dynamic `{{date}}` / `{{time}}` placeholders and optional trailing space for bare `@mention`.
pub fn expand_phrase_text(raw: &str, append_space_for_mention: bool) -> String {
    let now = chrono::Local::now();
    let mut out = raw
        .replace("{{date}}", &now.format("%Y-%m-%d").to_string())
        .replace("{{time}}", &now.format("%H:%M").to_string());
    if append_space_for_mention
        && out.starts_with('@')
        && !out.ends_with(char::is_whitespace)
        && !out.chars().any(char::is_whitespace)
    {
        out.push(' ');
    }
    out
}
