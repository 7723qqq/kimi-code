//! Port of `packages/app-components/src/sidebar/WorkspaceMenu.vue` (132 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_core::src::client::types::WorkspaceView;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/WorkspaceMenu.vue";
pub const TS_LINES: usize = 132;

pub const TS_FUNCTIONS: &[&str] = &[
    "isRemoteTarget",
    "canRenameTarget",
    "canEditTarget",
    "isTargetPinned",
    "reportedOpenId",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMenuVia {
    Toggle,
    Context,
}

pub fn is_remote_target(host_id: Option<&str>) -> bool {
    host_id.is_some_and(|s| !s.is_empty())
}

pub fn can_rename_target(target_blocked: bool) -> bool {
    !target_blocked
}

pub fn can_edit_target(can_edit_prop: bool, target_blocked: bool, exists_in_store: bool) -> bool {
    can_edit_prop && !target_blocked && exists_in_store
}

pub fn is_target_pinned(target_id: Option<&str>, pinned_ids: &[String]) -> bool {
    target_id.is_some_and(|id| pinned_ids.iter().any(|p| p == id))
}

pub fn reported_open_id<'a>(
    open: bool,
    via: WorkspaceMenuVia,
    target_id: Option<&'a str>,
) -> Option<&'a str> {
    if open && via == WorkspaceMenuVia::Toggle {
        target_id
    } else {
        None
    }
}

pub fn workspace_menu_el(
    pinned: bool,
    can_rename: bool,
    can_edit: bool,
    th: Theme,
) -> Div {
    let mut menu = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(div().rounded(px(8.)).px(px(8.)).py(px(4.)).child(if pinned { "Unpin" } else { "Pin" }))
        .child(div().rounded(px(8.)).px(px(8.)).py(px(4.)).child("Copy path"));
    if can_rename {
        menu = menu.child(div().rounded(px(8.)).px(px(8.)).py(px(4.)).child("Rename"));
    }
    if can_edit {
        menu = menu.child(div().rounded(px(8.)).px(px(8.)).py(px(4.)).child("Edit"));
    }
    menu.child(div().rounded(px(8.)).px(px(8.)).py(px(4.)).text_color(th.danger).child("Remove"))
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMenuAction {
    Pin,
    CopyPath,
    Rename,
    Edit,
    Remove,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceMenuEvent {
    Pin(WorkspaceView),
    CopyPath(WorkspaceView),
    Rename(WorkspaceView),
    Edit(WorkspaceView),
    Remove(WorkspaceView),
    UpdateOpenId(Option<String>),
    OpenHostSettings(String),
    OpenWorktrees(String),
}

#[derive(Clone, Debug)]
pub struct WorkspaceMenuState {
    pub can_edit: bool,
    pub target: Option<WorkspaceView>,
    pub via: WorkspaceMenuVia,
    pub menu: AnchoredMenu,
    pub target_blocked: bool,
    pub workspace_exists: bool,
    pub pinned_ids: Vec<String>,
    pub events: Vec<WorkspaceMenuEvent>,
}

impl Default for WorkspaceMenuState {
    fn default() -> Self {
        Self {
            can_edit: false,
            target: None,
            via: WorkspaceMenuVia::Toggle,
            menu: AnchoredMenu::new(),
            target_blocked: false,
            workspace_exists: false,
            pinned_ids: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl WorkspaceMenuState {
    pub fn new(can_edit: bool) -> Self {
        Self { can_edit, ..Self::default() }
    }

    pub fn sync_store(&mut self, target_blocked: bool, workspace_exists: bool, pinned_ids: Vec<String>) {
        self.target_blocked = target_blocked;
        self.workspace_exists = workspace_exists;
        self.pinned_ids = pinned_ids;
    }

    pub fn is_remote_target(&self) -> bool {
        self.target
            .as_ref()
            .is_some_and(|target| !target.hostId.is_empty())
    }

    pub fn can_rename_target(&self) -> bool {
        can_rename_target(self.target_blocked)
    }

    pub fn can_edit_target(&self) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        can_edit_target(self.can_edit, self.target_blocked, self.workspace_exists)
            && !target.id.is_empty()
    }

    pub fn is_target_pinned(&self) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        is_target_pinned(Some(target.id.as_str()), &self.pinned_ids)
    }

    pub fn is_open(&self) -> bool {
        self.menu.open
    }

    fn report(&mut self) {
        let target_id = self.target.as_ref().map(|target| target.id.as_str());
        let next = reported_open_id(self.menu.open, self.via, target_id).map(str::to_string);
        self.events.push(WorkspaceMenuEvent::UpdateOpenId(next));
    }

    pub fn toggle(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        trigger: u64,
        rect: MenuRect,
        target: WorkspaceView,
    ) -> bool {
        if self.menu.open
            && self.via == WorkspaceMenuVia::Toggle
            && self
                .target
                .as_ref()
                .is_some_and(|current| current.id == target.id)
        {
            self.menu.close(dom);
            self.report();
            return false;
        }
        self.via = WorkspaceMenuVia::Toggle;
        self.target = Some(target);
        self.menu.show_anchored(trigger, rect, true, dom);
        self.report();
        true
    }

    pub fn open_context(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        x: f64,
        y: f64,
        target: WorkspaceView,
    ) -> bool {
        self.via = WorkspaceMenuVia::Context;
        self.target = Some(target);
        self.menu.open_at(x, y, dom);
        self.report();
        self.menu.open
    }

    pub fn close(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        if !self.menu.open {
            return false;
        }
        self.menu.close(dom);
        self.report();
        true
    }

    pub fn act(&mut self, dom: &mut dyn AnchoredMenuDom, action: WorkspaceMenuAction) -> bool {
        self.menu.close(dom);
        let Some(target) = self.target.clone() else {
            return false;
        };
        let event = match action {
            WorkspaceMenuAction::Pin => WorkspaceMenuEvent::Pin(target),
            WorkspaceMenuAction::CopyPath => WorkspaceMenuEvent::CopyPath(target),
            WorkspaceMenuAction::Rename => WorkspaceMenuEvent::Rename(target),
            WorkspaceMenuAction::Edit => WorkspaceMenuEvent::Edit(target),
            WorkspaceMenuAction::Remove => WorkspaceMenuEvent::Remove(target),
        };
        self.events.push(event);
        true
    }

    pub fn open_target_host_settings(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let Some(host_id) = self
            .target
            .as_ref()
            .map(|target| target.hostId.clone())
            .filter(|id| !id.is_empty())
        else {
            self.menu.close(dom);
            return false;
        };
        self.menu.close(dom);
        self.events.push(WorkspaceMenuEvent::OpenHostSettings(host_id));
        true
    }

    pub fn open_target_worktrees(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let Some(workspace_id) = self
            .target
            .as_ref()
            .map(|target| target.id.clone())
            .filter(|id| !id.is_empty())
        else {
            self.menu.close(dom);
            return false;
        };
        self.menu.close(dom);
        self.events
            .push(WorkspaceMenuEvent::OpenWorktrees(workspace_id));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_edit_rename_pin_and_reported_open_id() {
        assert!(!can_edit_target(true, true, true));
        assert!(!can_edit_target(true, false, false));
        assert!(can_edit_target(true, false, true));
        assert!(is_target_pinned(Some("w1"), &["w1".into()]));
        assert_eq!(reported_open_id(true, WorkspaceMenuVia::Toggle, Some("w1")), Some("w1"));
        assert_eq!(reported_open_id(true, WorkspaceMenuVia::Context, Some("w1")), None);
    }
}
