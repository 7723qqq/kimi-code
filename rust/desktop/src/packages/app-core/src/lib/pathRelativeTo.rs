//! Port of packages/app-core/src/lib/pathRelativeTo.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::workspace_path_input::is_windows_path;

pub fn path_relative_to(path: &str, root: &str) -> Option<String> {
    if root.is_empty() {
        return None;
    }
    let p = path.replace('\\', "/");
    let mut r = root.replace('\\', "/");
    if r.chars().count() > 1 {
        r = r.trim_end_matches('/').to_string();
    }
    let insensitive = is_windows_path(&r) || is_windows_path(&p);
    let (r_cmp, p_cmp) = if insensitive {
        (r.to_lowercase(), p.to_lowercase())
    } else {
        (r.clone(), p.clone())
    };
    let prefix = if r_cmp.ends_with('/') {
        r_cmp.clone()
    } else {
        format!("{}/", r_cmp)
    };
    if p_cmp != r_cmp && !p_cmp.starts_with(&prefix) {
        return None;
    }
    let relative = if p_cmp == r_cmp {
        String::new()
    } else {
        p[prefix.len()..].to_string()
    };
    if relative.split('/').any(|part| part == "..") {
        return None;
    }
    if relative.is_empty() {
        None
    } else {
        Some(relative)
    }
}

#[cfg(test)]
mod tests {
    use super::path_relative_to;

    #[core::prelude::v1::test]
    fn returns_relative_path_inside_root() {
        assert_eq!(path_relative_to("/repo/src/main.rs", "/repo"), Some("src/main.rs".to_string()));
        assert_eq!(path_relative_to("C:\\Repo\\Src\\a.ts", "c:/repo"), Some("Src/a.ts".to_string()));
        assert_eq!(path_relative_to("/repo2/a", "/repo"), None);
        assert_eq!(path_relative_to("/repo", "/repo"), None);
        assert_eq!(path_relative_to("/repo/../secret", "/repo"), None);
        assert_eq!(path_relative_to("/repo/a", ""), None);
    }
}