//! Port of `packages/app-components/src/composables/useAnchoredMenu.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useAnchoredMenu.ts";
pub const TS_LINES: usize = 122;
pub const GAP: f64 = 4.0;
pub const VIEWPORT_MARGIN: f64 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuRect { pub left: f64, pub top: f64, pub right: f64, pub bottom: f64, pub width: f64, pub height: f64 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuPlacementOptions { pub flip_above_gap: Option<f64>, pub align_right_to: Option<f64> }

pub trait AnchoredMenuDom {
    fn menu_size(&self, menu: Option<u64>, additional: Option<u64>) -> (f64, f64);
    fn viewport(&self) -> (f64, f64);
    fn node_contains(&self, container: u64, node: u64) -> bool;
    fn add_document_mousedown(&mut self);
    fn remove_document_mousedown(&mut self);
    fn add_document_keydown(&mut self);
    fn remove_document_keydown(&mut self);
    fn add_window_resize(&mut self);
    fn remove_window_resize(&mut self);
    fn add_window_blur(&mut self);
    fn remove_window_blur(&mut self);
}

#[derive(Default)]
pub struct DesktopAnchoredMenuDom;

impl AnchoredMenuDom for DesktopAnchoredMenuDom {
    fn menu_size(&self, _menu: Option<u64>, _additional: Option<u64>) -> (f64, f64) { (0.0, 0.0) }
    fn viewport(&self) -> (f64, f64) { (1280.0, 800.0) }
    fn node_contains(&self, _container: u64, _node: u64) -> bool { false }
    fn add_document_mousedown(&mut self) {}
    fn remove_document_mousedown(&mut self) {}
    fn add_document_keydown(&mut self) {}
    fn remove_document_keydown(&mut self) {}
    fn add_window_resize(&mut self) {}
    fn remove_window_resize(&mut self) {}
    fn add_window_blur(&mut self) {}
    fn remove_window_blur(&mut self) {}
}

#[derive(Clone, Debug, Default)]
pub struct AnchoredMenu {
    pub open: bool,
    pub menu_style: BTreeMap<String, String>,
    trigger: Option<u64>,
    listeners: bool,
    menu_node: Option<u64>,
    additional_menu_node: Option<u64>,
}

fn round_js(value: f64) -> f64 { (value + 0.5).floor() }

impl AnchoredMenu {
    pub fn new() -> Self { Self::default() }

    pub fn set_menu_nodes(&mut self, menu: Option<u64>, additional: Option<u64>) {
        self.menu_node = menu;
        self.additional_menu_node = additional;
    }

    fn remove_listeners(&mut self, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if !self.listeners { return; }
        dom.remove_document_mousedown();
        dom.remove_document_keydown();
        dom.remove_window_resize();
        dom.remove_window_blur();
        self.listeners = false;
    }

    fn add_listeners(&mut self, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if self.listeners { return; }
        dom.add_document_mousedown();
        dom.add_document_keydown();
        dom.add_window_resize();
        dom.add_window_blur();
        self.listeners = true;
    }

    pub fn close(&mut self, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if !self.open { return; }
        self.open = false;
        self.trigger = None;
        self.remove_listeners(dom);
    }

    pub fn on_resize_or_blur(&mut self, dom: &mut (impl AnchoredMenuDom + ?Sized)) { self.close(dom); }

    pub fn on_doc_mousedown(&mut self, target: u64, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if let Some(menu) = self.menu_node {
            if dom.node_contains(menu, target) { return; }
        }
        if let Some(additional) = self.additional_menu_node {
            if dom.node_contains(additional, target) { return; }
        }
        if let Some(trigger) = self.trigger {
            if dom.node_contains(trigger, target) { return; }
        }
        self.close(dom);
    }

    pub fn on_doc_keydown(&mut self, key: &str, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if key == "Escape" { self.close(dom); }
    }

    pub fn place(&mut self, x: f64, y: f64, opts: MenuPlacementOptions, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if !self.open {
            self.open = true;
            self.add_listeners(dom);
        }
        let (menu_h, menu_w) = dom.menu_size(self.menu_node, self.additional_menu_node);
        let (viewport_w, viewport_h) = dom.viewport();
        let mut top = y;
        let mut flipped = false;
        if top + menu_h > viewport_h - VIEWPORT_MARGIN {
            top = VIEWPORT_MARGIN.max(y - menu_h - opts.flip_above_gap.unwrap_or(0.0));
            flipped = true;
        }
        let mut left = match opts.align_right_to { Some(right) => right - menu_w, None => x };
        if left + menu_w > viewport_w - VIEWPORT_MARGIN {
            left = VIEWPORT_MARGIN.max(viewport_w - menu_w - VIEWPORT_MARGIN);
        }
        if left < VIEWPORT_MARGIN { left = VIEWPORT_MARGIN; }
        let origin_x = if opts.align_right_to.is_some() { "right" } else { "left" };
        let mut style = BTreeMap::new();
        style.insert("top".to_string(), format!("{}px", round_js(top)));
        style.insert("left".to_string(), format!("{}px", round_js(left)));
        style.insert("transformOrigin".to_string(), format!("{} {}", if flipped { "bottom" } else { "top" }, origin_x));
        style.insert("--menu-pop-shift".to_string(), if flipped { "2px" } else { "-2px" }.to_string());
        self.menu_style = style;
    }

    pub fn show(&mut self, trigger: u64, rect: MenuRect, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        self.trigger = Some(trigger);
        self.place(rect.left, rect.bottom + GAP, MenuPlacementOptions { flip_above_gap: Some(rect.height + GAP * 2.0), ..Default::default() }, dom);
    }

    pub fn show_anchored(&mut self, trigger: u64, rect: MenuRect, align_right: bool, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        self.trigger = Some(trigger);
        self.place(rect.left, rect.bottom + GAP, MenuPlacementOptions { flip_above_gap: Some(rect.height + GAP * 2.0), align_right_to: if align_right { Some(rect.right) } else { None } }, dom);
    }

    pub fn toggle(&mut self, trigger: u64, rect: MenuRect, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if self.open { self.close(dom); return; }
        self.show(trigger, rect, dom);
    }

    pub fn toggle_anchored(&mut self, trigger: u64, rect: MenuRect, align_right: bool, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        if self.open { self.close(dom); return; }
        self.show_anchored(trigger, rect, align_right, dom);
    }

    pub fn open_at(&mut self, x: f64, y: f64, dom: &mut (impl AnchoredMenuDom + ?Sized)) {
        self.trigger = None;
        self.place(x, y, MenuPlacementOptions::default(), dom);
    }

    pub fn dispose(&mut self, dom: &mut (impl AnchoredMenuDom + ?Sized)) { self.remove_listeners(dom); }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dom { menu: (f64, f64), viewport: (f64, f64), listens: u32 }
    impl AnchoredMenuDom for Dom {
        fn menu_size(&self, _: Option<u64>, _: Option<u64>) -> (f64, f64) { self.menu }
        fn viewport(&self) -> (f64, f64) { self.viewport }
        fn node_contains(&self, container: u64, node: u64) -> bool { container == node }
        fn add_document_mousedown(&mut self) { self.listens += 1; }
        fn remove_document_mousedown(&mut self) { self.listens -= 1; }
        fn add_document_keydown(&mut self) { self.listens += 1; }
        fn remove_document_keydown(&mut self) { self.listens -= 1; }
        fn add_window_resize(&mut self) { self.listens += 1; }
        fn remove_window_resize(&mut self) { self.listens -= 1; }
        fn add_window_blur(&mut self) { self.listens += 1; }
        fn remove_window_blur(&mut self) { self.listens -= 1; }
    }

    #[core::prelude::v1::test]
    fn places_closes_and_handles_outside_clicks() {
        let mut dom = Dom { menu: (100.0, 120.0), viewport: (500.0, 400.0), listens: 0 };
        let mut menu = AnchoredMenu::new();
        menu.set_menu_nodes(Some(10), Some(11));
        menu.open_at(450.0, 350.0, &mut dom);
        assert!(menu.open);
        assert_eq!(dom.listens, 4);
        assert_eq!(menu.menu_style["left"], "372px");
        assert_eq!(menu.menu_style["top"], "250px");
        assert_eq!(menu.menu_style["transformOrigin"], "bottom left");
        assert_eq!(menu.menu_style["--menu-pop-shift"], "2px");
        menu.on_doc_mousedown(10, &mut dom);
        assert!(menu.open);
        menu.on_doc_keydown("Enter", &mut dom);
        assert!(menu.open);
        menu.on_doc_keydown("Escape", &mut dom);
        assert!(!menu.open);
        assert_eq!(dom.listens, 0);
        let rect = MenuRect { left: 100.0, top: 100.0, right: 150.0, bottom: 130.0, width: 50.0, height: 30.0 };
        menu.show_anchored(20, rect, true, &mut dom);
        assert_eq!(menu.menu_style["transformOrigin"], "top right");
        assert_eq!(menu.menu_style["top"], "134px");
        assert_eq!(menu.menu_style["left"], "30px");
        menu.toggle(20, rect, &mut dom);
        assert!(!menu.open);
        menu.toggle(20, rect, &mut dom);
        assert!(menu.open);
        menu.dispose(&mut dom);
        assert_eq!(dom.listens, 0);
    }
}