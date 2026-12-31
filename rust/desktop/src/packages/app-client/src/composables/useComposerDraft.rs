//! Port of `packages/app-client/src/composables/useComposerDraft.ts`.
//!
//! The TS composable binds Vue refs to localStorage. Rust keeps the draft
//! persistence rules over an injectable key/value storage and a tombstone
//! source: snapshot-first loading, snapshot invalidation when text diverges,
//! unrecoverable attachment pruning, and deduplicated attachment writes.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_composer::src::features::attachment::entry::{
    is_draft_entry_recoverable, parse_draft_attachment_entry, serializable_attachment_entry,
    AttachmentEntry,
};
use crate::packages::app_composer::src::model::documentCodec::{doc_to_text, ComposerDocNode};
use crate::packages::app_composer::src::model::snapshot::{
    parse_composer_snapshot, without_composer_snapshot_attachments, ComposerDocumentSnapshot,
};
use crate::packages::app_core::src::lib::storage::{
    draft_attachments_storage_key, draft_snapshot_storage_key, draft_storage_key,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useComposerDraft.ts";
pub const TS_LINES: usize = 146;

pub const TS_FUNCTIONS: &[&str] = &["useComposerDraft"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ComposerDraftDeps", "interface"),
    ("useComposerDraft", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerDraftDeps {
    pub sessionId: Option<String>,
}

pub trait DraftStorage {
    fn get_string(&mut self, key: &str) -> Option<String>;
    fn set_string(&mut self, key: &str, value: &str);
    fn remove(&mut self, key: &str);
}

impl DraftStorage for std::collections::HashMap<String, String> {
    fn get_string(&mut self, key: &str) -> Option<String> {
        self.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: &str) {
        self.insert(key.to_string(), value.to_string());
    }
    fn remove(&mut self, key: &str) {
        self.remove(key);
    }
}

fn safe_get_json(storage: &mut dyn DraftStorage, key: &str) -> Option<Value> {
    let raw = storage.get_string(key)?;
    serde_json::from_str(&raw).ok()
}

fn safe_set_json(storage: &mut dyn DraftStorage, key: &str, value: &Value) {
    if let Ok(text) = serde_json::to_string(value) {
        storage.set_string(key, &text);
    }
}

pub struct ComposerDraft<'a> {
    storage: &'a mut dyn DraftStorage,
    tombstoned: &'a dyn Fn(&str) -> bool,
    last_attachments_write: Option<(String, String)>,
    pub text: String,
    pub text_session_id: Option<String>,
}

impl<'a> ComposerDraft<'a> {
    pub fn new(
        storage: &'a mut dyn DraftStorage,
        tombstoned: &'a dyn Fn(&str) -> bool,
        deps: &ComposerDraftDeps,
    ) -> Self {
        let session = deps.sessionId.clone();
        let mut draft = Self {
            storage,
            tombstoned,
            last_attachments_write: None,
            text: String::new(),
            text_session_id: session.clone(),
        };
        draft.text = draft.load_draft_text(session.as_deref());
        draft
    }

    fn has_tombstone(&self, sid: Option<&str>) -> bool {
        sid.is_some_and(|sid| (self.tombstoned)(sid))
    }

    pub fn load_draft_snapshot(&mut self, sid: Option<&str>) -> Option<ComposerDocumentSnapshot> {
        let key = draft_snapshot_storage_key(sid);
        let raw = safe_get_json(self.storage, &key)?;
        parse_composer_snapshot(&raw)
    }

    fn snapshot_text(snapshot: &ComposerDocumentSnapshot) -> String {
        let document = crate::packages::app_composer::src::model::snapshot::composer_snapshot_document(snapshot);
        crate::packages::app_composer::src::runtime::createEditor::doc_node_to_text(&document)
    }

    pub fn load_draft(&mut self, sid: Option<&str>) -> String {
        if let Some(snapshot) = self.load_draft_snapshot(sid) {
            return Self::snapshot_text(&snapshot);
        }
        self.storage.get_string(&draft_storage_key(sid)).unwrap_or_default()
    }

    pub fn save_draft(&mut self, sid: Option<&str>, value: &str) {
        let key = draft_storage_key(sid);
        let mut value = value.to_string();
        if sid.is_some() && self.has_tombstone(sid) {
            value = String::new();
            self.storage.remove(&draft_snapshot_storage_key(sid));
        }
        if let Some(snapshot) = self.load_draft_snapshot(sid) {
            if Self::snapshot_text(&snapshot) != value {
                self.storage.remove(&draft_snapshot_storage_key(sid));
            }
        }
        if !value.is_empty() {
            self.storage.set_string(&key, &value);
        } else {
            self.storage.remove(&key);
        }
    }

    /// Keeps only recoverable attachments, replacing lost ones with their name.
    pub fn load_restorable_draft_snapshot(&mut self, sid: Option<&str>) -> Option<ComposerDocumentSnapshot> {
        let snapshot = self.load_draft_snapshot(sid)?;
        let lost: std::collections::HashSet<String> = snapshot
            .attachments
            .iter()
            .filter(|entry| entry.purpose.as_deref() != Some("browser-screenshot") && !is_draft_entry_recoverable(entry, sid))
            .map(|entry| entry.att_id.clone())
            .collect();
        Some(without_composer_snapshot_attachments(&snapshot, &lost))
    }

    pub fn save_draft_snapshot(&mut self, sid: Option<&str>, snapshot: &ComposerDocumentSnapshot) {
        if sid.is_some() && self.has_tombstone(sid) {
            self.storage.remove(&draft_snapshot_storage_key(sid));
            self.storage.remove(&draft_storage_key(sid));
            return;
        }
        let wire = Self::snapshot_text(snapshot);
        if wire.is_empty() && snapshot.attachmentOrder.is_empty() {
            self.storage.remove(&draft_snapshot_storage_key(sid));
        } else {
            safe_set_json(self.storage, &draft_snapshot_storage_key(sid), &snapshot.to_json());
        }
        if !wire.is_empty() {
            self.storage.set_string(&draft_storage_key(sid), &wire);
        } else {
            self.storage.remove(&draft_storage_key(sid));
        }
    }

    pub fn load_draft_text(&mut self, sid: Option<&str>) -> String {
        let raw = self.load_draft(sid);
        if raw.is_empty() {
            return raw;
        }
        let recoverable: std::collections::HashSet<String> =
            self.load_draft_attachments(sid).into_iter().map(|entry| entry.att_id).collect();
        crate::packages::app_composer::src::model::inlineLinks::degrade_foreign_attachment_links(&raw, &recoverable)
    }

    pub fn load_draft_attachments(&mut self, sid: Option<&str>) -> Vec<AttachmentEntry> {
        let key = draft_attachments_storage_key(sid);
        let Some(Value::Array(items)) = safe_get_json(self.storage, &key) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for raw in &items {
            if let Some(entry) = parse_draft_attachment_entry(raw) {
                if is_draft_entry_recoverable(&entry, sid) {
                    entries.push(entry);
                }
            }
        }
        entries
    }

    pub fn save_draft_attachments(&mut self, sid: Option<&str>, entries: &[AttachmentEntry]) {
        let key = draft_attachments_storage_key(sid);
        if entries.is_empty() || (sid.is_some() && self.has_tombstone(sid)) {
            self.last_attachments_write = None;
            self.storage.remove(&key);
            return;
        }
        let serializable: Vec<AttachmentEntry> = entries
            .iter()
            .filter(|entry| is_draft_entry_recoverable(entry, sid))
            .map(serializable_attachment_entry)
            .collect();
        if serializable.is_empty() {
            self.last_attachments_write = None;
            self.storage.remove(&key);
            return;
        }
        if let Some(snapshot) = self.load_draft_snapshot(sid) {
            let mut updated: std::collections::HashMap<String, AttachmentEntry> =
                snapshot.attachments.iter().map(|entry| (entry.att_id.clone(), entry.clone())).collect();
            for entry in &serializable {
                updated.insert(entry.att_id.clone(), entry.clone());
            }
            let mut ordered: Vec<AttachmentEntry> = snapshot
                .attachments
                .iter()
                .map(|entry| updated.get(&entry.att_id).cloned().unwrap_or_else(|| entry.clone()))
                .collect();
            for entry in &serializable {
                if !ordered.iter().any(|existing| existing.att_id == entry.att_id) {
                    ordered.push(entry.clone());
                }
            }
            let mut next = snapshot.clone();
            next.attachments = ordered;
            safe_set_json(self.storage, &draft_snapshot_storage_key(sid), &next.to_json());
        }
        let json = serde_json::to_string(&serializable.iter().map(AttachmentEntry::to_json).collect::<Vec<_>>())
            .unwrap_or_default();
        if self.last_attachments_write.as_ref() == Some(&(key.clone(), json.clone())) {
            return;
        }
        self.last_attachments_write = Some((key.clone(), json.clone()));
        self.storage.set_string(&key, &json);
    }

    /// TS `watch(sessionId)`: save the old session, then load the new one.
    pub fn switch_session(&mut self, new_sid: Option<&str>, on_before_save: Option<&dyn Fn(Option<&str>)>) {
        let old_sid = self.text_session_id.clone();
        if old_sid.as_deref() == new_sid {
            return;
        }
        if let Some(callback) = on_before_save {
            callback(old_sid.as_deref());
        }
        let current_text = self.text.clone();
        self.save_draft(old_sid.as_deref(), &current_text);
        self.text_session_id = new_sid.map(str::to_string);
        self.text = self.load_draft_text(new_sid);
    }

    pub fn set_text_and_focus(&mut self, value: &str) -> usize {
        self.set_text(value)
    }

    pub fn load_for_edit(&mut self, value: &str) -> usize {
        self.set_text_and_focus(value)
    }

    /// TS `setTextAndFocus` text half (focus/selection belong to the editor widget).
    pub fn set_text(&mut self, value: &str) -> usize {
        self.text = value.to_string();
        value.encode_utf16().count()
    }

    pub fn clear_draft(&mut self) {
        self.storage.remove(&draft_snapshot_storage_key(self.text_session_id.as_deref()));
        let session = self.text_session_id.clone();
        self.save_draft(session.as_deref(), "");
        self.text.clear();
    }
}

pub fn use_composer_draft<'a>(
    storage: &'a mut dyn DraftStorage,
    tombstoned: &'a dyn Fn(&str) -> bool,
    deps: &ComposerDraftDeps,
) -> ComposerDraft<'a> {
    ComposerDraft::new(storage, tombstoned, deps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::AttachmentKind;
    use serde_json::json;

    fn draft_snapshot(text: &str) -> ComposerDocumentSnapshot {
        let doc = crate::packages::app_composer::src::model::snapshot::ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: json!([{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }]),
            text: String::new(),
        };
        ComposerDocumentSnapshot::new(doc, vec![], vec![], vec![], vec![])
    }

    fn entry(id: &str) -> AttachmentEntry {
        let mut entry = AttachmentEntry::new(id, &format!("blob:{id}"), AttachmentKind::File, id);
        entry.file_id = Some(format!("f-{id}"));
        entry
    }

    #[core::prelude::v1::test]
    fn snapshot_takes_precedence_over_plain_text() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let snapshot = draft_snapshot("from snapshot");
        storage.insert(draft_storage_key(Some("s1")), "plain".to_string());
        storage.insert(draft_snapshot_storage_key(Some("s1")), serde_json::to_string(&snapshot.to_json()).unwrap());
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(
            &mut storage,
            &none,
            &ComposerDraftDeps { sessionId: Some("s1".to_string()) },
        );
        assert_eq!(draft.text, "from snapshot");
        assert_eq!(draft.load_draft(Some("s2")), "");
    }

    #[core::prelude::v1::test]
    fn rich_snapshot_draft_text_keeps_atom_wire_content() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut snapshot = draft_snapshot("");
        snapshot.doc.content = json!([{ "type": "paragraph", "content": [
            { "type": "text", "text": "see " },
            { "type": "link", "attrs": { "href": "https://example.test/", "label": "Example", "kind": "web", "customLabel": true } },
            { "type": "quote", "attrs": { "text": "quoted", "comment": "note" } },
            { "type": "pasted_text", "attrs": { "text": "large paste" } }
        ] }]);
        let expected = crate::packages::app_composer::src::runtime::createEditor::doc_node_to_text(&snapshot.doc);
        assert!(expected.contains("[Example](https://example.test/)"));
        assert!(expected.contains("quoted"));
        assert!(expected.contains("large paste"));
        storage.insert(draft_snapshot_storage_key(Some("rich")), snapshot.to_json().to_string());
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(&mut storage, &none, &ComposerDraftDeps { sessionId: Some("rich".into()) });
        assert_eq!(draft.text, expected);
        draft.save_draft(Some("rich"), &expected);
        assert!(draft.storage.get_string(&draft_snapshot_storage_key(Some("rich"))).is_some());
    }

    #[core::prelude::v1::test]
    fn saving_invalidates_snapshot_when_text_diverges() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let snapshot = draft_snapshot("same");
        storage.insert(draft_snapshot_storage_key(Some("s1")), serde_json::to_string(&snapshot.to_json()).unwrap());
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(
            &mut storage,
            &none,
            &ComposerDraftDeps { sessionId: Some("s1".to_string()) },
        );
        draft.save_draft(Some("s1"), "same");
        assert!(draft.storage.get_string(&draft_snapshot_storage_key(Some("s1"))).is_some());
        draft.save_draft(Some("s1"), "different");
        assert!(draft.storage.get_string(&draft_snapshot_storage_key(Some("s1"))).is_none());
        assert_eq!(draft.storage.get_string(&draft_storage_key(Some("s1"))), Some("different".to_string()));
        draft.save_draft(Some("s1"), "");
        assert!(draft.storage.get_string(&draft_storage_key(Some("s1"))).is_none());
    }

    #[core::prelude::v1::test]
    fn tombstones_clear_drafts_and_attachments() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        storage.insert(draft_storage_key(Some("s1")), "draft".to_string());
        storage.insert(draft_snapshot_storage_key(Some("s1")), "{}".to_string());
        let tombstoned = |sid: &str| sid == "s1";
        let mut draft = ComposerDraft::new(
            &mut storage,
            &tombstoned,
            &ComposerDraftDeps { sessionId: None },
        );
        draft.save_draft(Some("s1"), "draft");
        assert!(draft.storage.get_string(&draft_storage_key(Some("s1"))).is_none());
        assert!(draft.storage.get_string(&draft_snapshot_storage_key(Some("s1"))).is_none());
        draft.save_draft_attachments(Some("s1"), &[entry("a1")]);
        assert!(draft.storage.get_string(&draft_attachments_storage_key(Some("s1"))).is_none());
    }

    #[core::prelude::v1::test]
    fn attaachments_round_trip_and_dedupe_writes() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(
            &mut storage,
            &none,
            &ComposerDraftDeps { sessionId: None },
        );
        draft.save_draft_attachments(None, &[entry("a1"), entry("a2")]);
        let loaded = draft.load_draft_attachments(None);
        assert_eq!(loaded.iter().map(|e| e.att_id.as_str()).collect::<Vec<_>>(), vec!["a1", "a2"]);
        let first_json = draft.storage.get_string(&draft_attachments_storage_key(None));
        draft.save_draft_attachments(None, &[entry("a1"), entry("a2")]);
        assert_eq!(draft.storage.get_string(&draft_attachments_storage_key(None)), first_json);
        draft.save_draft_attachments(None, &[]);
        assert!(draft.storage.get_string(&draft_attachments_storage_key(None)).is_none());
        assert_eq!(draft.last_attachments_write, None);
    }

    #[core::prelude::v1::test]
    fn switching_sessions_saves_then_loads() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        storage.insert(draft_storage_key(Some("s2")), "second".to_string());
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(
            &mut storage,
            &none,
            &ComposerDraftDeps { sessionId: Some("s1".to_string()) },
        );
        draft.set_text("first");
        let calls = std::cell::RefCell::new(Vec::new());
        let record = |sid: Option<&str>| calls.borrow_mut().push(sid.map(str::to_string));
        draft.switch_session(Some("s2"), Some(&record));
        assert_eq!(draft.storage.get_string(&draft_storage_key(Some("s1"))), Some("first".to_string()));
        assert_eq!(draft.text, "second");
        assert_eq!(draft.text_session_id.as_deref(), Some("s2"));
        assert_eq!(*calls.borrow(), vec![Some("s1".to_string())]);
        draft.clear_draft();
        assert!(draft.storage.get_string(&draft_storage_key(Some("s2"))).is_none());
        assert!(draft.text.is_empty());
    }

    #[core::prelude::v1::test]
    fn restorable_snapshot_drops_unrecoverable_attachments() {
        let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut snapshot = draft_snapshot("keep");
        let mut lost = entry("lost");
        lost.file_id = None;
        let kept = entry("kept");
        snapshot.attachments = vec![kept, lost];
        snapshot.attachmentOrder = vec!["kept".to_string(), "lost".to_string()];
        storage.insert(draft_snapshot_storage_key(Some("s1")), serde_json::to_string(&snapshot.to_json()).unwrap());
        let none = |_: &str| false;
        let mut draft = ComposerDraft::new(
            &mut storage,
            &none,
            &ComposerDraftDeps { sessionId: Some("s1".to_string()) },
        );
        let restored = draft.load_restorable_draft_snapshot(Some("s1")).unwrap();
        assert_eq!(restored.attachments.iter().map(|e| e.att_id.as_str()).collect::<Vec<_>>(), vec!["kept"]);
        assert_eq!(restored.attachmentOrder, vec!["kept".to_string()]);
    }
}
