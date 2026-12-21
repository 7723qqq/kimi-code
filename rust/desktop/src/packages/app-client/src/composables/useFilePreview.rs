//! Port of `packages/app-client/src/composables/useFilePreview.ts`.
//!
//! The TS composable binds Vue refs to the files API and object URLs. Rust
//! keeps the pure helpers: media MIME by extension, binary sniffing, absolute
//! path normalization, client/relative path math, the preview-path validator
//! and the load-state rules.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::lib::is_absolute_local_path::is_absolute_local_path;
use crate::packages::app_core::src::lib::normalize_relative_path::normalize_relative_path;
use crate::packages::app_core::src::lib::path_relative_to::path_relative_to;
use crate::packages::app_core::src::lib::resolve_local_path::resolve_local_path;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useFilePreview.ts";
pub const TS_LINES: usize = 453;

pub const TS_FUNCTIONS: &[&str] = &["useFilePreview"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FilePreviewClient", "interface"),
    ("UseFilePreviewOptions", "interface"),
    ("useFilePreview", "function"),
];

pub const FS_PATH_NOT_FOUND: i64 = 40409;
pub const FS_TOO_LARGE: i64 = 41302;
pub const MAX_BINARY_SAMPLE: usize = 4096;

pub const MEDIA_PREVIEW_MIME: &[(&str, &str)] = &[
    (".png", "image/png"),
    (".jpg", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".gif", "image/gif"),
    (".webp", "image/webp"),
    (".bmp", "image/bmp"),
    (".ico", "image/x-icon"),
    (".avif", "image/avif"),
    (".pdf", "application/pdf"),
];

/// `mediaMimeForPath`: the MIME for a known media extension (case-insensitive).
pub fn media_mime_for_path(path: &str) -> Option<&'static str> {
    let dot = path.rfind('.')?;
    let extension = &path[dot..];
    if extension.contains('/') || extension.contains('\\') {
        return None;
    }
    MEDIA_PREVIEW_MIME
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(extension))
        .map(|(_, mime)| *mime)
}

/// `looksBinary`: a NUL byte in the sample.
pub fn looks_binary(sample: &[u8]) -> bool {
    sample.contains(&0)
}

/// `normalizeAbsolutePath`: collapse `.`/`..` and repeated separators; a drive
/// keeps `c:` and UNC paths are left alone.
pub fn normalize_absolute_path(path: &str) -> String {
    if path.starts_with("\\\\") {
        return path.to_string();
    }
    let bytes = path.as_bytes();
    let drive = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        path[..2].to_string()
    } else {
        String::new()
    };
    let rest = &path[drive.len()..];
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split(['\\', '/']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            out.pop();
            continue;
        }
        out.push(part);
    }
    if drive.is_empty() {
        format!("/{}", out.join("/"))
    } else {
        format!("{drive}/{}", out.join("/"))
    }
}

/// `trimTrailingSlash`: keep a single-character path as is.
pub fn trim_trailing_slash(path: &str) -> String {
    if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path.to_string()
    }
}

/// `toClientPath`: relative paths resolve against a non-cwd root.
pub fn to_client_path(path: &str, root: &str, cwd: &str) -> String {
    if root.is_empty() || root == cwd || is_absolute_local_path(path) {
        return path.to_string();
    }
    format!("{}/{}", trim_trailing_slash(root), path)
}

/// Splits on either separator and reports whether any `..` remains.
pub fn has_parent_segment(path: &str) -> bool {
    path.split(['\\', '/']).any(|segment| segment == "..")
}

/// `workspaceRelativePath`: relative to the root, rejecting escapes.
pub fn workspace_relative_path(abs_path: &str, root: &str) -> Option<String> {
    let relative = path_relative_to(abs_path, root)?;
    if has_parent_segment(&relative) {
        return None;
    }
    let normalized = normalize_relative_path(&relative);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// `previewAbsolutePath`: the normalized path resolved against the root.
pub fn preview_absolute_path(target_path: &str, normalized: Option<&str>, root: &str) -> String {
    match normalized {
        None => target_path.to_string(),
        Some(normalized) => {
            if root.is_empty() {
                normalized.to_string()
            } else {
                resolve_local_path(root, normalized)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NormalizedPreviewPath {
    Path(String),
    Error(&'static str),
}

pub const ERROR_EMPTY_PATH: &str = "filePreview.errors.emptyPath";
pub const ERROR_UNSUPPORTED_PATH: &str = "filePreview.errors.unsupportedPath";
pub const ERROR_OUTSIDE_WORKSPACE: &str = "filePreview.errors.outsideWorkspace";
pub const ERROR_IS_DIRECTORY: &str = "filePreview.errors.isDirectory";

/// `normalizePreviewPath`: trims, rejects URLs/`~`/escapes, requires absolute
/// paths to stay under the root, and rejects empty results.
pub fn normalize_preview_path(input_path: &str, root: &str) -> NormalizedPreviewPath {
    let raw = input_path.trim();
    if raw.is_empty() {
        return NormalizedPreviewPath::Error(ERROR_EMPTY_PATH);
    }
    if is_scheme_url(raw) {
        return NormalizedPreviewPath::Error(ERROR_UNSUPPORTED_PATH);
    }
    if raw.starts_with('~') {
        return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
    }
    let cwd = trim_trailing_slash(root);
    if raw.starts_with('/') {
        if cwd.is_empty() || (raw != cwd && !raw.starts_with(&format!("{cwd}/"))) {
            return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
        }
        let relative = if raw == cwd { "" } else { &raw[cwd.len() + 1..] };
        if has_parent_segment(relative) {
            return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
        }
        let path = normalize_relative_path(relative);
        return if path.is_empty() {
            NormalizedPreviewPath::Error(ERROR_IS_DIRECTORY)
        } else {
            NormalizedPreviewPath::Path(path)
        };
    }
    if has_parent_segment(raw) {
        return NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE);
    }
    let path = normalize_relative_path(raw);
    if path.is_empty() {
        NormalizedPreviewPath::Error(ERROR_EMPTY_PATH)
    } else {
        NormalizedPreviewPath::Path(path)
    }
}

/// `^[a-z][a-z0-9+.-]*://` (case-insensitive).
fn is_scheme_url(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return false;
    };
    !scheme.is_empty()
        && scheme.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && scheme.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '.' | '-'))
        && rest.len() < raw.len()
}

/// `fsTooLargeTotalSize`: the `(<n> bytes >` prefix of the daemon message when
/// it is a safe integer.
pub fn fs_too_large_total_size(message: &str) -> Option<u64> {
    let start = message.find('(')?;
    let rest = &message[start + 1..];
    let end = rest.find(" bytes >")?;
    let digits = &rest[..end];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().filter(|value| *value <= 9_007_199_254_740_991)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileReadError {
    pub api_code: Option<i64>,
    pub file_too_large: bool,
    pub message: String,
}

pub fn is_not_found_error(error: &FileReadError) -> bool {
    error.api_code == Some(FS_PATH_NOT_FOUND)
}

pub fn is_fs_too_large_error(error: &FileReadError) -> bool {
    error.api_code == Some(FS_TOO_LARGE) || error.file_too_large
}

/// `settleLoadingState`: a preserved load ends "refreshing", otherwise "loading".
pub fn settle_loading_state(preserve: bool) -> &'static str {
    if preserve {
        "refreshing"
    } else {
        "loading"
    }
}

/// `refreshFilePreview` guard: only with a target and no refresh in flight.
pub fn can_refresh_preview(has_target: bool, refreshing: bool) -> bool {
    has_target && !refreshing
}

/// `previewExternalActions`: a target and a normalized path are both needed.
pub fn preview_external_actions(has_target: bool, has_normalized_path: bool) -> bool {
    has_target && has_normalized_path
}

/// `previewDownloadUrl` is only non-null for a normalized path.
pub fn preview_download_path(normalized: Option<&str>, root: &str, cwd: &str) -> Option<String> {
    let path = normalized?;
    Some(to_client_path(path, root, cwd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_media_mimes() {
        assert_eq!(media_mime_for_path("a/b/shot.PNG"), Some("image/png"));
        assert_eq!(media_mime_for_path("doc.pdf"), Some("application/pdf"));
        assert_eq!(media_mime_for_path("notes.txt"), None);
        assert_eq!(media_mime_for_path("no-extension"), None);
        assert_eq!(media_mime_for_path("dir.png/file"), None);
    }

    #[core::prelude::v1::test]
    fn normalizes_paths() {
        assert_eq!(normalize_absolute_path("/a/./b/../c//d"), "/a/c/d");
        assert_eq!(normalize_absolute_path("C:\\repo\\a\\..\\b"), "C:/repo/b");
        assert_eq!(normalize_absolute_path("\\\\server\\share"), "\\\\server\\share");
        assert_eq!(normalize_absolute_path("rel"), "/rel");
        assert_eq!(trim_trailing_slash("/a/b/"), "/a/b");
        assert_eq!(trim_trailing_slash("/"), "/");
        assert_eq!(trim_trailing_slash("x"), "x");
        assert!(looks_binary(&[1, 0, 2]));
        assert!(!looks_binary(&[1, 2, 3]));
    }

    #[core::prelude::v1::test]
    fn computes_client_and_relative_paths() {
        assert_eq!(to_client_path("a.rs", "", "/repo"), "a.rs");
        assert_eq!(to_client_path("a.rs", "/repo", "/repo"), "a.rs");
        assert_eq!(to_client_path("a.rs", "/other/", "/repo"), "/other/a.rs");
        assert_eq!(to_client_path("/abs/a.rs", "/other", "/repo"), "/abs/a.rs");
        assert!(has_parent_segment("a/../b"));
        assert!(has_parent_segment("a\\..\\b"));
        assert!(!has_parent_segment("a/b"));
        assert_eq!(workspace_relative_path("/repo/src/a.rs", "/repo"), Some("src/a.rs".to_string()));
        assert_eq!(workspace_relative_path("/repo/../escape.rs", "/repo"), None);
        assert_eq!(workspace_relative_path("/repo", "/repo"), None);
        assert_eq!(preview_absolute_path("x", None, "/repo"), "x");
        assert_eq!(preview_absolute_path("x", Some("a/b"), ""), "a/b");
        assert_eq!(preview_absolute_path("x", Some("a/b"), "/repo"), resolve_local_path("/repo", "a/b"));
    }

    #[core::prelude::v1::test]
    fn validates_preview_paths() {
        assert_eq!(normalize_preview_path("  ", "/repo"), NormalizedPreviewPath::Error(ERROR_EMPTY_PATH));
        assert_eq!(normalize_preview_path("https://x/y", "/repo"), NormalizedPreviewPath::Error(ERROR_UNSUPPORTED_PATH));
        assert_eq!(normalize_preview_path("~/x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/elsewhere/x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/repo/../x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("/repo", "/repo"), NormalizedPreviewPath::Error(ERROR_IS_DIRECTORY));
        assert_eq!(normalize_preview_path("/repo/src/a.rs", "/repo/"), NormalizedPreviewPath::Path("src/a.rs".to_string()));
        assert_eq!(normalize_preview_path("../x", "/repo"), NormalizedPreviewPath::Error(ERROR_OUTSIDE_WORKSPACE));
        assert_eq!(normalize_preview_path("src/a.rs", "/repo"), NormalizedPreviewPath::Path("src/a.rs".to_string()));
        assert_eq!(normalize_preview_path("./", "/repo"), NormalizedPreviewPath::Error(ERROR_EMPTY_PATH));
    }

    #[core::prelude::v1::test]
    fn reads_too_large_sizes_and_settles() {
        assert_eq!(fs_too_large_total_size("Error (12345 bytes > 1000)"), Some(12345));
        assert_eq!(fs_too_large_total_size("no size here"), None);
        assert_eq!(fs_too_large_total_size("(abc bytes > 1)"), None);
        let not_found = FileReadError { api_code: Some(FS_PATH_NOT_FOUND), ..Default::default() };
        assert!(is_not_found_error(&not_found));
        assert!(!is_fs_too_large_error(&not_found));
        assert!(is_fs_too_large_error(&FileReadError { api_code: Some(FS_TOO_LARGE), ..Default::default() }));
        assert!(is_fs_too_large_error(&FileReadError { file_too_large: true, ..Default::default() }));
        assert_eq!(settle_loading_state(true), "refreshing");
        assert_eq!(settle_loading_state(false), "loading");
        assert!(can_refresh_preview(true, false));
        assert!(!can_refresh_preview(true, true));
        assert!(preview_external_actions(true, true));
        assert!(!preview_external_actions(true, false));
        assert_eq!(preview_download_path(None, "/repo", "/repo"), None);
        assert_eq!(preview_download_path(Some("a.rs"), "/repo", "/repo"), Some("a.rs".to_string()));
    }
}
