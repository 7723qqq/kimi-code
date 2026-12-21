//! Port of packages/app-core/src/lib/nativePath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::workspace_path_input::is_windows_path;

pub fn native_path(path: &str) -> String {
    if is_windows_path(path) {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::native_path;

    #[core::prelude::v1::test]
    fn converts_slashes_only_for_windows_paths() {
        assert_eq!(native_path("C:/repo/src/a.ts"), "C:\\repo\\src\\a.ts");
        assert_eq!(native_path("/repo/src/a.ts"), "/repo/src/a.ts");
        assert_eq!(native_path("relative/a.ts"), "relative/a.ts");
    }
}