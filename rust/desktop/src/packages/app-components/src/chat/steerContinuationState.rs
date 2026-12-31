//! Port of `packages/app-components/src/chat/steerContinuationState.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ChatTurn;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/steerContinuationState.ts";
pub const TS_LINES: usize = 119;
pub const MAX_TRACKED_SESSIONS: usize = 64;
pub const STORAGE_KEY: &str = "kimi-web.settled-steer-turns";

fn settled_by_session() -> &'static Mutex<Vec<(String, BTreeSet<String>)>> {
    static SETTLED: OnceLock<Mutex<Vec<(String, BTreeSet<String>)>>> = OnceLock::new();
    SETTLED.get_or_init(|| Mutex::new(Vec::new()))
}

pub trait SessionStorage {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&mut self, key: &str, value: &str);
    fn remove_item(&mut self, key: &str);
}

pub fn read_stored_map(storage: Option<&dyn SessionStorage>) -> BTreeMap<String, Vec<String>> {
    let Some(storage) = storage else { return BTreeMap::new(); };
    let Some(raw) = storage.get_item(STORAGE_KEY) else { return BTreeMap::new(); };
    let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(&raw) else { return BTreeMap::new(); };
    let mut out = BTreeMap::new();
    for (sid, ids) in parsed {
        if let Value::Array(values) = ids {
            let valid: Vec<String> = values.into_iter().filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string)).collect();
            if !valid.is_empty() { out.insert(sid, valid); }
        }
    }
    out
}

pub fn write_stored_session(storage: Option<&mut dyn SessionStorage>, session_id: &str, ids: &BTreeSet<String>) {
    let Some(storage) = storage else { return; };
    let mut stored = read_stored_map(Some(&*storage));
    stored.remove(session_id);
    if !ids.is_empty() {
        stored.insert(session_id.to_string(), ids.iter().cloned().collect());
    }
    while stored.len() > MAX_TRACKED_SESSIONS {
        if let Some(oldest) = stored.keys().next().cloned() { stored.remove(&oldest); } else { break; }
    }
    if stored.is_empty() {
        storage.remove_item(STORAGE_KEY);
    } else {
        let mut object = serde_json::Map::new();
        for (sid, values) in stored { object.insert(sid, json!(values)); }
        storage.set_item(STORAGE_KEY, &Value::Object(object).to_string());
    }
}

pub fn settled_steer_turn_ids_for(session_id: Option<&str>, fallback: BTreeSet<String>, storage: Option<&dyn SessionStorage>) -> BTreeSet<String> {
    let Some(session_id) = session_id else { return fallback; };
    let mut guard = settled_by_session().lock().unwrap();
    if let Some(position) = guard.iter().position(|(sid, _)| sid == session_id) {
        let entry = guard.remove(position);
        let set = entry.1.clone();
        guard.push(entry);
        return set;
    }
    let hydrated = read_stored_map(storage).get(session_id).cloned().unwrap_or_default().into_iter().collect::<BTreeSet<_>>();
    guard.push((session_id.to_string(), hydrated.clone()));
    while guard.len() > MAX_TRACKED_SESSIONS { guard.remove(0); }
    hydrated
}

fn store_set(session_id: &str, ids: &BTreeSet<String>, storage: Option<&mut dyn SessionStorage>) {
    let mut guard = settled_by_session().lock().unwrap();
    if let Some(position) = guard.iter().position(|(sid, _)| sid == session_id) {
        if ids.is_empty() {
            guard.remove(position);
        } else {
            guard[position].1 = ids.clone();
        }
    } else if !ids.is_empty() {
        guard.push((session_id.to_string(), ids.clone()));
        while guard.len() > MAX_TRACKED_SESSIONS { guard.remove(0); }
    }
    drop(guard);
    write_stored_session(storage, session_id, ids);
}

fn turn_has_output(turn: &ChatTurn) -> bool {
    !turn.text.trim().is_empty() || !turn.thinking.trim().is_empty() || !turn.tools.is_empty() || !turn.blocks.is_empty()
}

pub fn sync_settled_steer_turn_ids(
    session_id: Option<&str>,
    fallback: &mut BTreeSet<String>,
    turns: &[ChatTurn],
    session_loading: bool,
    storage: Option<&mut dyn SessionStorage>,
) {
    let mut target = match session_id {
        Some(sid) => settled_steer_turn_ids_for(Some(sid), BTreeSet::new(), storage.as_deref()),
        None => std::mem::take(fallback),
    };
    let mut present_steer_ids = BTreeSet::new();
    let mut seen_assistant_output = false;
    let mut mutated = false;
    for turn in turns.iter().rev() {
        if turn.role == "assistant" && turn_has_output(turn) {
            seen_assistant_output = true;
            continue;
        }
        if turn.role == "user" && turn.steered {
            present_steer_ids.insert(turn.id.clone());
            if turn.steerPhase == "injected" && seen_assistant_output && !target.contains(&turn.id) {
                target.insert(turn.id.clone());
                mutated = true;
            }
        }
    }
    if session_loading && turns.is_empty() {
        if let Some(sid) = session_id {
            if mutated {
                store_set(sid, &target, storage);
            }
        } else {
            *fallback = target;
        }
        return;
    }
    let stale: Vec<String> = target.iter().filter(|id| !present_steer_ids.contains(*id)).cloned().collect();
    for id in stale {
        target.remove(&id);
        mutated = true;
    }
    match session_id {
        Some(sid) => {
            if target.is_empty() || mutated {
                store_set(sid, &target, storage);
            }
        }
        None => *fallback = target,
    }
}

pub fn reset_in_memory_settled_steer_turn_ids() {
    settled_by_session().lock().unwrap().clear();
}

pub fn session_set(session_id: &str) -> BTreeSet<String> {
    let mut guard = settled_by_session().lock().unwrap();
    if let Some(pos) = guard.iter().position(|(id, _)| id == session_id) {
        let entry = guard.remove(pos);
        let cloned = entry.1.clone();
        guard.push(entry);
        return cloned;
    }
    let set = BTreeSet::new();
    guard.push((session_id.to_string(), set.clone()));
    while guard.len() > MAX_TRACKED_SESSIONS {
        guard.remove(0);
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Storage(BTreeMap<String, String>);
    impl SessionStorage for Storage {
        fn get_item(&self, key: &str) -> Option<String> { self.0.get(key).cloned() }
        fn set_item(&mut self, key: &str, value: &str) { self.0.insert(key.to_string(), value.to_string()); }
        fn remove_item(&mut self, key: &str) { self.0.remove(key); }
    }

    fn turn(id: &str, role: &str) -> ChatTurn {
        let mut turn = ChatTurn::default();
        turn.id = id.into();
        turn.role = role.into();
        turn
    }

    #[core::prelude::v1::test]
    fn syncs_and_persists_settled_steer_ids() {
        reset_in_memory_settled_steer_turn_ids();
        let mut storage = Storage::default();
        let err = read_stored_map(Some(&storage));
        assert!(err.is_empty());
        let mut user = turn("u1", "user");
        user.steered = true;
        user.steerPhase = "injected".into();
        let mut assistant = turn("a1", "assistant");
        assistant.text = "done".into();
        let turns = vec![user, assistant];
        let mut fallback = BTreeSet::new();
        sync_settled_steer_turn_ids(Some("s1"), &mut fallback, &turns, false, Some(&mut storage));
        assert!(settled_steer_turn_ids_for(Some("s1"), BTreeSet::new(), Some(&storage)).contains("u1"));
        let stored = read_stored_map(Some(&storage));
        assert_eq!(stored.get("s1"), Some(&vec!["u1".to_string()]));
        sync_settled_steer_turn_ids(Some("s1"), &mut fallback, &[], false, Some(&mut storage));
        assert!(settled_steer_turn_ids_for(Some("s1"), BTreeSet::new(), Some(&storage)).is_empty());
        assert!(read_stored_map(Some(&storage)).is_empty());
        storage.set_item(STORAGE_KEY, "{bad");
        assert!(read_stored_map(Some(&storage)).is_empty());
        let mut fb = BTreeSet::from(["x".to_string()]);
        sync_settled_steer_turn_ids(None, &mut fb, &[], false, None);
        assert!(fb.is_empty());
        let mut big = BTreeMap::new();
        for i in 0..70 { big.insert(format!("s{i}"), vec!["a".to_string()]); }
        let mut object = serde_json::Map::new();
        for (k, v) in big { object.insert(k, json!(v)); }
        let mut st = Storage::default();
        st.set_item(STORAGE_KEY, &Value::Object(object).to_string());
        let ids = BTreeSet::from(["u".to_string()]);
        write_stored_session(Some(&mut st), "new", &ids);
        assert_eq!(read_stored_map(Some(&st)).len(), MAX_TRACKED_SESSIONS);
    }
}