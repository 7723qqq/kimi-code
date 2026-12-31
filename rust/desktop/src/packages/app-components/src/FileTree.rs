//! Port of `packages/app-components/src/FileTree.vue` (385 lines).
//!
//! Full state and interaction model: flattened tree projection with empty/error
//! rows, indentation styles, click/keyboard activation, Windows-aware selection,
//! anchored context menu, copy-path feedback, reveal, and insert-path mention.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composables::useAnchoredMenu::{
    AnchoredMenu, AnchoredMenuDom, MenuRect,
};
use crate::packages::app_components::src::lib::display_path::absolute_file_path;
use crate::packages::app_core::src::api::types::FsEntry;
use crate::packages::app_core::src::lib::workspace_path_input::is_windows_path;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;
use std::collections::{HashMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-components/src/FileTree.vue";
pub const TS_LINES: usize = 385;

pub const TS_FUNCTIONS: &[&str] = &[
    "isDirectoryEntry",
    "flatRows",
    "treeRowStyle",
    "onRowClick",
    "isSelected",
    "onRowKeydown",
    "onRetry",
    "addRowToChat",
    "onRowMenu",
    "menuTargetPath",
    "copyRowPath",
    "revealRow",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPIED_DURATION_MS: f64 = 1400.0;

pub fn file_tree_el(rows: &[(String, usize, bool)], th: Theme) -> Div {
    let mut tree = div().flex().flex_col().gap(px(1.));
    for (name, depth, is_dir) in rows {
        tree = tree.child(
            div()
                .pl(px((*depth as f32) * 12.0 + 8.0))
                .pr(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().flex_none().text_color(th.faint).child(if *is_dir { "▸" } else { "·" }))
                .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(name.clone())),
        );
    }
    tree
}

pub fn is_directory_entry(kind: &str, is_directory: bool) -> bool {
    kind == "directory" || is_directory
}

pub fn is_directory_entry_full(entry: &FsEntry) -> bool {
    is_directory_entry(&entry.kind, entry.isDirectory)
}

pub fn is_selected_path(path: &str, selected: Option<&str>, windows_case_insensitive: bool) -> bool {
    let Some(sel) = selected else {
        return false;
    };
    if windows_case_insensitive {
        path.to_lowercase() == sel.to_lowercase()
    } else {
        path == sel
    }
}

pub fn is_selected_in_tree(path: &str, selected: Option<&str>, cwd: Option<&str>) -> bool {
    let windows = cwd.is_some_and(is_windows_path);
    is_selected_path(path, selected, windows)
}

pub fn is_toggle_or_select_key(key: &str) -> bool {
    key == "Enter" || key == " "
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlatRow {
    pub entry: Option<FsEntry>,
    pub depth: usize,
    pub key: String,
    pub error_path: Option<String>,
}

pub fn build_flat_rows(
    root_path: &str,
    children: &HashMap<String, Vec<FsEntry>>,
    expanded: &HashMap<String, bool>,
    failed: &HashSet<String>,
) -> Vec<FlatRow> {
    fn walk(
        path: &str,
        depth: usize,
        root_path: &str,
        children: &HashMap<String, Vec<FsEntry>>,
        expanded: &HashMap<String, bool>,
        failed: &HashSet<String>,
        rows: &mut Vec<FlatRow>,
    ) {
        let Some(items) = children.get(path) else {
            if path != root_path && failed.contains(path) {
                rows.push(FlatRow {
                    entry: None,
                    depth,
                    key: format!("error:{path}"),
                    error_path: Some(path.to_string()),
                });
            }
            return;
        };
        if path != root_path && failed.contains(path) {
            rows.push(FlatRow {
                entry: None,
                depth,
                key: format!("error:{path}"),
                error_path: Some(path.to_string()),
            });
        }
        if items.is_empty() {
            rows.push(FlatRow {
                entry: None,
                depth,
                key: format!("empty:{path}"),
                error_path: None,
            });
            return;
        }
        for entry in items {
            rows.push(FlatRow {
                entry: Some(entry.clone()),
                depth,
                key: format!("entry:{}", entry.path),
                error_path: None,
            });
            if is_directory_entry_full(entry) && expanded.get(&entry.path) == Some(&true) {
                walk(&entry.path, depth + 1, root_path, children, expanded, failed, rows);
            }
        }
    }
    let mut rows = Vec::new();
    walk(root_path, 0, root_path, children, expanded, failed, &mut rows);
    rows
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRowStyle {
    pub padding_left: String,
    pub depth: String,
}

pub fn tree_row_style(depth: usize) -> TreeRowStyle {
    TreeRowStyle {
        padding_left: format!(
            "calc(var(--tree-base-indent) + {depth} * var(--tree-indent-step))"
        ),
        depth: depth.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FileTreeEvent {
    Toggle(String),
    Select(String),
    Retry(String),
    InsertPathMention { path: String, kind: String },
    CopyPath(String),
    RevealPath(String),
    Warning(String),
}

pub struct FileTreeState {
    pub root_path: String,
    pub cwd: Option<String>,
    pub selected_path: Option<String>,
    pub children: HashMap<String, Vec<FsEntry>>,
    pub failed: HashSet<String>,
    pub expanded: HashMap<String, bool>,
    pub menu: AnchoredMenu,
    pub menu_entry: Option<FsEntry>,
    pub copied: bool,
    pub copied_deadline: Option<f64>,
    pub events: Vec<FileTreeEvent>,
    pub locale: Locale,
}

impl Default for FileTreeState {
    fn default() -> Self {
        Self {
            root_path: ".".into(),
            cwd: None,
            selected_path: None,
            children: HashMap::new(),
            failed: HashSet::new(),
            expanded: HashMap::new(),
            menu: AnchoredMenu::new(),
            menu_entry: None,
            copied: false,
            copied_deadline: None,
            events: Vec::new(),
            locale: Locale::En,
        }
    }
}

impl FileTreeState {
    pub fn new(locale: Locale) -> Self {
        Self { locale, ..Self::default() }
    }

    pub fn flat_rows(&self) -> Vec<FlatRow> {
        build_flat_rows(
            &self.root_path,
            &self.children,
            &self.expanded,
            &self.failed,
        )
    }

    pub fn on_row_click(&mut self, entry: &FsEntry) {
        if is_directory_entry_full(entry) {
            self.events.push(FileTreeEvent::Toggle(entry.path.clone()));
        } else {
            self.events.push(FileTreeEvent::Select(entry.path.clone()));
        }
    }

    pub fn is_selected(&self, path: &str) -> bool {
        is_selected_in_tree(path, self.selected_path.as_deref(), self.cwd.as_deref())
    }

    pub fn on_row_keydown(&mut self, key: &str, entry: &FsEntry) -> bool {
        if !is_toggle_or_select_key(key) {
            return false;
        }
        self.on_row_click(entry);
        true
    }

    pub fn on_retry(&mut self, row: &FlatRow) -> bool {
        let Some(path) = row.error_path.as_ref() else {
            return false;
        };
        self.events.push(FileTreeEvent::Retry(path.clone()));
        true
    }

    pub fn add_row_to_chat(&mut self, dom: &mut dyn AnchoredMenuDom) {
        let entry = self.menu_entry.clone();
        self.close_menu(dom);
        let Some(entry) = entry else {
            return;
        };
        let path = if self.root_path == "." {
            entry.path.clone()
        } else {
            absolute_file_path(&entry.path, self.cwd.as_deref())
        };
        let kind = if is_directory_entry_full(&entry) {
            "folder"
        } else {
            "file"
        };
        self.events.push(FileTreeEvent::InsertPathMention {
            path,
            kind: kind.to_string(),
        });
    }

    pub fn on_row_menu(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        trigger: u64,
        rect: MenuRect,
        entry: FsEntry,
    ) -> bool {
        if self.menu.open
            && self
                .menu_entry
                .as_ref()
                .is_some_and(|current| current.path == entry.path)
        {
            self.close_menu(dom);
            return false;
        }
        self.menu_entry = Some(entry);
        self.copied = false;
        self.menu.show_anchored(trigger, rect, true, dom);
        self.menu.open
    }

    pub fn close_menu(&mut self, dom: &mut dyn AnchoredMenuDom) -> bool {
        let was_open = self.menu.open;
        self.menu.close(dom);
        was_open
    }

    pub fn menu_target_path(&self) -> String {
        let Some(entry) = self.menu_entry.as_ref() else {
            return String::new();
        };
        absolute_file_path(&entry.path, self.cwd.as_deref())
    }

    pub fn copy_row_path(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        ok: bool,
        now_ms: f64,
    ) -> bool {
        let path = self.menu_target_path();
        if path.is_empty() {
            self.close_menu(dom);
            return false;
        }
        self.events.push(FileTreeEvent::CopyPath(path));
        if !ok {
            self.close_menu(dom);
            self.events
                .push(FileTreeEvent::Warning(t(self.locale, "mediaPreview.copyFailed").to_string()));
            return false;
        }
        self.copied = true;
        self.copied_deadline = Some(now_ms + COPIED_DURATION_MS);
        true
    }

    pub fn reveal_row(
        &mut self,
        dom: &mut dyn AnchoredMenuDom,
        has_reveal_handler: bool,
        result: Option<bool>,
    ) {
        let path = self.menu_target_path();
        self.close_menu(dom);
        if !has_reveal_handler || path.is_empty() {
            return;
        }
        self.events.push(FileTreeEvent::RevealPath(path));
        if result == Some(false) {
            self.events
                .push(FileTreeEvent::Warning(t(self.locale, "mediaPreview.revealFailed").to_string()));
        }
    }

    pub fn tick(&mut self, dom: &mut dyn AnchoredMenuDom, now_ms: f64) -> bool {
        if self
            .copied_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.copied = false;
            self.copied_deadline = None;
            self.close_menu(dom);
            return true;
        }
        false
    }

    pub fn on_before_unmount(&mut self) {
        self.copied_deadline = None;
        self.copied = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDom;
    impl AnchoredMenuDom for TestDom {
        fn menu_size(&self, _: Option<u64>, _: Option<u64>) -> (f64, f64) { (120.0, 80.0) }
        fn viewport(&self) -> (f64, f64) { (800.0, 600.0) }
        fn node_contains(&self, _: u64, _: u64) -> bool { false }
        fn add_document_mousedown(&mut self) {}
        fn remove_document_mousedown(&mut self) {}
        fn add_document_keydown(&mut self) {}
        fn remove_document_keydown(&mut self) {}
        fn add_window_resize(&mut self) {}
        fn remove_window_resize(&mut self) {}
        fn add_window_blur(&mut self) {}
        fn remove_window_blur(&mut self) {}
    }

    fn entry(path: &str, kind: &str) -> FsEntry {
        FsEntry { path: path.into(), name: path.into(), kind: kind.into(), ..FsEntry::default() }
    }

    #[core::prelude::v1::test]
    fn checks_directory_selection_and_keyboard_activation() {
        assert!(is_directory_entry("directory", false));
        assert!(is_directory_entry("file", true));
        assert!(is_selected_path("C:\\Repo\\A.rs", Some("c:\\repo\\a.rs"), true));
        assert!(!is_selected_path("/repo/A.rs", Some("/repo/a.rs"), false));
        assert!(is_toggle_or_select_key("Enter"));
        assert!(is_toggle_or_select_key(" "));
        assert!(!is_toggle_or_select_key("ArrowDown"));
        assert!(is_selected_in_tree("/Repo/A", Some("/repo/a"), Some("C:\\repo")));
    }

    #[core::prelude::v1::test]
    fn flattens_expanded_rows_with_empty_and_error_markers() {
        let mut children = HashMap::new();
        let dir = entry("src", "directory");
        children.insert(".".to_string(), vec![dir, entry("README.md", "file")]);
        children.insert("src".to_string(), vec![entry("src/lib.rs", "file")]);
        let mut expanded = HashMap::new();
        expanded.insert("src".to_string(), true);
        let mut failed = HashSet::new();
        failed.insert("broken".to_string());
        let rows = build_flat_rows(".", &children, &expanded, &failed);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].key, "entry:src");
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[1].entry.as_ref().unwrap().path, "src/lib.rs");
        assert_eq!(rows[2].key, "entry:README.md");

        let empty = build_flat_rows("empty", &HashMap::new(), &HashMap::new(), &HashSet::new());
        assert!(empty.is_empty());
        let err = build_flat_rows(".", &HashMap::new(), &HashMap::new(), &failed);
        assert!(err.is_empty());
        let mut err_children = HashMap::new();
        err_children.insert(".".to_string(), vec![entry("broken", "directory")]);
        let mut err_expanded = HashMap::new();
        err_expanded.insert("broken".to_string(), true);
        let err = build_flat_rows(".", &err_children, &err_expanded, &failed);
        assert_eq!(err.len(), 2);
        assert_eq!(err[1].key, "error:broken");

        let style = tree_row_style(2);
        assert_eq!(style.depth, "2");
        assert!(style.padding_left.contains("2 * var(--tree-indent-step)"));
    }

    #[core::prelude::v1::test]
    fn handles_click_menu_copy_reveal_and_mentions() {
        let mut dom = TestDom;
        let mut state = FileTreeState::new(Locale::En);
        state.cwd = Some("/repo".into());
        state.root_path = "/repo".into();
        let file = entry("src/a.ts", "file");
        let dir = entry("src", "directory");
        assert!(state.on_row_keydown("Enter", &dir));
        assert_eq!(state.events.pop(), Some(FileTreeEvent::Toggle("src".into())));
        state.on_row_click(&file);
        assert_eq!(state.events.pop(), Some(FileTreeEvent::Select("src/a.ts".into())));
        assert!(!state.on_row_keydown("ArrowDown", &file));

        assert!(state.on_row_menu(&mut dom, 1, MenuRect::default(), file.clone()));
        assert!(state.menu.open);
        assert_eq!(state.menu_target_path(), "/repo/src/a.ts");
        assert!(state.copy_row_path(&mut dom, true, 100.0));
        assert!(state.copied);
        assert!(!state.tick(&mut dom, 1000.0));
        assert!(state.tick(&mut dom, 1500.0));
        assert!(!state.copied);
        assert!(!state.menu.open);

        assert!(state.on_row_menu(&mut dom, 1, MenuRect::default(), file));
        assert!(!state.copy_row_path(&mut dom, false, 2000.0));
        assert!(matches!(state.events.last(), Some(FileTreeEvent::Warning(_))));
        assert!(!state.menu.open);

        state.root_path = ".".into();
        state.menu_entry = Some(dir);
        state.add_row_to_chat(&mut dom);
        assert_eq!(
            state.events.last(),
            Some(&FileTreeEvent::InsertPathMention { path: "src".into(), kind: "folder".into() })
        );

        state.menu_entry = Some(entry("x.txt", "file"));
        state.reveal_row(&mut dom, true, Some(false));
        assert!(matches!(state.events.last(), Some(FileTreeEvent::Warning(_))));
    }
}
