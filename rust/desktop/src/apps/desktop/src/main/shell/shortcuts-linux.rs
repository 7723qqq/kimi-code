use super::shortcuts::{shortcut_default, GlobalShortcutAction};
use crate::prelude::{read_local_json, HK_SHOT_FAILED, HK_SUMMON_FAILED};
use gio::prelude::*;
use glib::{prelude::*, Variant};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
type Dict = HashMap<String, Variant>;

fn trigger(binding: &str) -> Option<String> {
    let tokens = binding.split('+').map(|token| token.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let (key, modifiers) = tokens.split_last()?;
    let mut result = Vec::new();
    for modifier in modifiers {
        let modifier = match modifier.as_str() { "mod" | "ctrl" | "control" => "CTRL", "shift" => "SHIFT", "alt" => "ALT", "meta" | "super" | "win" => "LOGO", _ => return None };
        if !result.contains(&modifier.to_string()) { result.push(modifier.to_string()); }
    }
    let symbol = match key.as_str() {
        "enter" => "Return", "escape" | "esc" => "Escape", "tab" => "Tab", "space" => "space", "backspace" => "BackSpace", "delete" | "del" => "Delete",
        "home" => "Home", "end" => "End", "pageup" => "Prior", "pagedown" => "Next", "left" => "Left", "right" => "Right", "up" => "Up", "down" => "Down",
        "," => "comma", "." => "period", "/" => "slash", "\\" => "backslash", ";" => "semicolon", "'" => "apostrophe", "[" => "bracketleft", "]" => "bracketright", "-" => "minus", "=" => "equal", "`" => "grave",
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_alphanumeric() => value,
        value if value.strip_prefix('f').and_then(|number| number.parse::<u32>().ok()).is_some_and(|number| (1..=12).contains(&number)) => { result.push(value.to_ascii_uppercase()); return Some(result.join("+")); },
        _ => return None,
    };
    result.push(symbol.into());
    Some(result.join("+"))
}

fn configuration() -> Vec<(GlobalShortcutAction, String)> {
    let overrides = read_local_json("shortcut-overrides.json");
    let (version, _) = crate::release::pr_preview_launcher::host_identity();
    [GlobalShortcutAction::SummonApp, GlobalShortcutAction::CaptureScreenshot].into_iter().filter_map(|action| {
        if super::native_actions::suspended(action) || (action == GlobalShortcutAction::CaptureScreenshot && !crate::release::release_channel::is_screenshot_shortcut_enabled(&version)) { failure(action).store(false, Ordering::Release); return None; }
        let binding = match overrides.get(action.as_str()) { Some(VariantValue::String(binding)) => Some(binding.as_str()), Some(VariantValue::Null) => None, _ => shortcut_default(action.as_str()) };
        let Some(binding) = binding else { failure(action).store(false, Ordering::Release); return None; };
        let value = trigger(binding);
        if value.is_none() { failure(action).store(true, Ordering::Release); }
        value.map(|value| (action, value))
    }).collect()
}
use serde_json::Value as VariantValue;
fn failure(action: GlobalShortcutAction) -> &'static AtomicBool {
    if action == GlobalShortcutAction::SummonApp { &HK_SUMMON_FAILED } else { &HK_SHOT_FAILED }
}
fn worker() -> &'static Mutex<Option<super::native_bus::Worker>> {
    static WORKER: OnceLock<Mutex<Option<super::native_bus::Worker>>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(None))
}
fn close_session(connection: &gio::DBusConnection, session: &str) {
    if let Err(error) = connection.call_sync(Some(SERVICE), session, "org.freedesktop.portal.Session", "Close", None, None, gio::DBusCallFlags::NONE, 1000, None::<&gio::Cancellable>) {
        crate::diagnostics::log::warn(&format!("Could not release Linux global shortcuts session: {error}"));
    }
}

fn request(connection: &gio::DBusConnection, method: &str, shortcuts: &[(GlobalShortcutAction, String)], stop: &AtomicBool, cancel: &gio::Cancellable, build: impl FnOnce(Dict) -> Variant) -> Result<Dict, String> {
    let token = format!("kimi_{}", crate::prelude::uuid_v4_string().replace('-', ""));
    let mut options = Dict::new();
    options.insert("handle_token".into(), token.to_variant());
    if method == "CreateSession" { options.insert("session_handle_token".into(), format!("session_{token}").to_variant()); }
    let response = Arc::new(Mutex::new(None));
    let result = response.clone();
    let expected = Arc::new(Mutex::new(String::new()));
    let response_path = expected.clone();
    let subscription = connection.signal_subscribe(Some(SERVICE), Some("org.freedesktop.portal.Request"), Some("Response"), None, None, gio::DBusSignalFlags::NONE, move |_, _, path, _, _, arguments| {
        if *response_path.lock().unwrap_or_else(|error| error.into_inner()) == path {
            *result.lock().unwrap_or_else(|error| error.into_inner()) = arguments.get::<(u32, Dict)>();
        }
    });
    let result = (|| {
        let reply = connection.call_sync(Some(SERVICE), PATH, INTERFACE, method, Some(&build(options)), None, gio::DBusCallFlags::NONE, 3000, Some(cancel)).map_err(|error| error.to_string())?;
        let (path,) = reply.get::<(glib::variant::ObjectPath,)>().ok_or("Invalid global shortcuts request handle")?;
        *expected.lock().map_err(|_| "Global shortcut response state poisoned")? = path.to_string();
        let deadline = Instant::now() + Duration::from_secs(120);
        let context = glib::MainContext::ref_thread_default();
        loop {
            for _ in 0..64 { if !context.pending() { break; } context.iteration(false); }
            if let Some((code, response)) = response.lock().map_err(|_| "Global shortcuts response state poisoned")?.take() {
                return if code == 0 { Ok(response) } else { Err(format!("Global shortcuts portal request declined (response {code})")) };
            }
            if stop.load(Ordering::Acquire) || cancel.is_cancelled() || Instant::now() >= deadline || configuration().as_slice() != shortcuts {
                let _ = connection.call_sync(Some(SERVICE), path.as_str(), "org.freedesktop.portal.Request", "Close", None, None, gio::DBusCallFlags::NONE, 1000, None::<&gio::Cancellable>);
                return Err("Global shortcuts portal request cancelled or timed out".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    connection.signal_unsubscribe(subscription);
    result
}

fn bind(connection: &gio::DBusConnection, shortcuts: &[(GlobalShortcutAction, String)], stop: &AtomicBool, cancel: &gio::Cancellable) -> Result<String, String> {
    let created = request(connection, "CreateSession", shortcuts, stop, cancel, |options| (options,).to_variant())?;
    let session = created.get("session_handle").and_then(Variant::str).ok_or("Global shortcuts portal did not return a session")?.to_string();
    let path = glib::variant::ObjectPath::try_from(session.clone()).map_err(|error| error.to_string())?;
    let locale = crate::app::ui_state::initial_locale();
    let entries = shortcuts.iter().map(|(action, trigger)| {
        let mut values = Dict::new();
        let label = format!("shortcuts.actions.{}.label", action.as_str());
        values.insert("description".into(), crate::i18n::t(locale, &label).to_variant());
        values.insert("preferred_trigger".into(), trigger.to_variant());
        (action.as_str().to_string(), values)
    }).collect::<Vec<_>>();
    let result = request(connection, "BindShortcuts", shortcuts, stop, cancel, |options| (path, entries, "", options).to_variant());
    match result {
        Ok(result) => {
            let bound = result.get("shortcuts").and_then(|value| value.get::<Vec<(String, Dict)>>()).ok_or("Global shortcuts portal returned invalid bindings");
            match bound {
                Ok(bound) => { for (action, _) in shortcuts { failure(*action).store(!bound.iter().any(|(id, _)| id == action.as_str()), Ordering::Release); } Ok(session) },
                Err(error) => { close_session(connection, &session); Err(error.into()) },
            }
        }
        Err(error) => { close_session(connection, &session); Err(error) },
    }
}

fn run(stop: Arc<AtomicBool>, cancel: gio::Cancellable) -> Result<(), String> {
    let connection = super::native_bus::connect(&cancel)?;
    let active: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let event_session = active.clone();
    let activated = connection.signal_subscribe(Some(SERVICE), Some(INTERFACE), Some("Activated"), Some(PATH), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, arguments| {
        if let Some((session, action, _, _)) = arguments.get::<(glib::variant::ObjectPath, String, u64, Dict)>() {
            if event_session.lock().unwrap_or_else(|error| error.into_inner()).as_deref() != Some(session.as_str()) { return; }
            match action.as_str() {
                "summonApp" => super::native_actions::dispatch(GlobalShortcutAction::SummonApp),
                "captureScreenshot" => super::native_actions::dispatch(GlobalShortcutAction::CaptureScreenshot),
                _ => {},
            }
        }
    });
    let context = glib::MainContext::ref_thread_default();
    let mut previous = None;
    while !stop.load(Ordering::Acquire) && !connection.is_closed() {
        for _ in 0..64 { if !context.pending() { break; } context.iteration(false); }
        let shortcuts = configuration();
        if previous.as_ref() != Some(&shortcuts) {
            if let Some(session) = active.lock().map_err(|_| "Native global shortcut session poisoned")?.take() { close_session(&connection, &session); }
            if !shortcuts.is_empty() {
                match bind(&connection, &shortcuts, &stop, &cancel) {
                    Ok(session) => *active.lock().map_err(|_| "Native global shortcut session poisoned")? = Some(session),
                    Err(error) => {
                        if configuration() != shortcuts { previous = None; continue; }
                        for (action, _) in &shortcuts { failure(*action).store(true, Ordering::Release); }
                        if !cancel.is_cancelled() { crate::diagnostics::log::warn(&format!("Linux global shortcut registration failed: {error}")); }
                    },
                }
            }
            previous = Some(shortcuts);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if let Some(session) = active.lock().map_err(|_| "Native global shortcut session poisoned")?.take() { close_session(&connection, &session); }
    connection.signal_unsubscribe(activated);
    let closed = connection.close_sync(None::<&gio::Cancellable>).map_err(|error| error.to_string());
    for _ in 0..64 { if !context.pending() { break; } context.iteration(false); }
    closed
}

pub fn initialize() -> Result<(), String> {
    let mut worker = worker().lock().map_err(|_| "Native Linux global shortcut worker poisoned")?;
    if worker.is_none() {
        *worker = Some(super::native_bus::Worker::start("desktop-global-shortcuts-linux", |stop, cancel| {
            let result = run(stop, cancel);
            if result.is_err() { HK_SUMMON_FAILED.store(true, Ordering::Release); HK_SHOT_FAILED.store(true, Ordering::Release); }
            result
        })?);
    }
    Ok(())
}
pub fn shutdown() -> Result<(), String> {
    if let Some(mut worker) = worker().lock().map_err(|_| "Native Linux global shortcut worker poisoned")?.take() { worker.shutdown()?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_linux_shortcut_triggers_follow_xdg_key_identifiers() {
        assert_eq!(trigger("shift+mod+space").as_deref(), Some("SHIFT+CTRL+space"));
        assert_eq!(trigger("alt+f12").as_deref(), Some("ALT+F12"));
        assert_eq!(trigger("ctrl+;").as_deref(), Some("CTRL+semicolon"));
        assert!(trigger("mod+s+q").is_none());
    }
}
