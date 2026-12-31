//! Port of `packages/app-client/src/stores/sessionShell.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionShell.ts";
pub const TS_LINES: usize = 21;

pub const TS_FUNCTIONS: &[&str] = &["useSessionShellStore", "sessionShellStore"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainView {
    Chat,
    SessionAdmin,
}

impl MainView {
    pub fn as_str(self) -> &'static str {
        match self {
            MainView::Chat => "chat",
            MainView::SessionAdmin => "sessionAdmin",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "chat" => Some(MainView::Chat),
            "sessionAdmin" => Some(MainView::SessionAdmin),
            _ => None,
        }
    }
}

impl Default for MainView {
    fn default() -> Self {
        MainView::Chat
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionShellState {
    pub main_view: MainView,
    pub session_loading: bool,
    pub loading: bool,
}

fn state_slot() -> &'static Mutex<SessionShellState> {
    static STATE: OnceLock<Mutex<SessionShellState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(SessionShellState::default()))
}

pub fn use_session_shell_store() -> SessionShellStore {
    SessionShellStore
}

pub fn session_shell_store() -> SessionShellStore {
    SessionShellStore
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SessionShellStore;

impl SessionShellStore {
    pub fn main_view(&self) -> MainView {
        state_slot().lock().unwrap().main_view
    }

    pub fn set_main_view(&self, view: MainView) {
        state_slot().lock().unwrap().main_view = view;
    }

    pub fn session_loading(&self) -> bool {
        state_slot().lock().unwrap().session_loading
    }

    pub fn set_session_loading(&self, loading: bool) {
        state_slot().lock().unwrap().session_loading = loading;
    }

    pub fn loading(&self) -> bool {
        state_slot().lock().unwrap().loading
    }

    pub fn set_loading(&self, loading: bool) {
        state_slot().lock().unwrap().loading = loading;
    }

    pub fn snapshot(&self) -> SessionShellState {
        state_slot().lock().unwrap().clone()
    }

    pub fn reset(&self) {
        *state_slot().lock().unwrap() = SessionShellState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn store_defaults_and_updates_fields() {
        let store = use_session_shell_store();
        store.reset();
        assert_eq!(store.snapshot(), SessionShellState::default());
        assert_eq!(store.main_view(), MainView::Chat);
        store.set_main_view(MainView::SessionAdmin);
        store.set_session_loading(true);
        store.set_loading(true);
        assert_eq!(
            session_shell_store().snapshot(),
            SessionShellState { main_view: MainView::SessionAdmin, session_loading: true, loading: true }
        );
        assert_eq!(MainView::from_str("sessionAdmin"), Some(MainView::SessionAdmin));
        assert_eq!(MainView::from_str("chat"), Some(MainView::Chat));
        assert_eq!(MainView::from_str("other"), None);
        assert_eq!(MainView::default().as_str(), "chat");
        store.reset();
    }
}
