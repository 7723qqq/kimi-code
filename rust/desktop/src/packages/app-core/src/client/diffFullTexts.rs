//! Port of `packages/app-core/src/client/diffFullTexts.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_B64_DECODED_BYTES: usize = 32 * 1024 * 1024;

pub fn b64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            b'=' => Some(64),
            _ => None,
        }
    }
    let mut bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() {
        return None;
    }
    match bytes.len() % 4 {
        0 => {}
        2 => bytes.extend_from_slice(b"=="),
        3 => bytes.push(b'='),
        _ => return None,
    }
    if bytes.len() / 4 * 3 > MAX_B64_DECODED_BYTES {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        let is_last_quad = i + 4 >= bytes.len();
        let v0 = val(bytes[i])?;
        let v1 = val(bytes[i + 1])?;
        let v2 = val(bytes[i + 2])?;
        let v3 = val(bytes[i + 3])?;
        if v0 == 64 || v1 == 64 {
            return None;
        }
        if v2 == 64 && v3 != 64 {
            return None;
        }
        if (v2 == 64 || v3 == 64) && !is_last_quad {
            return None;
        }
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if v2 != 64 {
            out.push((((v1 & 0xF) << 4) | (v2 >> 2)) as u8);
        }
        if v3 != 64 {
            out.push((((v2 & 0x3) << 6) | v3) as u8);
        }
        i += 4;
    }
    Some(out)
}

pub fn pretty_json(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| text.to_string()),
        Err(_) => text.to_string(),
    }
}

pub fn decode_image_to_cache(b64: &str, source_path: &str) -> Option<std::path::PathBuf> {
    let bytes = b64_decode(b64)?;
    if bytes.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(source_path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"].contains(&e.as_str()))
        .unwrap_or_else(|| "png".to_string());
    let dir = kimi_home().join("media-cache");
    std::fs::create_dir_all(&dir).ok()?;
    fn fnv1a(seed: u64, data: &[u8]) -> u64 {
        let mut h = seed;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }
    let name = format!(
        "preview-{:016x}{:016x}.{ext}",
        fnv1a(0xcbf2_9ce4_8422_2325, &bytes),
        fnv1a(0x8422_2325_cbf2_9ce4, b64.as_bytes())
    );
    let dest = dir.join(&name);
    if !dest.exists() {
        let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
        std::fs::write(&tmp, &bytes).ok()?;
        if std::fs::rename(&tmp, &dest).is_err() {
            let _ = std::fs::remove_file(&tmp);
            if !dest.exists() {
                return None;
            }
        }
        prune_media_cache(&dir, 200);
    }
    Some(dest)
}

pub fn prune_media_cache(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("preview-") {
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        entries.push((modified, path));
    }
    if entries.len() <= keep {
        return;
    }
    entries.sort_by_key(|(modified, _)| *modified);
    for (_, path) in entries.iter().take(entries.len() - keep) {
        let _ = std::fs::remove_file(path);
    }
}

use crate::packages::app_core::src::client::types::DiffViewLine;
use crate::packages::app_core::src::client::diff_lines::split_lines;

pub const MAX_FULL_DIFF_LINES: usize = 6000;
pub const MAX_HIGHLIGHT_CHARS: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffFullTexts {
    pub before: String,
    pub after: String,
}

/// `hunkTarget`: a zero count means "after the start", otherwise the 1-based
/// start maps to a 0-based index.
pub fn hunk_target(start: i64, count: i64) -> i64 {
    if count == 0 { start } else { start - 1 }
}

/// Parses `@@ -a[,b] +c[,d] @@` into (old start, old count, new start, new count).
pub fn parse_hunk_header(text: &str) -> Option<(i64, i64, i64, i64)> {
    let rest = text.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('+')?;
    let (new, tail) = rest.split_once(' ')?;
    if !tail.starts_with("@@") {
        return None;
    }
    let split_pair = |value: &str| -> Option<(i64, i64)> {
        match value.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((value.parse().ok()?, 1)),
        }
    };
    let (old_start, old_count) = split_pair(old)?;
    let (new_start, new_count) = split_pair(new)?;
    Some((old_start, old_count, new_start, new_count))
}

/// `reconstructOldText`: walks the diff rows against the new text, accepting
/// only rows whose anchors agree with the hunk headers.
pub fn reconstruct_old_text(rows: &[DiffViewLine], new_text: &str) -> Option<String> {
    let new_lines = split_lines(new_text);
    let mut old_lines: Vec<String> = Vec::new();
    let mut new_ptr = 0usize;
    for row in rows {
        if row.r#type == "hunk" {
            let (old_start, old_count, new_start, new_count) = parse_hunk_header(&row.text)?;
            let old_target = hunk_target(old_start, old_count);
            let new_target = hunk_target(new_start, new_count);
            if new_target < new_ptr as i64 || new_target > new_lines.len() as i64 {
                return None;
            }
            while (new_ptr as i64) < new_target {
                old_lines.push(new_lines[new_ptr].clone());
                new_ptr += 1;
            }
            if old_lines.len() as i64 != old_target {
                return None;
            }
            continue;
        }
        // A row with neither line number is unanchored (TS checks both are undefined).
        if row.oldNo == 0.0 && row.newNo == 0.0 {
            return None;
        }
        if row.r#type == "del" {
            old_lines.push(row.text.clone());
            continue;
        }
        if new_ptr >= new_lines.len() || new_lines[new_ptr] != row.text {
            return None;
        }
        new_ptr += 1;
        if row.r#type == "context" {
            old_lines.push(row.text.clone());
        }
    }
    while new_ptr < new_lines.len() {
        old_lines.push(new_lines[new_ptr].clone());
        new_ptr += 1;
    }
    Some(old_lines.join("\n"))
}

/// `buildFullDiffTexts`: null when the diff was truncated or empty, when the
/// new text is unavailable or too large, or when the reconstruction fails.
pub fn build_full_diff_texts(rows: &[DiffViewLine], truncated: bool, read_new_text: impl FnOnce() -> Option<String>) -> Option<DiffFullTexts> {
    if truncated || rows.is_empty() {
        return None;
    }
    let after = read_new_text().unwrap_or_default();
    if after.len() > MAX_HIGHLIGHT_CHARS || split_lines(&after).len() > MAX_FULL_DIFF_LINES {
        return None;
    }
    let before = reconstruct_old_text(rows, &after)?;
    if before.len() > MAX_HIGHLIGHT_CHARS || split_lines(&before).len() > MAX_FULL_DIFF_LINES {
        return None;
    }
    Some(DiffFullTexts { before, after })
}

#[cfg(test)]
mod diff_full_texts_tests {
    use super::*;

    fn row(kind: &str, text: &str, old_no: f64, new_no: f64) -> DiffViewLine {
        DiffViewLine { r#type: kind.to_string(), text: text.to_string(), oldNo: old_no, newNo: new_no }
    }

    #[core::prelude::v1::test]
    fn parses_hunk_targets_and_headers() {
        assert_eq!(hunk_target(1, 1), 0);
        assert_eq!(hunk_target(3, 0), 3);
        assert_eq!(parse_hunk_header("@@ -1,2 +1,3 @@ context"), Some((1, 2, 1, 3)));
        assert_eq!(parse_hunk_header("@@ -5 +7 @@"), Some((5, 1, 7, 1)));
        assert_eq!(parse_hunk_header("@@ -5 +7"), None);
        assert_eq!(parse_hunk_header("not a hunk"), None);
    }

    #[core::prelude::v1::test]
    fn reconstructs_old_text_from_rows() {
        let rows = vec![
            row("hunk", "@@ -1,3 +1,3 @@", 0.0, 0.0),
            row("context", "a", 1.0, 1.0),
            row("del", "b-old", 2.0, 0.0),
            row("add", "b-new", 0.0, 2.0),
            row("context", "c", 3.0, 3.0),
        ];
        assert_eq!(reconstruct_old_text(&rows, "a\nb-new\nc"), Some("a\nb-old\nc".to_string()));
        // A mismatched context row fails.
        assert_eq!(reconstruct_old_text(&rows, "a\nWRONG\nc"), None);
        // Without a hunk header the context row is still consumed as body text.
        assert_eq!(reconstruct_old_text(&[row("context", "a", 1.0, 1.0)], "a"), Some("a".to_string()));
        // A row with neither line number is rejected.
        assert_eq!(reconstruct_old_text(&[row("hunk", "@@ -1 +1 @@", 0.0, 0.0), row("context", "a", 0.0, 0.0)], "a"), None);
        // The trailing text is appended.
        let appended = vec![row("hunk", "@@ -0,0 +1,2 @@", 0.0, 0.0), row("add", "x", 0.0, 1.0), row("add", "y", 0.0, 2.0)];
        assert_eq!(reconstruct_old_text(&appended, "x\ny"), Some(String::new()));
    }

    #[core::prelude::v1::test]
    fn builds_full_diff_texts_with_limits() {
        let rows = vec![row("hunk", "@@ -1,2 +1,2 @@", 0.0, 0.0), row("context", "a", 1.0, 1.0), row("del", "b", 2.0, 0.0)];
        let texts = build_full_diff_texts(&rows, false, || Some("a".to_string())).unwrap();
        assert_eq!(texts.before, "a\nb");
        assert_eq!(texts.after, "a");
        assert_eq!(build_full_diff_texts(&rows, true, || Some("a".to_string())), None);
        assert_eq!(build_full_diff_texts(&[], false, || Some("a".to_string())), None);
        let huge = "x".repeat(MAX_HIGHLIGHT_CHARS + 1);
        assert_eq!(build_full_diff_texts(&rows, false, || Some(huge)), None);
        // No new text: the hunk header targets line 1 but the text has no lines.
        assert_eq!(build_full_diff_texts(&rows, false, || None), None);
    }
}
