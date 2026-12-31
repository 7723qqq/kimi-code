//! Port of `apps/desktop/src/renderer/components/dialogs/Msys2PromptDialog.vue` (72 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/Msys2PromptDialog.vue";
pub const TS_LINES: usize = 72;

pub const TS_FUNCTIONS: &[&str] = &["errorText", "requestClose"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub open: bool,
    pub busy: bool,
    pub error: Option<String>,
}

pub fn error_text(error: Option<&str>, locale: Locale) -> &'static str {
    match error {
        Some("winget-not-found") => t(locale, "settings.msys2ErrorWingetNotFound"),
        Some("bash-not-found") => t(locale, "settings.msys2ErrorBashNotFound"),
        Some("winget-failed") => t(locale, "settings.msys2ErrorWingetFailed"),
        _ => t(locale, "settings.msys2ErrorFailed"),
    }
}

pub fn can_close(busy: bool) -> bool {
    !busy
}

pub fn install_button_label(busy: bool, locale: Locale) -> &'static str {
    if busy {
        t(locale, "settings.msys2Installing")
    } else {
        t(locale, "settings.msys2Install")
    }
}

pub fn msys2_prompt_dialog_el(props: &Props, locale: Locale) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if !props.open {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let mut card = div()
        .w(px(400.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_sm()
                .text_color(th.text_strong)
                .child(t(locale, "settings.msys2Title")),
        );
    if props.error.is_some() {
        card = card.child(
            div()
                .text_xs()
                .text_color(th.danger)
                .child(error_text(props.error.as_deref(), locale)),
        );
    }
    card.child(
        div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(th.surface)
                    .text_xs()
                    .text_color(if can_close(props.busy) { th.text } else { th.faint })
                    .child(t(locale, "common.cancel")),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(if props.busy { th.send_disabled } else { th.send_bg })
                    .text_xs()
                    .text_color(if props.busy { th.send_icon_disabled } else { th.send_icon })
                    .child(install_button_label(props.busy, locale)),
            ),
    )
    .into_any_element()
}

pub fn request_close(busy: bool) -> bool {
    can_close(busy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_msys2_errors_and_guards_close_while_busy() {
        assert_eq!(error_text(Some("winget-not-found"), Locale::En), t(Locale::En, "settings.msys2ErrorWingetNotFound"));
        assert_eq!(error_text(Some("bash-not-found"), Locale::En), t(Locale::En, "settings.msys2ErrorBashNotFound"));
        assert_eq!(error_text(Some("winget-failed"), Locale::En), t(Locale::En, "settings.msys2ErrorWingetFailed"));
        assert_eq!(error_text(Some("other"), Locale::En), t(Locale::En, "settings.msys2ErrorFailed"));
        assert!(!can_close(true));
        assert!(can_close(false));
        assert_eq!(install_button_label(true, Locale::En), t(Locale::En, "settings.msys2Installing"));
        assert_eq!(install_button_label(false, Locale::En), t(Locale::En, "settings.msys2Install"));
    }
}
