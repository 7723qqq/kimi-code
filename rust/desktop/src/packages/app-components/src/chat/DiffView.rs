//! Port of `packages/app-components/src/chat/DiffView.vue` (698 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeSet;

use crate::prelude::*;
use crate::packages::app_core::src::client::types::DiffViewLine;
use crate::packages::app_core::src::lib::safe_storage::StringStorage;
use crate::packages::app_core::src::lib::storage::{
    load_diff_view_mode, save_diff_view_mode, DiffViewMode,
};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/DiffView.vue";
pub const TS_LINES: usize = 698;

pub const TS_FUNCTIONS: &[&str] = &[
    "formatFileCount",
    "badgeKind",
    "badgeGlyph",
    "truncateLeft",
    "onOpen",
    "onBack",
    "onOpenFile",
    "setViewMode",
    "buildTree",
    "isExpanded",
    "toggleFolder",
    "treePadding",
    "treeRowStyle",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BadgeKind", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub status: String,
    pub children: Vec<TreeNode>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatNode {
    pub node: TreeNode,
    pub depth: f64,
}

pub type BadgeKind = String;
pub const BADGE_KIND_VALUES: &[&str] = &["modified", "added", "deleted", "renamed", "untracked", "conflicted", "ignored", "clean", "unknown"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub changes: Value,
    pub gitInfo: Value,
    pub fileDiff: Vec<Value>,
    pub fullTexts: Value,
    pub emptyFile: bool,
    pub selectedDiffPath: Value,
    pub fileDiffLoading: bool,
    pub mode: String,
    pub hideBack: bool,
    pub stale: bool,
    pub refreshing: bool,
    pub cwd: String,
    pub roots: Vec<String>,
}

impl Props {
    pub fn mode_name(&self) -> &str {
        if self.mode.is_empty() { "full" } else { &self.mode }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEntry {
    pub path: String,
    pub status: String,
}

pub fn change_entries(value: &Value) -> Vec<ChangeEntry> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let path = item.get("path").and_then(Value::as_str)?;
                    Some(ChangeEntry {
                        path: path.to_string(),
                        status: item.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn badge_kind(status: &str) -> &'static str {
    match status.to_ascii_lowercase().as_str() {
        "modified" => "modified",
        "added" => "added",
        "deleted" => "deleted",
        "renamed" => "renamed",
        "untracked" => "untracked",
        "conflicted" => "conflicted",
        "ignored" => "ignored",
        "clean" => "clean",
        _ => "unknown",
    }
}

pub fn badge_glyph(status: &str) -> &'static str {
    match badge_kind(status) {
        "modified" => "M",
        "added" => "+",
        "deleted" => "−",
        "renamed" => "→",
        "untracked" => "+",
        "conflicted" => "C",
        "ignored" => "I",
        "clean" => "·",
        _ => "?",
    }
}

pub fn truncate_left(path: &str, max_len: usize) -> String {
    let count = path.chars().count();
    if count <= max_len {
        return path.to_string();
    }
    let keep = max_len.saturating_sub(1);
    let skip = count.saturating_sub(keep);
    format!("…{}", path.chars().skip(skip).collect::<String>())
}

pub fn format_file_count(count: usize, translate: &dyn Fn(&str, f64) -> String) -> String {
    let key = if count == 1 { "diff.fileCountOne" } else { "diff.fileCountOther" };
    translate(key, count as f64)
}

pub fn build_tree(changes: &[ChangeEntry]) -> Vec<TreeNode> {
    let mut sorted: Vec<&ChangeEntry> = changes.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut root: Vec<TreeNode> = Vec::new();
    for entry in sorted {
        let is_directory_entry = entry.path.ends_with('/');
        let parts: Vec<&str> = entry.path.split('/').filter(|part| !part.is_empty()).collect();
        if parts.is_empty() {
            continue;
        }
        let mut current = &mut root;
        for (index, name) in parts.iter().enumerate() {
            let is_file = index == parts.len() - 1 && !is_directory_entry;
            let path = parts[..=index].join("/");
            let kind = if is_file { "file" } else { "folder" };
            let position = current
                .iter()
                .position(|node| node.kind == kind && node.name == *name);
            let child_index = match position {
                Some(position) => position,
                None => {
                    current.push(TreeNode {
                        name: (*name).to_string(),
                        path,
                        kind: kind.to_string(),
                        status: if is_file { entry.status.clone() } else { String::new() },
                        children: Vec::new(),
                    });
                    current.len() - 1
                }
            };
            current = &mut current[child_index].children;
        }
    }
    root
}

pub fn flat_tree(nodes: &[TreeNode], collapsed_paths: &BTreeSet<String>) -> Vec<FlatNode> {
    fn walk(nodes: &[TreeNode], depth: f64, collapsed: &BTreeSet<String>, result: &mut Vec<FlatNode>) {
        for node in nodes {
            result.push(FlatNode { node: node.clone(), depth });
            if node.kind == "folder" && !collapsed.contains(&node.path) {
                walk(&node.children, depth + 1.0, collapsed, result);
            }
        }
    }
    let mut result = Vec::new();
    walk(nodes, 0.0, collapsed_paths, &mut result);
    result
}

pub fn toggle_folder(collapsed_paths: &BTreeSet<String>, node: &TreeNode) -> BTreeSet<String> {
    let mut next = collapsed_paths.clone();
    if next.contains(&node.path) {
        next.remove(&node.path);
    } else {
        next.insert(node.path.clone());
    }
    next
}

pub fn is_expanded(path: &str, collapsed_paths: &BTreeSet<String>) -> bool {
    !collapsed_paths.contains(path)
}

pub fn tree_padding(depth: f64) -> String {
    format!("calc(var(--tree-base-indent) + {depth} * var(--tree-indent-step))")
}

pub fn tree_row_style(depth: f64) -> Vec<(String, String)> {
    vec![
        ("paddingLeft".to_string(), tree_padding(depth)),
        ("--tree-depth".to_string(), depth.to_string()),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffViewState {
    pub code_wrap: bool,
    pub view_mode: DiffViewMode,
    pub collapsed_paths: BTreeSet<String>,
}

impl DiffViewState {
    pub fn new(storage: &dyn StringStorage) -> Self {
        Self {
            code_wrap: false,
            view_mode: load_diff_view_mode(storage),
            collapsed_paths: BTreeSet::new(),
        }
    }

    pub fn watch_selected_path(&mut self, path: &Value) {
        let _ = path;
        self.code_wrap = false;
    }

    pub fn set_view_mode(&mut self, mode: &str, storage: &mut dyn StringStorage) -> DiffViewMode {
        let parsed = if mode.eq_ignore_ascii_case("tree") {
            DiffViewMode::Tree
        } else {
            DiffViewMode::List
        };
        self.view_mode = parsed;
        save_diff_view_mode(storage, parsed);
        parsed
    }

    pub fn tree_roots(&self, changes: &[ChangeEntry]) -> Vec<TreeNode> {
        build_tree(changes)
    }

    pub fn flat_tree(&self, changes: &[ChangeEntry]) -> Vec<FlatNode> {
        flat_tree(&build_tree(changes), &self.collapsed_paths)
    }

    pub fn toggle_folder(&mut self, node: &TreeNode) {
        self.collapsed_paths = toggle_folder(&self.collapsed_paths, node);
    }

    pub fn is_expanded(&self, path: &str) -> bool {
        is_expanded(path, &self.collapsed_paths)
    }
}

pub fn diff_view_lines(values: &[Value]) -> Vec<DiffViewLine> {
    values
        .iter()
        .map(|value| DiffViewLine {
            r#type: value.get("type").and_then(Value::as_str).unwrap_or("context").to_string(),
            text: value.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            oldNo: value.get("oldNo").and_then(Value::as_f64).unwrap_or(0.0),
            newNo: value.get("newNo").and_then(Value::as_f64).unwrap_or(0.0),
        })
        .collect()
}

impl Props {
    pub fn has_git_info(&self) -> bool {
        !self.gitInfo.is_null()
    }

    pub fn changes_list(&self) -> Vec<ChangeEntry> {
        change_entries(&self.changes)
    }

    pub fn has_changes(&self) -> bool {
        self.changes
            .as_array()
            .is_some_and(|items| !items.is_empty())
    }

    pub fn selected_path(&self) -> Option<&Value> {
        if self.selectedDiffPath.is_null() {
            None
        } else {
            Some(&self.selectedDiffPath)
        }
    }

    pub fn selected_path_string(&self) -> Option<&str> {
        self.selectedDiffPath.as_str()
    }

    pub fn showing_diff(&self) -> bool {
        self.selected_path().is_some()
    }

    pub fn selected_file_deleted(&self) -> bool {
        let Some(selected) = self.selected_path_string() else {
            return false;
        };
        self.changes_list()
            .iter()
            .find(|entry| entry.path == selected)
            .is_some_and(|entry| badge_kind(&entry.status) == "deleted")
    }

    pub fn render_detail(&self) -> bool {
        self.mode_name() == "detail" || (self.mode_name() == "full" && self.showing_diff())
    }

    pub fn lines(&self) -> Vec<DiffViewLine> {
        diff_view_lines(&self.fileDiff)
    }

    pub fn loading(&self) -> bool {
        self.fileDiffLoading
    }

    pub fn on_open(&self, path: &str, emit_open: impl FnOnce(String)) {
        emit_open(path.to_string());
    }

    pub fn on_back(&self, emit_back: impl FnOnce()) {
        emit_back();
    }

    pub fn on_open_file(&self, emit_open_file: impl FnOnce(String)) -> bool {
        if let Some(path) = self.selected_path_string() {
            emit_open_file(path.to_string());
            true
        } else {
            false
        }
    }

    pub fn diff_view_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(content)
            .into_any_element()
    }

    pub fn diff_view_themed_el(&self, content: impl IntoElement, th: Theme) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .rounded(px(8.))
            .border_1()
            .border_color(th.line)
            .bg(th.sunken)
            .overflow_hidden()
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::safe_storage::StringStorage;
    use crate::packages::app_core::src::lib::storage::STORAGE_KEY_DIFF_VIEW_MODE;
    use serde_json::json;

    #[derive(Default)]
    struct Storage {
        values: std::collections::HashMap<String, String>,
    }
    impl StringStorage for Storage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.values.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.values.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.values.remove(key);
            Ok(())
        }
    }

    fn changes() -> Vec<ChangeEntry> {
        vec![
            ChangeEntry { path: "src/b.ts".into(), status: "modified".into() },
            ChangeEntry { path: "src/a.ts".into(), status: "added".into() },
            ChangeEntry { path: "docs/".into(), status: "added".into() },
            ChangeEntry { path: "docs/readme.md".into(), status: "deleted".into() },
            ChangeEntry { path: "empty/".into(), status: "modified".into() },
        ]
    }

    #[core::prelude::v1::test]
    fn maps_badges_glyphs_and_truncates_left() {
        assert_eq!(badge_kind("Modified"), "modified");
        assert_eq!(badge_kind("untracked"), "untracked");
        assert_eq!(badge_kind("weird"), "unknown");
        assert_eq!(badge_glyph("renamed"), "→");
        assert_eq!(badge_glyph("deleted"), "−");
        assert_eq!(badge_glyph("weird"), "?");
        assert_eq!(truncate_left("short", 10), "short");
        assert_eq!(truncate_left("abcdefghij", 5), "…ghij");
        let count = format_file_count(1, &|key, number| format!("{key}:{number}"));
        assert_eq!(count, "diff.fileCountOne:1");
        let count = format_file_count(3, &|key, number| format!("{key}:{number}"));
        assert_eq!(count, "diff.fileCountOther:3");
    }

    #[core::prelude::v1::test]
    fn builds_sorted_tree_merges_duplicates_and_flattens_collapsed() {
        let tree = build_tree(&changes());
        assert_eq!(tree.len(), 3);
        assert_eq!(tree[0].name, "docs");
        assert_eq!(tree[0].kind, "folder");
        assert_eq!(tree[0].children.len(), 1);
        assert_eq!(tree[0].children[0].kind, "file");
        assert_eq!(tree[0].children[0].path, "docs/readme.md");
        assert_eq!(tree[0].children[0].status, "deleted");
        assert_eq!(tree[1].name, "empty");
        assert_eq!(tree[2].name, "src");
        let flat = flat_tree(&tree, &BTreeSet::new());
        assert_eq!(flat.len(), 6);
        assert_eq!(flat[0].depth, 0.0);
        assert_eq!(flat[1].depth, 1.0);
        let mut collapsed = BTreeSet::new();
        collapsed.insert("src".to_string());
        let flat = flat_tree(&tree, &collapsed);
        assert_eq!(flat.len(), 4);
        let node = &tree[0];
        assert!(is_expanded("docs", &collapsed));
        let next = toggle_folder(&collapsed, node);
        assert!(next.contains("docs"));
        assert_eq!(tree_padding(2.0), "calc(var(--tree-base-indent) + 2 * var(--tree-indent-step))");
        assert_eq!(
            tree_row_style(2.0),
            vec![
                ("paddingLeft".to_string(), tree_padding(2.0)),
                ("--tree-depth".to_string(), "2".to_string()),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn state_loads_saves_view_mode_and_tracks_collapse_and_wrap() {
        let mut storage = Storage::default();
        let mut state = DiffViewState::new(&storage);
        assert_eq!(state.view_mode, DiffViewMode::List);
        state.set_view_mode("tree", &mut storage);
        assert_eq!(state.view_mode, DiffViewMode::Tree);
        assert_eq!(storage.values.get(STORAGE_KEY_DIFF_VIEW_MODE).map(String::as_str), Some("tree"));
        let reloaded = DiffViewState::new(&storage);
        assert_eq!(reloaded.view_mode, DiffViewMode::Tree);
        state.code_wrap = true;
        state.watch_selected_path(&json!("a"));
        assert!(!state.code_wrap);
        let tree = state.tree_roots(&changes());
        let src = tree.iter().find(|node| node.name == "src").unwrap();
        state.toggle_folder(src);
        assert!(!state.is_expanded("src"));
        assert_eq!(state.flat_tree(&changes()).len(), 4);
    }

    #[core::prelude::v1::test]
    fn props_derive_selection_mode_and_diff_lines() {
        let props = Props {
            changes: json!([
                { "path": "src/a.ts", "status": "deleted" },
                { "path": "src/b.ts", "status": "modified" }
            ]),
            gitInfo: json!({ "branch": "main" }),
            fileDiff: vec![json!({"type":"add","text":"x","oldNo":0,"newNo":1})],
            selectedDiffPath: json!("src/a.ts"),
            mode: "full".into(),
            ..Props::default()
        };
        assert!(props.has_git_info());
        assert!(props.has_changes());
        assert!(props.showing_diff());
        assert!(props.selected_file_deleted());
        assert!(props.render_detail());
        assert_eq!(props.lines()[0].text, "x");
        assert_eq!(props.lines()[0].new_no(), Some(1.0));
        let mut opened = None;
        props.on_open("src/b.ts", |path| opened = Some(path));
        assert_eq!(opened.as_deref(), Some("src/b.ts"));
        let mut file = None;
        assert!(props.on_open_file(|path| file = Some(path)));
        assert_eq!(file.as_deref(), Some("src/a.ts"));
        let detail = Props { mode: "detail".into(), selectedDiffPath: Value::Null, ..props.clone() };
        assert!(detail.render_detail());
        let list = Props { mode: "list".into(), ..props };
        assert!(!list.render_detail());
        let mut back = false;
        list.on_back(|| back = true);
        assert!(back);
    }
}
