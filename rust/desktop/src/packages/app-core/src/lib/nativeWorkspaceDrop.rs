//! Port of packages/app-core/src/lib/nativeWorkspaceDrop.ts (data model helpers).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropFile {
    pub name: String,
    pub size: u64,
    pub media_type: String,
    pub path: Option<String>,
    pub is_directory: bool,
}

impl DropFile {
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.size, self.media_type, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropItem {
    pub kind: String,
    pub media_type: String,
    pub file: Option<DropFile>,
    pub is_directory: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DroppedItem {
    Folder { path: String },
    File(DropFile),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PartitionedDrop {
    pub files: Vec<DropFile>,
    pub folder_paths: Vec<String>,
    pub items: Vec<DroppedItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PartitionedPaste {
    pub files: Vec<DropFile>,
    pub folder_paths: Vec<String>,
    pub has_folders: bool,
    pub items: Vec<DroppedItem>,
}

fn bridge(has_bridge: bool) -> bool {
    can_drop_workspace_folders(has_bridge)
}

pub fn get_path_via_bridge(
    file: &DropFile,
    get_path: impl Fn(&DropFile) -> Option<String>,
) -> Option<String> {
    resolve_file_path(file, get_path)
}

pub fn can_drop_workspace_folders(has_bridge: bool) -> bool {
    has_bridge
}

pub fn resolve_file_path(
    file: &DropFile,
    get_path: impl Fn(&DropFile) -> Option<String>,
) -> Option<String> {
    get_path(file)
}

pub fn looks_like_folder_drag(items: &[DropItem]) -> bool {
    items
        .iter()
        .any(|item| item.kind == "file" && item.media_type.is_empty())
}

pub fn partition_dropped_items(
    items: &[DropItem],
    fallback_files: &[DropFile],
    get_path: impl Fn(&DropFile) -> Option<String>,
) -> PartitionedDrop {
    if items.is_empty() {
        return PartitionedDrop {
            files: fallback_files.to_vec(),
            folder_paths: Vec::new(),
            items: fallback_files.iter().cloned().map(DroppedItem::File).collect(),
        };
    }
    let mut files = Vec::new();
    let mut folder_paths = Vec::new();
    let mut ordered = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        if item.kind != "file" {
            continue;
        }
        let Some(file) = item.file.as_ref() else {
            continue;
        };
        if item.is_directory {
            let Some(path) = get_path(file).filter(|path| !path.is_empty()) else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            folder_paths.push(path.clone());
            ordered.push(DroppedItem::Folder { path });
        } else {
            files.push(file.clone());
            ordered.push(DroppedItem::File(file.clone()));
        }
    }
    PartitionedDrop { files, folder_paths, items: ordered }
}

pub fn extract_dropped_folder_paths(
    items: &[DropItem],
    fallback_files: &[DropFile],
    get_path: impl Fn(&DropFile) -> Option<String>,
) -> Vec<String> {
    partition_dropped_items(items, fallback_files, get_path).folder_paths
}

pub fn partition_pasted_items(
    items: &[DropItem],
    files_fallback: &[DropFile],
    get_path: impl Fn(&DropFile) -> Option<String>,
) -> PartitionedPaste {
    let mut files = Vec::new();
    let mut seen_files = std::collections::HashSet::new();
    let mut folder_keys = std::collections::HashSet::new();
    let mut folder_paths = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();
    let mut ordered = Vec::new();
    let mut has_folders = false;

    for item in items {
        if item.kind != "file" {
            continue;
        }
        let file = item.file.as_ref();
        if item.is_directory {
            has_folders = true;
            if let Some(file) = file {
                folder_keys.insert(file.key());
            }
            let path = file.and_then(|file| get_path(file));
            let Some(path) = path.filter(|path| !path.is_empty()) else {
                continue;
            };
            if !seen_paths.insert(path.clone()) {
                continue;
            }
            folder_paths.push(path.clone());
            ordered.push(DroppedItem::Folder { path });
            continue;
        }
        let Some(file) = file else {
            continue;
        };
        let key = file.key();
        if !seen_files.insert(key) {
            continue;
        }
        files.push(file.clone());
        ordered.push(DroppedItem::File(file.clone()));
    }

    for file in files_fallback {
        let key = file.key();
        if folder_keys.contains(&key) || seen_files.contains(&key) {
            continue;
        }
        seen_files.insert(key);
        files.push(file.clone());
        ordered.push(DroppedItem::File(file.clone()));
    }

    PartitionedPaste { files, folder_paths, has_folders, items: ordered }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, path: Option<&str>, is_directory: bool) -> DropFile {
        DropFile {
            name: name.to_string(),
            size: 10,
            media_type: String::new(),
            path: path.map(str::to_string),
            is_directory,
        }
    }

    fn item(file: Option<DropFile>, is_directory: bool) -> DropItem {
        DropItem {
            kind: "file".to_string(),
            media_type: String::new(),
            file,
            is_directory,
        }
    }

    #[core::prelude::v1::test]
    fn partitions_dropped_folders_and_files_with_deduplication() {
        let items = vec![
            item(Some(file("dir", Some("/a"), true)), true),
            item(Some(file("dir2", Some("/a"), true)), true),
            item(Some(file("plain.txt", Some("/a/plain.txt"), false)), false),
            item(None, false),
            DropItem {
                kind: "string".to_string(),
                media_type: String::new(),
                file: None,
                is_directory: false,
            },
        ];
        let partitioned = partition_dropped_items(&items, &[], |f| f.path.clone());
        assert_eq!(partitioned.folder_paths, vec!["/a".to_string()]);
        assert_eq!(partitioned.files.len(), 1);
        assert_eq!(partitioned.items.len(), 2);
        assert_eq!(
            extract_dropped_folder_paths(&items, &[], |f| f.path.clone()),
            vec!["/a".to_string()]
        );
        let fallback = partition_dropped_items(&[], &[file("x", None, false)], |_| None);
        assert_eq!(fallback.files.len(), 1);
        assert_eq!(fallback.folder_paths.len(), 0);
    }

    #[core::prelude::v1::test]
    fn paste_mode_keeps_has_folders_even_without_path_and_filters_fallback() {
        let dir = file("dir", None, true);
        let plain = file("plain.txt", Some("/x/plain.txt"), false);
        let items = vec![item(Some(dir.clone()), true), item(Some(plain.clone()), false)];
        let pasted = partition_pasted_items(&items, &[plain.clone(), dir.clone(), plain.clone()], |f| {
            f.path.clone()
        });
        assert!(pasted.has_folders);
        assert_eq!(pasted.folder_paths.len(), 0);
        assert_eq!(pasted.files.len(), 1);
        assert_eq!(pasted.files[0].name, "plain.txt");
        assert_eq!(pasted.items.len(), 1);
        assert!(matches!(&pasted.items[0], DroppedItem::File(_)));
    }

    #[core::prelude::v1::test]
    fn bridge_and_folder_drag_helpers() {
        assert!(can_drop_workspace_folders(true));
        assert!(!can_drop_workspace_folders(false));
        let f = file("a", Some("/tmp/a"), false);
        assert_eq!(resolve_file_path(&f, |file| file.path.clone()).as_deref(), Some("/tmp/a"));
        assert!(looks_like_folder_drag(&[item(Some(f.clone()), false)]));
        assert!(!looks_like_folder_drag(&[DropItem {
            kind: "string".to_string(),
            media_type: String::new(),
            file: None,
            is_directory: false,
        }]));
    }
}