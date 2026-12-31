//! Port of `apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.vue` (152 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/settings/QuotaResetHistoryPage.vue";
pub const TS_LINES: usize = 152;

pub const TS_FUNCTIONS: &[&str] = &["statusLabelKey", "historyHintKey", "hasMorePages"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub controller: Value,
    pub hideHeader: bool,
}

pub fn status_label(status: &str) -> &'static str {
    status_label_key(status)
}

pub fn history_hint(status: &str) -> &'static str {
    history_hint_key(status)
}

pub fn row_title(status: &str, ts: &str) -> String {
    format!("{} {ts}", history_hint_key(status))
}

pub fn status_label_key(status: &str) -> &'static str {
    if status == "used" {
        "settings.quotaReset.statusUsed"
    } else {
        "settings.quotaReset.statusExpired"
    }
}

pub fn history_hint_key(status: &str) -> &'static str {
    if status == "used" {
        "settings.quotaReset.usedAt"
    } else {
        "settings.quotaReset.expiredAt"
    }
}

pub fn has_more_pages(next_page_token: Option<&str>) -> bool {
    next_page_token.is_some()
}

pub fn quota_reset_history_page_el(rows: &[(&str, &str)], next_page_token: Option<&str>, hide_header: bool) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let mut page = div().flex().flex_col().gap(px(8.0));
    if !hide_header {
        page = page.child(div().text_sm().text_color(th.text_strong).child("Quota Reset History"));
    }
    for (status, ts) in rows {
        page = page.child(
            div()
                .p(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .flex()
                .justify_between()
                .text_xs()
                .child(div().text_color(th.text).child(status_label_key(status)))
                .child(div().text_color(th.muted).child(format!("{} {ts}", history_hint_key(status)))),
        );
    }
    if has_more_pages(next_page_token) {
        page = page.child(div().text_xs().text_color(th.link).child("Load more"));
    }
    page.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_history_status_and_hint_keys() {
        assert_eq!(status_label_key("used"), "settings.quotaReset.statusUsed");
        assert_eq!(status_label_key("expired"), "settings.quotaReset.statusExpired");
        assert_eq!(history_hint_key("used"), "settings.quotaReset.usedAt");
        assert_eq!(history_hint_key("expired"), "settings.quotaReset.expiredAt");
        assert!(has_more_pages(Some("tok")));
        assert!(!has_more_pages(None));
    }
}
