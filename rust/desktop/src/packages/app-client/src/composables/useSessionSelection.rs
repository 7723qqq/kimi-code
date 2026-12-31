//! Port of `packages/app-client/src/composables/useSessionSelection.ts`.
//!
//! The selection/route algorithms live in `client::sessionSelection` and
//! `client::sessionRoute`; this module carries the hook registry and shared
//! re-exports used by the composable.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub use crate::packages::app_client::src::client::sessionRoute::*;
pub use crate::packages::app_client::src::client::sessionSelection::*;
use std::cell::RefCell;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionSelection.ts";
pub const TS_LINES: usize = 128;

pub const TS_FUNCTIONS: &[&str] = &[
    "setSessionSelectionHooks",
    "useSessionSelection",
    "useSessionRoute",
    "useSessionNavigation",
];

pub const MAIN_AGENT_ID: &str = "main";

pub struct SessionSelectionHooks {
    pub on_prefetch: Option<Box<dyn FnMut(&str)>>,
}

thread_local! {
    static HOOKS: RefCell<Option<SessionSelectionHooks>> = const { RefCell::new(None) };
}

pub fn set_session_selection_hooks(hooks: Option<SessionSelectionHooks>) {
    HOOKS.with(|slot| *slot.borrow_mut() = hooks);
}

pub fn notify_session_prefetch(session_id: &str) {
    HOOKS.with(|slot| {
        if let Some(hooks) = slot.borrow_mut().as_mut() {
            if let Some(on_prefetch) = hooks.on_prefetch.as_mut() {
                on_prefetch(session_id);
            }
        }
    });
}

pub fn run_main_draft_preamble<'a>(
    skip_track: bool,
    select_session: &mut dyn FnMut(&str, bool),
    prefetch: &mut dyn FnMut(&str),
    session_id: &str,
) -> bool {
    select_session(session_id, skip_track);
    prefetch(session_id);
    let _ = session_id;
    true
}

fn create_session_route_state_adapter() -> (Option<String>, bool) {
    (None, false)
}

fn create_shared_session_selection(
    session_id: &str,
    skip_track: bool,
    select_session: &mut dyn FnMut(&str, bool),
    prefetch: &mut dyn FnMut(&str),
) -> bool {
    run_main_draft_preamble(skip_track, select_session, prefetch, session_id)
}

fn create_shared_session_route(pathname: &str, is_session_admin: bool, session_id: Option<&str>) -> bool {
    let _ = create_session_route_state_adapter();
    on_draft_path(pathname, is_session_admin, session_id)
}

/// Facade for `useSessionSelection()`.
pub fn use_session_selection(
    session_id: &str,
    skip_track: bool,
    select_session: &mut dyn FnMut(&str, bool),
    prefetch: &mut dyn FnMut(&str),
) -> bool {
    run_main_draft_preamble(skip_track, select_session, prefetch, session_id)
}

/// Facade for `useSessionRoute()`.
pub fn use_session_route(pathname: &str, is_session_admin: bool, session_id: Option<&str>) -> bool {
    on_draft_path(pathname, is_session_admin, session_id)
}

/// Facade for `useSessionNavigation()`.
pub fn use_session_navigation(session_id: &str) {
    notify_session_prefetch(session_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hooks_trigger_prefetch_callback() {
        let prefetched = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = prefetched.clone();
        set_session_selection_hooks(Some(SessionSelectionHooks {
            on_prefetch: Some(Box::new(move |id| sink.borrow_mut().push(id.to_string()))),
        }));
        notify_session_prefetch("s1");
        assert_eq!(*prefetched.borrow(), vec!["s1".to_string()]);
        set_session_selection_hooks(None);
        notify_session_prefetch("s2");
        assert_eq!(prefetched.borrow().len(), 1);
        assert_eq!(MAIN_AGENT_ID, "main");
    }

    #[core::prelude::v1::test]
    fn routes_session_selection_through_callbacks() {
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let c1 = calls.clone();
        let c2 = calls.clone();
        let mut select = |id: &str, skip: bool| c1.borrow_mut().push(format!("select:{id}:{skip}"));
        let mut prefetch = |id: &str| c2.borrow_mut().push(format!("prefetch:{id}"));
        assert!(run_main_draft_preamble(true, &mut select, &mut prefetch, "s9"));
        assert_eq!(*calls.borrow(), vec!["select:s9:true", "prefetch:s9"]);
    }
}
