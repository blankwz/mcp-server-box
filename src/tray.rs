//! Lightweight cross-platform desktop launch helpers & native Windows system tray (zero external crates).

/// Build a crisp 32x32 32-bit BGRA Win32 DIB icon buffer (Indigo-Blue rounded squircle + white 3D cube)
/// using 4x4 supersampling so edges and diagonal lines render smoothly at 16x16 and 32x32 in the tray.
pub fn build_custom_tray_icon_dib() -> Vec<u8> {
    const SIZE: usize = 32;
    const SUB: usize = 4;
    const HEADER_SIZE: usize = 40;
    const XOR_SIZE: usize = SIZE * SIZE * 4;
    const AND_SIZE: usize = SIZE * (SIZE / 8); // 32 * 4 = 128 bytes

    let mut buf = Vec::with_capacity(HEADER_SIZE + XOR_SIZE + AND_SIZE);

    // BITMAPINFOHEADER (40 bytes, little-endian)
    buf.extend_from_slice(&(HEADER_SIZE as u32).to_le_bytes()); // biSize
    buf.extend_from_slice(&(SIZE as i32).to_le_bytes()); // biWidth
    buf.extend_from_slice(&((SIZE * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    buf.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    buf.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    buf.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    buf.extend_from_slice(&(XOR_SIZE as u32).to_le_bytes()); // biSizeImage
    buf.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    buf.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let mut and_mask = vec![0u8; AND_SIZE];

    // Cube geometry in 64x64 virtual coordinate space
    let top = (32.0f32, 13.0f32);
    let tr = (48.5f32, 22.5f32);
    let br = (48.5f32, 41.5f32);
    let bot = (32.0f32, 51.0f32);
    let bl = (15.5f32, 41.5f32);
    let tl = (15.5f32, 22.5f32);
    let ctr = (32.0f32, 32.0f32);

    let outer_edges = [
        (top, tr),
        (tr, br),
        (br, bot),
        (bot, bl),
        (bl, tl),
        (tl, top),
    ];
    let inner_edges = [(ctr, tl), (ctr, tr), (ctr, bot)];

    // Bottom-up rows for Win32 DIB (row 31 down to 0)
    for dib_row in 0..SIZE {
        let py = SIZE - 1 - dib_row;
        for px in 0..SIZE {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;

            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = ((px as f32) + (sx as f32 + 0.5) / SUB as f32) * 2.0;
                    let y = ((py as f32) + (sy as f32 + 0.5) / SUB as f32) * 2.0;

                    // Rounded squircle SDF centered at (32, 32), half-extent 30, radius 15
                    let dx = (x - 32.0).abs() - (30.0 - 15.0);
                    let dy = (y - 32.0).abs() - (30.0 - 15.0);
                    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                    let inside = dx.max(dy).min(0.0);
                    let sdf = outside + inside - 15.0;

                    if sdf > 0.0 {
                        continue;
                    }

                    // Diagonal indigo (#4F46E5) -> royal blue (#2563EB) gradient
                    let t = ((x + y) / 128.0).clamp(0.0, 1.0);
                    let mut r = 79.0 + (37.0 - 79.0) * t;
                    let mut g = 70.0 + (99.0 - 70.0) * t;
                    let mut b = 229.0 + (235.0 - 229.0) * t;

                    // Subtle top-face highlight inside the cube's upper diamond for 3D depth
                    if point_in_quad((x, y), top, tr, ctr, tl) {
                        r = r * 0.84 + 255.0 * 0.16;
                        g = g * 0.84 + 255.0 * 0.16;
                        b = b * 0.84 + 255.0 * 0.16;
                    }

                    // Crisp white cube strokes
                    let on_outer = outer_edges
                        .iter()
                        .any(|&(a, b_pt)| dist_to_segment((x, y), a, b_pt) <= 2.35);
                    let on_inner = inner_edges
                        .iter()
                        .any(|&(a, b_pt)| dist_to_segment((x, y), a, b_pt) <= 2.05);

                    if on_outer {
                        r = 255.0;
                        g = 255.0;
                        b = 255.0;
                    } else if on_inner {
                        r = r * 0.12 + 255.0 * 0.88;
                        g = g * 0.12 + 255.0 * 0.88;
                        b = b * 0.12 + 255.0 * 0.88;
                    }

                    sum_r += r;
                    sum_g += g;
                    sum_b += b;
                    sum_a += 1.0;
                }
            }

            let samples = (SUB * SUB) as f32;
            let alpha_f = sum_a / samples;
            let (r_u8, g_u8, b_u8, a_u8) = if sum_a > 0.0 {
                (
                    (sum_r / sum_a).round().clamp(0.0, 255.0) as u8,
                    (sum_g / sum_a).round().clamp(0.0, 255.0) as u8,
                    (sum_b / sum_a).round().clamp(0.0, 255.0) as u8,
                    (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8,
                )
            } else {
                (0, 0, 0, 0)
            };

            buf.push(b_u8);
            buf.push(g_u8);
            buf.push(r_u8);
            buf.push(a_u8);

            if a_u8 == 0 {
                let byte_idx = dib_row * 4 + (px / 8);
                let bit_mask = 0x80u8 >> (px % 8);
                and_mask[byte_idx] |= bit_mask;
            }
        }
    }

    buf.extend_from_slice(&and_mask);
    buf
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let wx = p.0 - a.0;
    let wy = p.1 - a.1;
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-6 {
        return (wx * wx + wy * wy).sqrt();
    }
    let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.0 + t * vx;
    let proj_y = a.1 + t * vy;
    ((p.0 - proj_x).powi(2) + (p.1 - proj_y).powi(2)).sqrt()
}

fn cross2d(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

fn point_in_quad(
    p: (f32, f32),
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    d: (f32, f32),
) -> bool {
    let c1 = cross2d(a, b, p);
    let c2 = cross2d(b, c, p);
    let c3 = cross2d(c, d, p);
    let c4 = cross2d(d, a, p);
    (c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0 && c4 >= 0.0)
        || (c1 <= 0.0 && c2 <= 0.0 && c3 <= 0.0 && c4 <= 0.0)
}

#[cfg(target_os = "windows")]
mod win_tray {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use std::sync::{Arc, OnceLock};
    use tokio::sync::oneshot;

    type HWND = *mut std::ffi::c_void;
    type HINSTANCE = *mut std::ffi::c_void;
    type HICON = *mut std::ffi::c_void;
    type HCURSOR = *mut std::ffi::c_void;
    type HBRUSH = *mut std::ffi::c_void;
    type HMENU = *mut std::ffi::c_void;
    type WPARAM = usize;
    type LPARAM = isize;
    type LRESULT = isize;

    const WM_USER: u32 = 0x0400;
    const WM_TRAYICON: u32 = WM_USER + 1;
    const WM_DESTROY: u32 = 0x0002;
    const WM_COMMAND: u32 = 0x0111;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;

    const NIM_ADD: u32 = 0x00000000;
    const NIM_MODIFY: u32 = 0x00000001;
    const NIM_DELETE: u32 = 0x00000002;
    const NIF_MESSAGE: u32 = 0x00000001;
    const NIF_ICON: u32 = 0x00000002;
    const NIF_TIP: u32 = 0x00000004;

    const MF_STRING: u32 = 0x00000000;
    const MF_POPUP: u32 = 0x00000010;
    const MF_SEPARATOR: u32 = 0x00000800;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_BOTTOMALIGN: u32 = 0x0020;

    const MB_OK: u32 = 0x00000000;
    #[allow(dead_code)]
    const MB_ICONINFORMATION: u32 = 0x00000040;
    const MB_ICONERROR: u32 = 0x00000010;

    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;

    const IDI_APPLICATION: usize = 32512;

    const CMD_OPEN_UI: usize = 1001;
    const CMD_OPEN_DIR: usize = 1002;
    const CMD_TOGGLE_CONSOLE: usize = 1004;
    const CMD_OPEN_LOGS: usize = 1005;
    const CMD_TOGGLE_KILL_SWITCH: usize = 1006;
    const CMD_TUNNEL_OPEN_URL: usize = 1007;
    const CMD_TUNNEL_COPY_URL: usize = 1008;
    const CMD_TUNNEL_COPY_MCP: usize = 1009;
    const CMD_TUNNEL_STOP: usize = 1010;
    const CMD_TUNNEL_START: usize = 1011;
    const CMD_TUNNEL_SETTINGS: usize = 1012;
    const CMD_EXIT: usize = 1003;

    #[repr(C)]
    struct WNDCLASSW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: HICON,
        h_cursor: HCURSOR,
        h_br_background: HBRUSH,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        w_param: WPARAM,
        l_param: LPARAM,
        time: u32,
        pt: POINT,
    }

    #[repr(C)]
    struct NOTIFYICONDATAW {
        cb_size: u32,
        h_wnd: HWND,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: HICON,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: [u8; 16],
        h_balloon_icon: HICON,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: HWND,
            h_menu: HMENU,
            h_instance: HINSTANCE,
            lp_param: *mut std::ffi::c_void,
        ) -> HWND;
        fn DefWindowProcW(h_wnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
        fn GetMessageW(lp_msg: *mut MSG, h_wnd: HWND, w_msg_filter_min: u32, w_msg_filter_max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const MSG) -> i32;
        fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
        fn PostQuitMessage(n_exit_code: i32);
        fn DestroyWindow(h_wnd: HWND) -> i32;
        fn LoadIconW(h_instance: HINSTANCE, lp_icon_name: *const u16) -> HICON;
        fn CreateIconFromResourceEx(
            presbits: *const u8,
            dw_res_size: u32,
            f_icon: i32,
            dw_ver: u32,
            cx_desired: i32,
            cy_desired: i32,
            flags: u32,
        ) -> HICON;
        fn DestroyIcon(h_icon: HICON) -> i32;
        fn CreatePopupMenu() -> HMENU;
        fn AppendMenuW(h_menu: HMENU, u_flags: u32, u_id_new_item: usize, lp_new_item: *const u16) -> i32;
        fn TrackPopupMenu(
            h_menu: HMENU,
            u_flags: u32,
            x: i32,
            y: i32,
            n_reserved: i32,
            h_wnd: HWND,
            prc_rect: *const std::ffi::c_void,
        ) -> i32;
        fn DestroyMenu(h_menu: HMENU) -> i32;
        fn GetCursorPos(lp_point: *mut POINT) -> i32;
        fn SetForegroundWindow(h_wnd: HWND) -> i32;
        fn ShowWindow(h_wnd: HWND, n_cmd_show: i32) -> i32;
        fn IsWindowVisible(h_wnd: HWND) -> i32;
        fn MessageBoxW(h_wnd: HWND, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *mut NOTIFYICONDATAW) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
        fn GetConsoleWindow() -> HWND;
        fn GetConsoleProcessList(lpdw_process_list: *mut u32, dw_process_count: u32) -> u32;
        fn FreeConsole() -> i32;
    }

    struct TrayContext {
        ui_url: String,
        config_dir: PathBuf,
        state: Arc<crate::state::AppState>,
        rt: tokio::runtime::Handle,
        shutdown_tx: std::sync::Mutex<Option<oneshot::Sender<()>>>,
    }

    static TRAY_CTX: OnceLock<Arc<TrayContext>> = OnceLock::new();

    fn is_kill_switch_enabled(ctx: &TrayContext) -> bool {
        if let Ok(cfg) = ctx.state.config.try_read() {
            return cfg.security.kill_switch;
        }
        ctx.rt
            .block_on(async { ctx.state.config.read().await.security.kill_switch })
    }

    fn build_tray_tip(ui_url: &str, paused: bool) -> String {
        if paused {
            format!("mcp-server-box v{} [已暂停所有 AI]", env!("CARGO_PKG_VERSION"))
        } else {
            format!("mcp-server-box v{} ({})", env!("CARGO_PKG_VERSION"), ui_url)
        }
    }

    unsafe fn update_tray_tip(hwnd: HWND, ui_url: &str, paused: bool) {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.h_wnd = hwnd;
        nid.u_id = 1;
        nid.u_flags = NIF_TIP;
        let tip_wide = to_wide(&build_tray_tip(ui_url, paused));
        let copy_len = tip_wide.len().min(nid.sz_tip.len() - 1);
        nid.sz_tip[..copy_len].copy_from_slice(&tip_wide[..copy_len]);
        Shell_NotifyIconW(NIM_MODIFY, &mut nid);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn open_target(target: &str) {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn();
    }

    fn copy_to_clipboard(text: &str) {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        if let Ok(mut child) = std::process::Command::new("clip")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    /// Hide the console window automatically when mcp-server-box owns its own console
    /// (e.g., double-clicked from Explorer or launched via shortcut).
    /// Handles both classic conhost (`ShowWindow(SW_HIDE)`) and Windows 11 Windows Terminal
    /// (`FreeConsole()` when `GetConsoleWindow()` is a hidden ConPTY pseudo-window).
    pub fn hide_console_if_owned() {
        unsafe {
            let hwnd = GetConsoleWindow();
            if hwnd.is_null() {
                return;
            }
            let mut pids = [0u32; 4];
            let count = GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32);
            if count <= 1 {
                if IsWindowVisible(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                } else {
                    // Hosted under Windows Terminal (ConPTY): detach so the black terminal tab closes cleanly
                    FreeConsole();
                }
            }
        }
    }

    fn is_console_visible() -> bool {
        unsafe {
            let hwnd = GetConsoleWindow();
            !hwnd.is_null() && IsWindowVisible(hwnd) != 0
        }
    }

    fn has_console_window() -> bool {
        unsafe { !GetConsoleWindow().is_null() }
    }

    pub fn toggle_console_window() {
        unsafe {
            let hwnd = GetConsoleWindow();
            if hwnd.is_null() {
                return;
            }
            if IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
        }
    }

    fn create_custom_tray_hicon() -> (HICON, bool) {
        let dib = super::build_custom_tray_icon_dib();
        unsafe {
            let hicon = CreateIconFromResourceEx(
                dib.as_ptr(),
                dib.len() as u32,
                1,
                0x00030000,
                32,
                32,
                0,
            );
            if !hicon.is_null() {
                return (hicon, true);
            }
            (LoadIconW(null_mut(), IDI_APPLICATION as *const u16), false)
        }
    }

    #[allow(dead_code)]
    pub fn show_info_box(title: &str, body: &str) {
        let t = to_wide(title);
        let b = to_wide(body);
        unsafe {
            MessageBoxW(null_mut(), b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONINFORMATION);
        }
    }

    pub fn show_error_box(title: &str, body: &str) {
        let t = to_wide(title);
        let b = to_wide(body);
        unsafe {
            MessageBoxW(null_mut(), b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: WPARAM,
        l_param: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAYICON => {
                let event = (l_param & 0xFFFF) as u32;
                if event == WM_LBUTTONDBLCLK {
                    if let Some(ctx) = TRAY_CTX.get() {
                        open_target(&ctx.ui_url);
                    }
                } else if event == WM_RBUTTONUP {
                    let menu = CreatePopupMenu();
                    if !menu.is_null() {
                        let paused = TRAY_CTX
                            .get()
                            .map(|ctx| is_kill_switch_enabled(ctx))
                            .unwrap_or(false);
                        let ver_txt = to_wide(&if paused {
                            format!("mcp-server-box v{}（已暂停所有 AI）", env!("CARGO_PKG_VERSION"))
                        } else {
                            format!("mcp-server-box v{}", env!("CARGO_PKG_VERSION"))
                        });
                        let kill_switch_txt = to_wide(if paused {
                            "恢复 AI 服务（当前已暂停）"
                        } else {
                            "暂停所有 AI（停止全部工作）"
                        });
                        let open_ui = to_wide("打开 Web 管理控制台");
                        let open_dir = to_wide("打开配置所在目录");
                        let exit_txt = to_wide("退出 mcp-server-box");
                        AppendMenuW(menu, 0x0003 /* MF_DISABLED | MF_GRAYED */, 0, ver_txt.as_ptr());
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        AppendMenuW(menu, MF_STRING, CMD_TOGGLE_KILL_SWITCH, kill_switch_txt.as_ptr());
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());

                        // Tunnel Sidecar submenu
                        let tunnel_sub = CreatePopupMenu();
                        if !tunnel_sub.is_null() {
                            let (t_running, t_url, _) = TRAY_CTX
                                .get()
                                .map(|ctx| ctx.state.tunnel.try_cached_tray_info())
                                .unwrap_or((false, None, None));
                            if t_running {
                                if let Some(ref url) = t_url {
                                    let url_label = to_wide(&format!("当前网址：{}", url));
                                    let open_t_url = to_wide("打开当前网址");
                                    let copy_t_url = to_wide("复制当前网址");
                                    let copy_t_mcp = to_wide("复制公网 MCP 地址 (/mcp)");
                                    AppendMenuW(tunnel_sub, 0x0003, 0, url_label.as_ptr());
                                    AppendMenuW(tunnel_sub, MF_SEPARATOR, 0, null());
                                    AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_OPEN_URL, open_t_url.as_ptr());
                                    AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_COPY_URL, copy_t_url.as_ptr());
                                    AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_COPY_MCP, copy_t_mcp.as_ptr());
                                } else {
                                    let no_url = to_wide("当前网址：尚未获取（请在设置中开启隧道）");
                                    AppendMenuW(tunnel_sub, 0x0003, 0, no_url.as_ptr());
                                }
                                AppendMenuW(tunnel_sub, MF_SEPARATOR, 0, null());
                                let stop_t = to_wide("停止内网穿透");
                                let open_t_cfg = to_wide("打开内网穿透设置");
                                AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_STOP, stop_t.as_ptr());
                                AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_SETTINGS, open_t_cfg.as_ptr());
                            } else {
                                let start_t = to_wide("启动内网穿透");
                                let open_t_cfg = to_wide("打开内网穿透设置");
                                AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_START, start_t.as_ptr());
                                AppendMenuW(tunnel_sub, MF_STRING, CMD_TUNNEL_SETTINGS, open_t_cfg.as_ptr());
                            }
                            let sub_title = to_wide(if t_running {
                                "内网穿透（运行中）"
                            } else {
                                "内网穿透"
                            });
                            AppendMenuW(menu, MF_POPUP, tunnel_sub as usize, sub_title.as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        }

                        AppendMenuW(menu, MF_STRING, CMD_OPEN_UI, open_ui.as_ptr());
                        AppendMenuW(menu, MF_STRING, CMD_OPEN_DIR, open_dir.as_ptr());
                        if has_console_window() {
                            let toggle_console = to_wide(if is_console_visible() {
                                "隐藏日志控制台"
                            } else {
                                "显示日志控制台"
                            });
                            AppendMenuW(
                                menu,
                                MF_STRING,
                                CMD_TOGGLE_CONSOLE,
                                toggle_console.as_ptr(),
                            );
                        } else {
                            let open_logs = to_wide("查看实时活动日志");
                            AppendMenuW(menu, MF_STRING, CMD_OPEN_LOGS, open_logs.as_ptr());
                        }
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        AppendMenuW(menu, MF_STRING, CMD_EXIT, exit_txt.as_ptr());

                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        SetForegroundWindow(hwnd);
                        TrackPopupMenu(
                            menu,
                            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                            pt.x,
                            pt.y,
                            0,
                            hwnd,
                            null(),
                        );
                        DestroyMenu(menu);
                    }
                }
                0
            }
            WM_COMMAND => {
                let cmd_id = w_param & 0xFFFF;
                match cmd_id {
                    CMD_OPEN_UI => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            open_target(&ctx.ui_url);
                        }
                    }
                    CMD_OPEN_DIR => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            open_target(&ctx.config_dir.to_string_lossy());
                        }
                    }
                    CMD_TOGGLE_CONSOLE => {
                        toggle_console_window();
                    }
                    CMD_OPEN_LOGS => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            open_target(&format!("{}#/activity", ctx.ui_url));
                        }
                    }
                    CMD_TOGGLE_KILL_SWITCH => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let next_enable = !is_kill_switch_enabled(ctx);
                            update_tray_tip(hwnd, &ctx.ui_url, next_enable);
                            let state = Arc::clone(&ctx.state);
                            ctx.rt.spawn(async move {
                                match state.trigger_kill_switch(next_enable).await {
                                    Ok(killed) => {
                                        tracing::warn!(
                                            kill_switch = next_enable,
                                            killed_processes = killed,
                                            "System tray toggled Kill Switch"
                                        );
                                    }
                                    Err(e) => {
                                        tracing::error!(
                                            error = %e,
                                            "System tray failed to toggle Kill Switch"
                                        );
                                    }
                                }
                            });
                        }
                    }
                    CMD_TUNNEL_OPEN_URL => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let (_, url, _) = ctx.state.tunnel.try_cached_tray_info();
                            if let Some(u) = url {
                                open_target(&u);
                            }
                        }
                    }
                    CMD_TUNNEL_COPY_URL => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let (_, url, _) = ctx.state.tunnel.try_cached_tray_info();
                            if let Some(u) = url {
                                copy_to_clipboard(&u);
                            }
                        }
                    }
                    CMD_TUNNEL_COPY_MCP => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let (_, url, _) = ctx.state.tunnel.try_cached_tray_info();
                            if let Some(u) = url {
                                copy_to_clipboard(&format!("{}/mcp", u.trim_end_matches('/')));
                            }
                        }
                    }
                    CMD_TUNNEL_STOP => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let state = Arc::clone(&ctx.state);
                            ctx.rt.spawn(async move {
                                state.tunnel.shutdown().await;
                            });
                        }
                    }
                    CMD_TUNNEL_START => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let state = Arc::clone(&ctx.state);
                            let cfg_dir = ctx.config_dir.clone();
                            ctx.rt.spawn(async move {
                                let (tcfg, bind) = {
                                    let cfg = state.config.read().await;
                                    (cfg.tunnel.clone(), cfg.server.bind.clone())
                                };
                                let port = crate::tunnel::TunnelSidecarManager::parse_bind_port(&bind);
                                if let Err(e) = state.tunnel.start(&tcfg, &cfg_dir, port).await {
                                    tracing::warn!(error = %e, "Tray failed to start tunnel-gui sidecar");
                                }
                            });
                        }
                    }
                    CMD_TUNNEL_SETTINGS => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            open_target(&format!("{}#/settings?tab=tunnel", ctx.ui_url));
                        }
                    }
                    CMD_EXIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.h_wnd = hwnd;
                nid.u_id = 1;
                Shell_NotifyIconW(NIM_DELETE, &mut nid);
                if let Some(ctx) = TRAY_CTX.get() {
                    if let Ok(mut guard) = ctx.shutdown_tx.lock() {
                        if let Some(tx) = guard.take() {
                            let _ = tx.send(());
                        }
                    }
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    pub fn spawn_tray_thread(
        ui_url: String,
        config_dir: PathBuf,
        state: Arc<crate::state::AppState>,
        shutdown_tx: oneshot::Sender<()>,
    ) {
        let rt = tokio::runtime::Handle::current();
        let initial_paused = state
            .config
            .try_read()
            .map(|c| c.security.kill_switch)
            .unwrap_or(false);
        let ctx = Arc::new(TrayContext {
            ui_url: ui_url.clone(),
            config_dir,
            state,
            rt,
            shutdown_tx: std::sync::Mutex::new(Some(shutdown_tx)),
        });
        let _ = TRAY_CTX.set(ctx);

        std::thread::spawn(move || unsafe {
            let h_instance = GetModuleHandleW(null());
            let class_name = to_wide("McpServerBoxTrayWindow");
            let wnd_title = to_wide("mcp-server-box");

            let wc = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance,
                h_icon: null_mut(),
                h_cursor: null_mut(),
                h_br_background: null_mut(),
                lpsz_menu_name: null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                wnd_title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h_instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }

            let (icon, owned_icon) = create_custom_tray_hicon();

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.h_wnd = hwnd;
            nid.u_id = 1;
            nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.u_callback_message = WM_TRAYICON;
            nid.h_icon = icon;
            let tip_wide = to_wide(&build_tray_tip(&ui_url, initial_paused));
            let copy_len = tip_wide.len().min(nid.sz_tip.len() - 1);
            nid.sz_tip[..copy_len].copy_from_slice(&tip_wide[..copy_len]);
            Shell_NotifyIconW(NIM_ADD, &mut nid);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if owned_icon && !icon.is_null() {
                DestroyIcon(icon);
            }
        });
    }
}

pub fn hide_console_if_owned() {
    #[cfg(target_os = "windows")]
    win_tray::hide_console_if_owned();
}

pub fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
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
    #[cfg(not(target_os = "windows"))]
    {
        eprintln!("{}: {}", title, body);
    }
}

pub fn spawn_system_tray(
    ui_url: String,
    config_dir: std::path::PathBuf,
    state: std::sync::Arc<crate::state::AppState>,
    shutdown_tx: tokio::sync::oneshot::Sender<()>,
) {
    #[cfg(target_os = "windows")]
    win_tray::spawn_tray_thread(ui_url, config_dir, state, shutdown_tx);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (ui_url, config_dir, state, shutdown_tx);
    }
}
