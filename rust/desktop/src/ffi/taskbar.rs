#[cfg(windows)]
use super::hotkey::Hwnd;
#[cfg(windows)]
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

pub const IID_ITASKBARLIST3: Guid = Guid {
    data1: 0xEA1AFB91,
    data2: 0x9E28,
    data3: 0x4B86,
    data4: [0x90, 0xE9, 0x9E, 0x9F, 0x8A, 0x5E, 0xEF, 0xAF],
};

pub const CLSID_TASKBARLIST: Guid = Guid {
    data1: 0x56FDF344,
    data2: 0xFD6D,
    data3: 0x11D0,
    data4: [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC4, 0x2C, 0x51],
};

#[repr(C)]
pub struct TaskbarList3Vtbl {
    pub query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    pub release: unsafe extern "system" fn(*mut c_void) -> u32,
    pub hr_init: unsafe extern "system" fn(*mut c_void) -> i32,
    pub _add_tab: usize,
    pub _delete_tab: usize,
    pub _activate_tab: usize,
    pub _set_active_alt: usize,
    pub _mark_fullscreen_window: usize,
    pub _set_progress_value: usize,
    pub _set_progress_state: usize,
    pub _set_thumbnail_clip: usize,
    pub _set_thumbnail_tooltip: usize,
    pub set_overlay_icon: unsafe extern "system" fn(*mut c_void, Hwnd, Hwnd, *const u16) -> i32,
}

#[repr(C)]
pub struct FlashWInfo {
    pub cb_size: u32,
    pub hwnd: Hwnd,
    pub flags: u32,
    pub count: u32,
    pub timeout: u32,
}

#[repr(C)]
pub struct IconInfo {
    pub icon: i32,
    pub hotspot_x: u32,
    pub hotspot_y: u32,
    pub mask: Hwnd,
    pub color: Hwnd,
}

#[repr(C)]
pub struct BitmapInfoHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pels_per_meter: i32,
    pub y_pels_per_meter: i32,
    pub clr_used: u32,
    pub clr_important: u32,
}

#[repr(C)]
pub struct BitmapInfo {
    pub header: BitmapInfoHeader,
}

extern "system" {
    pub fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    pub fn CoUninitialize();
    pub fn CoCreateInstance(
        clsid: *const Guid,
        outer: *mut c_void,
        ctx: u32,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32;
    pub fn IsWindow(hwnd: Hwnd) -> i32;
    pub fn GetForegroundWindow() -> Hwnd;
    pub fn FlashWindowEx(info: *const FlashWInfo) -> i32;
    pub fn GetDC(hwnd: Hwnd) -> Hwnd;
    pub fn ReleaseDC(hwnd: Hwnd, dc: Hwnd) -> i32;
    pub fn CreateCompatibleDC(dc: Hwnd) -> Hwnd;
    pub fn DeleteDC(dc: Hwnd) -> i32;
    pub fn CreateDIBSection(
        dc: Hwnd,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Hwnd,
        offset: u32,
    ) -> Hwnd;
    pub fn DeleteObject(obj: Hwnd) -> i32;
    pub fn CreateIconIndirect(info: *const IconInfo) -> Hwnd;
}
