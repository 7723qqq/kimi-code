//! Port of `packages/app-components/src/panel/PanelContextMenu.vue` (66 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_ui::src::composables::menu_navigation::menu_navigation_index;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/PanelContextMenu.vue";
pub const TS_LINES: usize = 66;

pub const TS_FUNCTIONS: &[&str] = &["hasIcons", "nextFocusIndex"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelContextMenuItem {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelContextMenuState {
    pub open: bool,
    pub x: f64,
    pub y: f64,
    pub items: Vec<PanelContextMenuItem>,
    pub focused_idx: Option<usize>,
    pub return_focus: Option<String>,
}

impl PanelContextMenuState {
    pub fn enabled_items(&self) -> Vec<(usize, &PanelContextMenuItem)> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.disabled)
            .collect()
    }

    pub fn show(&mut self, x: f64, y: f64, trigger: Option<String>, keyboard: bool) {
        self.return_focus = trigger;
        self.x = x;
        self.y = y;
        self.open = true;
        self.focused_idx = if keyboard {
            self.enabled_items().first().map(|(idx, _)| *idx)
        } else {
            None
        };
    }

    pub fn on_keydown(&mut self, key: &str, shift_key: bool, is_composing: bool) -> bool {
        if is_composing {
            return false;
        }
        if key == "Escape" {
            self.open = false;
            self.focused_idx = None;
            return true;
        }
        let enabled: Vec<usize> = self.enabled_items().into_iter().map(|(idx, _)| idx).collect();
        let current = self
            .focused_idx
            .and_then(|idx| enabled.iter().position(|e| *e == idx))
            .map(|p| p as isize)
            .unwrap_or(-1);
        let Some(next) = next_focus_index(key, shift_key, current, enabled.len() as isize) else {
            return false;
        };
        if let Some(&target) = enabled.get(next as usize) {
            self.focused_idx = Some(target);
            true
        } else {
            false
        }
    }

    pub fn select(&mut self, id: &str) -> Option<String> {
        self.open = false;
        self.focused_idx = None;
        self.items.iter().any(|item| item.id == id && !item.disabled).then(|| id.to_string())
    }
}

pub fn has_icons(items: &[PanelContextMenuItem]) -> bool {
    items.iter().any(|item| item.icon.is_some())
}

pub fn next_focus_index(key: &str, shift_key: bool, index: isize, count: isize) -> Option<isize> {
    menu_navigation_index(key, shift_key, index, count)
}

pub fn panel_context_menu_el(items: &[PanelContextMenuItem], focused_idx: Option<usize>, th: Theme) -> Div {
    let mut menu = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.));
    for (idx, item) in items.iter().enumerate() {
        let focused = focused_idx == Some(idx);
        menu = menu.child(
            div()
                .rounded(px(6.))
                .bg(if focused { th.hover } else { th.bg })
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(if item.disabled { th.faint } else { th.text })
                .child(item.label.clone()),
        );
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_icons_and_navigates_menu_items() {
        let items = vec![
            PanelContextMenuItem { id: "a".into(), label: "A".into(), icon: Some("x".into()), disabled: false },
            PanelContextMenuItem { id: "b".into(), label: "B".into(), icon: None, disabled: false },
        ];
        assert!(has_icons(&items));
        assert_eq!(next_focus_index("ArrowDown", false, 0, 2), Some(1));
    }
}
