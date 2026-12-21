//! Port of `packages/app-client/src/stores/sessionList.ts` (1247 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionList.ts";
pub const TS_LINES: usize = 1247;

pub const TS_FUNCTIONS: &[&str] = &["setSessionListHooks", "sessionListStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionListHooks", "interface"),
    ("InitialSessionsLoad", "interface"),
    ("FiredSessionGroupPage", "interface"),
    ("SESSIONS_EXPAND_BATCH", "const"),
    ("FLAT_SESSIONS_PAGE_SIZE", "const"),
    ("setSessionListHooks", "function"),
    ("sessionListStore", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionListHooks {
    pub pushOperationFailure: Value,
    pub onSessionsArchivedLocally: Value,
    pub onSessionDeletedLocally: Value,
    pub notify: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InitialSessionsLoad {
    pub sessions: Vec<Value>,
    pub finishInBackground: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FiredSessionGroupPage {
    pub firstPage: Value,
    pub input: Value,
    pub serial: f64,
    pub signal: Value,
}
pub const SESSIONS_EXPAND_BATCH: i64 = 5;
pub const FLAT_SESSIONS_PAGE_SIZE: i64 = 50;

pub const ARCHIVE_TOMBSTONE_CAP: usize = 500;

/// Port of the archive/deleted/restored tombstone sets with their 500-entry
/// LRU caps (`archivedTombstoneIds`, `archiveSerialById`, `deletedTombstoneIds`,
/// `restoredRecentlyIds`, `poolInsertsDuringLoad`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionTombstones {
    archived: Vec<String>,
    archive_serial_by_id: Vec<(String, u64)>,
    archive_serial: u64,
    deleted: Vec<String>,
    restored_recently: Vec<String>,
    pool_inserts: Vec<String>,
}

impl SessionTombstones {
    pub fn new() -> Self {
        Self::default()
    }

    fn evict_oldest(list: &mut Vec<String>) {
        while list.len() > ARCHIVE_TOMBSTONE_CAP {
            list.remove(0);
        }
    }

    pub fn has_archive_tombstone(&self, id: &str) -> bool {
        self.archived.iter().any(|existing| existing == id)
    }

    pub fn add_archive_tombstone(&mut self, id: &str) {
        self.archive_serial_by_id.retain(|(existing, _)| existing != id);
        self.archive_serial += 1;
        self.archive_serial_by_id.push((id.to_string(), self.archive_serial));
        while self.archive_serial_by_id.len() > ARCHIVE_TOMBSTONE_CAP {
            self.archive_serial_by_id.remove(0);
        }
        if self.has_archive_tombstone(id) {
            return;
        }
        self.archived.push(id.to_string());
        Self::evict_oldest(&mut self.archived);
    }

    pub fn clear_archive_tombstone(&mut self, id: &str) {
        self.archived.retain(|existing| existing != id);
    }

    pub fn has_deleted_tombstone(&self, id: &str) -> bool {
        self.deleted.iter().any(|existing| existing == id)
    }

    pub fn add_deleted_tombstone(&mut self, id: &str) {
        if self.has_deleted_tombstone(id) {
            return;
        }
        self.deleted.push(id.to_string());
        Self::evict_oldest(&mut self.deleted);
    }

    pub fn has_restored_recently(&self, id: &str) -> bool {
        self.restored_recently.iter().any(|existing| existing == id)
    }

    pub fn add_restored_recently(&mut self, id: &str) {
        if self.has_restored_recently(id) {
            return;
        }
        self.restored_recently.push(id.to_string());
        Self::evict_oldest(&mut self.restored_recently);
    }

    pub fn note_pool_insert(&mut self, session_id: &str) {
        if !self.pool_inserts.iter().any(|existing| existing == session_id) {
            self.pool_inserts.push(session_id.to_string());
        }
    }

    pub fn clear_pool_inserts(&mut self) {
        self.pool_inserts.clear();
    }

    pub fn pool_inserts(&self) -> &[String] {
        &self.pool_inserts
    }

    /// `archiveSerialById` order, oldest first.
    pub fn archive_serials(&self) -> Vec<(String, u64)> {
        self.archive_serial_by_id.clone()
    }

    pub fn archived_ids(&self) -> &[String] {
        &self.archived
    }

    pub fn deleted_ids(&self) -> &[String] {
        &self.deleted
    }

    pub fn reset(&mut self) {
        *self = Self { archive_serial: self.archive_serial, ..Self::default() };
    }
}

/// `withFallbackSessionTitle`: an empty title falls back to the last prompt or
/// the first 12 characters of the id.
pub fn with_fallback_session_title(title: &str, last_prompt: Option<&str>, id: &str) -> String {
    if !title.is_empty() {
        return title.to_string();
    }
    match last_prompt {
        Some(prompt) => prompt.to_string(),
        None => id.chars().take(12).collect(),
    }
}

pub const TITLE_GEN_MAX_ATTEMPTS: usize = 3;
pub const FLAT_LOAD_MORE_MAX_PAGES: usize = 5;

#[cfg(test)]
mod tombstones {
    use super::*;

    #[core::prelude::v1::test]
    fn archive_tombstones_track_serial_and_cap() {
        let mut tombstones = SessionTombstones::new();
        assert!(!tombstones.has_archive_tombstone("a"));
        tombstones.add_archive_tombstone("a");
        assert!(tombstones.has_archive_tombstone("a"));
        tombstones.add_archive_tombstone("a");
        // Re-adding refreshes the serial but keeps a single entry.
        assert_eq!(tombstones.archive_serials().len(), 1);
        assert_eq!(tombstones.archive_serials()[0].1, 2);
        tombstones.clear_archive_tombstone("a");
        assert!(!tombstones.has_archive_tombstone("a"));

        for index in 0..(ARCHIVE_TOMBSTONE_CAP + 10) {
            tombstones.add_archive_tombstone(&format!("s{index}"));
        }
        assert_eq!(tombstones.archived_ids().len(), ARCHIVE_TOMBSTONE_CAP);
        assert_eq!(tombstones.archived_ids()[0], "s10");
        assert!(!tombstones.has_archive_tombstone("s0"));
    }

    #[core::prelude::v1::test]
    fn deleted_and_restored_sets_dedupe_and_cap() {
        let mut tombstones = SessionTombstones::new();
        tombstones.add_deleted_tombstone("d1");
        tombstones.add_deleted_tombstone("d1");
        assert!(tombstones.has_deleted_tombstone("d1"));
        assert_eq!(tombstones.deleted_ids().len(), 1);
        tombstones.add_restored_recently("r1");
        tombstones.add_restored_recently("r1");
        assert!(tombstones.has_restored_recently("r1"));
        for index in 0..(ARCHIVE_TOMBSTONE_CAP + 1) {
            tombstones.add_deleted_tombstone(&format!("x{index}"));
        }
        assert_eq!(tombstones.deleted_ids().len(), ARCHIVE_TOMBSTONE_CAP);
        tombstones.note_pool_insert("p1");
        tombstones.note_pool_insert("p1");
        assert_eq!(tombstones.pool_inserts(), &["p1".to_string()]);
        tombstones.clear_pool_inserts();
        assert!(tombstones.pool_inserts().is_empty());
        tombstones.reset();
        assert!(tombstones.deleted_ids().is_empty());
    }

    #[core::prelude::v1::test]
    fn falls_back_session_titles() {
        assert_eq!(with_fallback_session_title("Title", Some("prompt"), "abcdefghijklmnop"), "Title");
        assert_eq!(with_fallback_session_title("", Some("prompt"), "id"), "prompt");
        assert_eq!(with_fallback_session_title("", None, "abcdefghijklmnop"), "abcdefghijkl");
    }
}

/// A session row as the list logic sees it (sorted by `updatedAt`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSession {
    pub id: String,
    pub title: String,
    pub last_prompt: Option<String>,
    pub updated_at: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub host_id: Option<String>,
    pub archived: bool,
    pub busy: bool,
    pub pending_interaction: String,
    pub message_count: f64,
}

/// ISO-8601 (`YYYY-MM-DDTHH:MM:SS[.sss]Z`) to epoch milliseconds, the unit the
/// TS sorts on with `Date.parse`.
pub fn parse_iso_ms(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return None;
    }
    let year: i64 = value[0..4].parse().ok()?;
    let month: i64 = value[5..7].parse().ok()?;
    let day: i64 = value[8..10].parse().ok()?;
    let hour: i64 = value[11..13].parse().ok()?;
    let minute: i64 = value[14..16].parse().ok()?;
    let second: i64 = value[17..19].parse().ok()?;
    let mut millis = 0i64;
    if bytes.get(19) == Some(&b'.') {
        let digits: String = value[20..].chars().take_while(|ch| ch.is_ascii_digit()).collect();
        let padded = format!("{digits:0<3}");
        millis = padded[..3].parse().ok()?;
    }
    let days = days_from_civil(year, month, day);
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn sort_desc(sessions: &mut Vec<ListSession>) {
    sessions.sort_by(|a, b| {
        let (am, bm) = (parse_iso_ms(&a.updated_at).unwrap_or(i64::MIN), parse_iso_ms(&b.updated_at).unwrap_or(i64::MIN));
        bm.cmp(&am)
    });
}

impl SessionTombstones {
    /// `setSessionsPreservingLiveUsage` filtering half: with no tombstones every
    /// session is kept, otherwise tombstoned ids are removed.
    pub fn filter_tombstoned(&self, sessions: &[ListSession]) -> Vec<ListSession> {
        if self.archived_ids().is_empty() && self.deleted_ids().is_empty() {
            return sessions.to_vec();
        }
        sessions
            .iter()
            .filter(|session| !self.has_archive_tombstone(&session.id) && !self.has_deleted_tombstone(&session.id))
            .cloned()
            .collect()
    }

    /// Sessions inserted during a load that the fresh list does not contain are
    /// appended (unless tombstoned) and the result is sorted newest first.
    pub fn merge_concurrent_inserts(&self, filtered: Vec<ListSession>, live: &[ListSession]) -> Vec<ListSession> {
        let filtered_ids: std::collections::HashSet<&str> = filtered.iter().map(|session| session.id.as_str()).collect();
        let concurrent: Vec<ListSession> = live
            .iter()
            .filter(|session| {
                self.pool_inserts().iter().any(|id| id == &session.id)
                    && !filtered_ids.contains(session.id.as_str())
                    && !self.has_archive_tombstone(&session.id)
                    && !self.has_deleted_tombstone(&session.id)
            })
            .cloned()
            .collect();
        if concurrent.is_empty() {
            return filtered;
        }
        let mut merged = filtered;
        merged.extend(concurrent);
        sort_desc(&mut merged);
        merged
    }

    /// `removeHostSessions` matching rule: host id or workspace id is listed.
    pub fn session_matches_hosts(&self, session: &ListSession, host_ids: &[String], workspace_ids: &[String]) -> bool {
        session.host_id.as_ref().is_some_and(|host| host_ids.contains(host))
            || session.workspace_id.as_ref().is_some_and(|workspace| workspace_ids.contains(workspace))
    }
}

/// `mergePartialSessionsWithCached`: append missing cached sessions, sort.
pub fn merge_partial_sessions_with_cached(sessions: &[ListSession], cached: &[ListSession]) -> Vec<ListSession> {
    let mut merged = sessions.to_vec();
    let mut loaded: std::collections::HashSet<String> = merged.iter().map(|session| session.id.clone()).collect();
    for session in cached {
        if loaded.contains(&session.id) {
            continue;
        }
        merged.push(session.clone());
        loaded.insert(session.id.clone());
    }
    sort_desc(&mut merged);
    merged
}

/// One workspace group as returned by `listSessionGroups`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroupInput {
    pub workspace_id: String,
    pub sessions: Vec<ListSession>,
    pub total: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroupsMapping {
    pub loaded: Vec<ListSession>,
    pub has_more: std::collections::HashMap<String, bool>,
    pub cursors: std::collections::HashMap<String, Option<String>>,
    pub counts: std::collections::HashMap<String, f64>,
    pub live_ids: Vec<String>,
}

/// `mapSessionGroups`: per-workspace filtering (tombstones, non-empty prompt,
/// cwd fallback) and pagination bookkeeping.
pub fn map_session_groups(
    groups: &[SessionGroupInput],
    complete: bool,
    workspaces: &[(String, String)],
    tombstones: &SessionTombstones,
    initial_page_size: f64,
) -> SessionGroupsMapping {
    let mut mapping = SessionGroupsMapping::default();
    let mut loaded_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (workspace_id, workspace_root) in workspaces {
        let Some(group) = groups.iter().find(|group| &group.workspace_id == workspace_id) else {
            mapping.has_more.insert(workspace_id.clone(), !complete);
            mapping.cursors.insert(workspace_id.clone(), None);
            mapping.counts.insert(workspace_id.clone(), initial_page_size);
            continue;
        };
        let items: Vec<ListSession> = group
            .sessions
            .iter()
            .filter(|session| {
                !tombstones.has_archive_tombstone(&session.id)
                    && !tombstones.has_deleted_tombstone(&session.id)
                    && !session.last_prompt.as_deref().unwrap_or("").is_empty()
            })
            .map(|session| {
                let mut session = session.clone();
                if session.cwd.is_empty() {
                    session.cwd = workspace_root.clone();
                }
                session.title = with_fallback_session_title(&session.title, session.last_prompt.as_deref(), &session.id);
                session
            })
            .collect();
        for session in &items {
            if loaded_ids.insert(session.id.clone()) {
                mapping.loaded.push(session.clone());
            }
        }
        mapping.has_more.insert(workspace_id.clone(), (group.sessions.len() as f64) < group.total);
        mapping.cursors.insert(workspace_id.clone(), items.last().map(|session| session.id.clone()));
        mapping.counts.insert(workspace_id.clone(), (items.len() as f64).max(initial_page_size));
    }
    for group in groups {
        for item in &group.sessions {
            if item.busy || item.pending_interaction == "approval" || item.pending_interaction == "question" {
                mapping.live_ids.push(item.id.clone());
            }
        }
    }
    sort_desc(&mut mapping.loaded);
    mapping
}

/// `applySessionsArchivedLocally(ids, true)` list half: prepend rows as
/// archived copies and drop duplicates from the done list.
pub fn archive_locally(done: &[ListSession], rows: &[ListSession], ids: &[String]) -> Vec<ListSession> {
    let id_set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let matched: Vec<ListSession> = rows
        .iter()
        .filter(|session| id_set.contains(session.id.as_str()))
        .map(|session| ListSession { archived: true, ..session.clone() })
        .collect();
    let mut out = matched;
    out.extend(done.iter().filter(|session| !id_set.contains(session.id.as_str())).cloned());
    out
}

/// `applyRemoteSessionRestored` early guards: deleted sessions never restore,
/// and a live, untombstoned session is left alone.
pub fn should_restore_remote(deleted: bool, archive_tombstoned: bool, already_live: bool) -> bool {
    !deleted && (archive_tombstoned || !already_live)
}

/// `upsertFlatSessionsPage` visibility filter: non-empty prompt, untombstoned,
/// known workspace, and not in a pinned workspace when asked.
pub fn count_visible_flat_sessions(
    items: &[ListSession],
    tombstones: &SessionTombstones,
    workspace_of: impl Fn(&ListSession) -> String,
    visible_workspace_ids: &std::collections::HashSet<String>,
    pinned_workspace_ids: Option<&std::collections::HashSet<String>>,
) -> usize {
    items
        .iter()
        .filter(|session| {
            if session.last_prompt.as_deref().unwrap_or("").is_empty()
                || tombstones.has_archive_tombstone(&session.id)
                || tombstones.has_deleted_tombstone(&session.id)
            {
                return false;
            }
            let workspace = workspace_of(session);
            if !visible_workspace_ids.contains(&workspace) {
                return false;
            }
            if pinned_workspace_ids.is_some_and(|pinned| pinned.contains(&workspace)) {
                return false;
            }
            true
        })
        .count()
}

/// `upsertFlatSessionsPage` frontier: min of the page's oldest timestamp and
/// the previous frontier (or the page oldest on reset / first page).
pub fn flat_sessions_frontier(previous: Option<i64>, page_oldest: i64, reset: bool) -> i64 {
    match previous {
        Some(value) if !reset => value.min(page_oldest),
        _ => page_oldest,
    }
}

/// `fetchDoneSessionsFirstPage`: dedupe, drop restored-recently/deleted and
/// empty prompts, keep archived-tombstoned rows already shown.
pub fn done_sessions_first_page(
    items: &[ListSession],
    done: &[ListSession],
    restored_recently: &[String],
    tombstones: &SessionTombstones,
) -> Vec<ListSession> {
    let mut seen = std::collections::HashSet::new();
    let fresh: Vec<ListSession> = items
        .iter()
        .filter(|session| !session.last_prompt.as_deref().unwrap_or("").is_empty())
        .filter(|session| !restored_recently.contains(&session.id))
        .filter(|session| !tombstones.has_deleted_tombstone(&session.id))
        .filter(|session| seen.insert(session.id.clone()))
        .map(|session| {
            let mut session = session.clone();
            session.title = with_fallback_session_title(&session.title, session.last_prompt.as_deref(), &session.id);
            session
        })
        .collect();
    let preserved: Vec<ListSession> = done
        .iter()
        .filter(|session| tombstones.has_archive_tombstone(&session.id) && !seen.contains(&session.id))
        .cloned()
        .collect();
    let mut out = preserved;
    out.extend(fresh);
    out
}

#[cfg(test)]
mod list_logic {
    use super::*;

    fn session(id: &str, prompt: &str, updated: &str) -> ListSession {
        ListSession {
            id: id.to_string(),
            title: String::new(),
            last_prompt: if prompt.is_empty() { None } else { Some(prompt.to_string()) },
            updated_at: updated.to_string(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn parses_iso_timestamps() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_iso_ms("2026-11-18T00:00:00.000Z"), Some(1_795_228_800_000));
        assert_eq!(parse_iso_ms("2026-11-18T00:00:01.500Z"), Some(1_795_228_801_500));
        assert_eq!(parse_iso_ms("not a date"), None);
    }

    #[core::prelude::v1::test]
    fn filters_and_merges_concurrent_inserts() {
        let mut tombstones = SessionTombstones::new();
        let sessions = vec![session("a", "x", "2026-01-01T00:00:00.000Z"), session("b", "y", "2026-01-02T00:00:00.000Z")];
        assert_eq!(tombstones.filter_tombstoned(&sessions), sessions);
        tombstones.add_deleted_tombstone("a");
        assert_eq!(tombstones.filter_tombstoned(&sessions), vec![sessions[1].clone()]);
        tombstones.note_pool_insert("c");
        let live = vec![session("c", "z", "2026-01-03T00:00:00.000Z"), session("d", "w", "2026-01-04T00:00:00.000Z")];
        let merged = tombstones.merge_concurrent_inserts(vec![sessions[1].clone()], &live);
        assert_eq!(merged.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["c", "b"]);
    }

    #[core::prelude::v1::test]
    fn merges_partial_pages_with_cache() {
        let fetched = vec![session("a", "x", "2026-01-01T00:00:00.000Z")];
        let cached = vec![
            session("a", "x", "2026-01-01T00:00:00.000Z"),
            session("b", "y", "2026-01-02T00:00:00.000Z"),
            session("b", "y", "2026-01-02T00:00:00.000Z"),
        ];
        let merged = merge_partial_sessions_with_cached(&fetched, &cached);
        assert_eq!(merged.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
    }

    #[core::prelude::v1::test]
    fn maps_session_groups_with_pagination() {
        let tombstones = SessionTombstones::new();
        let groups = vec![
            SessionGroupInput {
                workspace_id: "w1".into(),
                sessions: vec![session("s1", "hello", "2026-01-02T00:00:00.000Z"), session("s2", "", "2026-01-03T00:00:00.000Z")],
                total: 5.0,
            },
            SessionGroupInput {
                workspace_id: "w2".into(),
                sessions: vec![ListSession { busy: true, ..session("s3", "hi", "2026-01-01T00:00:00.000Z") }],
                total: 1.0,
            },
        ];
        let workspaces = vec![
            ("w1".to_string(), "/repo/one".to_string()),
            ("w2".to_string(), "/repo/two".to_string()),
            ("w3".to_string(), "/repo/three".to_string()),
        ];
        let mapping = map_session_groups(&groups, false, &workspaces, &tombstones, 10.0);
        // s2 has an empty prompt and is skipped; loaded keeps s1 and s3 newest first.
        assert_eq!(mapping.loaded.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s1", "s3"]);
        assert_eq!(mapping.loaded[0].cwd, "/repo/one");
        assert_eq!(mapping.loaded[0].title, "hello");
        assert_eq!(mapping.has_more.get("w1"), Some(&true));
        assert_eq!(mapping.has_more.get("w3"), Some(&true));
        assert_eq!(mapping.cursors.get("w1"), Some(&Some("s1".to_string())));
        assert_eq!(mapping.counts.get("w1"), Some(&10.0));
        assert_eq!(mapping.live_ids, vec!["s3".to_string()]);
    }

    #[core::prelude::v1::test]
    fn archives_locally_and_restores_remote() {
        let done = vec![session("a", "x", "2026-01-01T00:00:00.000Z"), session("b", "y", "2026-01-02T00:00:00.000Z")];
        let rows = vec![session("c", "z", "2026-01-03T00:00:00.000Z")];
        let archived = archive_locally(&done, &rows, &["c".to_string(), "a".to_string()]);
        let ids: Vec<&str> = archived.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b"]);
        assert!(archived[0].archived);

        assert!(!should_restore_remote(true, true, false));
        assert!(should_restore_remote(false, true, true));
        assert!(should_restore_remote(false, false, false));
        assert!(!should_restore_remote(false, false, true));
    }

    #[core::prelude::v1::test]
    fn counts_visible_flat_sessions_and_frontier() {
        let tombstones = SessionTombstones::new();
        let items = vec![session("a", "x", "2026-01-01T00:00:00.000Z"), session("b", "", "2026-01-02T00:00:00.000Z")];
        let visible: std::collections::HashSet<String> = ["w1".to_string()].into_iter().collect();
        assert_eq!(count_visible_flat_sessions(&items, &tombstones, |_| "w1".into(), &visible, None), 1);
        let pinned: std::collections::HashSet<String> = ["w1".to_string()].into_iter().collect();
        assert_eq!(count_visible_flat_sessions(&items, &tombstones, |_| "w1".into(), &visible, Some(&pinned)), 0);
        assert_eq!(flat_sessions_frontier(None, 100, false), 100);
        assert_eq!(flat_sessions_frontier(Some(150), 100, false), 100);
        assert_eq!(flat_sessions_frontier(Some(150), 200, false), 150);
        assert_eq!(flat_sessions_frontier(Some(150), 200, true), 200);
    }

    #[core::prelude::v1::test]
    fn builds_done_first_page() {
        let done = vec![ListSession { archived: true, ..session("kept", "old", "2026-01-01T00:00:00.000Z") }];
        let mut tombstones = SessionTombstones::new();
        tombstones.add_archive_tombstone("kept");
        let items = vec![
            session("a", "hello", "2026-01-02T00:00:00.000Z"),
            session("a", "hello", "2026-01-02T00:00:00.000Z"),
            session("b", "", "2026-01-02T00:00:00.000Z"),
            session("deleted", "x", "2026-01-02T00:00:00.000Z"),
        ];
        tombstones.add_deleted_tombstone("deleted");
        let page = done_sessions_first_page(&items, &done, &[], &tombstones);
        let ids: Vec<&str> = page.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["kept", "a"]);
        assert_eq!(page[1].title, "hello");
    }
}
