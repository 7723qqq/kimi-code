//! Port of packages/app-core/src/lib/resolveRelativePath.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn resolve_relative_path(src: &str, base: &str) -> String {
    let mut root = String::new();
    let mut rest = base.to_string();

    if let Some(unc) = unc_root(base) {
        rest = base[unc.len()..].to_string();
        root = unc;
    } else if base.starts_with('/') {
        root = "/".to_string();
        rest = base[1..].to_string();
    } else if let Some(drive) = drive_root(base) {
        root = drive.0;
        rest = base[drive.1..].to_string();
    }

    let absolute = !root.is_empty();
    let mut result: Vec<String> = rest
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string())
        .collect();

    for part in src.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if let Some(last) = result.last() {
                if last != ".." {
                    result.pop();
                } else if !absolute {
                    result.push("..".to_string());
                }
            } else if !absolute {
                result.push("..".to_string());
            }
        } else {
            result.push(part.to_string());
        }
    }

    let joined = result.join("/");
    if root == "/" {
        return format!("/{}", joined);
    }
    if !root.is_empty() {
        return if joined.is_empty() {
            format!("{}/", root)
        } else {
            format!("{}/{}", root, joined)
        };
    }
    joined
}

fn unc_root(base: &str) -> Option<String> {
    let bytes = base.as_bytes();
    if bytes.len() < 5 {
        return None;
    }
    let prefix_len = if base.starts_with("\\\\") || base.starts_with("//") {
        2
    } else {
        return None;
    };
    let rest = &base[prefix_len..];
    let sep = rest.find(['/', '\\'])?;
    if sep == 0 {
        return None;
    }
    let after = &rest[sep + 1..];
    let sep2 = after.find(['/', '\\'])?;
    if sep2 == 0 {
        return None;
    }
    Some(format!(
        "{}{}{}{}",
        &base[..prefix_len],
        &rest[..sep],
        &rest[sep..sep + 1],
        &after[..sep2]
    ))
}

fn drive_root(base: &str) -> Option<(String, usize)> {
    let bytes = base.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let mut consumed = 2;
        if bytes.get(2).is_some_and(|b| *b == b'\\' || *b == b'/') {
            consumed = 3;
        }
        return Some((base[..2].to_string(), consumed));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::resolve_relative_path;

    #[core::prelude::v1::test]
    fn resolves_relative_segments() {
        assert_eq!(resolve_relative_path("sub/../a.ts", "/repo/src"), "/repo/src/a.ts");
        assert_eq!(resolve_relative_path("../x", "/repo/src"), "/repo/x");
        assert_eq!(resolve_relative_path("a/./b", "C:\\repo\\src"), "C:/repo/src/a/b");
        assert_eq!(resolve_relative_path("x", ""), "x");
        assert_eq!(resolve_relative_path("..", ""), "..");
        assert_eq!(resolve_relative_path("a", "/"), "/a");
    }
}