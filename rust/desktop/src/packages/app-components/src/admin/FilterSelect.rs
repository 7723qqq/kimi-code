//! Port of `packages/app-components/src/admin/FilterSelect.vue` (91 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/FilterSelect.vue";
pub const TS_LINES: usize = 91;

pub const TS_FUNCTIONS: &[&str] = &["displayLabel", "pick"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("FilterSelectOption", "interface")];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterSelectOption {
    pub value: String,
    pub label: String,
    pub dot: Option<String>,
}

pub fn display_label<'a>(options: &'a [FilterSelectOption], model_value: &str) -> &'a str {
    options
        .iter()
        .find(|o| o.value == model_value)
        .map(|o| o.label.as_str())
        .unwrap_or("")
}

pub fn should_emit_change(current: &str, next: &str) -> bool {
    current != next
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterSelectEvent {
    UpdateModelValue(String),
}

#[derive(Clone, Debug)]
pub struct FilterSelectState {
    pub model_value: String,
    pub options: Vec<FilterSelectOption>,
    pub aria_label: Option<String>,
    pub menu: AnchoredMenu,
    pub events: Vec<FilterSelectEvent>,
}

impl FilterSelectState {
    pub fn new(
        model_value: &str,
        options: Vec<FilterSelectOption>,
        aria_label: Option<&str>,
    ) -> Self {
        Self {
            model_value: model_value.to_string(),
            options,
            aria_label: aria_label.map(str::to_string),
            menu: AnchoredMenu::new(),
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, model_value: &str, options: Vec<FilterSelectOption>) {
        self.model_value = model_value.to_string();
        self.options = options;
    }

    pub fn display_label(&self) -> String {
        display_label(&self.options, &self.model_value).to_string()
    }

    pub fn pick(&mut self, dom: &mut dyn AnchoredMenuDom, value: &str) -> bool {
        if should_emit_change(&self.model_value, value) {
            self.model_value = value.to_string();
            self.events
                .push(FilterSelectEvent::UpdateModelValue(value.to_string()));
        }
        self.menu.close(dom);
        true
    }

    pub fn toggle(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        trigger: u64,
        rect: MenuRect,
    ) -> bool {
        self.menu.toggle(trigger, rect, dom);
        self.menu.open
    }

    pub fn close(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.menu.close(dom);
    }

    pub fn is_open(&self) -> bool {
        self.menu.open
    }
}

pub fn filter_select_el(
    options: &[FilterSelectOption],
    model_value: &str,
    open: bool,
    th: Theme,
) -> Div {
    let label = display_label(options, model_value);
    let mut root = div().flex().flex_col().gap(px(4.)).child(
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(if open { th.accent } else { th.line })
            .bg(th.surface)
            .px(px(10.))
            .py(px(5.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(th.text)
            .child(label.to_string())
            .child(div().text_color(th.faint).child(if open { "▴" } else { "▾" })),
    );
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
        for opt in options {
            let selected = opt.value == model_value;
            menu = menu.child(
                div()
                    .rounded(px(6.))
                    .bg(if selected { th.selected } else { th.bg })
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(if selected { th.text_strong } else { th.text })
                    .child(opt.label.clone()),
            );
        }
        root = root.child(menu);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn finds_display_label_and_gates_redundant_emit() {
        let opts = vec![
            FilterSelectOption { value: "all".into(), label: "All".into(), dot: None },
            FilterSelectOption { value: "open".into(), label: "Open".into(), dot: Some("open".into()) },
        ];
        assert_eq!(display_label(&opts, "open"), "Open");
        assert_eq!(display_label(&opts, "missing"), "");
        assert!(!should_emit_change("open", "open"));
        assert!(should_emit_change("open", "all"));
    }
}
