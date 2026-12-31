//! Port of `packages/app-ui/src/components/ui/ScrollArea.vue` (287 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/ScrollArea.vue";
pub const TS_LINES: usize = 287;

pub const TS_FUNCTIONS: &[&str] = &[
    "metric",
    "trackInset",
    "updateMetrics",
    "cancelHide",
    "showScrollbar",
    "scheduleHide",
    "onScroll",
    "startDrag",
    "moveDrag",
    "finishDrag",
    "observeContent",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Axis", "type"),
    ("Orientation", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollMetric {
    pub overflow: bool,
    pub size: f64,
    pub offset: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DragState {
    pub axis: Axis,
    pub pointerId: f64,
    pub startPointer: f64,
    pub startScroll: f64,
}

pub type Axis = String;
pub const AXIS_VALUES: &[&str] = &["vertical", "horizontal"];
pub type Orientation = Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub orientation: Orientation,
    pub hideDelay: f64,
    pub overscroll: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            orientation: Value::String("vertical".into()),
            hideDelay: 600.0,
            overscroll: "contain".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollAreaMeasurements {
    pub viewport_height: f64,
    pub scroll_height: f64,
    pub scroll_top: f64,
    pub viewport_width: f64,
    pub scroll_width: f64,
    pub scroll_left: f64,
    pub track_inset: Option<f64>,
}

impl Default for ScrollAreaMeasurements {
    fn default() -> Self {
        Self {
            viewport_height: 0.0,
            scroll_height: 0.0,
            scroll_top: 0.0,
            viewport_width: 0.0,
            scroll_width: 0.0,
            scroll_left: 0.0,
            track_inset: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollAreaState {
    pub visible: bool,
    pub vertical: ScrollMetric,
    pub horizontal: ScrollMetric,
    pub drag: Option<DragState>,
    pub hide_deadline: Option<f64>,
    pub hovered: bool,
    pub focused: bool,
    pub viewport_attached: bool,
    pub resize_observer_attached: bool,
    pub mutation_observer_attached: bool,
    pub observed_children: usize,
    pub configured_track_inset: Option<f64>,
}

impl Default for ScrollAreaState {
    fn default() -> Self {
        Self {
            visible: false,
            vertical: ScrollMetric::default(),
            horizontal: ScrollMetric::default(),
            drag: None,
            hide_deadline: None,
            hovered: false,
            focused: false,
            viewport_attached: false,
            resize_observer_attached: false,
            mutation_observer_attached: false,
            observed_children: 0,
            configured_track_inset: None,
        }
    }
}

impl ScrollAreaState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn metric(&self, viewport_size: f64, content_size: f64, scroll_offset: f64, track_inset: f64) -> ScrollMetric {
        let overflow = content_size > viewport_size + 1.0;
        if !overflow || viewport_size <= 0.0 {
            return ScrollMetric::default();
        }
        let track_size = (viewport_size - track_inset * 2.0).max(0.0);
        let size = track_size.min(24.0_f64.max(track_size * viewport_size / content_size));
        let max_offset = (track_size - size).max(0.0);
        let max_scroll = 1.0_f64.max(content_size - viewport_size);
        ScrollMetric { overflow: true, size, offset: max_offset * scroll_offset / max_scroll }
    }

    pub fn track_inset(&self) -> f64 {
        if !self.viewport_attached {
            return 2.0;
        }
        self.configured_track_inset.filter(|value| value.is_finite()).unwrap_or(2.0)
    }

    pub fn update_metrics(&mut self, measurements: &ScrollAreaMeasurements) -> bool {
        if !self.viewport_attached {
            return false;
        }
        let inset = measurements
            .track_inset
            .or(self.configured_track_inset)
            .filter(|value| value.is_finite())
            .unwrap_or(2.0);
        let vertical = self.metric(
            measurements.viewport_height,
            measurements.scroll_height,
            measurements.scroll_top,
            inset,
        );
        let horizontal = self.metric(
            measurements.viewport_width,
            measurements.scroll_width,
            measurements.scroll_left,
            inset,
        );
        let changed = vertical != self.vertical || horizontal != self.horizontal;
        self.vertical = vertical;
        self.horizontal = horizontal;
        changed
    }

    pub fn cancel_hide(&mut self) {
        self.hide_deadline = None;
    }

    pub fn show_scrollbar(&mut self) {
        self.cancel_hide();
        self.visible = true;
    }

    pub fn schedule_hide(&mut self, props: &Props, now: f64) -> bool {
        self.cancel_hide();
        if self.drag.is_some() || self.hovered || self.focused {
            return false;
        }
        self.hide_deadline = Some(now + props.hideDelay);
        true
    }

    pub fn tick(&mut self, now: f64) -> bool {
        if let Some(deadline) = self.hide_deadline {
            if now >= deadline {
                self.visible = false;
                self.hide_deadline = None;
                return true;
            }
        }
        false
    }

    pub fn on_scroll(&mut self, measurements: &ScrollAreaMeasurements, props: &Props, now: f64) {
        self.update_metrics(measurements);
        self.show_scrollbar();
        self.schedule_hide(props, now);
    }

    pub fn on_pointer_enter(&mut self) {
        self.hovered = true;
        self.show_scrollbar();
    }

    pub fn on_pointer_leave(&mut self, props: &Props, now: f64) {
        self.hovered = false;
        self.schedule_hide(props, now);
    }

    pub fn on_focus_in(&mut self) {
        self.focused = true;
        self.show_scrollbar();
    }

    pub fn on_focus_out(&mut self, props: &Props, now: f64) {
        self.focused = false;
        self.schedule_hide(props, now);
    }

    pub fn start_drag(
        &mut self,
        axis: &str,
        pointer_id: f64,
        client_x: f64,
        client_y: f64,
        scroll_top: f64,
        scroll_left: f64,
    ) -> bool {
        if !self.viewport_attached {
            return false;
        }
        self.show_scrollbar();
        self.drag = Some(DragState {
            axis: axis.to_string(),
            pointerId: pointer_id,
            startPointer: if axis == "vertical" { client_y } else { client_x },
            startScroll: if axis == "vertical" { scroll_top } else { scroll_left },
        });
        true
    }

    pub fn move_drag(
        &self,
        pointer_id: f64,
        client_x: f64,
        client_y: f64,
        viewport_height: f64,
        scroll_height: f64,
        viewport_width: f64,
        scroll_width: f64,
        inset: f64,
    ) -> Option<(&str, f64)> {
        let active = self.drag.as_ref()?;
        let viewport = self.viewport_attached;
        if active.pointerId != pointer_id || !viewport {
            return None;
        }
        let vertical = active.axis == "vertical";
        let current_pointer = if vertical { client_y } else { client_x };
        let viewport_size = if vertical { viewport_height } else { viewport_width };
        let content_size = if vertical { scroll_height } else { scroll_width };
        let thumb_size = if vertical { self.vertical.size } else { self.horizontal.size };
        let available_track = 1.0_f64.max(viewport_size - inset * 2.0 - thumb_size);
        let scroll_delta = (current_pointer - active.startPointer) * (content_size - viewport_size) / available_track;
        Some((if vertical { "vertical" } else { "horizontal" }, active.startScroll + scroll_delta))
    }

    pub fn finish_drag(&mut self, pointer_id: f64, props: &Props, now: f64) -> bool {
        if self.drag.as_ref().is_none_or(|drag| drag.pointerId != pointer_id) {
            return false;
        }
        self.drag = None;
        self.schedule_hide(props, now);
        true
    }

    pub fn mount(&mut self, measurements: &ScrollAreaMeasurements, child_count: usize) -> bool {
        if !self.viewport_attached {
            return false;
        }
        self.resize_observer_attached = true;
        self.observe_content(child_count);
        self.mutation_observer_attached = true;
        self.update_metrics(measurements);
        true
    }

    pub fn observe_content(&mut self, child_count: usize) {
        if !self.viewport_attached || !self.resize_observer_attached {
            return;
        }
        self.observed_children = child_count;
    }

    pub fn on_mutation(&mut self, measurements: &ScrollAreaMeasurements, child_count: usize) {
        self.observe_content(child_count);
        self.update_metrics(measurements);
    }

    pub fn on_before_unmount(&mut self) {
        self.cancel_hide();
        self.resize_observer_attached = false;
        self.mutation_observer_attached = false;
        self.observed_children = 0;
    }

    pub fn viewport_style(&self, props: &Props) -> Vec<(String, String)> {
        let orientation = props.orientation_name();
        vec![
            (
                "overflowX".to_string(),
                if orientation == "vertical" { "hidden" } else { "auto" }.to_string(),
            ),
            (
                "overflowY".to_string(),
                if orientation == "horizontal" { "hidden" } else { "auto" }.to_string(),
            ),
            ("overscrollBehavior".to_string(), props.overscroll.clone()),
        ]
    }

    pub fn vertical_thumb_style(&self) -> Vec<(String, String)> {
        vec![
            ("height".to_string(), format!("{}px", self.vertical.size)),
            ("transform".to_string(), format!("translateY({}px)", self.vertical.offset)),
        ]
    }

    pub fn horizontal_thumb_style(&self) -> Vec<(String, String)> {
        vec![
            ("width".to_string(), format!("{}px", self.horizontal.size)),
            ("transform".to_string(), format!("translateX({}px)", self.horizontal.offset)),
        ]
    }

    pub fn vertical_bar_visible(&self, props: &Props) -> bool {
        self.vertical.overflow && props.orientation_name() != "horizontal"
    }

    pub fn horizontal_bar_visible(&self, props: &Props) -> bool {
        self.horizontal.overflow && props.orientation_name() != "vertical"
    }

    #[track_caller]
    pub fn scroll_area_el(&self, props: &Props, content: impl IntoElement) -> AnyElement {
        ScrollArea::new(ElementId::CodeLocation(*std::panic::Location::caller()), props.clone(), content)
            .track_inset(self.track_inset() as f32)
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    props: Props,
    content: AnyElement,
    scroll: Option<ScrollHandle>,
    inset: f32,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>, props: Props, content: impl IntoElement) -> Self {
        Self { id: id.into(), props, content: content.into_any_element(), scroll: None, inset: 2. }
    }

    pub fn track_scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    pub fn track_inset(mut self, inset: f32) -> Self {
        self.inset = if inset.is_finite() { inset.max(0.) } else { 2. };
        self
    }
}

struct NativeScrollAreaState {
    state: ScrollAreaState,
    props: Props,
    scroll: ScrollHandle,
    focus: FocusHandle,
    measurements: ScrollAreaMeasurements,
    measured: bool,
    hide_task: Option<Task<()>>,
    subscriptions: Vec<Subscription>,
}

impl NativeScrollAreaState {
    fn show(&mut self, cx: &mut Context<Self>) {
        self.hide_task = None;
        self.state.show_scrollbar();
        cx.notify();
    }

    fn schedule_hide(&mut self, cx: &mut Context<Self>) {
        self.hide_task = None;
        if self.state.hovered || self.state.focused || self.state.drag.is_some() { return; }
        let delay = if self.props.hideDelay.is_finite() { self.props.hideDelay.max(0.) } else { 600. };
        self.hide_task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(delay / 1000.)).await;
            let _ = weak.update(cx, |this, cx| {
                if !this.state.hovered && !this.state.focused && this.state.drag.is_none() {
                    this.state.visible = false;
                    this.state.hide_deadline = None;
                    cx.notify();
                }
            });
        }));
    }

    fn measure(&mut self, cx: &mut Context<Self>) {
        let viewport = self.scroll.bounds().size;
        let maximum = self.scroll.max_offset();
        let offset = self.scroll.offset();
        let next = ScrollAreaMeasurements {
            viewport_height: f32::from(viewport.height) as f64,
            scroll_height: f32::from(viewport.height + maximum.y) as f64,
            scroll_top: f32::from(-offset.y) as f64,
            viewport_width: f32::from(viewport.width) as f64,
            scroll_width: f32::from(viewport.width + maximum.x) as f64,
            scroll_left: f32::from(-offset.x) as f64,
            track_inset: self.state.configured_track_inset,
        };
        let scrolled = self.measured && (next.scroll_top != self.measurements.scroll_top || next.scroll_left != self.measurements.scroll_left);
        let changed = next != self.measurements || !self.measured;
        if !changed { return; }
        self.state.viewport_attached = true;
        self.state.update_metrics(&next);
        self.measurements = next;
        self.measured = true;
        if scrolled {
            self.show(cx);
            self.schedule_hide(cx);
        }
        cx.notify();
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if self.state.drag.take().is_some() {
            self.schedule_hide(cx);
            cx.notify();
        }
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = self.scroll;
        let props = self.props;
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let focus = cx.focus_handle();
            let subscriptions = vec![
                cx.on_focus_in(&focus, window, |this: &mut NativeScrollAreaState, _, cx| {
                    this.state.focused = true;
                    this.show(cx);
                }),
                cx.on_focus_out(&focus, window, |this: &mut NativeScrollAreaState, _, _, cx| {
                    this.state.focused = false;
                    this.schedule_hide(cx);
                }),
            ];
            NativeScrollAreaState {
                state: ScrollAreaState::default(), props: props.clone(),
                scroll: scroll.clone().unwrap_or_default(), focus,
                measurements: ScrollAreaMeasurements::default(), measured: false,
                hide_task: None, subscriptions,
            }
        });
        state.update(cx, |this, _| {
            this.props = props.clone();
            if let Some(scroll) = scroll { this.scroll = scroll; }
            this.state.configured_track_inset = Some(self.inset as f64);
        });
        let native = state.read(cx);
        let handle = native.scroll.clone();
        let focus = native.focus.clone();
        let metrics = native.state.clone();
        let orientation = props.orientation_name();
        let measure = state.downgrade();
        let drag_move = state.downgrade();
        let drag_end = state.downgrade();
        let hovered = state.downgrade();
        let wheel = state.downgrade();
        let keyboard = state.downgrade();
        let viewport = div().id("viewport").size_full().min_w_0().min_h_0()
            .track_focus(&focus).tab_index(0).track_scroll(&handle)
            .when(orientation != "horizontal", |el| el.overflow_y_scroll())
            .when(orientation == "horizontal", |el| el.overflow_y_hidden())
            .when(orientation != "vertical", |el| el.overflow_x_scroll())
            .when(orientation == "vertical", |el| el.overflow_x_hidden())
            .child(self.content)
            .on_scroll(move |_, _, cx| {
                let _ = wheel.update(cx, |this, cx| { this.show(cx); this.schedule_hide(cx); });
            })
            .on_key_down(move |event, window, cx| {
                let _ = keyboard.update(cx, |this, cx| {
                    if !this.focus.is_focused(window) { return; }
                    let key = event.keystroke.key.as_str();
                    let mut offset = this.scroll.offset();
                    let max = this.scroll.max_offset();
                    let height = this.scroll.bounds().size.height;
                    let vertical = this.props.orientation_name() != "horizontal";
                    let horizontal = this.props.orientation_name() != "vertical";
                    match key {
                        "down" if vertical => offset.y -= px(40.),
                        "up" if vertical => offset.y += px(40.),
                        "right" if horizontal => offset.x -= px(40.),
                        "left" if horizontal => offset.x += px(40.),
                        "pagedown" if vertical => offset.y -= height,
                        "pageup" if vertical => offset.y += height,
                        "home" if vertical => offset.y = px(0.),
                        "end" if vertical => offset.y = -max.y,
                        "space" if vertical => offset.y += if event.keystroke.modifiers.shift { height } else { -height },
                        _ => return,
                    }
                    offset.x = offset.x.clamp(-max.x, px(0.));
                    offset.y = offset.y.clamp(-max.y, px(0.));
                    this.scroll.set_offset(offset);
                    this.show(cx);
                    this.schedule_hide(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                });
            });
        let contain = props.overscroll != "auto";
        let mut root = div().id(self.id).relative().size_full().min_w_0().min_h_0().overflow_hidden()
            .child(viewport)
            .on_hover(move |hovering, _, cx| {
                let _ = hovered.update(cx, |this, cx| {
                    this.state.hovered = *hovering;
                    if *hovering { this.show(cx); } else { this.schedule_hide(cx); }
                });
            })
            .on_scroll(move |_, _, cx| { if contain { cx.stop_propagation(); } })
            .child(canvas(move |_, _, cx| {
                let _ = measure.update(cx, |this, cx| this.measure(cx));
            }, move |_, (), window, _| {
                let moving = drag_move.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture { return; }
                    let _ = moving.update(cx, |this, cx| {
                        if this.state.drag.is_none() { return; }
                        if event.pressed_button != Some(MouseButton::Left) { this.finish_drag(cx); return; }
                        let m = &this.measurements;
                        if let Some((axis, value)) = this.state.move_drag(0., f32::from(event.position.x) as f64,
                            f32::from(event.position.y) as f64, m.viewport_height, m.scroll_height,
                            m.viewport_width, m.scroll_width, this.state.track_inset()) {
                            let max = this.scroll.max_offset();
                            let mut offset = this.scroll.offset();
                            if axis == "vertical" { offset.y = px(-(value as f32)).clamp(-max.y, px(0.)); }
                            else { offset.x = px(-(value as f32)).clamp(-max.x, px(0.)); }
                            this.scroll.set_offset(offset);
                            cx.notify();
                            cx.stop_propagation();
                        }
                    });
                });
                let ending = drag_end.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = ending.update(cx, |this, cx| this.finish_drag(cx));
                    }
                });
            }).absolute().inset_0());
        if metrics.visible {
            for (vertical, metric) in [(true, &metrics.vertical), (false, &metrics.horizontal)] {
                if !metric.overflow || (vertical && orientation == "horizontal") || (!vertical && orientation == "vertical") { continue; }
                let axis = if vertical { "vertical" } else { "horizontal" };
                let drag = state.downgrade();
                let th = theme();
                let mut color = th.muted;
                color.a = 0.62;
                let mut active_color = th.muted;
                active_color.a = 0.82;
                let active = metrics.drag.as_ref().is_some_and(|drag| drag.axis == axis);
                let thickness = if active { 6. } else { 4. };
                let group: SharedString = format!("scrollbar-{:?}-{axis}", state.entity_id()).into();
                let mut bar = div().id(axis).group(group.clone()).absolute().cursor_default()
                    .when(vertical, |el| el.top(px(self.inset)).bottom(px(self.inset)).right(px(2.)).w(px(10.)))
                    .when(!vertical, |el| el.left(px(self.inset)).right(px(self.inset)).bottom(px(2.)).h(px(10.)));
                bar = bar.child(div().id("thumb").absolute().rounded_full().bg(if active { active_color } else { color })
                    .when(vertical, |el| el.top(px(metric.offset as f32)).right(px(1.)).h(px(metric.size as f32)).w(px(thickness)))
                    .when(!vertical, |el| el.left(px(metric.offset as f32)).bottom(px(1.)).w(px(metric.size as f32)).h(px(thickness)))
                    .group_hover(group, move |style| if vertical { style.bg(active_color).w(px(6.)) } else { style.bg(active_color).h(px(6.)) })
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let _ = drag.update(cx, |this, cx| {
                            let offset = this.scroll.offset();
                            this.state.start_drag(axis, 0., f32::from(event.position.x) as f64,
                                f32::from(event.position.y) as f64, f32::from(-offset.y) as f64, f32::from(-offset.x) as f64);
                            this.show(cx);
                        });
                    }));
                root = root.child(bar);
            }
        }
        root
    }
}

impl Props {
    pub fn orientation_name(&self) -> String {
        self.orientation
            .as_str()
            .filter(|value| matches!(*value, "vertical" | "horizontal" | "both"))
            .unwrap_or("vertical")
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measurements() -> ScrollAreaMeasurements {
        ScrollAreaMeasurements {
            viewport_height: 100.0,
            scroll_height: 300.0,
            scroll_top: 50.0,
            viewport_width: 200.0,
            scroll_width: 200.0,
            scroll_left: 0.0,
            track_inset: Some(2.0),
        }
    }

    #[core::prelude::v1::test]
    fn metric_handles_overflow_and_thumb_sizing() {
        let state = ScrollAreaState::new();
        assert_eq!(state.metric(100.0, 100.0, 0.0, 2.0), ScrollMetric::default());
        assert_eq!(state.metric(100.0, 101.0, 0.0, 2.0), ScrollMetric::default());
        let metric = state.metric(100.0, 300.0, 100.0, 2.0);
        assert!(metric.overflow);
        assert!((metric.size - 32.0).abs() < 0.001);
        assert!((metric.offset - 32.0).abs() < 0.001);
        let small = state.metric(300.0, 6000.0, 0.0, 2.0);
        assert_eq!(small.size, 24.0);
        assert_eq!(small.offset, 0.0);
    }

    #[core::prelude::v1::test]
    fn update_metrics_and_orientation_styles() {
        let mut state = ScrollAreaState::new();
        state.viewport_attached = true;
        assert!(state.update_metrics(&measurements()));
        assert!(state.vertical.overflow);
        assert!(!state.horizontal.overflow);
        assert_eq!(state.track_inset(), 2.0);
        let props = Props::default();
        assert_eq!(
            state.viewport_style(&props),
            vec![
                ("overflowX".to_string(), "hidden".to_string()),
                ("overflowY".to_string(), "auto".to_string()),
                ("overscrollBehavior".to_string(), "contain".to_string()),
            ]
        );
        assert!(state.vertical_bar_visible(&props));
        assert!(!state.horizontal_bar_visible(&props));
        let horizontal = Props { orientation: Value::String("horizontal".into()), ..props };
        assert_eq!(state.viewport_style(&horizontal)[0], ("overflowX".to_string(), "auto".to_string()));
        assert_eq!(state.viewport_style(&horizontal)[1], ("overflowY".to_string(), "hidden".to_string()));
    }

    #[core::prelude::v1::test]
    fn visibility_schedule_hover_and_tick() {
        let props = Props::default();
        let mut state = ScrollAreaState::new();
        state.on_pointer_enter();
        assert!(state.visible && state.hovered);
        state.on_pointer_leave(&props, 1000.0);
        assert_eq!(state.hide_deadline, Some(1600.0));
        assert!(!state.tick(1599.0));
        assert!(state.tick(1600.0));
        assert!(!state.visible);
        state.hovered = true;
        assert!(!state.schedule_hide(&props, 2000.0));
        assert_eq!(state.hide_deadline, None);
    }

    #[core::prelude::v1::test]
    fn scroll_updates_metrics_shows_and_schedules_hide() {
        let props = Props { hideDelay: 500.0, ..Props::default() };
        let mut state = ScrollAreaState::new();
        state.viewport_attached = true;
        state.on_scroll(&measurements(), &props, 1000.0);
        assert!(state.visible);
        assert_eq!(state.hide_deadline, Some(1500.0));
        assert_eq!(state.vertical_thumb_style()[0].1, "32px");
        assert_eq!(state.vertical_thumb_style()[1].1, "translateY(16px)");
    }

    #[core::prelude::v1::test]
    fn drag_lifecycle_maps_pointer_to_scroll() {
        let props = Props::default();
        let mut state = ScrollAreaState::new();
        assert!(!state.start_drag("vertical", 1.0, 0.0, 10.0, 0.0, 0.0));
        state.viewport_attached = true;
        state.update_metrics(&measurements());
        assert!(state.start_drag("vertical", 1.0, 0.0, 10.0, 50.0, 0.0));
        let moved = state.move_drag(1.0, 0.0, 20.0, 100.0, 300.0, 200.0, 200.0, 2.0);
        let (axis, value) = moved.unwrap();
        assert_eq!(axis, "vertical");
        assert_eq!(value, 50.0 + 10.0 * 200.0 / 64.0);
        assert!(state.move_drag(2.0, 0.0, 20.0, 100.0, 300.0, 200.0, 200.0, 2.0).is_none());
        assert!(!state.finish_drag(2.0, &props, 1000.0));
        assert!(state.finish_drag(1.0, &props, 1000.0));
        assert!(state.drag.is_none());
        assert_eq!(state.hide_deadline, Some(1600.0));
    }

    #[core::prelude::v1::test]
    fn mount_mutation_and_unmount_manage_observers() {
        let mut state = ScrollAreaState::new();
        assert!(!state.mount(&measurements(), 2));
        state.viewport_attached = true;
        assert!(state.mount(&measurements(), 2));
        assert!(state.resize_observer_attached && state.mutation_observer_attached);
        assert_eq!(state.observed_children, 2);
        state.on_mutation(&measurements(), 3);
        assert_eq!(state.observed_children, 3);
        state.on_before_unmount();
        assert!(!state.resize_observer_attached && !state.mutation_observer_attached);
        assert_eq!(state.observed_children, 0);
    }
}
