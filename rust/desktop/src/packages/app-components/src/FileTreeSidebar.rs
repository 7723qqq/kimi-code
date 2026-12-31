//! Port of `packages/app-components/src/FileTreeSidebar.vue` (279 lines).
//!
//! Full state and interaction model: tree base/key mapping, expanded-path
//! projection for sub-roots, workspace scope creation, root loading/refresh,
//! debounced file search with stale-sequence rejection, result selection, and
//! tree-context change resets.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::stores::files::{
    FileTreeSessionState, FileTreeWorkspaceScope,
};
use crate::packages::app_core::src::client::types::FileItem;
use crate::packages::app_core::src::lib::path_dirname::path_dirname;
use crate::prelude::*;
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-components/src/FileTreeSidebar.vue";
pub const TS_LINES: usize = 279;

pub const TS_FUNCTIONS: &[&str] = &[
    "treeBase",
    "treeCwd",
    "treeKey",
    "workspaceScope",
    "treeState",
    "expanded",
    "anyLoading",
    "rootFailed",
    "toStorePath",
    "childrenOf",
    "loadingOf",
    "failedOf",
    "ensureRoot",
    "refresh",
    "retryRoot",
    "onToggle",
    "onRetry",
    "onSelect",
    "resultDir",
    "pickResult",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SEARCH_DEBOUNCE_MS: f64 = 300.0;

pub fn file_tree_sidebar_el(header: AnyElement, body: AnyElement, th: Theme) -> Div {
    div()
        .size_full()
        .bg(th.sidebar_bg)
        .flex()
        .flex_col()
        .child(header)
        .child(div().flex_1().child(body))
}

pub fn tree_base<'a>(root: Option<&'a str>, cwd: &str) -> &'a str {
    match root {
        Some(r) if r != cwd => r,
        _ => ".",
    }
}

pub fn tree_cwd(base: &str, cwd: &str) -> String {
    if base == "." {
        cwd.to_string()
    } else {
        base.to_string()
    }
}

pub fn tree_key(session_id: Option<&str>, tree_cwd: &str) -> String {
    match session_id {
        Some(id) => id.to_string(),
        None => format!("workspace:{tree_cwd}"),
    }
}

pub fn to_store_path(base: &str, path: &str) -> String {
    if base == "." || path == base {
        path.to_string()
    } else {
        format!("{base}/{path}")
    }
}

pub fn map_expanded_for_base(
    base: &str,
    raw: &HashMap<String, bool>,
) -> HashMap<String, bool> {
    if base == "." {
        return raw.clone();
    }
    let prefix = format!("{base}/");
    let mut mapped = HashMap::new();
    for (p, on) in raw {
        if let Some(rest) = p.strip_prefix(&prefix) {
            mapped.insert(rest.to_string(), *on);
        }
    }
    mapped
}

#[derive(Clone, Debug, PartialEq)]
pub enum FileTreeSidebarEvent {
    LoadChildren {
        tree_key: String,
        path: String,
        scope: Option<FileTreeWorkspaceScope>,
    },
    Refresh {
        tree_key: String,
        scope: Option<FileTreeWorkspaceScope>,
    },
    ToggleDir {
        tree_key: String,
        path: String,
        scope: Option<FileTreeWorkspaceScope>,
    },
    Select(String),
    Search {
        seq: u64,
        query: String,
        root: String,
    },
}

#[derive(Clone, Debug)]
pub struct FileTreeSidebarState {
    pub session_id: Option<String>,
    pub workspace_id: Option<String>,
    pub cwd: String,
    pub root: Option<String>,
    pub selected_path: Option<String>,
    pub query: String,
    pub debounced_query: String,
    pub results: Vec<FileItem>,
    pub searching: bool,
    pub search_seq: u64,
    pub debounce_deadline: Option<f64>,
    pub events: Vec<FileTreeSidebarEvent>,
}

impl Default for FileTreeSidebarState {
    fn default() -> Self {
        Self {
            session_id: None,
            workspace_id: None,
            cwd: String::new(),
            root: None,
            selected_path: None,
            query: String::new(),
            debounced_query: String::new(),
            results: Vec::new(),
            searching: false,
            search_seq: 0,
            debounce_deadline: None,
            events: Vec::new(),
        }
    }
}

impl FileTreeSidebarState {
    pub fn tree_base(&self) -> String {
        tree_base(self.root.as_deref(), &self.cwd).to_string()
    }

    pub fn tree_cwd(&self) -> String {
        tree_cwd(&self.tree_base(), &self.cwd)
    }

    pub fn tree_key(&self) -> String {
        tree_key(self.session_id.as_deref(), &self.tree_cwd())
    }

    pub fn workspace_scope(&self) -> Option<FileTreeWorkspaceScope> {
        if self.session_id.is_some() {
            return None;
        }
        Some(FileTreeWorkspaceScope {
            workspaceId: self.workspace_id.clone(),
            root: self.tree_cwd(),
        })
    }

    pub fn expanded(&self, state: Option<&FileTreeSessionState>) -> HashMap<String, bool> {
        match state {
            Some(state) => map_expanded_for_base(&self.tree_base(), &state.expanded),
            None => HashMap::new(),
        }
    }

    pub fn any_loading(&self, state: Option<&FileTreeSessionState>) -> bool {
        state
            .map(|state| state.loading.values().any(|loading| *loading))
            .unwrap_or(false)
    }

    pub fn root_failed(&self, state: Option<&FileTreeSessionState>) -> bool {
        state
            .map(|state| state.failed.get(&self.tree_base()) == Some(&true))
            .unwrap_or(false)
    }

    pub fn children_of<'a>(
        &self,
        state: Option<&'a FileTreeSessionState>,
        path: &str,
    ) -> Option<&'a Vec<crate::packages::app_core::src::api::types::FsEntry>> {
        let store_path = to_store_path(&self.tree_base(), path);
        state.and_then(|state| state.children.get(&store_path))
    }

    pub fn loading_of(&self, state: Option<&FileTreeSessionState>, path: &str) -> bool {
        let store_path = to_store_path(&self.tree_base(), path);
        state
            .and_then(|state| state.loading.get(&store_path))
            .copied()
            .unwrap_or(false)
    }

    pub fn failed_of(&self, state: Option<&FileTreeSessionState>, path: &str) -> bool {
        let store_path = to_store_path(&self.tree_base(), path);
        state
            .and_then(|state| state.failed.get(&store_path))
            .copied()
            .unwrap_or(false)
    }

    fn load_children_event(&self, path: &str) -> FileTreeSidebarEvent {
        FileTreeSidebarEvent::LoadChildren {
            tree_key: self.tree_key(),
            path: path.to_string(),
            scope: self.workspace_scope(),
        }
    }

    pub fn ensure_root(&mut self, state: Option<&FileTreeSessionState>) -> Option<FileTreeSidebarEvent> {
        let base = self.tree_base();
        let has_root = state
            .map(|state| state.children.contains_key(&base))
            .unwrap_or(false);
        if state.is_none() || !has_root {
            let event = self.load_children_event(&base);
            self.events.push(event.clone());
            return Some(event);
        }
        None
    }

    pub fn refresh(&mut self) -> FileTreeSidebarEvent {
        let event = FileTreeSidebarEvent::Refresh {
            tree_key: self.tree_key(),
            scope: self.workspace_scope(),
        };
        self.events.push(event.clone());
        event
    }

    pub fn retry_root(&mut self) -> FileTreeSidebarEvent {
        let base = self.tree_base();
        let event = self.load_children_event(&base);
        self.events.push(event.clone());
        event
    }

    pub fn on_toggle(&mut self, path: &str) -> FileTreeSidebarEvent {
        let event = FileTreeSidebarEvent::ToggleDir {
            tree_key: self.tree_key(),
            path: to_store_path(&self.tree_base(), path),
            scope: self.workspace_scope(),
        };
        self.events.push(event.clone());
        event
    }

    pub fn on_retry(&mut self, path: &str) -> FileTreeSidebarEvent {
        let store_path = to_store_path(&self.tree_base(), path);
        let event = self.load_children_event(&store_path);
        self.events.push(event.clone());
        event
    }

    pub fn on_select(&mut self, path: &str) -> String {
        let selected = to_store_path(&self.tree_base(), path);
        self.events.push(FileTreeSidebarEvent::Select(selected.clone()));
        selected
    }

    pub fn set_query(&mut self, value: &str, now_ms: f64) -> f64 {
        self.query = value.to_string();
        self.debounce_deadline = Some(now_ms + SEARCH_DEBOUNCE_MS);
        SEARCH_DEBOUNCE_MS
    }

    pub fn flush_debounce(&mut self, now_ms: f64) -> bool {
        if !self
            .debounce_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            return false;
        }
        self.debounce_deadline = None;
        let next = self.query.trim().to_string();
        if next == self.debounced_query {
            return false;
        }
        self.debounced_query = next;
        true
    }

    pub fn begin_search(&mut self) -> Option<FileTreeSidebarEvent> {
        if self.debounced_query.is_empty() {
            self.results.clear();
            self.searching = false;
            return None;
        }
        self.search_seq += 1;
        self.searching = true;
        let event = FileTreeSidebarEvent::Search {
            seq: self.search_seq,
            query: self.debounced_query.clone(),
            root: self.tree_cwd(),
        };
        self.events.push(event.clone());
        Some(event)
    }

    pub fn apply_search_results(&mut self, seq: u64, items: Vec<FileItem>) -> bool {
        if seq != self.search_seq {
            return false;
        }
        self.results = items
            .into_iter()
            .filter(|item| item.kind != "directory")
            .collect();
        self.searching = false;
        true
    }

    pub fn fail_search(&mut self, seq: u64) -> bool {
        if seq != self.search_seq {
            return false;
        }
        self.searching = false;
        true
    }

    pub fn result_dir(path: &str) -> String {
        path_dirname(path)
    }

    pub fn pick_result(&mut self, path: &str) -> String {
        self.query.clear();
        self.debounced_query.clear();
        self.results.clear();
        self.searching = false;
        self.search_seq += 1;
        self.on_select(path)
    }

    pub fn reset_for_tree_change(
        &mut self,
        state: Option<&FileTreeSessionState>,
    ) -> Option<FileTreeSidebarEvent> {
        self.query.clear();
        self.debounced_query.clear();
        self.results.clear();
        self.searching = false;
        self.debounce_deadline = None;
        self.search_seq += 1;
        self.ensure_root(state)
    }

    pub fn on_before_unmount(&mut self) {
        self.debounce_deadline = None;
        self.search_seq += 1;
    }

    pub fn tree_state<'a>(
        &self,
        state: Option<&'a FileTreeSessionState>,
    ) -> Option<&'a FileTreeSessionState> {
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, kind: &str) -> FileItem {
        FileItem { path: path.into(), name: path.into(), kind: kind.into(), matchPositions: Vec::new() }
    }

    #[core::prelude::v1::test]
    fn computes_tree_base_key_and_prefixed_store_path() {
        assert_eq!(tree_base(Some("/repo"), "/repo"), ".");
        assert_eq!(tree_base(Some("/sub"), "/repo"), "/sub");
        assert_eq!(tree_key(None, "/repo"), "workspace:/repo");
        assert_eq!(tree_key(Some("s1"), "/repo"), "s1");
        assert_eq!(tree_cwd(".", "/repo"), "/repo");
        assert_eq!(to_store_path(".", "src/lib.rs"), "src/lib.rs");
        assert_eq!(to_store_path("/sub", "src/lib.rs"), "/sub/src/lib.rs");
    }

    #[core::prelude::v1::test]
    fn maps_expanded_tree_and_workspace_scope() {
        let mut raw = HashMap::new();
        raw.insert("/sub/src".into(), true);
        raw.insert("/other".into(), true);
        let mapped = map_expanded_for_base("/sub", &raw);
        assert_eq!(mapped.get("src"), Some(&true));
        assert_eq!(mapped.len(), 1);
        assert_eq!(map_expanded_for_base(".", &raw), raw);

        let mut s = FileTreeSidebarState::default();
        s.cwd = "/repo".into();
        assert_eq!(s.tree_key(), "workspace:/repo");
        assert_eq!(
            s.workspace_scope(),
            Some(FileTreeWorkspaceScope { workspaceId: None, root: "/repo".into() })
        );
        s.session_id = Some("s1".into());
        assert_eq!(s.tree_key(), "s1");
        assert_eq!(s.workspace_scope(), None);
        s.root = Some("/repo/sub".into());
        assert_eq!(s.tree_base(), "/repo/sub");
        assert_eq!(s.tree_cwd(), "/repo/sub");
        assert_eq!(s.tree_key(), "s1");
    }

    #[core::prelude::v1::test]
    fn debounces_search_rejects_stale_results_and_picks_files_only() {
        let mut s = FileTreeSidebarState::default();
        s.cwd = "/repo".into();
        s.set_query("  lib  ", 100.0);
        assert_eq!(s.debounce_deadline, Some(400.0));
        assert!(!s.flush_debounce(399.0));
        assert!(s.flush_debounce(400.0));
        assert_eq!(s.debounced_query, "lib");
        let request = s.begin_search().unwrap();
        let seq1 = match request {
            FileTreeSidebarEvent::Search { seq, query, root } => {
                assert_eq!(query, "lib");
                assert_eq!(root, "/repo");
                seq
            }
            _ => panic!("expected search"),
        };
        assert!(s.searching);
        assert!(s.apply_search_results(seq1 + 99, vec![item("a.ts", "file")]) == false);
        assert!(s.searching);
        assert!(s.apply_search_results(
            seq1,
            vec![item("a.ts", "file"), item("src", "directory"), item("b.rs", "file")]
        ));
        assert_eq!(s.results.len(), 2);
        assert!(!s.searching);
        assert_eq!(s.results[0].path, "a.ts");

        s.set_query("", 500.0);
        assert!(s.flush_debounce(800.0));
        assert!(s.begin_search().is_none());
        assert!(s.results.is_empty());
        assert!(!s.searching);
    }

    #[core::prelude::v1::test]
    fn emits_root_toggle_retry_and_select_actions() {
        let mut s = FileTreeSidebarState::default();
        s.cwd = "/repo".into();
        let root = s.ensure_root(None).unwrap();
        assert!(matches!(root, FileTreeSidebarEvent::LoadChildren { ref path, .. } if path == "."));
        let toggle = s.on_toggle("src");
        assert!(matches!(toggle, FileTreeSidebarEvent::ToggleDir { ref path, .. } if path == "src"));
        let retry = s.on_retry("src");
        assert!(matches!(retry, FileTreeSidebarEvent::LoadChildren { ref path, .. } if path == "src"));
        assert_eq!(s.on_select("src/a.ts"), "src/a.ts");
        assert_eq!(FileTreeSidebarState::result_dir("/repo/src/a.ts"), "/repo/src");
        s.query = "x".into();
        assert_eq!(s.pick_result("src/b.ts"), "src/b.ts");
        assert_eq!(s.query, "");
        assert_eq!(s.search_seq, 1);
        assert!(matches!(s.events.last(), Some(FileTreeSidebarEvent::Select(path)) if path == "src/b.ts"));
    }
}
