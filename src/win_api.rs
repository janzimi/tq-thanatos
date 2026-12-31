#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::PathBuf;

    pub const VK_F6: i32 = 0x75;
    pub const VK_F8: i32 = 0x77;
    pub const VK_F9: i32 = 0x78;
    pub const VK_F10: i32 = 0x79;

    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_SCANCODE: u32 = 0x0008;
    const MAPVK_VK_TO_VSC: u32 = 0;
    const CLR_INVALID: u32 = 0xFFFF_FFFF;

    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;

    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

    const CSIDL_PERSONAL: i32 = 0x0005;
    const SHGFP_TYPE_CURRENT: u32 = 0;
    const MAX_PATH: usize = 260;
    const CF_UNICODETEXT: u32 = 13;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[allow(dead_code)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct HardwareInput {
        u_msg: u32,
        w_param_l: u16,
        w_param_h: u16,
    }

    #[allow(dead_code)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
        hi: HardwareInput,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn MapVirtualKeyW(u_code: u32, u_map_type: u32) -> u32;
        fn VkKeyScanW(ch: u16) -> i16;
        fn GetAsyncKeyState(v_key: i32) -> i16;
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        fn SetProcessDPIAware() -> i32;
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowTextW(hwnd: *mut c_void, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn OpenClipboard(h_wnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(u_format: u32) -> *mut c_void;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetPixel(hdc: *mut c_void, x: i32, y: i32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GetUserDefaultUILanguage() -> u16;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFolderPathW(
            hwnd: *mut c_void,
            csidl: i32,
            h_token: *mut c_void,
            dw_flags: u32,
            psz_path: *mut u16,
        ) -> i32;
    }

    pub fn documents_dir() -> Option<PathBuf> {
        unsafe {
            let mut buf = [0u16; MAX_PATH];
            let hr = SHGetFolderPathW(
                std::ptr::null_mut(),
                CSIDL_PERSONAL,
                std::ptr::null_mut(),
                SHGFP_TYPE_CURRENT,
                buf.as_mut_ptr(),
            );
            if hr == 0 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                if len > 0 {
                    return Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
                }
            }
        }
        std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents"))
    }

    pub fn get_clipboard_text() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let result = if handle.is_null() {
                None
            } else {
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    let max_len = 262_144usize;
                    while len < max_len && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    GlobalUnlock(handle);
                    Some(text)
                }
            };
            CloseClipboard();
            result
        }
    }

    pub fn init_dpi_awareness() {
        unsafe {
            SetProcessDPIAware();
        }
    }

    pub fn is_system_russian() -> bool {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        (lang_id & 0x03FF) == 0x0019
    }

    pub fn screen_resolution() -> (i32, i32) {
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
    }

    pub fn active_window_title() -> String {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }

    pub fn is_vk_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    pub fn set_keep_awake(enable: bool) {
        unsafe {
            let flags = if enable {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            } else {
                ES_CONTINUOUS
            };
            SetThreadExecutionState(flags);
        }
    }

    pub fn set_cursor_pos(x: i32, y: i32) -> bool {
        unsafe { SetCursorPos(x, y) != 0 }
    }

    pub fn send_mouse_move_abs(x: i32, y: i32) -> bool {
        let (w, h) = screen_resolution();
        if w <= 1 || h <= 1 || x < 0 || y < 0 || x >= w || y >= h {
            return true;
        }
        let dx = (((x as i64) * 65535 + ((w as i64 - 1) / 2)) / (w as i64 - 1)) as i32;
        let dy = (((y as i64) * 65535 + ((h as i64 - 1) / 2)) / (h as i64 - 1)) as i32;
        let input = Input {
            r#type: INPUT_MOUSE,
            u: InputUnion {
                mi: MouseInput {
                    dx,
                    dy,
                    mouse_data: 0,
                    dw_flags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        };
        unsafe { SendInput(1, &input, size_of::<Input>() as i32) > 0 }
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        let mut pt = Point { x: 0, y: 0 };
        let ok = unsafe { GetCursorPos(&mut pt) };
        if ok != 0 {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    pub fn get_pixel(x: i32, y: i32) -> Option<(u8, u8, u8)> {
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let color = GetPixel(hdc, x, y);
            ReleaseDC(std::ptr::null_mut(), hdc);
            if color == CLR_INVALID {
                None
            } else {
                let r = (color & 0xFF) as u8;
                let g = ((color >> 8) & 0xFF) as u8;
                let b = ((color >> 16) & 0xFF) as u8;
                Some((r, g, b))
            }
        }
    }

    pub fn send_mouse_left(up: bool) -> bool {
        let dw_flags = if up {
            MOUSEEVENTF_LEFTUP
        } else {
            MOUSEEVENTF_LEFTDOWN
        };
        let input = Input {
            r#type: INPUT_MOUSE,
            u: InputUnion {
                mi: MouseInput {
                    dx: 0,
                    dy: 0,
                    mouse_data: 0,
                    dw_flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        };
        unsafe { SendInput(1, &input, size_of::<Input>() as i32) > 0 }
    }

    pub fn send_key_raw(vk: u16, scan: u16, up: bool) -> bool {
        let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
        let (w_vk, w_scan) = if scan != 0 {
            flags |= KEYEVENTF_SCANCODE;
            (0, scan)
        } else {
            (vk, 0)
        };
        let input = Input {
            r#type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk,
                    w_scan,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        };
        unsafe { SendInput(1, &input, size_of::<Input>() as i32) > 0 }
    }

    pub fn char_to_vk_and_scan(ch: char) -> Option<(u16, u16)> {
        let vk = match ch {
            'a'..='z' => ch.to_ascii_uppercase() as u16,
            'A'..='Z' => ch as u16,
            '0'..='9' => ch as u16,
            ' ' => 0x20,
            _ => {
                let res = unsafe { VkKeyScanW(ch as u16) };
                if res == -1 {
                    return None;
                }
                (res & 0xFF) as u16
            }
        };
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
        Some((vk, scan))
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::PathBuf;

    pub fn documents_dir() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Documents"))
    }

    pub fn get_clipboard_text() -> Option<String> {
        None
    }
    pub const VK_F6: i32 = 0x75;
    pub const VK_F8: i32 = 0x77;
    pub const VK_F9: i32 = 0x78;
    pub const VK_F10: i32 = 0x79;

    pub fn init_dpi_awareness() {}
    pub fn is_system_russian() -> bool {
        false
    }
    pub fn screen_resolution() -> (i32, i32) {
        (1920, 1080)
    }
    pub fn active_window_title() -> String {
        String::new()
    }
    pub fn is_vk_down(_vk: i32) -> bool {
        false
    }
    pub fn set_keep_awake(_enable: bool) {}
    pub fn set_cursor_pos(_x: i32, _y: i32) -> bool {
        true
    }
    pub fn send_mouse_move_abs(_x: i32, _y: i32) -> bool {
        true
    }
    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        None
    }
    pub fn get_pixel(_x: i32, _y: i32) -> Option<(u8, u8, u8)> {
        None
    }
    pub fn send_mouse_left(_up: bool) -> bool {
        true
    }
    pub fn send_key_raw(_vk: u16, _scan: u16, _up: bool) -> bool {
        true
    }
    pub fn char_to_vk_and_scan(ch: char) -> Option<(u16, u16)> {
        Some((ch as u16, 0))
    }
}

pub use platform::{
    active_window_title, char_to_vk_and_scan, documents_dir, get_clipboard_text, get_cursor_pos,
    get_pixel, init_dpi_awareness, is_system_russian, is_vk_down, screen_resolution, send_key_raw,
    send_mouse_left, send_mouse_move_abs, set_cursor_pos, set_keep_awake, VK_F10, VK_F6, VK_F8,
    VK_F9,
};
