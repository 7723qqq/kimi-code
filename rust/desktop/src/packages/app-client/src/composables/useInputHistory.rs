//! Port of `packages/app-client/src/composables/useInputHistory.ts` (238 lines).
//!
//! Faithful synchronous port: bounded persisted history map, legacy string-array
//! migration, draft-entry promotion settlement, and recall browsing over text
//! plus full composer snapshots.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::packages::app_client::src::client::draft_promotion::{
    get_draft_promotion_global, DraftPromotion,
};

use crate::packages::app_composer::src::model::snapshot::{
    parse_composer_snapshot, snapshot_text_between, ComposerDocumentSnapshot,
};
use crate::packages::app_core::src::lib::safe_storage::{
    safe_get_json, safe_set_json, StringStorage,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useInputHistory.ts";
pub const TS_LINES: usize = 238;

pub const MAX_HISTORY: usize = 100;
pub const MAX_HISTORY_BYTES: usize = 1024 * 1024;
pub const STORAGE_KEY_INPUT_HISTORY: &str = "kimi-web.input-history";

#[derive(Clone, Debug, PartialEq)]
pub enum InputHistoryEntry {
    Text(String),
    Snapshot { text: String, snapshot: ComposerDocumentSnapshot },
}

impl InputHistoryEntry {
    pub fn text(&self) -> &str {
        match self {
            InputHistoryEntry::Text(text) => text,
            InputHistoryEntry::Snapshot { text, .. } => text,
        }
    }
    pub fn snapshot(&self) -> Option<&ComposerDocumentSnapshot> {
        match self {
            InputHistoryEntry::Text(_) => None,
            InputHistoryEntry::Snapshot { snapshot, .. } => Some(snapshot),
        }
    }
    fn to_json(&self) -> Value {
        match self {
            InputHistoryEntry::Text(text) => Value::String(text.clone()),
            InputHistoryEntry::Snapshot { text, snapshot } => {
                let mut object = serde_json::Map::new();
                object.insert("text".to_string(), Value::String(text.clone()));
                object.insert("snapshot".to_string(), snapshot.to_json());
                Value::Object(object)
            }
        }
    }
}

type Entry = InputHistoryEntry;
type HistoryMap = Vec<(String, Vec<Entry>)>;
type EditorSelection = Box<dyn FnMut(i64, i64)>;

pub struct InputHistoryDeps {
    pub text: Rc<RefCell<String>>,
    pub editor: Option<Rc<RefCell<EditorSelection>>>,
    pub session_id: Rc<dyn Fn() -> Option<String>>,
    pub workspace_id: Option<Rc<dyn Fn() -> Option<String>>>,
    pub has_attachments: Option<Rc<dyn Fn() -> bool>>,
    pub get_snapshot: Option<Rc<dyn Fn() -> Option<ComposerDocumentSnapshot>>>,
    pub on_recall: Option<Rc<dyn Fn(&str, Option<&ComposerDocumentSnapshot>, Option<&str>)>>,
}

impl InputHistoryDeps {
    pub fn new(
        text: Rc<RefCell<String>>,
        session_id: Rc<dyn Fn() -> Option<String>>,
    ) -> Self {
        Self {
            text,
            editor: None,
            session_id,
            workspace_id: None,
            has_attachments: None,
            get_snapshot: None,
            on_recall: None,
        }
    }
}

fn parse_entry(value: &Value) -> Option<Entry> {
    match value {
        Value::String(text) => {
            if text.is_empty() { None } else { Some(Entry::Text(text.clone())) }
        }
        Value::Object(record) => {
            let text = record.get("text").and_then(Value::as_str)?;
            let snapshot = record.get("snapshot").and_then(parse_composer_snapshot);
            match snapshot {
                None => {
                    if text.is_empty() { None } else { Some(Entry::Text(text.to_string())) }
                }
                Some(snapshot) => Some(Entry::Snapshot { text: text.to_string(), snapshot }),
            }
        }
        _ => None,
    }
}

fn entry_json_string(entry: &Entry) -> String {
    serde_json::to_string(&entry.to_json()).unwrap_or_default()
}

fn json_utf16_len(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|text| text.encode_utf16().count())
        .unwrap_or(usize::MAX)
}

fn entry_json_utf16_len(entry: &Entry) -> usize {
    entry_json_string(entry).encode_utf16().count()
}

fn map_get<'a>(map: &'a [(String, Vec<Entry>)], sid: &str) -> Option<&'a Vec<Entry>> {
    map.iter().find(|(key, _)| key == sid).map(|(_, value)| value)
}

fn map_set(map: &mut HistoryMap, sid: &str, entries: Vec<Entry>) {
    if let Some((_, value)) = map.iter_mut().find(|(key, _)| key == sid) {
        *value = entries;
    } else {
        map.push((sid.to_string(), entries));
    }
}

fn map_remove(map: &mut HistoryMap, sid: &str) -> Option<Vec<Entry>> {
    let index = map.iter().position(|(key, _)| key == sid)?;
    Some(map.remove(index).1)
}

fn map_to_json(map: &HistoryMap) -> Value {
    let mut object = serde_json::Map::new();
    for (sid, entries) in map {
        object.insert(
            sid.clone(),
            Value::Array(entries.iter().map(Entry::to_json).collect()),
        );
    }
    Value::Object(object)
}

fn write_map(storage: &mut dyn StringStorage, map: &HistoryMap) {
    safe_set_json(storage, STORAGE_KEY_INPUT_HISTORY, &map_to_json(map));
}

fn bounded_history(map: HistoryMap) -> HistoryMap {
    let mut remaining: usize = MAX_HISTORY_BYTES - 4;
    let mut result: HistoryMap = Vec::new();
    for (sid, entries) in map.into_iter().rev() {
        let cost = json_utf16_len(&Value::String(sid.clone())) * 2 + 8;
        if cost > remaining {
            continue;
        }
        let mut budget = remaining - cost;
        let mut kept: Vec<Entry> = Vec::new();
        for entry in entries.iter().rev().take(MAX_HISTORY) {
            let bytes = entry_json_utf16_len(entry) * 2 + 2;
            if bytes > budget {
                continue;
            }
            kept.insert(0, entry.clone());
            budget -= bytes;
        }
        if !kept.is_empty() {
            result.push((sid, kept));
            remaining = budget;
        }
    }
    result.reverse();
    result
}

fn load_map_in(storage: &Rc<RefCell<dyn StringStorage>>, session_id: Option<&str>) -> HistoryMap {
    let (map, migrated) = {
        let guard = storage.borrow();
        let raw = safe_get_json(&*guard, STORAGE_KEY_INPUT_HISTORY);
        match raw {
            Some(Value::Array(items)) => {
                let list: Vec<String> = items
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::String(text) if !text.is_empty() => Some(text),
                        _ => None,
                    })
                    .collect();
                if session_id.is_none() || list.is_empty() {
                    (Vec::new(), false)
                } else {
                    let capped: Vec<String> = if list.len() > MAX_HISTORY {
                        list[list.len() - MAX_HISTORY..].to_vec()
                    } else {
                        list
                    };
                    (
                        vec![(
                            session_id.unwrap().to_string(),
                            capped.into_iter().map(Entry::Text).collect(),
                        )],
                        true,
                    )
                }
            }
            Some(Value::Object(object)) => {
                let mut map: HistoryMap = Vec::new();
                for (sid, entries) in object {
                    let Value::Array(items) = entries else { continue };
                    let mut parsed: Vec<Entry> = items.iter().filter_map(parse_entry).collect();
                    if parsed.len() > MAX_HISTORY {
                        parsed = parsed[parsed.len() - MAX_HISTORY..].to_vec();
                    }
                    map.push((sid, parsed));
                }
                (map, false)
            }
            _ => (Vec::new(), false),
        }
    };
    if migrated {
        let mut guard = storage.borrow_mut();
        write_map(&mut *guard, &map);
    }
    map
}

fn load_map_mut(storage: &mut dyn StringStorage, session_id: Option<&str>) -> HistoryMap {
    let raw = safe_get_json(storage, STORAGE_KEY_INPUT_HISTORY);
    let Some(raw) = raw else { return Vec::new() };
    if let Value::Array(items) = raw {
        let list: Vec<String> = items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(text) if !text.is_empty() => Some(text),
                _ => None,
            })
            .collect();
        let Some(session_id) = session_id else { return Vec::new() };
        if list.is_empty() {
            return Vec::new();
        }
        let capped: Vec<String> = if list.len() > MAX_HISTORY {
            list[list.len() - MAX_HISTORY..].to_vec()
        } else {
            list
        };
        let map: HistoryMap = vec![(
            session_id.to_string(),
            capped.into_iter().map(Entry::Text).collect(),
        )];
        write_map(storage, &map);
        return map;
    }
    if let Value::Object(object) = raw {
        let mut map: HistoryMap = Vec::new();
        for (sid, entries) in object {
            let Value::Array(items) = entries else { continue };
            let mut parsed: Vec<Entry> = items.iter().filter_map(parse_entry).collect();
            if parsed.len() > MAX_HISTORY {
                parsed = parsed[parsed.len() - MAX_HISTORY..].to_vec();
            }
            map.push((sid, parsed));
        }
        return map;
    }
    Vec::new()
}
fn append_entry(mut list: Vec<Entry>, entry: Entry) -> (Vec<Entry>, bool) {
    if let Some(last) = list.last() {
        if entry_json_string(last) == entry_json_string(&entry) {
            return (list, false);
        }
    }
    list.push(entry);
    if list.len() > MAX_HISTORY {
        let overflow = list.len() - MAX_HISTORY;
        list.drain(0..overflow);
    }
    (list, true)
}

thread_local! {
    static DRAFT_ENTRIES_BY_WORKSPACE: RefCell<HistoryMap> = RefCell::new(Vec::new());
}

const DRAFT_WITHOUT_WORKSPACE: &str = "";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftSettlement {
    pub workspace_id: Option<String>,
    pub starting: bool,
}

fn draft_map_set(workspace_id: &str, entries: Vec<Entry>) {
    DRAFT_ENTRIES_BY_WORKSPACE.with(|map| {
        let mut map = map.borrow_mut();
        if let Some((_, current)) = map.iter_mut().find(|(key, _)| key == workspace_id) {
            *current = entries;
        } else {
            map.push((workspace_id.to_string(), entries));
        }
    });
}

fn draft_map_get(workspace_id: &str) -> Vec<Entry> {
    DRAFT_ENTRIES_BY_WORKSPACE.with(|map| {
        map.borrow()
            .iter()
            .find(|(key, _)| key == workspace_id)
            .map(|(_, entries)| entries.clone())
            .unwrap_or_default()
    })
}

fn draft_map_delete(workspace_id: &str) {
    DRAFT_ENTRIES_BY_WORKSPACE.with(|map| {
        let mut map = map.borrow_mut();
        if let Some(index) = map.iter().position(|(key, _)| key == workspace_id) {
            map.remove(index);
        }
    });
}

fn draft_map_is_empty() -> bool {
    DRAFT_ENTRIES_BY_WORKSPACE.with(|map| map.borrow().is_empty())
}

fn draft_map_clear() {
    DRAFT_ENTRIES_BY_WORKSPACE.with(|map| map.borrow_mut().clear());
}

pub fn settle_draft_input_history(
    storage: &mut dyn StringStorage,
    active_session_id: Option<&str>,
    draft: Option<&DraftSettlement>,
) {
    let Some(active_session_id) = active_session_id else {
        let starting = draft.map(|draft| draft.starting).unwrap_or(false);
        if !starting {
            if let Some(workspace_id) = draft.and_then(|draft| draft.workspace_id.as_deref()) {
                draft_map_delete(workspace_id);
            }
        }
        return;
    };
    if draft_map_is_empty() {
        return;
    }
    let promotion: Option<DraftPromotion> = get_draft_promotion_global();
    let Some(promotion) = promotion.filter(|promotion| promotion.session_id == active_session_id) else {
        let starting = draft.map(|draft| draft.starting).unwrap_or(false);
        if !starting {
            draft_map_clear();
        }
        return;
    };
    let mut entries = draft_map_get(DRAFT_WITHOUT_WORKSPACE);
    entries.extend(draft_map_get(&promotion.workspace_id));
    draft_map_delete(DRAFT_WITHOUT_WORKSPACE);
    draft_map_delete(&promotion.workspace_id);
    if entries.is_empty() {
        return;
    }
    let mut map = load_map_mut(storage, Some(active_session_id));
    let previous = map_remove(&mut map, active_session_id).unwrap_or_default();
    let mut reduced = previous;
    for entry in entries {
        reduced = append_entry(reduced, entry).0;
    }
    map_set(&mut map, active_session_id, reduced);
    write_map(storage, &bounded_history(map));
}

pub fn forget_input_history(storage: &mut dyn StringStorage, sid: &str) {
    let mut map = load_map_mut(storage, Some(sid));
    if map_get(&map, sid).is_none() {
        return;
    }
    map_remove(&mut map, sid);
    write_map(storage, &map);
}

pub struct InputHistory {
    storage: Rc<RefCell<dyn StringStorage>>,
    deps: InputHistoryDeps,
    history_map: HistoryMap,
    history_index: isize,
    draft_before_history: Entry,
    browsing_session_id: Option<String>,
    recall_revision: u64,
}

impl InputHistory {
    pub fn new(storage: Rc<RefCell<dyn StringStorage>>, deps: InputHistoryDeps) -> Self {
        let sid = (deps.session_id)();
        let map = load_map_in(&storage, sid.as_deref());
        let history_map = bounded_history(map);
        Self {
            storage,
            deps,
            history_map,
            history_index: -1,
            draft_before_history: Entry::Text(String::new()),
            browsing_session_id: None,
            recall_revision: 0,
        }
    }

    fn session_id(&self) -> Option<String> {
        (self.deps.session_id)()
    }

    fn current_list(&self) -> Vec<Entry> {
        let sid = self.session_id().unwrap_or_default();
        map_get(&self.history_map, &sid).cloned().unwrap_or_default()
    }

    pub fn history_map(&self) -> &HistoryMap {
        &self.history_map
    }

    pub fn text(&self) -> String {
        self.deps.text.borrow().clone()
    }

    pub fn push(&mut self, entry: &str, snapshot: Option<&ComposerDocumentSnapshot>) {
        let sid = self.session_id();
        self.reset_browsing();
        let trimmed = entry.trim().to_string();
        if trimmed.is_empty()
            && snapshot.map(|snapshot| snapshot.attachmentOrder.len()).unwrap_or(0) == 0
        {
            return;
        }
        let compact = snapshot.map(|snapshot| {
            let mut compact = snapshot.clone();
            for attachment in &mut compact.attachments {
                attachment.preview_url = None;
                attachment.thumbnail_url = None;
            }
            compact
        });
        let parsed = compact
            .as_ref()
            .and_then(|compact| parse_composer_snapshot(&compact.to_json()));
        let stored: Entry = match parsed {
            None => Entry::Text(trimmed.clone()),
            Some(parsed) => Entry::Snapshot { text: trimmed.clone(), snapshot: parsed },
        };
        let Some(sid) = sid else {
            let workspace_id = self
                .deps
                .workspace_id
                .as_ref()
                .and_then(|workspace| workspace())
                .unwrap_or_else(|| DRAFT_WITHOUT_WORKSPACE.to_string());
            let current = draft_map_get(&workspace_id);
            let (next, _) = append_entry(current, stored);
            draft_map_set(&workspace_id, next);
            return;
        };
        let mut persisted = load_map_in(&self.storage, Some(&sid));
        let list: Vec<Entry> = match map_get(&persisted, &sid) {
            Some(entries) => entries.clone(),
            None => map_get(&self.history_map, &sid).cloned().unwrap_or_default(),
        };
        let (next, changed) = append_entry(list, stored);
        if !changed {
            return;
        }
        map_remove(&mut persisted, &sid);
        map_set(&mut persisted, &sid, next);
        self.history_map = bounded_history(persisted);
        let mut storage = self.storage.borrow_mut();
        write_map(&mut *storage, &self.history_map);
    }

    pub fn is_empty(&self) -> bool {
        self.deps.text.borrow().is_empty()
            && self.deps.has_attachments.as_ref().map(|f| f()).unwrap_or(false) != true
    }

    pub fn can_recall_older(&self) -> bool {
        !self.current_list().is_empty() && (self.history_index != -1 || self.is_empty())
    }

    fn apply_history_text(&mut self, entry: &Entry, owner_session_id: Option<&str>) {
        let owner_session_id = owner_session_id
            .map(str::to_string)
            .or_else(|| self.session_id());
        let snapshot = entry
            .snapshot()
            .and_then(|snapshot| parse_composer_snapshot(&snapshot.to_json()));
        let value = match &snapshot {
            Some(snapshot) => snapshot_text_between(snapshot, "\n", |_| String::new()),
            None => entry.text().to_string(),
        };
        self.recall_revision += 1;
        let revision = self.recall_revision;
        let sid = self.session_id();
        *self.deps.text.borrow_mut() = value.clone();
        if self.browsing_session_id != owner_session_id {
            return;
        }
        if let Some(on_recall) = &self.deps.on_recall {
            on_recall(&value, snapshot.as_ref(), owner_session_id.as_deref());
        }
        if revision != self.recall_revision
            || sid != self.session_id()
            || owner_session_id != sid
        {
            return;
        }
        if let Some(editor) = &self.deps.editor {
            let pos = value.encode_utf16().count() as i64;
            let mut callback = editor.borrow_mut();
            callback(pos, pos);
        }
    }

    pub fn recall_older(&mut self) {
        let list = self.current_list();
        if list.is_empty() {
            return;
        }
        if self.history_index == -1 {
            if self.deps.has_attachments.as_ref().map(|f| f()).unwrap_or(false) {
                return;
            }
            let snapshot = self.deps.get_snapshot.as_ref().and_then(|f| f());
            let parsed = snapshot
                .as_ref()
                .and_then(|snapshot| parse_composer_snapshot(&snapshot.to_json()));
            self.draft_before_history = match parsed {
                None => Entry::Text(self.deps.text.borrow().clone()),
                Some(parsed) => Entry::Snapshot {
                    text: self.deps.text.borrow().clone(),
                    snapshot: parsed,
                },
            };
            self.browsing_session_id = self.session_id();
            self.history_index = list.len() as isize - 1;
        } else if self.history_index > 0 {
            self.history_index -= 1;
        } else {
            return;
        }
        let entry = list[self.history_index as usize].clone();
        self.apply_history_text(&entry, None);
    }

    pub fn recall_newer(&mut self) {
        if self.history_index == -1 {
            return;
        }
        let list = self.current_list();
        if self.browsing_session_id == self.session_id()
            && (self.history_index as usize) < list.len().saturating_sub(1)
        {
            self.history_index += 1;
            let entry = list[self.history_index as usize].clone();
            self.apply_history_text(&entry, None);
        } else {
            self.restore_draft(None);
        }
    }

    pub fn restore_draft(&mut self, owner_session_id: Option<&str>) {
        if self.history_index == -1 {
            return;
        }
        self.history_index = -1;
        let entry = self.draft_before_history.clone();
        let owner = owner_session_id
            .map(str::to_string)
            .or_else(|| self.session_id());
        self.apply_history_text(&entry, owner.as_deref());
    }

    pub fn reset_browsing(&mut self) {
        self.history_index = -1;
        self.recall_revision += 1;
    }

    pub fn is_browsing(&self) -> bool {
        self.history_index != -1
    }

    pub fn has_history(&self) -> bool {
        !self.current_list().is_empty()
    }

    pub fn session_changed(&mut self) {
        let sid = self.session_id();
        if let Some(sid) = sid.as_deref() {
            let map = load_map_in(&self.storage, Some(sid));
            self.history_map = bounded_history(map);
        }
        if self.history_index != -1 {
            self.history_index = -1;
            let entry = self.draft_before_history.clone();
            let owner = self.session_id();
            self.apply_history_text(&entry, owner.as_deref());
        }
    }
}

pub fn use_input_history(
    storage: Rc<RefCell<dyn StringStorage>>,
    deps: InputHistoryDeps,
) -> InputHistory {
    InputHistory::new(storage, deps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::safe_storage::StringStorage;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemoryStorage {
        data: HashMap<String, String>,
    }
    impl StringStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.data.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.data.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.data.remove(key);
            Ok(())
        }
    }

    #[core::prelude::v1::test]
    fn pushes_browses_and_settles_draft_history() {
        draft_map_clear();
        crate::packages::app_client::src::client::draft_promotion::reset_draft_promotion_global();
        let storage: Rc<RefCell<dyn StringStorage>> = Rc::new(RefCell::new(MemoryStorage::default()));
        let text = Rc::new(RefCell::new(String::new()));
        let session = Rc::new(RefCell::new(Some("s1".to_string())));
        let session_for_dep = session.clone();
        let mut deps = InputHistoryDeps::new(
            text.clone(),
            Rc::new(move || session_for_dep.borrow().clone()),
        );
        let positions = Rc::new(RefCell::new(Vec::new()));
        let positions_for_editor = positions.clone();
        deps.editor = Some(Rc::new(RefCell::new(Box::new(move |start, end| {
            positions_for_editor.borrow_mut().push((start, end));
        }))));
        let mut history = use_input_history(storage.clone(), deps);
        history.push("first", None);
        history.push("second", None);
        history.push("second", None);
        assert_eq!(history.history_map()[0].1.len(), 2);
        assert!(history.can_recall_older());
        *text.borrow_mut() = "draft".to_string();
        history.recall_older();
        assert_eq!(*text.borrow(), "second");
        assert!(history.is_browsing());
        history.recall_older();
        assert_eq!(*text.borrow(), "first");
        history.recall_newer();
        assert_eq!(*text.borrow(), "second");
        history.recall_newer();
        assert_eq!(*text.borrow(), "draft");
        assert!(!history.is_browsing());
        assert!(positions.borrow().len() >= 2);

        *session.borrow_mut() = None;
        history.push("workspace draft", None);
        assert!(!draft_map_is_empty());
        *session.borrow_mut() = Some("s2".to_string());
        crate::packages::app_client::src::client::draft_promotion::mark_draft_promotion_global(
            DraftPromotion { workspace_id: "w1".to_string(), session_id: "s2".to_string() },
        );
        let draft = DraftSettlement { workspace_id: None, starting: true };
        {
            let mut guard = storage.borrow_mut();
            settle_draft_input_history(&mut *guard, Some("s2"), Some(&draft));
        }
        { let mut guard = storage.borrow_mut(); forget_input_history(&mut *guard, "s1"); }
        let raw = safe_get_json(&*storage.borrow(), STORAGE_KEY_INPUT_HISTORY).unwrap();
        assert!(raw.get("s2").is_some());
        assert!(raw.get("s1").is_none());
        crate::packages::app_client::src::client::draft_promotion::reset_draft_promotion_global();
        draft_map_clear();
    }
}

