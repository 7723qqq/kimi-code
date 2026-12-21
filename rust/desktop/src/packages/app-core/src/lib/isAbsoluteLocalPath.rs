//! Port of packages/app-core/src/lib/isAbsoluteLocalPath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn isAbsoluteLocalPath(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn detects_absolute_paths() {
        assert!(isAbsoluteLocalPath("/tmp/x"));
        assert!(isAbsoluteLocalPath("C:\\x"));
        assert!(isAbsoluteLocalPath("\\\\server\\share"));
        assert!(!isAbsoluteLocalPath("relative/x"));
        assert!(!isAbsoluteLocalPath("C:x"));
    }
}