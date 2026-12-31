//! Port of `packages/app-components/src/FileTreePositionMenu.vue` (58 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTreePositionMenu.vue";
pub const TS_LINES: usize = 58;

pub const TS_FUNCTIONS: &[&str] = &["isCheckedPosition"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_checked_position(current: &str, candidate: &str) -> bool {
    current == candidate
}

pub fn file_tree_position_menu_el(current: &str, th: Theme) -> Div {
    let mut menu = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.));
    for pos in ["left", "right"] {
        let checked = is_checked_position(current, pos);
        menu = menu.child(
            div()
                .rounded(px(6.))
                .bg(if checked { th.accent_soft } else { th.bg })
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(if checked { th.accent } else { th.text })
                .child(pos),
        );
    }
    menu
}


use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_components::src::composables::useFileTreePosition::{
    set_file_tree_position, FileTreePosition,
};

#[derive(Clone, Debug)]
pub struct FileTreePositionMenuState {
    pub menu: AnchoredMenu,
    pub position: FileTreePosition,
}

impl Default for FileTreePositionMenuState {
    fn default() -> Self {
        Self {
            menu: AnchoredMenu::new(),
            position: "right".into(),
        }
    }
}

impl FileTreePositionMenuState {
    pub fn toggle(&mut self, dom: &mut dyn AnchoredMenuDom, trigger: u64, rect: MenuRect) -> bool {
        self.menu.show_anchored(trigger, rect, true, dom);
        self.menu.open
    }

    pub fn pick(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        next: &str,
        persist: &mut dyn FnMut(&str, &str),
    ) -> Result<bool, String> {
        set_file_tree_position(next, persist)?;
        self.position = next.to_string();
        self.menu.close(dom);
        Ok(true)
    }

    pub fn close(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let was = self.menu.open;
        self.menu.close(dom);
        was
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn checks_selected_file_tree_position() {
        assert!(is_checked_position("right", "right"));
        assert!(!is_checked_position("right", "left"));
    }
}
