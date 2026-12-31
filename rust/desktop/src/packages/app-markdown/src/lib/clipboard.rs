//! Port of packages/app-markdown/src/lib/clipboard.ts.
//!
//! Clipboard capability is injected: callers pass a primary writer (the
//! navigator.clipboard equivalent) and a legacy fallback writer (execCommand).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/clipboard.ts";

pub struct MarkdownClipboard<'a> {
    pub primary: Option<&'a mut dyn FnMut(&str) -> bool>,
    pub legacy: Option<&'a mut dyn FnMut(&str) -> bool>,
}

pub fn copy_text_to_clipboard(clipboard: &mut MarkdownClipboard<'_>, text: &str) -> bool {
    if let Some(primary) = clipboard.primary.as_deref_mut() {
        if primary(text) {
            return true;
        }
    }
    match clipboard.legacy.as_deref_mut() {
        Some(legacy) => legacy(text),
        None => false,
    }
}

/// Only acts when the primary clipboard is absent; non-string payloads are ignored.
pub fn copy_code_block_fallback(
    clipboard: &mut MarkdownClipboard<'_>,
    payload: Option<&str>,
) -> Option<bool> {
    let payload = payload?;
    if clipboard.primary.is_some() {
        return None;
    }
    Some(copy_text_to_clipboard(clipboard, payload))
}

fn legacy_copy(text: &str, clipboard: &mut dyn FnMut(&str) -> bool) -> bool {
    clipboard(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn prefers_primary_then_legacy() {
        use std::cell::RefCell;
        let calls = RefCell::new(Vec::new());
        let mut primary = |text: &str| {
            calls.borrow_mut().push(format!("p:{text}"));
            false
        };
        let mut legacy = |text: &str| {
            calls.borrow_mut().push(format!("l:{text}"));
            true
        };
        let mut cb = MarkdownClipboard {
            primary: Some(&mut primary),
            legacy: Some(&mut legacy),
        };
        assert!(copy_text_to_clipboard(&mut cb, "hi"));
        assert_eq!(*calls.borrow(), vec!["p:hi", "l:hi"]);
    }

    #[core::prelude::v1::test]
    fn fallback_skips_when_primary_exists_or_payload_not_string() {
        let mut primary = |_: &str| true;
        let mut cb = MarkdownClipboard {
            primary: Some(&mut primary),
            legacy: None,
        };
        assert_eq!(copy_code_block_fallback(&mut cb, Some("x")), None);
        let mut legacy = |_: &str| true;
        let mut cb = MarkdownClipboard {
            primary: None,
            legacy: Some(&mut legacy),
        };
        assert_eq!(copy_code_block_fallback(&mut cb, None), None);
        assert_eq!(copy_code_block_fallback(&mut cb, Some("x")), Some(true));
    }
}