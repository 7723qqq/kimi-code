//! Port of `packages/app-components/src/FileTreeRootSelect.vue` (130 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::path_basename::path_basename;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTreeRootSelect.vue";
pub const TS_LINES: usize = 130;

pub const TS_FUNCTIONS: &[&str] = &["rootLabel", "isActiveRoot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn root_label(root: &str) -> String {
    path_basename(root)
}

pub fn is_active_root(candidate: &str, active: &str) -> bool {
    candidate == active
}

pub fn file_tree_root_select_el(roots: &[String], active: &str, th: Theme) -> Div {
    let mut col = div().flex().flex_col().gap(px(2.));
    for root in roots {
        let is_act = is_active_root(root, active);
        col = col.child(
            div()
                .rounded(px(6.))
                .bg(if is_act { th.accent_soft } else { th.bg })
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(if is_act { th.accent } else { th.text })
                .child(root_label(root)),
        );
    }
    col
}


use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};

#[derive(Clone, Debug)]
pub struct FileTreeRootSelectState {
    pub roots: Vec<String>,
    pub root: String,
    pub menu: AnchoredMenu,
    pub events: Vec<String>,
}

impl Default for FileTreeRootSelectState {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            root: String::new(),
            menu: AnchoredMenu::new(),
            events: Vec::new(),
        }
    }
}

impl FileTreeRootSelectState {
    pub fn new(roots: Vec<String>, root: String) -> Self {
        Self { roots, root, menu: AnchoredMenu::new(), events: Vec::new() }
    }

    pub fn toggle_root_menu(&mut self, dom: &mut dyn AnchoredMenuDom, trigger: u64, rect: MenuRect) -> bool {
        self.menu.toggle(trigger, rect, dom);
        self.menu.open
    }

    pub fn pick_root(&mut self, root: &str, dom: &mut dyn AnchoredMenuDom) -> bool {
        self.events.push(root.to_string());
        self.menu.close(dom);
        self.root = root.to_string();
        true
    }

    pub fn root_labels(&self) -> Vec<String> {
        self.roots.iter().map(|root| root_label(root)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_root_label_and_active_flag() {
        assert_eq!(root_label("/repo/app"), "app");
        assert!(is_active_root("/repo", "/repo"));
        assert!(!is_active_root("/other", "/repo"));
    }
}
