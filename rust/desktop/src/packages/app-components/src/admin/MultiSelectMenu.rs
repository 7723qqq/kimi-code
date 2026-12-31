//! Port of `packages/app-components/src/admin/MultiSelectMenu.vue` (215 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/MultiSelectMenu.vue";
pub const TS_LINES: usize = 215;

pub const TS_FUNCTIONS: &[&str] = &[
    "allSelected",
    "visibleTags",
    "overflowCount",
    "filteredOptions",
    "toggleOption",
    "removeTag",
    "toggleAll",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MAX_VISIBLE_TAGS: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiSelectOption {
    pub id: String,
    pub name: String,
}

pub fn emit_selection(options: &[MultiSelectOption], selected: &[String], id: &str) -> Vec<String> {
    toggle_option(options, selected, id)
}

pub fn toggle_via_keyboard(
    key: &str,
    options: &[MultiSelectOption],
    selected: &[String],
    id: &str,
) -> Option<Vec<String>> {
    if key == "Enter" || key == " " {
        Some(toggle_option(options, selected, id))
    } else {
        None
    }
}

pub fn all_selected(options: &[MultiSelectOption], selected: &[String]) -> bool {
    let set: HashSet<&str> = selected.iter().map(String::as_str).collect();
    !options.is_empty() && options.iter().all(|o| set.contains(o.id.as_str()))
}

pub fn visible_tags_and_overflow<'a>(
    options: &'a [MultiSelectOption],
    selected: &[String],
) -> (Vec<&'a MultiSelectOption>, usize) {
    let set: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let tags: Vec<&MultiSelectOption> = options.iter().filter(|o| set.contains(o.id.as_str())).collect();
    let overflow = tags.len().saturating_sub(MAX_VISIBLE_TAGS);
    (tags.into_iter().take(MAX_VISIBLE_TAGS).collect(), overflow)
}

pub fn filtered_options<'a>(
    options: &'a [MultiSelectOption],
    query: &str,
) -> Vec<&'a MultiSelectOption> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return options.iter().collect();
    }
    options
        .iter()
        .filter(|o| o.name.to_lowercase().contains(&q))
        .collect()
}

pub fn toggle_option(options: &[MultiSelectOption], selected: &[String], id: &str) -> Vec<String> {
    let mut set: HashSet<&str> = selected.iter().map(String::as_str).collect();
    if !set.remove(id) {
        set.insert(id);
    }
    options
        .iter()
        .filter(|o| set.contains(o.id.as_str()))
        .map(|o| o.id.clone())
        .collect()
}

pub fn toggle_all(options: &[MultiSelectOption], selected: &[String]) -> Vec<String> {
    if all_selected(options, selected) {
        Vec::new()
    } else {
        options.iter().map(|o| o.id.clone()).collect()
    }
}

pub fn multi_select_menu_el(
    options: &[MultiSelectOption],
    selected: &[String],
    query: &str,
    open: bool,
    th: Theme,
) -> Div {
    let (tags, overflow) = visible_tags_and_overflow(options, selected);
    let mut trigger = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if open { th.accent } else { th.line })
        .bg(th.surface)
        .px(px(8.))
        .py(px(4.))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .text_size(px(12.));
    for tag in tags {
        trigger = trigger.child(
            div()
                .rounded(px(6.))
                .bg(th.hover)
                .px(px(6.))
                .py(px(1.))
                .text_color(th.text)
                .child(tag.name.clone()),
        );
    }
    if overflow > 0 {
        trigger = trigger.child(div().text_color(th.faint).child(format!("+{overflow}")));
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(trigger);
    if open {
        let mut menu = div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.));
        for opt in filtered_options(options, query) {
            let checked = selected.iter().any(|s| s == &opt.id);
            menu = menu.child(
                div()
                    .rounded(px(6.))
                    .bg(if checked { th.accent_soft } else { th.bg })
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(if checked { "☑" } else { "☐" })
                    .child(opt.name.clone()),
            );
        }
        root = root.child(menu);
    }
    root
}

/// `overflowCount`: number of selected tags hidden past `max_visible`.
pub fn overflow_count(total_selected: usize, max_visible: usize) -> usize {
    total_selected.saturating_sub(max_visible)
}

/// `removeTag`: returns a new selection list without `id`.
pub fn remove_tag(selected: &[String], id: &str) -> Vec<String> {
    selected.iter().filter(|item| item.as_str() != id).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn manages_multi_selection_overflow_and_search_filtering() {
        let opts = vec![
            MultiSelectOption { id: "a".into(), name: "Alpha".into() },
            MultiSelectOption { id: "b".into(), name: "Beta".into() },
            MultiSelectOption { id: "c".into(), name: "Gamma".into() },
        ];
        let all = toggle_all(&opts, &[]);
        assert_eq!(all.len(), 3);
        let (vis, overflow) = visible_tags_and_overflow(&opts, &all);
        assert_eq!(vis.len(), 2);
        assert_eq!(overflow, 1);
        assert_eq!(toggle_option(&opts, &all, "b"), vec!["a", "c"]);
        assert_eq!(toggle_all(&opts, &all), Vec::<String>::new());
        assert_eq!(filtered_options(&opts, "BET").len(), 1);
    }
}
