//! Port of packages/app-components/src/lib/displayPath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::native_path::native_path;

fn is_absolute_fs_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn fs_root(cwd: &str) -> Option<String> {
    let b = cwd.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return Some(cwd[..2].to_string());
    }
    if cwd.starts_with("\\\\") || cwd.starts_with("//") {
        let rest = &cwd[2..];
        let mut parts = rest.split(['\\', '/']).filter(|p| !p.is_empty());
        let server = parts.next()?;
        let share = parts.next()?;
        return Some(format!("{}{}{}{}{}", &cwd[..2], server, &cwd[2 + server.len()..2 + server.len() + 1], share, ""));
    }
    None
}

pub fn absolute_file_path(path: &str, cwd: Option<&str>) -> String {
    if (path.starts_with('/') || path.starts_with('\\')) && !path.starts_with("//") && !path.starts_with("\\\\") {
        if let Some(cwd) = cwd {
            if let Some(root) = fs_root(cwd) {
                return native_path(&format!("{}{}", root, path));
            }
        }
    }
    let cwd = if is_absolute_fs_path(path) || cwd.is_none() { "" } else { cwd.unwrap_or("") };
    if cwd.is_empty() {
        native_path(path)
    } else if cwd.ends_with('/') || cwd.ends_with('\\') {
        native_path(&format!("{}{}", cwd, path))
    } else {
        native_path(&format!("{}/{}", cwd, path))
    }
}

pub fn strip_leading_slash(path: &str) -> String {
    path.strip_prefix('/').unwrap_or(path).to_string()
}

pub fn display_file_path(path: &str, cwd: Option<&str>) -> String {
    strip_leading_slash(&absolute_file_path(path, cwd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_absolute_and_display_paths() {
        assert_eq!(absolute_file_path("src/a.ts", Some("/repo")), "/repo/src/a.ts");
        assert_eq!(absolute_file_path("/src/a.ts", Some("C:\\repo")), "C:\\src\\a.ts");
        assert_eq!(absolute_file_path("C:/repo/a.ts", Some("/other")), "C:\\repo\\a.ts");
        assert_eq!(strip_leading_slash("/a/b"), "a/b");
        assert_eq!(display_file_path("src/a.ts", Some("/repo/")), "repo/src/a.ts");
    }
}