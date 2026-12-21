//! Port of packages/app-core/src/lib/normalizeRelativePath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn normalize_relative_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']).filter(|part| !part.is_empty()) {
        if part == "." {
            continue;
        }
        if part == ".." {
            if out.last().is_some_and(|last| *last != "..") {
                out.pop();
            } else {
                out.push("..");
            }
            continue;
        }
        out.push(part);
    }
    out.join("/")
}

#[cfg(test)]
mod tests {
    use super::normalize_relative_path;

    #[core::prelude::v1::test]
    fn normalizes_segments() {
        assert_eq!(normalize_relative_path("a//b/./c/../d"), "a/b/d");
        assert_eq!(normalize_relative_path("../a/../../b"), "../../b");
        assert_eq!(normalize_relative_path(".\\src\\..\\main.ts"), "main.ts");
        assert_eq!(normalize_relative_path(""), "");
    }
}