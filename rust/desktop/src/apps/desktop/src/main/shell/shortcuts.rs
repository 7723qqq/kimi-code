//! Ported from apps/desktop/src/main/shell/shortcuts.ts (162 lines).
//! Global shortcut registration, suspension, native dispatch and defaults.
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
        let mut found: hk_ffi::Hwnd = std::ptr::null_mut();
        hk_ffi::EnumWindows(Some(hk_ffi::enum_cb), &mut found as *mut hk_ffi::Hwnd as isize);
        found
    }
}

#[cfg(windows)]
static HOTKEY_STOP: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static HOTKEY_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

#[cfg(windows)]
pub fn spawn_global_hotkeys_once() {
    let mut worker = HOTKEY_THREAD.lock().unwrap_or_else(|error| error.into_inner());
    if worker.is_some() { return; }
    HOTKEY_STOP.store(false, Ordering::Release);
    match std::thread::Builder::new().name("desktop-global-hotkeys".into()).spawn(hk_thread) {
        Ok(thread) => *worker = Some(thread),
        Err(error) => crate::diagnostics::log::warn(&format!("Could not start global hotkeys: {error}")),
    }
}

pub fn shutdown_native_global_shortcuts() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    super::shortcuts_linux::shutdown()?;
    #[cfg(windows)]
    {
        HOTKEY_STOP.store(true, Ordering::Release);
        if let Some(thread) = HOTKEY_THREAD.lock().map_err(|_| "Global hotkey thread state poisoned")?.take() {
            thread.join().map_err(|_| "Global hotkey thread panicked")?;
        }
    }
    Ok(())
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
    let parts = binding.split('+').map(|part| part.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let (key, modifiers) = parts.split_last()?;
    for modifier in modifiers {
        match modifier.as_str() {
            "ctrl" | "control" | "mod" => mods |= 0x0002,
            "shift" => mods |= 0x0004,
            "alt" => mods |= 0x0001,
            "meta" | "win" | "super" => mods |= 0x0008,
            _ => return None,
        }
    }
    hk_vk_for_key(key).map(|key| (mods, key))
}




#[cfg(windows)]
pub fn hk_thread() {
    struct Registration { id: i32, key: (u32, u32), action: GlobalShortcutAction }
    impl Drop for Registration {
        fn drop(&mut self) { unsafe { hk_ffi::UnregisterHotKey(std::ptr::null_mut(), self.id); } }
    }
    let mut registrations: Vec<Registration> = Vec::new();
    let mut attempts = std::collections::HashMap::new();
    let mut overrides = Value::Null;
    let mut last_read = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let mut message: hk_ffi::Msg = unsafe { std::mem::zeroed() };
    let (version, _) = crate::release::pr_preview_launcher::host_identity();
    let screenshot_enabled = crate::release::release_channel::is_screenshot_shortcut_enabled(&version);
    while !HOTKEY_STOP.load(Ordering::Acquire) {
        if last_read.elapsed() >= std::time::Duration::from_millis(250) {
            overrides = read_local_json("shortcut-overrides.json");
            last_read = std::time::Instant::now();
        }
        for (index, action) in [GlobalShortcutAction::SummonApp, GlobalShortcutAction::CaptureScreenshot].into_iter().enumerate() {
            let binding = match overrides.get(action.as_str()) {
                Some(Value::String(binding)) => Some(binding.as_str()),
                Some(Value::Null) => None,
                _ => shortcut_default(action.as_str()),
            };
            let key = binding.and_then(hk_parse_binding);
            let disabled = super::native_actions::suspended(action)
                || (action == GlobalShortcutAction::CaptureScreenshot && !screenshot_enabled);
            let existing = registrations.iter().position(|registration| registration.action == action);
            let failure = if index == 0 { &HK_SUMMON_FAILED } else { &HK_SHOT_FAILED };
            if disabled || binding.is_none() {
                if let Some(existing) = existing { registrations.remove(existing); }
                attempts.remove(&action);
                failure.store(false, Ordering::Release);
                continue;
            }
            let Some(key) = key else { failure.store(true, Ordering::Release); continue; };
            if existing.is_some_and(|position| registrations[position].key == key) {
                failure.store(false, Ordering::Release);
                attempts.remove(&action);
                continue;
            }
            if attempts.get(&action) == Some(&key) { continue; }
            attempts.insert(action, key);
            let base = index as i32 + 1;
            let id = if existing.is_some_and(|position| registrations[position].id == base) { base + 2 } else { base };
            let registered = unsafe { hk_ffi::RegisterHotKey(std::ptr::null_mut(), id, key.0 | 0x4000, key.1) != 0 };
            failure.store(!registered, Ordering::Release);
            if registered {
                if let Some(existing) = existing { registrations.remove(existing); }
                registrations.push(Registration { id, key, action });
            }
        }
        let mut processed = 0;
        while processed < 64 && unsafe { hk_ffi::PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, 1) } != 0 {
            processed += 1;
            if message.message == 0x0312 {
                if let Some(registration) = registrations.iter().find(|registration| registration.id as usize == message.wparam) {
                    crate::diagnostics::track::track_desktop_event("global_shortcut_invoked", serde_json::json!({ "action": registration.action.as_str() }));
                    if registration.action == GlobalShortcutAction::SummonApp {
                        let main = hk_find_main_window();
                        if !main.is_null() {
                            unsafe {
                                if hk_ffi::IsIconic(main) != 0 { hk_ffi::ShowWindow(main, 9); }
                                hk_ffi::ShowWindow(main, 5);
                                hk_ffi::SetForegroundWindow(main);
                            }
                        }
                    }
                    super::native_actions::dispatch(registration.action);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

pub use crate::apps::desktop::src::shared::global_shortcut::{
    GlobalShortcutFailureReason, GlobalShortcutResult,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlobalShortcutAction {
    SummonApp,
    CaptureScreenshot,
}

impl GlobalShortcutAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SummonApp => "summonApp",
            Self::CaptureScreenshot => "captureScreenshot",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutRegistration {
    pub binding: Option<String>,
    pub accelerator: Option<String>,
}

pub trait GlobalShortcutHost {
    fn screenshot_shortcut_enabled(&self) -> bool;
    fn binding_to_accelerator(&self, binding: &str) -> Option<String>;
    fn register(&mut self, accelerator: &str, action: GlobalShortcutAction) -> bool;
    fn unregister(&mut self, accelerator: &str);
    fn unregister_all(&mut self);
    fn show_main_window(&mut self);
    fn renderer_ready(&self) -> bool;
    fn trigger_screenshot(&mut self);
    fn track_event(&mut self, event: &str, action: &str, reason: Option<&str>);
}

#[derive(Default)]
pub struct DesktopGlobalShortcutHost {
    pub screenshot_enabled: bool,
    pub ready: bool,
    pub registered: std::collections::BTreeMap<String, GlobalShortcutAction>,
    pub show_main_calls: u64,
    pub screenshot_calls: u64,
}

impl GlobalShortcutHost for DesktopGlobalShortcutHost {
    fn screenshot_shortcut_enabled(&self) -> bool {
        self.screenshot_enabled
    }
    fn binding_to_accelerator(&self, binding: &str) -> Option<String> {
        let trimmed = binding.trim();
        if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
    }
    fn register(&mut self, accelerator: &str, action: GlobalShortcutAction) -> bool {
        self.registered.insert(accelerator.to_string(), action);
        true
    }
    fn unregister(&mut self, accelerator: &str) {
        self.registered.remove(accelerator);
    }
    fn unregister_all(&mut self) {
        self.registered.clear();
    }
    fn show_main_window(&mut self) {
        self.show_main_calls += 1;
    }
    fn renderer_ready(&self) -> bool {
        self.ready
    }
    fn trigger_screenshot(&mut self) {
        self.screenshot_calls += 1;
    }
    fn track_event(&mut self, event: &str, action: &str, reason: Option<&str>) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            event,
            serde_json::json!({ "action": action, "reason": reason }),
        );
    }
}

#[derive(Clone, Debug)]
pub struct GlobalShortcutManager {
    registrations: std::collections::HashMap<GlobalShortcutAction, ShortcutRegistration>,
    deferred_bindings: std::collections::HashMap<GlobalShortcutAction, Option<String>>,
    recording_suspended: bool,
    terminal_suspended: bool,
}

impl Default for GlobalShortcutManager {
    fn default() -> Self {
        let mut registrations = std::collections::HashMap::new();
        registrations.insert(GlobalShortcutAction::SummonApp, ShortcutRegistration::default());
        registrations.insert(GlobalShortcutAction::CaptureScreenshot, ShortcutRegistration::default());
        Self {
            registrations,
            deferred_bindings: std::collections::HashMap::new(),
            recording_suspended: false,
            terminal_suspended: false,
        }
    }
}

pub fn is_suspended(manager: &GlobalShortcutManager, action: GlobalShortcutAction) -> bool {
    manager.recording_suspended || (manager.terminal_suspended && action == GlobalShortcutAction::SummonApp)
}

pub fn invoke_action(host: &mut dyn GlobalShortcutHost, action: GlobalShortcutAction) {
    host.track_event("global_shortcut_invoked", action.as_str(), None);
    if action == GlobalShortcutAction::SummonApp {
        host.show_main_window();
        return;
    }
    if !host.renderer_ready() {
        return;
    }
    host.trigger_screenshot();
}

pub fn deactivate_all(manager: &mut GlobalShortcutManager, host: &mut dyn GlobalShortcutHost) {
    for action in [GlobalShortcutAction::SummonApp, GlobalShortcutAction::CaptureScreenshot] {
        if !is_suspended(manager, action) {
            continue;
        }
        if let Some(reg) = manager.registrations.get_mut(&action) {
            if let Some(acc) = reg.accelerator.take() {
                host.unregister(&acc);
            }
        }
    }
}

pub fn activate(
    manager: &mut GlobalShortcutManager,
    host: &mut dyn GlobalShortcutHost,
    action: GlobalShortcutAction,
    binding: &str,
) -> GlobalShortcutResult {
    if action == GlobalShortcutAction::CaptureScreenshot && !host.screenshot_shortcut_enabled() {
        return GlobalShortcutResult::Failed(GlobalShortcutFailureReason::ChannelDisabled);
    }
    let Some(accelerator) = host.binding_to_accelerator(binding) else {
        host.track_event("global_shortcut_register_failed", action.as_str(), Some("invalid"));
        return GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Invalid);
    };
    let current = manager
        .registrations
        .get(&action)
        .and_then(|r| r.accelerator.as_deref());
    if current == Some(accelerator.as_str()) {
        return GlobalShortcutResult::Ok;
    }
    if !host.register(&accelerator, action) {
        host.track_event("global_shortcut_register_failed", action.as_str(), Some("conflicted"));
        return GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted);
    }
    if let Some(reg) = manager.registrations.get_mut(&action) {
        if let Some(prev) = reg.accelerator.replace(accelerator) {
            host.unregister(&prev);
        }
    }
    GlobalShortcutResult::Ok
}

pub fn set_global_shortcut_for_action(
    manager: &mut GlobalShortcutManager,
    host: &mut dyn GlobalShortcutHost,
    action: GlobalShortcutAction,
    binding: Option<&str>,
) -> GlobalShortcutResult {
    if is_suspended(manager, action) {
        manager.deferred_bindings.insert(action, binding.map(str::to_string));
        return GlobalShortcutResult::Ok;
    }
    let Some(binding_str) = binding else {
        if let Some(reg) = manager.registrations.get_mut(&action) {
            reg.binding = None;
            if let Some(acc) = reg.accelerator.take() {
                host.unregister(&acc);
            }
        }
        return GlobalShortcutResult::Ok;
    };
    let res = activate(manager, host, action, binding_str);
    if matches!(res, GlobalShortcutResult::Ok) {
        if let Some(reg) = manager.registrations.get_mut(&action) {
            reg.binding = Some(binding_str.to_string());
        }
    }
    res
}

pub fn set_global_shortcut(
    manager: &mut GlobalShortcutManager,
    host: &mut dyn GlobalShortcutHost,
    binding: Option<&str>,
) -> GlobalShortcutResult {
    set_global_shortcut_for_action(manager, host, GlobalShortcutAction::SummonApp, binding)
}

pub fn resume_if_unsuspended(manager: &mut GlobalShortcutManager, host: &mut dyn GlobalShortcutHost) -> bool {
    let mut all_ok = true;
    for action in [GlobalShortcutAction::SummonApp, GlobalShortcutAction::CaptureScreenshot] {
        if is_suspended(manager, action) {
            continue;
        }
        if !manager.deferred_bindings.contains_key(&action) {
            let binding = manager.registrations.get(&action).and_then(|r| r.binding.clone());
            if let Some(b) = binding {
                if !matches!(activate(manager, host, action, &b), GlobalShortcutResult::Ok) {
                    all_ok = false;
                }
            }
            continue;
        }
        let deferred = manager.deferred_bindings.remove(&action).flatten();
        let Some(new_binding) = deferred else {
            if let Some(reg) = manager.registrations.get_mut(&action) {
                reg.binding = None;
            }
            continue;
        };
        if matches!(activate(manager, host, action, &new_binding), GlobalShortcutResult::Ok) {
            if let Some(reg) = manager.registrations.get_mut(&action) {
                reg.binding = Some(new_binding);
            }
            continue;
        }
        all_ok = false;
        let prev = manager.registrations.get(&action).and_then(|r| r.binding.clone());
        if let Some(p) = prev {
            let _ = activate(manager, host, action, &p);
        }
    }
    all_ok
}

pub fn set_global_shortcut_suspended(
    manager: &mut GlobalShortcutManager,
    host: &mut dyn GlobalShortcutHost,
    next_suspended: bool,
) -> bool {
    if manager.recording_suspended == next_suspended {
        return true;
    }
    manager.recording_suspended = next_suspended;
    if manager.recording_suspended {
        deactivate_all(manager, host);
        return true;
    }
    resume_if_unsuspended(manager, host)
}

pub fn set_global_shortcut_terminal_focus(
    manager: &mut GlobalShortcutManager,
    host: &mut dyn GlobalShortcutHost,
    focused: bool,
) {
    if manager.terminal_suspended == focused {
        return;
    }
    manager.terminal_suspended = focused;
    if manager.terminal_suspended {
        deactivate_all(manager, host);
        return;
    }
    let _ = resume_if_unsuspended(manager, host);
}

#[cfg(all(test, windows))]
mod native_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_hotkey_binding_requires_one_final_key() {
        assert_eq!(hk_parse_binding("shift+mod+s"), Some((0x0006, 0x53)));
        assert_eq!(hk_parse_binding("alt+f12"), Some((0x0001, 0x7b)));
        for invalid in ["mod+s+q", "mod+unknown+s", "mod+s+shift", "mod++s", "shift+mod+"] { assert!(hk_parse_binding(invalid).is_none(), "{invalid}"); }
    }
}

pub fn unregister_global_shortcuts(manager: &mut GlobalShortcutManager, host: &mut dyn GlobalShortcutHost) {
    manager.deferred_bindings.clear();
    host.unregister_all();
    for reg in manager.registrations.values_mut() {
        reg.accelerator = None;
    }
}
