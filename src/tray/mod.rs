//! Lightweight cross-platform desktop launch helpers & native Windows system tray (zero external crates).

mod icon;
#[cfg(target_os = "macos")]
mod mac_tray;
mod phrases;
#[cfg(target_os = "windows")]
#[allow(clippy::upper_case_acronyms)]
mod win_tray;

#[allow(unused_imports)]
pub use icon::{build_custom_tray_icon_dib, build_custom_tray_icon_rgba};
#[allow(unused_imports)]
pub use phrases::{expand_phrase_text, parse_phrase_hotkey};

pub fn hide_console_if_owned() {
    #[cfg(target_os = "windows")]
    win_tray::hide_console_if_owned();
}

/// Guard against ever opening wildcard bind addresses (e.g. `0.0.0.0` or `[::]`) in a browser.
pub fn sanitize_browser_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("http://0.0.0.0") {
        return format!("http://127.0.0.1{}", rest);
    }
    if let Some(rest) = url.strip_prefix("https://0.0.0.0") {
        return format!("https://127.0.0.1{}", rest);
    }
    if let Some(rest) = url.strip_prefix("http://[::]") {
        return format!("http://[::1]{}", rest);
    }
    if let Some(rest) = url.strip_prefix("https://[::]") {
        return format!("https://[::1]{}", rest);
    }
    url.to_string()
}

pub fn open_browser(url: &str) {
    let safe_url = sanitize_browser_url(url);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &safe_url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&safe_url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(&safe_url)
            .spawn();
    }
}

#[cfg_attr(any(test, not(target_os = "windows")), allow(dead_code))]
pub fn show_balloon_warning(title: &str, body: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        win_tray::show_balloon_warning(title, body)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, body);
        false
    }
}

#[allow(dead_code)]
pub fn show_first_run_dialog(title: &str, body: &str) {
    #[cfg(target_os = "windows")]
    win_tray::show_info_box(title, body);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, body);
    }
}

pub fn show_error_dialog(title: &str, body: &str) {
    #[cfg(target_os = "windows")]
    win_tray::show_error_box(title, body);
    #[cfg(target_os = "macos")]
    {
        eprintln!("{}: {}", title, body);
        const SCRIPT: &str = r#"display dialog (system attribute "MCPBOX_DLG_BODY") with title (system attribute "MCPBOX_DLG_TITLE") with icon stop buttons {"好"} default button 1"#;
        let _ = std::process::Command::new("osascript")
            .args(["-e", SCRIPT])
            .env("MCPBOX_DLG_TITLE", title)
            .env("MCPBOX_DLG_BODY", body)
            .status();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        eprintln!("{}: {}", title, body);
    }
}

#[cfg(target_os = "macos")]
pub fn init_macos_tray_channel() -> std::sync::mpsc::Receiver<mac_tray::MacTrayCmd> {
    mac_tray::init_channel()
}

#[cfg(target_os = "macos")]
pub fn run_macos_tray_main_loop(rx: std::sync::mpsc::Receiver<mac_tray::MacTrayCmd>) {
    mac_tray::run_main_loop(rx);
}

#[cfg(target_os = "macos")]
pub fn stop_macos_tray_loop() {
    mac_tray::send_exit();
}

pub fn spawn_system_tray(
    ui_url: String,
    config_dir: std::path::PathBuf,
    state: std::sync::Arc<crate::state::AppState>,
    shutdown_tx: tokio::sync::oneshot::Sender<()>,
) {
    let safe_ui_url = sanitize_browser_url(&ui_url);
    #[cfg(target_os = "windows")]
    win_tray::spawn_tray_thread(safe_ui_url, config_dir, state, shutdown_tx);
    #[cfg(target_os = "macos")]
    mac_tray::send_mount(mac_tray::MacTrayPayload {
        ui_url: safe_ui_url,
        config_dir,
        state,
        rt: tokio::runtime::Handle::current(),
        shutdown_tx,
    });
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (safe_ui_url, config_dir, state, shutdown_tx);
    }
}

pub fn open_quick_phrase_picker() {
    #[cfg(target_os = "windows")]
    win_tray::post_open_picker();
}

pub fn reload_quick_phrase_hotkey() {
    #[cfg(target_os = "windows")]
    win_tray::post_reload_hotkey();
}
