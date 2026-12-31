//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoTabs.vue` (95 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoTabs.vue";
pub const TS_LINES: usize = 95;
pub const MAX_VISIBLE_OPENED_TABS: usize = 5;

pub const TS_FUNCTIONS: &[&str] = &["visibleTabs", "availableItems", "hasMoreTabs"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tabs: Vec<Value>,
    pub available: Vec<Value>,
}

pub fn visible_tabs(tabs: &[Value]) -> &[Value] {
    &tabs[..tabs.len().min(MAX_VISIBLE_OPENED_TABS)]
}

pub fn has_more_tabs(tabs: &[Value]) -> bool {
    tabs.len() > MAX_VISIBLE_OPENED_TABS
}

pub fn session_info_tabs_el(labels: &[String], th: Theme) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().items_center().gap(px(4.));
    for label in labels.iter().take(MAX_VISIBLE_OPENED_TABS) {
        row = row.child(
            div()
                .rounded(px(6.))
                .bg(th.hover)
                .px(px(8.))
                .py(px(3.))
                .text_size(px(11.))
                .text_color(th.text)
                .child(label.clone()),
        );
    }
    row
}

pub fn available_items(available: &[Value]) -> Vec<Value> {
    available
        .iter()
        .filter(|item| {
            let ty = item.get("type").and_then(Value::as_str);
            ty != Some("diff") && ty != Some("inspector")
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn caps_visible_tabs_and_filters_available_items() {
        let tabs: Vec<Value> = (0..7).map(|i| json!({ "id": format!("t{i}") })).collect();
        assert_eq!(visible_tabs(&tabs).len(), 5);
        assert!(has_more_tabs(&tabs));
        assert!(!has_more_tabs(&tabs[..5]));
        let avail = vec![
            json!({ "type": "diff" }),
            json!({ "type": "inspector" }),
            json!({ "type": "files" }),
            json!({ "type": "term" }),
        ];
        assert_eq!(available_items(&avail).len(), 2);
    }
}
