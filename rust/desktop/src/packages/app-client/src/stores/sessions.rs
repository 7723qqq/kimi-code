//! Port of `packages/app-client/src/stores/sessions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::lib::session_recency::{insert_session_by_recency, SessionRecencyItem};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessions.ts";
pub const TS_LINES: usize = 64;
pub const PINNED_SESSIONS_STORAGE_KEY: &str = "kimi.sessions.pinned";

impl SessionRecencyItem for AppSession {
    fn id(&self) -> &str { &self.id }
    fn updated_at(&self) -> &str { &self.updatedAt }
}

pub trait PinnedSessionsStorage {
    fn load_pinned(&self) -> Vec<String>;
    fn save_pinned(&mut self, ids: &[String]);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionsStoreState {
    pub sessions: Vec<AppSession>,
    pub active_session_id: Option<String>,
    pub pinned_session_ids: Vec<String>,
}

fn store_slot() -> &'static Mutex<SessionsStoreState> {
    static STORE: OnceLock<Mutex<SessionsStoreState>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(SessionsStoreState::default()))
}

pub fn sessions_store_snapshot() -> SessionsStoreState {
    store_slot().lock().unwrap().clone()
}

pub fn reset_sessions_store() {
    *store_slot().lock().unwrap() = SessionsStoreState::default();
}

pub fn initialize_pinned_from_storage(storage: &dyn PinnedSessionsStorage) {
    store_slot().lock().unwrap().pinned_session_ids = storage.load_pinned();
}

pub fn sync_pinned_from_storage(storage: &dyn PinnedSessionsStorage) {
    initialize_pinned_from_storage(storage);
}

pub fn set_sessions(next: Vec<AppSession>) {
    store_slot().lock().unwrap().sessions = next;
}

pub fn update_session(id: &str, update: impl FnOnce(&AppSession) -> AppSession) {
    let mut state = store_slot().lock().unwrap();
    let mut update = Some(update);
    state.sessions = state.sessions.iter().map(|session| if session.id == id { update.take().unwrap()(session) } else { session.clone() }).collect();
}

pub fn upsert_session_sorted(session: AppSession) {
    let mut state = store_slot().lock().unwrap();
    state.sessions = insert_session_by_recency(&state.sessions, session);
}

pub fn append_session(session: AppSession) {
    store_slot().lock().unwrap().sessions.push(session);
}

pub fn remove_session(id: &str) {
    store_slot().lock().unwrap().sessions.retain(|session| session.id != id);
}

pub fn set_active_session_id(id: Option<String>) {
    store_slot().lock().unwrap().active_session_id = id;
}

pub fn set_pinned_session_ids(ids: Vec<String>, storage: &mut dyn PinnedSessionsStorage) {
    let mut state = store_slot().lock().unwrap();
    if state.pinned_session_ids == ids { return; }
    state.pinned_session_ids = ids.clone();
    storage.save_pinned(&ids);
}

pub fn active_session_id() -> Option<String> {
    store_slot().lock().unwrap().active_session_id.clone()
}

pub fn reconcile_work_baseline(
    current_sessions: &[crate::packages::app_core::src::api::types::AppSession],
    baseline_sessions: &[crate::packages::app_core::src::api::types::AppSession],
    run: &crate::packages::app_client::src::composables::useSessionWorkReconcile::SessionWorkBaselineRun,
    approvals_by_session: &std::collections::HashMap<String, usize>,
    questions_by_session: &std::collections::HashMap<String, usize>,
) -> crate::packages::app_client::src::composables::useSessionWorkReconcile::SessionWorkReconcileOutcome {
    crate::packages::app_client::src::composables::useSessionWorkReconcile::apply_session_work_baseline(
        current_sessions,
        baseline_sessions,
        run,
        approvals_by_session,
        questions_by_session,
    )
}

pub fn session_held_prompt_entries(
    sessions: &[crate::packages::app_core::src::api::types::AppSession],
) -> Vec<String> {
    crate::packages::app_client::src::composables::useSessionWorktreeSync::held_prompt_entries(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Storage { saved: Vec<Vec<String>>, initial: Vec<String> }
    impl PinnedSessionsStorage for Storage {
        fn load_pinned(&self) -> Vec<String> { self.initial.clone() }
        fn save_pinned(&mut self, ids: &[String]) { self.saved.push(ids.to_vec()); }
    }
    fn session(id: &str, updated: &str) -> AppSession {
        let mut s = AppSession::default();
        s.id = id.into();
        s.updatedAt = updated.into();
        s
    }

    #[core::prelude::v1::test]
    fn mutates_sessions_and_persists_pinned_changes() {
        reset_sessions_store();
        let mut storage = Storage { saved: vec![], initial: vec!["s1".into()] };
        initialize_pinned_from_storage(&storage);
        assert_eq!(sessions_store_snapshot().pinned_session_ids, vec!["s1"]);
        set_sessions(vec![session("b", "2026-01-03"), session("a", "2026-01-01")]);
        upsert_session_sorted(session("c", "2026-01-02"));
        assert_eq!(sessions_store_snapshot().sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["b", "c", "a"]);
        update_session("a", |s| { let mut n = s.clone(); n.title = "renamed".into(); n });
        assert_eq!(sessions_store_snapshot().sessions.iter().find(|s| s.id == "a").unwrap().title, "renamed");
        append_session(session("d", "2026-01-04"));
        remove_session("b");
        assert_eq!(sessions_store_snapshot().sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["c", "a", "d"]);
        set_active_session_id(Some("c".into()));
        assert_eq!(active_session_id().as_deref(), Some("c"));
        set_pinned_session_ids(vec!["s1".into()], &mut storage);
        assert!(storage.saved.is_empty());
        set_pinned_session_ids(vec!["s2".into()], &mut storage);
        assert_eq!(storage.saved, vec![vec!["s2".to_string()]]);
        reset_sessions_store();
    }
}