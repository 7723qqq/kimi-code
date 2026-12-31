//! Windows tray icon, attention badge and session menu
//! (apps/desktop/src/main/shell/tray.ts, useTrayAttention).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
#[cfg(windows)]
use crate::system::hk_ffi;

#[derive(Clone, Debug)]
pub enum TrayCmd {
    OpenSession(String),
    ExportDiagnostics,
    OpenLogsFolder,
    Quit,
}

#[derive(Clone, PartialEq, Default)]
pub struct TrayAttentionItemState {
    pub session_id: String,
    pub title: String,
    pub unread: bool,
    pub approvals: u32,
    pub questions: u32,
}

#[derive(Clone, PartialEq, Default)]
pub struct TrayAttentionState {
    pub unread: u32,
    pub approvals: u32,
    pub questions: u32,
    pub items: Vec<TrayAttentionItemState>,
}

pub fn tray_lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}





pub fn tray_drain_commands() -> Vec<TrayCmd> {
    tray_lock(tray_cmd_cell()).drain(..).collect()
}







pub fn tray_set_attention(att: TrayAttentionState) {
    let _changed = {
        let mut cell = tray_lock(tray_attention_cell());
        if *cell == att {
            false
        } else {
            *cell = att;
            true
        }
    };
#[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

pub fn tray_set_locale(locale: Locale) {
    let _changed = {
        let mut cell = tray_lock(tray_locale_cell());
        if *cell == locale {
            false
        } else {
            *cell = locale;
            true
        }
    };
#[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

#[cfg(windows)]
static TRAY_STOP: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static TRAY_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

#[cfg(windows)]
pub fn spawn_tray_once() {
    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
    if ["KIMI_DESKTOP_SELFTEST_LOG", "KIMI_DESKTOP_SELFTEST_WS_LOG", "KIMI_DESKTOP_SELFTEST_SHOT_LOG"].iter().any(|name| std::env::var_os(name).is_some())
        || crate::app::e2e_mode::e2e_window_mode(packaged, std::env::var("KIMI_DESKTOP_E2E").ok().as_deref()) == Some(crate::app::e2e_mode::E2eWindowMode::Quiet) { return; }
    let mut worker = TRAY_THREAD.lock().unwrap_or_else(|error| error.into_inner());
    if worker.is_some() { return; }
    TRAY_STOP.store(false, Ordering::Release);
    match std::thread::Builder::new().name("desktop-tray".into()).spawn(tray_thread) {
        Ok(thread) => *worker = Some(thread),
        Err(error) => crate::diagnostics::log::warn(&format!("Could not start system tray: {error}")),
    }
}

pub fn shutdown_native_tray() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    super::tray_linux::shutdown()?;
    #[cfg(target_os = "macos")]
    super::tray_macos::shutdown();
    #[cfg(windows)]
    {
        TRAY_STOP.store(true, Ordering::Release);
        let hwnd = TRAY_HWND.load(Ordering::Acquire) as hk_ffi::Hwnd;
        if !hwnd.is_null() { unsafe { tray_ffi::PostMessageW(hwnd, 0x001F, 0, 0); } }
        let joined = TRAY_THREAD.lock().map_err(|_| "Tray worker state poisoned")?.take().map(|thread| thread.join().map_err(|_| "Tray worker panicked")).unwrap_or(Ok(()));
        release_taskbar_resources();
        joined?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn spawn_tray_once() {
    TRAY_REQUESTED.store(true, Ordering::Release);
}

static TRAY_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn initialize_native_tray() {
    let (_, packaged) = crate::release::pr_preview_launcher::host_identity();
    if !TRAY_REQUESTED.load(Ordering::Acquire) || crate::app::e2e_mode::e2e_window_mode(packaged, std::env::var("KIMI_DESKTOP_E2E").ok().as_deref()) == Some(crate::app::e2e_mode::E2eWindowMode::Quiet) { return; }
    #[cfg(target_os = "macos")]
    if let Err(error) = super::tray_macos::initialize() { crate::diagnostics::log::warn(&error); }
    #[cfg(target_os = "linux")]
    if let Err(error) = super::tray_linux::initialize() { crate::diagnostics::log::warn(&error); }
}

#[cfg(windows)]
pub static TRAY_CREATED: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
pub static TRAY_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(windows)]
pub static TRAY_ICON: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(windows)]
pub static TRAY_ICON_OWNED: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
pub static TRAY_CB_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
pub static TRAY_TASKBAR_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
pub fn tray_hide_on_close() -> bool {
    TRAY_CREATED.load(Ordering::Relaxed)
}

#[cfg(not(windows))]
pub fn tray_hide_on_close() -> bool {
    false
}

#[cfg(windows)]
pub fn tray_hide_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if !main.is_null() {
            hk_ffi::ShowWindow(main, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn tray_hide_main_window() {}

#[cfg(windows)]
pub fn tray_delete_icon() {
    let created = TRAY_CREATED.swap(false, Ordering::AcqRel);
    let icon = TRAY_ICON.swap(0, Ordering::AcqRel) as hk_ffi::Hwnd;
    let owned = TRAY_ICON_OWNED.swap(false, Ordering::AcqRel);
    unsafe {
        if created {
            let data = tray_ffi::ni_data(tray_hwnd(), 0, 0, std::ptr::null_mut(), "");
            tray_ffi::Shell_NotifyIconW(2, &data);
        }
        if owned && !icon.is_null() { tray_ffi::DestroyIcon(icon); }
    }
}

#[cfg(not(windows))]
pub fn tray_delete_icon() {}

#[cfg(windows)]
mod tray_ffi {
    use super::hk_ffi::{Hwnd, Msg, Point};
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
        pub fn UnregisterClassW(name: *const u16, instance: Hwnd) -> i32;
        pub fn TranslateMessage(msg: *const Msg) -> i32;
        pub fn DispatchMessageW(msg: *const Msg) -> isize;
    }
}

#[cfg(windows)]
pub fn tray_hwnd() -> hk_ffi::Hwnd {
    TRAY_HWND.load(Ordering::Relaxed) as hk_ffi::Hwnd
}

#[cfg(windows)]
pub fn tray_load_icon() -> (hk_ffi::Hwnd, bool) {
    unsafe {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut candidates: Vec<PathBuf> = vec![
            dir.join("resources").join("build").join("tray.ico"),
            dir.join("build").join("tray.ico"),
            dir.join("..")
                .join("..")
                .join("..")
                .join("apps")
                .join("desktop")
                .join("build")
                .join("tray.ico"),
        ];
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(
                cwd.join("apps")
                    .join("desktop")
                    .join("build")
                    .join("tray.ico"),
            );
        }
        for path in &candidates {
            if !path.is_file() {
                continue;
            }
            let wide: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let icon = tray_ffi::LoadImageW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                1,
                16,
                16,
                0x10,
            );
            if !icon.is_null() {
                return (icon, true);
            }
        }
        // No tray.ico found: fall back to the shared system application icon.
        let icon = tray_ffi::LoadIconW(std::ptr::null_mut(), 32512usize as *const u16);
        (icon, false)
    }
}

#[cfg(windows)]
pub fn tray_add_icon() -> bool {
    unsafe {
        let icon = TRAY_ICON.load(Ordering::Relaxed) as hk_ffi::Hwnd;
        let cb = TRAY_CB_MSG.load(Ordering::Relaxed);
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 1 | 2 | 4, cb, icon, &tip);
        if tray_ffi::Shell_NotifyIconW(0, &data) == 0 {
            return false;
        }
        let mut ver = tray_ffi::ni_data(tray_hwnd(), 0, cb, icon, "");
        ver.version = 4;
        tray_ffi::Shell_NotifyIconW(4, &ver);
        true
    }
}






#[cfg(windows)]
mod taskbar_ffi {
    use super::hk_ffi::Hwnd;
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
}

#[cfg(windows)]
pub fn create_badge_icon(total: u32) -> Option<hk_ffi::Hwnd> {
    unsafe {
        let size: i32 = 32;
        let pixels = badge_pixels(32, total);
        let screen = taskbar_ffi::GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let dc = taskbar_ffi::CreateCompatibleDC(screen);
        taskbar_ffi::ReleaseDC(std::ptr::null_mut(), screen);
        if dc.is_null() {
            return None;
        }
        let make_section = |src: Option<&[u8]>| -> hk_ffi::Hwnd {
            let info = taskbar_ffi::BitmapInfo {
                header: taskbar_ffi::BitmapInfoHeader {
                    size: std::mem::size_of::<taskbar_ffi::BitmapInfoHeader>() as u32,
                    width: size,
                    height: -size,
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = taskbar_ffi::CreateDIBSection(
                dc,
                &info,
                0,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if !bmp.is_null() && !bits.is_null() {
                if let Some(bytes) = src {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        bits as *mut u8,
                        bytes.len(),
                    );
                }
            }
            bmp
        };
        let color = make_section(Some(&pixels));
        let mask = make_section(None);
        if color.is_null() || mask.is_null() {
            if !color.is_null() {
                taskbar_ffi::DeleteObject(color);
            }
            if !mask.is_null() {
                taskbar_ffi::DeleteObject(mask);
            }
            taskbar_ffi::DeleteDC(dc);
            return None;
        }
        let info = taskbar_ffi::IconInfo {
            icon: 1,
            hotspot_x: 0,
            hotspot_y: 0,
            mask,
            color,
        };
        let icon = taskbar_ffi::CreateIconIndirect(&info);
        taskbar_ffi::DeleteObject(color);
        taskbar_ffi::DeleteObject(mask);
        taskbar_ffi::DeleteDC(dc);
        if icon.is_null() {
            None
        } else {
            Some(icon)
        }
    }
}

#[cfg(windows)]
fn badge_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, Option<usize>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Option<usize>>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(windows)]
pub fn badge_for_total(total: u32) -> Option<hk_ffi::Hwnd> {
    static WARNED: AtomicBool = AtomicBool::new(false);
    let cache_cell = badge_cache();
    let key = badge_text(total);
    let mut cache = tray_lock(cache_cell);
    if let Some(cached) = cache.get(&key) {
        return cached.map(|value| value as hk_ffi::Hwnd);
    }
    let icon = create_badge_icon(total);
    cache.insert(key, icon.map(|value| value as usize));
    drop(cache);
    if icon.is_none() && !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("[taskbar] badge image creation failed, overlay icon disabled");
    }
    icon
}

#[cfg(windows)]
fn release_taskbar_resources() {
    let previous = std::mem::take(&mut *tray_lock(taskbar_attention_cell()));
    let hwnd = previous.hwnd as hk_ffi::Hwnd;
    if !hwnd.is_null() && unsafe { taskbar_ffi::IsWindow(hwnd) } != 0 {
        if previous.flashing { taskbar_flash(hwnd, false); }
        taskbar_set_overlay(hwnd, 0, "");
    }
    let icons = tray_lock(badge_cache()).drain().filter_map(|(_, icon)| icon).collect::<Vec<_>>();
    for icon in icons { unsafe { tray_ffi::DestroyIcon(icon as hk_ffi::Hwnd); } }
}

#[cfg(windows)]
pub fn taskbar_set_overlay(hwnd: hk_ffi::Hwnd, total: u32, description: &str) -> bool {
    unsafe {
        let init_hr = taskbar_ffi::CoInitializeEx(std::ptr::null_mut(), 2);
        let owned = init_hr == 0 || init_hr == 1;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let create_hr = taskbar_ffi::CoCreateInstance(
            &taskbar_ffi::CLSID_TASKBARLIST,
            std::ptr::null_mut(),
            1,
            &taskbar_ffi::IID_ITASKBARLIST3,
            &mut ptr,
        );
        if create_hr < 0 || ptr.is_null() {
            if owned {
                taskbar_ffi::CoUninitialize();
            }
            return false;
        }
        let vtbl = &*(*(ptr as *const *const taskbar_ffi::TaskbarList3Vtbl));
        let mut ok = (vtbl.hr_init)(ptr) >= 0;
        if ok {
            let wide: Vec<u16> = description
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let (icon, desc_ptr) = if total > 0 {
                match badge_for_total(total) {
                    Some(icon) => (icon, wide.as_ptr()),
                    None => (std::ptr::null_mut(), std::ptr::null()),
                }
            } else {
                (std::ptr::null_mut(), std::ptr::null())
            };
            ok = (vtbl.set_overlay_icon)(ptr, hwnd, icon, desc_ptr) >= 0;
        }
        (vtbl.release)(ptr);
        if owned {
            taskbar_ffi::CoUninitialize();
        }
        ok
    }
}

#[cfg(windows)]
pub fn taskbar_flash(hwnd: hk_ffi::Hwnd, on: bool) {
    unsafe {
        let info = taskbar_ffi::FlashWInfo {
            cb_size: std::mem::size_of::<taskbar_ffi::FlashWInfo>() as u32,
            hwnd,
            flags: if on { 12 } else { 0 },
            count: if on { 3 } else { 0 },
            timeout: 0,
        };
        taskbar_ffi::FlashWindowEx(&info);
    }
}



#[cfg(windows)]
pub fn tray_sync_taskbar_attention() {
    let att = tray_current_attention();
    let total = att.unread + att.approvals + att.questions;
    let description = tray_summary(tray_current_locale(), &att);
    let text = badge_text(total);
    let mut hwnd = {
        let cached = tray_lock(taskbar_attention_cell()).hwnd;
        if cached != 0 {
            let cached_hwnd = cached as hk_ffi::Hwnd;
            if unsafe { taskbar_ffi::IsWindow(cached_hwnd) } != 0 {
                cached_hwnd
            } else {
                std::ptr::null_mut()
            }
        } else {
            std::ptr::null_mut()
        }
    };
    if hwnd.is_null() {
        hwnd = hk_find_main_window();
    }
    if hwnd.is_null() {
        return;
    }
    let focused = unsafe { taskbar_ffi::GetForegroundWindow() == hwnd };
    let (skip, prev_total) = {
        let mut state = tray_lock(taskbar_attention_cell());
        if state.hwnd != hwnd as usize {
            *state = TaskbarAttentionState {
                hwnd: hwnd as usize,
                ..Default::default()
            };
        }
        let same_sig = state.sig_text == text && state.sig_desc == description;
        let attempt_due = !same_sig
            || (!state.sig_ok
                && state
                    .last_attempt
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(1))
                    .unwrap_or(true));
        let skip = !attempt_due;
        if !skip {
            state.sig_text = text.clone();
            state.sig_desc = description.clone();
            state.last_attempt = Some(std::time::Instant::now());
            state.sig_ok = false;
        }
        (skip, state.last_total)
    };
    if !skip {
        let ok = taskbar_set_overlay(hwnd, total, &description);
        tray_lock(taskbar_attention_cell()).sig_ok = ok;
    }
    let mut state = tray_lock(taskbar_attention_cell());
    if total == 0 || focused {
        if state.flashing {
            taskbar_flash(hwnd, false);
            state.flashing = false;
        }
    } else if let Some(prev) = prev_total {
        if total > prev {
            taskbar_flash(hwnd, true);
            state.flashing = true;
        }
    }
    state.last_total = Some(total);
}


#[cfg(windows)]
pub fn tray_show_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if main.is_null() {
            return;
        }
        if hk_ffi::IsIconic(main) != 0 {
            hk_ffi::ShowWindow(main, 9);
        }
        hk_ffi::ShowWindow(main, 5);
        hk_ffi::SetForegroundWindow(main);
    }
}

#[cfg(windows)]
pub fn tray_append_menu(menu: hk_ffi::Hwnd, flags: u32, id: usize, text: &str) {
    unsafe {
        if flags == 0x800 {
            tray_ffi::AppendMenuW(menu, flags, id, std::ptr::null());
        } else {
            let text = text.replace('&', "&&");
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            tray_ffi::AppendMenuW(menu, flags, id, wide.as_ptr());
        }
    }
}

#[cfg(windows)]
pub fn tray_popup_menu(hwnd: hk_ffi::Hwnd) {
    unsafe {
        let locale = tray_current_locale();
        let menu = tray_ffi::CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let attention = native_tray_attention();
        let entries = build_tray_menu(&attention, locale.as_str());
        for (index, item) in entries.iter().enumerate() {
            let flags = if item.is_separator { 0x800 } else if item.enabled { 0 } else { 0x2 };
            tray_append_menu(menu, flags, index + 1, &item.label);
        }
        let mut pt: hk_ffi::Point = std::mem::zeroed();
        tray_ffi::GetCursorPos(&mut pt);
        hk_ffi::SetForegroundWindow(hwnd);
        let cmd = tray_ffi::TrackPopupMenuEx(
            menu,
            0x100 | 0x2 | 0x80,
            pt.x,
            pt.y,
            hwnd,
            std::ptr::null(),
        );
        tray_ffi::PostMessageW(hwnd, 0, 0, 0);
        tray_ffi::DestroyMenu(menu);
        if let Some(item) = cmd.checked_sub(1).and_then(|index| entries.get(index as usize)).filter(|item| item.enabled && !item.is_separator) {
            if matches!(item.action.as_deref(), Some("show-window" | "new-chat" | "open-session")) { tray_show_main_window(); }
            super::native_actions::dispatch_tray(item);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn tray_wndproc(
    hwnd: hk_ffi::Hwnd,
    msg: u32,
    _wparam: usize,
    lparam: isize,
) -> isize {
    let cb_msg = TRAY_CB_MSG.load(Ordering::Relaxed);
    let taskbar_msg = TRAY_TASKBAR_MSG.load(Ordering::Relaxed);
    if cb_msg != 0 && msg == cb_msg {
        let ev = (lparam as u32) & 0xFFFF;
        match ev {
            0x0202 | 0x0203 | 0x0400 => tray_show_main_window(),
            0x0205 | 0x007B => tray_popup_menu(hwnd),
            _ => {}
        }
        return 0;
    }
    if taskbar_msg != 0 && msg == taskbar_msg {
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        return 0;
    }
    hk_ffi::DefWindowProcW(hwnd, msg, _wparam, lparam)
}

#[cfg(windows)]
pub fn tray_thread() {
    unsafe {
        if tray_ffi::GetUserDefaultUILanguage() & 0x03FF == 0x04 {
            tray_set_locale(Locale::Zh);
        }
        let class_name: Vec<u16> = "KimiCodeTrayWnd\0".encode_utf16().collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(tray_wndproc),
            cb_clsextra: 0,
            cb_wnd_extra: 0,
            hinstance: std::ptr::null_mut(),
            hicon: std::ptr::null_mut(),
            hcursor: std::ptr::null_mut(),
            hbrbackground: std::ptr::null_mut(),
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        if hk_ffi::RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd_message = (-3isize) as hk_ffi::Hwnd;
        let hwnd = hk_ffi::CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            hwnd_message,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            tray_ffi::UnregisterClassW(class_name.as_ptr(), std::ptr::null_mut());
            return;
        }
        TRAY_HWND.store(hwnd as usize, Ordering::Relaxed);
        let cb_name: Vec<u16> = "KimiCodeTrayCallback\0".encode_utf16().collect();
        let mut cb_msg = tray_ffi::RegisterWindowMessageW(cb_name.as_ptr());
        if cb_msg == 0 {
            cb_msg = 0x8001;
        }
        TRAY_CB_MSG.store(cb_msg, Ordering::Relaxed);
        let tb_name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        let tb_msg = tray_ffi::RegisterWindowMessageW(tb_name.as_ptr());
        TRAY_TASKBAR_MSG.store(tb_msg, Ordering::Relaxed);
        let (icon, owned) = tray_load_icon();
        TRAY_ICON.store(icon as usize, Ordering::Relaxed);
        TRAY_ICON_OWNED.store(owned, Ordering::Relaxed);
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        while !TRAY_STOP.load(Ordering::Acquire) {
            if hk_ffi::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1) == 0 { std::thread::sleep(std::time::Duration::from_millis(50)); continue; }
            if msg.message == 0x12 { break; }
            tray_ffi::TranslateMessage(&msg);
            tray_ffi::DispatchMessageW(&msg);
        }
        tray_delete_icon();
        TRAY_HWND.store(0, Ordering::Release);
        TRAY_ICON.store(0, Ordering::Release);
        TRAY_ICON_OWNED.store(false, Ordering::Release);
        extern "system" { fn DestroyWindow(window: hk_ffi::Hwnd) -> i32; }
        DestroyWindow(hwnd);
        tray_ffi::UnregisterClassW(class_name.as_ptr(), std::ptr::null_mut());
    }
}

pub fn tray_attention_cell() -> &'static std::sync::Mutex<TrayAttentionState> {
    static CELL: OnceLock<std::sync::Mutex<TrayAttentionState>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(TrayAttentionState::default()))
}

pub fn tray_locale_cell() -> &'static std::sync::Mutex<Locale> {
    static CELL: OnceLock<std::sync::Mutex<Locale>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(Locale::En))
}

pub fn tray_cmd_cell() -> &'static std::sync::Mutex<std::collections::VecDeque<TrayCmd>> {
    static CELL: OnceLock<std::sync::Mutex<std::collections::VecDeque<TrayCmd>>> =
        OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()))
}

pub fn tray_push(cmd: TrayCmd) {
    let mut queue = tray_lock(tray_cmd_cell());
    if queue.len() >= 256 { queue.pop_front(); }
    queue.push_back(cmd);
}

pub fn tray_current_locale() -> Locale {
    *tray_lock(tray_locale_cell())
}

pub fn tray_current_attention() -> TrayAttentionState {
    tray_lock(tray_attention_cell()).clone()
}

fn native_tray_attention_cell() -> &'static std::sync::Mutex<TrayAttention> {
    static ATTENTION: OnceLock<std::sync::Mutex<TrayAttention>> = OnceLock::new();
    ATTENTION.get_or_init(|| std::sync::Mutex::new(TrayAttention::default()))
}

pub fn native_tray_attention() -> TrayAttention { tray_lock(native_tray_attention_cell()).clone() }
pub fn set_native_tray_attention(attention: TrayAttention) { *tray_lock(native_tray_attention_cell()) = attention; }

pub fn tray_fmt_count(template: &str, n: u32) -> String {
    template.replace("{}", &n.to_string())
}

pub fn tray_summary(locale: Locale, att: &TrayAttentionState) -> String {
    let mut parts: Vec<String> = Vec::new();
    if att.unread > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.unreadPart"), att.unread));
    }
    if att.approvals > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.approvalsPart"), att.approvals));
    }
    if att.questions > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.questionsPart"), att.questions));
    }
    parts.join(" · ")
}

pub fn tray_tooltip_text(locale: Locale, att: &TrayAttentionState) -> String {
    let summary = tray_summary(locale, att);
    if summary.is_empty() {
        "Kimi Code".to_string()
    } else {
        format!("Kimi Code — {summary}")
    }
}

pub fn tray_item_label(locale: Locale, item: &TrayAttentionItemState) -> String {
    let collapsed = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped = if collapsed.is_empty() {
        t(locale, "tray.unnamedSession").to_string()
    } else if collapsed.chars().count() > 32 {
        let cut: String = collapsed.chars().take(32).collect();
        format!("{cut}…")
    } else {
        collapsed
    };
    let mut parts: Vec<String> = Vec::new();
    if item.approvals > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemApprovalsSuffix"),
            item.approvals,
        ));
    }
    if item.questions > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemQuestionsSuffix"),
            item.questions,
        ));
    }
    if parts.is_empty() {
        clipped
    } else {
        format!("{} · {}", clipped, parts.join(" · "))
    }
}

#[cfg(windows)]
pub fn tray_modify_tip() {
    unsafe {
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 4, 0, std::ptr::null_mut(), &tip);
        tray_ffi::Shell_NotifyIconW(1, &data);
    }
}

#[cfg(windows)]
pub fn badge_text(total: u32) -> String {
    if total == 0 {
        String::new()
    } else if total > 99 {
        "99+".to_string()
    } else {
        total.to_string()
    }
}

#[cfg(windows)]
pub fn badge_glyph(ch: char) -> Option<[&'static str; 5]> {
    Some(match ch {
        '0' => ["111", "101", "101", "101", "111"],
        '1' => ["010", "110", "010", "010", "111"],
        '2' => ["111", "001", "111", "100", "111"],
        '3' => ["111", "001", "111", "001", "111"],
        '4' => ["101", "101", "111", "001", "001"],
        '5' => ["111", "100", "111", "001", "111"],
        '6' => ["111", "100", "111", "101", "111"],
        '7' => ["111", "001", "010", "010", "010"],
        '8' => ["111", "101", "111", "101", "111"],
        '9' => ["111", "101", "111", "001", "111"],
        '+' => ["000", "010", "111", "010", "000"],
        _ => return None,
    })
}

#[cfg(windows)]
pub fn rounded_rect_coverage(
    pixel_x: f64,
    pixel_y: f64,
    box_x: f64,
    box_y: f64,
    box_width: f64,
    box_height: f64,
    radius: f64,
    scale: f64,
) -> f64 {
    let center_x = pixel_x.clamp(box_x + radius, box_x + box_width - radius);
    let center_y = pixel_y.clamp(box_y + radius, box_y + box_height - radius);
    let distance = ((pixel_x - center_x) * (pixel_x - center_x)
        + (pixel_y - center_y) * (pixel_y - center_y))
        .sqrt();
    ((radius - distance) * scale + 0.5).clamp(0.0, 1.0)
}

#[cfg(windows)]
pub fn badge_pixels(size: u32, total: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let text = badge_text(total);
    if text.is_empty() {
        return pixels;
    }
    let scale = size as f64 / 16.0;
    let text_width = (text.len() * 3 + text.len() - 1) as f64;
    let box_width = (text_width + 4.0).max(10.0);
    let box_x = (16.0 - box_width) / 2.0;
    let box_y = 3.0;
    let box_height = 10.0;
    let radius = 5.0;
    for y in 0..size {
        for x in 0..size {
            let coverage = rounded_rect_coverage(
                (x as f64 + 0.5) / scale,
                (y as f64 + 0.5) / scale,
                box_x,
                box_y,
                box_width,
                box_height,
                radius,
                scale,
            );
            if coverage == 0.0 {
                continue;
            }
            let offset = ((y * size + x) * 4) as usize;
            pixels[offset] = (0x4d as f64 * coverage).round() as u8;
            pixels[offset + 1] = (0x48 as f64 * coverage).round() as u8;
            pixels[offset + 2] = (0xe5 as f64 * coverage).round() as u8;
            pixels[offset + 3] = (255.0 * coverage).round() as u8;
        }
    }
    let text_x = ((16.0 - text_width) / 2.0).floor() as i64;
    let text_y: i64 = 5;
    for (char_index, ch) in text.chars().enumerate() {
        let Some(glyph) = badge_glyph(ch) else {
            continue;
        };
        for glyph_y in 0..5i64 {
            for glyph_x in 0..3i64 {
                if glyph[glyph_y as usize].as_bytes()[glyph_x as usize] != b'1' {
                    continue;
                }
                let start_x =
                    (text_x + char_index as i64 * 4 + glyph_x) as f64 * scale;
                let start_y = (text_y + glyph_y) as f64 * scale;
                let mut py = start_y;
                while py < start_y + scale {
                    let mut px = start_x;
                    while px < start_x + scale {
                        let pxu = px as usize;
                        let pyu = py as usize;
                        if pxu < size as usize && pyu < size as usize {
                            let offset = (pyu * size as usize + pxu) * 4;
                            pixels[offset] = 255;
                            pixels[offset + 1] = 255;
                            pixels[offset + 2] = 255;
                            pixels[offset + 3] = 255;
                        }
                        px += 1.0;
                    }
                    py += 1.0;
                }
            }
        }
    }
    pixels
}

#[cfg(windows)]
#[derive(Default)]
pub struct TaskbarAttentionState {
    pub hwnd: usize,
    pub last_total: Option<u32>,
    pub sig_text: String,
    pub sig_desc: String,
    pub sig_ok: bool,
    pub last_attempt: Option<std::time::Instant>,
    pub flashing: bool,
}

#[cfg(windows)]
pub fn taskbar_attention_cell() -> &'static std::sync::Mutex<TaskbarAttentionState> {
    static CELL: OnceLock<std::sync::Mutex<TaskbarAttentionState>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(TaskbarAttentionState::default()))
}

pub const TRAY_MAX_MENU_ITEMS: usize = 8;
pub const TRAY_MAX_RECENT_MENU_ITEMS: usize = 5;
pub const TRAY_MAX_ITEMS: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayIconEnv {
    pub platform: String,
    pub is_packaged: bool,
    pub resources_path: String,
    pub app_path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayAttentionItem {
    pub session_id: String,
    pub title: String,
    pub unread: bool,
    pub approvals: u32,
    pub questions: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayRecentSessionItem {
    pub session_id: String,
    pub title: String,
    pub workspace_name: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayAttention {
    pub unread: u32,
    pub approvals: u32,
    pub questions: u32,
    pub items: Vec<TrayAttentionItem>,
    pub recent_items: Vec<TrayRecentSessionItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItemSpec {
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub action: Option<String>,
    pub session_id: Option<String>,
}

pub fn tray_icon_path(env: &TrayIconEnv) -> std::path::PathBuf {
    let name = match env.platform.as_str() {
        "darwin" => "trayTemplate.png",
        "win32" | "windows" => "tray.ico",
        _ => "tray.png",
    };
    let base = if env.is_packaged {
        &env.resources_path
    } else {
        &env.app_path
    };
    std::path::PathBuf::from(base).join("build").join(name)
}

pub fn as_count(value: &Value) -> Option<u32> {
    let n = value.as_f64()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    Some((n.floor() as u64).min(999) as u32)
}

pub fn as_tray_attention_item(value: &Value) -> Option<TrayAttentionItem> {
    let obj = value.as_object()?;
    let session_id = obj.get("sessionId")?.as_str()?;
    if session_id.is_empty() {
        return None;
    }
    let title = obj.get("title")?.as_str()?;
    let unread = obj.get("unread")?.as_bool()?;
    let approvals = as_count(obj.get("approvals")?)?;
    let questions = as_count(obj.get("questions")?)?;
    Some(TrayAttentionItem {
        session_id: session_id.to_string(),
        title: title.to_string(),
        unread,
        approvals,
        questions,
    })
}

pub fn as_tray_recent_session_item(value: &Value) -> Option<TrayRecentSessionItem> {
    let obj = value.as_object()?;
    let session_id = obj.get("sessionId")?.as_str()?;
    if session_id.is_empty() {
        return None;
    }
    Some(TrayRecentSessionItem {
        session_id: session_id.to_string(),
        title: obj.get("title")?.as_str()?.to_string(),
        workspace_name: obj.get("workspaceName")?.as_str()?.to_string(),
        updated_at: obj.get("updatedAt")?.as_str()?.to_string(),
    })
}

pub fn as_tray_attention(value: &Value) -> Option<TrayAttention> {
    let obj = value.as_object()?;
    let unread = as_count(obj.get("unread")?)?;
    let approvals = as_count(obj.get("approvals")?)?;
    let questions = as_count(obj.get("questions")?)?;
    let raw_items = obj.get("items")?.as_array()?;
    let raw_recent = obj.get("recentItems")?.as_array()?;
    let mut items = Vec::new();
    for raw in raw_items.iter().take(TRAY_MAX_ITEMS) {
        items.push(as_tray_attention_item(raw)?);
    }
    let mut recent_items = Vec::new();
    for raw in raw_recent.iter().take(TRAY_MAX_ITEMS) {
        recent_items.push(as_tray_recent_session_item(raw)?);
    }
    Some(TrayAttention {
        unread,
        approvals,
        questions,
        items,
        recent_items,
    })
}

pub fn tray_attention_title(attention: &TrayAttention) -> String {
    let total = attention.unread + attention.approvals + attention.questions;
    if total > 0 {
        total.to_string()
    } else {
        String::new()
    }
}

pub fn dock_badge_text(attention: &TrayAttention) -> String {
    tray_attention_title(attention)
}

pub fn os_tray_locale() -> &'static str {
    crate::app::ui_state::initial_locale().as_str()
}

static TRAY_LOCALE_OVERRIDE: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();

pub fn effective_tray_locale() -> String {
    TRAY_LOCALE_OVERRIDE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .unwrap_or_else(|| os_tray_locale().to_string())
}

pub fn tray_attention_summary(attention: &TrayAttention, locale: &str) -> String {
    let zh = locale.to_ascii_lowercase().starts_with("zh");
    let mut parts = Vec::new();
    if attention.unread > 0 {
        parts.push(if zh {
            format!("{} 条未读", attention.unread)
        } else {
            format!("{} unread", attention.unread)
        });
    }
    if attention.approvals > 0 {
        parts.push(if zh {
            format!("{} 个待批准", attention.approvals)
        } else {
            format!("{} to approve", attention.approvals)
        });
    }
    if attention.questions > 0 {
        parts.push(if zh {
            format!("{} 个待回答", attention.questions)
        } else {
            format!("{} to answer", attention.questions)
        });
    }
    parts.join(" · ")
}

pub fn clip_menu_text(value: &str, max: usize) -> String {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() > max {
        let mut out: String = chars.into_iter().take(max).collect();
        out.push('…');
        out
    } else {
        collapsed
    }
}

pub fn tray_attention_item_label(item: &TrayAttentionItem, locale: &str) -> String {
    let zh = locale.to_ascii_lowercase().starts_with("zh");
    let mut title = clip_menu_text(&item.title, 32);
    if title.is_empty() {
        title = if zh { "未命名会话" } else { "Untitled session" }.to_string();
    }
    let mut parts = Vec::new();
    if item.unread {
        parts.push(if zh { "未读".to_string() } else { "Unread".to_string() });
    }
    if item.approvals > 0 {
        parts.push(if zh {
            format!("{} 待批准", item.approvals)
        } else {
            format!("{} to approve", item.approvals)
        });
    }
    if item.questions > 0 {
        parts.push(if zh {
            format!("{} 待回答", item.questions)
        } else {
            format!("{} to answer", item.questions)
        });
    }
    if parts.is_empty() {
        title
    } else {
        format!("{title} · {}", parts.join(" · "))
    }
}

pub fn tray_recent_item_label(item: &TrayRecentSessionItem, locale: &str) -> String {
    let zh = locale.to_ascii_lowercase().starts_with("zh");
    let mut title = clip_menu_text(&item.title, 32);
    if title.is_empty() {
        title = if zh { "未命名会话" } else { "Untitled session" }.to_string();
    }
    let ws = clip_menu_text(&item.workspace_name, 16);
    if ws.is_empty() {
        title
    } else {
        format!("{title} · {ws}")
    }
}

pub fn build_session_menu_template(attention: &TrayAttention, locale: &str) -> Vec<TrayMenuItemSpec> {
    let zh = locale.to_ascii_lowercase().starts_with("zh");
    let mut out = Vec::new();
    if !attention.items.is_empty() {
        out.push(TrayMenuItemSpec {
            label: if zh { "未读 / 待处理" } else { "Unread / Pending" }.to_string(),
            enabled: false,
            is_separator: false,
            action: None,
            session_id: None,
        });
        for item in attention.items.iter().take(TRAY_MAX_MENU_ITEMS) {
            out.push(TrayMenuItemSpec {
                label: tray_attention_item_label(item, locale),
                enabled: true,
                is_separator: false,
                action: Some("open-session".to_string()),
                session_id: Some(item.session_id.clone()),
            });
        }
        if attention.items.len() > TRAY_MAX_MENU_ITEMS {
            let rest = attention.items.len() - TRAY_MAX_MENU_ITEMS;
            out.push(TrayMenuItemSpec {
                label: if zh {
                    format!("还有 {rest} 条待处理…")
                } else {
                    format!("{rest} more…")
                },
                enabled: true,
                is_separator: false,
                action: Some("show-window".to_string()),
                session_id: None,
            });
        }
    } else {
        let summary = tray_attention_summary(attention, locale);
        if !summary.is_empty() {
            out.push(TrayMenuItemSpec {
                label: summary,
                enabled: false,
                is_separator: false,
                action: None,
                session_id: None,
            });
        }
    }
    if !attention.recent_items.is_empty() {
        if !out.is_empty() {
            out.push(TrayMenuItemSpec {
                label: String::new(),
                enabled: false,
                is_separator: true,
                action: None,
                session_id: None,
            });
        }
        out.push(TrayMenuItemSpec {
            label: if zh { "最近会话" } else { "Recent Sessions" }.to_string(),
            enabled: false,
            is_separator: false,
            action: None,
            session_id: None,
        });
        for item in attention.recent_items.iter().take(TRAY_MAX_RECENT_MENU_ITEMS) {
            out.push(TrayMenuItemSpec {
                label: tray_recent_item_label(item, locale),
                enabled: true,
                is_separator: false,
                action: Some("open-session".to_string()),
                session_id: Some(item.session_id.clone()),
            });
        }
    }
    if !out.is_empty() {
        out.push(TrayMenuItemSpec {
            label: String::new(),
            enabled: false,
            is_separator: true,
            action: None,
            session_id: None,
        });
    }
    out.push(TrayMenuItemSpec {
        label: if zh { "新建会话" } else { "New Session" }.to_string(),
        enabled: true,
        is_separator: false,
        action: Some("new-chat".to_string()),
        session_id: None,
    });
    out.push(TrayMenuItemSpec {
        label: if zh { "打开 Kimi Code" } else { "Open Kimi Code" }.to_string(),
        enabled: true,
        is_separator: false,
        action: Some("show-window".to_string()),
        session_id: None,
    });
    out
}

pub fn build_tray_menu(attention: &TrayAttention, locale: &str) -> Vec<TrayMenuItemSpec> {
    let zh = locale.to_ascii_lowercase().starts_with("zh");
    let mut items = build_session_menu_template(attention, locale);
    let item = |label: &str, action: &str| TrayMenuItemSpec {
        label: label.to_string(),
        enabled: true,
        is_separator: false,
        action: Some(action.to_string()),
        session_id: None,
    };
    let sep = || TrayMenuItemSpec {
        label: String::new(),
        enabled: false,
        is_separator: true,
        action: None,
        session_id: None,
    };
    items.push(item(if zh { "重新加载界面" } else { "Reload Window" }, "reload-window"));
    items.push(sep());
    items.push(item(if zh { "导出诊断信息…" } else { "Export Diagnostics…" }, "export-diagnostics"));
    items.push(item(if zh { "打开日志文件夹" } else { "Open Logs Folder" }, "open-logs-folder"));
    items.push(sep());
    items.push(item(if zh { "退出" } else { "Quit" }, "quit"));
    items.push(item(if zh { "强制退出" } else { "Force Quit" }, "force-quit"));
    items
}

pub fn build_dock_menu(attention: &TrayAttention, locale: &str) -> Vec<TrayMenuItemSpec> {
    build_session_menu_template(attention, locale)
}

pub fn create_tray() -> bool {
    spawn_tray_once();
    #[cfg(windows)]
    { return TRAY_CREATED.load(Ordering::Acquire); }
    #[cfg(target_os = "macos")]
    { initialize_native_tray(); return super::tray_macos::created(); }
    #[cfg(target_os = "linux")]
    { initialize_native_tray(); super::tray_linux::created() }
}

pub fn render_tray(attention: &TrayAttention) -> Vec<TrayMenuItemSpec> {
    let locale = effective_tray_locale();
    build_tray_menu(attention, &locale)
}

pub fn set_tray_attention(attention: TrayAttention) {
    let state = TrayAttentionState {
        unread: attention.unread,
        approvals: attention.approvals,
        questions: attention.questions,
        items: attention
            .items
            .into_iter()
            .map(|i| TrayAttentionItemState {
                session_id: i.session_id,
                title: i.title,
                unread: i.unread,
                approvals: i.approvals,
                questions: i.questions,
            })
            .collect(),
    };
    tray_set_attention(state);
    sync_taskbar_attention();
}

pub fn set_tray_locale(locale: &str) {
    let mut slot = TRAY_LOCALE_OVERRIDE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if slot.as_deref() == Some(locale) {
        return;
    }
    *slot = Some(locale.to_string());
    drop(slot);
    tray_set_locale(if locale.to_ascii_lowercase().starts_with("zh") {
        Locale::Zh
    } else {
        Locale::En
    });
    sync_taskbar_attention();
}

pub fn sync_taskbar_attention() {
    tray_sync_taskbar_attention();
}

pub fn destroy_tray() {
    if let Err(error) = shutdown_native_tray() { crate::diagnostics::log::warn(&error); }
}
