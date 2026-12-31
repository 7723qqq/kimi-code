//! Port of `packages/app-client/src/composables/useResizable.ts`.

use std::cell::RefCell;
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useResizable.ts";
pub const TS_LINES: usize = 196;

pub type NumberGetter = Rc<dyn Fn() -> f64>;
pub type BoolGetter = Rc<dyn Fn() -> bool>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeAxis {
    X,
    Y,
}

pub struct UseResizableOptions {
    pub storage_key: String,
    pub default_width: f64,
    pub min: NumberGetter,
    pub max: NumberGetter,
    pub reverse: Option<BoolGetter>,
    pub axis: ResizeAxis,
    pub apply_live: Option<Box<dyn FnMut(f64)>>,
    pub persist: Option<Box<dyn FnMut() -> bool>>,
}

impl UseResizableOptions {
    pub fn new(
        storage_key: impl Into<String>,
        default_width: f64,
        min: NumberGetter,
        max: NumberGetter,
    ) -> Self {
        Self {
            storage_key: storage_key.into(),
            default_width,
            min,
            max,
            reverse: None,
            axis: ResizeAxis::X,
            apply_live: None,
            persist: None,
        }
    }
}

pub trait ResizableShield {
    fn cursor(&self) -> String;
    fn set_cursor(&mut self, cursor: &str);
    fn remove(&mut self);
}

pub trait ResizableActiveElement {
    fn set_pointer_capture(&mut self, pointer_id: i64) -> bool;
    fn release_pointer_capture(&mut self, pointer_id: i64);
    fn add_pointer_listeners(&mut self);
    fn remove_pointer_listeners(&mut self);
}

/// Host boundary for DOM/localStorage/RAF APIs used by the composable.
pub trait ResizableHost {
    fn storage_get(&mut self, key: &str) -> Option<String>;
    fn storage_set(&mut self, key: &str, value: &str);
    /// Creates the `.resize-drag-shield` div, appends it to `document.body`,
    /// and wires its `pointerdown`/`pointerup`/`pointermove` events to
    /// [`UseResizable::on_shield_pointer_event`]. Returns `None` when there is
    /// no document.
    fn create_shield(&mut self, cursor: &str) -> Option<Box<dyn ResizableShield>>;
    fn add_window_blur_listener(&mut self);
    fn remove_window_blur_listener(&mut self);
    /// Returns `None` when `requestAnimationFrame` is unavailable in the host;
    /// callers then apply the drag synchronously.
    fn request_animation_frame(&mut self, callback: Box<dyn FnMut()>) -> Option<u64>;
    fn cancel_animation_frame(&mut self, id: u64);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopResizableHost {
    pub storage: std::collections::BTreeMap<String, String>,
}

impl ResizableHost for DesktopResizableHost {
    fn storage_get(&mut self, key: &str) -> Option<String> { self.storage.get(key).cloned() }
    fn storage_set(&mut self, key: &str, value: &str) { self.storage.insert(key.to_string(), value.to_string()); }
    fn create_shield(&mut self, _cursor: &str) -> Option<Box<dyn ResizableShield>> { None }
    fn add_window_blur_listener(&mut self) {}
    fn remove_window_blur_listener(&mut self) {}
    fn request_animation_frame(&mut self, _callback: Box<dyn FnMut()>) -> Option<u64> { None }
    fn cancel_animation_frame(&mut self, _id: u64) {}
}

pub struct ResizablePointerEvent {
    pub client_x: f64,
    pub client_y: f64,
    pub pointer_id: i64,
    pub buttons: i64,
    pub default_prevented: bool,
    pub current_target: Option<Box<dyn ResizableActiveElement>>,
}

impl ResizablePointerEvent {
    pub fn new(client_x: f64, client_y: f64, pointer_id: i64, buttons: i64) -> Self {
        Self {
            client_x,
            client_y,
            pointer_id,
            buttons,
            default_prevented: false,
            current_target: None,
        }
    }

    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }
}

struct Options {
    storage_key: String,
    default_width: f64,
    min: NumberGetter,
    max: NumberGetter,
    reverse: Option<BoolGetter>,
    axis: ResizeAxis,
    apply_live: Option<Box<dyn FnMut(f64)>>,
    persist: Option<Box<dyn FnMut() -> bool>>,
}

struct Inner {
    options: Options,
    width: f64,
    dragging: bool,
    drag_width: Option<f64>,
    committed: f64,
    shield: Option<Box<dyn ResizableShield>>,
    start_x: f64,
    start_width: f64,
    active_el: Option<Box<dyn ResizableActiveElement>>,
    active_pointer_id: i64,
    latest_client_x: f64,
    raf_id: u64,
    latest_drag_width: f64,
}

struct Shared {
    inner: RefCell<Inner>,
}

struct HostCell {
    host: RefCell<Box<dyn ResizableHost>>,
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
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

fn parse_js_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    match trimmed {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    // Rust accepts "inf"/"NaN"; JS Number() does not treat "inf" as numeric.
    if trimmed.eq_ignore_ascii_case("inf") || trimmed.eq_ignore_ascii_case("nan") {
        return None;
    }
    trimmed.parse::<f64>().ok()
}

fn read_stored(host: &HostCell, key: &str) -> Option<f64> {
    let raw = host.host.borrow_mut().storage_get(key)?;
    let n = parse_js_number(&raw)?;
    if n.is_finite() { Some(n) } else { None }
}

fn write_stored(host: &HostCell, key: &str, value: f64) {
    host.host
        .borrow_mut()
        .storage_set(key, &format_js_number(value));
}

fn to_min(inner: &Inner) -> f64 {
    (inner.options.min)()
}

fn to_max(inner: &Inner) -> f64 {
    (inner.options.max)()
}

fn to_reverse(inner: &Inner) -> bool {
    inner
        .options
        .reverse
        .as_ref()
        .map(|getter| getter())
        .unwrap_or(false)
}

fn clamp_inner(inner: &Inner, value: f64) -> f64 {
    if !value.is_finite() {
        return inner.options.default_width;
    }
    let min = to_min(inner);
    let max = to_max(inner);
    js_round(value).max(min).min(max)
}

fn cursor_for(inner: &Inner, w: f64) -> String {
    let min = to_min(inner);
    let max = to_max(inner);
    let at_min = w <= min;
    let at_max = w >= max;
    let neutral = if inner.options.axis == ResizeAxis::X {
        "col-resize"
    } else {
        "row-resize"
    };
    if at_min && at_max {
        return neutral.to_string();
    }
    let (grow, shrink) = if inner.options.axis == ResizeAxis::X {
        ("e-resize", "w-resize")
    } else {
        ("s-resize", "n-resize")
    };
    if at_max {
        return if to_reverse(inner) { grow } else { shrink }.to_string();
    }
    if at_min {
        return if to_reverse(inner) { shrink } else { grow }.to_string();
    }
    neutral.to_string()
}

fn write_width(shared: &Shared, host: &HostCell, value: f64) {
    let allowed = {
        let mut inner = shared.inner.borrow_mut();
        match inner.options.persist.as_mut() {
            Some(persist) => persist(),
            None => true,
        }
    };
    if !allowed {
        return;
    }
    let key = shared.inner.borrow().options.storage_key.clone();
    write_stored(host, &key, value);
}

fn write(shared: &Shared, host: &HostCell, value: f64) {
    write_width(shared, host, value);
}

fn set_drag_cursor(shared: &Shared, w: f64) {
    let cursor = cursor_for(&shared.inner.borrow(), w);
    let mut inner = shared.inner.borrow_mut();
    if let Some(shield) = inner.shield.as_mut() {
        if shield.cursor() != cursor {
            shield.set_cursor(&cursor);
        }
    }
}

fn set_width_state(shared: &Shared, host: &HostCell, value: f64) {
    let next = {
        let inner = shared.inner.borrow();
        clamp_inner(&inner, value)
    };
    {
        let mut inner = shared.inner.borrow_mut();
        inner.committed = next;
        inner.width = next;
    }
    write_width(shared, host, next);
}

fn apply_drag_width(shared: &Rc<Shared>, host: &HostCell) {
    {
        let mut inner = shared.inner.borrow_mut();
        inner.raf_id = 0;
        if !inner.dragging {
            return;
        }
        let delta = inner.latest_client_x - inner.start_x;
        let adjusted = if to_reverse(&inner) { -delta } else { delta };
        let clamped = clamp_inner(&inner, inner.start_width + adjusted);
        inner.latest_drag_width = clamped;
        inner.drag_width = Some(clamped);
        let cursor = cursor_for(&inner, clamped);
        if let Some(shield) = inner.shield.as_mut() {
            if shield.cursor() != cursor {
                shield.set_cursor(&cursor);
            }
        }
        if inner.options.apply_live.is_some() {
            if let Some(apply) = inner.options.apply_live.as_mut() {
                apply(clamped);
            }
        } else {
            inner.width = clamped;
        }
    }
}

fn lower_shield_state(shared: &Shared, host: &HostCell) {
    let shield = shared.inner.borrow_mut().shield.take();
    if let Some(mut shield) = shield {
        shield.remove();
    }
    host.host.borrow_mut().remove_window_blur_listener();
}

fn lower_shield(shared: &Shared, host: &HostCell) {
    lower_shield_state(shared, host);
}

fn raise_shield_state(shared: &Shared, host: &HostCell, w: f64) {
    let cursor = cursor_for(&shared.inner.borrow(), w);
    let shield = host.host.borrow_mut().create_shield(&cursor);
    let Some(mut shield) = shield else {
        return;
    };
    if shield.cursor() != cursor {
        shield.set_cursor(&cursor);
    }
    shared.inner.borrow_mut().shield = Some(shield);
    host.host.borrow_mut().add_window_blur_listener();
}

fn raise_shield(shared: &Shared, host: &HostCell, w: f64) {
    raise_shield_state(shared, host, w);
}

fn end_drag_state(shared: &Rc<Shared>, host: &HostCell) {
    let (dragging, raf_id) = {
        let inner = shared.inner.borrow();
        (inner.dragging, inner.raf_id)
    };
    if !dragging {
        return;
    }
    if raf_id != 0 {
        host.host.borrow_mut().cancel_animation_frame(raf_id);
        apply_drag_width(shared, host);
    }
    let (latest, start, has_live) = {
        let mut inner = shared.inner.borrow_mut();
        inner.dragging = false;
        (
            inner.latest_drag_width,
            inner.start_width,
            inner.options.apply_live.is_some(),
        )
    };
    if latest != start {
        if has_live {
            set_width_state(shared, host, latest);
        } else {
            let width = shared.inner.borrow().width;
            shared.inner.borrow_mut().committed = width;
            write_width(shared, host, width);
        }
    } else {
        let clamped = {
            let inner = shared.inner.borrow();
            clamp_inner(&inner, inner.width)
        };
        shared.inner.borrow_mut().width = clamped;
    }
    shared.inner.borrow_mut().drag_width = None;
    lower_shield_state(shared, host);
    let active = shared.inner.borrow_mut().active_el.take();
    if let Some(mut active) = active {
        let pointer_id = shared.inner.borrow().active_pointer_id;
        let _ = active.release_pointer_capture(pointer_id);
        active.remove_pointer_listeners();
    }
    let mut inner = shared.inner.borrow_mut();
    inner.active_pointer_id = -1;
}

fn apply_drag_width_rc(shared: &Rc<Shared>, host: &Rc<HostCell>) {
    apply_drag_width(shared, host);
}

fn end_drag_rc(shared: &Rc<Shared>, host: &Rc<HostCell>) {
    end_drag_state(shared, host);
}

pub struct UseResizable {
    shared: Rc<Shared>,
    host: Rc<HostCell>,
}

impl UseResizable {
    pub fn width(&self) -> f64 {
        self.shared.inner.borrow().width
    }

    pub fn dragging(&self) -> bool {
        self.shared.inner.borrow().dragging
    }

    pub fn cursor(&self) -> String {
        let inner = self.shared.inner.borrow();
        cursor_for(&inner, inner.drag_width.unwrap_or(inner.width))
    }

    pub fn clamp(&self, value: f64) -> f64 {
        clamp_inner(&self.shared.inner.borrow(), value)
    }

    pub fn set_width(&self, value: f64) {
        set_width_state(&self.shared, &self.host, value);
    }

    pub fn sync_bounds(&self) {
        let (dragging, committed) = {
            let inner = self.shared.inner.borrow();
            (inner.dragging, inner.committed)
        };
        if dragging {
            return;
        }
        let next = {
            let inner = self.shared.inner.borrow();
            clamp_inner(&inner, committed)
        };
        self.shared.inner.borrow_mut().width = next;
    }

    pub fn on_pointer_down(&self, event: &mut ResizablePointerEvent) {
        event.prevent_default();
        let start = {
            let mut inner = self.shared.inner.borrow_mut();
            inner.dragging = true;
            inner.start_x = if inner.options.axis == ResizeAxis::X {
                event.client_x
            } else {
                event.client_y
            };
            let start_width = clamp_inner(&inner, inner.width);
            inner.start_width = start_width;
            inner.latest_drag_width = start_width;
            inner.active_el = event.current_target.take();
            inner.active_pointer_id = event.pointer_id;
            start_width
        };
        raise_shield_state(&self.shared, &self.host, start);
        let pointer_id = self.shared.inner.borrow().active_pointer_id;
        let mut inner = self.shared.inner.borrow_mut();
        if let Some(active) = inner.active_el.as_mut() {
            let _ = active.set_pointer_capture(pointer_id);
            active.add_pointer_listeners();
        }
    }

    fn on_pointer_move(&self, client_x: f64, client_y: f64, buttons: i64) {
        let (dragging, axis, raf_id) = {
            let mut inner = self.shared.inner.borrow_mut();
            if !inner.dragging {
                return;
            }
            if buttons == 0 {
                drop(inner);
                end_drag_state(&self.shared, &self.host);
                return;
            }
            inner.latest_client_x = if inner.options.axis == ResizeAxis::X {
                client_x
            } else {
                client_y
            };
            (inner.dragging, inner.options.axis, inner.raf_id)
        };
        let _ = axis;
        if !dragging || raf_id != 0 {
            return;
        }
        let shared = self.shared.clone();
        let host = self.host.clone();
        let callback = Box::new(move || apply_drag_width_rc(&shared, &host));
        let scheduled = self.host.host.borrow_mut().request_animation_frame(callback);
        match scheduled {
            Some(id) => {
                self.shared.inner.borrow_mut().raf_id = id;
            }
            None => {
                apply_drag_width(&self.shared, &self.host);
            }
        }
    }

    /// Host event bridge for pointermove.
    pub fn on_pointer_move_event(&self, client_x: f64, client_y: f64, buttons: i64) {
        self.on_pointer_move(client_x, client_y, buttons);
    }

    pub fn end_drag(&self) {
        end_drag_state(&self.shared, &self.host);
    }

    pub fn on_pointer_up(&self) {
        self.end_drag();
    }

    pub fn on_pointer_cancel(&self) {
        self.end_drag();
    }

    pub fn on_lost_pointer_capture(&self) {
        self.end_drag();
    }

    pub fn on_shield_pointer_event(&self) {
        self.end_drag();
    }

    pub fn on_window_blur(&self) {
        self.end_drag();
    }

    pub fn on_before_unmount(&self) {
        self.end_drag();
    }

    // TS interface spellings.
    pub fn setWidth(&self, value: f64) { self.set_width(value); }
    pub fn onPointerDown(&self, event: &mut ResizablePointerEvent) { self.on_pointer_down(event); }
}

pub fn use_resizable(options: UseResizableOptions, host: Box<dyn ResizableHost>) -> UseResizable {
    let host = Rc::new(HostCell { host: RefCell::new(host) });
    let committed = read_stored(&host, &options.storage_key).unwrap_or(options.default_width);
    let placeholder = Inner {
        options: Options {
            storage_key: options.storage_key,
            default_width: options.default_width,
            min: options.min,
            max: options.max,
            reverse: options.reverse,
            axis: options.axis,
            apply_live: options.apply_live,
            persist: options.persist,
        },
        width: 0.0,
        dragging: false,
        drag_width: None,
        committed,
        shield: None,
        start_x: 0.0,
        start_width: 0.0,
        active_el: None,
        active_pointer_id: -1,
        latest_client_x: 0.0,
        raf_id: 0,
        latest_drag_width: 0.0,
    };
    let initial_width = clamp_inner(&placeholder, committed);
    let shared = Rc::new(Shared {
        inner: RefCell::new(Inner {
            width: initial_width,
            ..placeholder
        }),
    });
    UseResizable { shared, host }
}

pub fn useResizable(options: UseResizableOptions, host: Box<dyn ResizableHost>) -> UseResizable {
    use_resizable(options, host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeHostShared {
        storage: std::collections::HashMap<String, String>,
        shield_present: bool,
        shield_cursor: String,
        shield_removals: usize,
        blur_listeners: usize,
        raf_supported: bool,
        next_raf: u64,
        pending: Vec<(u64, Box<dyn FnMut()>)>,
        cancelled: Vec<u64>,
        create_shield_calls: usize,
    }

    #[derive(Clone)]
    struct FakeHost(Rc<RefCell<FakeHostShared>>);

    struct FakeShield(Rc<RefCell<FakeHostShared>>);
    impl ResizableShield for FakeShield {
        fn cursor(&self) -> String {
            self.0.borrow().shield_cursor.clone()
        }
        fn set_cursor(&mut self, cursor: &str) {
            self.0.borrow_mut().shield_cursor = cursor.to_string();
        }
        fn remove(&mut self) {
            let mut shared = self.0.borrow_mut();
            shared.shield_present = false;
            shared.shield_removals += 1;
        }
    }

    impl ResizableHost for FakeHost {
        fn storage_get(&mut self, key: &str) -> Option<String> {
            self.0.borrow().storage.get(key).cloned()
        }
        fn storage_set(&mut self, key: &str, value: &str) {
            self.0
                .borrow_mut()
                .storage
                .insert(key.to_string(), value.to_string());
        }
        fn create_shield(&mut self, cursor: &str) -> Option<Box<dyn ResizableShield>> {
            let mut shared = self.0.borrow_mut();
            shared.create_shield_calls += 1;
            shared.shield_present = true;
            shared.shield_cursor = cursor.to_string();
            drop(shared);
            Some(Box::new(FakeShield(self.0.clone())))
        }
        fn add_window_blur_listener(&mut self) {
            self.0.borrow_mut().blur_listeners += 1;
        }
        fn remove_window_blur_listener(&mut self) {
            let mut shared = self.0.borrow_mut();
            shared.blur_listeners = shared.blur_listeners.saturating_sub(1);
        }
        fn request_animation_frame(&mut self, callback: Box<dyn FnMut()>) -> Option<u64> {
            let mut shared = self.0.borrow_mut();
            if !shared.raf_supported {
                return None;
            }
            shared.next_raf += 1;
            let id = shared.next_raf;
            shared.pending.push((id, callback));
            Some(id)
        }
        fn cancel_animation_frame(&mut self, id: u64) {
            let mut shared = self.0.borrow_mut();
            shared.cancelled.push(id);
            shared.pending.retain(|(pending_id, _)| *pending_id != id);
        }
    }

    #[derive(Default)]
    struct FakeElShared {
        capture: Option<i64>,
        released: Vec<i64>,
        listeners: bool,
        listener_toggles: usize,
    }

    #[derive(Clone)]
    struct FakeEl(Rc<RefCell<FakeElShared>>);
    impl ResizableActiveElement for FakeEl {
        fn set_pointer_capture(&mut self, pointer_id: i64) -> bool {
            self.0.borrow_mut().capture = Some(pointer_id);
            true
        }
        fn release_pointer_capture(&mut self, pointer_id: i64) {
            self.0.borrow_mut().released.push(pointer_id);
            self.0.borrow_mut().capture = None;
        }
        fn add_pointer_listeners(&mut self) {
            let mut shared = self.0.borrow_mut();
            shared.listeners = true;
            shared.listener_toggles += 1;
        }
        fn remove_pointer_listeners(&mut self) {
            let mut shared = self.0.borrow_mut();
            shared.listeners = false;
            shared.listener_toggles += 1;
        }
    }

    fn make_host(raf_supported: bool) -> (FakeHost, Rc<RefCell<FakeHostShared>>) {
        let shared = Rc::new(RefCell::new(FakeHostShared {
            raf_supported,
            ..Default::default()
        }));
        (
            FakeHost(shared.clone()),
            shared,
        )
    }

    fn num(value: f64) -> NumberGetter {
        Rc::new(move || value)
    }

    fn options(min: NumberGetter, max: NumberGetter) -> UseResizableOptions {
        UseResizableOptions::new("panel", 200.0, min, max)
    }

    fn flush_frames(shared: &Rc<RefCell<FakeHostShared>>) {
        loop {
            let next = {
                let mut data = shared.borrow_mut();
                if data.pending.is_empty() {
                    None
                } else {
                    Some(data.pending.remove(0))
                }
            };
            match next {
                Some((_, mut callback)) => callback(),
                None => break,
            }
        }
    }

    #[core::prelude::v1::test]
    fn clamp_uses_js_rounding_fallback_on_non_finite_and_cursor_rules() {
        let (host, shared) = make_host(true);
        shared.borrow_mut().storage.insert("panel".into(), "250".into());
        let resizable = use_resizable(options(num(100.0), num(300.0)), Box::new(host));
        assert_eq!(resizable.width(), 250.0);
        assert_eq!(resizable.clamp(150.4), 150.0);
        assert_eq!(resizable.clamp(150.5), 151.0);
        assert_eq!(resizable.clamp(0.5), 100.0);
        assert_eq!(resizable.clamp(1000.0), 300.0);
        assert_eq!(resizable.clamp(f64::NAN), 200.0);
        assert_eq!(resizable.clamp(f64::INFINITY), 200.0);
        assert_eq!(resizable.cursor(), "col-resize");
        resizable.set_width(100.0);
        assert_eq!(resizable.cursor(), "e-resize");
        resizable.set_width(300.0);
        assert_eq!(resizable.cursor(), "w-resize");

        // Reversed axis flips grow/shrink cursor sides.
        let (host2, shared2) = make_host(true);
        let mut opts = options(num(100.0), num(300.0));
        opts.reverse = Some(Rc::new(|| true));
        opts.axis = ResizeAxis::Y;
        let resizable2 = use_resizable(opts, Box::new(host2));
        resizable2.set_width(300.0);
        assert_eq!(resizable2.cursor(), "s-resize");
        resizable2.set_width(100.0);
        assert_eq!(resizable2.cursor(), "n-resize");
        resizable2.set_width(200.0);
        assert_eq!(resizable2.cursor(), "row-resize");
        let _ = shared2;
        let _ = shared;
    }

    #[core::prelude::v1::test]
    fn stored_values_parse_like_number_and_invalid_fall_back() {
        for (raw, expected) in [("", 100.0), ("  ", 100.0), ("abc", 200.0), ("Infinity", 200.0), ("180.6", 181.0)] {
            let (host, shared) = make_host(true);
            shared.borrow_mut().storage.insert("panel".into(), raw.into());
            let resizable = use_resizable(options(num(100.0), num(300.0)), Box::new(host));
            assert_eq!(resizable.width(), expected, "raw={:?}", raw);
        }
    }

    #[core::prelude::v1::test]
    fn set_width_persist_gate_and_storage_format() {
        let (host, shared) = make_host(true);
        let allow = Rc::new(RefCell::new(true));
        let allow_setter = allow.clone();
        let mut opts = options(num(10.0), num(100.0));
        opts.persist = Some(Box::new(move || *allow_setter.borrow()));
        let resizable = use_resizable(opts, Box::new(host));
        resizable.set_width(42.4);
        assert_eq!(resizable.width(), 42.0);
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("42"));
        *allow.borrow_mut() = false;
        resizable.set_width(55.0);
        assert_eq!(resizable.width(), 55.0);
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("42"));
    }

    #[core::prelude::v1::test]
    fn pointer_drag_schedules_raf_applies_live_and_finishes() {
        let (host, shared) = make_host(true);
        let el_shared = Rc::new(RefCell::new(FakeElShared::default()));
        let live_updates = Rc::new(RefCell::new(Vec::<f64>::new()));
        let updates = live_updates.clone();
        let mut opts = options(num(50.0), num(400.0));
        opts.apply_live = Some(Box::new(move |w| updates.borrow_mut().push(w)));
        let resizable = use_resizable(opts, Box::new(host));
        assert_eq!(resizable.width(), 200.0);

        let mut event = ResizablePointerEvent::new(50.0, 10.0, 7, 0);
        event.current_target = Some(Box::new(FakeEl(el_shared.clone())));
        resizable.on_pointer_down(&mut event);
        assert!(event.default_prevented);
        assert!(resizable.dragging());
        assert!(event.current_target.is_none());
        assert_eq!(el_shared.borrow().capture, Some(7));
        assert!(el_shared.borrow().listeners);
        assert!(shared.borrow().shield_present);
        assert_eq!(shared.borrow().shield_cursor, "col-resize");
        assert_eq!(shared.borrow().blur_listeners, 1);

        resizable.on_pointer_move_event(80.0, 0.0, 1);
        resizable.on_pointer_move_event(90.0, 0.0, 1);
        // Only one RAF scheduled until it fires.
        assert_eq!(shared.borrow().pending.len(), 1);
        assert_eq!(*live_updates.borrow(), Vec::<f64>::new());
        flush_frames(&shared);
        assert_eq!(*live_updates.borrow(), vec![240.0]);
        assert_eq!(resizable.width(), 200.0); // applyLive keeps committed width until drop
        assert_eq!(resizable.cursor(), "col-resize");
        resizable.on_pointer_move_event(500.0, 0.0, 1);
        flush_frames(&shared);
        assert_eq!(*live_updates.borrow(), vec![240.0, 400.0]);
        assert_eq!(resizable.cursor(), "w-resize");

        resizable.end_drag();
        assert!(!resizable.dragging());
        assert_eq!(resizable.width(), 400.0);
        assert_eq!(resizable.cursor(), "w-resize");
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("400"));
        assert!(!shared.borrow().shield_present);
        assert_eq!(shared.borrow().blur_listeners, 0);
        assert_eq!(el_shared.borrow().released, vec![7]);
        assert!(!el_shared.borrow().listeners);
    }

    #[core::prelude::v1::test]
    fn drag_without_apply_live_updates_width_live_and_commits_on_end() {
        let (host, shared) = make_host(true);
        let resizable = use_resizable(options(num(50.0), num(400.0)), Box::new(host));
        let mut event = ResizablePointerEvent::new(100.0, 0.0, 1, 0);
        resizable.on_pointer_down(&mut event);
        resizable.on_pointer_move_event(60.0, 0.0, 1);
        // Before RAF runs nothing applies.
        assert_eq!(resizable.width(), 200.0);
        flush_frames(&shared);
        assert_eq!(resizable.width(), 160.0);
        resizable.end_drag();
        assert_eq!(resizable.width(), 160.0);
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("160"));
        assert_eq!(el_shared_placeholder(), ());
    }

    fn el_shared_placeholder() {}

    #[core::prelude::v1::test]
    fn synchronous_fallback_when_raf_unavailable_and_zero_buttons_ends_drag() {
        let (host, shared) = make_host(false);
        let resizable = use_resizable(options(num(50.0), num(400.0)), Box::new(host));
        let mut event = ResizablePointerEvent::new(100.0, 0.0, 1, 0);
        resizable.on_pointer_down(&mut event);
        resizable.on_pointer_move_event(120.0, 0.0, 1);
        assert_eq!(resizable.width(), 220.0);
        // buttons === 0 during a move ends the drag without applying that move.
        resizable.on_pointer_move_event(300.0, 0.0, 0);
        assert!(!resizable.dragging());
        assert_eq!(resizable.width(), 220.0);
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("220"));
        assert!(!shared.borrow().shield_present);
        assert!(shared.borrow().pending.is_empty());
    }

    #[core::prelude::v1::test]
    fn end_drag_without_movement_reclamps_width_and_does_not_write() {
        let (host, shared) = make_host(true);
        let min = Rc::new(RefCell::new(100.0));
        let min_get = min.clone();
        let resizable = use_resizable(options(Rc::new(move || *min_get.borrow()), num(300.0)), Box::new(host));
        // Stored width 200; bounds change while dragging so no sync watcher update.
        *min.borrow_mut() = 250.0;
        let mut event = ResizablePointerEvent::new(10.0, 0.0, 1, 0);
        resizable.on_pointer_down(&mut event);
        // startWidth clamps current width to 250 -> latest drag width equals startWidth, so end only reclamps.
        resizable.end_drag();
        assert_eq!(resizable.width(), 250.0);
        assert!(shared.borrow().storage.get("panel").is_none());
    }

    #[core::prelude::v1::test]
    fn raf_cancel_on_end_and_lost_capture_window_blur_shield_events_end_drag() {
        let (host, shared) = make_host(true);
        let resizable = use_resizable(options(num(50.0), num(400.0)), Box::new(host));
        let mut event = ResizablePointerEvent::new(0.0, 0.0, 1, 0);
        resizable.on_pointer_down(&mut event);
        resizable.on_pointer_move_event(10.0, 0.0, 1);
        resizable.end_drag();
        assert_eq!(shared.borrow().cancelled, vec![1]);
        assert_eq!(resizable.width(), 210.0);
        assert_eq!(shared.borrow().storage.get("panel").map(String::as_str), Some("210"));

        for trigger in ["lost", "blur", "shield"] {
            let mut event = ResizablePointerEvent::new(0.0, 0.0, 2, 0);
            resizable.on_pointer_down(&mut event);
            assert!(resizable.dragging());
            match trigger {
                "lost" => resizable.on_lost_pointer_capture(),
                "blur" => resizable.on_window_blur(),
                _ => resizable.on_shield_pointer_event(),
            }
            assert!(!resizable.dragging(), "trigger={}", trigger);
            assert!(!shared.borrow().shield_present);
            assert_eq!(shared.borrow().blur_listeners, 0);
        }
    }

    #[core::prelude::v1::test]
    fn watch_bounds_syncs_width_only_when_not_dragging_and_unmount_ends_drag() {
        let (host, shared) = make_host(true);
        let min = Rc::new(RefCell::new(50.0));
        let max = Rc::new(RefCell::new(300.0));
        let min_get = min.clone();
        let max_get = max.clone();
        let resizable = use_resizable(
            options(Rc::new(move || *min_get.borrow()), Rc::new(move || *max_get.borrow())),
            Box::new(host),
        );
        resizable.set_width(250.0);
        *max.borrow_mut() = 150.0;
        resizable.sync_bounds();
        assert_eq!(resizable.width(), 150.0);

        let mut event = ResizablePointerEvent::new(0.0, 0.0, 1, 0);
        resizable.on_pointer_down(&mut event);
        *max.borrow_mut() = 120.0;
        resizable.sync_bounds();
        assert!(resizable.dragging());
        assert_eq!(resizable.width(), 150.0);

        resizable.on_before_unmount();
        assert!(!resizable.dragging());
        assert_eq!(resizable.width(), 120.0);
        assert!(!shared.borrow().shield_present);
    }
}
