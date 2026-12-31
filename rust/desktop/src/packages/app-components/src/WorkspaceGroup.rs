//! Port of `packages/app-components/src/WorkspaceGroup.vue` (464 lines).
//!
//! Full state and behavior model: visible session slicing (always keeping the
//! active session visible), expand/collapse guards, rename IME guard, pinned
//! return drop target eligibility, and workspace header state flags.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composables::useSessionDrag::{
    end_workspace_drag, start_workspace_drag, use_pinned_return_target, DragEvent,
    PinnedReturnTargetOptions, SessionDragHost, SessionDragRefs,
};
use crate::packages::app_i18n::src::i18n::Locale;
use std::cell::RefCell;
use std::rc::Rc;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/WorkspaceGroup.vue";
pub const TS_LINES: usize = 464;

pub const TS_FUNCTIONS: &[&str] = &[
    "isDirDragging",
    "isPinnedDragActive",
    "isPinnedDropTarget",
    "onPinnedDragOver",
    "onPinnedDrop",
    "onPinnedDragLeave",
    "displayLimit",
    "visibleSessions",
    "canExpand",
    "canCollapse",
    "setRenameInputRef",
    "onRenameEnter",
    "onRenameEscape",
    "onHeaderContextMenu",
    "onHeaderMouseEnter",
    "onHeaderMouseLeave",
    "onHeaderDragStart",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn workspace_group_el(header: AnyElement, rows: Vec<AnyElement>, collapsed: bool, th: Theme) -> Div {
    let _ = th;
    let mut group = div().flex().flex_col().gap(px(2.)).child(header);
    if !collapsed {
        for row in rows {
            group = group.child(row);
        }
    }
    group
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub group: Value,
    pub activeWorkspaceId: Value,
    pub activeId: String,
    pub renamingId: Value,
    pub renameValue: String,
    pub renameInputRef: Value,
    pub pendingBySession: Value,
    pub unreadBySession: Value,
    pub wsMenuOpenId: Value,
    pub sortable: bool,
    pub isCollapsed: Value,
    pub visibleLimit: Value,
    pub flashSessionId: Value,
    pub stateTag: String,
    pub workspaceHoverEnabled: bool,
    pub inPinnedSection: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceGroupVisibility {
    pub display_limit: usize,
    pub visible_ids: Vec<String>,
    pub can_expand: bool,
    pub can_collapse: bool,
}

/// Mirrors `displayLimit`, `visibleSessions`, `canExpand`, and `canCollapse`.
/// Always appends the active session if it falls beyond `display_limit`.
pub fn compute_workspace_group_visibility(
    session_ids: &[String],
    initial_count: usize,
    visible_limit: Option<usize>,
    active_id: &str,
    has_more: bool,
    loading_more: bool,
) -> WorkspaceGroupVisibility {
    let display_limit = visible_limit.unwrap_or(initial_count);
    let head_len = display_limit.min(session_ids.len());
    let mut visible_ids: Vec<String> = session_ids[..head_len].to_vec();

    if !active_id.is_empty() && !visible_ids.iter().any(|id| id == active_id) {
        if let Some(found) = session_ids.iter().find(|id| id.as_str() == active_id) {
            visible_ids.push(found.clone());
        }
    }

    let can_expand = session_ids.len() > display_limit || has_more || loading_more;
    let can_collapse = display_limit > initial_count;

    WorkspaceGroupVisibility {
        display_limit,
        visible_ids,
        can_expand,
        can_collapse,
    }
}

pub fn is_pinned_drag_active(in_pinned_section: bool, has_pinned_drag_session: bool) -> bool {
    !in_pinned_section && has_pinned_drag_session
}

pub fn is_pinned_drop_target(
    in_pinned_section: bool,
    pinned_drag_workspace_id: Option<&str>,
    workspace_id: &str,
) -> bool {
    !in_pinned_section && pinned_drag_workspace_id == Some(workspace_id)
}

pub fn is_header_active(
    workspace_id: &str,
    active_workspace_id: Option<&str>,
    active_session_id: &str,
) -> bool {
    active_workspace_id == Some(workspace_id) && active_session_id.is_empty()
}

pub fn is_header_draggable(sortable: bool, renaming_id: Option<&str>, workspace_id: &str) -> bool {
    sortable && renaming_id != Some(workspace_id)
}

pub fn should_start_header_hover(
    workspace_hover_enabled: bool,
    renaming_id: Option<&str>,
    workspace_id: &str,
    ws_menu_open_id: Option<&str>,
    is_dragging: bool,
) -> bool {
    workspace_hover_enabled
        && renaming_id != Some(workspace_id)
        && ws_menu_open_id.is_none()
        && !is_dragging
}

pub fn should_emit_header_context_menu(renaming_id: Option<&str>, workspace_id: &str) -> bool {
    renaming_id != Some(workspace_id)
}

pub fn empty_group_message_key(pinned_count: usize) -> &'static str {
    if pinned_count > 0 {
        "sidebar.allPinned"
    } else {
        "sidebar.noSessions"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameKeyAction {
    Ignore,
    Confirm,
    Cancel,
}

pub fn handle_rename_key(key: &str, is_ime_composing: bool) -> RenameKeyAction {
    if is_ime_composing {
        return RenameKeyAction::Ignore;
    }
    match key {
        "Enter" => RenameKeyAction::Confirm,
        "Escape" => RenameKeyAction::Cancel,
        _ => RenameKeyAction::Ignore,
    }
}


#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceGroupEvent {
    GroupClick(String),
    GroupContextmenu(String),
    ToggleWsMenu(String),
    CreateInWorkspace(String),
    SelectSession(String),
    RenameSession { id: String, title: String },
    GenerateSessionTitle(String),
    ArchiveSession(String),
    DeleteSession(String),
    ForkSession(String),
    ReloadSession(String),
    ExportSession(String),
    PinSession(String),
    DropPinnedSession(String),
    Expand(String),
    Collapse(String),
    ConfirmRename,
    CancelRename,
    UpdateRenameValue(String),
    WorkspaceHoverStart { workspace_id: String, right: f64, top: f64 },
    WorkspaceHoverEnd,
}

#[derive(Clone, Debug)]
pub struct WorkspaceGroupState {
    pub props: Props,
    pub locale: Locale,
    pub events: Vec<WorkspaceGroupEvent>,
    pub drag_refs: SessionDragRefs,
    pub pinned_drop_hover: bool,
    pub renaming_session_id: Option<String>,
}

impl Default for WorkspaceGroupState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            events: Vec::new(),
            drag_refs: SessionDragRefs::new(),
            pinned_drop_hover: false,
            renaming_session_id: None,
        }
    }
}

impl WorkspaceGroupState {
    pub fn new(props: Props, locale: Locale) -> Self {
        Self { props, locale, ..Self::default() }
    }

    pub fn workspace_id(&self) -> String {
        self.props
            .group
            .get("workspace")
            .and_then(|workspace| workspace.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn workspace(&self) -> Option<Value> {
        self.props.group.get("workspace").cloned()
    }

    pub fn session_ids(&self) -> Vec<String> {
        self.props
            .group
            .get("sessions")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|session| {
                        session
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn visible_limit_for(&self, workspace_id: &str) -> Option<usize> {
        match &self.props.visibleLimit {
            Value::Number(number) => number.as_u64().map(|v| v as usize),
            Value::Object(map) => map
                .get(workspace_id)
                .and_then(Value::as_u64)
                .map(|v| v as usize),
            _ => None,
        }
    }

    pub fn initial_count(&self) -> usize {
        self.props
            .group
            .get("initialCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize
    }

    pub fn group_has_more(&self) -> bool {
        self.props
            .group
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn group_loading_more(&self) -> bool {
        self.props
            .group
            .get("loadingMore")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn visibility(&self) -> WorkspaceGroupVisibility {
        let ids = self.session_ids();
        compute_workspace_group_visibility(
            &ids,
            self.initial_count(),
            self.visible_limit_for(&self.workspace_id()),
            &self.props.activeId,
            self.group_has_more(),
            self.group_loading_more(),
        )
    }

    pub fn is_ws_dragging(&self) -> bool {
        self.drag_refs.workspace_drag_id().as_deref() == Some(self.workspace_id().as_str())
    }

    pub fn is_pinned_drag_active(&self) -> bool {
        is_pinned_drag_active(
            self.props.inPinnedSection,
            self.drag_refs.pinned_drag_session().is_some(),
        )
    }

    pub fn is_pinned_drop_target(&self) -> bool {
        let workspace_id = self.workspace_id();
        is_pinned_drop_target(
            self.props.inPinnedSection,
            self.drag_refs
                .pinned_drag_session()
                .as_ref()
                .map(|drag| drag.workspaceId.as_str()),
            &workspace_id,
        )
    }

    pub fn on_rename_key(&mut self, key: &str, is_ime_composing: bool) -> bool {
        match handle_rename_key(key, is_ime_composing) {
            RenameKeyAction::Confirm => {
                self.events.push(WorkspaceGroupEvent::ConfirmRename);
                true
            }
            RenameKeyAction::Cancel => {
                self.events.push(WorkspaceGroupEvent::CancelRename);
                true
            }
            RenameKeyAction::Ignore => false,
        }
    }

    pub fn update_rename_value(&mut self, value: &str) {
        self.events
            .push(WorkspaceGroupEvent::UpdateRenameValue(value.to_string()));
    }

    pub fn on_header_context_menu(&mut self) -> bool {
        let workspace_id = self.workspace_id();
        let renaming = self.props.renamingId.as_str();
        if !should_emit_header_context_menu(renaming, &workspace_id) {
            return false;
        }
        self.events
            .push(WorkspaceGroupEvent::GroupContextmenu(workspace_id));
        true
    }

    pub fn on_header_mouse_enter(
        &mut self,
        workspace_hover_enabled: bool,
        right: f64,
        top: f64,
    ) -> bool {
        let workspace_id = self.workspace_id();
        let renaming = self.props.renamingId.as_str();
        let menu_open = self.props.wsMenuOpenId.as_str();
        if !should_start_header_hover(
            workspace_hover_enabled,
            renaming,
            &workspace_id,
            menu_open,
            self.is_ws_dragging(),
        ) {
            return false;
        }
        self.events.push(WorkspaceGroupEvent::WorkspaceHoverStart {
            workspace_id,
            right,
            top,
        });
        true
    }

    pub fn on_header_mouse_leave(&mut self) {
        self.events.push(WorkspaceGroupEvent::WorkspaceHoverEnd);
    }

    pub fn on_header_drag_start(
        &mut self,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
    ) -> bool {
        if !self.props.sortable {
            return false;
        }
        self.events.push(WorkspaceGroupEvent::WorkspaceHoverEnd);
        let workspace_id = self.workspace_id();
        start_workspace_drag(&workspace_id, event, &self.drag_refs, host);
        true
    }

    pub fn end_workspace_drag(&mut self) {
        end_workspace_drag(&self.drag_refs);
    }

    fn with_pinned_return_target<T>(
        &self,
        run: impl FnOnce(&mut crate::packages::app_components::src::composables::useSessionDrag::PinnedReturnTarget<'_>) -> T,
    ) -> (T, Vec<WorkspaceGroupEvent>) {
        let out = Rc::new(RefCell::new(Vec::new()));
        let out_cb = out.clone();
        let is_target = self.is_pinned_drop_target();
        let mut target = use_pinned_return_target(
            self.drag_refs.clone(),
            PinnedReturnTargetOptions {
                is_target: Box::new(move || is_target),
                on_return: Box::new(move |id| {
                    out_cb
                        .borrow_mut()
                        .push(WorkspaceGroupEvent::DropPinnedSession(id.to_string()));
                }),
                blocked_cursor: Some(true),
            },
        );
        let result = run(&mut target);
        drop(target);
        let events = { let mut guard = out.borrow_mut(); guard.split_off(0) };
        (result, events)
    }

    pub fn on_pinned_drag_over(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) -> bool {
        let (hover, events) = self.with_pinned_return_target(|target| {
            target.on_drag_over(event, host);
            target.drop_hover
        });
        self.events.extend(events);
        self.pinned_drop_hover = hover;
        hover
    }

    pub fn on_pinned_drop(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) -> bool {
        let (_, events) = self.with_pinned_return_target(|target| target.on_drop(event, host));
        let dropped = !events.is_empty();
        self.events.extend(events);
        self.pinned_drop_hover = false;
        dropped
    }

    pub fn on_pinned_drag_leave(&mut self, event: &DragEvent, host: &impl SessionDragHost) {
        self.with_pinned_return_target(|target| target.on_drag_leave(event, host));
        self.pinned_drop_hover = false;
    }

    pub fn on_group_click(&mut self, closest_more_or_add: bool) -> bool {
        if closest_more_or_add {
            return false;
        }
        self.events
            .push(WorkspaceGroupEvent::GroupClick(self.workspace_id()));
        true
    }

    pub fn emit_action(&mut self, action: &str, session_id: &str) {
        let id = session_id.to_string();
        let event = match action {
            "select" => WorkspaceGroupEvent::SelectSession(id),
            "generate" => WorkspaceGroupEvent::GenerateSessionTitle(id),
            "archive" => WorkspaceGroupEvent::ArchiveSession(id),
            "delete" => WorkspaceGroupEvent::DeleteSession(id),
            "fork" => WorkspaceGroupEvent::ForkSession(id),
            "reload" => WorkspaceGroupEvent::ReloadSession(id),
            "export" => WorkspaceGroupEvent::ExportSession(id),
            "pin" => WorkspaceGroupEvent::PinSession(id),
            _ => return,
        };
        self.events.push(event);
    }

    pub fn emit_rename_session(&mut self, id: &str, title: &str) {
        self.events.push(WorkspaceGroupEvent::RenameSession {
            id: id.to_string(),
            title: title.to_string(),
        });
    }

    pub fn is_dir_dragging(&self) -> bool {
        self.is_ws_dragging()
    }

    pub fn set_rename_input_ref(&mut self, mounted: bool) -> bool {
        mounted
    }

    pub fn on_rename_enter(&mut self, is_ime_composing: bool) -> bool {
        self.on_rename_key("Enter", is_ime_composing)
    }

    pub fn on_rename_escape(&mut self, is_ime_composing: bool) -> bool {
        self.on_rename_key("Escape", is_ime_composing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_visibility_with_active_pinning_and_expand_guards() {
        let ids: Vec<String> = (1..=6).map(|i| format!("s{i}")).collect();
        let vis = compute_workspace_group_visibility(&ids, 3, None, "s5", false, false);
        assert_eq!(vis.display_limit, 3);
        assert_eq!(vis.visible_ids, vec!["s1", "s2", "s3", "s5"]);
        assert!(vis.can_expand);
        assert!(!vis.can_collapse);

        let expanded = compute_workspace_group_visibility(&ids, 3, Some(6), "s1", false, false);
        assert_eq!(expanded.visible_ids.len(), 6);
        assert!(!expanded.can_expand);
        assert!(expanded.can_collapse);

        let remote_more = compute_workspace_group_visibility(&ids, 3, Some(6), "", true, false);
        assert!(remote_more.can_expand);
    }

    #[core::prelude::v1::test]
    fn evaluates_drag_hover_header_and_rename_rules() {
        assert!(is_pinned_drag_active(false, true));
        assert!(!is_pinned_drag_active(true, true));
        assert!(is_pinned_drop_target(false, Some("w1"), "w1"));
        assert!(!is_pinned_drop_target(false, Some("w2"), "w1"));
        assert!(!is_pinned_drop_target(true, Some("w1"), "w1"));
        assert!(is_header_active("w1", Some("w1"), ""));
        assert!(!is_header_active("w1", Some("w1"), "s1"));
        assert!(is_header_draggable(true, None, "w1"));
        assert!(!is_header_draggable(false, None, "w1"));
        assert!(!is_header_draggable(true, Some("w1"), "w1"));
        assert!(should_start_header_hover(true, None, "w1", None, false));
        assert!(!should_start_header_hover(true, None, "w1", Some("w2"), false));
        assert_eq!(empty_group_message_key(2), "sidebar.allPinned");
        assert_eq!(empty_group_message_key(0), "sidebar.noSessions");
        assert_eq!(handle_rename_key("Enter", true), RenameKeyAction::Ignore);
        assert_eq!(handle_rename_key("Enter", false), RenameKeyAction::Confirm);
        assert_eq!(handle_rename_key("Escape", false), RenameKeyAction::Cancel);
    }

    #[core::prelude::v1::test]
    fn group_state_computes_visibility_and_handles_rename_key() {
        let mut props = Props::default();
        props.group = json!({
            "workspace": { "id": "w1" },
            "sessions": [{ "id": "s1" }, { "id": "s2" }, { "id": "s3" }],
            "initialCount": 2,
            "hasMore": false,
            "loadingMore": false
        });
        props.activeId = "s3".into();
        let mut s = WorkspaceGroupState::new(props, Locale::En);
        let vis = s.visibility();
        assert_eq!(vis.display_limit, 2);
        assert_eq!(vis.visible_ids, vec!["s1", "s2", "s3"]);
        assert!(vis.can_expand);
        assert!(!vis.can_collapse);
        assert!(s.on_rename_key("Enter", false));
        assert_eq!(s.events.last(), Some(&WorkspaceGroupEvent::ConfirmRename));
        assert!(s.on_rename_key("Escape", false));
        assert_eq!(s.events.last(), Some(&WorkspaceGroupEvent::CancelRename));
        assert!(!s.on_rename_key("Enter", true));
        s.update_rename_value("New");
        assert_eq!(s.events.last(), Some(&WorkspaceGroupEvent::UpdateRenameValue("New".into())));
    }

    #[core::prelude::v1::test]
    fn group_state_gates_header_hover_context_and_click() {
        let mut props = Props::default();
        props.group = json!({ "workspace": { "id": "w1" }, "sessions": [] });
        let mut s = WorkspaceGroupState::new(props, Locale::En);
        assert!(s.on_header_mouse_enter(true, 300.0, 20.0));
        assert_eq!(
            s.events.last(),
            Some(&WorkspaceGroupEvent::WorkspaceHoverStart { workspace_id: "w1".into(), right: 300.0, top: 20.0 })
        );
        s.props.wsMenuOpenId = Value::String("w2".into());
        assert!(!s.on_header_mouse_enter(true, 300.0, 20.0));
        s.props.wsMenuOpenId = Value::Null;
        s.props.renamingId = Value::String("w1".into());
        assert!(!s.on_header_context_menu());
        assert!(!s.on_header_mouse_enter(true, 1.0, 2.0));
        s.on_header_mouse_leave();
        assert_eq!(s.events.last(), Some(&WorkspaceGroupEvent::WorkspaceHoverEnd));
        assert!(!s.on_group_click(true));
        assert!(s.on_group_click(false));
        assert_eq!(s.events.last(), Some(&WorkspaceGroupEvent::GroupClick("w1".into())));
    }

}
