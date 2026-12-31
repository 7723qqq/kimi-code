//! Port of `packages/app-markdown/src/lib/tableWide.ts`.
//!
//! DOM access is injected through [`TableWideDom`]. The controller keeps the
//! module-level bookkeeping from the TS module (actions per wrapper, cached
//! action layout, ResizeObserver subscriptions, animation frames, copy feedback
//! timers, and root ownership) and drives the same DOM mutations and events.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::codeTooltip::CODE_TIP_ATTR;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/tableWide.ts";
pub const TS_LINES: usize = 286;

pub const TS_FUNCTIONS: &[&str] = &[
    "isTableWideHost",
    "positionTableActions",
    "tableWidthTransitionMs",
    "pruneTableWideToggles",
    "destroyTableWideToggles",
    "ensureTableWideToggle",
    "toggleTableWide",
];

pub const TABLE_WIDE_CLASS: &str = "md-table-wide";
pub const TABLE_TOGGLE_CLASS: &str = "md-table-toggle";
pub const TABLE_COPY_CLASS: &str = "md-table-copy";
pub const TABLE_ACTIONS_CLASS: &str = "md-table-actions";
pub const TABLE_LAYOUT_EVENT: &str = "kimi-table-layout";
pub const TABLE_TOGGLE_EVENT: &str = "kimi-table-toggle";

const WIDEN_ICON: &str =
    "<svg width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><polyline points=\"15 3 21 3 21 9\"/><polyline points=\"9 21 3 21 3 15\"/><line x1=\"21\" y1=\"3\" x2=\"14\" y2=\"10\"/><line x1=\"3\" y1=\"21\" x2=\"10\" y2=\"14\"/></svg>";
const RESTORE_ICON: &str =
    "<svg width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><polyline points=\"4 14 10 14 10 20\"/><polyline points=\"20 10 14 10 14 4\"/><line x1=\"14\" y1=\"10\" x2=\"21\" y2=\"3\"/><line x1=\"3\" y1=\"21\" x2=\"10\" y2=\"14\"/></svg>";
const COPY_ICON: &str = "<svg class=\"kw-icon\" width=\"14\" height=\"14\" aria-hidden=\"true\" viewBox=\"0 0 24 24\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\n<path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"M17 7.09961C19.1539 7.09961 20.9004 8.84609 20.9004 11V17C20.9004 19.1539 19.1539 20.9004 17 20.9004H11C8.84609 20.9004 7.09961 19.1539 7.09961 17V11C7.09961 8.84609 8.84609 7.09961 11 7.09961H17ZM11 8.90039C9.8402 8.90039 8.90039 9.8402 8.90039 11V17C8.90039 18.1598 9.8402 19.0996 11 19.0996H17C18.1598 19.0996 19.0996 18.1598 19.0996 17V11C19.0996 9.8402 18.1598 8.90039 17 8.90039H11Z\" fill=\"currentColor\"/>\n<path d=\"M13 3.09961C14.4447 3.09961 15.705 3.88644 16.3779 5.0498C16.6265 5.47999 16.4789 6.03049 16.0488 6.2793C15.6186 6.52781 15.0681 6.38029 14.8193 5.9502C14.4548 5.32041 13.776 4.90039 13 4.90039H7C5.8402 4.90039 4.90039 5.8402 4.90039 7V13C4.90039 13.776 5.32041 14.4548 5.9502 14.8193C6.38029 15.0681 6.52781 15.6186 6.2793 16.0488C6.03049 16.4789 5.47999 16.6265 5.0498 16.3779C3.88644 15.705 3.09961 14.4447 3.09961 13V7C3.09961 4.84609 4.84609 3.09961 7 3.09961H13Z\" fill=\"currentColor\"/>\n</svg>";
const CHECK_ICON: &str = "<svg class=\"kw-icon\" width=\"14\" height=\"14\" aria-hidden=\"true\" viewBox=\"0 0 24 24\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\n<path d=\"M19.3027 5.9053C19.6542 5.55397 20.2247 5.55388 20.5761 5.9053C20.9273 6.25675 20.9273 6.82734 20.5761 7.17874L9.65911 18.0948C9.30773 18.4461 8.73814 18.446 8.38665 18.0948L3.42376 13.1328C3.0726 12.7814 3.07263 12.2118 3.42376 11.8604C3.77524 11.509 4.34575 11.5089 4.6972 11.8604L9.02239 16.1856L19.3027 5.9053Z\" fill=\"currentColor\"/>\n</svg>";

const COPY_FEEDBACK_MS: u64 = 1400;
const TABLE_TRANSITION_FALLBACK_MS: f64 = 160.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableWideToggleLabels {
    pub widen: String,
    pub restore: String,
    pub copy: String,
}

pub type TableSourceResolver = Rc<dyn Fn(u64) -> Option<String>>;
pub type TableWideCallback = Box<dyn FnMut(&mut dyn TableWideDom)>;
pub type TableWideCopyCallback = Box<dyn FnMut(&mut dyn TableWideDom, bool)>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableWideRect {
    pub top: f64,
    pub left: f64,
    pub right: f64,
    pub width: f64,
    pub height: f64,
}

pub trait TableWideDom {
    fn create_element(&mut self, tag: &str) -> u64;
    fn set_class_name(&mut self, element: u64, class_name: &str);
    fn class_list_toggle(&mut self, element: u64, class_name: &str) -> bool;
    fn class_list_contains(&mut self, element: u64, class_name: &str) -> bool;
    fn set_inner_html(&mut self, element: u64, html: &str);
    fn set_attribute(&mut self, element: u64, name: &str, value: &str);
    fn get_attribute(&mut self, element: u64, name: &str) -> Option<String>;
    fn append_child(&mut self, parent: u64, child: u64);
    fn insert_before(&mut self, parent: u64, child: u64, reference: Option<u64>);
    fn remove_node(&mut self, element: u64);
    fn parent_element(&mut self, element: u64) -> Option<u64>;
    fn next_sibling(&mut self, element: u64) -> Option<u64>;
    fn closest(&mut self, element: u64, selector: &str) -> Option<u64>;
    fn contains(&mut self, ancestor: u64, node: u64) -> bool;
    fn bounding_rect(&mut self, element: u64) -> TableWideRect;
    fn client_width(&mut self, element: u64) -> f64;
    fn computed_column_gap(&mut self, element: u64) -> String;
    fn computed_overflow_x(&mut self, element: u64) -> String;
    fn root_css_property(&mut self, name: &str) -> Option<String>;
    fn set_style_property(&mut self, element: u64, property: &str, value: &str);
    fn add_click_listener(&mut self, element: u64, callback: TableWideCallback);
    fn dispatch_event(&mut self, element: u64, event_type: &str, bubbles: bool) -> bool;
    fn prevent_default(&mut self) {}
    fn stop_propagation(&mut self) {}
    fn create_resize_observer(&mut self, callback: TableWideCallback) -> u64;
    fn resize_observe(&mut self, observer: u64, element: u64);
    fn resize_unobserve(&mut self, observer: u64, element: u64);
    fn resize_disconnect(&mut self, observer: u64);
    fn supports_animation_frame(&mut self) -> bool {
        true
    }
    fn request_animation_frame(&mut self, callback: TableWideCallback) -> Option<u64>;
    fn cancel_animation_frame(&mut self, frame: u64);
    fn set_timeout(&mut self, delay_ms: u64, callback: TableWideCallback) -> u64;
    fn clear_timeout(&mut self, timer: u64);
    fn copy_text_to_clipboard(&mut self, text: &str, callback: TableWideCopyCallback);
    fn now_ms(&mut self) -> f64;
}

#[derive(Default)]
pub struct DesktopTableWideDom {
    pub next_id: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
}

impl TableWideDom for DesktopTableWideDom {
    fn create_element(&mut self, _tag: &str) -> u64 { self.next_id += 1; self.next_id }
    fn set_class_name(&mut self, _element: u64, _class_name: &str) {}
    fn class_list_toggle(&mut self, _element: u64, _class_name: &str) -> bool { false }
    fn class_list_contains(&mut self, _element: u64, _class_name: &str) -> bool { false }
    fn set_inner_html(&mut self, _element: u64, _html: &str) {}
    fn set_attribute(&mut self, _element: u64, _name: &str, _value: &str) {}
    fn get_attribute(&mut self, _element: u64, _name: &str) -> Option<String> { None }
    fn append_child(&mut self, _parent: u64, _child: u64) {}
    fn insert_before(&mut self, _parent: u64, _child: u64, _reference: Option<u64>) {}
    fn remove_node(&mut self, _element: u64) {}
    fn parent_element(&mut self, _element: u64) -> Option<u64> { None }
    fn next_sibling(&mut self, _element: u64) -> Option<u64> { None }
    fn closest(&mut self, _element: u64, _selector: &str) -> Option<u64> { None }
    fn contains(&mut self, _ancestor: u64, _node: u64) -> bool { false }
    fn bounding_rect(&mut self, _element: u64) -> TableWideRect { TableWideRect::default() }
    fn client_width(&mut self, _element: u64) -> f64 { 0.0 }
    fn computed_column_gap(&mut self, _element: u64) -> String { String::new() }
    fn computed_overflow_x(&mut self, _element: u64) -> String { String::new() }
    fn root_css_property(&mut self, _name: &str) -> Option<String> { None }
    fn set_style_property(&mut self, _element: u64, _property: &str, _value: &str) {}
    fn add_click_listener(&mut self, _element: u64, _callback: TableWideCallback) {}
    fn dispatch_event(&mut self, _element: u64, _event_type: &str, _bubbles: bool) -> bool { false }
    fn create_resize_observer(&mut self, _callback: TableWideCallback) -> u64 { self.next_id += 1; self.next_id }
    fn resize_observe(&mut self, _observer: u64, _element: u64) {}
    fn resize_unobserve(&mut self, _observer: u64, _element: u64) {}
    fn resize_disconnect(&mut self, _observer: u64) {}
    fn request_animation_frame(&mut self, _callback: TableWideCallback) -> Option<u64> { None }
    fn cancel_animation_frame(&mut self, _frame: u64) {}
    fn set_timeout(&mut self, _delay_ms: u64, _callback: TableWideCallback) -> u64 {
        self.next_id += 1;
        self.active_timers.insert(self.next_id);
        self.next_id
    }
    fn clear_timeout(&mut self, timer: u64) { self.active_timers.remove(&timer); }
    fn copy_text_to_clipboard(&mut self, _text: &str, mut callback: TableWideCopyCallback) {
        callback(self, true);
    }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Copy)]
struct ActionsRecord {
    actions: u64,
    toggle: u64,
    copy: Option<u64>,
}

#[derive(Clone, Default)]
struct TableActionsLayout {
    ancestors: Vec<u64>,
    gap: f64,
}

#[derive(Default)]
struct TableWideState {
    wrapper_actions: HashMap<u64, ActionsRecord>,
    actions_layouts: HashMap<u64, TableActionsLayout>,
    actions_observers: HashMap<u64, u64>,
    actions_frames: HashMap<u64, u64>,
    copy_feedback_timers: HashMap<u64, u64>,
    actioned_wrappers: Vec<(u64, u64)>,
    wrapper_labels: HashMap<u64, TableWideToggleLabels>,
}

#[derive(Clone, Default)]
pub struct TableWideController {
    state: Rc<RefCell<TableWideState>>,
}

impl TableWideController {
    pub fn new() -> Self {
        Self::default()
    }
}

fn js_parse_float(raw: &str) -> f64 {
    let text = raw.trim_start();
    let bytes = text.as_bytes();
    let mut index = 0;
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
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        has_digits = has_digits || index > fraction_start;
    }
    if !has_digits {
        return f64::NAN;
    }
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let save = index;
        index += 1;
        if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
            index += 1;
        }
        let exp_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exp_start {
            index = save;
        }
    }
    text[..index].parse::<f64>().unwrap_or(f64::NAN)
}

fn js_number_to_string(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        return format!("{:.0}", value);
    }
    format!("{}", value)
}

fn sync_table_action_labels(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
    labels: &TableWideToggleLabels,
) {
    let wide = host.class_list_contains(wrapper, TABLE_WIDE_CLASS);
    let toggle_label = if wide { &labels.restore } else { &labels.widen };
    let record = state.borrow().wrapper_actions.get(&wrapper).copied();
    if let Some(record) = record {
        if host.get_attribute(record.toggle, "aria-label").as_deref() != Some(toggle_label.as_str()) {
            host.set_attribute(record.toggle, "aria-label", toggle_label);
            host.set_attribute(record.toggle, CODE_TIP_ATTR, toggle_label);
        }
        if let Some(copy) = record.copy {
            if host.get_attribute(copy, "aria-label").as_deref() != Some(labels.copy.as_str()) {
                host.set_attribute(copy, "aria-label", &labels.copy);
                host.set_attribute(copy, CODE_TIP_ATTR, &labels.copy);
            }
        }
    }
}

pub fn is_table_wide_host(host: &mut dyn TableWideDom, wrapper: u64) -> bool {
    host.closest(wrapper, ".a-msg .msg").is_some()
}

fn table_actions_clipping_ancestors(host: &mut dyn TableWideDom, host_element: u64) -> Vec<u64> {
    let mut ancestors = Vec::new();
    let mut ancestor = host.parent_element(host_element);
    while let Some(element) = ancestor {
        let overflow_x = host.computed_overflow_x(element);
        if matches!(overflow_x.as_str(), "auto" | "hidden" | "scroll" | "clip") {
            ancestors.push(element);
        }
        ancestor = host.parent_element(element);
    }
    ancestors
}

fn read_table_actions_layout(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
    host_element: u64,
    actions: u64,
) -> TableActionsLayout {
    let ancestors = table_actions_clipping_ancestors(host, host_element);
    let raw_gap = host.computed_column_gap(actions);
    let parsed_gap = js_parse_float(&raw_gap);
    let gap = if parsed_gap.is_finite() { parsed_gap } else { 0.0 };
    let layout = TableActionsLayout { ancestors, gap };
    state.borrow_mut().actions_layouts.insert(wrapper, layout.clone());
    layout
}

fn table_actions_clip_right(host: &mut dyn TableWideDom, ancestors: &[u64]) -> f64 {
    let mut right = f64::INFINITY;
    for ancestor in ancestors {
        let rect = host.bounding_rect(*ancestor);
        right = right.min(rect.left + host.client_width(*ancestor));
    }
    right
}

fn position_table_actions_state(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
) {
    let Some(host_element) = host.parent_element(wrapper) else {
        return;
    };
    let Some(actions) = state.borrow().wrapper_actions.get(&wrapper).map(|r| r.actions) else {
        return;
    };
    let layout = match state.borrow().actions_layouts.get(&wrapper).cloned() {
        Some(layout) => layout,
        None => read_table_actions_layout(state, host, wrapper, host_element, actions),
    };
    let wrapper_rect = host.bounding_rect(wrapper);
    let host_rect = host.bounding_rect(host_element);
    let gap = layout.gap;
    let mut left = wrapper_rect.right - host_rect.left + gap;
    let actions_width = host.bounding_rect(actions).width;
    let clip_right = table_actions_clip_right(host, &layout.ancestors);
    if actions_width > 0.0 && left + host_rect.left + actions_width + gap > clip_right {
        left = (wrapper_rect.right - host_rect.left - actions_width - gap)
            .min(clip_right - host_rect.left - actions_width - gap);
    }
    host.set_style_property(
        actions,
        "left",
        &format!("{}px", js_number_to_string(left)),
    );
    host.set_style_property(
        actions,
        "top",
        &format!(
            "{}px",
            js_number_to_string(wrapper_rect.top - host_rect.top)
        ),
    );
}

pub fn position_table_actions(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    wrapper: u64,
) {
    position_table_actions_state(&controller.state, host, wrapper);
}

pub fn table_width_transition_ms(host: &mut dyn TableWideDom) -> f64 {
    let raw = match host.root_css_property("--duration-base") {
        Some(value) => value.trim().to_string(),
        None => String::new(),
    };
    let parsed = js_parse_float(&raw);
    if !parsed.is_finite() {
        return TABLE_TRANSITION_FALLBACK_MS;
    }
    if raw.ends_with("ms") {
        parsed
    } else {
        parsed * 1000.0
    }
}

#[derive(Clone)]
struct FrameStep {
    state: Rc<RefCell<TableWideState>>,
    wrapper: u64,
    deadline: f64,
}

impl FrameStep {
    fn boxed(self) -> TableWideCallback {
        Box::new(move |host| self.run(host))
    }

    fn run(&self, host: &mut dyn TableWideDom) {
        position_table_actions_state(&self.state, host, self.wrapper);
        if host.now_ms() >= self.deadline {
            self.state.borrow_mut().actions_frames.remove(&self.wrapper);
            return;
        }
        let next = self.clone();
        match host.request_animation_frame(next.boxed()) {
            Some(frame) => {
                self.state
                    .borrow_mut()
                    .actions_frames
                    .insert(self.wrapper, frame);
            }
            None => {
                self.state.borrow_mut().actions_frames.remove(&self.wrapper);
            }
        }
    }
}

fn track_table_actions_while_resizing(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
) {
    if !host.supports_animation_frame() {
        return;
    }
    let pending = state.borrow().actions_frames.get(&wrapper).copied();
    if let Some(frame) = pending {
        host.cancel_animation_frame(frame);
    }
    let deadline = host.now_ms() + table_width_transition_ms(host);
    let step = FrameStep {
        state: state.clone(),
        wrapper,
        deadline,
    };
    if let Some(frame) = host.request_animation_frame(step.boxed()) {
        state.borrow_mut().actions_frames.insert(wrapper, frame);
    }
}

fn destroy_table_wide_toggle_state(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
) {
    let observer = state.borrow_mut().actions_observers.remove(&wrapper);
    if let Some(observer) = observer {
        host.resize_disconnect(observer);
    }
    state.borrow_mut().actions_layouts.remove(&wrapper);
    let frame = state.borrow_mut().actions_frames.remove(&wrapper);
    if let Some(frame) = frame {
        host.cancel_animation_frame(frame);
    }
    state.borrow_mut().wrapper_labels.remove(&wrapper);
    let record = state.borrow().wrapper_actions.get(&wrapper).copied();
    if let Some(record) = record {
        if let Some(copy) = record.copy {
            let timer = state.borrow_mut().copy_feedback_timers.remove(&copy);
            if let Some(timer) = timer {
                host.clear_timeout(timer);
            }
        }
        host.remove_node(record.actions);
        state.borrow_mut().wrapper_actions.remove(&wrapper);
    }
    state
        .borrow_mut()
        .actioned_wrappers
        .retain(|(wrapped, _)| *wrapped != wrapper);
}

pub fn prune_table_wide_toggles(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    root: u64,
) {
    let targets: Vec<u64> = controller
        .state
        .borrow()
        .actioned_wrappers
        .iter()
        .filter(|(wrapper, home)| *home == root && !host.contains(root, *wrapper))
        .map(|(wrapper, _)| *wrapper)
        .collect();
    for wrapper in targets {
        destroy_table_wide_toggle_state(&controller.state, host, wrapper);
    }
}

pub fn find_actions(
    controller: &TableWideController,
    wrapper: u64,
) -> Option<u64> {
    controller
        .state
        .borrow()
        .wrapper_actions
        .get(&wrapper)
        .map(|record| record.actions)
}

pub fn find_toggle(
    controller: &TableWideController,
    wrapper: u64,
) -> Option<u64> {
    controller
        .state
        .borrow()
        .wrapper_actions
        .get(&wrapper)
        .map(|record| record.toggle)
}

pub fn destroy_table_wide_toggle(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    wrapper: u64,
) {
    destroy_table_wide_toggle_state(&controller.state, host, wrapper);
}

pub fn sync_layout(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    observer: u64,
    wrapper: u64,
    host_element: u64,
    actions: u64,
    observed: &Rc<RefCell<Vec<u64>>>,
) {
    sync_observer_layout(&controller.state, host, observer, wrapper, host_element, actions, observed);
}

pub fn destroy_table_wide_toggles(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    root: u64,
) {
    let targets: Vec<u64> = controller
        .state
        .borrow()
        .actioned_wrappers
        .iter()
        .filter(|(_, home)| *home == root)
        .map(|(wrapper, _)| *wrapper)
        .collect();
    for wrapper in targets {
        destroy_table_wide_toggle_state(&controller.state, host, wrapper);
    }
}

fn sync_observer_layout(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    observer: u64,
    wrapper: u64,
    host_element: u64,
    actions: u64,
    observed: &Rc<RefCell<Vec<u64>>>,
) {
    let layout = read_table_actions_layout(state, host, wrapper, host_element, actions);
    let mut observed_list = observed.borrow_mut();
    observed_list.retain(|ancestor| {
        if layout.ancestors.contains(ancestor) {
            true
        } else {
            host.resize_unobserve(observer, *ancestor);
            false
        }
    });
    for ancestor in &layout.ancestors {
        if !observed_list.contains(ancestor) {
            host.resize_observe(observer, *ancestor);
            observed_list.push(*ancestor);
        }
    }
}

pub fn ensure_table_wide_toggle(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    wrapper: u64,
    labels: &TableWideToggleLabels,
    resolve_source: Option<TableSourceResolver>,
) -> Option<u64> {
    controller
        .state
        .borrow_mut()
        .wrapper_labels
        .insert(wrapper, labels.clone());
    let existing = controller
        .state
        .borrow()
        .wrapper_actions
        .get(&wrapper)
        .copied();
    if let Some(record) = existing {
        if host.parent_element(record.actions) == host.parent_element(wrapper) {
            sync_table_action_labels(&controller.state, host, wrapper, labels);
            return Some(record.toggle);
        }
        destroy_table_wide_toggle_state(&controller.state, host, wrapper);
    }
    if !is_table_wide_host(host, wrapper) {
        return None;
    }
    let host_element = host.parent_element(wrapper)?;

    let actions = host.create_element("div");
    host.set_class_name(actions, TABLE_ACTIONS_CLASS);

    let toggle = host.create_element("button");
    host.set_attribute(toggle, "type", "button");
    host.set_class_name(toggle, TABLE_TOGGLE_CLASS);
    host.set_inner_html(toggle, WIDEN_ICON);
    host.set_attribute(toggle, "aria-label", &labels.widen);
    host.set_attribute(toggle, CODE_TIP_ATTR, &labels.widen);
    {
        let state = controller.state.clone();
        let labels = labels.clone();
        let wrapper_for_click = wrapper;
        host.add_click_listener(
            toggle,
            Box::new(move |host| {
                host.prevent_default();
                host.stop_propagation();
                host.dispatch_event(wrapper_for_click, TABLE_TOGGLE_EVENT, true);
                let latest = state
                    .borrow()
                    .wrapper_labels
                    .get(&wrapper_for_click)
                    .cloned()
                    .unwrap_or_else(|| labels.clone());
                toggle_table_wide_state(&state, host, wrapper_for_click, &latest);
            }),
        );
    }
    host.append_child(actions, toggle);

    let mut copy_button = None;
    if let Some(resolver) = resolve_source {
        let copy = host.create_element("button");
        host.set_attribute(copy, "type", "button");
        host.set_class_name(copy, TABLE_COPY_CLASS);
        host.set_inner_html(copy, COPY_ICON);
        host.set_attribute(copy, "aria-label", &labels.copy);
        host.set_attribute(copy, CODE_TIP_ATTR, &labels.copy);
        {
            let state = controller.state.clone();
            host.add_click_listener(
                copy,
                Box::new(move |host| {
                    host.prevent_default();
                    host.stop_propagation();
                    let Some(source) = resolver(wrapper) else {
                        return;
                    };
                    let state = state.clone();
                    host.copy_text_to_clipboard(
                        &source,
                        Box::new(move |host, ok| {
                            if !ok {
                                return;
                            }
                            let previous = state.borrow_mut().copy_feedback_timers.remove(&copy);
                            if let Some(previous) = previous {
                                host.clear_timeout(previous);
                            }
                            host.set_inner_html(copy, CHECK_ICON);
                            let timer_state = state.clone();
                            let timer = host.set_timeout(
                                COPY_FEEDBACK_MS,
                                Box::new(move |host| {
                                    host.set_inner_html(copy, COPY_ICON);
                                    timer_state.borrow_mut().copy_feedback_timers.remove(&copy);
                                }),
                            );
                            state.borrow_mut().copy_feedback_timers.insert(copy, timer);
                        }),
                    );
                }),
            );
        }
        host.append_child(actions, copy);
        copy_button = Some(copy);
    }

    let next_sibling = host.next_sibling(wrapper);
    host.insert_before(host_element, actions, next_sibling);
    controller.state.borrow_mut().wrapper_actions.insert(
        wrapper,
        ActionsRecord {
            actions,
            toggle,
            copy: copy_button,
        },
    );
    let home = host.closest(wrapper, ".md").unwrap_or(host_element);
    {
        let mut state = controller.state.borrow_mut();
        if let Some(existing) = state
            .actioned_wrappers
            .iter_mut()
            .find(|(wrapped, _)| *wrapped == wrapper)
        {
            existing.1 = home;
        } else {
            state.actioned_wrappers.push((wrapper, home));
        }
    }

    let observed = Rc::new(RefCell::new(Vec::<u64>::new()));
    let observer_cell = Rc::new(Cell::new(None::<u64>));
    let observer_cell_cb = observer_cell.clone();
    let state_cb = controller.state.clone();
    let observed_cb = observed.clone();
    let observer = host.create_resize_observer(Box::new(move |host| {
        let id = observer_cell_cb.get();
        if let Some(id) = id {
            sync_observer_layout(
                &state_cb,
                host,
                id,
                wrapper,
                host_element,
                actions,
                &observed_cb,
            );
        }
        position_table_actions_state(&state_cb, host, wrapper);
    }));
    observer_cell.set(Some(observer));
    host.resize_observe(observer, wrapper);
    host.resize_observe(observer, host_element);
    sync_observer_layout(
        &controller.state,
        host,
        observer,
        wrapper,
        host_element,
        actions,
        &observed,
    );
    controller
        .state
        .borrow_mut()
        .actions_observers
        .insert(wrapper, observer);

    position_table_actions_state(&controller.state, host, wrapper);
    Some(toggle)
}

fn toggle_table_wide_state(
    state: &Rc<RefCell<TableWideState>>,
    host: &mut dyn TableWideDom,
    wrapper: u64,
    labels: &TableWideToggleLabels,
) {
    let wide = host.class_list_toggle(wrapper, TABLE_WIDE_CLASS);
    let toggle = state.borrow().wrapper_actions.get(&wrapper).map(|r| r.toggle);
    if let Some(toggle) = toggle {
        host.set_inner_html(toggle, if wide { RESTORE_ICON } else { WIDEN_ICON });
        let label = if wide { &labels.restore } else { &labels.widen };
        host.set_attribute(toggle, "aria-label", label);
        host.set_attribute(toggle, CODE_TIP_ATTR, label);
    }
    position_table_actions_state(state, host, wrapper);
    track_table_actions_while_resizing(state, host, wrapper);
    host.dispatch_event(wrapper, TABLE_LAYOUT_EVENT, true);
}

pub fn toggle_table_wide(
    controller: &TableWideController,
    host: &mut dyn TableWideDom,
    wrapper: u64,
    labels: &TableWideToggleLabels,
) {
    toggle_table_wide_state(&controller.state, host, wrapper, labels);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn make_labels(widen: &str, restore: &str, copy: &str) -> TableWideToggleLabels {
        TableWideToggleLabels {
            widen: widen.to_string(),
            restore: restore.to_string(),
            copy: copy.to_string(),
        }
    }

    fn default_labels() -> TableWideToggleLabels {
        make_labels("Widen table", "Restore default width", "Copy table")
    }

    const TABLE_SOURCE: &str = "| Name | Type |\n| --- | --- |\n| Alpha | service |";

    struct TestNode {
        tag: String,
        classes: HashSet<String>,
        children: Vec<u64>,
        parent: Option<u64>,
        attrs: HashMap<String, String>,
        inner_html: String,
        style: HashMap<String, String>,
        rect_top: f64,
        rect_left: f64,
        rect_right: f64,
        rect_height: f64,
        client_width: f64,
        overflow_x: String,
        host_context: Option<u64>,
        click_listeners: Vec<TableWideCallback>,
        dispatched: Vec<(String, bool)>,
        scroll_listeners: usize,
    }

    impl TestNode {
        fn new(tag: &str) -> Self {
            Self {
                tag: tag.to_string(),
                classes: HashSet::new(),
                children: Vec::new(),
                parent: None,
                attrs: HashMap::new(),
                inner_html: String::new(),
                style: HashMap::new(),
                rect_top: 0.0,
                rect_left: 0.0,
                rect_right: 0.0,
                rect_height: 0.0,
                client_width: 0.0,
                overflow_x: "visible".to_string(),
                host_context: None,
                click_listeners: Vec::new(),
                dispatched: Vec::new(),
                scroll_listeners: 0,
            }
        }

        fn class_contains(&self, class_name: &str) -> bool {
            self.classes.contains(class_name)
        }

        fn rect(&self) -> TableWideRect {
            TableWideRect {
                top: self.rect_top,
                left: self.rect_left,
                right: self.rect_right,
                width: self.rect_right - self.rect_left,
                height: self.rect_height,
            }
        }
    }

    struct TestObserver {
        observed: Vec<u64>,
        disconnected: bool,
        callback: Option<TableWideCallback>,
    }

    struct FakeHost {
        next_id: u64,
        nodes: HashMap<u64, TestNode>,
        observers: Vec<Option<TestObserver>>,
        next_observer: u64,
        frames: Vec<(u64, TableWideCallback)>,
        next_frame: u64,
        timers: Vec<(u64, f64, TableWideCallback)>,
        next_timer: u64,
        clipboard: Vec<String>,
        copy_ok: bool,
        now: f64,
        column_gap: String,
        duration_property: Option<String>,
        computed_reads: usize,
        last_prevented: bool,
        last_stopped: bool,
        supports_raf: bool,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                next_id: 1,
                nodes: HashMap::new(),
                observers: Vec::new(),
                next_observer: 0,
                frames: Vec::new(),
                next_frame: 0,
                timers: Vec::new(),
                next_timer: 0,
                clipboard: Vec::new(),
                copy_ok: true,
                now: 0.0,
                column_gap: "6px".to_string(),
                duration_property: None,
                computed_reads: 0,
                last_prevented: false,
                last_stopped: false,
                supports_raf: true,
            }
        }

        fn add_node(&mut self, tag: &str) -> u64 {
            let id = self.next_id;
            self.next_id += 1;
            self.nodes.insert(id, TestNode::new(tag));
            id
        }

        fn node(&self, id: u64) -> &TestNode {
            self.nodes.get(&id).unwrap()
        }

        fn node_mut(&mut self, id: u64) -> &mut TestNode {
            self.nodes.get_mut(&id).unwrap()
        }

        fn fire_observer(&mut self, index: usize) {
            let mut callback = self.observers[index]
                .as_mut()
                .unwrap()
                .callback
                .take()
                .unwrap();
            callback(self);
            if let Some(observer) = self.observers[index].as_mut() {
                if !observer.disconnected {
                    observer.callback = Some(callback);
                }
            }
        }

        fn click(&mut self, element: u64) {
            let mut listeners = std::mem::take(&mut self.node_mut(element).click_listeners);
            self.last_prevented = false;
            self.last_stopped = false;
            for listener in listeners.iter_mut() {
                listener(self);
            }
            self.node_mut(element).click_listeners = listeners;
        }

        fn shift_frame(&mut self, time_ms: f64) {
            self.now = time_ms;
            let (_, mut callback) = self.frames.remove(0);
            callback(self);
        }

        fn advance_time(&mut self, delta_ms: f64) {
            self.now += delta_ms;
            loop {
                let index = self
                    .timers
                    .iter()
                    .position(|(_, due, _)| *due <= self.now);
                let Some(index) = index else {
                    break;
                };
                let (_, _, mut callback) = self.timers.remove(index);
                callback(self);
            }
        }

        fn actions_in(&self, host: u64) -> Vec<u64> {
            self.node(host)
                .children
                .iter()
                .copied()
                .filter(|child| self.node(*child).class_contains(TABLE_ACTIONS_CLASS))
                .collect()
        }

        fn find_child_by_class(&self, parent: u64, class_name: &str) -> Option<u64> {
            self.node(parent)
                .children
                .iter()
                .copied()
                .find(|child| self.node(*child).class_contains(class_name))
        }
    }

    impl TableWideDom for FakeHost {
        fn create_element(&mut self, tag: &str) -> u64 {
            self.add_node(tag)
        }

        fn set_class_name(&mut self, element: u64, class_name: &str) {
            let classes: HashSet<String> = class_name
                .split_whitespace()
                .filter(|part| !part.is_empty())
                .map(|part| part.to_string())
                .collect();
            self.node_mut(element).classes = classes;
        }

        fn class_list_toggle(&mut self, element: u64, class_name: &str) -> bool {
            let node = self.node_mut(element);
            if node.classes.contains(class_name) {
                node.classes.remove(class_name);
                false
            } else {
                node.classes.insert(class_name.to_string());
                true
            }
        }

        fn class_list_contains(&mut self, element: u64, class_name: &str) -> bool {
            self.node(element).class_contains(class_name)
        }

        fn set_inner_html(&mut self, element: u64, html: &str) {
            let node = self.node_mut(element);
            node.inner_html = html.to_string();
            node.children.clear();
        }

        fn set_attribute(&mut self, element: u64, name: &str, value: &str) {
            self.node_mut(element)
                .attrs
                .insert(name.to_string(), value.to_string());
        }

        fn get_attribute(&mut self, element: u64, name: &str) -> Option<String> {
            self.node(element).attrs.get(name).cloned()
        }

        fn append_child(&mut self, parent: u64, child: u64) {
            if let Some(old_parent) = self.node(child).parent {
                self.node_mut(old_parent)
                    .children
                    .retain(|item| *item != child);
            }
            self.node_mut(child).parent = Some(parent);
            self.node_mut(parent).children.push(child);
        }

        fn insert_before(&mut self, parent: u64, child: u64, reference: Option<u64>) {
            if let Some(old_parent) = self.node(child).parent {
                self.node_mut(old_parent)
                    .children
                    .retain(|item| *item != child);
            }
            self.node_mut(child).parent = Some(parent);
            let parent_node = self.node_mut(parent);
            if let Some(reference) = reference {
                if let Some(index) = parent_node
                    .children
                    .iter()
                    .position(|item| *item == reference)
                {
                    parent_node.children.insert(index, child);
                    return;
                }
            }
            parent_node.children.push(child);
        }

        fn remove_node(&mut self, element: u64) {
            let parent = self.node_mut(element).parent.take();
            if let Some(parent) = parent {
                self.node_mut(parent)
                    .children
                    .retain(|item| *item != element);
            }
        }

        fn parent_element(&mut self, element: u64) -> Option<u64> {
            self.node(element).parent
        }

        fn next_sibling(&mut self, element: u64) -> Option<u64> {
            let parent = self.node(element).parent?;
            let children = &self.node(parent).children;
            let index = children.iter().position(|item| *item == element)?;
            children.get(index + 1).copied()
        }

        fn closest(&mut self, element: u64, _selector: &str) -> Option<u64> {
            self.node(element).host_context
        }

        fn contains(&mut self, ancestor: u64, node: u64) -> bool {
            let mut current = Some(node);
            while let Some(id) = current {
                if id == ancestor {
                    return true;
                }
                current = self.node(id).parent;
            }
            false
        }

        fn bounding_rect(&mut self, element: u64) -> TableWideRect {
            self.node(element).rect()
        }

        fn client_width(&mut self, element: u64) -> f64 {
            self.node(element).client_width
        }

        fn computed_column_gap(&mut self, _element: u64) -> String {
            self.computed_reads += 1;
            self.column_gap.clone()
        }

        fn computed_overflow_x(&mut self, element: u64) -> String {
            self.computed_reads += 1;
            self.node(element).overflow_x.clone()
        }

        fn root_css_property(&mut self, _name: &str) -> Option<String> {
            self.duration_property.clone()
        }

        fn set_style_property(&mut self, element: u64, property: &str, value: &str) {
            self.node_mut(element)
                .style
                .insert(property.to_string(), value.to_string());
        }

        fn add_click_listener(&mut self, element: u64, callback: TableWideCallback) {
            self.node_mut(element).click_listeners.push(callback);
        }

        fn dispatch_event(&mut self, element: u64, event_type: &str, bubbles: bool) -> bool {
            self.node_mut(element)
                .dispatched
                .push((event_type.to_string(), bubbles));
            true
        }

        fn prevent_default(&mut self) {
            self.last_prevented = true;
        }

        fn stop_propagation(&mut self) {
            self.last_stopped = true;
        }

        fn create_resize_observer(&mut self, callback: TableWideCallback) -> u64 {
            let id = self.next_observer;
            self.next_observer += 1;
            self.observers.push(Some(TestObserver {
                observed: Vec::new(),
                disconnected: false,
                callback: Some(callback),
            }));
            id
        }

        fn resize_observe(&mut self, observer: u64, element: u64) {
            self.observers[observer as usize]
                .as_mut()
                .unwrap()
                .observed
                .push(element);
        }

        fn resize_unobserve(&mut self, observer: u64, element: u64) {
            self.observers[observer as usize]
                .as_mut()
                .unwrap()
                .observed
                .retain(|item| *item != element);
        }

        fn resize_disconnect(&mut self, observer: u64) {
            if let Some(entry) = self.observers[observer as usize].as_mut() {
                entry.disconnected = true;
                entry.callback = None;
            }
        }

        fn supports_animation_frame(&mut self) -> bool {
            self.supports_raf
        }

        fn request_animation_frame(&mut self, callback: TableWideCallback) -> Option<u64> {
            if !self.supports_raf {
                return None;
            }
            let id = self.next_frame;
            self.next_frame += 1;
            self.frames.push((id, callback));
            Some(id)
        }

        fn cancel_animation_frame(&mut self, frame: u64) {
            self.frames.retain(|(id, _)| *id != frame);
        }

        fn set_timeout(&mut self, delay_ms: u64, callback: TableWideCallback) -> u64 {
            let id = self.next_timer;
            self.next_timer += 1;
            self.timers.push((id, self.now + delay_ms as f64, callback));
            id
        }

        fn clear_timeout(&mut self, timer: u64) {
            self.timers.retain(|(id, _, _)| *id != timer);
        }

        fn copy_text_to_clipboard(&mut self, text: &str, mut callback: TableWideCopyCallback) {
            self.clipboard.push(text.to_string());
            let ok = self.copy_ok;
            callback(self, ok);
        }

        fn now_ms(&mut self) -> f64 {
            self.now
        }
    }

    fn make_wrapper_in_host(
        host: &mut FakeHost,
        host_node: u64,
        context: Option<u64>,
        rect_top: f64,
        rect_right: f64,
    ) -> u64 {
        let wrapper = host.add_node("div");
        {
            let node = host.node_mut(wrapper);
            node.host_context = context;
            node.rect_top = rect_top;
            node.rect_right = rect_right;
        }
        let child = host.add_node("span");
        host.append_child(wrapper, child);
        host.append_child(host_node, wrapper);
        wrapper
    }

    fn make_wrapper(host: &mut FakeHost) -> u64 {
        let host_node = host.add_node("div");
        let context = host.add_node("root");
        make_wrapper_in_host(host, host_node, Some(context), 100.0, 600.0)
    }

    fn host_of(host: &FakeHost, wrapper: u64) -> u64 {
        host.node(wrapper).parent.unwrap()
    }

    fn actions_of(host: &FakeHost, wrapper: u64) -> u64 {
        let host_node = host_of(host, wrapper);
        host.actions_in(host_node)[0]
    }

    fn chip_of(host: &FakeHost, wrapper: u64) -> u64 {
        let actions = actions_of(host, wrapper);
        host.find_child_by_class(actions, TABLE_TOGGLE_CLASS).unwrap()
    }

    fn copy_of(host: &FakeHost, wrapper: u64) -> u64 {
        let actions = actions_of(host, wrapper);
        host.find_child_by_class(actions, TABLE_COPY_CLASS).unwrap()
    }

    #[core::prelude::v1::test]
    fn is_host_only_inside_chat_assistant_message() {
        let mut host = FakeHost::new();
        let wrapper = make_wrapper(&mut host);
        assert!(is_table_wide_host(&mut host, wrapper));
        host.node_mut(wrapper).host_context = None;
        assert!(!is_table_wide_host(&mut host, wrapper));
    }

    #[core::prelude::v1::test]
    fn ensure_adds_actions_idempotently_and_skips_copy_without_resolver() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        let toggle = ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper,
            &labels,
            Some(Rc::new(|_| Some(TABLE_SOURCE.to_string()))),
        )
        .unwrap();
        assert_eq!(host.node(wrapper).children.len(), 1);
        let actions = actions_of(&host, wrapper);
        let children = host.node(actions).children.clone();
        assert_eq!(children.len(), 2);
        assert!(host.node(children[0]).class_contains(TABLE_TOGGLE_CLASS));
        assert!(host.node(children[1]).class_contains(TABLE_COPY_CLASS));
        assert_eq!(
            host.node(toggle).attrs.get("aria-label").map(String::as_str),
            Some(labels.widen.as_str())
        );
        assert_eq!(
            host.node(toggle).attrs.get(CODE_TIP_ATTR).map(String::as_str),
            Some(labels.widen.as_str())
        );
        assert!(host.node(toggle).inner_html.contains("15 3 21 3 21 9"));
        let copy = copy_of(&host, wrapper);
        assert_eq!(
            host.node(copy).attrs.get("aria-label").map(String::as_str),
            Some(labels.copy.as_str())
        );
        let again = ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper,
            &labels,
            Some(Rc::new(|_| Some(TABLE_SOURCE.to_string()))),
        );
        assert_eq!(again, Some(toggle));
        assert_eq!(host.actions_in(host_of(&host, wrapper)).len(), 1);

        let host2_node = host.add_node("div");
        let root2 = host.add_node("root");
        let wrapper2 =
            make_wrapper_in_host(&mut host, host2_node, Some(root2), 100.0, 600.0);
        ensure_table_wide_toggle(&controller, &mut host, wrapper2, &labels, None);
        let actions2 = actions_of(&host, wrapper2);
        assert_eq!(host.node(actions2).children.len(), 1);
        assert!(host
            .node(host.node(actions2).children[0])
            .class_contains(TABLE_TOGGLE_CLASS));
    }

    #[core::prelude::v1::test]
    fn ensure_refreshes_labels_and_respects_reparenting_and_locale_updates() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        let localized = make_labels("加宽表格", "恢复默认宽度", "复制表格");
        let resolver: TableSourceResolver = Rc::new(|_| Some(TABLE_SOURCE.to_string()));
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper,
            &labels,
            Some(resolver.clone()),
        );
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper,
            &localized,
            Some(resolver.clone()),
        );
        let chip = chip_of(&host, wrapper);
        let copy = copy_of(&host, wrapper);
        assert_eq!(
            host.node(chip).attrs.get("aria-label").map(String::as_str),
            Some(localized.widen.as_str())
        );
        assert_eq!(
            host.node(copy).attrs.get(CODE_TIP_ATTR).map(String::as_str),
            Some(localized.copy.as_str())
        );
        toggle_table_wide(&controller, &mut host, wrapper, &localized);
        ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, Some(resolver));
        assert_eq!(
            host.node(chip).attrs.get("aria-label").map(String::as_str),
            Some(labels.restore.as_str())
        );
    }

    #[core::prelude::v1::test]
    fn ensure_skips_outside_host_and_rebuilds_on_reparent() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let labels = default_labels();
        let wrapper = make_wrapper(&mut host);
        host.node_mut(wrapper).host_context = None;
        assert_eq!(
            ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None),
            None
        );
        assert_eq!(host.node(wrapper).children.len(), 1);
        assert_eq!(host.node(host_of(&host, wrapper)).children.len(), 1);

        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let host_a = host.add_node("div");
        let host_b = host.add_node("div");
        let root = host.add_node("root");
        let wrapper = make_wrapper_in_host(&mut host, host_a, Some(root), 100.0, 600.0);
        let toggle =
            ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None).unwrap();
        assert_eq!(host.actions_in(host_a).len(), 1);
        host.append_child(host_b, wrapper);
        assert_ne!(
            ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None),
            Some(toggle)
        );
        assert_eq!(host.actions_in(host_a).len(), 0);
        assert_eq!(host.actions_in(host_b).len(), 1);
        assert!(host.observers[0].as_ref().unwrap().disconnected);
        assert_eq!(
            host.observers[1].as_ref().unwrap().observed,
            vec![wrapper, host_b]
        );
        host.append_child(host_a, wrapper);
        ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None);
        assert_eq!(host.node(wrapper).scroll_listeners, 0);
    }

    #[core::prelude::v1::test]
    fn siblings_get_one_actions_stack_each_and_copy_uses_their_own_resolver() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let host_node = host.add_node("div");
        let root = host.add_node("root");
        let labels = default_labels();
        let first = make_wrapper_in_host(&mut host, host_node, Some(root), 100.0, 600.0);
        let second = make_wrapper_in_host(&mut host, host_node, Some(root), 100.0, 900.0);
        let first_calls = Rc::new(Cell::new(0usize));
        let first_calls_resolver = first_calls.clone();
        let second_calls = Rc::new(Cell::new(0usize));
        let second_calls_resolver = second_calls.clone();
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            first,
            &labels,
            Some(Rc::new(move |_| {
                first_calls_resolver.set(first_calls_resolver.get() + 1);
                Some("first".to_string())
            })),
        );
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            second,
            &labels,
            Some(Rc::new(move |_| {
                second_calls_resolver.set(second_calls_resolver.get() + 1);
                Some("second".to_string())
            })),
        );
        let actions = host.actions_in(host_node);
        assert_eq!(actions.len(), 2);
        let first_index = host
            .node(host_node)
            .children
            .iter()
            .position(|x| *x == first)
            .unwrap();
        let second_index = host
            .node(host_node)
            .children
            .iter()
            .position(|x| *x == second)
            .unwrap();
        assert_eq!(host.node(host_node).children[first_index + 1], actions[0]);
        assert_eq!(host.node(host_node).children[second_index + 1], actions[1]);
        assert_eq!(
            host.node(actions[0]).style.get("left").map(String::as_str),
            Some("606px")
        );
        assert_eq!(
            host.node(actions[1]).style.get("left").map(String::as_str),
            Some("906px")
        );
        toggle_table_wide(&controller, &mut host, second, &labels);
        assert!(!host.node(first).class_contains(TABLE_WIDE_CLASS));
        assert!(host.node(second).class_contains(TABLE_WIDE_CLASS));
        let first_chip = host
            .find_child_by_class(actions[0], TABLE_TOGGLE_CLASS)
            .unwrap();
        let second_chip = host
            .find_child_by_class(actions[1], TABLE_TOGGLE_CLASS)
            .unwrap();
        assert!(host.node(first_chip).inner_html.contains("15 3 21 3 21 9"));
        assert!(host.node(second_chip).inner_html.contains("4 14 10 14 10 20"));
        let second_copy = host
            .find_child_by_class(actions[1], TABLE_COPY_CLASS)
            .unwrap();
        host.click(second_copy);
        assert_eq!(second_calls.get(), 1);
        assert_eq!(first_calls.get(), 0);
    }

    #[core::prelude::v1::test]
    fn toggle_swaps_toggle_and_layout_events_and_uses_latest_click_labels() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        let toggle =
            ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None).unwrap();
        host.click(toggle);
        assert!(host.last_prevented && host.last_stopped);
        assert!(host.node(wrapper).class_contains(TABLE_WIDE_CLASS));
        assert!(host.node(toggle).inner_html.contains("4 14 10 14 10 20"));
        assert_eq!(
            host.node(toggle).attrs.get("aria-label").map(String::as_str),
            Some(labels.restore.as_str())
        );
        assert_eq!(
            host.node(wrapper).dispatched,
            vec![
                (TABLE_TOGGLE_EVENT.to_string(), true),
                (TABLE_LAYOUT_EVENT.to_string(), true)
            ]
        );
        toggle_table_wide(&controller, &mut host, wrapper, &labels);
        assert!(!host.node(wrapper).class_contains(TABLE_WIDE_CLASS));
        assert!(host.node(toggle).inner_html.contains("15 3 21 3 21 9"));
        assert_eq!(host.node(wrapper).dispatched.len(), 3);

        let localized = make_labels("加宽表格", "恢复默认宽度", "复制表格");
        ensure_table_wide_toggle(&controller, &mut host, wrapper, &localized, None);
        assert_eq!(
            host.node(toggle).attrs.get("aria-label").map(String::as_str),
            Some(localized.widen.as_str())
        );
        host.click(toggle);
        assert_eq!(
            host.node(toggle).attrs.get("aria-label").map(String::as_str),
            Some(localized.restore.as_str())
        );
    }

    #[core::prelude::v1::test]
    fn positions_actions_and_updates_on_observer_and_clipping() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None);
        let actions = actions_of(&host, wrapper);
        assert_eq!(
            host.node(actions).style.get("left").map(String::as_str),
            Some("606px")
        );
        assert_eq!(
            host.node(actions).style.get("top").map(String::as_str),
            Some("100px")
        );
        host.node_mut(wrapper).rect_right = 900.0;
        host.fire_observer(0);
        assert_eq!(
            host.node(actions).style.get("left").map(String::as_str),
            Some("906px")
        );

        host.column_gap = "4.5px".to_string();
        let wrapper2 = host.add_node("div");
        let host2 = host.add_node("div");
        host.node_mut(wrapper2).host_context = Some(host.add_node("root"));
        host.node_mut(wrapper2).rect_top = 100.0;
        host.node_mut(wrapper2).rect_right = 600.0;
        host.append_child(host2, wrapper2);
        ensure_table_wide_toggle(&controller, &mut host, wrapper2, &labels, None);
        let actions2 = actions_of(&host, wrapper2);
        assert_eq!(
            host.node(actions2).style.get("left").map(String::as_str),
            Some("604.5px")
        );

        let wrapper3 = host.add_node("div");
        let host3 = host.add_node("div");
        let pane = host.add_node("div");
        host.node_mut(wrapper3).host_context = Some(host.add_node("root"));
        host.node_mut(wrapper3).rect_top = 100.0;
        host.node_mut(wrapper3).rect_right = 600.0;
        host.append_child(host3, wrapper3);
        host.node_mut(pane).rect_right = 900.0;
        host.node_mut(pane).client_width = 900.0;
        host.node_mut(pane).overflow_x = "auto".to_string();
        host.append_child(pane, host3);
        host.column_gap = "6px".to_string();
        ensure_table_wide_toggle(&controller, &mut host, wrapper3, &labels, None);
        let actions3 = actions_of(&host, wrapper3);
        host.computed_reads = 0;
        for frame in 0..5 {
            host.node_mut(wrapper3).rect_right = 600.0 + frame as f64;
            position_table_actions(&controller, &mut host, wrapper3);
        }
        assert_eq!(host.computed_reads, 0);
        assert_eq!(
            host.node(actions3).style.get("left").map(String::as_str),
            Some("610px")
        );
        host.fire_observer(2);
        assert!(host.computed_reads > 0);

        host.node_mut(actions3).rect_left = 0.0;
        host.node_mut(actions3).rect_right = 26.0;
        host.node_mut(wrapper3).rect_right = 600.0;
        host.node_mut(pane).client_width = 620.0;
        host.fire_observer(2);
        assert_eq!(
            host.node(actions3).style.get("left").map(String::as_str),
            Some("568px")
        );
        host.node_mut(pane).client_width = 900.0;
        host.fire_observer(2);
        assert_eq!(
            host.node(actions3).style.get("left").map(String::as_str),
            Some("606px")
        );
    }

    #[core::prelude::v1::test]
    fn tracks_transition_frames_until_motion_token_elapses_and_respects_raf() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        let toggle =
            ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, None).unwrap();
        host.click(toggle);
        for edge in [700.0, 820.0, 940.0] {
            host.node_mut(wrapper).rect_right = edge;
            host.shift_frame(host.now);
            let actions = actions_of(&host, wrapper);
            assert_eq!(
                host.node(actions).style.get("left").map(String::as_str),
                Some(format!("{}px", edge + 6.0).as_str())
            );
        }
        assert!(!host.frames.is_empty());

        let mut host2 = FakeHost::new();
        host2.duration_property = Some("0.2s".to_string());
        let controller2 = TableWideController::new();
        let wrapper2 = make_wrapper(&mut host2);
        let toggle2 =
            ensure_table_wide_toggle(&controller2, &mut host2, wrapper2, &labels, None).unwrap();
        host2.click(toggle2);
        host2.shift_frame(0.0);
        assert_eq!(host2.frames.len(), 1);
        host2.advance_time(200.0);
        host2.shift_frame(host2.now);
        assert_eq!(host2.frames.len(), 0);
        host2.node_mut(wrapper2).rect_right = 999.0;
        assert_ne!(
            host2
                .node(actions_of(&host2, wrapper2))
                .style
                .get("left")
                .map(String::as_str),
            Some("1005px")
        );
        host2.duration_property = None;
        assert_eq!(table_width_transition_ms(&mut host2), 160.0);
        host2.duration_property = Some("12ms".to_string());
        assert_eq!(table_width_transition_ms(&mut host2), 12.0);

        let mut host3 = FakeHost::new();
        host3.supports_raf = false;
        let controller3 = TableWideController::new();
        let wrapper3 = make_wrapper(&mut host3);
        ensure_table_wide_toggle(&controller3, &mut host3, wrapper3, &labels, None).unwrap();
        toggle_table_wide(&controller3, &mut host3, wrapper3, &labels);
        assert!(host3.frames.is_empty());
    }

    #[core::prelude::v1::test]
    fn copy_button_flashes_check_and_restores_and_destroy_clears_timers() {
        let mut host = FakeHost::new();
        let controller = TableWideController::new();
        let wrapper = make_wrapper(&mut host);
        let labels = default_labels();
        let resolver: TableSourceResolver = Rc::new(|_| Some(TABLE_SOURCE.to_string()));
        ensure_table_wide_toggle(&controller, &mut host, wrapper, &labels, Some(resolver));
        let copy = copy_of(&host, wrapper);
        host.click(copy);
        assert_eq!(host.clipboard, vec![TABLE_SOURCE.to_string()]);
        assert_eq!(host.node(copy).inner_html, CHECK_ICON);
        host.advance_time(1400.0);
        assert_eq!(host.node(copy).inner_html, COPY_ICON);

        let wrapper2 = host.add_node("div");
        let host2 = host.add_node("div");
        host.node_mut(wrapper2).host_context = Some(host.add_node("root"));
        host.append_child(host2, wrapper2);
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper2,
            &labels,
            Some(Rc::new(|_| None)),
        );
        let copy2 = copy_of(&host, wrapper2);
        host.click(copy2);
        assert_eq!(host.clipboard.len(), 1);
        assert_eq!(host.node(copy2).inner_html, COPY_ICON);

        let root = host.add_node("root");
        let other_root = host.add_node("root");
        let wrapper3 = host.add_node("div");
        let host3 = host.add_node("div");
        host.node_mut(wrapper3).host_context = Some(root);
        host.append_child(host3, wrapper3);
        let foreign = host.add_node("div");
        let foreign_host = host.add_node("div");
        host.node_mut(foreign).host_context = Some(other_root);
        host.append_child(foreign_host, foreign);
        let resolver3: TableSourceResolver = Rc::new(|_| Some(TABLE_SOURCE.to_string()));
        ensure_table_wide_toggle(
            &controller,
            &mut host,
            wrapper3,
            &labels,
            Some(resolver3.clone()),
        );
        ensure_table_wide_toggle(&controller, &mut host, foreign, &labels, Some(resolver3));
        let copy3 = copy_of(&host, wrapper3);
        host.click(copy3);
        assert_eq!(host.node(copy3).inner_html, CHECK_ICON);
        destroy_table_wide_toggles(&controller, &mut host, root);
        assert!(host.actions_in(host3).is_empty());
        assert_eq!(host.actions_in(foreign_host).len(), 1);
        host.advance_time(1400.0);
        assert_eq!(host.node(copy3).inner_html, CHECK_ICON);

        let root = host.add_node("root");
        let other_root = host.add_node("root");
        let host_a = host.add_node("div");
        let host_b = host.add_node("div");
        let foreign_host = host.add_node("div");
        host.append_child(root, host_a);
        host.append_child(root, host_b);
        host.append_child(other_root, foreign_host);
        let keep = make_wrapper_in_host(&mut host, host_a, Some(root), 100.0, 600.0);
        let gone = make_wrapper_in_host(&mut host, host_b, Some(root), 100.0, 600.0);
        let foreign = make_wrapper_in_host(&mut host, foreign_host, Some(other_root), 100.0, 600.0);
        ensure_table_wide_toggle(&controller, &mut host, keep, &labels, None);
        ensure_table_wide_toggle(&controller, &mut host, gone, &labels, None);
        ensure_table_wide_toggle(&controller, &mut host, foreign, &labels, None);
        host.remove_node(host_b);
        prune_table_wide_toggles(&controller, &mut host, root);
        assert_eq!(host.actions_in(host_a).len(), 1);
        assert!(host.actions_in(host_b).is_empty());
        assert_eq!(host.actions_in(foreign_host).len(), 1);
        ensure_table_wide_toggle(&controller, &mut host, keep, &labels, None);
        assert_eq!(host.actions_in(host_a).len(), 1);
    }
}