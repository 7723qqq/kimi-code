//! Port of `packages/app-core/src/lib/clipboard.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-core/src/lib/clipboard.ts";
pub const TS_LINES: usize = 56;

pub trait ClipboardBridge {
    fn write_clipboard_text(&self, text: &str) -> bool;
}

#[derive(Default)]
pub struct DesktopClipboardBridge {
    pub last_text: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl ClipboardBridge for DesktopClipboardBridge {
    fn write_clipboard_text(&self, text: &str) -> bool {
        if let Ok(mut slot) = self.last_text.lock() {
            *slot = Some(text.to_string());
            true
        } else {
            false
        }
    }
}

pub trait NavigatorClipboard {
    fn write_text(&self, text: &str) -> bool;
}

pub trait LegacyClipboard {
    fn exec_copy(&self, text: &str) -> bool;
}

/// Mirrors `copyTextToClipboard`: try the desktop bridge, then navigator.clipboard,
/// then the legacy execCommand path.
pub fn copy_text_to_clipboard(
    text: &str,
    bridge: Option<&dyn ClipboardBridge>,
    navigator: Option<&dyn NavigatorClipboard>,
    legacy: Option<&dyn LegacyClipboard>,
) -> bool {
    if let Some(b) = bridge {
        if b.write_clipboard_text(text) {
            return true;
        }
    }
    copy_in_page(text, navigator, legacy)
}

fn copy_in_page(text: &str, navigator: Option<&dyn NavigatorClipboard>, legacy: Option<&dyn LegacyClipboard>) -> bool {
    if let Some(clipboard) = navigator {
        if clipboard.write_text(text) {
            return true;
        }
    }
    legacy_copy(text, legacy)
}

fn legacy_copy(text: &str, legacy: Option<&dyn LegacyClipboard>) -> bool {
    match legacy {
        Some(l) => l.exec_copy(text),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge(bool);
    impl ClipboardBridge for Bridge {
        fn write_clipboard_text(&self, _: &str) -> bool { self.0 }
    }
    struct Nav(bool);
    impl NavigatorClipboard for Nav {
        fn write_text(&self, _: &str) -> bool { self.0 }
    }
    struct Legacy(bool);
    impl LegacyClipboard for Legacy {
        fn exec_copy(&self, _: &str) -> bool { self.0 }
    }

    #[core::prelude::v1::test]
    fn falls_back_in_order() {
        assert!(copy_text_to_clipboard("a", Some(&Bridge(true)), None, None));
        assert!(copy_text_to_clipboard("a", Some(&Bridge(false)), Some(&Nav(true)), None));
        assert!(copy_text_to_clipboard("a", Some(&Bridge(false)), Some(&Nav(false)), Some(&Legacy(true))));
        assert!(!copy_text_to_clipboard("a", Some(&Bridge(false)), Some(&Nav(false)), Some(&Legacy(false))));
        assert!(!copy_text_to_clipboard("a", None, None, None));
    }
}