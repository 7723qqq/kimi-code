//! Port of `packages/app-components/src/composer/menuScroll.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::VecDeque;

use crate::packages::app_client::src::composables::useOverlayScrollbar::{
    drag_overlay_scrollbar_thumb, overlay_scrollbar_thumb, OverlayPointerEvent, OverlayScrollbarDrag,
    OverlayScrollbarHost, OverlayScrollbarThumb,
};

pub const TS_SOURCE: &str = "packages/app-components/src/composer/menuScroll.ts";
pub const TS_LINES: usize = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMenuLayout { Popup, Sheet }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualViewportEvent { Resize, Scroll }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ComposerMenuRect { pub top: f64, pub left: f64, pub width: f64, pub height: f64, pub bottom: f64 }

pub trait ComposerMenuScrollHost: OverlayScrollbarHost {
    fn ensure_pointer_tracking(&mut self);
    fn menu_property_px(&mut self, menu: u64, property: &str) -> Option<f64>;
    fn menu_offset_parent(&mut self, menu: u64) -> Option<u64>;
    fn rect_of(&mut self, element: u64) -> ComposerMenuRect;
    fn hints_height_with_margin(&mut self, menu: u64) -> f64;
    fn head_offset_height(&mut self, head: Option<u64>) -> f64;
    fn scroll_max_height_cap(&mut self, scroll: u64, variable: &str) -> Option<f64>;
    fn visual_viewport_offset_top(&mut self) -> f64;
    fn option_rows(&mut self, scroll: u64) -> Vec<u64>;
    fn start_resize_observer(&mut self, token: u64);
    fn observe_resize(&mut self, token: u64, target: u64);
    fn disconnect_resize_observer(&mut self, token: u64);
    fn add_window_resize_listener(&mut self, token: u64);
    fn remove_window_resize_listener(&mut self, token: u64);
    fn add_visual_viewport_listener(&mut self, kind: VisualViewportEvent, token: u64);
    fn remove_visual_viewport_listener(&mut self, kind: VisualViewportEvent, token: u64);
}

#[derive(Default)]
pub struct DesktopComposerMenuScrollHost {
    pub scroll_tops: std::collections::BTreeMap<u64, f64>,
    pub active_timers: std::collections::BTreeSet<u64>,
}

impl OverlayScrollbarHost for DesktopComposerMenuScrollHost {
    fn scroll_top(&mut self, el: u64) -> f64 { *self.scroll_tops.get(&el).unwrap_or(&0.0) }
    fn set_scroll_top(&mut self, el: u64, value: f64) { self.scroll_tops.insert(el, value); }
    fn scroll_height(&mut self, _el: u64) -> f64 { 0.0 }
    fn client_height(&mut self, _el: u64) -> f64 { 0.0 }
    fn offset_top(&mut self, _el: u64) -> f64 { 0.0 }
    fn css_number(&mut self, _el: u64, _name: &str) -> Option<f64> { None }
    fn prevent_default(&mut self, _event_token: u64) {}
    fn set_pointer_capture(&mut self, _target: Option<u64>, _pointer_id: i64) {}
    fn add_window_listener(&mut self, _el: u64, _kind: crate::packages::app_client::src::composables::useOverlayScrollbar::OverlayWindowEventKind, _drag_token: u64) {}
    fn remove_window_listener(&mut self, _el: u64, _kind: crate::packages::app_client::src::composables::useOverlayScrollbar::OverlayWindowEventKind, _drag_token: u64) {}
    fn set_timeout(&mut self, _delay_ms: u64, timer_token: u64) { self.active_timers.insert(timer_token); }
    fn clear_timeout(&mut self, timer_token: u64) { self.active_timers.remove(&timer_token); }
}

impl ComposerMenuScrollHost for DesktopComposerMenuScrollHost {
    fn ensure_pointer_tracking(&mut self) {}
    fn menu_property_px(&mut self, _menu: u64, _property: &str) -> Option<f64> { None }
    fn menu_offset_parent(&mut self, _menu: u64) -> Option<u64> { None }
    fn rect_of(&mut self, _element: u64) -> ComposerMenuRect { ComposerMenuRect::default() }
    fn hints_height_with_margin(&mut self, _menu: u64) -> f64 { 0.0 }
    fn head_offset_height(&mut self, _head: Option<u64>) -> f64 { 0.0 }
    fn scroll_max_height_cap(&mut self, _scroll: u64, _variable: &str) -> Option<f64> { None }
    fn visual_viewport_offset_top(&mut self) -> f64 { 0.0 }
    fn option_rows(&mut self, _scroll: u64) -> Vec<u64> { Vec::new() }
    fn start_resize_observer(&mut self, _token: u64) {}
    fn observe_resize(&mut self, _token: u64, _target: u64) {}
    fn disconnect_resize_observer(&mut self, _token: u64) {}
    fn add_window_resize_listener(&mut self, _token: u64) {}
    fn remove_window_resize_listener(&mut self, _token: u64) {}
    fn add_visual_viewport_listener(&mut self, _kind: VisualViewportEvent, _token: u64) {}
    fn remove_visual_viewport_listener(&mut self, _kind: VisualViewportEvent, _token: u64) {}
}

pub struct ComposerMenuScrollOptions {
    pub layout: Box<dyn FnMut() -> ComposerMenuLayout>,
    pub items: Box<dyn FnMut() -> usize>,
    pub active_index: Box<dyn FnMut() -> usize>,
    pub max_height_var: String,
    pub head_el: Option<u64>,
    pub on_hover: Box<dyn FnMut(usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuTick { ClampScroll, UpdateAndScrollActive, ScrollActive }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListenerKind { WindowResize, VvResize, VvScroll }

pub struct ComposerMenuScrollController {
    options: ComposerMenuScrollOptions,
    pub scroll_el: Option<u64>,
    pub menu_el: Option<u64>,
    pub scrolled_up: bool,
    pub can_scroll_down: bool,
    pub thumb: Option<OverlayScrollbarThumb>,
    pub scroll_max_height: String,
    resize_observer_token: Option<u64>,
    active_thumb_drag: Option<OverlayScrollbarDrag>,
    next_drag_token: u64,
    listener_token: u64,
    ticks: VecDeque<MenuTick>,
    mounted: bool,
    registered_listeners: Vec<(ListenerKind, u64)>,
}

impl ComposerMenuScrollController {
    pub fn new(options: ComposerMenuScrollOptions) -> Self {
        Self {
            options, scroll_el: None, menu_el: None, scrolled_up: false, can_scroll_down: false,
            thumb: None, scroll_max_height: String::new(), resize_observer_token: None,
            active_thumb_drag: None, next_drag_token: 0, listener_token: 0, ticks: VecDeque::new(), mounted: false,
            registered_listeners: Vec::new(),
        }
    }

    pub fn layout(&mut self) -> ComposerMenuLayout { (self.options.layout)() }
    pub fn show_hints(&mut self) -> bool { self.layout() == ComposerMenuLayout::Popup && (self.options.items)() > 0 }

    fn css_number(host: &mut dyn ComposerMenuScrollHost, el: u64, name: &str, fallback: f64) -> f64 {
        host.css_number(el, name).filter(|v| v.is_finite() && *v != 0.0).unwrap_or(fallback)
    }

    fn position_value(host: &mut dyn ComposerMenuScrollHost, el: u64, property: &str, fallback: f64) -> f64 {
        host.menu_property_px(el, property).filter(|v| v.is_finite() && *v != 0.0).unwrap_or(fallback)
    }

    pub fn update_scroll_state(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        let Some(el) = self.scroll_el else { return; };
        let scroll_top = host.scroll_top(el);
        let client_height = host.client_height(el);
        let scroll_height = host.scroll_height(el);
        self.scrolled_up = scroll_top > 0.0;
        self.can_scroll_down = scroll_top + client_height < scroll_height - 1.0;
        let geometry = overlay_scrollbar_thumb(
            scroll_top,
            scroll_height,
            client_height,
            Self::css_number(host, el, "--menu-scrollbar-track-inset", 0.0),
            Self::css_number(host, el, "--menu-scrollbar-thumb-min", 24.0),
        );
        let offset_top = host.offset_top(el);
        self.thumb = geometry.map(|g| OverlayScrollbarThumb { top: offset_top + g.top, height: g.height });
    }

    pub fn on_scroll(&mut self, host: &mut dyn ComposerMenuScrollHost) { self.update_scroll_state(host); }

    pub fn on_row_pointer_move(&mut self, _event: &OverlayPointerEvent, synthetic: bool, index: usize) {
        if synthetic { return; }
        (self.options.on_hover)(index);
    }

    pub fn on_menu_mouse_down(&mut self, host: &mut dyn ComposerMenuScrollHost, event_token: u64) {
        if self.layout() == ComposerMenuLayout::Popup { host.prevent_default(event_token); }
    }

    pub fn mask_image(&self) -> Option<String> {
        let fade = "var(--menu-scroll-fade)";
        match (self.scrolled_up, self.can_scroll_down) {
            (true, true) => Some(format!("linear-gradient(to bottom, transparent 0, black {fade}, black calc(100% - {fade}), transparent 100%)")),
            (true, false) => Some(format!("linear-gradient(to bottom, transparent, black {fade})")),
            (false, true) => Some(format!("linear-gradient(to top, transparent, black {fade})")),
            (false, false) => None,
        }
    }

    pub fn clamp_scroll_to_viewport(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        let (Some(menu), Some(scroll)) = (self.menu_el, self.scroll_el) else { return; };
        let Some(parent) = host.menu_offset_parent(menu) else { return; };
        let gap = Self::position_value(host, menu, "--space-2", 8.0);
        let margin = Self::position_value(host, menu, "--space-2", 8.0);
        let hints_height = host.hints_height_with_margin(menu);
        let padding_top = host.menu_property_px(menu, "paddingTop").filter(|v| v.is_finite()).unwrap_or(0.0);
        let padding_bottom = host.menu_property_px(menu, "paddingBottom").filter(|v| v.is_finite()).unwrap_or(0.0);
        let chrome = padding_top + padding_bottom + hints_height + host.head_offset_height(self.options.head_el);
        let cap = match host.scroll_max_height_cap(scroll, &self.options.max_height_var) {
            Some(value) if value.is_finite() && value != 0.0 => value,
            _ => f64::INFINITY,
        };
        let viewport_top = host.visual_viewport_offset_top();
        let available = host.rect_of(parent).top - viewport_top - gap - margin - chrome;
        let raw = cap.min(available).floor().max(0.0);
        self.scroll_max_height = format!("{}px", raw as i64);
        self.ticks.push_back(MenuTick::UpdateAndScrollActive);
    }

    pub fn scroll_active_into_view(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        let Some(el) = self.scroll_el else { return; };
        let rows = host.option_rows(el);
        let active = (self.options.active_index)();
        let Some(row) = rows.get(active).copied() else { return; };
        let el_rect = host.rect_of(el);
        let row_rect = host.rect_of(row);
        let scroll_top = host.scroll_top(el);
        let client_height = host.client_height(el);
        let top = row_rect.top - el_rect.top + scroll_top;
        let bottom = top + row_rect.height;
        if top < scroll_top {
            host.set_scroll_top(el, top);
        } else if bottom > scroll_top + client_height {
            host.set_scroll_top(el, bottom - client_height);
        }
    }

    pub fn refit_popup(&mut self) {
        if (self.options.layout)() == ComposerMenuLayout::Popup {
            self.ticks.push_back(MenuTick::ClampScroll);
        }
    }

    pub fn flush_ticks(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        while let Some(tick) = self.ticks.pop_front() {
            match tick {
                MenuTick::ClampScroll => self.clamp_scroll_to_viewport(host),
                MenuTick::UpdateAndScrollActive => {
                    self.update_scroll_state(host);
                    self.scroll_active_into_view(host);
                }
                MenuTick::ScrollActive => self.scroll_active_into_view(host),
            }
        }
    }

    fn register_listener(&mut self, host: &mut dyn ComposerMenuScrollHost, kind: ListenerKind) {
        self.listener_token += 1;
        let token = self.listener_token;
        match kind {
            ListenerKind::WindowResize => host.add_window_resize_listener(token),
            ListenerKind::VvResize => host.add_visual_viewport_listener(VisualViewportEvent::Resize, token),
            ListenerKind::VvScroll => host.add_visual_viewport_listener(VisualViewportEvent::Scroll, token),
        }
        self.registered_listeners.push((kind, token));
    }

    pub fn mount(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        self.mounted = true;
        host.ensure_pointer_tracking();
        if self.layout() == ComposerMenuLayout::Sheet {
            self.update_scroll_state(host);
            if let Some(scroll) = self.scroll_el {
                self.listener_token += 1;
                let token = self.listener_token;
                self.resize_observer_token = Some(token);
                host.start_resize_observer(token);
                host.observe_resize(token, scroll);
            }
            return;
        }
        self.clamp_scroll_to_viewport(host);
        self.update_scroll_state(host);
        if let Some(scroll) = self.scroll_el {
            self.listener_token += 1;
            let token = self.listener_token;
            self.resize_observer_token = Some(token);
            host.start_resize_observer(token);
            host.observe_resize(token, scroll);
            if let Some(menu) = self.menu_el {
                if let Some(parent) = host.menu_offset_parent(menu) {
                    host.observe_resize(token, parent);
                }
            }
        }
        self.register_listener(host, ListenerKind::WindowResize);
        self.register_listener(host, ListenerKind::VvResize);
        self.register_listener(host, ListenerKind::VvScroll);
    }

    pub fn on_resize_entry(&mut self, host: &mut dyn ComposerMenuScrollHost, target: u64) {
        if Some(target) == self.scroll_el {
            self.update_scroll_state(host);
        } else {
            self.clamp_scroll_to_viewport(host);
        }
    }

    pub fn on_window_resize(&mut self, host: &mut dyn ComposerMenuScrollHost) { self.clamp_scroll_to_viewport(host); }

    pub fn unmount(&mut self, host: &mut dyn ComposerMenuScrollHost) {
        if let Some(token) = self.resize_observer_token.take() { host.disconnect_resize_observer(token); }
        if let Some(mut drag) = self.active_thumb_drag.take() {
            let mut noop = || {};
            drag.stop(host, &mut noop);
        }
        for (kind, token) in self.registered_listeners.drain(..) {
            match kind {
                ListenerKind::WindowResize => host.remove_window_resize_listener(token),
                ListenerKind::VvResize => host.remove_visual_viewport_listener(VisualViewportEvent::Resize, token),
                ListenerKind::VvScroll => host.remove_visual_viewport_listener(VisualViewportEvent::Scroll, token),
            }
        }
        self.mounted = false;
    }

    pub fn on_thumb_pointer_down(&mut self, host: &mut dyn ComposerMenuScrollHost, event: &OverlayPointerEvent, event_token: u64) {
        let (Some(el), Some(current)) = (self.scroll_el, self.thumb.clone()) else { return; };
        if let Some(mut drag) = self.active_thumb_drag.take() {
            let mut noop = || {};
            drag.stop(host, &mut noop);
        }
        let inset = Self::css_number(host, el, "--menu-scrollbar-track-inset", 0.0);
        self.next_drag_token += 1;
        let token = self.next_drag_token;
        self.active_thumb_drag = Some(drag_overlay_scrollbar_thumb(host, el, event, event_token, current.height, inset, token));
    }

    pub fn on_thumb_drag_pointer_move(&mut self, host: &mut dyn ComposerMenuScrollHost, event: &OverlayPointerEvent) {
        if let Some(drag) = self.active_thumb_drag.as_mut() { drag.on_pointer_move(host, event); }
    }

    pub fn on_thumb_drag_pointer_up(&mut self, host: &mut dyn ComposerMenuScrollHost, event: &OverlayPointerEvent) {
        let Some(mut drag) = self.active_thumb_drag.take() else { return; };
        let mut noop = || {};
        drag.on_pointer_up(host, event, &mut noop);
        if drag.active { self.active_thumb_drag = Some(drag); }
    }

    pub fn on_thumb_drag_pointer_cancel(&mut self, host: &mut dyn ComposerMenuScrollHost, event: &OverlayPointerEvent) {
        self.on_thumb_drag_pointer_up(host, event);
    }

    pub fn on_active_index_change(&mut self) { self.ticks.push_back(MenuTick::ScrollActive); }
    pub fn on_content_change(&mut self) { self.ticks.push_back(MenuTick::UpdateAndScrollActive); }
    pub fn is_mounted(&self) -> bool { self.mounted }
}

pub fn use_composer_menu_scroll(options: ComposerMenuScrollOptions) -> ComposerMenuScrollController {
    ComposerMenuScrollController::new(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::useOverlayScrollbar::OverlayWindowEventKind;
    use std::collections::HashMap;

    struct Host {
        scroll_top: f64,
        scroll_height: f64,
        client_height: f64,
        offset_top: f64,
        css: HashMap<String, f64>,
        menu_props: HashMap<String, f64>,
        parent_top: f64,
        cap: Option<f64>,
        hints: f64,
        head: f64,
        viewport_top: f64,
        rows: Vec<u64>,
        rects: HashMap<u64, ComposerMenuRect>,
        pointer_tracking: usize,
        prevented: Vec<u64>,
        captured: Vec<(Option<u64>, i64)>,
        listeners: Vec<(u64, OverlayWindowEventKind, u64, bool)>,
        observers: Vec<(u64, Option<u64>)>,
        window_resizes: Vec<u64>,
        vv: Vec<(VisualViewportEvent, u64)>,
        removed_window: Vec<u64>,
        removed_vv: Vec<(VisualViewportEvent, u64)>,
    }
    impl Host {
        fn new() -> Self {
            let mut rects = HashMap::new();
            rects.insert(3, ComposerMenuRect { top: 0.0, left: 0.0, width: 200.0, height: 100.0, bottom: 100.0 });
            rects.insert(4, ComposerMenuRect { top: 40.0, left: 0.0, width: 200.0, height: 30.0, bottom: 70.0 });
            rects.insert(5, ComposerMenuRect { top: 140.0, left: 0.0, width: 200.0, height: 30.0, bottom: 170.0 });
            Self {
                scroll_top: 0.0, scroll_height: 300.0, client_height: 100.0, offset_top: 5.0, css: HashMap::new(),
                menu_props: HashMap::from([("paddingTop".into(), 4.0), ("paddingBottom".into(), 6.0)]),
                parent_top: 500.0, cap: Some(250.0), hints: 20.0, head: 30.0, viewport_top: 10.0,
                rows: vec![4, 5], rects, pointer_tracking: 0, prevented: vec![], captured: vec![], listeners: vec![],
                observers: vec![], window_resizes: vec![], vv: vec![], removed_window: vec![], removed_vv: vec![],
            }
        }
    }
    impl OverlayScrollbarHost for Host {
        fn scroll_top(&mut self, _: u64) -> f64 { self.scroll_top }
        fn set_scroll_top(&mut self, _: u64, value: f64) { self.scroll_top = value; }
        fn scroll_height(&mut self, _: u64) -> f64 { self.scroll_height }
        fn client_height(&mut self, _: u64) -> f64 { self.client_height }
        fn offset_top(&mut self, _: u64) -> f64 { self.offset_top }
        fn css_number(&mut self, _: u64, name: &str) -> Option<f64> { self.css.get(name).copied() }
        fn prevent_default(&mut self, token: u64) { self.prevented.push(token); }
        fn set_pointer_capture(&mut self, target: Option<u64>, id: i64) { self.captured.push((target, id)); }
        fn add_window_listener(&mut self, el: u64, kind: OverlayWindowEventKind, token: u64) { self.listeners.push((el, kind, token, true)); }
        fn remove_window_listener(&mut self, el: u64, kind: OverlayWindowEventKind, token: u64) { self.listeners.push((el, kind, token, false)); }
        fn set_timeout(&mut self, _: u64, _: u64) {}
        fn clear_timeout(&mut self, _: u64) {}
    }
    impl ComposerMenuScrollHost for Host {
        fn ensure_pointer_tracking(&mut self) { self.pointer_tracking += 1; }
        fn menu_property_px(&mut self, _: u64, property: &str) -> Option<f64> { self.menu_props.get(property).copied() }
        fn menu_offset_parent(&mut self, _: u64) -> Option<u64> { Some(2) }
        fn rect_of(&mut self, element: u64) -> ComposerMenuRect {
            if element == 2 { return ComposerMenuRect { top: self.parent_top, left: 0.0, width: 300.0, height: 300.0, bottom: self.parent_top + 300.0 }; }
            self.rects.get(&element).copied().unwrap_or_default()
        }
        fn hints_height_with_margin(&mut self, _: u64) -> f64 { self.hints }
        fn head_offset_height(&mut self, _: Option<u64>) -> f64 { self.head }
        fn scroll_max_height_cap(&mut self, _: u64, _: &str) -> Option<f64> { self.cap }
        fn visual_viewport_offset_top(&mut self) -> f64 { self.viewport_top }
        fn option_rows(&mut self, _: u64) -> Vec<u64> { self.rows.clone() }
        fn start_resize_observer(&mut self, token: u64) { self.observers.push((token, None)); }
        fn observe_resize(&mut self, token: u64, target: u64) {
            if let Some(entry) = self.observers.iter_mut().find(|e| e.0 == token) { entry.1 = Some(target); }
        }
        fn disconnect_resize_observer(&mut self, token: u64) { self.observers.push((token, None)); self.removed_window.push(token); }
        fn add_window_resize_listener(&mut self, token: u64) { self.window_resizes.push(token); }
        fn remove_window_resize_listener(&mut self, token: u64) { self.removed_window.push(1000 + token); }
        fn add_visual_viewport_listener(&mut self, kind: VisualViewportEvent, token: u64) { self.vv.push((kind, token)); }
        fn remove_visual_viewport_listener(&mut self, kind: VisualViewportEvent, token: u64) { self.removed_vv.push((kind, token)); }
    }

    fn options(layout: ComposerMenuLayout) -> ComposerMenuScrollOptions {
        ComposerMenuScrollOptions {
            layout: Box::new(move || layout),
            items: Box::new(|| 3),
            active_index: Box::new(|| 1),
            max_height_var: "--menu-max-h".into(),
            head_el: Some(8),
            on_hover: Box::new(|_| {}),
        }
    }

    #[core::prelude::v1::test]
    fn popup_mount_clamps_and_scrolls_active_row_into_view() {
        let mut host = Host::new();
        let mut ctrl = ComposerMenuScrollController::new(options(ComposerMenuLayout::Popup));
        ctrl.scroll_el = Some(3);
        ctrl.menu_el = Some(1);
        assert!(ctrl.show_hints());
        ctrl.mount(&mut host);
        assert_eq!(host.pointer_tracking, 1);
        assert_eq!(ctrl.scroll_max_height, "250px");
        assert_eq!(host.observers, vec![(1, Some(2))]);
        assert_eq!(host.window_resizes, vec![2]);
        assert_eq!(host.vv, vec![(VisualViewportEvent::Resize, 3), (VisualViewportEvent::Scroll, 4)]);
        assert_eq!(ctrl.thumb.clone().unwrap().height, 100.0 / 300.0 * 100.0);
        ctrl.flush_ticks(&mut host);
        // active row 5 bottom 170 > scrollTop0 + clientHeight100 -> scrollTop = 70
        assert_eq!(host.scroll_top, 70.0);
        assert!(ctrl.can_scroll_down);
        ctrl.on_scroll(&mut host);
        assert!(ctrl.scrolled_up);
        assert!(ctrl.can_scroll_down);
        assert_eq!(ctrl.mask_image().as_deref(), Some("linear-gradient(to bottom, transparent 0, black var(--menu-scroll-fade), black calc(100% - var(--menu-scroll-fade)), transparent 100%)"));
        // active row 4 top = 40-0+70=110 > scrollTop70 and bottom140 <= 70+100 => no change
        host.scroll_top = 0.0;
        host.rects.insert(4, ComposerMenuRect { top: 40.0, left: 0.0, width: 200.0, height: 30.0, bottom: 70.0 });
        host.rows = vec![4, 4];
        ctrl.on_active_index_change();
        ctrl.flush_ticks(&mut host);
        assert_eq!(host.scroll_top, 0.0);
        // window resize clamps cap smaller via available
        host.cap = None;
        host.parent_top = 120.0;
        ctrl.on_window_resize(&mut host);
        // available = 120 - 10 - 8 - 8 - (4+6+20+30)=34 -> 34px
        assert_eq!(ctrl.scroll_max_height, "34px");
        // negative available clamps 0
        host.parent_top = 0.0;
        ctrl.on_window_resize(&mut host);
        assert_eq!(ctrl.scroll_max_height, "0px");
        ctrl.unmount(&mut host);
        assert!(!ctrl.is_mounted());
        assert_eq!(host.removed_vv.len(), 2);
    }

    #[core::prelude::v1::test]
    fn sheet_mount_observes_scroll_only_and_row_hover_and_mouse_down() {
        let mut host = Host::new();
        let hovered = std::rc::Rc::new(std::cell::RefCell::new(vec![0usize; 0]));
        let h = hovered.clone();
        let mut opts = options(ComposerMenuLayout::Sheet);
        opts.on_hover = Box::new(move |i| h.borrow_mut().push(i));
        let mut ctrl = ComposerMenuScrollController::new(opts);
        ctrl.scroll_el = Some(3);
        ctrl.menu_el = Some(1);
        assert!(!ctrl.show_hints());
        ctrl.mount(&mut host);
        assert_eq!(host.observers, vec![(1, Some(3))]);
        assert!(host.window_resizes.is_empty());
        ctrl.on_row_pointer_move(&OverlayPointerEvent::default(), true, 2);
        ctrl.on_row_pointer_move(&OverlayPointerEvent::default(), false, 2);
        assert_eq!(*hovered.borrow(), vec![2]);
        ctrl.on_menu_mouse_down(&mut host, 77);
        assert!(host.prevented.is_empty());
        ctrl.on_resize_entry(&mut host, 3);
        assert!(ctrl.thumb.is_some());
        ctrl.unmount(&mut host);
    }

    #[core::prelude::v1::test]
    fn thumb_drag_updates_scroll_and_stops() {
        let mut host = Host::new();
        let mut ctrl = ComposerMenuScrollController::new(options(ComposerMenuLayout::Popup));
        ctrl.scroll_el = Some(3);
        ctrl.menu_el = Some(1);
        ctrl.mount(&mut host);
        ctrl.flush_ticks(&mut host);
        let ev = OverlayPointerEvent { pointer_id: 7, client_y: 100.0, target: Some(55) };
        ctrl.on_thumb_pointer_down(&mut host, &ev, 44);
        assert_eq!(host.prevented, vec![44]);
        // track_range = 100 - 0 - thumbHeight(33.333) = 66.667, scroll_range = 200
        ctrl.on_thumb_drag_pointer_move(&mut host, &OverlayPointerEvent { pointer_id: 7, client_y: 100.0 + 66.6666666666667 / 2.0, target: None });
        assert!((host.scroll_top - (70.0 + 100.0)).abs() < 0.01);
        ctrl.on_thumb_drag_pointer_up(&mut host, &OverlayPointerEvent { pointer_id: 7, client_y: 0.0, target: None });
        assert!(ctrl.active_thumb_drag.is_none());
        assert_eq!(host.listeners.iter().filter(|l| !l.3).count(), 3);
    }
}
