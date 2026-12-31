//! Port of `packages/app-components/src/dialogs/pastedTextDialog.ts` and `PastedTextDialog.vue`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/pastedTextDialog.ts";
pub const VUE_SOURCE: &str = "packages/app-components/src/dialogs/PastedTextDialog.vue";
pub const TS_LINES: usize = 25;
pub const VUE_LINES: usize = 121;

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

pub fn pasted_text_dialog_dirty(original: Option<&str>, draft: &str, editable: bool) -> bool {
    editable && original.is_some_and(|orig| orig != draft)
}

pub fn pasted_text_dialog_el(
    description: &str,
    draft: &str,
    editable: bool,
    copied: bool,
    dirty: bool,
    locale: Locale,
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
    let dialog = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.text_strong)
                        .child(t(locale, "composer.pastedTextTitle").to_string()),
                )
                .child(div().text_size(px(12.)).text_color(th.muted).child(description.to_string())),
        )
        .child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(if editable { th.line_strong } else { th.line })
                .bg(th.sunken)
                .p(px(10.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(draft.to_string()),
        );
    let mut foot = div().flex().flex_row().items_center().justify_end().gap(px(8.));
    if footer_actions.is_empty() {
        foot = foot
            .child(
                div()
                    .rounded(px(6.))
                    .bg(th.hover)
                    .px(px(10.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(
                        t(
                            locale,
                            if copied { "composer.pastedTextCopied" } else { "common.copy" },
                        )
                        .to_string(),
                    ),
            )
            .child(
                div()
                    .rounded(px(6.))
                    .bg(th.accent)
                    .px(px(10.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .text_color(th.text_strong)
                    .child(
                        t(
                            locale,
                            if dirty { "composer.pastedTextSave" } else { "common.close" },
                        )
                        .to_string(),
                    ),
            );
    } else {
        for act in footer_actions {
            foot = foot.child(act);
        }
    }
    dialog.child(foot)
}

pub fn use_pasted_text_stats(line_count: usize, char_count: usize) -> String {
    format!("{line_count} lines · {char_count} chars")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_dirty_state_only_when_editable() {
        assert!(!pasted_text_dialog_dirty(Some("a"), "b", false));
        assert!(!pasted_text_dialog_dirty(Some("a"), "a", true));
        assert!(pasted_text_dialog_dirty(Some("a"), "b", true));
        assert!(!pasted_text_dialog_dirty(None, "b", true));
    }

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