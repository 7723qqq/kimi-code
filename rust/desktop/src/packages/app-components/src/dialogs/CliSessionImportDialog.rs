//! Port of `packages/app-components/src/dialogs/CliSessionImportDialog.vue` (461 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet};

use crate::packages::app_core::src::api::types::{
    AppImportableSession, AppImportableSessionGroup,
};
use crate::packages::app_core::src::lib::path_basename::basename;
use crate::packages::app_components::src::worktree::session_directory_display::shorten_home_path;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/CliSessionImportDialog.vue";
pub const TS_LINES: usize = 461;

pub const TS_FUNCTIONS: &[&str] = &[
    "groupSelectionFlags",
    "toggleSession",
    "toggleGroup",
    "displayGroups",
    "isSelected",
    "groupAllSelected",
    "groupPartiallySelected",
    "toggleCollapse",
    "close",
    "submit",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[("CliSessionImportDialogTrack", "interface")];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliSessionImportDialogTrack {
    pub candidate_count: usize,
    pub selected_count: Option<usize>,
    pub succeeded: Option<usize>,
    pub failed: Option<usize>,
}

pub fn group_selection_flags(group_ids: &[String], selected: &BTreeSet<String>) -> (bool, bool) {
    let all = !group_ids.is_empty() && group_ids.iter().all(|id| selected.contains(id));
    let partial = !all && group_ids.iter().any(|id| selected.contains(id));
    (all, partial)
}

pub fn cli_session_import_dialog_el(
    groups: &[(String, usize)],
    selected_count: usize,
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
    let mut list = div().flex().flex_col().gap(px(4.));
    for (title, count) in groups {
        list = list.child(
            div()
                .rounded(px(8.))
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.))
                .child(div().text_color(th.text).child(title.clone()))
                .child(div().text_color(th.faint).child(format!("{count}"))),
        );
    }
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().text_size(px(12.)).text_color(th.muted).child(format!("{selected_count} selected")))
        .child(list);
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

pub fn toggle_session(selected: &mut BTreeSet<String>, id: &str) {
    if !selected.remove(id) {
        selected.insert(id.to_string());
    }
}

pub fn toggle_group(selected: &mut BTreeSet<String>, group_ids: &[String]) {
    let (all, _) = group_selection_flags(group_ids, selected);
    if all {
        for id in group_ids {
            selected.remove(id);
        }
    } else {
        for id in group_ids {
            selected.insert(id.clone());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportSessionsReport {
    pub succeeded: usize,
    pub failed: usize,
    pub results: Vec<(String, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliSessionImportToast {
    pub layout: String,
    pub mode: String,
    pub title: String,
    pub variant: String,
    pub duration: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CliSessionImportEvent {
    TrackOpened(CliSessionImportDialogTrack),
    TrackCompleted(CliSessionImportDialogTrack),
    Toast(CliSessionImportToast),
}

pub trait CliSessionImportDialogHost {
    fn dialog_open(&self) -> bool;
    fn loading(&self) -> bool;
    fn importing(&self) -> bool;
    fn candidate_count(&self) -> usize;
    fn groups(&self) -> Vec<AppImportableSessionGroup>;
    fn load_error(&self) -> Option<String>;
    fn load_more_error(&self) -> Option<String>;
    fn search(&mut self, query: &str);
    fn get_fs_home(&mut self) -> Result<String, String>;
    fn close_dialog(&mut self);
    fn import_sessions(
        &mut self,
        sessions: &[AppImportableSession],
    ) -> Result<ImportSessionsReport, String>;
    fn select_session(&mut self, session_id: &str);
}

pub struct DesktopCliSessionImportDialogHost {
    pub open: bool,
    pub store: crate::packages::app_client::src::stores::cliSessionImport::CliSessionImportStore,
    pub commands: DesktopCommandSender,
}

impl DesktopCliSessionImportDialogHost {
    pub fn new(commands: DesktopCommandSender) -> Self {
        use crate::packages::app_client::src::stores::cliSessionImport::{CliSessionImportStore, DesktopCliSessionImportApi};
        Self { open: false, store: CliSessionImportStore::new(std::rc::Rc::new(DesktopCliSessionImportApi), true, true), commands }
    }
    pub fn open_dialog(&mut self) { self.open = true; self.store.open_dialog(); }
    pub fn fire_search_timer(&mut self) { self.store.fire_search_timer(); }
    pub fn load_more(&mut self) { self.store.load_more(); }
}

impl CliSessionImportDialogHost for DesktopCliSessionImportDialogHost {
    fn dialog_open(&self) -> bool { self.open && self.store.dialog_open() }
    fn loading(&self) -> bool { self.store.loading() }
    fn importing(&self) -> bool { self.store.importing() }
    fn candidate_count(&self) -> usize { self.store.candidate_count().max(0.) as usize }
    fn groups(&self) -> Vec<AppImportableSessionGroup> { self.store.groups().to_vec() }
    fn load_error(&self) -> Option<String> { self.store.load_error().then(|| t(initial_locale(), "cliSessionImport.loadFailedToast").to_string()) }
    fn load_more_error(&self) -> Option<String> { self.store.load_more_error().then(|| t(initial_locale(), "cliSessionImport.loadFailedToast").to_string()) }
    fn search(&mut self, query: &str) { self.store.search(query); }
    fn get_fs_home(&mut self) -> Result<String, String> {
        use crate::packages::app_client::src::composables::useDeviceFs::{DesktopDeviceFsApi, DeviceFsApi};
        DesktopDeviceFsApi.get_fs_home().map(|home| home.home)
    }
    fn close_dialog(&mut self) { self.store.close_dialog(); self.open = self.store.dialog_open(); }
    fn import_sessions(&mut self, sessions: &[AppImportableSession]) -> Result<ImportSessionsReport, String> {
        let result = self.store.import_sessions(&sessions.iter().map(|session| session.id.clone()).collect::<Vec<_>>())?;
        self.open = self.store.dialog_open();
        Ok(ImportSessionsReport { succeeded: result.succeeded.max(0.) as usize, failed: result.failed.max(0.) as usize, results: result.results.into_iter().map(|result| (result.id, result.ok)).collect() })
    }
    fn select_session(&mut self, session_id: &str) {
        if let Err(error) = self.commands.send(UiCmd::OpenSession(session_id.into())) { crate::packages::app_components::src::composables::desktopHost::warn(&error.to_string()); }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DirectoryGroup {
    pub key: String,
    pub name: String,
    pub path: String,
    pub sessions: Vec<AppImportableSession>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CliSessionImportDialogState {
    pub search: String,
    pub selected: BTreeMap<String, AppImportableSession>,
    pub collapsed: BTreeSet<String>,
    pub home_dir: Option<String>,
    pub tracked_open: bool,
    pub last_open: bool,
    pub last_loading: bool,
    pub last_search_sync: Option<String>,
    pub last_errors: (Option<String>, Option<String>),
    pub events: Vec<CliSessionImportEvent>,
}

impl Default for CliSessionImportDialogState {
    fn default() -> Self {
        Self {
            search: String::new(),
            selected: BTreeMap::new(),
            collapsed: BTreeSet::new(),
            home_dir: None,
            tracked_open: false,
            last_open: false,
            last_loading: false,
            last_search_sync: None,
            last_errors: (None, None),
            events: Vec::new(),
        }
    }
}

impl CliSessionImportDialogState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync_store(&mut self, host: &mut dyn CliSessionImportDialogHost) {
        let open = host.dialog_open();
        let loading = host.loading();
        if !open {
            self.tracked_open = false;
        } else {
            if !self.tracked_open {
                self.search.clear();
                self.selected.clear();
                self.collapsed.clear();
                if let Ok(home) = host.get_fs_home() {
                    self.home_dir = Some(home);
                }
            }
            if !loading && !self.tracked_open {
                self.tracked_open = true;
                self.events
                    .push(CliSessionImportEvent::TrackOpened(CliSessionImportDialogTrack {
                        candidate_count: host.candidate_count(),
                        ..Default::default()
                    }));
            }
        }
        self.last_open = open;
        self.last_loading = loading;

        if self.last_search_sync.as_deref() != Some(self.search.as_str()) {
            self.last_search_sync = Some(self.search.clone());
            let query = self.search.clone();
            host.search(&query);
        }

        let errors = (host.load_error(), host.load_more_error());
        if (errors.0.is_some() || errors.1.is_some()) && errors != self.last_errors {
            self.events.push(CliSessionImportEvent::Toast(CliSessionImportToast {
                layout: "bar".into(),
                mode: "replace".into(),
                title: t(Locale::En, "cliSessionImport.loadFailed").to_string(),
                variant: "danger".into(),
                duration: 4000,
            }));
        }
        self.last_errors = errors;
    }

    pub fn display_groups(&self, host: &dyn CliSessionImportDialogHost) -> Vec<DirectoryGroup> {
        host.groups()
            .into_iter()
            .map(|group| {
                let cwd = group.cwd.clone().unwrap_or_else(|| group.key.clone());
                DirectoryGroup {
                    key: group.key.clone(),
                    name: match group.cwd.as_deref() {
                        Some(cwd) if !cwd.is_empty() => basename(cwd),
                        _ => group.key.clone(),
                    },
                    path: shorten_home_path(&cwd, self.home_dir.as_deref()),
                    sessions: group.items,
                }
            })
            .collect()
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains_key(id)
    }

    pub fn toggle_session(&mut self, item: &AppImportableSession) {
        if self.selected.contains_key(&item.id) {
            self.selected.remove(&item.id);
        } else {
            self.selected.insert(item.id.clone(), item.clone());
        }
    }

    pub fn group_all_selected(&self, group: &DirectoryGroup) -> bool {
        !group.sessions.is_empty()
            && group
                .sessions
                .iter()
                .all(|item| self.selected.contains_key(&item.id))
    }

    pub fn group_partially_selected(&self, group: &DirectoryGroup) -> bool {
        !self.group_all_selected(group)
            && group
                .sessions
                .iter()
                .any(|item| self.selected.contains_key(&item.id))
    }

    pub fn toggle_group(&mut self, group: &DirectoryGroup) {
        if self.group_all_selected(group) {
            for item in &group.sessions {
                self.selected.remove(&item.id);
            }
        } else {
            for item in &group.sessions {
                self.selected.insert(item.id.clone(), item.clone());
            }
        }
    }

    pub fn is_collapsed(&self, key: &str) -> bool {
        self.collapsed.contains(key)
    }

    pub fn toggle_collapse(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_string());
        }
    }

    pub fn close(&mut self, host: &mut dyn CliSessionImportDialogHost) {
        host.close_dialog();
    }

    fn toast(&mut self, title: String, variant: &str, duration: u64) {
        self.events.push(CliSessionImportEvent::Toast(CliSessionImportToast {
            layout: "bar".into(),
            mode: "replace".into(),
            title,
            variant: variant.into(),
            duration,
        }));
    }

    pub fn submit(&mut self, host: &mut dyn CliSessionImportDialogHost, locale: Locale) -> bool {
        if self.selected.is_empty() || host.importing() {
            return false;
        }
        let chosen: Vec<AppImportableSession> = self.selected.values().cloned().collect();
        let candidate_count = host.candidate_count();
        match host.import_sessions(&chosen) {
            Err(_) => {
                self.toast(
                    t(locale, "cliSessionImport.importFailedToast").to_string(),
                    "danger",
                    4000,
                );
                false
            }
            Ok(result) => {
                self.events.push(CliSessionImportEvent::TrackCompleted(
                    CliSessionImportDialogTrack {
                        candidate_count,
                        selected_count: Some(chosen.len()),
                        succeeded: Some(result.succeeded),
                        failed: Some(result.failed),
                    },
                ));
                let succeeded_ids: BTreeSet<&str> = result
                    .results
                    .iter()
                    .filter(|(_, ok)| *ok)
                    .map(|(id, _)| id.as_str())
                    .collect();
                if succeeded_ids.is_empty() {
                    self.toast(
                        t(locale, "cliSessionImport.importFailedToast").to_string(),
                        "danger",
                        4000,
                    );
                    return false;
                }
                let newest_active = chosen
                    .iter()
                    .filter(|item| succeeded_ids.contains(item.id.as_str()) && !item.archived)
                    .max_by(|a, b| a.updatedAt.cmp(&b.updatedAt))
                    .cloned();
                if result.failed > 0 {
                    let title = t(locale, "cliSessionImport.importPartialFailed")
                        .replace("{succeeded}", &result.succeeded.to_string())
                        .replace("{failed}", &result.failed.to_string());
                    self.toast(title, "warning", 5000);
                } else {
                    let title = t(locale, "cliSessionImport.importedToast")
                        .replace("{n}", &result.succeeded.to_string());
                    self.toast(title, "success", 4000);
                }
                if let Some(item) = newest_active {
                    host.select_session(&item.id);
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppImportableSessionGroup;

    struct Host {
        open: bool,
        loading: bool,
        importing: bool,
        candidates: usize,
        groups: Vec<AppImportableSessionGroup>,
        load_error: Option<String>,
        more_error: Option<String>,
        searched: Vec<String>,
        home: Result<String, String>,
        closed: usize,
        import_result: Result<ImportSessionsReport, String>,
        imported: Vec<Vec<String>>,
        selected: Vec<String>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                open: true,
                loading: false,
                importing: false,
                candidates: 2,
                groups: vec![AppImportableSessionGroup {
                    key: "g".into(),
                    cwd: Some("/home/moon/proj".into()),
                    workspaceId: "w".into(),
                    total: 2.0,
                    items: vec![
                        AppImportableSession {
                            id: "s1".into(),
                            title: Some("One".into()),
                            updatedAt: "2026-01-01T00:00:00Z".into(),
                            archived: false,
                            ..Default::default()
                        },
                        AppImportableSession {
                            id: "s2".into(),
                            title: Some("Two".into()),
                            updatedAt: "2026-02-01T00:00:00Z".into(),
                            archived: false,
                            ..Default::default()
                        },
                    ],
                }],
                load_error: None,
                more_error: None,
                searched: Vec::new(),
                home: Ok("/home/moon".into()),
                closed: 0,
                import_result: Ok(ImportSessionsReport {
                    succeeded: 2,
                    failed: 0,
                    results: vec![("s1".into(), true), ("s2".into(), true)],
                }),
                imported: Vec::new(),
                selected: Vec::new(),
            }
        }
    }

    impl CliSessionImportDialogHost for Host {
        fn dialog_open(&self) -> bool {
            self.open
        }
        fn loading(&self) -> bool {
            self.loading
        }
        fn importing(&self) -> bool {
            self.importing
        }
        fn candidate_count(&self) -> usize {
            self.candidates
        }
        fn groups(&self) -> Vec<AppImportableSessionGroup> {
            self.groups.clone()
        }
        fn load_error(&self) -> Option<String> {
            self.load_error.clone()
        }
        fn load_more_error(&self) -> Option<String> {
            self.more_error.clone()
        }
        fn search(&mut self, query: &str) {
            self.searched.push(query.to_string());
        }
        fn get_fs_home(&mut self) -> Result<String, String> {
            self.home.clone()
        }
        fn close_dialog(&mut self) {
            self.closed += 1;
            self.open = false;
        }
        fn import_sessions(
            &mut self,
            sessions: &[AppImportableSession],
        ) -> Result<ImportSessionsReport, String> {
            self.imported
                .push(sessions.iter().map(|item| item.id.clone()).collect());
            self.import_result.clone()
        }
        fn select_session(&mut self, session_id: &str) {
            self.selected.push(session_id.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn manages_group_checkbox_selection_states() {
        let group = vec!["s1".to_string(), "s2".to_string()];
        let mut selected = BTreeSet::new();
        assert_eq!(group_selection_flags(&group, &selected), (false, false));
        toggle_session(&mut selected, "s1");
        assert_eq!(group_selection_flags(&group, &selected), (false, true));
        toggle_group(&mut selected, &group);
        assert_eq!(group_selection_flags(&group, &selected), (true, false));
        toggle_group(&mut selected, &group);
        assert!(selected.is_empty());
    }

    #[core::prelude::v1::test]
    fn opens_syncs_store_groups_and_scan_error_toast() {
        let mut host = Host::default();
        let mut state = CliSessionImportDialogState::new();
        state.sync_store(&mut host);
        assert!(state.tracked_open);
        assert_eq!(state.home_dir.as_deref(), Some("/home/moon"));
        assert!(matches!(
            state.events[0],
            CliSessionImportEvent::TrackOpened(ref p) if p.candidate_count == 2
        ));
        assert_eq!(host.searched, vec![""]);
        let groups = state.display_groups(&host);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "proj");
        assert_eq!(groups[0].path, "~/proj");
        assert_eq!(groups[0].sessions.len(), 2);

        state.search = "one".into();
        state.sync_store(&mut host);
        assert_eq!(host.searched.last().unwrap(), "one");
        host.load_error = Some("failed".into());
        state.sync_store(&mut host);
        assert!(matches!(
            state.events.last(),
            Some(CliSessionImportEvent::Toast(t)) if t.variant == "danger"
        ));
    }

    #[core::prelude::v1::test]
    fn selects_groups_collapses_and_submits_import_with_toasts() {
        let mut host = Host::default();
        let mut state = CliSessionImportDialogState::new();
        state.sync_store(&mut host);
        let groups = state.display_groups(&host);
        let group = &groups[0];
        assert!(!state.group_all_selected(group));
        state.toggle_session(&group.sessions[0]);
        assert!(state.group_partially_selected(group));
        state.toggle_group(group);
        assert!(state.group_all_selected(group));
        assert_eq!(state.selected_count(), 2);
        state.toggle_group(group);
        assert_eq!(state.selected_count(), 0);
        state.toggle_group(group);
        state.toggle_collapse("g");
        assert!(state.is_collapsed("g"));
        state.toggle_collapse("g");
        assert!(!state.is_collapsed("g"));

        assert!(state.submit(&mut host, Locale::En));
        assert_eq!(host.imported[0].len(), 2);
        assert_eq!(host.selected, vec!["s2".to_string()]);
        assert!(state.events.iter().any(|event| matches!(
            event,
            CliSessionImportEvent::TrackCompleted(track)
                if track.selected_count == Some(2) && track.succeeded == Some(2)
        )));
        assert!(matches!(
            state.events.last(),
            Some(CliSessionImportEvent::Toast(t)) if t.variant == "success"
        ));

        host.import_result = Ok(ImportSessionsReport {
            succeeded: 1,
            failed: 1,
            results: vec![("s1".into(), true), ("s2".into(), false)],
        });
        assert!(state.submit(&mut host, Locale::En));
        assert!(matches!(
            state.events.last(),
            Some(CliSessionImportEvent::Toast(t)) if t.variant == "warning"
        ));

        host.import_result = Ok(ImportSessionsReport {
            succeeded: 0,
            failed: 2,
            results: vec![("s1".into(), false)],
        });
        assert!(!state.submit(&mut host, Locale::En));
        assert!(matches!(
            state.events.last(),
            Some(CliSessionImportEvent::Toast(t)) if t.variant == "danger"
        ));
        state.close(&mut host);
        assert_eq!(host.closed, 1);
        state.sync_store(&mut host);
        assert!(!state.tracked_open);
        host.loading = true;
        host.open = true;
        state.sync_store(&mut host);
        assert!(!state.tracked_open);
    }
}
