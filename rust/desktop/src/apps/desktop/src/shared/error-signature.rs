//! Port of apps/desktop/src/shared/error-signature.ts.

const MAX_MESSAGE_CHARS: usize = 200;
const MAX_FRAME_CHARS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorSignature {
    pub fingerprint: String,
    pub top_frame: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedErrorSignature {
    pub name: String,
    pub fingerprint: String,
    pub top_frame: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureValue {
    Error { name: String, message: String, stack: Option<String> },
    Other { type_name: String, message: String },
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn replace_urls(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if boundary && bytes[i].is_ascii_alphabetic() {
            let start = i;
            let mut j = i + 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'+' | b'.' | b'-'))
            {
                j += 1;
            }
            if bytes.get(j) == Some(&b':')
                && bytes.get(j + 1) == Some(&b'/')
                && bytes.get(j + 2) == Some(&b'/')
            {
                let mut k = j + 3;
                while k < bytes.len() {
                    let ch = input[k..].chars().next().unwrap_or('\0');
                    if ch.is_whitespace() || matches!(ch, '\'' | '"' | '`' | ')') {
                        break;
                    }
                    k += ch.len_utf8();
                }
                if k > j + 3 {
                    out.push_str(&input[cursor..start]);
                    out.push_str("<url>");
                    cursor = k;
                    i = k;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        i += ch.len_utf8().max(1);
    }
    out.push_str(&input[cursor..]);
    out
}

fn is_path_segment_char(ch: char) -> bool {
    !(ch.is_whitespace()
        || matches!(ch, '\\' | '/' | '\'' | '"' | '`' | '(' | ')' | ':'))
}

fn try_path_at(input: &str, start: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut i = start;
    if i + 1 < bytes.len()
        && bytes[i].is_ascii_alphabetic()
        && bytes[i + 1] == b':'
    {
        i += 2;
    }
    let mut segments = 0usize;
    loop {
        if i >= bytes.len() || !matches!(bytes[i], b'\\' | b'/') {
            break;
        }
        let slash_end = i + 1;
        let mut j = slash_end;
        while j < bytes.len() {
            let ch = input[j..].chars().next()?;
            if !is_path_segment_char(ch) {
                break;
            }
            j += ch.len_utf8();
        }
        if j == slash_end {
            break;
        }
        segments += 1;
        i = j;
    }
    if segments >= 2 {
        Some(i)
    } else {
        None
    }
}

fn replace_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let starts_drive = bytes[i].is_ascii_alphabetic()
            && bytes.get(i + 1) == Some(&b':')
            && matches!(bytes.get(i + 2), Some(b'\\') | Some(b'/'));
        if bytes[i] == b'\\' || bytes[i] == b'/' || starts_drive {
            if let Some(end) = try_path_at(input, i) {
                out.push_str(&input[cursor..i]);
                out.push_str("<path>");
                cursor = end;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        i += ch.len_utf8().max(1);
    }
    out.push_str(&input[cursor..]);
    out
}

fn hex_run_len(input: &str, start: usize) -> usize {
    input.as_bytes()[start..]
        .iter()
        .take_while(|b| b.is_ascii_hexdigit())
        .count()
}

fn replace_ids(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if boundary && bytes[i].is_ascii_hexdigit() {
            let uuid_end = (|| -> Option<usize> {
                let mut p = i;
                for (len, separator) in [(8usize, '-'), (4, '-'), (4, '-'), (4, '-'), (12, '\0')] {
                    if p + len > bytes.len()
                        || !bytes[p..p + len].iter().all(|b| b.is_ascii_hexdigit())
                    {
                        return None;
                    }
                    p += len;
                    if separator != '\0' {
                        if bytes.get(p) != Some(&(separator as u8)) {
                            return None;
                        }
                        p += 1;
                    }
                }
                if p < bytes.len() && is_word_byte(bytes[p]) {
                    return None;
                }
                Some(p)
            })();
            let end = if let Some(end) = uuid_end {
                Some(end)
            } else {
                let run = hex_run_len(input, i);
                if run >= 12 {
                    let end = i + run;
                    if end == bytes.len() || !is_word_byte(bytes[end]) {
                        Some(end)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(end) = end {
                out.push_str(&input[cursor..i]);
                out.push_str("<id>");
                cursor = end;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        i += ch.len_utf8().max(1);
    }
    out.push_str(&input[cursor..]);
    out
}

fn replace_numbers(input: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for ch in input.chars() {
        if ch.is_ascii_digit() {
            if !in_number {
                out.push_str("<n>");
                in_number = true;
            }
        } else {
            in_number = false;
            out.push(ch);
        }
    }
    out
}

fn collapse_whitespace(input: &str) -> String {
    let mut out = String::new();
    let mut in_space = false;
    for ch in input.chars() {
        let is_space = ch.is_whitespace() || ch == '\u{FEFF}';
        if is_space {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            in_space = false;
            out.push(ch);
        }
    }
    out
}

fn trim_js_whitespace(input: &str) -> &str {
    input.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{FEFF}')
}

fn truncate_utf16(input: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in input.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

pub fn normalize_error_message(message: &str) -> String {
    let text = replace_urls(message);
    let text = replace_paths(&text);
    let text = replace_ids(&text);
    let text = replace_numbers(&text);
    let text = collapse_whitespace(&text);
    truncate_utf16(trim_js_whitespace(&text), MAX_MESSAGE_CHARS)
}

fn parse_stack_frame(frame: &str) -> Option<(String, String, String)> {
    if !frame.starts_with("at ") {
        return None;
    }
    let core = frame.strip_suffix(')').unwrap_or(frame);
    let mut parts = core.rsplitn(3, ':');
    let column = parts.next()?;
    let line = parts.next()?;
    let prefix = parts.next()?;
    if column.is_empty()
        || line.is_empty()
        || !column.bytes().all(|b| b.is_ascii_digit())
        || !line.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let location = prefix
        .rsplit(|ch: char| ch.is_whitespace() || matches!(ch, '(' | ')'))
        .next()
        .unwrap_or("");
    if location.is_empty() {
        return None;
    }
    Some((location.to_string(), line.to_string(), column.to_string()))
}

pub fn top_stack_frame(stack: Option<&str>) -> Option<String> {
    let stack = stack?;
    for line in stack.split('\n') {
        let frame = trim_js_whitespace(line);
        let Some((location, line_no, column)) = parse_stack_frame(frame) else {
            continue;
        };
        if location.starts_with("node:") {
            continue;
        }
        let path = location.split(['?', '#']).next().unwrap_or(&location);
        let file = path.split(['\\', '/']).next_back().unwrap_or(path);
        let frame = format!("{file}:{line_no}:{column}");
        return Some(truncate_utf16(&frame, MAX_FRAME_CHARS));
    }
    None
}

pub fn fnv1a(text: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for unit in text.encode_utf16() {
        hash ^= unit as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

pub fn error_signature(name: &str, message: &str, stack: Option<&str>) -> ErrorSignature {
    let top_frame = top_stack_frame(stack);
    let fingerprint = fnv1a(&format!(
        "{}|{}|{}",
        name,
        normalize_error_message(message),
        top_frame.as_deref().unwrap_or("")
    ));
    ErrorSignature { fingerprint, top_frame }
}

pub fn signature_of(value: &SignatureValue) -> SignedErrorSignature {
    match value {
        SignatureValue::Error { name, message, stack } => {
            let sig = error_signature(name, message, stack.as_deref());
            SignedErrorSignature { name: name.clone(), fingerprint: sig.fingerprint, top_frame: sig.top_frame }
        }
        SignatureValue::Other { type_name, message } => {
            let sig = error_signature(type_name, message, None);
            SignedErrorSignature {
                name: type_name.clone(),
                fingerprint: sig.fingerprint,
                top_frame: sig.top_frame,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_urls_paths_ids_and_numbers() {
        assert_eq!(
            normalize_error_message("  Connect https://api.example.com/v1?q=42 failed at /Users/me/app/file.ts:10:5  "),
            "Connect <url> failed at <path>:<n>:<n>"
        );
        assert_eq!(
            normalize_error_message("boom C:\\work\\repo\\src\\main.rs and /a/b/c id 123e4567-e89b-12d3-a456-426614174000 ref abcdef123456"),
            "boom <path> and <path> id <id> ref <id>"
        );
        assert_eq!(normalize_error_message("x   y\tz"), "x y z");
    }

    #[core::prelude::v1::test]
    fn extracts_top_user_stack_frame() {
        let stack = "Error: x\n    at node:internal/fs:1:2\n    at fn (/Users/me/app/file.ts:12:3)\n    at other (/x/y.js:4:5)";
        assert_eq!(top_stack_frame(Some(stack)).as_deref(), Some("file.ts:12:3"));
        assert_eq!(top_stack_frame(Some("Error: no frames")), None);
        assert_eq!(top_stack_frame(None), None);
    }

    #[core::prelude::v1::test]
    fn fnv1a_hashes_utf16_code_units_and_signature_matches() {
        assert_eq!(fnv1a(""), "811c9dc5");
        assert_eq!(fnv1a("hello"), "4f9f2cab");
        let sig = error_signature("TypeError", "bad", Some("at f (/a/b.js:1:2)"));
        assert_eq!(sig.top_frame.as_deref(), Some("b.js:1:2"));
        let other = signature_of(&SignatureValue::Error {
            name: "TypeError".to_string(),
            message: "bad".to_string(),
            stack: Some("at f (/a/b.js:1:2)".to_string()),
        });
        assert_eq!(other.name, "TypeError");
        assert_eq!(other.fingerprint, sig.fingerprint);
        let plain = signature_of(&SignatureValue::Other {
            type_name: "string".to_string(),
            message: "oops 1".to_string(),
        });
        assert_eq!(plain.name, "string");
        assert_eq!(plain.top_frame, None);
    }
}