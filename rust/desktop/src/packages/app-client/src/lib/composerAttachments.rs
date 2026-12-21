//! Port of `packages/app-client/src/lib/composerAttachments.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn trailing_mention(value: &str) -> Option<(usize, String)> {
    let mut at: Option<(usize, usize)> = None;
    for (idx, ch) in value.char_indices() {
        if ch == '@' || ch == '＠' {
            let before_ok = idx == 0
                || value[..idx].chars().last().map(|c| {
                    c.is_whitespace()
                        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
                        || ('\u{3040}'..='\u{30FF}').contains(&c)
                        || ('\u{31F0}'..='\u{31FF}').contains(&c)
                        || ('\u{3400}'..='\u{4DBF}').contains(&c)
                        || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                        || ('\u{F900}'..='\u{FAFF}').contains(&c)
                        || ('\u{1100}'..='\u{11FF}').contains(&c)
                        || ('\u{3130}'..='\u{318F}').contains(&c)
                        || ('\u{AC00}'..='\u{D7A3}').contains(&c)
                        || ('\u{20000}'..='\u{2A6DF}').contains(&c)
                        || ('\u{2A700}'..='\u{2B81F}').contains(&c)
                }).unwrap_or(false);
            if before_ok {
                at = Some((idx, ch.len_utf8()));
            }
        }
    }
    let (idx, clen) = at?;
    let tail = &value[idx + clen..];
    if tail.chars().any(|c| c.is_whitespace()) || tail.chars().count() > 64 {
        return None;
    }
    Some((idx, tail.to_string()))
}

pub fn local_file_suggest(root: &str, query: &str) -> Vec<String> {
    let root_path = Path::new(root);
    let q = query.to_lowercase();
    let mut hits: Vec<String> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root_path.to_path_buf(), 0)];
    let mut scanned: usize = 0;
    'scan: while let Some((dir, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        if scanned > 6000 || hits.len() > 4096 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            scanned += 1;
            if scanned > 6000 {
                break 'scan;
            }
            let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if is_symlink {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !matches!(name.as_str(), ".git" | "target" | "node_modules" | "dist" | ".turbo") {
                    stack.push((path, depth + 1));
                }
            } else if q.is_empty()
                || name.to_lowercase().contains(&q)
                || path.to_string_lossy().to_lowercase().contains(&q)
            {
                if let Ok(rel) = path.strip_prefix(root_path) {
                    hits.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    hits.sort_by_key(|h| (h.len(), h.clone()));
    hits.truncate(8);
    hits
}
