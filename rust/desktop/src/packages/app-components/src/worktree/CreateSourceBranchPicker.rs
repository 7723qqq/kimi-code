//! Port of `packages/app-components/src/worktree/CreateSourceBranchPicker.vue` (536 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::newSessionEnvironment::NewSessionEnvironmentView;
use crate::packages::app_core::src::lib::session_worktree::{
    AppGitBranch as SourceBranch, WorktreeSourcePreference, WorktreeSourceSelection,
};
use crate::packages::app_ui::src::composables::menu_navigation::menu_navigation_index;
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateSourceBranchPicker.vue";
pub const TS_LINES: usize = 536;

pub const TS_FUNCTIONS: &[&str] = &["matchesQuery", "glyphIcon", "scrollFades", "showRemoteNames"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const HOVER_DELAY_MS: u64 = 150;
pub const PANEL_WIDTH_PX: f64 = 320.0;

pub fn matches(name: &str, query: &str) -> bool {
    matches_query(name, query)
}

pub fn reveal_active(state: &mut CreateSourceBranchPickerState) {
    state.pending_reveal = true;
}

pub fn matches_query(name: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    needle.is_empty() || name.to_lowercase().contains(&needle)
}

pub fn glyph_icon(uses_remote: bool) -> &'static str {
    if uses_remote {
        "git-branch-cloud"
    } else {
        "worktree-branch"
    }
}

pub fn show_remote_names(remote_count: usize) -> bool {
    remote_count >= 2
}

pub fn scroll_fades(scroll_top: f64, client_height: f64, scroll_height: f64) -> (bool, bool) {
    (scroll_top > 1.0, scroll_top + client_height < scroll_height - 1.0)
}

pub fn create_source_branch_picker_el(
    selected_branch: &str,
    groups: &[BranchGroup],
    open: bool,
    th: Theme,
) -> Div {
    let mut root = div().flex().flex_col().gap(px(4.)).child(
        div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(if open { th.accent } else { th.line })
            .bg(th.surface)
            .px(px(8.))
            .py(px(4.))
            .text_size(px(12.))
            .text_color(th.text)
            .child(selected_branch.to_string()),
    );
    if open {
        let mut menu = div()
            .rounded(px(12.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.bg)
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.));
        for group in groups {
            let mut g = div().flex().flex_col().gap(px(2.)).child(
                div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(th.faint).child(group.label),
            );
            for gr in &group.rows {
                g = g.child(
                    div()
                        .rounded(px(8.))
                        .bg(if gr.row.selected { th.selected } else { th.bg })
                        .px(px(8.))
                        .py(px(4.))
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(gr.row.branch.clone()),
                );
            }
            menu = menu.child(g);
        }
        root = root.child(menu);
    }
    root
}

pub trait CreateSourceBranchPickerHost {
    fn view(&self, workspace_id: Option<&str>) -> NewSessionEnvironmentView;
    fn refresh_branches(&mut self, workspace_id: Option<&str>);
    fn select_source(
        &mut self,
        workspace_id: &str,
        preference: &WorktreeSourcePreference,
    );
    fn set_use_remote(&mut self, workspace_id: &str, value: bool);
    fn is_mobile(&self) -> bool;
}

pub struct DesktopCreateSourceBranchPickerHost {
    pub store: crate::packages::app_client::src::stores::newSessionEnvironment::NewSessionEnvironmentStore,
    pub mobile: bool,
}

impl CreateSourceBranchPickerHost for DesktopCreateSourceBranchPickerHost {
    fn view(&self, workspace_id: Option<&str>) -> NewSessionEnvironmentView { self.store.view(workspace_id) }
    fn refresh_branches(&mut self, workspace_id: Option<&str>) { self.store.refresh_branches(workspace_id); }
    fn select_source(&mut self, workspace_id: &str, preference: &WorktreeSourcePreference) {
        self.store.select_source(workspace_id, &crate::packages::app_client::src::stores::newSessionEnvironment::WorktreeSourcePreference {
            branch: preference.branch.clone(), includeLocalChanges: preference.include_local_changes,
        });
    }
    fn set_use_remote(&mut self, workspace_id: &str, value: bool) { self.store.set_use_remote(workspace_id, value); }
    fn is_mobile(&self) -> bool { self.mobile }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRow {
    pub key: String,
    pub branch: String,
    pub include_local_changes: bool,
    pub selected: bool,
    pub remote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchGroupRow {
    pub row: BranchRow,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchGroup {
    pub key: String,
    pub label: &'static str,
    pub rows: Vec<BranchGroupRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateSourceBranchPickerState {
    pub workspace_id: Option<String>,
    pub locale: Locale,
    pub open: bool,
    pub query: String,
    pub active_index: isize,
    pub fade_top: bool,
    pub fade_bottom: bool,
    pub hover_open: bool,
    pub hover_deadline: Option<f64>,
    pub pending_focus_search: bool,
    pub pending_reveal: bool,
    pub pending_update_fades: bool,
    pub pending_close_picker: bool,
    pub list_id: String,
}

impl Default for CreateSourceBranchPickerState {
    fn default() -> Self {
        Self {
            workspace_id: None,
            locale: Locale::En,
            open: false,
            query: String::new(),
            active_index: -1,
            fade_top: false,
            fade_bottom: false,
            hover_open: false,
            hover_deadline: None,
            pending_focus_search: false,
            pending_reveal: false,
            pending_update_fades: false,
            pending_close_picker: false,
            list_id: "branch-list".into(),
        }
    }
}

impl CreateSourceBranchPickerState {
    pub fn new(workspace_id: Option<&str>, locale: Locale) -> Self {
        Self {
            workspace_id: workspace_id.map(str::to_string),
            locale,
            ..Self::default()
        }
    }

    pub fn view(&self, host: &dyn CreateSourceBranchPickerHost) -> NewSessionEnvironmentView {
        host.view(self.workspace_id.as_deref())
    }

    pub fn selection(&self, host: &dyn CreateSourceBranchPickerHost) -> Option<WorktreeSourceSelection> {
        self.view(host).selection
    }

    pub fn visible(&self, host: &dyn CreateSourceBranchPickerHost) -> bool {
        let view = self.view(host);
        view.effective == "worktree" && view.selection.is_some()
    }

    fn matches_raw(name: &str, query: &str) -> bool {
        matches_query(name, query)
    }

    pub fn branch_name(&self, host: &dyn CreateSourceBranchPickerHost) -> String {
        self.selection(host)
            .map(|selection| selection.branch.name)
            .unwrap_or_default()
    }

    pub fn includes_local_changes(&self, host: &dyn CreateSourceBranchPickerHost) -> bool {
        self.selection(host)
            .is_some_and(|selection| selection.include_local_changes)
    }

    pub fn glyph_icon(&self, host: &dyn CreateSourceBranchPickerHost) -> &'static str {
        glyph_icon(self.view(host).usesRemote)
    }

    pub fn hover_ref(&self, host: &dyn CreateSourceBranchPickerHost) -> String {
        let view = self.view(host);
        let branch = self.branch_name(host);
        if view.usesRemote {
            view.selection
                .and_then(|selection| selection.branch.remote_ref)
                .unwrap_or(branch)
        } else {
            branch
        }
    }

    pub fn local_row(&self, host: &dyn CreateSourceBranchPickerHost) -> Option<BranchRow> {
        let view = self.view(host);
        let head = view.headBranch.clone()?;
        if !view.canIncludeLocalChanges || !Self::matches_raw(&head, &self.query) {
            return None;
        }
        Some(BranchRow {
            key: format!("local:{head}"),
            selected: self.includes_local_changes(host) && self.branch_name(host) == head,
            branch: head,
            include_local_changes: true,
            remote: None,
        })
    }

    pub fn show_remote_names(&self, host: &dyn CreateSourceBranchPickerHost) -> bool {
        show_remote_names(self.view(host).remotes.len())
    }

    pub fn branch_rows(&self, host: &dyn CreateSourceBranchPickerHost) -> Vec<BranchRow> {
        let view = self.view(host);
        let includes = self.includes_local_changes(host);
        let branch_name = self.branch_name(host);
        let show_remote = show_remote_names(view.remotes.len());
        view.branches
            .iter()
            .filter(|branch| Self::matches_raw(&branch.name, &self.query))
            .map(|branch| BranchRow {
                key: format!("branch:{}", branch.name),
                branch: branch.name.clone(),
                include_local_changes: false,
                selected: !includes && branch_name == branch.name,
                remote: show_remote.then(|| branch.remote.clone()).filter(|remote| !remote.is_empty()),
            })
            .collect()
    }

    pub fn rows(&self, host: &dyn CreateSourceBranchPickerHost) -> Vec<BranchRow> {
        let mut rows = Vec::new();
        if let Some(local) = self.local_row(host) {
            rows.push(local);
        }
        rows.extend(self.branch_rows(host));
        rows
    }

    pub fn groups(&self, host: &dyn CreateSourceBranchPickerHost) -> Vec<BranchGroup> {
        let mut groups: Vec<BranchGroup> = Vec::new();
        for (index, row) in self.rows(host).into_iter().enumerate() {
            let key = if row.include_local_changes { "local" } else { "branches" };
            let label = if row.include_local_changes {
                "worktreeCreate.branch.localFileStatus"
            } else {
                "worktreeCreate.branch.localBranches"
            };
            if let Some(last) = groups.last_mut() {
                if last.key == key {
                    last.rows.push(BranchGroupRow { row, index });
                    continue;
                }
            }
            groups.push(BranchGroup {
                key: key.to_string(),
                label,
                rows: vec![BranchGroupRow { row, index }],
            });
        }
        groups
    }

    pub fn row_id(&self, index: usize) -> String {
        format!("{}-option-{index}", self.list_id)
    }

    pub fn active_descendant(&self, host: &dyn CreateSourceBranchPickerHost) -> Option<String> {
        if self.active_index >= 0 && (self.active_index as usize) < self.rows(host).len() {
            Some(self.row_id(self.active_index as usize))
        } else {
            None
        }
    }

    pub fn update_fades(
        &mut self,
        list_present: bool,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
    ) {
        if !list_present {
            self.fade_top = false;
            self.fade_bottom = false;
            return;
        }
        let (top, bottom) = scroll_fades(scroll_top, client_height, scroll_height);
        self.fade_top = top;
        self.fade_bottom = bottom;
    }

    pub fn on_open_changed(
        &mut self,
        host: &mut dyn CreateSourceBranchPickerHost,
        is_open: bool,
    ) {
        self.open = is_open;
        if !is_open {
            self.query.clear();
            return;
        }
        self.hide_hover();
        host.refresh_branches(self.workspace_id.as_deref());
        let rows = self.rows(host);
        self.active_index = rows
            .iter()
            .position(|row| row.selected)
            .map(|index| index as isize)
            .unwrap_or(-1);
        self.pending_focus_search = !host.is_mobile();
        self.pending_reveal = true;
        self.pending_update_fades = true;
    }

    pub fn on_query_changed(&mut self, host: &dyn CreateSourceBranchPickerHost) {
        let len = self.rows(host).len();
        self.active_index = if len > 0 { 0 } else { -1 };
    }

    pub fn on_rows_changed(&mut self, host: &dyn CreateSourceBranchPickerHost) {
        let len = self.rows(host).len() as isize;
        if self.active_index >= len {
            self.active_index = len - 1;
        }
        self.pending_update_fades = true;
    }

    pub fn select_row(
        &mut self,
        host: &mut dyn CreateSourceBranchPickerHost,
        row: &BranchRow,
    ) -> bool {
        let Some(workspace_id) = self.workspace_id.clone().filter(|id| !id.is_empty()) else {
            return false;
        };
        host.select_source(
            &workspace_id,
            &WorktreeSourcePreference {
                branch: row.branch.clone(),
                include_local_changes: row.include_local_changes.then_some(true),
            },
        );
        if host.is_mobile() {
            self.pending_close_picker = true;
        }
        true
    }

    pub fn on_search_keydown(
        &mut self,
        host: &mut dyn CreateSourceBranchPickerHost,
        key: &str,
        is_ime: bool,
    ) -> bool {
        if key != "Enter" || is_ime {
            return false;
        }
        let rows = self.rows(host);
        if let Some(row) = rows.get(self.active_index.max(0) as usize).cloned() {
            if self.active_index >= 0 {
                self.select_row(host, &row);
            }
        }
        true
    }

    pub fn on_search_navigate(
        &mut self,
        host: &dyn CreateSourceBranchPickerHost,
        key: &str,
    ) -> bool {
        let len = self.rows(host).len() as isize;
        match menu_navigation_index(key, false, self.active_index, len) {
            None => false,
            Some(next) => {
                self.active_index = next;
                self.pending_reveal = true;
                true
            }
        }
    }

    pub fn on_panel_keydown(
        &mut self,
        host: &dyn CreateSourceBranchPickerHost,
        key: &str,
        default_prevented: bool,
    ) -> bool {
        if default_prevented || (key != "ArrowDown" && key != "ArrowUp") {
            return false;
        }
        self.on_search_navigate(host, key);
        self.pending_focus_search = true;
        true
    }

    pub fn set_use_remote(
        &mut self,
        host: &mut dyn CreateSourceBranchPickerHost,
        value: bool,
    ) -> bool {
        let Some(workspace_id) = self.workspace_id.clone().filter(|id| !id.is_empty()) else {
            return false;
        };
        host.set_use_remote(&workspace_id, value);
        true
    }

    pub fn show_hover(
        &mut self,
        host: &dyn CreateSourceBranchPickerHost,
        now_ms: f64,
    ) -> bool {
        if host.is_mobile() || self.open || self.hover_deadline.is_some() {
            return false;
        }
        self.hover_deadline = Some(now_ms + HOVER_DELAY_MS as f64);
        true
    }

    pub fn hide_hover(&mut self) {
        self.hover_deadline = None;
        self.hover_open = false;
    }

    pub fn tick(
        &mut self,
        host: &dyn CreateSourceBranchPickerHost,
        now_ms: f64,
    ) -> bool {
        if self.hover_deadline.is_some_and(|deadline| deadline <= now_ms) {
            self.hover_deadline = None;
            if !self.open {
                self.hover_open = true;
                return true;
            }
        }
        let _ = host;
        false
    }

    pub fn on_unmounted(&mut self) {
        self.hide_hover();
    }

    pub fn take_pending_focus(&mut self) -> (bool, bool) {
        let focus_search = self.pending_focus_search;
        let reveal = self.pending_reveal;
        self.pending_focus_search = false;
        self.pending_reveal = false;
        (focus_search, reveal)
    }

    pub fn take_pending_update_fades(&mut self) -> bool {
        let value = self.pending_update_fades;
        self.pending_update_fades = false;
        value
    }

    pub fn take_pending_close_picker(&mut self) -> bool {
        let value = self.pending_close_picker;
        self.pending_close_picker = false;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn matches_branch_query_and_computes_scroll_fades() {
        assert!(matches_query("feature/login", "LOGIN"));
        assert!(!matches_query("main", "LOGIN"));
        assert_eq!(glyph_icon(true), "git-branch-cloud");
        assert_eq!(glyph_icon(false), "worktree-branch");
        assert!(!show_remote_names(1));
        assert!(show_remote_names(2));
        assert_eq!(scroll_fades(0.0, 100.0, 300.0), (false, true));
        assert_eq!(scroll_fades(200.0, 100.0, 300.0), (true, false));
    }
}
