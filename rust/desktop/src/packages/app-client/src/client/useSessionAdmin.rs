//! Port of `packages/app-client/src/client/useSessionAdmin.ts`.
//!
//! The TS module is a Pinia store over the daemon API. Rust keeps the pure
//! helpers: local-day boundaries, the list/ids query builders and the filter
//! identity key.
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
    // Local wall-clock fields to an epoch instant: the inverse of
    // `local_civil_from_unix_secs`, which subtracts the zone offset.
    let utc_guess = ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60 + second;
    let (_, _, _, guess_hh, guess_mm) = local_civil_from_unix_secs(utc_guess);
    let offset_minutes = (guess_hh as i64 * 60 + guess_mm as i64) - (hour * 60 + minute);
    (utc_guess - offset_minutes * 60) * 1000 + millis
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
        assert!(!SelectionState::default().toggle_page_is_empty());
    }

    impl SelectionState {
        fn toggle_page_is_empty(&self) -> bool {
            self.selected_ids.is_empty()
        }
    }
}
