//! Port of `packages/app-composer/src/model/positionMapping.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::model::link_codec::{encode_wire_component, escape_link_dest, escape_link_text};
use crate::packages::app_composer::src::model::wire_codec::{
    pasted_text_pill_label, quote_pill_label, SESSION_LINK_PREFIX, SKILL_LINK_BASE,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/model/positionMapping.ts";
pub const TS_LINES: usize = 146;
pub const COMPOSER_LINK_SCHEME: &str = "kimi-code-composer://";
pub const ATTACHMENT_LINK_BASE: &str = "kimi-code-composer://attachments/";
pub const BROWSER_REFERENCE_LINK_BASE: &str = "kimi-code-composer://browser-references/";
pub const QUOTE_LINK_BASE: &str = "kimi-code-composer://quote/";
pub const PASTED_TEXT_LINK_BASE: &str = "kimi-code-composer://pasted-text/";

#[derive(Clone, Debug, PartialEq)]
pub enum PmInline {
    Text(String),
    BrowserReference { label: String, ref_id: String },
    Attachment { att_id: String, name: String, kind: String, comment: Option<String> },
    Quote { text: String, comment: Option<String>, source: Option<String> },
    PastedText(String),
    Link { href: String, label: String, kind: String, custom_label: Option<bool> },
    Mention { kind: String, name: String, path: String, raw_dest: Option<String> },
}

pub fn inline_serialized_length(inline: &PmInline) -> i64 {
    inline.serialized_length()
}

pub fn compute_serialized_length(doc: &PmDoc) -> i64 {
    doc.paragraphs
        .iter()
        .map(|p| p.children.iter().map(inline_serialized_length).sum::<i64>())
        .sum::<i64>()
        + doc.paragraphs.len().saturating_sub(1) as i64
}

pub fn utf16_len(value: &str) -> usize { value.encode_utf16().count() }

fn escape_http_link_dest(href: &str) -> String {
    if href.chars().any(char::is_whitespace) {
        let mut escaped = String::new();
        for ch in href.chars() {
            if matches!(ch, '\\' | '<' | '>') { escaped.push('\\'); }
            escaped.push(ch);
        }
        format!("<{escaped}>")
    } else {
        let mut escaped = String::new();
        for ch in href.chars() {
            if matches!(ch, '\\' | '(' | ')') { escaped.push('\\'); }
            escaped.push(ch);
        }
        escaped
    }
}

pub fn serialize_quote(attrs_text: &str, comment: Option<&str>, source: Option<&str>) -> String {
    let source_part = match source {
        Some(value) if !value.is_empty() => format!("?source={}", encode_wire_component(value)),
        _ => String::new(),
    };
    let comment_part = match comment {
        Some(value) if !value.is_empty() => format!("?comment={}", encode_wire_component(value)),
        _ => String::new(),
    };
    format!(
        "[{}]({}{}{}{})",
        escape_link_text(&quote_pill_label(attrs_text)),
        QUOTE_LINK_BASE,
        encode_wire_component(attrs_text),
        source_part,
        comment_part
    )
}

pub fn serialize_attachment(att_id: &str, name: &str, comment: Option<&str>) -> String {
    let text = format!("[{}]({}{})", escape_link_text(name), ATTACHMENT_LINK_BASE, att_id);
    match comment {
        Some(value) if !value.is_empty() => serialize_quote(&text, Some(value), None),
        _ => text,
    }
}

pub fn serialize_link(href: &str, label: &str) -> String {
    format!("[{}]({})", escape_link_text(label), escape_http_link_dest(href))
}

pub fn serialize_mention(kind: &str, name: &str, path: &str, raw_dest: Option<&str>) -> String {
    let text = escape_link_text(name);
    if kind == "skill" {
        let query = if path.is_empty() { String::new() } else { format!("?path={}", encode_wire_component(path)) };
        return format!("[{text}]({}{}{})", SKILL_LINK_BASE, encode_wire_component(name), query);
    }
    if kind == "session" {
        return format!("[{text}]({}{})", SESSION_LINK_PREFIX, encode_wire_component(path));
    }
    if let Some(raw) = raw_dest {
        if raw.chars().any(char::is_whitespace) {
            return format!("[{text}](<{raw}>)");
        }
        return format!("[{text}]({raw})");
    }
    let dest_path = if kind == "folder" && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!("[{text}]({})", escape_link_dest(&dest_path))
}

impl PmInline {
    pub fn is_text(&self) -> bool { matches!(self, Self::Text(_)) }

    pub fn text(&self) -> Option<&str> {
        match self { Self::Text(value) => Some(value), _ => None }
    }

    pub fn node_size(&self) -> i64 {
        match self { Self::Text(value) => utf16_len(value) as i64, _ => 1 }
    }

    pub fn serialized(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::BrowserReference { label, ref_id } => format!(
                "[{}]({}{})",
                escape_link_text(label),
                BROWSER_REFERENCE_LINK_BASE,
                encode_wire_component(ref_id)
            ),
            Self::Attachment { att_id, name, comment, .. } => serialize_attachment(att_id, name, comment.as_deref()),
            Self::Quote { text, comment, source } => serialize_quote(text, comment.as_deref(), source.as_deref()),
            Self::PastedText(text) => format!(
                "[{}]({}{})",
                escape_link_text(&pasted_text_pill_label(text)),
                PASTED_TEXT_LINK_BASE,
                encode_wire_component(text)
            ),
            Self::Link { href, label, .. } => serialize_link(href, label),
            Self::Mention { kind, name, path, raw_dest } => serialize_mention(kind, name, path, raw_dest.as_deref()),
        }
    }

    pub fn serialized_length(&self) -> i64 { utf16_len(&self.serialized()) as i64 }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PmParagraph { pub children: Vec<PmInline> }

impl PmParagraph {
    pub fn content_size(&self) -> i64 { self.children.iter().map(PmInline::node_size).sum() }
    pub fn node_size(&self) -> i64 { self.content_size() + 2 }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PmDoc { pub paragraphs: Vec<PmParagraph> }

impl PmDoc {
    pub fn from_paragraphs(paragraphs: Vec<PmParagraph>) -> Self { Self { paragraphs } }
    pub fn content_size(&self) -> i64 { self.paragraphs.iter().map(PmParagraph::node_size).sum() }

    pub fn paragraph_at(&self, pos: i64) -> Option<(usize, i64)> {
        let mut start = 0i64;
        for (index, para) in self.paragraphs.iter().enumerate() {
            let end = start + para.node_size();
            if pos >= start && pos <= end { return Some((index, start)); }
            start = end;
        }
        None
    }

    pub fn resolved_at(&self, pos: i64) -> ResolvedPos {
        let Some((index, para_start)) = self.paragraph_at(pos) else {
            return ResolvedPos { parent_is_textblock: false, pos, text_offset: 0, node_before: None, node_after: None };
        };
        let para = &self.paragraphs[index];
        let rel = pos - (para_start + 1);
        let mut offset = 0i64;
        for (i, child) in para.children.iter().enumerate() {
            let size = child.node_size();
            if rel >= offset && rel <= offset + size {
                if child.is_text() {
                    return ResolvedPos {
                        parent_is_textblock: true,
                        pos,
                        text_offset: rel - offset,
                        node_before: if i > 0 { para.children.get(i - 1).cloned() } else { None },
                        node_after: if rel == offset + size { para.children.get(i + 1).cloned() } else { Some(child.clone()) },
                    };
                }
                return ResolvedPos {
                    parent_is_textblock: true,
                    pos,
                    text_offset: 0,
                    node_before: if rel == offset + size { Some(child.clone()) } else if i > 0 { para.children.get(i - 1).cloned() } else { None },
                    node_after: if rel == offset { Some(child.clone()) } else { para.children.get(i + 1).cloned() },
                };
            }
            offset += size;
        }
        ResolvedPos { parent_is_textblock: true, pos, text_offset: 0, node_before: para.children.last().cloned(), node_after: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPos {
    pub parent_is_textblock: bool,
    pub pos: i64,
    pub text_offset: i64,
    pub node_before: Option<PmInline>,
    pub node_after: Option<PmInline>,
}

pub fn inline_run_start_offset(doc: &PmDoc, resolved: &ResolvedPos) -> i64 {
    if !resolved.parent_is_textblock { return pos_to_text_offset(doc, resolved.pos); }
    if resolved.text_offset > 0 {
        return pos_to_text_offset(doc, resolved.pos - resolved.text_offset);
    }
    if let Some(before) = &resolved.node_before {
        if before.is_text() {
            return pos_to_text_offset(doc, resolved.pos - before.node_size());
        }
    }
    pos_to_text_offset(doc, resolved.pos)
}

pub fn inline_run_end_offset(doc: &PmDoc, resolved: &ResolvedPos) -> i64 {
    if !resolved.parent_is_textblock { return pos_to_text_offset(doc, resolved.pos); }
    if let Some(after) = &resolved.node_after {
        if after.is_text() {
            return pos_to_text_offset(doc, resolved.pos + after.node_size());
        }
    }
    pos_to_text_offset(doc, resolved.pos)
}

pub fn text_offset_to_pos(doc: &PmDoc, offset: i64) -> i64 {
    let mut remaining = offset.max(0);
    let mut result: i64 = -1;
    let mut para_start = 0i64;
    for para in &doc.paragraphs {
        let para_node_size = para.node_size();
        if result != -1 { para_start += para_node_size; continue; }
        let para_ser_len: i64 = para.children.iter().map(PmInline::serialized_length).sum();
        if remaining > para_ser_len {
            remaining -= para_ser_len + 1;
            para_start += para_node_size;
            continue;
        }
        let mut child_offset = 0i64;
        for child in &para.children {
            if result != -1 { break; }
            let child_pos = para_start + 1 + child_offset;
            let len = child.serialized_length();
            if remaining <= len {
                if child.is_text() {
                    result = child_pos + remaining;
                } else {
                    result = if remaining == 0 { child_pos } else { child_pos + 1 };
                }
                break;
            }
            remaining -= len;
            child_offset += child.node_size();
        }
        if result == -1 { result = para_start + 1 + para.content_size(); }
        para_start += para_node_size;
    }
    if result == -1 { doc.content_size() - 1 } else { result }
}

pub fn pos_to_text_offset(doc: &PmDoc, pos: i64) -> i64 {
    let mut offset = 0i64;
    let mut result: i64 = -1;
    let mut para_start = 0i64;
    for para in &doc.paragraphs {
        let para_end = para_start + para.node_size();
        if result != -1 { para_start = para_end; continue; }
        if pos > para_end {
            for child in &para.children { offset += child.serialized_length(); }
            offset += 1;
            para_start = para_end;
            continue;
        }
        let mut inline_offset = 0i64;
        let mut child_offset = 0i64;
        for child in &para.children {
            if result != -1 { break; }
            let child_pos = para_start + 1 + child_offset;
            if child.is_text() {
                let child_end = child_pos + child.node_size();
                if pos <= child_end {
                    result = offset + inline_offset + (pos - child_pos).max(0);
                    break;
                }
                inline_offset += child.node_size();
            } else {
                let atom_end = child_pos + 1;
                if pos <= atom_end {
                    result = offset + inline_offset + if pos <= child_pos { 0 } else { child.serialized_length() };
                    break;
                }
                inline_offset += child.serialized_length();
            }
            child_offset += child.node_size();
        }
        if result == -1 { result = offset + inline_offset; }
        para_start = para_end;
    }
    if result == -1 { offset } else { result }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillMentionRef {
    pub name: String,
    pub path: String,
}

pub fn collect_skill_mentions(doc: &PmDoc) -> Vec<SkillMentionRef> {
    let mut refs = Vec::new();
    for para in &doc.paragraphs {
        for child in &para.children {
            if let PmInline::Mention { kind, name, path, .. } = child {
                if kind == "skill" {
                    refs.push(SkillMentionRef { name: name.clone(), path: path.clone() });
                }
            }
        }
    }
    refs
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection { pub anchor: i64, pub head: i64 }

impl Selection {
    /// ProseMirror `selection.from` is the lower of anchor and head.
    pub fn from(&self) -> i64 { self.anchor.min(self.head) }
    /// ProseMirror `selection.to` is the higher of anchor and head.
    pub fn to(&self) -> i64 { self.anchor.max(self.head) }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorState { pub doc: PmDoc, pub selection: Selection }

#[derive(Clone, Debug, PartialEq)]
pub struct Transaction { pub doc: PmDoc, pub selection: Selection, pub scroll_into_view: bool }

pub fn extend_to_textblock(
    start: bool,
    state: &EditorState,
    mut dispatch: Option<&mut dyn FnMut(Transaction)>,
) -> bool {
    let head = state.selection.head;
    let resolved = state.doc.resolved_at(head);
    let pos = if !resolved.parent_is_textblock {
        if start { head } else { head }
    } else if let Some((index, para_start)) = state.doc.paragraph_at(head) {
        let para = &state.doc.paragraphs[index];
        if start { para_start + 1 } else { para_start + 1 + para.content_size() }
    } else {
        head
    };
    if let Some(callback) = dispatch.as_mut() {
        let tr = Transaction {
            doc: state.doc.clone(),
            selection: Selection { anchor: state.selection.anchor, head: pos },
            scroll_into_view: true,
        };
        callback(tr);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(children: Vec<PmInline>) -> PmParagraph { PmParagraph { children } }

    #[core::prelude::v1::test]
    fn serialized_lengths_match_wire_formats() {
        let text = PmInline::Text("a😀".into());
        assert_eq!(text.node_size(), 3);
        assert_eq!(text.serialized_length(), 3);
        let att = PmInline::Attachment { att_id: "att1".into(), name: "n".into(), kind: "file".into(), comment: None };
        assert_eq!(att.serialized(), "[n](kimi-code-composer://attachments/att1)");
        assert_eq!(att.serialized_length(), 42);
        let quoted = PmInline::Attachment { att_id: "att1".into(), name: "n".into(), kind: "file".into(), comment: Some("hi".into()) };
        assert!(quoted.serialized().contains("?comment=hi"));
        let quote = PmInline::Quote { text: "hello world".into(), comment: Some("c".into()), source: Some("s".into()) };
        assert_eq!(quote.serialized(), "[hello world](kimi-code-composer://quote/hello%20world?source=s?comment=c)");
        let pasted = PmInline::PastedText("x y".into());
        assert_eq!(pasted.serialized(), "[x y](kimi-code-composer://pasted-text/x%20y)");
        let link = PmInline::Link { href: "https://a.com/x(1)".into(), label: "l".into(), kind: "web".into(), custom_label: None };
        assert_eq!(link.serialized(), "[l](https://a.com/x\\(1\\))");
        let link_space = PmInline::Link { href: "https://a.com/a b".into(), label: "l".into(), kind: "web".into(), custom_label: None };
        assert_eq!(link_space.serialized(), "[l](<https://a.com/a b>)");
        let skill = PmInline::Mention { kind: "skill".into(), name: "sk".into(), path: "p/q".into(), raw_dest: None };
        assert_eq!(skill.serialized(), "[sk](kimi-code://skill/sk?path=p%2Fq)");
        let raw = PmInline::Mention { kind: "file".into(), name: "n".into(), path: "ignored".into(), raw_dest: Some("a b".into()) };
        assert_eq!(raw.serialized(), "[n](<a b>)");
        let folder = PmInline::Mention { kind: "folder".into(), name: "d".into(), path: "a/d".into(), raw_dest: None };
        assert_eq!(folder.serialized(), "[d](a/d/)");
        let br = PmInline::BrowserReference { label: "B".into(), ref_id: "r 1".into() };
        assert_eq!(br.serialized(), "[B](kimi-code-composer://browser-references/r%201)");
    }

    #[core::prelude::v1::test]
    fn converts_offsets_across_text_and_atoms() {
        let doc = PmDoc::from_paragraphs(vec![
            para(vec![PmInline::Text("ab".into()), PmInline::PastedText("xy".into()), PmInline::Text("cd".into())]),
            para(vec![PmInline::Text("Z".into())]),
        ]);
        // para0 children serialized lengths: "ab"=2, pasted "[x y](...)" len, "cd"=2
        let pasted_len = PmInline::PastedText("xy".into()).serialized_length();
        let p0_size = 2 + pasted_len + 2;
        assert_eq!(text_offset_to_pos(&doc, 0), 1);
        assert_eq!(text_offset_to_pos(&doc, 1), 2);
        assert_eq!(text_offset_to_pos(&doc, 2), 3);
        assert_eq!(text_offset_to_pos(&doc, 3), 4);
        assert_eq!(text_offset_to_pos(&doc, 2 + pasted_len), 4);
        assert_eq!(text_offset_to_pos(&doc, 3 + pasted_len), 5);
        assert_eq!(text_offset_to_pos(&doc, 4 + pasted_len), 6);
        // paragraph break counts as 1 offset, position advances by nodeSize
        assert_eq!(text_offset_to_pos(&doc, 5 + pasted_len), 8);
        assert_eq!(pos_to_text_offset(&doc, 1), 0);
        assert_eq!(pos_to_text_offset(&doc, 2), 1);
        assert_eq!(pos_to_text_offset(&doc, 3), 2);
        assert_eq!(pos_to_text_offset(&doc, 4), 2 + pasted_len);
        assert_eq!(pos_to_text_offset(&doc, 6), 4 + pasted_len);
        assert_eq!(pos_to_text_offset(&doc, 7), 4 + pasted_len);
        assert_eq!(pos_to_text_offset(&doc, 8), 5 + pasted_len);
        // end of doc
        assert_eq!(text_offset_to_pos(&doc, 1000), doc.content_size() - 1);
    }

    #[core::prelude::v1::test]
    fn resolves_runs_and_collects_skills_and_extends() {
        let doc = PmDoc::from_paragraphs(vec![para(vec![
            PmInline::Text("ab".into()),
            PmInline::Mention { kind: "skill".into(), name: "s1".into(), path: "p1".into(), raw_dest: None },
            PmInline::Text("cd".into()),
        ])]);
        let at_c = doc.resolved_at(1 + 2 + 1 + 1);
        assert_eq!(at_c.text_offset, 1);
        let l = PmInline::Mention { kind: "skill".into(), name: "s1".into(), path: "p1".into(), raw_dest: None }.serialized_length();
        assert_eq!(inline_run_start_offset(&doc, &at_c), 2 + l);
        assert_eq!(inline_run_end_offset(&doc, &at_c), 4 + l);
        let after_atom = doc.resolved_at(1 + 2 + 1);
        assert_eq!(inline_run_start_offset(&doc, &after_atom), 2 + l);
        assert_eq!(inline_run_end_offset(&doc, &after_atom), 4 + l);
        let refs = collect_skill_mentions(&doc);
        assert_eq!(refs, vec![SkillMentionRef { name: "s1".into(), path: "p1".into() }]);
        let state = EditorState { doc: doc.clone(), selection: Selection { anchor: 1, head: 1 } };
        let mut captured: Option<Transaction> = None;
        let mut dispatch = |tr: Transaction| captured = Some(tr);
        assert!(extend_to_textblock(false, &state, Some(&mut dispatch)));
        let tr = captured.unwrap();
        assert_eq!(tr.selection.anchor, 1);
        assert_eq!(tr.selection.head, 1 + 2 + 1 + 2);
        assert!(tr.scroll_into_view);
    }
}