//! Port of packages/app-markdown/src/lib/codeFences.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeFence {
    pub start: usize,
    pub end: usize,
    pub info: String,
    pub content_start: usize,
    pub content_end: usize,
}

pub fn code_fences(text: &str) -> Vec<CodeFence> {
    if !text.contains("```") && !text.contains("~~~") {
        return Vec::new();
    }
    let mut fences = Vec::new();
    let bytes = text.as_bytes();
    let mut opening: Option<(usize, u8, usize, String, usize)> = None;
    let mut start = 0;
    while start < text.len() {
        let newline = text[start..].find('\n').map(|i| start + i);
        let end = newline.unwrap_or(text.len());
        let line = &text[start..end];
        if let Some((marker_pos, marker, length, info)) = parse_fence_line(line) {
            let _ = marker_pos;
            if let Some((open_start, open_marker, open_len, open_info, content_start)) = opening.as_ref() {
                if marker == *open_marker && length >= *open_len && info.is_empty() {
                    fences.push(CodeFence {
                        start: *open_start,
                        end,
                        info: open_info.clone(),
                        content_start: *content_start,
                        content_end: (*content_start).max(start.saturating_sub(1)),
                    });
                    opening = None;
                }
            } else if newline.is_some() && (marker != b'`' || !info.contains('`')) {
                let _ = bytes;
                opening = Some((start, marker, length, info, end + 1));
            }
        }
        start = end + 1;
    }
    fences
}

fn parse_fence_line(line: &str) -> Option<(usize, u8, usize, String)> {
    let bytes = line.as_bytes();
    let mut spaces = 0;
    while spaces < 3 && spaces < bytes.len() && bytes[spaces] == b' ' {
        spaces += 1;
    }
    let marker_pos = spaces;
    if marker_pos >= bytes.len() {
        return None;
    }
    let marker = bytes[marker_pos];
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let mut length = 0;
    while marker_pos + length < bytes.len() && bytes[marker_pos + length] == marker {
        length += 1;
    }
    if length < 3 {
        return None;
    }
    let info = line[marker_pos + length..].trim().to_string();
    Some((marker_pos, marker, length, info))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownSegment {
    Md(String),
    Diff { code: String },
}

pub fn split_diff_fences(text: &str) -> Vec<MarkdownSegment> {
    let mut segments = Vec::new();
    let mut cursor = 0;
    for fence in code_fences(text) {
        let info = fence.info.to_ascii_lowercase();
        let is_diff = info == "diff" || info.starts_with("diff ") || info.starts_with("diff\t");
        if !is_diff {
            continue;
        }
        let before = &text[cursor..fence.start];
        if !before.trim().is_empty() {
            segments.push(MarkdownSegment::Md(before.to_string()));
        }
        segments.push(MarkdownSegment::Diff {
            code: text[fence.content_start..fence.content_end].to_string(),
        });
        cursor = fence.end;
    }
    let tail = &text[cursor..];
    if !tail.trim().is_empty() || segments.is_empty() {
        segments.push(MarkdownSegment::Md(tail.to_string()));
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_fenced_blocks_with_language() {
        let text = "intro\n```rust\nfn main() {}\n```\nend";
        let fences = code_fences(text);
        assert_eq!(fences.len(), 1);
        assert_eq!(fences[0].info, "rust");
        assert_eq!(&text[fences[0].content_start..fences[0].content_end], "fn main() {}");
        assert!(code_fences("no fences").is_empty());
    }

    #[core::prelude::v1::test]
    fn splits_diff_fences() {
        let text = "before\n```diff\n-a\n+b\n```\nafter";
        let segments = split_diff_fences(text);
        assert_eq!(
            segments,
            vec![
                MarkdownSegment::Md("before\n".to_string()),
                MarkdownSegment::Diff { code: "-a\n+b".to_string() },
                MarkdownSegment::Md("\nafter".to_string()),
            ]
        );
    }
}