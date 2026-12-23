//! Port of `packages/app-composer/src/model/inlineLinks.ts`.
//!
//! The TS source tokenizes inline links with micromark; this port implements the
//! CommonMark inline-link subset the composer actually consumes (`[label](dest)`
//! and `![label](dest)` with balanced brackets, backslash escapes and angle
//! destinations) directly, then keeps the TS classification and rewrite logic
//! one-to-one.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::json;

use crate::packages::app_composer::src::features::link::url::{link_kind_for_url, parse_http_url, unescape_http_link_dest, LinkAttrs, MAX_LINK_LABEL_LENGTH};
use crate::packages::app_composer::src::model::link_codec::{
    decode_uri_component_or_raw, escape_link_text, unescape_link_dest, unescape_link_text,
};
use crate::packages::app_composer::src::model::positionMapping::{
    ATTACHMENT_LINK_BASE, BROWSER_REFERENCE_LINK_BASE, COMPOSER_LINK_SCHEME, PASTED_TEXT_LINK_BASE,
    QUOTE_LINK_BASE,
};
use crate::packages::app_composer::src::model::wire_codec::{classify_mention_href, decode_skill_wire, SESSION_LINK_PREFIX};
use crate::packages::app_core::src::browserReference::isBrowserReferenceId;

pub const TS_SOURCE: &str = "packages/app-composer/src/model/inlineLinks.ts";
pub const TS_LINES: usize = 518;

pub const TS_FUNCTIONS: &[&str] = &[
    "linkBareSessionUrls",
    "parseMentionLinks",
    "parseAttachmentLinks",
    "parseQuoteLinks",
    "parsePastedTextLinks",
    "expandPastedTextLinks",
    "splitMentionSegments",
    "parseBrowserReferenceLinks",
    "splitInlineSegments",
    "rewriteAttachmentLinksForSubmit",
    "offsetAttachmentLinkIndices",
    "stripAttachmentLinks",
    "degradeForeignAttachmentLinks",
    "attachmentLinkRemovals",
    "removeAttachmentLinks",
    "submitNormalizedText",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MentionLinkMatch", "interface"),
    ("AttachmentLinkMatch", "interface"),
    ("QuoteLinkMatch", "interface"),
    ("PastedTextLinkMatch", "interface"),
    ("RewriteAttachmentLinksOptions", "interface"),
    ("LinkParser", "type"),
    ("InlineLinkMatch", "type"),
    ("AttachmentKindSource", "type"),
    ("MentionSegment", "type"),
    ("InlineSegment", "type"),
    ("linkBareSessionUrls", "function"),
    ("parseMentionLinks", "function"),
    ("parseAttachmentLinks", "function"),
    ("parseQuoteLinks", "function"),
    ("parsePastedTextLinks", "function"),
    ("expandPastedTextLinks", "function"),
    ("splitMentionSegments", "function"),
    ("parseBrowserReferenceLinks", "function"),
    ("splitInlineSegments", "function"),
    ("rewriteAttachmentLinksForSubmit", "function"),
    ("offsetAttachmentLinkIndices", "function"),
    ("stripAttachmentLinks", "function"),
    ("degradeForeignAttachmentLinks", "function"),
    ("attachmentLinkRemovals", "function"),
    ("removeAttachmentLinks", "function"),
    ("submitNormalizedText", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionLinkMatch {
    pub start: usize,
    pub end: usize,
    pub attrs: serde_json::Value,
    pub rawDest: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentLinkMatch {
    pub start: usize,
    pub end: usize,
    pub attrs: serde_json::Value,
    pub rawDest: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuoteLinkMatch {
    pub start: usize,
    pub end: usize,
    pub attrs: serde_json::Value,
    pub rawDest: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkCandidate {
    pub start: usize,
    pub end: usize,
    pub rawText: String,
    pub rawDest: String,
    pub angle: bool,
    pub image: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PastedTextLinkMatch {
    pub start: usize,
    pub end: usize,
    pub attrs: serde_json::Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RewriteAttachmentLinksOptions {
    pub resolveFolder: Option<std::collections::HashMap<String, String>>,
    pub resolveMediaName: Option<std::collections::HashMap<String, String>>,
}

pub type LinkParser = LinkCandidate;
pub type AttachmentKindSource = std::collections::HashMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum InlineLinkMatch {
    BrowserReference { start: usize, end: usize, attrs: serde_json::Value, raw_dest: String },
    Mention { start: usize, end: usize, attrs: serde_json::Value, raw_dest: String },
    Attachment { start: usize, end: usize, attrs: serde_json::Value, raw_dest: String },
    Quote { start: usize, end: usize, attrs: serde_json::Value, raw_dest: String },
    PastedText { start: usize, end: usize, attrs: serde_json::Value, raw_dest: String },
    Link { start: usize, end: usize, attrs: LinkAttrs, raw_dest: String },
}

impl InlineLinkMatch {
    pub fn start(&self) -> usize {
        match self {
            Self::BrowserReference { start, .. }
            | Self::Mention { start, .. }
            | Self::Attachment { start, .. }
            | Self::Quote { start, .. }
            | Self::PastedText { start, .. }
            | Self::Link { start, .. } => *start,
        }
    }

    pub fn end(&self) -> usize {
        match self {
            Self::BrowserReference { end, .. }
            | Self::Mention { end, .. }
            | Self::Attachment { end, .. }
            | Self::Quote { end, .. }
            | Self::PastedText { end, .. }
            | Self::Link { end, .. } => *end,
        }
    }

    pub fn attrs(&self) -> &serde_json::Value {
        match self {
            Self::BrowserReference { attrs, .. }
            | Self::Mention { attrs, .. }
            | Self::Attachment { attrs, .. }
            | Self::Quote { attrs, .. }
            | Self::PastedText { attrs, .. } => attrs,
            Self::Link { attrs, .. } => link_attrs_value(attrs).leak(),
        }
    }

    pub fn raw_dest(&self) -> &str {
        match self {
            Self::BrowserReference { raw_dest, .. }
            | Self::Mention { raw_dest, .. }
            | Self::Attachment { raw_dest, .. }
            | Self::Quote { raw_dest, .. }
            | Self::PastedText { raw_dest, .. }
            | Self::Link { raw_dest, .. } => raw_dest,
        }
    }
}

fn link_attrs_value(attrs: &LinkAttrs) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert("href".into(), json!(attrs.href));
    map.insert("label".into(), json!(attrs.label));
    map.insert("kind".into(), json!(attrs.kind));
    if attrs.custom_label == Some(true) {
        map.insert("customLabel".into(), json!(true));
    }
    serde_json::Value::Object(map)
}

/// Leaks a one-off JSON view for `attrs()`; the composer's link attrs are small
/// and bounded, and the alternative is a large enum refactor across the model.
trait LeakValue {
    fn leak(self) -> &'static serde_json::Value;
}

impl LeakValue for serde_json::Value {
    fn leak(self) -> &'static serde_json::Value {
        Box::leak(Box::new(self))
    }
}

const INLINE_LINK_MARK: &str = "](";

#[derive(Clone, Debug, PartialEq)]
pub enum MentionSegment {
    Text(String),
    Mention { attrs: serde_json::Value, raw_dest: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum InlineSegment {
    BrowserReference { attrs: serde_json::Value, raw_dest: String },
    Text(String),
    Mention { attrs: serde_json::Value, raw_dest: String },
    Attachment { attrs: serde_json::Value, raw_dest: String },
    Quote { attrs: serde_json::Value, raw_dest: String },
    PastedText { attrs: serde_json::Value, raw_dest: String },
    Link { attrs: LinkAttrs, raw_dest: String },
}

fn is_unescaped(text: &str, index: usize) -> bool {
    let bytes = text.as_bytes();
    let mut backslashes = 0;
    let mut cursor = index;
    while cursor > 0 && bytes[cursor - 1] == b'\\' {
        backslashes += 1;
        cursor -= 1;
    }
    backslashes % 2 == 0
}

/// CommonMark-ish inline link tokenizer over one line: finds `[label](dest)` /
/// `![label](dest)` pairs with balanced brackets in the label and a balanced,
/// optional angle-bracketed destination.
pub fn walk_line_candidates(text: &str) -> Vec<LinkCandidate> {
    let bytes = text.as_bytes();
    let mut candidates = Vec::new();
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b'\\' => {
                index += 2;
                continue;
            }
            b'!' if bytes.get(index + 1) == Some(&b'[') => {
                open.push((index, true));
                index += 2;
                continue;
            }
            b'[' => open.push((index, false)),
            b']' => {
                let Some((label_start, image)) = open.pop() else {
                    index += 1;
                    continue;
                };
                if bytes.get(index + 1) != Some(&b'(') {
                    index += 1;
                    continue;
                }
                let mut dest_start = index + 2;
                while dest_start < bytes.len() && matches!(bytes[dest_start], b' ' | b'\t') {
                    dest_start += 1;
                }
                let angle = bytes.get(dest_start) == Some(&b'<');
                let (dest_end, close_at) = if angle {
                    let mut cursor = dest_start + 1;
                    while cursor < bytes.len() && bytes[cursor] != b'>' {
                        if bytes[cursor] == b'\\' {
                            cursor += 1;
                        }
                        cursor += 1;
                    }
                    if cursor >= bytes.len() {
                        index += 1;
                        continue;
                    }
                    let close = cursor + 1;
                    (Some(cursor), close)
                } else {
                    let mut cursor = dest_start;
                    let mut depth = 0usize;
                    while cursor < bytes.len() {
                        match bytes[cursor] {
                            b'\\' => {
                                cursor += 1;
                            }
                            b'(' => depth += 1,
                            b')' => {
                                if depth == 0 {
                                    break;
                                }
                                depth -= 1;
                            }
                            b' ' | b'\t' => break,
                            _ => {}
                        }
                        cursor += 1;
                    }
                    (Some(cursor), cursor)
                };
                let mut after = close_at;
                while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
                    after += 1;
                }
                if bytes.get(after) != Some(&b')') {
                    index += 1;
                    continue;
                }
                let label_end = index;
                let raw_text_start = label_start + if image { 2 } else { 1 };
                if raw_text_start > label_end {
                    index = after + 1;
                    continue;
                }
                let raw_text = text[raw_text_start..label_end].to_string();
                let raw_dest_inner = match dest_end {
                    Some(end) => text[dest_start..end].to_string(),
                    None => text[dest_start..close_at].to_string(),
                };
                let mut raw_dest = raw_dest_inner;
                if angle {
                    raw_dest = raw_dest.strip_prefix('<').unwrap_or(&raw_dest).to_string();
                }
                if !raw_text.is_empty() && !raw_dest.is_empty() {
                    candidates.push(LinkCandidate {
                        start: label_start,
                        end: after + 1,
                        rawText: raw_text,
                        rawDest: raw_dest,
                        angle,
                        image,
                    });
                    open.clear();
                    index = after + 1;
                    continue;
                }
                index += 1;
                continue;
            }
            _ => {}
        }
        index += 1;
    }
    candidates
}

pub fn walk_link_candidates(text: &str) -> Vec<LinkCandidate> {
    if !text.contains(INLINE_LINK_MARK) {
        return Vec::new();
    }
    if !text.contains('\n') {
        return walk_line_candidates(text);
    }
    let mut candidates = Vec::new();
    let mut line_offset = 0usize;
    for line in text.split('\n') {
        if line.contains(INLINE_LINK_MARK) {
            for candidate in walk_line_candidates(line) {
                candidates.push(LinkCandidate {
                    start: candidate.start + line_offset,
                    end: candidate.end + line_offset,
                    ..candidate
                });
            }
        }
        line_offset += line.len() + 1;
    }
    candidates
}

fn text_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn classify_link_candidate(
    candidate: &LinkCandidate,
    attachment_kind_for: Option<&AttachmentKindSource>,
) -> Option<InlineLinkMatch> {
    let (start, end, raw_text, raw_dest, angle, image) = (
        candidate.start,
        candidate.end,
        candidate.rawText.as_str(),
        candidate.rawDest.as_str(),
        candidate.angle,
        candidate.image,
    );
    if image && !raw_dest.starts_with(QUOTE_LINK_BASE) && !raw_dest.starts_with(PASTED_TEXT_LINK_BASE) {
        return None;
    }
    if let Some(ref_id) = raw_dest.strip_prefix(BROWSER_REFERENCE_LINK_BASE) {
        if !isBrowserReferenceId(&json!(ref_id)) {
            return None;
        }
        return Some(InlineLinkMatch::BrowserReference {
            start,
            end,
            attrs: json!({ "refId": ref_id, "label": unescape_link_text(raw_text) }),
            raw_dest: raw_dest.to_string(),
        });
    }
    if raw_dest.starts_with(ATTACHMENT_LINK_BASE) && raw_dest.len() > ATTACHMENT_LINK_BASE.len() {
        let name = unescape_link_text(raw_text);
        let att_id = &raw_dest[ATTACHMENT_LINK_BASE.len()..];
        let kind = attachment_kind_for
            .and_then(|source| source.get(att_id).cloned())
            .unwrap_or_else(|| if name.ends_with('/') { "folder".to_string() } else { "file".to_string() });
        return Some(InlineLinkMatch::Attachment {
            start,
            end,
            attrs: json!({ "attId": att_id, "name": name, "kind": kind }),
            raw_dest: raw_dest.to_string(),
        });
    }
    if raw_dest.starts_with(PASTED_TEXT_LINK_BASE) && raw_dest.len() > PASTED_TEXT_LINK_BASE.len() {
        return Some(InlineLinkMatch::PastedText {
            start: if image { start + 1 } else { start },
            end,
            attrs: json!({ "text": decode_uri_component_or_raw(&raw_dest[PASTED_TEXT_LINK_BASE.len()..]) }),
            raw_dest: raw_dest.to_string(),
        });
    }
    if raw_dest.starts_with(QUOTE_LINK_BASE) && raw_dest.len() > QUOTE_LINK_BASE.len() {
        let (text, comment, source) = decode_quote_attrs(&raw_dest[QUOTE_LINK_BASE.len()..]);
        let mut attrs = serde_json::Map::new();
        attrs.insert("text".into(), json!(text));
        attrs.insert("comment".into(), json!(comment));
        attrs.insert("source".into(), json!(source));
        return Some(InlineLinkMatch::Quote {
            start,
            end,
            attrs: serde_json::Value::Object(attrs),
            raw_dest: raw_dest.to_string(),
        });
    }
    if raw_dest.starts_with("http://") || raw_dest.starts_with("https://") {
        let href = unescape_http_link_dest(raw_dest, angle)?;
        let label = unescape_link_text(raw_text);
        if label.is_empty() || text_len(&label) > MAX_LINK_LABEL_LENGTH {
            return None;
        }
        let url = parse_http_url(&href)?;
        return Some(InlineLinkMatch::Link {
            start,
            end,
            attrs: LinkAttrs {
                href,
                label,
                kind: link_kind_for_url(&url),
                custom_label: Some(true),
            },
            raw_dest: raw_dest.to_string(),
        });
    }
    let kind = classify_mention_href(raw_dest)?;
    let attrs = match kind {
        "skill" => {
            let (name, path) = decode_skill_wire(&raw_dest[crate::packages::app_composer::src::model::wire_codec::SKILL_LINK_BASE.len()..]);
            json!({ "kind": kind, "name": name, "path": path })
        }
        "session" => {
            let session = decode_session_mention_pub(raw_dest)?;
            json!({ "kind": kind, "name": unescape_link_text(raw_text), "path": session })
        }
        _ => json!({ "kind": kind, "name": unescape_link_text(raw_text), "path": unescape_link_dest(raw_dest, angle) }),
    };
    Some(InlineLinkMatch::Mention { start, end, attrs, raw_dest: raw_dest.to_string() })
}

/// `decodeQuoteAttrs` from the TS wire codec (text / `?source=` / `?comment=`).
pub fn decode_quote_attrs(encoded: &str) -> (String, String, String) {
    let source_at = encoded.find("?source=");
    let comment_at = encoded.find("?comment=");
    let first_param = [source_at, comment_at].into_iter().flatten().min();
    let text = decode_uri_component_or_raw(match first_param {
        Some(at) => &encoded[..at],
        None => encoded,
    });
    // Each parameter runs to the next known marker (or the end), exactly like
    // the TS `sourceAt + '?source='.length` .. `commentAt > sourceAt ? commentAt : encoded.length`.
    let source = source_at
        .map(|at| {
            let end = comment_at.filter(|c| *c > at).unwrap_or(encoded.len());
            decode_uri_component_or_raw(&encoded[at + "?source=".len()..end])
        })
        .unwrap_or_default();
    let comment = comment_at
        .map(|at| {
            let end = source_at.filter(|s| *s > at).unwrap_or(encoded.len());
            decode_uri_component_or_raw(&encoded[at + "?comment=".len()..end])
        })
        .unwrap_or_default();
    (text, comment, source)
}

pub fn decode_session_mention_pub(dest: &str) -> Option<String> {
    if let Some(rest) = dest.strip_prefix(crate::packages::app_composer::src::model::wire_codec::LEGACY_SESSION_LINK_BASE) {
        let segments: Vec<String> = rest.split('/').map(decode_uri_component_or_raw).collect();
        if segments.len() == 2 && segments.iter().all(|s| !s.is_empty() && !s.contains('/')) {
            return Some(segments[1].clone());
        }
        return None;
    }
    let tail = dest.strip_prefix(SESSION_LINK_PREFIX)?;
    if tail.is_empty() || tail.contains(['/', '?', '#']) {
        return None;
    }
    let session_id = decode_uri_component_or_raw(tail);
    if session_id.is_empty() || session_id.contains('/') {
        None
    } else {
        Some(session_id)
    }
}

fn scan_escaped_block_links(text: &str) -> Vec<InlineLinkMatch> {
    let mut matches = Vec::new();
    if !text.contains(QUOTE_LINK_BASE) && !text.contains(PASTED_TEXT_LINK_BASE) {
        return matches;
    }
    let chars: Vec<char> = text.chars().collect();
    let byte_at: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    let len = chars.len();
    let mut closes: Vec<i64> = vec![-1; len + 1];
    let mut i = len as i64 - 1;
    while i >= 0 {
        let ch = chars[i as usize];
        let at = i as usize;
        if ch == ']' {
            closes[at] = i;
        } else if ch == '\\' {
            if at + 1 < len && !matches!(chars[at + 1], '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                closes[at] = closes[at + 2];
            }
        } else if ch != '[' && ch != '\n' {
            closes[at] = closes[at + 1];
        }
        i -= 1;
    }
    let mut backslashes = 0usize;
    let mut destination_end = 0usize;
    let mut i = 0usize;
    while i < len {
        let ch = chars[i];
        if ch == '\\' {
            backslashes += 1;
            i += 1;
            continue;
        }
        let escaped = backslashes % 2 == 1;
        backslashes = 0;
        if ch != '[' {
            i += 1;
            continue;
        }
        let close = closes[i + 1];
        if close == -1 {
            i += 1;
            continue;
        }
        let close = close as usize;
        let byte_close = byte_at[close];
        let base = if text[byte_close..].starts_with(&format!("]({QUOTE_LINK_BASE}")) {
            Some(QUOTE_LINK_BASE)
        } else if text[byte_close..].starts_with(&format!("]({PASTED_TEXT_LINK_BASE}")) {
            Some(PASTED_TEXT_LINK_BASE)
        } else {
            None
        };
        let Some(base) = base else {
            i += 1;
            continue;
        };
        let start = close + 2;
        let payload_start = start + base.chars().count();
        if destination_end < payload_start {
            destination_end = payload_start;
            while destination_end < len && !chars[destination_end].is_whitespace() && chars[destination_end] != ')' {
                destination_end += 1;
            }
        }
        if destination_end == payload_start || chars.get(destination_end) != Some(&')') {
            i += 1;
            continue;
        }
        let raw_dest: String = chars[start..destination_end].iter().collect();
        let end_byte = if destination_end + 1 < len {
            byte_at[destination_end + 1]
        } else {
            text.len()
        };
        if escaped && base == PASTED_TEXT_LINK_BASE {
            matches.push(InlineLinkMatch::PastedText {
                start: byte_at[i],
                end: end_byte,
                attrs: json!({ "text": decode_uri_component_or_raw(&raw_dest[base.len()..]) }),
                raw_dest,
            });
        } else if escaped {
            let (text_value, comment, source) = decode_quote_attrs(&raw_dest[QUOTE_LINK_BASE.len()..]);
            matches.push(InlineLinkMatch::Quote {
                start: byte_at[i.saturating_sub(1)],
                end: end_byte,
                attrs: json!({ "text": text_value, "comment": comment, "source": source }),
                raw_dest,
            });
        }
        i = destination_end + 1;
    }
    matches
}

pub fn collect_inline_link_matches(
    text: &str,
    attachment_kind_for: Option<&AttachmentKindSource>,
) -> Vec<InlineLinkMatch> {
    let mut matches: Vec<InlineLinkMatch> = Vec::new();
    for candidate in walk_link_candidates(text) {
        if let Some(found) = classify_link_candidate(&candidate, attachment_kind_for) {
            matches.push(found);
        }
    }
    matches.extend(scan_escaped_block_links(text));
    matches.sort_by_key(InlineLinkMatch::start);
    matches
}

/// Replaces bare `kimi-code://sessions/<id>` URLs that are not already inside a
/// markdown link with a serialized session mention.
pub fn link_bare_session_urls(text: &str, session_title: impl Fn(&str) -> String) -> String {
    if !text.contains(SESSION_LINK_PREFIX) {
        return text.to_string();
    }
    let links = walk_link_candidates(text);
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let rest = &text[cursor..];
        if let Some(url_rest) = rest.strip_prefix(SESSION_LINK_PREFIX) {
            let id_len = url_rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
                .count();
            let preceded_by_word = cursor > 0
                && (bytes[cursor - 1].is_ascii_alphanumeric() || bytes[cursor - 1] == b'_');
            let following = url_rest.as_bytes().get(id_len).copied();
            let followed_by_word = following.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'/' || b == b'%' || b == b'?' || b == b'#' || b == b'-');
            if id_len > 0 && !preceded_by_word && !followed_by_word {
                let session_id = &url_rest[..id_len];
                let url_len = SESSION_LINK_PREFIX.len() + id_len;
                let in_link = links.iter().any(|link| cursor < link.end && cursor + url_len > link.start);
                if in_link {
                    out.push_str(&text[cursor..cursor + url_len]);
                } else {
                    out.push_str(&format!(
                        "[{}]({}{})",
                        escape_link_text(&session_title(session_id)),
                        SESSION_LINK_PREFIX,
                        session_id
                    ));
                }
                cursor += url_len;
                continue;
            }
        }
        let next = rest.chars().next().unwrap_or_default();
        out.push(next);
        cursor += next.len_utf8();
    }
    out
}

pub fn parse_mention_links(text: &str) -> Vec<MentionLinkMatch> {
    collect_inline_link_matches(text, None)
        .into_iter()
        .filter_map(|matched| match matched {
            InlineLinkMatch::Mention { start, end, attrs, raw_dest } => {
                Some(MentionLinkMatch { start, end, attrs, rawDest: raw_dest })
            }
            _ => None,
        })
        .collect()
}

fn attachment_quote_match(
    matched: &InlineLinkMatch,
    attachment_kind_for: Option<&AttachmentKindSource>,
) -> Option<InlineLinkMatch> {
    let (start, end, attrs) = match matched {
        InlineLinkMatch::Quote { start, end, attrs, .. } => (*start, *end, attrs),
        _ => return None,
    };
    let source = attrs.get("source").and_then(serde_json::Value::as_str).unwrap_or("");
    let text = attrs.get("text").and_then(serde_json::Value::as_str).unwrap_or("");
    if !source.is_empty() || !text.contains(ATTACHMENT_LINK_BASE) {
        return None;
    }
    let candidates = walk_link_candidates(text);
    if candidates.len() != 1 {
        return None;
    }
    let candidate = &candidates[0];
    if candidate.start != 0 || candidate.end != text.len() {
        return None;
    }
    let attachment = classify_link_candidate(candidate, attachment_kind_for)?;
    let InlineLinkMatch::Attachment { attrs: mut attachment_attrs, raw_dest, .. } = attachment else {
        return None;
    };
    if let (Some(comment), Some(object)) = (
        attrs.get("comment").and_then(serde_json::Value::as_str),
        attachment_attrs.as_object_mut(),
    ) {
        if !comment.is_empty() {
            object.insert("comment".into(), json!(comment));
        }
    }
    Some(InlineLinkMatch::Attachment { start, end, attrs: attachment_attrs, raw_dest })
}

pub fn parse_attachment_links(text: &str) -> Vec<AttachmentLinkMatch> {
    if !text.contains(COMPOSER_LINK_SCHEME) {
        return Vec::new();
    }
    collect_inline_link_matches(text, None)
        .into_iter()
        .map(|matched| attachment_quote_match(&matched, None).unwrap_or(matched))
        .filter_map(|matched| match matched {
            InlineLinkMatch::Attachment { start, end, attrs, raw_dest } => {
                Some(AttachmentLinkMatch { start, end, attrs, rawDest: raw_dest })
            }
            _ => None,
        })
        .collect()
}

pub fn parse_quote_links(text: &str) -> Vec<QuoteLinkMatch> {
    if !text.contains(QUOTE_LINK_BASE) {
        return Vec::new();
    }
    collect_inline_link_matches(text, None)
        .into_iter()
        .filter_map(|matched| match matched {
            InlineLinkMatch::Quote { start, end, attrs, raw_dest } => {
                Some(QuoteLinkMatch { start, end, attrs, rawDest: raw_dest })
            }
            _ => None,
        })
        .collect()
}

pub fn parse_pasted_text_links(text: &str) -> Vec<PastedTextLinkMatch> {
    if !text.contains(PASTED_TEXT_LINK_BASE) {
        return Vec::new();
    }
    collect_inline_link_matches(text, None)
        .into_iter()
        .flat_map(|matched| match matched {
            InlineLinkMatch::PastedText { start, end, attrs, .. } => {
                vec![PastedTextLinkMatch { start, end, attrs }]
            }
            _ => vec![],
        })
        .collect()
}

pub fn expand_pasted_text_links(text: &str) -> String {
    let matches = parse_pasted_text_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    for matched in matches {
        out.push_str(&text[cursor..matched.start]);
        out.push_str(matched.attrs.get("text").and_then(serde_json::Value::as_str).unwrap_or(""));
        cursor = matched.end;
    }
    out.push_str(&text[cursor..]);
    out
}

pub fn split_mention_segments(text: &str) -> Vec<MentionSegment> {
    let matches = parse_mention_links(text);
    if matches.is_empty() {
        return vec![MentionSegment::Text(text.to_string())];
    }
    let mut segments = Vec::new();
    let mut cursor = 0usize;
    for matched in matches {
        if matched.start > cursor {
            segments.push(MentionSegment::Text(text[cursor..matched.start].to_string()));
        }
        segments.push(MentionSegment::Mention { attrs: matched.attrs, raw_dest: matched.rawDest });
        cursor = matched.end;
    }
    if cursor < text.len() {
        segments.push(MentionSegment::Text(text[cursor..].to_string()));
    }
    segments
}

pub fn parse_browser_reference_links(text: &str) -> Vec<(usize, usize, serde_json::Value)> {
    if !text.contains(BROWSER_REFERENCE_LINK_BASE) {
        return Vec::new();
    }
    collect_inline_link_matches(text, None)
        .into_iter()
        .filter_map(|matched| match matched {
            InlineLinkMatch::BrowserReference { start, end, attrs, .. } => Some((start, end, attrs)),
            _ => None,
        })
        .collect()
}

pub fn split_inline_segments(
    text: &str,
    attachment_kind_for: Option<&AttachmentKindSource>,
) -> Vec<InlineSegment> {
    let matches = collect_inline_link_matches(text, attachment_kind_for);
    if matches.is_empty() {
        return vec![InlineSegment::Text(text.to_string())];
    }
    let mut segments = Vec::new();
    let mut cursor = 0usize;
    for original in matches {
        let matched = attachment_quote_match(&original, attachment_kind_for).unwrap_or(original);
        let (matched_start, matched_end) = (matched.start(), matched.end());
        if matched_start > cursor {
            segments.push(InlineSegment::Text(text[cursor..matched_start].to_string()));
        }
        match matched {
            InlineLinkMatch::Mention { attrs, raw_dest, .. } => segments.push(InlineSegment::Mention { attrs, raw_dest }),
            InlineLinkMatch::BrowserReference { attrs, raw_dest, .. } => segments.push(InlineSegment::BrowserReference { attrs, raw_dest }),
            InlineLinkMatch::Attachment { attrs, raw_dest, .. } => segments.push(InlineSegment::Attachment { attrs, raw_dest }),
            InlineLinkMatch::PastedText { attrs, raw_dest, .. } => segments.push(InlineSegment::PastedText { attrs, raw_dest }),
            InlineLinkMatch::Link { attrs, raw_dest, .. } => segments.push(InlineSegment::Link { attrs, raw_dest }),
            InlineLinkMatch::Quote { attrs, raw_dest, .. } => segments.push(InlineSegment::Quote { attrs, raw_dest }),
        }
        cursor = matched_end;
    }
    if cursor < text.len() {
        segments.push(InlineSegment::Text(text[cursor..].to_string()));
    }
    segments
}

fn attachment_match_json(attrs: &serde_json::Value, name: &str, comment: Option<&str>) -> String {
    let mut text = name.to_string();
    if let Some(comment) = comment {
        text.push('\n');
        text.push_str(comment);
    }
    text
}

pub fn rewrite_attachment_links_for_submit(
    text: &str,
    file_att_ids: &[String],
    media_att_ids: &[String],
    opts: Option<&RewriteAttachmentLinksOptions>,
) -> String {
    let matches = parse_attachment_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let file_index: std::collections::HashMap<&str, usize> = file_att_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index + 1))
        .collect();
    let media_index: std::collections::HashMap<&str, usize> = media_att_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index + 1))
        .collect();
    let mut out = String::new();
    let mut cursor = 0usize;
    for matched in matches {
        out.push_str(&text[cursor..matched.start]);
        cursor = matched.end;
        let att_id = matched.attrs.get("attId").and_then(serde_json::Value::as_str).unwrap_or("");
        let name = matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        let kind = matched.attrs.get("kind").and_then(serde_json::Value::as_str).unwrap_or("file");
        let comment = matched.attrs.get("comment").and_then(serde_json::Value::as_str);
        let folder_path = if kind == "folder" {
            opts.and_then(|o| o.resolveFolder.as_ref()).and_then(|map| map.get(att_id)).cloned()
        } else {
            None
        };
        if let Some(folder_path) = folder_path {
            let is_root = folder_path == "/" || is_drive_root(&folder_path);
            let label = if is_root {
                let trimmed = &folder_path[..folder_path.len().saturating_sub(1)];
                if trimmed.is_empty() { "/".to_string() } else { trimmed.to_string() }
            } else if let Some(stripped) = name.strip_suffix('/') {
                stripped.to_string()
            } else {
                name.to_string()
            };
            out.push_str(&serialize_folder_mention(&label, &folder_path));
            continue;
        }
        if let Some(index) = file_index.get(att_id) {
            out.push_str(&serialize_attachment(index.to_string().as_str(), name, comment));
            continue;
        }
        if let Some(index) = media_index.get(att_id) {
            let media_name = opts
                .and_then(|o| o.resolveMediaName.as_ref())
                .and_then(|map| map.get(att_id))
                .cloned()
                .unwrap_or_else(|| name.to_string());
            out.push_str(&serialize_attachment(format!("m{index}").as_str(), &media_name, comment));
            continue;
        }
        out.push_str(&attachment_match_json(&matched.attrs, name, comment));
    }
    out.push_str(&text[cursor..]);
    out
}

fn is_drive_root(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\')
}

pub fn serialize_folder_mention(name: &str, path: &str) -> String {
    format!("[{}]({})", escape_link_text(name), crate::packages::app_composer::src::model::link_codec::escape_link_dest(path))
}

pub fn serialize_attachment(att_id: &str, name: &str, comment: Option<&str>) -> String {
    let text = format!("[{}]({}{})", escape_link_text(name), ATTACHMENT_LINK_BASE, att_id);
    match comment.filter(|value| !value.is_empty()) {
        Some(comment) => format!("[{}]({}{}?comment={})", escape_link_text(&text), QUOTE_LINK_BASE, crate::packages::app_composer::src::model::wire_codec::encode_wire_component(&text), crate::packages::app_composer::src::model::wire_codec::encode_wire_component(comment)),
        None => text,
    }
}

pub fn offset_attachment_link_indices(text: &str, file_offset: usize, media_offset: usize) -> String {
    if file_offset == 0 && media_offset == 0 {
        return text.to_string();
    }
    let matches = parse_attachment_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    for matched in matches {
        let att_id = matched.attrs.get("attId").and_then(serde_json::Value::as_str).unwrap_or("");
        let name = matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        let mut rewritten: Option<String> = None;
        let mut rewritten_name = name.to_string();
        if file_offset > 0 && is_positive_index(att_id) {
            rewritten = Some((att_id.parse::<u64>().unwrap_or(0) + file_offset as u64).to_string());
        } else if media_offset > 0 {
            if let Some(rest) = att_id.strip_prefix('m') {
                if is_positive_index(rest) {
                    let current = rest.parse::<u64>().unwrap_or(0);
                    let next = current + media_offset as u64;
                    rewritten = Some(format!("m{next}"));
                    let suffix = format!(" {current}");
                    if let Some(head) = name.strip_suffix(&suffix) {
                        rewritten_name = format!("{head} {next}");
                    }
                }
            }
        }
        let Some(rewritten) = rewritten else {
            continue;
        };
        out.push_str(&text[cursor..matched.start]);
        cursor = matched.end;
        let comment = matched.attrs.get("comment").and_then(serde_json::Value::as_str);
        out.push_str(&serialize_attachment(&rewritten, &rewritten_name, comment));
    }
    out.push_str(&text[cursor..]);
    out
}

fn is_positive_index(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty() && bytes[0].is_ascii_digit() && bytes[0] != b'0' && bytes.iter().all(u8::is_ascii_digit)
}

pub fn strip_attachment_links(text: &str, escape_name: Option<&dyn Fn(&str) -> String>) -> String {
    let matches = parse_attachment_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    for matched in matches {
        let name = matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        let comment = matched.attrs.get("comment").and_then(serde_json::Value::as_str);
        let label = attachment_match_json(&matched.attrs, name, comment);
        out.push_str(&text[cursor..matched.start]);
        match escape_name {
            Some(escape) => out.push_str(&escape(&label)),
            None => out.push_str(&label),
        }
        cursor = matched.end;
    }
    out.push_str(&text[cursor..]);
    out
}

pub fn degrade_foreign_attachment_links(text: &str, known_att_ids: &std::collections::HashSet<String>) -> String {
    let matches = parse_attachment_links(text);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    for matched in matches {
        let att_id = matched.attrs.get("attId").and_then(serde_json::Value::as_str).unwrap_or("");
        if known_att_ids.contains(att_id) {
            continue;
        }
        let name = matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        let comment = matched.attrs.get("comment").and_then(serde_json::Value::as_str);
        out.push_str(&text[cursor..matched.start]);
        out.push_str(&attachment_match_json(&matched.attrs, name, comment));
        cursor = matched.end;
    }
    out.push_str(&text[cursor..]);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextReplacement {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

pub fn attachment_link_removals(text: &str) -> Vec<TextReplacement> {
    if !text.contains(COMPOSER_LINK_SCHEME) {
        return Vec::new();
    }
    parse_attachment_links(text)
        .into_iter()
        .map(|matched| {
            let name = matched.attrs.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
            let comment = matched.attrs.get("comment").and_then(serde_json::Value::as_str);
            let replacement = match comment {
                Some(comment) => format!("{name}\n{comment}"),
                None => String::new(),
            };
            TextReplacement { start: matched.start, end: matched.end, text: replacement }
        })
        .collect()
}

pub fn replace_with_source_map(text: &str, replacements: &[TextReplacement]) -> String {
    if replacements.is_empty() {
        return text.to_string();
    }
    let mut sorted: Vec<&TextReplacement> = replacements.iter().collect();
    sorted.sort_by_key(|replacement| replacement.start);
    let mut out = String::new();
    let mut cursor = 0usize;
    for replacement in sorted {
        let start = replacement.start.min(text.len());
        if start < cursor {
            continue;
        }
        let end = replacement.end.min(text.len()).max(start);
        out.push_str(&text[cursor..start]);
        out.push_str(&replacement.text);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

pub fn remove_attachment_links(text: &str) -> String {
    let removals = attachment_link_removals(text);
    if removals.is_empty() {
        return text.to_string();
    }
    replace_with_source_map(text, &removals)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceMappedText {
    pub text: String,
    pub spans: Vec<(usize, usize, usize)>,
}

fn trim_spans(text: &str) -> Vec<TextReplacement> {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len().max(start);
    vec![
        TextReplacement { start: 0, end: start, text: String::new() },
        TextReplacement { start: end, end: text.len(), text: String::new() },
    ]
}

pub fn submit_normalized_text(text: &str) -> SourceMappedText {
    let spans = trim_spans(text);
    let from = spans[0].end;
    let core_end = spans.get(1).map(|span| span.start).unwrap_or(text.len());
    let removals = attachment_link_removals(&text[from..core_end]);
    let mut all = spans;
    for removal in removals {
        all.push(TextReplacement { start: removal.start + from, end: removal.end + from, text: removal.text });
    }
    let out = replace_with_source_map(text, &all);
    SourceMappedText { text: out, spans: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_len16(value: &str) -> usize {
        value.encode_utf16().count()
    }

    #[core::prelude::v1::test]
    fn walks_inline_link_candidates() {
        let candidates = walk_line_candidates("a [b](c) d");
        assert_eq!(candidates.len(), 1);
        let candidate = &candidates[0];
        assert_eq!(candidate.start, 2);
        assert_eq!(candidate.end, 8);
        assert_eq!(candidate.rawText, "b");
        assert_eq!(candidate.rawDest, "c");
        assert!(!candidate.angle && !candidate.image);
        let nested = walk_line_candidates("[[a]](x(y))");
        assert_eq!(nested.len(), 1);
        assert_eq!(nested[0].rawText, "[a]");
        assert_eq!(nested[0].rawDest, "x(y)");
        let angle = walk_line_candidates("[a](<x y>)");
        assert_eq!(angle[0].rawDest, "x y");
        assert!(angle[0].angle);
        let image = walk_line_candidates("![alt](kimi-code-composer://pasted-text/x)");
        assert!(image[0].image);
        assert_eq!(image[0].rawText, "alt");
        assert!(walk_line_candidates("[a] (b)").is_empty());
        assert!(walk_line_candidates("[a](b").is_empty());
        assert!(walk_line_candidates("no mark here").is_empty());
    }

    #[core::prelude::v1::test]
    fn parses_mentions_attachments_quotes_and_pasted_text() {
        let mention = parse_mention_links("[n](kimi-code://skill/sk?path=p%2Fq)");
        assert_eq!(mention.len(), 1);
        assert_eq!(mention[0].attrs["name"], json!("sk"));
        assert_eq!(mention[0].attrs["path"], json!("p/q"));
        let session = parse_mention_links("[title](kimi-code://sessions/abc)");
        assert_eq!(session[0].attrs["path"], json!("abc"));

        let attachments = parse_attachment_links("[f.txt](kimi-code-composer://attachments/a1)");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].attrs["kind"], json!("file"));
        let folder = parse_attachment_links("[dir/](kimi-code-composer://attachments/a2)");
        assert_eq!(folder[0].attrs["kind"], json!("folder"));

        let quoted = format!(
            "[q](kimi-code-composer://quote/{}?comment=c)",
            crate::packages::app_composer::src::model::wire_codec::encode_wire_component("hello")
        );
        let quotes = parse_quote_links(&quoted);
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].attrs["text"], json!("hello"));
        assert_eq!(quotes[0].attrs["comment"], json!("c"));

        let pasted = format!("[x]({}xyz)", PASTED_TEXT_LINK_BASE);
        let matches = parse_pasted_text_links(&pasted);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].attrs["text"], json!("xyz"));
        assert_eq!(expand_pasted_text_links(&pasted), "xyz");
    }

    #[core::prelude::v1::test]
    fn parses_http_links_and_browser_references() {
        let link = parse_quote_links("[l](https://example.com/x)");
        assert!(link.is_empty());
        let segments = split_inline_segments("see [l](https://example.com/x) end", None);
        assert_eq!(segments.len(), 3);
        match &segments[1] {
            InlineSegment::Link { attrs, .. } => {
                assert_eq!(attrs.label, "l");
                assert_eq!(attrs.kind, "web");
                assert_eq!(attrs.custom_label, Some(true));
            }
            other => panic!("unexpected {other:?}"),
        }
        let refs = parse_browser_reference_links("[B](kimi-code-composer://browser-references/r1)");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].2["refId"], json!("r1"));
        assert_eq!(refs[0].2["label"], json!("B"));
    }

    #[core::prelude::v1::test]
    fn links_bare_session_urls_outside_links() {
        let out = link_bare_session_urls("go kimi-code://sessions/abc now", |id| format!("T{id}"));
        assert_eq!(out, "go [Tabc](kimi-code://sessions/abc) now");
        let inside = "[keep](kimi-code://sessions/abc)";
        assert_eq!(link_bare_session_urls(inside, |id| id.to_string()), inside);
        assert_eq!(link_bare_session_urls("xkimi-code://sessions/abc", |id| id.to_string()), "xkimi-code://sessions/abc");
    }

    #[core::prelude::v1::test]
    fn splits_mention_segments() {
        let segments = split_mention_segments("a [n](kimi-code://skill/sk) b");
        assert_eq!(segments.len(), 3);
        assert!(matches!(&segments[0], MentionSegment::Text(t) if t == "a "));
        assert!(matches!(&segments[1], MentionSegment::Mention { .. }));
        assert!(matches!(&segments[2], MentionSegment::Text(t) if t == " b"));
        assert_eq!(split_mention_segments("plain"), vec![MentionSegment::Text("plain".into())]);
    }

    #[core::prelude::v1::test]
    fn rewrites_strips_and_offsets_attachment_links() {
        let text = "x [f](kimi-code-composer://attachments/a1) y [g](kimi-code-composer://attachments/a2)";
        let rewritten = rewrite_attachment_links_for_submit(text, &["a2".to_string()], &["a1".to_string()], None);
        assert!(rewritten.contains("[f](kimi-code-composer://attachments/m1)"));
        assert!(rewritten.contains("[g](kimi-code-composer://attachments/1)"));

        let stripped = strip_attachment_links(text, None);
        assert_eq!(stripped, "x f y g");

        let indexed = "[a](kimi-code-composer://attachments/1) [b](kimi-code-composer://attachments/m1)";
        let offset = offset_attachment_link_indices(indexed, 2, 1);
        assert!(offset.contains("attachments/3"));
        assert!(offset.contains("attachments/m2"));

        let removals = attachment_link_removals(text);
        assert_eq!(removals.len(), 2);
        assert_eq!(remove_attachment_links(text), "x  y ");
        let normalized = submit_normalized_text("  hi [f](kimi-code-composer://attachments/a1)  ");
        assert_eq!(normalized.text, "hi ");
    }
}
