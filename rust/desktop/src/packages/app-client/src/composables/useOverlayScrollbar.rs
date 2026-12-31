//! Port of `packages/app-client/src/composables/useOverlayScrollbar.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useOverlayScrollbar.ts";
pub const TS_LINES: usize = 170;
pub const SCROLL_IDLE_HIDE_MS: u64 = 900;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayScrollbarThumb {
    pub top: f64,
    pub height: f64,
}

pub fn overlay_scrollbar_thumb(
    scroll_top: f64,
    scroll_height: f64,
    client_height: f64,
    track_inset: f64,
    thumb_min: f64,
) -> Option<OverlayScrollbarThumb> {
    if scroll_height <= client_height + 1.0 { return None; }
    let track = client_height - track_inset * 2.0;
    if track <= 0.0 { return None; }
    let height = track.min(thumb_min.max((client_height / scroll_height) * track));
    let max_scroll = scroll_height - client_height;
    let top = track_inset + (scroll_top / max_scroll) * (track - height);
    Some(OverlayScrollbarThumb { top, height })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayWindowEventKind { PointerMove, PointerUp, PointerCancel }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayPointerEvent {
    pub pointer_id: i64,
    pub client_y: f64,
    pub target: Option<u64>,
}

pub trait OverlayScrollbarHost {
    fn scroll_top(&mut self, el: u64) -> f64;
    fn set_scroll_top(&mut self, el: u64, value: f64);
    fn scroll_height(&mut self, el: u64) -> f64;
    fn client_height(&mut self, el: u64) -> f64;
    fn offset_top(&mut self, el: u64) -> f64;
    fn css_number(&mut self, el: u64, name: &str) -> Option<f64>;
    fn prevent_default(&mut self, event_token: u64);
    fn set_pointer_capture(&mut self, target: Option<u64>, pointer_id: i64);
    fn add_window_listener(&mut self, el: u64, kind: OverlayWindowEventKind, drag_token: u64);
    fn remove_window_listener(&mut self, el: u64, kind: OverlayWindowEventKind, drag_token: u64);
    fn set_timeout(&mut self, delay_ms: u64, timer_token: u64);
    fn clear_timeout(&mut self, timer_token: u64);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopOverlayScrollbarHost {
    pub scroll_tops: std::collections::BTreeMap<u64, f64>,
    pub active_timers: std::collections::BTreeSet<u64>,
}

impl OverlayScrollbarHost for DesktopOverlayScrollbarHost {
    fn scroll_top(&mut self, el: u64) -> f64 { *self.scroll_tops.get(&el).unwrap_or(&0.0) }
    fn set_scroll_top(&mut self, el: u64, value: f64) { self.scroll_tops.insert(el, value); }
    fn scroll_height(&mut self, _el: u64) -> f64 { 0.0 }
    fn client_height(&mut self, _el: u64) -> f64 { 0.0 }
    fn offset_top(&mut self, _el: u64) -> f64 { 0.0 }
    fn css_number(&mut self, _el: u64, _name: &str) -> Option<f64> { None }
    fn prevent_default(&mut self, _event_token: u64) {}
    fn set_pointer_capture(&mut self, _target: Option<u64>, _pointer_id: i64) {}
    fn add_window_listener(&mut self, _el: u64, _kind: OverlayWindowEventKind, _drag_token: u64) {}
    fn remove_window_listener(&mut self, _el: u64, _kind: OverlayWindowEventKind, _drag_token: u64) {}
    fn set_timeout(&mut self, _delay_ms: u64, timer_token: u64) { self.active_timers.insert(timer_token); }
    fn clear_timeout(&mut self, timer_token: u64) { self.active_timers.remove(&timer_token); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayScrollbarDrag {
    pub el: u64,
    pub pointer_id: i64,
    pub start_y: f64,
    pub start_scroll_top: f64,
    pub track_range: f64,
    pub scroll_range: f64,
    pub drag_token: u64,
    pub active: bool,
}

impl OverlayScrollbarDrag {
    pub fn on_pointer_move(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent) {
        if event.pointer_id != self.pointer_id || self.track_range <= 0.0 { return; }
        let value = self.start_scroll_top + ((event.client_y - self.start_y) / self.track_range) * self.scroll_range;
        host.set_scroll_top(self.el, value);
    }

    pub fn on_pointer_up(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent, on_stop: &mut dyn FnMut()) {
        if event.pointer_id != self.pointer_id { return; }
        self.stop(host, on_stop);
    }

    pub fn stop(&mut self, host: &mut dyn OverlayScrollbarHost, on_stop: &mut dyn FnMut()) {
        if !self.active { return; }
        self.active = false;
        host.remove_window_listener(self.el, OverlayWindowEventKind::PointerUp, self.drag_token);
        host.remove_window_listener(self.el, OverlayWindowEventKind::PointerMove, self.drag_token);
        host.remove_window_listener(self.el, OverlayWindowEventKind::PointerCancel, self.drag_token);
        on_stop();
    }
}

pub fn drag_overlay_scrollbar_thumb(
    host: &mut dyn OverlayScrollbarHost,
    el: u64,
    event: &OverlayPointerEvent,
    event_token: u64,
    thumb_height: f64,
    track_inset: f64,
    drag_token: u64,
) -> OverlayScrollbarDrag {
    host.prevent_default(event_token);
    host.set_pointer_capture(event.target, event.pointer_id);
    let track_range = host.client_height(el) - track_inset * 2.0 - thumb_height;
    let scroll_range = host.scroll_height(el) - host.client_height(el);
    let start_y = event.client_y;
    let start_scroll_top = host.scroll_top(el);
    host.add_window_listener(el, OverlayWindowEventKind::PointerMove, drag_token);
    host.add_window_listener(el, OverlayWindowEventKind::PointerUp, drag_token);
    host.add_window_listener(el, OverlayWindowEventKind::PointerCancel, drag_token);
    OverlayScrollbarDrag { el, pointer_id: event.pointer_id, start_y, start_scroll_top, track_range, scroll_range, drag_token, active: true }
}

pub struct OverlayScrollbarController {
    pub scroll_el: Option<u64>,
    pub thumb: Option<OverlayScrollbarThumb>,
    pub list_hover: bool,
    pub thumb_hover: bool,
    pub scrolling: bool,
    pub dragging: bool,
    hide_timer: Option<u64>,
    next_timer: u64,
    next_drag_token: u64,
    active_drag: Option<OverlayScrollbarDrag>,
}

impl Default for OverlayScrollbarController {
    fn default() -> Self {
        Self { scroll_el: None, thumb: None, list_hover: false, thumb_hover: false, scrolling: false, dragging: false, hide_timer: None, next_timer: 0, next_drag_token: 0, active_drag: None }
    }
}

impl OverlayScrollbarController {
    pub fn new(scroll_el: Option<u64>) -> Self {
        Self { scroll_el, ..Self::default() }
    }

    pub fn thumb_visible(&self) -> bool {
        self.thumb.is_some() && (self.list_hover || self.thumb_hover || self.scrolling || self.dragging)
    }

    fn read_css_number(host: &mut dyn OverlayScrollbarHost, el: u64, name: &str, fallback: f64) -> f64 {
        Self::css_number(host, el, name, fallback)
    }

    fn css_number(host: &mut dyn OverlayScrollbarHost, el: u64, name: &str, fallback: f64) -> f64 {
        host.css_number(el, name).filter(|v| v.is_finite()).unwrap_or(fallback)
    }

    pub fn update(&mut self, host: &mut dyn OverlayScrollbarHost) {
        let Some(el) = self.scroll_el else { self.thumb = None; return; };
        let geometry = overlay_scrollbar_thumb(
            host.scroll_top(el),
            host.scroll_height(el),
            host.client_height(el),
            Self::css_number(host, el, "--overlay-scrollbar-track-inset", 0.0),
            Self::css_number(host, el, "--overlay-scrollbar-thumb-min", 24.0),
        );
        let next = geometry.map(|g| OverlayScrollbarThumb { top: host.offset_top(el) + g.top, height: g.height });
        if let (Some(prev), Some(next_value)) = (&self.thumb, &next) {
            if prev.top == next_value.top && prev.height == next_value.height { return; }
        }
        self.thumb = next;
    }

    pub fn mark_scrolling(&mut self, host: &mut dyn OverlayScrollbarHost) {
        self.scrolling = true;
        if let Some(timer) = self.hide_timer.take() { host.clear_timeout(timer); }
        self.next_timer += 1;
        let token = self.next_timer;
        self.hide_timer = Some(token);
        host.set_timeout(SCROLL_IDLE_HIDE_MS, token);
    }

    pub fn on_hide_timer(&mut self, token: u64) {
        if self.hide_timer == Some(token) {
            self.scrolling = false;
            self.hide_timer = None;
        }
    }

    pub fn on_thumb_pointer_down(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent, event_token: u64) {
        let (Some(el), Some(current)) = (self.scroll_el, self.thumb.clone()) else { return; };
        if let Some(mut drag) = self.active_drag.take() {
            let mut noop = || {};
            drag.stop(host, &mut noop);
        }
        self.dragging = true;
        let track_inset = Self::css_number(host, el, "--overlay-scrollbar-track-inset", 0.0);
        self.next_drag_token += 1;
        let token = self.next_drag_token;
        let drag = drag_overlay_scrollbar_thumb(host, el, event, event_token, current.height, track_inset, token);
        self.active_drag = Some(drag);
    }

    pub fn on_drag_pointer_move(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent) {
        if let Some(drag) = self.active_drag.as_mut() { drag.on_pointer_move(host, event); }
    }

    pub fn on_drag_pointer_up(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent) {
        let Some(mut drag) = self.active_drag.take() else { return; };
        let mut on_stop = || {};
        drag.on_pointer_up(host, event, &mut on_stop);
        if drag.active {
            self.active_drag = Some(drag);
        } else {
            self.dragging = false;
        }
    }

    pub fn on_drag_pointer_cancel(&mut self, host: &mut dyn OverlayScrollbarHost, event: &OverlayPointerEvent) {
        self.on_drag_pointer_up(host, event);
    }

    pub fn on_list_mouse_enter(&mut self) { self.list_hover = true; }
    pub fn on_list_mouse_leave(&mut self) { self.list_hover = false; }
    pub fn on_thumb_mouse_enter(&mut self) { self.thumb_hover = true; }
    pub fn on_thumb_mouse_leave(&mut self) { self.thumb_hover = false; }

    pub fn unmount(&mut self, host: &mut dyn OverlayScrollbarHost) {
        if let Some(timer) = self.hide_timer.take() { host.clear_timeout(timer); }
        if let Some(mut drag) = self.active_drag.take() {
            let mut noop = || {};
            drag.stop(host, &mut noop);
        }
        self.dragging = false;
    }
}

pub use OverlayScrollbarController as UseOverlayScrollbar;

pub fn use_overlay_scrollbar(scroll_el: Option<u64>) -> OverlayScrollbarController {
    OverlayScrollbarController::new(scroll_el)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Host {
        scroll_top: f64,
        scroll_height: f64,
        client_height: f64,
        offset_top: f64,
        css: HashMap<String, f64>,
        prevented: Vec<u64>,
        captured: Vec<(Option<u64>, i64)>,
        listeners: Vec<(u64, OverlayWindowEventKind, u64, bool)>,
        timers: Vec<(u64, u64, bool)>,
    }
    impl Host {
        fn new() -> Self {
            Self { scroll_top: 100.0, scroll_height: 1000.0, client_height: 200.0, offset_top: 30.0, css: HashMap::new(), prevented: vec![], captured: vec![], listeners: vec![], timers: vec![] }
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
        fn set_timeout(&mut self, delay: u64, token: u64) { self.timers.push((delay, token, true)); }
        fn clear_timeout(&mut self, token: u64) { self.timers.push((0, token, false)); }
    }

    #[core::prelude::v1::test]
    fn thumb_geometry() {
        assert!(overlay_scrollbar_thumb(0.0, 201.0, 200.0, 0.0, 24.0).is_none());
        assert!(overlay_scrollbar_thumb(0.0, 1000.0, 20.0, 10.0, 24.0).is_none());
        let g = overlay_scrollbar_thumb(100.0, 1000.0, 200.0, 2.0, 24.0).unwrap();
        assert!((g.height - 39.2).abs() < 1e-9);
        assert_eq!(g.top, 2.0 + (100.0 / 800.0) * (196.0 - g.height));
        let clamped = overlay_scrollbar_thumb(0.0, 100000.0, 200.0, 0.0, 24.0).unwrap();
        assert_eq!(clamped.height, 24.0);
    }

    #[core::prelude::v1::test]
    fn update_visibility_scrolling_and_unmount() {
        let mut host = Host::new();
        let mut ctrl = OverlayScrollbarController::new(Some(7));
        ctrl.update(&mut host);
        let thumb = ctrl.thumb.clone().unwrap();
        assert_eq!(thumb.top, 30.0 + (100.0 / 800.0) * (200.0 - 40.0));
        assert_eq!(thumb.height, 40.0);
        assert!(!ctrl.thumb_visible());
        ctrl.on_list_mouse_enter();
        assert!(ctrl.thumb_visible());
        ctrl.on_list_mouse_leave();
        assert!(!ctrl.thumb_visible());
        ctrl.on_thumb_mouse_enter();
        assert!(ctrl.thumb_visible());
        ctrl.on_thumb_mouse_leave();
        ctrl.mark_scrolling(&mut host);
        assert!(ctrl.scrolling);
        assert_eq!(host.timers, vec![(900, 1, true)]);
        ctrl.mark_scrolling(&mut host);
        assert!(host.timers.contains(&(0, 1, false)));
        ctrl.on_hide_timer(1);
        assert!(ctrl.scrolling);
        ctrl.on_hide_timer(2);
        assert!(!ctrl.scrolling);
        // unchanged geometry does not replace thumb
        host.scroll_top = 100.0;
        ctrl.update(&mut host);
        assert_eq!(ctrl.thumb, Some(thumb));
        host.scroll_height = 200.0;
        ctrl.update(&mut host);
        assert_eq!(ctrl.thumb, None);
        ctrl.mark_scrolling(&mut host);
        ctrl.unmount(&mut host);
        assert_eq!(host.timers.last(), Some(&(0, 3, false)));
        // no element clears thumb
        let mut ctrl2 = OverlayScrollbarController::new(None);
        ctrl2.thumb = Some(OverlayScrollbarThumb { top: 1.0, height: 2.0 });
        ctrl2.update(&mut host);
        assert_eq!(ctrl2.thumb, None);
    }

    #[core::prelude::v1::test]
    fn drag_moves_scroll_and_up_cleans_up() {
        let mut host = Host::new();
        let mut ctrl = OverlayScrollbarController::new(Some(7));
        ctrl.update(&mut host);
        let ev = OverlayPointerEvent { pointer_id: 4, client_y: 50.0, target: Some(70) };
        ctrl.on_thumb_pointer_down(&mut host, &ev, 9);
        assert_eq!(host.prevented, vec![9]);
        assert_eq!(host.captured, vec![(Some(70), 4)]);
        assert!(ctrl.dragging);
        assert_eq!(host.listeners.iter().filter(|l| l.3).count(), 3);
        ctrl.on_drag_pointer_move(&mut host, &OverlayPointerEvent { pointer_id: 5, client_y: 999.0, target: None });
        assert_eq!(host.scroll_top, 100.0);
        // track_range = 200 - 0 - 40 = 160; scroll_range = 800
        ctrl.on_drag_pointer_move(&mut host, &OverlayPointerEvent { pointer_id: 4, client_y: 90.0, target: None });
        assert_eq!(host.scroll_top, 100.0 + (40.0 / 160.0) * 800.0);
        ctrl.on_drag_pointer_up(&mut host, &OverlayPointerEvent { pointer_id: 5, client_y: 90.0, target: None });
        assert!(ctrl.dragging);
        ctrl.on_drag_pointer_up(&mut host, &OverlayPointerEvent { pointer_id: 4, client_y: 90.0, target: None });
        assert!(!ctrl.dragging);
        assert_eq!(host.listeners.iter().filter(|l| !l.3).count(), 3);
    }
}