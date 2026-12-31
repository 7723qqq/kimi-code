//! Port of `apps/desktop/src/main/browser/browser-agent-control.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::Mutex;
use std::sync::OnceLock;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-agent-control.ts";
pub const TS_LINES: usize = 40;

pub trait BrowserPreferencesSource {
    fn agent_control(&self) -> bool;
    fn subagent_control(&self) -> bool;
}

pub struct DesktopBrowserPreferencesSource {
    pub state_file: std::path::PathBuf,
}

impl Default for DesktopBrowserPreferencesSource {
    fn default() -> Self {
        Self {
            state_file: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
        }
    }
}

impl BrowserPreferencesSource for DesktopBrowserPreferencesSource {
    fn agent_control(&self) -> bool {
        crate::apps::desktop::src::main::app::ui_state::get_browser_preferences(&self.state_file)
            .agent_control
    }

    fn subagent_control(&self) -> bool {
        crate::apps::desktop::src::main::app::ui_state::get_browser_preferences(&self.state_file)
            .subagent_control
    }
}

type Listener = Box<dyn Fn(bool) + Send>;

struct ControlState {
    current: Option<bool>,
    listeners: Vec<(usize, Listener)>,
    next_id: usize,
}

impl ControlState {
    fn new() -> Self {
        Self { current: None, listeners: Vec::new(), next_id: 1 }
    }

    fn enabled(&mut self, load: impl FnOnce() -> bool) -> bool {
        if self.current.is_none() {
            self.current = Some(load());
        }
        self.current.unwrap_or(false)
    }

    fn on_did_change(&mut self, listener: impl Fn(bool) + Send + 'static) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.push((id, Box::new(listener)));
        id
    }

    fn unsubscribe(&mut self, id: usize) {
        self.listeners.retain(|(lid, _)| *lid != id);
    }

    fn set(&mut self, enabled: bool) {
        if self.current == Some(enabled) {
            return;
        }
        self.current = Some(enabled);
        for (_, listener) in &self.listeners {
            listener(enabled);
        }
    }
}

fn agent_state() -> &'static Mutex<ControlState> {
    static STATE: OnceLock<Mutex<ControlState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ControlState::new()))
}

fn subagent_state() -> &'static Mutex<ControlState> {
    static STATE: OnceLock<Mutex<ControlState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ControlState::new()))
}

pub fn browser_agent_control_enabled(source: &impl BrowserPreferencesSource) -> bool {
    agent_state().lock().unwrap().enabled(|| source.agent_control())
}

pub fn browser_agent_control_on_did_change(listener: impl Fn(bool) + Send + 'static) -> usize {
    agent_state().lock().unwrap().on_did_change(listener)
}

pub fn browser_agent_control_unsubscribe(id: usize) {
    agent_state().lock().unwrap().unsubscribe(id);
}

pub fn set_browser_agent_control(enabled: bool) {
    agent_state().lock().unwrap().set(enabled);
}

pub fn browser_subagent_control_enabled(source: &impl BrowserPreferencesSource) -> bool {
    subagent_state().lock().unwrap().enabled(|| source.subagent_control())
}

pub fn browser_subagent_control_on_did_change(listener: impl Fn(bool) + Send + 'static) -> usize {
    subagent_state().lock().unwrap().on_did_change(listener)
}

pub fn browser_subagent_control_unsubscribe(id: usize) {
    subagent_state().lock().unwrap().unsubscribe(id);
}

pub fn set_browser_subagent_control(enabled: bool) {
    subagent_state().lock().unwrap().set(enabled);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Prefs;
    impl BrowserPreferencesSource for Prefs {
        fn agent_control(&self) -> bool { true }
        fn subagent_control(&self) -> bool { false }
    }

    #[core::prelude::v1::test]
    fn caches_preferences_and_notifies_listeners() {
        assert!(browser_agent_control_enabled(&Prefs));
        assert!(!browser_subagent_control_enabled(&Prefs));
        let seen = Arc::new(Mutex::new(Vec::<bool>::new()));
        let s = seen.clone();
        let id = browser_agent_control_on_did_change(move |v| s.lock().unwrap().push(v));
        set_browser_agent_control(false);
        assert_eq!(&*seen.lock().unwrap(), &[false]);
        set_browser_agent_control(false);
        assert_eq!(seen.lock().unwrap().len(), 1);
        browser_agent_control_unsubscribe(id);
        set_browser_agent_control(true);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}