//! Port of `packages/app-client/src/composables/usePageEvents.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::storage::{
    STORAGE_KEY_MANUAL_UNREAD, STORAGE_KEY_UNREAD,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePageEvents.ts";
pub const TS_LINES: usize = 55;

pub const TS_FUNCTIONS: &[&str] = &["usePageEvents"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    Storage { key: Option<String> },
    Focus,
    Online,
    Pageshow,
    VisibilityChange { visibility_state: Option<String> },
}

pub fn on_unread_storage_change(key: Option<&str>) -> bool {
    matches!(key, Some(STORAGE_KEY_UNREAD) | Some(STORAGE_KEY_MANUAL_UNREAD))
}

pub fn should_clear_active_unread(
    active_session_id: Option<&str>,
    active_has_unread: bool,
    visibility_state: Option<&str>,
) -> bool {
    active_session_id.is_some_and(|id| !id.is_empty()) && active_has_unread && visibility_state == Some("visible")
}

pub fn document_visibility_clears(visibility_state: Option<&str>) -> bool {
    visibility_state == Some("visible")
}

pub fn dispatch_page_event(
    event: &PageEvent,
    active_session_id: Option<&str>,
    active_has_unread: bool,
    clear_unread: &mut dyn FnMut(&str),
    reload_unread: &mut dyn FnMut(),
    recover_connection: &mut dyn FnMut(),
) {
    match event {
        PageEvent::Storage { key } => {
            if on_unread_storage_change(key.as_deref()) {
                reload_unread();
                if should_clear_active_unread(active_session_id, active_has_unread, Some("visible")) {
                    if let Some(id) = active_session_id {
                        clear_unread(id);
                    }
                }
            }
        }
        PageEvent::Focus | PageEvent::Online | PageEvent::Pageshow => {
            recover_connection();
        }
        PageEvent::VisibilityChange { visibility_state } => {
            if document_visibility_clears(visibility_state.as_deref()) {
                if should_clear_active_unread(active_session_id, active_has_unread, visibility_state.as_deref()) {
                    if let Some(id) = active_session_id {
                        clear_unread(id);
                    }
                }
                recover_connection();
            }
        }
    }
}

/// `onDocumentVisibilityChange`.
pub fn on_document_visibility_change(
    visibility_state: Option<&str>,
    active_session_id: Option<&str>,
    active_has_unread: bool,
    clear_unread: &mut dyn FnMut(&str),
    reload_unread: &mut dyn FnMut(),
    recover_connection: &mut dyn FnMut(),
) {
    dispatch_page_event(
        &PageEvent::VisibilityChange {
            visibility_state: visibility_state.map(str::to_string),
        },
        active_session_id,
        active_has_unread,
        clear_unread,
        reload_unread,
        recover_connection,
    );
}

/// `listenToPageEvents`.
pub fn listen_to_page_events(
    events: &[PageEvent],
    active_session_id: Option<&str>,
    active_has_unread: bool,
    clear_unread: &mut dyn FnMut(&str),
    reload_unread: &mut dyn FnMut(),
    recover_connection: &mut dyn FnMut(),
) {
    for event in events {
        dispatch_page_event(
            event,
            active_session_id,
            active_has_unread,
            clear_unread,
            reload_unread,
            recover_connection,
        );
    }
}

pub fn use_page_events() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Log {
        cleared: Vec<String>,
        reloads: usize,
        recovers: usize,
    }

    #[core::prelude::v1::test]
    fn classifies_events_and_clears_active_unread() {
        assert!(on_unread_storage_change(Some(STORAGE_KEY_UNREAD)));
        assert!(on_unread_storage_change(Some(STORAGE_KEY_MANUAL_UNREAD)));
        assert!(!on_unread_storage_change(Some("other")));
        assert!(!on_unread_storage_change(None));
        assert!(!should_clear_active_unread(None, true, Some("visible")));
        assert!(!should_clear_active_unread(Some("s1"), false, Some("visible")));
        assert!(!should_clear_active_unread(Some("s1"), true, Some("hidden")));
        assert!(should_clear_active_unread(Some("s1"), true, Some("visible")));

        let log = Rc::new(RefCell::new(Log::default()));
        let clear_log = log.clone();
        let reload_log = log.clone();
        let recover_log = log.clone();
        let mut clear = |id: &str| clear_log.borrow_mut().cleared.push(id.to_string());
        let mut reload = || reload_log.borrow_mut().reloads += 1;
        let mut recover = || recover_log.borrow_mut().recovers += 1;
        dispatch_page_event(
            &PageEvent::Storage { key: Some(STORAGE_KEY_UNREAD.to_string()) },
            Some("s1"),
            true,
            &mut clear,
            &mut reload,
            &mut recover,
        );
        assert_eq!(log.borrow().reloads, 1);
        assert_eq!(log.borrow().cleared, vec!["s1".to_string()]);
        assert_eq!(log.borrow().recovers, 0);
        dispatch_page_event(
            &PageEvent::Storage { key: Some("other".to_string()) },
            Some("s1"),
            true,
            &mut clear,
            &mut reload,
            &mut recover,
        );
        assert_eq!(log.borrow().reloads, 1);
        dispatch_page_event(&PageEvent::Focus, Some("s1"), true, &mut clear, &mut reload, &mut recover);
        dispatch_page_event(&PageEvent::Online, Some("s1"), true, &mut clear, &mut reload, &mut recover);
        dispatch_page_event(&PageEvent::Pageshow, Some("s1"), true, &mut clear, &mut reload, &mut recover);
        assert_eq!(log.borrow().recovers, 3);
        dispatch_page_event(
            &PageEvent::VisibilityChange { visibility_state: Some("hidden".into()) },
            Some("s1"),
            true,
            &mut clear,
            &mut reload,
            &mut recover,
        );
        assert_eq!(log.borrow().recovers, 3);
        dispatch_page_event(
            &PageEvent::VisibilityChange { visibility_state: Some("visible".into()) },
            Some("s1"),
            true,
            &mut clear,
            &mut reload,
            &mut recover,
        );
        assert_eq!(log.borrow().recovers, 4);
        assert_eq!(log.borrow().cleared.len(), 2);
    }
}
