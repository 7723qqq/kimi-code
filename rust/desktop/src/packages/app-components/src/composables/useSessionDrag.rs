//! Port of `packages/app-components/src/composables/useSessionDrag.ts` (310 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::pinned_sessions::{
    pinnedSessionKey, pinnedWorkspaceKey, PinnedInsertTarget, SESSION_ROW_DRAG_MIME,
    WORKSPACE_DRAG_MIME,
};
use crate::packages::app_core::src::lib::workspace_order::{moveInOrder, DropPosition};
use std::cell::RefCell;
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useSessionDrag.ts";
pub const TS_LINES: usize = 310;

pub const TS_FUNCTIONS: &[&str] = &["useSessionDrag", "startSessionRowDrag", "startPinnedRowDrag", "endPinnedRowDrag", "startWorkspaceDrag", "endWorkspaceDrag", "isSessionRowDrag", "isWorkspaceRowDrag", "usePinnedReturnTarget", "usePinnedListDrag", "useWorkspaceReorder"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PinnedDragSession", "interface"),
    ("useSessionDrag", "function"),
    ("startSessionRowDrag", "function"),
    ("startPinnedRowDrag", "function"),
    ("endPinnedRowDrag", "function"),
    ("startWorkspaceDrag", "function"),
    ("endWorkspaceDrag", "function"),
    ("isSessionRowDrag", "function"),
    ("isWorkspaceRowDrag", "function"),
    ("usePinnedReturnTarget", "function"),
    ("usePinnedListDrag", "function"),
    ("useWorkspaceReorder", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PinnedDragSession {
    pub id: String,
    pub workspaceId: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinnedEntryDragOver {
    pub key: String,
    pub position: DropPosition,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceDragOver {
    pub id: String,
    pub position: DropPosition,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

/// The `dataTransfer` view of one drag event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragTransfer {
    pub id: u64,
    pub types: Vec<String>,
}

impl DragTransfer {
    pub fn has_type(&self, mime: &str) -> bool {
        self.types.iter().any(|item| item == mime)
    }
}

/// The `DragEvent` fields these composables read; side effects go through
/// [`SessionDragHost`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragEvent {
    pub event: u64,
    pub data_transfer: Option<DragTransfer>,
    pub current_target: Option<u64>,
    pub related_target: Option<u64>,
    pub target: Option<u64>,
    pub client_y: f64,
}

impl DragEvent {
    pub fn has_transfer_type(&self, mime: &str) -> bool {
        self.data_transfer
            .as_ref()
            .map(|transfer| transfer.has_type(mime))
            .unwrap_or(false)
    }
}

/// DOM side effects of a `DragEvent` and its `DataTransfer`.
pub trait SessionDragHost {
    fn set_data(&mut self, transfer: u64, mime: &str, value: &str);
    fn get_data(&self, transfer: u64, mime: &str) -> String;
    fn set_effect_allowed(&mut self, transfer: u64, effect: &str);
    fn set_drop_effect(&mut self, transfer: u64, effect: &str);
    fn prevent_default(&mut self, event: u64);
    fn stop_propagation(&mut self, event: u64);
    fn contains(&self, container: u64, node: u64) -> bool;
    fn bounding_rect(&self, element: u64) -> DragRect;
    fn closest(&self, element: u64, selector: &str) -> Option<u64>;
}

#[derive(Default)]
pub struct DesktopSessionDragHost {
    pub data: std::collections::BTreeMap<(u64, String), String>,
}

impl SessionDragHost for DesktopSessionDragHost {
    fn set_data(&mut self, transfer: u64, mime: &str, value: &str) {
        self.data.insert((transfer, mime.to_string()), value.to_string());
    }
    fn get_data(&self, transfer: u64, mime: &str) -> String {
        self.data.get(&(transfer, mime.to_string())).cloned().unwrap_or_default()
    }
    fn set_effect_allowed(&mut self, _transfer: u64, _effect: &str) {}
    fn set_drop_effect(&mut self, _transfer: u64, _effect: &str) {}
    fn prevent_default(&mut self, _event: u64) {}
    fn stop_propagation(&mut self, _event: u64) {}
    fn contains(&self, _container: u64, _node: u64) -> bool { false }
    fn bounding_rect(&self, _element: u64) -> DragRect { DragRect::default() }
    fn closest(&self, _element: u64, _selector: &str) -> Option<u64> { None }
}

#[derive(Clone, Debug, Default)]
struct SessionDragState {
    pinned_drag_session: Option<PinnedDragSession>,
    pinned_entry_drag_key: Option<String>,
    pinned_entry_drag_over: Option<PinnedEntryDragOver>,
    workspace_drag_id: Option<String>,
    workspace_drag_over: Option<WorkspaceDragOver>,
}

/// Shared handle over the module-level refs of the TS composable: clone it to
/// share the same drag state between the composable instances.
#[derive(Clone, Debug, Default)]
pub struct SessionDragRefs {
    state: Rc<RefCell<SessionDragState>>,
}

impl SessionDragRefs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pinned_drag_session(&self) -> Option<PinnedDragSession> {
        self.state.borrow().pinned_drag_session.clone()
    }

    pub fn set_pinned_drag_session(&self, value: Option<PinnedDragSession>) {
        self.state.borrow_mut().pinned_drag_session = value;
    }

    pub fn pinned_entry_drag_key(&self) -> Option<String> {
        self.state.borrow().pinned_entry_drag_key.clone()
    }

    pub fn set_pinned_entry_drag_key(&self, value: Option<String>) {
        self.state.borrow_mut().pinned_entry_drag_key = value;
    }

    pub fn pinned_entry_drag_over(&self) -> Option<PinnedEntryDragOver> {
        self.state.borrow().pinned_entry_drag_over.clone()
    }

    pub fn set_pinned_entry_drag_over(&self, value: Option<PinnedEntryDragOver>) {
        self.state.borrow_mut().pinned_entry_drag_over = value;
    }

    pub fn workspace_drag_id(&self) -> Option<String> {
        self.state.borrow().workspace_drag_id.clone()
    }

    pub fn set_workspace_drag_id(&self, value: Option<String>) {
        self.state.borrow_mut().workspace_drag_id = value;
    }

    pub fn workspace_drag_over(&self) -> Option<WorkspaceDragOver> {
        self.state.borrow().workspace_drag_over.clone()
    }

    pub fn set_workspace_drag_over(&self, value: Option<WorkspaceDragOver>) {
        self.state.borrow_mut().workspace_drag_over = value;
    }
}

pub fn use_session_drag() -> SessionDragRefs {
    SessionDragRefs::new()
}

pub fn start_session_row_drag(id: &str, event: &DragEvent, host: &mut impl SessionDragHost) {
    let Some(transfer) = event.data_transfer.as_ref() else {
        return;
    };
    host.set_effect_allowed(transfer.id, "move");
    host.set_data(transfer.id, SESSION_ROW_DRAG_MIME, id);
    host.set_data(transfer.id, "text/plain", id);
}

pub fn start_pinned_row_drag(
    id: &str,
    workspace_id: Option<&str>,
    event: &DragEvent,
    refs: &SessionDragRefs,
    host: &mut impl SessionDragHost,
) {
    let Some(transfer) = event.data_transfer.as_ref() else {
        return;
    };
    host.set_effect_allowed(transfer.id, "move");
    host.set_data(transfer.id, "text/plain", id);
    refs.set_pinned_entry_drag_key(Some(pinnedSessionKey(id)));
    if let Some(workspace_id) = workspace_id {
        refs.set_pinned_drag_session(Some(PinnedDragSession {
            id: id.to_string(),
            workspaceId: workspace_id.to_string(),
        }));
    }
}

pub fn end_pinned_row_drag(refs: &SessionDragRefs) {
    refs.set_pinned_drag_session(None);
    refs.set_pinned_entry_drag_key(None);
    refs.set_pinned_entry_drag_over(None);
}

pub fn start_workspace_drag(
    id: &str,
    event: &DragEvent,
    refs: &SessionDragRefs,
    host: &mut impl SessionDragHost,
) {
    let Some(transfer) = event.data_transfer.as_ref() else {
        return;
    };
    host.set_effect_allowed(transfer.id, "move");
    host.set_data(transfer.id, WORKSPACE_DRAG_MIME, id);
    host.set_data(transfer.id, "text/plain", id);
    refs.set_workspace_drag_id(Some(id.to_string()));
}

pub fn end_workspace_drag(refs: &SessionDragRefs) {
    refs.set_workspace_drag_id(None);
    refs.set_workspace_drag_over(None);
    refs.set_pinned_entry_drag_over(None);
}

pub fn is_session_row_drag(event: &DragEvent) -> bool {
    event.has_transfer_type(SESSION_ROW_DRAG_MIME)
}

pub fn is_workspace_row_drag(event: &DragEvent, refs: &SessionDragRefs) -> bool {
    refs.workspace_drag_id().is_some() || event.has_transfer_type(WORKSPACE_DRAG_MIME)
}

/// `leavesContainer` keeps its TS name and behavior: true while the pointer is
/// still inside the current target. DOM `Node.contains(null)` is false, so an
/// absent related target never counts as leaving.
pub fn leaves_container(event: &DragEvent, host: &impl SessionDragHost) -> bool {
    let (Some(container), Some(node)) = (event.current_target, event.related_target) else {
        return false;
    };
    host.contains(container, node)
}

fn drop_position_of(event: &DragEvent, host: &impl SessionDragHost) -> DropPosition {
    let rect = match event.current_target {
        Some(current) => host.bounding_rect(current),
        None => DragRect::default(),
    };
    if event.client_y < rect.top + rect.height / 2.0 {
        DropPosition::Before
    } else {
        DropPosition::After
    }
}

pub struct PinnedReturnTargetOptions<'a> {
    pub is_target: Box<dyn Fn() -> bool + 'a>,
    pub on_return: Box<dyn FnMut(&str) + 'a>,
    pub blocked_cursor: Option<bool>,
}

pub struct PinnedReturnTarget<'a> {
    pub drop_hover: bool,
    refs: SessionDragRefs,
    options: PinnedReturnTargetOptions<'a>,
}

pub fn use_pinned_return_target<'a>(
    refs: SessionDragRefs,
    options: PinnedReturnTargetOptions<'a>,
) -> PinnedReturnTarget<'a> {
    PinnedReturnTarget {
        drop_hover: false,
        refs,
        options,
    }
}

impl<'a> PinnedReturnTarget<'a> {
    pub fn on_drag_over(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) {
        if self.refs.pinned_drag_session().is_none() {
            return;
        }
        if !(self.options.is_target)() {
            if self.options.blocked_cursor == Some(true) {
                if let Some(transfer) = event.data_transfer.as_ref() {
                    host.set_drop_effect(transfer.id, "none");
                }
            }
            return;
        }
        host.prevent_default(event.event);
        if let Some(transfer) = event.data_transfer.as_ref() {
            host.set_drop_effect(transfer.id, "move");
        }
        self.drop_hover = true;
    }

    pub fn on_drop(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) {
        let Some(drag) = self.refs.pinned_drag_session() else {
            return;
        };
        if !(self.options.is_target)() {
            return;
        }
        host.prevent_default(event.event);
        self.drop_hover = false;
        end_pinned_row_drag(&self.refs);
        (self.options.on_return)(&drag.id);
    }

    pub fn on_drag_leave(&mut self, event: &DragEvent, host: &impl SessionDragHost) {
        if leaves_container(event, host) {
            return;
        }
        self.drop_hover = false;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinnedEntry {
    pub key: String,
}

pub struct PinnedListDragOptions<'a> {
    pub get_entries: Box<dyn Fn() -> Vec<PinnedEntry> + 'a>,
    pub is_pinned_workspace: Box<dyn Fn(&str) -> bool + 'a>,
    pub on_reorder: Box<dyn FnMut(&str, &str, DropPosition) + 'a>,
    pub on_drop_pin_session: Box<dyn FnMut(&str, Option<PinnedInsertTarget>) + 'a>,
    pub on_drop_pin_workspace: Box<dyn FnMut(&str, Option<PinnedInsertTarget>) + 'a>,
}

pub struct PinnedListDrag<'a> {
    pub drop_active: bool,
    refs: SessionDragRefs,
    options: PinnedListDragOptions<'a>,
}

pub fn use_pinned_list_drag<'a>(
    refs: SessionDragRefs,
    options: PinnedListDragOptions<'a>,
) -> PinnedListDrag<'a> {
    PinnedListDrag {
        drop_active: false,
        refs,
        options,
    }
}

impl<'a> PinnedListDrag<'a> {
    pub fn entry_drag_over(&self) -> Option<PinnedEntryDragOver> {
        self.refs.pinned_entry_drag_over()
    }

    fn active_reorder_key(&self) -> Option<String> {
        if let Some(key) = self.refs.pinned_entry_drag_key() {
            return Some(key);
        }
        if let Some(workspace_id) = self.refs.workspace_drag_id() {
            if (self.options.is_pinned_workspace)(&workspace_id) {
                return Some(pinnedWorkspaceKey(&workspace_id));
            }
        }
        None
    }

    fn unpinned_workspace_drag(&self, event: &DragEvent) -> bool {
        if let Some(workspace_id) = self.refs.workspace_drag_id() {
            return !(self.options.is_pinned_workspace)(&workspace_id);
        }
        event.has_transfer_type(WORKSPACE_DRAG_MIME)
    }

    fn resolve_unpinned_workspace_id(
        &self,
        event: &DragEvent,
        host: &impl SessionDragHost,
    ) -> Option<String> {
        if let Some(active) = self.refs.workspace_drag_id() {
            return if (self.options.is_pinned_workspace)(&active) {
                None
            } else {
                Some(active)
            };
        }
        let from_transfer = match event.data_transfer.as_ref() {
            Some(transfer) => host.get_data(transfer.id, WORKSPACE_DRAG_MIME),
            None => String::new(),
        };
        if !from_transfer.is_empty() && !(self.options.is_pinned_workspace)(&from_transfer) {
            Some(from_transfer)
        } else {
            None
        }
    }

    pub fn on_entry_drag_over(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
    ) {
        if let Some(from_key) = self.active_reorder_key() {
            host.prevent_default(event.event);
            host.stop_propagation(event.event);
            if let Some(transfer) = event.data_transfer.as_ref() {
                host.set_drop_effect(transfer.id, "move");
            }
            self.drop_active = false;
            let over = if from_key == target_key {
                None
            } else {
                Some(PinnedEntryDragOver {
                    key: target_key.to_string(),
                    position: drop_position_of(event, &*host),
                })
            };
            self.refs.set_pinned_entry_drag_over(over);
            return;
        }
        if !is_session_row_drag(event) && !self.unpinned_workspace_drag(event) {
            return;
        }
        host.prevent_default(event.event);
        host.stop_propagation(event.event);
        if let Some(transfer) = event.data_transfer.as_ref() {
            host.set_drop_effect(transfer.id, "move");
        }
        self.drop_active = false;
        self.refs
            .set_pinned_entry_drag_over(Some(PinnedEntryDragOver {
                key: target_key.to_string(),
                position: drop_position_of(event, &*host),
            }));
    }

    pub fn on_entry_drop(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &mut impl SessionDragHost,
    ) {
        let position = match self.refs.pinned_entry_drag_over() {
            Some(over) if over.key == target_key => over.position,
            _ => drop_position_of(event, &*host),
        };
        if let Some(from_key) = self.active_reorder_key() {
            host.prevent_default(event.event);
            host.stop_propagation(event.event);
            self.refs.set_pinned_entry_drag_over(None);
            self.drop_active = false;
            end_pinned_row_drag(&self.refs);
            end_workspace_drag(&self.refs);
            if from_key != target_key {
                (self.options.on_reorder)(from_key.as_str(), target_key, position);
            }
            return;
        }
        if let Some(ws_id) = self.resolve_unpinned_workspace_id(event, &*host) {
            host.prevent_default(event.event);
            host.stop_propagation(event.event);
            self.refs.set_pinned_entry_drag_over(None);
            self.drop_active = false;
            end_workspace_drag(&self.refs);
            (self.options.on_drop_pin_workspace)(
                ws_id.as_str(),
                Some(PinnedInsertTarget {
                    key: target_key.to_string(),
                    position,
                }),
            );
            return;
        }
        let session_id = match event.data_transfer.as_ref() {
            Some(transfer) => host.get_data(transfer.id, SESSION_ROW_DRAG_MIME),
            None => String::new(),
        };
        if !session_id.is_empty() {
            host.prevent_default(event.event);
            host.stop_propagation(event.event);
            self.refs.set_pinned_entry_drag_over(None);
            self.drop_active = false;
            (self.options.on_drop_pin_session)(
                session_id.as_str(),
                Some(PinnedInsertTarget {
                    key: target_key.to_string(),
                    position,
                }),
            );
        }
    }

    pub fn on_entry_drag_leave(
        &mut self,
        target_key: &str,
        event: &DragEvent,
        host: &impl SessionDragHost,
    ) {
        if leaves_container(event, host) {
            return;
        }
        if self
            .refs
            .pinned_entry_drag_over()
            .map(|over| over.key == target_key)
            .unwrap_or(false)
        {
            self.refs.set_pinned_entry_drag_over(None);
        }
    }

    pub fn on_container_drag_over(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) {
        if self.active_reorder_key().is_some() {
            host.prevent_default(event.event);
            if let Some(transfer) = event.data_transfer.as_ref() {
                host.set_drop_effect(transfer.id, "move");
            }
            self.refs.set_pinned_entry_drag_over(None);
            self.drop_active = false;
            return;
        }
        if !is_session_row_drag(event) && !self.unpinned_workspace_drag(event) {
            return;
        }
        host.prevent_default(event.event);
        if let Some(transfer) = event.data_transfer.as_ref() {
            host.set_drop_effect(transfer.id, "move");
        }
        self.refs.set_pinned_entry_drag_over(None);
        self.drop_active = true;
    }

    pub fn on_container_drop(&mut self, event: &DragEvent, host: &mut impl SessionDragHost) {
        self.refs.set_pinned_entry_drag_over(None);
        self.drop_active = false;
        if let Some(from_key) = self.active_reorder_key() {
            host.prevent_default(event.event);
            let entries = (self.options.get_entries)();
            // TS `(event.target as Element | null)?.closest?.('.pinned-label') !== null`
            // is also true when the target is null (optional chaining yields
            // undefined, and `undefined !== null`).
            let in_header = match event.target {
                Some(target) => host.closest(target, ".pinned-label").is_some(),
                None => true,
            };
            let anchor_key = if in_header {
                entries.first().map(|entry| entry.key.clone())
            } else {
                entries.last().map(|entry| entry.key.clone())
            };
            let position = if in_header {
                DropPosition::Before
            } else {
                DropPosition::After
            };
            end_pinned_row_drag(&self.refs);
            end_workspace_drag(&self.refs);
            if let Some(anchor_key) = anchor_key {
                if !anchor_key.is_empty() && anchor_key != from_key {
                    (self.options.on_reorder)(from_key.as_str(), anchor_key.as_str(), position);
                }
            }
            return;
        }
        if let Some(ws_id) = self.resolve_unpinned_workspace_id(event, &*host) {
            host.prevent_default(event.event);
            end_workspace_drag(&self.refs);
            (self.options.on_drop_pin_workspace)(ws_id.as_str(), None);
            return;
        }
        let session_id = match event.data_transfer.as_ref() {
            Some(transfer) => host.get_data(transfer.id, SESSION_ROW_DRAG_MIME),
            None => String::new(),
        };
        if !session_id.is_empty() {
            host.prevent_default(event.event);
            (self.options.on_drop_pin_session)(session_id.as_str(), None);
        }
    }

    pub fn on_container_drag_leave(&mut self, event: &DragEvent, host: &impl SessionDragHost) {
        if leaves_container(event, host) {
            return;
        }
        self.drop_active = false;
        self.refs.set_pinned_entry_drag_over(None);
    }
}

pub struct WorkspaceReorderOptions<'a> {
    pub get_order: Box<dyn Fn() -> Vec<String> + 'a>,
    pub on_reorder: Box<dyn FnMut(Vec<String>) + 'a>,
    pub enabled: Option<Box<dyn Fn() -> bool + 'a>>,
}

pub struct WorkspaceReorder<'a> {
    refs: SessionDragRefs,
    options: WorkspaceReorderOptions<'a>,
}

pub fn use_workspace_reorder<'a>(
    refs: SessionDragRefs,
    options: WorkspaceReorderOptions<'a>,
) -> WorkspaceReorder<'a> {
    WorkspaceReorder { refs, options }
}

impl<'a> WorkspaceReorder<'a> {
    fn is_allowed(&self, from_id: Option<&str>) -> bool {
        if from_id.is_none() {
            return false;
        }
        match &self.options.enabled {
            Some(enabled) => enabled(),
            None => true,
        }
    }

    pub fn on_drag_over(
        &mut self,
        event: &DragEvent,
        target_id: &str,
        host: &mut impl SessionDragHost,
    ) {
        let from_id = self.refs.workspace_drag_id();
        if !self.is_allowed(from_id.as_deref()) || from_id.as_deref() == Some(target_id) {
            return;
        }
        host.prevent_default(event.event);
        if let Some(transfer) = event.data_transfer.as_ref() {
            host.set_drop_effect(transfer.id, "move");
        }
        let position = drop_position_of(event, &*host);
        self.refs.set_workspace_drag_over(Some(WorkspaceDragOver {
            id: target_id.to_string(),
            position,
        }));
    }

    pub fn on_drop(&mut self, target_id: &str) {
        let from_id = self.refs.workspace_drag_id();
        if !self.is_allowed(from_id.as_deref()) {
            self.refs.set_workspace_drag_over(None);
            self.refs.set_workspace_drag_id(None);
            return;
        }
        let from_id = from_id.unwrap_or_default();
        let position = match self.refs.workspace_drag_over() {
            Some(over) if over.id == target_id => over.position,
            _ => DropPosition::Before,
        };
        self.refs.set_workspace_drag_over(None);
        self.refs.set_workspace_drag_id(None);
        if from_id == target_id {
            return;
        }
        let next = moveInOrder(&(self.options.get_order)(), &from_id, target_id, position);
        (self.options.on_reorder)(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::pinned_sessions::{
        PinnedInsertTarget, SESSION_ROW_DRAG_MIME, WORKSPACE_DRAG_MIME,
    };
    use crate::packages::app_core::src::lib::workspace_order::DropPosition;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeHost {
        data: HashMap<(u64, String), String>,
        effect_allowed: HashMap<u64, String>,
        drop_effect: HashMap<u64, String>,
        prevented: Vec<u64>,
        stopped: Vec<u64>,
        contained: HashMap<u64, Vec<u64>>,
        rect: DragRect,
        closest_map: HashMap<u64, u64>,
    }

    impl SessionDragHost for FakeHost {
        fn set_data(&mut self, transfer: u64, mime: &str, value: &str) {
            self.data.insert((transfer, mime.to_string()), value.to_string());
        }
        fn get_data(&self, transfer: u64, mime: &str) -> String {
            self.data
                .get(&(transfer, mime.to_string()))
                .cloned()
                .unwrap_or_default()
        }
        fn set_effect_allowed(&mut self, transfer: u64, effect: &str) {
            self.effect_allowed.insert(transfer, effect.to_string());
        }
        fn set_drop_effect(&mut self, transfer: u64, effect: &str) {
            self.drop_effect.insert(transfer, effect.to_string());
        }
        fn prevent_default(&mut self, event: u64) {
            self.prevented.push(event);
        }
        fn stop_propagation(&mut self, event: u64) {
            self.stopped.push(event);
        }
        fn contains(&self, container: u64, node: u64) -> bool {
            self.contained
                .get(&container)
                .map(|nodes| nodes.contains(&node))
                .unwrap_or(false)
        }
        fn bounding_rect(&self, _element: u64) -> DragRect {
            self.rect
        }
        fn closest(&self, element: u64, selector: &str) -> Option<u64> {
            if selector == ".pinned-label" {
                self.closest_map.get(&element).copied()
            } else {
                None
            }
        }
    }

    fn fake_host() -> FakeHost {
        FakeHost {
            rect: DragRect {
                top: 10.0,
                height: 20.0,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn drag_event(event: u64, types: &[&str]) -> DragEvent {
        DragEvent {
            event,
            data_transfer: Some(DragTransfer {
                id: event,
                types: types.iter().map(|item| item.to_string()).collect(),
            }),
            current_target: Some(1),
            related_target: None,
            target: None,
            client_y: 0.0,
        }
    }

    fn with_y(mut event: DragEvent, client_y: f64) -> DragEvent {
        event.client_y = client_y;
        event
    }

    fn with_target(mut event: DragEvent, target: Option<u64>) -> DragEvent {
        event.target = target;
        event
    }

    fn with_related(mut event: DragEvent, related: Option<u64>) -> DragEvent {
        event.related_target = related;
        event
    }

    #[core::prelude::v1::test]
    fn starts_only_with_a_data_transfer() {
        let mut host = fake_host();
        let refs = use_session_drag();
        let event = DragEvent {
            event: 1,
            current_target: Some(1),
            ..Default::default()
        };
        start_session_row_drag("s1", &event, &mut host);
        start_pinned_row_drag("s2", Some("w1"), &event, &refs, &mut host);
        start_workspace_drag("w1", &event, &refs, &mut host);
        assert!(host.effect_allowed.is_empty());
        assert!(host.data.is_empty());
        assert!(refs.pinned_drag_session().is_none());
        assert!(refs.pinned_entry_drag_key().is_none());
        assert!(refs.workspace_drag_id().is_none());
    }

    #[core::prelude::v1::test]
    fn starts_and_ends_session_and_workspace_drags() {
        let mut host = fake_host();
        let refs = use_session_drag();
        let event = drag_event(1, &[]);

        start_session_row_drag("s1", &event, &mut host);
        assert_eq!(host.effect_allowed.get(&1).map(String::as_str), Some("move"));
        assert_eq!(host.get_data(1, SESSION_ROW_DRAG_MIME), "s1");
        assert_eq!(host.get_data(1, "text/plain"), "s1");

        start_pinned_row_drag("s2", Some("w1"), &event, &refs, &mut host);
        assert_eq!(
            refs.pinned_entry_drag_key().as_deref(),
            Some("session:s2")
        );
        assert_eq!(
            refs.pinned_drag_session(),
            Some(PinnedDragSession {
                id: "s2".to_string(),
                workspaceId: "w1".to_string(),
            })
        );
        start_pinned_row_drag("s3", None, &event, &refs, &mut host);
        assert_eq!(
            refs.pinned_entry_drag_key().as_deref(),
            Some("session:s3")
        );
        assert_eq!(
            refs.pinned_drag_session().map(|drag| drag.id),
            Some("s2".to_string())
        );

        refs.set_pinned_entry_drag_over(Some(PinnedEntryDragOver {
            key: "session:a".to_string(),
            position: DropPosition::Before,
        }));
        end_pinned_row_drag(&refs);
        assert!(refs.pinned_drag_session().is_none());
        assert!(refs.pinned_entry_drag_key().is_none());
        assert!(refs.pinned_entry_drag_over().is_none());

        start_workspace_drag("w9", &event, &refs, &mut host);
        assert_eq!(refs.workspace_drag_id().as_deref(), Some("w9"));
        assert_eq!(host.get_data(1, WORKSPACE_DRAG_MIME), "w9");
        refs.set_workspace_drag_over(Some(WorkspaceDragOver {
            id: "w1".to_string(),
            position: DropPosition::After,
        }));
        refs.set_pinned_entry_drag_over(Some(PinnedEntryDragOver {
            key: "session:a".to_string(),
            position: DropPosition::Before,
        }));
        end_workspace_drag(&refs);
        assert!(refs.workspace_drag_id().is_none());
        assert!(refs.workspace_drag_over().is_none());
        assert!(refs.pinned_entry_drag_over().is_none());
    }

    #[core::prelude::v1::test]
    fn classifies_row_drags() {
        let refs = use_session_drag();
        assert!(!is_session_row_drag(&DragEvent::default()));
        assert!(is_session_row_drag(&drag_event(1, &[SESSION_ROW_DRAG_MIME])));
        assert!(!is_session_row_drag(&drag_event(1, &["text/plain"])));
        assert!(!is_workspace_row_drag(&DragEvent::default(), &refs));
        assert!(is_workspace_row_drag(
            &drag_event(1, &[WORKSPACE_DRAG_MIME]),
            &refs
        ));
        assert!(!is_workspace_row_drag(
            &drag_event(1, &[SESSION_ROW_DRAG_MIME]),
            &refs
        ));
        refs.set_workspace_drag_id(Some("w1".to_string()));
        assert!(is_workspace_row_drag(&DragEvent::default(), &refs));
    }

    #[core::prelude::v1::test]
    fn return_target_hovers_and_returns_the_dragged_session() {
        let mut host = fake_host();
        let refs = use_session_drag();
        let returned = Rc::new(RefCell::new(Vec::new()));
        let mut target = use_pinned_return_target(
            refs.clone(),
            PinnedReturnTargetOptions {
                is_target: Box::new(|| true),
                on_return: {
                    let returned = returned.clone();
                    Box::new(move |id: &str| returned.borrow_mut().push(id.to_string()))
                },
                blocked_cursor: None,
            },
        );

        target.on_drag_over(&drag_event(9, &[]), &mut host);
        assert!(!target.drop_hover);
        assert!(host.prevented.is_empty());

        start_pinned_row_drag("s1", Some("w1"), &drag_event(1, &[]), &refs, &mut host);
        target.on_drag_over(&drag_event(2, &[]), &mut host);
        assert!(target.drop_hover);
        assert_eq!(host.prevented, vec![2]);
        assert_eq!(host.drop_effect.get(&2).map(String::as_str), Some("move"));
        target.on_drop(&drag_event(3, &[]), &mut host);
        assert_eq!(*returned.borrow(), vec!["s1".to_string()]);
        assert!(!target.drop_hover);
        assert!(refs.pinned_drag_session().is_none());
        assert_eq!(host.prevented, vec![2, 3]);
    }

    #[core::prelude::v1::test]
    fn return_target_blocked_cursor_and_leave() {
        let refs = use_session_drag();
        start_pinned_row_drag("s1", Some("w1"), &drag_event(1, &[]), &refs, &mut fake_host());
        let mut host = fake_host();
        let mut target = use_pinned_return_target(
            refs.clone(),
            PinnedReturnTargetOptions {
                is_target: Box::new(|| false),
                on_return: Box::new(|_: &str| {}),
                blocked_cursor: Some(true),
            },
        );
        target.on_drag_over(&drag_event(4, &[]), &mut host);
        assert_eq!(host.drop_effect.get(&4).map(String::as_str), Some("none"));
        assert!(host.prevented.is_empty());
        assert!(!target.drop_hover);
        target.on_drop(&drag_event(5, &[]), &mut host);
        assert!(host.prevented.is_empty());
        assert!(refs.pinned_drag_session().is_some());

        target.drop_hover = true;
        target.on_drag_leave(&with_related(drag_event(6, &[]), Some(9)), &host);
        assert!(!target.drop_hover);
        host.contained.insert(1, vec![2]);
        target.drop_hover = true;
        target.on_drag_leave(&with_related(drag_event(7, &[]), Some(2)), &host);
        assert!(target.drop_hover);
    }

    fn pinned_list_options<'a>(
        reorders: Rc<RefCell<Vec<(String, String, DropPosition)>>>,
        pinned_sessions: Rc<RefCell<Vec<(String, Option<PinnedInsertTarget>)>>>,
        pinned_workspaces: Rc<RefCell<Vec<(String, Option<PinnedInsertTarget>)>>>,
    ) -> PinnedListDragOptions<'a> {
        PinnedListDragOptions {
            get_entries: Box::new(|| {
                vec![
                    PinnedEntry {
                        key: "session:a".to_string(),
                    },
                    PinnedEntry {
                        key: "session:b".to_string(),
                    },
                    PinnedEntry {
                        key: "session:c".to_string(),
                    },
                ]
            }),
            is_pinned_workspace: Box::new(|id: &str| id == "pinned"),
            on_reorder: Box::new(move |from: &str, to: &str, position: DropPosition| {
                reorders
                    .borrow_mut()
                    .push((from.to_string(), to.to_string(), position))
            }),
            on_drop_pin_session: Box::new(move |id: &str, target: Option<PinnedInsertTarget>| {
                pinned_sessions.borrow_mut().push((id.to_string(), target))
            }),
            on_drop_pin_workspace: Box::new(move |id: &str, target: Option<PinnedInsertTarget>| {
                pinned_workspaces.borrow_mut().push((id.to_string(), target))
            }),
        }
    }

    #[core::prelude::v1::test]
    fn list_drag_reorders_pinned_entries() {
        let refs = use_session_drag();
        let reorders = Rc::new(RefCell::new(Vec::new()));
        let pinned_sessions = Rc::new(RefCell::new(Vec::new()));
        let pinned_workspaces = Rc::new(RefCell::new(Vec::new()));
        let mut drag = use_pinned_list_drag(
            refs.clone(),
            pinned_list_options(reorders.clone(), pinned_sessions, pinned_workspaces),
        );
        let mut host = fake_host();

        refs.set_pinned_entry_drag_key(Some("session:a".to_string()));
        drag.on_entry_drag_over("session:b", &with_y(drag_event(11, &[]), 5.0), &mut host);
        assert_eq!(
            drag.entry_drag_over(),
            Some(PinnedEntryDragOver {
                key: "session:b".to_string(),
                position: DropPosition::Before,
            })
        );
        assert_eq!(host.prevented, vec![11]);
        assert_eq!(host.stopped, vec![11]);
        assert_eq!(host.drop_effect.get(&11).map(String::as_str), Some("move"));

        drag.on_entry_drag_over("session:a", &drag_event(12, &[]), &mut host);
        assert_eq!(drag.entry_drag_over(), None);

        drag.on_entry_drag_over("session:b", &with_y(drag_event(13, &[]), 25.0), &mut host);
        assert_eq!(
            drag.entry_drag_over().map(|over| over.position),
            Some(DropPosition::After)
        );
        drag.on_entry_drop("session:b", &with_y(drag_event(14, &[]), 0.0), &mut host);
        assert_eq!(
            *reorders.borrow(),
            vec![(
                "session:a".to_string(),
                "session:b".to_string(),
                DropPosition::After
            )]
        );
        assert!(refs.pinned_entry_drag_key().is_none());
        assert_eq!(host.prevented.last().copied(), Some(14));
        assert_eq!(host.stopped.last().copied(), Some(14));
    }

    #[core::prelude::v1::test]
    fn list_drag_reorders_pinned_workspace_by_key() {
        let refs = use_session_drag();
        let reorders = Rc::new(RefCell::new(Vec::new()));
        let mut drag = use_pinned_list_drag(
            refs.clone(),
            pinned_list_options(
                reorders.clone(),
                Rc::new(RefCell::new(Vec::new())),
                Rc::new(RefCell::new(Vec::new())),
            ),
        );
        let mut host = fake_host();
        refs.set_workspace_drag_id(Some("pinned".to_string()));
        drag.on_entry_drag_over("session:c", &drag_event(1, &[]), &mut host);
        assert_eq!(
            drag.entry_drag_over(),
            Some(PinnedEntryDragOver {
                key: "session:c".to_string(),
                position: DropPosition::Before,
            })
        );
        drag.on_entry_drop("session:c", &drag_event(2, &[]), &mut host);
        assert_eq!(
            *reorders.borrow(),
            vec![(
                "ws:pinned".to_string(),
                "session:c".to_string(),
                DropPosition::Before
            )]
        );
    }

    #[core::prelude::v1::test]
    fn list_drag_pins_dropped_workspaces_and_sessions() {
        let refs = use_session_drag();
        let pinned_sessions = Rc::new(RefCell::new(Vec::new()));
        let pinned_workspaces = Rc::new(RefCell::new(Vec::new()));
        let mut drag = use_pinned_list_drag(
            refs.clone(),
            pinned_list_options(
                Rc::new(RefCell::new(Vec::new())),
                pinned_sessions.clone(),
                pinned_workspaces.clone(),
            ),
        );
        let mut host = fake_host();

        refs.set_workspace_drag_id(Some("w9".to_string()));
        drag.on_entry_drop("session:a", &drag_event(1, &[]), &mut host);
        assert_eq!(
            *pinned_workspaces.borrow(),
            vec![(
                "w9".to_string(),
                Some(PinnedInsertTarget {
                    key: "session:a".to_string(),
                    position: DropPosition::Before,
                })
            )]
        );
        assert!(refs.workspace_drag_id().is_none());

        refs.set_workspace_drag_id(Some("pinned".to_string()));
        drag.on_entry_drop("session:a", &drag_event(2, &[]), &mut host);
        assert_eq!(pinned_workspaces.borrow().len(), 1);

        host.set_data(3, WORKSPACE_DRAG_MIME, "w7");
        drag.on_entry_drop("session:a", &drag_event(3, &[]), &mut host);
        assert_eq!(pinned_workspaces.borrow().len(), 2);
        assert_eq!(pinned_workspaces.borrow()[1].0, "w7");

        host.set_data(4, SESSION_ROW_DRAG_MIME, "s1");
        drag.on_entry_drop("session:a", &drag_event(4, &[]), &mut host);
        assert_eq!(
            *pinned_sessions.borrow(),
            vec![(
                "s1".to_string(),
                Some(PinnedInsertTarget {
                    key: "session:a".to_string(),
                    position: DropPosition::Before,
                })
            )]
        );
    }

    #[core::prelude::v1::test]
    fn list_drag_container_handlers() {
        let refs = use_session_drag();
        let reorders = Rc::new(RefCell::new(Vec::new()));
        let pinned_workspaces = Rc::new(RefCell::new(Vec::new()));
        let mut drag = use_pinned_list_drag(
            refs.clone(),
            pinned_list_options(
                reorders.clone(),
                Rc::new(RefCell::new(Vec::new())),
                pinned_workspaces.clone(),
            ),
        );
        let mut host = fake_host();

        drag.on_container_drag_over(&drag_event(1, &[SESSION_ROW_DRAG_MIME]), &mut host);
        assert!(drag.drop_active);
        assert_eq!(host.prevented, vec![1]);

        refs.set_pinned_entry_drag_key(Some("session:b".to_string()));
        drag.on_container_drag_over(&drag_event(2, &[SESSION_ROW_DRAG_MIME]), &mut host);
        assert!(!drag.drop_active);
        assert_eq!(host.prevented, vec![1, 2]);

        refs.set_pinned_entry_drag_key(Some("session:b".to_string()));
        refs.set_pinned_entry_drag_over(Some(PinnedEntryDragOver {
            key: "session:b".to_string(),
            position: DropPosition::After,
        }));
        drag.on_container_drag_leave(&with_related(drag_event(3, &[]), Some(9)), &host);
        assert!(refs.pinned_entry_drag_over().is_none());

        // A null target counts as the header (optional-chaining quirk).
        refs.set_pinned_entry_drag_key(Some("session:b".to_string()));
        drag.on_container_drop(&drag_event(4, &[]), &mut host);
        assert_eq!(
            *reorders.borrow(),
            vec![(
                "session:b".to_string(),
                "session:a".to_string(),
                DropPosition::Before
            )]
        );

        refs.set_pinned_entry_drag_key(Some("session:a".to_string()));
        drag.on_container_drop(&with_target(drag_event(5, &[]), Some(7)), &mut host);
        assert_eq!(
            reorders.borrow().last().cloned(),
            Some((
                "session:a".to_string(),
                "session:c".to_string(),
                DropPosition::After
            ))
        );

        host.closest_map.insert(8, 9);
        refs.set_pinned_entry_drag_key(Some("session:c".to_string()));
        drag.on_container_drop(&with_target(drag_event(6, &[]), Some(8)), &mut host);
        assert_eq!(
            reorders.borrow().last().cloned(),
            Some((
                "session:c".to_string(),
                "session:a".to_string(),
                DropPosition::Before
            ))
        );

        refs.set_workspace_drag_id(Some("w9".to_string()));
        drag.on_container_drop(&drag_event(7, &[]), &mut host);
        assert_eq!(
            pinned_workspaces.borrow().last().cloned(),
            Some(("w9".to_string(), None))
        );

        host.set_data(8, SESSION_ROW_DRAG_MIME, "s9");
        drag.on_container_drop(&drag_event(8, &[]), &mut host);
        assert!(refs.pinned_entry_drag_over().is_none());
    }

    #[core::prelude::v1::test]
    fn workspace_reorder_moves_with_drop_position() {
        let refs = use_session_drag();
        let reordered = Rc::new(RefCell::new(Vec::new()));
        let enabled = Rc::new(Cell::new(true));
        let mut reorder = use_workspace_reorder(
            refs.clone(),
            WorkspaceReorderOptions {
                get_order: Box::new(|| {
                    vec!["a".to_string(), "b".to_string(), "c".to_string()]
                }),
                on_reorder: {
                    let reordered = reordered.clone();
                    Box::new(move |next: Vec<String>| reordered.borrow_mut().push(next))
                },
                enabled: Some({
                    let enabled = enabled.clone();
                    Box::new(move || enabled.get())
                }),
            },
        );
        let mut host = FakeHost {
            rect: DragRect {
                top: 0.0,
                height: 50.0,
                ..Default::default()
            },
            ..Default::default()
        };

        reorder.on_drag_over(&with_y(drag_event(1, &[]), 10.0), "c", &mut host);
        assert!(host.prevented.is_empty());

        refs.set_workspace_drag_id(Some("b".to_string()));
        reorder.on_drag_over(&with_y(drag_event(2, &[]), 10.0), "b", &mut host);
        assert!(host.prevented.is_empty());
        reorder.on_drag_over(&with_y(drag_event(3, &[]), 10.0), "c", &mut host);
        assert_eq!(host.prevented, vec![3]);
        assert_eq!(
            refs.workspace_drag_over(),
            Some(WorkspaceDragOver {
                id: "c".to_string(),
                position: DropPosition::Before,
            })
        );
        reorder.on_drag_over(&with_y(drag_event(4, &[]), 40.0), "c", &mut host);
        assert_eq!(
            refs.workspace_drag_over().map(|over| over.position),
            Some(DropPosition::After)
        );

        reorder.on_drop("c");
        assert_eq!(
            *reordered.borrow(),
            vec![vec!["a".to_string(), "c".to_string(), "b".to_string()]]
        );
        assert!(refs.workspace_drag_id().is_none());
        assert!(refs.workspace_drag_over().is_none());

        refs.set_workspace_drag_id(Some("b".to_string()));
        reorder.on_drop("b");
        assert_eq!(reordered.borrow().len(), 1);

        refs.set_workspace_drag_id(Some("a".to_string()));
        reorder.on_drop("c");
        assert_eq!(
            reordered.borrow().last().cloned(),
            Some(vec!["b".to_string(), "a".to_string(), "c".to_string()])
        );

        enabled.set(false);
        refs.set_workspace_drag_id(Some("b".to_string()));
        refs.set_workspace_drag_over(Some(WorkspaceDragOver {
            id: "c".to_string(),
            position: DropPosition::Before,
        }));
        reorder.on_drop("c");
        assert_eq!(reordered.borrow().len(), 2);
        assert!(refs.workspace_drag_id().is_none());
        assert!(refs.workspace_drag_over().is_none());
    }
}
