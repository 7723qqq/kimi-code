//! Port of `packages/app-client/src/stores/sessionList.ts` (1264 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionList.ts";
pub const TS_LINES: usize = 1264;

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

#[derive(Clone, Default)]
pub struct SessionListHooks {
    pub pushOperationFailure: Option<std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>>,
    pub onSessionsArchivedLocally: Option<std::sync::Arc<dyn Fn(&[String]) + Send + Sync>>,
    pub onSessionDeletedLocally: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>,
    pub notify: Option<std::sync::Arc<dyn Fn(&Value) + Send + Sync>>,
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
    restored_at_by_session: Vec<(String, i64)>,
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

    pub fn restored_at(&self, session_id: &str) -> Option<i64> {
        self.restored_at_by_session
            .iter()
            .find(|(id, _)| id == session_id)
            .map(|(_, at)| *at)
    }

    pub fn mark_restored_recently(&mut self, session_id: &str, now_ms: i64) {
        self.restored_at_by_session.retain(|(id, _)| id != session_id);
        while self.restored_at_by_session.len() >= ARCHIVE_TOMBSTONE_CAP {
            self.restored_at_by_session.remove(0);
        }
        self.restored_at_by_session.push((session_id.to_string(), now_ms));
    }

    pub fn clear_restored_recently(&mut self, id: &str) {
        self.restored_recently.retain(|existing| existing != id);
        self.restored_at_by_session.retain(|(existing, _)| existing != id);
    }

    pub fn tombstones_empty(&self) -> bool {
        self.archived.is_empty() && self.deleted.is_empty()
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

/// Cursor-time, live-hydration & title-generation bookkeeping from `stores/sessionList.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionListRuntimeState {
    cursor_times: std::collections::BTreeMap<String, i64>,
    pending_live_hydrate_ids: Vec<String>,
    title_gen_attempts: std::collections::BTreeMap<String, (usize, bool)>,
}

impl SessionListRuntimeState {
    pub fn note_cursor_time(&mut self, session_id: &str, updated_at: &str) -> Option<String> {
        if let Some(ms) = parse_iso_ms(updated_at) {
            self.cursor_times.insert(session_id.to_string(), ms);
        }
        Some(session_id.to_string())
    }

    pub fn reanchor_cursor(&mut self, sessions: &[ListSession], listed_at_ms: i64) -> Option<String> {
        let mut anchor: Option<&ListSession> = None;
        for s in sessions {
            let Some(ms) = parse_iso_ms(&s.updated_at) else {
                continue;
            };
            if ms <= listed_at_ms {
                continue;
            }
            let replace = match anchor {
                None => true,
                Some(cur) => parse_iso_ms(&cur.updated_at).map(|c| ms < c).unwrap_or(true),
            };
            if replace {
                anchor = Some(s);
            }
        }
        let target = anchor?;
        self.note_cursor_time(&target.id, &target.updated_at)
    }

    pub fn enqueue_live_hydrate(&mut self, session_id: &str) {
        if !self.pending_live_hydrate_ids.iter().any(|id| id == session_id) {
            self.pending_live_hydrate_ids.push(session_id.to_string());
        }
    }

    pub fn take_pending_live_hydrate_ids(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_live_hydrate_ids)
    }

    pub fn can_attempt_title_gen(&self, session_id: &str) -> bool {
        match self.title_gen_attempts.get(session_id) {
            None => true,
            Some((attempts, done)) => !done && *attempts < TITLE_GEN_MAX_ATTEMPTS,
        }
    }

    pub fn record_title_gen_attempt(&mut self, session_id: &str, done: bool) {
        let entry = self
            .title_gen_attempts
            .entry(session_id.to_string())
            .or_insert((0, false));
        entry.0 += 1;
        entry.1 = done;
    }

    pub fn reset_session_list(&mut self) {
        self.cursor_times.clear();
        self.pending_live_hydrate_ids.clear();
        self.title_gen_attempts.clear();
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

thread_local! {
    static SESSION_LIST_HOOKS: std::cell::RefCell<Option<SessionListHooks>> =
        const { std::cell::RefCell::new(None) };
}

pub fn set_session_list_hooks(next: Option<SessionListHooks>) {
    SESSION_LIST_HOOKS.with(|slot| *slot.borrow_mut() = next);
}

/// Full stateful counterpart of `useSessionListStore` in
/// `packages/app-client/src/stores/sessionList.ts`.
#[derive(Clone, Debug, Default)]
pub struct SessionListStore {
    pub sessions_fully_loaded: bool,
    pub flat_sessions_next_page_token: Option<String>,
    pub flat_sessions_has_more: bool,
    pub flat_sessions_loading: bool,
    pub flat_sessions_loading_more: bool,
    pub flat_sessions_seeded: bool,
    pub done_sessions: Vec<ListSession>,
    pub done_sessions_next_page_token: Option<String>,
    pub done_sessions_has_more: bool,
    pub done_sessions_loading: bool,
    pub done_sessions_loading_more: bool,
    pub done_sessions_seeded: bool,
    pub tombstones: SessionTombstones,
    pub runtime: SessionListRuntimeState,
    pub grouped_drain_serial: u64,
    pub background_generation: u64,
    pub archive_in_flight_ids: std::collections::HashSet<String>,
    pub archive_confirmed_ids: std::collections::HashSet<String>,
}

impl SessionListStore {
    pub fn new() -> Self {
        Self {
            flat_sessions_has_more: true,
            done_sessions_has_more: true,
            ..Self::default()
        }
    }

    pub fn background_read_options(&self) -> (bool, u64) {
        (true, self.background_generation)
    }

    pub fn cancel_background_reads(&mut self) {
        self.background_generation = self.background_generation.wrapping_add(1);
        self.grouped_drain_serial = self.grouped_drain_serial.wrapping_add(1);
        let _ = self.runtime.take_pending_live_hydrate_ids();
        self.flat_sessions_loading = false;
        self.flat_sessions_loading_more = false;
        self.done_sessions_loading = false;
        self.done_sessions_loading_more = false;
    }

    pub fn apply_sessions_archived_locally(
        &mut self,
        ids: &[String],
        archived: bool,
        live_sessions: &mut Vec<ListSession>,
        on_end_rating: &mut dyn FnMut(&str),
        on_archived_locally: &mut dyn FnMut(&[String]),
    ) {
        let id_set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        if archived {
            for id in ids {
                on_end_rating(id);
                self.tombstones.add_archive_tombstone(id);
            }
            let updated = archive_locally(&self.done_sessions, live_sessions, ids);
            self.done_sessions = updated;
            live_sessions.retain(|s| !id_set.contains(s.id.as_str()));
            on_archived_locally(ids);
            let hooks = SESSION_LIST_HOOKS.with(|slot| slot.borrow().clone());
            if let Some(callback) = hooks.and_then(|hooks| hooks.onSessionsArchivedLocally) { callback(ids); }
            return;
        }
        for id in ids {
            self.tombstones.clear_archive_tombstone(id);
            self.tombstones.add_restored_recently(id);
        }
        let copies: Vec<ListSession> = self
            .done_sessions
            .iter()
            .filter(|s| id_set.contains(s.id.as_str()))
            .cloned()
            .collect();
        self.done_sessions.retain(|s| !id_set.contains(s.id.as_str()));
        for mut copy in copies {
            if !live_sessions.iter().any(|s| s.id == copy.id) {
                copy.archived = false;
                self.tombstones.note_pool_insert(&copy.id);
                live_sessions.push(copy);
            }
        }
        sort_desc(live_sessions);
    }

    pub fn note_session_deleted(&mut self, session_id: &str) {
        self.tombstones.add_deleted_tombstone(session_id);
    }

    pub fn apply_session_deleted_locally(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        on_end_rating: &mut dyn FnMut(&str),
        on_deleted_locally: &mut dyn FnMut(&str),
    ) {
        on_end_rating(id);
        self.tombstones.add_deleted_tombstone(id);
        live_sessions.retain(|s| s.id != id);
        self.done_sessions.retain(|s| s.id != id);
        on_deleted_locally(id);
        let hooks = SESSION_LIST_HOOKS.with(|slot| slot.borrow().clone());
        if let Some(callback) = hooks.and_then(|hooks| hooks.onSessionDeletedLocally) { callback(id); }
    }

    pub fn archive_session(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        api_archive: &mut dyn FnMut(&str) -> Result<(), String>,
        on_end_rating: &mut dyn FnMut(&str),
        on_archived_locally: &mut dyn FnMut(&[String]),
    ) -> Result<(), String> {
        on_end_rating(id);
        self.archive_confirmed_ids.remove(id);
        self.archive_in_flight_ids.insert(id.to_string());
        let result = api_archive(id);
        self.archive_in_flight_ids.remove(id);
        match result {
            Ok(()) => {
                self.archive_confirmed_ids.remove(id);
                self.apply_sessions_archived_locally(
                    &[id.to_string()],
                    true,
                    live_sessions,
                    on_end_rating,
                    on_archived_locally,
                );
                Ok(())
            }
            Err(err) => {
                if self.archive_confirmed_ids.remove(id) {
                    Ok(())
                } else {
                    Err(err)
                }
            }
        }
    }

    pub fn delete_session_with_options(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        api_delete: &mut dyn FnMut(&str) -> Result<(), String>,
        on_end_rating: &mut dyn FnMut(&str),
        on_deleted_locally: &mut dyn FnMut(&str),
    ) -> bool {
        on_end_rating(id);
        match api_delete(id) {
            Ok(()) => {
                self.apply_session_deleted_locally(id, live_sessions, on_end_rating, on_deleted_locally);
                true
            }
            Err(_) if self.tombstones.has_deleted_tombstone(id) => {
                self.apply_session_deleted_locally(id, live_sessions, on_end_rating, on_deleted_locally);
                true
            }
            Err(_) => false,
        }
    }

    pub fn delete_session(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        api_delete: &mut dyn FnMut(&str) -> Result<(), String>,
        on_end_rating: &mut dyn FnMut(&str),
        on_deleted_locally: &mut dyn FnMut(&str),
    ) -> bool {
        self.delete_session_with_options(id, live_sessions, api_delete, on_end_rating, on_deleted_locally)
    }

    pub fn apply_remote_session_archived(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        on_end_rating: &mut dyn FnMut(&str),
        on_archived_locally: &mut dyn FnMut(&[String]),
    ) -> bool {
        if self.archive_in_flight_ids.remove(id) {
            self.archive_confirmed_ids.insert(id.to_string());
        }
        self.tombstones.clear_restored_recently(id);
        self.tombstones.add_archive_tombstone(id);
        self.apply_sessions_archived_locally(
            &[id.to_string()],
            true,
            live_sessions,
            on_end_rating,
            on_archived_locally,
        );
        true
    }

    pub fn apply_remote_session_restored(
        &mut self,
        session: ListSession,
        live_sessions: &mut Vec<ListSession>,
        on_end_rating: &mut dyn FnMut(&str),
        on_archived_locally: &mut dyn FnMut(&[String]),
    ) -> bool {
        let already_live = live_sessions.iter().any(|s| s.id == session.id);
        if !should_restore_remote(
            self.tombstones.has_deleted_tombstone(&session.id),
            self.tombstones.has_archive_tombstone(&session.id),
            already_live,
        ) {
            return false;
        }
        if session.archived {
            return false;
        }
        let id = session.id.clone();
        self.tombstones.note_pool_insert(&id);
        live_sessions.retain(|s| s.id != id);
        live_sessions.push(session);
        sort_desc(live_sessions);
        self.apply_sessions_archived_locally(&[id], false, live_sessions, on_end_rating, on_archived_locally);
        true
    }

    pub fn restore_session(
        &mut self,
        id: &str,
        live_sessions: &mut Vec<ListSession>,
        api_restore: &mut dyn FnMut(&str) -> Result<ListSession, String>,
        on_end_rating: &mut dyn FnMut(&str),
        on_archived_locally: &mut dyn FnMut(&[String]),
    ) -> bool {
        let Ok(restored) = api_restore(id) else { return false };
        if self.tombstones.has_deleted_tombstone(id) {
            return false;
        }
        self.tombstones.note_pool_insert(&restored.id);
        live_sessions.retain(|s| s.id != restored.id);
        live_sessions.push(restored);
        sort_desc(live_sessions);
        self.apply_sessions_archived_locally(
            &[id.to_string()],
            false,
            live_sessions,
            on_end_rating,
            on_archived_locally,
        );
        true
    }

    pub fn maybe_generate_session_title(
        &mut self,
        session_id: &str,
        auto_session_title: bool,
        generate: &mut dyn FnMut(&str) -> Option<String>,
    ) -> Option<String> {
        if !auto_session_title || !self.runtime.can_attempt_title_gen(session_id) {
            return None;
        }
        let title = generate(session_id);
        self.runtime.record_title_gen_attempt(session_id, title.is_some());
        title
    }

    pub fn rename_session(
        &mut self,
        id: &str,
        title: &str,
        live_sessions: &mut [ListSession],
        api_update: &mut dyn FnMut(&str, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        api_update(id, title)?;
        if let Some(s) = live_sessions.iter_mut().find(|s| s.id == id) {
            s.title = title.to_string();
        }
        if let Some(s) = self.done_sessions.iter_mut().find(|s| s.id == id) {
            s.title = title.to_string();
        }
        Ok(())
    }

    pub fn regenerate_session_title(
        &mut self,
        id: &str,
        api_gen: &mut dyn FnMut(&str) -> Option<String>,
    ) -> Option<String> {
        let title = api_gen(id)?;
        if let Some(s) = self.done_sessions.iter_mut().find(|s| s.id == id) {
            s.title = title.clone();
        }
        Some(title)
    }

    pub fn load_archived_sessions(
        &self,
        api_list: &mut dyn FnMut() -> Result<Vec<ListSession>, String>,
    ) -> Result<Vec<ListSession>, String> {
        api_list()
    }

    pub fn loaded_in_workspace(&self, live_sessions: &[ListSession], workspace_id: &str) -> Vec<ListSession> {
        live_sessions
            .iter()
            .filter(|s| s.workspace_id.as_deref() == Some(workspace_id))
            .cloned()
            .collect()
    }

    pub fn list_all_sessions_global(
        &self,
        api: &dyn SessionListApi,
    ) -> Result<(Vec<ListSession>, bool), String> {
        let page = api.list_sessions_global()?;
        let sessions = page
            .items
            .into_iter()
            .map(|mut s| {
                s.title = with_fallback_session_title(&s.title, s.last_prompt.as_deref(), &s.id);
                s
            })
            .collect();
        Ok((sessions, page.unavailable_hosts.is_empty()))
    }

    pub fn set_sessions_preserving_live_usage(
        &self,
        incoming: Vec<ListSession>,
        live_sessions: &mut Vec<ListSession>,
        session_event_count: &dyn Fn(&str) -> usize,
    ) {
        let filtered = self.tombstones.filter_tombstoned(&incoming);
        let merged = self.tombstones.merge_concurrent_inserts(filtered, live_sessions);
        let live_by_id: std::collections::HashMap<String, ListSession> = live_sessions
            .iter()
            .cloned()
            .map(|s| (s.id.clone(), s))
            .collect();
        *live_sessions = merged
            .into_iter()
            .map(|s| match live_by_id.get(&s.id) {
                Some(live) if session_event_count(&s.id) > 0 => live.clone(),
                _ => s,
            })
            .collect();
    }

    pub fn map_session_groups(
        &mut self,
        groups: &[SessionGroupInput],
        workspaces: &[(String, String)],
        complete: bool,
    ) -> MappedSessionGroupsResult {
        let group_by_id: std::collections::HashMap<&str, &SessionGroupInput> = groups
            .iter()
            .map(|g| (g.workspace_id.as_str(), g))
            .collect();
        let mut loaded = Vec::new();
        let mut loaded_ids = std::collections::HashSet::new();
        let mut has_more = std::collections::BTreeMap::new();
        let mut cursors = std::collections::BTreeMap::new();
        let mut counts = std::collections::BTreeMap::new();
        for (ws_id, ws_root) in workspaces {
            let Some(group) = group_by_id.get(ws_id.as_str()) else {
                has_more.insert(ws_id.clone(), !complete);
                cursors.insert(ws_id.clone(), None);
                counts.insert(ws_id.clone(), SESSIONS_EXPAND_BATCH as usize);
                continue;
            };
            let items: Vec<ListSession> = group
                .sessions
                .iter()
                .filter(|s| {
                    !self.tombstones.has_archive_tombstone(&s.id)
                        && !self.tombstones.has_deleted_tombstone(&s.id)
                        && s.last_prompt.as_deref().is_some_and(|p| !p.is_empty())
                })
                .map(|s| {
                    let mut next = s.clone();
                    if next.cwd.is_empty() {
                        next.cwd = ws_root.clone();
                    }
                    next.title = with_fallback_session_title(&next.title, next.last_prompt.as_deref(), &next.id);
                    next
                })
                .collect();
            for s in &items {
                if loaded_ids.insert(s.id.clone()) {
                    loaded.push(s.clone());
                }
            }
            has_more.insert(ws_id.clone(), (items.len() as f64) < group.total);
            let cursor = items
                .last()
                .and_then(|s| self.runtime.note_cursor_time(&s.id, &s.updated_at));
            cursors.insert(ws_id.clone(), cursor);
            counts.insert(ws_id.clone(), items.len().max(SESSIONS_EXPAND_BATCH as usize));
        }
        let mut live_ids = Vec::new();
        for group in groups {
            for item in &group.sessions {
                if item.busy || item.pending_interaction == "approval" || item.pending_interaction == "question" {
                    live_ids.push(item.id.clone());
                }
            }
        }
        sort_desc(&mut loaded);
        MappedSessionGroupsResult { loaded, has_more, cursors, counts, live_ids }
    }

    pub fn fire_first_session_group_page(
        &mut self,
        api: &dyn SessionListApi,
    ) -> (Result<SessionGroupsApiPage, String>, u64) {
        self.cancel_background_reads();
        self.grouped_drain_serial += 1;
        let serial = self.grouped_drain_serial;
        let page = api.list_session_groups(SESSIONS_EXPAND_BATCH as usize, None);
        (page, serial)
    }

    pub fn drain_remaining_session_groups(
        &mut self,
        api: &dyn SessionListApi,
        first_page: SessionGroupsApiPage,
        serial: u64,
        workspaces: &[(String, String)],
        live_sessions: &mut Vec<ListSession>,
        session_event_count: &dyn Fn(&str) -> usize,
    ) -> Result<(), String> {
        let mut groups = first_page.groups;
        let mut page_token = first_page.next_page_token;
        while let Some(token) = page_token {
            if serial != self.grouped_drain_serial {
                return Ok(());
            }
            let next = api.list_session_groups(SESSIONS_EXPAND_BATCH as usize, Some(&token))?;
            groups.extend(next.groups);
            page_token = next.next_page_token;
        }
        if serial != self.grouped_drain_serial {
            return Ok(());
        }
        let mapped = self.map_session_groups(&groups, workspaces, true);
        if self.sessions_fully_loaded {
            let fresh_ids: std::collections::HashSet<&str> = mapped.loaded.iter().map(|s| s.id.as_str()).collect();
            let mut merged = mapped.loaded.clone();
            merged.extend(live_sessions.iter().filter(|s| !fresh_ids.contains(s.id.as_str())).cloned());
            sort_desc(&mut merged);
            self.set_sessions_preserving_live_usage(merged, live_sessions, session_event_count);
        } else {
            self.set_sessions_preserving_live_usage(mapped.loaded, live_sessions, session_event_count);
        }
        for id in mapped.live_ids {
            self.hydrate_live_session(api, &id, live_sessions, session_event_count);
        }
        Ok(())
    }

    pub fn hydrate_live_session(
        &self,
        api: &dyn SessionListApi,
        session_id: &str,
        live_sessions: &mut [ListSession],
        session_event_count: &dyn Fn(&str) -> usize,
    ) -> bool {
        if self.tombstones.has_archive_tombstone(session_id)
            || self.tombstones.has_deleted_tombstone(session_id)
        {
            return false;
        }
        let start_events = session_event_count(session_id);
        let started_restored_at = self.tombstones.restored_at(session_id);
        let Ok(fresh) = api.get_session(session_id) else {
            return false;
        };
        if self.tombstones.has_archive_tombstone(session_id)
            || self.tombstones.has_deleted_tombstone(session_id)
            || self.tombstones.restored_at(session_id) != started_restored_at
            || session_event_count(session_id) != start_events
        {
            return false;
        }
        if let Some(target) = live_sessions.iter_mut().find(|s| s.id == session_id) {
            target.busy = fresh.busy;
            target.pending_interaction = fresh.pending_interaction;
            return true;
        }
        false
    }

    pub fn load_initial_sessions_by_workspace(
        &mut self,
        api: &dyn SessionListApi,
        workspaces: &[(String, String)],
        live_sessions: &mut Vec<ListSession>,
    ) -> Result<Vec<ListSession>, String> {
        let _ = self.runtime.take_pending_live_hydrate_ids();
        if workspaces.is_empty() {
            let (sessions, complete) = self.list_all_sessions_global(api)?;
            let final_sessions = if complete {
                sessions
            } else {
                merge_partial_sessions_with_cached(&sessions, live_sessions)
            };
            self.sessions_fully_loaded = complete;
            return Ok(final_sessions);
        }
        let (first_res, _serial) = self.fire_first_session_group_page(api);
        let first_page = first_res?;
        let complete = first_page.next_page_token.is_none();
        let mapped = self.map_session_groups(&first_page.groups, workspaces, complete);
        self.sessions_fully_loaded = false;
        for id in &mapped.live_ids {
            self.runtime.enqueue_live_hydrate(id);
        }
        Ok(mapped.loaded)
    }

    pub fn upsert_flat_sessions_page(
        &mut self,
        page: SessionsApiPage,
        live_sessions: &mut Vec<ListSession>,
        visible_workspace_ids: &std::collections::HashSet<String>,
        exclude_pinned: Option<&std::collections::HashSet<String>>,
    ) -> usize {
        let existing: std::collections::HashSet<String> = live_sessions.iter().map(|s| s.id.clone()).collect();
        let mut fresh: Vec<ListSession> = page
            .items
            .iter()
            .filter(|s| {
                !existing.contains(&s.id)
                    && !self.tombstones.has_archive_tombstone(&s.id)
                    && !self.tombstones.has_deleted_tombstone(&s.id)
                    && s.last_prompt.as_deref().is_some_and(|p| !p.is_empty())
            })
            .map(|s| {
                let mut next = s.clone();
                next.title = with_fallback_session_title(&next.title, next.last_prompt.as_deref(), &next.id);
                next
            })
            .collect();
        for next in &fresh {
            self.tombstones.note_pool_insert(&next.id);
        }
        if !fresh.is_empty() {
            live_sessions.append(&mut fresh);
            sort_desc(live_sessions);
        }
        self.flat_sessions_next_page_token = page.next_page_token;
        self.flat_sessions_has_more = page.has_more;
        page.items
            .iter()
            .filter(|s| {
                if s.last_prompt.as_deref().unwrap_or("").is_empty()
                    || self.tombstones.has_archive_tombstone(&s.id)
                    || self.tombstones.has_deleted_tombstone(&s.id)
                {
                    return false;
                }
                let wid = s.workspace_id.as_deref().unwrap_or("");
                if !visible_workspace_ids.contains(wid) {
                    return false;
                }
                if exclude_pinned.is_some_and(|set| set.contains(wid)) {
                    return false;
                }
                true
            })
            .count()
    }

    pub fn fetch_flat_sessions_first_page(
        &mut self,
        api: &dyn SessionListApi,
        live_sessions: &mut Vec<ListSession>,
        visible_workspace_ids: &std::collections::HashSet<String>,
    ) -> Result<(), String> {
        let page = api.list_sessions_flat(FLAT_SESSIONS_PAGE_SIZE as usize, None, false)?;
        let _ = self.upsert_flat_sessions_page(page, live_sessions, visible_workspace_ids, None);
        self.flat_sessions_seeded = true;
        Ok(())
    }

    pub fn ensure_flat_sessions(
        &mut self,
        api: &dyn SessionListApi,
        live_sessions: &mut Vec<ListSession>,
        visible_workspace_ids: &std::collections::HashSet<String>,
    ) -> Result<(), String> {
        if self.flat_sessions_seeded || self.flat_sessions_loading {
            return Ok(());
        }
        self.flat_sessions_loading = true;
        let res = self.fetch_flat_sessions_first_page(api, live_sessions, visible_workspace_ids);
        self.flat_sessions_loading = false;
        res
    }

    pub fn load_more_flat_sessions(
        &mut self,
        api: &dyn SessionListApi,
        live_sessions: &mut Vec<ListSession>,
        visible_workspace_ids: &std::collections::HashSet<String>,
        exclude_pinned: Option<&std::collections::HashSet<String>>,
    ) -> Result<(), String> {
        if self.flat_sessions_loading || self.flat_sessions_loading_more || !self.flat_sessions_has_more {
            return Ok(());
        }
        self.flat_sessions_loading_more = true;
        let outcome = (|| -> Result<(), String> {
            if !self.flat_sessions_seeded {
                self.fetch_flat_sessions_first_page(api, live_sessions, visible_workspace_ids)?;
                return Ok(());
            }
            for _ in 0..FLAT_LOAD_MORE_MAX_PAGES {
                let Some(token) = self.flat_sessions_next_page_token.clone() else {
                    break;
                };
                if !self.flat_sessions_has_more {
                    break;
                }
                let page = api.list_sessions_flat(FLAT_SESSIONS_PAGE_SIZE as usize, Some(&token), false)?;
                let added = self.upsert_flat_sessions_page(page, live_sessions, visible_workspace_ids, exclude_pinned);
                if added > 0 {
                    break;
                }
            }
            Ok(())
        })();
        self.flat_sessions_loading_more = false;
        outcome
    }

    pub fn ensure_sidebar_flat_sessions(
        &mut self,
        api: &dyn SessionListApi,
        live_sessions: &mut Vec<ListSession>,
        visible_workspace_ids: &std::collections::HashSet<String>,
        pinned_workspace_ids: &std::collections::HashSet<String>,
        min_unpinned_count: usize,
    ) -> Result<(), String> {
        self.ensure_flat_sessions(api, live_sessions, visible_workspace_ids)?;
        let unpinned = live_sessions
            .iter()
            .filter(|s| {
                let wid = s.workspace_id.as_deref().unwrap_or("");
                visible_workspace_ids.contains(wid) && !pinned_workspace_ids.contains(wid)
            })
            .count();
        if self.flat_sessions_seeded && self.flat_sessions_has_more && unpinned < min_unpinned_count {
            self.load_more_flat_sessions(api, live_sessions, visible_workspace_ids, Some(pinned_workspace_ids))?;
        }
        Ok(())
    }

    pub fn fetch_done_sessions_first_page(&mut self, api: &dyn SessionListApi) -> Result<(), String> {
        let page = api.list_sessions_flat(FLAT_SESSIONS_PAGE_SIZE as usize, None, true)?;
        let mut seen = std::collections::HashSet::new();
        let fresh: Vec<ListSession> = page
            .items
            .into_iter()
            .filter(|s| s.last_prompt.as_deref().is_some_and(|p| !p.is_empty()))
            .filter(|s| !self.tombstones.has_restored_recently(&s.id) && !self.tombstones.has_deleted_tombstone(&s.id))
            .filter(|s| seen.insert(s.id.clone()))
            .map(|mut s| {
                s.title = with_fallback_session_title(&s.title, s.last_prompt.as_deref(), &s.id);
                s
            })
            .collect();
        let mut preserved: Vec<ListSession> = self
            .done_sessions
            .iter()
            .filter(|s| self.tombstones.has_archive_tombstone(&s.id) && !seen.contains(&s.id))
            .cloned()
            .collect();
        preserved.extend(fresh);
        self.done_sessions = preserved;
        self.done_sessions_next_page_token = page.next_page_token;
        self.done_sessions_has_more = page.has_more;
        Ok(())
    }

    pub fn ensure_done_sessions(&mut self, api: &dyn SessionListApi) -> Result<(), String> {
        if self.done_sessions_seeded || self.done_sessions_loading {
            return Ok(());
        }
        self.done_sessions_loading = true;
        let res = self.fetch_done_sessions_first_page(api);
        if res.is_ok() {
            self.done_sessions_seeded = true;
        }
        self.done_sessions_loading = false;
        res
    }

    pub fn load_more_done_sessions(&mut self, api: &dyn SessionListApi) -> Result<(), String> {
        if self.done_sessions_loading || self.done_sessions_loading_more || !self.done_sessions_has_more {
            return Ok(());
        }
        self.done_sessions_loading_more = true;
        let outcome = (|| -> Result<(), String> {
            if !self.done_sessions_seeded {
                self.fetch_done_sessions_first_page(api)?;
                self.done_sessions_seeded = true;
                return Ok(());
            }
            let mut pages_left = 3usize;
            loop {
                let Some(token) = self.done_sessions_next_page_token.clone() else {
                    break;
                };
                let page = api.list_sessions_flat(FLAT_SESSIONS_PAGE_SIZE as usize, Some(&token), true)?;
                let existing: std::collections::HashSet<String> = self.done_sessions.iter().map(|s| s.id.clone()).collect();
                let fresh: Vec<ListSession> = page
                    .items
                    .into_iter()
                    .filter(|s| {
                        !existing.contains(&s.id)
                            && !self.tombstones.has_restored_recently(&s.id)
                            && !self.tombstones.has_deleted_tombstone(&s.id)
                            && s.last_prompt.as_deref().is_some_and(|p| !p.is_empty())
                    })
                    .map(|mut s| {
                        s.title = with_fallback_session_title(&s.title, s.last_prompt.as_deref(), &s.id);
                        s
                    })
                    .collect();
                let added = !fresh.is_empty();
                if added {
                    self.done_sessions.extend(fresh);
                }
                self.done_sessions_next_page_token = page.next_page_token;
                self.done_sessions_has_more = page.has_more;
                pages_left -= 1;
                if added || !page.has_more || pages_left == 0 {
                    break;
                }
            }
            Ok(())
        })();
        self.done_sessions_loading_more = false;
        outcome
    }

    pub fn load_first_workspace_page(
        &mut self,
        api: &dyn SessionListApi,
        workspace_id: &str,
        live_sessions: &mut Vec<ListSession>,
    ) -> Result<(Option<String>, bool), String> {
        let page = api.list_workspace_sessions(workspace_id, SESSIONS_EXPAND_BATCH as usize, None)?;
        let existing: std::collections::HashSet<String> = live_sessions.iter().map(|s| s.id.clone()).collect();
        let mut fresh: Vec<ListSession> = page
            .items
            .iter()
            .filter(|s| {
                !existing.contains(&s.id)
                    && !self.tombstones.has_archive_tombstone(&s.id)
                    && !self.tombstones.has_deleted_tombstone(&s.id)
            })
            .map(|s| {
                let mut next = s.clone();
                next.title = with_fallback_session_title(&next.title, next.last_prompt.as_deref(), &next.id);
                next
            })
            .collect();
        for next in &fresh {
            self.tombstones.note_pool_insert(&next.id);
        }
        if !fresh.is_empty() {
            live_sessions.append(&mut fresh);
            sort_desc(live_sessions);
        }
        let cursor = page
            .items
            .last()
            .and_then(|s| self.runtime.note_cursor_time(&s.id, &s.updated_at));
        Ok((cursor, page.has_more))
    }

    pub fn load_more_sessions(
        &mut self,
        api: &dyn SessionListApi,
        workspace_id: &str,
        before_id: Option<&str>,
        live_sessions: &mut Vec<ListSession>,
    ) -> Result<(Option<String>, bool), String> {
        let page = api.list_workspace_sessions(workspace_id, SESSIONS_EXPAND_BATCH as usize, before_id)?;
        let existing: std::collections::HashSet<String> = live_sessions.iter().map(|s| s.id.clone()).collect();
        let mut fresh: Vec<ListSession> = page
            .items
            .iter()
            .filter(|s| {
                !existing.contains(&s.id)
                    && !self.tombstones.has_archive_tombstone(&s.id)
                    && !self.tombstones.has_deleted_tombstone(&s.id)
            })
            .map(|s| {
                let mut next = s.clone();
                next.title = with_fallback_session_title(&next.title, next.last_prompt.as_deref(), &next.id);
                next
            })
            .collect();
        for next in &fresh {
            self.tombstones.note_pool_insert(&next.id);
        }
        if !fresh.is_empty() {
            live_sessions.append(&mut fresh);
            sort_desc(live_sessions);
        }
        let tail = page
            .items
            .iter()
            .rev()
            .find(|s| !self.tombstones.has_archive_tombstone(&s.id) && !self.tombstones.has_deleted_tombstone(&s.id));
        let next_cursor = tail
            .and_then(|s| self.runtime.note_cursor_time(&s.id, &s.updated_at))
            .or_else(|| before_id.map(str::to_string));
        Ok((next_cursor, page.has_more))
    }

    pub fn remove_host_sessions(
        &mut self,
        live_sessions: &mut Vec<ListSession>,
        host_ids: &[String],
        workspace_ids: &[String],
    ) -> Vec<String> {
        if host_ids.is_empty() && workspace_ids.is_empty() {
            return Vec::new();
        }
        let mut removed_ids = Vec::new();
        live_sessions.retain(|s| {
            if self.tombstones.session_matches_hosts(s, host_ids, workspace_ids) {
                removed_ids.push(s.id.clone());
                false
            } else {
                true
            }
        });
        self.done_sessions.retain(|s| {
            if self.tombstones.session_matches_hosts(s, host_ids, workspace_ids) {
                if !removed_ids.contains(&s.id) {
                    removed_ids.push(s.id.clone());
                }
                false
            } else {
                true
            }
        });
        if !removed_ids.is_empty() {
            self.flat_sessions_next_page_token = None;
            self.flat_sessions_seeded = false;
            self.flat_sessions_has_more = true;
            self.done_sessions_next_page_token = None;
            self.done_sessions_seeded = false;
            self.done_sessions_has_more = true;
        }
        removed_ids
    }

    pub fn backfill_workspace_sessions(
        &mut self,
        api: &dyn SessionListApi,
        workspace_id: &str,
        target: usize,
        mut cursor: Option<String>,
        mut has_more: bool,
        live_sessions: &mut Vec<ListSession>,
    ) -> (Option<String>, bool) {
        let mut pages_left = 3usize;
        while pages_left > 0 && self.loaded_in_workspace(live_sessions, workspace_id).len() < target && has_more {
            let loaded_before = self.loaded_in_workspace(live_sessions, workspace_id).len();
            let prev_cursor = cursor.clone();
            let res = match cursor.as_deref() {
                None => self.load_first_workspace_page(api, workspace_id, live_sessions),
                Some(c) => self.load_more_sessions(api, workspace_id, Some(c), live_sessions),
            };
            match res {
                Ok((next_cursor, next_more)) => {
                    cursor = next_cursor;
                    has_more = next_more;
                }
                Err(_) => break,
            }
            pages_left -= 1;
            if self.loaded_in_workspace(live_sessions, workspace_id).len() == loaded_before && cursor == prev_cursor {
                break;
            }
        }
        (cursor, has_more)
    }

    pub fn load_all_sessions(
        &mut self,
        api: &dyn SessionListApi,
        live_sessions: &mut Vec<ListSession>,
        session_event_count: &dyn Fn(&str) -> usize,
    ) -> bool {
        if self.sessions_fully_loaded {
            return true;
        }
        let Ok((sessions, complete)) = self.list_all_sessions_global(api) else {
            return false;
        };
        let final_sessions = if complete {
            sessions
        } else {
            merge_partial_sessions_with_cached(&sessions, live_sessions)
        };
        self.set_sessions_preserving_live_usage(final_sessions, live_sessions, session_event_count);
        self.sessions_fully_loaded = complete;
        complete
    }

    pub fn reset_session_list(&mut self) {
        self.cancel_background_reads();
        self.tombstones.reset();
        self.runtime.reset_session_list();
        self.sessions_fully_loaded = false;
        self.flat_sessions_next_page_token = None;
        self.flat_sessions_has_more = true;
        self.flat_sessions_seeded = false;
        self.done_sessions.clear();
        self.done_sessions_next_page_token = None;
        self.done_sessions_has_more = true;
        self.done_sessions_seeded = false;
        self.archive_in_flight_ids.clear();
        self.archive_confirmed_ids.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionsApiPage {
    pub items: Vec<ListSession>,
    pub next_page_token: Option<String>,
    pub has_more: bool,
    pub unavailable_hosts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionGroupsApiPage {
    pub groups: Vec<SessionGroupInput>,
    pub next_page_token: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MappedSessionGroupsResult {
    pub loaded: Vec<ListSession>,
    pub has_more: std::collections::BTreeMap<String, bool>,
    pub cursors: std::collections::BTreeMap<String, Option<String>>,
    pub counts: std::collections::BTreeMap<String, usize>,
    pub live_ids: Vec<String>,
}

pub trait SessionListApi {
    fn list_sessions_global(&self) -> Result<SessionsApiPage, String>;
    fn list_session_groups(&self, group_page_size: usize, page_token: Option<&str>) -> Result<SessionGroupsApiPage, String>;
    fn list_sessions_flat(&self, page_size: usize, page_token: Option<&str>, archived: bool) -> Result<SessionsApiPage, String>;
    fn list_workspace_sessions(&self, workspace_id: &str, page_size: usize, before_id: Option<&str>) -> Result<SessionsApiPage, String>;
    fn get_session(&self, session_id: &str) -> Result<ListSession, String>;
}

#[derive(Default)]
pub struct DesktopSessionListApi;

fn list_session_from_api(value: &Value) -> Result<ListSession, String> {
    let required = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("session response requires {key}"));
    let optional = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(ListSession { id: required("id")?, title: optional("title").unwrap_or_default(), last_prompt: optional("lastPrompt"),
        updated_at: required("updatedAt")?, cwd: optional("cwd").unwrap_or_default(), workspace_id: optional("workspaceId"), host_id: optional("hostId"),
        archived: value.get("archived").and_then(Value::as_bool).unwrap_or(false), busy: value.get("busy").and_then(Value::as_bool).unwrap_or(false),
        pending_interaction: optional("pendingInteraction").unwrap_or_default(), message_count: value.get("messageCount").and_then(Value::as_f64).unwrap_or(0.0) })
}

impl DesktopSessionListApi {
    fn page(&self, input: Value) -> Result<SessionsApiPage, String> {
        let data = crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call("listSessions", &serde_json::json!([input]))?;
        Ok(SessionsApiPage { items: data.get("items").and_then(Value::as_array).ok_or("listSessions: missing items")?.iter().map(list_session_from_api).collect::<Result<_, _>>()?,
            next_page_token: data.get("nextPageToken").and_then(Value::as_str).map(str::to_string),
            has_more: data.get("hasMore").and_then(Value::as_bool).unwrap_or(false),
            unavailable_hosts: data.get("unavailableHosts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() })
    }
}

impl SessionListApi for DesktopSessionListApi {
    fn list_sessions_global(&self) -> Result<SessionsApiPage, String> { self.page(serde_json::json!({ "hasPrompt": true })) }
    fn list_session_groups(&self, group_page_size: usize, page_token: Option<&str>) -> Result<SessionGroupsApiPage, String> {
        let mut input = serde_json::json!({ "groupPageSize": group_page_size });
        if let Some(token) = page_token { input["pageToken"] = serde_json::json!(token); }
        let data = crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call("listSessionGroups", &serde_json::json!([input]))?;
        let groups = data.get("groups").and_then(Value::as_array).ok_or("listSessionGroups: missing groups")?.iter().map(|group| Ok(SessionGroupInput {
            workspace_id: group.get("workspaceId").and_then(Value::as_str).unwrap_or("").into(), total: group.get("total").and_then(Value::as_f64).unwrap_or(0.0),
            sessions: group.get("sessions").and_then(Value::as_array).ok_or("listSessionGroups: missing sessions")?.iter().map(list_session_from_api).collect::<Result<_, String>>()?,
        })).collect::<Result<_, String>>()?;
        Ok(SessionGroupsApiPage { groups, next_page_token: data.get("nextPageToken").and_then(Value::as_str).map(str::to_string) })
    }
    fn list_sessions_flat(&self, page_size: usize, page_token: Option<&str>, archived: bool) -> Result<SessionsApiPage, String> {
        let mut input = serde_json::json!({ "pageSize": page_size, "archived": archived, "hasPrompt": true });
        if let Some(token) = page_token { input["pageToken"] = serde_json::json!(token); }
        self.page(input)
    }
    fn list_workspace_sessions(&self, workspace_id: &str, page_size: usize, before_id: Option<&str>) -> Result<SessionsApiPage, String> {
        let mut input = serde_json::json!({ "workspaceId": workspace_id, "pageSize": page_size });
        if let Some(id) = before_id { input["beforeId"] = serde_json::json!(id); }
        self.page(input)
    }
    fn get_session(&self, session_id: &str) -> Result<ListSession, String> {
        list_session_from_api(&crate::packages::app_client::src::client::deps::get_kimi_web_api()?.call("getSession", &serde_json::json!([session_id]))?)
    }
}

pub fn session_list_store() -> SessionListStore {
    SessionListStore::new()
}

pub fn shared_session_list_store() -> std::sync::Arc<std::sync::Mutex<SessionListStore>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<SessionListStore>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(SessionListStore::new()))).clone()
}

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
        assert_eq!(parse_iso_ms("2026-11-18T00:00:00.000Z"), Some(1_794_960_000_000));
        assert_eq!(parse_iso_ms("2026-11-18T00:00:01.500Z"), Some(1_794_960_001_500));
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

    #[core::prelude::v1::test]
    fn tracks_restored_at_lru_and_tombstones_empty() {
        let mut tombstones = SessionTombstones::new();
        assert!(tombstones.tombstones_empty());
        tombstones.add_archive_tombstone("s1");
        assert!(!tombstones.tombstones_empty());
        tombstones.clear_archive_tombstone("s1");
        assert!(tombstones.tombstones_empty());

        tombstones.mark_restored_recently("r1", 1000);
        tombstones.mark_restored_recently("r2", 2000);
        tombstones.mark_restored_recently("r1", 3000);
        assert_eq!(tombstones.restored_at("r1"), Some(3000));
        tombstones.clear_restored_recently("r1");
        assert_eq!(tombstones.restored_at("r1"), None);

        for i in 0..(ARCHIVE_TOMBSTONE_CAP + 5) {
            tombstones.mark_restored_recently(&format!("k{i}"), i as i64);
        }
        assert_eq!(tombstones.restored_at("k0"), None);
        assert_eq!(tombstones.restored_at("k504"), Some(504));
    }

    #[core::prelude::v1::test]
    fn tracks_cursor_reanchor_live_hydrate_and_title_gen_cap() {
        let mut rt = SessionListRuntimeState::default();
        let rows = vec![
            session("s1", "t1", "2026-01-01T00:00:10.000Z"),
            session("s2", "t2", "2026-01-01T00:00:05.000Z"),
            session("s3", "t3", "2026-01-01T00:00:01.000Z"),
        ];
        let listed_at = parse_iso_ms("2026-01-01T00:00:02.000Z").unwrap();
        assert_eq!(rt.reanchor_cursor(&rows, listed_at).as_deref(), Some("s2"));

        rt.enqueue_live_hydrate("a");
        rt.enqueue_live_hydrate("a");
        rt.enqueue_live_hydrate("b");
        assert_eq!(rt.take_pending_live_hydrate_ids(), vec!["a", "b"]);
        assert!(rt.take_pending_live_hydrate_ids().is_empty());

        for _ in 0..TITLE_GEN_MAX_ATTEMPTS {
            assert!(rt.can_attempt_title_gen("s1"));
            rt.record_title_gen_attempt("s1", false);
        }
        assert!(!rt.can_attempt_title_gen("s1"));
        rt.reset_session_list();
        assert!(rt.can_attempt_title_gen("s1"));
    }
}
