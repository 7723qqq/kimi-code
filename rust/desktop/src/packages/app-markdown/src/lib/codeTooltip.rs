//! Port of `packages/app-markdown/src/lib/codeTooltip.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::packages::app_markdown::src::lib::tooltip_surface::{
    mount_tooltip_surface, TooltipDomEvent, TooltipDomEventKind, TooltipHost, TooltipSurfaceOptions,
};

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/codeTooltip.ts";
pub const TS_LINES: usize = 159;
pub const CODE_TIP_ATTR: &str = "data-md-tip";

const STYLE_ID: &str = "md-code-tip-style";
const BUBBLE_CLASS: &str = "md-code-tip";
const VISIBLE_CLASS: &str = "md-code-tip--visible";
const STYLE_TEXT: &str = "
.md-code-tip {
  max-width: var(--p-tip-max-w);
  line-height: round(calc(var(--text-xs) * 1.5), 1px);
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--duration-fast) var(--ease-out);
}
.md-code-tip--visible { opacity: 1; }
";
const DEFAULT_SHOW_DELAY_MS: f64 = 150.0;
const DEFAULT_GAP: f64 = 6.0;
const DEFAULT_MARGIN: f64 = 8.0;

#[derive(Default)]
struct CodeTooltipState {
    started: bool,
    bubble: Option<u64>,
    visible: bool,
    show_timer: Option<u64>,
    anchor: Option<u64>,
    hover_owner: Option<u64>,
    token_cache: HashMap<String, f64>,
}

#[derive(Clone, Default)]
pub struct CodeTooltipController { state: Rc<RefCell<CodeTooltipState>> }

fn js_round(value: f64) -> f64 { (value + 0.5).floor() }

fn token_px(state: &mut CodeTooltipState, host: &mut dyn TooltipHost, name: &str, fallback: f64) -> f64 {
    if let Some(value) = state.token_cache.get(name) { return *value; }
    let value = host.computed_token_px(name).filter(|v| v.is_finite()).unwrap_or(fallback);
    state.token_cache.insert(name.to_string(), value);
    value
}

fn position(state: &CodeTooltipState, host: &mut dyn TooltipHost) {
    let (Some(bubble), Some(anchor)) = (state.bubble, state.anchor) else { return; };
    let r = host.bounding_rect(anchor);
    let (bw, bh) = host.offset_size(bubble);
    let (vw, vh) = host.viewport_size();
    let gap = state.token_cache.get("--space-1-5").copied().unwrap_or(DEFAULT_GAP);
    let margin = state.token_cache.get("--space-2").copied().unwrap_or(DEFAULT_MARGIN);
    let mut top = r.top - gap - bh;
    if r.top - gap - bh < margin { top = r.bottom + gap; }
    let mut left = r.left + r.width / 2.0 - bw / 2.0;
    left = left.max(margin).min((vw - margin - bw).max(margin));
    top = top.max(margin).min((vh - margin - bh).max(margin));
    host.set_style_property(bubble, "top", &format!("{}px", js_round(top)));
    host.set_style_property(bubble, "left", &format!("{}px", js_round(left)));
}

fn hide_state(state: &mut CodeTooltipState, host: &mut dyn TooltipHost) {
    if let Some(timer) = state.show_timer.take() { host.clear_timeout(timer); }
    state.anchor = None;
    state.hover_owner = None;
    let Some(bubble) = state.bubble else { return; };
    host.remove_class(bubble, VISIBLE_CLASS);
    host.set_attribute(bubble, "aria-hidden", "true");
    state.visible = false;
}

fn finish_show(state: &mut CodeTooltipState, host: &mut dyn TooltipHost, el: u64) {
    let Some(bubble) = state.bubble else { return; };
    if state.anchor != Some(el) || !host.element_connected(el) || host.any_menu_open() { return; }
    let text = host.read_tip_text(el).unwrap_or_default();
    host.set_text(bubble, &text);
    host.set_style_property(bubble, "top", "-9999px");
    host.set_style_property(bubble, "left", "0px");
    host.set_attribute(bubble, "aria-hidden", "false");
    host.add_class(bubble, VISIBLE_CLASS);
    position(state, host);
    state.visible = true;
}

fn tip_text(host: &mut dyn TooltipHost, el: u64) -> String {
    host.read_tip_text(el).unwrap_or_default()
}

fn owner_of(host: &mut dyn TooltipHost, target: Option<u64>) -> Option<u64> {
    target.and_then(|t| host.closest_tip_owner(t))
}

fn suppressed(host: &mut dyn TooltipHost) -> bool {
    host.any_menu_open()
}

fn show(shared: &Rc<RefCell<CodeTooltipState>>, host: &mut dyn TooltipHost, el: u64) {
    show_state(shared, host, el);
}

fn show_state(shared: &Rc<RefCell<CodeTooltipState>>, host: &mut dyn TooltipHost, el: u64) {
    let text = host.read_tip_text(el).unwrap_or_default();
    let suppressed = host.any_menu_open();
    let mut state = shared.borrow_mut();
    state.anchor = Some(el);
    if text.is_empty() || suppressed || state.bubble.is_none() { return; }
    if let Some(timer) = state.show_timer.take() { host.clear_timeout(timer); }
    let delay = token_px(&mut state, host, "--duration-tooltip", DEFAULT_SHOW_DELAY_MS);
    let delay_ms = if delay.is_finite() && delay >= 0.0 { delay as u64 } else { 0 };
    let timer_state = shared.clone();
    let timer = host.set_timeout(delay_ms, Box::new(move |host| {
        finish_show(&mut timer_state.borrow_mut(), host, el);
    }));
    state.show_timer = Some(timer);
}

fn handle_event(shared: &Rc<RefCell<CodeTooltipState>>, host: &mut dyn TooltipHost, event: TooltipDomEvent) {
    match event {
        TooltipDomEvent::PointerMove { target, synthetic, .. } => {
            if synthetic { return; }
            let owner = target.and_then(|t| host.closest_tip_owner(t));
            {
                let mut state = shared.borrow_mut();
                if state.hover_owner == owner { return; }
                state.hover_owner = owner;
            }
            let Some(owner) = owner else { return; };
            {
                let state = shared.borrow();
                if state.anchor == Some(owner) && (state.visible || state.show_timer.is_some()) { return; }
            }
            hide_state(&mut shared.borrow_mut(), host);
            show_state(shared, host, owner);
        }
        TooltipDomEvent::MouseOut { target, related } => {
            let anchor = shared.borrow().anchor;
            let Some(anchor) = anchor else { return; };
            let Some(target) = target else { return; };
            if !host.contains(anchor, target) { return; }
            if let Some(to) = related {
                if host.contains(anchor, to) { return; }
            }
            hide_state(&mut shared.borrow_mut(), host);
        }
        TooltipDomEvent::FocusIn { target, focus_visible } => {
            let Some(target) = target else { return; };
            if !focus_visible || !host.element_matches_focus_visible(target) { return; }
            if let Some(owner) = host.closest_tip_owner(target) {
                show_state(shared, host, owner);
            }
        }
        TooltipDomEvent::FocusOut { target } => {
            let anchor = shared.borrow().anchor;
            if target.is_some() && target == anchor {
                hide_state(&mut shared.borrow_mut(), host);
            }
        }
        TooltipDomEvent::Click => hide_state(&mut shared.borrow_mut(), host),
        _ => {}
    }
}

impl CodeTooltipController {
    pub fn new() -> Self { Self::default() }
    pub fn started(&self) -> bool { self.state.borrow().started }
    pub fn visible(&self) -> bool { self.state.borrow().visible }
    pub fn anchor(&self) -> Option<u64> { self.state.borrow().anchor }
    pub fn bubble(&self) -> Option<u64> { self.state.borrow().bubble }

    pub fn hide(&mut self, host: &mut dyn TooltipHost) {
        hide_state(&mut self.state.borrow_mut(), host);
    }

    pub fn hide_if_anchor_gone(&mut self, host: &mut dyn TooltipHost) {
        let anchor = self.state.borrow().anchor;
        if let Some(anchor) = anchor {
            if !host.element_connected(anchor) { self.hide(host); }
        }
    }

    pub fn hide_if_anchor_within(&mut self, root: Option<u64>, host: &mut dyn TooltipHost) {
        let anchor = self.state.borrow().anchor;
        if let (Some(anchor), Some(root)) = (anchor, root) {
            if host.contains(root, anchor) { self.hide(host); }
        }
    }

    pub fn on_pointer_move(&mut self, host: &mut dyn TooltipHost, target: Option<u64>, synthetic: bool) {
        handle_event(&self.state, host, TooltipDomEvent::PointerMove { target, client_x: 0.0, client_y: 0.0, synthetic });
    }

    pub fn on_mouseout(&mut self, host: &mut dyn TooltipHost, target: Option<u64>, related: Option<u64>) {
        handle_event(&self.state, host, TooltipDomEvent::MouseOut { target, related });
    }

    pub fn on_focusin(&mut self, host: &mut dyn TooltipHost, target: Option<u64>, focus_visible: bool) {
        handle_event(&self.state, host, TooltipDomEvent::FocusIn { target, focus_visible });
    }

    pub fn on_focusout(&mut self, host: &mut dyn TooltipHost, target: Option<u64>) {
        handle_event(&self.state, host, TooltipDomEvent::FocusOut { target });
    }
}

pub fn hide_code_tooltip_if_anchor_gone(controller: &mut CodeTooltipController, host: &mut dyn TooltipHost) {
    controller.hide_if_anchor_gone(host);
}

pub fn hide_code_tooltip_if_anchor_within(root: Option<u64>, controller: &mut CodeTooltipController, host: &mut dyn TooltipHost) {
    controller.hide_if_anchor_within(root, host);
}

pub fn ensure_code_tooltip(controller: &mut CodeTooltipController, host: &mut dyn TooltipHost) {
    let started = controller.state.borrow().started;
    let shared_move = controller.state.clone();
    let shared_out = controller.state.clone();
    let shared_in = controller.state.clone();
    let shared_focusout = controller.state.clone();
    let shared_hide = controller.state.clone();
    let shared_click = controller.state.clone();
    let options = TooltipSurfaceOptions {
        started,
        style_id: STYLE_ID.to_string(),
        style_text: STYLE_TEXT.to_string(),
        bubble_class: BUBBLE_CLASS.to_string(),
        on_pointer_move: Box::new(move |host, event| handle_event(&shared_move, host, event)),
        on_mouseout: Box::new(move |host, event| handle_event(&shared_out, host, event)),
        on_focusin: Box::new(move |host, event| handle_event(&shared_in, host, event)),
        on_focusout: Box::new(move |host, event| handle_event(&shared_focusout, host, event)),
        hide: Box::new(move |host| hide_state(&mut shared_hide.borrow_mut(), host)),
    };
    let Some(bubble) = mount_tooltip_surface(options, host) else { return; };
    {
        let mut state = controller.state.borrow_mut();
        state.started = true;
        state.bubble = Some(bubble);
    }
    host.set_attribute(bubble, "role", "tooltip");
    host.append_to_body(bubble);
    host.add_document_listener(
        TooltipDomEventKind::Click,
        Box::new(move |host, _event| hide_state(&mut shared_click.borrow_mut(), host)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_markdown::src::lib::tooltip_surface::{
        TooltipBoolCallback, TooltipDocCallback, TooltipRect, TooltipVoidCallback,
    };

    struct FakeHost {
        next_id: u64,
        tip_texts: HashMap<u64, String>,
        owners: HashMap<u64, u64>,
        contains_pairs: Vec<(u64, u64)>,
        rects: HashMap<u64, TooltipRect>,
        offsets: HashMap<u64, (f64, f64)>,
        viewport: (f64, f64),
        connected: HashMap<u64, bool>,
        focus_visible: HashMap<u64, bool>,
        menu_open: bool,
        docs: HashMap<TooltipDomEventKind, Vec<TooltipDocCallback>>,
        timers: HashMap<u64, TooltipVoidCallback>,
        timer_next: u64,
        timer_delays: Vec<u64>,
        cleared: Vec<u64>,
        styles: HashMap<String, String>,
        bubble_text: HashMap<u64, String>,
        bubble_styles: HashMap<(u64, String), String>,
        bubble_classes: HashMap<u64, Vec<String>>,
        attrs: HashMap<(u64, String), String>,
        appended: Vec<u64>,
        created_class: String,
        tokens: HashMap<String, f64>,
        pointer_tracking: usize,
        menu_callbacks: Vec<TooltipBoolCallback>,
    }
    impl FakeHost {
        fn new() -> Self {
            let mut rects = HashMap::new();
            rects.insert(1, TooltipRect { left: 100.0, top: 50.0, width: 20.0, height: 10.0, bottom: 60.0 });
            let mut tip_texts = HashMap::new();
            tip_texts.insert(1, "copy".to_string());
            tip_texts.insert(2, "".to_string());
            let mut owners = HashMap::new();
            owners.insert(10, 1);
            owners.insert(20, 2);
            let mut connected = HashMap::new();
            connected.insert(1, true);
            let mut offsets = HashMap::new();
            offsets.insert(101, (80.0, 20.0));
            let mut focus_visible = HashMap::new();
            focus_visible.insert(11, true);
            Self {
                next_id: 100, tip_texts, owners, contains_pairs: vec![(1, 10), (1, 12), (2, 13)], rects, offsets, viewport: (800.0, 600.0), connected, focus_visible, menu_open: false,
                docs: HashMap::new(), timers: HashMap::new(), timer_next: 500, timer_delays: vec![], cleared: vec![], styles: HashMap::new(), bubble_text: HashMap::new(), bubble_styles: HashMap::new(), bubble_classes: HashMap::new(), attrs: HashMap::new(), appended: vec![], created_class: String::new(), tokens: HashMap::new(), pointer_tracking: 0, menu_callbacks: vec![],
            }
        }
        fn fire_timer(&mut self, timer: u64) {
            let mut cb = self.timers.remove(&timer).expect("timer");
            cb(self);
        }
        fn dispatch(&mut self, kind: TooltipDomEventKind, event: TooltipDomEvent) {
            let mut list = self.docs.remove(&kind).unwrap_or_default();
            for cb in list.iter_mut() { cb(self, event.clone()); }
            self.docs.insert(kind, list);
        }
    }
    impl TooltipHost for FakeHost {
        fn ensure_pointer_tracking(&mut self) { self.pointer_tracking += 1; }
        fn has_style(&mut self, id: &str) -> bool { self.styles.contains_key(id) }
        fn append_style(&mut self, id: &str, text: &str) { self.styles.insert(id.into(), text.into()); }
        fn create_bubble(&mut self, class: &str) -> Option<u64> {
            self.next_id += 1;
            self.created_class = format!("ui-tip-surface {class}");
            self.attrs.insert((self.next_id, "aria-hidden".into()), "true".into());
            Some(self.next_id)
        }
        fn append_to_body(&mut self, bubble: u64) { self.appended.push(bubble); }
        fn set_attribute(&mut self, bubble: u64, name: &str, value: &str) { self.attrs.insert((bubble, name.into()), value.into()); }
        fn add_document_listener(&mut self, kind: TooltipDomEventKind, cb: TooltipDocCallback) { self.docs.entry(kind).or_default().push(cb); }
        fn add_window_resize_listener(&mut self, _cb: TooltipVoidCallback) {}
        fn watch_any_menu_open(&mut self, cb: TooltipBoolCallback) { self.menu_callbacks.push(cb); }
        fn set_text(&mut self, bubble: u64, text: &str) { self.bubble_text.insert(bubble, text.into()); }
        fn set_style_property(&mut self, bubble: u64, property: &str, value: &str) { self.bubble_styles.insert((bubble, property.into()), value.into()); }
        fn add_class(&mut self, bubble: u64, class: &str) { self.bubble_classes.entry(bubble).or_default().push(class.into()); }
        fn remove_class(&mut self, bubble: u64, class: &str) { if let Some(v) = self.bubble_classes.get_mut(&bubble) { v.retain(|c| c != class); } }
        fn element_connected(&mut self, element: u64) -> bool { self.connected.get(&element).copied().unwrap_or(false) }
        fn closest_tip_owner(&mut self, target: u64) -> Option<u64> { self.owners.get(&target).copied() }
        fn contains(&mut self, ancestor: u64, node: u64) -> bool { ancestor == node || self.contains_pairs.contains(&(ancestor, node)) }
        fn bounding_rect(&mut self, element: u64) -> TooltipRect { self.rects.get(&element).copied().unwrap_or_default() }
        fn offset_size(&mut self, element: u64) -> (f64, f64) { self.offsets.get(&element).copied().unwrap_or((0.0, 0.0)) }
        fn viewport_size(&mut self) -> (f64, f64) { self.viewport }
        fn computed_token_px(&mut self, name: &str) -> Option<f64> { self.tokens.get(name).copied() }
        fn read_tip_text(&mut self, element: u64) -> Option<String> { self.tip_texts.get(&element).cloned() }
        fn element_matches_focus_visible(&mut self, element: u64) -> bool { self.focus_visible.get(&element).copied().unwrap_or(false) }
        fn any_menu_open(&mut self) -> bool { self.menu_open }
        fn set_timeout(&mut self, delay_ms: u64, cb: TooltipVoidCallback) -> u64 {
            self.timer_next += 1;
            self.timer_delays.push(delay_ms);
            self.timers.insert(self.timer_next, cb);
            self.timer_next
        }
        fn clear_timeout(&mut self, timer: u64) { self.cleared.push(timer); self.timers.remove(&timer); }
    }

    #[core::prelude::v1::test]
    fn ensures_surface_once_and_shows_positioned_tooltip() {
        let mut host = FakeHost::new();
        let mut ctrl = CodeTooltipController::new();
        ensure_code_tooltip(&mut ctrl, &mut host);
        assert!(ctrl.started());
        assert_eq!(host.pointer_tracking, 1);
        assert_eq!(host.created_class, "ui-tip-surface md-code-tip");
        let bubble = ctrl.bubble().unwrap();
        assert_eq!(bubble, 101);
        assert_eq!(host.attrs[&(bubble, "role".into())], "tooltip");
        assert_eq!(host.attrs[&(bubble, "aria-hidden".into())], "true");
        assert_eq!(host.appended, vec![bubble]);
        ensure_code_tooltip(&mut ctrl, &mut host);
        assert_eq!(host.pointer_tracking, 1);

        ctrl.on_pointer_move(&mut host, Some(10), true);
        assert_eq!(ctrl.anchor(), None);
        ctrl.on_pointer_move(&mut host, Some(10), false);
        assert_eq!(ctrl.anchor(), Some(1));
        assert_eq!(host.timer_delays, vec![150]);
        let timer = 501;
        host.fire_timer(timer);
        assert!(ctrl.visible());
        assert_eq!(host.bubble_text[&bubble], "copy");
        assert_eq!(host.bubble_styles[&(bubble, "top".into())], "24px");
        assert_eq!(host.bubble_styles[&(bubble, "left".into())], "70px");
        assert_eq!(host.attrs[&(bubble, "aria-hidden".into())], "false");
        assert!(host.bubble_classes[&bubble].contains(&"md-code-tip--visible".to_string()));

        ctrl.on_pointer_move(&mut host, Some(10), false);
        assert_eq!(host.timer_delays.len(), 1);
        ctrl.on_mouseout(&mut host, Some(10), Some(12));
        assert_eq!(ctrl.anchor(), Some(1));
        ctrl.on_mouseout(&mut host, Some(10), None);
        assert_eq!(ctrl.anchor(), None);
        assert!(!ctrl.visible());
        assert_eq!(host.attrs[&(bubble, "aria-hidden".into())], "true");
    }

    #[core::prelude::v1::test]
    fn suppress_menu_focus_click_and_disconnect() {
        let mut host = FakeHost::new();
        let mut ctrl = CodeTooltipController::new();
        ensure_code_tooltip(&mut ctrl, &mut host);
        host.menu_open = true;
        ctrl.on_pointer_move(&mut host, Some(10), false);
        assert_eq!(ctrl.anchor(), Some(1));
        assert!(host.timer_delays.is_empty());
        host.menu_open = false;
        ctrl.on_pointer_move(&mut host, Some(10), false);
        // hide() clears hoverOwner, so the next move over the same owner schedules again
        assert_eq!(host.timer_delays.len(), 1);
        ctrl.on_pointer_move(&mut host, Some(99), false);
        ctrl.on_pointer_move(&mut host, Some(10), false);
        assert_eq!(host.timer_delays.len(), 1);
        host.cleared.extend(host.timers.keys().copied());
        // focus visible path uses focusin with owner of target
        host.owners.insert(11, 1);
        ctrl.on_focusin(&mut host, Some(11), true);
        assert_eq!(host.timer_delays.len(), 2);
        let timer = 502;
        host.fire_timer(timer);
        assert!(ctrl.visible());
        ctrl.on_focusout(&mut host, Some(99));
        assert!(ctrl.visible());
        ctrl.on_focusout(&mut host, Some(1));
        assert!(!ctrl.visible());
        // click listener hides
        ctrl.on_pointer_move(&mut host, Some(10), false);
        host.fire_timer(503);
        assert!(ctrl.visible());
        host.dispatch(TooltipDomEventKind::Click, TooltipDomEvent::Click);
        assert!(!ctrl.visible());
        // anchor gone
        ctrl.on_pointer_move(&mut host, Some(10), false);
        host.fire_timer(504);
        host.connected.insert(1, false);
        hide_code_tooltip_if_anchor_gone(&mut ctrl, &mut host);
        assert_eq!(ctrl.anchor(), None);
        // within root
        host.connected.insert(1, true);
        ctrl.on_pointer_move(&mut host, Some(10), false);
        host.fire_timer(505);
        hide_code_tooltip_if_anchor_within(Some(1), &mut ctrl, &mut host);
        assert_eq!(ctrl.anchor(), None);
    }

    #[core::prelude::v1::test]
    fn prefers_below_when_no_room_above_and_clamps_margin() {
        let mut host = FakeHost::new();
        let mut ctrl = CodeTooltipController::new();
        ensure_code_tooltip(&mut ctrl, &mut host);
        host.rects.insert(1, TooltipRect { left: 2.0, top: 10.0, width: 10.0, height: 10.0, bottom: 20.0 });
        host.offsets.insert(101, (80.0, 20.0));
        ctrl.on_pointer_move(&mut host, Some(10), false);
        host.fire_timer(501);
        assert!(ctrl.visible());
        assert_eq!(host.bubble_styles[&(101, "top".into())], "26px");
        assert_eq!(host.bubble_styles[&(101, "left".into())], "8px");
    }
}

