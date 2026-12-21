//! Port of packages/app-markdown/src/lib/jsonFences.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FenceState {
    marker: char,
    length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum JsonBlockScan {
    Complete { end: usize, next_line_start: usize },
    Unfinished,
    Invalid,
}

fn trim_js(value: &str) -> &str {
    value.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{FEFF}')
}

fn trim_start_js(value: &str) -> &str {
    value.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{FEFF}')
}

fn opening_fence_of(line: &str) -> Option<FenceState> {
    let bytes = line.as_bytes();
    let mut spaces = 0usize;
    while spaces < bytes.len() && bytes[spaces] == b' ' {
        spaces += 1;
    }
    if spaces > 3 {
        return None;
    }
    let rest = &line[spaces..];
    let marker = rest.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let mut length = 0usize;
    for ch in rest.chars() {
        if ch == marker {
            length += 1;
        } else {
            break;
        }
    }
    if length < 3 {
        return None;
    }
    let info = trim_js(&rest[length..]);
    if marker == '`' && info.contains('`') {
        return None;
    }
    Some(FenceState { marker, length })
}

fn closes_fence(line: &str, fence: FenceState) -> bool {
    let bytes = line.as_bytes();
    let mut spaces = 0usize;
    while spaces < bytes.len() && bytes[spaces] == b' ' {
        spaces += 1;
    }
    if spaces > 3 {
        return false;
    }
    let rest = &line[spaces..];
    let chars: Vec<char> = rest.chars().collect();
    let marker = match chars.first() {
        Some(ch) if *ch == '`' || *ch == '~' => *ch,
        _ => return false,
    };
    let mut length = 0usize;
    for ch in &chars {
        if *ch == marker {
            length += 1;
        } else {
            break;
        }
    }
    if length < 3 {
        return false;
    }
    let tail: String = chars[length..].iter().collect();
    if !tail.chars().all(|ch| ch == ' ' || ch == '\t') {
        return false;
    }
    marker == fence.marker && length >= fence.length
}

fn scan_json_block(text: &str, start: usize) -> JsonBlockScan {
    let mut depth: i64 = 0;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in text[start..].char_indices() {
        let index = start + offset;
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
        } else if ch == '{' || ch == '[' {
            depth += 1;
        } else if ch == '}' || ch == ']' {
            depth -= 1;
            if depth < 0 {
                return JsonBlockScan::Invalid;
            }
            if depth == 0 {
                let after = index + ch.len_utf8();
                let newline = text[after..].find('\n').map(|position| after + position);
                let line_end = newline.unwrap_or(text.len());
                if !trim_js(&text[after..line_end]).is_empty() {
                    return JsonBlockScan::Invalid;
                }
                return JsonBlockScan::Complete {
                    end: after,
                    next_line_start: newline.map(|value| value + 1).unwrap_or(text.len()),
                };
            }
        }
    }
    if depth > 0 {
        JsonBlockScan::Unfinished
    } else {
        JsonBlockScan::Invalid
    }
}

fn json_token(rest: &str) -> bool {
    let Some(first) = rest.chars().next() else {
        return false;
    };
    match first {
        '"' | '{' | '[' | '}' | ']' => true,
        '-' => rest
            .chars()
            .nth(1)
            .is_some_and(|ch| ch.is_ascii_digit()),
        ch if ch.is_ascii_digit() => true,
        _ => {
            for keyword in ["true", "false", "null"] {
                if let Some(tail) = rest.strip_prefix(keyword) {
                    let boundary = tail
                        .chars()
                        .next()
                        .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'));
                    if boundary {
                        return true;
                    }
                }
            }
            false
        }
    }
}

fn looks_like_unfinished_json(text: &str, start: usize, line_end: usize) -> bool {
    let line = &text[start..line_end];
    let rest = trim_start_js(&line[1..]);
    if !rest.is_empty() {
        return json_token(rest);
    }
    let mut pos = (line_end + 1).min(text.len());
    let mut saw_line = false;
    while pos < text.len() {
        let newline = text[pos..].find('\n').map(|offset| pos + offset);
        let end = newline.unwrap_or(text.len());
        let next = trim_js(&text[pos..end]);
        if !next.is_empty() {
            if !json_token(next) {
                return false;
            }
            saw_line = true;
        }
        let Some(newline) = newline else {
            break;
        };
        pos = newline + 1;
    }
    saw_line
}

fn is_valid_json(block: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(block).is_ok()
}

fn fence_marker_for(block: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in block.chars() {
        if ch == '`' {
            run += 1;
            if run > longest {
                longest = run;
            }
        } else {
            run = 0;
        }
    }
    "`".repeat(3usize.max(longest + 1))
}

pub fn fence_bare_json_blocks(text: &str) -> String {
    if !text.contains('{') && !text.contains('[') {
        return text.to_string();
    }
    let mut fence: Option<FenceState> = None;
    let mut changed = false;
    let mut cursor = 0usize;
    let mut out = String::new();
    let mut line_start = 0usize;
    while line_start <= text.len() {
        if line_start == text.len() && line_start > 0 && !text.ends_with('\n') {
            break;
        }
        let newline = text[line_start..].find('\n').map(|offset| line_start + offset);
        let line_end = newline.unwrap_or(text.len());
        let raw_line = &text[line_start..line_end];
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(open_fence) = fence {
            if closes_fence(line, open_fence) {
                fence = None;
            }
        } else if let Some(opening) = opening_fence_of(line) {
            fence = Some(opening);
        } else if (line.starts_with('{') || line.starts_with('['))
            && !(line.starts_with('[')
                && (line[1..].find(']').is_some_and(|offset| {
                    line.as_bytes().get(1 + offset + 1) == Some(&b':')
                }) || line.contains("](")))
        {
            match scan_json_block(text, line_start) {
                JsonBlockScan::Complete { end, next_line_start } => {
                    let candidate = &text[line_start..end];
                    if is_valid_json(candidate) {
                        let marker = fence_marker_for(candidate);
                        out.push_str(&text[cursor..line_start]);
                        out.push_str(&marker);
                        out.push_str("json\n");
                        out.push_str(candidate);
                        out.push('\n');
                        out.push_str(&marker);
                        cursor = end;
                        changed = true;
                        line_start = next_line_start;
                        continue;
                    }
                }
                JsonBlockScan::Unfinished => {
                    if looks_like_unfinished_json(text, line_start, line_end) {
                        let candidate = &text[line_start..];
                        let marker = fence_marker_for(candidate);
                        let trailing_newline = candidate.ends_with('\n');
                        let content = if trailing_newline {
                            &candidate[..candidate.len() - 1]
                        } else {
                            candidate
                        };
                        out.push_str(&text[cursor..line_start]);
                        out.push_str(&marker);
                        out.push_str("json\n");
                        out.push_str(content);
                        out.push('\n');
                        out.push_str(&marker);
                        if trailing_newline {
                            out.push('\n');
                        }
                        cursor = text.len();
                        changed = true;
                        break;
                    }
                }
                JsonBlockScan::Invalid => {}
            }
        }
        match newline {
            None => break,
            Some(value) => line_start = value + 1,
        }
    }
    if !changed {
        return text.to_string();
    }
    out.push_str(&text[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::fence_bare_json_blocks;

    #[core::prelude::v1::test]
    fn fences_bare_json_objects_and_arrays() {
        assert_eq!(
            fence_bare_json_blocks("before\n{\"a\": 1}\nafter"),
            "before\n```json\n{\"a\": 1}\n```\nafter"
        );
        assert_eq!(fence_bare_json_blocks("[1, 2]"), "```json\n[1, 2]\n```");
        assert_eq!(fence_bare_json_blocks("plain {not json"), "plain {not json");
        assert_eq!(fence_bare_json_blocks("no json"), "no json");
    }

    #[core::prelude::v1::test]
    fn leaves_fenced_blocks_and_links_alone() {
        assert_eq!(
            fence_bare_json_blocks("```\n{\"a\": 1}\n```"),
            "```\n{\"a\": 1}\n```"
        );
        assert_eq!(fence_bare_json_blocks("[ref]: https://example.com"), "[ref]: https://example.com");
        assert_eq!(fence_bare_json_blocks("[x](https://example.com)"), "[x](https://example.com)");
        assert_eq!(
            fence_bare_json_blocks("~~~md\n{\"a\": 1}\n~~~"),
            "~~~md\n{\"a\": 1}\n~~~"
        );
    }

    #[core::prelude::v1::test]
    fn handles_multiline_unfinished_and_backticks_inside_json() {
        assert_eq!(
            fence_bare_json_blocks("{\n  \"a\": 1\n}"),
            "```json\n{\n  \"a\": 1\n}\n```"
        );
        assert_eq!(
            fence_bare_json_blocks("{\n\"text\": \"```\"\n}"),
            "````json\n{\n\"text\": \"```\"\n}\n````"
        );
        assert_eq!(
            fence_bare_json_blocks("{\n  \"a\": 1"),
            "```json\n{\n  \"a\": 1\n```"
        );
        assert_eq!(
            fence_bare_json_blocks("{\n  \"a\": 1\n"),
            "```json\n{\n  \"a\": 1\n```\n"
        );
        assert_eq!(fence_bare_json_blocks("{\nnot json"), "{\nnot json");
    }

    #[core::prelude::v1::test]
    fn respects_crlf_lines() {
        assert_eq!(
            fence_bare_json_blocks("{\r\n  \"a\": 1\r\n}"),
            "```json\n{\r\n  \"a\": 1\r\n}\n```"
        );
    }
}