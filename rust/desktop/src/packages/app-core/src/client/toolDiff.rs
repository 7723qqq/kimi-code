//! Port of packages/app-core/src/client/toolDiff.ts.

use serde_json::Value;

use super::diff_lines::{build_diff_lines, split_lines, DiffViewLine, DiffViewLineKind};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;

fn parse_arg(arg: &str) -> Option<serde_json::Map<String, Value>> {
    let s = arg.trim();
    if !s.starts_with('{') {
        return None;
    }
    match serde_json::from_str::<Value>(s) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

fn file_path(d: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["path", "file_path", "filePath", "filename"] {
        if let Some(value) = d.get(key).and_then(Value::as_str) {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

const MAX_CONTENT_CHARS: usize = 100 * 1024;
const MAX_CONTENT_LINES: usize = 5000;

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn string_field(d: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    d.get(key).and_then(Value::as_str).map(str::to_string)
}

pub fn build_edit_diff_lines(tool_name: &str, arg: &str) -> Option<Vec<DiffViewLine>> {
    let kind = normalizeToolName(tool_name);
    if kind != "edit" && kind != "multi_edit" {
        return None;
    }
    let d = parse_arg(arg)?;
    if kind == "edit" {
        if d.get("replace_all").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let before = string_field(&d, "old_string")?;
        let after = string_field(&d, "new_string")?;
        if utf16_len(&before) > MAX_CONTENT_CHARS || utf16_len(&after) > MAX_CONTENT_CHARS {
            return None;
        }
        return build_diff_lines(&before, &after);
    }
    let edits = d.get("edits").and_then(Value::as_array)?;
    if edits.is_empty() {
        return None;
    }
    let mut out: Vec<DiffViewLine> = Vec::new();
    let mut old_offset: u32 = 0;
    let mut new_offset: u32 = 0;
    for edit in edits {
        let edit = edit.as_object()?;
        if edit.get("replace_all").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let before = string_field(edit, "old_string")?;
        let after = string_field(edit, "new_string")?;
        if utf16_len(&before) > MAX_CONTENT_CHARS || utf16_len(&after) > MAX_CONTENT_CHARS {
            return None;
        }
        let segment = build_diff_lines(&before, &after)?;
        if !out.is_empty() {
            out.push(DiffViewLine::hunk("···"));
        }
        for line in segment {
            let mut line = line;
            line.old_no = line.old_no.map(|no| no + old_offset);
            line.new_no = line.new_no.map(|no| no + new_offset);
            out.push(line);
        }
        old_offset += split_lines(&before).len() as u32;
        new_offset += split_lines(&after).len() as u32;
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteContent {
    pub content: String,
    pub path: Option<String>,
}

pub fn build_write_content(tool_name: &str, arg: &str) -> Option<WriteContent> {
    if normalizeToolName(tool_name) != "write" {
        return None;
    }
    let d = parse_arg(arg)?;
    let content = string_field(&d, "content")?;
    if utf16_len(&content) > MAX_CONTENT_CHARS {
        return None;
    }
    if content.split('\n').count() > MAX_CONTENT_LINES {
        return None;
    }
    Some(WriteContent { content, path: file_path(&d) })
}

pub fn tool_file_path(arg: &str) -> Option<String> {
    let d = parse_arg(arg)?;
    file_path(&d)
}

#[allow(dead_code)]
const _HUNK_KIND: DiffViewLineKind = DiffViewLineKind::Hunk;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::diff_lines::DiffViewLineKind;

    #[core::prelude::v1::test]
    fn builds_single_edit_diff_and_rejects_replace_all() {
        let arg = r#"{"old_string":"a\nb","new_string":"a\nc","file_path":"/x.rs"}"#;
        let lines = build_edit_diff_lines("Edit", arg).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1].kind, DiffViewLineKind::Del);
        assert_eq!(lines[2].kind, DiffViewLineKind::Add);
        assert!(build_edit_diff_lines("Edit", r#"{"old_string":"a","new_string":"b","replace_all":true}"#).is_none());
        assert!(build_edit_diff_lines("bash", arg).is_none());
    }

    #[core::prelude::v1::test]
    fn multi_edit_inserts_hunk_and_offsets_line_numbers() {
        let arg = r#"{"edits":[{"old_string":"a\nb","new_string":"a\nx"},{"old_string":"c","new_string":"c\nd"}]}"#;
        let lines = build_edit_diff_lines("multiEdit", arg).unwrap();
        let hunk = lines.iter().position(|l| l.kind == DiffViewLineKind::Hunk).unwrap();
        assert_eq!(lines[hunk].text, "···");
        let after_hunk = &lines[hunk + 1..];
        assert_eq!(after_hunk[0].text, "c");
        assert_eq!(after_hunk[0].old_no, Some(3));
        assert_eq!(after_hunk[1].new_no, Some(4));
    }

    #[core::prelude::v1::test]
    fn builds_write_content_and_file_path() {
        let arg = r#"{"content":"hi\nthere","path":"a.txt"}"#;
        let write = build_write_content("write", arg).unwrap();
        assert_eq!(write.content, "hi\nthere");
        assert_eq!(write.path.as_deref(), Some("a.txt"));
        assert_eq!(tool_file_path(arg).as_deref(), Some("a.txt"));
        assert!(build_write_content("edit", arg).is_none());
    }
}