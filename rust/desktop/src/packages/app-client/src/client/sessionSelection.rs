//! Port of `packages/app-client/src/client/sessionSelection.ts`.
//!
//! The TS composable orchestrates stores and the daemon API. Rust keeps the
//! pure decision core: fetch/backfill outcome classification, tombstone
//! handling, the pool-insert decision and the navigation-attempt generation
//! guard.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/client/sessionSelection.ts";
pub const TS_LINES: usize = 203;

pub const TS_FUNCTIONS: &[&str] = &["createSessionSelection"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionSelectionDeps", "interface"),
    ("UseSessionSelection", "type"),
    ("createSessionSelection", "function"),
];

pub const SESSION_NOT_FOUND_CODE: i64 = 40401;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchOutcome {
    Ok,
    NotFound,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackfillOutcome {
    Ok,
    Stale,
    Retry,
}

/// Tombstone view the selection flow consults.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tombstones {
    pub deleted: bool,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionPresence {
    pub archived: bool,
    pub in_list: bool,
}

/// `fetchSessionIntoList` classification after a successful read.
pub fn classify_fetched_session(aborted: bool, presence: SessionPresence, tombstones: Tombstones) -> FetchOutcome {
    if aborted {
        return FetchOutcome::Error;
    }
    if tombstones.deleted {
        return FetchOutcome::NotFound;
    }
    if !presence.archived && tombstones.archived {
        return FetchOutcome::NotFound;
    }
    FetchOutcome::Ok
}

/// `fetchSessionIntoList` catch branch: abort is an error, 40401 not-found.
pub fn classify_fetch_error(aborted: bool, error_code: Option<i64>) -> FetchOutcome {
    if aborted {
        return FetchOutcome::Error;
    }
    if error_code == Some(SESSION_NOT_FOUND_CODE) {
        FetchOutcome::NotFound
    } else {
        FetchOutcome::Error
    }
}

/// `backfillPinnedSession` success branch: archived or tombstoned means stale.
pub fn classify_backfill_session(aborted: bool, presence: SessionPresence, tombstones: Tombstones) -> BackfillOutcome {
    if aborted {
        return BackfillOutcome::Retry;
    }
    if presence.archived || tombstones.deleted || tombstones.archived {
        return BackfillOutcome::Stale;
    }
    BackfillOutcome::Ok
}

/// `backfillPinnedSession` catch branch.
pub fn classify_backfill_error(aborted: bool, error_code: Option<i64>) -> BackfillOutcome {
    if aborted {
        return BackfillOutcome::Retry;
    }
    if error_code == Some(SESSION_NOT_FOUND_CODE) {
        BackfillOutcome::Stale
    } else {
        BackfillOutcome::Retry
    }
}

/// Whether a fetched session is appended to the list (absent from the store).
pub fn should_append_session(in_list: bool) -> bool {
    !in_list
}

/// Navigation guard: a later selection supersedes an earlier in-flight one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigationAttempt {
    current: u64,
}

impl NavigationAttempt {
    pub fn start(&mut self) -> u64 {
        self.current += 1;
        self.current
    }

    pub fn is_current(&self, attempt: u64) -> bool {
        attempt == self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_fetch_outcomes() {
        let empty = SessionPresence::default();
        assert_eq!(classify_fetched_session(false, empty, Tombstones::default()), FetchOutcome::Ok);
        assert_eq!(classify_fetched_session(true, empty, Tombstones::default()), FetchOutcome::Error);
        assert_eq!(classify_fetched_session(false, empty, Tombstones { deleted: true, ..Default::default() }), FetchOutcome::NotFound);
        assert_eq!(classify_fetched_session(false, empty, Tombstones { archived: true, ..Default::default() }), FetchOutcome::NotFound);
        // An unarchived session in an archive-tombstoned list is not-found, an archived one is kept.
        let archived = SessionPresence { archived: true, ..Default::default() };
        assert_eq!(classify_fetched_session(false, archived, Tombstones { archived: true, ..Default::default() }), FetchOutcome::Ok);
        assert_eq!(classify_fetch_error(false, Some(SESSION_NOT_FOUND_CODE)), FetchOutcome::NotFound);
        assert_eq!(classify_fetch_error(false, Some(500)), FetchOutcome::Error);
        assert_eq!(classify_fetch_error(true, Some(SESSION_NOT_FOUND_CODE)), FetchOutcome::Error);
    }

    #[core::prelude::v1::test]
    fn classifies_backfill_outcomes() {
        let empty = SessionPresence::default();
        assert_eq!(classify_backfill_session(false, empty, Tombstones::default()), BackfillOutcome::Ok);
        assert_eq!(classify_backfill_session(true, empty, Tombstones::default()), BackfillOutcome::Retry);
        assert_eq!(classify_backfill_session(false, SessionPresence { archived: true, ..empty }, Tombstones::default()), BackfillOutcome::Stale);
        assert_eq!(classify_backfill_session(false, empty, Tombstones { archived: true, ..Default::default() }), BackfillOutcome::Stale);
        assert_eq!(classify_backfill_error(false, Some(SESSION_NOT_FOUND_CODE)), BackfillOutcome::Stale);
        assert_eq!(classify_backfill_error(false, None), BackfillOutcome::Retry);
        assert_eq!(classify_backfill_error(true, Some(SESSION_NOT_FOUND_CODE)), BackfillOutcome::Retry);
        assert!(should_append_session(false));
        assert!(!should_append_session(true));
    }

    #[core::prelude::v1::test]
    fn navigation_attempt_guard_supersedes_older_ones() {
        let mut attempt = NavigationAttempt::default();
        let first = attempt.start();
        let second = attempt.start();
        assert!(!attempt.is_current(first));
        assert!(attempt.is_current(second));
        let third = attempt.start();
        assert!(!attempt.is_current(second) && attempt.is_current(third));
    }
}

/// The session record as the selection flow reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionSession {
    pub id: String,
    pub archived: bool,
    pub busy: bool,
    pub main_turn_active: bool,
    pub pending_interaction: String,
}

/// Everything `createSessionSelection` calls through `deps` plus the stores it
/// reads. Implementations back this with the real client and stores.
pub trait SessionSelectionDeps {
    fn aborted(&self, generation: Option<u64>) -> bool;
    fn get_session(&mut self, session_id: &str, background: bool) -> Result<SelectionSession, SelectionError>;
    fn sessions(&self) -> Vec<SelectionSession>;
    fn active_session_id(&self) -> Option<String>;
    fn has_deleted_tombstone(&self, session_id: &str) -> bool;
    fn has_archive_tombstone(&self, session_id: &str) -> bool;
    fn note_pool_insert(&mut self, session_id: &str);
    fn append_session(&mut self, session: &SelectionSession);
    fn set_active_session_id(&mut self, session_id: &str);
    fn set_session_loading(&mut self, loading: bool);
    fn set_main_view(&mut self, view: &str);
    fn write_session_url(&mut self, session_id: &str, mode: &str);
    fn has_loaded_messages(&self, session_id: &str) -> bool;
    fn prefetch_main_conversation(&mut self, session_id: &str);
    fn when_main_conversation_loaded(&mut self, session_id: &str);
    fn activate_read_scope(&mut self, session_id: &str);
    fn refresh_sidecars(&mut self, session_id: &str, skip_status: bool);
    fn clear_file_diff(&mut self);
    fn workspace_of(&self, session: &SelectionSession) -> Option<String>;
    fn stored_active_workspace_id(&self) -> Option<String>;
    fn select_workspace(&mut self, workspace_id: &str);
    fn clear_unread(&mut self, session_id: &str);
    fn has_unread(&self, session_id: &str) -> bool;
    fn push_operation_failure(&mut self, operation: &str, session_id: &str);
    fn push_warning(&mut self, title: &str);
    fn track_session_resumed(&mut self, source: &str, is_worktree: bool);
    fn start_open_timing(&mut self, session_id: &str);
    fn complete_open_timing(&mut self, cached: bool);
    fn is_worktree(&self, session: &SelectionSession) -> bool;
    fn translate(&self, key: &str) -> String;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionError {
    pub code: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectOptions {
    pub url_mode: Option<String>,
    pub skip_track: bool,
    pub skip_status_refresh: bool,
    pub source: Option<String>,
}

/// Port of `createSessionSelection`. `fetch_session` and `backfill` are the
/// classifiers above driven through `deps`.
pub struct SessionSelection<'a> {
    deps: &'a mut dyn SessionSelectionDeps,
    navigation_attempt: u64,
    selection_generation: u64,
}

impl<'a> SessionSelection<'a> {
    pub fn new(deps: &'a mut dyn SessionSelectionDeps) -> Self {
        Self { deps, navigation_attempt: 0, selection_generation: 0 }
    }

    pub fn refresh_session_sidecars(&mut self, session_id: &str, skip_status: bool) {
        self.deps.refresh_sidecars(session_id, skip_status);
    }

    pub fn fetch_session_into_list(&mut self, session_id: &str, signal_generation: Option<u64>) -> FetchOutcome {
        if self.deps.aborted(signal_generation) {
            return FetchOutcome::Error;
        }
        match self.deps.get_session(session_id, false) {
            Ok(session) => {
                if self.deps.aborted(signal_generation) {
                    return FetchOutcome::Error;
                }
                let tombstones = Tombstones {
                    deleted: self.deps.has_deleted_tombstone(session_id),
                    archived: self.deps.has_archive_tombstone(session_id),
                };
                let presence = SessionPresence {
                    archived: session.archived,
                    in_list: self.deps.sessions().iter().any(|existing| existing.id == session.id),
                };
                let outcome = classify_fetched_session(false, presence, tombstones);
                if outcome == FetchOutcome::Ok && should_append_session(presence.in_list) {
                    self.deps.note_pool_insert(&session.id);
                    self.deps.append_session(&session);
                }
                outcome
            }
            Err(error) => {
                if self.deps.aborted(signal_generation) {
                    return FetchOutcome::Error;
                }
                classify_fetch_error(false, error.code)
            }
        }
    }

    pub fn backfill_pinned_session(&mut self, session_id: &str, signal_generation: Option<u64>) -> BackfillOutcome {
        match self.deps.get_session(session_id, true) {
            Ok(session) => {
                if self.deps.aborted(signal_generation) {
                    return BackfillOutcome::Retry;
                }
                let tombstones = Tombstones {
                    deleted: self.deps.has_deleted_tombstone(session_id),
                    archived: self.deps.has_archive_tombstone(session_id),
                };
                let presence = SessionPresence {
                    archived: session.archived,
                    in_list: self.deps.sessions().iter().any(|existing| existing.id == session.id),
                };
                let outcome = classify_backfill_session(false, presence, tombstones);
                if outcome == BackfillOutcome::Ok && should_append_session(presence.in_list) {
                    self.deps.note_pool_insert(&session.id);
                    self.deps.append_session(&session);
                }
                outcome
            }
            Err(error) => {
                if self.deps.aborted(signal_generation) {
                    return BackfillOutcome::Retry;
                }
                classify_backfill_error(false, error.code)
            }
        }
    }

    pub fn select_session(&mut self, session_id: &str, opts: &SelectOptions) {
        let source = opts.source.as_deref().unwrap_or("sidebar");
        self.navigation_attempt += 1;
        let attempt = self.navigation_attempt;
        let already_active = self.deps.active_session_id().as_deref() == Some(session_id);
        let track_timing = !(opts.skip_track || already_active);
        if track_timing {
            self.deps.start_open_timing(session_id);
        }
        if !self.deps.sessions().iter().any(|session| session.id == session_id) {
            if self.fetch_session_into_list(session_id, None) != FetchOutcome::Ok {
                return;
            }
            if attempt != self.navigation_attempt {
                return;
            }
        }
        let messages_loaded = self.deps.has_loaded_messages(session_id);
        let resumed_navigation = !already_active;
        let loading_for_baseline = !messages_loaded;
        if loading_for_baseline {
            self.deps.prefetch_main_conversation(session_id);
        }
        let url_mode = opts.url_mode.clone().unwrap_or_else(|| "push".to_string());
        if url_mode == "push" {
            self.deps.set_main_view("chat");
        }
        self.deps.write_session_url(session_id, &url_mode);
        self.selection_generation += 1;
        let generation = self.selection_generation;
        self.deps.set_session_loading(loading_for_baseline);
        self.deps.activate_read_scope(session_id);
        self.deps.set_active_session_id(session_id);
        if !opts.skip_track && resumed_navigation {
            let is_worktree = self
                .deps
                .sessions()
                .iter()
                .find(|session| session.id == session_id)
                .map(|session| self.deps.is_worktree(session))
                .unwrap_or(false);
            self.deps.track_session_resumed(source, is_worktree);
        }
        if self.deps.has_unread(session_id) {
            self.deps.clear_unread(session_id);
        }
        self.deps.clear_file_diff();
        if let Some(selected) = self.deps.sessions().iter().find(|session| session.id == session_id).cloned() {
            if let Some(workspace_id) = self.deps.workspace_of(&selected) {
                if self.deps.stored_active_workspace_id().as_deref() != Some(workspace_id.as_str()) {
                    self.deps.select_workspace(&workspace_id);
                }
            }
        }
        self.deps.refresh_sidecars(session_id, opts.skip_status_refresh);
        self.deps.when_main_conversation_loaded(session_id);
        let _ = generation;
        if track_timing {
            self.deps.complete_open_timing(messages_loaded);
        }
    }

    pub fn open_session_link(&mut self, session_id: &str, source: &str) {
        if !self.deps.sessions().iter().any(|session| session.id == session_id) {
            self.navigation_attempt += 1;
            let attempt = self.navigation_attempt;
            let outcome = self.fetch_session_into_list(session_id, None);
            if attempt != self.navigation_attempt {
                return;
            }
            if outcome != FetchOutcome::Ok {
                let key = if outcome == FetchOutcome::NotFound { "sessions.notFound" } else { "sessions.openFailed" };
                let title = self.deps.translate(key);
                self.deps.push_warning(&title);
                return;
            }
        }
        let options = SelectOptions { source: Some(source.to_string()), ..SelectOptions::default() };
        self.select_session(session_id, &options);
    }

    pub fn begin_navigation(&mut self) -> u64 {
        self.navigation_attempt += 1;
        self.navigation_attempt
    }

    pub fn is_current_navigation(&self, navigation: u64) -> bool {
        navigation == self.navigation_attempt
    }
}
