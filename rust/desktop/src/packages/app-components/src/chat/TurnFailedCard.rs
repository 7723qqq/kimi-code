//! Port of `packages/app-components/src/chat/TurnFailedCard.vue` (123 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::notice_format::formatProviderErrorMessage;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/TurnFailedCard.vue";
pub const TS_LINES: usize = 123;

pub const TS_FUNCTIONS: &[&str] = &["title", "meta", "displayMessage", "canResume"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("TurnFailedError", "interface")];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnFailedError {
    pub code: Option<String>,
    pub message: Option<String>,
    pub statusCode: Option<i64>,
    pub requestId: Option<String>,
    pub endReason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub error: Option<TurnFailedError>,
    pub readOnly: bool,
}

pub fn title(error: Option<&TurnFailedError>) -> String {
    match error.and_then(|e| e.endReason.as_deref()) {
        Some("blocked") => tr_en("conversation.turnBlocked"),
        Some("max_steps") => tr_en("conversation.turnFailedMaxSteps"),
        _ => tr_en("conversation.turnFailed"),
    }
}

pub fn meta(error: Option<&TurnFailedError>) -> String {
    let Some(error) = error else {
        return String::new();
    };
    let mut parts = Vec::new();
    if let Some(code) = error.code.as_deref().filter(|s| !s.is_empty()) {
        parts.push(code.to_string());
    }
    if let Some(status) = error.statusCode {
        parts.push(format!("HTTP {status}"));
    }
    if let Some(req_id) = error.requestId.as_deref().filter(|s| !s.is_empty()) {
        parts.push(req_id.to_string());
    }
    parts.join(" · ")
}

pub fn display_message(error: Option<&TurnFailedError>) -> String {
    match error.and_then(|e| e.message.as_deref()) {
        Some(msg) => formatProviderErrorMessage(msg),
        None => String::new(),
    }
}

pub fn can_resume(error: Option<&TurnFailedError>, read_only: bool) -> bool {
    !read_only && error.and_then(|e| e.endReason.as_deref()) != Some("blocked")
}

pub fn turn_failed_card_el(
    title_text: String,
    meta_text: &str,
    mt: f32,
    ui_fs: f32,
    th: Theme,
    resume_btn: Option<AnyElement>,
) -> Div {
    let mut main_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(14.0 * ui_fs))
                .line_height(px(20.))
                .text_color(th.text)
                .child(title_text),
        );
    if !meta_text.trim().is_empty() {
        main_col = main_col.child(
            div()
                .mt(px(2.))
                .text_size(px(13.0 * ui_fs))
                .line_height(px(19.))
                .text_color(th.muted)
                .child(meta_text.to_string()),
        );
    }
    let mut card = div()
        .w_full()
        .max_w(px(READ_COL_W))
        .mt(px(mt))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .rounded_tl(px(0.))
        .rounded_bl(px(0.))
        .border(px(0.))
        .border_l(px(2.))
        .border_color(th.danger)
        .bg(th.danger_soft)
        .child(
            div()
                .w(px(24.))
                .h(px(24.))
                .flex_none()
                .rounded(px(8.))
                .bg(th.bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0 * ui_fs))
                .text_color(th.danger)
                .child("⚠"),
        )
        .child(main_col);
    if let Some(btn) = resume_btn {
        card = card.child(btn);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_title_meta_message_and_resume_flag() {
        let err = TurnFailedError {
            code: Some("rate_limit".into()),
            message: Some(" {\"error\": \"too fast\"} ".into()),
            statusCode: Some(429),
            requestId: Some("req-9".into()),
            endReason: None,
        };
        assert_eq!(title(Some(&err)), tr_en("conversation.turnFailed"));
        assert_eq!(meta(Some(&err)), "rate_limit · HTTP 429 · req-9");
        assert_eq!(display_message(Some(&err)), "{\"error\":\"too fast\"}");
        assert!(can_resume(Some(&err), false));
        assert!(!can_resume(Some(&err), true));

        let blocked = TurnFailedError { endReason: Some("blocked".into()), ..Default::default() };
        assert_eq!(title(Some(&blocked)), tr_en("conversation.turnBlocked"));
        assert!(!can_resume(Some(&blocked), false));

        let max_steps =
            TurnFailedError { endReason: Some("max_steps".into()), ..Default::default() };
        assert_eq!(title(Some(&max_steps)), tr_en("conversation.turnFailedMaxSteps"));
    }
}
