#[cfg(windows)]
use super::hotkey::{Hwnd, Msg, Point};
#[cfg(windows)]
use std::ffi::c_void;

#[repr(C)]
pub struct NotifyIconDataW {
    pub cb_size: u32,
    pub hwnd: Hwnd,
    pub uid: u32,
    pub flags: u32,
    pub callback_message: u32,
    pub icon: Hwnd,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version: u32,
    pub info_title: [u16; 64],
    pub info_flags: u32,
    pub guid: [u8; 16],
    pub balloon_icon: Hwnd,
}

const _: [(); 976] = [(); std::mem::size_of::<NotifyIconDataW>()];

pub fn ni_data(hwnd: Hwnd, flags: u32, cb_msg: u32, icon: Hwnd, tip: &str) -> NotifyIconDataW {
    let mut data: NotifyIconDataW = unsafe { std::mem::zeroed() };
    data.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
    data.hwnd = hwnd;
    data.uid = 1;
    data.flags = flags;
    data.callback_message = cb_msg;
    data.icon = icon;
    for (i, u) in tip.encode_utf16().take(127).enumerate() {
        data.tip[i] = u;
    }
    data
}

#[link(name = "user32")]
extern "system" {
    pub fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn LoadImageW(
        inst: Hwnd,
        name: *const u16,
        ty: u32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> Hwnd;
    pub fn LoadIconW(inst: Hwnd, name: *const u16) -> Hwnd;
    pub fn DestroyIcon(icon: Hwnd) -> i32;
    pub fn CreatePopupMenu() -> Hwnd;
    pub fn AppendMenuW(menu: Hwnd, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenuEx(
        menu: Hwnd,
        flags: u32,
        x: i32,
        y: i32,
        hwnd: Hwnd,
        lptpm: *const c_void,
    ) -> i32;
    pub fn DestroyMenu(menu: Hwnd) -> i32;
    pub fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
    pub fn GetCursorPos(pt: *mut Point) -> i32;
    pub fn GetUserDefaultUILanguage() -> u16;
    pub fn TranslateMessage(msg: *const Msg) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
}
