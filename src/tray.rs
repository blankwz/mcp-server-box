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

#[cfg(target_os = "windows")]
#[allow(clippy::upper_case_acronyms)]
mod win_tray {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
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
    const WM_OPEN_PHRASE_PICKER: u32 = WM_USER + 10;
    const WM_RELOAD_PHRASE_HOTKEY: u32 = WM_USER + 11;
    const WM_DESTROY: u32 = 0x0002;
    const WM_ACTIVATE: u32 = 0x0006;
    const WM_CLOSE: u32 = 0x0010;
    const WM_SETFONT: u32 = 0x0030;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_SYSKEYDOWN: u32 = 0x0104;
    const WM_COMMAND: u32 = 0x0111;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_HOTKEY: u32 = 0x0312;

    const HOTKEY_ID_PHRASES: i32 = 1;
    const WA_INACTIVE: usize = 0;

    const WS_OVERLAPPED: u32 = 0x00000000;
    const WS_POPUP: u32 = 0x80000000;
    const WS_CHILD: u32 = 0x40000000;
    const WS_VISIBLE: u32 = 0x10000000;
    const WS_VSCROLL: u32 = 0x00200000;
    const WS_BORDER: u32 = 0x00800000;
    const WS_CAPTION: u32 = 0x00C00000;
    const WS_SYSMENU: u32 = 0x00080000;
    const WS_EX_TOPMOST: u32 = 0x00000008;
    const WS_EX_TOOLWINDOW: u32 = 0x00000080;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const LBS_NOTIFY: u32 = 0x0001;
    const LBS_NOINTEGRALHEIGHT: u32 = 0x0100;

    const EN_CHANGE: u32 = 0x0300;
    const LBN_DBLCLK: u32 = 2;
    const LB_ADDSTRING: u32 = 0x0180;
    const LB_RESETCONTENT: u32 = 0x0184;
    const LB_SETCURSEL: u32 = 0x0186;
    const LB_GETCURSEL: u32 = 0x0188;
    const LB_GETCOUNT: u32 = 0x018B;

    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const COLOR_WINDOW: usize = 5;

    const VK_RETURN: usize = 0x0D;
    const VK_ESCAPE: usize = 0x1B;
    const VK_UP: usize = 0x26;
    const VK_DOWN: usize = 0x28;

    const ID_PICKER_EDIT: usize = 2001;
    const ID_PICKER_LIST: usize = 2002;
    const ID_PICKER_HINT: usize = 2003;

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
    const CMD_OPEN_PHRASES: usize = 1013;
    const CMD_RELOAD_CONFIG: usize = 1014;
    const CMD_REVOKE_ALL_SESSIONS: usize = 1015;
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
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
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
        fn GetMessageW(
            lp_msg: *mut MSG,
            h_wnd: HWND,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
        ) -> i32;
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
        fn AppendMenuW(
            h_menu: HMENU,
            u_flags: u32,
            u_id_new_item: usize,
            lp_new_item: *const u16,
        ) -> i32;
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
        fn MessageBoxW(
            h_wnd: HWND,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
        fn RegisterHotKey(h_wnd: HWND, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(h_wnd: HWND, id: i32) -> i32;
        fn PostMessageW(h_wnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> i32;
        fn SendMessageW(h_wnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
        fn SetFocus(h_wnd: HWND) -> HWND;
        fn SetWindowTextW(h_wnd: HWND, lp_string: *const u16) -> i32;
        fn GetWindowTextLengthW(h_wnd: HWND) -> i32;
        fn GetWindowTextW(h_wnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn SetWindowPos(
            h_wnd: HWND,
            h_wnd_insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn OpenClipboard(h_wnd_new_owner: HWND) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CloseClipboard() -> i32;
        fn GetClientRect(h_wnd: HWND, lp_rect: *mut RECT) -> i32;
        fn GetForegroundWindow() -> HWND;
        fn GetWindowThreadProcessId(h_wnd: HWND, lpdw_process_id: *mut u32) -> u32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
        fn BringWindowToTop(h_wnd: HWND) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> *mut std::ffi::c_void;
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
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut std::ffi::c_void;
        fn GlobalLock(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalUnlock(h_mem: *mut std::ffi::c_void) -> i32;
        fn GlobalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GetCurrentThreadId() -> u32;
    }

    static TRAY_HWND: AtomicUsize = AtomicUsize::new(0);

    struct PickerState {
        hwnd: usize,
        edit_hwnd: usize,
        list_hwnd: usize,
        all_items: Vec<crate::config::QuickPhraseItem>,
        filtered_items: Vec<crate::config::QuickPhraseItem>,
        append_space_for_mention: bool,
    }

    static PICKER_STATE: OnceLock<Mutex<PickerState>> = OnceLock::new();

    fn picker_state() -> &'static Mutex<PickerState> {
        PICKER_STATE.get_or_init(|| {
            Mutex::new(PickerState {
                hwnd: 0,
                edit_hwnd: 0,
                list_hwnd: 0,
                all_items: Vec::new(),
                filtered_items: Vec::new(),
                append_space_for_mention: true,
            })
        })
    }

    pub fn post_open_picker() {
        let h = TRAY_HWND.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_OPEN_PHRASE_PICKER, 0, 0);
            }
        }
    }

    pub fn post_reload_hotkey() {
        let h = TRAY_HWND.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_RELOAD_PHRASE_HOTKEY, 0, 0);
            }
        }
    }

    /// Lossless UTF-16LE Unicode clipboard write via Win32 CF_UNICODETEXT.
    unsafe fn copy_unicode_to_clipboard(text: &str) -> bool {
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let bytes_len = wide.len() * std::mem::size_of::<u16>();
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, bytes_len);
        if h_mem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(h_mem) as *mut u16;
        let mut ok = false;
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(h_mem);
            if !SetClipboardData(CF_UNICODETEXT, h_mem).is_null() {
                ok = true;
            }
        }
        if !ok {
            GlobalFree(h_mem);
        }
        CloseClipboard();
        ok
    }

    unsafe fn get_window_text_string(hwnd: HWND) -> String {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let read = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if read <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..read as usize])
    }

    unsafe fn refresh_picker_listbox(query: &str) {
        let q = query.trim().to_lowercase();
        let (list_hwnd, rows): (HWND, Vec<String>) = {
            let mut st = picker_state().lock().unwrap_or_else(|e| e.into_inner());
            st.filtered_items = st
                .all_items
                .iter()
                .filter(|item| {
                    if q.is_empty() {
                        return true;
                    }
                    item.text.to_lowercase().contains(&q) || item.label.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            let rows = st
                .filtered_items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let star = if item.pinned { "★ " } else { "" };
                    let single = item.text.replace(['\r', '\n'], " ");
                    let lbl = if item.label.trim().is_empty() {
                        String::new()
                    } else {
                        format!("[{}] ", item.label.trim())
                    };
                    format!("{}. {}{}{}", i + 1, star, lbl, single)
                })
                .collect();
            (st.list_hwnd as HWND, rows)
        };
        if list_hwnd.is_null() {
            return;
        }
        SendMessageW(list_hwnd, LB_RESETCONTENT, 0, 0);
        for row in rows {
            let w = to_wide(&row);
            SendMessageW(list_hwnd, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
        }
        SendMessageW(list_hwnd, LB_SETCURSEL, 0, 0);
    }

    unsafe fn pick_and_copy_index(idx: usize) {
        let (picker_hwnd, chosen_text) = {
            let st = picker_state().lock().unwrap_or_else(|e| e.into_inner());
            let chosen = st
                .filtered_items
                .get(idx)
                .map(|item| super::expand_phrase_text(&item.text, st.append_space_for_mention));
            (st.hwnd as HWND, chosen)
        };
        if let Some(text) = chosen_text {
            copy_unicode_to_clipboard(&text);
            if !picker_hwnd.is_null() {
                ShowWindow(picker_hwnd, SW_HIDE);
            }
        }
    }

    unsafe fn pick_and_copy_current() {
        let list_hwnd = picker_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list_hwnd as HWND;
        if list_hwnd.is_null() {
            return;
        }
        let sel = SendMessageW(list_hwnd, LB_GETCURSEL, 0, 0);
        if sel >= 0 {
            pick_and_copy_index(sel as usize);
        }
    }

    unsafe fn move_picker_selection(delta: isize) {
        let list_hwnd = picker_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list_hwnd as HWND;
        if list_hwnd.is_null() {
            return;
        }
        let count = SendMessageW(list_hwnd, LB_GETCOUNT, 0, 0);
        if count <= 0 {
            return;
        }
        let cur = SendMessageW(list_hwnd, LB_GETCURSEL, 0, 0).max(0);
        let next = (cur + delta).rem_euclid(count);
        SendMessageW(list_hwnd, LB_SETCURSEL, next as WPARAM, 0);
    }

    unsafe extern "system" fn picker_wnd_proc(
        hwnd: HWND,
        msg: u32,
        w_param: WPARAM,
        l_param: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = w_param & 0xFFFF;
                let code = ((w_param >> 16) & 0xFFFF) as u32;
                if id == ID_PICKER_EDIT && code == EN_CHANGE {
                    let edit_hwnd = picker_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .edit_hwnd as HWND;
                    if !edit_hwnd.is_null() {
                        let q = get_window_text_string(edit_hwnd);
                        refresh_picker_listbox(&q);
                    }
                    return 0;
                }
                if id == ID_PICKER_LIST && code == LBN_DBLCLK {
                    pick_and_copy_current();
                    return 0;
                }
                0
            }
            WM_ACTIVATE => {
                if (w_param & 0xFFFF) == WA_INACTIVE {
                    ShowWindow(hwnd, SW_HIDE);
                }
                0
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    unsafe fn ensure_picker_window(h_instance: HINSTANCE) -> HWND {
        let existing = picker_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hwnd as HWND;
        if !existing.is_null() {
            return existing;
        }

        let class_name = to_wide("McpServerBoxPhrasePicker");
        let wc = WNDCLASSW {
            style: 0,
            lpfn_wnd_proc: Some(picker_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: null_mut(),
            h_cursor: null_mut(),
            h_br_background: (COLOR_WINDOW + 1) as HBRUSH,
            lpsz_menu_name: null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let w = 540;
        let h = 430;
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = ((sx - w) / 2).max(40);
        let y = ((sy - h) / 3).max(40);

        let title = to_wide("常用短语 — Enter 复制到剪贴板 · Alt+1~9 速选 · Esc 关闭");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_OVERLAPPED,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return null_mut();
        }

        // Compute dynamic client area so controls never clip at 125% / 150% DPI scaling
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: w - 16,
            bottom: h - 40,
        };
        GetClientRect(hwnd, &mut rc);
        let cw = (rc.right - rc.left).max(360);
        let ch = (rc.bottom - rc.top).max(260);
        let pad = 12;
        let inner_w = cw - pad * 2;
        let edit_h = 30;
        let hint_h = 22;
        let list_y = pad + edit_h + 8;
        let list_h = (ch - list_y - hint_h - pad - 6).max(120);
        let hint_y = list_y + list_h + 6;

        let font_name = to_wide("Microsoft YaHei UI");
        let hfont = CreateFontW(
            -15,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            font_name.as_ptr(),
        );

        let edit_cls = to_wide("EDIT");
        let empty_w = to_wide("");
        let edit_hwnd = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            empty_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL,
            pad,
            pad,
            inner_w,
            edit_h,
            hwnd,
            ID_PICKER_EDIT as HMENU,
            h_instance,
            null_mut(),
        );

        let list_cls = to_wide("LISTBOX");
        let list_hwnd = CreateWindowExW(
            0,
            list_cls.as_ptr(),
            empty_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT,
            pad,
            list_y,
            inner_w,
            list_h,
            hwnd,
            ID_PICKER_LIST as HMENU,
            h_instance,
            null_mut(),
        );

        let static_cls = to_wide("STATIC");
        let hint_txt =
            to_wide("↑↓ 选择 · Enter 复制到剪贴板 · 1~9(空搜索)或 Alt+1~9 速选 · Esc 关闭");
        let hint_hwnd = CreateWindowExW(
            0,
            static_cls.as_ptr(),
            hint_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            pad,
            hint_y,
            inner_w,
            hint_h,
            hwnd,
            ID_PICKER_HINT as HMENU,
            h_instance,
            null_mut(),
        );

        if !hfont.is_null() {
            SendMessageW(edit_hwnd, WM_SETFONT, hfont as WPARAM, 1);
            SendMessageW(list_hwnd, WM_SETFONT, hfont as WPARAM, 1);
            let small_font = CreateFontW(
                -12,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                font_name.as_ptr(),
            );
            SendMessageW(
                hint_hwnd,
                WM_SETFONT,
                (if !small_font.is_null() {
                    small_font
                } else {
                    hfont
                }) as WPARAM,
                1,
            );
        }

        let mut st = picker_state().lock().unwrap_or_else(|e| e.into_inner());
        st.hwnd = hwnd as usize;
        st.edit_hwnd = edit_hwnd as usize;
        st.list_hwnd = list_hwnd as usize;
        hwnd
    }

    unsafe fn show_phrase_picker(h_instance: HINSTANCE) {
        let hwnd = ensure_picker_window(h_instance);
        if hwnd.is_null() {
            return;
        }
        if let Some(ctx) = TRAY_CTX.get() {
            let qp = if let Ok(cfg) = ctx.state.config.try_read() {
                cfg.quick_phrases.clone()
            } else {
                ctx.rt
                    .block_on(async { ctx.state.config.read().await.quick_phrases.clone() })
            };
            let mut sorted = qp.items;
            sorted.sort_by_key(|item| std::cmp::Reverse(item.pinned));
            let mut st = picker_state().lock().unwrap_or_else(|e| e.into_inner());
            st.all_items = sorted;
            st.append_space_for_mention = qp.append_space_for_mention;
        }
        let edit_hwnd = picker_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .edit_hwnd as HWND;
        if !edit_hwnd.is_null() {
            let empty = to_wide("");
            SetWindowTextW(edit_hwnd, empty.as_ptr());
        }
        refresh_picker_listbox("");

        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = ((sx - 540) / 2).max(40);
        let y = ((sy - 430) / 3).max(40);
        SetWindowPos(
            hwnd,
            (-1isize) as HWND, /* HWND_TOPMOST */
            x,
            y,
            540,
            430,
            0x0040, /* SWP_SHOWWINDOW */
        );
        ShowWindow(hwnd, SW_SHOW);

        // Reliably bring to foreground & focus search box even when triggered from Web UI HTTP endpoint
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.is_null() {
            GetWindowThreadProcessId(fg, null_mut())
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if !edit_hwnd.is_null() {
            SetFocus(edit_hwnd);
        }
        if attached {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
    }

    unsafe fn register_configured_hotkey(hwnd: HWND) {
        UnregisterHotKey(hwnd, HOTKEY_ID_PHRASES);
        let plugin_on = TRAY_CTX
            .get()
            .map(|ctx| {
                ctx.state
                    .plugins
                    .try_is_enabled(crate::plugins::BUILTIN_QUICK_PHRASES)
            })
            .unwrap_or(true);
        if !plugin_on {
            tracing::info!("Quick-phrases plugin disabled; global hotkey unregistered");
            return;
        }
        let spec = TRAY_CTX
            .get()
            .map(|ctx| {
                if let Ok(cfg) = ctx.state.config.try_read() {
                    cfg.quick_phrases.hotkey.clone()
                } else {
                    ctx.rt.block_on(async {
                        ctx.state.config.read().await.quick_phrases.hotkey.clone()
                    })
                }
            })
            .unwrap_or_else(|| "Alt+Q".to_string());
        if let Some((mods, vk)) = super::parse_phrase_hotkey(&spec) {
            if RegisterHotKey(hwnd, HOTKEY_ID_PHRASES, mods, vk) == 0 {
                tracing::warn!(hotkey = %spec, "Failed to register global quick-phrase hotkey (may conflict with another app)");
            } else {
                tracing::info!(hotkey = %spec, "Registered global quick-phrase hotkey");
            }
        }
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
        let prefix = if crate::is_dev_mode() { "[DEV] " } else { "" };
        if paused {
            format!(
                "{}mcp-server-box v{} [已暂停所有 AI]",
                prefix,
                env!("CARGO_PKG_VERSION")
            )
        } else {
            format!(
                "{}mcp-server-box v{} ({})",
                prefix,
                env!("CARGO_PKG_VERSION"),
                ui_url
            )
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
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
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
            let hicon =
                CreateIconFromResourceEx(dib.as_ptr(), dib.len() as u32, 1, 0x00030000, 32, 32, 0);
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
            MessageBoxW(
                null_mut(),
                b.as_ptr(),
                t.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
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
                            format!(
                                "mcp-server-box v{}（已暂停所有 AI）",
                                env!("CARGO_PKG_VERSION")
                            )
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
                        let hotkey_label = TRAY_CTX
                            .get()
                            .and_then(|ctx| {
                                ctx.state
                                    .config
                                    .try_read()
                                    .ok()
                                    .map(|c| c.quick_phrases.hotkey.clone())
                            })
                            .unwrap_or_else(|| "Alt+Q".to_string());
                        let phrases_txt = to_wide(&if hotkey_label.trim().is_empty() {
                            "常用短语浮窗".to_string()
                        } else {
                            format!("常用短语浮窗 ({})", hotkey_label.trim())
                        });
                        let phrases_enabled = TRAY_CTX
                            .get()
                            .map(|ctx| {
                                ctx.state
                                    .plugins
                                    .try_is_enabled(crate::plugins::BUILTIN_QUICK_PHRASES)
                            })
                            .unwrap_or(true);
                        let tunnel_enabled = TRAY_CTX
                            .get()
                            .map(|ctx| {
                                ctx.state
                                    .plugins
                                    .try_is_enabled(crate::plugins::BUILTIN_TUNNEL)
                            })
                            .unwrap_or(true);
                        AppendMenuW(
                            menu,
                            0x0003, /* MF_DISABLED | MF_GRAYED */
                            0,
                            ver_txt.as_ptr(),
                        );
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        if phrases_enabled {
                            AppendMenuW(menu, MF_STRING, CMD_OPEN_PHRASES, phrases_txt.as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                        }
                        let reload_txt = to_wide("重载配置 (不断链)");
                        let revoke_txt = to_wide("立即吊销全部活跃会话");
                        AppendMenuW(menu, MF_STRING, CMD_RELOAD_CONFIG, reload_txt.as_ptr());
                        AppendMenuW(
                            menu,
                            MF_STRING,
                            CMD_TOGGLE_KILL_SWITCH,
                            kill_switch_txt.as_ptr(),
                        );
                        AppendMenuW(
                            menu,
                            MF_STRING,
                            CMD_REVOKE_ALL_SESSIONS,
                            revoke_txt.as_ptr(),
                        );
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());

                        // Tunnel Sidecar submenu (only when tunnel plugin is enabled)
                        if tunnel_enabled {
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
                                        AppendMenuW(
                                            tunnel_sub,
                                            MF_STRING,
                                            CMD_TUNNEL_OPEN_URL,
                                            open_t_url.as_ptr(),
                                        );
                                        AppendMenuW(
                                            tunnel_sub,
                                            MF_STRING,
                                            CMD_TUNNEL_COPY_URL,
                                            copy_t_url.as_ptr(),
                                        );
                                        AppendMenuW(
                                            tunnel_sub,
                                            MF_STRING,
                                            CMD_TUNNEL_COPY_MCP,
                                            copy_t_mcp.as_ptr(),
                                        );
                                    } else {
                                        let no_url =
                                            to_wide("当前网址：尚未获取（请在设置中开启隧道）");
                                        AppendMenuW(tunnel_sub, 0x0003, 0, no_url.as_ptr());
                                    }
                                    AppendMenuW(tunnel_sub, MF_SEPARATOR, 0, null());
                                    let stop_t = to_wide("停止内网穿透");
                                    let open_t_cfg = to_wide("打开内网穿透设置");
                                    AppendMenuW(
                                        tunnel_sub,
                                        MF_STRING,
                                        CMD_TUNNEL_STOP,
                                        stop_t.as_ptr(),
                                    );
                                    AppendMenuW(
                                        tunnel_sub,
                                        MF_STRING,
                                        CMD_TUNNEL_SETTINGS,
                                        open_t_cfg.as_ptr(),
                                    );
                                } else {
                                    let start_t = to_wide("启动内网穿透");
                                    let open_t_cfg = to_wide("打开内网穿透设置");
                                    AppendMenuW(
                                        tunnel_sub,
                                        MF_STRING,
                                        CMD_TUNNEL_START,
                                        start_t.as_ptr(),
                                    );
                                    AppendMenuW(
                                        tunnel_sub,
                                        MF_STRING,
                                        CMD_TUNNEL_SETTINGS,
                                        open_t_cfg.as_ptr(),
                                    );
                                }
                                let sub_title = to_wide(if t_running {
                                    "内网穿透（运行中）"
                                } else {
                                    "内网穿透"
                                });
                                AppendMenuW(
                                    menu,
                                    MF_POPUP,
                                    tunnel_sub as usize,
                                    sub_title.as_ptr(),
                                );
                                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            }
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
                    CMD_RELOAD_CONFIG => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let state = Arc::clone(&ctx.state);
                            ctx.rt.spawn(async move {
                                let out = crate::hot_reload::reload_now(&state, "tray").await;
                                if out.reloaded {
                                    if out.changed_sections.iter().any(|s| s == "quick_phrases") {
                                        post_reload_hotkey();
                                    }
                                    let detail = if out.restart_required {
                                        "配置已热重载（监听地址变更需重启生效，当前连接与隧道保持不断线）".to_string()
                                    } else if out.changed_sections.is_empty() {
                                        "配置校验通过，内容无变化".to_string()
                                    } else {
                                        format!("配置已热重载生效：{}", out.changed_sections.join(", "))
                                    };
                                    tracing::info!(detail = %detail, "System tray reloaded config");
                                    show_info_box("mcp-server-box 配置热重载", &detail);
                                } else {
                                    let err = out.error.unwrap_or_else(|| "未知错误".to_string());
                                    tracing::warn!(error = %err, "System tray config hot reload failed");
                                    show_error_box("配置热重载失败（已保留旧配置）", &err);
                                }
                            });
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
                    CMD_REVOKE_ALL_SESSIONS => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            let state = Arc::clone(&ctx.state);
                            ctx.rt.spawn(async move {
                                match state.revoke_all_sessions(false).await {
                                    Ok(rep) => {
                                        tracing::warn!(
                                            cancelled_inflight = rep.cancelled_inflight,
                                            killed_processes = rep.killed_processes,
                                            cleared_mcp_sessions = rep.cleared_mcp_sessions,
                                            disconnected_nodes = rep.disconnected_nodes,
                                            "System tray revoked all active sessions"
                                        );
                                    }
                                    Err(e) => {
                                        tracing::error!(
                                            error = %e,
                                            "System tray failed to revoke all sessions"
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
                            open_target(&format!("{}#/plugin?id=tunnel", ctx.ui_url));
                        }
                    }
                    CMD_OPEN_PHRASES => {
                        let h_inst = GetModuleHandleW(null());
                        show_phrase_picker(h_inst);
                    }
                    CMD_EXIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_HOTKEY => {
                if w_param == HOTKEY_ID_PHRASES as usize {
                    let h_inst = GetModuleHandleW(null());
                    show_phrase_picker(h_inst);
                }
                0
            }
            WM_OPEN_PHRASE_PICKER => {
                let h_inst = GetModuleHandleW(null());
                show_phrase_picker(h_inst);
                0
            }
            WM_RELOAD_PHRASE_HOTKEY => {
                register_configured_hotkey(hwnd);
                0
            }
            WM_DESTROY => {
                UnregisterHotKey(hwnd, HOTKEY_ID_PHRASES);
                TRAY_HWND.store(0, Ordering::SeqCst);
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
            TRAY_HWND.store(hwnd as usize, Ordering::SeqCst);
            register_configured_hotkey(hwnd);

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
                // Intercept keyboard navigation for the floating quick-phrase picker window
                let (p_hwnd, e_hwnd, l_hwnd) = {
                    let st = picker_state().lock().unwrap_or_else(|e| e.into_inner());
                    (st.hwnd as HWND, st.edit_hwnd as HWND, st.list_hwnd as HWND)
                };
                if !p_hwnd.is_null()
                    && IsWindowVisible(p_hwnd) != 0
                    && (msg.hwnd == p_hwnd || msg.hwnd == e_hwnd || msg.hwnd == l_hwnd)
                {
                    if msg.message == WM_KEYDOWN {
                        match msg.w_param {
                            VK_ESCAPE => {
                                ShowWindow(p_hwnd, SW_HIDE);
                                continue;
                            }
                            VK_DOWN => {
                                move_picker_selection(1);
                                continue;
                            }
                            VK_UP => {
                                move_picker_selection(-1);
                                continue;
                            }
                            VK_RETURN => {
                                pick_and_copy_current();
                                continue;
                            }
                            k @ 0x31..=0x39 => {
                                // When search box is empty, pressing 1..9 directly copies item 1..9
                                if !e_hwnd.is_null() && GetWindowTextLengthW(e_hwnd) == 0 {
                                    pick_and_copy_index(k - 0x31);
                                    continue;
                                }
                            }
                            _ => {}
                        }
                    } else if msg.message == WM_SYSKEYDOWN {
                        // Alt+1..9 copies item 1..9 anytime even with search text
                        if (0x31..=0x39).contains(&msg.w_param) {
                            pick_and_copy_index((msg.w_param - 0x31) as usize);
                            continue;
                        }
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if owned_icon && !icon.is_null() {
                DestroyIcon(icon);
            }
        });
    }
}

/// Convert the 32x32 bottom-up BGRA DIB into a top-down 32x32 RGBA pixel buffer (for macOS tray icon).
#[allow(dead_code)]
pub fn build_custom_tray_icon_rgba() -> Vec<u8> {
    const SIZE: usize = 32;
    const HEADER_SIZE: usize = 40;
    let dib = build_custom_tray_icon_dib();
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        let dib_row = SIZE - 1 - y;
        for x in 0..SIZE {
            let src = HEADER_SIZE + (dib_row * SIZE + x) * 4;
            let dst = (y * SIZE + x) * 4;
            if src + 3 < dib.len() {
                rgba[dst] = dib[src + 2]; // R
                rgba[dst + 1] = dib[src + 1]; // G
                rgba[dst + 2] = dib[src]; // B
                rgba[dst + 3] = dib[src + 3]; // A
            }
        }
    }
    rgba
}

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
mod mac_tray {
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
