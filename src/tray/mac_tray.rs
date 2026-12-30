use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, OnceLock};

pub struct MacTrayPayload {
    pub ui_url: String,
    pub config_dir: PathBuf,
    pub state: Arc<crate::state::AppState>,
    pub rt: tokio::runtime::Handle,
    pub shutdown_tx: tokio::sync::oneshot::Sender<()>,
}

pub enum MacTrayCmd {
    Mount(MacTrayPayload),
    Exit,
}

static MAC_TRAY_TX: OnceLock<Mutex<Option<mpsc::Sender<MacTrayCmd>>>> = OnceLock::new();

pub fn init_channel() -> mpsc::Receiver<MacTrayCmd> {
    let (tx, rx) = mpsc::channel();
    let slot = MAC_TRAY_TX.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(tx);
    }
    rx
}

pub fn send_mount(payload: MacTrayPayload) {
    if let Some(slot) = MAC_TRAY_TX.get() {
        if let Ok(guard) = slot.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(MacTrayCmd::Mount(payload));
            }
        }
    }
}

pub fn send_exit() {
    if let Some(slot) = MAC_TRAY_TX.get() {
        if let Ok(guard) = slot.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(MacTrayCmd::Exit);
            }
        }
    }
}

pub fn run_main_loop(rx: mpsc::Receiver<MacTrayCmd>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("macOS tray loop must run on main thread; skipping tray icon");
        return;
    };

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();

    let run_loop = NSRunLoop::mainRunLoop();
    let mut tray_icon: Option<TrayIcon> = None;
    let mut active_ui_url = String::new();
    let mut active_config_dir = PathBuf::new();
    let mut active_state: Option<Arc<crate::state::AppState>> = None;
    let mut active_rt: Option<tokio::runtime::Handle> = None;
    let mut active_shutdown_tx: Option<tokio::sync::oneshot::Sender<()>> = None;
    let mut kill_item: Option<MenuItem> = None;
    let mut last_kill_paused = false;

    loop {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                MacTrayCmd::Mount(payload) => {
                    let initial_paused = payload
                        .state
                        .config
                        .try_read()
                        .map(|c| c.security.kill_switch)
                        .unwrap_or(false);
                    last_kill_paused = initial_paused;

                    let item_title = MenuItem::with_id(
                        "title",
                        format!("MCP Server Box v{}", env!("CARGO_PKG_VERSION")),
                        false,
                        None,
                    );
                    let item_open = MenuItem::with_id("open_ui", "打开 Web 控制台", true, None);
                    let item_dir = MenuItem::with_id("open_dir", "打开配置目录", true, None);
                    let item_reload = MenuItem::with_id("reload", "热重载配置", true, None);
                    let item_kill = MenuItem::with_id(
                        "toggle_kill",
                        if initial_paused {
                            "恢复所有 AI 连接"
                        } else {
                            "紧急暂停所有 AI"
                        },
                        true,
                        None,
                    );
                    let item_quit = MenuItem::with_id("quit", "退出 MCP Box", true, None);

                    let menu = Menu::new();
                    let _ = menu.append_items(&[
                        &item_title,
                        &PredefinedMenuItem::separator(),
                        &item_open,
                        &item_dir,
                        &item_reload,
                        &PredefinedMenuItem::separator(),
                        &item_kill,
                        &PredefinedMenuItem::separator(),
                        &item_quit,
                    ]);

                    let icon =
                        Icon::from_rgba(super::build_custom_tray_icon_rgba(), 32, 32).ok();
                    let mut builder = TrayIconBuilder::new()
                        .with_menu(Box::new(menu))
                        .with_tooltip(format!("MCP Server Box ({})", payload.ui_url));
                    if let Some(ic) = icon {
                        builder = builder.with_icon(ic);
                    }
                    match builder.build() {
                        Ok(built) => {
                            tray_icon = Some(built);
                            kill_item = Some(item_kill);
                            active_ui_url = payload.ui_url;
                            active_config_dir = payload.config_dir;
                            active_state = Some(payload.state);
                            active_rt = Some(payload.rt);
                            active_shutdown_tx = Some(payload.shutdown_tx);
                            tracing::info!("macOS menu bar tray icon mounted");
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "Failed to build macOS tray icon");
                        }
                    }
                }
                MacTrayCmd::Exit => {
                    drop(tray_icon.take());
                    return;
                }
            }
        }

        // Sync kill switch label if changed from Web UI
        if let (Some(state), Some(k_item)) = (active_state.as_ref(), kill_item.as_ref()) {
            if let Ok(cfg) = state.config.try_read() {
                if cfg.security.kill_switch != last_kill_paused {
                    last_kill_paused = cfg.security.kill_switch;
                    k_item.set_text(if last_kill_paused {
                        "恢复所有 AI 连接"
                    } else {
                        "紧急暂停所有 AI"
                    });
                }
            }
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id.as_ref() {
                "open_ui" => {
                    if !active_ui_url.is_empty() {
                        super::open_browser(&active_ui_url);
                    }
                }
                "open_dir" => {
                    let _ = std::process::Command::new("open")
                        .arg(&active_config_dir)
                        .spawn();
                }
                "reload" => {
                    if let (Some(state), Some(rt)) = (active_state.clone(), active_rt.as_ref())
                    {
                        rt.spawn(async move {
                            let _ = crate::hot_reload::reload_now(&state, "tray").await;
                        });
                    }
                }
                "toggle_kill" => {
                    if let (Some(state), Some(rt)) = (active_state.clone(), active_rt.as_ref())
                    {
                        let next_enable = !last_kill_paused;
                        last_kill_paused = next_enable;
                        if let Some(k_item) = kill_item.as_ref() {
                            k_item.set_text(if next_enable {
                                "恢复所有 AI 连接"
                            } else {
                                "紧急暂停所有 AI"
                            });
                        }
                        rt.spawn(async move {
                            match state.trigger_kill_switch(next_enable).await {
                                Ok(killed) => {
                                    tracing::warn!(
                                        kill_switch = next_enable,
                                        killed_processes = killed,
                                        "macOS tray toggled Kill Switch"
                                    );
                                }
                                Err(e) => {
                                    tracing::error!(
                                        error = %e,
                                        "macOS tray failed to toggle Kill Switch"
                                    );
                                }
                            }
                        });
                    }
                }
                "quit" => {
                    if let Some(tx) = active_shutdown_tx.take() {
                        let _ = tx.send(());
                    }
                    drop(tray_icon.take());
                    return;
                }
                _ => {}
            }
        }

        let date = NSDate::dateWithTimeIntervalSinceNow(0.05);
        let _ = run_loop.runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &date);
    }
}
