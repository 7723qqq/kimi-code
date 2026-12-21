//! Port of `packages/app-client/src/composables/usePointerDragSession.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePointerDragSession.ts";
pub const TS_LINES: usize = 147;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerDragPoint { pub x: f64, pub y: f64 }

#[derive(Clone, Debug, PartialEq)]
pub struct PointerDragStart<T> { pub data: T, pub handle: u64, pub origin: PointerDragPoint, pub point: PointerDragPoint }

#[derive(Clone, Debug, PartialEq)]
pub struct PointerEventLite { pub pointer_id: i64, pub client_x: f64, pub client_y: f64, pub pointer_type: String, pub button: i32, pub is_primary: bool, pub current_target: Option<u64>, pub prevent_default: bool }

pub trait PointerDragHost {
    fn add_window_listener(&mut self, kind: &str, passive: bool);
    fn remove_window_listener(&mut self, kind: &str);
    fn has_pointer_capture(&self, handle: u64, pointer_id: i64) -> bool;
    fn release_pointer_capture(&mut self, handle: u64, pointer_id: i64);
    fn set_pointer_capture(&mut self, handle: u64, pointer_id: i64);
    fn blur(&mut self, handle: u64);
    fn add_lost_capture_listener(&mut self, handle: u64);
    fn remove_lost_capture_listener(&mut self, handle: u64);
    fn set_click_timer(&mut self) -> u64;
    fn clear_click_timer(&mut self, timer: u64);
}

pub struct PointerDragSession<T> {
    threshold: f64,
    allow_touch: bool,
    enabled: Option<Box<dyn Fn() -> bool>>,
    begin: Box<dyn FnMut(&PointerDragStart<T>) -> bool>,
    on_move: Box<dyn FnMut(PointerDragPoint)>,
    end: Box<dyn FnMut(bool, PointerDragPoint)>,
    pub active: bool,
    pointer: Option<(i64, T, u64, PointerDragPoint)>,
    last: PointerDragPoint,
    suppress_click: bool,
    click_timer: Option<u64>,
}

impl<T: Clone> PointerDragSession<T> {
    pub fn new(threshold: Option<f64>, allow_touch: bool, enabled: Option<Box<dyn Fn() -> bool>>,
        begin: Box<dyn FnMut(&PointerDragStart<T>) -> bool>, on_move: Box<dyn FnMut(PointerDragPoint)>, end: Box<dyn FnMut(bool, PointerDragPoint)>) -> Self
    {
        Self { threshold: threshold.unwrap_or(4.0), allow_touch, enabled, begin, on_move, end, active: false, pointer: None, last: PointerDragPoint::default(), suppress_click: false, click_timer: None }
    }

    fn teardown(&mut self, host: &mut dyn PointerDragHost) -> Option<(u64, i64)> {
        let previous = self.pointer.take();
        if let Some((id, _, handle, _)) = &previous {
            host.remove_lost_capture_listener(*handle);
            if host.has_pointer_capture(*handle, *id) { host.release_pointer_capture(*handle, *id); }
        }
        for kind in ["pointermove", "pointerup", "pointercancel", "keydown", "blur"] { host.remove_window_listener(kind); }
        previous.map(|(id, _, handle, _)| (handle, id))
    }

    fn finish(&mut self, dropped: bool, host: &mut dyn PointerDragHost) {
        let was_active = self.active;
        self.teardown(host);
        self.active = false;
        if !was_active { return; }
        self.suppress_click = true;
        if let Some(timer) = self.click_timer.take() { host.clear_click_timer(timer); }
        self.click_timer = Some(host.set_click_timer());
        (self.end)(dropped, self.last);
    }

    pub fn on_move(&mut self, event: PointerEventLite, host: &mut dyn PointerDragHost) {
        let Some(pointer_id) = self.pointer.as_ref().map(|p| p.0) else { return; };
        if pointer_id != event.pointer_id { return; }
        self.last = PointerDragPoint { x: event.client_x, y: event.client_y };
        if !self.active {
            let (_, _, handle, origin) = self.pointer.as_ref().unwrap();
            let (handle, origin) = (*handle, *origin);
            if ((self.last.x - origin.x).powi(2) + (self.last.y - origin.y).powi(2)).sqrt() <= self.threshold { return; }
            let started = {
                let (_, data, _, _) = self.pointer.as_ref().unwrap();
                (self.begin)(&PointerDragStart { data: data.clone(), handle, origin, point: self.last })
            };
            if !started { let _ = self.teardown(host); return; }
            self.active = true;
            host.blur(handle);
            host.set_pointer_capture(handle, pointer_id);
            host.add_lost_capture_listener(handle);
        }
        (self.on_move)(self.last);
    }

    pub fn on_up(&mut self, event: PointerEventLite, host: &mut dyn PointerDragHost) {
        if self.pointer.as_ref().map(|p| p.0) != Some(event.pointer_id) { return; }
        self.last = PointerDragPoint { x: event.client_x, y: event.client_y };
        self.finish(true, host);
    }

    pub fn on_cancel(&mut self, host: &mut dyn PointerDragHost) { self.finish(false, host); }

    pub fn on_pointer_cancel(&mut self, event: PointerEventLite, host: &mut dyn PointerDragHost) {
        if self.pointer.as_ref().map(|p| p.0) == Some(event.pointer_id) { self.finish(false, host); }
    }

    pub fn on_keydown(&mut self, key: &str, is_composing: bool, host: &mut dyn PointerDragHost) -> bool {
        if key != "Escape" || is_composing { return false; }
        self.finish(false, host);
        true
    }

    pub fn on_pointer_down(&mut self, event: PointerEventLite, data: T, host: &mut dyn PointerDragHost) -> bool {
        if (event.pointer_type == "touch" && !self.allow_touch) || event.button != 0 || !event.is_primary || self.enabled.as_ref().is_some_and(|f| !f()) { return false; }
        let Some(handle) = event.current_target else { return false; };
        self.finish(false, host);
        if let Some(timer) = self.click_timer.take() { host.clear_click_timer(timer); }
        self.suppress_click = false;
        self.last = PointerDragPoint { x: event.client_x, y: event.client_y };
        self.pointer = Some((event.pointer_id, data, handle, self.last));
        host.add_window_listener("pointermove", true);
        for kind in ["pointerup", "pointercancel", "keydown", "blur"] { host.add_window_listener(kind, false); }
        true
    }

    pub fn cancel(&mut self, host: &mut dyn PointerDragHost) { self.finish(false, host); }

    pub fn consume_click(&mut self) -> bool {
        let consumed = self.suppress_click;
        self.suppress_click = false;
        consumed
    }

    pub fn expire_click_timer(&mut self, timer: u64) {
        if self.click_timer == Some(timer) { self.click_timer = None; self.suppress_click = false; }
    }

    pub fn dispose(&mut self, host: &mut dyn PointerDragHost) {
        self.finish(false, host);
        if let Some(timer) = self.click_timer.take() { host.clear_click_timer(timer); }
    }

    pub fn pending(&self) -> bool { self.pointer.is_some() }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraggedElementSettlement { pub tx: i32, pub ty: i32, pub duration_ms: u64, pub easing: String }

fn parse_duration(duration: &str) -> Option<u64> {
    let trimmed = duration.trim();
    let number = trimmed.trim_end_matches("ms").trim_end_matches('s').parse::<f64>().ok()?;
    if !number.is_finite() { return None; }
    let ms = number * if trimmed.ends_with("ms") { 1.0 } else { 1000.0 };
    if ms <= 0.0 { None } else { Some(ms.round() as u64) }
}

pub fn settle_dragged_element(connected: bool, can_animate: bool, prefers_reduced_motion: bool, dx: f64, dy: f64, duration_prop: &str, ease_prop: &str) -> Option<DraggedElementSettlement> {
    if !connected || !can_animate || prefers_reduced_motion { return None; }
    if dx.abs() < 1.0 && dy.abs() < 1.0 { return None; }
    let ms = parse_duration(duration_prop)?;
    let easing = if ease_prop.trim().is_empty() { "ease-in-out".to_string() } else { ease_prop.trim().to_string() };
    Some(DraggedElementSettlement { tx: dx as i32, ty: dy as i32, duration_ms: ms, easing })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Host { listeners: Vec<String>, captures: HashSet<(u64, i64)>, next_timer: u64, cleared: Vec<u64>, blurred: Vec<u64> }
    impl PointerDragHost for Host {
        fn add_window_listener(&mut self, kind: &str, _: bool) { self.listeners.push(kind.into()); }
        fn remove_window_listener(&mut self, kind: &str) { self.listeners.retain(|k| k != kind); }
        fn has_pointer_capture(&self, handle: u64, id: i64) -> bool { self.captures.contains(&(handle, id)) }
        fn release_pointer_capture(&mut self, handle: u64, id: i64) { self.captures.remove(&(handle, id)); }
        fn set_pointer_capture(&mut self, handle: u64, id: i64) { self.captures.insert((handle, id)); }
        fn blur(&mut self, handle: u64) { self.blurred.push(handle); }
        fn add_lost_capture_listener(&mut self, _: u64) {}
        fn remove_lost_capture_listener(&mut self, _: u64) {}
        fn set_click_timer(&mut self) -> u64 { self.next_timer += 1; self.next_timer }
        fn clear_click_timer(&mut self, timer: u64) { self.cleared.push(timer); }
    }
    fn event(id: i64, x: f64, y: f64) -> PointerEventLite { PointerEventLite { pointer_id: id, client_x: x, client_y: y, pointer_type: "mouse".into(), button: 0, is_primary: true, current_target: Some(5), prevent_default: false } }

    #[core::prelude::v1::test]
    fn drags_threshold_and_suppresses_click() {
        let mut host = Host { listeners: vec![], captures: HashSet::new(), next_timer: 0, cleared: vec![], blurred: vec![] };
        let mut events: Vec<String> = Vec::new();
        let log_begin = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let log_move = log_begin.clone();
        let log_end = log_begin.clone();
        let log_begin = log_begin.clone(); let log_check = log_begin.clone();
        let mut begin_ok = true;
        let mut session = PointerDragSession::new(Some(4.0), false, None,
            { let _ = &mut begin_ok; Box::new(move |start: &PointerDragStart<String>| { log_begin.borrow_mut().push(format!("begin:{}", start.data)); true }) },
            Box::new(move |p| log_move.borrow_mut().push(format!("move:{}", p.x))),
            Box::new(move |dropped, p| log_end.borrow_mut().push(format!("end:{dropped}:{}", p.x))));
        assert!(session.on_pointer_down(event(1, 0.0, 0.0), "a".to_string(), &mut host));
        session.on_move(event(1, 2.0, 0.0), &mut host);
        assert!(!session.active);
        session.on_move(event(1, 5.0, 0.0), &mut host);
        assert!(session.active);
        assert_eq!(host.blurred, vec![5]);
        session.on_move(event(1, 9.0, 1.0), &mut host);
        session.on_up(event(1, 10.0, 2.0), &mut host);
        assert!(!session.active);
        assert!(session.consume_click());
        assert!(!session.consume_click());
        assert!(log_check.borrow().iter().any(|e| e == "end:true:10"));
        assert!(host.listeners.is_empty());
        session.on_pointer_down(event(2, 0.0, 0.0), "b".to_string(), &mut host);
        assert!(!session.on_keydown("Enter", false, &mut host));
        session.on_move(event(2, 5.0, 0.0), &mut host);
        assert!(session.active);
        assert!(session.on_keydown("Escape", false, &mut host));
        assert!(log_check.borrow().iter().any(|e| e == "end:false:5"));
        let _ = events.pop();
        assert_eq!(settle_dragged_element(true, true, false, 10.0, 0.0, "120ms", "linear"), Some(DraggedElementSettlement { tx: 10, ty: 0, duration_ms: 120, easing: "linear".into() }));
        assert_eq!(settle_dragged_element(true, true, true, 10.0, 0.0, "120ms", ""), None);
        assert_eq!(settle_dragged_element(true, true, false, 10.0, 0.0, "0.2s", "").unwrap().duration_ms, 200);
    }
}