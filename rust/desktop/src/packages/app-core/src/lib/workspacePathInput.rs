//! Ported from packages/app-core/src/lib/workspacePathInput.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspacePathSeparator {
    Forward,
    Back,
}

impl WorkspacePathSeparator {
    pub fn as_char(self) -> char {
        match self {
            WorkspacePathSeparator::Forward => '/',
            WorkspacePathSeparator::Back => '\\',
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WorkspacePathSeparator::Forward => "/",
            WorkspacePathSeparator::Back => "\\",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedWorkspacePathInput {
    pub target: String,
    pub parent: String,
    pub base: String,
    pub separator: WorkspacePathSeparator,
}

pub fn normalize_ws_key(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    let bytes = slashed.as_bytes();
    let shaped = slashed.starts_with("//")
        || (bytes.len() > 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/');
    let key = slashed.trim_end_matches('/');
    if shaped {
        key.to_lowercase()
    } else {
        key.to_string()
    }
}

pub fn is_workspace_path_input(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.starts_with('/') || trimmed.starts_with("\\\\") {
        return true;
    }
    if trimmed == "~" || trimmed.starts_with("~/") {
        return true;
    }
    windows_drive_prefix(trimmed).is_some()
}

pub fn expand_workspace_path_tilde(raw: &str, home_path: &str) -> String {
    if raw == "~" {
        return if home_path.is_empty() { raw.to_string() } else { home_path.to_string() };
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        let home = if home_path.is_empty() { "~" } else { home_path };
        return format!("{}{}", home, format!("/{}", rest));
    }
    raw.to_string()
}

fn windows_drive_prefix(path: &str) -> Option<usize> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        Some(3)
    } else {
        None
    }
}

pub fn is_windows_path(path: &str) -> bool {
    windows_drive_prefix(path).is_some() || path.starts_with("\\\\") || path.starts_with("//")
}

fn normalize_forward_slashes(path: &str) -> String {
    if path.starts_with("//") && !path.starts_with("///") {
        let tail = path[2..].split('/').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
        return format!("//{}", tail);
    }
    let mut out = String::with_capacity(path.len());
    let mut prev_slash = false;
    for ch in path.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push(ch);
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    out
}

fn root_length(path: &str) -> usize {
    if windows_drive_prefix(path).is_some() {
        3
    } else if path.starts_with("\\\\") || path.starts_with("//") {
        2
    } else if path.starts_with('/') {
        1
    } else {
        0
    }
}

pub fn parse_workspace_path_input(raw: &str, home_path: &str) -> ParsedWorkspacePathInput {
    let mut target = normalize_forward_slashes(&expand_workspace_path_tilde(raw.trim(), home_path));
    let windows_path = is_windows_path(&target);
    let is_root = target == "/"
        || target == "//"
        || target == "\\\\"
        || (target.len() == 3 && windows_drive_prefix(&target).is_some());
    let has_trailing_separator = if windows_path {
        target.ends_with('/') || target.ends_with('\\')
    } else {
        target.ends_with('/')
    };
    if !is_root && has_trailing_separator {
        target.pop();
    }

    let slash = target.rfind('/').map(|i| i as isize).unwrap_or(-1);
    let backslash = if windows_path {
        target.rfind('\\').map(|i| i as isize).unwrap_or(-1)
    } else {
        -1
    };
    let last_separator = slash.max(backslash);
    let separator = if backslash > slash {
        WorkspacePathSeparator::Back
    } else {
        WorkspacePathSeparator::Forward
    };
    let root = root_length(&target) as isize;
    let parent = if last_separator < root {
        let p = &target[..root.max(0) as usize];
        if p.is_empty() { "/".to_string() } else { p.to_string() }
    } else if last_separator < 0 {
        "/".to_string()
    } else {
        let p = &target[..last_separator as usize];
        if p.is_empty() { "/".to_string() } else { p.to_string() }
    };
    let base = if last_separator < 0 {
        target.clone()
    } else {
        target[(last_separator + 1) as usize..].to_string()
    };

    ParsedWorkspacePathInput { target, parent, base, separator }
}

pub fn join_workspace_path_candidate(parent: &str, name: &str, separator: WorkspacePathSeparator) -> String {
    let sep = separator.as_char();
    if parent.ends_with(sep) {
        format!("{}{}", parent, name)
    } else {
        format!("{}{}{}", parent, sep, name)
    }
}

pub fn current_validated_workspace_path(raw: &str, home_path: &str, validated_path: Option<&str>) -> Option<String> {
    let validated = validated_path?;
    let parsed = parse_workspace_path_input(raw, home_path);
    if parsed.target == validated {
        Some(validated.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_path_inputs_and_windows_paths() {
        assert!(is_workspace_path_input(" /repo "));
        assert!(is_workspace_path_input("~/repo"));
        assert!(is_workspace_path_input("C:\\repo"));
        assert!(!is_workspace_path_input("relative/path"));
        assert!(is_windows_path("\\\\server\\share"));
        assert!(is_windows_path("//server/share"));
        assert!(!is_windows_path("/repo"));
    }

    #[core::prelude::v1::test]
    fn expands_tilde_and_parses_parts() {
        assert_eq!(expand_workspace_path_tilde("~", "/home/u"), "/home/u");
        assert_eq!(expand_workspace_path_tilde("~/x", "/home/u"), "/home/u/x");
        assert_eq!(expand_workspace_path_tilde("~/x", ""), "~/x");

        let parsed = parse_workspace_path_input("  ~/repo/  ", "/home/u");
        assert_eq!(parsed.target, "/home/u/repo");
        assert_eq!(parsed.parent, "/home/u");
        assert_eq!(parsed.base, "repo");
        assert_eq!(parsed.separator, WorkspacePathSeparator::Forward);

        let win = parse_workspace_path_input("C:\\repo\\sub", "/home/u");
        assert_eq!(win.parent, "C:\\repo");
        assert_eq!(win.base, "sub");
        assert_eq!(win.separator, WorkspacePathSeparator::Back);
        assert_eq!(join_workspace_path_candidate(&win.parent, "next", win.separator), "C:\\repo\\next");
    }

    #[core::prelude::v1::test]
    fn validates_current_path_and_keys() {
        assert_eq!(
            current_validated_workspace_path("C:\\Repo", "/home/u", Some("C:\\Repo")),
            Some("C:\\Repo".to_string())
        );
        assert_eq!(current_validated_workspace_path("C:\\Repo", "/home/u", Some("C:/Repo")), None);
        assert_eq!(current_validated_workspace_path("C:\\Other", "/home/u", Some("C:\\Repo")), None);
        assert_eq!(normalize_ws_key("C:\\Repo\\"), "c:/repo");
    }
}