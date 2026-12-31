//! Port of `packages/app-components/src/worktree/ManageDeleteList.vue` and `manageDeleteList.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/ManageDeleteList.vue";
pub const TS_LINES: usize = 114;

pub const MANAGE_DELETE_LIST_NATURAL_ROWS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManageDeleteListItem {
    pub key: String,
    pub name: String,
    pub meta: String,
    pub loss: Option<String>,
    pub name_is_directory: bool,
    pub state: Option<String>,
    pub state_text: Option<String>,
}

pub fn is_capped(item_count: usize) -> bool {
    item_count > MANAGE_DELETE_LIST_NATURAL_ROWS
}

pub fn is_at_end(scroll_top: f64, client_height: f64, scroll_height: f64) -> bool {
    scroll_top + client_height >= scroll_height - 1.0
}

pub fn is_faded(item_count: usize, scroll_top: f64, client_height: f64, scroll_height: f64) -> bool {
    is_capped(item_count) && !is_at_end(scroll_top, client_height, scroll_height)
}

pub fn manage_delete_list_el(items: &[ManageDeleteListItem], th: Theme) -> Stateful<Div> {
    let mut list = div()
        .id("manage-delete-list")
        .flex()
        .flex_col()
        .rounded(px(12.))
        .bg(th.sunken)
        .py(px(4.));
    if is_capped(items.len()) {
        list = list.max_h(px(4.0 + 28.0 * 3.5)).overflow_y_scroll();
    }
    for item in items {
        let state_color = match item.state.as_deref() {
            Some("deleted") => th.success,
            Some("failed") => th.danger,
            _ => th.faint,
        };
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .h(px(28.))
            .px(px(12.))
            .text_size(px(12.))
            .child(div().flex_initial().min_w_0().truncate().text_color(th.text).child(item.name.clone()))
            .child(div().flex_1().min_w_0().truncate().text_color(th.faint).child(item.meta.clone()));
        if item.state.as_deref() == Some("waiting") {
            row = row.opacity(0.6);
        }
        if let Some(loss) = item.loss.as_deref().filter(|s| !s.is_empty()) {
            row = row.child(div().flex_none().text_color(th.warning).child(loss.to_string()));
        }
        if let Some(state_text) = item.state_text.as_deref().filter(|s| !s.is_empty()) {
            row = row.child(div().flex_none().text_color(state_color).child(state_text.to_string()));
        }
        list = list.child(row);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn caps_and_fades_after_natural_row_count() {
        assert!(!is_capped(3));
        assert!(is_capped(4));
        assert!(is_faded(4, 0.0, 98.0, 140.0));
        assert!(!is_faded(4, 42.0, 98.0, 140.0));
        assert!(!is_faded(3, 0.0, 98.0, 140.0));
    }
}