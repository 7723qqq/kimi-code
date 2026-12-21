//! Port of packages/app-core/src/lib/pathDirname.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn path_dirname(path: &str) -> String {
    let last_slash = path
        .char_indices()
        .filter(|(_, ch)| *ch == '/' || *ch == '\\')
        .map(|(idx, _)| idx)
        .max();
    match last_slash {
        None => String::new(),
        Some(0) => path.chars().take(1).collect(),
        Some(idx) => path[..idx].to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::path_dirname;

    #[core::prelude::v1::test]
    fn handles_unix_and_windows_paths() {
        assert_eq!(path_dirname("/a/b/c.txt"), "/a/b");
        assert_eq!(path_dirname("C:\\a\\b.txt"), "C:\\a");
        assert_eq!(path_dirname("plain.txt"), "");
        assert_eq!(path_dirname("/file.txt"), "/");
    }
}