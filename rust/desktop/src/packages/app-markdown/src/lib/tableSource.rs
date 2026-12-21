//! Port of `packages/app-markdown/src/lib/tableSource.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/tableSource.ts";
pub const TS_LINES: usize = 12;

pub const TS_FUNCTIONS: &[&str] = &["markdownTableSources"];

pub fn markdown_table_sources_with(
    text: &str,
    table_ranges: &[(usize, usize)],
) -> Vec<String> {
    if !text.contains('|') {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    table_ranges
        .iter()
        .filter_map(|(start, end)| {
            if *start >= *end || *end > lines.len() {
                return None;
            }
            Some(lines[*start..*end].join("\n"))
        })
        .collect()
}

/// Line-scan equivalent used when no markstream parser is mounted: contiguous
/// pipe-delimited lines containing a delimiter row form one table source.
pub fn markdown_table_sources(text: &str) -> Vec<String> {
    if !text.contains('|') {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut sources = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        let header = lines[i];
        let delim = lines[i + 1];
        if header.contains('|') && is_delimiter_row(delim) {
            let start = i;
            let mut end = i + 2;
            while end < lines.len() && lines[end].contains('|') && !lines[end].trim().is_empty() {
                end += 1;
            }
            sources.push(lines[start..end].join("\n"));
            i = end;
        } else {
            i += 1;
        }
    }
    sources
}

fn is_delimiter_row(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    trimmed
        .split('|')
        .filter(|c| !c.trim().is_empty())
        .all(|c| {
            let cell = c.trim().trim_matches(':');
            !cell.is_empty() && cell.chars().all(|ch| ch == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::markdown_table_sources;

    #[test]
    fn extracts_single_table_block() {
        let src = "intro\n| a | b |\n| --- | --- |\n| 1 | 2 |\nafter";
        assert_eq!(
            markdown_table_sources(src),
            vec!["| a | b |\n| --- | --- |\n| 1 | 2 |".to_string()]
        );
        assert!(markdown_table_sources("no pipes").is_empty());
    }
}