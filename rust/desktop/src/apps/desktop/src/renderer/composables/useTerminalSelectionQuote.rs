//! Port of `apps/desktop/src/renderer/composables/useTerminalSelectionQuote.ts`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use crate::packages::app_client::src::lib::quoteSelection::{
    selection_quote_enabled, SelectionActionPayload, SelectionQuoteAnchor,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useTerminalSelectionQuote.ts";
pub const TS_LINES: usize = 113;

pub type SelectionChangeListener = Box<dyn FnMut(bool) + 'static>;

pub trait XtermSelectionSource {
    fn get_selection(&self) -> String;
    fn has_selection(&self) -> bool;
    fn clear_selection(&mut self);
    /// Registers a selection-change listener and returns its disposer. The
    /// boolean passed to the listener is the source's `hasSelection()` value
    /// at the moment of the event.
    fn on_selection_change(&mut self, listener: SelectionChangeListener) -> Box<dyn FnOnce() + 'static>;
}

pub struct DesktopXtermSelectionSource {
    selection: String,
    listeners: std::rc::Rc<std::cell::RefCell<Vec<(u64, SelectionChangeListener)>>>,
    next_id: u64,
}

impl Default for DesktopXtermSelectionSource {
    fn default() -> Self {
        Self {
            selection: String::new(),
            listeners: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            next_id: 1,
        }
    }
}

impl DesktopXtermSelectionSource {
    pub fn set_selection(&mut self, text: impl Into<String>) {
        self.selection = text.into();
        let has = !self.selection.is_empty();
        for (_, listener) in self.listeners.borrow_mut().iter_mut() {
            listener(has);
        }
    }
}

impl XtermSelectionSource for DesktopXtermSelectionSource {
    fn get_selection(&self) -> String { self.selection.clone() }
    fn has_selection(&self) -> bool { !self.selection.is_empty() }
    fn clear_selection(&mut self) { self.set_selection(""); }
    fn on_selection_change(&mut self, listener: SelectionChangeListener) -> Box<dyn FnOnce() + 'static> {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.borrow_mut().push((id, listener));
        let listeners = self.listeners.clone();
        Box::new(move || {
            listeners.borrow_mut().retain(|(existing, _)| *existing != id);
        })
    }
}

pub struct TerminalSelectionQuoteOptions {
    pub on_action: Box<dyn FnMut(SelectionActionPayload) + 'static>,
}

struct Inner {
    anchor: Option<SelectionQuoteAnchor>,
    term: Option<Box<dyn XtermSelectionSource>>,
    dispose_selection: Option<Box<dyn FnOnce()>>,
    dismissed: bool,
    pointer_down: bool,
    pending_refreshes: VecDeque<(f64, f64)>,
}

fn read_quote(inner: &Inner) -> Option<String> {
    let term = inner.term.as_ref()?;
    if !term.has_selection() {
        return None;
    }
    let raw = term.get_selection();
    let quote = raw.trim_start_matches('\n').trim_end_matches('\n').to_string();
    if quote.trim().is_empty() {
        None
    } else {
        Some(quote)
    }
}

fn refresh(inner: &mut Inner, x: f64, y: f64) {
    if !selection_quote_enabled() {
        return;
    }
    // `setTimeout(..., 0)`: queued work runs on the next timer turn.
    inner.pending_refreshes.push_back((x, y));
}

impl Inner {
    fn flush_one(&mut self, x: f64, y: f64) {
        let quote = if self.dismissed { None } else { read_quote(self) };
        self.anchor = quote.map(|quote| SelectionQuoteAnchor {
            x,
            y,
            bottom: y,
            px: x,
            py: y,
            quote,
        });
    }
}

pub struct TerminalSelectionQuote {
    inner: Rc<RefCell<Inner>>,
    on_action: Box<dyn FnMut(SelectionActionPayload) + 'static>,
}

impl TerminalSelectionQuote {
    pub fn anchor(&self) -> Option<SelectionQuoteAnchor> {
        self.inner.borrow().anchor.clone()
    }

    pub fn has_pending_refresh(&self) -> bool {
        !self.inner.borrow().pending_refreshes.is_empty()
    }

    pub fn flush_timers(&self) {
        loop {
            let next = self.inner.borrow_mut().pending_refreshes.pop_front();
            let Some((x, y)) = next else { break; };
            let mut inner = self.inner.borrow_mut();
            inner.flush_one(x, y);
        }
    }

    fn detach_inner(inner: &Rc<RefCell<Inner>>) {
        let disposer = inner.borrow_mut().dispose_selection.take();
        if let Some(dispose) = disposer {
            dispose();
        }
        let mut inner = inner.borrow_mut();
        inner.term = None;
        inner.anchor = None;
        inner.dismissed = false;
        inner.pointer_down = false;
    }

    pub fn attach(&mut self, next: Box<dyn XtermSelectionSource>) {
        Self::detach_inner(&self.inner);
        let weak: Weak<RefCell<Inner>> = Rc::downgrade(&self.inner);
        let listener: SelectionChangeListener = Box::new(move |has_selection: bool| {
            if let Some(inner) = weak.upgrade() {
                let mut inner = inner.borrow_mut();
                inner.dismissed = false;
                if !has_selection {
                    inner.anchor = None;
                }
            }
        });
        let mut next = next;
        let dispose = next.on_selection_change(listener);
        let mut inner = self.inner.borrow_mut();
        inner.term = Some(next);
        inner.dispose_selection = Some(dispose);
    }

    pub fn detach(&mut self) {
        Self::detach_inner(&self.inner);
    }

    pub fn dismiss(&mut self) {
        let mut inner = self.inner.borrow_mut();
        inner.anchor = None;
        inner.dismissed = true;
    }

    pub fn on_host_pointerdown(&mut self) {
        self.inner.borrow_mut().pointer_down = true;
    }

    pub fn on_host_mouseup(&mut self, button: i64, client_x: f64, client_y: f64) {
        if button != 0 {
            return;
        }
        refresh(&mut self.inner.borrow_mut(), client_x, client_y);
    }

    /// The document-level pointerup/pointercancel handler installed by
    /// `attach`.
    pub fn on_document_pointer_up(&mut self, button: i64, client_x: f64, client_y: f64) {
        let mut inner = self.inner.borrow_mut();
        if !inner.pointer_down {
            return;
        }
        inner.pointer_down = false;
        if button != 0 {
            return;
        }
        refresh(&mut inner, client_x, client_y);
    }

    pub fn on_bubble_close(&mut self) {
        self.dismiss();
    }

    pub fn on_bubble_action(&mut self, payload: SelectionActionPayload) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.anchor = None;
            if let Some(term) = inner.term.as_mut() {
                term.clear_selection();
            }
        }
        (self.on_action)(payload);
    }

    // TS interface spellings.
    pub fn attachSource(&mut self, next: Box<dyn XtermSelectionSource>) { self.attach(next); }
    pub fn onHostPointerdown(&mut self) { self.on_host_pointerdown(); }
    pub fn onHostMouseup(&mut self, button: i64, x: f64, y: f64) { self.on_host_mouseup(button, x, y); }
    pub fn onBubbleClose(&mut self) { self.on_bubble_close(); }
    pub fn onBubbleAction(&mut self, payload: SelectionActionPayload) { self.on_bubble_action(payload); }
}

pub fn use_terminal_selection_quote(options: TerminalSelectionQuoteOptions) -> TerminalSelectionQuote {
    TerminalSelectionQuote {
        inner: Rc::new(RefCell::new(Inner {
            anchor: None,
            term: None,
            dispose_selection: None,
            dismissed: false,
            pointer_down: false,
            pending_refreshes: VecDeque::new(),
        })),
        on_action: options.on_action,
    }
}

pub fn useTerminalSelectionQuote(options: TerminalSelectionQuoteOptions) -> TerminalSelectionQuote {
    use_terminal_selection_quote(options)
}

fn on_doc_pointer_up(pointer_down: &mut bool, button: i64, x: f64, y: f64) -> Option<(f64, f64)> {
    if !*pointer_down {
        return None;
    }
    *pointer_down = false;
    if button != 0 {
        return None;
    }
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::model::quote_blocks::set_selection_quote_enabled_for_tests;
    use std::cell::Cell;

    fn selection_quote_test_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    struct FakeShared {
        selection: String,
        has_selection: bool,
        cleared: usize,
        disposed: bool,
        listener: Option<SelectionChangeListener>,
        subscribes: usize,
    }

    #[derive(Clone)]
    struct FakeSource(Rc<RefCell<FakeShared>>);

    impl FakeSource {
        fn new() -> Self {
            Self(Rc::new(RefCell::new(FakeShared {
                selection: String::new(),
                has_selection: false,
                cleared: 0,
                disposed: false,
                listener: None,
                subscribes: 0,
            })))
        }
        fn set_selection(&self, value: &str) {
            let mut shared = self.0.borrow_mut();
            shared.selection = value.to_string();
            shared.has_selection = !value.is_empty();
        }
        fn fire(&self, has_selection: bool) {
            let mut listener = self.0.borrow_mut().listener.take();
            if let Some(callback) = listener.as_mut() {
                callback(has_selection);
            }
            self.0.borrow_mut().listener = listener;
        }
    }

    impl XtermSelectionSource for FakeSource {
        fn get_selection(&self) -> String {
            self.0.borrow().selection.clone()
        }
        fn has_selection(&self) -> bool {
            self.0.borrow().has_selection
        }
        fn clear_selection(&mut self) {
            self.0.borrow_mut().cleared += 1;
            self.set_selection("");
        }
        fn on_selection_change(&mut self, listener: SelectionChangeListener) -> Box<dyn FnOnce() + 'static> {
            let shared = self.0.clone();
            {
                let mut value = shared.borrow_mut();
                value.listener = Some(listener);
                value.subscribes += 1;
            }
            Box::new(move || {
                let mut value = shared.borrow_mut();
                value.disposed = true;
                value.listener = None;
            })
        }
    }

    fn actions_log() -> Rc<RefCell<Vec<SelectionActionPayload>>> {
        Rc::new(RefCell::new(vec![]))
    }

    fn payload() -> SelectionActionPayload {
        SelectionActionPayload {
            action: "quote".into(),
            quote: "q".into(),
            comment: "c".into(),
        }
    }

    #[core::prelude::v1::test]
    fn refresh_strips_newlines_and_positions_anchor() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(true);
        let log = actions_log();
        let sink = log.clone();
        let mut quote = useTerminalSelectionQuote(TerminalSelectionQuoteOptions {
            on_action: Box::new(move |p| sink.borrow_mut().push(p)),
        });
        let source = FakeSource::new();
        source.set_selection("\n\nhello\nworld\n\n");
        quote.attach(Box::new(source.clone()));
        quote.on_host_mouseup(2, 10.0, 20.0);
        assert!(!quote.has_pending_refresh());
        quote.on_host_mouseup(0, 10.0, 20.0);
        assert!(quote.has_pending_refresh());
        assert!(quote.anchor().is_none());
        quote.flush_timers();
        let anchor = quote.anchor().unwrap();
        assert_eq!(anchor.quote, "hello\nworld");
        assert_eq!((anchor.x, anchor.y, anchor.px, anchor.py, anchor.bottom), (10.0, 20.0, 10.0, 20.0, 20.0));
        assert!(!quote.has_pending_refresh());
    }

    #[core::prelude::v1::test]
    fn whitespace_only_selection_does_not_open_anchor() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(true);
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(|_| {}),
        });
        let source = FakeSource::new();
        source.set_selection(" \n\t \n");
        quote.attach(Box::new(source));
        quote.on_host_mouseup(0, 1.0, 2.0);
        quote.flush_timers();
        assert!(quote.anchor().is_none());
    }

    #[core::prelude::v1::test]
    fn disabled_feature_never_schedules_refresh() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(false);
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(|_| {}),
        });
        let source = FakeSource::new();
        source.set_selection("selected");
        quote.attach(Box::new(source));
        quote.on_host_mouseup(0, 1.0, 2.0);
        quote.on_host_pointerdown();
        quote.on_document_pointer_up(0, 3.0, 4.0);
        assert!(!quote.has_pending_refresh());
        assert!(quote.anchor().is_none());
        set_selection_quote_enabled_for_tests(true);
    }

    #[core::prelude::v1::test]
    fn dismiss_blocks_until_selection_changes_and_document_pointerdown_gate() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(true);
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(|_| {}),
        });
        let source = FakeSource::new();
        source.set_selection("abc");
        quote.attach(Box::new(source.clone()));
        quote.on_host_pointerdown();
        quote.on_document_pointer_up(0, 5.0, 6.0);
        quote.flush_timers();
        assert_eq!(quote.anchor().unwrap().quote, "abc");

        quote.on_bubble_close();
        assert!(quote.anchor().is_none());
        quote.on_host_mouseup(0, 5.0, 6.0);
        quote.flush_timers();
        assert!(quote.anchor().is_none());

        // Selection change resets dismissed; a source with no selection clears anchor.
        source.fire(true);
        quote.on_host_mouseup(0, 7.0, 8.0);
        quote.flush_timers();
        assert!(quote.anchor().is_some());
        source.fire(false);
        assert!(quote.anchor().is_none());

        // Document handler ignores events when host pointerdown was not seen.
        quote.on_document_pointer_up(0, 1.0, 1.0);
        assert!(!quote.has_pending_refresh());
        // Non-left document up consumes pointer_down and does not refresh.
        quote.on_host_pointerdown();
        quote.on_document_pointer_up(1, 1.0, 1.0);
        assert!(!quote.has_pending_refresh());
        // pointer_down was reset by the non-left up.
        quote.on_document_pointer_up(0, 1.0, 1.0);
        assert!(!quote.has_pending_refresh());
    }

    #[core::prelude::v1::test]
    fn attach_replaces_previous_source_and_detach_resets_state() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(true);
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(|_| {}),
        });
        let first = FakeSource::new();
        first.set_selection("one");
        quote.attach(Box::new(first.clone()));
        quote.on_host_mouseup(0, 1.0, 1.0);
        quote.flush_timers();
        assert_eq!(quote.anchor().unwrap().quote, "one");
        quote.on_host_pointerdown();

        let second = FakeSource::new();
        second.set_selection("two");
        quote.attach(Box::new(second.clone()));
        assert!(first.0.borrow().disposed);
        assert!(quote.anchor().is_none());
        assert_eq!(second.0.borrow().subscribes, 1);
        quote.on_host_mouseup(0, 2.0, 2.0);
        quote.flush_timers();
        assert_eq!(quote.anchor().unwrap().quote, "two");

        quote.on_host_pointerdown();
        quote.detach();
        assert!(second.0.borrow().disposed);
        assert!(quote.anchor().is_none());
        // detach resets pointerDown.
        quote.on_document_pointer_up(0, 3.0, 3.0);
        assert!(!quote.has_pending_refresh());
    }

    #[core::prelude::v1::test]
    fn bubble_action_clears_selection_and_forwards_payload() {
        let _guard = selection_quote_test_guard();
        let log = actions_log();
        let sink = log.clone();
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(move |p| sink.borrow_mut().push(p)),
        });
        let source = FakeSource::new();
        source.set_selection("q");
        quote.attach(Box::new(source.clone()));
        quote.on_host_mouseup(0, 1.0, 2.0);
        quote.flush_timers();
        assert!(quote.anchor().is_some());
        let action = payload();
        quote.on_bubble_action(action.clone());
        assert!(quote.anchor().is_none());
        assert_eq!(source.0.borrow().cleared, 1);
        assert!(!source.0.borrow().has_selection);
        assert_eq!(*log.borrow(), vec![action]);
    }

    #[core::prelude::v1::test]
    fn timer_reads_state_at_fire_time_and_multiple_queued_runs_in_order() {
        let _guard = selection_quote_test_guard();
        set_selection_quote_enabled_for_tests(true);
        let mut quote = use_terminal_selection_quote(TerminalSelectionQuoteOptions {
            on_action: Box::new(|_| {}),
        });
        let source = FakeSource::new();
        source.set_selection("first");
        quote.attach(Box::new(source.clone()));
        quote.on_host_mouseup(0, 1.0, 1.0);
        source.set_selection("second");
        quote.on_host_mouseup(0, 2.0, 2.0);
        quote.flush_timers();
        let anchor = quote.anchor().unwrap();
        assert_eq!(anchor.quote, "second");
        assert_eq!((anchor.x, anchor.y), (2.0, 2.0));
        let _ = Cell::new(0);
    }
}
