//! Port of `apps/desktop/src/main/browser/browser-overlay-state.ts` (34 lines).
//!
//! Process-wide overlay state: the active overlay view identity, the
//! outside-pointer observation registry with its single handler, and the
//! annotation overlay refresh handler.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-overlay-state.ts";
pub const TS_LINES: usize = 34;

type Handler = Arc<dyn Fn() + Send + Sync>;

struct BrowserOverlayViewState {
    overlay_view: Option<u64>,
    outside_pointer_contents: HashSet<u64>,
    outside_pointer_handler: Option<Handler>,
    annotation_refresh_handler: Option<Handler>,
}

impl BrowserOverlayViewState {
    fn new() -> Self {
        Self {
            overlay_view: None,
            outside_pointer_contents: HashSet::new(),
            outside_pointer_handler: None,
            annotation_refresh_handler: None,
        }
    }
}

fn state() -> &'static Mutex<BrowserOverlayViewState> {
    static STATE: OnceLock<Mutex<BrowserOverlayViewState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BrowserOverlayViewState::new()))
}

/// `setBrowserOverlayView(view | null)`.
pub fn set_browser_overlay_view(view: Option<u64>) {
    state().lock().unwrap().overlay_view = view;
}

/// `isBrowserOverlayView(view)`.
pub fn is_browser_overlay_view(view: u64) -> bool {
    state().lock().unwrap().overlay_view == Some(view)
}

/// `onBrowserOverlayOutsidePointer(handler)`.
pub fn on_browser_overlay_outside_pointer(handler: impl Fn() + Send + Sync + 'static) {
    state().lock().unwrap().outside_pointer_handler = Some(Arc::new(handler));
}

/// `onBrowserAnnotationOverlayRefresh(handler)`.
pub fn on_browser_annotation_overlay_refresh(handler: impl Fn() + Send + Sync + 'static) {
    state().lock().unwrap().annotation_refresh_handler = Some(Arc::new(handler));
}

/// `observeBrowserOverlayOutsidePointer(contents, isUserSurface)`: returns
/// whether the host should attach the `before-mouse-event` listener (the TS
/// function attaches it once per contents).
pub fn observe_browser_overlay_outside_pointer(contents: u64) -> bool {
    state().lock().unwrap().outside_pointer_contents.insert(contents)
}

/// The `before-mouse-event` body: a `mouseDown` on a user surface invokes the
/// registered handler.
pub fn browser_overlay_outside_pointer_mouse(contents: u64, mouse_type: &str, is_user_surface: bool) {
    if mouse_type != "mouseDown" || !is_user_surface {
        return;
    }
    let handler = {
        let state = state().lock().unwrap();
        if !state.outside_pointer_contents.contains(&contents) {
            return;
        }
        state.outside_pointer_handler.clone()
    };
    if let Some(handler) = handler {
        handler();
    }
}

/// `requestBrowserAnnotationOverlayRefresh()`.
pub fn request_browser_annotation_overlay_refresh() {
    let handler = state().lock().unwrap().annotation_refresh_handler.clone();
    if let Some(handler) = handler {
        handler();
    }
}

#[cfg(test)]
pub fn reset_browser_overlay_state_for_test() {
    let mut state = state().lock().unwrap();
    *state = BrowserOverlayViewState::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[core::prelude::v1::test]
    fn tracks_the_active_overlay_view_identity() {
        reset_browser_overlay_state_for_test();
        assert!(!is_browser_overlay_view(7));
        set_browser_overlay_view(Some(7));
        assert!(is_browser_overlay_view(7));
        assert!(!is_browser_overlay_view(8));
        set_browser_overlay_view(None);
        assert!(!is_browser_overlay_view(7));
    }

    #[core::prelude::v1::test]
    fn observes_outside_mousedown_once_per_contents_and_respects_the_gate() {
        reset_browser_overlay_state_for_test();
        let calls = Arc::new(AtomicUsize::new(0));
        let handler_calls = calls.clone();
        on_browser_overlay_outside_pointer(move || {
            handler_calls.fetch_add(1, Ordering::SeqCst);
        });

        assert!(observe_browser_overlay_outside_pointer(1));
        assert!(!observe_browser_overlay_outside_pointer(1));

        browser_overlay_outside_pointer_mouse(1, "mouseMove", true);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        browser_overlay_outside_pointer_mouse(1, "mouseDown", false);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        browser_overlay_outside_pointer_mouse(1, "mouseDown", true);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        browser_overlay_outside_pointer_mouse(2, "mouseDown", true);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[core::prelude::v1::test]
    fn dispatches_annotation_overlay_refresh_requests() {
        reset_browser_overlay_state_for_test();
        request_browser_annotation_overlay_refresh();
        let calls = Arc::new(AtomicUsize::new(0));
        let handler_calls = calls.clone();
        on_browser_annotation_overlay_refresh(move || {
            handler_calls.fetch_add(1, Ordering::SeqCst);
        });
        request_browser_annotation_overlay_refresh();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
