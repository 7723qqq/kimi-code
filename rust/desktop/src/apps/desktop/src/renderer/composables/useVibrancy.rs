//! Port of `apps/desktop/src/renderer/composables/useVibrancy.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useVibrancy.ts";
pub const TS_LINES: usize = 64;
pub const STORAGE_KEY: &str = "kimi-vibrancy";

pub trait VibrancyHost {
    fn is_macos_desktop(&self) -> bool;
    fn session_get(&mut self, key: &str) -> Result<Option<String>, String>;
    fn session_set(&mut self, key: &str, value: &str) -> Result<(), String>;
    fn search_param(&mut self, key: &str) -> Option<String>;
    fn paint_class(&mut self, on: bool);
    fn get_vibrancy(&mut self) -> Result<bool, String>;
    fn set_vibrancy(&mut self, on: bool);
}

struct VibrancyState {
    enabled: bool,
    started: bool,
}

fn state() -> &'static Mutex<VibrancyState> {
    static STATE: OnceLock<Mutex<VibrancyState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(VibrancyState { enabled: true, started: false }))
}

pub fn reset_vibrancy_state() {
    let mut s = state().lock().unwrap();
    s.enabled = true;
    s.started = false;
}

fn bridge(available: bool) -> bool {
    available
}

pub fn use_vibrancy() -> bool {
    vibrancy_enabled()
}

pub struct DesktopVibrancyHost {
    pub is_macos: bool,
    pub state_file: std::path::PathBuf,
    pub session: std::collections::HashMap<String, String>,
    pub search: std::collections::HashMap<String, String>,
    pub painted_class: bool,
}

impl Default for DesktopVibrancyHost {
    fn default() -> Self {
        Self {
            is_macos: cfg!(target_os = "macos"),
            state_file: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            session: std::collections::HashMap::new(),
            search: std::collections::HashMap::new(),
            painted_class: true,
        }
    }
}

impl VibrancyHost for DesktopVibrancyHost {
    fn is_macos_desktop(&self) -> bool { self.is_macos }
    fn session_get(&mut self, key: &str) -> Result<Option<String>, String> {
        Ok(self.session.get(key).cloned())
    }
    fn session_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.session.insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn search_param(&mut self, key: &str) -> Option<String> {
        self.search.get(key).cloned()
    }
    fn paint_class(&mut self, on: bool) { self.painted_class = on; }
    fn get_vibrancy(&mut self) -> Result<bool, String> {
        Ok(crate::apps::desktop::src::main::app::ui_state::is_vibrancy_enabled(&self.state_file))
    }
    fn set_vibrancy(&mut self, on: bool) {
        crate::apps::desktop::src::main::app::ui_state::set_vibrancy_enabled(on, &self.state_file);
    }
}

pub fn vibrancy_enabled() -> bool { state().lock().unwrap().enabled }

pub fn init_vibrancy(host: &mut impl VibrancyHost) {
    if !host.is_macos_desktop() {
        return;
    }
    {
        let mut s = state().lock().unwrap();
        if s.started {
            return;
        }
        s.started = true;
    }
    let cached = host.session_get(STORAGE_KEY).ok().flatten();
    if let Some(value) = cached.as_deref().filter(|v| *v == "0" || *v == "1") {
        state().lock().unwrap().enabled = value == "1";
    } else if let Some(pinned) = host.search_param("kimi_vibrancy").filter(|v| v == "0" || v == "1") {
        let _ = host.session_set(STORAGE_KEY, &pinned);
        state().lock().unwrap().enabled = pinned == "1";
    }
    let enabled = state().lock().unwrap().enabled;
    host.paint_class(enabled);
    if let Ok(on) = host.get_vibrancy() {
        state().lock().unwrap().enabled = on;
        host.paint_class(on);
    }
}

pub fn set_vibrancy(on: bool, host: &mut impl VibrancyHost) {
    state().lock().unwrap().enabled = on;
    if host.is_macos_desktop() {
        host.paint_class(on);
    }
    let _ = host.session_set(STORAGE_KEY, if on { "1" } else { "0" });
    host.set_vibrancy(on);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        mac: bool,
        storage: std::collections::HashMap<String, String>,
        search: std::collections::HashMap<String, String>,
        painted: Vec<bool>,
        bridge: Option<bool>,
        set_calls: Vec<bool>,
    }
    impl VibrancyHost for Host {
        fn is_macos_desktop(&self) -> bool { self.mac }
        fn session_get(&mut self, key: &str) -> Result<Option<String>, String> { Ok(self.storage.get(key).cloned()) }
        fn session_set(&mut self, key: &str, value: &str) -> Result<(), String> { self.storage.insert(key.into(), value.into()); Ok(()) }
        fn search_param(&mut self, key: &str) -> Option<String> { self.search.get(key).cloned() }
        fn paint_class(&mut self, on: bool) { self.painted.push(on); }
        fn get_vibrancy(&mut self) -> Result<bool, String> { self.bridge.ok_or_else(|| "none".into()) }
        fn set_vibrancy(&mut self, on: bool) { self.set_calls.push(on); }
    }

    #[core::prelude::v1::test]
    fn initializes_once_from_query_and_bridge_and_persists_set() {
        reset_vibrancy_state();
        let mut host = Host {
            mac: true,
            storage: Default::default(),
            search: [("kimi_vibrancy".to_string(), "0".to_string())].into_iter().collect(),
            painted: vec![],
            bridge: Some(false),
            set_calls: vec![],
        };
        init_vibrancy(&mut host);
        assert_eq!(host.storage.get(STORAGE_KEY).map(String::as_str), Some("0"));
        assert_eq!(host.painted, vec![false, false]);
        assert!(!vibrancy_enabled());
        host.bridge = Some(true);
        init_vibrancy(&mut host);
        assert_eq!(host.painted.len(), 2);
        set_vibrancy(true, &mut host);
        assert_eq!(host.painted, vec![false, false, true]);
        assert_eq!(host.storage.get(STORAGE_KEY).map(String::as_str), Some("1"));
        assert_eq!(host.set_calls, vec![true]);
        reset_vibrancy_state();
        let mut non_mac = Host { mac: false, storage: Default::default(), search: Default::default(), painted: vec![], bridge: None, set_calls: vec![] };
        set_vibrancy(false, &mut non_mac);
        assert!(non_mac.painted.is_empty());
        assert!(!vibrancy_enabled());
        reset_vibrancy_state();
    }
}