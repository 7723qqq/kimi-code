//! Port of `packages/app-components/src/dialogs/pastedTextDialog.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/pastedTextDialog.ts";
pub const TS_LINES: usize = 25;

pub struct PastedTextDialogState {
    pub text: String,
    pub save: Option<Box<dyn Fn(&str) + Send>>,
}

fn dialog_state() -> &'static Mutex<Option<PastedTextDialogState>> {
    static STATE: OnceLock<Mutex<Option<PastedTextDialogState>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

pub fn open_pasted_text_dialog(text: &str, save: Option<Box<dyn Fn(&str) + Send>>) {
    *dialog_state().lock().unwrap() = Some(PastedTextDialogState { text: text.to_string(), save });
}

pub fn close_pasted_text_dialog() {
    *dialog_state().lock().unwrap() = None;
}

pub fn pasted_text_dialog_text() -> Option<String> {
    dialog_state().lock().unwrap().as_ref().map(|s| s.text.clone())
}

fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn format_pasted_text_stats(
    line_count: u64,
    char_count: u64,
    locale: &str,
    t: &impl Fn(&str, &str, u64) -> String,
) -> String {
    let _ = locale;
    let a = t("composer.pastedTextLines", &group_thousands(line_count), line_count);
    let b = t("composer.pastedTextChars", &group_thousands(char_count), char_count);
    format!("{a} · {b}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn opens_and_closes_state() {
        close_pasted_text_dialog();
        assert!(pasted_text_dialog_text().is_none());
        open_pasted_text_dialog("hello", Some(Box::new(|_| {})));
        assert_eq!(pasted_text_dialog_text().as_deref(), Some("hello"));
        close_pasted_text_dialog();
        assert!(pasted_text_dialog_text().is_none());
    }

    #[core::prelude::v1::test]
    fn formats_stats() {
        let t = |key: &str, n: &str, _: u64| format!("{key}={n}");
        assert_eq!(format_pasted_text_stats(1234, 5678901, "en", &t), "composer.pastedTextLines=1,234 · composer.pastedTextChars=5,678,901");
    }
}