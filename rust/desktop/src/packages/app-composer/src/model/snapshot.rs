//! Port of `packages/app-composer/src/model/snapshot.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::packages::app_composer::src::features::attachment::entry::{
    parse_draft_attachment_entry, serializable_attachment_entry, AttachmentEntry,
};
use crate::packages::app_composer::src::features::link::url::{
    is_link_kind, parse_http_url, MAX_LINK_HREF_LENGTH, MAX_LINK_LABEL_LENGTH,
};
use crate::packages::app_composer::src::model::wire_codec::session_id_from_mention_path;
use crate::packages::app_core::src::browserReference::{
    browserCaptureBindingId, isBrowserReferenceId, parseBrowserCapture, parseBrowserReference,
    BrowserCapture, BrowserReference,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/model/snapshot.ts";
pub const TS_LINES: usize = 271;

pub const TS_FUNCTIONS: &[&str] = &[
    "parseComposerSnapshot",
    "createComposerSnapshot",
    "withoutComposerSnapshotAttachments",
    "composerSnapshotDocument",
    "mergeComposerSnapshots",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ComposerNodeJson", "interface"),
    ("ComposerDocumentSnapshot", "interface"),
    ("parseComposerSnapshot", "function"),
    ("createComposerSnapshot", "function"),
    ("withoutComposerSnapshotAttachments", "function"),
    ("composerSnapshotDocument", "function"),
    ("mergeComposerSnapshots", "function"),
];

pub const MAX_SNAPSHOT_CHARS: usize = 8 * 1024 * 1024;
pub const MAX_DOCUMENT_NODES: usize = 100_000;
pub const MAX_ATTACHMENTS: usize = 1_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerNodeJson {
    pub r#type: String,
    pub attrs: Value,
    pub content: Value,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerDocumentSnapshot {
    pub version: Value,
    pub doc: ComposerNodeJson,
    pub attachments: Vec<AttachmentEntry>,
    pub attachmentOrder: Vec<String>,
    pub browserReferences: Vec<BrowserReference>,
    pub browserCaptures: Vec<BrowserCapture>,
}

impl ComposerDocumentSnapshot {
    pub fn new(
        doc: ComposerNodeJson,
        attachments: Vec<AttachmentEntry>,
        attachment_order: Vec<String>,
        browser_references: Vec<BrowserReference>,
        browser_captures: Vec<BrowserCapture>,
    ) -> Self {
        Self {
            version: json!(1),
            doc,
            attachments,
            attachmentOrder: attachment_order,
            browserReferences: browser_references,
            browserCaptures: browser_captures,
        }
    }

    pub fn references_option(&self) -> Option<&Vec<BrowserReference>> {
        if self.browserReferences.is_empty() { None } else { Some(&self.browserReferences) }
    }

    pub fn captures_option(&self) -> Option<&Vec<BrowserCapture>> {
        if self.browserCaptures.is_empty() { None } else { Some(&self.browserCaptures) }
    }

    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("version".into(), json!(1));
        out.insert("doc".into(), self.doc.to_json());
        out.insert(
            "attachments".into(),
            Value::Array(self.attachments.iter().map(AttachmentEntry::to_json).collect()),
        );
        out.insert("attachmentOrder".into(), json!(self.attachmentOrder));
        if !self.browserReferences.is_empty() {
            out.insert(
                "browserReferences".into(),
                Value::Array(self.browserReferences.iter().map(BrowserReference::to_json).collect()),
            );
        }
        if !self.browserCaptures.is_empty() {
            out.insert(
                "browserCaptures".into(),
                Value::Array(self.browserCaptures.iter().map(BrowserCapture::to_json).collect()),
            );
        }
        Value::Object(out)
    }
}

impl ComposerNodeJson {
    pub fn from_value(value: &Value) -> Option<Self> {
        let record = value.as_object()?;
        let r#type = record.get("type")?.as_str()?.to_string();
        Some(Self {
            r#type,
            attrs: record.get("attrs").cloned().unwrap_or(Value::Null),
            content: record.get("content").cloned().unwrap_or(Value::Null),
            text: record.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        })
    }

    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("type".into(), json!(self.r#type));
        if self.attrs != Value::Null {
            out.insert("attrs".into(), self.attrs.clone());
        }
        if let Some(items) = self.content.as_array() {
            out.insert("content".into(), Value::Array(items.clone()));
        } else if self.content != Value::Null {
            out.insert("content".into(), self.content.clone());
        }
        if !self.text.is_empty() {
            out.insert("text".into(), json!(self.text));
        }
        Value::Object(out)
    }
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn text_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_inline_node(node: &Map<String, Value>) -> bool {
    if node.contains_key("content") || node.contains_key("marks") {
        return false;
    }
    match node.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = node.get("text").and_then(Value::as_str).unwrap_or("");
            !text.is_empty() && !node.contains_key("attrs")
        }
        Some(node_type) => {
            if node.contains_key("text") {
                return false;
            }
            let Some(attrs) = node.get("attrs").filter(|attrs| is_record(attrs)) else {
                return false;
            };
            match node_type {
                "browser_reference" => {
                    let ref_id_ok = attrs.get("refId").is_some_and(isBrowserReferenceId);
                    let label_ok = attrs
                        .get("label")
                        .and_then(Value::as_str)
                        .is_some_and(|label| text_len(label) <= 256);
                    ref_id_ok && label_ok
                }
                "mention" => {
                    let kind_ok = matches!(
                        attrs.get("kind").and_then(Value::as_str),
                        Some("file" | "folder" | "skill" | "session")
                    );
                    let raw_ok = match attrs.get("rawDest") {
                        None => true,
                        Some(value) => value.is_string(),
                    };
                    kind_ok
                        && attrs.get("name").is_some_and(Value::is_string)
                        && attrs.get("path").is_some_and(Value::is_string)
                        && raw_ok
                }
                "attachment" => {
                    let kind_ok = matches!(
                        attrs.get("kind").and_then(Value::as_str),
                        Some("file" | "folder" | "image" | "video")
                    );
                    let att_ok = attrs
                        .get("attId")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty());
                    kind_ok && att_ok && attrs.get("name").is_some_and(Value::is_string)
                }
                "pasted_text" => attrs
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|text| !text.is_empty()),
                "link" => {
                    let href = attrs.get("href").and_then(Value::as_str);
                    let href_ok = href.is_some_and(|href| {
                        text_len(href) <= MAX_LINK_HREF_LENGTH && parse_http_url(href).is_some()
                    });
                    let label = attrs.get("label").and_then(Value::as_str);
                    let label_ok = label.is_some_and(|label| {
                        !label.is_empty() && text_len(label) <= MAX_LINK_LABEL_LENGTH
                    });
                    let kind_ok = is_link_kind(attrs.get("kind").and_then(Value::as_str));
                    let custom_ok = match attrs.get("customLabel") {
                        None => true,
                        Some(value) => value.is_boolean(),
                    };
                    href_ok && label_ok && kind_ok && custom_ok
                }
                "quote" => {
                    let text_ok = attrs.get("text").is_some_and(Value::is_string);
                    let source_ok = attrs.get("source").map_or(true, Value::is_string);
                    let comment_ok = attrs.get("comment").map_or(true, Value::is_string);
                    text_ok && source_ok && comment_ok
                }
                _ => false,
            }
        }
        None => false,
    }
}

fn with_current_session_paths(paragraph: &Map<String, Value>) -> Map<String, Value> {
    let Some(content) = paragraph.get("content").and_then(Value::as_array) else {
        return paragraph.clone();
    };
    let mapped: Vec<Value> = content
        .iter()
        .map(|node| {
            let Some(record) = node.as_object() else {
                return node.clone();
            };
            if record.get("type").and_then(Value::as_str) != Some("mention") {
                return node.clone();
            }
            let Some(attrs) = record.get("attrs").and_then(Value::as_object) else {
                return node.clone();
            };
            if attrs.get("kind").and_then(Value::as_str) != Some("session") {
                return node.clone();
            }
            let Some(path) = attrs.get("path").and_then(Value::as_str) else {
                return node.clone();
            };
            let mut next_attrs = attrs.clone();
            next_attrs.insert("path".into(), json!(session_id_from_mention_path(path)));
            let mut next = record.clone();
            next.insert("attrs".into(), Value::Object(next_attrs));
            Value::Object(next)
        })
        .collect();
    let mut next = paragraph.clone();
    next.insert("content".into(), Value::Array(mapped));
    next
}

/// Validates the document shape the same way the TS parser does before the
/// ProseMirror schema check, returning the canonicalized node JSON.
pub fn parse_document(value: &Value) -> Option<ComposerNodeJson> {
    let record = value.as_object()?;
    if record.get("type").and_then(Value::as_str) != Some("doc") {
        return None;
    }
    let content = record.get("content")?.as_array()?;
    if content.is_empty() || content.len() > MAX_DOCUMENT_NODES {
        return None;
    }
    if record.contains_key("text") || record.contains_key("marks") {
        return None;
    }
    let mut nodes = 1usize;
    let mut paragraphs: Vec<Value> = Vec::new();
    for paragraph in content {
        let Some(para) = paragraph.as_object() else {
            return None;
        };
        if para.get("type").and_then(Value::as_str) != Some("paragraph") {
            return None;
        }
        if para.contains_key("text") || para.contains_key("marks") {
            return None;
        }
        let mapped = with_current_session_paths(para);
        match para.get("content") {
            None => {}
            Some(inner) => {
                let inner = inner.as_array()?;
                nodes += 1 + inner.len();
                if nodes > MAX_DOCUMENT_NODES {
                    return None;
                }
                if !inner.iter().all(|node| node.as_object().is_some_and(valid_inline_node)) {
                    return None;
                }
            }
        }
        paragraphs.push(Value::Object(mapped));
    }
    Some(ComposerNodeJson {
        r#type: "doc".to_string(),
        attrs: Value::Null,
        content: Value::Array(paragraphs),
        text: String::new(),
    })
}

fn parse_records<T>(
    value: Option<&Value>,
    parse: impl Fn(&Value) -> Option<T>,
    id_of: impl Fn(&T) -> String,
) -> Option<Vec<T>> {
    let Some(value) = value else {
        return Some(Vec::new());
    };
    let items = value.as_array()?;
    if items.len() > MAX_ATTACHMENTS {
        return None;
    }
    let mut records = Vec::with_capacity(items.len());
    let mut ids = HashSet::new();
    for raw in items {
        let record = parse(raw)?;
        let id = id_of(&record);
        if !ids.insert(id) {
            return None;
        }
        records.push(record);
    }
    Some(records)
}

fn json_utf16_len(value: &Value) -> usize {
    serde_json::to_string(value).map(|text| text_len(&text)).unwrap_or(usize::MAX)
}

pub fn parse_composer_snapshot(value: &Value) -> Option<ComposerDocumentSnapshot> {
    let record = value.as_object()?;
    if record.get("version").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    if !record.get("attachments").is_some_and(Value::is_array)
        || !record.get("attachmentOrder").is_some_and(Value::is_array)
    {
        return None;
    }
    if record["attachments"].as_array()?.len() > MAX_ATTACHMENTS
        || record["attachmentOrder"].as_array()?.len() > MAX_ATTACHMENTS
    {
        return None;
    }
    if json_utf16_len(value) > MAX_SNAPSHOT_CHARS {
        return None;
    }
    let doc = parse_document(record.get("doc")?)?;
    let browser_references = parse_records(record.get("browserReferences"), parseBrowserReference, |r| r.id.clone())?;
    let browser_captures = parse_records(record.get("browserCaptures"), parseBrowserCapture, |c| c.id.clone())?;
    let mut attachments: Vec<AttachmentEntry> = Vec::new();
    let mut ids = HashSet::new();
    for raw in record["attachments"].as_array()? {
        let entry = parse_draft_attachment_entry(raw)?;
        if !ids.insert(entry.att_id.clone()) {
            return None;
        }
        attachments.push(entry);
    }
    let mut attachment_order: Vec<String> = Vec::new();
    let mut ordered = HashSet::new();
    for id in record["attachmentOrder"].as_array()? {
        let id = id.as_str()?;
        if id.is_empty() || !ordered.insert(id.to_string()) {
            return None;
        }
        attachment_order.push(id.to_string());
    }
    Some(ComposerDocumentSnapshot::new(
        doc,
        attachments,
        attachment_order,
        browser_references,
        browser_captures,
    ))
}

fn inline_attachment_ids(doc: &ComposerNodeJson) -> Vec<String> {
    let mut ids = Vec::new();
    let Some(paragraphs) = doc.content.as_array() else {
        return ids;
    };
    for paragraph in paragraphs {
        let Some(inline) = paragraph.get("content").and_then(Value::as_array) else {
            continue;
        };
        for node in inline {
            if node.get("type").and_then(Value::as_str) != Some("attachment") {
                continue;
            }
            if let Some(id) = node.get("attrs").and_then(|a| a.get("attId")).and_then(Value::as_str) {
                if !ids.iter().any(|existing| existing == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

fn inline_browser_reference_ids(doc: &ComposerNodeJson) -> Vec<String> {
    let mut ids = Vec::new();
    let Some(paragraphs) = doc.content.as_array() else {
        return ids;
    };
    for paragraph in paragraphs {
        let Some(inline) = paragraph.get("content").and_then(Value::as_array) else {
            continue;
        };
        for node in inline {
            if node.get("type").and_then(Value::as_str) != Some("browser_reference") {
                continue;
            }
            if let Some(id) = node.get("attrs").and_then(|a| a.get("refId")).and_then(Value::as_str) {
                if !ids.iter().any(|existing| existing == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

#[derive(Clone, Debug, Default)]
pub struct ComposerBrowserInput {
    pub references: Vec<BrowserReference>,
    pub captures: Vec<BrowserCapture>,
}

pub fn create_composer_snapshot(
    doc: &ComposerNodeJson,
    entries: &[AttachmentEntry],
    attachment_order: &[String],
    browser: Option<&ComposerBrowserInput>,
) -> ComposerDocumentSnapshot {
    let mut needed: HashSet<String> = attachment_order.iter().cloned().collect();
    for id in inline_attachment_ids(doc) {
        needed.insert(id);
    }
    let ref_ids: HashSet<String> = inline_browser_reference_ids(doc).into_iter().collect();
    let browser_references: Vec<BrowserReference> = browser
        .map(|b| b.references.iter().filter(|r| ref_ids.contains(&r.id)).cloned().collect())
        .unwrap_or_default();
    let capture_ids: HashSet<String> = browser_references.iter().map(|r| r.captureId.clone()).collect();
    let browser_captures: Vec<BrowserCapture> = browser
        .map(|b| b.captures.iter().filter(|c| capture_ids.contains(&c.id)).cloned().collect())
        .unwrap_or_default();
    for capture in &browser_captures {
        if let Some(screenshot) = capture.screenshot.as_object() {
            if let Some(att) = screenshot.get("attachmentId").and_then(Value::as_str) {
                needed.insert(att.to_string());
            }
        }
    }
    ComposerDocumentSnapshot::new(
        doc.clone(),
        entries
            .iter()
            .filter(|entry| needed.contains(&entry.att_id))
            .map(serializable_attachment_entry)
            .collect(),
        attachment_order.to_vec(),
        browser_references,
        browser_captures,
    )
}

pub fn without_composer_snapshot_attachments(
    snapshot: &ComposerDocumentSnapshot,
    att_ids: &HashSet<String>,
) -> ComposerDocumentSnapshot {
    let touches_entries = snapshot.attachments.iter().any(|entry| att_ids.contains(&entry.att_id));
    let touches_order = snapshot.attachmentOrder.iter().any(|id| att_ids.contains(id));
    if !touches_entries && !touches_order {
        return snapshot.clone();
    }
    let mut paragraphs: Vec<Value> = Vec::new();
    if let Some(source) = snapshot.doc.content.as_array() {
        for paragraph in source {
            let Some(record) = paragraph.as_object() else {
                continue;
            };
            let mut inline: Vec<Value> = Vec::new();
            if let Some(children) = record.get("content").and_then(Value::as_array) {
                for node in children {
                    let is_target = node.get("type").and_then(Value::as_str) == Some("attachment")
                        && node
                            .get("attrs")
                            .and_then(|attrs| attrs.get("attId"))
                            .and_then(Value::as_str)
                            .is_some_and(|id| att_ids.contains(id));
                    if !is_target {
                        inline.push(node.clone());
                    } else if let Some(name) = node
                        .get("attrs")
                        .and_then(|attrs| attrs.get("name"))
                        .and_then(Value::as_str)
                    {
                        if !name.is_empty() {
                            inline.push(json!({ "type": "text", "text": name }));
                        }
                    }
                }
            }
            let mut next = record.clone();
            next.insert("content".into(), Value::Array(inline));
            paragraphs.push(Value::Object(next));
        }
    }
    ComposerDocumentSnapshot {
        doc: ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: Value::Array(paragraphs),
            text: String::new(),
        },
        attachments: snapshot
            .attachments
            .iter()
            .filter(|entry| !att_ids.contains(&entry.att_id))
            .cloned()
            .collect(),
        attachmentOrder: snapshot
            .attachmentOrder
            .iter()
            .filter(|id| !att_ids.contains(*id))
            .cloned()
            .collect(),
        ..snapshot.clone()
    }
}

pub fn composer_snapshot_document(snapshot: &ComposerDocumentSnapshot) -> ComposerNodeJson {
    snapshot.doc.clone()
}

/// ProseMirror `doc.textBetween(0, doc.content.size, blockSeparator, leafText)`
/// over a snapshot document: text nodes keep their text, inline atoms use the
/// callback's leaf text (defaulting to empty), and paragraphs are separated by
/// `block_separator` when both sides have content.
pub fn snapshot_text_between(
    snapshot: &ComposerDocumentSnapshot,
    block_separator: &str,
    leaf_text: impl Fn(&serde_json::Map<String, Value>) -> String,
) -> String {
    let mut out = String::new();
    let mut first = true;
    let Some(paragraphs) = snapshot.doc.content.as_array() else {
        return out;
    };
    for paragraph in paragraphs {
        let Some(inline) = paragraph.get("content").and_then(Value::as_array) else {
            continue;
        };
        if inline.is_empty() {
            continue;
        }
        if !first {
            out.push_str(block_separator);
        }
        first = false;
        for node in inline {
            let Some(record) = node.as_object() else {
                continue;
            };
            match record.get("type").and_then(Value::as_str) {
                Some("text") => out.push_str(record.get("text").and_then(Value::as_str).unwrap_or("")),
                _ => out.push_str(&leaf_text(record)),
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct MergeRemaps {
    pub attachments: HashMap<String, String>,
    pub references: HashMap<String, String>,
    pub captures: HashMap<String, String>,
}

pub fn merge_composer_snapshots(
    snapshots: &[ComposerDocumentSnapshot],
    mut on_remap: Option<&mut dyn FnMut(usize, &MergeRemaps)>,
) -> Option<ComposerDocumentSnapshot> {
    if snapshots.is_empty() {
        return None;
    }
    let mut content: Vec<Value> = Vec::new();
    let mut attachments: Vec<AttachmentEntry> = Vec::new();
    let mut attachment_order: Vec<String> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut used_capture_ids: HashSet<String> = HashSet::new();
    let mut used_ref_ids: HashSet<String> = HashSet::new();
    let mut browser_references: Vec<BrowserReference> = Vec::new();
    let mut browser_captures: Vec<BrowserCapture> = Vec::new();
    for (index, source) in snapshots.iter().enumerate() {
        let snapshot = source.clone();
        let mut ids: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for id in snapshot.attachmentOrder.iter().chain(snapshot.attachments.iter().map(|e| &e.att_id)) {
            if seen.insert(id.clone()) {
                ids.push(id.clone());
            }
        }
        for capture in &snapshot.browserCaptures {
            if let Some(screenshot) = capture.screenshot.as_object() {
                if let Some(att) = screenshot.get("attachmentId").and_then(Value::as_str) {
                    if seen.insert(att.to_string()) {
                        ids.push(att.to_string());
                    }
                }
            }
        }
        for id in inline_attachment_ids(&snapshot.doc) {
            if seen.insert(id.clone()) {
                ids.push(id);
            }
        }
        let mut remap: HashMap<String, String> = HashMap::new();
        for id in ids {
            let mut next = id.clone();
            let mut suffix = index;
            while used.contains(&next) {
                next = format!("{id}m{suffix}");
                suffix += 1;
            }
            used.insert(next.clone());
            remap.insert(id, next);
        }
        let mut captures: HashMap<String, String> = HashMap::new();
        let mut refs: HashMap<String, String> = HashMap::new();
        let mut fresh_id = |id: &str, taken: &mut HashSet<String>| -> String {
            let mut next = id.to_string();
            let mut suffix = index;
            while taken.contains(&next) {
                let base: String = id.chars().take(112).collect();
                next = format!("{base}m{suffix}");
                suffix += 1;
            }
            taken.insert(next.clone());
            next
        };
        for capture in &snapshot.browserCaptures {
            let id = fresh_id(&capture.id, &mut used_capture_ids);
            captures.insert(capture.id.clone(), id.clone());
            let mut next = capture.clone();
            next.id = id;
            next.bindingId = browserCaptureBindingId(&next);
            if let Some(screenshot) = capture.screenshot.as_object() {
                let att = screenshot.get("attachmentId").and_then(Value::as_str).unwrap_or("");
                let mut shot = screenshot.clone();
                shot.insert("attachmentId".into(), json!(remap.get(att).cloned().unwrap_or_else(|| att.to_string())));
                next.screenshot = Value::Object(shot);
            }
            browser_captures.push(next);
        }
        for reference in &snapshot.browserReferences {
            let id = fresh_id(&reference.id, &mut used_ref_ids);
            refs.insert(reference.id.clone(), id.clone());
            if !captures.contains_key(&reference.captureId) {
                let capture_id = fresh_id(&reference.captureId, &mut used_capture_ids);
                captures.insert(reference.captureId.clone(), capture_id);
            }
            let mut next = reference.clone();
            next.id = id;
            next.captureId = captures.get(&reference.captureId).cloned().unwrap_or_default();
            browser_references.push(next);
        }
        let mut merged_content: Vec<Value> = Vec::new();
        if let Some(paragraphs) = snapshot.doc.content.as_array() {
            for paragraph in paragraphs {
                let Some(record) = paragraph.as_object() else {
                    continue;
                };
                let mut next = record.clone();
                if let Some(children) = record.get("content").and_then(Value::as_array) {
                    let mapped: Vec<Value> = children
                        .iter()
                        .map(|node| {
                            let Some(node_record) = node.as_object() else {
                                return node.clone();
                            };
                            let Some(attrs) = node_record.get("attrs").and_then(Value::as_object) else {
                                return node.clone();
                            };
                            let mut attrs = attrs.clone();
                            match node_record.get("type").and_then(Value::as_str) {
                                Some("attachment") => {
                                    if let Some(att) = attrs.get("attId").and_then(Value::as_str) {
                                        if let Some(mapped) = remap.get(att) {
                                            attrs.insert("attId".into(), json!(mapped));
                                        }
                                    }
                                }
                                Some("browser_reference") => {
                                    if let Some(original) = attrs.get("refId").and_then(Value::as_str) {
                                        if !refs.contains_key(original) {
                                            let fresh = fresh_id(original, &mut used_ref_ids);
                                            refs.insert(original.to_string(), fresh);
                                        }
                                        attrs.insert("refId".into(), json!(refs.get(original)));
                                    }
                                }
                                _ => {}
                            }
                            let mut node_record = node_record.clone();
                            node_record.insert("attrs".into(), Value::Object(attrs));
                            Value::Object(node_record)
                        })
                        .collect();
                    next.insert("content".into(), Value::Array(mapped));
                }
                merged_content.push(Value::Object(next));
            }
        }
        if index > 0 {
            content.push(json!({ "type": "paragraph" }));
        }
        content.extend(merged_content);
        for entry in &snapshot.attachments {
            let mut next = entry.clone();
            if let Some(mapped) = remap.get(&entry.att_id) {
                let old_blob = format!("blob:{}", entry.att_id);
                if entry.key == old_blob {
                    next.key = format!("blob:{mapped}");
                }
                next.att_id = mapped.clone();
            }
            attachments.push(next);
        }
        for id in &snapshot.attachmentOrder {
            if let Some(mapped) = remap.get(id) {
                attachment_order.push(mapped.clone());
            }
        }
        if let Some(callback) = on_remap.as_mut() {
            callback(
                index,
                &MergeRemaps { attachments: remap, references: refs, captures },
            );
        }
    }
    Some(ComposerDocumentSnapshot::new(
        ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: Value::Array(content),
            text: String::new(),
        },
        attachments,
        attachment_order,
        browser_references,
        browser_captures,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::{AttachmentEntry, AttachmentKind};

    fn text_doc(lines: &[&str]) -> ComposerNodeJson {
        let paragraphs: Vec<Value> = lines
            .iter()
            .map(|line| {
                if line.is_empty() {
                    json!({ "type": "paragraph" })
                } else {
                    json!({ "type": "paragraph", "content": [{ "type": "text", "text": line }] })
                }
            })
            .collect();
        ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: Value::Array(paragraphs),
            text: String::new(),
        }
    }

    fn entry(id: &str) -> AttachmentEntry {
        AttachmentEntry::new(id, &format!("blob:{id}"), AttachmentKind::File, id)
    }

    #[core::prelude::v1::test]
    fn parses_valid_snapshots_and_rejects_bad_ones() {
        let raw = json!({
            "version": 1,
            "doc": { "type": "doc", "content": [
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "hi" },
                    { "type": "mention", "attrs": { "kind": "session", "name": "s", "path": "ws/abc" } }
                ] }
            ] },
            "attachments": [{ "attId": "a1", "key": "blob:a1", "kind": "file", "name": "n" }],
            "attachmentOrder": ["a1"],
            "browserReferences": [{ "id": "r1", "captureId": "c1", "comment": "" }],
            "browserCaptures": []
        });
        let parsed = parse_composer_snapshot(&raw).unwrap();
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachmentOrder, vec!["a1".to_string()]);
        assert_eq!(parsed.browserReferences.len(), 1);
        assert!(parsed.browserCaptures.is_empty());
        let mention_path = parsed.doc.content[0]["content"][1]["attrs"]["path"].as_str().unwrap();
        assert_eq!(mention_path, "abc");

        let mut bad = raw.clone();
        bad["version"] = json!(2);
        assert!(parse_composer_snapshot(&bad).is_none());
        let mut bad = raw.clone();
        bad["attachmentOrder"] = json!(["a1", "a1"]);
        assert!(parse_composer_snapshot(&bad).is_none());
        let mut bad = raw.clone();
        bad["doc"]["content"][0]["content"][0] = json!({ "type": "text", "text": "" });
        assert!(parse_composer_snapshot(&bad).is_none());
        let mut bad = raw.clone();
        bad["attachments"] = json!([{ "attId": "a1", "key": "k", "kind": "file", "name": "n" }, { "attId": "a1", "key": "k", "kind": "file", "name": "n2" }]);
        assert!(parse_composer_snapshot(&bad).is_none());
    }

    #[core::prelude::v1::test]
    fn creates_snapshots_filtering_attachments_and_browser_data() {
        let doc = ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: json!([
                { "type": "paragraph", "content": [
                    { "type": "attachment", "attrs": { "attId": "a1", "name": "n", "kind": "file" } },
                    { "type": "browser_reference", "attrs": { "refId": "r1", "label": "L" } }
                ] }
            ]),
            text: String::new(),
        };
        let entries = vec![entry("a1"), entry("a2")];
        let mut capture = BrowserCapture {
            version: json!(1),
            id: "c1".to_string(),
            label: "Shot".to_string(),
            capturedAt: "2024-02-29T12:34:56.789Z".to_string(),
            page: json!({ "url": "https://example.test/", "title": "Example" }),
            target: json!({ "kind": "region", "bounds": { "x": 0, "y": 0, "width": 5, "height": 5 } }),
            viewport: json!({ "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }),
            ordinal: 1.0,
            screenshot: json!({ "attachmentId": "a2", "crop": { "x": 0, "y": 0, "width": 10, "height": 10 }, "pixelWidth": 10, "pixelHeight": 10 }),
            attachmentId: "a2".to_string(),
            ..Default::default()
        };
        let mut second = capture.clone();
        second.id = "c2".to_string();
        second.screenshot = Value::Null;
        let browser = ComposerBrowserInput {
            references: vec![
                BrowserReference { id: "r1".into(), captureId: "c1".into(), comment: String::new(), includeScreenshot: true },
                BrowserReference { id: "r2".into(), captureId: "c2".into(), comment: String::new(), includeScreenshot: true },
            ],
            captures: vec![capture, second],
        };
        let snapshot = create_composer_snapshot(&doc, &entries, &["a1".to_string()], Some(&browser));
        assert_eq!(snapshot.attachments.iter().map(|e| e.att_id.as_str()).collect::<Vec<_>>(), vec!["a1", "a2"]);
        assert_eq!(snapshot.browserReferences.len(), 1);
        assert_eq!(snapshot.browserReferences[0].id, "r1");
        assert_eq!(snapshot.browserCaptures.len(), 1);
        assert_eq!(snapshot.browserCaptures[0].id, "c1");
    }

    #[core::prelude::v1::test]
    fn removes_attachments_from_snapshot() {
        let doc = ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: json!([
                { "type": "paragraph", "content": [
                    { "type": "attachment", "attrs": { "attId": "a1", "name": "file.txt", "kind": "file" } },
                    { "type": "text", "text": "x" }
                ] }
            ]),
            text: String::new(),
        };
        let snapshot = ComposerDocumentSnapshot::new(doc, vec![entry("a1")], vec!["a1".to_string()], vec![], vec![]);
        let untouched = without_composer_snapshot_attachments(&snapshot, &HashSet::from(["zzz".to_string()]));
        assert_eq!(untouched, snapshot);
        let removed = without_composer_snapshot_attachments(&snapshot, &HashSet::from(["a1".to_string()]));
        assert!(removed.attachments.is_empty());
        assert!(removed.attachmentOrder.is_empty());
        assert_eq!(removed.doc.content[0]["content"][0], json!({ "type": "text", "text": "file.txt" }));
    }

    #[core::prelude::v1::test]
    fn merges_snapshots_with_remapped_ids() {
        let doc_a = ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: json!([{ "type": "paragraph", "content": [{ "type": "attachment", "attrs": { "attId": "x", "name": "n", "kind": "file" } }] }]),
            text: String::new(),
        };
        let doc_b = doc_a.clone();
        let a = ComposerDocumentSnapshot::new(doc_a, vec![entry("x")], vec!["x".to_string()], vec![], vec![]);
        let b = ComposerDocumentSnapshot::new(doc_b, vec![entry("x")], vec!["x".to_string()], vec![], vec![]);
        let mut seen: Vec<(usize, String)> = Vec::new();
        let mut callback = |index: usize, maps: &MergeRemaps| seen.push((index, maps.attachments.get("x").cloned().unwrap_or_default()));
        let merged = merge_composer_snapshots(&[a, b], Some(&mut callback)).unwrap();
        let ids: Vec<&str> = merged.attachments.iter().map(|e| e.att_id.as_str()).collect();
        assert_eq!(ids, vec!["x", "xm1"]);
        assert_eq!(merged.attachmentOrder, vec!["x".to_string(), "xm1".to_string()]);
        assert_eq!(seen, vec![(0, "x".to_string()), (1, "xm1".to_string())]);
        let paragraphs = merged.doc.content.as_array().unwrap();
        assert_eq!(paragraphs.len(), 3);
        assert_eq!(paragraphs[1], json!({ "type": "paragraph" }));
        assert_eq!(paragraphs[2]["content"][0]["attrs"]["attId"], json!("xm1"));
        assert!(merge_composer_snapshots(&[], None).is_none());
    }
}
