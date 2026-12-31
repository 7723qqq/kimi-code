//! Desktop system integration modules (apps/desktop/src/main/system/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub mod command;
#[path = "msys2.rs"]
pub mod msys2;
#[path = "open-in.rs"]
pub mod open_in;
#[path = "power-save-blocker.rs"]
pub mod power_save_blocker;
#[path = "prevent-lid-sleep.rs"]
pub mod prevent_lid_sleep;
#[path = "provider-models-fetch.rs"]
pub mod provider_models_fetch;
#[path = "shell-env.rs"]
pub mod shell_env;
#[path = "uninstall-power-settings.rs"]
pub mod uninstall_power_settings;
#[path = "win-registry.rs"]
pub mod win_registry;

pub use msys2::*;
pub use open_in::*;
pub use power_save_blocker::*;
pub use prevent_lid_sleep::*;
pub use provider_models_fetch::*;
pub use shell_env::*;
pub use uninstall_power_settings::*;
pub use win_registry::*;

#[cfg(windows)]
pub mod hk_ffi {
    use std::ffi::c_void;
    pub type Hwnd = *mut c_void;
    #[repr(C)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }
    #[repr(C)]
    pub struct Msg {
        pub hwnd: Hwnd,
        pub message: u32,
        pub wparam: usize,
        pub lparam: isize,
        pub time: u32,
        pub pt: Point,
        pub lprivate: u32,
    }
    #[repr(C)]
    pub struct WndClassW {
        pub style: u32,
        pub lpfn: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
        pub cb_clsextra: i32,
        pub cb_wnd_extra: i32,
        pub hinstance: Hwnd,
        pub hicon: Hwnd,
        pub hcursor: Hwnd,
        pub hbrbackground: Hwnd,
        pub lpsz_menu_name: *const u16,
        pub lpsz_class_name: *const u16,
    }
    #[repr(C)]
    pub struct KeybdInput {
        pub w_vk: u16,
        pub w_scan: u16,
        pub flags: u32,
        pub time: u32,
        pub extra: usize,
    }
    #[repr(C)]
    pub union InputUnion {
        pub ki: std::mem::ManuallyDrop<KeybdInput>,
        pub mi: [u8; 32],
    }
    #[repr(C)]
    pub struct Input {
        pub ty: u32,
        pub _pad: u32,
        pub u: InputUnion,
    }
    extern "system" {
        pub fn RegisterClassW(wnd: *const WndClassW) -> u16;
        pub fn CreateWindowExW(
            ex_style: u32,
            cls: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: Hwnd,
            menu: Hwnd,
            inst: Hwnd,
            param: *const c_void,
        ) -> Hwnd;
        pub fn RegisterHotKey(hwnd: Hwnd, id: i32, mods: u32, vk: u32) -> i32;
        pub fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
        pub fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        pub fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        pub fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
        pub fn EnumWindows(cb: Option<unsafe extern "system" fn(Hwnd, isize) -> i32>, lp: isize) -> i32;
        pub fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
        pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        pub fn IsIconic(hwnd: Hwnd) -> i32;
        pub fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        pub fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
        pub fn MapVirtualKeyW(code: u32, maptype: u32) -> u32;
        pub fn GetWindowRect(hwnd: Hwnd, rect: *mut WinRect) -> i32;
        pub fn IsWindowVisible(hwnd: Hwnd) -> i32;
        pub fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        pub fn GetCurrentProcessId() -> u32;
        pub fn GetDesktopWindow() -> Hwnd;
        pub fn GetShellWindow() -> Hwnd;
        pub fn GetClassNameW(hwnd: Hwnd, name: *mut u16, max: i32) -> i32;
        pub fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        pub fn DwmGetWindowAttribute(hwnd: Hwnd, attr: u32, value: *mut c_void, size: u32) -> i32;
    }
    #[repr(C)]
    pub struct WinRect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    pub unsafe extern "system" fn enum_cb(hwnd: Hwnd, result: isize) -> i32 {
        if result == 0 { return 0; }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() { return 1; }
        let mut buf = [0u16; 128];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 128);
        if n > 0 {
            let s = String::from_utf16_lossy(&buf[..n as usize]);
            if s == "Kimi Code" {
                *(result as *mut Hwnd) = hwnd;
                return 0;
            }
        }
        1
    }
    pub unsafe extern "system" fn shot_enum_cb(hwnd: Hwnd, lp: isize) -> i32 {
        if lp == 0 || hwnd.is_null() {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid == GetCurrentProcessId() {
            return 1;
        }
        let mut class_buf = [0u16; 256];
        let cn = GetClassNameW(hwnd, class_buf.as_mut_ptr(), 256);
        if cn > 0 {
            let name = String::from_utf16_lossy(&class_buf[..cn as usize]);
            if matches!(name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return 1;
            }
        }
        let ex_style = GetWindowLongPtrW(hwnd, -20);
        if ex_style & 0x20 != 0 && ex_style & 0x80000 != 0 {
            return 1;
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(hwnd, 14, &mut cloaked as *mut u32 as *mut c_void, 4) >= 0 && cloaked != 0 {
            return 1;
        }
        let mut rect = WinRect { left: 0, top: 0, right: 0, bottom: 0 };
        if DwmGetWindowAttribute(hwnd, 9, &mut rect as *mut WinRect as *mut c_void, 16) < 0
            && GetWindowRect(hwnd, &mut rect) == 0
        {
            return 1;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 8 || h < 8 {
            return 1;
        }
        let out = &mut *(lp as *mut Vec<(usize, i32, i32, i32, i32)>);
        out.push((hwnd as usize, rect.left, rect.top, w, h));
        if out.len() >= 2000 {
            return 0;
        }
        1
    }
}
#[path = "windows-lid-state.rs"]
pub mod windows_lid_state;
