//! Port of `packages/app-components/src/dialogs/BottomSheet.vue` (538 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/BottomSheet.vue";
pub const TS_LINES: usize = 538;

pub const TS_FUNCTIONS: &[&str] = &[
    "close",
    "sheetFocusables",
    "onKeydown",
    "onBodyScroll",
    "syncViewport",
    "startSheetDrag",
    "moveSheetDrag",
    "finishSheetDrag",
    "resetContentTouchState",
    "contentAtTop",
    "findTouch",
    "onBodyPointerDown",
    "onBodyTouchStart",
    "onBodyTouchMove",
    "onBodyTouchEnd",
    "onBodyTouchCancel",
    "onGrabClick",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const FLING_VELOCITY_THRESHOLD: f64 = 0.5;
pub const FLING_IDLE_DECAY_MS: u64 = 80;
pub const DEFAULT_MAX_HEIGHT_RATIO: f64 = 0.86;
pub const DEFAULT_MIN_HEIGHT: f64 = 260.0;

pub fn should_close_on_esc(open_dialog_count: usize, close_on_esc: bool) -> bool {
    open_dialog_count == 0 && close_on_esc
}

pub fn bottom_sheet_el(title: &str, body: AnyElement, th: Theme) -> Div {
    div()
        .rounded_t(px(16.))
        .border_t(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(36.)).h(px(4.)).rounded_full().bg(th.line_strong)),
        )
        .when(!title.is_empty(), |d| {
            d.child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
        })
        .child(body)
}

pub fn keyboard_inset(inner_height: f64, vv_offset_top: f64, vv_height: f64) -> f64 {
    inner_height - (vv_offset_top + vv_height)
}

pub fn computed_max_height(
    inner_height: f64,
    vv_offset_top: f64,
    vv_height: f64,
    max_height_ratio: f64,
) -> Option<f64> {
    let inset = keyboard_inset(inner_height, vv_offset_top, vv_height);
    if inset <= 1.0 && vv_offset_top <= 1.0 {
        return None;
    }
    Some(160.0_f64.max((inner_height * max_height_ratio).min(vv_height).floor()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct BottomSheetProps {
    pub model_value: bool,
    pub title: String,
    pub close_on_esc: bool,
    pub show_back: bool,
    pub body_scroll: bool,
    pub max_height_ratio: f64,
    pub min_height: f64,
    pub restore_focus_on_close: bool,
}

impl Default for BottomSheetProps {
    fn default() -> Self {
        Self {
            model_value: false,
            title: String::new(),
            close_on_esc: true,
            show_back: false,
            body_scroll: true,
            max_height_ratio: DEFAULT_MAX_HEIGHT_RATIO,
            min_height: DEFAULT_MIN_HEIGHT,
            restore_focus_on_close: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualViewport {
    pub offset_top: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SheetViewportStyle {
    pub top: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPanelStyle {
    pub max_height: String,
    pub min_height: Option<f64>,
    pub transform: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentTouchMode {
    Idle,
    Pending,
    Drag,
    Skip,
}

impl Default for ContentTouchMode {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BottomSheetEvent {
    UpdateModelValue(bool),
    Close,
    Back,
}

pub trait BottomSheetHost {
    fn open_dialog_count(&self) -> usize;
    fn add_open_sheet(&mut self, delta: i32);
    fn sheet_focusables(&self) -> Vec<u64>;
    fn active_element(&self) -> Option<u64>;
    fn element_connected(&self, id: u64) -> bool;
    fn focus_element(&mut self, id: u64);
    fn focus_panel(&mut self);
    fn panel_contains(&self, id: u64) -> bool;
    fn content_at_top(&self, target: Option<u64>) -> bool;
    fn visual_viewport(&self) -> Option<VisualViewport>;
    fn inner_height(&self) -> f64;
    fn panel_offset_height(&self) -> f64;
    fn now_ms(&self) -> f64;
    fn cancel_panel_animations(&mut self);
    fn settle_dragged_element(&mut self, panel_offset: f64, offset: f64);
}

#[derive(Default)]
struct NativeOpenSheets(std::collections::HashMap<WindowId, i32>);
impl Global for NativeOpenSheets {}

pub struct DesktopBottomSheetHost<'a> {
    pub window: &'a mut Window,
    pub app: &'a mut App,
    pub panel: &'a FocusHandle,
    pub focuses: &'a std::collections::BTreeMap<u64, FocusHandle>,
    pub body_scroll: &'a ScrollHandle,
    pub target_scrolls: &'a std::collections::HashMap<u64, ScrollHandle>,
    pub panel_bounds: Bounds<Pixels>,
    pub cancel_animation: &'a mut dyn FnMut(),
    pub settle: &'a mut dyn FnMut(f64, f64),
}

impl BottomSheetHost for DesktopBottomSheetHost<'_> {
    fn open_dialog_count(&self) -> usize { crate::packages::app_ui::src::components::ui::Dialog::native_open_dialog_count(self.window, self.app) }
    fn add_open_sheet(&mut self, delta: i32) {
        if !self.app.has_global::<NativeOpenSheets>() { self.app.set_global(NativeOpenSheets::default()); }
        let count = self.app.global_mut::<NativeOpenSheets>().0.entry(self.window.window_handle().window_id()).or_default();
        *count = (*count + delta).max(0);
    }
    fn sheet_focusables(&self) -> Vec<u64> {
        let mut focuses: Vec<_> = self.focuses.iter().filter(|(_, focus)| focus.is_rendered(self.window) && self.panel.contains(focus, self.window)).collect();
        focuses.sort_by_key(|(id, focus)| (focus.tab_index, **id)); focuses.into_iter().map(|(id, _)| *id).collect()
    }
    fn active_element(&self) -> Option<u64> { let active = self.window.focused(self.app)?; self.focuses.iter().find(|(_, focus)| **focus == active).map(|(id, _)| *id) }
    fn element_connected(&self, id: u64) -> bool { self.focuses.get(&id).is_some_and(|focus| focus.is_rendered(self.window)) }
    fn focus_element(&mut self, id: u64) { if let Some(focus) = self.focuses.get(&id).filter(|focus| focus.is_rendered(self.window)) { self.window.focus(focus, self.app); } }
    fn focus_panel(&mut self) { self.window.focus(self.panel, self.app); }
    fn panel_contains(&self, id: u64) -> bool { self.focuses.get(&id).is_some_and(|focus| self.panel.contains(focus, self.window)) }
    fn content_at_top(&self, target: Option<u64>) -> bool { target.and_then(|id| self.target_scrolls.get(&id)).unwrap_or(self.body_scroll).offset().y >= px(-1.) }
    fn visual_viewport(&self) -> Option<VisualViewport> { Some(VisualViewport { offset_top: 0., height: self.inner_height() }) }
    fn inner_height(&self) -> f64 { f32::from(self.window.viewport_size().height) as f64 }
    fn panel_offset_height(&self) -> f64 { f32::from(self.panel_bounds.size.height) as f64 }
    fn now_ms(&self) -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_secs_f64() * 1000.).unwrap_or_default() }
    fn cancel_panel_animations(&mut self) { (self.cancel_animation)(); }
    fn settle_dragged_element(&mut self, panel_offset: f64, offset: f64) { (self.settle)(panel_offset, offset); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BottomSheetState {
    pub props: BottomSheetProps,
    pub body_scrolled: bool,
    pub viewport_style: Option<SheetViewportStyle>,
    pub panel_max_height: Option<f64>,
    pub drag_offset: f64,
    pub dragging: bool,
    pub drag_start_y: f64,
    pub drag_last_y: f64,
    pub drag_last_time: f64,
    pub drag_velocity: f64,
    pub previously_focused: Option<u64>,
    pub listeners_attached: bool,
    pub pending_panel_focus: bool,
    pub pending_restore_focus: Option<u64>,
    pub sheet_counted: bool,
    pub grab_drag_active: bool,
    pub body_pointer_drag_active: bool,
    pub content_touch_id: Option<i64>,
    pub content_touch_mode: ContentTouchMode,
    pub content_touch_start_x: f64,
    pub content_touch_start_y: f64,
    pub events: Vec<BottomSheetEvent>,
}

impl Default for BottomSheetState {
    fn default() -> Self {
        Self::new(BottomSheetProps::default())
    }
}

impl BottomSheetState {
    pub fn new(props: BottomSheetProps) -> Self {
        Self {
            props,
            body_scrolled: false,
            viewport_style: None,
            panel_max_height: None,
            drag_offset: 0.0,
            dragging: false,
            drag_start_y: 0.0,
            drag_last_y: 0.0,
            drag_last_time: 0.0,
            drag_velocity: 0.0,
            previously_focused: None,
            listeners_attached: false,
            pending_panel_focus: false,
            pending_restore_focus: None,
            sheet_counted: false,
            grab_drag_active: false,
            body_pointer_drag_active: false,
            content_touch_id: None,
            content_touch_mode: ContentTouchMode::Idle,
            content_touch_start_x: 0.0,
            content_touch_start_y: 0.0,
            events: Vec::new(),
        }
    }

    pub fn on_mounted(&mut self, host: &mut dyn BottomSheetHost) {
        let open = self.props.model_value;
        self.apply_open_change(host, open);
    }

    fn apply_open_change(&mut self, host: &mut dyn BottomSheetHost, open: bool) {
        if open {
            if !self.sheet_counted {
                host.add_open_sheet(1);
                self.sheet_counted = true;
            }
            self.previously_focused = host.active_element();
            self.body_scrolled = false;
            self.drag_offset = 0.0;
            self.listeners_attached = true;
            self.sync_viewport(host);
            self.pending_panel_focus = true;
        } else {
            if self.sheet_counted {
                host.add_open_sheet(-1);
                self.sheet_counted = false;
            }
            self.grab_drag_active = false;
            self.body_pointer_drag_active = false;
            self.reset_content_touch_state();
            self.listeners_attached = false;
            let restore_to = self.previously_focused.take();
            self.pending_restore_focus = restore_to.filter(|id| {
                self.props.restore_focus_on_close && host.element_connected(*id)
            });
        }
    }

    pub fn sync_props(&mut self, host: &mut dyn BottomSheetHost, props: BottomSheetProps) {
        let prev_open = self.props.model_value;
        let title_changed = self.props.title != props.title;
        let show_back_changed = self.props.show_back != props.show_back;
        self.props = props;
        if self.props.model_value != prev_open {
            self.apply_open_change(host, self.props.model_value);
        }
        if title_changed || show_back_changed {
            self.body_scrolled = false;
        }
    }

    pub fn close(&mut self) {
        self.events.push(BottomSheetEvent::UpdateModelValue(false));
        self.events.push(BottomSheetEvent::Close);
    }

    pub fn on_keydown(
        &mut self,
        host: &mut dyn BottomSheetHost,
        key: &str,
        shift_key: bool,
    ) -> bool {
        if host.open_dialog_count() > 0 {
            return false;
        }
        if key == "Escape" && self.props.close_on_esc {
            self.close();
            return true;
        }
        if key != "Tab" {
            return false;
        }
        let list = host.sheet_focusables();
        let first = list.first().copied();
        let last = list.last().copied();
        let (Some(first), Some(last)) = (first, last) else {
            host.focus_panel();
            return true;
        };
        let active = host.active_element();
        let inside = active.is_some_and(|id| host.panel_contains(id));
        if shift_key && (!inside || active == Some(first)) {
            host.focus_element(last);
            return true;
        }
        if !shift_key && (!inside || active == Some(last)) {
            host.focus_element(first);
            return true;
        }
        false
    }

    pub fn on_body_scroll(&mut self, scroll_top: f64) {
        self.body_scrolled = scroll_top > 0.0;
    }

    pub fn sync_viewport(&mut self, host: &dyn BottomSheetHost) {
        let Some(vv) = host.visual_viewport() else {
            self.viewport_style = None;
            self.panel_max_height = None;
            return;
        };
        let inner_height = host.inner_height();
        let inset = keyboard_inset(inner_height, vv.offset_top, vv.height);
        if inset <= 1.0 && vv.offset_top <= 1.0 {
            self.viewport_style = None;
            self.panel_max_height = None;
            return;
        }
        self.viewport_style = Some(SheetViewportStyle {
            top: vv.offset_top.round(),
            height: vv.height.round(),
        });
        self.panel_max_height = Some(
            160.0_f64.max(
                (inner_height * self.props.max_height_ratio)
                    .min(vv.height)
                    .floor(),
            ),
        );
    }

    pub fn start_sheet_drag(
        &mut self,
        host: &mut dyn BottomSheetHost,
        origin_y: f64,
        point_y: f64,
    ) {
        host.cancel_panel_animations();
        self.drag_start_y = origin_y;
        self.drag_last_y = point_y;
        self.drag_last_time = host.now_ms();
        self.drag_velocity = 0.0;
        self.drag_offset = (point_y - self.drag_start_y).max(0.0);
        self.dragging = true;
    }

    pub fn move_sheet_drag(&mut self, host: &dyn BottomSheetHost, point_y: f64) {
        let now = host.now_ms();
        let dt = now - self.drag_last_time;
        if dt > 0.0 {
            self.drag_velocity = (point_y - self.drag_last_y) / dt;
        }
        self.drag_last_y = point_y;
        self.drag_last_time = now;
        self.drag_offset = (point_y - self.drag_start_y).max(0.0);
    }

    pub fn finish_sheet_drag(
        &mut self,
        host: &mut dyn BottomSheetHost,
        dropped: bool,
        point_y: f64,
    ) {
        self.dragging = false;
        let offset = (point_y - self.drag_start_y).max(0.0);
        self.drag_offset = 0.0;
        let idle_ms = host.now_ms() - self.drag_last_time;
        let release_velocity = if idle_ms >= FLING_IDLE_DECAY_MS as f64 {
            0.0
        } else {
            self.drag_velocity * (1.0 - idle_ms / FLING_IDLE_DECAY_MS as f64)
        };
        let panel_height = host.panel_offset_height();
        let threshold = 120.0_f64.min(if panel_height > 0.0 { panel_height } else { 320.0 } * 0.25);
        if dropped && (offset > threshold || release_velocity > FLING_VELOCITY_THRESHOLD) {
            self.close();
            return;
        }
        host.settle_dragged_element(0.0, offset);
    }

    pub fn grab_pointer_down(
        &mut self,
        host: &mut dyn BottomSheetHost,
        origin_y: f64,
        point_y: f64,
    ) -> bool {
        self.grab_drag_active = true;
        self.start_sheet_drag(host, origin_y, point_y);
        true
    }

    pub fn body_pointer_down(
        &mut self,
        host: &mut dyn BottomSheetHost,
        pointer_type: &str,
        target_at_top: bool,
        origin_x: f64,
        origin_y: f64,
        point_x: f64,
        point_y: f64,
    ) -> bool {
        if pointer_type == "touch" || !self.props.model_value || !target_at_top {
            return false;
        }
        if (point_x - origin_x).abs() > (point_y - origin_y).abs() || point_y < origin_y {
            return false;
        }
        self.body_pointer_drag_active = true;
        self.start_sheet_drag(host, origin_y, point_y);
        true
    }

    pub fn body_pointer_move(&mut self, host: &dyn BottomSheetHost, point_y: f64) {
        if self.body_pointer_drag_active {
            self.move_sheet_drag(host, point_y);
        }
    }

    pub fn body_pointer_end(&mut self, host: &mut dyn BottomSheetHost, dropped: bool, point_y: f64) {
        if self.body_pointer_drag_active {
            self.body_pointer_drag_active = false;
            self.finish_sheet_drag(host, dropped, point_y);
        }
    }

    pub fn reset_content_touch_state(&mut self) {
        self.content_touch_id = None;
        self.content_touch_mode = ContentTouchMode::Idle;
    }

    pub fn on_body_touch_start(
        &mut self,
        open: bool,
        touch_count: usize,
        touch: Option<(i64, f64, f64)>,
    ) -> bool {
        if !open || touch_count != 1 {
            self.reset_content_touch_state();
            self.content_touch_mode = ContentTouchMode::Skip;
            return false;
        }
        let Some((id, x, y)) = touch else {
            return false;
        };
        self.content_touch_id = Some(id);
        self.content_touch_start_x = x;
        self.content_touch_start_y = y;
        self.content_touch_mode = ContentTouchMode::Pending;
        true
    }

    pub fn on_body_touch_move(
        &mut self,
        host: &mut dyn BottomSheetHost,
        find_touch: Option<(f64, f64)>,
        target_at_top: bool,
        cancelable: bool,
    ) {
        let Some((x, y)) = find_touch else {
            return;
        };
        if self.content_touch_id.is_none() || self.content_touch_mode == ContentTouchMode::Idle {
            return;
        }
        if self.content_touch_mode == ContentTouchMode::Pending {
            let dx = x - self.content_touch_start_x;
            let dy = y - self.content_touch_start_y;
            if (dx.abs() > 8.0 && dx.abs() > dy.abs()) || dy < -6.0 {
                self.content_touch_mode = ContentTouchMode::Skip;
                return;
            }
            if dy <= 6.0 {
                return;
            }
            if !target_at_top {
                self.content_touch_mode = ContentTouchMode::Skip;
                return;
            }
            self.content_touch_mode = ContentTouchMode::Drag;
            self.start_sheet_drag(host, self.content_touch_start_y, y);
        }
        if self.content_touch_mode == ContentTouchMode::Drag {
            let _ = cancelable;
            self.move_sheet_drag(host, y);
        }
    }

    pub fn on_body_touch_end(
        &mut self,
        host: &mut dyn BottomSheetHost,
        changed_touch: Option<f64>,
    ) {
        if self.content_touch_id.is_none() {
            return;
        }
        if self.content_touch_mode == ContentTouchMode::Drag {
            let y = changed_touch.unwrap_or(self.content_touch_start_y);
            self.finish_sheet_drag(host, true, y);
        }
        self.reset_content_touch_state();
    }

    pub fn on_body_touch_cancel(&mut self, host: &mut dyn BottomSheetHost) {
        if self.content_touch_mode == ContentTouchMode::Drag {
            let y = self.drag_last_y;
            self.finish_sheet_drag(host, false, y);
        }
        self.reset_content_touch_state();
    }

    pub fn on_grab_click(&mut self, drag_consumed_click: bool) -> bool {
        if drag_consumed_click {
            return false;
        }
        self.close();
        true
    }

    pub fn panel_style(&self) -> SheetPanelStyle {
        let max_height = match self.panel_max_height {
            Some(max) => format!("{}px", max),
            None => format!("calc(var(--app-height, 100dvh) * {})", self.props.max_height_ratio),
        };
        let min_height = if self.props.min_height > 0.0 {
            let value = match self.panel_max_height {
                Some(max_px) => self.props.min_height.min(max_px),
                None => self.props.min_height,
            };
            Some(value)
        } else {
            None
        };
        let transform = if self.drag_offset > 0.0 {
            Some(format!("translateY({}px)", self.drag_offset))
        } else {
            None
        };
        SheetPanelStyle { max_height, min_height, transform }
    }

    pub fn take_pending_panel_focus(&mut self) -> bool {
        let value = self.pending_panel_focus;
        self.pending_panel_focus = false;
        value
    }

    pub fn take_pending_restore_focus(&mut self) -> Option<u64> {
        self.pending_restore_focus.take()
    }

    pub fn on_unmounted(&mut self, host: &mut dyn BottomSheetHost) {
        self.body_pointer_drag_active = false;
        self.grab_drag_active = false;
        if self.props.model_value {
            if self.sheet_counted {
                host.add_open_sheet(-1);
                self.sheet_counted = false;
            }
            if self.props.restore_focus_on_close {
                if let Some(target) = self.previously_focused.take() {
                    if host.element_connected(target) {
                        host.focus_element(target);
                    }
                }
            }
        }
        self.listeners_attached = false;
    }

    pub fn on_body_pointer_down(&mut self, inside_handle: bool) -> bool {
        inside_handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        dialogs: usize,
        sheets: i32,
        focusables: Vec<u64>,
        active: Option<u64>,
        focused: Vec<u64>,
        panel_focused: usize,
        connected: Vec<u64>,
        at_top: bool,
        viewport: Option<VisualViewport>,
        inner_height: f64,
        panel_height: f64,
        now: f64,
        animations_cancelled: usize,
        settled: Vec<(f64, f64)>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                dialogs: 0,
                sheets: 0,
                focusables: vec![10, 20],
                active: Some(10),
                focused: Vec::new(),
                panel_focused: 0,
                connected: vec![1, 2],
                at_top: true,
                viewport: None,
                inner_height: 800.0,
                panel_height: 400.0,
                now: 1000.0,
                animations_cancelled: 0,
                settled: Vec::new(),
            }
        }
    }

    impl BottomSheetHost for Host {
        fn open_dialog_count(&self) -> usize {
            self.dialogs
        }
        fn add_open_sheet(&mut self, delta: i32) {
            self.sheets += delta;
        }
        fn sheet_focusables(&self) -> Vec<u64> {
            self.focusables.clone()
        }
        fn active_element(&self) -> Option<u64> {
            self.active
        }
        fn element_connected(&self, id: u64) -> bool {
            self.connected.contains(&id)
        }
        fn focus_element(&mut self, id: u64) {
            self.focused.push(id);
            self.active = Some(id);
        }
        fn focus_panel(&mut self) {
            self.panel_focused += 1;
        }
        fn panel_contains(&self, id: u64) -> bool {
            self.focusables.contains(&id)
        }
        fn content_at_top(&self, _target: Option<u64>) -> bool {
            self.at_top
        }
        fn visual_viewport(&self) -> Option<VisualViewport> {
            self.viewport
        }
        fn inner_height(&self) -> f64 {
            self.inner_height
        }
        fn panel_offset_height(&self) -> f64 {
            self.panel_height
        }
        fn now_ms(&self) -> f64 {
            self.now
        }
        fn cancel_panel_animations(&mut self) {
            self.animations_cancelled += 1;
        }
        fn settle_dragged_element(&mut self, panel_offset: f64, offset: f64) {
            self.settled.push((panel_offset, offset));
        }
    }

    #[core::prelude::v1::test]
    fn guards_escape_behind_dialogs_and_computes_visual_viewport_height() {
        assert!(should_close_on_esc(0, true));
        assert!(!should_close_on_esc(1, true));
        assert!(!should_close_on_esc(0, false));
        assert_eq!(computed_max_height(800.0, 0.0, 800.0, 0.86), None);
        assert_eq!(computed_max_height(800.0, 0.0, 450.0, 0.86), Some(450.0));
        assert_eq!(computed_max_height(800.0, 0.0, 100.0, 0.86), Some(160.0));
    }

    #[core::prelude::v1::test]
    fn manages_open_focus_trap_escape_close_and_unmount() {
        let mut host = Host { active: Some(1), ..Host::default() };
        let mut state = BottomSheetState::new(BottomSheetProps {
            model_value: true,
            ..Default::default()
        });
        state.on_mounted(&mut host);
        assert_eq!(host.sheets, 1);
        assert_eq!(state.previously_focused, Some(1));
        assert!(state.listeners_attached);
        assert!(state.take_pending_panel_focus());

        host.dialogs = 1;
        assert!(!state.on_keydown(&mut host, "Escape", false));
        host.dialogs = 0;
        assert!(state.on_keydown(&mut host, "Tab", false));
        assert_eq!(host.focused, vec![10]);
        host.active = Some(20);
        assert!(state.on_keydown(&mut host, "Tab", false));
        assert_eq!(host.focused, vec![10, 10]);
        host.active = Some(10);
        assert!(state.on_keydown(&mut host, "Tab", true));
        assert_eq!(*host.focused.last().unwrap(), 20);
        host.focusables.clear();
        assert!(state.on_keydown(&mut host, "Tab", false));
        assert_eq!(host.panel_focused, 1);
        host.focusables = vec![10, 20];
        assert!(state.on_keydown(&mut host, "Escape", false));
        assert_eq!(state.events.len(), 2);

        state.sync_props(
            &mut host,
            BottomSheetProps { model_value: false, ..state.props.clone() },
        );
        assert_eq!(host.sheets, 0);
        assert!(!state.listeners_attached);
        assert_eq!(state.take_pending_restore_focus(), Some(1));
        state.on_unmounted(&mut host);
        assert_eq!(host.sheets, 0);
    }

    #[core::prelude::v1::test]
    fn syncs_viewport_body_scroll_and_panel_style() {
        let mut host = Host::default();
        let mut state = BottomSheetState::new(BottomSheetProps {
            model_value: true,
            max_height_ratio: 0.86,
            min_height: 260.0,
            ..Default::default()
        });
        state.sync_viewport(&host);
        assert_eq!(state.viewport_style, None);
        host.viewport = Some(VisualViewport { offset_top: 50.0, height: 450.0 });
        state.sync_viewport(&host);
        assert_eq!(state.viewport_style, Some(SheetViewportStyle { top: 50.0, height: 450.0 }));
        assert_eq!(state.panel_max_height, Some(450.0));
        let style = state.panel_style();
        assert_eq!(style.max_height, "450px");
        assert_eq!(style.min_height, Some(260.0));
        assert_eq!(style.transform, None);

        state.on_body_scroll(10.0);
        assert!(state.body_scrolled);
        state.on_body_scroll(0.0);
        assert!(!state.body_scrolled);
        state.panel_max_height = Some(200.0);
        assert_eq!(state.panel_style().min_height, Some(200.0));

        let props = state.props.clone();
        state.sync_props(&mut host, BottomSheetProps { title: "New".into(), ..props });
        assert!(!state.body_scrolled);
    }

    #[core::prelude::v1::test]
    fn handles_grab_body_and_touch_drags() {
        let mut host = Host::default();
        let mut state = BottomSheetState::new(BottomSheetProps {
            model_value: true,
            ..Default::default()
        });
        state.on_mounted(&mut host);
        assert!(state.grab_pointer_down(&mut host, 100.0, 130.0));
        assert_eq!(state.drag_offset, 30.0);
        assert_eq!(state.panel_style().transform.as_deref(), Some("translateY(30px)"));
        host.now = 1100.0;
        state.move_sheet_drag(&host, 150.0);
        assert_eq!(state.drag_offset, 50.0);
        host.now = 1300.0;
        state.finish_sheet_drag(&mut host, true, 150.0);
        assert!(!state.dragging);
        assert_eq!(host.settled, vec![(0.0, 50.0)]);

        assert!(state.body_pointer_down(&mut host, "mouse", true, 0.0, 100.0, 0.0, 110.0));
        host.now = 1400.0;
        state.body_pointer_move(&host, 140.0);
        host.now = 1500.0;
        state.body_pointer_end(&mut host, true, 300.0);
        assert!(state.events.contains(&BottomSheetEvent::Close));
        state.events.clear();

        assert!(state.on_body_touch_start(true, 1, Some((7, 0.0, 100.0))));
        assert_eq!(state.content_touch_mode, ContentTouchMode::Pending);
        state.on_body_touch_move(&mut host, Some((0.0, 110.0)), true, true);
        assert_eq!(state.content_touch_mode, ContentTouchMode::Drag);
        host.now = 1700.0;
        state.on_body_touch_move(&mut host, Some((0.0, 140.0)), true, true);
        assert_eq!(state.drag_offset, 40.0);
        state.on_body_touch_end(&mut host, Some(140.0));
        assert_eq!(state.content_touch_mode, ContentTouchMode::Idle);
        assert_eq!(state.content_touch_id, None);

        assert!(!state.on_body_touch_start(true, 2, None));
        assert_eq!(state.content_touch_mode, ContentTouchMode::Skip);
        state.on_body_touch_cancel(&mut host);
        assert_eq!(state.content_touch_mode, ContentTouchMode::Idle);

        assert!(state.on_grab_click(false));
        assert!(!state.on_grab_click(true));
    }
}
