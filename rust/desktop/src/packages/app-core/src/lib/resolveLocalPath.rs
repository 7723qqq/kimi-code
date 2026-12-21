//! Port of packages/app-core/src/lib/resolveLocalPath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::is_absolute_local_path::isAbsoluteLocalPath;
use super::workspace_path_input::is_windows_path;

pub fn resolve_local_path(root: &str, path: &str) -> String {
    if isAbsoluteLocalPath(path) {
        return path.to_string();
    }
    let separator = if is_windows_path(root) { '\\' } else { '/' };
    let base = root.trim_end_matches(['\\', '/']);
    let mut tail = String::with_capacity(path.len());
    let mut prev_sep = false;
    for ch in path.chars() {
        if ch == '\\' || ch == '/' {
            if !prev_sep {
                tail.push(separator);
            }
            prev_sep = true;
        } else {
            tail.push(ch);
            prev_sep = false;
        }
    }
    format!("{}{}{}", base, separator, tail)
}

#[cfg(test)]
mod tests {
    use super::resolve_local_path;

    #[core::prelude::v1::test]
    fn joins_relative_paths_with_root_separator() {
        assert_eq!(resolve_local_path("/repo/", "src/a.ts"), "/repo/src/a.ts");
        assert_eq!(resolve_local_path("C:\\repo\\", "src\\a.ts"), "C:\\repo\\src\\a.ts");
        assert_eq!(resolve_local_path("/repo", "/abs/a.ts"), "/abs/a.ts");
        assert_eq!(resolve_local_path("/repo", "a//b"), "/repo/a/b");
    }
}