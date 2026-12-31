//! Port of `packages/app-components/src/sidebar/SessionListPanel.vue` (1373 lines).
//!
//! Full state & coordination model: section/workspace collapse state, expand &
//! collapse visible limits, pinned row accounting, sibling navigation order,
//! session/workspace lookup & locate target resolution, header titles & fold
//! labels, and duration parsing.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;
use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/SessionListPanel.vue";
pub const TS_LINES: usize = 1373;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SESSIONS_EXPAND_BATCH: usize = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub statusTab: String,
    pub canEditWorkspace: bool,
    pub workspaceHoverEnabled: bool,
    pub canOpenWorkspaceDirectory: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarStatusTab {
    Open,
    Done,
    Workspaces,
}

impl SidebarStatusTab {
    pub fn from_str(value: &str) -> Self {
        match value {
            "done" => Self::Done,
            "workspaces" => Self::Workspaces,
            _ => Self::Open,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
            Self::Workspaces => "workspaces",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarListMode {
    Grouped,
    Flat,
}

impl SidebarListMode {
    pub fn from_str(value: &str) -> Self {
        if value == "flat" {
            Self::Flat
        } else {
            Self::Grouped
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grouped => "grouped",
            Self::Flat => "flat",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarGroupSummary {
    pub workspace_id: String,
    pub session_ids: Vec<String>,
    pub initial_count: usize,
    pub has_more: bool,
    pub loading_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinnedEntrySummary {
    Workspace(SidebarGroupSummary),
    Session(String),
}

pub fn section_header_title_key(status_tab: SidebarStatusTab, list_mode: SidebarListMode) -> &'static str {
    match status_tab {
        SidebarStatusTab::Workspaces => "sidebar.tabWorkspaces",
        SidebarStatusTab::Done => "sidebar.tabDone",
        SidebarStatusTab::Open => match list_mode {
            SidebarListMode::Grouped => "sidebar.workspaces",
            SidebarListMode::Flat => "sidebar.sessionsHeader",
        },
    }
}

pub fn section_fold_label_key(
    status_tab: SidebarStatusTab,
    list_mode: SidebarListMode,
    sessions_collapsed: bool,
) -> &'static str {
    let is_projects = status_tab == SidebarStatusTab::Workspaces
        || (status_tab != SidebarStatusTab::Done && list_mode == SidebarListMode::Grouped);
    match (is_projects, sessions_collapsed) {
        (true, true) => "sidebar.expandProjectsSection",
        (true, false) => "sidebar.collapseProjectsSection",
        (false, true) => "sidebar.expandSessionsSection",
        (false, false) => "sidebar.collapseSessionsSection",
    }
}

pub fn session_list_panel_el(
    status_tab: SidebarStatusTab,
    list_mode: SidebarListMode,
    rows: Vec<AnyElement>,
    locale: Locale,
    th: Theme,
) -> Div {
    let header_title = t(locale, section_header_title_key(status_tab, list_mode)).to_string();
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .px(px(8.))
                .py(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.faint)
                .child(header_title),
        );
    for row in rows {
        panel = panel.child(row);
    }
    panel
}

pub fn parse_css_duration_ms(raw: &str) -> u64 {
    let trimmed = raw.trim();
    if let Some(ms) = trimmed.strip_suffix("ms") {
        return ms.trim().parse::<f64>().ok().filter(|v| *v >= 0.0).map(|v| v.round() as u64).unwrap_or(0);
    }
    if let Some(secs) = trimmed.strip_suffix('s') {
        return secs
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| *v >= 0.0)
            .map(|v| (v * 1000.0).round() as u64)
            .unwrap_or(0);
    }
    0
}

#[derive(Clone, Debug, Default)]
pub struct SessionListPanelState {
    pub sessions_collapsed: bool,
    pub collapsed_ids: HashSet<String>,
    pub visible_limits: HashMap<String, usize>,
    pub list_mode: Option<SidebarListMode>,
    pub flash_session_id: Option<String>,
    pub flash_workspace_id: Option<String>,
    pub renaming_flat_id: Option<String>,
    pub events: Vec<SessionListPanelEvent>,
    pub hover_workspace: Option<crate::packages::app_core::src::client::types::WorkspaceView>,
    pub hover_anchor: Option<(f64, f64)>,
    pub hover_pending_workspace: Option<crate::packages::app_core::src::client::types::WorkspaceView>,
    pub hover_open_at: Option<f64>,
    pub hover_close_at: Option<f64>,
    pub view_menu_open: bool,
    pub sessions_scrolled: bool,
    pub sessions_can_scroll_down: bool,
    pub flash_session_deadline: Option<f64>,
    pub flash_workspace_deadline: Option<f64>,
    pub pinned_section_reveal_pending: bool,
    pub pending_focus_session: Option<String>,
    pub pending_focus_workspace: Option<String>,
    pub pending_open_workspace: Option<String>,
    pub ws_menu_open_id: Option<String>,
}

impl SessionListPanelState {
    pub fn list_mode(&self) -> SidebarListMode {
        self.list_mode.unwrap_or(SidebarListMode::Grouped)
    }

    pub fn set_list_mode(&mut self, mode: SidebarListMode) -> bool {
        self.sessions_collapsed = false;
        if self.list_mode() == mode {
            return false;
        }
        self.list_mode = Some(mode);
        true
    }

    pub fn is_collapsed(&self, workspace_id: &str) -> bool {
        self.collapsed_ids.contains(workspace_id)
    }

    pub fn toggle_collapse(&mut self, workspace_id: &str) -> bool {
        if !self.collapsed_ids.remove(workspace_id) {
            self.collapsed_ids.insert(workspace_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn collapse_all_workspaces(&mut self, workspace_ids: &[String]) {
        self.sessions_collapsed = false;
        self.collapsed_ids = workspace_ids.iter().cloned().collect();
    }

    pub fn expand_all_workspaces(&mut self) {
        self.sessions_collapsed = false;
        self.collapsed_ids.clear();
    }

    pub fn all_collapsed(&self, workspace_ids: &[String]) -> bool {
        !workspace_ids.is_empty() && workspace_ids.iter().all(|id| self.collapsed_ids.contains(id))
    }

    pub fn visible_limit(&self, workspace_id: &str) -> Option<usize> {
        self.visible_limits.get(workspace_id).copied()
    }

    /// Mirrors `onExpand`: returns `true` when the caller should fetch more sessions from backend.
    pub fn expand_group(&mut self, group: &SidebarGroupSummary) -> bool {
        let current = self
            .visible_limits
            .get(&group.workspace_id)
            .copied()
            .unwrap_or(group.initial_count);
        let next = current + SESSIONS_EXPAND_BATCH;
        self.visible_limits.insert(group.workspace_id.clone(), next);
        group.session_ids.len() < next && group.has_more
    }

    pub fn collapse_group(&mut self, workspace_id: &str) -> bool {
        self.visible_limits.remove(workspace_id).is_some()
    }

    pub fn visible_group_row_ids(&self, group: &SidebarGroupSummary, active_id: &str) -> Vec<String> {
        let cap = self.visible_limit(&group.workspace_id).unwrap_or(group.initial_count);
        let head_len = cap.min(group.session_ids.len());
        let mut out = group.session_ids[..head_len].to_vec();
        if !active_id.is_empty() && !out.iter().any(|id| id == active_id) {
            if let Some(found) = group.session_ids.iter().find(|id| id.as_str() == active_id) {
                out.push(found.clone());
            }
        }
        out
    }

    pub fn pinned_group_row_count(&self, group: &SidebarGroupSummary, active_id: &str) -> usize {
        if self.is_collapsed(&group.workspace_id) {
            return 1;
        }
        let limit = self.visible_limit(&group.workspace_id).unwrap_or(group.initial_count);
        let can_expand = group.session_ids.len() > limit || group.has_more || group.loading_more;
        let can_collapse = limit > group.initial_count;
        let content_rows = if group.session_ids.is_empty() {
            1
        } else {
            self.visible_group_row_ids(group, active_id).len()
        };
        1 + content_rows + usize::from(can_expand || can_collapse)
    }

    pub fn pinned_workspace_row_count(
        &self,
        pinned_groups: &[SidebarGroupSummary],
        active_id: &str,
    ) -> usize {
        pinned_groups
            .iter()
            .map(|g| self.pinned_group_row_count(g, active_id))
            .sum()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sibling_order(
        &self,
        status_tab: SidebarStatusTab,
        pinned_entries: &[PinnedEntrySummary],
        groups: &[SidebarGroupSummary],
        all_groups: &[SidebarGroupSummary],
        flat_session_ids: &[String],
        done_session_ids: &[String],
        done_groups: &[SidebarGroupSummary],
        active_id: &str,
    ) -> Vec<String> {
        match status_tab {
            SidebarStatusTab::Open => {
                let mut out = Vec::new();
                for entry in pinned_entries {
                    match entry {
                        PinnedEntrySummary::Workspace(g) => {
                            out.extend(self.visible_group_row_ids(g, active_id));
                        }
                        PinnedEntrySummary::Session(id) => out.push(id.clone()),
                    }
                }
                if self.list_mode() == SidebarListMode::Flat {
                    out.extend(flat_session_ids.iter().cloned());
                } else {
                    for g in groups {
                        out.extend(self.visible_group_row_ids(g, active_id));
                    }
                }
                out
            }
            SidebarStatusTab::Done => {
                if self.list_mode() == SidebarListMode::Flat {
                    done_session_ids.to_vec()
                } else {
                    done_groups
                        .iter()
                        .flat_map(|g| g.session_ids.iter().cloned())
                        .collect()
                }
            }
            SidebarStatusTab::Workspaces => {
                all_groups.iter().map(|g| g.workspace_id.clone()).collect()
            }
        }
    }

    pub fn group_of_session(
        status_tab: SidebarStatusTab,
        all_groups: &[SidebarGroupSummary],
        done_groups: &[SidebarGroupSummary],
        session_id: &str,
    ) -> Option<String> {
        let source = match status_tab {
            SidebarStatusTab::Open => all_groups,
            SidebarStatusTab::Done => done_groups,
            SidebarStatusTab::Workspaces => return None,
        };
        source
            .iter()
            .find(|g| g.session_ids.iter().any(|id| id == session_id))
            .map(|g| g.workspace_id.clone())
    }
}


#[derive(Clone, Debug, PartialEq)]
pub enum SessionListPanelEvent {
    Select(String),
    CreateInWorkspace(String),
    AddWorkspace,
    EditWorkspace(String),
    DeleteWorkspace(String),
    OpenWorkspaceDirectory(String),
    UpdateStatusTab(String),
    TogglePinSession(String),
    TogglePinWorkspace(String),
    PinSession(String),
    PinWorkspace(String),
    UnpinSession(String),
    ReloadSession(String),
    ArchiveSession(String),
    DeleteSession(String),
    ForkSession(String),
    ExportSession(String),
    CopyWorkspacePath(String),
    OpenWorkspace(String),
    SetWorkspaceSortMode(String),
    OpenSessionAdmin,
    OpenCliSessionImport,
    RenameSession { id: String, title: String },
    ReorderPinned { from_key: String, to_key: String, position: String },
}

impl SessionListPanelState {
    pub fn section_header_title(&self, status_tab: SidebarStatusTab, locale: Locale) -> String {
        t(locale, section_header_title_key(status_tab, self.list_mode())).to_string()
    }

    pub fn section_fold_label(
        &self,
        status_tab: SidebarStatusTab,
        locale: Locale,
    ) -> String {
        t(
            locale,
            section_fold_label_key(status_tab, self.list_mode(), self.sessions_collapsed),
        )
        .to_string()
    }

    pub fn set_sessions_collapsed(&mut self, next: bool) -> bool {
        if self.sessions_collapsed == next {
            return false;
        }
        self.sessions_collapsed = next;
        if next {
            self.close_workspace_hover();
            self.cancel_workspace_rename();
        }
        self.update_sessions_scroll_state(self.sessions_scrolled, self.sessions_can_scroll_down);
        true
    }

    pub fn toggle_sessions_collapsed(&mut self) -> bool {
        self.set_sessions_collapsed(!self.sessions_collapsed)
    }

    pub fn on_status_tab_changed(&mut self, tab: &str) {
        let _ = tab;
        self.set_sessions_collapsed(false);
    }

    pub fn on_workspace_hover_start(
        &mut self,
        enabled: bool,
        workspace: crate::packages::app_core::src::client::types::WorkspaceView,
        right: f64,
        top: f64,
        now_ms: f64,
    ) -> bool {
        if !enabled {
            return false;
        }
        self.hover_close_at = None;
        if self
            .hover_workspace
            .as_ref()
            .is_some_and(|current| current.id == workspace.id)
        {
            return false;
        }
        self.hover_open_at = Some(now_ms + 500.0);
        self.hover_anchor = Some((right, top));
        self.hover_pending_workspace = Some(workspace);
        true
    }

    pub fn on_workspace_hover_mouse_enter(
        &mut self,
        enabled: bool,
        ws_menu_open: bool,
        renaming_id: Option<&str>,
        workspace: crate::packages::app_core::src::client::types::WorkspaceView,
        right: f64,
        top: f64,
        now_ms: f64,
    ) -> bool {
        if !enabled || ws_menu_open || renaming_id == Some(workspace.id.as_str()) {
            return false;
        }
        self.on_workspace_hover_start(true, workspace, right, top, now_ms)
    }

    pub fn cancel_workspace_hover_close(&mut self) {
        self.hover_close_at = None;
    }

    pub fn schedule_workspace_hover_close(&mut self, now_ms: f64) -> bool {
        if self.hover_workspace.is_none() {
            return false;
        }
        self.cancel_workspace_hover_close();
        self.hover_close_at = Some(now_ms + 140.0);
        true
    }

    pub fn close_workspace_hover(&mut self) -> bool {
        self.hover_open_at = None;
        self.hover_close_at = None;
        self.hover_anchor = None;
        self.hover_pending_workspace = None;
        self.hover_workspace.take().is_some()
    }

    pub fn advance_hover(&mut self, now_ms: f64) -> bool {
        if self.hover_close_at.is_some_and(|deadline| deadline <= now_ms) {
            self.close_workspace_hover();
            return true;
        }
        if self.hover_open_at.is_some_and(|deadline| deadline <= now_ms) {
            self.hover_open_at = None;
            if let Some(workspace) = self.hover_pending_workspace.take() {
                self.hover_workspace = Some(workspace);
                return true;
            }
        }
        false
    }

    pub fn on_workspace_hover_disabled(&mut self) -> bool {
        self.close_workspace_hover()
    }

    pub fn on_expand_with_load_more(&mut self, group: &SidebarGroupSummary) -> Option<String> {
        if !self.expand_group(group) {
            return None;
        }
        let limit = self
            .visible_limit(&group.workspace_id)
            .unwrap_or(group.initial_count);
        if group.session_ids.len() < limit && group.has_more {
            Some(group.workspace_id.clone())
        } else {
            None
        }
    }

    pub fn on_sessions_scroll(
        &mut self,
        collapsed: bool,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
    ) -> bool {
        let hover_closed = self.close_workspace_hover();
        let changed = self.update_sessions_scroll_state(
            !collapsed && scroll_top > 0.0,
            !collapsed && scroll_top + client_height < scroll_height - 1.0,
        );
        hover_closed || changed
    }

    pub fn update_sessions_scroll_state(
        &mut self,
        scrolled: bool,
        can_scroll_down: bool,
    ) -> bool {
        if self.sessions_collapsed {
            let changed = self.sessions_scrolled || self.sessions_can_scroll_down;
            self.sessions_scrolled = false;
            self.sessions_can_scroll_down = false;
            return changed;
        }
        let changed = self.sessions_scrolled != scrolled
            || self.sessions_can_scroll_down != can_scroll_down;
        self.sessions_scrolled = scrolled;
        self.sessions_can_scroll_down = can_scroll_down;
        changed
    }

    pub fn reveal_pinned_section(&mut self, status_tab: SidebarStatusTab) -> bool {
        if status_tab != SidebarStatusTab::Open {
            self.events
                .push(SessionListPanelEvent::UpdateStatusTab("open".into()));
        }
        self.pinned_section_reveal_pending = true;
        true
    }

    pub fn take_pinned_section_reveal(&mut self) -> bool {
        let value = self.pinned_section_reveal_pending;
        self.pinned_section_reveal_pending = false;
        value
    }

    pub fn on_select_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::Select(session_id.to_string()));
    }

    pub fn on_create_in_workspace(&mut self, workspace_id: &str) {
        self.events
            .push(SessionListPanelEvent::CreateInWorkspace(workspace_id.to_string()));
    }

    pub fn on_pin_session(&mut self, session_id: &str, status_tab: SidebarStatusTab) {
        self.reveal_pinned_section(status_tab);
        self.events
            .push(SessionListPanelEvent::TogglePinSession(session_id.to_string()));
    }

    pub fn on_pin_workspace(
        &mut self,
        workspace_id: &str,
        already_pinned: bool,
        status_tab: SidebarStatusTab,
    ) {
        if !already_pinned {
            self.reveal_pinned_section(status_tab);
        }
        self.events
            .push(SessionListPanelEvent::TogglePinWorkspace(workspace_id.to_string()));
    }

    pub fn on_drop_pinned_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::UnpinSession(session_id.to_string()));
    }

    pub fn on_drop_pin(&mut self, session_id: &str, status_tab: SidebarStatusTab) {
        self.reveal_pinned_section(status_tab);
        self.events
            .push(SessionListPanelEvent::PinSession(session_id.to_string()));
    }

    pub fn on_drop_pin_workspace(&mut self, workspace_id: &str, status_tab: SidebarStatusTab) {
        self.reveal_pinned_section(status_tab);
        self.events
            .push(SessionListPanelEvent::PinWorkspace(workspace_id.to_string()));
    }

    pub fn on_reload_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::ReloadSession(session_id.to_string()));
    }

    pub fn on_archive_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::ArchiveSession(session_id.to_string()));
    }

    pub fn on_delete_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::DeleteSession(session_id.to_string()));
    }

    pub fn on_fork_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::ForkSession(session_id.to_string()));
    }

    pub fn on_export_session(&mut self, session_id: &str) {
        self.events
            .push(SessionListPanelEvent::ExportSession(session_id.to_string()));
    }

    pub fn on_rename_session(&mut self, session_id: &str, title: &str) {
        self.events.push(SessionListPanelEvent::RenameSession {
            id: session_id.to_string(),
            title: title.to_string(),
        });
    }

    pub fn copy_workspace_path(&mut self, root: &str) {
        self.events
            .push(SessionListPanelEvent::CopyWorkspacePath(crate::packages::app_core::src::lib::native_path::native_path(root)));
    }

    pub fn toggle_view_menu(&mut self) -> bool {
        self.view_menu_open = !self.view_menu_open;
        self.view_menu_open
    }

    pub fn close_view_menu(&mut self) -> bool {
        if !self.view_menu_open {
            return false;
        }
        self.view_menu_open = false;
        true
    }

    pub fn choose_list_mode(&mut self, mode: SidebarListMode) -> bool {
        let changed = self.set_list_mode(mode);
        self.close_view_menu();
        changed
    }

    pub fn choose_sort_mode(&mut self, mode: &str) {
        self.events
            .push(SessionListPanelEvent::SetWorkspaceSortMode(mode.to_string()));
        self.close_view_menu();
    }

    pub fn open_session_admin(&mut self) {
        self.events.push(SessionListPanelEvent::OpenSessionAdmin);
        self.close_view_menu();
    }

    pub fn open_cli_session_import(&mut self) {
        self.close_view_menu();
        self.events.push(SessionListPanelEvent::OpenCliSessionImport);
    }

    pub fn handle_group_click(
        &mut self,
        workspace_id: &str,
        target_closest_more_or_add: bool,
    ) -> bool {
        self.close_workspace_hover();
        if target_closest_more_or_add {
            return false;
        }
        self.toggle_collapse(workspace_id);
        true
    }

    pub fn locate_session(
        &mut self,
        session_id: &str,
        status_tab: SidebarStatusTab,
        pinned_groups: &[SidebarGroupSummary],
        pinned_session_ids: &[String],
        groups: &[SidebarGroupSummary],
    ) -> LocateSessionPlan {
        let plan = plan_locate_session(
            session_id,
            status_tab,
            self.list_mode(),
            pinned_groups,
            pinned_session_ids,
            groups,
            &self.collapsed_ids,
        );
        if plan.switch_to_open_tab {
            self.events
                .push(SessionListPanelEvent::UpdateStatusTab("open".into()));
        }
        if plan.expand_pinned_section {
            self.pinned_section_reveal_pending = true;
        }
        if plan.expand_sessions_section {
            self.set_sessions_collapsed(false);
        }
        if let Some(workspace_id) = plan.expand_workspace_id.clone() {
            if self.is_collapsed(&workspace_id) {
                self.toggle_collapse(&workspace_id);
            }
        }
        self.flash_session_id = Some(session_id.to_string());
        self.pending_focus_session = Some(session_id.to_string());
        plan
    }

    pub fn locate_workspace(
        &mut self,
        workspace_id: &str,
        status_tab: SidebarStatusTab,
        pinned: bool,
    ) {
        if pinned {
            self.pinned_section_reveal_pending = true;
        } else {
            if status_tab != SidebarStatusTab::Open {
                self.events
                    .push(SessionListPanelEvent::UpdateStatusTab("open".into()));
            }
            if self.list_mode() != SidebarListMode::Grouped {
                self.set_list_mode(SidebarListMode::Grouped);
            }
            self.set_sessions_collapsed(false);
        }
        if self.is_collapsed(workspace_id) {
            self.toggle_collapse(workspace_id);
        }
        self.events
            .push(SessionListPanelEvent::OpenWorkspace(workspace_id.to_string()));
        if !pinned {
            self.pending_open_workspace = Some(workspace_id.to_string());
        }
        self.flash_workspace_id = Some(workspace_id.to_string());
        self.pending_focus_workspace = Some(workspace_id.to_string());
    }

    pub fn start_rename_workspace(&mut self, workspace_id: &str, name: &str) {
        crate::packages::app_components::src::sidebar::useWorkspaceRename::start_rename_workspace(
            workspace_id,
            name,
        );
    }

    pub fn update_rename_workspace_value(&mut self, value: &str) {
        crate::packages::app_components::src::sidebar::useWorkspaceRename::update_rename_value(value);
    }

    pub fn confirm_rename_workspace(&mut self, rename: &impl Fn(&str, &str)) {
        crate::packages::app_components::src::sidebar::useWorkspaceRename::confirm_rename_workspace(rename);
    }

    pub fn cancel_workspace_rename(&mut self) {
        crate::packages::app_components::src::sidebar::useWorkspaceRename::cancel_rename_workspace();
    }

    pub fn flash_session(
        &mut self,
        session_id: &str,
        duration_ms: f64,
        now_ms: f64,
    ) {
        self.flash_session_id = Some(session_id.to_string());
        self.flash_session_deadline = Some(now_ms + duration_ms);
    }

    pub fn flash_workspace(
        &mut self,
        workspace_id: &str,
        duration_ms: f64,
        now_ms: f64,
    ) {
        self.flash_workspace_id = Some(workspace_id.to_string());
        self.flash_workspace_deadline = Some(now_ms + duration_ms);
    }

    pub fn tick(&mut self, now_ms: f64) -> bool {
        let mut changed = false;
        if self
            .flash_session_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.flash_session_id = None;
            self.flash_session_deadline = None;
            changed = true;
        }
        if self
            .flash_workspace_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.flash_workspace_id = None;
            self.flash_workspace_deadline = None;
            changed = true;
        }
        changed
    }

    pub fn on_before_unmount(&mut self) {
        self.close_workspace_hover();
        self.cancel_workspace_rename();
        self.flash_session_deadline = None;
        self.flash_workspace_deadline = None;
    }

    /// 1. `copyWsPath`
    pub fn copy_ws_path(&mut self, root: &str) {
        self.copy_workspace_path(root);
    }

    /// 2. `deleteWs`
    pub fn delete_ws(&mut self, workspace_id: &str) {
        self.events
            .push(SessionListPanelEvent::DeleteWorkspace(workspace_id.to_string()));
    }

    /// 3. `expandGroupIfCollapsed`
    pub fn expand_group_if_collapsed(
        &mut self,
        status_tab: SidebarStatusTab,
        workspace_id: Option<&str>,
        session_id: Option<&str>,
        pinned_session_ids: &[String],
        pinned_workspace_ids: &[String],
    ) {
        if status_tab == SidebarStatusTab::Open {
            if let Some(sid) = session_id {
                if pinned_session_ids.iter().any(|id| id == sid) {
                    self.reveal_pinned_section(status_tab);
                    return;
                }
            }
            if let Some(ws_id) = workspace_id {
                if pinned_workspace_ids.iter().any(|id| id == ws_id) {
                    self.reveal_pinned_section(status_tab);
                    if self.is_collapsed(ws_id) {
                        self.toggle_collapse(ws_id);
                    }
                    return;
                }
            }
        }
        self.set_sessions_collapsed(false);
        if let Some(ws_id) = workspace_id {
            if self.is_collapsed(ws_id) {
                self.toggle_collapse(ws_id);
            }
        }
    }

    /// 4. `flashSessionRow`
    pub fn flash_session_row(&mut self, session_id: &str, css_duration: &str, now_ms: f64) {
        let duration_ms = self.read_duration_ms(css_duration) as f64;
        self.flash_session(session_id, duration_ms, now_ms);
    }

    /// 5. `getRenameInputRef`
    pub fn get_rename_input_ref(&self) -> Option<String> {
        let snap = crate::packages::app_components::src::sidebar::useWorkspaceRename::workspace_rename_state();
        snap.renaming_id
    }

    /// 6. `getSiblingOrder`
    #[allow(clippy::too_many_arguments)]
    pub fn get_sibling_order(
        &self,
        status_tab: SidebarStatusTab,
        pinned_entries: &[PinnedEntrySummary],
        unpinned_groups: &[SidebarGroupSummary],
        all_groups: &[SidebarGroupSummary],
        flat_sessions: &[String],
        done_sessions: &[String],
        done_groups: &[SidebarGroupSummary],
        active_id: &str,
    ) -> Vec<String> {
        self.sibling_order(
            status_tab,
            pinned_entries,
            unpinned_groups,
            all_groups,
            flat_sessions,
            done_sessions,
            done_groups,
            active_id,
        )
    }

    /// 7. `groupActiveId`
    pub fn group_active_id(&self, active_id: &str, contains_active: bool) -> String {
        if contains_active {
            active_id.to_string()
        } else {
            String::new()
        }
    }

    /// 8. `handleGhClick`
    pub fn handle_gh_click(&mut self, workspace_id: &str, target_closest_more_or_add: bool) -> bool {
        self.handle_group_click(workspace_id, target_closest_more_or_add)
    }

    /// 9. `loadMoreSidebarFlat`
    pub fn load_more_sidebar_flat(
        &self,
        has_sidebar_flat_loader: bool,
        mut load_sidebar_flat: impl FnMut(),
        mut load_flat: impl FnMut(),
    ) {
        if has_sidebar_flat_loader {
            load_sidebar_flat();
        } else {
            load_flat();
        }
    }

    /// 10. `onCollapse`
    pub fn on_collapse(&mut self, workspace_id: &str) -> bool {
        self.collapse_group(workspace_id)
    }

    /// 11. `onExpand`
    pub fn on_expand(&mut self, group: &SidebarGroupSummary) -> bool {
        self.expand_group(group)
    }

    /// 12. `onReorderPinned`
    pub fn on_reorder_pinned(&mut self, from_key: &str, to_key: &str, position: &str) {
        self.events.push(SessionListPanelEvent::ReorderPinned {
            from_key: from_key.to_string(),
            to_key: to_key.to_string(),
            position: position.to_string(),
        });
    }

    /// 13. `openGhMenu`
    pub fn open_gh_menu(&mut self, workspace_id: &str) {
        self.close_workspace_hover();
        self.ws_menu_open_id = Some(workspace_id.to_string());
    }

    /// 14. `readDurationMs`
    pub fn read_duration_ms(&self, raw: &str) -> u64 {
        parse_css_duration_ms(raw)
    }

    /// 15. `scheduleSessionsScrollState`
    pub fn schedule_sessions_scroll_state(&mut self, frame_pending: &mut bool) -> bool {
        if *frame_pending {
            return false;
        }
        *frame_pending = true;
        true
    }

    /// 16. `scrollBehavior`
    pub fn scroll_behavior(&self, prefers_reduced_motion: bool) -> &'static str {
        if prefers_reduced_motion {
            "auto"
        } else {
            "smooth"
        }
    }

    /// 17. `startRenameWs`
    pub fn start_rename_ws(&mut self, workspace_id: &str, name: &str) {
        self.start_rename_workspace(workspace_id, name);
    }

    /// 18. `toggleWsMenu`
    pub fn toggle_ws_menu(&mut self, workspace_id: &str) -> bool {
        self.close_workspace_hover();
        if self.ws_menu_open_id.as_deref() == Some(workspace_id) {
            self.ws_menu_open_id = None;
            false
        } else {
            self.ws_menu_open_id = Some(workspace_id.to_string());
            true
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocateSessionPlan {
    pub pinned: bool,
    pub switch_to_open_tab: bool,
    pub expand_pinned_section: bool,
    pub expand_sessions_section: bool,
    pub expand_workspace_id: Option<String>,
}

pub fn plan_locate_session(
    session_id: &str,
    status_tab: SidebarStatusTab,
    list_mode: SidebarListMode,
    pinned_groups: &[SidebarGroupSummary],
    pinned_session_ids: &[String],
    groups: &[SidebarGroupSummary],
    collapsed_ids: &HashSet<String>,
) -> LocateSessionPlan {
    let pinned_group = pinned_groups
        .iter()
        .find(|g| g.session_ids.iter().any(|id| id == session_id));
    let pinned = pinned_group.is_some() || pinned_session_ids.iter().any(|id| id == session_id);
    if pinned {
        LocateSessionPlan {
            pinned: true,
            switch_to_open_tab: status_tab != SidebarStatusTab::Open,
            expand_pinned_section: true,
            expand_sessions_section: false,
            expand_workspace_id: pinned_group
                .filter(|g| collapsed_ids.contains(&g.workspace_id))
                .map(|g| g.workspace_id.clone()),
        }
    } else {
        let expand_workspace_id = if list_mode == SidebarListMode::Grouped {
            groups
                .iter()
                .find(|g| g.session_ids.iter().any(|id| id == session_id))
                .filter(|g| collapsed_ids.contains(&g.workspace_id))
                .map(|g| g.workspace_id.clone())
        } else {
            None
        };
        LocateSessionPlan {
            pinned: false,
            switch_to_open_tab: status_tab != SidebarStatusTab::Open,
            expand_pinned_section: false,
            expand_sessions_section: true,
            expand_workspace_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, sessions: &[&str], initial: usize, has_more: bool) -> SidebarGroupSummary {
        SidebarGroupSummary {
            workspace_id: id.into(),
            session_ids: sessions.iter().map(|s| s.to_string()).collect(),
            initial_count: initial,
            has_more,
            loading_more: false,
        }
    }

    #[core::prelude::v1::test]
    fn tracks_collapse_expand_and_pinned_row_counts() {
        let mut state = SessionListPanelState::default();
        let g = group("w1", &["s1", "s2", "s3", "s4"], 2, true);
        assert_eq!(state.pinned_group_row_count(&g, ""), 4);
        assert!(state.expand_group(&g));
        assert_eq!(state.visible_limit("w1"), Some(12));
        assert_eq!(state.pinned_group_row_count(&g, ""), 6);
        assert!(state.collapse_group("w1"));
        assert!(state.toggle_collapse("w1"));
        assert_eq!(state.pinned_group_row_count(&g, ""), 1);
        assert!(state.all_collapsed(&["w1".into()]));
        state.expand_all_workspaces();
        assert!(!state.all_collapsed(&["w1".into()]));
    }

    #[core::prelude::v1::test]
    fn computes_sibling_order_labels_duration_and_locate_plan() {
        let mut state = SessionListPanelState::default();
        let pinned_g = group("pw", &["p1", "p2"], 1, false);
        let unpinned_g = group("uw", &["u1", "u2"], 1, false);
        let entries = vec![
            PinnedEntrySummary::Workspace(pinned_g.clone()),
            PinnedEntrySummary::Session("ps".into()),
        ];
        let order_grouped = state.sibling_order(
            SidebarStatusTab::Open,
            &entries,
            &[unpinned_g.clone()],
            &[pinned_g.clone(), unpinned_g.clone()],
            &["f1".into()],
            &["d1".into()],
            &[],
            "u2",
        );
        assert_eq!(order_grouped, vec!["p1", "ps", "u1", "u2"]);

        state.set_list_mode(SidebarListMode::Flat);
        let order_flat = state.sibling_order(
            SidebarStatusTab::Open,
            &entries,
            &[unpinned_g.clone()],
            &[pinned_g.clone(), unpinned_g.clone()],
            &["f1".into()],
            &["d1".into()],
            &[],
            "",
        );
        assert_eq!(order_flat, vec!["p1", "ps", "f1"]);

        assert_eq!(section_header_title_key(SidebarStatusTab::Open, SidebarListMode::Flat), "sidebar.sessionsHeader");
        assert_eq!(section_fold_label_key(SidebarStatusTab::Workspaces, SidebarListMode::Flat, true), "sidebar.expandProjectsSection");
        assert_eq!(parse_css_duration_ms("1.5s"), 1500);
        assert_eq!(parse_css_duration_ms("250ms"), 250);

        let mut collapsed = HashSet::new();
        collapsed.insert("pw".to_string());
        let plan = plan_locate_session(
            "p1",
            SidebarStatusTab::Done,
            SidebarListMode::Grouped,
            &[pinned_g],
            &[],
            &[unpinned_g],
            &collapsed,
        );
        assert!(plan.pinned);
        assert!(plan.switch_to_open_tab);
        assert!(plan.expand_pinned_section);
        assert_eq!(plan.expand_workspace_id.as_deref(), Some("pw"));
    }
}
