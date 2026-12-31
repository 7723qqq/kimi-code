//! Port of `packages/app-composer/src/features/attachment/clipboard.ts` (379 lines).
//!
//! ProseMirror `Slice` / `Node` plumbing is represented by a serializable slice
//! (`SliceJson` over the composer schema) and by the composer model. The
//! editor/transaction-bound functions keep their decision logic here and expose
//! it as a plan (`ClipboardPastePlan`) that a host applies.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde_json::json;

use crate::prelude::*;

use crate::packages::app_composer::src::features::attachment::entry::{
    new_att_id, parse_clipboard_attachment_entry, reassign_attachment_media_ordinal,
    serializable_attachment_entry, AttachmentEntry, AttachmentKind,
};
use crate::packages::app_composer::src::features::attachment::inventory::{
    AttachmentInventoryOperation, AttachmentInventoryState,
};
use crate::packages::app_composer::src::features::attachment::target::{
    attachment_target_for, AttachmentTargetItem,
};
use crate::packages::app_composer::src::model::clipboard::quote_wire_text;
use crate::packages::app_composer::src::model::documentCodec::{
    text_to_doc_with, ComposerDocNode, InlineCodecHost, InlineSegment as DocInlineSegment,
    TextToDocOptions,
};
use crate::packages::app_composer::src::model::inlineLinks::{
    parse_attachment_links, split_inline_segments, InlineSegment as LinksSegment,
};
use crate::packages::app_composer::src::model::positionMapping::{
    serialize_attachment, serialize_link, serialize_mention,
};
use crate::packages::app_composer::src::model::quote_blocks::{
    revive_quote_block_links, split_quote_blocks, ComposerTextBlock,
};
use crate::packages::app_composer::src::model::wire_codec::{
    mention_action_path, serialize_browser_reference_wire, serialize_pasted_text,
    serialize_quote_wire,
};
use crate::packages::app_core::src::browserReference::{
    browserCaptureBindingId, parseBrowserCapture, parseBrowserReference, BrowserCapture,
    BrowserReference,
};
use crate::apps::desktop::src::main::diagnostics::track::uuid_v4_string;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/attachment/clipboard.ts";
pub const TS_LINES: usize = 379;

pub const TS_FUNCTIONS: &[&str] = &[
    "mergePastedEntries",
    "parseComposerClipboardPayload",
    "remapSliceAttachments",
    "buildAttachmentClipboardPaste",
    "sliceAttachmentAttIds",
    "sliceHasQuoteNode",
    "buildComposerClipboardCopy",
    "stashComposerFlavor",
    "resolveComposerClipboardMime",
    "clearComposerFlavorVault",
    "messageCopyEntryFor",
    "buildMessageCopyFlavor",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ComposerClipboardPayload", "interface"),
    ("ComposerClipboardCopy", "interface"),
    ("COMPOSER_CLIPBOARD_MIME", "const"),
    ("mergePastedEntries", "function"),
    ("parseComposerClipboardPayload", "function"),
    ("remapSliceAttachments", "function"),
    ("buildAttachmentClipboardPaste", "function"),
    ("sliceAttachmentAttIds", "function"),
    ("sliceHasQuoteNode", "function"),
    ("buildComposerClipboardCopy", "function"),
    ("stashComposerFlavor", "function"),
    ("resolveComposerClipboardMime", "function"),
    ("clearComposerFlavorVault", "function"),
    ("messageCopyEntryFor", "function"),
    ("buildMessageCopyFlavor", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerClipboardPayload {
    pub v: Value,
    pub slice: Value,
    pub attachments: Vec<Value>,
    pub browserReferences: Vec<Value>,
    pub browserCaptures: Vec<Value>,
}

impl ComposerClipboardPayload {
    /// The TS object literal: `browserReferences`/`browserCaptures` are only
    /// spread in when non-empty.
    pub fn to_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        out.insert("v".into(), self.v.clone());
        out.insert("slice".into(), self.slice.clone());
        out.insert("attachments".into(), Value::Array(self.attachments.clone()));
        if !self.browserReferences.is_empty() {
            out.insert("browserReferences".into(), Value::Array(self.browserReferences.clone()));
        }
        if !self.browserCaptures.is_empty() {
            out.insert("browserCaptures".into(), Value::Array(self.browserCaptures.clone()));
        }
        Value::Object(out)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerClipboardCopy {
    pub plain: String,
    pub flavor: String,
}

pub const COMPOSER_CLIPBOARD_MIME: &str = "application/x-kimi-composer";

const MAX_FLAVOR_JSON_LENGTH: usize = 1024 * 1024;

/// TS `string.length`: UTF-16 code units.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn record(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

/// JS `\s` (Unicode White_Space minus NEL, plus the BOM).
fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n'
            | '\u{0b}'
            | '\u{0c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn is_line_terminator(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

// ---------------------------------------------------------------------------
// Slice model
// ---------------------------------------------------------------------------

/// One ProseMirror content node of a clipboard slice.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum SliceNode {
    Paragraph {
        children: Vec<SliceNode>,
    },
    Text(String),
    Mention {
        kind: String,
        name: String,
        path: String,
        raw_dest: Option<String>,
    },
    Attachment {
        att_id: String,
        name: String,
        kind: String,
        comment: Option<String>,
    },
    Quote {
        text: String,
        comment: String,
        source: String,
    },
    BrowserReference {
        ref_id: String,
        label: String,
    },
    PastedText {
        text: String,
    },
    Link {
        href: String,
        label: String,
        kind: String,
        custom_label: Option<bool>,
    },
    #[default]
    Unknown,
}

impl SliceNode {
    pub fn node_type(&self) -> &'static str {
        match self {
            Self::Paragraph { .. } => "paragraph",
            Self::Text(_) => "text",
            Self::Mention { .. } => "mention",
            Self::Attachment { .. } => "attachment",
            Self::Quote { .. } => "quote",
            Self::BrowserReference { .. } => "browser_reference",
            Self::PastedText { .. } => "pasted_text",
            Self::Link { .. } => "link",
            Self::Unknown => "unknown",
        }
    }

    /// Inline atom nodes (everything but paragraph/text).
    pub fn is_inline_atom(&self) -> bool {
        !matches!(self, Self::Paragraph { .. } | Self::Text(_))
    }

    /// `Node.isLeaf`: true for text and atoms, false for a paragraph.
    pub fn is_leaf(&self) -> bool {
        !matches!(self, Self::Paragraph { .. })
    }

    pub fn attrs(&self) -> Value {
        match self {
            Self::Paragraph { .. } | Self::Text(_) | Self::Unknown => json!({}),
            Self::Mention { kind, name, path, raw_dest } => {
                let mut attrs = serde_json::Map::new();
                attrs.insert("kind".into(), json!(kind));
                attrs.insert("name".into(), json!(name));
                attrs.insert("path".into(), json!(path));
                if let Some(raw) = raw_dest {
                    attrs.insert("rawDest".into(), json!(raw));
                }
                Value::Object(attrs)
            }
            Self::Attachment { att_id, name, kind, comment } => {
                let mut attrs = serde_json::Map::new();
                attrs.insert("attId".into(), json!(att_id));
                attrs.insert("name".into(), json!(name));
                attrs.insert("kind".into(), json!(kind));
                if let Some(comment) = comment {
                    attrs.insert("comment".into(), json!(comment));
                }
                Value::Object(attrs)
            }
            Self::Quote { text, comment, source } => {
                json!({ "text": text, "comment": comment, "source": source })
            }
            Self::BrowserReference { ref_id, label } => json!({ "refId": ref_id, "label": label }),
            Self::PastedText { text } => json!({ "text": text }),
            Self::Link { href, label, kind, custom_label } => {
                let mut attrs = serde_json::Map::new();
                attrs.insert("href".into(), json!(href));
                attrs.insert("label".into(), json!(label));
                attrs.insert("kind".into(), json!(kind));
                if let Some(custom) = custom_label {
                    attrs.insert("customLabel".into(), json!(custom));
                }
                Value::Object(attrs)
            }
        }
    }

    pub fn from_attrs(node_type: &str, attrs: &Value) -> Self {
        let get = |key: &str| attrs.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        match node_type {
            "mention" => Self::Mention {
                kind: get("kind"),
                name: get("name"),
                path: get("path"),
                raw_dest: attrs.get("rawDest").and_then(Value::as_str).map(str::to_string),
            },
            "attachment" => Self::Attachment {
                att_id: get("attId"),
                name: get("name"),
                kind: get("kind"),
                comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
            },
            "quote" => Self::Quote {
                text: get("text"),
                comment: get("comment"),
                source: get("source"),
            },
            "browser_reference" => Self::BrowserReference {
                ref_id: get("refId"),
                label: get("label"),
            },
            "pasted_text" => Self::PastedText { text: get("text") },
            "link" => Self::Link {
                href: get("href"),
                label: get("label"),
                kind: get("kind"),
                custom_label: attrs.get("customLabel").and_then(Value::as_bool),
            },
            _ => Self::Unknown,
        }
    }

    /// `Node.toJSON()`: attrs only when the node type declares them, content
    /// only when non-empty, text appended for text nodes.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Paragraph { children } => {
                if children.is_empty() {
                    json!({ "type": "paragraph" })
                } else {
                    json!({
                        "type": "paragraph",
                        "content": children.iter().map(Self::to_json).collect::<Vec<_>>(),
                    })
                }
            }
            Self::Text(text) => json!({ "type": "text", "text": text }),
            Self::Unknown => json!({ "type": "unknown" }),
            atom => json!({ "type": atom.node_type(), "attrs": atom.attrs() }),
        }
    }

    /// `leafText(node)` from the composer schema.
    pub fn leaf_text(&self) -> String {
        match self {
            Self::BrowserReference { ref_id, label } => serialize_browser_reference_wire(label, ref_id),
            Self::Mention { kind, name, path, raw_dest } => {
                serialize_mention(kind, name, path, raw_dest.as_deref())
            }
            Self::Attachment { att_id, name, comment, .. } => {
                serialize_attachment(att_id, name, comment.as_deref())
            }
            Self::Quote { text, comment, source } => serialize_quote_wire(text, comment, source),
            Self::PastedText { text } => serialize_pasted_text(text),
            Self::Link { href, label, .. } => serialize_link(href, label),
            _ => String::new(),
        }
    }
}

/// `Fragment.fromArray`: joins adjacent text nodes.
pub fn fragment_from_array(nodes: Vec<SliceNode>) -> Vec<SliceNode> {
    let mut joined: Vec<SliceNode> = Vec::with_capacity(nodes.len());
    for node in nodes {
        let merged = match (joined.last_mut(), &node) {
            (Some(SliceNode::Text(previous)), SliceNode::Text(text)) => {
                previous.push_str(text);
                true
            }
            _ => false,
        };
        if !merged {
            joined.push(node);
        }
    }
    joined
}

/// `Slice.fromJSON` / `slice.toJSON()` product over the composer schema.
///
/// The open sides keep the TS `number` type: `Slice.fromJSON` only rejects a
/// non-number, so any JSON number round-trips unchanged, while `toJSON` emits
/// them only when truthy.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SliceJson {
    pub content: Vec<SliceNode>,
    pub open_start: f64,
    pub open_end: f64,
}

/// `Fragment.fromJSON`'s falsy-value shortcut: null/false/0/"" are empty.
fn empty_content(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => true,
        Some(Value::Number(number)) => number.as_f64() == Some(0.0),
        Some(Value::String(text)) => text.is_empty(),
        _ => false,
    }
}

/// `Node.fromJSON`'s mark handling: `marks: []` is fine, anything else throws
/// because the composer schema declares no marks (`if (json.marks)` skips
/// falsy values).
fn marks_ok(node: &serde_json::Map<String, Value>) -> bool {
    match node.get("marks") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => true,
        Some(Value::Number(number)) => number.as_f64() == Some(0.0),
        Some(Value::String(text)) => text.is_empty(),
        Some(Value::Array(marks)) => marks.is_empty(),
        Some(_) => false,
    }
}

fn parse_inline_atom(record: &serde_json::Map<String, Value>) -> Option<SliceNode> {
    if !marks_ok(record) {
        return None;
    }
    // Atoms are leaves: any content makes the schema's content check throw.
    if !empty_content(record.get("content")) {
        return None;
    }
    let node_type = record.get("type")?.as_str()?;
    let attrs = record.get("attrs")?;
    let get = |key: &str| attrs.get(key);
    match node_type {
        "browser_reference" => Some(SliceNode::BrowserReference {
            ref_id: get("refId")?.as_str()?.to_string(),
            label: get("label")?.as_str()?.to_string(),
        }),
        "mention" => Some(SliceNode::Mention {
            kind: get("kind")?.as_str()?.to_string(),
            name: get("name")?.as_str()?.to_string(),
            path: get("path").and_then(Value::as_str).unwrap_or("").to_string(),
            raw_dest: get("rawDest").and_then(Value::as_str).map(str::to_string),
        }),
        "attachment" => Some(SliceNode::Attachment {
            att_id: get("attId")?.as_str()?.to_string(),
            name: get("name")?.as_str()?.to_string(),
            kind: get("kind")?.as_str()?.to_string(),
            comment: get("comment").and_then(Value::as_str).map(str::to_string),
        }),
        "quote" => Some(SliceNode::Quote {
            text: get("text")?.as_str()?.to_string(),
            comment: get("comment").and_then(Value::as_str).unwrap_or("").to_string(),
            source: get("source").and_then(Value::as_str).unwrap_or("").to_string(),
        }),
        "pasted_text" => Some(SliceNode::PastedText {
            text: get("text")?.as_str()?.to_string(),
        }),
        "link" => Some(SliceNode::Link {
            href: get("href")?.as_str()?.to_string(),
            label: get("label")?.as_str()?.to_string(),
            kind: get("kind")?.as_str()?.to_string(),
            custom_label: get("customLabel").and_then(Value::as_bool),
        }),
        _ => None,
    }
}

fn parse_slice_content(items: &[Value]) -> Option<Vec<SliceNode>> {
    let mut nodes = Vec::with_capacity(items.len());
    for item in items {
        let node = record(item)?;
        if !marks_ok(node) {
            return None;
        }
        match node.get("type")?.as_str()? {
            "paragraph" => {
                let mut children = Vec::new();
                if let Some(content) = node.get("content") {
                    if !empty_content(Some(content)) {
                        children = parse_slice_content(content.as_array()?)?;
                    }
                }
                nodes.push(SliceNode::Paragraph { children });
            }
            "text" => {
                let text = node.get("text")?.as_str()?;
                if text.is_empty() {
                    return None;
                }
                nodes.push(SliceNode::Text(text.to_string()));
            }
            _ => nodes.push(parse_inline_atom(node)?),
        }
    }
    Some(fragment_from_array(nodes))
}

/// `json.openStart || 0`: falsy values are 0, a truthy non-number throws.
fn parse_open_side(value: Option<&Value>) -> Option<f64> {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Some(0.0),
        Some(Value::Number(number)) => Some(number.as_f64().unwrap_or(0.0)),
        Some(Value::String(text)) if text.is_empty() => Some(0.0),
        Some(_) => None,
    }
}

impl SliceJson {
    /// `Slice.fromJSON(composerSchema, json)`: None for anything the schema
    /// would reject.
    pub fn from_json(value: &Value) -> Option<Self> {
        // Non-objects have no `content`/`openStart` properties: falsy values
        // short-circuit to `Slice.empty`, truthy ones parse as an empty slice.
        let Some(record) = value.as_object() else {
            return Some(Self::default());
        };
        let mut content = Vec::new();
        if !empty_content(record.get("content")) {
            content = parse_slice_content(record.get("content")?.as_array()?)?;
        }
        Some(Self {
            content,
            open_start: parse_open_side(record.get("openStart"))?,
            open_end: parse_open_side(record.get("openEnd"))?,
        })
    }

    pub fn to_json(&self) -> Value {
        if self.content.is_empty() {
            return Value::Null;
        }
        let mut out = serde_json::Map::new();
        out.insert(
            "content".into(),
            Value::Array(self.content.iter().map(SliceNode::to_json).collect()),
        );
        if self.open_start > 0.0 {
            out.insert("openStart".into(), json!(self.open_start));
        }
        if self.open_end > 0.0 {
            out.insert("openEnd".into(), json!(self.open_end));
        }
        Value::Object(out)
    }

    /// `Slice.maxOpen(Fragment.from(nodes))`: open both sides down the first
    /// and last non-leaf node.
    pub fn max_open(nodes: Vec<SliceNode>) -> Self {
        let content = fragment_from_array(nodes);
        let open_start = content.first().filter(|node| !node.is_leaf()).map(|_| 1.0).unwrap_or(0.0);
        let open_end = content.last().filter(|node| !node.is_leaf()).map(|_| 1.0).unwrap_or(0.0);
        Self { content, open_start, open_end }
    }

    /// Depth-first descendant walk over the slice's top-level nodes.
    /// `visit` returns whether to descend into the node's children.
    pub fn descendants(&self, visit: &mut impl FnMut(&SliceNode) -> bool) {
        fn walk(node: &SliceNode, visit: &mut impl FnMut(&SliceNode) -> bool) {
            if !visit(node) {
                return;
            }
            if let SliceNode::Paragraph { children } = node {
                for child in children {
                    walk(child, visit);
                }
            }
        }
        for node in &self.content {
            walk(node, visit);
        }
    }

    /// `Node.textBetween(0, content.size, '')` over the carried node shapes:
    /// text nodes keep their text, leaves use their `leafText`, and blocks
    /// contribute only their children's text.
    pub fn text_between(&self) -> String {
        fn walk(node: &SliceNode, out: &mut String) {
            match node {
                SliceNode::Text(text) => out.push_str(text),
                SliceNode::Paragraph { children } => {
                    for child in children {
                        walk(child, out);
                    }
                }
                leaf => out.push_str(&leaf.leaf_text()),
            }
        }
        let mut out = String::new();
        for node in &self.content {
            walk(node, &mut out);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Entry merging
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergedPastedEntries {
    pub entries: Vec<AttachmentEntry>,
    pub att_id_remap: BTreeMap<String, String>,
}

/// TS `mergePastedEntries`. Same key with a differing version (kind/size/
/// lastModified) adopts the pasted entry, minting a fresh attId when the id is
/// already taken.
pub fn merge_pasted_entries(
    current: &[AttachmentEntry],
    pasted: &[AttachmentEntry],
) -> MergedPastedEntries {
    let mut entries: Vec<AttachmentEntry> = current.to_vec();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut by_att_id: HashMap<String, usize> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        by_key.insert(entry.key.clone(), index);
        by_att_id.insert(entry.att_id.clone(), index);
    }
    let mut att_id_remap: BTreeMap<String, String> = BTreeMap::new();
    for entry in pasted {
        if let Some(index) = by_att_id.get(&entry.att_id) {
            if entries[*index].key == entry.key {
                continue;
            }
        }
        if let Some(same_key_index) = by_key.get(&entry.key).copied() {
            let same_key = &entries[same_key_index];
            let version_differs = entry.kind != same_key.kind
                || (entry.size.is_some() && same_key.size.is_some() && entry.size != same_key.size)
                || (entry.last_modified.is_some()
                    && same_key.last_modified.is_some()
                    && entry.last_modified != same_key.last_modified);
            if !version_differs {
                if same_key.att_id != entry.att_id {
                    att_id_remap.insert(entry.att_id.clone(), same_key.att_id.clone());
                }
                continue;
            }
        }
        if !by_att_id.contains_key(&entry.att_id) {
            let adopted = reassign_attachment_media_ordinal(entry, &entries);
            by_key.insert(adopted.key.clone(), entries.len());
            by_att_id.insert(adopted.att_id.clone(), entries.len());
            entries.push(adopted);
            continue;
        }
        let mut att_id = new_att_id();
        while by_att_id.contains_key(&att_id) {
            att_id = new_att_id();
        }
        let mut renamed = entry.clone();
        renamed.att_id = att_id.clone();
        let adopted = reassign_attachment_media_ordinal(&renamed, &entries);
        by_key.insert(adopted.key.clone(), entries.len());
        by_att_id.insert(att_id.clone(), entries.len());
        entries.push(adopted);
        att_id_remap.insert(entry.att_id.clone(), att_id);
    }
    MergedPastedEntries { entries, att_id_remap }
}

// ---------------------------------------------------------------------------
// Payload parsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedComposerClipboardPayload {
    pub slice: SliceJson,
    pub attachments: Vec<AttachmentEntry>,
    pub browser_references: Vec<BrowserReference>,
    pub browser_captures: Vec<BrowserCapture>,
}

pub fn parse_composer_clipboard_payload(json: &str) -> Option<ParsedComposerClipboardPayload> {
    if utf16_len(json) > MAX_FLAVOR_JSON_LENGTH {
        return None;
    }
    let raw: Value = serde_json::from_str(json).ok()?;
    let payload = record(&raw)?;
    if payload.get("v").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let slice_value = payload.get("slice")?;
    // `typeof slice === 'object' && slice !== null`: arrays pass, and
    // `Slice.fromJSON` treats them like `{}`.
    if !slice_value.is_object() && !slice_value.is_array() {
        return None;
    }
    for key in ["browserReferences", "browserCaptures"] {
        if let Some(list) = payload.get(key) {
            if !list.is_array() || list.as_array().map(Vec::len).unwrap_or(0) > 1_000 {
                return None;
            }
        }
    }
    let slice = SliceJson::from_json(slice_value)?;
    let mut attachments = Vec::new();
    if let Some(items) = payload.get("attachments").and_then(Value::as_array) {
        for raw_entry in items {
            if let Some(entry) = parse_clipboard_attachment_entry(raw_entry) {
                attachments.push(entry);
            }
        }
    }
    let mut browser_references = Vec::new();
    if let Some(items) = payload.get("browserReferences").and_then(Value::as_array) {
        for raw in items {
            browser_references.push(parseBrowserReference(raw)?);
        }
    }
    let mut browser_captures = Vec::new();
    if let Some(items) = payload.get("browserCaptures").and_then(Value::as_array) {
        for raw in items {
            browser_captures.push(parseBrowserCapture(raw)?);
        }
    }
    Some(ParsedComposerClipboardPayload {
        slice,
        attachments,
        browser_references,
        browser_captures,
    })
}

// ---------------------------------------------------------------------------
// Slice remapping
// ---------------------------------------------------------------------------

/// TS `fallbackReferenceName`: rewrite a trailing `<number>` of a media pill
/// name to the adopted media ordinal (`/^(.*)\s+[1-9]\d*$/`).
fn fallback_reference_name(entry: &AttachmentEntry, current: &str) -> String {
    let is_media = matches!(entry.kind, AttachmentKind::Image | AttachmentKind::Video);
    let Some(ordinal) = entry.media_ordinal.filter(|_| is_media) else {
        return current.to_string();
    };
    let chars: Vec<char> = current.chars().collect();
    let mut digits_start = chars.len();
    while digits_start > 0 && chars[digits_start - 1].is_ascii_digit() {
        digits_start -= 1;
    }
    if digits_start == chars.len() || digits_start == 0 || chars[digits_start] == '0' {
        return current.to_string();
    }
    if !is_js_whitespace(chars[digits_start - 1]) {
        return current.to_string();
    }
    // `(.*)` is greedy and `.` excludes line terminators: the head is every
    // whitespace run before the trailing number except its last char.
    let mut split = digits_start - 1;
    if let Some(terminator) = chars.iter().position(|ch| is_line_terminator(*ch)) {
        if terminator < split {
            if !chars[terminator..digits_start].iter().all(|ch| is_js_whitespace(*ch)) {
                return current.to_string();
            }
            split = terminator;
        }
    }
    let head: String = chars[..split].iter().collect();
    format!("{head} {ordinal}")
}

fn remap_node(
    node: &SliceNode,
    att_id_remap: &BTreeMap<String, String>,
    by_att_id: &HashMap<String, AttachmentEntry>,
    reference_name: Option<&dyn Fn(&AttachmentEntry) -> String>,
) -> SliceNode {
    match node {
        SliceNode::Attachment { att_id, name, kind, comment } => {
            let mapped = att_id_remap.get(att_id).cloned().unwrap_or_else(|| att_id.clone());
            let next_name = match by_att_id.get(&mapped) {
                None => name.clone(),
                Some(entry) => reference_name
                    .map(|callback| callback(entry))
                    .unwrap_or_else(|| fallback_reference_name(entry, name)),
            };
            if mapped == *att_id && next_name == *name {
                node.clone()
            } else {
                SliceNode::Attachment {
                    att_id: mapped,
                    name: next_name,
                    kind: kind.clone(),
                    comment: comment.clone(),
                }
            }
        }
        SliceNode::Paragraph { children } => SliceNode::Paragraph {
            children: children
                .iter()
                .map(|child| remap_node(child, att_id_remap, by_att_id, reference_name))
                .collect(),
        },
        other => other.clone(),
    }
}

pub fn remap_slice_attachments(
    slice: &SliceJson,
    att_id_remap: &BTreeMap<String, String>,
    entries: Option<&[AttachmentEntry]>,
    reference_name: Option<&dyn Fn(&AttachmentEntry) -> String>,
) -> SliceJson {
    if att_id_remap.is_empty() && entries.is_none() {
        return slice.clone();
    }
    let by_att_id: HashMap<String, AttachmentEntry> = entries
        .unwrap_or(&[])
        .iter()
        .map(|entry| (entry.att_id.clone(), entry.clone()))
        .collect();
    SliceJson {
        content: slice
            .content
            .iter()
            .map(|node| remap_node(node, att_id_remap, &by_att_id, reference_name))
            .collect(),
        open_start: slice.open_start,
        open_end: slice.open_end,
    }
}

// ---------------------------------------------------------------------------
// Paste
// ---------------------------------------------------------------------------

pub trait AttachmentClipboardResources {
    fn entries(&self) -> Vec<AttachmentEntry>;
    fn upsert(&mut self, entry: AttachmentEntry);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardPasteResources {
    pub entries: Vec<AttachmentEntry>,
}

impl AttachmentClipboardResources for ClipboardPasteResources {
    fn entries(&self) -> Vec<AttachmentEntry> {
        self.entries.clone()
    }

    fn upsert(&mut self, entry: AttachmentEntry) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|candidate| candidate.att_id == entry.att_id)
        {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReferenceInventoryState {
    pub references: HashMap<String, BrowserReference>,
    pub captures: HashMap<String, BrowserCapture>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceStepPlan {
    pub before: Option<BrowserReference>,
    pub after: Option<BrowserReference>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardPastePlan {
    pub slice: SliceJson,
    pub references: Vec<BrowserReferenceStepPlan>,
    pub captures: Vec<BrowserCapture>,
    pub added: Vec<AttachmentEntry>,
    pub activate: Vec<AttachmentInventoryOperation>,
    pub scroll_into_view: bool,
}

/// Random UUID source for the browser-reference ids; defaults to
/// [`uuid_v4_string`] from the diagnostics track module.
pub type UuidSource<'a> = &'a dyn Fn() -> String;

fn normalized_capture_json(capture: &BrowserCapture) -> String {
    parseBrowserCapture(&capture.to_json())
        .map(|parsed| serde_json::to_string(&parsed.to_json()).unwrap_or_default())
        .unwrap_or_default()
}

fn copy_node(
    node: &SliceNode,
    ref_by_id: &HashMap<String, BrowserReference>,
    capture_ids: &mut HashMap<String, String>,
    references: &mut Vec<BrowserReference>,
    uuid: UuidSource<'_>,
) -> SliceNode {
    match node {
        SliceNode::BrowserReference { ref_id, label } => {
            let next_ref_id = format!("br_{}", uuid());
            if let Some(reference) = ref_by_id.get(ref_id) {
                let capture_id = match capture_ids.get(&reference.captureId) {
                    Some(existing) => existing.clone(),
                    None => {
                        let minted = format!("bc_{}", uuid());
                        capture_ids.insert(reference.captureId.clone(), minted.clone());
                        minted
                    }
                };
                let mut next = reference.clone();
                next.id = next_ref_id.clone();
                next.captureId = capture_id;
                references.push(next);
            }
            SliceNode::BrowserReference { ref_id: next_ref_id, label: label.clone() }
        }
        SliceNode::Paragraph { children } => SliceNode::Paragraph {
            children: children
                .iter()
                .map(|child| copy_node(child, ref_by_id, capture_ids, references, uuid))
                .collect(),
        },
        other => other.clone(),
    }
}

/// TS `buildAttachmentClipboardPaste` decision logic: merges the pasted
/// entries into the destination resources, remaps the slice, rebinds browser
/// references/captures and collects the inventory activations. A host applies
/// the plan to its editor (`replaceSelection(slice)` + steps + `upsert`).
pub fn build_attachment_clipboard_paste(
    json: &str,
    resources: &mut dyn AttachmentClipboardResources,
    browser: Option<&BrowserReferenceInventoryState>,
    inventory: Option<&AttachmentInventoryState>,
    reference_name: Option<&dyn Fn(&AttachmentEntry) -> String>,
    uuid: UuidSource<'_>,
) -> Option<ClipboardPastePlan> {
    let payload = parse_composer_clipboard_payload(json)?;
    let current = resources.entries();
    let merged = merge_pasted_entries(&current, &payload.attachments);
    let mut slice = remap_slice_attachments(
        &payload.slice,
        &merged.att_id_remap,
        Some(&merged.entries),
        reference_name,
    );
    let mut captures: Vec<BrowserCapture> = Vec::new();
    let mut references: Vec<BrowserReference> = Vec::new();
    if let Some(browser) = browser {
        let mut capture_ids: HashMap<String, String> = HashMap::new();
        for original in &payload.browser_captures {
            let mut capture = original.clone();
            let mapped_attachment = capture
                .screenshot
                .as_object()
                .and_then(|screenshot| screenshot.get("attachmentId").and_then(Value::as_str))
                .map(|attachment| {
                    merged
                        .att_id_remap
                        .get(attachment)
                        .cloned()
                        .unwrap_or_else(|| attachment.to_string())
                });
            if let Some(mapped) = mapped_attachment {
                if let Some(screenshot) = capture.screenshot.as_object_mut() {
                    screenshot.insert("attachmentId".into(), json!(mapped));
                }
                capture.attachmentId = mapped;
            }
            if let Some(existing) = browser.captures.get(&capture.id) {
                if normalized_capture_json(existing) != normalized_capture_json(&capture) {
                    capture.bindingId = browserCaptureBindingId(&capture);
                    capture.id = format!("bc_{}", uuid());
                }
            }
            capture_ids.insert(original.id.clone(), capture.id.clone());
            captures.push(capture);
        }
        let ref_by_id: HashMap<String, BrowserReference> = payload
            .browser_references
            .iter()
            .map(|reference| (reference.id.clone(), reference.clone()))
            .collect();
        slice = SliceJson {
            content: slice
                .content
                .iter()
                .map(|node| copy_node(node, &ref_by_id, &mut capture_ids, &mut references, uuid))
                .collect(),
            open_start: slice.open_start,
            open_end: slice.open_end,
        };
    }
    let current_ids: HashSet<String> = current.iter().map(|entry| entry.att_id.clone()).collect();
    let added: Vec<AttachmentEntry> = merged
        .entries
        .iter()
        .filter(|entry| !current_ids.contains(&entry.att_id))
        .cloned()
        .collect();
    for entry in &added {
        resources.upsert(entry.clone());
    }
    let mut activate = Vec::new();
    if let Some(inventory) = inventory {
        let referenced = slice_attachment_att_ids(&slice);
        let mut index = inventory.ordered_ids.len();
        for att_id in referenced {
            if inventory.active_ids.contains(&att_id) {
                continue;
            }
            // `activateAttachmentStep(state, attId, index)`
            activate.push(AttachmentInventoryOperation::Activate { att_id, index });
            index += 1;
        }
    }
    Some(ClipboardPastePlan {
        slice,
        references: references
            .into_iter()
            .map(|reference| BrowserReferenceStepPlan { before: None, after: Some(reference) })
            .collect(),
        captures,
        added,
        activate,
        scroll_into_view: true,
    })
}

pub fn slice_attachment_att_ids(slice: &SliceJson) -> Vec<String> {
    let mut att_ids: Vec<String> = Vec::new();
    slice.descendants(&mut |node| {
        let SliceNode::Attachment { att_id, .. } = node else {
            return true;
        };
        if !att_ids.contains(att_id) {
            att_ids.push(att_id.clone());
        }
        false
    });
    att_ids
}

pub fn slice_has_quote_node(slice: &SliceJson) -> bool {
    let mut found = false;
    slice.descendants(&mut |node| {
        if found {
            return false;
        }
        if matches!(node, SliceNode::Quote { .. }) {
            found = true;
            return false;
        }
        true
    });
    found
}

// ---------------------------------------------------------------------------
// Copy
// ---------------------------------------------------------------------------

/// `serializeClipboardSlice` from `model/clipboard.ts` over the slice model.
pub fn serialize_clipboard_slice(
    slice: &SliceJson,
    browser_text: Option<&dyn Fn(&str, &str) -> String>,
) -> String {
    fn serialize_inline(node: &SliceNode, browser_text: Option<&dyn Fn(&str, &str) -> String>) -> String {
        match node {
            SliceNode::Text(text) => text.clone(),
            SliceNode::Mention { kind, name, path, raw_dest } => {
                serialize_mention(kind, name, path, raw_dest.as_deref())
            }
            SliceNode::Attachment { name, comment, .. } => match comment {
                Some(comment) if !comment.is_empty() => format!("{name}\n{comment}"),
                _ => name.clone(),
            },
            SliceNode::Quote { text, comment, source } => quote_wire_text(text, comment, source),
            SliceNode::PastedText { text } => text.clone(),
            SliceNode::Link { href, label, .. } => serialize_link(href, label),
            SliceNode::BrowserReference { ref_id, label } => match browser_text {
                Some(callback) => callback(ref_id, label),
                None => label.clone(),
            },
            // `Node.textBetween(0, content.size, '')` fallback.
            SliceNode::Paragraph { .. } => {
                let single = SliceJson { content: vec![node.clone()], open_start: 0.0, open_end: 0.0 };
                single.text_between()
            }
            SliceNode::Unknown => String::new(),
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for node in &slice.content {
        if node.is_inline_atom() {
            lines.push(serialize_inline(node, browser_text));
            continue;
        }
        let SliceNode::Paragraph { children } = node else {
            // `node.forEach` over a non-block node visits nothing.
            lines.push(String::new());
            continue;
        };
        let mut line = String::new();
        let mut pending_break = false;
        for child in children {
            if let SliceNode::Quote { text, comment, source } = child {
                let degrade = quote_wire_text(text, comment, source);
                line = if line.is_empty() {
                    degrade
                } else {
                    let trimmed = line.trim_end_matches(' ').to_string();
                    format!("{trimmed}\n\n{degrade}")
                };
                pending_break = true;
                continue;
            }
            let mut text = serialize_inline(child, browser_text);
            if pending_break {
                if let Some(stripped) = text.strip_prefix(' ') {
                    text = stripped.to_string();
                }
                line.push_str("\n\n");
                pending_break = false;
            }
            line.push_str(&text);
        }
        lines.push(line);
    }
    lines.join("\n")
}

pub fn build_composer_clipboard_copy(
    slice: &SliceJson,
    lookup_entry: &dyn Fn(&str) -> Option<AttachmentEntry>,
    browser: Option<&BrowserReferenceInventoryState>,
) -> Option<ComposerClipboardCopy> {
    let mut att_ids: Vec<String> = Vec::new();
    for id in slice_attachment_att_ids(slice) {
        if !att_ids.contains(&id) {
            att_ids.push(id);
        }
    }
    let mut ref_ids: Vec<String> = Vec::new();
    slice.descendants(&mut |node| {
        if let SliceNode::BrowserReference { ref_id, .. } = node {
            if !ref_ids.contains(ref_id) {
                ref_ids.push(ref_id.clone());
            }
        }
        true
    });
    if slice.content.is_empty() {
        return None;
    }
    let browser_references: Vec<BrowserReference> = ref_ids
        .iter()
        .filter_map(|id| browser.and_then(|inventory| inventory.references.get(id)).cloned())
        .collect();
    let mut capture_ids: Vec<String> = Vec::new();
    for reference in &browser_references {
        if !capture_ids.contains(&reference.captureId) {
            capture_ids.push(reference.captureId.clone());
        }
    }
    let browser_captures: Vec<BrowserCapture> = capture_ids
        .iter()
        .filter_map(|id| browser.and_then(|inventory| inventory.captures.get(id)).cloned())
        .collect();
    for capture in &browser_captures {
        if let Some(screenshot) = capture.screenshot.as_object() {
            if let Some(attachment) = screenshot.get("attachmentId").and_then(Value::as_str) {
                if !att_ids.iter().any(|existing| existing == attachment) {
                    att_ids.push(attachment.to_string());
                }
            }
        }
    }
    let attachments: Vec<Value> = att_ids
        .iter()
        .filter_map(|att_id| lookup_entry(att_id))
        .map(|entry| serializable_attachment_entry(&entry).to_json())
        .collect();
    let payload = ComposerClipboardPayload {
        v: json!(1),
        slice: slice.to_json(),
        attachments,
        browserReferences: browser_references.iter().map(BrowserReference::to_json).collect(),
        browserCaptures: browser_captures.iter().map(BrowserCapture::to_json).collect(),
    };
    let plain = serialize_clipboard_slice(
        slice,
        Some(&|id: &str, label: &str| {
            let reference = browser.and_then(|inventory| inventory.references.get(id));
            let capture = reference.and_then(|reference| {
                browser.and_then(|inventory| inventory.captures.get(&reference.captureId))
            });
            [
                Some(label).filter(|text| !text.is_empty()),
                capture
                    .and_then(|capture| capture.page.get("url").and_then(Value::as_str))
                    .filter(|text| !text.is_empty()),
                reference
                    .map(|reference| reference.comment.as_str())
                    .filter(|text| !text.is_empty()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
        }),
    );
    Some(ComposerClipboardCopy {
        plain,
        flavor: serde_json::to_string(&payload.to_json()).unwrap_or_default(),
    })
}

// ---------------------------------------------------------------------------
// Flavor vault
// ---------------------------------------------------------------------------

const MAX_STASHED_FLAVORS: usize = 50;

thread_local! {
    static FLAVOR_VAULT: RefCell<VecDeque<(String, String)>> = RefCell::new(VecDeque::new());
}

pub fn stash_composer_flavor(flavor: &str) -> String {
    let nonce = format!("{}{}", new_att_id(), new_att_id());
    FLAVOR_VAULT.with(|vault| {
        let mut vault = vault.borrow_mut();
        vault.push_back((nonce.clone(), flavor.to_string()));
        while vault.len() > MAX_STASHED_FLAVORS {
            vault.pop_front();
        }
    });
    json!({ "v": 2, "ref": nonce }).to_string()
}

pub fn resolve_composer_clipboard_mime(content: &str) -> Option<String> {
    if utf16_len(content) > MAX_FLAVOR_JSON_LENGTH {
        return Some(content.to_string());
    }
    if let Ok(raw) = serde_json::from_str::<Value>(content) {
        if let Some(envelope) = raw.as_object() {
            if envelope.get("v").and_then(Value::as_f64) == Some(2.0) {
                if let Some(reference) = envelope.get("ref").and_then(Value::as_str) {
                    return FLAVOR_VAULT.with(|vault| {
                        vault
                            .borrow()
                            .iter()
                            .find(|(key, _)| key == reference)
                            .map(|(_, flavor)| flavor.clone())
                    });
                }
            }
        }
    }
    Some(content.to_string())
}

pub fn clear_composer_flavor_vault() {
    FLAVOR_VAULT.with(|vault| vault.borrow_mut().clear());
}

// ---------------------------------------------------------------------------
// Message copy
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageCopyTarget {
    pub kind: String,
    pub name: Option<String>,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub size: Option<f64>,
    pub media_type: Option<String>,
    pub media_ordinal: Option<i64>,
}

pub fn message_copy_entry_for(
    attrs: &SliceNode,
    target: Option<&MessageCopyTarget>,
) -> AttachmentEntry {
    let (att_id, attrs_name, attrs_kind) = match attrs {
        SliceNode::Attachment { att_id, name, kind, .. } => (att_id.clone(), name.clone(), kind.clone()),
        _ => (String::new(), String::new(), String::new()),
    };
    let unsendable =
        target.is_none() || target.and_then(|target| target.file_id.as_deref()).is_none();
    // `target?.fileId ? ... : blob:attId` is truthiness on the file id.
    let key = match target.and_then(|target| target.file_id.as_deref()) {
        Some(file_id) if !file_id.is_empty() => {
            match target.and_then(|target| target.session_id.as_deref()) {
                Some(session_id) => format!("blob:{session_id}:{file_id}"),
                None => format!("blob:{file_id}"),
            }
        }
        _ => format!("blob:{att_id}"),
    };
    let kind = match target.map(|target| target.kind.as_str()) {
        Some("image") => AttachmentKind::Image,
        Some("video") => AttachmentKind::Video,
        _ => AttachmentKind::parse(&attrs_kind).unwrap_or(AttachmentKind::File),
    };
    let mut entry = AttachmentEntry::new(
        &att_id,
        &key,
        kind,
        target.and_then(|target| target.name.as_deref()).unwrap_or(&attrs_name),
    );
    entry.size = target.and_then(|target| target.size);
    entry.media_type = target.and_then(|target| target.media_type.clone());
    entry.media_ordinal = target.and_then(|target| target.media_ordinal);
    entry.ref_count = 0.0;
    entry.uploading = false;
    entry.file_id = target.and_then(|target| target.file_id.clone());
    entry.session_id = target.and_then(|target| target.session_id.clone());
    entry.error = if unsendable {
        Some("upload-interrupted".to_string())
    } else {
        None
    };
    entry
}

/// TS `attachmentTargetFor(attId, attachments)` over the message targets.
pub fn message_copy_target_for<'a>(
    att_id: &str,
    attachments: Option<&'a [MessageCopyTarget]>,
) -> Option<&'a MessageCopyTarget> {
    let attachments = attachments?;
    let items: Vec<AttachmentTargetItem> = attachments
        .iter()
        .map(|target| AttachmentTargetItem {
            kind: target.kind.clone(),
            url: String::new(),
            file_id: target.file_id.clone(),
            media_type: target.media_type.clone(),
            size: target.size.and_then(serde_json::Number::from_f64),
            session_id: target.session_id.clone(),
        })
        .collect();
    let found = attachment_target_for(att_id, Some(&items), None)?;
    let index = items.iter().position(|item| std::ptr::eq(item, found))?;
    attachments.get(index)
}

fn doc_inline_to_slice_node(node: &ComposerDocNode) -> SliceNode {
    match node {
        ComposerDocNode::Text(text) => SliceNode::Text(text.clone()),
        ComposerDocNode::Mention { attrs, raw_dest } => SliceNode::Mention {
            kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
            name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            path: attrs.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
            raw_dest: raw_dest.clone(),
        },
        ComposerDocNode::Attachment(attrs) => SliceNode::from_attrs("attachment", attrs),
        ComposerDocNode::Quote(attrs) => SliceNode::from_attrs("quote", attrs),
        ComposerDocNode::BrowserReference(attrs) => SliceNode::from_attrs("browser_reference", attrs),
        ComposerDocNode::PastedText(attrs) => SliceNode::from_attrs("pasted_text", attrs),
        ComposerDocNode::Link(attrs) => SliceNode::from_attrs("link", attrs),
        ComposerDocNode::Doc { .. } | ComposerDocNode::Paragraph { .. } => SliceNode::Unknown,
    }
}

/// `attachmentKindFor` for `textToDoc`: the kind each resolvable attId gets
/// from `attachmentTargetFor(attId, attachments)?.kind`.
fn attachment_kind_source(
    attachments: Option<&[MessageCopyTarget]>,
) -> HashMap<String, String> {
    let Some(attachments) = attachments else {
        return HashMap::new();
    };
    let mut kinds = HashMap::new();
    for index in 0..attachments.len() {
        for att_id in [(index + 1).to_string(), format!("m{}", index + 1)] {
            if let Some(target) = message_copy_target_for(&att_id, Some(attachments)) {
                kinds.insert(att_id, target.kind.clone());
            }
        }
    }
    kinds
}

struct KindHintingCodecHost {
    attachment_kinds: HashMap<String, String>,
}

impl InlineCodecHost for KindHintingCodecHost {
    fn split_inline_segments(&self, line: &str) -> Vec<DocInlineSegment> {
        split_inline_segments(line, Some(&self.attachment_kinds))
            .into_iter()
            .map(|segment| match segment {
                LinksSegment::Mention { attrs, raw_dest } => DocInlineSegment::Mention { attrs, raw_dest },
                LinksSegment::Attachment { attrs, .. } => DocInlineSegment::Attachment(attrs),
                LinksSegment::Quote { attrs, .. } => DocInlineSegment::Quote(attrs),
                LinksSegment::BrowserReference { attrs, .. } => DocInlineSegment::BrowserReference(attrs),
                LinksSegment::PastedText { attrs, .. } => DocInlineSegment::PastedText(attrs),
                // The TS node keeps the whole `LinkAttrs`, including `customLabel`.
                LinksSegment::Link { attrs, .. } => {
                    let mut value = serde_json::Map::new();
                    value.insert("href".into(), json!(attrs.href));
                    value.insert("label".into(), json!(attrs.label));
                    value.insert("kind".into(), json!(attrs.kind));
                    if let Some(custom) = attrs.custom_label {
                        value.insert("customLabel".into(), json!(custom));
                    }
                    DocInlineSegment::Link(Value::Object(value))
                }
                LinksSegment::Text(value) => DocInlineSegment::Text(value),
            })
            .collect()
    }

    fn mention_action_path(&self, raw_dest: &str) -> String {
        mention_action_path(raw_dest)
    }
}

pub fn build_message_copy_flavor(
    text: &str,
    attachments: Option<&[MessageCopyTarget]>,
) -> Option<String> {
    let links: Vec<SliceNode> = parse_attachment_links(text)
        .into_iter()
        .map(|link| SliceNode::from_attrs("attachment", &link.attrs))
        .collect();
    let has_quote_blocks = split_quote_blocks(text)
        .iter()
        .any(|block| matches!(block, ComposerTextBlock::Quote { .. }));
    if links.is_empty() && !has_quote_blocks {
        return None;
    }
    let doc = text_to_doc_with(
        &revive_quote_block_links(text),
        &TextToDocOptions { revive_mentions: true },
        &KindHintingCodecHost { attachment_kinds: attachment_kind_source(attachments) },
    );
    let entries: Vec<AttachmentEntry> = links
        .iter()
        .map(|link| {
            let att_id = match link {
                SliceNode::Attachment { att_id, .. } => att_id.as_str(),
                _ => "",
            };
            message_copy_entry_for(link, message_copy_target_for(att_id, attachments))
        })
        .collect();
    let slice = SliceJson {
        content: match &doc {
            ComposerDocNode::Doc { content } => content
                .iter()
                .filter_map(|node| match node {
                    ComposerDocNode::Paragraph { content } => {
                        let children: Vec<SliceNode> =
                            content.iter().map(doc_inline_to_slice_node).collect();
                        Some(SliceNode::Paragraph { children: fragment_from_array(children) })
                    }
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        open_start: 0.0,
        open_end: 0.0,
    };
    let slice = SliceJson::max_open(slice.content);
    // `Slice.maxOpen(doc.content).toJSON() ?? {}`
    let slice_json = match slice.to_json() {
        Value::Null => json!({}),
        value => value,
    };
    let payload = ComposerClipboardPayload {
        v: json!(1),
        slice: slice_json,
        attachments: entries.iter().map(AttachmentEntry::to_json).collect(),
        browserReferences: Vec::new(),
        browserCaptures: Vec::new(),
    };
    Some(payload.to_json().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> AttachmentEntry {
        AttachmentEntry::new(id, &format!("blob:{id}"), AttachmentKind::File, id)
    }

    fn media_entry(id: &str, kind: AttachmentKind, ordinal: Option<i64>) -> AttachmentEntry {
        let mut entry = AttachmentEntry::new(id, &format!("blob:{id}"), kind, id);
        entry.media_ordinal = ordinal;
        entry
    }

    fn attachment_node(att_id: &str, name: &str) -> SliceNode {
        SliceNode::Attachment {
            att_id: att_id.to_string(),
            name: name.to_string(),
            kind: "file".to_string(),
            comment: None,
        }
    }

    fn slice_of(nodes: Vec<SliceNode>) -> SliceJson {
        SliceJson { content: nodes, open_start: 1.0, open_end: 1.0 }
    }

    #[core::prelude::v1::test]
    fn merges_pasted_entries_by_key_and_att_id() {
        let existing = entry("existing");
        let mut pasted_same = entry("other");
        pasted_same.key = existing.key.clone();
        let merged = merge_pasted_entries(&[existing.clone()], &[pasted_same]);
        assert_eq!(merged.entries, vec![existing.clone()]);
        assert_eq!(merged.att_id_remap.get("other"), Some(&"existing".to_string()));

        // Same attId + same key: nothing to do.
        let merged = merge_pasted_entries(&[existing.clone()], &[existing.clone()]);
        assert_eq!(merged.entries.len(), 1);
        assert!(merged.att_id_remap.is_empty());

        // Same attId, different key: a fresh id is minted and the pasted entry kept.
        let mut collision = entry("existing");
        collision.key = "file:///w/other.ts".to_string();
        let merged = merge_pasted_entries(&[existing.clone()], &[collision]);
        assert_eq!(merged.entries.len(), 2);
        assert_eq!(merged.entries[1].att_id.len(), 8);
        assert_eq!(
            merged.att_id_remap.get("existing"),
            Some(&merged.entries[1].att_id)
        );

        // Same attId + same key always folds, even when the pasted size differs.
        let mut sized = entry("existing");
        sized.key = existing.key.clone();
        sized.size = Some(10.0);
        let mut current_sized = existing.clone();
        current_sized.size = Some(5.0);
        let merged = merge_pasted_entries(&[current_sized], &[sized]);
        assert_eq!(merged.entries.len(), 1);
        assert_eq!(merged.entries[0].size, Some(5.0));
        assert!(merged.att_id_remap.is_empty());

        // Same key with a different attId and a size difference adopts the pasted entry.
        let mut newer = entry("newer");
        newer.key = existing.key.clone();
        newer.size = Some(10.0);
        let mut base_sized = existing.clone();
        base_sized.size = Some(5.0);
        let merged = merge_pasted_entries(&[base_sized], &[newer]);
        assert_eq!(merged.entries.len(), 2);
        assert_eq!(merged.entries[1].size, Some(10.0));
        assert!(merged.att_id_remap.is_empty());
    }

    #[core::prelude::v1::test]
    fn media_adoptions_get_fresh_ordinals() {
        let current = vec![media_entry("a", AttachmentKind::Image, Some(1))];
        let pasted = vec![media_entry("b", AttachmentKind::Image, Some(1))];
        let merged = merge_pasted_entries(&current, &pasted);
        assert_eq!(merged.entries.len(), 2);
        assert_eq!(merged.entries[1].media_ordinal, Some(2));
    }

    #[core::prelude::v1::test]
    fn parses_payload_with_validation() {
        assert!(parse_composer_clipboard_payload("not json").is_none());
        assert!(parse_composer_clipboard_payload(&json!({ "v": 2, "slice": {} }).to_string()).is_none());
        assert!(parse_composer_clipboard_payload(&json!({ "v": 1 }).to_string()).is_none());
        assert!(parse_composer_clipboard_payload("null").is_none());
        assert!(parse_composer_clipboard_payload(
            &json!({ "v": 1, "slice": { "content": [{ "type": "nope" }] } }).to_string()
        )
        .is_none());
        assert!(parse_composer_clipboard_payload(
            &json!({ "v": 1, "slice": { "content": [{ "type": "text", "text": "" }] } }).to_string()
        )
        .is_none());
        assert!(parse_composer_clipboard_payload(
            &json!({ "v": 1, "slice": {}, "browserReferences": "x" }).to_string()
        )
        .is_none());
        assert!(parse_composer_clipboard_payload(
            &json!({ "v": 1, "slice": {}, "browserCaptures": [{ "version": 1 }] }).to_string()
        )
        .is_none());
        let oversized = format!("{}{}", json!({ "v": 1, "slice": {} }), " ".repeat(1024 * 1024));
        assert!(parse_composer_clipboard_payload(&oversized).is_none());

        let payload = json!({
            "v": 1,
            "slice": { "content": [
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "x " },
                    { "type": "attachment", "attrs": { "attId": "abc12345", "name": "a.ts", "kind": "file" } }
                ] }
            ], "openStart": 1, "openEnd": 1 },
            "attachments": [
                { "attId": "abc12345", "key": "blob:abc12345", "kind": "file", "name": "a.ts", "refCount": 7 },
                { "attId": "bad)id", "key": "k", "kind": "file", "name": "n" },
                "garbage"
            ]
        });
        let parsed = parse_composer_clipboard_payload(&payload.to_string()).unwrap();
        assert_eq!(parsed.slice.open_start, 1.0);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].ref_count, 0.0);
        assert_eq!(slice_attachment_att_ids(&parsed.slice), vec!["abc12345".to_string()]);
        assert!(!slice_has_quote_node(&parsed.slice));

        // Missing attachments default to [].
        let empty = parse_composer_clipboard_payload(&json!({ "v": 1, "slice": {} }).to_string()).unwrap();
        assert!(empty.attachments.is_empty());
        assert!(empty.slice.content.is_empty());
    }

    #[core::prelude::v1::test]
    fn slice_json_matches_prosemirror() {
        let slice = SliceJson::from_json(&json!({
            "content": [
                { "type": "paragraph", "content": [
                    { "type": "quote", "attrs": { "text": "hi", "comment": "", "source": "" } },
                    { "type": "attachment", "attrs": { "attId": "a1", "name": "n", "kind": "image" } }
                ] }
            ]
        }))
        .unwrap();
        assert!(slice_has_quote_node(&slice));
        assert_eq!(slice_attachment_att_ids(&slice), vec!["a1".to_string()]);
        assert!(SliceJson::from_json(&json!({ "content": [{ "type": "text" }] })).is_none());
        assert!(SliceJson::from_json(
            &json!({ "content": [{ "type": "paragraph", "content": [{ "type": "mention", "attrs": {} }] }] })
        )
        .is_none());
        assert!(SliceJson::from_json(&json!({ "openStart": "x" })).is_none());
        assert!(SliceJson::from_json(&json!({ "content": [{ "type": "text", "text": "x", "marks": [{}] }] })).is_none());
        // A falsy JSON value is Slice.empty.
        assert_eq!(SliceJson::from_json(&Value::Null).unwrap(), SliceJson::default());
        // An empty slice serializes to null.
        assert_eq!(SliceJson::default().to_json(), Value::Null);
        // Adjacent text nodes join.
        let joined = SliceJson::from_json(&json!({ "content": [
            { "type": "text", "text": "a" }, { "type": "text", "text": "b" }
        ] }))
        .unwrap();
        assert_eq!(joined.content, vec![SliceNode::Text("ab".to_string())]);
        assert_eq!(joined.to_json(), json!({ "content": [{ "type": "text", "text": "ab" }] }));
        // maxOpen only opens around non-leaf ends.
        assert_eq!(SliceJson::max_open(vec![SliceNode::Paragraph { children: vec![] }]).open_start, 1.0);
        assert_eq!(SliceJson::max_open(vec![SliceNode::Text("x".into())]).open_start, 0.0);
        assert_eq!(SliceJson::max_open(vec![]), SliceJson { content: vec![], open_start: 0.0, open_end: 0.0 });
        // textBetween: inline atoms use leafText, and a top-level atom is its own leaf.
        let text = SliceJson::from_json(&json!({ "content": [
            { "type": "paragraph", "content": [
                { "type": "text", "text": "hi" },
                { "type": "attachment", "attrs": { "attId": "a1", "name": "n", "kind": "file" } }
            ] }
        ] }))
        .unwrap();
        assert_eq!(text.text_between(), "hi[n](kimi-code-composer://attachments/a1)");
        let top_level = SliceJson::from_json(&json!({ "content": [
            { "type": "attachment", "attrs": { "attId": "a1", "name": "n", "kind": "file" } }
        ] }))
        .unwrap();
        assert_eq!(top_level.text_between(), "[n](kimi-code-composer://attachments/a1)");
    }

    #[core::prelude::v1::test]
    fn remaps_attachment_ids_and_names() {
        let mut resource = media_entry("newid000", AttachmentKind::Image, Some(3));
        resource.name = "first.png".to_string();
        let slice = slice_of(vec![SliceNode::Paragraph {
            children: vec![
                SliceNode::Text("x ".into()),
                attachment_node("abc12345", "Image 1"),
                attachment_node("keep", "untouched"),
            ],
        }]);
        assert_eq!(remap_slice_attachments(&slice, &BTreeMap::new(), None, None), slice);
        let remap: BTreeMap<String, String> = [("abc12345".to_string(), "newid000".to_string())].into();
        let remapped = remap_slice_attachments(&slice, &remap, Some(&[resource.clone()]), None);
        let SliceNode::Paragraph { children } = &remapped.content[0] else {
            panic!("unexpected");
        };
        assert!(matches!(&children[1], SliceNode::Attachment { att_id, name, .. } if att_id.as_str() == "newid000" && name.as_str() == "Image 3"));
        assert!(matches!(&children[2], SliceNode::Attachment { att_id, name, .. } if att_id.as_str() == "keep" && name.as_str() == "untouched"));
        assert_eq!(remapped.open_start, slice.open_start);
        assert_eq!(remapped.open_end, slice.open_end);

        let custom = |entry: &AttachmentEntry| format!("图片 {}", entry.media_ordinal.unwrap_or(0));
        let remapped = remap_slice_attachments(&slice, &remap, Some(&[resource]), Some(&custom));
        let SliceNode::Paragraph { children } = &remapped.content[0] else {
            panic!("unexpected");
        };
        assert!(matches!(&children[1], SliceNode::Attachment { name, .. } if name.as_str() == "图片 3"));
    }

    #[core::prelude::v1::test]
    fn fallback_reference_names_follow_the_ts_regex() {
        let video = media_entry("m", AttachmentKind::Video, Some(2));
        assert_eq!(fallback_reference_name(&video, "clip.mp4"), "clip.mp4");
        assert_eq!(fallback_reference_name(&video, "Image 10"), "Image 2");
        // Greedy `(.*)` keeps every whitespace but the last one.
        assert_eq!(fallback_reference_name(&video, "Image  4"), "Image  2");
        // `.*` cannot cross a line terminator.
        assert_eq!(fallback_reference_name(&video, "a\nb 4"), "a\nb 4");
        // A leading zero is not `[1-9]\d*`.
        assert_eq!(fallback_reference_name(&video, "Image 04"), "Image 04");
        // Non-media entries keep the name.
        let file = entry("f");
        assert_eq!(fallback_reference_name(&file, "Image 4"), "Image 4");
    }

    #[core::prelude::v1::test]
    fn clipboard_copy_builds_flavor_and_plain_text() {
        let slice = slice_of(vec![SliceNode::Paragraph {
            children: vec![
                SliceNode::Text("看 ".into()),
                attachment_node("abc12345", "a.ts"),
                SliceNode::Text(" 吧".into()),
            ],
        }]);
        let mut resource = entry("abc12345");
        resource.path = Some("/w/a.ts".to_string());
        let lookup = |att_id: &str| if att_id == "abc12345" { Some(resource.clone()) } else { None };
        let copy = build_composer_clipboard_copy(&slice, &lookup, None).unwrap();
        assert_eq!(copy.plain, "看 a.ts 吧");
        let parsed = parse_composer_clipboard_payload(&copy.flavor).unwrap();
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].path.as_deref(), Some("/w/a.ts"));
        assert_eq!(parsed.slice.content, slice.content);

        assert!(build_composer_clipboard_copy(&slice_of(vec![]), &lookup, None).is_none());

        let quote_only = slice_of(vec![SliceNode::Paragraph {
            children: vec![
                SliceNode::Quote { text: "多行\n引用".into(), comment: String::new(), source: String::new() },
                SliceNode::Text(" 吧".into()),
            ],
        }]);
        let no_entry = |_: &str| None;
        let copy = build_composer_clipboard_copy(&quote_only, &no_entry, None).unwrap();
        assert_eq!(copy.plain, "> 多行\n> 引用\n\n吧");
    }

    #[core::prelude::v1::test]
    fn paste_merges_entries_and_remaps_the_slice() {
        let slice = SliceJson {
            content: vec![SliceNode::Paragraph {
                children: vec![attachment_node("other000", "a.ts")],
            }],
            open_start: 1.0,
            open_end: 1.0,
        };
        let mut existing = entry("existing");
        existing.key = "file:///w/a.ts".to_string();
        let json = json!({
            "v": 1,
            "slice": slice.to_json(),
            "attachments": [{
                "attId": "other000",
                "key": "file:///w/a.ts",
                "kind": "file",
                "name": "a.ts"
            }]
        })
        .to_string();
        let mut resources = ClipboardPasteResources { entries: vec![existing.clone()] };
        let plan = build_attachment_clipboard_paste(&json, &mut resources, None, None, None, &uuid_v4_string).unwrap();
        assert!(plan.added.is_empty());
        assert_eq!(resources.entries, vec![existing.clone()]);
        let SliceNode::Paragraph { children } = &plan.slice.content[0] else {
            panic!("unexpected");
        };
        assert!(matches!(&children[0], SliceNode::Attachment { att_id, .. } if att_id.as_str() == "existing"));
        assert!(plan.references.is_empty());
        assert!(plan.captures.is_empty());
        assert!(plan.activate.is_empty());
        assert!(plan.scroll_into_view);

        assert!(build_attachment_clipboard_paste("junk", &mut resources, None, None, None, &uuid_v4_string).is_none());
    }

    #[core::prelude::v1::test]
    fn paste_activates_new_attachments_in_inventory() {
        let slice = SliceJson {
            content: vec![SliceNode::Paragraph { children: vec![attachment_node("abc12345", "a.ts")] }],
            open_start: 1.0,
            open_end: 1.0,
        };
        let json = json!({
            "v": 1,
            "slice": slice.to_json(),
            "attachments": [{ "attId": "abc12345", "key": "blob:abc12345", "kind": "file", "name": "a.ts" }]
        })
        .to_string();
        let mut resources = ClipboardPasteResources::default();
        let inventory = AttachmentInventoryState {
            ordered_ids: vec!["x".to_string()],
            active_ids: ["x".to_string()].into_iter().collect(),
            ref_counts: BTreeMap::new(),
            resource_revision: 0,
        };
        let plan = build_attachment_clipboard_paste(&json, &mut resources, None, Some(&inventory), None, &uuid_v4_string).unwrap();
        assert_eq!(plan.added.len(), 1);
        assert_eq!(resources.entries.len(), 1);
        assert_eq!(plan.activate, vec![AttachmentInventoryOperation::Activate { att_id: "abc12345".to_string(), index: 1 }]);
    }

    #[core::prelude::v1::test]
    fn paste_rebinds_colliding_captures_and_references() {
        let counter = std::cell::Cell::new(0u32);
        let uuid = || {
            counter.set(counter.get() + 1);
            format!("00000000-0000-4000-8000-{:012}", counter.get())
        };
        let capture_json = json!({
            "version": 1, "id": "c1", "ordinal": 1, "label": "Shot",
            "capturedAt": "2024-02-29T12:34:56.789Z",
            "page": { "url": "https://example.test/", "title": "Example" },
            "target": { "kind": "region", "bounds": { "x": 0, "y": 0, "width": 5, "height": 5 } },
            "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1 }
        });
        let capture = parseBrowserCapture(&capture_json).unwrap();
        let mut different = capture_json.clone();
        different["label"] = json!("Other");
        let browser = BrowserReferenceInventoryState {
            references: HashMap::new(),
            captures: HashMap::from([("c1".to_string(), parseBrowserCapture(&different).unwrap())]),
        };
        let slice = SliceJson {
            content: vec![SliceNode::Paragraph {
                children: vec![SliceNode::BrowserReference { ref_id: "r1".into(), label: "Page".into() }],
            }],
            open_start: 1.0,
            open_end: 1.0,
        };
        let json = json!({
            "v": 1,
            "slice": slice.to_json(),
            "browserReferences": [{ "id": "r1", "captureId": "c1" }],
            "browserCaptures": [capture.to_json()]
        })
        .to_string();
        let mut resources = ClipboardPasteResources::default();
        let plan = build_attachment_clipboard_paste(&json, &mut resources, Some(&browser), None, None, &uuid).unwrap();
        assert_eq!(plan.captures.len(), 1);
        assert_eq!(plan.captures[0].id, "bc_00000000-0000-4000-8000-000000000001");
        assert_eq!(plan.captures[0].bindingId, "c1");
        let SliceNode::Paragraph { children } = &plan.slice.content[0] else {
            panic!("unexpected");
        };
        assert!(matches!(&children[0], SliceNode::BrowserReference { ref_id, .. } if ref_id.as_str() == "br_00000000-0000-4000-8000-000000000002"));
        assert_eq!(plan.references.len(), 1);
        let reference = plan.references[0].after.as_ref().unwrap();
        assert_eq!(reference.id, "br_00000000-0000-4000-8000-000000000002");
        assert_eq!(reference.captureId, "bc_00000000-0000-4000-8000-000000000001");

        // An unchanged existing capture keeps its id and gets no step.
        let browser = BrowserReferenceInventoryState {
            references: HashMap::new(),
            captures: HashMap::from([("c1".to_string(), parseBrowserCapture(&capture_json).unwrap())]),
        };
        let plan = build_attachment_clipboard_paste(&json, &mut ClipboardPasteResources::default(), Some(&browser), None, None, &uuid).unwrap();
        assert_eq!(plan.captures[0].id, "c1");
    }

    #[core::prelude::v1::test]
    fn flavor_vault_round_trips_and_bounds() {
        clear_composer_flavor_vault();
        let first = stash_composer_flavor("flavor-0");
        assert!(first.contains("\"v\":2"));
        assert_eq!(resolve_composer_clipboard_mime(&first).as_deref(), Some("flavor-0"));
        // Non-destructive: the same envelope resolves again.
        assert_eq!(resolve_composer_clipboard_mime(&first).as_deref(), Some("flavor-0"));
        let mut latest = first.clone();
        for i in 1..=51 {
            latest = stash_composer_flavor(&format!("flavor-{i}"));
        }
        assert_eq!(resolve_composer_clipboard_mime(&first), None);
        assert_eq!(resolve_composer_clipboard_mime(&latest).as_deref(), Some("flavor-51"));
        assert_eq!(
            resolve_composer_clipboard_mime(&json!({ "v": 2, "ref": "nosuchref0000000" }).to_string()),
            None
        );
        let v1 = json!({ "v": 1, "slice": {} }).to_string();
        assert_eq!(resolve_composer_clipboard_mime(&v1).as_deref(), Some(v1.as_str()));
        assert_eq!(resolve_composer_clipboard_mime("not json at all").as_deref(), Some("not json at all"));
        let no_ref = json!({ "v": 2 }).to_string();
        assert_eq!(resolve_composer_clipboard_mime(&no_ref).as_deref(), Some(no_ref.as_str()));
        let oversized = format!("{}{}", json!({ "v": 2, "ref": "nosuchref0000000" }), " ".repeat(1024 * 1024));
        assert_eq!(resolve_composer_clipboard_mime(&oversized).as_deref(), Some(oversized.as_str()));
        clear_composer_flavor_vault();
        assert_eq!(resolve_composer_clipboard_mime(&first), None);
    }

    #[core::prelude::v1::test]
    fn message_copy_entries_carry_target_metadata() {
        let attrs = attachment_node("1", "raw.bin");
        let interrupted = message_copy_entry_for(
            &attrs,
            Some(&MessageCopyTarget { kind: "file".into(), size: Some(10.0), ..Default::default() }),
        );
        assert_eq!(interrupted.key, "blob:1");
        assert_eq!(interrupted.error.as_deref(), Some("upload-interrupted"));
        assert!(!interrupted.uploading);
        let healthy = message_copy_entry_for(
            &attrs,
            Some(&MessageCopyTarget {
                kind: "file".into(),
                file_id: Some("f_a".into()),
                size: Some(10.0),
                media_type: Some("text/plain".into()),
                ..Default::default()
            }),
        );
        assert_eq!(healthy.key, "blob:f_a");
        assert_eq!(healthy.error, None);
        assert_eq!(healthy.size, Some(10.0));
        let session = message_copy_entry_for(
            &attrs,
            Some(&MessageCopyTarget {
                kind: "image".into(),
                file_id: Some("f_a".into()),
                session_id: Some("s_1".into()),
                ..Default::default()
            }),
        );
        assert_eq!(session.key, "blob:s_1:f_a");
        assert_eq!(session.session_id.as_deref(), Some("s_1"));
        assert_eq!(session.kind, AttachmentKind::Image);
        let generated = message_copy_entry_for(
            &attachment_node("m2", "Image 2"),
            Some(&MessageCopyTarget {
                kind: "image".into(),
                name: Some("kimi-with-icon.png".into()),
                file_id: Some("f_a".into()),
                session_id: Some("s_1".into()),
                media_ordinal: Some(2),
                ..Default::default()
            }),
        );
        assert_eq!(generated.name, "kimi-with-icon.png");
        assert_eq!(generated.media_ordinal, Some(2));

        // Same fileId from two sessions stays two entries on paste.
        let from_a = message_copy_entry_for(
            &attrs,
            Some(&MessageCopyTarget { kind: "image".into(), file_id: Some("f_a".into()), session_id: Some("s_1".into()), ..Default::default() }),
        );
        let from_b = message_copy_entry_for(
            &attachment_node("2", "raw.bin"),
            Some(&MessageCopyTarget { kind: "image".into(), file_id: Some("f_a".into()), session_id: Some("s_2".into()), ..Default::default() }),
        );
        let merged = merge_pasted_entries(&[from_a], &[from_b]);
        assert_eq!(merged.entries.len(), 2);
        assert!(merged.att_id_remap.is_empty());
    }

    #[core::prelude::v1::test]
    fn message_copy_flavor_revives_links_and_quote_blocks() {
        let wire = "[a.ts](kimi-code-composer://attachments/1) and [b.ts](kimi-code-composer://attachments/2)";
        let targets = vec![
            MessageCopyTarget { kind: "image".into(), file_id: Some("f_img".into()), ..Default::default() },
            MessageCopyTarget { kind: "file".into(), file_id: Some("f_a".into()), size: Some(10.0), media_type: Some("text/plain".into()), ..Default::default() },
            MessageCopyTarget { kind: "file".into(), file_id: Some("f_b".into()), size: Some(20.0), ..Default::default() },
        ];
        let flavor = build_message_copy_flavor(wire, Some(&targets)).unwrap();
        let parsed = parse_composer_clipboard_payload(&flavor).unwrap();
        assert_eq!(slice_attachment_att_ids(&parsed.slice), vec!["1".to_string(), "2".to_string()]);
        assert_eq!(parsed.attachments.len(), 2);
        assert_eq!(parsed.attachments[0].key, "blob:f_a");
        assert_eq!(parsed.attachments[0].size, Some(10.0));
        assert_eq!(parsed.attachments[1].key, "blob:f_b");

        assert!(build_message_copy_flavor("plain text [m.ts](src/m.ts)", Some(&targets)).is_none());

        let quote = build_message_copy_flavor("from: src/a.ts:L1\n> 代码\n\n看这段", None).unwrap();
        let parsed = parse_composer_clipboard_payload(&quote).unwrap();
        assert!(parsed.attachments.is_empty());
        assert!(slice_has_quote_node(&parsed.slice));
        assert!(quote.contains("看这段"));
        assert!(quote.contains("src/a.ts:L1"));

        let foreign = build_message_copy_flavor(wire, None).unwrap();
        let parsed = parse_composer_clipboard_payload(&foreign).unwrap();
        assert_eq!(parsed.attachments[0].key, "blob:1");
        assert_eq!(parsed.attachments[0].error.as_deref(), Some("upload-interrupted"));
    }

    #[core::prelude::v1::test]
    fn uuid_source_is_a_v4_shape() {
        let id = uuid_v4_string();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }
}
