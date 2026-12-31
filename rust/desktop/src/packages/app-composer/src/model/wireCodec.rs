//! Port of `packages/app-composer/src/model/wireCodec.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn encode_wire_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        let code = ch as u32;
        if code > 0x7f || ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", code));
        }
    }
    out
}

pub fn serialize_path_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest_path = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest_path)
    )
}

pub fn truncate_chars_ellipsis(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    if max == 0 {
        return "…".to_string();
    }
    let head: String = chars[..max - 1].iter().collect();
    format!("{head}…")
}

pub fn truncate_mention_name(name: &str) -> String {
    truncate_mention_name_to(name, 32)
}

pub const PASTED_TEXT_MIN_CHARS: usize = 2_000;

pub const PASTED_TEXT_MIN_LINES: usize = 40;

pub const PASTED_TEXT_LABEL_MAX: usize = 24;

pub const QUOTE_LABEL_MAX: usize = 12;

#[derive(Clone, Debug)]
pub enum InlinePillKind {
    Pasted(String),
    Quote {
        text: String,
        comment: String,
        source: String,
    },
    BrowserReference {
        ref_id: String,
        label: String,
    },
}

#[derive(Clone, Debug)]
pub struct InlinePillEntry {
    pub anchor: usize,
    pub kind: InlinePillKind,
}

pub fn pasted_text_line_count(text: &str) -> usize {
    1 + text.bytes().filter(|&b| b == b'\n').count()
}

pub fn is_long_pasted_text(text: &str) -> bool {
    if text.encode_utf16().count() >= PASTED_TEXT_MIN_CHARS {
        return true;
    }
    pasted_text_line_count(text) >= PASTED_TEXT_MIN_LINES
}

pub fn quote_pill_label(text: &str) -> String {
    let first = text
        .split('\n')
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if first.is_empty() {
        "…".to_string()
    } else {
        truncate_chars_ellipsis(first, QUOTE_LABEL_MAX)
    }
}

pub fn pasted_text_pill_label(text: &str) -> String {
    let Some(start) = text.find(|c: char| !c.is_whitespace()) else {
        return "…".to_string();
    };
    let line_end = text[start..]
        .find('\n')
        .map(|i| start + i)
        .unwrap_or(text.len());
    let scan_end = line_end.min(start + PASTED_TEXT_LABEL_MAX * 8);
    let head = text[start..scan_end].trim_end();
    let chars: Vec<char> = head.chars().collect();
    if chars.len() <= PASTED_TEXT_LABEL_MAX && scan_end == line_end {
        head.to_string()
    } else {
        let keep: String = chars[..PASTED_TEXT_LABEL_MAX - 1].iter().collect();
        format!("{keep}…")
    }
}

pub fn serialize_browser_reference_wire(label: &str, ref_id: &str) -> String {
    format!(
        "[{}](kimi-code-composer://browser-references/{})",
        escape_link_text(label),
        encode_wire_component(ref_id)
    )
}

/// `serializeBrowserReference(attrs)` from the TS wire codec.
pub fn serialize_browser_reference_attrs(attrs: &BrowserReferenceAttrs) -> String {
    serialize_browser_reference_wire(&attrs.label, &attrs.refId)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserReferenceAttrs {
    pub refId: String,
    pub label: String,
}

pub fn expand_inline_pills(text: &str, entries: &[InlinePillEntry]) -> String {
    if entries.is_empty() {
        return text.to_string();
    }
    let mut sorted: Vec<&InlinePillEntry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.anchor);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for entry in sorted {
        let mut anchor = entry.anchor.min(text.len());
        while anchor > cursor && !text.is_char_boundary(anchor) {
            anchor -= 1;
        }
        let anchor = anchor.max(cursor);
        out.push_str(&text[cursor..anchor]);
        out.push_str(&inline_pill_wire(&entry.kind));
        cursor = anchor;
    }
    out.push_str(&text[cursor..]);
    out
}

pub fn extract_inline_pills(text: &str) -> (String, Vec<InlinePillEntry>, Vec<(String, String, String)>) {
    let mut cleaned = String::with_capacity(text.len());
    let mut pills = Vec::new();
    let mut skills = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < text.len() {
        if bytes[i] == b'[' {
            if let Some(rel) = text[i..].find("](") {
                let dest_start = i + rel + 2;
                if let Some(rel_end) = text[dest_start..].find(')') {
                    let dest_end = dest_start + rel_end;
                    let dest = &text[dest_start..dest_end];
                    let anchor = cleaned.len();
                    let mut consumed = true;
                    if let Some(enc) = dest.strip_prefix("kimi-code-composer://pasted-text/") {
                        let pasted = percent_decode(enc);
                        if !pasted.is_empty() {
                            pills.push(InlinePillEntry {
                                anchor,
                                kind: InlinePillKind::Pasted(pasted),
                            });
                        }
                    } else if let Some(enc) = dest.strip_prefix("kimi-code-composer://quote/") {
                        let (qtext, comment, source) = decode_quote_wire(enc);
                        pills.push(InlinePillEntry {
                            anchor,
                            kind: InlinePillKind::Quote {
                                text: qtext,
                                comment,
                                source,
                            },
                        });
                    } else if let Some(enc) = dest.strip_prefix("kimi-code-composer://browser-references/") {
                        let ref_id = percent_decode(enc);
                        if !ref_id.is_empty() {
                            pills.push(InlinePillEntry {
                                anchor,
                                kind: InlinePillKind::BrowserReference {
                                    ref_id,
                                    label: unescape_link_text(&text[i + 1..i + rel]),
                                },
                            });
                        }
                    } else if let Some(rest) = dest.strip_prefix("kimi-code://skill/") {
                        let (name, path) = decode_skill_wire(rest);
                        if !name.is_empty() {
                            skills.push((name, path, String::new()));
                        }
                    } else {
                        consumed = false;
                    }
                    if consumed {
                        i = dest_end + 1;
                        continue;
                    }
                }
            }
        }
        let ch_len = text[i..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        cleaned.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    (cleaned, pills, skills)
}

pub fn common_affix(a: &str, b: &str) -> (usize, usize) {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let mut pre = 0;
    while pre < ab.len().min(bb.len()) && ab[pre] == bb[pre] {
        pre += 1;
    }
    while pre > 0 && !a.is_char_boundary(pre) {
        pre -= 1;
    }
    let mut suf = 0;
    while suf < (ab.len() - pre).min(bb.len() - pre) && ab[ab.len() - 1 - suf] == bb[bb.len() - 1 - suf]
    {
        suf += 1;
    }
    while suf > 0 && !a.is_char_boundary(a.len() - suf) {
        suf -= 1;
    }
    while suf > 0 && !b.is_char_boundary(b.len() - suf) {
        suf -= 1;
    }
    (pre, suf)
}




pub fn truncate_mention_name_to(name: &str, cap: usize) -> String {
    let graphemes = super::graphemes::split_graphemes(name);
    if graphemes.len() <= cap {
        return name.to_string();
    }
    let dot = name.rfind('.').filter(|&d| d > 0);
    let ext_len = dot
        .map(|d| super::graphemes::split_graphemes(&name[d..]).len())
        .unwrap_or(0);
    let tail = ext_len + 4;
    if cap < 1 + tail {
        return super::graphemes::truncate_graphemes(name, cap);
    }
    let head_len = cap - 1 - tail;
    if head_len < 2 {
        return super::graphemes::truncate_graphemes(name, cap);
    }
    let head: String = graphemes[..head_len].concat();
    let tail_text: String = graphemes[graphemes.len() - tail..].concat();
    format!("{head}…{tail_text}")
}

pub fn serialize_pasted_text(text: &str) -> String {
    format!(
        "[{}](kimi-code-composer://pasted-text/{})",
        escape_link_text(&pasted_text_pill_label(text)),
        encode_wire_component(text)
    )
}

pub fn serialize_quote_wire(text: &str, comment: &str, source: &str) -> String {
    let mut dest = format!(
        "kimi-code-composer://quote/{}",
        encode_wire_component(text)
    );
    if !source.is_empty() {
        dest.push_str(&format!("?source={}", encode_wire_component(source)));
    }
    if !comment.is_empty() {
        dest.push_str(&format!("?comment={}", encode_wire_component(comment)));
    }
    format!("[{}]({})", escape_link_text(&quote_pill_label(text)), dest)
}

pub fn inline_pill_wire(kind: &InlinePillKind) -> String {
    match kind {
        InlinePillKind::Pasted(text) => serialize_pasted_text(text),
        InlinePillKind::Quote {
            text,
            comment,
            source,
        } => serialize_quote_wire(text, comment, source),
        InlinePillKind::BrowserReference { ref_id, label } => {
            serialize_browser_reference_wire(label, ref_id)
        }
    }
}

pub fn decode_quote_wire(enc: &str) -> (String, String, String) {
    let source_at = enc.find("?source=");
    let comment_at = enc.find("?comment=");
    let first = [source_at, comment_at].into_iter().flatten().min();
    let body = match first {
        Some(p) => &enc[..p],
        None => enc,
    };
    let text = percent_decode(body);
    let param = |marker: &str, at: Option<usize>, other: Option<usize>| -> String {
        match at {
            Some(a) => {
                let start = a + marker.len();
                let end = other.filter(|&o| o > a).unwrap_or(enc.len());
                percent_decode(&enc[start..end])
            }
            None => String::new(),
        }
    };
    let source = param("?source=", source_at, comment_at);
    let comment = param("?comment=", comment_at, source_at);
    (text, comment, source)
}

pub fn decode_skill_wire(rest: &str) -> (String, String) {
    let (name_enc, query) = match rest.find('?') {
        Some(q) => (&rest[..q], &rest[q + 1..]),
        None => (rest, ""),
    };
    let name = percent_decode(name_enc);
    let mut path = String::new();
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("path=") {
            path = percent_decode(v);
        }
    }
    (name, path)
}

pub fn serialize_file_mention(path: &str, is_folder: bool) -> String {
    let name = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .last()
        .unwrap_or(path);
    let dest = if is_folder && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!(
        "[{}]({})",
        escape_link_text(name),
        escape_link_dest(&dest)
    )
}

pub const SKILL_LINK_BASE: &str = "kimi-code://skill/";
pub const LEGACY_SESSION_LINK_BASE: &str = "kimi-code://session/";
pub const SESSION_LINK_PREFIX: &str = "kimi-code://sessions/";

fn legacy_session_id(segments: &[&str]) -> Option<String> {
    if segments.len() == 2 && segments.iter().all(|segment| !segment.is_empty() && !segment.contains('/')) {
        return Some(segments[1].to_string());
    }
    None
}

pub fn session_id_from_mention_path(path: &str) -> String {
    let segments: Vec<&str> = path.split('/').collect();
    legacy_session_id(&segments).unwrap_or_else(|| path.to_string())
}

fn is_all_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn has_uri_scheme(href: &str) -> bool {
    let bytes = href.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate().skip(1) {
        if *byte == b':' {
            return true;
        }
        if !(*byte).is_ascii_alphanumeric() && !matches!(*byte, b'+' | b'.' | b'-') {
            return false;
        }
        if index > 64 {
            return false;
        }
    }
    false
}

fn is_windows_drive(href: &str) -> bool {
    let bytes = href.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return false;
    }
    if matches!(bytes[2], b'\\' | b'/') {
        return true;
    }
    href.len() >= 5 && href[2..5].eq_ignore_ascii_case("%5c")
}

fn is_bare_file_line(href: &str) -> bool {
    let Some(colon) = href.rfind(':') else {
        return false;
    };
    let (prefix, digits) = (&href[..colon], &href[colon + 1..]);
    if !is_all_digits(digits) || prefix.is_empty() {
        return false;
    }
    if matches!(
        prefix,
        "Makefile"
            | "LICENSE"
            | "README"
            | "Dockerfile"
            | "Jenkinsfile"
            | "Vagrantfile"
            | "Gemfile"
            | "Rakefile"
            | "Procfile"
            | "BUILD"
            | "WORKSPACE"
    ) {
        return true;
    }
    if prefix.bytes().any(|b| matches!(b, b'/' | b'\\' | b':')) {
        return false;
    }
    let Some(dot) = prefix.rfind('.') else {
        return false;
    };
    let (stem, ext) = (&prefix[..dot], &prefix[dot + 1..]);
    !stem.is_empty()
        && !ext.is_empty()
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn decode_session_mention(dest: &str) -> Option<String> {
    if let Some(rest) = dest.strip_prefix(LEGACY_SESSION_LINK_BASE) {
        let segments: Vec<String> = rest
            .split('/')
            .map(|segment| super::link_codec::decode_uri_component_or_raw(segment))
            .collect();
        if segments.len() == 2
            && segments
                .iter()
                .all(|segment| !segment.is_empty() && !segment.contains('/'))
        {
            return Some(segments[1].clone());
        }
        return None;
    }
    let tail = dest.strip_prefix(SESSION_LINK_PREFIX)?;
    if tail.is_empty() || tail.contains(['/', '?', '#']) {
        return None;
    }
    let session_id = super::link_codec::decode_uri_component_or_raw(tail);
    if session_id.is_empty() || session_id.contains('/') {
        None
    } else {
        Some(session_id)
    }
}

pub fn classify_mention_href(href: &str) -> Option<&'static str> {
    if href.is_empty() {
        return None;
    }
    if href.starts_with(SKILL_LINK_BASE) && href.len() > SKILL_LINK_BASE.len() {
        return Some("skill");
    }
    if decode_session_mention(href).is_some() {
        return Some("session");
    }
    if href.starts_with('#') || href.starts_with('?') || href.starts_with("//") {
        return None;
    }
    if has_uri_scheme(href) && !is_windows_drive(href) && !is_bare_file_line(href) {
        return None;
    }
    if href.ends_with('/')
        || href.ends_with('\\')
        || href.len() >= 4
            && href[href.len() - 4..].eq_ignore_ascii_case("%5c")
    {
        Some("folder")
    } else {
        Some("file")
    }
}

fn action_cut(path: &str) -> Option<usize> {
    path.char_indices()
        .find(|(_, ch)| matches!(ch, '#' | '?'))
        .map(|(index, _)| index)
}

fn strip_line_suffix(path: &str) -> &str {
    let Some(colon) = path.rfind(':') else {
        return path;
    };
    if colon > 0 && is_all_digits(&path[colon + 1..]) {
        &path[..colon]
    } else {
        path
    }
}

pub fn mention_action_path(path: &str) -> String {
    let sliced = match action_cut(path) {
        Some(cut) if cut > 0 => &path[..cut],
        _ => path,
    };
    strip_line_suffix(sliced).to_string()
}

fn parse_positive_safe_line(digits: &str) -> Option<u64> {
    let value: u64 = digits.parse().ok()?;
    if value > 0 && value <= 9_007_199_254_740_991 {
        Some(value)
    } else {
        None
    }
}

pub fn mention_action_line(path: &str) -> Option<u64> {
    let cut = action_cut(path);
    let action_path = match cut {
        Some(index) if index > 0 => &path[..index],
        _ => path,
    };
    let colon_line = action_path.rfind(':').and_then(|colon| {
        let digits = &action_path[colon + 1..];
        if is_all_digits(digits) {
            Some(digits)
        } else {
            None
        }
    });
    let line_raw = if let Some(digits) = colon_line {
        Some(digits)
    } else {
        let cut = cut.filter(|index| *index > 0);
        match cut {
            Some(index) => {
                let lower = action_path.to_ascii_lowercase();
                let html_like = lower.ends_with(".html") || lower.ends_with(".htm");
                if html_like {
                    None
                } else {
                    let suffix = &path[index..];
                    let rest = suffix.strip_prefix('#')?;
                    let rest = rest
                        .strip_prefix('L')
                        .or_else(|| rest.strip_prefix('l'))
                        .unwrap_or(rest);
                    if is_all_digits(rest) {
                        Some(rest)
                    } else {
                        None
                    }
                }
            }
            None => None,
        }
    };
    line_raw.and_then(parse_positive_safe_line)
}

pub fn mention_action_suffix(path: &str) -> String {
    match action_cut(path) {
        Some(cut) if cut > 0 => path[cut..].to_string(),
        _ => String::new(),
    }
}

pub fn may_contain_session_link(text: &str) -> bool {
    text.contains(SESSION_LINK_PREFIX) || text.contains(LEGACY_SESSION_LINK_BASE)
}

pub fn decode_skill_mention(dest: &str) -> (String, String) {
    let tail = dest.strip_prefix(SKILL_LINK_BASE).unwrap_or(dest);
    let (raw_name, raw_query) = match tail.find('?') {
        Some(idx) => (&tail[..idx], &tail[idx + 1..]),
        None => (tail, ""),
    };
    let name = super::link_codec::decode_uri_component_or_raw(raw_name);
    let mut path = String::new();
    for pair in raw_query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "path" {
                let plus_spaced = v.replace('+', " ");
                path = super::link_codec::decode_uri_component_or_raw(&plus_spaced);
                break;
            }
        }
    }
    (name, path)
}

pub fn decode_skill_name(dest: &str) -> String {
    decode_skill_mention(dest).0
}

#[cfg(test)]
mod mention_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_mentions_and_rejects_external_schemes() {
        assert_eq!(classify_mention_href(""), None);
        assert_eq!(classify_mention_href("#anchor"), None);
        assert_eq!(classify_mention_href("?q=1"), None);
        assert_eq!(classify_mention_href("//host/path"), None);
        assert_eq!(classify_mention_href("https://example.com/a.ts"), None);
        assert_eq!(classify_mention_href("kimi-code://skill/demo?path=a"), Some("skill"));
        assert_eq!(classify_mention_href("kimi-code://sessions/abc"), Some("session"));
        assert_eq!(classify_mention_href("kimi-code://session/ns/abc"), Some("session"));
        assert_eq!(classify_mention_href("kimi-code://session/abc"), None);
        assert_eq!(classify_mention_href("C:\\repo\\a.ts"), Some("file"));
        assert_eq!(classify_mention_href("c:%5crepo\\"), Some("folder"));
        assert_eq!(classify_mention_href("src/index.ts"), Some("file"));
        assert_eq!(classify_mention_href("src/dir/"), Some("folder"));
        assert_eq!(classify_mention_href("README:12"), Some("file"));
        assert_eq!(classify_mention_href("a.ts:12"), Some("file"));
    }

    #[core::prelude::v1::test]
    fn extracts_path_line_and_suffix() {
        assert_eq!(mention_action_path("src/a.ts:42?x=1#L9"), "src/a.ts");
        assert_eq!(mention_action_suffix("src/a.ts:42?x=1#L9"), "?x=1#L9");
        assert_eq!(mention_action_line("src/a.ts:42"), Some(42));
        assert_eq!(mention_action_line("src/a.ts#L10"), Some(10));
        assert_eq!(mention_action_line("src/a.ts#l7"), Some(7));
        assert_eq!(mention_action_line("page.html#L7"), None);
        assert_eq!(mention_action_line("src/a.ts:0#L7"), None);
        assert_eq!(mention_action_line("src/a.ts:99999999999999999999"), None);
        assert_eq!(mention_action_line("src/a.ts?x=1"), None);
        assert_eq!(mention_action_suffix("?only"), "");
        assert_eq!(mention_action_path("?only:3"), "?only");
    }
}

pub use task_notification::*;

pub const COMPOSER_LINK_SCHEME: &str = "kimi-code-composer://";
pub const ATTACHMENT_LINK_BASE: &str = "kimi-code-composer://attachments/";
pub const BROWSER_REFERENCE_LINK_BASE: &str = "kimi-code-composer://browser-references/";
pub const QUOTE_LINK_BASE: &str = "kimi-code-composer://quote/";
pub const PASTED_TEXT_LINK_BASE: &str = "kimi-code-composer://pasted-text/";

pub fn decode_legacy_session_mention(dest: &str) -> Option<String> {
    let base = "kimi-code://session/";
    let tail = dest.strip_prefix(base)?;
    let segments: Vec<String> = tail.split('/').map(percent_decode).collect();
    if segments.len() == 2 && segments.iter().all(|s| !s.is_empty() && !s.contains('/')) {
        Some(segments[1].clone())
    } else {
        None
    }
}

pub fn serialize_mention(kind: &str, name: &str, path: &str, raw_dest: Option<&str>) -> String {
    let text = escape_link_text(name);
    if kind == "skill" {
        let suffix = if path.is_empty() {
            String::new()
        } else {
            format!("?path={}", encode_wire_component(path))
        };
        return format!("[{text}](kimi-code://skill/{}{suffix})", encode_wire_component(name));
    }
    if kind == "session" {
        return format!("[{text}](kimi-code://sessions/{})", encode_wire_component(path));
    }
    if let Some(raw) = raw_dest {
        let dest = if raw.chars().any(char::is_whitespace) {
            format!("<{raw}>")
        } else {
            raw.to_string()
        };
        return format!("[{text}]({dest})");
    }
    let normalized = if kind == "folder" && !path.ends_with('/') && !path.ends_with('\\') {
        format!("{path}/")
    } else {
        path.to_string()
    };
    format!("[{text}]({})", escape_link_dest(&normalized))
}

pub fn serialize_browser_reference(ref_id: &str, label: &str) -> String {
    format!(
        "[{}]({BROWSER_REFERENCE_LINK_BASE}{})",
        escape_link_text(label),
        encode_wire_component(ref_id)
    )
}

pub fn serialize_quote(text: &str, comment: Option<&str>, source: Option<&str>) -> String {
    let first_line = text
        .split('\n')
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let label = if first_line.is_empty() {
        "…".to_string()
    } else {
        let count = first_line.chars().count();
        if count <= 12 {
            first_line.to_string()
        } else {
            format!("{}…", first_line.chars().take(11).collect::<String>())
        }
    };
    let src_part = source
        .filter(|s| !s.is_empty())
        .map(|s| format!("?source={}", encode_wire_component(s)))
        .unwrap_or_default();
    let comment_part = comment
        .filter(|c| !c.is_empty())
        .map(|c| format!("?comment={}", encode_wire_component(c)))
        .unwrap_or_default();
    format!(
        "[{}]({QUOTE_LINK_BASE}{}{src_part}{comment_part})",
        escape_link_text(&label),
        encode_wire_component(text)
    )
}

pub fn serialize_attachment(att_id: &str, name: &str, comment: Option<&str>) -> String {
    let text = format!("[{}]({ATTACHMENT_LINK_BASE}{att_id})", escape_link_text(name));
    match comment.filter(|c| !c.is_empty()) {
        Some(c) => serialize_quote(&text, Some(c), None),
        None => text,
    }
}

pub fn decode_quote_attrs(encoded: &str) -> (String, Option<String>, Option<String>) {
    let source_at = encoded.find("?source=");
    let comment_at = encoded.find("?comment=");
    let first_param = [source_at, comment_at].into_iter().flatten().min();
    let text = match first_param {
        Some(idx) => percent_decode(&encoded[..idx]),
        None => percent_decode(encoded),
    };
    let source = source_at.map(|idx| {
        let end = comment_at.filter(|c| *c > idx).unwrap_or(encoded.len());
        percent_decode(&encoded[idx + "?source=".len()..end])
    });
    let comment = comment_at.map(|idx| {
        let end = source_at.filter(|s| *s > idx).unwrap_or(encoded.len());
        percent_decode(&encoded[idx + "?comment=".len()..end])
    });
    (text, source, comment)
}

pub fn pasted_text_char_count(text: &str) -> usize {
    text.chars().count()
}
