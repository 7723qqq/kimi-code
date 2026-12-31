//! Port of `packages/app-components/src/chat/dock/PlanPanel.vue` (115 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/PlanPanel.vue";
pub const TS_LINES: usize = 115;

pub const TS_FUNCTIONS: &[&str] = &["pathOnlyPlan", "emptyMessage"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub plan: Value,
    pub planModeOn: bool,
}

pub fn path_only_plan<'a>(plan_text: Option<&str>, plan_path: Option<&'a str>) -> Option<&'a str> {
    if plan_text.is_some_and(|t| !t.is_empty()) {
        return None;
    }
    plan_path.filter(|p| !p.is_empty())
}

pub fn empty_message(plan_mode_on: bool) -> String {
    if plan_mode_on {
        tr_en("status.planEmptyArmed")
    } else {
        tr_en("status.planEmptyIdle")
    }
}

pub fn empty_message_locale(plan_mode_on: bool, locale: i18n::Locale) -> String {
    if plan_mode_on {
        i18n::t(locale, "status.planEmptyArmed").to_string()
    } else {
        i18n::t(locale, "status.planEmptyIdle").to_string()
    }
}

pub fn plan_panel_body_el(
    plan_text: Option<&str>,
    plan_mode_on: bool,
    locale: i18n::Locale,
    th: Theme,
) -> Div {
    let col = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(10.))
        .border_1()
        .border_color(if plan_mode_on { th.accent } else { th.line })
        .bg(if plan_mode_on { th.selected_soft } else { th.sidebar_bg })
        .px(px(10.))
        .py(px(8.));
    match plan_text.filter(|s| !s.is_empty()) {
        Some(text) => col.child(
            div()
                .text_size(px(12.))
                .text_color(th.text)
                .child(text.to_string()),
        ),
        None => col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(empty_message_locale(plan_mode_on, locale)),
        ),
    }
}

fn open_path_only_plan(path_only_plan: Option<&str>, open_file: &mut dyn FnMut(&str)) {
    if let Some(path) = path_only_plan.filter(|p| !p.is_empty()) {
        open_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_path_only_plan_and_empty_message() {
        assert_eq!(path_only_plan(None, Some("plan.md")), Some("plan.md"));
        assert_eq!(path_only_plan(Some(""), Some("plan.md")), Some("plan.md"));
        assert_eq!(path_only_plan(Some("# Plan"), Some("plan.md")), None);
        assert_eq!(empty_message(true), tr_en("status.planEmptyArmed"));
        assert_eq!(empty_message(false), tr_en("status.planEmptyIdle"));
    }
}
