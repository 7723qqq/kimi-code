//! Port of `packages/app-ui/src/components/ui/TooltipBubble.vue` (337 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::pointer_movement::PointerTracker;
use crate::packages::app_ui::src::composables::viewport_dismiss::ViewportDismissRegistry;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/TooltipBubble.vue";
pub const TS_LINES: usize = 337;

pub const TS_FUNCTIONS: &[&str] = &[
    "anchor",
    "position",
    "tooltipSuppressed",
    "show",
    "hide",
    "hoverBlocked",
    "onDirectPointerMove",
    "onPointerDown",
    "onFocus",
    "onDirectLeave",
    "ownerOf",
    "onDelegatePointerMove",
    "onDelegateOut",
    "onDelegateBlur",
    "detach",
    "attach",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Placement", "type"),
];

pub type Placement = String;
pub const PLACEMENT_VALUES: &[&str] = &["top", "bottom", "left", "right"];
pub const GAP: f64 = 6.0;
pub const MARGIN: f64 = 8.0;
pub const SHOW_DELAY: f64 = 150.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub target: Value,
    pub delegate: Value,
    pub text: Value,
    pub keys: Vec<String>,
    pub placement: Placement,
    pub maxWidth: f64,
    pub maxLines: f64,
    pub arrow: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            target: Value::Null,
            delegate: Value::Null,
            text: Value::Null,
            keys: Vec::new(),
            placement: "top".to_string(),
            maxWidth: 280.0,
            maxLines: 6.0,
            arrow: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorRect {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipPosition {
    pub placement: String,
    pub top: f64,
    pub left: f64,
    pub max_width: f64,
    pub style_top: String,
    pub style_left: String,
    pub style_max_width: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipBubbleState {
    pub open: bool,
    pub positioned: bool,
    pub placed_side: String,
    pub max_width: f64,
    pub top_style: Option<String>,
    pub left_style: Option<String>,
    pub hovering: bool,
    pub show_deadline: Option<f64>,
    pub attached_to: bool,
    pub attached_delegate: bool,
    pub mutation_observer: bool,
    pub viewport_subscription: Option<u64>,
    pub pointer_tracker: PointerTracker,
}

impl Default for TooltipBubbleState {
    fn default() -> Self {
        Self {
            open: false,
            positioned: false,
            placed_side: "top".to_string(),
            max_width: 280.0,
            top_style: None,
            left_style: None,
            hovering: false,
            show_deadline: None,
            attached_to: false,
            attached_delegate: false,
            mutation_observer: false,
            viewport_subscription: None,
            pointer_tracker: PointerTracker::new(),
        }
    }
}

fn js_round(value: f64) -> f64 {
    let rounded = (value + 0.5).floor();
    if rounded == 0.0 { 0.0 } else { rounded }
}

impl AnchorRect {
    pub fn from_rect(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { top: y, bottom: y + height, left: x, right: x + width, width, height }
    }
}

pub fn resolve_anchor<T>(target: Option<T>, delegate: Option<T>, delegate_first_child: Option<T>) -> Option<T> {
    if target.is_some() {
        return target;
    }
    match delegate {
        Some(delegate) => Some(delegate_first_child.unwrap_or(delegate)),
        None => None,
    }
}

pub fn tooltip_suppressed(any_menu_open: bool, in_open_menu_surface: bool) -> bool {
    any_menu_open && !in_open_menu_surface
}

pub fn hover_blocked(pointer_type: &str, any_hover_none: bool) -> bool {
    match pointer_type {
        "touch" => true,
        "mouse" => false,
        _ => any_hover_none,
    }
}

pub fn anchor<T>(target: Option<T>, delegate: Option<T>, delegate_first_child: Option<T>) -> Option<T> {
    resolve_anchor(target, delegate, delegate_first_child)
}

pub fn owner_of<T>(ancestors: impl IntoIterator<Item = Option<T>>) -> Option<T> {
    owner_of_target(ancestors)
}

pub fn position(
    anchor: &AnchorRect,
    bubble_width: f64,
    bubble_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    placement: &str,
    max_width: f64,
) -> TooltipPosition {
    position_tooltip(
        anchor,
        bubble_width,
        bubble_height,
        viewport_width,
        viewport_height,
        placement,
        max_width,
        GAP,
        MARGIN,
    )
}

pub fn owner_of_target<T>(ancestors: impl IntoIterator<Item = Option<T>>) -> Option<T> {
    ancestors.into_iter().flatten().next()
}

pub fn position_tooltip(
    anchor: &AnchorRect,
    bubble_width: f64,
    bubble_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    placement: &str,
    max_width: f64,
    gap: f64,
    margin: f64,
) -> TooltipPosition {
    let mut place = placement.to_string();
    if place == "top" && anchor.top - gap - bubble_height < margin {
        place = "bottom".to_string();
    } else if place == "bottom" && anchor.bottom + gap + bubble_height > viewport_height - margin {
        place = "top".to_string();
    } else if place == "left" && anchor.left - gap - bubble_width < margin {
        place = "right".to_string();
    } else if place == "right" && anchor.right + gap + bubble_width > viewport_width - margin {
        place = "left".to_string();
    }

    let (mut top, mut left) = match place.as_str() {
        "top" => (
            anchor.top - gap - bubble_height,
            anchor.left + anchor.width / 2.0 - bubble_width / 2.0,
        ),
        "bottom" => (
            anchor.bottom + gap,
            anchor.left + anchor.width / 2.0 - bubble_width / 2.0,
        ),
        "left" => (
            anchor.top + anchor.height / 2.0 - bubble_height / 2.0,
            anchor.left - gap - bubble_width,
        ),
        _ => (
            anchor.top + anchor.height / 2.0 - bubble_height / 2.0,
            anchor.right + gap,
        ),
    };
    left = left.min(viewport_width - margin - bubble_width).max(margin);
    top = top.min(viewport_height - margin - bubble_height).max(margin);
    let top = js_round(top);
    let left = js_round(left);
    TooltipPosition {
        placement: place,
        top,
        left,
        max_width,
        style_top: format!("{top}px"),
        style_left: format!("{left}px"),
        style_max_width: format!("{max_width}px"),
    }
}

impl Props {
    pub fn resolved_text(&self) -> Option<&str> {
        self.text.as_str().filter(|text| !text.is_empty())
    }

    pub fn has_target(&self) -> bool {
        !self.target.is_null() && !self.target.as_str().is_some_and(str::is_empty)
    }

    pub fn has_delegate(&self) -> bool {
        !self.delegate.is_null() && !self.delegate.as_str().is_some_and(str::is_empty)
    }

    pub fn anchor_target<T>(&self, target: Option<T>, delegate: Option<T>, delegate_first_child: Option<T>) -> Option<T> {
        let delegate = if self.has_delegate() { delegate } else { None };
        let target = if self.has_target() { target } else { None };
        resolve_anchor(target, delegate, delegate_first_child)
    }
}

impl TooltipBubbleState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bubble_style(&self) -> Vec<(String, String)> {
        let mut style = vec![("maxWidth".to_string(), format!("{}px", self.max_width))];
        if let Some(top) = &self.top_style {
            style.push(("top".to_string(), top.clone()));
        }
        if let Some(left) = &self.left_style {
            style.push(("left".to_string(), left.clone()));
        }
        style
    }

    pub fn show(
        &mut self,
        props: &Props,
        now: f64,
        has_anchor: bool,
        suppressed: bool,
    ) -> bool {
        self.request_show(props, now, has_anchor, suppressed)
    }

    pub fn request_show(
        &mut self,
        props: &Props,
        now: f64,
        has_anchor: bool,
        suppressed: bool,
    ) -> bool {
        if props.resolved_text().is_none() || suppressed || !has_anchor {
            return false;
        }
        self.show_deadline = Some(now + SHOW_DELAY);
        true
    }

    pub fn show_due(&self, now: f64) -> bool {
        self.show_deadline.is_some_and(|deadline| now >= deadline)
    }

    pub fn complete_show(
        &mut self,
        props: &Props,
        now: f64,
        anchor_connected: bool,
        suppressed: bool,
    ) -> bool {
        if !self.show_due(now) {
            return false;
        }
        self.show_deadline = None;
        if !anchor_connected || suppressed {
            return false;
        }
        self.max_width = props.maxWidth;
        if self.top_style.is_none() && self.left_style.is_none() {
            self.max_width = props.maxWidth;
        }
        self.max_width = props.maxWidth;
        self.open = true;
        self.positioned = false;
        self.top_style = None;
        self.left_style = None;
        true
    }

    pub fn finish_position(
        &mut self,
        anchor: &AnchorRect,
        bubble_width: f64,
        bubble_height: f64,
        viewport_width: f64,
        viewport_height: f64,
        placement: &str,
        max_width: f64,
    ) -> TooltipPosition {
        let position = position_tooltip(
            anchor,
            bubble_width,
            bubble_height,
            viewport_width,
            viewport_height,
            placement,
            max_width,
            GAP,
            MARGIN,
        );
        self.placed_side = position.placement.clone();
        self.max_width = position.max_width;
        self.top_style = Some(position.style_top.clone());
        self.left_style = Some(position.style_left.clone());
        self.positioned = true;
        position
    }

    pub fn hide(&mut self) {
        self.show_deadline = None;
        self.hovering = false;
        self.open = false;
        self.positioned = false;
    }

    pub fn on_direct_pointer_move(
        &mut self,
        props: &Props,
        pointer_type: &str,
        any_hover_none: bool,
        synthetic: bool,
        now: f64,
        has_anchor: bool,
        suppressed: bool,
    ) {
        if hover_blocked(pointer_type, any_hover_none) {
            self.hide();
            return;
        }
        if self.hovering || synthetic {
            return;
        }
        self.hovering = true;
        self.request_show(props, now, has_anchor, suppressed);
    }

    pub fn on_pointer_down(&mut self, pointer_type: &str, any_hover_none: bool) {
        if hover_blocked(pointer_type, any_hover_none) {
            self.hide();
        }
    }

    pub fn on_focus(
        &mut self,
        props: &Props,
        focus_visible: bool,
        delegate_owner_matches: bool,
        now: f64,
        has_anchor: bool,
        suppressed: bool,
    ) -> bool {
        if !focus_visible {
            return false;
        }
        if props.has_delegate() && !delegate_owner_matches {
            return false;
        }
        self.request_show(props, now, has_anchor, suppressed)
    }

    pub fn on_delegate_pointer_move(
        &mut self,
        props: &Props,
        pointer_type: &str,
        any_hover_none: bool,
        owner_matches: bool,
        synthetic: bool,
        now: f64,
        has_anchor: bool,
        suppressed: bool,
    ) {
        if !props.has_delegate() {
            return;
        }
        if hover_blocked(pointer_type, any_hover_none) {
            self.hide();
            return;
        }
        if !owner_matches {
            self.hide();
            return;
        }
        if self.hovering || synthetic {
            return;
        }
        self.hovering = true;
        self.request_show(props, now, has_anchor, suppressed);
    }

    pub fn on_delegate_out(&mut self, props: &Props, to_inside_shell: bool) {
        if !props.has_delegate() {
            return;
        }
        if to_inside_shell {
            return;
        }
        self.hide();
    }

    pub fn on_delegate_blur(&mut self, props: &Props) {
        if props.has_delegate() {
            self.hide();
        }
    }

    pub fn on_direct_leave(&mut self) {
        self.hide();
    }

    pub fn on_menu_change(&mut self, menu_open: bool, anchor_in_surface: bool) {
        if menu_open && !anchor_in_surface {
            self.hide();
        }
    }

    pub fn on_text_change(&mut self, text: Option<&str>) {
        if text.is_none() {
            self.hide();
        }
    }

    pub fn attach(&mut self, props: &Props, has_target: bool, has_delegate: bool) {
        self.detach();
        self.mutation_observer = false;
        let attached = if has_target {
            true
        } else if has_delegate {
            props.has_delegate()
        } else {
            false
        };
        self.attached_to = attached;
        self.attached_delegate = attached && props.has_delegate();
        if self.attached_delegate {
            self.mutation_observer = true;
        }
    }

    pub fn detach(&mut self) {
        self.attached_to = false;
        self.attached_delegate = false;
        self.mutation_observer = false;
    }

    pub fn on_mutation(&mut self) {
        if self.open {
            self.hide();
        }
    }

    pub fn watch_targets_changed(&mut self, props: &Props, has_target: bool, has_delegate: bool) {
        self.hide();
        self.attach(props, has_target, has_delegate);
    }

    pub fn watch_open(&mut self, registry: &mut ViewportDismissRegistry) {
        if self.open {
            if self.viewport_subscription.is_none() {
                self.viewport_subscription = Some(registry.subscribe());
            }
            return;
        }
        if let Some(id) = self.viewport_subscription.take() {
            registry.unsubscribe(id);
        }
    }

    pub fn on_mounted(&mut self, props: &Props, has_target: bool, has_delegate: bool) {
        self.attach(props, has_target, has_delegate);
    }

    pub fn on_unmount(&mut self) {
        self.show_deadline = None;
        self.mutation_observer = false;
        self.detach();
        self.viewport_subscription = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> AnchorRect {
        AnchorRect::from_rect(100.0, 100.0, 80.0, 30.0)
    }

    #[core::prelude::v1::test]
    fn computes_tooltip_position_with_flip_and_clamp() {
        let position = position_tooltip(&anchor(), 120.0, 40.0, 500.0, 400.0, "top", 280.0, GAP, MARGIN);
        assert_eq!(position.placement, "top");
        assert_eq!(position.top, 54.0);
        assert_eq!(position.left, 80.0);
        assert_eq!(position.style_top, "54px");
        assert_eq!(position.style_left, "80px");
        assert_eq!(position.style_max_width, "280px");
        let flipped = position_tooltip(&AnchorRect::from_rect(0.0, 2.0, 40.0, 10.0), 300.0, 80.0, 400.0, 300.0, "top", 280.0, GAP, MARGIN);
        assert_eq!(flipped.placement, "bottom");
        assert_eq!(flipped.top, 18.0);
        assert_eq!(flipped.left, 8.0);
        let left_flipped = position_tooltip(&anchor(), 200.0, 40.0, 500.0, 400.0, "left", 280.0, GAP, MARGIN);
        assert_eq!(left_flipped.placement, "right");
        assert_eq!(left_flipped.left, 186.0);
        let right_flipped = position_tooltip(&AnchorRect::from_rect(400.0, 100.0, 80.0, 30.0), 100.0, 40.0, 500.0, 400.0, "right", 280.0, GAP, MARGIN);
        assert_eq!(right_flipped.placement, "left");
    }

    #[core::prelude::v1::test]
    fn anchors_prefer_target_then_delegate_first_child() {
        assert_eq!(resolve_anchor(Some("target"), Some("shell"), Some("child")), Some("target"));
        assert_eq!(resolve_anchor(None, Some("shell"), Some("child")), Some("child"));
        assert_eq!(resolve_anchor(None, Some("shell"), None), Some("shell"));
        assert_eq!(resolve_anchor::<&str>(None, None, None), None);
        let props = Props { target: Value::String("target".into()),..Props::default() };
        assert!(props.has_target());
        assert!(!props.has_delegate());
    }

    #[core::prelude::v1::test]
    fn hover_and_focus_gate_show_timer_and_complete_positioning() {
        let props = Props { text: Value::String("Tip".into()), ..Props::default() };
        let mut state = TooltipBubbleState::new();
        assert!(tooltip_suppressed(true, false));
        assert!(!tooltip_suppressed(true, true));
        assert!(hover_blocked("touch", false));
        assert!(!hover_blocked("mouse", true));
        state.on_direct_pointer_move(&props, "touch", false, false, 1000.0, true, false);
        assert_eq!(state.show_deadline, None);
        state.on_direct_pointer_move(&props, "mouse", false, false, 1000.0, true, false);
        assert!(state.hovering);
        assert_eq!(state.show_deadline, Some(1150.0));
        assert!(!state.complete_show(&props, 1149.0, true, false));
        assert!(state.complete_show(&props, 1150.0, true, false));
        assert!(state.open && !state.positioned);
        let position = state.finish_position(&anchor(), 120.0, 40.0, 500.0, 400.0, "top", 280.0);
        assert!(state.positioned);
        assert_eq!(state.placed_side, "top");
        assert_eq!(state.top_style.as_deref(), Some(position.style_top.as_str()));
        assert_eq!(state.left_style.as_deref(), Some(position.style_left.as_str()));
        state.hide();
        assert!(!state.open && !state.positioned && !state.hovering);
    }

    #[core::prelude::v1::test]
    fn attach_detach_watch_and_viewport_subscription_lifecycle() {
        let props = Props { text: Value::String("Tip".into()), delegate: Value::String("shell".into()), ..Props::default() };
        let mut state = TooltipBubbleState::new();
        state.attach(&props, false, true);
        assert!(state.attached_to && state.attached_delegate && state.mutation_observer);
        state.open = true;
        let mut registry = ViewportDismissRegistry::new();
        state.watch_open(&mut registry);
        assert!(registry.is_installed());
        assert!(state.viewport_subscription.is_some());
        state.open = false;
        state.watch_open(&mut registry);
        assert!(!registry.is_installed());
        assert_eq!(state.viewport_subscription, None);
        state.open = true;
        state.on_mutation();
        assert!(!state.open);
        state.on_unmount();
        assert!(!state.attached_to && !state.mutation_observer);
    }

    #[core::prelude::v1::test]
    fn focus_requires_visible_and_matching_delegate_owner() {
        let props = Props { text: Value::String("Tip".into()), delegate: Value::String("shell".into()), ..Props::default() };
        let mut state = TooltipBubbleState::new();
        assert!(!state.on_focus(&props, false, true, 0.0, true, false));
        assert!(!state.on_focus(&props, true, false, 0.0, true, false));
        assert!(state.on_focus(&props, true, true, 0.0, true, false));
        assert_eq!(state.show_deadline, Some(SHOW_DELAY));
    }
}
