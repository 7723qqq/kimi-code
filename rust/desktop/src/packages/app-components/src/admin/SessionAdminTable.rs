//! Port of `packages/app-components/src/admin/SessionAdminTable.vue` (555 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::admin::format_admin_time::{
    format_admin_time, format_admin_time_compact,
};
use crate::packages::app_core::src::lib::path_basename::path_basename;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminTable.vue";
pub const TS_LINES: usize = 555;

pub const TS_FUNCTIONS: &[&str] = &[
    "titleOf",
    "workspaceName",
    "completedText",
    "completedTextCompact",
    "selectionFlags",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn title_of(title: &str, last_prompt: Option<&str>, id: &str) -> String {
    if !title.is_empty() {
        return title.to_string();
    }
    if let Some(prompt) = last_prompt.filter(|s| !s.is_empty()) {
        return prompt.to_string();
    }
    id.chars().take(12).collect()
}

pub fn workspace_name(mapped_name: Option<&str>, cwd: &str) -> String {
    if let Some(name) = mapped_name.filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    if !cwd.is_empty() {
        path_basename(cwd)
    } else {
        "—".to_string()
    }
}

pub fn completed_text(archived: bool, timestamp_ms: f64) -> Option<String> {
    archived.then(|| format_admin_time(timestamp_ms))
}

pub fn completed_text_compact(archived: bool, timestamp_ms: f64) -> Option<String> {
    archived.then(|| format_admin_time_compact(timestamp_ms))
}

pub fn selection_flags(total_on_page: usize, selected_on_page: usize) -> (bool, bool) {
    let all = total_on_page > 0 && selected_on_page >= total_on_page;
    let partial = !all && selected_on_page > 0;
    (all, partial)
}

pub fn session_admin_table_el(
    items: &[AppSession],
    selected_ids: &HashSet<String>,
    loading: bool,
    th: Theme,
) -> Div {
    let mut table = div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .flex()
        .flex_col();
    if loading {
        return table.child(div().p(px(16.)).text_size(px(12.)).text_color(th.faint).child("Loading…"));
    }
    for session in items {
        let selected = selected_ids.contains(&session.id);
        let last_prompt = (!session.lastPrompt.is_empty()).then_some(session.lastPrompt.as_str());
        let title = title_of(&session.title, last_prompt, &session.id);
        table = table.child(
            div()
                .border_b(px(1.))
                .border_color(th.line)
                .bg(if selected { th.accent_soft } else { th.surface })
                .px(px(12.))
                .py(px(8.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .child(div().flex_none().text_color(th.faint).child(if selected { "☑" } else { "☐" }))
                .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(title))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(if session.archived { th.faint } else { th.success })
                        .child(if session.archived { "Done" } else { "Open" }),
                ),
        );
    }
    table
}

use std::collections::HashSet;

use crate::packages::app_client::src::client::admin_batch_toast::SessionAdminBatchDirection;
use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::client::types::WorkspaceView;
use crate::packages::app_core::src::lib::format_zoned_date_time::days_from_civil;
use crate::packages::app_components::src::admin::SessionAdminMenu::{
    SessionAdminMenuAction, SessionAdminMenuMode,
};
use crate::packages::app_i18n::src::i18n::Locale;

pub trait SessionAdminTableHost {
    fn selected_ids(&self) -> HashSet<String>;
    fn selected_count(&self) -> usize;
    fn open_selected_ids(&self) -> Vec<String>;
    fn done_selected_ids(&self) -> Vec<String>;
    fn all_matching(&self) -> bool;
    fn materializing_all(&self) -> bool;
    fn toggle_page_selection(&mut self, entries: &[(String, bool)]);
    fn set_selection(&mut self, entries: &[(String, bool)]);
    fn rename_session(&mut self, session_id: &str, value: &str);
    fn refresh_session_admin_sessions(&mut self);
    fn select_session(&mut self, session_id: &str);
    fn fork_session(&mut self, session_id: &str);
    fn export_session(&mut self, session_id: &str);
}

pub struct DesktopSessionAdminTableHost<'a> {
    pub live: &'a mut crate::packages::app_client::src::client::useSessionAdmin::SessionAdminLiveState,
    pub commands: DesktopCommandSender,
}

impl DesktopSessionAdminTableHost<'_> {
    fn send(&mut self, command: UiCmd) {
        if let Err(error) = self.commands.send(command) { self.live.action_error = Some(error.to_string()); }
    }
}

impl SessionAdminTableHost for DesktopSessionAdminTableHost<'_> {
    fn selected_ids(&self) -> HashSet<String> { self.live.state.selection.selected_archived_by_id.keys().cloned().collect() }
    fn selected_count(&self) -> usize { self.live.state.selection.selected_archived_by_id.len() }
    fn open_selected_ids(&self) -> Vec<String> { self.live.state.selection.selected_ids_by_archived(false) }
    fn done_selected_ids(&self) -> Vec<String> { self.live.state.selection.selected_ids_by_archived(true) }
    fn all_matching(&self) -> bool { self.live.state.selection.all_matching }
    fn materializing_all(&self) -> bool { self.live.state.materializing_all }
    fn toggle_page_selection(&mut self, entries: &[(String, bool)]) { self.live.selection_changed(); self.live.state.selection.toggle_page(entries); }
    fn set_selection(&mut self, entries: &[(String, bool)]) { self.live.selection_changed(); self.live.state.selection.set_selection(entries); }
    fn rename_session(&mut self, session_id: &str, value: &str) { self.send(UiCmd::ProfileTitle(session_id.into(), value.into(), false)); }
    fn refresh_session_admin_sessions(&mut self) { let (request, query) = self.live.begin_page(); self.send(UiCmd::SessionAdminFetch(request, query)); }
    fn select_session(&mut self, session_id: &str) { self.send(UiCmd::OpenSession(session_id.into())); }
    fn fork_session(&mut self, session_id: &str) { self.send(UiCmd::ForkSession(session_id.into())); }
    fn export_session(&mut self, session_id: &str) { self.send(UiCmd::ExportSession(session_id.into())); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionAdminTableProps {
    pub items: Vec<AppSession>,
    pub total: usize,
    pub loading: bool,
    pub workspaces: Vec<WorkspaceView>,
    pub batch_running: Option<SessionAdminBatchDirection>,
}

impl Default for SessionAdminTableProps {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            total: 0,
            loading: false,
            workspaces: Vec::new(),
            batch_running: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionAdminTableEvent {
    ArchiveSessions(Vec<String>),
    RestoreSessions(Vec<String>),
    MenuOpenAt { x: f64, y: f64 },
    MenuToggleAnchored,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionAdminTableState {
    pub props: SessionAdminTableProps,
    pub locale: Locale,
    pub renaming_id: Option<String>,
    pub rename_value: String,
    pub pending_rename_focus: bool,
    pub pending_rename_select: bool,
    pub menu_mode: SessionAdminMenuMode,
    pub menu_target: Option<AppSession>,
    pub events: Vec<SessionAdminTableEvent>,
}

impl Default for SessionAdminTableState {
    fn default() -> Self {
        Self {
            props: SessionAdminTableProps::default(),
            locale: Locale::En,
            renaming_id: None,
            rename_value: String::new(),
            pending_rename_focus: false,
            pending_rename_select: false,
            menu_mode: SessionAdminMenuMode::Single,
            menu_target: None,
            events: Vec::new(),
        }
    }
}

fn parse_iso_ms(raw: &str) -> f64 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    let (date_part, time_part) = trimmed
        .trim_end_matches('Z')
        .split_once('T')
        .unwrap_or((trimmed, "00:00:00"));
    let date_parts: Vec<i64> = date_part
        .split('-')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    let year = date_parts.first().copied().unwrap_or(0);
    let month = date_parts.get(1).copied().unwrap_or(1);
    let day = date_parts.get(2).copied().unwrap_or(1);
    let time_clean = time_part.split(['.', '+']).next().unwrap_or("00:00:00");
    let time_parts: Vec<i64> = time_clean
        .split(':')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    let hour = time_parts.first().copied().unwrap_or(0);
    let minute = time_parts.get(1).copied().unwrap_or(0);
    let second = time_parts.get(2).copied().unwrap_or(0);
    let millis = time_part
        .split_once('.')
        .and_then(|(_, rest)| rest.split(['Z', '+']).next())
        .and_then(|digits| digits.parse::<i64>().ok())
        .unwrap_or(0);
    let days = days_from_civil(year, month, day);
    (((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis) as f64
}

impl SessionAdminTableState {
    pub fn new(props: SessionAdminTableProps, locale: Locale) -> Self {
        Self { props, locale, ..Self::default() }
    }

    pub fn sync_props(&mut self, props: SessionAdminTableProps) {
        self.props = props;
    }

    fn ws_name_by_id(&self) -> std::collections::HashMap<&str, &str> {
        self.props
            .workspaces
            .iter()
            .map(|workspace| (workspace.id.as_str(), workspace.name.as_str()))
            .collect()
    }

    pub fn title_of(&self, session: &AppSession) -> String {
        title_of(
            &session.title,
            (!session.lastPrompt.is_empty()).then_some(session.lastPrompt.as_str()),
            &session.id,
        )
    }

    pub fn workspace_name(&self, session: &AppSession) -> String {
        let names = self.ws_name_by_id();
        let mapped = (!session.workspaceId.is_empty())
            .then(|| names.get(session.workspaceId.as_str()).copied())
            .flatten();
        workspace_name(mapped, &session.cwd)
    }

    fn archived_timestamp(session: &AppSession) -> f64 {
        let raw = if !session.archivedAt.is_empty() {
            session.archivedAt.as_str()
        } else {
            session.updatedAt.as_str()
        };
        parse_iso_ms(raw)
    }

    pub fn completed_text(&self, session: &AppSession) -> Option<String> {
        completed_text(session.archived, Self::archived_timestamp(session))
    }

    pub fn completed_text_compact(&self, session: &AppSession) -> Option<String> {
        completed_text_compact(session.archived, Self::archived_timestamp(session))
    }

    pub fn selection_counts(&self, host: &dyn SessionAdminTableHost) -> (usize, usize, usize) {
        (
            host.selected_count(),
            host.open_selected_ids().len(),
            host.done_selected_ids().len(),
        )
    }

    pub fn page_entries(&self) -> Vec<(String, bool)> {
        self.props
            .items
            .iter()
            .map(|session| (session.id.clone(), session.archived))
            .collect()
    }

    pub fn page_all_selected(&self, host: &dyn SessionAdminTableHost) -> bool {
        let entries = self.page_entries();
        if entries.is_empty() {
            return false;
        }
        let selected = host.selected_ids();
        entries.iter().all(|(id, _)| selected.contains(id))
    }

    pub fn page_partially_selected(&self, host: &dyn SessionAdminTableHost) -> bool {
        if self.page_all_selected(host) {
            return false;
        }
        let selected = host.selected_ids();
        self.page_entries().iter().any(|(id, _)| selected.contains(id))
    }

    pub fn toggle_page_selection(&mut self, host: &mut dyn SessionAdminTableHost) {
        let entries = self.page_entries();
        host.toggle_page_selection(&entries);
    }

    pub fn start_rename(&mut self, session: &AppSession) {
        self.renaming_id = Some(session.id.clone());
        self.rename_value = self.title_of(session);
        self.pending_rename_focus = true;
        self.pending_rename_select = true;
    }

    pub fn commit_rename(&mut self, host: &mut dyn SessionAdminTableHost, session: &AppSession) {
        if self.renaming_id.as_deref() != Some(session.id.as_str()) {
            return;
        }
        let value = self.rename_value.trim().to_string();
        self.renaming_id = None;
        if value.is_empty() || value == self.title_of(session) {
            return;
        }
        host.rename_session(&session.id, &value);
        host.refresh_session_admin_sessions();
    }

    pub fn on_rename_keydown(
        &mut self,
        host: &mut dyn SessionAdminTableHost,
        key: &str,
        session: &AppSession,
    ) -> bool {
        if key == "Enter" {
            self.commit_rename(host, session);
        } else if key == "Escape" {
            self.renaming_id = None;
        }
        true
    }

    pub fn take_pending_rename_focus(&mut self) -> (bool, bool) {
        let focus = self.pending_rename_focus;
        let select = self.pending_rename_select;
        self.pending_rename_focus = false;
        self.pending_rename_select = false;
        (focus, select)
    }

    pub fn on_row_context_menu(
        &mut self,
        host: &mut dyn SessionAdminTableHost,
        session: &AppSession,
        x: f64,
        y: f64,
    ) {
        let selected = host.selected_ids();
        if !(selected.contains(&session.id) && selected.len() > 1) {
            host.set_selection(&[(session.id.clone(), session.archived)]);
            self.menu_mode = SessionAdminMenuMode::Single;
            self.menu_target = Some(session.clone());
        } else {
            self.menu_mode = SessionAdminMenuMode::Multi;
            self.menu_target = None;
        }
        self.events.push(SessionAdminTableEvent::MenuOpenAt { x, y });
    }

    pub fn on_row_more(&mut self, session: &AppSession) {
        self.menu_mode = SessionAdminMenuMode::RowActions;
        self.menu_target = Some(session.clone());
        self.events.push(SessionAdminTableEvent::MenuToggleAnchored);
    }

    pub fn run_row_primary(&mut self, session: &AppSession) {
        if session.archived {
            self.events
                .push(SessionAdminTableEvent::RestoreSessions(vec![session.id.clone()]));
        } else {
            self.events
                .push(SessionAdminTableEvent::ArchiveSessions(vec![session.id.clone()]));
        }
    }

    pub fn on_menu_action(
        &mut self,
        host: &mut dyn SessionAdminTableHost,
        action: SessionAdminMenuAction,
    ) {
        if self.menu_mode == SessionAdminMenuMode::Multi {
            match action {
                SessionAdminMenuAction::Archive => {
                    self.events
                        .push(SessionAdminTableEvent::ArchiveSessions(host.open_selected_ids()));
                }
                SessionAdminMenuAction::Restore => {
                    self.events
                        .push(SessionAdminTableEvent::RestoreSessions(host.done_selected_ids()));
                }
                _ => {}
            }
            return;
        }
        let Some(target) = self.menu_target.clone() else {
            return;
        };
        match action {
            SessionAdminMenuAction::Open => host.select_session(&target.id),
            SessionAdminMenuAction::Rename => self.start_rename(&target),
            SessionAdminMenuAction::Fork => host.fork_session(&target.id),
            SessionAdminMenuAction::Export => host.export_session(&target.id),
            SessionAdminMenuAction::Archive => self
                .events
                .push(SessionAdminTableEvent::ArchiveSessions(vec![target.id])),
            SessionAdminMenuAction::Restore => self
                .events
                .push(SessionAdminTableEvent::RestoreSessions(vec![target.id])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_titles_workspace_fallbacks_and_header_checkbox_state() {
        assert_eq!(title_of("", Some("Hi"), "abcdefghijklmnop"), "Hi");
        assert_eq!(title_of("", None, "abcdefghijklmnop"), "abcdefghijkl");
        assert_eq!(workspace_name(Some("Repo"), "/a/b"), "Repo");
        assert_eq!(workspace_name(None, ""), "—");
        assert_eq!(selection_flags(3, 0), (false, false));
        assert_eq!(selection_flags(3, 1), (false, true));
        assert_eq!(selection_flags(3, 3), (true, false));
        assert!(completed_text(false, 1000.0).is_none());
        assert!(completed_text(true, 1000.0).is_some());
    }
}
