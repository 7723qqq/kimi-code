//! Port of `packages/app-components/src/dialogs/ImportSessionsDialog.vue` (164 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::packages::app_core::src::api::types::{
    AppImportCandidatesResult, AppImportSessionsReport,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/ImportSessionsDialog.vue";
pub const TS_LINES: usize = 164;

pub const TS_FUNCTIONS: &[&str] = &[
    "selectedIds",
    "seedSelected",
    "refresh",
    "runImport",
    "refreshCandidateOnly",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn selected_ids(selected: &BTreeMap<String, bool>) -> Vec<String> {
    selected
        .iter()
        .filter_map(|(id, &on)| on.then(|| id.clone()))
        .collect()
}

pub fn seed_selected(candidate_ids: &[String]) -> BTreeMap<String, bool> {
    candidate_ids.iter().map(|id| (id.clone(), true)).collect()
}

pub fn import_sessions_dialog_el(
    candidates: &[(String, bool)],
    error_text: Option<&str>,
    th: Theme,
) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.));
    if let Some(err) = error_text.filter(|s| !s.is_empty()) {
        dialog = dialog.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    for (title, checked) in candidates {
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .bg(if *checked { th.accent_soft } else { th.sunken })
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_row()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().text_color(th.faint).child(if *checked { "☑" } else { "☐" }))
                .child(div().text_color(th.text).truncate().child(title.clone())),
        );
    }
    dialog
}

pub trait ImportSessionsDialogHost {
    fn list_import_candidates(&mut self) -> Result<AppImportCandidatesResult, String>;
    fn import_external_sessions(
        &mut self,
        session_ids: Option<Vec<String>>,
    ) -> Result<AppImportSessionsReport, String>;
}

#[derive(Default)]
pub struct DesktopImportSessionsDialogHost;

impl ImportSessionsDialogHost for DesktopImportSessionsDialogHost {
    fn list_import_candidates(&mut self) -> Result<AppImportCandidatesResult, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let value = host::call("listImportCandidates", serde_json::json!([]))?;
        let candidates = value.get("candidates").and_then(Value::as_array).ok_or("import candidates response requires candidates")?.iter().map(|value| {
            let sessionId = value.get("sessionId").and_then(Value::as_str).ok_or("import candidate requires sessionId")?.to_string();
            Ok(crate::packages::app_core::src::api::types::AppImportCandidate { sessionId, source: host::string(value, "source"), sourceId: host::string(value, "sourceId"), path: host::string(value, "path"), cwd: host::string(value, "cwd"), modifiedAt: host::number(value, "modifiedAt") })
        }).collect::<Result<_, String>>()?;
        Ok(AppImportCandidatesResult { candidates, alreadyImported: host::number(&value, "alreadyImported"), missingFolder: host::number(&value, "missingFolder") })
    }
    fn import_external_sessions(&mut self, session_ids: Option<Vec<String>>) -> Result<AppImportSessionsReport, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let input = session_ids.map_or_else(|| serde_json::json!({}), |ids| serde_json::json!({ "sessionIds": ids }));
        let value = host::call("importExternalSessions", serde_json::json!([input]))?;
        if !value.get("imported").is_some_and(Value::is_array) { return Err("import report requires imported".into()); }
        Ok(AppImportSessionsReport { imported: host::strings(&value, "imported"), alreadyImported: host::number(&value, "alreadyImported"), missingFolder: host::number(&value, "missingFolder"),
            inUse: host::number(&value, "inUse"), empty: host::number(&value, "empty"), unsupported: host::number(&value, "unsupported"), failed: value.get("failed").and_then(Value::as_array).cloned().unwrap_or_default() })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportSessionsDialogEvent {
    Close,
    Imported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportSessionsDialogState {
    pub open: bool,
    pub scan: Option<AppImportCandidatesResult>,
    pub selected: BTreeMap<String, bool>,
    pub loading: bool,
    pub importing: bool,
    pub error_text: Option<String>,
    pub report: Option<AppImportSessionsReport>,
    pub events: Vec<ImportSessionsDialogEvent>,
}

impl Default for ImportSessionsDialogState {
    fn default() -> Self {
        Self {
            open: false,
            scan: None,
            selected: BTreeMap::new(),
            loading: false,
            importing: false,
            error_text: None,
            report: None,
            events: Vec::new(),
        }
    }
}

impl ImportSessionsDialogState {
    pub fn new(open: bool) -> Self {
        Self { open, ..Self::default() }
    }

    pub fn sync_open(&mut self, host: &mut dyn ImportSessionsDialogHost, open: bool) -> bool {
        let opened = open && !self.open;
        self.open = open;
        if opened {
            self.refresh(host);
            return true;
        }
        false
    }

    pub fn on_mounted(&mut self, host: &mut dyn ImportSessionsDialogHost) {
        if self.open {
            self.refresh(host);
        }
    }

    pub fn refresh(&mut self, host: &mut dyn ImportSessionsDialogHost) {
        self.loading = true;
        self.error_text = None;
        self.report = None;
        match host.list_import_candidates() {
            Ok(scan) => {
                let ids: Vec<String> = scan
                    .candidates
                    .iter()
                    .map(|candidate| candidate.sessionId.clone())
                    .collect();
                self.selected = seed_selected(&ids);
                self.scan = Some(scan);
            }
            Err(error) => self.error_text = Some(error),
        }
        self.loading = false;
    }

    pub fn refresh_candidate_only(&mut self, host: &mut dyn ImportSessionsDialogHost) {
        match host.list_import_candidates() {
            Ok(scan) => self.scan = Some(scan),
            Err(error) => self.error_text = Some(error),
        }
    }

    pub fn selected_ids(&self) -> Vec<String> {
        selected_ids(&self.selected)
    }

    pub fn set_selected(&mut self, id: &str, on: bool) {
        self.selected.insert(id.to_string(), on);
    }

    pub fn run_import(
        &mut self,
        host: &mut dyn ImportSessionsDialogHost,
        session_ids: Option<Vec<String>>,
    ) -> bool {
        self.importing = true;
        self.error_text = None;
        let result = host.import_external_sessions(session_ids).and_then(|report| {
            self.refresh_candidate_only(host);
            if self.error_text.is_some() {
                Err(self.error_text.clone().unwrap_or_default())
            } else {
                Ok(report)
            }
        });
        let ok = match result {
            Ok(report) => {
                if !report.imported.is_empty() {
                    self.events.push(ImportSessionsDialogEvent::Imported);
                }
                self.report = Some(report);
                true
            }
            Err(error) => {
                self.error_text = Some(error);
                false
            }
        };
        self.importing = false;
        ok
    }

    pub fn close(&mut self) {
        self.events.push(ImportSessionsDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppImportCandidate;

    struct Host {
        scan: Result<AppImportCandidatesResult, String>,
        import: Result<AppImportSessionsReport, String>,
        imported_calls: Vec<Option<Vec<String>>>,
    }

    impl ImportSessionsDialogHost for Host {
        fn list_import_candidates(&mut self) -> Result<AppImportCandidatesResult, String> {
            self.scan.clone()
        }
        fn import_external_sessions(
            &mut self,
            session_ids: Option<Vec<String>>,
        ) -> Result<AppImportSessionsReport, String> {
            self.imported_calls.push(session_ids);
            self.import.clone()
        }
    }

    fn host() -> Host {
        Host {
            scan: Ok(AppImportCandidatesResult {
                candidates: vec![
                    AppImportCandidate { sessionId: "a".into(), ..Default::default() },
                    AppImportCandidate { sessionId: "b".into(), ..Default::default() },
                ],
                alreadyImported: 0.0,
                missingFolder: 0.0,
            }),
            import: Ok(AppImportSessionsReport {
                imported: vec!["a".into()],
                ..Default::default()
            }),
            imported_calls: Vec::new(),
        }
    }

    #[core::prelude::v1::test]
    fn seeds_all_candidates_and_filters_enabled_ids() {
        let mut map = seed_selected(&["a".into(), "b".into(), "c".into()]);
        map.insert("b".into(), false);
        assert_eq!(selected_ids(&map), vec!["a", "c"]);
    }

    #[core::prelude::v1::test]
    fn refreshes_imports_and_reports_errors() {
        let mut host = host();
        let mut state = ImportSessionsDialogState::default();
        assert!(state.sync_open(&mut host, true));
        assert_eq!(state.selected_ids(), vec!["a", "b"]);
        assert!(!state.sync_open(&mut host, true));
        state.set_selected("b", false);
        assert_eq!(state.selected_ids(), vec!["a"]);
        assert!(state.run_import(&mut host, Some(state.selected_ids())));
        assert_eq!(host.imported_calls, vec![Some(vec!["a".to_string()])]);
        assert!(state.events.contains(&ImportSessionsDialogEvent::Imported));
        assert!(state.report.is_some());
        assert!(!state.importing);

        host.import = Err("boom".into());
        assert!(!state.run_import(&mut host, None));
        assert_eq!(state.error_text.as_deref(), Some("boom"));
        host.scan = Err("offline".into());
        state.refresh(&mut host);
        assert_eq!(state.error_text.as_deref(), Some("offline"));
        state.close();
        assert_eq!(state.events.last(), Some(&ImportSessionsDialogEvent::Close));
    }
}
