/ Port of the inline-pill wire encoding used by composer text.

fn truncate_chars_ellipsis(text: &str, max: usize) -> String {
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

fn truncate_mention_name(name: &str) -> String {
    truncate_mention_name_to(name, 32)
}

fn truncate_mention_name_to(name: &str, cap: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= cap {
        return name.to_string();
    }
    let dot = name.rfind('.').filter(|&d| d > 0);
    let ext_len = dot.map(|d| name[d..].chars().count()).unwrap_or(0);
    let tail = ext_len + 4;
    if cap < 1 + tail {
        return truncate_chars_ellipsis(name, cap);
    }
    let head_len = cap - 1 - tail;
    if head_len < 2 {
        return truncate_chars_ellipsis(name, cap);
    }
    let head: String = chars[..head_len].iter().collect();
    let tail_text: String = chars[chars.len() - tail..].iter().collect();
    format!("{head}…{tail_text}")
}

const PASTED_TEXT_MIN_CHARS: usize = 2_000;

const PASTED_TEXT_MIN_LINES: usize = 40;

const PASTED_TEXT_LABEL_MAX: usize = 24;

const QUOTE_LABEL_MAX: usize = 12;

#[derive(Clone, Debug)]
enum InlinePillKind {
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
struct InlinePillEntry {
    anchor: usize,
    kind: InlinePillKind,
}

fn pasted_text_line_count(text: &str) -> usize {
    1 + text.bytes().filter(|&b| b == b'\n').count()
}

fn is_long_pasted_text(text: &str) -> bool {
    if text.encode_utf16().count() >= PASTED_TEXT_MIN_CHARS {
        return true;
    }
    pasted_text_line_count(text) >= PASTED_TEXT_MIN_LINES
}

fn quote_pill_label(text: &str) -> String {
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

fn pasted_text_pill_label(text: &str) -> String {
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

fn serialize_pasted_text(text: &str) -> String {
    format!(
        "[{}](kimi-code-composer://pasted-text/{})",
        escape_link_text(&pasted_text_pill_label(text)),
        encode_wire_component(text)
    )
}

fn serialize_quote_wire(text: &str, comment: &str, source: &str) -> String {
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

fn serialize_browser_reference_wire(label: &str, ref_id: &str) -> String {
    format!(
        "[{}](kimi-code-composer://browser-references/{})",
        escape_link_text(label),
        encode_wire_component(ref_id)
    )
}

fn inline_pill_wire(kind: &InlinePillKind) -> String {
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

fn expand_inline_pills(text: &str, entries: &[InlinePillEntry]) -> String {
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

fn decode_quote_wire(enc: &str) -> (String, String, String) {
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

fn decode_skill_wire(rest: &str) -> (String, String) {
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

fn extract_inline_pills(text: &str) -> (String, Vec<InlinePillEntry>, Vec<(String, String, String)>) {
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

fn common_affix(a: &str, b: &str) -> (usize, usize) {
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
fn truncate_chars_ellipsis(text: &str, max: usize) -> String {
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

fn truncate_mention_name(name: &str) -> String {
    truncate_mention_name_to(name, 32)
}

fn truncate_mention_name_to(name: &str, cap: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= cap {
        return name.to_string();
    }
    let dot = name.rfind('.').filter(|&d| d > 0);
    let ext_len = dot.map(|d| name[d..].chars().count()).unwrap_or(0);
    let tail = ext_len + 4;
    if cap < 1 + tail {
        return truncate_chars_ellipsis(name, cap);
    }
    let head_len = cap - 1 - tail;
    if head_len < 2 {
        return truncate_chars_ellipsis(name, cap);
    }
    let head: String = chars[..head_len].iter().collect();
    let tail_text: String = chars[chars.len() - tail..].iter().collect();
    format!("{head}…{tail_text}")
}

const PASTED_TEXT_MIN_CHARS: usize = 2_000;

const PASTED_TEXT_MIN_LINES: usize = 40;

const PASTED_TEXT_LABEL_MAX: usize = 24;

const QUOTE_LABEL_MAX: usize = 12;

#[derive(Clone, Debug)]
enum InlinePillKind {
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
struct InlinePillEntry {
    anchor: usize,
    kind: InlinePillKind,
}

fn pasted_text_line_count(text: &str) -> usize {
    1 + text.bytes().filter(|&b| b == b'\n').count()
}

fn is_long_pasted_text(text: &str) -> bool {
    if text.encode_utf16().count() >= PASTED_TEXT_MIN_CHARS {
        return true;
    }
    pasted_text_line_count(text) >= PASTED_TEXT_MIN_LINES
}

fn quote_pill_label(text: &str) -> String {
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

fn pasted_text_pill_label(text: &str) -> String {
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

fn serialize_pasted_text(text: &str) -> String {
    format!(
        "[{}](kimi-code-composer://pasted-text/{})",
        escape_link_text(&pasted_text_pill_label(text)),
        encode_wire_component(text)
    )
}

fn serialize_quote_wire(text: &str, comment: &str, source: &str) -> String {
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

fn serialize_browser_reference_wire(label: &str, ref_id: &str) -> String {
    format!(
        "[{}](kimi-code-composer://browser-references/{})",
        escape_link_text(label),
        encode_wire_component(ref_id)
    )
}

fn inline_pill_wire(kind: &InlinePillKind) -> String {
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

fn expand_inline_pills(text: &str, entries: &[InlinePillEntry]) -> String {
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

fn decode_quote_wire(enc: &str) -> (String, String, String) {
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

fn decode_skill_wire(rest: &str) -> (String, String) {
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

fn extract_inline_pills(text: &str) -> (String, Vec<InlinePillEntry>, Vec<(String, String, String)>) {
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

fn common_affix(a: &str, b: &str) -> (usize, usize) {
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
