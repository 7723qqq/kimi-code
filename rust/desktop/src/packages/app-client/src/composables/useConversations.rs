//! Port of `packages/app-client/src/composables/useConversations.ts`.
//!
//! The conversation pool keeps per-(session, agent) entries with a version
//! counter, a parked-entry LRU and load waiters. Rust keeps the same state
//! machine over an injectable connection and a listener trait.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use crate::packages::app_core::src::conversation::reducer::{
    apply_conversation_frame, merge_latest_page, prepend_older_page, ConversationView, EMPTY_CONVERSATION,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useConversations.ts";
pub const TS_LINES: usize = 408;

pub const TS_FUNCTIONS: &[&str] = &["createConversationPool"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConversationEntry", "interface"),
    ("ConversationPoolListener", "interface"),
    ("ConversationPool", "interface"),
    ("createConversationPool", "function"),
];

pub const OLDER_PAGE_SIZE: usize = 20;
pub const SESSION_NOT_FOUND_CODE: i64 = 40401;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationLoadError {
    pub code: Option<i64>,
    pub msg: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConversationEntry {
    pub session_id: String,
    pub agent_id: String,
    pub version: u64,
    pub view: ConversationView,
    pub latest_pages: usize,
    pub loaded: bool,
    pub load_error: Option<ConversationLoadError>,
    pub loading_older: bool,
    pub load_older_error: bool,
    pub holders: usize,
    pub last_touched: u64,
    pub replace_on_page: bool,
}

impl ConversationEntry {
    pub fn new(session_id: &str, agent_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            agent_id: agent_id.to_string(),
            version: 0,
            view: EMPTY_CONVERSATION,
            latest_pages: 0,
            loaded: false,
            load_error: None,
            loading_older: false,
            load_older_error: false,
            holders: 0,
            last_touched: 0,
            replace_on_page: false,
        }
    }
}

/// Callbacks the pool fires; the TS `ConversationPoolListener` object.
pub trait ConversationPoolListener {
    fn on_page(&mut self, _entry: &ConversationEntry, _previous: &[Value], _initial: bool) {}
    fn on_turn_started(&mut self, _entry: &ConversationEntry, _turn: &Value) {}
    fn on_turn_ended(&mut self, _entry: &ConversationEntry, _turn: &Value) {}
    fn on_turns_removed(&mut self, _entry: &ConversationEntry, _turn_ids: &[String]) {}
    fn on_item(&mut self, _entry: &ConversationEntry, _item: &Value) {}
    fn on_change(&mut self, _entry: &ConversationEntry) {}
    fn on_notice(&mut self, _entry: &ConversationEntry, _notice: &Value) {}
    fn on_load_failed(&mut self, _entry: &ConversationEntry, _error: &ConversationLoadError) {}
}

pub trait ConversationConnection {
    fn subscribe_conversation(&mut self, session_id: &str, agent_id: &str);
    fn unsubscribe_conversation(&mut self, session_id: &str, agent_ids: &[String]);
}

pub trait ConversationApi {
    fn get_agent_turns(&mut self, session_id: &str, agent_id: &str, before_ordinal: Option<f64>, page_size: usize) -> Result<Value, ConversationLoadError>;
}

#[derive(Default)]
pub struct DesktopConversationApi;

impl ConversationApi for DesktopConversationApi {
    fn get_agent_turns(&mut self, session_id: &str, agent_id: &str, before_ordinal: Option<f64>, page_size: usize) -> Result<Value, ConversationLoadError> {
        crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call("getAgentTurns", &serde_json::json!([session_id, agent_id,
            { "beforeOrdinal": before_ordinal, "pageSize": page_size }]))).map_err(|msg| {
            let code = msg.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok());
            ConversationLoadError { code, msg }
        })
    }
}

pub fn entry_key(session_id: &str, agent_id: &str) -> String {
    format!("{session_id}\u{0}{agent_id}")
}

pub fn key_of(session_id: &str, agent_id: &str) -> String {
    entry_key(session_id, agent_id)
}

pub struct ConversationHooks {
    pub connection: Box<dyn Fn() -> Option<Rc<RefCell<dyn ConversationConnection>>>>,
    pub main: Option<Rc<RefCell<dyn ConversationPoolListener>>>,
    pub auxiliary: Option<Rc<RefCell<dyn ConversationPoolListener>>>,
}

thread_local! {
    static CONVERSATION_HOOKS: RefCell<Option<ConversationHooks>> = const { RefCell::new(None) };
}

pub fn set_conversation_hooks(next: Option<ConversationHooks>) {
    CONVERSATION_HOOKS.with(|slot| {
        *slot.borrow_mut() = next;
    });
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingLocalWorkInput {
    pub in_flight: bool,
    pub queued_count: usize,
    pub optimistic_count: usize,
    pub has_held_first_prompt: bool,
}

pub fn has_pending_local_work(input: &PendingLocalWorkInput) -> bool {
    input.in_flight || input.queued_count > 0 || input.optimistic_count > 0 || input.has_held_first_prompt
}

pub fn report_conversation_load_failure(
    entry: &ConversationEntry,
    error: &ConversationLoadError,
    mut push_operation_failure: impl FnMut(&str, Option<i64>, &str, &str),
) {
    push_operation_failure("loadConversation", error.code, &error.msg, &entry.session_id);
}

pub fn fail_conversations(
    main_pool: &ConversationPool,
    auxiliary_pool: &ConversationPool,
    session_id: &str,
    code: i64,
    msg: &str,
    mut on_session_deleted: impl FnMut(&str),
) {
    if code == SESSION_NOT_FOUND_CODE {
        on_session_deleted(session_id);
        return;
    }
    let error = ConversationLoadError { code: Some(code), msg: msg.to_string() };
    main_pool.fail_session(session_id, &error);
    auxiliary_pool.fail_session(session_id, &error);
}

pub struct ConversationsBundle {
    pub main_conversations: ConversationPool,
    pub auxiliary_conversations: ConversationPool,
}

pub fn create_conversations(
    api: Rc<RefCell<dyn ConversationApi>>,
    connection: Rc<RefCell<dyn ConversationConnection>>,
    main_listener: Rc<RefCell<dyn ConversationPoolListener>>,
    auxiliary_listener: Rc<RefCell<dyn ConversationPoolListener>>,
    retain_main: Rc<dyn Fn(&ConversationEntry) -> bool>,
    on_main_evicted: Option<Rc<dyn Fn(&ConversationEntry)>>,
) -> ConversationsBundle {
    let auxiliary_conversations = ConversationPool::new(api.clone(), connection.clone(), 6, auxiliary_listener);
    let main_conversations =
        ConversationPool::new(api, connection, 3, main_listener).with_retain(retain_main, on_main_evicted);
    ConversationsBundle {
        main_conversations,
        auxiliary_conversations,
    }
}

#[derive(Default)]
struct PoolState {
    entries: Vec<(String, ConversationEntry)>,
    dirty: Vec<String>,
    waiters: HashMap<String, Vec<Box<dyn FnOnce()>>>,
    touch_seq: u64,
    flush_scheduled: bool,
}

pub struct ConversationPool {
    state: Rc<RefCell<PoolState>>,
    api: Rc<RefCell<dyn ConversationApi>>,
    connection: Rc<RefCell<dyn ConversationConnection>>,
    max_parked: usize,
    retain: Option<Rc<dyn Fn(&ConversationEntry) -> bool>>,
    listener: Rc<RefCell<dyn ConversationPoolListener>>,
    on_evicted: Option<Rc<dyn Fn(&ConversationEntry)>>,
}

impl ConversationPool {
    pub fn new(
        api: Rc<RefCell<dyn ConversationApi>>,
        connection: Rc<RefCell<dyn ConversationConnection>>,
        max_parked: usize,
        listener: Rc<RefCell<dyn ConversationPoolListener>>,
    ) -> Self {
        Self {
            state: Rc::new(RefCell::new(PoolState::default())),
            api,
            connection,
            max_parked,
            retain: None,
            listener,
            on_evicted: None,
        }
    }

    pub fn with_retain(mut self, retain: Rc<dyn Fn(&ConversationEntry) -> bool>, on_evicted: Option<Rc<dyn Fn(&ConversationEntry)>>) -> Self {
        self.retain = Some(retain);
        self.on_evicted = on_evicted;
        self
    }

    pub fn get_entry(&self, session_id: &str, agent_id: &str) -> Option<ConversationEntry> {
        let key = entry_key(session_id, agent_id);
        self.state.borrow().entries.iter().find(|(k, _)| *k == key).map(|(_, entry)| entry.clone())
    }

    pub fn entries_of(&self, session_id: &str) -> Vec<ConversationEntry> {
        self.state
            .borrow()
            .entries
            .iter()
            .filter(|(_, entry)| entry.session_id == session_id)
            .map(|(_, entry)| entry.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.state.borrow().entries.len()
    }

    fn update(&self, key: &str, f: impl FnOnce(&mut ConversationEntry)) {
        if let Some((_, entry)) = self.state.borrow_mut().entries.iter_mut().find(|(k, _)| k == key) {
            f(entry);
        }
    }

    pub fn ensure(&self, session_id: &str, agent_id: &str) -> ConversationEntry {
        let key = entry_key(session_id, agent_id);
        let exists = self.state.borrow().entries.iter().any(|(k, _)| *k == key);
        if !exists {
            self.state.borrow_mut().entries.push((key.clone(), ConversationEntry::new(session_id, agent_id)));
            self.connection.borrow_mut().subscribe_conversation(session_id, agent_id);
        }
        let mut state = self.state.borrow_mut();
        state.touch_seq += 1;
        let touch = state.touch_seq;
        if let Some((_, entry)) = state.entries.iter_mut().find(|(k, _)| *k == key) {
            entry.last_touched = touch;
            return entry.clone();
        }
        ConversationEntry::new(session_id, agent_id)
    }

    fn commit(&self, entry: &ConversationEntry) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        {
            let mut state = self.state.borrow_mut();
            state.dirty.retain(|k| *k != key);
            if state.dirty.is_empty() {
                state.flush_scheduled = false;
            }
        }
        self.update(&key, |current| current.version += 1);
        let snapshot = self.get_entry(&entry.session_id, &entry.agent_id).unwrap_or_else(|| entry.clone());
        self.listener.borrow_mut().on_change(&snapshot);
    }

    fn mark_dirty(&self, entry: &ConversationEntry) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        let mut state = self.state.borrow_mut();
        if !state.dirty.contains(&key) {
            state.dirty.push(key);
        }
        state.flush_scheduled = true;
        drop(state);
        let snapshot = self.get_entry(&entry.session_id, &entry.agent_id).unwrap_or_else(|| entry.clone());
        self.listener.borrow_mut().on_change(&snapshot);
    }

    /// The scheduled frame/timeout flush: bump every dirty entry's version once.
    pub fn flush(&self) {
        let dirty: Vec<String> = {
            let mut state = self.state.borrow_mut();
            state.flush_scheduled = false;
            std::mem::take(&mut state.dirty)
        };
        for key in dirty {
            self.update(&key, |entry| entry.version += 1);
        }
    }

    pub fn has_scheduled_flush(&self) -> bool {
        self.state.borrow().flush_scheduled
    }

    pub fn clear_scheduled_flush(&self) {
        self.state.borrow_mut().flush_scheduled = false;
    }

    pub fn drop_entry(&self, entry: &ConversationEntry) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        self.state.borrow_mut().entries.retain(|(k, _)| *k != key);
        self.state.borrow_mut().dirty.retain(|k| *k != key);
        if let Some(waiters) = self.state.borrow_mut().waiters.remove(&key) {
            for resolve in waiters {
                resolve();
            }
        }
        self.connection.borrow_mut().unsubscribe_conversation(&entry.session_id, &[entry.agent_id.clone()]);
    }

    pub fn drop(&self, entry: &ConversationEntry) {
        self.drop_entry(entry);
    }

    /// Evicts the least recently touched parked entries beyond `maxParked`.
    pub fn trim(&self) {
        let parked: Vec<ConversationEntry> = {
            let state = self.state.borrow();
            let mut parked: Vec<ConversationEntry> = state
                .entries
                .iter()
                .map(|(_, entry)| entry.clone())
                .filter(|entry| entry.holders == 0 && !self.retain.as_ref().is_some_and(|retain| retain(entry)))
                .collect();
            parked.sort_by(|a, b| b.last_touched.cmp(&a.last_touched));
            parked
        };
        for entry in parked.into_iter().skip(self.max_parked) {
            self.drop_entry(&entry);
            if let Some(on_evicted) = &self.on_evicted {
                on_evicted(&entry);
            }
        }
    }

    fn settle_waiters(&self, entry: &ConversationEntry) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        if let Some(waiters) = self.state.borrow_mut().waiters.remove(&key) {
            for resolve in waiters {
                resolve();
            }
        }
    }

    pub fn replace_with_next_page(&self, session_id: &str, agent_id: &str) {
        let key = entry_key(session_id, agent_id);
        self.update(&key, |entry| entry.replace_on_page = true);
    }

    fn receive_page(&self, entry: &ConversationEntry, page: &Value) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        let previous = entry.view.turns.clone();
        let initial = !entry.loaded;
        let mut merged = None;
        self.update(&key, |current| {
            if current.replace_on_page {
                let turns = page
                    .get("turns")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let has_more = page
                    .get("has_more")
                    .or_else(|| page.get("hasMore"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                current.view = ConversationView {
                    turns,
                    hasMore: has_more,
                    modelContext: current.view.modelContext.clone(),
                };
                current.replace_on_page = false;
            } else {
                current.view = merge_latest_page(&current.view, page);
            }
            current.latest_pages += 1;
            current.loaded = true;
            current.load_error = None;
            merged = Some(current.clone());
        });
        let merged = merged.unwrap_or_else(|| entry.clone());
        self.listener.borrow_mut().on_page(&merged, &previous, initial);
        self.commit(&merged);
        self.settle_waiters(&merged);
    }

    fn fail_entry(&self, entry: &ConversationEntry, error: &ConversationLoadError) {
        let key = entry_key(&entry.session_id, &entry.agent_id);
        let mut first = false;
        self.update(&key, |current| {
            first = current.load_error.is_none();
            current.load_error = Some(ConversationLoadError { code: error.code, msg: error.msg.clone() });
        });
        let snapshot = self.get_entry(&entry.session_id, &entry.agent_id).unwrap_or_else(|| entry.clone());
        self.commit(&snapshot);
        self.settle_waiters(&snapshot);
        if first {
            let error = snapshot.load_error.clone().unwrap_or_default();
            self.listener.borrow_mut().on_load_failed(&snapshot, &error);
        }
    }

    pub fn fail_session(&self, session_id: &str, error: &ConversationLoadError) {
        for entry in self.entries_of(session_id) {
            self.fail_entry(&entry, error);
        }
    }

    pub fn handle_frame(&self, session_id: &str, agent_id: &str, frame: &Value) {
        let Some(entry) = self.get_entry(session_id, agent_id) else {
            return;
        };
        let frame_type = frame.get("type").and_then(Value::as_str).unwrap_or("");
        match frame_type {
            "turns" => {
                self.receive_page(&entry, frame);
                return;
            }
            "turns.failed" => {
                let error = ConversationLoadError {
                    code: frame.get("code").and_then(Value::as_i64),
                    msg: frame.get("msg").and_then(Value::as_str).unwrap_or("").to_string(),
                };
                self.fail_entry(&entry, &error);
                return;
            }
            "notice" => {
                self.listener.borrow_mut().on_notice(&entry, frame);
                return;
            }
            _ => {}
        }
        if !entry.loaded {
            return;
        }
        let key = entry_key(session_id, agent_id);
        self.update(&key, |current| current.view = apply_conversation_frame(&current.view, frame));
        let updated = self.get_entry(session_id, agent_id).unwrap_or(entry);
        self.mark_dirty(&updated);
        let mut listener = self.listener.borrow_mut();
        match frame_type {
            "item.started" | "item.ended" => {
                if let Some(item) = frame.get("item") {
                    listener.on_item(&updated, item);
                }
                return;
            }
            "turns.removed" => {
                let turn_ids: Vec<String> = frame
                    .get("turn_ids")
                    .and_then(Value::as_array)
                    .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                listener.on_turns_removed(&updated, &turn_ids);
                return;
            }
            "turn.started" | "turn.ended" => {}
            _ => return,
        }
        let turn_id = frame.get("turn").and_then(|turn| turn.get("turn_id")).and_then(Value::as_str).unwrap_or("");
        let Some(turn) = updated
            .view
            .turns
            .iter()
            .find(|candidate| candidate.get("turn_id").and_then(Value::as_str) == Some(turn_id))
            .cloned()
        else {
            return;
        };
        if frame_type == "turn.started" {
            listener.on_turn_started(&updated, &turn);
        } else {
            listener.on_turn_ended(&updated, &turn);
        }
    }

    pub fn load_older(&self, entry: &ConversationEntry) -> bool {
        if entry.loading_older || !entry.view.hasMore {
            return false;
        }
        let before_ordinal = entry.view.turns.first().and_then(|turn| turn.get("ordinal")).and_then(Value::as_f64);
        let latest_pages = entry.latest_pages;
        let before_count = entry.view.turns.len();
        let key = entry_key(&entry.session_id, &entry.agent_id);
        self.update(&key, |current| {
            current.loading_older = true;
            current.load_older_error = false;
        });
        let snapshot = self.get_entry(&entry.session_id, &entry.agent_id).unwrap_or_else(|| entry.clone());
        self.commit(&snapshot);
        let page = self.api.borrow_mut().get_agent_turns(&entry.session_id, &entry.agent_id, before_ordinal, OLDER_PAGE_SIZE);
        let still_current = self
            .get_entry(&entry.session_id, &entry.agent_id)
            .map(|current| current.latest_pages == latest_pages)
            .unwrap_or(false);
        match (page, still_current) {
            (Ok(page), true) => {
                self.update(&key, |current| {
                    current.view = prepend_older_page(&current.view, &page);
                    if current.view.hasMore && current.view.turns.len() == before_count {
                        current.load_older_error = true;
                    }
                });
            }
            (Err(_), _) => {
                self.update(&key, |current| current.load_older_error = true);
            }
            _ => {}
        }
        let exists = self.get_entry(&entry.session_id, &entry.agent_id).is_some();
        if exists {
            self.update(&key, |current| current.loading_older = false);
            let snapshot = self.get_entry(&entry.session_id, &entry.agent_id).unwrap();
            self.commit(&snapshot);
        }
        true
    }

    pub fn activate(&self, session_id: &str, agent_id: &str) -> ConversationEntry {
        let entry = self.ensure(session_id, agent_id);
        let key = entry_key(session_id, agent_id);
        self.update(&key, |current| current.holders += 1);
        self.trim();
        self.get_entry(session_id, agent_id).unwrap_or(entry)
    }

    pub fn prefetch(&self, session_id: &str, agent_id: &str) -> ConversationEntry {
        let entry = self.ensure(session_id, agent_id);
        self.trim();
        entry
    }

    pub fn deactivate(&self, session_id: &str, agent_id: &str) {
        let key = entry_key(session_id, agent_id);
        if !self.state.borrow().entries.iter().any(|(k, _)| *k == key) {
            return;
        }
        self.update(&key, |current| current.holders = current.holders.saturating_sub(1));
        self.trim();
    }

    pub fn release(&self, session_id: &str, agent_id: &str) {
        let Some(entry) = self.get_entry(session_id, agent_id) else {
            return;
        };
        let key = entry_key(session_id, agent_id);
        self.update(&key, |current| current.holders = current.holders.saturating_sub(1));
        if self.get_entry(session_id, agent_id).map(|current| current.holders) == Some(0) {
            self.drop_entry(&entry);
        }
    }

    pub fn forget(&self, session_id: &str) {
        for entry in self.entries_of(session_id) {
            self.drop_entry(&entry);
        }
    }

    /// Waits until the entry loads or fails. The callback runs immediately when
    /// the entry is already settled (or was dropped), otherwise it is stored
    /// and invoked by `settle_waiters` on the next commit or failure.
    pub fn when_loaded(&self, entry: &ConversationEntry, on_settled: Box<dyn FnOnce()>) {
        let current = self.get_entry(&entry.session_id, &entry.agent_id);
        let same = current.as_ref().map(|c| c.session_id == entry.session_id && c.agent_id == entry.agent_id).unwrap_or(false);
        let settled = entry.loaded || entry.load_error.is_some() || !same;
        if settled {
            on_settled();
            return;
        }
        let key = entry_key(&entry.session_id, &entry.agent_id);
        self.state
            .borrow_mut()
            .waiters
            .entry(key)
            .or_default()
            .push(on_settled);
    }

    pub fn waiter_count(&self, session_id: &str, agent_id: &str) -> usize {
        self.state
            .borrow()
            .waiters
            .get(&entry_key(session_id, agent_id))
            .map(Vec::len)
            .unwrap_or(0)
    }
}

pub fn create_conversation_pool(
    api: Rc<RefCell<dyn ConversationApi>>,
    connection: Rc<RefCell<dyn ConversationConnection>>,
    max_parked: usize,
    listener: Rc<RefCell<dyn ConversationPoolListener>>,
) -> ConversationPool {
    ConversationPool::new(api, connection, max_parked, listener)
}

pub fn connection() -> Option<Rc<RefCell<dyn ConversationConnection>>> {
    CONVERSATION_HOOKS.with(|slot| slot.borrow().as_ref().and_then(|hooks| (hooks.connection)()))
}

pub fn forward_listener(
    pick: impl Fn() -> Option<Rc<RefCell<dyn ConversationPoolListener>>> + 'static,
) -> Box<dyn Fn(&ConversationEntry)> {
    Box::new(move |entry| {
        if let Some(listener) = pick() {
            listener.borrow_mut().on_change(entry);
        }
    })
}

pub fn use_conversations(
    api: Rc<RefCell<dyn ConversationApi>>,
    connection: Rc<RefCell<dyn ConversationConnection>>,
    main_listener: Rc<RefCell<dyn ConversationPoolListener>>,
    auxiliary_listener: Rc<RefCell<dyn ConversationPoolListener>>,
    retain_main: Rc<dyn Fn(&ConversationEntry) -> bool>,
    on_main_evicted: Option<Rc<dyn Fn(&ConversationEntry)>>,
) -> ConversationsBundle {
    create_conversations(
        api,
        connection,
        main_listener,
        auxiliary_listener,
        retain_main,
        on_main_evicted,
    )
}

pub fn resume_boot_observation_reads(
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    host: &mut dyn crate::packages::app_client::src::composables::useWorkspaceBoot::WorkspaceBootHost,
) {
    crate::packages::app_client::src::composables::useWorkspaceBoot::resume_observation_reads(
        active_session_id,
        active_workspace_id,
        host,
    );
}
