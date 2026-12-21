//! Ported from apps/desktop/src/main/shell/shortcuts.ts (162 lines).
//! NOTE: the binding helpers (`normalize_binding`, `display_binding`,
//! `is_reserved_binding`, `shortcut_binding_validation`, `binding_matches`,
//! `shortcut_defaults`) already live in `window/mod.rs` from the earlier
//! window-lifecycle port; this module carries the shortcut *defaults* table
//! only, to keep one definition per symbol.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SHORTCUT_DEFAULTS: [(&str, &str); 2] = [("summonApp", "shift+mod+space"), ("captureScreenshot", "shift+mod+s")];

pub fn shortcut_default(action: &str) -> Option<&'static str> {
    SHORTCUT_DEFAULTS
        .iter()
        .find(|(id, _)| *id == action)
        .map(|(_, binding)| *binding)
}

pub fn shortcuts_self_checks() -> Result<(), String> {
    if shortcut_default("summonApp") != Some("shift+mod+space") {
        return Err("summon default".into());
    }
    if shortcut_default("captureScreenshot") != Some("shift+mod+s") {
        return Err("screenshot default".into());
    }
    if shortcut_default("nope").is_some() {
        return Err("unknown action".into());
    }
    Ok(())
}

#[cfg(windows)]
pub fn hk_find_main_window() -> hk_ffi::Hwnd {
    unsafe {
        hk_ffi::FOUND = std::ptr::null_mut();
        hk_ffi::EnumWindows(Some(hk_ffi::enum_cb), 0);
        hk_ffi::FOUND
    }
}

#[cfg(windows)]
pub fn spawn_global_hotkeys_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(hk_thread);
    });
}










use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;



#[cfg(windows)]
pub fn hk_vk_for_key(key: &str) -> Option<u32> {
    match key {
        "space" => Some(0x20),
        "enter" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "\\" => Some(0xDC),
        ";" => Some(0xBA),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "`" => Some(0xC0),
        _ => {
            if key.len() == 1 {
                let c = key.chars().next().unwrap();
                if c.is_ascii_alphanumeric() {
                    return Some(c.to_ascii_uppercase() as u32);
                }
                return None;
            }
            if key.starts_with('f') {
                if let Ok(n) = key[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(0x70 + n - 1);
                    }
                }
            }
            None
        }
    }
}

#[cfg(windows)]
pub fn hk_parse_binding(binding: &str) -> Option<(u32, u32)> {
    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in binding.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" | "mod" => mods |= 0x0002,
            "shift" => mods |= 0x0004,
            "alt" => mods |= 0x0001,
            "meta" | "win" | "super" => mods |= 0x0008,
            "" => return None,
            _ => {
                vk = hk_vk_for_key(&p);
            }
        }
    }
    vk.map(|v| (mods, v))
}



#[cfg(windows)]
pub fn hk_send_key_combo(mods: u32, vk: u32) {
    unsafe {
        let mut inputs: Vec<hk_ffi::Input> = Vec::new();
        let push_key = |code: u32, up: bool, inputs: &mut Vec<hk_ffi::Input>| {
            inputs.push(hk_ffi::Input {
                ty: 1,
                _pad: 0,
                u: hk_ffi::InputUnion {
                    ki: std::mem::ManuallyDrop::new(hk_ffi::KeybdInput {
                        w_vk: code as u16,
                        w_scan: hk_ffi::MapVirtualKeyW(code, 0) as u16,
                        flags: if up { 0x0002 } else { 0 },
                        time: 0,
                        extra: 0,
                    }),
                },
            });
        };
        let mod_keys: Vec<u32> = [
            (0x0002u32, 0x11u32),
            (0x0004, 0x10),
            (0x0001, 0x12),
            (0x0008, 0x5B),
        ]
        .iter()
        .filter(|(m, _)| mods & m != 0)
        .map(|(_, vk)| *vk)
        .collect();
        for mk in &mod_keys {
            push_key(*mk, false, &mut inputs);
        }
        push_key(vk, false, &mut inputs);
        push_key(vk, true, &mut inputs);
        for mk in mod_keys.iter().rev() {
            push_key(*mk, true, &mut inputs);
        }
        hk_ffi::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<hk_ffi::Input>() as i32,
        );
    }
}

#[cfg(windows)]
pub fn hk_thread() {
    unsafe {
        let class_name: Vec<u16> = "KimiCodeHotkeyWnd\0"
            .encode_utf16()
            .collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(hk_ffi::DefWindowProcW),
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
            return;
        }
        let overrides = read_local_json("shortcut-overrides.json");
        let binding_for = |action: &str, def: &str| -> Option<(u32, u32)> {
            match overrides.get(action) {
                Some(Value::String(s)) => hk_parse_binding(s),
                Some(Value::Null) => None,
                _ => hk_parse_binding(def),
            }
        };
        let mut bound: Vec<(i32, u32, u32, i32)> = Vec::new();
        if let Some((m, v)) = binding_for("summonApp", "shift+mod+space") {
            bound.push((1, m, v, 1));
        }
        if let Some((m, v)) = binding_for("captureScreenshot", "shift+mod+s") {
            bound.push((2, m, v, 2));
        }
        for (id, mods, vk, kind) in &bound {
            let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
            match kind {
                1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                _ => {}
            }
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        let mut last_check = std::time::Instant::now();
        loop {
            let got = hk_ffi::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1);
            if got == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            } else if msg.message == 0x0312 {
                let kind = bound
                    .iter()
                    .find(|(id, _, _, _)| *id as usize == msg.wparam)
                    .map(|b| b.3);
                let main = hk_find_main_window();
                if !main.is_null() {
                    match kind {
                        Some(1) => {
                            if hk_ffi::IsIconic(main) != 0 {
                                hk_ffi::ShowWindow(main, 9);
                            }
                            hk_ffi::ShowWindow(main, 5);
                            hk_ffi::SetForegroundWindow(main);
                        }
                        Some(2) => {
                            hk_ffi::SetForegroundWindow(main);
                            std::thread::sleep(std::time::Duration::from_millis(120));
                            if let Some((_, m, v, _)) =
                                bound.iter().find(|b| b.3 == 2)
                            {
                                let (m, v) = (*m, *v);
                                hk_send_key_combo(m, v);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if last_check.elapsed() >= std::time::Duration::from_secs(1) {
                last_check = std::time::Instant::now();
                let cur = read_local_json("shortcut-overrides.json");
                let bf = |action: &str, def: &str| -> Option<(u32, u32)> {
                    match cur.get(action) {
                        Some(Value::String(s)) => hk_parse_binding(s),
                        Some(Value::Null) => None,
                        _ => hk_parse_binding(def),
                    }
                };
                let mut new_bound: Vec<(i32, u32, u32, i32)> = Vec::new();
                if let Some((m, v)) = bf("summonApp", "shift+mod+space") {
                    new_bound.push((1, m, v, 1));
                }
                if let Some((m, v)) = bf("captureScreenshot", "shift+mod+s") {
                    new_bound.push((2, m, v, 2));
                }
                if new_bound != bound {
                    for (id, _, _, _) in &bound {
                        hk_ffi::UnregisterHotKey(hwnd, *id);
                    }
                    bound = new_bound;
                    for (id, mods, vk, kind) in &bound {
                        let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
                        match kind {
                            1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}
