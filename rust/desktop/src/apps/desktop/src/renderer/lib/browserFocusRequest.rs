//! Port of `apps/desktop/src/renderer/lib/browserFocusRequest.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::cell::Cell;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserFocusRequest.ts";
pub const TS_LINES: usize = 30;

pub const TS_FUNCTIONS: &[&str] = &["createBrowserFocusRequest"];

pub trait FocusDocument {
    fn has_focus(&self) -> bool;
    fn add_listener(&mut self, event: &str);
    fn remove_listener(&mut self, event: &str);
}

pub struct BrowserFocusRequest {
    allow_inactive_document: bool,
    pending: Option<u64>,
    next_id: u64,
    cancelled: Cell<bool>,
}

impl BrowserFocusRequest {
    pub fn new(allow_inactive_document: bool) -> Self {
        Self {
            allow_inactive_document,
            pending: None,
            next_id: 1,
            cancelled: Cell::new(false),
        }
    }

    pub fn cancel(&mut self, doc: &mut dyn FocusDocument) -> bool {
        if self.pending.take().is_none() {
            return false;
        }
        self.cancelled.set(true);
        Self::cleanup(doc);
        true
    }

    fn cleanup(doc: &mut dyn FocusDocument) {
        for ev in ["pointerdown", "keydown", "visibilitychange", "blur"] {
            doc.remove_listener(ev);
        }
    }

    pub fn run(
        &mut self,
        doc: &mut dyn FocusDocument,
        prepare: impl FnOnce() -> Result<(), String>,
        focus: impl FnOnce(),
        available: impl Fn() -> bool,
    ) -> Result<bool, String> {
        if self.pending.take().is_some() {
            self.cancelled.set(true);
            Self::cleanup(doc);
        }
        if !available() {
            return Ok(false);
        }
        self.cancelled.set(false);
        let id = self.next_id;
        self.next_id += 1;
        self.pending = Some(id);
        for ev in ["pointerdown", "keydown", "visibilitychange", "blur"] {
            doc.add_listener(ev);
        }
        let result = prepare();
        let focused = match result {
            Ok(()) => {
                let should_focus = !self.cancelled.get()
                    && available()
                    && (self.allow_inactive_document || doc.has_focus());
                if should_focus {
                    focus();
                }
                true
            }
            Err(err) => return {
                Self::finish_pending(self, doc, id);
                Err(err)
            },
        };
        Self::finish_pending(self, doc, id);
        Ok(focused)
    }

    fn finish_pending(&mut self, doc: &mut dyn FocusDocument, id: u64) {
        if self.pending == Some(id) {
            self.pending = None;
            Self::cleanup(doc);
        }
    }
}

pub fn create_browser_focus_request(allow_inactive_document: bool) -> BrowserFocusRequest {
    BrowserFocusRequest::new(allow_inactive_document)
}

#[cfg(test)]
mod tests {
    use super::{BrowserFocusRequest, FocusDocument};

    #[derive(Default)]
    struct Doc {
        focused: bool,
        listeners: Vec<String>,
        focus_calls: usize,
    }
    impl FocusDocument for Doc {
        fn has_focus(&self) -> bool { self.focused }
        fn add_listener(&mut self, e: &str) { self.listeners.push(format!("+{e}")); }
        fn remove_listener(&mut self, e: &str) { self.listeners.push(format!("-{e}")); }
    }

    #[test]
    fn focuses_after_prepare_when_available_and_focused() {
        let mut doc = Doc { focused: true, ..Default::default() };
        let mut req = BrowserFocusRequest::new(false);
        let mut calls = 0;
        let ok = req
            .run(
                &mut doc,
                || Ok(()),
                || calls += 1,
                || true,
            )
            .unwrap();
        assert!(ok);
        assert_eq!(calls, 1);
        assert_eq!(doc.listeners.iter().filter(|l| l.starts_with('-')).count(), 4);
    }

    #[test]
    fn skips_focus_when_document_inactive() {
        let mut doc = Doc::default();
        let mut req = BrowserFocusRequest::new(false);
        let mut calls = 0;
        req.run(&mut doc, || Ok(()), || calls += 1, || true).unwrap();
        assert_eq!(calls, 0);
        assert!(!req.run(&mut doc, || Ok(()), || calls += 1, || false).unwrap());
    }
}