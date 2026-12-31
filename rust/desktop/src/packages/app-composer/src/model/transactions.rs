//! Port of `packages/app-composer/src/model/transactions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_composer::src::features::link::url::create_link_attrs;
use crate::packages::app_composer::src::model::positionMapping::{
    pos_to_text_offset, text_offset_to_pos, EditorState, PmDoc, PmInline, Selection, Transaction,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/model/transactions.ts";
pub const TS_LINES: usize = 91;

pub const TS_FUNCTIONS: &[&str] = &[
    "buildMentionInsertion",
    "buildLinkInsertion",
    "buildTextRangeReplacement",
    "buildAttachmentInsertion",
    "buildAttachmentWithTextInsertion",
    "buildQuoteInsertion",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("buildMentionInsertion", "function"),
    ("buildLinkInsertion", "function"),
    ("buildTextRangeReplacement", "function"),
    ("buildAttachmentInsertion", "function"),
    ("buildAttachmentWithTextInsertion", "function"),
    ("buildQuoteInsertion", "function"),
];

pub fn pad_after_trigger_escape(before_char: &str) -> bool {
    before_char == "!" || before_char == "\\"
}

pub fn pad_after_non_whitespace(before_char: &str) -> bool {
    !before_char.is_empty() && !before_char.chars().any(char::is_whitespace)
}

fn utf16_len(value: &str) -> i64 {
    value.encode_utf16().count() as i64
}

/// ProseMirror `doc.textBetween(0, doc.content.size, '\n')` over the inline model:
/// text nodes contribute their text, atom nodes contribute their `leafText`
/// (their serialized wire form), and the block separator is inserted before
/// every non-empty paragraph after the first.
pub fn pm_doc_text(doc: &PmDoc) -> String {
    let mut out = String::new();
    let mut first = true;
    for paragraph in &doc.paragraphs {
        if paragraph.children.is_empty() {
            continue;
        }
        if !first {
            out.push('\n');
        }
        first = false;
        for child in &paragraph.children {
            match child {
                PmInline::Text(text) => out.push_str(text),
                atom => out.push_str(&atom.serialized()),
            }
        }
    }
    out
}

fn paragraph_starts(doc: &PmDoc) -> Vec<i64> {
    let mut starts = Vec::with_capacity(doc.paragraphs.len());
    let mut acc = 0i64;
    for paragraph in &doc.paragraphs {
        starts.push(acc);
        acc += paragraph.node_size();
    }
    starts
}

fn paragraph_index_at(starts: &[i64], sizes: &[i64], pos: i64) -> usize {
    for (index, start) in starts.iter().enumerate() {
        let end = start + sizes[index];
        if pos < end || index == starts.len() - 1 {
            return index;
        }
    }
    0
}

/// Splits one paragraph's inline run at `offset` (measured in inline-node positions
/// relative to the paragraph content start) into (before, after).
fn split_inline(children: &[PmInline], offset: i64) -> (Vec<PmInline>, Vec<PmInline>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut cursor = 0i64;
    let mut done = false;
    for child in children {
        if done {
            after.push(child.clone());
            continue;
        }
        let size = child.node_size();
        if offset >= cursor + size {
            before.push(child.clone());
            cursor += size;
            continue;
        }
        let within = offset - cursor;
        match child {
            PmInline::Text(text) if within > 0 => {
                let units: Vec<u16> = text.encode_utf16().collect();
                let cut = (within as usize).min(units.len());
                let head = String::from_utf16_lossy(&units[..cut]);
                let tail = String::from_utf16_lossy(&units[cut..]);
                if !head.is_empty() {
                    before.push(PmInline::Text(head));
                }
                if !tail.is_empty() {
                    after.push(PmInline::Text(tail));
                }
            }
            other => {
                if within > 0 {
                    before.push(other.clone());
                } else {
                    after.push(other.clone());
                }
            }
        }
        done = true;
        cursor += size;
    }
    (before, after)
}

/// Replaces the document range `[from, to)` with inline `nodes`, returning the new
/// document and the position just after the inserted nodes (ProseMirror `replaceWith`).
pub fn replace_range_with(doc: &PmDoc, from: i64, to: i64, nodes: Vec<PmInline>) -> (PmDoc, i64) {
    let max_pos = (doc.content_size() - 1).max(1);
    let from = from.clamp(1, max_pos);
    let to = to.max(from).clamp(1, max_pos);
    let starts = paragraph_starts(doc);
    let sizes: Vec<i64> = doc.paragraphs.iter().map(|p| p.node_size()).collect();
    let pi = paragraph_index_at(&starts, &sizes, from);
    let pj = paragraph_index_at(&starts, &sizes, to);
    let inserted_size: i64 = nodes.iter().map(PmInline::node_size).sum();
    let mut paragraphs = Vec::new();
    paragraphs.extend(doc.paragraphs[..pi].iter().cloned());
    let (head, _) = split_inline(&doc.paragraphs[pi].children, from - (starts[pi] + 1));
    let (_, tail) = split_inline(&doc.paragraphs[pj].children, to - (starts[pj] + 1));
    let mut joined = head;
    joined.extend(nodes);
    joined.extend(tail);
    let mut merged = doc.paragraphs[pi].clone();
    merged.children = joined;
    paragraphs.push(merged);
    paragraphs.extend(doc.paragraphs[pj + 1..].iter().cloned());
    (PmDoc::from_paragraphs(paragraphs), from + inserted_size)
}

fn insert_pill_with_spacing(
    state: &EditorState,
    pill: PmInline,
    from: i64,
    to: i64,
    pad_before: fn(&str) -> bool,
) -> Transaction {
    let text = pm_doc_text(&state.doc);
    let start_offset = pos_to_text_offset(&state.doc, from);
    let end_offset = pos_to_text_offset(&state.doc, to);
    let units: Vec<u16> = text.encode_utf16().collect();
    let char_at = |index: i64| -> String {
        if index < 0 || index as usize >= units.len() {
            return String::new();
        }
        let at = index as usize;
        let width = if (0xd800..=0xdbff).contains(&units[at]) && at + 1 < units.len() {
            2
        } else {
            1
        };
        String::from_utf16_lossy(&units[at..at + width])
    };
    let before_char = if start_offset > 0 { char_at(start_offset - 1) } else { String::new() };
    let after_char = char_at(end_offset);
    let mut nodes = Vec::new();
    if pad_before(&before_char) {
        nodes.push(PmInline::Text(" ".to_string()));
    }
    nodes.push(pill);
    if after_char.is_empty() || !after_char.chars().any(char::is_whitespace) {
        nodes.push(PmInline::Text(" ".to_string()));
    }
    let (doc, caret) = replace_range_with(&state.doc, from, to, nodes);
    Transaction { doc, selection: Selection { anchor: caret, head: caret }, scroll_into_view: true }
}

fn mention_from_attrs(attrs: &Value) -> PmInline {
    PmInline::Mention {
        kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("file").to_string(),
        name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        path: attrs.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
        raw_dest: attrs.get("rawDest").and_then(Value::as_str).map(str::to_string),
    }
}

fn attachment_from_attrs(attrs: &Value) -> PmInline {
    PmInline::Attachment {
        att_id: attrs.get("attId").and_then(Value::as_str).unwrap_or("").to_string(),
        name: attrs.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        kind: attrs.get("kind").and_then(Value::as_str).unwrap_or("file").to_string(),
        comment: attrs.get("comment").and_then(Value::as_str).map(str::to_string),
    }
}

pub fn build_mention_insertion(state: &EditorState, attrs: &Value, range: (i64, i64)) -> Transaction {
    let from = text_offset_to_pos(&state.doc, range.0);
    let to = text_offset_to_pos(&state.doc, range.1);
    insert_pill_with_spacing(state, mention_from_attrs(attrs), from, to, pad_after_trigger_escape)
}

pub fn build_link_insertion(
    state: &EditorState,
    href: &str,
    options: Option<&(Option<String>, Option<i64>, Option<i64>)>,
) -> Option<(Transaction, crate::packages::app_composer::src::features::link::url::LinkAttrs)> {
    let from = options.and_then(|o| o.1).unwrap_or(state.selection.from());
    let to = options.and_then(|o| o.2).unwrap_or(state.selection.to());
    let selected = if to > from {
        paragraph_text_between(&state.doc, from, to)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    let explicit_label = options.and_then(|o| o.0.as_deref());
    let label = match explicit_label {
        Some(label) => Some(label.to_string()),
        None => if selected.is_empty() { None } else { Some(selected) },
    };
    let attrs = create_link_attrs(href, label.as_deref())?;
    let pill = PmInline::Link { href: attrs.href.clone(), label: attrs.label.clone(), kind: attrs.kind.clone(), custom_label: attrs.custom_label };
    let tr = insert_pill_with_spacing(state, pill, from, to, pad_after_non_whitespace);
    Some((tr, attrs))
}

/// `doc.textBetween(from, to, ' ')` over the inline model: text node contents in
/// full, atoms contribute their serialized leaf text, paragraphs are separated
/// by a space when both sides have content.
pub fn paragraph_text_between(doc: &PmDoc, from: i64, to: i64) -> String {
    let mut out = String::new();
    let starts = paragraph_starts(doc);
    let sizes: Vec<i64> = doc.paragraphs.iter().map(|p| p.node_size()).collect();
    let pi = paragraph_index_at(&starts, &sizes, from);
    let pj = paragraph_index_at(&starts, &sizes, to);
    let mut first = true;
    for index in pi..=pj.min(doc.paragraphs.len().saturating_sub(1)) {
        let para_start = starts[index];
        let para_end = para_start + sizes[index];
        let lo_para = from.max(para_start);
        let hi_para = to.min(para_end);
        if lo_para >= hi_para {
            continue;
        }
        let has_content = doc.paragraphs[index]
            .children
            .iter()
            .any(|child| !matches!(child, PmInline::Text(text) if text.is_empty()));
        if has_content && !first {
            out.push(' ');
        }
        first = false;
        let mut child_start = para_start + 1;
        for child in &doc.paragraphs[index].children {
            let child_end = child_start + child.node_size();
            let lo = from.max(child_start);
            let hi = to.min(child_end);
            if lo < hi {
                match child {
                    PmInline::Text(text) => {
                        let units: Vec<u16> = text.encode_utf16().collect();
                        let a = (lo - child_start) as usize;
                        let b = (hi - child_start) as usize;
                        out.push_str(&String::from_utf16_lossy(&units[a.min(units.len())..b.min(units.len())]));
                    }
                    atom => out.push_str(&atom.serialized()),
                }
            }
            child_start = child_end;
        }
    }
    out
}

pub fn build_text_range_replacement(state: &EditorState, text: &str, range: (i64, i64)) -> Transaction {
    let from = text_offset_to_pos(&state.doc, range.0);
    let to = text_offset_to_pos(&state.doc, range.1);
    let (doc, caret) = replace_range_with(&state.doc, from, to, vec![PmInline::Text(text.to_string())]);
    let head = from + utf16_len(text);
    Transaction {
        doc,
        selection: Selection { anchor: head, head },
        scroll_into_view: true,
    }
}

pub fn build_attachment_insertion(state: &EditorState, attrs: &Value, range: Option<(i64, i64)>) -> Transaction {
    let (start, end) = match range {
        Some((start, end)) => (start, end),
        None => (
            pos_to_text_offset(&state.doc, state.selection.from()),
            pos_to_text_offset(&state.doc, state.selection.to()),
        ),
    };
    let from = text_offset_to_pos(&state.doc, start);
    let to = text_offset_to_pos(&state.doc, end);
    insert_pill_with_spacing(state, attachment_from_attrs(attrs), from, to, pad_after_trigger_escape)
}

pub fn build_attachment_with_text_insertion(state: &EditorState, attrs: &Value, text: &str, pos: Option<i64>) -> Transaction {
    let range = pos.map(|pos| (pos, pos));
    let mut effective = attrs.clone();
    if !text.is_empty() {
        if let Some(record) = effective.as_object_mut() {
            record.insert("comment".into(), Value::String(text.to_string()));
        }
    }
    build_attachment_insertion(state, &effective, range)
}

pub fn build_quote_insertion(state: &EditorState, attrs: &Value, comment: Option<&str>) -> Transaction {
    let mut effective = attrs.clone();
    if let Some(comment) = comment.filter(|value| !value.is_empty()) {
        if let Some(record) = effective.as_object_mut() {
            record.insert("comment".into(), Value::String(comment.to_string()));
        }
    }
    let pill = PmInline::Quote {
        text: effective.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        comment: effective.get("comment").and_then(Value::as_str).map(str::to_string),
        source: effective.get("source").and_then(Value::as_str).map(str::to_string),
    };
    let caret = state.selection.to();
    insert_pill_with_spacing(state, pill, caret, caret, pad_after_non_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::model::positionMapping::{PmParagraph, Selection};
    use serde_json::json;

    fn doc(children: Vec<PmInline>) -> PmDoc {
        PmDoc::from_paragraphs(vec![PmParagraph { children }])
    }

    fn text(value: &str) -> PmInline {
        PmInline::Text(value.to_string())
    }

    fn at(doc: PmDoc, caret: i64) -> EditorState {
        EditorState { doc, selection: Selection { anchor: caret, head: caret } }
    }

    #[core::prelude::v1::test]
    fn inserts_mention_with_surrounding_spaces() {
        // Caret sits before the '!': no left pad, trailing space added before the rest.
        let editor = at(doc(vec![text("a!b")]), 1);
        let tr = build_mention_insertion(&editor, &json!({ "kind": "file", "name": "n", "path": "p" }), (2, 2));
        assert_eq!(tr.doc.paragraphs[0].children[0], text("a!"));
        assert_eq!(tr.doc.paragraphs[0].children[1], text(" "));
        assert!(matches!(tr.doc.paragraphs[0].children[2], PmInline::Mention { .. }));
        assert_eq!(tr.doc.paragraphs[0].children[3], text(" "));
        assert_eq!(tr.doc.paragraphs[0].children[4], text("b"));
        assert_eq!(tr.selection.head, tr.selection.anchor);
        assert!(tr.scroll_into_view);

        // After a '!' or '\\' trigger char the pill is padded on the left.
        let editor = at(doc(vec![text("a!")]), 1);
        let tr = build_mention_insertion(&editor, &json!({ "kind": "file", "name": "n", "path": "p" }), (2, 2));
        assert_eq!(tr.doc.paragraphs[0].children[0], text("a!"));
        assert_eq!(tr.doc.paragraphs[0].children[1], text(" "));
        assert!(matches!(tr.doc.paragraphs[0].children[2], PmInline::Mention { .. }));
        assert_eq!(tr.doc.paragraphs[0].children[3], text(" "));

        // Existing whitespace after the caret means no trailing space.
        let editor = at(doc(vec![text("ab c")]), 1);
        let tr = build_mention_insertion(&editor, &json!({ "kind": "file", "name": "n", "path": "p" }), (2, 2));
        assert_eq!(tr.doc.paragraphs[0].children[0], text("ab"));
        assert!(matches!(tr.doc.paragraphs[0].children[1], PmInline::Mention { .. }));
        assert_eq!(tr.doc.paragraphs[0].children[2], text(" c"));
    }

    #[core::prelude::v1::test]
    fn builds_links_only_for_valid_urls() {
        // Collapsed selection: label falls back to the href (TS fallbackLinkLabel).
        let editor = at(doc(vec![text("hello world")]), 1);
        let (tr, attrs) = build_link_insertion(&editor, "https://example.com", None).unwrap();
        assert_eq!(attrs.kind, "web");
        assert_eq!(attrs.label, "https://example.com");
        assert_eq!(attrs.custom_label, None);
        assert!(matches!(tr.doc.paragraphs[0].children[0], PmInline::Link { .. }));
        assert!(build_link_insertion(&editor, "not a url", None).is_none());
        // Explicit range: selected text becomes the trimmed custom label.
        let selected = at(doc(vec![text("ab cd")]), 1);
        let options = (None, Some(1i64), Some(4i64));
        let (_, attrs) = build_link_insertion(&selected, "https://example.com", Some(&options)).unwrap();
        assert_eq!(attrs.label, "ab");
        assert_eq!(attrs.custom_label, Some(true));
    }

    #[core::prelude::v1::test]
    fn replaces_text_ranges_and_inserts_attachments_and_quotes() {
        let editor = at(doc(vec![text("hello world")]), 1);
        let tr = build_text_range_replacement(&editor, "hi", (0, 5));
        assert_eq!(pm_doc_text(&tr.doc), "hi world");
        assert_eq!(tr.selection.head, 1 + 2);

        let editor = at(doc(vec![text("a")]), 1);
        let tr = build_attachment_insertion(&editor, &json!({ "attId": "a1", "name": "n" }), Some((1, 1)));
        assert_eq!(tr.doc.paragraphs[0].children[0], text("a"));
        assert!(matches!(tr.doc.paragraphs[0].children[1], PmInline::Attachment { .. }));
        assert_eq!(tr.doc.paragraphs[0].children[2], text(" "));
        let tr = build_attachment_with_text_insertion(&editor, &json!({ "attId": "a1", "name": "n" }), "note", Some(1));
        match &tr.doc.paragraphs[0].children[1] {
            PmInline::Attachment { comment, .. } => assert_eq!(comment.as_deref(), Some("note")),
            other => panic!("unexpected {other:?}"),
        }

        // Quote insertion pads after non-whitespace and at end of text.
        let editor = at(doc(vec![text("x")]), 2);
        let tr = build_quote_insertion(&editor, &json!({ "text": "quoted" }), Some("why"));
        assert_eq!(tr.doc.paragraphs[0].children[0], text("x"));
        assert_eq!(tr.doc.paragraphs[0].children[1], text(" "));
        match &tr.doc.paragraphs[0].children[2] {
            PmInline::Quote { text, comment, .. } => {
                assert_eq!(text, "quoted");
                assert_eq!(comment.as_deref(), Some("why"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn joins_paragraphs_when_replacing_across_them() {
        let doc = PmDoc::from_paragraphs(vec![
            PmParagraph { children: vec![text("abc")] },
            PmParagraph { children: vec![text("def")] },
        ]);
        let (next, caret) = replace_range_with(&doc, 3, 5, vec![text("X")]);
        assert_eq!(next.paragraphs.len(), 1);
        assert_eq!(next.paragraphs[0].children, vec![text("ab"), text("X"), text("def")]);
        assert_eq!(caret, 4);
    }
}
