//! Port of `packages/app-components/src/SessionRow.vue` (1165 lines).
//!
//! Full state & interaction model: flat/compact-pinned layout flags, display
//! status derivation (question/approval/aborted/running/unread/settingUp),
//! title emoji split & marquee scroll calculation, context menu & emoji picker
//! positioning, rename & title-generation lifecycle, and copy feedback state.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom,
};
use crate::packages::app_components::src::sidebar::useSessionHoverCard::{
    SessionHoverCardController, SessionHoverTarget,
};
use crate::packages::app_core::src::lib::session_emoji::{apply_session_emoji, split_session_emoji};
use crate::packages::app_core::src::lib::session_route::sessionLink;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/SessionRow.vue";
pub const TS_LINES: usize = 1165;

pub const TS_FUNCTIONS: &[&str] = &[
    "onRowEnter",
    "onRowSelect",
    "onRowDragStart",
    "onDocClick",
    "clearMenuTimers",
    "openMenu",
    "closeMenu",
    "onTitleEnter",
    "positionPicker",
    "openPicker",
    "closePicker",
    "onPickerDocClick",
    "onPickerKeydown",
    "pointRect",
    "openPickerFromRow",
    "openPickerFromMenu",
    "applyEmoji",
    "startRename",
    "finishRename",
    "commitRename",
    "onRenameEnter",
    "onRenameEscape",
    "cancelRename",
    "onGlobalPointerDown",
    "onGenTitle",
    "onRowContextMenu",
    "positionMenuAtCursor",
    "copyFromMenu",
    "copyLabel",
    "forkRow",
    "reloadRow",
    "exportRow",
    "togglePinRow",
    "toggleUnreadRow",
    "startArchive",
    "startRestore",
    "startDelete",
    "openPullRequest",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CopyTarget", "type"),
];

pub const COPY_CLOSE_DELAY_MS: u64 = 1500;
pub const ROW_MENU_MARGIN_PX: f64 = 8.0;
pub const ROW_PICKER_GAP_PX: f64 = 4.0;
pub const TITLE_SCROLL_THRESHOLD_PX: f64 = 2.0;
pub const TITLE_SCROLL_EXTRA_PX: f64 = 8.0;
pub const TITLE_SCROLL_MS_PER_PX: f64 = 25.0;

pub type CopyTarget = String;
pub const COPY_TARGET_VALUES: &[&str] = &["id", "link"];

pub fn session_row_el(title: &str, active: bool, unread: bool, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .bg(if active { th.accent_soft } else { th.sidebar_bg })
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .when(unread, |d| d.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(th.accent)))
        .child(div().flex_1().min_w_0().truncate().text_color(if active { th.text_strong } else { th.text }).child(title.to_string()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub session: Value,
    pub active: bool,
    pub approvalCount: f64,
    pub questionCount: f64,
    pub unread: bool,
    pub stateTag: String,
    pub compactPinned: bool,
    pub showPinnedWorkspace: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowDisplayStatus {
    Idle,
    Unread,
    Running,
    AwaitingQuestion,
    AwaitingApproval,
    Aborted,
}

pub fn derive_row_display_status(
    renaming: bool,
    busy: bool,
    unread: bool,
    question_count: u64,
    approval_count: u64,
    pending_interaction: Option<&str>,
    last_turn_reason: Option<&str>,
) -> RowDisplayStatus {
    if renaming {
        return RowDisplayStatus::Idle;
    }
    if approval_count > 0 || pending_interaction == Some("approval") {
        return RowDisplayStatus::AwaitingApproval;
    }
    if question_count > 0 || pending_interaction == Some("question") {
        return RowDisplayStatus::AwaitingQuestion;
    }
    if busy {
        return RowDisplayStatus::Running;
    }
    if last_turn_reason == Some("failed") {
        return RowDisplayStatus::Aborted;
    }
    if unread {
        return RowDisplayStatus::Unread;
    }
    RowDisplayStatus::Idle
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRowDisplayFlags {
    pub is_flat: bool,
    pub pinned_workspace_label: Option<String>,
    pub show_pinned_sub_row: bool,
    pub compact_workspace_tooltip: Option<String>,
    pub sub_label: Option<String>,
    pub show_sub_row: bool,
    pub show_sub_icon: bool,
    pub show_compact_pr: bool,
    pub display_status: RowDisplayStatus,
    pub show_question_badge: bool,
    pub show_approval_badge: bool,
    pub show_aborted_badge: bool,
    pub show_busy_spinner: bool,
    pub show_unread_dot: bool,
    pub has_status: bool,
    pub has_badge: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_session_row_flags(
    compact_pinned: bool,
    show_pinned_workspace: bool,
    renaming: bool,
    workspace_name: Option<&str>,
    cwd_label: Option<&str>,
    host_id: Option<&str>,
    has_pull_request: bool,
    environment: Option<&str>,
    busy: bool,
    unread: bool,
    question_count: u64,
    approval_count: u64,
    pending_interaction: Option<&str>,
    last_turn_reason: Option<&str>,
) -> SessionRowDisplayFlags {
    let is_flat = !compact_pinned && cwd_label.is_some();
    let pinned_workspace_label = if compact_pinned {
        workspace_name
            .or(cwd_label)
            .filter(|s| !s.is_empty() && *s != "-")
            .map(str::to_string)
    } else {
        None
    };
    let show_pinned_sub_row = show_pinned_workspace && pinned_workspace_label.is_some();
    let compact_workspace_tooltip = if compact_pinned && !show_pinned_workspace && !renaming {
        pinned_workspace_label.clone()
    } else {
        None
    };
    let sub_label = if compact_pinned {
        pinned_workspace_label.clone()
    } else {
        workspace_name.or(cwd_label).map(str::to_string)
    };
    let show_sub_row = is_flat || show_pinned_sub_row;
    let show_sub_icon = !compact_pinned || host_id.is_some();
    let show_compact_pr = compact_pinned && !show_sub_row && !renaming && has_pull_request;

    let display_status = derive_row_display_status(
        renaming,
        busy,
        unread,
        question_count,
        approval_count,
        pending_interaction,
        last_turn_reason,
    );
    let show_question_badge = display_status == RowDisplayStatus::AwaitingQuestion;
    let show_approval_badge = display_status == RowDisplayStatus::AwaitingApproval;
    let show_aborted_badge = display_status == RowDisplayStatus::Aborted;
    let setting_up = !renaming && environment == Some("settingUp");
    let show_busy_spinner = display_status == RowDisplayStatus::Running
        || (setting_up && matches!(display_status, RowDisplayStatus::Idle | RowDisplayStatus::Unread));
    let show_unread_dot = display_status == RowDisplayStatus::Unread && !show_busy_spinner;
    let has_status = display_status != RowDisplayStatus::Idle || show_busy_spinner;
    let has_badge = show_question_badge || show_approval_badge || show_aborted_badge;

    SessionRowDisplayFlags {
        is_flat,
        pinned_workspace_label,
        show_pinned_sub_row,
        compact_workspace_tooltip,
        sub_label,
        show_sub_row,
        show_sub_icon,
        show_compact_pr,
        display_status,
        show_question_badge,
        show_approval_badge,
        show_aborted_badge,
        show_busy_spinner,
        show_unread_dot,
        has_status,
        has_badge,
    }
}

pub fn environment_label_key(environment: Option<&str>) -> &'static str {
    match environment {
        Some("invalid") => "worktreeSession.rowInvalid",
        Some("settingUp") => "worktreeSession.rowSettingUp",
        _ => "worktreeSession.rowWorktree",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleMarquee {
    pub scroll_distance_px: f64,
    pub duration_ms: u64,
}

pub fn compute_title_marquee(scroll_width: f64, client_width: f64, fade_px: f64) -> Option<TitleMarquee> {
    let over = scroll_width - client_width;
    if over <= TITLE_SCROLL_THRESHOLD_PX {
        return None;
    }
    let fade = if fade_px.is_finite() { fade_px } else { 0.0 };
    let distance = over + fade + TITLE_SCROLL_EXTRA_PX;
    Some(TitleMarquee {
        scroll_distance_px: -distance,
        duration_ms: (distance * TITLE_SCROLL_MS_PER_PX).round().max(0.0) as u64,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct FloatingPosition {
    pub top: i64,
    pub left: i64,
    pub transform_origin: String,
    pub pop_shift: &'static str,
}

/// Mirrors `positionMenuAtCursor`.
pub fn position_row_context_menu(
    client_x: f64,
    client_y: f64,
    menu_width: f64,
    menu_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> FloatingPosition {
    let mut top = client_y;
    let mut flipped_y = false;
    if top + menu_height > viewport_height - ROW_MENU_MARGIN_PX {
        top = (client_y - menu_height).max(ROW_MENU_MARGIN_PX);
        flipped_y = true;
    }
    let mut left = client_x;
    let mut flipped_x = false;
    if left + menu_width > viewport_width - ROW_MENU_MARGIN_PX {
        left = (client_x - menu_width).max(ROW_MENU_MARGIN_PX);
        flipped_x = true;
    }
    FloatingPosition {
        top: top.round() as i64,
        left: left.round() as i64,
        transform_origin: format!(
            "{} {}",
            if flipped_y { "bottom" } else { "top" },
            if flipped_x { "right" } else { "left" }
        ),
        pop_shift: if flipped_y { "2px" } else { "-2px" },
    }
}

/// Mirrors `positionPicker`.
#[allow(clippy::too_many_arguments)]
pub fn position_emoji_picker(
    anchor_left: f64,
    anchor_right: f64,
    anchor_top: f64,
    anchor_bottom: f64,
    panel_width: f64,
    panel_height: f64,
    viewport_width: f64,
    viewport_height: f64,
    align_left: bool,
    origin_x: Option<f64>,
) -> FloatingPosition {
    let mut top = anchor_bottom + ROW_PICKER_GAP_PX;
    let mut flipped = false;
    if top + panel_height > viewport_height - ROW_MENU_MARGIN_PX {
        top = (anchor_top - panel_height - ROW_PICKER_GAP_PX).max(ROW_MENU_MARGIN_PX);
        flipped = true;
    }
    let want_left = origin_x.unwrap_or(if align_left {
        anchor_left
    } else {
        anchor_right - panel_width
    });
    let max_left = (viewport_width - panel_width - ROW_MENU_MARGIN_PX).max(ROW_MENU_MARGIN_PX);
    let left = want_left.clamp(ROW_MENU_MARGIN_PX, max_left);
    let origin_x_part = match origin_x {
        Some(ox) => format!("{}px", (ox - left).clamp(0.0, panel_width).round() as i64),
        None => if align_left { "left" } else { "right" }.to_string(),
    };
    FloatingPosition {
        top: top.round() as i64,
        left: left.round() as i64,
        transform_origin: format!("{} {}", origin_x_part, if flipped { "bottom" } else { "top" }),
        pop_shift: if flipped { "2px" } else { "-2px" },
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionRowRenameState {
    pub renaming: bool,
    pub rename_value: String,
    pub generating_title: bool,
    pub before_gen_title: String,
    pub last_gen_filled_title: Option<String>,
}

impl SessionRowRenameState {
    pub fn start(&mut self, current_title: &str) {
        self.renaming = true;
        self.rename_value = current_title.to_string();
        self.generating_title = false;
    }

    pub fn begin_generate_title(&mut self) -> bool {
        if self.generating_title {
            return false;
        }
        self.generating_title = true;
        self.before_gen_title = self.rename_value.clone();
        self.last_gen_filled_title = None;
        self.rename_value.clear();
        true
    }

    pub fn finish_generate_title(&mut self, generated: Option<&str>) {
        self.generating_title = false;
        if !self.renaming {
            return;
        }
        self.rename_value = generated
            .map(str::to_string)
            .unwrap_or_else(|| self.before_gen_title.clone());
        self.last_gen_filled_title = generated.map(str::to_string);
    }

    pub fn commit(&mut self, current_title: &str) -> Option<String> {
        if !self.renaming || self.generating_title {
            return None;
        }
        let next = self.rename_value.trim().to_string();
        self.renaming = false;
        if !next.is_empty()
            && self.last_gen_filled_title.as_deref() != Some(next.as_str())
            && next != current_title
        {
            Some(next)
        } else {
            None
        }
    }

    pub fn cancel(&mut self) {
        self.generating_title = false;
        self.renaming = false;
    }
}

pub fn copy_label<'a>(
    target: &str,
    copied: Option<&str>,
    copy_failed: Option<&str>,
    idle_label: &'a str,
    copied_label: &'a str,
    failed_label: &'a str,
) -> &'a str {
    if copy_failed == Some(target) {
        failed_label
    } else if copied == Some(target) {
        copied_label
    } else {
        idle_label
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerVia {
    Menu,
    Icon,
}

impl Default for PickerVia {
    fn default() -> Self {
        Self::Menu
    }
}

impl PickerVia {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Icon => "icon",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowMenuPosition {
    pub top: i64,
    pub left: i64,
    pub transform_origin: String,
    pub pop_shift: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionRowEvent {
    Select(String),
    Rename { id: String, title: String },
    GenerateTitle(String),
    RenameStateChange(bool),
    DragStart(String),
    Archive(String),
    Restore(String),
    Delete(String),
    Fork(String),
    Reload(String),
    Export(String),
    Pin(String),
    ToggleUnread { id: String, mark_unread: bool },
    Copy { target: String, text: String },
    Track { event: String, payload: Value },
    OpenUrl(String),
}

pub struct SessionRowState {
    pub props: Props,
    pub locale: Locale,
    pub events: Vec<SessionRowEvent>,
    pub hover_card: SessionHoverCardController,
    pub menu: AnchoredMenu,
    pub menu_open_timer: bool,
    pub menu_position: Option<RowMenuPosition>,
    pub copy_close_deadline: Option<f64>,
    pub picker_open: bool,
    pub picker_via: PickerVia,
    pub picker_anchor: Option<u64>,
    pub picker_style: Option<FloatingPosition>,
    pub picker_rect: Option<(f64, f64, f64, f64)>,
    pub picker_side_left: bool,
    pub picker_origin_x: Option<f64>,
    pub title_marquee: Option<TitleMarquee>,
    pub rename: SessionRowRenameState,
    pub last_rename_emitted: bool,
    pub focus_rename_requested: bool,
    pub copied: Option<String>,
    pub copy_failed: Option<String>,
    pub session_link_copyable: bool,
    pub dragging: bool,
}

impl SessionRowState {
    pub fn new(props: Props, locale: Locale) -> Self {
        Self {
            props,
            locale,
            events: Vec::new(),
            hover_card: SessionHoverCardController::new(0.0, true),
            menu: AnchoredMenu::new(),
            menu_open_timer: false,
            menu_position: None,
            copy_close_deadline: None,
            picker_open: false,
            picker_via: PickerVia::Menu,
            picker_anchor: None,
            picker_style: None,
            picker_rect: None,
            picker_side_left: true,
            picker_origin_x: None,
            title_marquee: None,
            rename: SessionRowRenameState::default(),
            last_rename_emitted: false,
            focus_rename_requested: false,
            copied: None,
            copy_failed: None,
            session_link_copyable: false,
            dragging: false,
        }
    }

    fn session_str(&self, key: &str) -> Option<&str> {
        self.props.session.get(key).and_then(Value::as_str)
    }

    fn session_bool(&self, key: &str) -> bool {
        self.props
            .session
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn session_id(&self) -> String {
        self.session_str("id").unwrap_or("").to_string()
    }

    pub fn session_title(&self) -> String {
        self.session_str("title").unwrap_or("").to_string()
    }

    pub fn has_host_id(&self) -> bool {
        self.props
            .session
            .get("hostId")
            .is_some_and(|value| !value.is_null())
    }

    pub fn flags(&self) -> SessionRowDisplayFlags {
        let has_pr = self
            .props
            .session
            .get("pullRequest")
            .is_some_and(|value| !value.is_null());
        compute_session_row_flags(
            self.props.compactPinned,
            self.props.showPinnedWorkspace,
            self.rename.renaming,
            self.session_str("workspaceName"),
            self.session_str("cwdLabel"),
            self.has_host_id().then_some("host"),
            has_pr,
            self.session_str("environment"),
            self.session_bool("busy"),
            self.props.unread,
            self.props.questionCount.max(0.0) as u64,
            self.props.approvalCount.max(0.0) as u64,
            self.session_str("pendingInteraction"),
            self.session_str("lastTurnReason"),
        )
    }

    pub fn environment_label(&self, flags: &SessionRowDisplayFlags) -> String {
        let environment = if self.rename.renaming {
            None
        } else {
            self.session_str("environment")
        };
        t(self.locale, environment_label_key(environment)).to_string()
    }

    pub fn emoji_split(&self) -> crate::packages::app_core::src::lib::session_emoji::SessionEmojiSplit {
        split_session_emoji(&self.session_title())
    }

    pub fn display_text(&self) -> String {
        let title = self.session_title();
        if title.trim().is_empty() {
            return t(self.locale, "sidebar.untitledSession").to_string();
        }
        let split = split_session_emoji(&title);
        match split.emoji {
            Some(emoji) if title.starts_with(&emoji) => {
                let drop_units = emoji.encode_utf16().count();
                let mut consumed = 0usize;
                let mut byte_index = 0usize;
                for (idx, ch) in title.char_indices() {
                    if consumed >= drop_units {
                        byte_index = idx;
                        break;
                    }
                    consumed += ch.len_utf16();
                    byte_index = idx + ch.len_utf8();
                }
                title[byte_index..].to_string()
            }
            _ => title,
        }
    }

    pub fn on_title_enter(&mut self, scroll_width: f64, client_width: f64, fade_px: f64) -> bool {
        self.title_marquee = compute_title_marquee(scroll_width, client_width, fade_px);
        self.title_marquee.is_some()
    }

    pub fn on_row_enter(
        &mut self,
        now_ms: f64,
        pointer_can_hover: bool,
        target: Box<dyn SessionHoverTarget>,
    ) -> bool {
        if self.rename.renaming || self.menu.open || self.picker_open {
            return false;
        }
        self.hover_card
            .set_now(now_ms);
        self.hover_card.set_pointer_can_hover(pointer_can_hover);
        self.hover_card.schedule_open(target);
        true
    }

    pub fn on_row_select(&mut self) {
        self.hover_card.close();
        self.events
            .push(SessionRowEvent::Select(self.session_id()));
    }

    pub fn on_row_drag_start(&mut self) {
        self.hover_card.close();
        self.dragging = true;
        self.events
            .push(SessionRowEvent::DragStart(self.session_id()));
    }

    pub fn clear_menu_timers(&mut self) {
        self.menu_open_timer = false;
        self.copy_close_deadline = None;
    }

    pub fn attach_menu_listeners_after_tick(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        if !self.menu_open_timer {
            return false;
        }
        self.menu_open_timer = false;
        if self.menu.open {
            dom.add_document_mousedown();
            dom.add_window_resize();
            return true;
        }
        false
    }

    pub fn on_doc_click(&mut self, inside_menu: bool, dom: &mut dyn AnchoredMenuDom) -> bool {
        if inside_menu {
            return false;
        }
        self.close_menu(dom)
    }

    pub fn open_menu(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        self.open_menu_with_dom(dom)
    }

    pub fn close_picker(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        self.close_picker_with_dom(dom)
    }

    pub fn position_picker(
        anchor_left: f64,
        anchor_right: f64,
        anchor_top: f64,
        anchor_bottom: f64,
        panel_width: f64,
        panel_height: f64,
        viewport_width: f64,
        viewport_height: f64,
        align_left: bool,
        origin_x: Option<f64>,
    ) -> FloatingPosition {
        position_emoji_picker(
            anchor_left,
            anchor_right,
            anchor_top,
            anchor_bottom,
            panel_width,
            panel_height,
            viewport_width,
            viewport_height,
            align_left,
            origin_x,
        )
    }

    pub fn position_menu_at_cursor(
        client_x: f64,
        client_y: f64,
        menu_width: f64,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> FloatingPosition {
        position_row_context_menu(client_x, client_y, menu_width, menu_height, viewport_width, viewport_height)
    }

    pub fn open_menu_with_dom(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        self.close_picker_with_dom(dom);
        self.hover_card.close();
        self.clear_menu_timers();
        if !self.menu.open {
            self.menu.open = true;
        }
        self.menu_open_timer = true;
        let _ = dom;
        true
    }

    pub fn close_menu(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let was_open = self.menu.open || self.menu_open_timer;
        self.menu.close(dom);
        self.clear_menu_timers();
        self.menu_position = None;
        was_open
    }

    pub fn on_window_resize(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let mut closed = self.close_menu(dom);
        if self.picker_open {
            closed |= self.close_picker_with_dom(dom);
        }
        closed
    }

    pub fn on_row_context_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        client_x: f64,
        client_y: f64,
        menu_width: f64,
        menu_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<RowMenuPosition> {
        if self.rename.renaming {
            return None;
        }
        if self.menu.open {
            self.close_menu(dom);
        }
        self.open_menu_with_dom(dom);
        let pos = position_row_context_menu(
            client_x,
            client_y,
            menu_width,
            menu_height,
            viewport_width,
            viewport_height,
        );
        let pos = RowMenuPosition {
            top: pos.top,
            left: pos.left,
            transform_origin: pos.transform_origin,
            pop_shift: pos.pop_shift,
        };
        self.menu_position = Some(pos.clone());
        Some(pos)
    }

    pub fn open_picker_position(
        &mut self,
        rect: (f64, f64, f64, f64),
        panel_width: f64,
        panel_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> FloatingPosition {
        let (left, top, right, bottom) = rect;
        let pos = position_emoji_picker(
            left,
            right,
            top,
            bottom,
            panel_width,
            panel_height,
            viewport_width,
            viewport_height,
            self.picker_side_left,
            self.picker_origin_x,
        );
        self.picker_style = Some(pos.clone());
        pos
    }

    pub fn open_picker(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        anchor: Option<u64>,
        rect: Option<(f64, f64, f64, f64)>,
        side_left: bool,
        origin_x: Option<f64>,
        panel_width: f64,
        panel_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<FloatingPosition> {
        let rect = rect?;
        if self.picker_open {
            self.close_picker_with_dom(dom);
            return None;
        }
        self.close_menu(dom);
        self.hover_card.close();
        self.picker_anchor = anchor;
        self.picker_open = true;
        self.picker_side_left = side_left;
        self.picker_origin_x = origin_x;
        self.picker_rect = Some(rect);
        Some(self.open_picker_position(
            rect,
            panel_width,
            panel_height,
            viewport_width,
            viewport_height,
        ))
    }

    pub fn open_picker_from_row(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        anchor: u64,
        client_x: f64,
        client_y: f64,
        panel_width: f64,
        panel_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<FloatingPosition> {
        self.picker_via = PickerVia::Icon;
        let rect = (client_x, client_y, 0.0, 0.0);
        let origin_x = (client_x != 0.0).then_some(client_x);
        self.open_picker(
            dom,
            Some(anchor),
            Some(rect),
            true,
            origin_x,
            panel_width,
            panel_height,
            viewport_width,
            viewport_height,
        )
    }

    pub fn open_picker_from_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        anchor: Option<u64>,
        client_x: f64,
        client_y: f64,
        fallback_rect: Option<(f64, f64, f64, f64)>,
        panel_width: f64,
        panel_height: f64,
        viewport_width: f64,
        viewport_height: f64,
    ) -> Option<FloatingPosition> {
        self.picker_via = PickerVia::Menu;
        let point = if client_x != 0.0 || client_y != 0.0 {
            Some((client_x, client_y, 0.0, 0.0))
        } else {
            None
        };
        let rect = point.or(fallback_rect)?;
        self.close_menu(dom);
        self.open_picker(
            dom,
            anchor,
            Some(rect),
            true,
            (client_x != 0.0).then_some(client_x),
            panel_width,
            panel_height,
            viewport_width,
            viewport_height,
        )
    }

    pub fn close_picker_with_dom(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let _ = dom;
        let was_open = self.picker_open;
        self.picker_open = false;
        self.picker_anchor = None;
        self.picker_style = None;
        self.picker_rect = None;
        was_open
    }

    pub fn on_picker_doc_click(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        inside_picker: bool,
        inside_anchor: bool,
    ) -> bool {
        if inside_picker || inside_anchor {
            return false;
        }
        self.close_picker_with_dom(dom)
    }

    pub fn on_picker_keydown(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        key: &str,
        is_ime_key: bool,
    ) -> bool {
        if key != "Escape" || is_ime_key {
            return false;
        }
        self.close_picker_with_dom(dom)
    }

    pub fn apply_emoji(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        emoji: Option<&str>,
        method_random: bool,
    ) -> Option<String> {
        self.close_picker_with_dom(dom);
        let current_emoji = self.emoji_split().emoji;
        if current_emoji.as_deref() == emoji {
            return None;
        }
        let title = self.session_title();
        let new_title = apply_session_emoji(&title, emoji);
        if new_title.is_empty() || new_title == title {
            return None;
        }
        let action = match emoji {
            None => "remove",
            Some(_) if method_random => "random",
            Some(_) => "set",
        };
        self.events.push(SessionRowEvent::Track {
            event: "session_emoji_changed".into(),
            payload: json!({ "action": action, "via": self.picker_via.as_str() }),
        });
        self.events.push(SessionRowEvent::Rename {
            id: self.session_id(),
            title: new_title.clone(),
        });
        Some(new_title)
    }

    fn set_renaming(&mut self, editing: bool) {
        self.rename.renaming = editing;
        if self.last_rename_emitted != editing {
            self.last_rename_emitted = editing;
            self.events
                .push(SessionRowEvent::RenameStateChange(editing));
        }
    }

    pub fn start_rename(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.close_picker_with_dom(dom);
        self.hover_card.close();
        self.rename.start(&self.session_title());
        self.focus_rename_requested = true;
        self.set_renaming(true);
    }

    pub fn finish_rename(&mut self, current_title: &str) -> Option<String> {
        if !self.rename.renaming {
            return None;
        }
        let next = self.rename.rename_value.trim().to_string();
        let last_gen = self.rename.last_gen_filled_title.as_deref();
        let emit = !next.is_empty() && last_gen != Some(next.as_str()) && next != current_title;
        self.set_renaming(false);
        if emit {
            self.events.push(SessionRowEvent::Rename {
                id: self.session_id(),
                title: next.clone(),
            });
            Some(next)
        } else {
            None
        }
    }

    pub fn commit_rename(&mut self, current_title: &str) -> Option<String> {
        if self.rename.generating_title {
            return None;
        }
        self.finish_rename(current_title)
    }

    pub fn on_rename_enter(&mut self, is_ime_key: bool, current_title: &str) -> Option<String> {
        if is_ime_key || self.rename.generating_title {
            return None;
        }
        self.finish_rename(current_title)
    }

    pub fn on_rename_escape(&mut self, is_ime_key: bool) {
        if is_ime_key {
            return;
        }
        self.cancel_rename();
    }

    pub fn cancel_rename(&mut self) {
        self.rename.generating_title = false;
        self.set_renaming(false);
    }

    pub fn on_global_pointer_down(
        &mut self,
        inside_wrap: bool,
        current_title: &str,
    ) -> Option<String> {
        if inside_wrap {
            return None;
        }
        if self.rename.generating_title {
            self.cancel_rename();
            return None;
        }
        self.finish_rename(current_title)
    }

    pub fn on_gen_title(&mut self) -> bool {
        if self.rename.generating_title {
            return false;
        }
        self.rename.generating_title = true;
        self.rename.before_gen_title = self.rename.rename_value.clone();
        self.rename.last_gen_filled_title = None;
        self.rename.rename_value.clear();
        self.events
            .push(SessionRowEvent::GenerateTitle(self.session_id()));
        true
    }

    pub fn complete_generated_title(&mut self, title: Option<&str>) -> bool {
        self.rename.generating_title = false;
        if !self.rename.renaming {
            return false;
        }
        self.rename.rename_value = title
            .map(str::to_string)
            .unwrap_or_else(|| self.rename.before_gen_title.clone());
        self.rename.last_gen_filled_title = title.map(str::to_string);
        self.focus_rename_requested = true;
        true
    }

    pub fn copy_from_menu(
        &mut self,
        target: &str,
        link_supported: bool,
        copied_ok: Option<bool>,
        now_ms: f64,
    ) -> Option<String> {
        let text = if target == "id" {
            self.session_id()
        } else if link_supported {
            sessionLink(&self.session_id())
        } else {
            String::new()
        };
        if text.is_empty() {
            return None;
        }
        self.events.push(SessionRowEvent::Copy {
            target: target.to_string(),
            text: text.clone(),
        });
        if let Some(ok) = copied_ok {
            self.finish_copy(target, ok, now_ms);
        }
        Some(text)
    }

    pub fn finish_copy(&mut self, target: &str, ok: bool, now_ms: f64) {
        self.copied = ok.then(|| target.to_string());
        self.copy_failed = (!ok).then(|| target.to_string());
        self.copy_close_deadline = Some(now_ms + COPY_CLOSE_DELAY_MS as f64);
    }

    pub fn copy_label(&self, target: &str, idle_label: &str) -> String {
        let failed = t(self.locale, "sidebar.copyFailed");
        if self.copy_failed.as_deref() == Some(target) {
            return failed.to_string();
        }
        if self.copied.as_deref() == Some(target) {
            return t(self.locale, "sidebar.copied").to_string();
        }
        idle_label.to_string()
    }

    pub fn tick(&mut self, dom: &mut dyn AnchoredMenuDom, now_ms: f64) -> bool {
        if self
            .copy_close_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.copy_close_deadline = None;
            self.copied = None;
            self.copy_failed = None;
            self.close_menu(dom);
            return true;
        }
        false
    }

    pub fn fork_row(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Fork(self.session_id()));
    }

    pub fn reload_row(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Reload(self.session_id()));
    }

    pub fn export_row(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Export(self.session_id()));
    }

    pub fn toggle_pin_row(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Pin(self.session_id()));
    }

    pub fn toggle_unread_row(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::ToggleUnread {
            id: self.session_id(),
            mark_unread: !self.props.unread,
        });
    }

    pub fn start_archive(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Archive(self.session_id()));
    }

    pub fn start_restore(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Restore(self.session_id()));
    }

    pub fn start_delete(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.close_menu(dom);
        self.events.push(SessionRowEvent::Delete(self.session_id()));
    }

    pub fn open_pull_request(&mut self, record_is_worktree: bool) {
        let url = self
            .props
            .session
            .get("pullRequest")
            .and_then(|value| value.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if record_is_worktree {
            self.events.push(SessionRowEvent::Track {
                event: "worktree_artifact_opened".into(),
                payload: json!({
                    "target": "pr",
                    "source": "session_row",
                    "outcome": if url.is_empty() { "error" } else { "ok" },
                }),
            });
        } else {
            self.events.push(SessionRowEvent::Track {
                event: "session_menu_action".into(),
                payload: json!({ "action": "openPr" }),
            });
        }
        if !url.is_empty() {
            self.events.push(SessionRowEvent::OpenUrl(url));
        }
    }

    pub fn on_unmount(&mut self, dom: &mut dyn AnchoredMenuDom) {
        self.clear_menu_timers();
        self.close_menu(dom);
        self.close_picker_with_dom(dom);
        self.hover_card.dispose();
    }

    pub fn point_rect(x: f64, y: f64) -> (f64, f64, f64, f64) {
        (x, y, 0.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_display_flags_and_status_badges() {
        let f = compute_session_row_flags(
            true,
            false,
            false,
            Some("Core"),
            Some("core"),
            None,
            true,
            Some("settingUp"),
            false,
            true,
            0,
            0,
            None,
            None,
        );
        assert!(!f.is_flat);
        assert_eq!(f.pinned_workspace_label.as_deref(), Some("Core"));
        assert!(!f.show_pinned_sub_row);
        assert_eq!(f.compact_workspace_tooltip.as_deref(), Some("Core"));
        assert!(f.show_compact_pr);
        assert!(f.show_busy_spinner);
        assert!(!f.show_unread_dot);
        assert!(f.has_status);

        let approval = compute_session_row_flags(
            false, false, false, None, Some("app"), None, false, None, false, false, 0, 1, None, None,
        );
        assert!(approval.is_flat);
        assert!(approval.show_approval_badge);
        assert!(approval.has_badge);
        assert_eq!(environment_label_key(Some("invalid")), "worktreeSession.rowInvalid");
    }

    #[core::prelude::v1::test]
    fn computes_marquee_positioning_rename_and_copy_state() {
        assert_eq!(compute_title_marquee(100.0, 99.0, 16.0), None);
        let m = compute_title_marquee(150.0, 100.0, 10.0).unwrap();
        assert_eq!(m.scroll_distance_px, -68.0);
        assert_eq!(m.duration_ms, 1700);

        let ctx = position_row_context_menu(780.0, 580.0, 180.0, 200.0, 800.0, 600.0);
        assert_eq!(ctx.top, 380);
        assert_eq!(ctx.left, 600);
        assert_eq!(ctx.transform_origin, "bottom right");

        let picker = position_emoji_picker(10.0, 30.0, 500.0, 520.0, 220.0, 200.0, 400.0, 600.0, true, Some(20.0));
        assert_eq!(picker.top, 296);
        assert!(picker.transform_origin.ends_with("bottom"));

        let mut rename = SessionRowRenameState::default();
        rename.start("Old");
        assert!(rename.begin_generate_title());
        assert_eq!(rename.commit("Old"), None);
        rename.finish_generate_title(Some("Generated"));
        assert_eq!(rename.commit("Old"), None);
        rename.start("Old");
        rename.rename_value = "  New Title  ".into();
        assert_eq!(rename.commit("Old").as_deref(), Some("New Title"));

        assert_eq!(copy_label("id", Some("id"), None, "Copy", "Copied", "Failed"), "Copied");
        assert_eq!(copy_label("link", Some("id"), Some("link"), "Copy", "Copied", "Failed"), "Failed");
    }

    struct RowTestDom;
    impl AnchoredMenuDom for RowTestDom {
        fn menu_size(&self, _menu: Option<u64>, _additional: Option<u64>) -> (f64, f64) { (180.0, 200.0) }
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

    struct RowHoverTarget;
    impl SessionHoverTarget for RowHoverTarget {
        fn is_connected(&self) -> bool { true }
        fn bounding_rect(&self) -> (f64, f64) { (100.0, 40.0) }
    }

    fn row_state() -> SessionRowState {
        let mut props = Props::default();
        props.session = json!({
            "id": "s1",
            "title": "🚀 Launch",
            "workspaceName": "Core",
            "cwdLabel": "core",
            "busy": false,
            "pullRequest": { "url": "https://pr/1" }
        });
        props.approvalCount = 1.0;
        props.questionCount = 1.0;
        props.unread = true;
        SessionRowState::new(props, Locale::En)
    }

    #[core::prelude::v1::test]
    fn row_state_tracks_badges_title_emoji_and_hover() {
        let mut s = row_state();
        let flags = s.flags();
        assert_eq!(flags.display_status, RowDisplayStatus::AwaitingApproval);
        assert!(flags.show_approval_badge);
        assert!(!flags.show_question_badge);
        assert!(!flags.show_unread_dot);
        assert!(flags.show_sub_row);
        assert_eq!(s.display_text(), " Launch");
        assert!(s.on_title_enter(200.0, 100.0, 10.0));
        assert_eq!(s.title_marquee.as_ref().unwrap().duration_ms, 2950);

        let mut dom = RowTestDom;
        assert!(s.on_row_enter(0.0, true, Box::new(RowHoverTarget)));
        assert!(s.hover_card.open_timer_active());
        s.hover_card.close();
        s.on_row_select();
        assert!(matches!(s.events.last(), Some(SessionRowEvent::Select(id)) if id == "s1"));
        assert_eq!(s.apply_emoji(&mut dom, Some("🐛"), false).as_deref(), Some("🐛 Launch"));
        assert_eq!(s.apply_emoji(&mut dom, Some("🚀"), false), None);
        assert!(s.events.iter().any(|e| matches!(e, SessionRowEvent::Track { event, .. } if event == "session_emoji_changed")));
    }

    #[core::prelude::v1::test]
    fn row_state_handles_menu_rename_generation_and_copy_feedback() {
        let mut s = row_state();
        let mut dom = RowTestDom;
        let pos = s
            .on_row_context_menu(&mut dom, 780.0, 580.0, 180.0, 200.0, 800.0, 600.0)
            .unwrap();
        assert_eq!((pos.top, pos.left), (380, 600));
        assert!(s.menu.open);
        assert!(s.open_menu_with_dom(&mut dom));
        assert!(s.attach_menu_listeners_after_tick(&mut dom));
        assert!(s.on_doc_click(false, &mut dom));
        assert!(!s.menu.open);

        s.start_rename(&mut dom);
        assert!(s.rename.renaming);
        assert!(s.focus_rename_requested);
        assert!(matches!(s.events.last(), Some(SessionRowEvent::RenameStateChange(true))));
        s.rename.rename_value = "  New Title  ".into();
        assert_eq!(s.finish_rename("🚀 Launch").as_deref(), Some("New Title"));
        assert!(!s.rename.renaming);
        assert!(s.events.iter().any(|e| matches!(e, SessionRowEvent::RenameStateChange(false))));
        assert!(matches!(s.events.last(), Some(SessionRowEvent::Rename { title, .. }) if title == "New Title"));

        s.start_rename(&mut dom);
        s.rename.rename_value = "Old".into();
        assert!(s.on_gen_title());
        assert!(!s.on_gen_title());
        assert_eq!(s.commit_rename("🚀 Launch"), None);
        assert!(s.complete_generated_title(Some("Generated")));
        assert_eq!(s.rename.rename_value, "Generated");
        s.rename.rename_value = "Manual".into();
        assert_eq!(s.commit_rename("🚀 Launch").as_deref(), Some("Manual"));

        let text = s.copy_from_menu("link", true, Some(true), 100.0).unwrap();
        assert_eq!(text, "kimi-code://sessions/s1");
        assert_eq!(s.copied.as_deref(), Some("link"));
        assert_eq!(s.copy_label("link", "Copy"), t(Locale::En, "sidebar.copied"));
        assert!(!s.tick(&mut dom, 1000.0));
        assert!(s.tick(&mut dom, 1601.0));
        assert_eq!(s.copied, None);
    }

    #[core::prelude::v1::test]
    fn row_state_opens_pull_request_with_tracking() {
        let mut s = row_state();
        s.open_pull_request(true);
        assert!(s.events.iter().any(|e| matches!(e, SessionRowEvent::Track { event, payload }
            if event == "worktree_artifact_opened" && payload["outcome"] == "ok")));
        assert_eq!(
            s.events.last(),
            Some(&SessionRowEvent::OpenUrl("https://pr/1".into()))
        );
    }

}
