//! Port of `packages/app-markdown/src/lib/filePathLinks.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::packages::app_core::src::lib::is_absolute_local_path::isAbsoluteLocalPath;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/filePathLinks.ts";
pub const TS_LINES: usize = 213;

pub const TS_FUNCTIONS: &[&str] = &[
    "isRelativeLinkCandidate",
    "collectFilePathAliases",
    "parseFilePathLinkCandidate",
    "findFilePathLinks",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FilePathLink", "interface"),
    ("FilePathLinkMatch", "interface"),
    ("FindFilePathLinksOptions", "interface"),
    ("FilePathResolution", "interface"),
    ("isRelativeLinkCandidate", "function"),
    ("collectFilePathAliases", "function"),
    ("parseFilePathLinkCandidate", "function"),
    ("findFilePathLinks", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilePathLink {
    pub path: String,
    pub line: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilePathLinkMatch {
    pub path: String,
    pub line: Option<f64>,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindFilePathLinksOptions {
    pub aliases: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilePathResolution {
    pub path: String,
    pub assumed: bool,
}

pub const COMMON_FILE_EXTENSIONS: &[&str] = &[
    "cjs", "css", "csv", "gif", "htm", "html", "jpeg", "jpg", "js", "json", "jsx", "log",
    "md", "mjs", "pdf", "png", "scss", "svg", "ts", "tsx", "txt", "vue", "webp", "xml",
    "yaml", "yml",
];

pub const COMMON_FILENAMES: &[&str] = &[
    "AGENTS.md",
    "CHANGELOG.md",
    "Dockerfile",
    "LICENSE",
    "Makefile",
    "README.md",
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "tsconfig.json",
    "vite.config.ts",
];

const EXT_PATTERN: &[&str] = &[
    "html", "jpeg", "json", "scss", "webp", "yaml", "css", "csv", "gif", "htm", "jpg", "jsx",
    "log", "mjs", "pdf", "png", "svg", "tsx", "txt", "vue", "xml", "yml", "cjs", "js", "md",
    "ts",
];

const PATH_SEGMENT: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.@+()[]-";

pub fn isRelativeLinkCandidate(path: &str) -> bool {
    if path.starts_with('~') {
        return false;
    }
    if isAbsoluteLocalPath(path) {
        return false;
    }
    !path.replace('\\', "/").split('/').any(|segment| segment == "..")
}

fn has_common_file_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    COMMON_FILE_EXTENSIONS.iter().any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn is_common_filename(name: &str) -> bool {
    COMMON_FILENAMES.iter().any(|candidate| *candidate == name)
}

fn is_token_char(ch: char) -> bool {
    PATH_SEGMENT.contains(ch)
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_quote(ch: char) -> bool {
    ch == '"' || ch == '\''
}

pub fn collect_file_path_aliases(text: &str) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    let mut i = 0usize;
    while i < text.len() {
        let rest = &text[i..];
        let lower_rest = rest.chars().take(5).collect::<String>().to_ascii_lowercase();
        let key_len = if lower_rest.starts_with("path=") {
            5
        } else if lower_rest.starts_with("src=") {
            4
        } else {
            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            continue;
        };
        if i > 0 && text[..i].chars().last().map(is_word_char).unwrap_or(false) {
            i += 1;
            continue;
        }
        let after_key = i + key_len;
        let Some(quote_char) = text[after_key..].chars().next() else {
            i += 1;
            continue;
        };
        if !is_quote(quote_char) {
            i += 1;
            continue;
        }
        let value_start = after_key + 1;
        let mut value_end = None;
        for (offset, ch) in text[value_start..].char_indices() {
            if is_quote(ch) {
                value_end = Some(value_start + offset);
                break;
            }
        }
        let Some(value_end) = value_end else {
            i += 1;
            continue;
        };
        let value = &text[value_start..value_end];
        if value.starts_with('/') && has_common_file_extension(value) {
            if let Some(basename) = value.split('/').last() {
                if !basename.is_empty() {
                    aliases.insert(basename.to_string(), value.to_string());
                }
            }
        }
        let close_len = text[value_end..].chars().next().map(char::len_utf8).unwrap_or(0);
        i = value_end + close_len;
    }
    aliases
}

pub fn parse_file_path_link_candidate(
    text: &str,
    options: Option<&FindFilePathLinksOptions>,
) -> Option<FilePathLink> {
    let trimmed = text.trim();
    if trimmed.is_empty() || starts_with_scheme(trimmed) {
        return None;
    }
    let (prefix, line_raw) = split_line_suffix(trimmed);
    let mut path = strip_trailing_punctuation(prefix);
    if path.is_empty() {
        return None;
    }
    let basename = path.split('/').last().unwrap_or(path.as_str());
    let has_separator = path.contains('/');
    let has_known_name = is_common_filename(basename);
    let has_known_extension = has_common_file_extension(basename);
    if has_separator && !has_known_name && !has_known_extension {
        return None;
    }
    if !has_separator && !has_known_name {
        match options.and_then(|opts| opts.aliases.get(basename)).cloned() {
            Some(alias) => path = alias,
            None => return None,
        }
    }
    let line = match line_raw {
        Some(raw) if !raw.is_empty() => raw.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0),
        _ => None,
    };
    Some(FilePathLink { path, line })
}

fn starts_with_scheme(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1usize;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'.' | b'-')) {
        i += 1;
    }
    text[i..].starts_with("://")
}

fn split_line_suffix(trimmed: &str) -> (&str, Option<&str>) {
    let bytes = trimmed.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b':' {
            if i + 1 < bytes.len() && bytes[i + 1..].iter().all(u8::is_ascii_digit) {
                return (&trimmed[..i], Some(&trimmed[i + 1..]));
            }
        } else if bytes[i] == b'#' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j] == b'L' || bytes[j] == b'l') {
                j += 1;
            }
            if j < bytes.len() && bytes[j..].iter().all(u8::is_ascii_digit) {
                return (&trimmed[..i], Some(&trimmed[j..]));
            }
        }
    }
    (trimmed, None)
}

fn strip_trailing_punctuation(value: &str) -> String {
    let punctuation = [')', ',', '.', ';', '!', '?', '，', '。', '；', '！', '？', '）'];
    value.trim_end_matches(|ch| punctuation.contains(&ch)).to_string()
}

fn find_path_connector(raw_path: &str) -> Option<usize> {
    let lower = raw_path.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b' ' {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < bytes.len() && bytes[j] == b' ' {
            j += 1;
        }
        let word_start = j;
        while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
            j += 1;
        }
        let word = &lower[word_start..j];
        let mut k = j;
        while k < bytes.len() && bytes[k] == b' ' {
            k += 1;
        }
        if (word == "and" || word == "or") && k > word_start && start < word_start {
            let suffix = &raw_path[k..];
            let prefix = &raw_path[..start];
            let suffix_starts_path = suffix.starts_with('~')
                || suffix.starts_with("./")
                || suffix.starts_with("../")
                || suffix.starts_with('/');
            let suffix_common_name = !suffix.contains('/') && is_common_filename(suffix);
            let prefix_has_extension = ends_with_dot_alnum(prefix);
            if suffix_starts_path || suffix_common_name || prefix_has_extension {
                return Some(start);
            }
            i = k;
            continue;
        }
        i += 1;
    }
    None
}

fn ends_with_dot_alnum(value: &str) -> bool {
    let Some(dot) = value.rfind('.') else { return false; };
    let tail = &value[dot + 1..];
    !tail.is_empty() && tail.chars().all(|ch| ch.is_ascii_alphanumeric())
}

fn is_delimiter(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(ch) => {
            ch.is_whitespace()
                || matches!(
                    ch,
                    ')' | '"' | '\'' | ']' | '}' | '>' | '.' | ',' | ';' | '!' | '?' | '，' | '。'
                        | '；' | '！' | '？' | '）'
                )
        }
    }
}

struct SuffixMatch {
    raw_end: usize,
    match_end: usize,
    line: Option<String>,
}

fn match_suffix(text: &str, raw_end: usize) -> Option<SuffixMatch> {
    let rest = &text[raw_end..];
    if rest.starts_with('.') {
        let mut chars = rest.chars();
        chars.next();
        if chars.next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false) {
            return None;
        }
    }
    let bytes = rest.as_bytes();
    if !bytes.is_empty() && (bytes[0] == b'#' || bytes[0] == b':') {
        let mut j;
        if bytes[0] == b'#' {
            j = 1;
            if j < bytes.len() && (bytes[j] == b'L' || bytes[j] == b'l') {
                j += 1;
            }
        } else {
            j = 1;
        }
        let digit_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > digit_start {
            let after = rest[j..].chars().next();
            if is_delimiter(after) {
                return Some(SuffixMatch {
                    raw_end,
                    match_end: raw_end + j,
                    line: Some(rest[digit_start..j].to_string()),
                });
            }
            return None;
        }
    }
    if is_delimiter(rest.chars().next()) {
        Some(SuffixMatch { raw_end, match_end: raw_end, line: None })
    } else {
        None
    }
}

fn char_at(text: &str, index: usize) -> Option<char> {
    text.get(index..).and_then(|rest| rest.chars().next())
}

fn ends_with_extension_at(text: &str, start: usize, end: usize) -> bool {
    let lower = text[start..end].to_ascii_lowercase();
    EXT_PATTERN.iter().any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn ends_with_common_filename_at(text: &str, start: usize, end: usize) -> bool {
    let lower = text[start..end].to_ascii_lowercase();
    COMMON_FILENAMES.iter().any(|name| lower.ends_with(&name.to_ascii_lowercase()))
}

fn is_valid_alt1_path(raw: &str) -> bool {
    if !raw.contains('/') {
        return false;
    }
    let mut body = raw;
    let mut had_prefix = false;
    for prefix in ["~/", "../", "./", "/", "~"] {
        if body.starts_with(prefix) {
            body = &body[prefix.len()..];
            had_prefix = true;
            break;
        }
    }
    if body.is_empty() || body.starts_with('/') || body.ends_with('/') {
        return false;
    }
    let segments: Vec<&str> = body.split('/').collect();
    if segments.len() < 2 {
        return false;
    }
    segments.iter().enumerate().all(|(index, segment)| {
        !segment.is_empty()
            && !segment.chars().all(|ch| ch == ' ')
            && segment.chars().all(|ch| is_token_char(ch) || ch == ' ')
            && !segment.ends_with(' ')
            && (had_prefix || index != 0 || segment.chars().all(is_token_char))
    })
}

fn is_valid_alt2_path(raw: &str) -> bool {
    let mut body = raw;
    for prefix in ["~/", "../", "./", "/", "~"] {
        if body.starts_with(prefix) {
            body = &body[prefix.len()..];
            break;
        }
    }
    if body.is_empty() || body.starts_with('/') || body.ends_with('/') {
        return false;
    }
    let segments: Vec<&str> = body.split('/').collect();
    if segments.len() < 2 {
        return false;
    }
    segments.iter().all(|segment| !segment.is_empty() && segment.chars().all(is_token_char))
}

fn match_group_at(text: &str, group_start: usize) -> Option<SuffixMatch> {
    let bytes = text.as_bytes();
    let mut end_limit = group_start;
    while end_limit < bytes.len() {
        let ch = char_at(text, end_limit)?;
        if ch == '~' && end_limit == group_start {
            end_limit += ch.len_utf8();
            continue;
        }
        if !(is_token_char(ch) || ch == '/' || ch == ' ') {
            break;
        }
        end_limit += ch.len_utf8();
    }
    let mut pos = end_limit;
    while pos > group_start {
        let prev = char_at(text, pos - 1)?;
        if is_token_char(prev) {
            let raw = &text[group_start..pos];
            let ends_name = ends_with_extension_at(text, group_start, pos)
                || ends_with_common_filename_at(text, group_start, pos);
            if ends_name && is_valid_alt1_path(raw) {
                if let Some(found) = match_suffix(text, pos) {
                    return Some(found);
                }
            }
        }
        pos -= prev.len_utf8();
    }

    let mut plain_limit = group_start;
    if char_at(text, group_start) == Some('~') {
        plain_limit += 1;
    }
    while plain_limit < bytes.len() {
        let Some(ch) = char_at(text, plain_limit) else { break; };
        if is_token_char(ch) || ch == '/' {
            plain_limit += ch.len_utf8();
        } else {
            break;
        }
    }
    let mut pos = plain_limit;
    while pos > group_start {
        let prev = char_at(text, pos - 1)?;
        if is_token_char(prev) {
            let raw = &text[group_start..pos];
            if is_valid_alt2_path(raw) {
                if let Some(found) = match_suffix(text, pos) {
                    return Some(found);
                }
            }
        }
        pos -= prev.len_utf8();
    }

    let mut token_limit = group_start;
    while token_limit < bytes.len() {
        let Some(ch) = char_at(text, token_limit) else { break; };
        if is_token_char(ch) {
            token_limit += ch.len_utf8();
        } else {
            break;
        }
    }
    let mut pos = token_limit;
    while pos > group_start {
        let prev = char_at(text, pos - 1)?;
        if is_token_char(prev) && ends_with_extension_at(text, group_start, pos) {
            if let Some(found) = match_suffix(text, pos) {
                return Some(found);
            }
        }
        pos -= prev.len_utf8();
    }
    None
}

fn is_boundary_before(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '(' | '[' | '{' | '"' | '\'' | '`')
}

struct PathRegexMatch {
    match_start: usize,
    group_start: usize,
    raw_path: String,
    line: Option<String>,
    match_end: usize,
}

fn exec_path_re(text: &str, search_start: usize) -> Option<PathRegexMatch> {
    if search_start > text.len() {
        return None;
    }
    if search_start == 0 {
        let found = match_group_at(text, 0)?;
        return Some(PathRegexMatch {
            match_start: 0,
            group_start: 0,
            raw_path: text[0..found.raw_end].to_string(),
            line: found.line,
            match_end: found.match_end,
        });
    }
    let ch = char_at(text, search_start)?;
    if !is_boundary_before(ch) {
        return None;
    }
    let group_start = search_start + ch.len_utf8();
    let found = match_group_at(text, group_start)?;
    Some(PathRegexMatch {
        match_start: search_start,
        group_start,
        raw_path: text[group_start..found.raw_end].to_string(),
        line: found.line,
        match_end: found.match_end,
    })
}

struct Candidate {
    index: usize,
    end: usize,
}

fn candidate_char(ch: char) -> bool {
    is_token_char(ch) && ch != '/'
}

fn collect_candidates(text: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        let rest = &text[i..];
        let bytes = rest.as_bytes();
        let mut local = 0usize;
        if bytes.first() == Some(&b'~') {
            local += 1;
        }
        if bytes.get(local) == Some(&b'/') {
            local += 1;
        }
        let first_start = local;
        while local < bytes.len() {
            let Some(ch) = char_at(rest, local) else { break; };
            if candidate_char(ch) {
                local += ch.len_utf8();
            } else {
                break;
            }
        }
        if local == first_start {
            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            continue;
        }
        loop {
            if bytes.get(local) != Some(&b'/') {
                break;
            }
            let seg_start = local + 1;
            let mut seg_end = seg_start;
            while seg_end < bytes.len() {
                let Some(ch) = char_at(rest, seg_end) else { break; };
                if candidate_char(ch) {
                    seg_end += ch.len_utf8();
                } else {
                    break;
                }
            }
            if seg_end == seg_start {
                break;
            }
            local = seg_end;
        }
        out.push(Candidate { index: i, end: i + local });
        i += local;
    }
    out
}

pub fn find_file_path_links(
    text: &str,
    options: Option<&FindFilePathLinksOptions>,
) -> Vec<FilePathLinkMatch> {
    let mut out = Vec::new();
    let mut scanned_until = 0usize;
    for candidate in collect_candidates(text) {
        let candidate_start = candidate.index.max(scanned_until);
        if candidate_start >= candidate.end {
            continue;
        }
        let search_start = if candidate_start == 0 {
            0
        } else {
            let prev = char_at(text, candidate_start - 1).unwrap();
            if is_boundary_before(prev) {
                candidate_start - prev.len_utf8()
            } else {
                let slice = &text[candidate_start..candidate.end];
                match slice.find(['(', '[']) {
                    Some(offset) => candidate_start + offset,
                    None => continue,
                }
            }
        };
        let Some(matched) = exec_path_re(text, search_start) else { continue; };
        scanned_until = matched.match_end;
        let prefix_length = matched.group_start - matched.match_start;
        let raw_path = matched.raw_path.as_str();
        let connector = find_path_connector(raw_path);
        let candidate_path = match connector {
            Some(index) => &raw_path[..index],
            None => raw_path,
        };
        if let Some(index) = connector {
            scanned_until = matched.match_start + prefix_length + index;
        }
        let line_suffix = if connector.is_some() { None } else { matched.line.clone() };
        let mut link_text = candidate_path.to_string();
        if line_suffix.is_some() {
            link_text.push_str(&text[matched.group_start + raw_path.len()..matched.match_end]);
        }
        link_text = strip_trailing_punctuation(&link_text);
        let Some(parsed) = parse_file_path_link_candidate(&link_text, options) else { continue; };
        let start = matched.match_start + prefix_length;
        let end = start + link_text.len();
        out.push(FilePathLinkMatch {
            path: parsed.path,
            line: parsed.line,
            start,
            end,
            text: link_text,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<(String, Option<f64>)> {
        find_file_path_links(text, None)
            .into_iter()
            .map(|item| (item.text, item.line))
            .collect()
    }

    #[test]
    fn matches_ts_find_file_path_links_samples() {
        assert_eq!(texts("README.md"), vec![("README.md".into(), None)]);
        assert_eq!(
            texts("see packages/app-client/src/lib/foo.ts:12"),
            vec![("packages/app-client/src/lib/foo.ts:12".into(), Some(12.0))]
        );
        assert_eq!(
            texts("see /abs/path/foo.ts#L3"),
            vec![("/abs/path/foo.ts#L3".into(), Some(3.0))]
        );
        let spaced = find_file_path_links("open src/my file.ts and packages/a/b.ts then continue", None);
        assert_eq!(spaced.len(), 2);
        assert_eq!(spaced[0].path, "src/my file.ts");
        assert_eq!((spaced[0].start, spaced[0].end), (5, 19));
        assert_eq!(spaced[1].path, "packages/a/b.ts");
        assert_eq!((spaced[1].start, spaced[1].end), (24, 39));
        let both = find_file_path_links("read src/a/foo.ts and tests/b/bar.ts", None);
        assert_eq!(both.iter().map(|m| m.path.as_str()).collect::<Vec<_>>(), vec!["src/a/foo.ts", "tests/b/bar.ts"]);
        assert_eq!(texts("foo/bar.txt:5, end"), vec![("foo/bar.txt:5".into(), Some(5.0))]);
        assert_eq!(texts("use ./src/index.ts:3 please"), vec![("./src/index.ts:3".into(), Some(3.0))]);
        assert_eq!(texts("~/.kimi/config.yaml"), vec![("~/.kimi/config.yaml".into(), None)]);
        assert!(texts("C:\\Users\\x\\a.ts").is_empty());
        let unix = find_file_path_links("check C:/repo/src/a.ts and ../foo/bar.ts", None);
        assert_eq!(unix.len(), 1);
        assert_eq!(unix[0].path, "../foo/bar.ts");
        assert_eq!((unix[0].start, unix[0].end), (27, 40));
        assert!(texts("path=src/a/b.ts:2").is_empty());
        assert_eq!(texts("foo.md bar baz/qux.ts"), vec![("baz/qux.ts".into(), None)]);
        let bracket = find_file_path_links("see [src/a/b.ts](x)", None);
        assert_eq!(bracket.len(), 1);
        assert_eq!(bracket[0].path, "[src/a/b.ts");
        assert_eq!(texts("a/b.ts. then"), vec![("a/b.ts".into(), None)]);
        assert_eq!(texts("src/app.vue:10"), vec![("src/app.vue:10".into(), Some(10.0))]);
        assert_eq!(texts("Dockerfile README.md Makefile"), vec![("README.md".into(), None)]);
        let attr = find_file_path_links("var path=\"/abs/dir/file.ts\" src='/x/y.ts'", None);
        assert_eq!(attr.len(), 2);
        assert_eq!(attr[0].path, "/abs/dir/file.ts");
        assert_eq!(attr[1].path, "/x/y.ts");
    }

    #[test]
    fn aliases_and_candidate_parsing() {
        let aliases = collect_file_path_aliases("var path=\"/abs/dir/file.ts\" src='/x/y.ts'");
        assert_eq!(aliases.get("file.ts").map(String::as_str), Some("/abs/dir/file.ts"));
        assert_eq!(aliases.get("y.ts").map(String::as_str), Some("/x/y.ts"));
        let parsed = parse_file_path_link_candidate("src/a.ts:12", None).unwrap();
        assert_eq!(parsed, FilePathLink { path: "src/a.ts".into(), line: Some(12.0) });
        let mut options = FindFilePathLinksOptions::default();
        options.aliases.insert("foo.ts".into(), "/x/foo.ts".into());
        let parsed = parse_file_path_link_candidate("foo.ts", Some(&options)).unwrap();
        assert_eq!(parsed.path, "/x/foo.ts");
        assert_eq!(parsed.line, None);
        assert_eq!(parse_file_path_link_candidate("foo.ts", None), None);
        assert_eq!(parse_file_path_link_candidate("https://x/y.ts", None), None);
        assert_eq!(parse_file_path_link_candidate("src/a.unknown", None), None);
        assert_eq!(
            parse_file_path_link_candidate("Dockerfile", None),
            Some(FilePathLink { path: "Dockerfile".into(), line: None })
        );
    }

    #[test]
    fn relative_link_candidate_rules() {
        assert!(isRelativeLinkCandidate("a/b.ts"));
        assert!(!isRelativeLinkCandidate("/a/b.ts"));
        assert!(!isRelativeLinkCandidate("a/../b.ts"));
        assert!(!isRelativeLinkCandidate("a\\..\\b.ts"));
        assert!(!isRelativeLinkCandidate("~/.x"));
        assert!(isRelativeLinkCandidate("a/..b/c.ts"));
    }
}