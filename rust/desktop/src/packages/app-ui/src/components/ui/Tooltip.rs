//! Port of `packages/app-ui/src/components/ui/Tooltip.vue` (45 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_ui::src::components::ui::TooltipBubble::Props as BubbleProps;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Tooltip.vue";
pub const TS_LINES: usize = 45;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Placement", "type"),
];

pub type Placement = String;
pub const PLACEMENT_VALUES: &[&str] = &["top", "bottom", "left", "right"];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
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
            text: Value::Null,
            keys: Vec::new(),
            placement: "top".to_string(),
            maxWidth: 280.0,
            maxLines: 6.0,
            arrow: false,
        }
    }
}

impl Props {
    pub fn classes(&self) -> &'static str {
        "ui-tip"
    }

    pub fn resolved_text(&self) -> Option<&str> {
        self.text
            .as_str()
            .filter(|text| !text.is_empty())
            .or_else(|| {
                if self.text.is_number() || self.text.is_boolean() {
                    None
                } else {
                    None
                }
            })
    }

    pub fn has_bubble(&self) -> bool {
        self.resolved_text().is_some()
    }

    pub fn bubble_props(&self) -> BubbleProps {
        BubbleProps {
            target: Value::Null,
            delegate: Value::Null,
            text: self.text.clone(),
            keys: self.keys.clone(),
            placement: if PLACEMENT_VALUES.contains(&self.placement.as_str()) {
                self.placement.clone()
            } else {
                "top".to_string()
            },
            maxWidth: self.maxWidth,
            maxLines: self.maxLines,
            arrow: self.arrow,
        }
    }

    #[track_caller]
    pub fn tooltip_el(&self, content: impl IntoElement) -> AnyElement {
        NativeTooltip::new(ElementId::CodeLocation(*std::panic::Location::caller()), self.clone(), content).into_any_element()
    }
}

#[derive(Clone)]
struct NativeTooltipAnchorEntry {
    id: EntityId,
    window: WindowId,
    key: String,
    parent: Option<String>,
    owner: Option<EntityId>,
    bounds: Bounds<Pixels>,
    focus: Option<FocusHandle>,
    order: u64,
}

#[derive(Default)]
struct NativeTooltipAnchors {
    entries: std::rc::Rc<std::cell::RefCell<Vec<NativeTooltipAnchorEntry>>>,
    order: u64,
    observers: Vec<WeakEntity<NativeTooltipState>>,
}
impl Global for NativeTooltipAnchors {}

struct NativeTooltipAnchorLease {
    entries: std::rc::Rc<std::cell::RefCell<Vec<NativeTooltipAnchorEntry>>>,
    id: EntityId,
}
impl Drop for NativeTooltipAnchorLease {
    fn drop(&mut self) { self.entries.borrow_mut().retain(|entry| entry.id != self.id); }
}

#[derive(IntoElement)]
pub struct NativeTooltipTarget {
    key: String,
    parent: Option<String>,
    focus: Option<FocusHandle>,
    owner: Option<EntityId>,
    content: AnyElement,
}

impl NativeTooltipTarget {
    pub fn new(key: impl Into<String>, content: impl IntoElement) -> Self {
        Self { key: key.into(), parent: None, focus: None, owner: None, content: content.into_any_element() }
    }
    pub fn delegate(mut self, parent: impl Into<String>) -> Self { self.parent = Some(parent.into()); self }
    pub fn focus_handle(mut self, focus: &FocusHandle) -> Self { self.focus = Some(focus.clone()); self }
}

impl RenderOnce for NativeTooltipTarget {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cx.has_global::<NativeTooltipAnchors>() { cx.set_global(NativeTooltipAnchors::default()); }
        let entries = cx.global::<NativeTooltipAnchors>().entries.clone();
        let lease = window.use_keyed_state(SharedString::from(self.key.clone()), cx, |_, cx| {
            cx.on_release(|lease: &mut NativeTooltipAnchorLease, cx| {
                let observers = cx.try_global::<NativeTooltipAnchors>().map(|registry| registry.observers.clone()).unwrap_or_default();
                for observer in observers { let _ = observer.update(cx, |state, cx| { if state.anchor_id == Some(lease.id) { state.hide(cx); state.focused = false; state.anchor_id = None; } }); }
            }).detach();
            NativeTooltipAnchorLease { entries, id: cx.entity_id() }
        });
        let window_id = window.window_handle().window_id();
        div().id(SharedString::from(self.key.clone())).relative().child(self.content).child(canvas(move |bounds, _, cx| {
            let registry = cx.global_mut::<NativeTooltipAnchors>();
            registry.order = registry.order.wrapping_add(1);
            let order = registry.order;
            lease.update(cx, |lease, _| {
                let mut entries = lease.entries.borrow_mut();
                let entry = NativeTooltipAnchorEntry { id: lease.id, window: window_id, key: self.key.clone(), parent: self.parent.clone(),
                    owner: self.owner, bounds, focus: self.focus.clone(), order };
                if let Some(current) = entries.iter_mut().find(|entry| entry.id == lease.id) { *current = entry; }
                else { entries.push(entry); }
            });
        }, |_, (), _, _| {}).absolute().inset_0())
    }
}

fn native_anchor(key: &str, delegate: bool, window: &Window, cx: &App) -> Option<NativeTooltipAnchorEntry> {
    let registry = cx.try_global::<NativeTooltipAnchors>()?;
    let entries = registry.entries.borrow();
    let valid = |entry: &&NativeTooltipAnchorEntry| entry.window == window.window_handle().window_id();
    if delegate {
        if let Some(child) = entries.iter().filter(valid).filter(|entry| entry.parent.as_deref() == Some(key)).min_by_key(|entry| entry.order) { return Some(child.clone()); }
    }
    entries.iter().filter(valid).find(|entry| entry.key == key).cloned()
}

fn native_focused_owner(window: &Window, cx: &App) -> Option<EntityId> {
    let registry = cx.try_global::<NativeTooltipAnchors>()?;
    let entries = registry.entries.borrow();
    entries.iter().filter(|entry| entry.window == window.window_handle().window_id() && entry.owner.is_some()
        && entry.focus.as_ref().is_some_and(|focus| focus.contains_focused(window, cx)))
        .min_by(|a, b| (f32::from(a.bounds.size.width) * f32::from(a.bounds.size.height)).total_cmp(&(f32::from(b.bounds.size.width) * f32::from(b.bounds.size.height))).then_with(|| b.order.cmp(&a.order)))
        .and_then(|entry| entry.owner)
}

fn native_owner_at(position: Point<Pixels>, window: &Window, cx: &App) -> Option<EntityId> {
    let registry = cx.try_global::<NativeTooltipAnchors>()?;
    let entries = registry.entries.borrow();
    let mut matches: Vec<_> = entries.iter().filter(|entry| entry.window == window.window_handle().window_id() && entry.owner.is_some() && entry.bounds.contains(&position)).collect();
    matches.sort_by(|a, b| {
        let area = |entry: &NativeTooltipAnchorEntry| f32::from(entry.bounds.size.width) * f32::from(entry.bounds.size.height);
        area(a).total_cmp(&area(b)).then_with(|| b.order.cmp(&a.order))
    });
    super::TooltipBubble::owner_of_target(matches.into_iter().map(|entry| entry.owner))
}

#[derive(IntoElement)]
pub struct NativeTooltip {
    id: ElementId,
    props: Props,
    content: AnyElement,
    target: Option<String>,
    delegate: Option<String>,
}

impl NativeTooltip {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), target: None, delegate: None }
    }
    pub fn target(mut self, target: impl Into<String>) -> Self { self.target = Some(target.into()); self }
    pub fn delegate(mut self, delegate: impl Into<String>) -> Self { self.delegate = Some(delegate.into()); self }
    pub fn bubble_props(mut self, props: BubbleProps) -> Self {
        self.target = props.target.as_str().or_else(|| props.target.get("id").and_then(Value::as_str)).map(str::to_string);
        self.delegate = props.delegate.as_str().or_else(|| props.delegate.get("id").and_then(Value::as_str)).map(str::to_string);
        self.props = Props { text: props.text, keys: props.keys, placement: props.placement, maxWidth: props.maxWidth, maxLines: props.maxLines, arrow: props.arrow }; self
    }
}

struct NativeTooltipState {
    props: Props,
    focus: FocusHandle,
    anchor: Bounds<Pixels>,
    bubble_size: Size<Pixels>,
    viewport: Size<Pixels>,
    open: bool,
    hovering: bool,
    focused: bool,
    pointer: Option<Point<Pixels>>,
    timer: Option<Task<()>>,
    subscriptions: Vec<Subscription>,
    owner: EntityId,
    anchor_id: Option<EntityId>,
    target: Option<String>,
    delegate: Option<String>,
    window: AnyWindowHandle,
}

impl NativeTooltipState {
    fn resolved_anchor(&self, window: &Window, cx: &App) -> Option<NativeTooltipAnchorEntry> {
        if let Some(target) = self.target.as_deref() { native_anchor(target, false, window, cx) }
        else if let Some(delegate) = self.delegate.as_deref() { native_anchor(delegate, true, window, cx) }
        else { native_anchor(&format!("tooltip:{:?}", self.owner), false, window, cx) }
    }
    fn hide(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.hovering = false;
        if self.open { self.open = false; cx.notify(); }
    }

    fn schedule(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.props.resolved_text().is_none() || super::Menu::native_menu_suppresses(self.anchor, window, cx) { self.hide(cx); return; }
        if self.open || self.timer.is_some() { return; }
        let window = self.window;
        self.timer = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let _ = window.update(cx, |_, window, cx| { let _ = weak.update(cx, |this, cx| {
                this.timer = None;
                let allowed = this.resolved_anchor(window, cx)
                    .is_some_and(|anchor| this.anchor_id == Some(anchor.id) && !super::Menu::native_menu_suppresses(anchor.bounds, window, cx));
                if allowed && (this.hovering || this.focused) && this.props.has_bubble() { this.open = true; cx.notify(); }
            }); });
        }));
    }
}

impl RenderOnce for NativeTooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let props = self.props;
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let focus = cx.focus_handle();
            let subscriptions = vec![
                cx.on_focus_in(&focus, window, |this: &mut NativeTooltipState, window, cx| {
                    this.focused = window.last_input_was_keyboard();
                    if this.focused { this.schedule(window, cx); }
                }),
                cx.on_focus_out(&focus, window, |this: &mut NativeTooltipState, _, _, cx| { this.focused = false; this.hide(cx); }),
            ];
            NativeTooltipState { props: props.clone(), focus, anchor: Bounds::default(), bubble_size: Size::default(),
                viewport: window.viewport_size(), open: false, hovering: false, focused: false, pointer: None, timer: None, subscriptions,
                owner: cx.entity_id(), anchor_id: None, target: self.target.clone(), delegate: self.delegate.clone(), window: window.window_handle() }
        });
        if !cx.has_global::<NativeTooltipAnchors>() { cx.set_global(NativeTooltipAnchors::default()); }
        let registry = cx.global_mut::<NativeTooltipAnchors>();
        registry.observers.retain(|observer| observer.upgrade().is_some());
        if !registry.observers.iter().any(|observer| observer.entity_id() == state.entity_id()) { registry.observers.push(state.downgrade()); }
        state.update(cx, |this, cx| {
            this.props = props.clone();
            if this.target != self.target || this.delegate != self.delegate { this.hide(cx); this.focused = false; this.anchor_id = None; }
            this.target = self.target.clone(); this.delegate = self.delegate.clone();
            if !props.has_bubble() || this.viewport != window.viewport_size() || super::Menu::native_menu_suppresses(this.anchor, window, cx) {
                this.hide(cx);
            }
            this.viewport = window.viewport_size();
        });
        state.update(cx, |this, cx| {
            if let Some(anchor) = this.resolved_anchor(window, cx) {
                if this.anchor != anchor.bounds || this.anchor_id != Some(anchor.id) {
                    let replaced = this.anchor_id != Some(anchor.id);
                    this.hide(cx); if replaced { this.focused = false; }
                    this.anchor = anchor.bounds; this.anchor_id = Some(anchor.id);
                }
                let owner_matches = this.target.is_some() || native_focused_owner(window, cx).is_none_or(|owner| owner == this.owner);
                let focused = owner_matches && window.last_input_was_keyboard() && anchor.focus.as_ref().unwrap_or(&this.focus).contains_focused(window, cx);
                if focused && !this.focused { this.focused = true; this.schedule(window, cx); }
                else if !focused && this.focused { this.focused = false; this.hide(cx); }
            } else { this.hide(cx); this.focused = false; this.anchor_id = None; }
        });
        let native = state.read(cx);
        let owner = native.owner;
        let focus = native.focus.clone();
        let anchor = native.anchor;
        let bubble_size = native.bubble_size;
        let open = native.open;
        let moved = state.downgrade();
        let down = state.downgrade();
        let scrolled = state.downgrade();
        let target = NativeTooltipTarget { key: format!("tooltip:{owner:?}"), parent: self.delegate.clone(), focus: Some(focus.clone()), owner: Some(owner), content: self.content };
        let mut root = div().id(self.id).relative().track_focus(&focus).tab_stop(false).child(target)
            .child(canvas(|_, _, _| {}, move |_, (), window, _| {
                let moved = moved.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = moved.update(cx, |this, cx| {
                        let changed = this.pointer != Some(event.position);
                        this.pointer = Some(event.position);
                        let anchor = this.resolved_anchor(window, cx);
                        let owner_matches = this.target.is_some() || native_owner_at(event.position, window, cx).is_none_or(|owner| owner == this.owner);
                        let inside = anchor.as_ref().is_some_and(|anchor| anchor.bounds.contains(&event.position)) && owner_matches;
                        if !inside || window.last_input_was_touch() { this.hide(cx); return; }
                        if !changed || event.pressed_button.is_some() { return; }
                        if let Some(anchor) = anchor {
                            if this.anchor != anchor.bounds || this.anchor_id != Some(anchor.id) {
                                let replaced = this.anchor_id != Some(anchor.id);
                                this.hide(cx); if replaced { this.focused = false; }
                                this.anchor = anchor.bounds; this.anchor_id = Some(anchor.id);
                            }
                        }
                        this.hovering = true; this.schedule(window, cx);
                    });
                });
                let down = down.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && window.last_input_was_touch() { let _ = down.update(cx, |this, cx| this.hide(cx)); }
                });
                let scrolled = scrolled.clone();
                window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture { let _ = scrolled.update(cx, |this, cx| this.hide(cx)); }
                });
            }).absolute().size_0());
        if open {
            let vw = f32::from(window.viewport_size().width) as f64;
            let vh = f32::from(window.viewport_size().height) as f64;
            let max_width = if props.maxWidth.is_finite() { props.maxWidth.max(0.).min((vw - 16.).max(0.)) } else { 280. };
            let anchor_rect = super::TooltipBubble::AnchorRect::from_rect(f32::from(anchor.left()) as f64,
                f32::from(anchor.top()) as f64, f32::from(anchor.size.width) as f64, f32::from(anchor.size.height) as f64);
            let position = super::TooltipBubble::position(&anchor_rect, f32::from(bubble_size.width) as f64,
                f32::from(bubble_size.height) as f64, vw, vh, &props.bubble_props().placement, max_width);
            let th = theme();
            let overlay_measure = state.downgrade();
            let max_lines = if props.maxLines.is_finite() { props.maxLines.max(1.) as usize } else { 6 };
            let mut bubble = div().id("bubble").role(Role::Tooltip).relative().max_w(px(max_width as f32))
                .px(px(8.)).py(px(6.)).rounded(px(6.)).bg(th.text_strong).text_color(th.bg)
                .text_size(px(12.)).line_height(px(18.)).shadow_md()
                .when(bubble_size.width <= px(0.), |el| el.opacity(0.))
                .child(div().line_clamp(max_lines).child(props.resolved_text().unwrap_or_default().to_string()));
            if !props.keys.is_empty() {
                let caps = super::Button::cap_parts(&props.keys, crate::packages::app_core::src::lib::shortcut_keys::isApplePlatform());
                let mut keys = div().flex().items_center().gap(px(3.)).mt(px(3.)).text_size(px(11.));
                for cap in caps {
                    keys = if cap.icon.is_empty() { keys.child(cap.text) } else { keys.children(super::Icon::native_icon(&cap.icon, 12., th.bg)) };
                }
                bubble = bubble.child(keys);
            }
            if props.arrow {
                let data = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 6"><path d="M0 6 5 0 10 6Z" fill="currentColor"/></svg>"#;
                let side = position.placement.as_str();
                let arrow = svg().data(data).w(px(10.)).h(px(6.)).text_color(th.text_strong)
                    .with_transformation(Transformation::rotate(radians(match side { "top" => std::f32::consts::PI, "left" => std::f32::consts::FRAC_PI_2, "right" => -std::f32::consts::FRAC_PI_2, _ => 0. })));
                bubble = bubble.child(div().absolute()
                    .when(side == "bottom", |el| el.top(px(-5.)).left(px((f32::from(bubble_size.width) - 10.) / 2.)))
                    .when(side == "top", |el| el.bottom(px(-5.)).left(px((f32::from(bubble_size.width) - 10.) / 2.)))
                    .when(side == "right", |el| el.left(px(-7.)).top(px((f32::from(bubble_size.height) - 6.) / 2.)))
                    .when(side == "left", |el| el.right(px(-7.)).top(px((f32::from(bubble_size.height) - 6.) / 2.)))
                    .child(arrow));
            }
            bubble = bubble.child(canvas(move |bounds, _, cx| {
                let _ = overlay_measure.update(cx, |this, cx| {
                    if this.bubble_size != bounds.size { this.bubble_size = bounds.size; cx.notify(); }
                });
            }, |_, (), _, _| {}).absolute().inset_0());
            root = root.child(deferred(anchored().position(point(px(position.left as f32), px(position.top as f32)))
                .anchor(Anchor::TopLeft).child(bubble)));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_and_empty_text_disable_bubble() {
        let props = Props::default();
        assert_eq!(props.classes(), "ui-tip");
        assert_eq!(props.maxWidth, 280.0);
        assert_eq!(props.maxLines, 6.0);
        assert!(!props.has_bubble());
        assert_eq!(props.resolved_text(), None);
    }

    #[core::prelude::v1::test]
    fn maps_bubble_props_and_validates_placement() {
        let props = Props {
            text: Value::String("Helpful".into()),
            keys: vec!["mod".into(), "k".into()],
            placement: "invalid".into(),
            maxWidth: 320.0,
            maxLines: 4.0,
            arrow: true,
        };
        assert!(props.has_bubble());
        assert_eq!(props.resolved_text(), Some("Helpful"));
        let bubble = props.bubble_props();
        assert_eq!(bubble.placement, "top");
        assert_eq!(bubble.text, Value::String("Helpful".into()));
        assert_eq!(bubble.keys, vec!["mod", "k"]);
        assert_eq!(bubble.maxWidth, 320.0);
        assert!(bubble.arrow);
    }
}
