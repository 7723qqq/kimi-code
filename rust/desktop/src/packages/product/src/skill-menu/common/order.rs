//! Port of packages/product/src/skill-menu/common/order.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/skill-menu/common/order.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillMenuOrderEntry {
    pub name: String,
    pub source: Option<String>,
    pub workspace_dir: Option<String>,
}

fn source_rank(source: Option<&str>) -> i32 {
    match source.unwrap_or("") {
        "project" => 0,
        "user" | "extra" => 1,
        "plugin" => 2,
        "builtin" => 3,
        _ => 4,
    }
}

fn normalize_dir(dir: &str) -> String {
    let slashed = dir.replace('\\', "/");
    let slashed = slashed.trim_end_matches('/');
    let bytes = slashed.as_bytes();
    let windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if windows_drive {
        slashed.to_lowercase()
    } else {
        slashed.to_string()
    }
}

fn find_main_project_folder(entries: &[SkillMenuOrderEntry], current_dir: &str) -> Option<String> {
    if current_dir.is_empty() {
        return None;
    }
    let mut main: Option<String> = None;
    for entry in entries {
        if entry.source.as_deref() != Some("project") {
            continue;
        }
        let Some(dir) = entry.workspace_dir.as_deref() else {
            continue;
        };
        let folder = normalize_dir(dir);
        if folder.is_empty() {
            continue;
        }
        if let Some(existing) = &main {
            if folder.len() <= existing.len() {
                continue;
            }
        }
        if current_dir == folder || current_dir.starts_with(&format!("{folder}/")) {
            main = Some(folder);
        }
    }
    main
}

fn cmp_locale(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

pub fn sort_skills_for_menu(
    items: Vec<SkillMenuOrderEntry>,
    current_dir: Option<&str>,
) -> Vec<SkillMenuOrderEntry> {
    let main_folder = current_dir.map(|d| find_main_project_folder(&items, &normalize_dir(d))).flatten();
    let mut rows: Vec<(i32, i32, String, String, String, SkillMenuOrderEntry)> = items
        .into_iter()
        .map(|entry| {
            let folder = if entry.source.as_deref() == Some("project") {
                entry.workspace_dir.as_deref().map(normalize_dir).unwrap_or_default()
            } else {
                String::new()
            };
            let rank = source_rank(entry.source.as_deref());
            let folder_rank = if !folder.is_empty() && Some(&folder) == main_folder.as_ref() {
                0
            } else {
                1
            };
            let folder_name = match folder.rfind('/') {
                Some(idx) => folder[idx + 1..].to_string(),
                None => folder.clone(),
            };
            let name = entry.name.clone();
            (rank, folder_rank, folder_name, folder, name, entry)
        })
        .collect();
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| cmp_locale(&a.2, &b.2))
            .then_with(|| cmp_locale(&a.3, &b.3))
            .then_with(|| cmp_locale(&a.4, &b.4))
    });
    rows.into_iter().map(|r| r.5).collect()
}

#[cfg(test)]
mod tests {
    use super::{normalize_dir, sort_skills_for_menu, SkillMenuOrderEntry};

    fn entry(name: &str, source: &str, dir: Option<&str>) -> SkillMenuOrderEntry {
        SkillMenuOrderEntry {
            name: name.into(),
            source: Some(source.into()),
            workspace_dir: dir.map(|d| d.into()),
        }
    }

    #[core::prelude::v1::test]
    fn sorts_by_source_then_main_folder() {
        let items = vec![
            entry("z-project", "project", Some("/other/proj")),
            entry("a-project", "project", Some("/work/app")),
            entry("user-skill", "user", None),
            entry("builtin-skill", "builtin", None),
        ];
        let sorted = sort_skills_for_menu(items, Some("/work/app/sub"));
        let names: Vec<&str> = sorted.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["a-project", "z-project", "user-skill", "builtin-skill"]);
    }

    #[core::prelude::v1::test]
    fn windows_drive_dirs_are_lowercased() {
        assert_eq!(normalize_dir("C:\\Work\\App\\"), "c:/work/app");
        assert_eq!(normalize_dir("/Work/App/"), "/Work/App");
    }
}