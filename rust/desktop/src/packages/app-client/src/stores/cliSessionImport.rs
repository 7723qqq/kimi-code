//! Port of `packages/app-client/src/stores/cliSessionImport.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;
use std::rc::Rc;

use crate::packages::app_core::src::api::types::{
    AppImportableSessionGroup, AppImportableSessionsPage, BatchSessionResponse,
    ListImportableSessionsOptions,
};
use crate::packages::app_core::src::lib::session_route::parseSessionIdOrLink;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/cliSessionImport.ts";
pub const TS_LINES: usize = 215;

pub const TS_FUNCTIONS: &[&str] = &["cliSessionImportStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("cliSessionImportStore", "function")];

pub const PAGE_SIZE: f64 = 50.0;
pub const SEARCH_DEBOUNCE_MS: f64 = 200.0;
pub const IMPORT_TARGET: &str = "desktop";
pub const IMPORT_CLIENT_KINDS: &[&str] = &["cli"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CandidateQuery {
    pub q: Option<String>,
    pub session_id: Option<String>,
}

fn query_of_input(raw: &str) -> CandidateQuery {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return CandidateQuery::default();
    }
    if trimmed.contains("://") || trimmed.starts_with("/sessions/") {
        return match parseSessionIdOrLink(trimmed) {
            Some(id) => CandidateQuery { q: None, session_id: Some(id) },
            None => CandidateQuery { q: Some(trimmed.to_string()), session_id: None },
        };
    }
    CandidateQuery { q: Some(trimmed.to_string()), session_id: None }
}

pub trait CliSessionImportApi {
    fn list_importable_sessions(
        &self,
        options: &ListImportableSessionsOptions,
    ) -> Result<AppImportableSessionsPage, String>;
    fn import_sessions(
        &self,
        ids: &[String],
        target: &str,
    ) -> Result<BatchSessionResponse, String>;
}

#[derive(Default)]
pub struct DesktopCliSessionImportApi;

impl CliSessionImportApi for DesktopCliSessionImportApi {
    fn list_importable_sessions(&self, options: &ListImportableSessionsOptions) -> Result<AppImportableSessionsPage, String> {
        use serde_json::Value;
        use crate::packages::app_core::src::api::types::AppImportableSession;
        let input = serde_json::json!({ "target": options.target, "clientKinds": options.clientKinds, "q": options.q,
            "sessionId": options.sessionId, "limit": options.limit, "cursor": options.cursor });
        let data = super::super::client::deps::get_kimi_web_api()?.call("listImportableSessions", &serde_json::json!([input]))?;
        let optional = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let groups = data.get("groups").and_then(Value::as_array).ok_or("listImportableSessions: missing groups")?.iter().map(|group| {
            let items = group.get("items").and_then(Value::as_array).ok_or("import group requires items")?.iter().map(|item| Ok(AppImportableSession {
                id: optional(item, "id").ok_or("import item requires id")?, title: optional(item, "title"), clientKind: optional(item, "clientKind"),
                workspaceId: optional(item, "workspaceId").unwrap_or_default(), cwd: optional(item, "cwd"), updatedAt: optional(item, "updatedAt").unwrap_or_default(),
                archived: item.get("archived").and_then(Value::as_bool).unwrap_or(false),
            })).collect::<Result<_, String>>()?;
            Ok(AppImportableSessionGroup { key: optional(group, "key").ok_or("import group requires key")?, cwd: optional(group, "cwd"),
                workspaceId: optional(group, "workspaceId").unwrap_or_default(), total: group.get("total").and_then(Value::as_f64).unwrap_or(0.0), items })
        }).collect::<Result<_, String>>()?;
        Ok(AppImportableSessionsPage { total: data.get("total").and_then(Value::as_f64).ok_or("listImportableSessions: missing total")?, groups, nextCursor: optional(&data, "nextCursor") })
    }
    fn import_sessions(&self, ids: &[String], target: &str) -> Result<BatchSessionResponse, String> {
        use serde_json::Value;
        use crate::packages::app_core::src::api::types::BatchSessionResult;
        let data = super::super::client::deps::get_kimi_web_api()?.call("importSessions", &serde_json::json!([ids, target]))?;
        let results = data.get("results").and_then(Value::as_array).ok_or("importSessions: missing results")?.iter().map(|result| Ok(BatchSessionResult {
            id: result.get("id").and_then(Value::as_str).ok_or("importSessions: result requires id")?.into(),
            ok: result.get("ok").and_then(Value::as_bool).ok_or("importSessions: result requires ok")?,
            error: result.get("error").cloned().unwrap_or(Value::Null),
        })).collect::<Result<_, String>>()?;
        Ok(BatchSessionResponse { results, succeeded: data.get("succeeded").and_then(Value::as_f64).ok_or("importSessions: missing succeeded")?,
            failed: data.get("failed").and_then(Value::as_f64).ok_or("importSessions: missing failed")? })
    }
}

/// Store returned by `useCliSessionImportStore`.
pub struct CliSessionImportStore {
    api: Rc<dyn CliSessionImportApi>,
    desktop_app: bool,
    candidate_count: f64,
    groups: Vec<AppImportableSessionGroup>,
    next_cursor: Option<String>,
    dialog_open: bool,
    loading: bool,
    loading_more: bool,
    load_error: bool,
    load_more_error: bool,
    importing: bool,
    list_request_seq: u64,
    search_timer: Option<CandidateQuery>,
    active_query: CandidateQuery,
    last_search_input: String,
}

impl CliSessionImportStore {
    pub fn new(
        api: Rc<dyn CliSessionImportApi>,
        is_desktop: bool,
        has_desktop_bridge: bool,
    ) -> Self {
        Self {
            api,
            desktop_app: is_desktop || has_desktop_bridge,
            candidate_count: 0.0,
            groups: Vec::new(),
            next_cursor: None,
            dialog_open: false,
            loading: false,
            loading_more: false,
            load_error: false,
            load_more_error: false,
            importing: false,
            list_request_seq: 0,
            search_timer: None,
            active_query: CandidateQuery::default(),
            last_search_input: String::new(),
        }
    }

    pub fn desktop_app(&self) -> bool { self.desktop_app }
    pub fn candidate_count(&self) -> f64 { self.candidate_count }
    pub fn groups(&self) -> &[AppImportableSessionGroup] { &self.groups }
    pub fn next_cursor(&self) -> Option<&str> { self.next_cursor.as_deref() }
    pub fn dialog_open(&self) -> bool { self.dialog_open }
    pub fn loading(&self) -> bool { self.loading }
    pub fn loading_more(&self) -> bool { self.loading_more }
    pub fn load_error(&self) -> bool { self.load_error }
    pub fn load_more_error(&self) -> bool { self.load_more_error }
    pub fn importing(&self) -> bool { self.importing }
    pub fn has_pending_search(&self) -> bool { self.search_timer.is_some() }

    fn options_for(&self, query: &CandidateQuery, cursor: Option<String>) -> ListImportableSessionsOptions {
        ListImportableSessionsOptions {
            target: IMPORT_TARGET.to_string(),
            clientKinds: Some(IMPORT_CLIENT_KINDS.iter().map(|kind| kind.to_string()).collect()),
            q: query.q.clone(),
            sessionId: query.session_id.clone(),
            limit: Some(PAGE_SIZE),
            cursor,
        }
    }

    fn fetch_first_page(&mut self, query: CandidateQuery) {
        self.list_request_seq += 1;
        let seq = self.list_request_seq;
        self.active_query = query.clone();
        self.loading = true;
        self.loading_more = false;
        self.load_error = false;
        self.load_more_error = false;
        let options = self.options_for(&query, None);
        let result = self.api.list_importable_sessions(&options);
        if seq != self.list_request_seq {
            return;
        }
        match result {
            Ok(data) => {
                self.groups = data.groups;
                self.candidate_count = data.total;
                self.next_cursor = data.nextCursor;
            }
            Err(_) => {
                self.load_error = true;
            }
        }
        if seq == self.list_request_seq {
            self.loading = false;
        }
    }

    pub fn open_dialog(&mut self) {
        if !self.desktop_app {
            return;
        }
        self.search_timer = None;
        self.last_search_input.clear();
        self.groups.clear();
        self.next_cursor = None;
        self.dialog_open = true;
        self.fetch_first_page(CandidateQuery::default());
    }

    pub fn search(&mut self, raw: &str) {
        if !self.dialog_open || raw.trim() == self.last_search_input {
            return;
        }
        self.last_search_input = raw.trim().to_string();
        let query = query_of_input(raw);
        self.loading = true;
        self.search_timer = Some(query);
    }

    /// Simulates the 200 ms debounce timer firing.
    pub fn fire_search_timer(&mut self) {
        if let Some(query) = self.search_timer.take() {
            self.fetch_first_page(query);
        }
    }

    pub fn load_more(&mut self) {
        let Some(cursor) = self.next_cursor.clone() else { return; };
        if self.loading || self.loading_more || self.importing {
            return;
        }
        let seq = self.list_request_seq;
        self.loading_more = true;
        self.load_more_error = false;
        let options = self.options_for(&self.active_query, Some(cursor));
        let result = self.api.list_importable_sessions(&options);
        if seq != self.list_request_seq {
            return;
        }
        match result {
            Ok(data) => {
                let mut merged = self.groups.clone();
                for incoming in data.groups {
                    let same_last = merged
                        .last()
                        .map(|last| last.key == incoming.key)
                        .unwrap_or(false);
                    if same_last {
                        let last = merged.last_mut().unwrap();
                        last.items.extend(incoming.items.iter().cloned());
                        last.total = incoming.total;
                    } else {
                        merged.push(incoming);
                    }
                }
                self.groups = merged;
                self.candidate_count = data.total;
                self.next_cursor = data.nextCursor;
            }
            Err(_) => {
                self.load_more_error = true;
            }
        }
        if seq == self.list_request_seq {
            self.loading_more = false;
        }
    }

    pub fn close_dialog(&mut self) {
        if self.importing {
            return;
        }
        self.search_timer = None;
        self.list_request_seq += 1;
        self.dialog_open = false;
        self.loading = false;
        self.loading_more = false;
    }

    pub fn import_sessions(&mut self, ids: &[String]) -> Result<BatchSessionResponse, String> {
        if ids.is_empty() || self.importing {
            return Ok(BatchSessionResponse { results: Vec::new(), succeeded: 0.0, failed: 0.0 });
        }
        self.importing = true;
        let result = self.api.import_sessions(ids, IMPORT_TARGET);
        match result {
            Ok(response) => {
                let succeeded_ids: HashSet<String> = response
                    .results
                    .iter()
                    .filter(|item| item.ok)
                    .map(|item| item.id.clone())
                    .collect();
                let mut next_groups = Vec::new();
                for group in &self.groups {
                    let mut next = group.clone();
                    next.items.retain(|item| !succeeded_ids.contains(&item.id));
                    if !next.items.is_empty() {
                        next_groups.push(next);
                    }
                }
                self.groups = next_groups;
                self.candidate_count = (self.candidate_count - succeeded_ids.len() as f64).max(0.0);
                if !succeeded_ids.is_empty() {
                    self.search_timer = None;
                    self.list_request_seq += 1;
                    self.dialog_open = false;
                    self.loading = false;
                    self.loading_more = false;
                }
                self.importing = false;
                Ok(response)
            }
            Err(error) => {
                self.importing = false;
                Err(error)
            }
        }
    }

    pub fn reset(&mut self) {
        self.search_timer = None;
        self.list_request_seq += 1;
        self.active_query = CandidateQuery::default();
        self.last_search_input.clear();
        self.candidate_count = 0.0;
        self.groups.clear();
        self.next_cursor = None;
        self.dialog_open = false;
        self.loading = false;
        self.loading_more = false;
        self.load_error = false;
        self.load_more_error = false;
        self.importing = false;
    }
}

/// `cliSessionImportStore()` factory.
pub fn cli_session_import_store(
    api: Rc<dyn CliSessionImportApi>,
    is_desktop: bool,
    has_desktop_bridge: bool,
) -> CliSessionImportStore {
    CliSessionImportStore::new(api, is_desktop, has_desktop_bridge)
}

fn has_candidates(total: usize) -> bool {
    total > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::{
        AppImportableSession, BatchSessionResult,
    };
    use serde_json::Value;
    use std::cell::RefCell;

    fn session(id: &str) -> AppImportableSession {
        AppImportableSession {
            id: id.into(),
            title: Some(format!("T {id}")),
            clientKind: Some("cli".into()),
            workspaceId: "w1".into(),
            cwd: Some("/repo".into()),
            updatedAt: "2025-01-01".into(),
            archived: false,
        }
    }

    struct FakeApi {
        pages: Vec<AppImportableSessionsPage>,
        calls: RefCell<Vec<(String, Option<String>, Option<String>, Option<String>)>>,
        fail_next: RefCell<bool>,
        import_result: RefCell<BatchSessionResponse>,
        imported: RefCell<Vec<(Vec<String>, String)>>,
    }

    impl CliSessionImportApi for FakeApi {
        fn list_importable_sessions(
            &self,
            options: &ListImportableSessionsOptions,
        ) -> Result<AppImportableSessionsPage, String> {
            self.calls.borrow_mut().push((
                options.target.clone(),
                options.q.clone(),
                options.sessionId.clone(),
                options.cursor.clone(),
            ));
            if *self.fail_next.borrow() {
                *self.fail_next.borrow_mut() = false;
                return Err("boom".into());
            }
            let index = if options.cursor.is_some() { 1 } else { 0 };
            Ok(self.pages.get(index.min(self.pages.len().saturating_sub(1))).cloned().unwrap_or_default())
        }
        fn import_sessions(&self, ids: &[String], target: &str) -> Result<BatchSessionResponse, String> {
            self.imported.borrow_mut().push((ids.to_vec(), target.to_string()));
            Ok(self.import_result.borrow().clone())
        }
    }

    fn page(ids: &[&str], cursor: Option<&str>, total: f64) -> AppImportableSessionsPage {
        AppImportableSessionsPage {
            total,
            groups: vec![AppImportableSessionGroup {
                key: "g1".into(),
                cwd: Some("/repo".into()),
                workspaceId: "w1".into(),
                total,
                items: ids.iter().map(|id| session(id)).collect(),
            }],
            nextCursor: cursor.map(str::to_string),
        }
    }

    fn api_with(pages: Vec<AppImportableSessionsPage>) -> Rc<FakeApi> {
        Rc::new(FakeApi {
            pages,
            calls: RefCell::new(Vec::new()),
            fail_next: RefCell::new(false),
            import_result: RefCell::new(BatchSessionResponse::default()),
            imported: RefCell::new(Vec::new()),
        })
    }

    #[test]
    fn query_parsing_matches_store_rules() {
        assert_eq!(query_of_input("  "), CandidateQuery { q: None, session_id: None });
        assert_eq!(query_of_input(" hello "), CandidateQuery { q: Some("hello".into()), session_id: None });
        assert_eq!(
            query_of_input("kimi-code://sessions/abc"),
            CandidateQuery { q: None, session_id: Some("abc".into()) }
        );
        assert_eq!(
            query_of_input("kimi-code://bad/link"),
            CandidateQuery { q: Some("kimi-code://bad/link".into()), session_id: None }
        );
    }

    #[test]
    fn dialog_search_and_pagination_flow() {
        let api = api_with(vec![page(&["a", "b"], Some("c1"), 3.0), page(&["c"], None, 3.0)]);
        let mut store = cli_session_import_store(api.clone(), false, false);
        store.open_dialog();
        assert!(!store.dialog_open());
        let mut store = cli_session_import_store(api.clone(), true, false);
        store.open_dialog();
        assert!(store.dialog_open());
        assert_eq!(store.candidate_count(), 3.0);
        assert_eq!(store.groups()[0].items.len(), 2);
        assert_eq!(store.next_cursor(), Some("c1"));

        store.search("abc");
        assert!(store.has_pending_search());
        assert!(store.loading());
        store.search("abc");
        assert!(api.calls.borrow().len() == 1);
        store.fire_search_timer();
        assert!(!store.has_pending_search());
        assert!(!store.loading());
        assert_eq!(api.calls.borrow()[1].1.as_deref(), Some("abc"));

        store.search("kimi-code://sessions/s9");
        store.fire_search_timer();
        assert_eq!(api.calls.borrow()[2].2.as_deref(), Some("s9"));

        // loadMore merges same-key group.
        store.load_more();
        assert_eq!(store.groups()[0].items.len(), 3);
        assert_eq!(store.next_cursor(), None);
        assert!(!store.loading_more());
        assert_eq!(api.calls.borrow()[3].3.as_deref(), Some("c1"));

        // Errors set flags and recover on next request.
        *api.fail_next.borrow_mut() = true;
        store.search("x");
        store.fire_search_timer();
        assert!(store.load_error());
        assert!(!store.loading());
        store.search("y");
        store.fire_search_timer();
        assert!(!store.load_error());
    }

    #[test]
    fn import_removes_succeeded_sessions_and_resets() {
        let api = api_with(vec![page(&["a", "b", "c"], Some("c1"), 3.0)]);
        *api.import_result.borrow_mut() = BatchSessionResponse {
            results: vec![
                BatchSessionResult { id: "a".into(), ok: true, error: Value::Null },
                BatchSessionResult { id: "b".into(), ok: false, error: Value::Null },
            ],
            succeeded: 1.0,
            failed: 1.0,
        };
        let mut store = cli_session_import_store(api.clone(), true, true);
        store.open_dialog();
        let result = store.import_sessions(&["a".into(), "b".into()]).unwrap();
        assert_eq!(result.succeeded, 1.0);
        assert_eq!(store.groups()[0].items.len(), 2);
        assert_eq!(store.candidate_count(), 2.0);
        assert!(!store.dialog_open());
        assert!(!store.importing());
        assert_eq!(api.imported.borrow()[0].1, "desktop");
        let empty = store.import_sessions(&[]).unwrap();
        assert_eq!(empty.results.len(), 0);
        store.reset();
        assert_eq!(store.candidate_count(), 0.0);
        assert!(store.groups().is_empty());
    }
}