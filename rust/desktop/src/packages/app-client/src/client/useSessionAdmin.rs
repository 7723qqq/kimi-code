//! Port of `packages/app-client/src/client/useSessionAdmin.ts`.
//!
//! Local-day query builders, daemon transport, cross-page selection and
//! request-scoped desktop session-management state.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::format_zoned_date_time::{days_from_civil, local_civil_from_unix_secs};

pub const TS_SOURCE: &str = "packages/app-client/src/client/useSessionAdmin.ts";
pub const TS_LINES: usize = 375;

pub const TS_FUNCTIONS: &[&str] = &[
    "dayStartMs",
    "dayEndMs",
    "buildSessionAdminQuery",
    "buildSessionAdminIdsQuery",
    "sessionAdminFiltersKey",
    "useSessionAdmin",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionAdminStatusFilter", "type"),
    ("SessionAdminFilters", "interface"),
    ("SessionAdminState", "interface"),
    ("UseSessionAdminDeps", "interface"),
    ("SessionAdminBatchOutcome", "interface"),
    ("dayStartMs", "function"),
    ("dayEndMs", "function"),
    ("buildSessionAdminQuery", "function"),
    ("buildSessionAdminIdsQuery", "function"),
    ("sessionAdminFiltersKey", "function"),
    ("useSessionAdmin", "function"),
];

pub const SESSION_ADMIN_DEFAULT_PAGE_SIZE: usize = 20;
pub const FETCH_DEBOUNCE_MS: u64 = 300;
pub const SESSION_ADMIN_IDS_PAGE_SIZE: usize = 10_000;
pub const SESSION_ADMIN_BATCH_IDS_MAX: usize = 5_000;

pub const SESSION_ADMIN_STATUS_VALUES: &[&str] = &["all", "open", "done"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminFilters {
    pub workspaceIds: Vec<String>,
    pub status: String,
    pub updatedFrom: String,
    pub updatedTo: String,
}

fn civil_to_ms(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64, millis: i64) -> i64 {
    // Local wall-clock fields to an epoch instant: subtract the local offset
    // observed by `local_civil_from_unix_secs`.
    let utc_guess = ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60 + second;
    let (local_y, local_m, local_d, guess_hh, guess_mm) = local_civil_from_unix_secs(utc_guess);
    let local_guess = ((days_from_civil(local_y, local_m as i64, local_d as i64) * 24
        + guess_hh as i64) * 60 + guess_mm as i64) * 60 + second;
    (utc_guess - (local_guess - utc_guess)) * 1000 + millis
}

fn parse_date(date: &str) -> (i64, i64, i64) {
    let parts: Vec<i64> = date.split('-').map(|part| part.trim().parse::<i64>().unwrap_or(0)).collect();
    (parts.first().copied().unwrap_or(0), parts.get(1).copied().unwrap_or(1), parts.get(2).copied().unwrap_or(1))
}

/// `dayStartMs`: local midnight of `YYYY-MM-DD`.
pub fn day_start_ms(date: &str) -> i64 {
    let (y, m, d) = parse_date(date);
    civil_to_ms(y, m, d, 0, 0, 0, 0)
}

/// `dayEndMs`: local 23:59:59.999 of `YYYY-MM-DD`.
pub fn day_end_ms(date: &str) -> i64 {
    let (y, m, d) = parse_date(date);
    civil_to_ms(y, m, d, 23, 59, 59, 999)
}

/// `new Date(ms).toISOString()`.
pub fn iso_of_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (y, m, d) = crate::packages::app_core::src::lib::format_zoned_date_time::epoch_to_ymd(days * 86_400);
    let (hh, mm, ss) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{millis:03}Z")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListSessionsInput {
    pub workspaceIds: Option<Vec<String>>,
    pub archived: String,
    pub updatedAfter: Option<String>,
    pub updatedBefore: Option<String>,
    pub sort: String,
    pub page: Option<usize>,
    pub pageSize: Option<usize>,
}

fn archived_value(status: &str) -> String {
    if status == "all" {
        "all".to_string()
    } else {
        (status == "done").to_string()
    }
}

fn time_bounds(filters: &SessionAdminFilters) -> (Option<String>, Option<String>) {
    (
        if filters.updatedFrom.is_empty() { None } else { Some(iso_of_ms(day_start_ms(&filters.updatedFrom))) },
        if filters.updatedTo.is_empty() { None } else { Some(iso_of_ms(day_end_ms(&filters.updatedTo))) },
    )
}

/// `buildSessionAdminQuery`.
pub fn build_session_admin_query(filters: &SessionAdminFilters, page: usize, page_size: usize) -> ListSessionsInput {
    let (updated_after, updated_before) = time_bounds(filters);
    ListSessionsInput {
        workspaceIds: if filters.workspaceIds.is_empty() { None } else { Some(filters.workspaceIds.clone()) },
        archived: archived_value(&filters.status),
        updatedAfter: updated_after,
        updatedBefore: updated_before,
        sort: "updated_at_desc".to_string(),
        page: Some(page),
        pageSize: Some(page_size),
    }
}

/// `buildSessionAdminIdsQuery`.
pub fn build_session_admin_ids_query(filters: &SessionAdminFilters) -> ListSessionsInput {
    let (updated_after, updated_before) = time_bounds(filters);
    ListSessionsInput {
        workspaceIds: if filters.workspaceIds.is_empty() { None } else { Some(filters.workspaceIds.clone()) },
        archived: archived_value(&filters.status),
        updatedAfter: updated_after,
        updatedBefore: updated_before,
        sort: "updated_at_desc".to_string(),
        page: None,
        pageSize: None,
    }
}

/// `sessionAdminFiltersKey`: `[sorted workspaceIds, status, from, to]` as JSON.
pub fn session_admin_filters_key(filters: &SessionAdminFilters) -> String {
    let mut workspace_ids = filters.workspaceIds.clone();
    workspace_ids.sort();
    serde_json::json!([workspace_ids, filters.status, filters.updatedFrom, filters.updatedTo]).to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionToggle {
    Added,
    Removed,
    AllMatchingCleared,
}

/// Selection state shared by the toggle/set/clear/drop entry points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionState {
    pub selected_ids: Vec<String>,
    pub selected_archived_by_id: std::collections::BTreeMap<String, bool>,
    pub all_matching: bool,
}

impl SelectionState {
    /// `toggleSelection(id)`: toggle one row; clearing the last selection also
    /// drops the all-matching flag.
    pub fn toggle(&mut self, id: &str, archived: bool) -> SelectionToggle {
        let outcome = if let Some(index) = self.selected_ids.iter().position(|existing| existing == id) {
            self.selected_ids.remove(index);
            self.selected_archived_by_id.remove(id);
            SelectionToggle::Removed
        } else {
            self.selected_ids.push(id.to_string());
            self.selected_archived_by_id.insert(id.to_string(), archived);
            SelectionToggle::Added
        };
        if self.selected_ids.is_empty() {
            self.all_matching = false;
            return SelectionToggle::AllMatchingCleared;
        }
        outcome
    }

    /// `togglePageSelection(entries)`: all selected rows on the page are
    /// removed when every entry is already selected, otherwise all are added.
    pub fn toggle_page(&mut self, entries: &[(String, bool)]) {
        let all_selected = entries.iter().all(|(id, _)| self.selected_ids.iter().any(|existing| existing == id));
        for (id, archived) in entries {
            let present = self.selected_ids.iter().position(|existing| existing == id);
            if all_selected {
                if let Some(index) = present {
                    self.selected_ids.remove(index);
                    self.selected_archived_by_id.remove(id);
                }
            } else if present.is_none() {
                self.selected_ids.push(id.clone());
                self.selected_archived_by_id.insert(id.clone(), *archived);
            }
        }
        if self.selected_ids.is_empty() {
            self.all_matching = false;
        }
    }

    pub fn set_selection(&mut self, entries: &[(String, bool)]) {
        self.selected_ids = entries.iter().map(|(id, _)| id.clone()).collect();
        self.selected_archived_by_id = entries.iter().map(|(id, archived)| (id.clone(), *archived)).collect();
        self.all_matching = false;
    }

    pub fn clear(&mut self) {
        self.selected_ids.clear();
        self.selected_archived_by_id.clear();
        self.all_matching = false;
    }

    pub fn drop_session(&mut self, id: &str) {
        if let Some(index) = self.selected_ids.iter().position(|existing| existing == id) {
            self.selected_ids.remove(index);
        }
        self.selected_archived_by_id.remove(id);
        if self.selected_ids.is_empty() {
            self.all_matching = false;
        }
    }

    /// `selectedIdsByArchived(archived)`.
    pub fn selected_ids_by_archived(&self, archived: bool) -> Vec<String> {
        self.selected_ids
            .iter()
            .filter(|id| self.selected_archived_by_id.get(*id).copied() == Some(archived))
            .cloned()
            .collect()
    }

    /// `selectAllMatching` guard: skip while already materializing.
    pub fn can_materialize_all(&self, materializing: bool) -> bool {
        !self.all_matching && !materializing
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminItem {
    pub id: String,
    pub archived: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminListPage {
    pub items: Vec<SessionAdminItem>,
    pub total: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminIdsPage {
    pub items: Vec<SessionAdminItem>,
    pub has_more: bool,
    pub next_page_token: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminBatchResponse {
    pub ok_ids: Vec<String>,
    pub succeeded: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminBatchOutcome {
    pub ok_ids: Vec<String>,
    pub succeeded: usize,
    pub failed: usize,
}

pub trait SessionAdminApi {
    fn list_sessions(&self, query: &ListSessionsInput) -> Result<SessionAdminListPage, String>;
    fn list_session_ids(&self, query: &ListSessionsInput, page_size: usize, page_token: Option<&str>) -> Result<SessionAdminIdsPage, String>;
    fn archive_sessions(&self, ids: &[String]) -> Result<SessionAdminBatchResponse, String>;
    fn restore_sessions(&self, ids: &[String]) -> Result<SessionAdminBatchResponse, String>;
    fn list_unseen_workspaces(&mut self, items: &[SessionAdminItem]) -> Result<(), String>;
}

pub struct DesktopSessionAdminApi {
    pub http: crate::prelude::Http,
}

impl SessionAdminApi for DesktopSessionAdminApi {
    fn list_sessions(&self, query: &ListSessionsInput) -> Result<SessionAdminListPage, String> {
        let data = crate::api::request_session_admin_list(&self.http, query, None)?;
        let items = parse_session_admin_items(&data)?;
        let total = data.get("total").and_then(serde_json::Value::as_u64).map(|n| n as usize).unwrap_or(items.len());
        Ok(SessionAdminListPage { items, total })
    }
    fn list_session_ids(&self, query: &ListSessionsInput, page_size: usize, page_token: Option<&str>) -> Result<SessionAdminIdsPage, String> {
        let data = crate::api::request_session_admin_list(&self.http, query, Some((page_size, page_token)))?;
        Ok(SessionAdminIdsPage {
            items: parse_session_admin_items(&data)?,
            has_more: data.get("has_more").and_then(serde_json::Value::as_bool)
                .ok_or_else(|| "session admin ids response is missing has_more".to_string())?,
            next_page_token: data.get("next_page_token").and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
        })
    }
    fn archive_sessions(&self, ids: &[String]) -> Result<SessionAdminBatchResponse, String> {
        parse_session_admin_batch(ids, &crate::api::archive_sessions(&self.http, ids)?)
    }
    fn restore_sessions(&self, ids: &[String]) -> Result<SessionAdminBatchResponse, String> {
        parse_session_admin_batch(ids, &crate::api::restore_sessions(&self.http, ids)?)
    }
    fn list_unseen_workspaces(&mut self, _items: &[SessionAdminItem]) -> Result<(), String> {
        crate::api::fetch_session_admin_workspaces(&self.http).map(|_| ())
    }
}

pub fn parse_session_admin_items(data: &serde_json::Value) -> Result<Vec<SessionAdminItem>, String> {
    data.get("items").and_then(serde_json::Value::as_array)
        .ok_or_else(|| "session admin response is missing items".to_string())?
        .iter().map(|item| {
            let id = item.get("id").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty())
                .ok_or_else(|| "session admin response contains an invalid session id".to_string())?;
            let archived = item.get("archived").and_then(serde_json::Value::as_bool)
                .ok_or_else(|| format!("session admin response is missing archived for {id}"))?;
            Ok(SessionAdminItem { id: id.to_string(), archived })
        }).collect()
}

pub fn parse_session_admin_batch(ids: &[String], data: &serde_json::Value) -> Result<SessionAdminBatchResponse, String> {
    let results = data.get("results").and_then(serde_json::Value::as_array)
        .ok_or_else(|| "session admin batch response is missing results".to_string())?;
    let mut by_id = std::collections::BTreeMap::new();
    for result in results {
        if let Some(id) = result.get("id").and_then(serde_json::Value::as_str) {
            let ok = result.get("ok").and_then(serde_json::Value::as_bool) == Some(true);
            by_id.entry(id).and_modify(|previous| *previous = false).or_insert(ok);
        }
    }
    let ids: std::collections::BTreeSet<_> = ids.iter().cloned().collect();
    let ok_ids: Vec<_> = ids.iter().filter(|id| by_id.get(id.as_str()) == Some(&true)).cloned().collect();
    Ok(SessionAdminBatchResponse { succeeded: ok_ids.len(), failed: ids.len() - ok_ids.len(), ok_ids })
}

pub fn collect_session_admin_ids(api: &dyn SessionAdminApi, query: &ListSessionsInput) -> Result<Vec<SessionAdminItem>, String> {
    let mut collected = std::collections::BTreeMap::new();
    let mut tokens = std::collections::BTreeSet::new();
    let mut token: Option<String> = None;
    loop {
        let page = api.list_session_ids(query, SESSION_ADMIN_IDS_PAGE_SIZE, token.as_deref())?;
        let before = collected.len();
        for item in page.items { collected.insert(item.id.clone(), item); }
        if !page.has_more { break; }
        if collected.len() == before { return Err("session admin ids response made no progress".into()); }
        let next = page.next_page_token.filter(|value| !value.is_empty())
            .ok_or_else(|| "session admin ids response has_more without next_page_token".to_string())?;
        if !tokens.insert(next.clone()) { return Err("session admin ids cursor did not advance".into()); }
        token = Some(next);
    }
    Ok(collected.into_values().collect())
}

pub trait UseSessionAdminDeps {
    fn push_operation_failure(&mut self, operation: &str, err: &str);
    fn apply_sessions_archived_locally(&mut self, ids: &[String], archived: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopUseSessionAdminDeps {
    pub failures: Vec<(String, String)>,
    pub archived_ids: std::collections::BTreeSet<String>,
}

impl UseSessionAdminDeps for DesktopUseSessionAdminDeps {
    fn push_operation_failure(&mut self, operation: &str, err: &str) {
        self.failures.push((operation.to_string(), err.to_string()));
    }
    fn apply_sessions_archived_locally(&mut self, ids: &[String], archived: bool) {
        for id in ids {
            if archived {
                self.archived_ids.insert(id.clone());
            } else {
                self.archived_ids.remove(id);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionAdminState {
    pub filters: SessionAdminFilters,
    pub page: usize,
    pub page_size: usize,
    pub items: Vec<SessionAdminItem>,
    pub total: usize,
    pub loading: bool,
    pub seeded: bool,
    pub selection: SelectionState,
    pub materializing_all: bool,
    pub request_serial: u64,
    pub pending_debounce_ms: Option<u64>,
}

impl Default for SessionAdminState {
    fn default() -> Self {
        Self {
            filters: SessionAdminFilters {
                workspaceIds: Vec::new(),
                status: "all".to_string(),
                updatedFrom: String::new(),
                updatedTo: String::new(),
            },
            page: 1,
            page_size: SESSION_ADMIN_DEFAULT_PAGE_SIZE,
            items: Vec::new(),
            total: 0,
            loading: false,
            seeded: false,
            selection: SelectionState::default(),
            materializing_all: false,
            request_serial: 0,
            pending_debounce_ms: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionAdminRequest {
    pub scope: String,
    pub serial: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionAdminConfirmation {
    pub archived: bool,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SessionAdminLiveState {
    pub scope: String,
    pub state: SessionAdminState,
    pub draft: SessionAdminFilters,
    pub time_preset: String,
    pub workspace_menu_open: bool,
    pub rows: Vec<serde_json::Value>,
    pub workspaces: Vec<serde_json::Value>,
    pub error: Option<String>,
    pub action_error: Option<String>,
    pub confirmation: Option<SessionAdminConfirmation>,
    pub receipt: Option<(bool, SessionAdminBatchResponse)>,
    pub running: Option<(SessionAdminRequest, SessionAdminConfirmation)>,
    sequence: u64,
    page_request: Option<SessionAdminRequest>,
    ids_request: Option<(SessionAdminRequest, u64, u64, String)>,
    selection_revision: u64,
}

impl Default for SessionAdminLiveState {
    fn default() -> Self {
        let state = SessionAdminState::default();
        Self {
            scope: String::new(), draft: state.filters.clone(), state,
            time_preset: "all".into(), workspace_menu_open: false, rows: Vec::new(), workspaces: Vec::new(),
            error: None, action_error: None, confirmation: None, receipt: None, running: None,
            sequence: 0, page_request: None, ids_request: None, selection_revision: 0,
        }
    }
}

impl SessionAdminLiveState {
    pub fn bind(&mut self, scope: &str) {
        if self.scope == scope { return; }
        let sequence = self.sequence + 1;
        *self = Self { scope: scope.into(), sequence, ..Default::default() };
        self.draft = self.state.filters.clone();
        self.time_preset = "all".into();
    }

    fn request(&mut self) -> SessionAdminRequest {
        self.sequence += 1;
        SessionAdminRequest { scope: self.scope.clone(), serial: self.sequence }
    }

    pub fn begin_page(&mut self) -> (SessionAdminRequest, ListSessionsInput) {
        let request = self.request();
        self.state.request_serial = request.serial;
        self.page_request = Some(request.clone());
        self.cancel_ids();
        self.state.seeded = true;
        self.state.loading = true;
        self.error = None;
        (request, build_session_admin_query(&self.state.filters, self.state.page, self.state.page_size))
    }

    pub fn receive_page(&mut self, request: &SessionAdminRequest, result: Result<serde_json::Value, String>) -> bool {
        if request.scope != self.scope || self.page_request.as_ref() != Some(request) { return false; }
        self.page_request = None;
        self.state.loading = false;
        let result = result.and_then(|data| {
            let items = parse_session_admin_items(&data)?;
            Ok((data, items))
        });
        match result {
            Ok((data, items)) => {
                self.state.total = data.get("total").and_then(serde_json::Value::as_u64).map(|n| n as usize).unwrap_or(items.len());
                for item in &items {
                    if self.state.selection.selected_archived_by_id.contains_key(&item.id) {
                        self.state.selection.selected_archived_by_id.insert(item.id.clone(), item.archived);
                    }
                }
                self.state.items = items;
                self.rows = data.get("items").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
                self.workspaces = data.get("workspaces").and_then(|ws| ws.get("items")).and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
                let max_page = self.state.total.div_ceil(self.state.page_size.max(1)).max(1);
                if self.state.page > max_page {
                    self.state.page = max_page;
                    return true;
                }
            }
            Err(error) => { self.error = Some(error); }
        }
        false
    }

    pub fn apply_filters(&mut self, filters: SessionAdminFilters) {
        if session_admin_filters_key(&self.state.filters) != session_admin_filters_key(&filters) && self.state.selection.all_matching {
            self.state.selection.clear();
        }
        self.selection_changed();
        self.action_error = None;
        self.receipt = None;
        self.state.filters = filters;
        self.state.page = 1;
        self.rows.clear();
        self.state.items.clear();
    }

    pub fn cancel_ids(&mut self) {
        self.ids_request = None;
        self.state.materializing_all = false;
    }

    pub fn selection_changed(&mut self) {
        self.selection_revision += 1;
        self.cancel_ids();
        self.state.selection.all_matching = false;
        self.confirmation = None;
    }

    pub fn begin_ids(&mut self) -> Option<(SessionAdminRequest, ListSessionsInput)> {
        if self.running.is_some() || self.state.loading || !self.state.selection.can_materialize_all(self.state.materializing_all) { return None; }
        let request = self.request();
        self.ids_request = Some((request.clone(), self.state.request_serial, self.selection_revision, session_admin_filters_key(&self.state.filters)));
        self.state.materializing_all = true;
        self.action_error = None;
        Some((request, build_session_admin_ids_query(&self.state.filters)))
    }

    pub fn receive_ids(&mut self, request: &SessionAdminRequest, result: Result<Vec<SessionAdminItem>, String>) -> bool {
        let Some((expected, page_serial, selection_revision, filters)) = &self.ids_request else { return false; };
        if expected != request || request.scope != self.scope || *page_serial != self.state.request_serial
            || *selection_revision != self.selection_revision || *filters != session_admin_filters_key(&self.state.filters) { return false; }
        self.cancel_ids();
        match result {
            Ok(items) => {
                for item in items {
                    if !self.state.selection.selected_archived_by_id.contains_key(&item.id) {
                        self.state.selection.selected_ids.push(item.id.clone());
                    }
                    self.state.selection.selected_archived_by_id.insert(item.id, item.archived);
                }
                self.state.selection.all_matching = true;
            }
            Err(error) => self.action_error = Some(error),
        }
        true
    }

    pub fn confirm(&mut self, archived: bool, ids: Vec<String>) {
        if self.running.is_some() || self.state.loading || self.state.materializing_all || ids.is_empty() { return; }
        self.confirmation = Some(SessionAdminConfirmation { archived, ids });
        self.receipt = None;
        self.action_error = None;
    }

    pub fn begin_action(&mut self) -> Option<(SessionAdminRequest, SessionAdminConfirmation)> {
        if self.running.is_some() || self.state.loading || self.state.materializing_all || self.error.is_some() { return None; }
        let confirmation = self.confirmation.take()?;
        if confirmation.ids.is_empty() { return None; }
        let request = self.request();
        self.cancel_ids();
        self.running = Some((request.clone(), confirmation.clone()));
        Some((request, confirmation))
    }

    pub fn receive_action(&mut self, request: &SessionAdminRequest, result: Result<serde_json::Value, String>) -> bool {
        let Some((expected, confirmation)) = self.running.clone() else { return false; };
        if expected != *request || request.scope != self.scope { return false; }
        self.running = None;
        match result.and_then(|data| {
            let outcome = parse_session_admin_batch(&confirmation.ids, &data)?;
            let errors: Vec<_> = data.get("results").and_then(serde_json::Value::as_array).into_iter().flatten()
                .filter(|row| row.get("ok").and_then(serde_json::Value::as_bool) != Some(true))
                .filter_map(|row| row.get("error").and_then(|e| e.get("message")).and_then(serde_json::Value::as_str))
                .map(str::to_string).collect();
            Ok((outcome, errors))
        }) {
            Ok((outcome, errors)) => {
                for id in &outcome.ok_ids { self.state.selection.drop_session(id); }
                self.state.selection.all_matching = false;
                if !errors.is_empty() { self.action_error = Some(errors.join("; ")); }
                self.receipt = Some((confirmation.archived, outcome));
            }
            Err(error) => {
                self.action_error = Some(error);
                self.receipt = Some((confirmation.archived, SessionAdminBatchResponse { failed: confirmation.ids.len(), ..Default::default() }));
            }
        }
        true
    }
}

pub fn valid_session_admin_dates(filters: &SessionAdminFilters) -> bool {
    let valid = |date: &str| {
        if date.is_empty() { return true; }
        if date.len() != 10 || date.as_bytes()[4] != b'-' || date.as_bytes()[7] != b'-'
            || !date.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit()) { return false; }
        let (y, m, d) = parse_date(date);
        if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) { return false; }
        crate::packages::app_core::src::lib::format_zoned_date_time::epoch_to_ymd(days_from_civil(y, m, d) * 86_400) == (y, m as u32, d as u32)
    };
    valid(&filters.updatedFrom) && valid(&filters.updatedTo)
        && (filters.updatedFrom.is_empty() || filters.updatedTo.is_empty() || filters.updatedFrom <= filters.updatedTo)
}

pub struct SessionAdminController {
    pub state: SessionAdminState,
}

impl Default for SessionAdminController {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionAdminController {
    pub fn new() -> Self {
        Self { state: SessionAdminState::default() }
    }

    pub fn fetch_now(&mut self, api: &mut dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        self.state.pending_debounce_ms = None;
        self.state.request_serial += 1;
        let serial = self.state.request_serial;
        self.state.loading = true;
        let query = build_session_admin_query(&self.state.filters, self.state.page, self.state.page_size);
        match api.list_sessions(&query) {
            Ok(page) => {
                if serial != self.state.request_serial {
                    return;
                }
                self.state.total = page.total;
                if let Err(error) = api.list_unseen_workspaces(&page.items) {
                    deps.push_operation_failure("sessionAdmin", &error);
                    self.state.loading = false;
                    return;
                }
                for item in &page.items {
                    if self.state.selection.selected_archived_by_id.contains_key(&item.id) {
                        self.state.selection.selected_archived_by_id.insert(item.id.clone(), item.archived);
                    }
                }
                self.state.items = page.items;
                let max_page = (self.state.total.div_ceil(self.state.page_size.max(1))).max(1);
                if self.state.page > max_page {
                    self.state.page = max_page;
                    self.fetch_now(api, deps);
                    return;
                }
                self.state.loading = false;
            }
            Err(err) => {
                if serial != self.state.request_serial {
                    return;
                }
                deps.push_operation_failure("sessionAdmin", &err);
                self.state.loading = false;
            }
        }
    }

    pub fn schedule_fetch(&mut self) {
        self.state.pending_debounce_ms = Some(FETCH_DEBOUNCE_MS);
    }

    pub fn ensure_seeded(&mut self, api: &mut dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        if self.state.seeded {
            return;
        }
        self.state.seeded = true;
        self.fetch_now(api, deps);
    }

    pub fn refresh(&mut self, api: &mut dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        self.fetch_now(api, deps);
    }

    pub fn apply_filters(&mut self, filters: SessionAdminFilters, api: &mut dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        if self.state.selection.all_matching
            && session_admin_filters_key(&filters) != session_admin_filters_key(&self.state.filters)
        {
            self.clear_selection();
        }
        self.state.filters = filters;
        self.state.page = 1;
        self.state.seeded = true;
        self.fetch_now(api, deps);
    }

    pub fn set_workspace_ids(&mut self, ids: Vec<String>) {
        if self.state.selection.all_matching {
            self.clear_selection();
        }
        self.state.filters.workspaceIds = ids;
        self.state.page = 1;
        self.schedule_fetch();
    }

    pub fn set_status(&mut self, status: &str) {
        if self.state.selection.all_matching {
            self.clear_selection();
        }
        self.state.filters.status = status.to_string();
        self.state.page = 1;
        self.schedule_fetch();
    }

    pub fn set_time_range(&mut self, from: String, to: String) {
        if self.state.selection.all_matching {
            self.clear_selection();
        }
        self.state.filters.updatedFrom = from;
        self.state.filters.updatedTo = to;
        self.state.page = 1;
        self.schedule_fetch();
    }

    pub fn set_page(&mut self, page: usize) {
        if page == self.state.page {
            return;
        }
        self.state.page = page;
        self.schedule_fetch();
    }

    pub fn set_page_size(&mut self, page_size: usize) {
        if page_size == self.state.page_size {
            return;
        }
        self.state.page_size = page_size;
        self.state.page = 1;
        self.schedule_fetch();
    }

    pub fn toggle_selection(&mut self, id: &str, archived: bool) -> SelectionToggle {
        self.state.selection.toggle(id, archived)
    }

    pub fn toggle_page_selection(&mut self, entries: &[(String, bool)]) {
        self.state.selection.toggle_page(entries);
    }

    pub fn set_selection(&mut self, entries: &[(String, bool)]) {
        self.state.selection.set_selection(entries);
    }

    pub fn clear_selection(&mut self) {
        self.state.selection.clear();
    }

    pub fn drop_session(&mut self, id: &str, api: &mut dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        self.state.request_serial += 1;
        self.state.loading = false;
        self.state.items.retain(|item| item.id != id);
        self.state.selection.drop_session(id);
        if self.state.seeded {
            self.fetch_now(api, deps);
        }
    }

    pub fn select_all_matching(&mut self, api: &dyn SessionAdminApi, deps: &mut dyn UseSessionAdminDeps) {
        if !self.state.selection.can_materialize_all(self.state.materializing_all) {
            return;
        }
        self.state.materializing_all = true;
        let serial_at_start = self.state.request_serial;
        let input = build_session_admin_ids_query(&self.state.filters);
        let key_at_start = session_admin_filters_key(&self.state.filters);
        match collect_session_admin_ids(api, &input) {
            Ok(collected) => {
                if session_admin_filters_key(&self.state.filters) == key_at_start
                    && serial_at_start == self.state.request_serial
                {
                    for item in collected {
                        if !self.state.selection.selected_ids.iter().any(|existing| existing == &item.id) {
                            self.state.selection.selected_ids.push(item.id.clone());
                        }
                        self.state.selection.selected_archived_by_id.insert(item.id, item.archived);
                    }
                    self.state.selection.all_matching = true;
                }
            }
            Err(err) => deps.push_operation_failure("sessionAdmin", &err),
        }
        self.state.materializing_all = false;
    }

    pub fn selected_ids_by_archived(&self, archived: bool) -> Vec<String> {
        self.state.selection.selected_ids_by_archived(archived)
    }

    pub fn run_batch(
        &mut self,
        ids: &[String],
        archived: bool,
        api: &mut dyn SessionAdminApi,
        deps: &mut dyn UseSessionAdminDeps,
    ) -> SessionAdminBatchOutcome {
        let mut ok_ids = Vec::new();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut offset = 0usize;
        while offset < ids.len() {
            let end = (offset + SESSION_ADMIN_BATCH_IDS_MAX).min(ids.len());
            let chunk = &ids[offset..end];
            let res = if archived {
                api.archive_sessions(chunk)
            } else {
                api.restore_sessions(chunk)
            };
            match res {
                Ok(batch) => {
                    ok_ids.extend(batch.ok_ids);
                    succeeded += batch.succeeded;
                    failed += batch.failed;
                }
                Err(err) => {
                    failed += ids.len() - offset;
                    deps.push_operation_failure(if archived { "archiveSessions" } else { "restoreSessions" }, &err);
                    break;
                }
            }
            offset = end;
        }
        if !ok_ids.is_empty() {
            deps.apply_sessions_archived_locally(&ok_ids, archived);
            for id in &ok_ids {
                self.state.selection.drop_session(id);
            }
            self.refresh(api, deps);
        }
        SessionAdminBatchOutcome { ok_ids, succeeded, failed }
    }

    pub fn archive_sessions(
        &mut self,
        ids: &[String],
        api: &mut dyn SessionAdminApi,
        deps: &mut dyn UseSessionAdminDeps,
    ) -> SessionAdminBatchOutcome {
        self.run_batch(ids, true, api, deps)
    }

    pub fn restore_sessions(
        &mut self,
        ids: &[String],
        api: &mut dyn SessionAdminApi,
        deps: &mut dyn UseSessionAdminDeps,
    ) -> SessionAdminBatchOutcome {
        self.run_batch(ids, false, api, deps)
    }
}

pub fn create_session_admin() -> SessionAdminController {
    SessionAdminController::new()
}

pub fn use_session_admin() -> SessionAdminController {
    SessionAdminController::new()
}

#[cfg(test)]
mod session_admin_live_tests {
    use super::*;
    use serde_json::{json, Value};
    use std::cell::RefCell;
    use std::collections::VecDeque;

    fn row(id: &str, archived: bool) -> SessionAdminItem { SessionAdminItem { id: id.into(), archived } }

    fn page(items: &[(&str, bool)], total: usize) -> Value {
        json!({ "items": items.iter().map(|(id, archived)| json!({ "id": id, "archived": archived })).collect::<Vec<_>>(), "total": total, "workspaces": { "items": [] } })
    }

    fn seeded() -> SessionAdminLiveState {
        let mut live = SessionAdminLiveState::default();
        live.bind("server-a");
        let (request, _) = live.begin_page();
        live.receive_page(&request, Ok(page(&[("open", false), ("done", true)], 2001)));
        live
    }

    #[core::prelude::v1::test]
    fn local_day_bounds_roundtrip_across_utc_midnight() {
        for date in ["2026-01-02", "2026-12-30"] {
            let (year, month, day) = parse_date(date);
            let start = day_start_ms(date);
            let end = day_end_ms(date);
            assert_eq!(local_civil_from_unix_secs(start / 1000), (year, month as u32, day as u32, 0, 0));
            assert_eq!(local_civil_from_unix_secs(end / 1000), (year, month as u32, day as u32, 23, 59));
            assert_eq!(end - start, 86_399_999);
        }
    }

    #[core::prelude::v1::test]
    fn builds_server_page_and_filtered_ids_paths() {
        let filters = SessionAdminFilters { workspaceIds: vec!["project/one".into(), "project&two".into()], status: "done".into(), updatedFrom: "2026-01-02".into(), updatedTo: "2026-01-03".into() };
        let query = build_session_admin_query(&filters, 75, 20);
        let path = crate::api::session_admin_list_path(&query, None);
        assert!(path.contains("page=75&page_size=20"));
        assert!(path.contains("workspace_id=project%2Fone&workspace_id=project%26two"));
        assert!(path.contains("archived=true&sort=updated_at_desc&hosts=include"));
        assert!(path.contains(&format!("updated_after={}", crate::pathEncoding::url_escape_segment(query.updatedAfter.as_deref().unwrap()))));
        assert!(path.contains(&format!("updated_before={}", crate::pathEncoding::url_escape_segment(query.updatedBefore.as_deref().unwrap()))));
        assert!(!path.contains("page_token="));
        let ids = crate::api::session_admin_list_path(&build_session_admin_ids_query(&filters), Some((10_000, Some("next+/="))));
        assert!(ids.contains("fields=id%2Carchived&page_size=10000&page_token=next%2B%2F%3D"));
        assert!(!ids.contains("&page="));
    }

    #[core::prelude::v1::test]
    fn live_page_ignores_late_responses_and_retries_errors() {
        let mut live = SessionAdminLiveState::default();
        live.bind("server-a");
        let (first, _) = live.begin_page();
        live.state.page = 2;
        let (second, query) = live.begin_page();
        assert_eq!(query.page, Some(2));
        assert!(!live.receive_page(&first, Ok(page(&[("late", false)], 1))));
        assert!(live.state.loading && live.rows.is_empty());
        live.receive_page(&second, Err("offline".into()));
        assert_eq!(live.error.as_deref(), Some("offline"));
        assert!(!live.state.loading);
        let (retry, _) = live.begin_page();
        assert!(live.error.is_none() && live.state.loading);
        live.receive_page(&retry, Ok(page(&[("current", false)], 1610)));
        assert_eq!(live.rows.len(), 1);
        assert_eq!((live.state.page, live.state.total), (2, 1610));
        live.bind("server-b");
        assert!(!live.receive_page(&retry, Ok(page(&[("other-server", false)], 100))));
        assert!(live.rows.is_empty());
    }

    #[core::prelude::v1::test]
    fn cross_page_selection_keeps_archived_and_clamps_empty_page() {
        let mut live = seeded();
        live.state.selection.toggle("open", false);
        live.state.selection.toggle("done", true);
        live.state.page = 2;
        let (request, _) = live.begin_page();
        live.receive_page(&request, Ok(page(&[("next", false)], 2001)));
        live.state.selection.toggle("next", false);
        assert_eq!(live.state.selection.selected_ids_by_archived(true), vec!["done"]);
        assert_eq!(live.state.selection.selected_ids_by_archived(false), vec!["open", "next"]);
        let (refresh, _) = live.begin_page();
        live.receive_page(&refresh, Ok(page(&[("open", true)], 2001)));
        assert_eq!(live.state.selection.selected_ids_by_archived(true), vec!["open", "done"]);
        live.state.page = 110;
        let (empty, _) = live.begin_page();
        assert!(live.receive_page(&empty, Ok(page(&[], 0))));
        assert_eq!(live.state.page, 1);
        let (clamped, query) = live.begin_page();
        assert_eq!(query.page, Some(1));
        assert!(!live.receive_page(&clamped, Ok(page(&[], 0))));
    }

    #[core::prelude::v1::test]
    fn ids_result_cannot_revive_cleared_or_new_filter_selection() {
        let mut live = seeded();
        let (request, _) = live.begin_ids().unwrap();
        live.selection_changed();
        live.state.selection.clear();
        assert!(!live.receive_ids(&request, Ok(vec![row("late", false)])));
        assert!(live.state.selection.selected_ids.is_empty());
        let (old_filters, _) = live.begin_ids().unwrap();
        live.apply_filters(SessionAdminFilters { status: "done".into(), ..Default::default() });
        assert!(!live.receive_ids(&old_filters, Ok(vec![row("wrong-filter", false)])));
        let (page_request, _) = live.begin_page();
        live.receive_page(&page_request, Ok(page(&[("done", true)], 1)));
        let (all, _) = live.begin_ids().unwrap();
        assert!(live.receive_ids(&all, Ok(vec![row("done", true)])));
        assert!(live.state.selection.all_matching);
        live.apply_filters(SessionAdminState::default().filters);
        assert!(live.state.selection.selected_ids.is_empty());
        assert!(!live.state.selection.all_matching);
        let (late_page_ids, _) = live.begin_ids().unwrap();
        live.state.page = 2;
        let (next_page, _) = live.begin_page();
        assert!(!live.receive_ids(&late_page_ids, Ok(vec![row("old-page", false)])));
        live.receive_page(&next_page, Ok(page(&[("new-page", false)], 100)));
        assert!(live.state.selection.selected_ids.is_empty());
    }

    struct IdsApi {
        pages: RefCell<VecDeque<Result<SessionAdminIdsPage, String>>>,
        tokens: RefCell<Vec<Option<String>>>,
    }

    impl IdsApi {
        fn new(pages: Vec<Result<SessionAdminIdsPage, String>>) -> Self {
            Self { pages: RefCell::new(pages.into()), tokens: RefCell::new(Vec::new()) }
        }
    }

    impl SessionAdminApi for IdsApi {
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<SessionAdminListPage, String> { Err("unexpected list".into()) }
        fn list_session_ids(&self, _: &ListSessionsInput, page_size: usize, token: Option<&str>) -> Result<SessionAdminIdsPage, String> {
            assert_eq!(page_size, SESSION_ADMIN_IDS_PAGE_SIZE);
            self.tokens.borrow_mut().push(token.map(str::to_string));
            self.pages.borrow_mut().pop_front().expect("unexpected ids request")
        }
        fn archive_sessions(&self, _: &[String]) -> Result<SessionAdminBatchResponse, String> { Err("unexpected archive".into()) }
        fn restore_sessions(&self, _: &[String]) -> Result<SessionAdminBatchResponse, String> { Err("unexpected restore".into()) }
        fn list_unseen_workspaces(&mut self, _: &[SessionAdminItem]) -> Result<(), String> { Err("unexpected workspaces".into()) }
    }

    #[core::prelude::v1::test]
    fn all_matching_selection_collects_more_than_one_thousand_ids() {
        let api = IdsApi::new(vec![
            Ok(SessionAdminIdsPage { items: (0..1000).map(|n| row(&format!("session-{n}"), false)).collect(), has_more: true, next_page_token: Some("second".into()) }),
            Ok(SessionAdminIdsPage { items: (1000..2001).map(|n| row(&format!("session-{n}"), true)).collect(), has_more: false, next_page_token: None }),
        ]);
        let query = build_session_admin_ids_query(&SessionAdminState::default().filters);
        let items = collect_session_admin_ids(&api, &query).unwrap();
        assert_eq!(items.len(), 2001);
        assert_eq!(items.iter().filter(|item| item.archived).count(), 1001);
        assert_eq!(*api.tokens.borrow(), vec![None, Some("second".into())]);
        let mut live = seeded();
        let (request, _) = live.begin_ids().unwrap();
        assert!(live.receive_ids(&request, Ok(items)));
        assert!(live.state.selection.all_matching);
        assert_eq!(live.state.selection.selected_ids_by_archived(true).len(), 1001);
    }

    #[core::prelude::v1::test]
    fn ids_cursor_errors_keep_selection_retryable() {
        let query = build_session_admin_ids_query(&SessionAdminState::default().filters);
        let initial = SessionAdminIdsPage { items: vec![row("a", false)], has_more: true, next_page_token: Some("same".into()) };
        let repeated = IdsApi::new(vec![Ok(initial.clone()), Ok(SessionAdminIdsPage { items: vec![row("b", true)], ..initial.clone() })]);
        assert!(collect_session_admin_ids(&repeated, &query).unwrap_err().contains("cursor"));
        let stalled = IdsApi::new(vec![Ok(initial.clone()), Ok(SessionAdminIdsPage { items: vec![], has_more: true, next_page_token: Some("different".into()) })]);
        assert!(collect_session_admin_ids(&stalled, &query).unwrap_err().contains("no progress"));
        let missing = IdsApi::new(vec![Ok(SessionAdminIdsPage { next_page_token: None, ..initial })]);
        assert!(collect_session_admin_ids(&missing, &query).unwrap_err().contains("next_page_token"));
        let mut live = seeded();
        live.state.selection.toggle("keep", false);
        let (request, _) = live.begin_ids().unwrap();
        live.receive_ids(&request, Err("unavailable host".into()));
        assert!(!live.state.materializing_all && !live.state.selection.all_matching);
        assert_eq!(live.state.selection.selected_ids, vec!["keep"]);
        assert!(live.begin_ids().is_some());
    }

    #[core::prelude::v1::test]
    fn confirmation_waits_for_real_partial_results_and_preserves_failures() {
        let mut live = seeded();
        live.state.selection.set_selection(&[("a".into(), false), ("b".into(), false), ("missing".into(), false)]);
        live.confirm(true, live.state.selection.selected_ids_by_archived(false));
        assert!(live.receipt.is_none());
        let (request, confirmation) = live.begin_action().unwrap();
        assert_eq!(confirmation.ids, vec!["a", "b", "missing"]);
        assert!(live.begin_action().is_none());
        assert_eq!(live.state.selection.selected_ids.len(), 3);
        assert!(live.receipt.is_none());
        let stale = SessionAdminRequest { serial: request.serial + 1, ..request.clone() };
        assert!(!live.receive_action(&stale, Ok(json!({ "results": [] }))));
        assert!(live.running.is_some());
        assert!(live.receive_action(&request, Ok(json!({ "succeeded": 999, "failed": 0, "results": [
            { "id": "a", "ok": true }, { "id": "b", "ok": false, "error": { "message": "denied" } }, { "id": "unrequested", "ok": true }
        ] }))));
        let (_, receipt) = live.receipt.as_ref().unwrap();
        assert_eq!((receipt.succeeded, receipt.failed), (1, 2));
        assert_eq!(live.state.selection.selected_ids, vec!["b", "missing"]);
        assert_eq!(live.action_error.as_deref(), Some("denied"));
        live.apply_filters(SessionAdminState::default().filters);
        assert!(live.action_error.is_none() && live.receipt.is_none());
        live.confirm(true, live.state.selection.selected_ids_by_archived(false));
        let (retry, _) = live.begin_action().unwrap();
        live.receive_action(&retry, Err("offline".into()));
        assert_eq!(live.state.selection.selected_ids, vec!["b", "missing"]);
        assert_eq!(live.receipt.as_ref().unwrap().1.failed, 2);
    }

    #[core::prelude::v1::test]
    fn validates_dates_and_rejects_ambiguous_batch_successes() {
        for date in ["2026-02-30", "2026-13-01", "0000-01-01", "2026-1-02", "2026-01-🙂"] {
            assert!(!valid_session_admin_dates(&SessionAdminFilters { updatedFrom: date.into(), ..Default::default() }));
        }
        assert!(valid_session_admin_dates(&SessionAdminFilters { updatedFrom: "2024-02-29".into(), updatedTo: "2024-03-01".into(), ..Default::default() }));
        assert!(!valid_session_admin_dates(&SessionAdminFilters { updatedFrom: "2026-03-01".into(), updatedTo: "2026-01-01".into(), ..Default::default() }));
        let outcome = parse_session_admin_batch(&["a".into(), "b".into()], &json!({ "results": [ { "id": "a", "ok": true }, { "id": "a", "ok": true }, { "id": "b", "ok": true } ] })).unwrap();
        assert_eq!((outcome.succeeded, outcome.failed), (1, 1));
        assert_eq!(outcome.ok_ids, vec!["b"]);
        assert!(parse_session_admin_items(&json!({"items": [{"id": "a"}]})).is_err());
    }
}

#[cfg(test)]
mod session_admin_http_tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    fn server(responses: Vec<Value>) -> (crate::prelude::Http, std::thread::JoinHandle<Vec<(String, Value)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = crate::prelude::Http {
            addr: listener.local_addr().unwrap().to_string(), token: Arc::new(Mutex::new(String::new())),
            token_from_file: false, host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default(),
        };
        let worker = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "missing admin request");
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(error) => panic!("accept: {error}"),
                    }
                };
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() { break; }
                    if let Some((key, value)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("content-length") { length = value.trim().parse().unwrap(); }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                requests.push((first.trim().to_string(), if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() }));
                let body = json!({ "code": 0, "msg": "ok", "data": response }).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            requests
        });
        (http, worker)
    }

    #[core::prelude::v1::test]
    fn real_http_page_ids_and_host_batches_preserve_server_outcomes() {
        let (http, worker) = server(vec![
            json!({ "items": [{ "id": "local", "archived": false }, { "id": "remote-done", "archived": true, "host_id": "ssh east" }], "total": 2001, "has_more": true, "next_page_token": "page76" }),
            json!({ "items": [{ "id": "project", "name": "Project" }] }),
            json!({ "items": [{ "id": "local", "archived": false }, { "id": "remote-done", "archived": true, "host_id": "ssh east" }], "has_more": true, "next_page_token": "cursor+/=" }),
            json!({ "items": [{ "id": "remote-open", "archived": false, "host_id": "ssh east" }], "has_more": false }),
            json!({ "results": [{ "id": "local", "ok": true }], "succeeded": 1, "failed": 0 }),
            json!({ "results": [{ "id": "remote-open", "ok": false, "error": { "message": "denied" } }], "succeeded": 0, "failed": 1 }),
            json!({ "results": [{ "id": "remote-done", "ok": true }], "succeeded": 1, "failed": 0 }),
        ]);
        http.host_router.setSessionHost("local", "previous-host");
        http.host_router.setSessionWorkspace("local", "previous-workspace");
        http.host_router.setWorkspaceHost("previous-workspace", "previous-host");
        http.remember_session_host("local", "previous-host");
        let filters = SessionAdminFilters { workspaceIds: vec!["project".into()], status: "all".into(), updatedTo: "2026-12-30".into(), ..Default::default() };
        let page = crate::api::fetch_session_admin_page(&http, &build_session_admin_query(&filters, 75, 20)).unwrap();
        assert_eq!(http.host_router.ownerOf("local"), None);
        assert!(!http.session_hosts.lock().unwrap().contains_key("local"));
        assert_eq!(page["total"], 2001);
        assert_eq!(page["next_page_token"], "page76");
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        let api = DesktopSessionAdminApi { http };
        let ids = collect_session_admin_ids(&api, &build_session_admin_ids_query(&filters)).unwrap();
        assert_eq!(ids.len(), 3);
        let archive = api.archive_sessions(&["local".into(), "remote-open".into()]).unwrap();
        assert_eq!((archive.succeeded, archive.failed), (1, 1));
        assert_eq!(archive.ok_ids, vec!["local"]);
        assert_eq!(api.restore_sessions(&["remote-done".into()]).unwrap().succeeded, 1);
        let requests = worker.join().unwrap();
        assert!(requests[0].0.contains("page=75&page_size=20"));
        assert_eq!(requests[1].0, "GET /api/v1/workspaces?hosts=include HTTP/1.1");
        assert!(requests[2].0.contains("fields=id%2Carchived&page_size=10000"));
        assert!(requests[3].0.contains("page_token=cursor%2B%2F%3D"));
        assert_eq!(requests[4], ("POST /api/v1/sessions:archive HTTP/1.1".into(), json!({"ids": ["local"]})));
        assert_eq!(requests[5], ("POST /api/v1/hosts/ssh%20east/proxy/api/v1/sessions:archive HTTP/1.1".into(), json!({"ids": ["remote-open"]})));
        assert_eq!(requests[6], ("POST /api/v1/hosts/ssh%20east/proxy/api/v1/sessions:restore HTTP/1.1".into(), json!({"ids": ["remote-done"]})));
    }

    #[core::prelude::v1::test]
    fn unavailable_hosts_never_materialize_partial_matching_selection() {
        let (http, worker) = server(vec![json!({ "items": [{ "id": "visible", "archived": false }], "has_more": false, "unavailable_hosts": ["offline"] })]);
        let error = collect_session_admin_ids(&DesktopSessionAdminApi { http }, &build_session_admin_ids_query(&SessionAdminState::default().filters)).unwrap_err();
        worker.join().unwrap();
        assert!(error.contains("offline"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_queries_keeping_local_days() {
        let filters = SessionAdminFilters {
            workspaceIds: vec!["b".into(), "a".into()],
            status: "all".into(),
            updatedFrom: "2026-01-02".into(),
            updatedTo: "2026-01-03".into(),
        };
        let query = build_session_admin_query(&filters, 2, 20);
        assert_eq!(query.workspaceIds, Some(vec!["b".to_string(), "a".to_string()]));
        assert_eq!(query.archived, "all");
        assert_eq!(query.sort, "updated_at_desc");
        assert_eq!((query.page, query.pageSize), (Some(2), Some(20)));
        let from = query.updatedAfter.unwrap();
        let to = query.updatedBefore.unwrap();
        // The ISO bounds are the local day start/end expressed in UTC.
        assert_eq!(from, iso_of_ms(day_start_ms("2026-01-02")));
        assert_eq!(to, iso_of_ms(day_end_ms("2026-01-03")));
        assert!(to.ends_with(".999Z"));
        assert!(from.ends_with("Z"));

        let empty = SessionAdminFilters { status: "done".into(), ..Default::default() };
        let ids = build_session_admin_ids_query(&empty);
        assert_eq!(ids.archived, "true");
        assert_eq!(ids.workspaceIds, None);
        assert_eq!(ids.updatedAfter, None);
        assert_eq!((ids.page, ids.pageSize), (None, None));
        assert_eq!(build_session_admin_ids_query(&SessionAdminFilters { status: "open".into(), ..Default::default() }).archived, "false");
    }

    #[core::prelude::v1::test]
    fn keys_filters_ignoring_workspace_order() {
        let a = SessionAdminFilters { workspaceIds: vec!["b".into(), "a".into()], status: "open".into(), ..Default::default() };
        let b = SessionAdminFilters { workspaceIds: vec!["a".into(), "b".into()], ..a.clone() };
        assert_eq!(session_admin_filters_key(&a), session_admin_filters_key(&b));
        let c = SessionAdminFilters { status: "done".into(), ..a.clone() };
        assert_ne!(session_admin_filters_key(&a), session_admin_filters_key(&c));
    }

    #[core::prelude::v1::test]
    fn toggles_page_and_tracks_archived_selection() {
        let mut selection = SelectionState::default();
        assert_eq!(selection.toggle("s1", false), SelectionToggle::Added);
        assert_eq!(selection.toggle("s2", true), SelectionToggle::Added);
        assert_eq!(selection.selected_ids_by_archived(false), vec!["s1".to_string()]);
        assert_eq!(selection.selected_ids_by_archived(true), vec!["s2".to_string()]);
        assert_eq!(selection.toggle("s1", false), SelectionToggle::Removed);

        selection.all_matching = true;
        selection.toggle_page(&[("s3".into(), false)]);
        assert!(selection.selected_ids.contains(&"s3".to_string()));
        selection.toggle_page(&[("s3".into(), false)]);
        assert!(!selection.selected_ids.contains(&"s3".to_string()));
        // Removing the last selection clears all-matching.
        selection.toggle_page(&[("s2".into(), true)]);
        assert!(selection.selected_ids.is_empty());
        assert!(!selection.all_matching);

        selection.set_selection(&[("x".into(), true), ("y".into(), false)]);
        assert!(!selection.all_matching);
        selection.drop_session("x");
        assert_eq!(selection.selected_ids, vec!["y".to_string()]);
        selection.clear();
        assert!(selection.selected_ids.is_empty() && selection.selected_archived_by_id.is_empty());
        assert!(selection.can_materialize_all(false));
        selection.all_matching = true;
        assert!(!selection.can_materialize_all(false));
        assert!(SelectionState::default().toggle_page_is_empty());
    }

    impl SelectionState {
        fn toggle_page_is_empty(&self) -> bool {
            self.selected_ids.is_empty()
        }
    }
}
