//! Port of `packages/app-client/src/composables/useWrapReorderDrag.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use super::usePointerDragSession::{
    PointerDragHost, PointerDragPoint, PointerDragSession, PointerDragStart, PointerEventLite,
};
use crate::packages::app_client::src::lib::wrap_reorder::{
    wrap_drop_index, wrap_preview_offsets, WrapFrame, WrapPoint, WrapSlot,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWrapReorderDrag.ts";
pub const TS_LINES: usize = 140;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WrapRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WrapComputedStyle {
    pub padding_right: String,
    pub border_right_width: String,
    pub column_gap: String,
    pub row_gap: String,
}

pub trait WrapAnimation {
    fn cancel(&mut self);
}

pub trait WrapReorderItem {
    fn id(&self) -> String;
    fn rect(&self) -> WrapRect;
    /// Mirrors `settleDraggedElement`; returns an animation to cancel later.
    fn settle(&mut self, dx: f64, dy: f64) -> Option<Box<dyn WrapAnimation>>;
}

pub trait WrapReorderContainer {
    fn bounds(&self) -> WrapRect;
    fn items(&self) -> Vec<Box<dyn WrapReorderItem>>;
    fn computed_style(&self) -> WrapComputedStyle;
}

/// DOM boundary used by the composable in addition to [`PointerDragHost`].
pub trait WrapReorderHost: PointerDragHost {
    /// `options.container.value`, returning `None` for a null container.
    fn container(&self) -> Option<Box<dyn WrapReorderContainer>>;
    /// `start.handle.closest('[data-reorder-id]')`.
    fn closest_reorder_item(&self, handle: u64) -> Option<Box<dyn WrapReorderItem>>;
    fn request_animation_frame(&mut self, callback: Box<dyn FnMut()>) -> u64;
    fn cancel_animation_frame(&mut self, id: u64);
    /// Runs `callback` on Vue's `nextTick` queue.
    fn next_tick(&mut self, callback: Box<dyn FnMut()>);
}

#[derive(Default)]
pub struct DesktopWrapReorderHost {
    pub next_id: u64,
}

impl PointerDragHost for DesktopWrapReorderHost {
    fn add_window_listener(&mut self, _kind: &str, _passive: bool) {}
    fn remove_window_listener(&mut self, _kind: &str) {}
    fn has_pointer_capture(&self, _handle: u64, _pointer_id: i64) -> bool { false }
    fn release_pointer_capture(&mut self, _handle: u64, _pointer_id: i64) {}
    fn set_pointer_capture(&mut self, _handle: u64, _pointer_id: i64) {}
    fn blur(&mut self, _handle: u64) {}
    fn add_lost_capture_listener(&mut self, _handle: u64) {}
    fn remove_lost_capture_listener(&mut self, _handle: u64) {}
    fn set_click_timer(&mut self) -> u64 { self.next_id += 1; self.next_id }
    fn clear_click_timer(&mut self, _timer: u64) {}
}

impl WrapReorderHost for DesktopWrapReorderHost {
    fn container(&self) -> Option<Box<dyn WrapReorderContainer>> { None }
    fn closest_reorder_item(&self, _handle: u64) -> Option<Box<dyn WrapReorderItem>> { None }
    fn request_animation_frame(&mut self, _callback: Box<dyn FnMut()>) -> u64 { self.next_id += 1; self.next_id }
    fn cancel_animation_frame(&mut self, _id: u64) {}
    fn next_tick(&mut self, mut callback: Box<dyn FnMut()>) { callback(); }
}

pub struct WrapReorderDragOptions {
    pub ids: Box<dyn Fn() -> Vec<String>>,
    pub move_item: Box<dyn FnMut(&str, usize)>,
    pub enabled: Option<Box<dyn Fn() -> bool>>,
}

struct DragInfo {
    id: String,
    index: usize,
    item: Box<dyn WrapReorderItem>,
    origin: WrapPoint,
    bounds: WrapRect,
}

struct State {
    dragging_id: Option<String>,
    drop_index: Option<usize>,
    offset: WrapPoint,
    slots: Vec<WrapSlot>,
    previews: Vec<WrapPoint>,
    drag: Option<DragInfo>,
    frame: WrapFrame,
    point: WrapPoint,
    raf: u64,
    settling: Option<Box<dyn WrapAnimation>>,
    generation: u64,
}

struct Shared {
    state: RefCell<State>,
    session: RefCell<Option<PointerDragSession<String>>>,
    host: Rc<RefCell<Box<dyn WrapReorderHost>>>,
    ids: Box<dyn Fn() -> Vec<String>>,
    move_ref: RefCell<Box<dyn FnMut(&str, usize)>>,
}

struct HostProxy {
    host: Rc<RefCell<Box<dyn WrapReorderHost>>>,
}

impl PointerDragHost for HostProxy {
    fn add_window_listener(&mut self, kind: &str, passive: bool) {
        self.host.borrow_mut().add_window_listener(kind, passive);
    }
    fn remove_window_listener(&mut self, kind: &str) {
        self.host.borrow_mut().remove_window_listener(kind);
    }
    fn has_pointer_capture(&self, handle: u64, pointer_id: i64) -> bool {
        self.host.borrow().has_pointer_capture(handle, pointer_id)
    }
    fn release_pointer_capture(&mut self, handle: u64, pointer_id: i64) {
        self.host.borrow_mut().release_pointer_capture(handle, pointer_id);
    }
    fn set_pointer_capture(&mut self, handle: u64, pointer_id: i64) {
        self.host.borrow_mut().set_pointer_capture(handle, pointer_id);
    }
    fn blur(&mut self, handle: u64) {
        self.host.borrow_mut().blur(handle);
    }
    fn add_lost_capture_listener(&mut self, handle: u64) {
        self.host.borrow_mut().add_lost_capture_listener(handle);
    }
    fn remove_lost_capture_listener(&mut self, handle: u64) {
        self.host.borrow_mut().remove_lost_capture_listener(handle);
    }
    fn set_click_timer(&mut self) -> u64 {
        self.host.borrow_mut().set_click_timer()
    }
    fn clear_click_timer(&mut self, timer: u64) {
        self.host.borrow_mut().clear_click_timer(timer);
    }
}

fn parse_float_prefix(raw: &str) -> f64 {
    let trimmed = raw.trim_start();
    let bytes = trimmed.as_bytes();
    let mut index = 0usize;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    let digits_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let mut has_digits = index > digits_start;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let frac_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index > frac_start {
            has_digits = true;
        }
    }
    if !has_digits {
        return f64::NAN;
    }
    let mut end = index;
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut exp_index = index + 1;
        if exp_index < bytes.len() && (bytes[exp_index] == b'+' || bytes[exp_index] == b'-') {
            exp_index += 1;
        }
        let exp_digits = exp_index;
        while exp_index < bytes.len() && bytes[exp_index].is_ascii_digit() {
            exp_index += 1;
        }
        if exp_index > exp_digits {
            end = exp_index;
        }
    }
    trimmed[..end].parse::<f64>().unwrap_or(f64::NAN)
}

fn parse_float_or_zero(raw: &str) -> f64 {
    let value = parse_float_prefix(raw);
    if value.is_nan() { 0.0 } else { value }
}

fn update(state: &mut State) {
    update_state(state);
}

fn begin(shared: &Rc<Shared>, start: &PointerDragStart<String>) -> bool {
    begin_drag(shared, start)
}

fn end(shared: &Rc<Shared>, dropped: bool, last: PointerDragPoint) {
    end_drag(shared, dropped, last);
}

fn update_state(state: &mut State) {
    state.raf = 0;
    let Some(drag) = state.drag.as_ref() else { return; };
    let drag_index = drag.index;
    let origin = drag.origin;
    let bounds_height = drag.bounds.height;
    let Some(source) = state.slots.get(drag_index).cloned() else { return; };
    let min_x = state.frame.left - source.left;
    let max_x = state.frame.right - source.left - source.width;
    let min_y = -source.top;
    let max_y = bounds_height - source.top - source.height;
    let x = (state.point.x - origin.x).max(min_x).min(max_x);
    let y = (state.point.y - origin.y).max(min_y).min(max_y.max(min_y));
    state.offset = WrapPoint { x, y };
    let to = wrap_drop_index(&state.slots, drag_index, state.offset, state.frame);
    if Some(to) != state.drop_index {
        state.drop_index = Some(to);
        state.previews = wrap_preview_offsets(&state.slots, drag_index, to, state.frame);
    }
}

fn cleanup(shared: &Shared) {
    let raf = {
        let mut state = shared.state.borrow_mut();
        let raf = state.raf;
        state.raf = 0;
        state.drag = None;
        state.dragging_id = None;
        state.drop_index = None;
        state.offset = WrapPoint { x: 0.0, y: 0.0 };
        state.slots.clear();
        state.previews.clear();
        raf
    };
    if raf != 0 {
        shared.host.borrow_mut().cancel_animation_frame(raf);
    }
}

fn schedule(shared: &Rc<Shared>) {
    let should = {
        let state = shared.state.borrow();
        state.raf == 0 && state.drag.is_some()
    };
    if !should {
        return;
    }
    let weak = Rc::downgrade(shared);
    let callback = Box::new(move || {
        if let Some(shared) = weak.upgrade() {
            let mut state = shared.state.borrow_mut();
            update_state(&mut state);
        }
    });
    let id = shared.host.borrow_mut().request_animation_frame(callback);
    shared.state.borrow_mut().raf = id;
}

fn begin_drag(shared: &Rc<Shared>, start: &PointerDragStart<String>) -> bool {
    let container = shared.host.borrow().container();
    let Some(container) = container else { return false; };
    let item = shared.host.borrow().closest_reorder_item(start.handle);
    let Some(item) = item else { return false; };
    let bounds = container.bounds();
    let measured = container.items();
    let slots: Vec<WrapSlot> = measured
        .iter()
        .map(|element| {
            let rect = element.rect();
            WrapSlot {
                id: element.id(),
                left: rect.left - bounds.left,
                top: rect.top - bounds.top,
                width: rect.width,
                height: rect.height,
            }
        })
        .collect();
    let Some(index) = slots.iter().position(|slot| slot.id == start.data) else {
        return false;
    };
    let style = container.computed_style();
    let first = &slots[0];
    let frame = WrapFrame {
        left: first.left,
        top: first.top,
        right: bounds.width
            - parse_float_or_zero(&style.padding_right)
            - parse_float_or_zero(&style.border_right_width),
        column_gap: parse_float_or_zero(&style.column_gap),
        row_gap: parse_float_or_zero(&style.row_gap),
    };
    let previews = measured.iter().map(|_| WrapPoint { x: 0.0, y: 0.0 }).collect();
    let mut state = shared.state.borrow_mut();
    state.frame = frame;
    state.slots = slots;
    state.previews = previews;
    state.drag = Some(DragInfo {
        id: start.data.clone(),
        index,
        item,
        origin: WrapPoint { x: start.origin.x, y: start.origin.y },
        bounds,
    });
    state.point = WrapPoint { x: start.point.x, y: start.point.y };
    state.drop_index = Some(index);
    state.dragging_id = Some(start.data.clone());
    update_state(&mut state);
    true
}

fn end_drag(shared: &Rc<Shared>, dropped: bool, last: PointerDragPoint) {
    let previous = {
        let mut state = shared.state.borrow_mut();
        if state.drag.is_none() {
            return;
        }
        state.point = WrapPoint { x: last.x, y: last.y };
        if dropped {
            update_state(&mut state);
        }
        state.drag.take().unwrap()
    };
    let (to, source) = {
        let state = shared.state.borrow();
        (state.drop_index, state.slots.get(previous.index).cloned())
    };
    let visual = previous.item.rect();
    cleanup(shared);
    let current = {
        let mut state = shared.state.borrow_mut();
        state.generation += 1;
        state.generation
    };
    let moved = dropped && to.is_some() && to != Some(previous.index) && source.is_some();
    if moved {
        let to = to.unwrap();
        let mut move_item = shared.move_ref.borrow_mut();
        (move_item)(&previous.id, to);
    }
    let weak = Rc::downgrade(shared);
    let mut previous_item = previous.item;
    let callback = Box::new(move || {
        let Some(shared) = weak.upgrade() else { return; };
        let mut state = shared.state.borrow_mut();
        if state.generation != current {
            return;
        }
        let settled = previous_item.rect();
        let dx = visual.left - settled.left;
        let dy = visual.top - settled.top;
        let settling = previous_item.settle(dx, dy);
        state.settling = settling;
    });
    shared.host.borrow_mut().next_tick(callback);
}

pub struct UseWrapReorderDrag {
    shared: Rc<Shared>,
}

impl UseWrapReorderDrag {
    fn session_call<R>(&self, f: impl FnOnce(&mut PointerDragSession<String>, &mut dyn PointerDragHost) -> R) -> R {
        let mut proxy = HostProxy { host: self.shared.host.clone() };
        let mut session = self.shared.session.borrow_mut();
        let session = session.as_mut().expect("pointer drag session initialized");
        f(session, &mut proxy)
    }

    /// Snapshot of the `ids().join('\u0000')` watcher source.
    pub fn ids_signature(&self) -> String {
        (self.shared.ids)().join("\u{0}")
    }

    pub fn dragging_id(&self) -> Option<String> {
        self.shared.state.borrow().dragging_id.clone()
    }

    pub fn drop_index(&self) -> Option<usize> {
        self.shared.state.borrow().drop_index
    }

    pub fn offset(&self) -> WrapPoint {
        self.shared.state.borrow().offset
    }

    pub fn slots(&self) -> Vec<WrapSlot> {
        self.shared.state.borrow().slots.clone()
    }

    pub fn previews(&self) -> Vec<WrapPoint> {
        self.shared.state.borrow().previews.clone()
    }

    pub fn is_pending(&self) -> bool {
        self.shared.session.borrow().as_ref().is_some_and(|session| session.pending())
    }

    pub fn on_pointer_down(&self, event: PointerEventLite, id: &str) -> bool {
        let accepted = self.session_call(|session, host| {
            session.on_pointer_down(event, id.to_string(), host)
        });
        if !accepted {
            return false;
        }
        let settling = self.shared.state.borrow_mut().settling.take();
        if let Some(mut settling) = settling {
            settling.cancel();
        }
        true
    }

    pub fn on_window_pointer_move(&self, event: PointerEventLite) {
        self.session_call(|session, host| session.on_move(event, host));
    }

    pub fn on_window_pointer_up(&self, event: PointerEventLite) {
        self.session_call(|session, host| session.on_up(event, host));
    }

    pub fn on_window_pointer_cancel(&self, event: PointerEventLite) {
        self.session_call(|session, host| session.on_pointer_cancel(event, host));
    }

    pub fn on_window_keydown(&self, key: &str, is_composing: bool) -> bool {
        self.session_call(|session, host| session.on_keydown(key, is_composing, host))
    }

    pub fn on_window_blur(&self) {
        self.session_call(|session, host| session.on_cancel(host));
    }

    pub fn on_lost_pointer_capture(&self) {
        self.session_call(|session, host| session.on_cancel(host));
    }

    pub fn style_for(&self, id: &str) -> Option<String> {
        let state = self.shared.state.borrow();
        if state.drag.is_none() || state.dragging_id.is_none() {
            return None;
        }
        let dragging_id = state.dragging_id.as_deref().unwrap();
        if id == dragging_id {
            return Some(format!(
                "translate3d({}px, {}px, 0)",
                format_js_number(state.offset.x),
                format_js_number(state.offset.y)
            ));
        }
        let index = state.slots.iter().position(|slot| slot.id == id)?;
        let preview = state.previews.get(index)?;
        Some(format!(
            "translate3d({}px, {}px, 0)",
            format_js_number(preview.x),
            format_js_number(preview.y)
        ))
    }

    pub fn cancel(&self) {
        self.session_call(|session, host| session.cancel(host));
        cleanup(&self.shared);
    }

    pub fn consume_click(&self) -> bool {
        self.shared
            .session
            .borrow_mut()
            .as_mut()
            .map(|session| session.consume_click())
            .unwrap_or(false)
    }

    /// Watcher callback for `options.ids().join('\u0000')`.
    pub fn on_ids_changed(&self) {
        if self.is_pending() {
            self.cancel();
        }
    }

    pub fn on_scope_dispose(&self) {
        self.cancel();
        let settling = self.shared.state.borrow_mut().settling.take();
        if let Some(mut settling) = settling {
            settling.cancel();
        }
        self.session_call(|session, host| session.dispose(host));
    }

    // TS interface spellings.
    pub fn styleFor(&self, id: &str) -> Option<String> { self.style_for(id) }
    pub fn onPointerDown(&self, event: PointerEventLite, id: &str) -> bool { self.on_pointer_down(event, id) }
    pub fn consumeClick(&self) -> bool { self.consume_click() }
}

fn format_js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{:.0}", value)
    } else {
        format!("{}", value)
    }
}

pub fn use_wrap_reorder_drag(
    options: WrapReorderDragOptions,
    host: Box<dyn WrapReorderHost>,
) -> UseWrapReorderDrag {
    let host = Rc::new(RefCell::new(host));
    let WrapReorderDragOptions { ids, move_item, enabled: enabler } = options;
    let shared = Rc::new(Shared {
        state: RefCell::new(State {
            dragging_id: None,
            drop_index: None,
            offset: WrapPoint { x: 0.0, y: 0.0 },
            slots: Vec::new(),
            previews: Vec::new(),
            drag: None,
            frame: WrapFrame { left: 0.0, top: 0.0, right: 0.0, column_gap: 0.0, row_gap: 0.0 },
            point: WrapPoint { x: 0.0, y: 0.0 },
            raf: 0,
            settling: None,
            generation: 0,
        }),
        session: RefCell::new(None),
        host,
        ids,
        move_ref: RefCell::new(move_item),
    });
    let weak_begin = Rc::downgrade(&shared);
    let weak_move = Rc::downgrade(&shared);
    let weak_end = Rc::downgrade(&shared);
    let session = PointerDragSession::new(
        None,
        false,
        enabler,
        Box::new(move |start: &PointerDragStart<String>| {
            weak_begin.upgrade().map(|shared| begin_drag(&shared, start)).unwrap_or(false)
        }),
        Box::new(move |next: PointerDragPoint| {
            if let Some(shared) = weak_move.upgrade() {
                shared.state.borrow_mut().point = WrapPoint { x: next.x, y: next.y };
                schedule(&shared);
            }
        }),
        Box::new(move |dropped: bool, last: PointerDragPoint| {
            if let Some(shared) = weak_end.upgrade() {
                end_drag(&shared, dropped, last);
            }
        }),
    );
    *shared.session.borrow_mut() = Some(session);
    UseWrapReorderDrag { shared }
}

pub fn useWrapReorderDrag(
    options: WrapReorderDragOptions,
    host: Box<dyn WrapReorderHost>,
) -> UseWrapReorderDrag {
    use_wrap_reorder_drag(options, host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[derive(Default)]
    struct HostShared {
        listeners: Vec<String>,
        captures: HashSet<(u64, i64)>,
        blurred: Vec<u64>,
        next_timer: u64,
        rafs: Vec<(u64, Box<dyn FnMut()>)>,
        ticks: Vec<Box<dyn FnMut()>>,
        next_raf: u64,
        raf_cancelled: Vec<u64>,
        containers: Option<FakeContainer>,
        items_by_handle: std::collections::HashMap<u64, Rc<RefCell<ItemShared>>>,
    }

    #[derive(Clone)]
    struct ItemShared {
        id: String,
        rect: WrapRect,
        settled: Vec<(f64, f64)>,
    }

    struct FakeItem(Rc<RefCell<ItemShared>>);
    impl WrapReorderItem for FakeItem {
        fn id(&self) -> String { self.0.borrow().id.clone() }
        fn rect(&self) -> WrapRect { self.0.borrow().rect }
        fn settle(&mut self, dx: f64, dy: f64) -> Option<Box<dyn WrapAnimation>> {
            self.0.borrow_mut().settled.push((dx, dy));
            Some(Box::new(FakeAnimation))
        }
    }

    struct FakeAnimation;
    impl WrapAnimation for FakeAnimation {
        fn cancel(&mut self) {}
    }

    #[derive(Clone)]
    struct FakeContainer {
        bounds: WrapRect,
        style: WrapComputedStyle,
        items: Vec<Rc<RefCell<ItemShared>>>,
    }
    impl WrapReorderContainer for FakeContainer {
        fn bounds(&self) -> WrapRect { self.bounds }
        fn items(&self) -> Vec<Box<dyn WrapReorderItem>> {
            self.items
                .iter()
                .map(|item| Box::new(FakeItem(item.clone())) as Box<dyn WrapReorderItem>)
                .collect()
        }
        fn computed_style(&self) -> WrapComputedStyle { self.style.clone() }
    }

    struct FakeHost(Rc<RefCell<HostShared>>);

    impl PointerDragHost for FakeHost {
        fn add_window_listener(&mut self, kind: &str, _passive: bool) {
            self.0.borrow_mut().listeners.push(kind.to_string());
        }
        fn remove_window_listener(&mut self, kind: &str) {
            self.0.borrow_mut().listeners.retain(|k| k != kind);
        }
        fn has_pointer_capture(&self, handle: u64, pointer_id: i64) -> bool {
            self.0.borrow().captures.contains(&(handle, pointer_id))
        }
        fn release_pointer_capture(&mut self, handle: u64, pointer_id: i64) {
            self.0.borrow_mut().captures.remove(&(handle, pointer_id));
        }
        fn set_pointer_capture(&mut self, handle: u64, pointer_id: i64) {
            self.0.borrow_mut().captures.insert((handle, pointer_id));
        }
        fn blur(&mut self, handle: u64) { self.0.borrow_mut().blurred.push(handle); }
        fn add_lost_capture_listener(&mut self, _handle: u64) {}
        fn remove_lost_capture_listener(&mut self, _handle: u64) {}
        fn set_click_timer(&mut self) -> u64 {
            let mut s = self.0.borrow_mut();
            s.next_timer += 1;
            s.next_timer
        }
        fn clear_click_timer(&mut self, _timer: u64) {}
    }

    impl WrapReorderHost for FakeHost {
        fn container(&self) -> Option<Box<dyn WrapReorderContainer>> {
            self.0.borrow().containers.clone().map(|c| Box::new(c) as Box<dyn WrapReorderContainer>)
        }
        fn closest_reorder_item(&self, handle: u64) -> Option<Box<dyn WrapReorderItem>> {
            self.0.borrow().items_by_handle.get(&handle).map(|item| Box::new(FakeItem(item.clone())) as Box<dyn WrapReorderItem>)
        }
        fn request_animation_frame(&mut self, callback: Box<dyn FnMut()>) -> u64 {
            let mut s = self.0.borrow_mut();
            s.next_raf += 1;
            let id = s.next_raf;
            s.rafs.push((id, callback));
            id
        }
        fn cancel_animation_frame(&mut self, id: u64) {
            let mut s = self.0.borrow_mut();
            s.raf_cancelled.push(id);
            s.rafs.retain(|(raf_id, _)| *raf_id != id);
        }
        fn next_tick(&mut self, callback: Box<dyn FnMut()>) {
            self.0.borrow_mut().ticks.push(callback);
        }
    }

    fn item(id: &str, left: f64, top: f64, width: f64, height: f64) -> Rc<RefCell<ItemShared>> {
        Rc::new(RefCell::new(ItemShared {
            id: id.to_string(),
            rect: WrapRect { left, top, width, height },
            settled: Vec::new(),
        }))
    }

    fn setup(move_log: Rc<RefCell<Vec<(String, usize)>>>) -> (UseWrapReorderDrag, Rc<RefCell<HostShared>>, Vec<Rc<RefCell<ItemShared>>>) {
        let a = item("a", 0.0, 0.0, 100.0, 50.0);
        let b = item("b", 110.0, 0.0, 100.0, 50.0);
        let c = item("c", 0.0, 60.0, 100.0, 50.0);
        let shared = Rc::new(RefCell::new(HostShared {
            containers: Some(FakeContainer {
                bounds: WrapRect { left: 0.0, top: 0.0, width: 300.0, height: 200.0 },
                style: WrapComputedStyle {
                    padding_right: "10px".into(),
                    border_right_width: "0px".into(),
                    column_gap: "10px".into(),
                    row_gap: "10px".into(),
                },
                items: vec![a.clone(), b.clone(), c.clone()],
            }),
            items_by_handle: [(11, a.clone()), (12, b.clone()), (13, c.clone())].into_iter().collect(),
            ..Default::default()
        }));
        let drag = use_wrap_reorder_drag(
            WrapReorderDragOptions {
                ids: Box::new(|| vec!["a".into(), "b".into(), "c".into()]),
                move_item: Box::new(move |id, index| move_log.borrow_mut().push((id.to_string(), index))),
                enabled: None,
            },
            Box::new(FakeHost(shared.clone())),
        );
        (drag, shared, vec![a, b, c])
    }

    fn ev(x: f64, y: f64) -> PointerEventLite {
        PointerEventLite {
            pointer_id: 1,
            client_x: x,
            client_y: y,
            pointer_type: "mouse".into(),
            button: 0,
            is_primary: true,
            current_target: Some(11),
            prevent_default: false,
        }
    }

    fn flush_rafs(host: &Rc<RefCell<HostShared>>) {
        loop {
            let next = {
                let mut s = host.borrow_mut();
                if s.rafs.is_empty() { None } else { Some(s.rafs.remove(0).1) }
            };
            match next {
                Some(mut callback) => callback(),
                None => break,
            }
        }
    }

    fn flush_ticks(host: &Rc<RefCell<HostShared>>) {
        loop {
            let next = {
                let mut s = host.borrow_mut();
                if s.ticks.is_empty() { None } else { Some(s.ticks.remove(0)) }
            };
            match next {
                Some(mut callback) => callback(),
                None => break,
            }
        }
    }

    #[core::prelude::v1::test]
    fn pointer_drag_measures_slots_computes_frame_and_style() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, items) = setup(moves.clone());
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        // A second pointer-down restarts the pending pointer (finishes old without active drag).
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        assert!(drag.is_pending());
        drag.on_window_pointer_move(ev(0.0, 0.0));
        assert!(drag.dragging_id().is_none());
        drag.on_window_pointer_move(ev(120.0, 0.0));
        assert_eq!(drag.dragging_id().as_deref(), Some("a"));
        // Drop index and previews match wrapReorder helpers for the measured frame.
        let slots = drag.slots();
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0], WrapSlot { id: "a".into(), left: 0.0, top: 0.0, width: 100.0, height: 50.0 });
        assert_eq!(slots[1].left, 110.0);
        let frame = WrapFrame { left: 0.0, top: 0.0, right: 290.0, column_gap: 10.0, row_gap: 10.0 };
        let offset = WrapPoint { x: 120.0, y: 0.0 };
        let expected_to = wrap_drop_index(&slots, 0, offset, frame);
        // begin update happened at move point 120 -> may already have drop index expected_to.
        assert_eq!(drag.drop_index(), Some(expected_to));
        let expected_previews = wrap_preview_offsets(&slots, 0, expected_to, frame);
        assert_eq!(drag.previews(), expected_previews);
        assert_eq!(drag.style_for("a").as_deref(), Some("translate3d(120px, 0px, 0)"));
        let b_index = 1;
        let preview = expected_previews[b_index];
        assert_eq!(
            drag.style_for("b"),
            Some(format!("translate3d({}px, {}px, 0)", format_js_number(preview.x), format_js_number(preview.y)))
        );

        // Further move only updates after RAF fires.
        drag.on_window_pointer_move(ev(130.0, 80.0));
        assert_eq!(host.borrow().rafs.len(), 1);
        assert_eq!(drag.offset().y, 0.0);
        flush_rafs(&host);
        assert_ne!(drag.offset().y, 0.0);
        assert_eq!(host.borrow().captures.contains(&(11, 1)), true);
        assert_eq!(host.borrow().blurred, vec![11]);
        assert!(host.borrow().listeners.contains(&"pointermove".to_string()));
        let _ = items;
        let _ = moves;
    }

    #[core::prelude::v1::test]
    fn dropping_moves_to_new_index_and_settles_with_visual_delta() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, items) = setup(moves.clone());
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(120.0, 0.0));
        let to = drag.drop_index().unwrap();
        assert_ne!(to, 0);
        // Visual rect before layout changes.
        let visual = items[0].borrow().rect;
        // Simulate move callback laying out a at its settled position when dropped.
        let a_item = items[0].clone();
        // Replace move log? Existing closure logs only; we'll mutate item after pointer up by moving it before next_tick.
        drag.on_window_pointer_up(ev(120.0, 0.0));
        assert_eq!(*moves.borrow(), vec![("a".to_string(), to)]);
        assert!(drag.dragging_id().is_none());
        // Layout applies: new rect left 110, top 60.
        a_item.borrow_mut().rect = WrapRect { left: 110.0, top: 60.0, width: 100.0, height: 50.0 };
        flush_ticks(&host);
        let settled = a_item.borrow().settled.clone();
        assert_eq!(settled, vec![(visual.left - 110.0, visual.top - 60.0)]);
        assert!(host.borrow().listeners.is_empty());
        assert!(!host.borrow().captures.contains(&(11, 1)));
    }

    #[core::prelude::v1::test]
    fn dropping_in_place_does_not_move_but_still_settles() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, items) = setup(moves.clone());
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(1.0, 0.0));
        // Threshold not crossed.
        assert!(drag.dragging_id().is_none());
        drag.on_window_pointer_up(ev(1.0, 0.0));
        assert!(moves.borrow().is_empty());
        assert!(host.borrow().ticks.is_empty());

        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        drag.on_window_pointer_up(ev(10.0, 0.0));
        assert!(moves.borrow().is_empty());
        assert_eq!(host.borrow().ticks.len(), 1);
        flush_ticks(&host);
        // Unmoved item has dx=dy=0.
        assert_eq!(items[0].borrow().settled, vec![(0.0, 0.0)]);
    }

    #[core::prelude::v1::test]
    fn stale_next_tick_skipped_after_generation_changes() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, items) = setup(moves.clone());
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        drag.on_window_pointer_up(ev(10.0, 0.0));
        assert_eq!(host.borrow().ticks.len(), 1);

        // Start and finish another drag before the first nextTick runs -> generation increments.
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "b"));
        // Fake host's closest item for handle 11 is a; use custom handle 12/b? ev uses 11. Use handle 11 re-start still okay.
        drag.on_window_pointer_move(ev(10.0, 0.0));
        drag.on_window_pointer_up(ev(10.0, 0.0));
        assert_eq!(host.borrow().ticks.len(), 2);
        // First tick is stale and must not settle.
        let first = host.borrow_mut().ticks.remove(0);
        let mut first = first;
        first();
        assert!(items[0].borrow().settled.is_empty());
        flush_ticks(&host);
        assert_eq!(items[0].borrow().settled.len(), 1);
    }

    #[core::prelude::v1::test]
    fn cancel_and_ids_watcher_and_dispose_clear_pointer_and_timers() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, _items) = setup(moves);
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        assert!(drag.is_pending());
        drag.on_ids_changed();
        assert!(!drag.is_pending());
        assert!(host.borrow().listeners.is_empty());

        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        assert!(drag.dragging_id().is_some());
        drag.on_window_pointer_move(ev(20.0, 0.0));
        let rafs_before = host.borrow().rafs.len();
        drag.cancel();
        assert_eq!(host.borrow().rafs.len(), rafs_before - 1);
        assert!(!drag.dragging_id().is_some());
        assert_eq!(drag.style_for("a"), None);
        assert_eq!(drag.offset(), WrapPoint { x: 0.0, y: 0.0 });
        assert!(drag.slots().is_empty());
        assert!(drag.previews().is_empty());

        // Dispose cancels settling animation and pending pointer.
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        drag.on_window_pointer_up(ev(10.0, 0.0));
        flush_ticks(&host);
        drag.on_scope_dispose();
        assert!(!drag.is_pending());
    }

    #[core::prelude::v1::test]
    fn escape_cancels_active_drag_and_non_primary_press_rejected() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, host, _) = setup(moves);
        let mut bad = ev(0.0, 0.0);
        bad.button = 2;
        assert!(!drag.on_pointer_down(bad, "a"));
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        assert!(drag.dragging_id().is_some());
        assert!(!drag.on_window_keydown("a", false));
        assert!(drag.on_window_keydown("Escape", false));
        assert!(drag.dragging_id().is_none());
        assert!(host.borrow().listeners.is_empty());

        // composing Escape is ignored.
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        assert!(!drag.on_window_keydown("Escape", true));
        assert!(drag.dragging_id().is_some());
        drag.on_window_blur();
        assert!(drag.dragging_id().is_none());
        // onKeydown suppresses Escape even with no pending pointer; the window listener is already detached.
        assert!(drag.on_window_keydown("Escape", false));
    }

    #[core::prelude::v1::test]
    fn style_for_unknown_id_is_none_and_parse_float_handles_css_values() {
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (drag, _host, _) = setup(moves);
        assert_eq!(drag.style_for("a"), None);
        assert_eq!(parse_float_or_zero("10px"), 10.0);
        assert_eq!(parse_float_or_zero(" 2.5rem"), 2.5);
        assert_eq!(parse_float_or_zero("normal"), 0.0);
        assert_eq!(parse_float_or_zero(""), 0.0);
        assert_eq!(parse_float_or_zero("1e2px"), 100.0);
        assert!(parse_float_or_zero(".5px") > 0.0);
        assert!(drag.on_pointer_down(ev(0.0, 0.0), "a"));
        drag.on_window_pointer_move(ev(10.0, 0.0));
        assert_eq!(drag.style_for("missing"), None);
    }
}
