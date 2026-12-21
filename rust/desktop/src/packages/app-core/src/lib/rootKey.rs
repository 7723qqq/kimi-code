//! Port of packages/app-core/src/lib/rootKey.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

fn win_shaped(slashed: &str) -> bool {
    let b = slashed.as_bytes();
    if b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'/' || b[2] == b'\\')
    {
        return true;
    }
    slashed.starts_with("\\\\") || slashed.starts_with("//")
}

pub fn workspaceRootKey(root: &str) -> String {
    let slashed = root.replace('\\', "/");
    let shaped = win_shaped(&slashed);
    let trimmed = slashed.trim_end_matches('/').to_string();
    if shaped {
        trimmed.to_lowercase()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_windows_and_unix_roots() {
        assert_eq!(workspaceRootKey("C:\\Users\\Foo\\"), "c:/users/foo");
        assert_eq!(workspaceRootKey("\\\\server\\share\\"), "//server/share");
        assert_eq!(workspaceRootKey("/home/Foo//"), "/home/Foo");
        assert_eq!(workspaceRootKey("/home/Foo/"), "/home/Foo");
    }
}