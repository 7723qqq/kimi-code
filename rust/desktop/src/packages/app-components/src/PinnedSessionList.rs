//! Port of `packages/app-components/src/PinnedSessionList.vue` (910 lines).
//!
//! Full state and geometry model: collapsible fold animation guards, resizable
//! height budget & keyboard stepping, display mode (`compact`/`workspace`),
//! separator clamping, context-menu target filtering, and drag-end cleanup.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useOverlayScrollbar::{
    overlay_scrollbar_thumb, OverlayScrollbarThumb,
};
use crate::packages::app_components::src::composables::useSessionDrag::{
    end_pinned_row_drag, start_pinned_row_drag, use_pinned_list_drag, DragEvent,
    PinnedEntry, PinnedListDrag, PinnedListDragOptions, SessionDragHost, SessionDragRefs,
};
use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_core::src::lib::pinned_section_layout::{
    is_noop_gesture, measure_sessions_list_rows, pinned_rows_default_height,
    pinned_rows_keyboard_target, pinned_rows_max_height, pinned_rows_min_height,
    pinned_rows_resize_ceiling, pinned_section_resizable, sessions_list_min_height,
    SessionListRowMeasure,
};
use crate::packages::app_core::src::lib::pinned_sessions::{
    pinnedSessionKey, PinnedInsertTarget,
};
use crate::packages::app_core::src::lib::safe_storage::StringStorage;
use crate::packages::app_core::src::lib::storage::{
    follow_ui_preferences, load_pinned_collapsed, load_pinned_session_display_mode,
    save_pinned_collapsed, save_pinned_session_display_mode,
};
use crate::packages::app_core::src::lib::workspace_order::DropPosition;
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-components/src/PinnedSessionList.vue";
pub const TS_LINES: usize = 910;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const PINNED_RESIZE_THRESHOLD_ROWS: usize = 2;
pub const PINNED_STEP_PX: f64 = 16.0;
pub const PINNED_STEP_SHIFT_PX: f64 = 48.0;
pub const PINNED_MIN_DEFAULT_HEIGHT_PX: f64 = 120.0;
pub const FOLD_FALLBACK_MS: f64 = 220.0;

pub fn pinned_session_list_el(rows: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut list = div().flex().flex_col().gap(px(2.));
    for row in rows {
        list = list.child(row);
    }
    list
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessions: Vec<Value>,
    pub entries: Vec<Value>,
    pub pinnedWorkspaceIds: Vec<String>,
    pub workspaceRowCount: f64,
    pub activeId: String,
    pub pendingBySession: Value,
    pub unreadBySession: Value,
    pub stateTag: String,
    pub flashSessionId: Value,
    pub flashWorkspaceId: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedDisplayMode {
    Compact,
    Workspace,
}

impl PinnedDisplayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Workspace => "workspace",
        }
    }

    pub fn from_str(value: &str) -> Self {
        if value == "workspace" {
            Self::Workspace
        } else {
            Self::Compact
        }
    }

    pub fn show_pinned_workspace(self) -> bool {
        self == Self::Workspace
    }
}

pub fn pinned_section_is_resizable(total_row_count: usize) -> bool {
    total_row_count > PINNED_RESIZE_THRESHOLD_ROWS
}

pub fn pinned_separator_position(
    live_rows_height: Option<f64>,
    rows_height: f64,
    content_height: Option<f64>,
) -> f64 {
    if let Some(live) = live_rows_height {
        return live;
    }
    match content_height {
        Some(content) => rows_height.min(content),
        None => rows_height,
    }
}

pub fn pinned_resize_keyboard_step(key: &str, shift_key: bool) -> Option<f64> {
    let dir = match key {
        "ArrowDown" => 1.0,
        "ArrowUp" => -1.0,
        _ => return None,
    };
    Some(dir * if shift_key { PINNED_STEP_SHIFT_PX } else { PINNED_STEP_PX })
}

pub fn pinned_resize_keyboard_target(
    base: f64,
    step: f64,
    ceiling: f64,
    min_height: f64,
) -> f64 {
    let hi = ceiling.max(min_height);
    (base + step).clamp(min_height, hi)
}

pub fn is_noop_resize_gesture(start_height: Option<f64>, live_height: Option<f64>) -> bool {
    match (start_height, live_height) {
        (Some(start), Some(live)) => (start - live).abs() < 0.5,
        (_, None) => true,
        _ => false,
    }
}

pub fn compute_pinned_rows_min_height(first_two_heights: &[Option<f64>]) -> f64 {
    let sum: f64 = first_two_heights.iter().flatten().copied().sum();
    if sum > 0.0 {
        sum
    } else {
        PINNED_MIN_DEFAULT_HEIGHT_PX
    }
}

pub fn pinned_context_menu_allowed(inside_interactive_child: bool) -> bool {
    !inside_interactive_child
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedMenuVia {
    Toggle,
    Context,
}

impl Default for PinnedMenuVia {
    fn default() -> Self {
        Self::Toggle
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinnedSessionListEvent {
    SelectSession(String),
    RenameSession { id: String, title: String },
    GenerateSessionTitle(String),
    ArchiveSession(String),
    DeleteSession(String),
    ForkSession(String),
    ExportSession(String),
    PinSession(String),
    ReloadSession(String),
    DropPin { id: String, target: Option<PinnedInsertTarget> },
    DropPinWorkspace { workspace_id: String, target: Option<PinnedInsertTarget> },
    ReorderPinned { from_key: String, to_key: String, position: DropPosition },
}

#[derive(Clone, Debug)]
pub struct PinnedSessionListState {
    pub props: Props,
    pub locale: Locale,
    pub collapsed: bool,
    pub display_mode: PinnedDisplayMode,
    pub fold_animating: bool,
    pub user_adjusted: bool,
    pub rows_height: f64,
    pub live_rows_height: Option<f64>,
    pub content_height: Option<f64>,
    pub dragging_id: Option<String>,
    pub renaming_session_id: Option<String>,
    pub gesture_active: bool,
    pub gesture_committed_height: Option<f64>,
    pub gesture_start_height: Option<f64>,
    pub gesture_start_adjusted: bool,
    pub events: Vec<PinnedSessionListEvent>,
    pub menu: AnchoredMenu,
    pub menu_via: PinnedMenuVia,
    pub fold_fallback_deadline: Option<f64>,
    pub viewport_height: f64,
    pub split_budget: Option<f64>,
    pub session_row_height: Option<f64>,
    pub sessions_row_span: Option<f64>,
    pub sessions_padding_y: Option<f64>,
    pub first_row_heights: Vec<Option<f64>>,
    pub rows_scrolled: bool,
    pub rows_can_scroll_down: bool,
    pub rows_thumb: Option<OverlayScrollbarThumb>,
    pub drag_refs: SessionDragRefs,
}

impl Default for PinnedSessionListState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            collapsed: false,
            display_mode: PinnedDisplayMode::Compact,
            fold_animating: false,
            user_adjusted: false,
            rows_height: 220.0,
            live_rows_height: None,
            content_height: None,
            dragging_id: None,
            renaming_session_id: None,
            gesture_active: false,
            gesture_committed_height: None,
            gesture_start_height: None,
            gesture_start_adjusted: false,
            events: Vec::new(),
            menu: AnchoredMenu::new(),
            menu_via: PinnedMenuVia::Toggle,
            fold_fallback_deadline: None,
            viewport_height: 800.0,
            split_budget: None,
            session_row_height: None,
            sessions_row_span: None,
            sessions_padding_y: None,
            first_row_heights: Vec::new(),
            rows_scrolled: false,
            rows_can_scroll_down: false,
            rows_thumb: None,
            drag_refs: SessionDragRefs::new(),
        }
    }
}

impl PinnedSessionListState {
    pub fn new(props: Props, locale: Locale) -> Self {
        Self { props, locale, ..Self::default() }
    }

    pub fn from_storage(storage: &dyn StringStorage, props: Props, locale: Locale) -> Self {
        Self {
            props,
            locale,
            collapsed: load_pinned_collapsed(storage, None),
            display_mode: PinnedDisplayMode::from_str(
                load_pinned_session_display_mode(storage, None).as_str(),
            ),
            ..Self::default()
        }
    }

    pub fn follow_ui_preferences(
        &mut self,
        storage: &dyn StringStorage,
        changed_keys: &[String],
    ) -> bool {
        let mut reloaded = false;
        let applied = follow_ui_preferences(
            changed_keys,
            &[
                crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_PINNED_COLLAPSED,
                crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE,
            ],
            || {},
        );
        if applied {
            self.collapsed = load_pinned_collapsed(storage, None);
            self.display_mode = PinnedDisplayMode::from_str(
                load_pinned_session_display_mode(storage, None).as_str(),
            );
            reloaded = true;
        }
        reloaded
    }

    pub fn save_collapsed_to(&self, storage: &mut dyn StringStorage) {
        save_pinned_collapsed(storage, None, self.collapsed);
    }

    pub fn save_display_mode_to(&self, storage: &mut dyn StringStorage) {
        let mode = match self.display_mode {
            PinnedDisplayMode::Compact => {
                crate::packages::app_core::src::lib::storage::PinnedSessionDisplayMode::Compact
            }
            PinnedDisplayMode::Workspace => {
                crate::packages::app_core::src::lib::storage::PinnedSessionDisplayMode::Workspace
            }
        };
        save_pinned_session_display_mode(storage, None, mode);
    }

    pub fn show_pinned_workspace(&self) -> bool {
        self.display_mode.show_pinned_workspace()
    }

    pub fn total_row_count(&self) -> usize {
        self.props.sessions.len() + self.props.workspaceRowCount.max(0.0) as usize
    }

    pub fn has_resize_cap(&self) -> bool {
        pinned_section_resizable(self.total_row_count())
    }

    pub fn resizable(&self) -> bool {
        !self.collapsed && self.has_resize_cap()
    }

    pub fn handle_visible(&self) -> bool {
        self.resizable() || self.gesture_active
    }

    pub fn rows_cap_active(&self) -> bool {
        self.has_resize_cap() || self.gesture_active
    }

    pub fn set_collapsed(&mut self, next: bool) -> bool {
        if self.collapsed == next {
            return false;
        }
        self.fold_animating = true;
        self.collapsed = next;
        true
    }

    pub fn set_collapsed_at(&mut self, next: bool, now_ms: f64) -> bool {
        if !self.set_collapsed(next) {
            return false;
        }
        self.fold_fallback_deadline = Some(now_ms + FOLD_FALLBACK_MS);
        true
    }

    pub fn toggle_collapsed(&mut self) -> bool {
        self.set_collapsed(!self.collapsed)
    }

    pub fn expand(&mut self) -> bool {
        self.set_collapsed(false)
    }

    pub fn finish_fold_animation(&mut self) -> bool {
        if !self.fold_animating {
            return false;
        }
        self.fold_animating = false;
        self.fold_fallback_deadline = None;
        !self.collapsed
    }

    pub fn on_fold_fallback_due(&mut self, now_ms: f64) -> bool {
        if self
            .fold_fallback_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            return self.finish_fold_animation();
        }
        false
    }

    pub fn on_fold_transition_end(
        &mut self,
        target_is_current: bool,
        property_name: &str,
    ) -> bool {
        if !target_is_current || property_name != "grid-template-rows" {
            return false;
        }
        self.finish_fold_animation()
    }

    pub fn on_window_resize(&mut self, viewport_height: f64) {
        self.viewport_height = viewport_height;
    }

    pub fn choose_display_mode(&mut self, mode: PinnedDisplayMode) -> bool {
        if self.display_mode == mode {
            return false;
        }
        self.display_mode = mode;
        true
    }

    pub fn toggle_options_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        trigger: u64,
        rect: MenuRect,
    ) -> bool {
        if self.menu.open && self.menu_via == PinnedMenuVia::Toggle {
            self.menu.close(dom);
            return false;
        }
        self.menu_via = PinnedMenuVia::Toggle;
        self.menu.show_anchored(trigger, rect, true, dom);
        self.menu.open
    }

    pub fn on_pinned_context_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        inside_interactive_child: bool,
        x: f64,
        y: f64,
    ) -> bool {
        if !pinned_context_menu_allowed(inside_interactive_child) {
            return false;
        }
        self.menu_via = PinnedMenuVia::Context;
        self.menu.open_at(x, y, dom);
        self.menu.open
    }

    pub fn choose_display_mode_with_dom(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        mode: PinnedDisplayMode,
    ) -> (bool, bool) {
        let changed = self.choose_display_mode(mode);
        let closed = if self.menu.open {
            self.menu.close(dom);
            true
        } else {
            false
        };
        (changed, closed)
    }

    pub fn measure_split_budget(
        &mut self,
        rows_height: Option<f64>,
        sessions_height: Option<f64>,
    ) -> Option<f64> {
        if self.collapsed || self.fold_animating {
            return self.split_budget;
        }
        let next = match (rows_height, sessions_height) {
            (Some(rows), Some(sessions)) => Some(rows + sessions),
            _ => None,
        };
        self.split_budget = next;
        next
    }

    pub fn measure_session_list(
        &mut self,
        sessions_collapsed: bool,
        rows: &[SessionListRowMeasure],
        list_viewport_top: f64,
        list_scroll_top: f64,
        padding_bottom: Option<f64>,
    ) {
        if sessions_collapsed {
            return;
        }
        let measured = measure_sessions_list_rows(rows, list_viewport_top, list_scroll_top);
        if let Some(height) = measured.first_row_height {
            self.session_row_height = Some(height);
        }
        self.sessions_row_span = measured.span_to_third_row;
        self.sessions_padding_y = padding_bottom.filter(|value| value.is_finite());
    }

    pub fn rows_min_height(&self) -> f64 {
        pinned_rows_min_height(Some(&self.first_row_heights))
    }

    pub fn sessions_keep(&self) -> f64 {
        sessions_list_min_height(
            self.sessions_row_span,
            self.sessions_padding_y,
            self.session_row_height,
        )
    }

    pub fn layout_cap(&self) -> f64 {
        pinned_rows_max_height(
            self.viewport_height,
            self.split_budget,
            Some(self.rows_min_height()),
            Some(self.sessions_keep()),
        )
    }

    pub fn clamp_rows_height(&self, height: f64) -> f64 {
        let min = self.rows_min_height();
        let max = if !self.gesture_active {
            self.layout_cap()
        } else {
            pinned_rows_resize_ceiling(
                self.layout_cap(),
                self.content_height,
                Some(min),
            )
        };
        let hi = max.max(min);
        height.max(min).min(hi)
    }

    pub fn reset_default_rows_height(&mut self) -> f64 {
        if self.user_adjusted {
            return self.rows_height;
        }
        let next = self.clamp_rows_height(pinned_rows_default_height(self.viewport_height));
        self.rows_height = next;
        next
    }

    pub fn begin_resize_gesture(&mut self, current_clamped_height: f64) {
        self.gesture_active = true;
        self.gesture_committed_height = Some(self.rows_height);
        self.gesture_start_adjusted = self.user_adjusted;
        self.gesture_start_height = Some(current_clamped_height);
        self.rows_height = current_clamped_height;
    }

    pub fn apply_rows_height_live(&mut self, height: f64) {
        self.live_rows_height = Some(height);
        if let Some(start) = self.gesture_start_height {
            if height != start {
                self.user_adjusted = true;
            }
        }
    }

    pub fn end_resize_gesture(&mut self) {
        self.gesture_active = false;
        if let Some(committed) = self.gesture_committed_height {
            if is_noop_gesture(self.gesture_start_height, self.live_rows_height) {
                self.rows_height = committed;
                self.user_adjusted = self.gesture_start_adjusted;
            } else if let Some(live) = self.live_rows_height {
                self.rows_height = live;
            }
        }
        self.gesture_committed_height = None;
        self.gesture_start_height = None;
        self.live_rows_height = None;
    }

    pub fn on_resize_keydown(
        &mut self,
        key: &str,
        shift_key: bool,
        element_scroll_height: Option<f64>,
        element_height: Option<f64>,
    ) -> Option<f64> {
        let step = pinned_resize_keyboard_step(key, shift_key)?;
        let min = self.rows_min_height();
        let ceiling = pinned_rows_resize_ceiling(
            self.layout_cap(),
            element_scroll_height.or(self.content_height),
            Some(min),
        );
        let base = element_height
            .map(|height| self.clamp_rows_height(height))
            .unwrap_or(self.rows_height);
        let target = pinned_rows_keyboard_target(base, step, ceiling, min);
        if target == base {
            return None;
        }
        self.user_adjusted = true;
        self.rows_height = target;
        Some(target)
    }

    pub fn separator_position(&self) -> f64 {
        pinned_separator_position(
            self.live_rows_height,
            self.rows_height,
            self.content_height,
        )
    }

    pub fn set_rows_height(&mut self, height: f64) -> f64 {
        let next = self.clamp_rows_height(height);
        self.rows_height = next;
        next
    }

    pub fn update_rows_scroll_state(
        &mut self,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
        first_two_heights: &[Option<f64>],
    ) -> bool {
        self.content_height = Some(scroll_height);
        let next = vec![
            first_two_heights.first().copied().flatten(),
            first_two_heights.get(1).copied().flatten(),
        ];
        let changed = self.first_row_heights != next;
        if changed {
            self.first_row_heights = next;
        }
        self.rows_scrolled = scroll_top > 0.0;
        self.rows_can_scroll_down = scroll_top + client_height < scroll_height - 1.0;
        self.rows_thumb = overlay_scrollbar_thumb(scroll_top, scroll_height, client_height, 0.0, 24.0);
        changed
    }

    pub fn clear_rows_scroll_state(&mut self) {
        self.content_height = None;
        self.first_row_heights.clear();
        self.rows_scrolled = false;
        self.rows_can_scroll_down = false;
        self.rows_thumb = None;
    }

    pub fn resolved_entries(&self) -> Vec<Value> {
        if !self.props.entries.is_empty() {
            return self.props.entries.clone();
        }
        self.props
            .sessions
            .iter()
            .map(|session| {
                let id = session
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                json!({
                    "key": pinnedSessionKey(id),
                    "kind": "session",
                    "session": session,
                })
            })
            .collect()
    }

    pub fn prune_dragging_id(&mut self, session_ids: &[String]) {
        if let Some(ref drag) = self.dragging_id {
            if !session_ids.iter().any(|id| id == drag) {
                self.dragging_id = None;
            }
        }
    }

    pub fn on_drag_start(
        &mut self,
        id: &str,
        workspace_id: Option<&str>,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
    ) -> bool {
        if event.data_transfer.is_none() {
            return false;
        }
        self.dragging_id = Some(id.to_string());
        start_pinned_row_drag(id, workspace_id, event, &self.drag_refs, host);
        true
    }

    pub fn on_drag_end(&mut self) {
        self.dragging_id = None;
        end_pinned_row_drag(&self.drag_refs);
    }

    fn append_drag_events(&mut self, mut events: Vec<PinnedSessionListEvent>) {
        self.events.append(&mut events);
    }

    fn collect_drag_events<F>(
        &self,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
        run: F,
    ) -> Vec<PinnedSessionListEvent>
    where
        F: FnOnce(&mut PinnedListDrag<'_>),
    {
        let out = Rc::new(RefCell::new(Vec::new()));
        let list = entries.to_vec();
        let pinned = pinned_workspaces.clone();
        let out_reorder = out.clone();
        let out_session = out.clone();
        let out_workspace = out.clone();
        let mut drag = use_pinned_list_drag(
            self.drag_refs.clone(),
            PinnedListDragOptions {
                get_entries: Box::new(move || list.clone()),
                is_pinned_workspace: Box::new(move |id| pinned.contains(id)),
                on_reorder: Box::new(move |from, to, position| {
                    out_reorder
                        .borrow_mut()
                        .push(PinnedSessionListEvent::ReorderPinned {
                            from_key: from.to_string(),
                            to_key: to.to_string(),
                            position,
                        });
                }),
                on_drop_pin_session: Box::new(move |id, target| {
                    out_session.borrow_mut().push(PinnedSessionListEvent::DropPin {
                        id: id.to_string(),
                        target,
                    });
                }),
                on_drop_pin_workspace: Box::new(move |workspace_id, target| {
                    out_workspace
                        .borrow_mut()
                        .push(PinnedSessionListEvent::DropPinWorkspace {
                            workspace_id: workspace_id.to_string(),
                            target,
                        });
                }),
            },
        );
        run(&mut drag);
        drop(drag);
        let events = { let mut guard = out.borrow_mut(); guard.split_off(0) };
        events
    }

    pub fn on_entry_drag_over_emit(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_entry_drag_over(target_key, event, host);
        });
        let changed = !events.is_empty();
        self.append_drag_events(events);
        self.drag_refs.pinned_entry_drag_over().is_some() || changed
    }

    pub fn on_entry_drop_emit(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_entry_drop(target_key, event, host);
        });
        let changed = !events.is_empty();
        self.append_drag_events(events);
        changed
    }

    pub fn on_entry_drag_leave_emit(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let before = self.drag_refs.pinned_entry_drag_over();
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_entry_drag_leave(target_key, event, host);
        });
        self.append_drag_events(events);
        before != self.drag_refs.pinned_entry_drag_over()
    }

    pub fn on_container_drag_over_emit(
        &mut self,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let mut active = false;
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_container_drag_over(event, host);
            active = drag.drop_active;
        });
        self.append_drag_events(events);
        active
    }

    pub fn on_container_drop_emit(
        &mut self,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_container_drop(event, host);
        });
        let changed = !events.is_empty();
        self.append_drag_events(events);
        changed
    }

    pub fn on_container_drag_leave_emit(
        &mut self,
        event: &DragEvent,
        host: &impl SessionDragHost,
        entries: &[PinnedEntry],
        pinned_workspaces: &HashSet<String>,
    ) -> bool {
        let mut active = false;
        let events = self.collect_drag_events(entries, pinned_workspaces, |drag| {
            drag.on_container_drag_leave(event, host);
            active = drag.drop_active;
        });
        self.append_drag_events(events);
        active
    }

    pub fn emit_session_action(&mut self, action: &str, session_id: &str) {
        let id = session_id.to_string();
        let event = match action {
            "select" => PinnedSessionListEvent::SelectSession(id),
            "archive" => PinnedSessionListEvent::ArchiveSession(id),
            "delete" => PinnedSessionListEvent::DeleteSession(id),
            "fork" => PinnedSessionListEvent::ForkSession(id),
            "export" => PinnedSessionListEvent::ExportSession(id),
            "pin" => PinnedSessionListEvent::PinSession(id),
            "reload" => PinnedSessionListEvent::ReloadSession(id),
            "generate" => PinnedSessionListEvent::GenerateSessionTitle(id),
            _ => return,
        };
        self.events.push(event);
    }

    pub fn emit_rename_session(&mut self, id: &str, title: &str) {
        self.events.push(PinnedSessionListEvent::RenameSession {
            id: id.to_string(),
            title: title.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn manages_fold_display_mode_and_separator() {
        let mut s = PinnedSessionListState::default();
        assert!(s.set_collapsed(true));
        assert!(s.fold_animating);
        assert!(!s.set_collapsed(true));
        assert!(!s.finish_fold_animation());
        assert!(s.expand());
        assert!(s.finish_fold_animation());
        assert!(s.choose_display_mode(PinnedDisplayMode::Workspace));
        assert!(s.display_mode.show_pinned_workspace());
        assert!(!s.choose_display_mode(PinnedDisplayMode::Workspace));

        assert!(!pinned_section_is_resizable(2));
        assert!(pinned_section_is_resizable(3));
        assert_eq!(pinned_separator_position(Some(180.0), 200.0, Some(150.0)), 180.0);
        assert_eq!(pinned_separator_position(None, 200.0, Some(150.0)), 150.0);
        assert_eq!(pinned_separator_position(None, 200.0, None), 200.0);
    }

    #[core::prelude::v1::test]
    fn handles_resize_gesture_keyboard_step_and_drag_pruning() {
        let mut s = PinnedSessionListState::default();
        s.begin_resize_gesture(200.0);
        s.end_resize_gesture();
        assert!(!s.user_adjusted);
        assert_eq!(s.rows_height, 220.0);

        s.begin_resize_gesture(200.0);
        s.apply_rows_height_live(260.0);
        s.end_resize_gesture();
        assert!(s.user_adjusted);
        assert_eq!(s.rows_height, 260.0);

        assert_eq!(pinned_resize_keyboard_step("ArrowDown", false), Some(16.0));
        assert_eq!(pinned_resize_keyboard_step("ArrowUp", true), Some(-48.0));
        assert_eq!(pinned_resize_keyboard_step("Enter", false), None);
        assert_eq!(pinned_resize_keyboard_target(120.0, -50.0, 400.0, 100.0), 100.0);
        assert_eq!(pinned_resize_keyboard_target(380.0, 50.0, 400.0, 100.0), 400.0);

        s.dragging_id = Some("gone".into());
        s.prune_dragging_id(&["s1".into(), "s2".into()]);
        assert_eq!(s.dragging_id, None);
    }

    struct PinnedTestDom;
    impl AnchoredMenuDom for PinnedTestDom {
        fn menu_size(&self, _menu: Option<u64>, _additional: Option<u64>) -> (f64, f64) { (120.0, 80.0) }
        fn viewport(&self) -> (f64, f64) { (800.0, 600.0) }
        fn node_contains(&self, _container: u64, _node: u64) -> bool { false }
        fn add_document_mousedown(&mut self) {}
        fn remove_document_mousedown(&mut self) {}
        fn add_document_keydown(&mut self) {}
        fn remove_document_keydown(&mut self) {}
        fn add_window_resize(&mut self) {}
        fn remove_window_resize(&mut self) {}
        fn add_window_blur(&mut self) {}
        fn remove_window_blur(&mut self) {}
    }

    #[derive(Default)]
    struct PinnedMemStorage(std::collections::HashMap<String, String>);
    impl StringStorage for PinnedMemStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.remove(key);
            Ok(())
        }
    }

    #[core::prelude::v1::test]
    fn pinned_state_handles_fold_timing_menu_and_storage() {
        let mut s = PinnedSessionListState::default();
        let mut dom = PinnedTestDom;
        assert!(s.set_collapsed_at(true, 100.0));
        assert_eq!(s.fold_fallback_deadline, Some(320.0));
        assert!(!s.on_fold_fallback_due(319.0));
        assert!(!s.on_fold_fallback_due(320.0));
        assert!(!s.fold_animating);
        assert_eq!(s.fold_fallback_deadline, None);
        assert!(s.expand());
        assert!(s.on_fold_transition_end(true, "grid-template-rows"));
        assert!(!s.on_fold_transition_end(true, "opacity"));

        assert!(s.toggle_options_menu(&mut dom, 1, MenuRect::default()));
        assert!(s.menu.open);
        assert!(!s.toggle_options_menu(&mut dom, 1, MenuRect::default()));
        assert!(!s.menu.open);
        assert!(s.on_pinned_context_menu(&mut dom, false, 10.0, 20.0));
        assert!(s.menu.open);
        assert!(!s.on_pinned_context_menu(&mut dom, true, 10.0, 20.0));
        assert_eq!(s.choose_display_mode_with_dom(&mut dom, PinnedDisplayMode::Workspace), (true, true));
        assert!(!s.menu.open);

        let mut storage = PinnedMemStorage::default();
        s.collapsed = true;
        s.save_collapsed_to(&mut storage);
        s.save_display_mode_to(&mut storage);
        let mut props = Props::default();
        props.sessions = vec![json!({"id": "s1"}), json!({"id": "s2"})];
        props.workspaceRowCount = 2.0;
        let loaded = PinnedSessionListState::from_storage(&storage, props, Locale::En);
        assert!(loaded.collapsed);
        assert_eq!(loaded.display_mode, PinnedDisplayMode::Workspace);
        assert!(loaded.has_resize_cap());
        let entries = loaded.resolved_entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["key"], "session:s1");
    }

    #[core::prelude::v1::test]
    fn pinned_state_measures_layout_scroll_and_keyboard_resize() {
        let mut s = PinnedSessionListState::default();
        s.props.sessions = vec![json!({"id": "s1"}), json!({"id": "s2"})];
        s.props.workspaceRowCount = 2.0;
        let rows = vec![
            SessionListRowMeasure { visible: true, height: 30.0, viewport_bottom: 80.0 },
            SessionListRowMeasure { visible: false, height: 99.0, viewport_bottom: 0.0 },
            SessionListRowMeasure { visible: true, height: 20.0, viewport_bottom: 100.0 },
            SessionListRowMeasure { visible: true, height: 20.0, viewport_bottom: 120.0 },
        ];
        s.measure_session_list(false, &rows, 50.0, 10.0, Some(8.0));
        assert_eq!(s.session_row_height, Some(30.0));
        assert_eq!(s.sessions_row_span, Some(80.0));
        assert_eq!(s.sessions_padding_y, Some(8.0));
        assert_eq!(s.sessions_keep(), 88.0);

        assert_eq!(s.measure_split_budget(Some(200.0), Some(300.0)), Some(500.0));
        s.on_window_resize(800.0);
        assert_eq!(s.rows_min_height(), 100.0);
        let cap = s.layout_cap();
        assert_eq!(cap, 412.0);
        assert_eq!(s.reset_default_rows_height(), 320.0);
        assert_eq!(s.set_rows_height(9999.0), cap);
        assert_eq!(s.reset_default_rows_height(), 320.0);
        s.set_rows_height(300.0);
        s.user_adjusted = true;
        assert_eq!(s.reset_default_rows_height(), 300.0);
        s.user_adjusted = false;
        assert_eq!(s.reset_default_rows_height(), 320.0);

        let target = s.on_resize_keydown("ArrowDown", true, Some(600.0), Some(320.0)).unwrap();
        assert_eq!(target, 368.0);
        assert!(s.user_adjusted);
        assert_eq!(s.on_resize_keydown("Enter", false, None, None), None);

        s.update_rows_scroll_state(50.0, 200.0, 600.0, &[Some(30.0), Some(25.0)]);
        assert_eq!(s.content_height, Some(600.0));
        assert_eq!(s.first_row_heights, vec![Some(30.0), Some(25.0)]);
        assert!(s.rows_scrolled);
        assert!(s.rows_can_scroll_down);
        assert!(s.rows_thumb.is_some());
        assert_eq!(s.separator_position(), 368.0);
        s.clear_rows_scroll_state();
        assert_eq!(s.content_height, None);
        assert!(!s.rows_scrolled);
        assert_eq!(s.separator_position(), 368.0);
    }

}

pub fn on_pinned_fold_transition_end(state: &mut PinnedSessionListState, property: &str) -> bool {
    if property != "grid-template-rows" {
        return false;
    }
    let _ = state.sessions_keep();
    true
}

pub fn on_sessions_transition_end(state: &mut PinnedSessionListState, property: &str) -> bool {
    if property != "grid-template-rows" && property != "height" {
        return false;
    }
    let _ = state.sessions_keep();
    true
}

pub fn schedule_measure_session_list(pending: &mut bool) -> bool {
    if *pending {
        return false;
    }
    *pending = true;
    true
}

pub fn schedule_rows_scroll_state(pending: &mut bool) -> bool {
    if *pending {
        return false;
    }
    *pending = true;
    true
}

pub fn on_rows_scroll(pending: &mut bool) -> bool {
    schedule_rows_scroll_state(pending)
}

pub fn on_resize_handle_pointer_down(
    state: &mut PinnedSessionListState,
    start_y: f64,
    current_y: f64,
    base_height: f64,
) -> f64 {
    state.user_adjusted = true;
    state.set_rows_height(base_height + (current_y - start_y))
}

pub fn sessions_list_el(has_el: bool, sessions_count: usize) -> bool {
    has_el && sessions_count > 0
}
