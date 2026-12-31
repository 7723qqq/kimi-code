//! Port of `packages/app-components/src/chat/LiveCompactionRow.vue` (59 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/LiveCompactionRow.vue";
pub const TS_LINES: usize = 59;

pub const TS_FUNCTIONS: &[&str] = &["displayTitle", "testId", "canCancel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub compacting: bool,
    pub instruction: Option<String>,
    pub startedAt: Option<f64>,
}

pub fn test_id(compacting: bool) -> &'static str {
    if compacting {
        "live-compaction-bar"
    } else {
        "scheduled-compaction-bar"
    }
}

pub fn can_cancel(compacting: bool) -> bool {
    !compacting
}

pub fn display_title(compacting: bool) -> String {
    if compacting {
        tr_en("conversation.compacting")
    } else {
        tr_en("composer.compactScheduled")
    }
}

pub fn display_title_locale(compacting: bool, locale: i18n::Locale) -> String {
    if compacting {
        i18n::t(locale, "conversation.compacting").to_string()
    } else {
        i18n::t(locale, "composer.compactScheduled").to_string()
    }
}

pub fn live_compaction_row_el(
    compacting: bool,
    instruction: Option<&str>,
    ui_fs: f32,
    locale: i18n::Locale,
    th: Theme,
    cancel_btn: Option<AnyElement>,
) -> Div {
    let mut main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(13.0 * ui_fs))
                .line_height(px(19.))
                .text_color(th.muted)
                .child(display_title_locale(compacting, locale)),
        );
    if let Some(instr) = instruction.map(str::trim).filter(|s| !s.is_empty()) {
        main = main.child(
            div()
                .mt(px(2.))
                .text_size(px(12.0 * ui_fs))
                .text_color(th.faint)
                .child(instr.to_string()),
        );
    }
    let mut row = div()
        .w_full()
        .max_w(px(READ_COL_W))
        .mt(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .child(
            div()
                .flex_none()
                .text_size(px(12.0 * ui_fs))
                .text_color(if compacting { th.accent } else { th.muted })
                .child(if compacting { "◌" } else { "◷" }),
        )
        .child(main);
    if let Some(btn) = cancel_btn.filter(|_| can_cancel(compacting)) {
        row = row.child(btn);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn switches_between_live_and_scheduled_compaction_modes() {
        assert_eq!(test_id(true), "live-compaction-bar");
        assert_eq!(test_id(false), "scheduled-compaction-bar");
        assert!(!can_cancel(true));
        assert!(can_cancel(false));
        assert_eq!(display_title(false), "Will compact context after this turn");
        assert_eq!(
            i18n::t(i18n::Locale::Zh, "composer.compactScheduled"),
            "本轮结束后压缩上下文"
        );
    }
}
