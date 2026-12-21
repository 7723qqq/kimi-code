//! Port of `apps/desktop/src/renderer/composables/useMenuDragRegions.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useMenuDragRegions.ts";
pub const TS_LINES: usize = 13;

pub const TS_FUNCTIONS: &[&str] = &["useMenuDragRegions"];

pub trait MenuDragRoot {
    fn toggle_attribute(&mut self, name: &str, on: bool);
    fn remove_attribute(&mut self, name: &str);
}

pub struct MenuDragRegions {
    stop: Option<Box<dyn FnOnce()>>,
}

impl MenuDragRegions {
    pub fn new(root: &mut dyn MenuDragRoot, any_menu_open: bool) -> Self {
        root.toggle_attribute("data-menu-open", any_menu_open);
        Self { stop: None }
    }

    pub fn watch(&mut self, root: &mut dyn MenuDragRoot, open: bool) {
        root.toggle_attribute("data-menu-open", open);
    }

    pub fn dispose(&mut self, root: &mut dyn MenuDragRoot) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
        root.remove_attribute("data-menu-open");
    }
}

#[cfg(test)]
mod tests {
    use super::{MenuDragRegions, MenuDragRoot};

    #[derive(Default)]
    struct Root {
        attrs: Vec<(String, bool)>,
        removed: Vec<String>,
    }
    impl MenuDragRoot for Root {
        fn toggle_attribute(&mut self, name: &str, on: bool) { self.attrs.push((name.into(), on)); }
        fn remove_attribute(&mut self, name: &str) { self.removed.push(name.into()); }
    }

    #[test]
    fn tracks_open_state_and_cleans_up() {
        let mut root = Root::default();
        let mut regions = MenuDragRegions::new(&mut root, false);
        regions.watch(&mut root, true);
        regions.dispose(&mut root);
        assert_eq!(root.attrs, vec![("data-menu-open".to_string(), false), ("data-menu-open".to_string(), true)]);
        assert_eq!(root.removed, vec!["data-menu-open"]);
    }
}