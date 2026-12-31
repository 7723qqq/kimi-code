//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserFacts.vue` (70 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserFacts.vue";
pub const TS_LINES: usize = 70;

pub const TS_FUNCTIONS: &[&str] = &["isChipsLayout", "factLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub facts: Vec<String>,
    pub layout: String,
}

pub fn is_chips_layout(layout: &str) -> bool {
    layout == "chips"
}

pub fn fact_label(key: &str) -> String {
    tr_en(&format!("tools.browser.detail.facts.{key}"))
}

pub fn browser_facts_el(facts: &[(String, String)], layout: &str, th: Theme) -> Div {
    let chips = is_chips_layout(layout);
    let mut root = div().flex().gap(px(if chips { 6. } else { 4. }));
    if chips {
        root = root.flex_row().flex_wrap().items_center();
        for (k, v) in facts {
            root = root.child(
                div()
                    .rounded(px(6.))
                    .bg(th.hover)
                    .px(px(6.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .child(div().text_color(th.faint).child(fact_label(k)))
                    .child(div().text_color(th.text).child(v.clone())),
            );
        }
    } else {
        root = root.flex_col();
        for (k, v) in facts {
            root = root.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .child(div().flex_none().text_color(th.faint).child(fact_label(k)))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(v.clone())),
            );
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn distinguishes_chips_and_rows_layout() {
        assert!(is_chips_layout("chips"));
        assert!(!is_chips_layout("rows"));
        assert!(!is_chips_layout(""));
    }
}
