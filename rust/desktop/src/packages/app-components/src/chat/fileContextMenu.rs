//! Port of `packages/app-components/src/chat/fileContextMenu.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::workspace_path_input::expand_workspace_path_tilde;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/fileContextMenu.ts";
pub const TS_LINES: usize = 69;

#[derive(Clone, Debug, PartialEq)]
pub struct FileContextMenuState {
    pub open: bool,
    pub x: f64,
    pub y: f64,
    pub path: String,
    pub kind: &'static str,
    pub cwd: Option<String>,
    pub deleted: bool,
    pub symlink: bool,
}

impl Default for FileContextMenuState {
    fn default() -> Self {
        Self { open: false, x: 0.0, y: 0.0, path: String::new(), kind: "file", cwd: None, deleted: false, symlink: false }
    }
}

fn state() -> &'static Mutex<FileContextMenuState> {
    static STATE: OnceLock<Mutex<FileContextMenuState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(FileContextMenuState::default()))
}

pub fn use_file_context_menu_state() -> FileContextMenuState {
    state().lock().unwrap().clone()
}

pub fn close_file_context_menu() {
    state().lock().unwrap().open = false;
}

pub fn is_absolute_file_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
}

pub fn lexical_absolute(path: &str, cwd: &str) -> String {
    let combined = if is_absolute_file_path(path) {
        path.to_string()
    } else if !cwd.is_empty() {
        let sep = if cwd.contains('\\') || cfg!(windows) { "\\" } else { "/" };
        format!("{}{}{}", cwd.trim_end_matches(['/', '\\']), sep, path)
    } else {
        path.to_string()
    };
    let unix_style = !combined.contains('\\');
    let root = if combined.starts_with('/') { "/" } else if combined.len() >= 2 && combined.as_bytes()[1] == b':' { &combined[..2] } else { "" };
    let rest = &combined[root.len()..];
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => { parts.pop(); }
            other => parts.push(other),
        }
    }
    if root.ends_with(':') {
        format!("{}\\{}", root, parts.join("\\"))
    } else if root == "/" {
        format!("/{}", parts.join("/"))
    } else if unix_style {
        parts.join("/")
    } else {
        parts.join("\\")
    }
}

pub fn resolve_file_menu_path(path: &str, cwd: Option<&str>, home_path: &str) -> String {
    if (path == "~" || path.starts_with("~/")) && home_path.is_empty() {
        return path.to_string();
    }
    let expanded = expand_workspace_path_tilde(path, home_path);
    lexical_absolute(&expanded, cwd.unwrap_or(""))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMenuTarget {
    pub path: String,
    pub kind: &'static str,
    pub symlink: bool,
}

pub trait FileContextMenuDom {
    fn file_menu_target(&self, node: u64) -> Option<FileMenuTarget>;
    fn node_has_deleted_ancestor(&self, node: u64) -> bool;
}

#[derive(Default)]
pub struct EmptyFileContextMenuDom;

impl FileContextMenuDom for EmptyFileContextMenuDom {
    fn file_menu_target(&self, _node: u64) -> Option<FileMenuTarget> { None }
    fn node_has_deleted_ancestor(&self, _node: u64) -> bool { false }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextMenuEvent {
    pub target: Option<u64>,
    pub client_x: f64,
    pub client_y: f64,
    pub prevented: bool,
    pub stopped: bool,
}

pub fn open_file_context_menu(dom: &impl FileContextMenuDom, event: &mut ContextMenuEvent, cwd: Option<&str>) {
    let Some(target) = event.target else { return; };
    let Some(hit) = dom.file_menu_target(target) else { return; };
    event.prevented = true;
    event.stopped = true;
    let mut s = state().lock().unwrap();
    s.x = event.client_x;
    s.y = event.client_y;
    s.path = hit.path;
    s.kind = hit.kind;
    s.cwd = cwd.map(str::to_string);
    s.deleted = dom.node_has_deleted_ancestor(target);
    s.symlink = hit.symlink;
    s.open = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dom { target: Option<FileMenuTarget>, deleted: bool }
    impl FileContextMenuDom for Dom {
        fn file_menu_target(&self, _: u64) -> Option<FileMenuTarget> { self.target.clone() }
        fn node_has_deleted_ancestor(&self, _: u64) -> bool { self.deleted }
    }

    #[core::prelude::v1::test]
    fn detects_paths_resolves_menu_and_updates_state() {
        assert!(is_absolute_file_path("/a"));
        assert!(is_absolute_file_path("\\\\server\\share"));
        assert!(is_absolute_file_path("C:\\a"));
        assert!(is_absolute_file_path("d:/a"));
        assert!(!is_absolute_file_path("foo/bar"));
        assert_eq!(resolve_file_menu_path("~/x", Some("/work"), ""), "~/x");
        assert_eq!(resolve_file_menu_path("~/x", Some("/work"), "/home/u"), "/home/u/x");
        assert_eq!(resolve_file_menu_path("b/../c", Some("/work"), ""), "/work/c");
        let dom = Dom { target: Some(FileMenuTarget { path: "/work/a.txt".into(), kind: "file".into(), symlink: true }), deleted: true };
        let mut event = ContextMenuEvent { target: Some(1), client_x: 10.0, client_y: 20.0, ..Default::default() };
        open_file_context_menu(&dom, &mut event, Some("/work"));
        assert!(event.prevented && event.stopped);
        let s = use_file_context_menu_state();
        assert!(s.open && s.deleted && s.symlink);
        assert_eq!(s.path, "/work/a.txt");
        assert_eq!(s.cwd.as_deref(), Some("/work"));
        close_file_context_menu();
        assert!(!use_file_context_menu_state().open);
        let empty = Dom { target: None, deleted: false };
        let mut event2 = ContextMenuEvent { target: Some(2), ..Default::default() };
        open_file_context_menu(&empty, &mut event2, None);
        assert!(!event2.prevented);
    }
}