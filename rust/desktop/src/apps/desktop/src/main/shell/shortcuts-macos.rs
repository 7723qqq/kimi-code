use super::shortcuts::{shortcut_default, GlobalShortcutAction};
use crate::prelude::{read_local_json, HK_SHOT_FAILED, HK_SUMMON_FAILED};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const SIGNATURE: u32 = u32::from_be_bytes(*b"Kimi");

#[repr(C, packed(2))]
struct EventType { class: u32, kind: u32 }
#[repr(C, packed(2))]
#[derive(Default)]
struct HotkeyId { signature: u32, id: u32 }

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32>, count: usize, types: *const EventType, data: *mut c_void, result: *mut *mut c_void) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: HotkeyId, target: *mut c_void, options: u32, result: *mut *mut c_void) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, actual_type: *mut u32, size: usize, actual_size: *mut usize, result: *mut c_void) -> i32;
}

unsafe extern "C" fn handle_hotkey(_: *mut c_void, event: *mut c_void, _: *mut c_void) -> i32 {
    let mut id = HotkeyId::default();
    let status = GetEventParameter(event, u32::from_be_bytes(*b"----"), u32::from_be_bytes(*b"hkid"), std::ptr::null_mut(), std::mem::size_of::<HotkeyId>(), std::ptr::null_mut(), (&mut id as *mut HotkeyId).cast());
    if status != 0 || id.signature != SIGNATURE { return -9874; }
    match id.id % 2 {
        1 => super::native_actions::dispatch(GlobalShortcutAction::SummonApp),
        0 => super::native_actions::dispatch(GlobalShortcutAction::CaptureScreenshot),
        _ => return -9874,
    }
    0
}

fn key_code(key: &str) -> Option<u32> {
    Some(match key {
        "a" => 0x00, "s" => 0x01, "d" => 0x02, "f" => 0x03, "h" => 0x04, "g" => 0x05,
        "z" => 0x06, "x" => 0x07, "c" => 0x08, "v" => 0x09, "b" => 0x0b, "q" => 0x0c,
        "w" => 0x0d, "e" => 0x0e, "r" => 0x0f, "y" => 0x10, "t" => 0x11, "1" => 0x12,
        "2" => 0x13, "3" => 0x14, "4" => 0x15, "6" => 0x16, "5" => 0x17, "=" => 0x18,
        "9" => 0x19, "7" => 0x1a, "-" => 0x1b, "8" => 0x1c, "0" => 0x1d, "]" => 0x1e,
        "o" => 0x1f, "u" => 0x20, "[" => 0x21, "i" => 0x22, "p" => 0x23, "enter" => 0x24,
        "l" => 0x25, "j" => 0x26, "'" => 0x27, "k" => 0x28, ";" => 0x29, "\\" => 0x2a,
        "," => 0x2b, "/" => 0x2c, "n" => 0x2d, "m" => 0x2e, "." => 0x2f, "tab" => 0x30,
        "space" => 0x31, "`" => 0x32, "backspace" => 0x33, "escape" | "esc" => 0x35,
        "f1" => 0x7a, "f2" => 0x78, "f3" => 0x63, "f4" => 0x76, "f5" => 0x60, "f6" => 0x61,
        "f7" => 0x62, "f8" => 0x64, "f9" => 0x65, "f10" => 0x6d, "f11" => 0x67, "f12" => 0x6f,
        "home" => 0x73, "end" => 0x77, "pageup" => 0x74, "pagedown" => 0x79, "delete" | "del" => 0x75,
        "left" => 0x7b, "right" => 0x7c, "down" => 0x7d, "up" => 0x7e,
        _ => return None,
    })
}

fn parse(binding: &str) -> Option<(u32, u32)> {
    let tokens = binding.split('+').map(|token| token.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let (key, modifiers) = tokens.split_last()?;
    let mut mask = 0;
    for modifier in modifiers {
        mask |= match modifier.as_str() {
            "mod" | "cmd" | "meta" | "super" => 0x100,
            "shift" => 0x200, "alt" | "option" => 0x800, "ctrl" | "control" => 0x1000,
            _ => return None,
        };
    }
    Some((key_code(key)?, mask))
}

struct Registration { handle: *mut c_void, key: (u32, u32), id: u32 }
impl Drop for Registration {
    fn drop(&mut self) {
        let status = unsafe { UnregisterEventHotKey(self.handle) };
        if status != 0 { crate::diagnostics::log::warn(&format!("Could not unregister native macOS hotkey: {status}")); }
    }
}
struct Shortcuts {
    handler: *mut c_void,
    registrations: HashMap<GlobalShortcutAction, Registration>,
    attempted: HashMap<GlobalShortcutAction, String>,
    last_read: Instant,
    overrides: serde_json::Value,
    screenshot_enabled: bool,
}
impl Shortcuts {
    fn new() -> Result<Self, String> {
        let mut handler = std::ptr::null_mut();
        let event = EventType { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
        let status = unsafe { InstallEventHandler(GetApplicationEventTarget(), Some(handle_hotkey), 1, &event, std::ptr::null_mut(), &mut handler) };
        if status != 0 || handler.is_null() { return Err(format!("Could not install native macOS hotkey event handler: {status}")); }
        let (version, _) = crate::release::pr_preview_launcher::host_identity();
        Ok(Self { handler, registrations: HashMap::new(), attempted: HashMap::new(), last_read: Instant::now() - Duration::from_secs(1), overrides: serde_json::Value::Null,
            screenshot_enabled: crate::release::release_channel::is_screenshot_shortcut_enabled(&version) })
    }
    fn synchronize(&mut self) {
        if self.last_read.elapsed() >= Duration::from_millis(250) {
            self.overrides = read_local_json("shortcut-overrides.json");
            self.last_read = Instant::now();
        }
        for (index, action) in [GlobalShortcutAction::SummonApp, GlobalShortcutAction::CaptureScreenshot].into_iter().enumerate() {
            let failure = if index == 0 { &HK_SUMMON_FAILED } else { &HK_SHOT_FAILED };
            let binding = match self.overrides.get(action.as_str()) {
                Some(serde_json::Value::String(value)) => Some(value.as_str()),
                Some(serde_json::Value::Null) => None,
                _ => shortcut_default(action.as_str()),
            };
            if binding.is_none() || super::native_actions::suspended(action) || (index == 1 && !self.screenshot_enabled) {
                self.registrations.remove(&action);
                self.attempted.remove(&action);
                failure.store(false, Ordering::Release);
                continue;
            }
            let binding = binding.unwrap();
            let Some(key) = parse(binding) else { failure.store(true, Ordering::Release); continue; };
            if self.registrations.get(&action).is_some_and(|registration| registration.key == key) {
                failure.store(false, Ordering::Release);
                self.attempted.remove(&action);
                continue;
            }
            if self.attempted.get(&action).is_some_and(|attempt| attempt == binding) { continue; }
            self.attempted.insert(action, binding.into());
            let base = index as u32 + 1;
            let id = if self.registrations.get(&action).is_some_and(|registration| registration.id == base) { base + 2 } else { base };
            let mut handle = std::ptr::null_mut();
            let status = unsafe { RegisterEventHotKey(key.0, key.1, HotkeyId { signature: SIGNATURE, id }, GetApplicationEventTarget(), 1, &mut handle) };
            failure.store(status != 0, Ordering::Release);
            if status == 0 { self.registrations.insert(action, Registration { handle, key, id }); }
            else { crate::diagnostics::log::warn(&format!("Could not register macOS global shortcut {}: {status}", action.as_str())); }
        }
    }
}
impl Drop for Shortcuts {
    fn drop(&mut self) { self.registrations.clear(); unsafe { RemoveEventHandler(self.handler); } }
}
thread_local! { static SHORTCUTS: RefCell<Option<Shortcuts>> = const { RefCell::new(None) }; }

pub fn initialize() {
    SHORTCUTS.with(|slot| {
        if slot.borrow().is_some() { return; }
        match Shortcuts::new() {
            Ok(shortcuts) => *slot.borrow_mut() = Some(shortcuts),
            Err(error) => { HK_SUMMON_FAILED.store(true, Ordering::Release); HK_SHOT_FAILED.store(true, Ordering::Release); crate::diagnostics::log::warn(&error); },
        }
    });
}
pub fn synchronize() { SHORTCUTS.with(|slot| { if let Some(shortcuts) = slot.borrow_mut().as_mut() { shortcuts.synchronize(); } }); }
pub fn shutdown() { SHORTCUTS.with(|slot| { slot.borrow_mut().take(); }); }

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_macos_shortcuts_resolve_command_and_control_independently() {
        assert_eq!(parse("shift+mod+space"), Some((0x31, 0x300)));
        assert_eq!(parse("ctrl+alt+s"), Some((0x01, 0x1800)));
        assert!(parse("mod+s+q").is_none());
    }
}
