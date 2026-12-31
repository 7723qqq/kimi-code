//! Port of `packages/app-client/src/composables/useSelectionQuoteBubble.ts`.
//!
//! The TS composable wires DOM selection events to the quote bubble. Rust keeps
//! the portable state machine: dismissal, the debounced selection-change path,
//! carry-over of pointer coordinates and the keyboard flag, behind injectable
//! selection/anchor lookups.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::quoteSelection::{
    selection_quote_enabled, SelectionActionPayload, SelectionQuoteAnchor,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSelectionQuoteBubble.ts";
pub const TS_LINES: usize = 128;

pub const TS_FUNCTIONS: &[&str] = &["useSelectionQuoteBubble"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UseSelectionQuoteBubbleOptions", "interface"),
    ("SelectionQuoteBubble", "interface"),
    ("useSelectionQuoteBubble", "function"),
];

pub const SELECTION_CHANGE_DEBOUNCE_MS: u64 = 250;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UseSelectionQuoteBubbleOptions {
    pub containerSelector: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionQuoteBubble {
    pub selection_bubble: Option<SelectionQuoteAnchor>,
    pub selection_keyboard: bool,
    dismissed: bool,
    pointer_down: bool,
    quote_source: Option<String>,
    selection_change_armed: bool,
}

pub struct SelectionQuoteBubbleHost<'a> {
    /// Current anchor for the selection, or None when there is no usable selection.
    pub anchor: &'a dyn Fn() -> Option<SelectionQuoteAnchor>,
    /// True when the current selection is owned by the transcript root.
    pub owned_by_root: &'a dyn Fn() -> bool,
    pub pointer_down: &'a dyn Fn() -> bool,
    pub capture_source: &'a dyn Fn() -> Option<String>,
    pub focus_in_bubble: &'a dyn Fn() -> bool,
    pub active_in_bubble: &'a dyn Fn() -> bool,
}

impl SelectionQuoteBubble {
    pub fn new() -> Self {
        Self::default()
    }

    /// TS `refreshSelectionBubble` run immediately (the setTimeout(0) is the
    /// caller's tick): keeps the previous pointer coordinates when the anchor is
    /// unchanged, otherwise adopts the fresh anchor.
    pub fn refresh(&mut self, host: &SelectionQuoteBubbleHost<'_>, pointer: Option<(f64, f64)>) {
        if !selection_quote_enabled() {
            return;
        }
        let anchor = if self.dismissed { None } else { (host.anchor)() };
        if let Some(mut anchor) = anchor {
            let carry = match &self.selection_bubble {
                Some(prev)
                    if prev.quote == anchor.quote && prev.x == anchor.x && prev.y == anchor.y && prev.bottom == anchor.bottom =>
                {
                    Some((prev.px, prev.py))
                }
                _ => None,
            };
            let px = pointer.map(|(x, _)| x).or(carry.map(|(x, _)| x));
            let py = pointer.map(|(_, y)| y).or(carry.map(|(_, y)| y));
            if let (Some(px), Some(py)) = (px, py) {
                anchor.px = px;
                anchor.py = py;
            }
            self.selection_bubble = Some(anchor);
            self.quote_source = (host.capture_source)();
        } else {
            self.selection_bubble = None;
            self.quote_source = None;
        }
    }

    pub fn on_mouseup(&mut self, host: &SelectionQuoteBubbleHost<'_>, pointer: Option<(f64, f64)>) {
        self.selection_keyboard = false;
        self.refresh(host, pointer);
    }

    pub fn on_pointerdown(&mut self) {
        self.pointer_down = true;
        self.selection_keyboard = false;
    }

    pub fn on_doc_pointerup(&mut self, host: &SelectionQuoteBubbleHost<'_>, button: i64) {
        if !self.pointer_down {
            return;
        }
        self.pointer_down = false;
        if button != 0 {
            return;
        }
        self.refresh(host, None);
    }

    pub fn on_doc_keyup(&mut self, host: &SelectionQuoteBubbleHost<'_>, key: &str) {
        if key == "Escape" {
            return;
        }
        if (host.active_in_bubble)() {
            return;
        }
        self.selection_keyboard = true;
        self.refresh(host, None);
    }

    /// First half of `onDocSelectionChange`: the 250ms debounce is armed.
    pub fn on_selection_change_armed(&mut self) {
        self.dismissed = false;
        self.selection_change_armed = true;
    }

    /// The debounce firing: clear the timer slot and decide whether to refresh.
    pub fn on_selection_change_fired(&mut self, host: &SelectionQuoteBubbleHost<'_>) {
        self.selection_change_armed = false;
        if (host.focus_in_bubble)() {
            return;
        }
        if (host.pointer_down)() {
            return;
        }
        self.refresh(host, None);
    }

    pub fn on_selection_change_fired_with_selection(
        &mut self,
        host: &SelectionQuoteBubbleHost<'_>,
        collapsed: bool,
    ) {
        self.selection_change_armed = false;
        if (host.focus_in_bubble)() {
            return;
        }
        if !collapsed && !(host.owned_by_root)() {
            self.selection_bubble = None;
            return;
        }
        if (host.pointer_down)() {
            return;
        }
        self.refresh(host, None);
    }

    pub fn on_bubble_close(&mut self) {
        self.selection_bubble = None;
        self.dismissed = true;
        self.selection_change_armed = false;
    }

    pub fn on_bubble_action(&mut self, payload: SelectionActionPayload) -> (SelectionActionPayload, Option<String>) {
        self.selection_bubble = None;
        let source = self.quote_source.take();
        (payload, source)
    }

    pub fn quote_source(&self) -> Option<&str> {
        self.quote_source.as_deref()
    }

    pub fn dismissed(&self) -> bool {
        self.dismissed
    }

    pub fn pointer_down(&self) -> bool {
        self.pointer_down
    }

    pub fn clear_selection_change_timer(&mut self) {
        self.selection_change_armed = false;
    }

    pub fn on_doc_selection_change(&mut self) {
        self.on_selection_change_armed();
    }

    pub fn refresh_selection_bubble(
        &mut self,
        host: &SelectionQuoteBubbleHost<'_>,
        pointer: Option<(f64, f64)>,
    ) {
        self.refresh(host, pointer);
    }
}

pub fn use_selection_quote_bubble() -> SelectionQuoteBubble {
    SelectionQuoteBubble::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env {
        anchor: std::cell::RefCell<Option<SelectionQuoteAnchor>>,
        owned: std::cell::Cell<bool>,
        pointer: std::cell::Cell<bool>,
        focus: std::cell::Cell<bool>,
        active: std::cell::Cell<bool>,
        source: std::cell::RefCell<Option<String>>,
    }

    impl Env {
        fn new() -> Self {
            Self {
                anchor: std::cell::RefCell::new(None),
                owned: std::cell::Cell::new(true),
                pointer: std::cell::Cell::new(false),
                focus: std::cell::Cell::new(false),
                active: std::cell::Cell::new(false),
                source: std::cell::RefCell::new(None),
            }
        }

        fn with(&self, f: impl FnOnce(&SelectionQuoteBubbleHost<'_>)) {
            let anchor = || self.anchor.borrow().clone();
            let owned = || self.owned.get();
            let pointer = || self.pointer.get();
            let source = || self.source.borrow().clone();
            let focus = || self.focus.get();
            let active = || self.active.get();
            let host = SelectionQuoteBubbleHost {
                anchor: &anchor,
                owned_by_root: &owned,
                pointer_down: &pointer,
                capture_source: &source,
                focus_in_bubble: &focus,
                active_in_bubble: &active,
            };
            f(&host);
        }
    }

    fn anchor(quote: &str, x: f64) -> SelectionQuoteAnchor {
        SelectionQuoteAnchor { x, y: 10.0, bottom: 30.0, quote: quote.to_string(), px: 0.0, py: 0.0 }
    }

    #[core::prelude::v1::test]
    fn refreshes_carries_pointer_and_captures_source() {
        let env = Env::new();
        let mut bubble = SelectionQuoteBubble::new();
        *env.anchor.borrow_mut() = Some(anchor("hello", 5.0));
        *env.source.borrow_mut() = Some("file.rs".into());
        env.with(|host| bubble.on_mouseup(host, Some((100.0, 200.0))));
        let first = bubble.selection_bubble.clone().unwrap();
        assert_eq!((first.px, first.py), (100.0, 200.0));
        assert_eq!(bubble.quote_source(), Some("file.rs"));
        assert!(!bubble.selection_keyboard);

        // Same anchor, no pointer: keep the previous pointer coordinates.
        env.with(|host| bubble.refresh(host, None));
        let carried = bubble.selection_bubble.clone().unwrap();
        assert_eq!((carried.px, carried.py), (100.0, 200.0));

        // Different anchor: no carry.
        *env.anchor.borrow_mut() = Some(anchor("other", 6.0));
        env.with(|host| bubble.refresh(host, None));
        let fresh = bubble.selection_bubble.clone().unwrap();
        assert_eq!((fresh.px, fresh.py), (0.0, 0.0));

        *env.anchor.borrow_mut() = None;
        env.with(|host| bubble.refresh(host, None));
        assert!(bubble.selection_bubble.is_none());
        assert!(bubble.quote_source().is_none());
    }

    #[core::prelude::v1::test]
    fn dismiss_and_action_lifecycle() {
        let env = Env::new();
        let mut bubble = SelectionQuoteBubble::new();
        *env.anchor.borrow_mut() = Some(anchor("q", 1.0));
        *env.source.borrow_mut() = Some("src".into());
        env.with(|host| bubble.refresh(host, None));
        bubble.on_bubble_close();
        assert!(bubble.dismissed());
        assert!(bubble.selection_bubble.is_none());
        // Dismissed selections clear the bubble until a new selection arms it.
        env.with(|host| bubble.refresh(host, None));
        assert!(bubble.selection_bubble.is_none());
        bubble.on_selection_change_armed();
        assert!(!bubble.dismissed());
        *env.source.borrow_mut() = Some("src2".into());
        env.with(|host| bubble.refresh(host, None));

        let payload = SelectionActionPayload { action: "quote".into(), quote: "q".into(), comment: String::new() };
        let (out, source) = bubble.on_bubble_action(payload.clone());
        assert_eq!(out, payload);
        assert_eq!(source.as_deref(), Some("src2"));
        assert!(bubble.quote_source().is_none());
        assert!(bubble.selection_bubble.is_none());
    }

    #[core::prelude::v1::test]
    fn debounce_and_pointer_gates() {
        let env = Env::new();
        let mut bubble = SelectionQuoteBubble::new();
        *env.anchor.borrow_mut() = Some(anchor("q", 1.0));
        env.focus.set(true);
        bubble.on_selection_change_armed();
        env.with(|host| bubble.on_selection_change_fired(host));
        assert!(bubble.selection_bubble.is_none(), "focus inside the bubble skips refresh");
        env.focus.set(false);
        env.pointer.set(true);
        bubble.on_selection_change_armed();
        env.with(|host| bubble.on_selection_change_fired(host));
        assert!(bubble.selection_bubble.is_none(), "pointer down skips refresh");

        env.pointer.set(false);
        bubble.on_selection_change_armed();
        env.with(|host| bubble.on_selection_change_fired_with_selection(host, false));
        assert!(bubble.selection_bubble.is_some());

        // Selection outside the root clears the bubble.
        env.owned.set(false);
        bubble.on_selection_change_armed();
        env.with(|host| bubble.on_selection_change_fired_with_selection(host, false));
        assert!(bubble.selection_bubble.is_none());

        // Collapsed selections keep the existing bubble.
        env.owned.set(true);
        env.with(|host| bubble.refresh(host, None));
        bubble.on_selection_change_armed();
        env.with(|host| bubble.on_selection_change_fired_with_selection(host, true));
        assert!(bubble.selection_bubble.is_some());
    }

    #[core::prelude::v1::test]
    fn pointer_and_keyboard_paths() {
        let env = Env::new();
        let mut bubble = SelectionQuoteBubble::new();
        *env.anchor.borrow_mut() = Some(anchor("q", 1.0));
        bubble.on_pointerdown();
        assert!(bubble.pointer_down());
        env.with(|host| bubble.on_doc_pointerup(host, 2));
        assert!(!bubble.pointer_down());
        bubble.on_pointerdown();
        env.with(|host| bubble.on_doc_pointerup(host, 0));
        assert!(bubble.selection_bubble.is_some());

        bubble.on_mouseup(&host_with_flags(false, false), None);
        bubble.on_doc_keyup(&host_with_flags(false, true), "ArrowLeft");
        assert!(!bubble.selection_keyboard);
        bubble.on_doc_keyup(&host_with_flags(false, false), "ArrowLeft");
        assert!(bubble.selection_keyboard);
        bubble.selection_keyboard = false;
        bubble.on_doc_keyup(&host_with_flags(false, false), "Escape");
        assert!(!bubble.selection_keyboard);
    }

    fn host_with_flags(pointer_down: bool, active_in_bubble: bool) -> SelectionQuoteBubbleHost<'static> {
        static ANCHOR: fn() -> Option<SelectionQuoteAnchor> = || None;
        static TRUE: fn() -> bool = || true;
        static FALSE: fn() -> bool = || false;
        static NO_SOURCE: fn() -> Option<String> = || None;
        static POINTER_ON: fn() -> bool = || true;
        static ACTIVE_ON: fn() -> bool = || true;
        SelectionQuoteBubbleHost {
            anchor: &ANCHOR,
            owned_by_root: &TRUE,
            pointer_down: if pointer_down { &POINTER_ON } else { &FALSE },
            capture_source: &NO_SOURCE,
            focus_in_bubble: &FALSE,
            active_in_bubble: if active_in_bubble { &ACTIVE_ON } else { &FALSE },
        }
    }
}
