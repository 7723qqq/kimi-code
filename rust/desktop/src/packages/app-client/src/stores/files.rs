//! Port of `packages/app-client/src/stores/files.ts` (319 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::contracts::track;
use crate::packages::app_core::src::api::types::{FsEntry, GitStatusEntry};
use crate::packages::app_core::src::client::types::{DiffViewLine, FilePreviewRequest};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/stores/files.ts";
pub const TS_LINES: usize = 321;

pub const TS_FUNCTIONS: &[&str] = &["filesStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FileTreeWorkspaceScope", "interface"),
    ("FileTreeSessionState", "interface"),
    ("filesStore", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTreeWorkspaceScope {
    pub workspaceId: Option<String>,
    pub root: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTreeSessionState {
    pub children: HashMap<String, Vec<FsEntry>>,
    pub loading: HashMap<String, bool>,
    pub expanded: HashMap<String, bool>,
    pub failed: HashMap<String, bool>,
}

fn empty_file_tree_session_state() -> FileTreeSessionState {
    FileTreeSessionState::default()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffFullTexts {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileDiffBegin {
    pub requestSeq: u64,
    pub cacheKey: String,
    pub preserve: bool,
    pub signal: FileDiffSignal,
}

/// Abort signal with the same abort semantics as a browser `AbortSignal`:
/// starting a newer load or clearing the current diff marks previously returned
/// signals as aborted, while the newly returned signal stays live.
#[derive(Clone, Debug)]
pub struct FileDiffSignal {
    pub generation: u64,
    aborted: Arc<AtomicBool>,
}

impl Default for FileDiffSignal {
    fn default() -> Self {
        Self {
            generation: 0,
            aborted: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl PartialEq for FileDiffSignal {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl Eq for FileDiffSignal {}

impl FileDiffSignal {
    fn live(generation: u64) -> Self {
        Self {
            generation,
            aborted: Arc::new(AtomicBool::new(false)),
        }
    }

    fn abort(&self) {
        self.aborted
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn aborted(&self, current: &FileDiffSignal) -> bool {
        self.is_aborted() || self.generation != current.generation
    }
}

/// Port of the file-diff slice of the TS `useFilesStore` (files.ts:39-125).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDiffState {
    selectedDiffPath: Option<String>,
    selectedDiffRoot: Option<String>,
    fileDiffLines: Vec<DiffViewLine>,
    fileDiffLoading: bool,
    fileDiffTexts: Option<DiffFullTexts>,
    fileDiffEmptyFile: bool,
    fileDiffLoadedSeq: u64,
    fileDiffLoadedKey: Option<String>,
    fileDiffLoadStartedSeq: u64,
    fileDiffRefreshing: bool,
    requestSeq: u64,
    activeSignal: Option<FileDiffSignal>,
}

impl FileDiffState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_load(
        &mut self,
        sid: &str,
        path: &str,
        root: Option<&str>,
        preserve_current: bool,
    ) -> FileDiffBegin {
        let cache_key = format!("{sid}:{}:{path}", root.unwrap_or(""));
        if let Some(previous) = self.activeSignal.as_ref() {
            previous.abort();
        }
        self.requestSeq += 1;
        let request_seq = self.requestSeq;
        let signal = FileDiffSignal::live(request_seq);
        self.activeSignal = Some(signal.clone());
        self.fileDiffLoadStartedSeq += 1;
        let preserve = preserve_current
            && self.selectedDiffPath.as_deref() == Some(path)
            && self.selectedDiffRoot.as_deref() == root
            && self.fileDiffLoadedKey.as_deref() == Some(cache_key.as_str());
        self.selectedDiffPath = Some(path.to_string());
        self.selectedDiffRoot = root.map(str::to_string);
        if preserve {
            self.fileDiffRefreshing = true;
        } else {
            self.fileDiffLines.clear();
            self.fileDiffTexts = None;
            self.fileDiffEmptyFile = false;
            self.fileDiffLoading = true;
        }
        FileDiffBegin {
            requestSeq: request_seq,
            cacheKey: cache_key,
            preserve,
            signal,
        }
    }

    pub fn is_request_current(&self, request_seq: u64, path: &str, root: Option<&str>) -> bool {
        request_seq == self.requestSeq
            && self.selectedDiffPath.as_deref() == Some(path)
            && self.selectedDiffRoot.as_deref() == root
    }

    pub fn set_lines(&mut self, rows: Vec<DiffViewLine>) {
        self.fileDiffLines = rows;
    }

    pub fn commit_empty(
        &mut self,
        request_seq: u64,
        cache_key: &str,
        rows: Vec<DiffViewLine>,
        empty_file: bool,
    ) {
        if request_seq != self.requestSeq {
            return;
        }
        self.fileDiffLines = rows;
        self.fileDiffEmptyFile = empty_file;
        self.fileDiffLoadedSeq += 1;
        self.fileDiffLoadedKey = Some(cache_key.to_string());
    }

    pub fn commit(
        &mut self,
        request_seq: u64,
        cache_key: &str,
        rows: Vec<DiffViewLine>,
        texts: Option<DiffFullTexts>,
    ) {
        if request_seq != self.requestSeq {
            return;
        }
        self.fileDiffLines = rows;
        self.fileDiffTexts = texts;
        self.fileDiffLoadedSeq += 1;
        self.fileDiffLoadedKey = Some(cache_key.to_string());
    }

    pub fn fail_load(&mut self, request_seq: u64, path: &str, preserve: bool) {
        if request_seq == self.requestSeq
            && self.selectedDiffPath.as_deref() == Some(path)
            && !preserve
        {
            self.fileDiffLines.clear();
        }
    }

    pub fn finish_load(&mut self, request_seq: u64) {
        if request_seq != self.requestSeq {
            return;
        }
        self.fileDiffLoading = false;
        self.fileDiffRefreshing = false;
    }

    pub fn clear(&mut self) {
        if let Some(signal) = self.activeSignal.take() {
            signal.abort();
        }
        self.selectedDiffPath = None;
        self.selectedDiffRoot = None;
        self.fileDiffLines.clear();
        self.fileDiffTexts = None;
        self.fileDiffEmptyFile = false;
        self.fileDiffLoading = false;
        self.fileDiffRefreshing = false;
        self.fileDiffLoadedKey = None;
    }

    pub fn selected_path(&self) -> Option<&str> {
        self.selectedDiffPath.as_deref()
    }
    pub fn selected_root(&self) -> Option<&str> {
        self.selectedDiffRoot.as_deref()
    }
    pub fn lines(&self) -> &[DiffViewLine] {
        &self.fileDiffLines
    }
    pub fn texts(&self) -> Option<&DiffFullTexts> {
        self.fileDiffTexts.as_ref()
    }
    pub fn is_loading(&self) -> bool {
        self.fileDiffLoading
    }
    pub fn is_refreshing(&self) -> bool {
        self.fileDiffRefreshing
    }
    pub fn empty_file(&self) -> bool {
        self.fileDiffEmptyFile
    }
    pub fn loaded_seq(&self) -> u64 {
        self.fileDiffLoadedSeq
    }
    pub fn loaded_key(&self) -> Option<&str> {
        self.fileDiffLoadedKey.as_deref()
    }
    pub fn load_started_seq(&self) -> u64 {
        self.fileDiffLoadStartedSeq
    }
}

/// Full state of the Pinia `kimi.files` store.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilesStoreState {
    pub fileDiff: FileDiffState,
    pub gitStatusBySession: HashMap<String, GitStatusEntry>,
    pub gitStatusBySessionRoot: HashMap<String, HashMap<String, GitStatusEntry>>,
    pub gitStatusRequestSeqBySessionRoot: HashMap<String, u64>,
    pub fileTreeBySession: HashMap<String, FileTreeSessionState>,
    pub fileTreeSeqs: HashMap<String, u64>,
    pub fileTreeRootByWorkspace: HashMap<String, String>,
    pub filePreviewTargetBySession: HashMap<String, Option<FilePreviewRequest>>,
}

impl FilesStoreState {
    fn ensure_file_tree_state(&mut self, sid: &str) -> &mut FileTreeSessionState {
        self.fileTreeBySession
            .entry(sid.to_string())
            .or_insert_with(empty_file_tree_session_state)
    }

    fn next_git_status_request_seq(&mut self, request_key: &str) -> u64 {
        let next = self
            .gitStatusRequestSeqBySessionRoot
            .get(request_key)
            .copied()
            .unwrap_or(0)
            + 1;
        self.gitStatusRequestSeqBySessionRoot
            .insert(request_key.to_string(), next);
        next
    }

    fn is_git_status_request_current(&self, request_key: &str, request_seq: u64) -> bool {
        self.gitStatusRequestSeqBySessionRoot
            .get(request_key)
            .copied()
            == Some(request_seq)
    }

    fn set_session_git_status(&mut self, session_id: &str, status: GitStatusEntry) {
        self.gitStatusBySession
            .insert(session_id.to_string(), status);
    }

    fn set_session_root_git_status(
        &mut self,
        session_id: &str,
        root: &str,
        status: GitStatusEntry,
    ) {
        self.gitStatusBySessionRoot
            .entry(session_id.to_string())
            .or_default()
            .insert(root.to_string(), status);
    }

    fn git_status_for_root(&self, session_id: &str, root: &str) -> Option<GitStatusEntry> {
        self.gitStatusBySessionRoot
            .get(session_id)
            .and_then(|roots| roots.get(root))
            .cloned()
    }

    fn clear_session_git_status(&mut self, sid: &str) {
        self.gitStatusBySession.remove(sid);
        self.gitStatusBySessionRoot.remove(sid);
        let prefix = format!("{sid}\0");
        self.gitStatusRequestSeqBySessionRoot
            .retain(|key, _| !key.starts_with(&prefix));
    }

    fn resolve_file_tree_root(
        &self,
        workspace_id: Option<&str>,
        roots: &[String],
        cwd: &str,
    ) -> String {
        let remembered = workspace_id.and_then(|id| self.fileTreeRootByWorkspace.get(id));
        if let Some(remembered) = remembered {
            if roots.iter().any(|root| root == remembered) {
                return remembered.clone();
            }
        }
        roots
            .first()
            .cloned()
            .unwrap_or_else(|| cwd.to_string())
    }

    fn select_file_tree_root(
        &mut self,
        workspace_id: Option<&str>,
        roots: &[String],
        root: &str,
        cwd: &str,
    ) {
        let Some(workspace_id) = workspace_id else {
            return;
        };
        if root == self.resolve_file_tree_root(Some(workspace_id), roots, cwd)
            || !roots.iter().any(|candidate| candidate == root)
        {
            return;
        }
        self.fileTreeRootByWorkspace
            .insert(workspace_id.to_string(), root.to_string());
        track("file_tree_root_switched", Some(&json!({})));
    }

    fn file_tree_state(&mut self, sid: &str) -> FileTreeSessionState {
        self.ensure_file_tree_state(sid).clone()
    }

    fn is_file_tree_loading(&self, sid: &str, path: &str) -> bool {
        self.fileTreeBySession
            .get(sid)
            .and_then(|state| state.loading.get(path))
            .copied()
            == Some(true)
    }

    fn next_file_tree_seq(&mut self, key: &str) -> u64 {
        let seq = self.fileTreeSeqs.get(key).copied().unwrap_or(0) + 1;
        self.fileTreeSeqs.insert(key.to_string(), seq);
        seq
    }

    fn is_file_tree_seq_current(&self, sid: &str, key: &str, seq: u64) -> bool {
        self.fileTreeSeqs.get(key).copied() == Some(seq)
            && self.fileTreeBySession.contains_key(sid)
    }

    fn begin_file_tree_load(&mut self, sid: &str, path: &str) {
        let state = self.ensure_file_tree_state(sid);
        state.loading.insert(path.to_string(), true);
        state.failed.insert(path.to_string(), false);
    }

    fn commit_file_tree_children(
        &mut self,
        sid: &str,
        key: &str,
        seq: u64,
        path: &str,
        items: Vec<FsEntry>,
    ) {
        if !self.fileTreeBySession.contains_key(sid)
            || !self.is_file_tree_seq_current(sid, key, seq)
        {
            return;
        }
        if let Some(state) = self.fileTreeBySession.get_mut(sid) {
            state.children.insert(path.to_string(), items);
        }
    }

    fn fail_file_tree_load(&mut self, sid: &str, path: &str) {
        if let Some(state) = self.fileTreeBySession.get_mut(sid) {
            state.failed.insert(path.to_string(), true);
        }
    }

    fn end_file_tree_load(&mut self, sid: &str, key: &str, seq: u64, path: &str) {
        if !self.fileTreeBySession.contains_key(sid)
            || !self.is_file_tree_seq_current(sid, key, seq)
        {
            return;
        }
        if let Some(state) = self.fileTreeBySession.get_mut(sid) {
            state.loading.insert(path.to_string(), false);
        }
    }

    fn is_file_tree_expanded(&self, sid: &str, path: &str) -> bool {
        self.fileTreeBySession
            .get(sid)
            .and_then(|state| state.expanded.get(path))
            .copied()
            == Some(true)
    }

    fn set_file_tree_expanded(&mut self, sid: &str, path: &str, expanded: bool) {
        let state = self.ensure_file_tree_state(sid);
        if expanded {
            state.expanded.insert(path.to_string(), true);
        } else {
            state.expanded.remove(path);
        }
    }

    fn has_file_tree_children(&self, sid: &str, path: &str) -> bool {
        self.fileTreeBySession
            .get(sid)
            .is_some_and(|state| state.children.contains_key(path))
    }

    fn prune_file_tree_for_refresh(&mut self, sid: &str) -> Vec<String> {
        let mut paths = vec![".".to_string()];
        let mut path_set: HashSet<String> = HashSet::from([".".to_string()]);
        let Some(state) = self.fileTreeBySession.get_mut(sid) else {
            return paths;
        };
        for (path, on) in state.expanded.iter() {
            if *on && path_set.insert(path.clone()) {
                paths.push(path.clone());
            }
        }
        state.children.retain(|path, _| path_set.contains(path));
        paths
    }

    fn invalidate_session_file_tree(&mut self, sid: &str) -> bool {
        if !self.fileTreeBySession.contains_key(sid) {
            return false;
        }
        let prefix = format!("{sid}:");
        for (key, seq) in self.fileTreeSeqs.iter_mut() {
            if key.starts_with(&prefix) {
                *seq += 1;
            }
        }
        if let Some(tree) = self.fileTreeBySession.get_mut(sid) {
            tree.loading.clear();
        }
        true
    }

    fn clear_session_file_tree(&mut self, sid: &str) {
        self.fileTreeBySession.remove(sid);
        let prefix = format!("{sid}:");
        self.fileTreeSeqs.retain(|key, _| !key.starts_with(&prefix));
        self.filePreviewTargetBySession.remove(sid);
    }

    fn file_preview_target_of(&self, sid: &str) -> Option<FilePreviewRequest> {
        self.filePreviewTargetBySession
            .get(sid)
            .and_then(|target| target.clone())
    }

    fn set_file_preview_target(&mut self, sid: &str, target: Option<FilePreviewRequest>) {
        self.filePreviewTargetBySession
            .insert(sid.to_string(), target);
    }
}

/// Shared handle to the `kimi.files` Pinia store state.
#[derive(Clone, Debug)]
pub struct FilesStore {
    state: Arc<Mutex<FilesStoreState>>,
}

impl Default for FilesStore {
    fn default() -> Self {
        Self::new()
    }
}

impl FilesStore {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FilesStoreState::default())),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, FilesStoreState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> FilesStoreState {
        self.lock_state().clone()
    }

    pub fn file_diff_state(&self) -> FileDiffState {
        self.lock_state().fileDiff.clone()
    }

    pub fn begin_file_diff_load(
        &self,
        sid: &str,
        path: &str,
        root: Option<&str>,
        preserve_current: bool,
    ) -> FileDiffBegin {
        self.lock_state()
            .fileDiff
            .begin_load(sid, path, root, preserve_current)
    }

    pub fn is_file_diff_request_current(
        &self,
        request_seq: u64,
        path: &str,
        root: Option<&str>,
    ) -> bool {
        self.lock_state()
            .fileDiff
            .is_request_current(request_seq, path, root)
    }

    pub fn set_file_diff_lines(&self, rows: Vec<DiffViewLine>) {
        self.lock_state().fileDiff.set_lines(rows);
    }

    pub fn commit_empty_file_diff(
        &self,
        request_seq: u64,
        cache_key: &str,
        rows: Vec<DiffViewLine>,
        empty_file: bool,
    ) {
        self.lock_state()
            .fileDiff
            .commit_empty(request_seq, cache_key, rows, empty_file);
    }

    pub fn commit_file_diff(
        &self,
        request_seq: u64,
        cache_key: &str,
        rows: Vec<DiffViewLine>,
        texts: Option<DiffFullTexts>,
    ) {
        self.lock_state()
            .fileDiff
            .commit(request_seq, cache_key, rows, texts);
    }

    pub fn fail_file_diff_load(&self, request_seq: u64, path: &str, preserve: bool) {
        self.lock_state()
            .fileDiff
            .fail_load(request_seq, path, preserve);
    }

    pub fn finish_file_diff_load(&self, request_seq: u64) {
        self.lock_state().fileDiff.finish_load(request_seq);
    }

    pub fn clear_file_diff(&self) {
        self.lock_state().fileDiff.clear();
    }

    pub fn selected_diff_path(&self) -> Option<String> {
        self.lock_state()
            .fileDiff
            .selected_path()
            .map(str::to_string)
    }

    pub fn selected_diff_root(&self) -> Option<String> {
        self.lock_state()
            .fileDiff
            .selected_root()
            .map(str::to_string)
    }

    pub fn file_diff_lines(&self) -> Vec<DiffViewLine> {
        self.lock_state().fileDiff.lines().to_vec()
    }

    pub fn file_diff_loading(&self) -> bool {
        self.lock_state().fileDiff.is_loading()
    }

    pub fn file_diff_texts(&self) -> Option<DiffFullTexts> {
        self.lock_state().fileDiff.texts().cloned()
    }

    pub fn file_diff_empty_file(&self) -> bool {
        self.lock_state().fileDiff.empty_file()
    }

    pub fn file_diff_loaded_seq(&self) -> u64 {
        self.lock_state().fileDiff.loaded_seq()
    }

    pub fn file_diff_load_started_seq(&self) -> u64 {
        self.lock_state().fileDiff.load_started_seq()
    }

    pub fn file_diff_refreshing(&self) -> bool {
        self.lock_state().fileDiff.is_refreshing()
    }

    pub fn next_git_status_request_seq(&self, request_key: &str) -> u64 {
        self.lock_state()
            .next_git_status_request_seq(request_key)
    }

    pub fn is_git_status_request_current(&self, request_key: &str, request_seq: u64) -> bool {
        self.lock_state()
            .is_git_status_request_current(request_key, request_seq)
    }

    pub fn set_session_git_status(&self, session_id: &str, status: GitStatusEntry) {
        self.lock_state()
            .set_session_git_status(session_id, status);
    }

    pub fn set_session_root_git_status(
        &self,
        session_id: &str,
        root: &str,
        status: GitStatusEntry,
    ) {
        self.lock_state()
            .set_session_root_git_status(session_id, root, status);
    }

    pub fn git_status_for_root(&self, session_id: &str, root: &str) -> Option<GitStatusEntry> {
        self.lock_state().git_status_for_root(session_id, root)
    }

    pub fn clear_session_git_status(&self, sid: &str) {
        self.lock_state().clear_session_git_status(sid);
    }

    pub fn resolve_file_tree_root(
        &self,
        workspace_id: Option<&str>,
        roots: &[String],
        cwd: &str,
    ) -> String {
        self.lock_state()
            .resolve_file_tree_root(workspace_id, roots, cwd)
    }

    pub fn select_file_tree_root(
        &self,
        workspace_id: Option<&str>,
        roots: &[String],
        root: &str,
        cwd: &str,
    ) {
        self.lock_state()
            .select_file_tree_root(workspace_id, roots, root, cwd);
    }

    pub fn file_tree_state(&self, sid: &str) -> FileTreeSessionState {
        self.lock_state().file_tree_state(sid)
    }

    pub fn is_file_tree_loading(&self, sid: &str, path: &str) -> bool {
        self.lock_state().is_file_tree_loading(sid, path)
    }

    pub fn next_file_tree_seq(&self, key: &str) -> u64 {
        self.lock_state().next_file_tree_seq(key)
    }

    pub fn is_file_tree_seq_current(&self, sid: &str, key: &str, seq: u64) -> bool {
        self.lock_state()
            .is_file_tree_seq_current(sid, key, seq)
    }

    pub fn begin_file_tree_load(&self, sid: &str, path: &str) {
        self.lock_state().begin_file_tree_load(sid, path);
    }

    pub fn commit_file_tree_children(
        &self,
        sid: &str,
        key: &str,
        seq: u64,
        path: &str,
        items: Vec<FsEntry>,
    ) {
        self.lock_state()
            .commit_file_tree_children(sid, key, seq, path, items);
    }

    pub fn fail_file_tree_load(&self, sid: &str, path: &str) {
        self.lock_state().fail_file_tree_load(sid, path);
    }

    pub fn end_file_tree_load(&self, sid: &str, key: &str, seq: u64, path: &str) {
        self.lock_state().end_file_tree_load(sid, key, seq, path);
    }

    pub fn is_file_tree_expanded(&self, sid: &str, path: &str) -> bool {
        self.lock_state().is_file_tree_expanded(sid, path)
    }

    pub fn set_file_tree_expanded(&self, sid: &str, path: &str, expanded: bool) {
        self.lock_state()
            .set_file_tree_expanded(sid, path, expanded);
    }

    pub fn has_file_tree_children(&self, sid: &str, path: &str) -> bool {
        self.lock_state().has_file_tree_children(sid, path)
    }

    pub fn prune_file_tree_for_refresh(&self, sid: &str) -> Vec<String> {
        self.lock_state().prune_file_tree_for_refresh(sid)
    }

    pub fn invalidate_session_file_tree(&self, sid: &str) -> bool {
        self.lock_state().invalidate_session_file_tree(sid)
    }

    pub fn clear_session_file_tree(&self, sid: &str) {
        self.lock_state().clear_session_file_tree(sid);
    }

    pub fn file_preview_target_of(&self, sid: &str) -> Option<FilePreviewRequest> {
        self.lock_state().file_preview_target_of(sid)
    }

    pub fn set_file_preview_target(&self, sid: &str, target: Option<FilePreviewRequest>) {
        self.lock_state().set_file_preview_target(sid, target);
    }
}

fn global_files_store() -> &'static Mutex<Option<FilesStore>> {
    static STORE: OnceLock<Mutex<Option<FilesStore>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

pub fn use_files_store() -> FilesStore {
    let mut guard = global_files_store()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        *guard = Some(FilesStore::new());
    }
    guard.as_ref().unwrap().clone()
}

pub fn reset_files_store_for_tests() {
    *global_files_store()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

pub fn files_store() -> FilesStore {
    use_files_store()
}

pub fn filesStore() -> FilesStore {
    files_store()
}

pub fn useFilesStore() -> FilesStore {
    use_files_store()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::DiffViewLine;

    fn row(kind: &str, text: &str) -> DiffViewLine {
        DiffViewLine {
            r#type: kind.to_string(),
            text: text.to_string(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn begins_loads_and_preserves_only_the_same_key() {
        let mut store = FileDiffState::new();
        let first = store.begin_load("s1", "a.rs", None, false);
        assert_eq!(first.cacheKey, "s1::a.rs");
        assert!(!first.preserve);
        assert!(store.is_loading());
        assert!(!first.signal.is_aborted());
        assert!(store.is_request_current(first.requestSeq, "a.rs", None));
        store.commit(
            first.requestSeq,
            &first.cacheKey,
            vec![row("add", "x")],
            None,
        );
        store.finish_load(first.requestSeq);
        assert!(!store.is_loading());
        assert_eq!(store.loaded_seq(), 1);

        // Preserve only when path, root and loaded key all match.
        let second = store.begin_load("s1", "a.rs", None, true);
        assert!(second.preserve);
        assert!(store.is_refreshing());
        assert_eq!(store.lines().len(), 1);
        assert!(first.signal.aborted(&second.signal));
        let third = store.begin_load("s1", "b.rs", None, true);
        assert!(!third.preserve);
        assert!(store.lines().is_empty());
        assert!(!store.is_request_current(second.requestSeq, "a.rs", None));
        assert!(store.is_request_current(third.requestSeq, "b.rs", None));
    }

    #[core::prelude::v1::test]
    fn stale_commits_and_failures_are_ignored() {
        let mut store = FileDiffState::new();
        let first = store.begin_load("s1", "a.rs", None, false);
        let second = store.begin_load("s1", "a.rs", None, false);
        store.commit(
            first.requestSeq,
            &first.cacheKey,
            vec![row("add", "stale")],
            None,
        );
        assert!(store.lines().is_empty());
        store.commit_empty(second.requestSeq, &second.cacheKey, vec![], true);
        assert!(store.empty_file());
        assert_eq!(store.loaded_key(), Some(second.cacheKey.as_str()));

        store.set_lines(vec![row("del", "y")]);
        store.fail_load(second.requestSeq, "a.rs", true);
        assert_eq!(store.lines().len(), 1);
        store.fail_load(second.requestSeq, "a.rs", false);
        assert!(store.lines().is_empty());
        store.finish_load(first.requestSeq);
        assert!(store.is_loading());
        store.clear();
        assert!(!store.is_loading());
        assert_eq!(store.selected_path(), None);
    }

    #[core::prelude::v1::test]
    fn signal_generations_abort_older_requests() {
        let mut store = FileDiffState::new();
        let first = store.begin_load("s1", "a.rs", Some("/root"), false);
        let second = store.begin_load("s1", "a.rs", Some("/root"), false);
        assert!(first.signal.aborted(&second.signal));
        assert!(!second.signal.aborted(&second.signal));
        store.clear();
        assert!(second.signal.is_aborted());
        assert!(second.signal.aborted(&second.signal));
    }

    #[core::prelude::v1::test]
    fn git_status_requests_are_keyed_and_cleared_by_session() {
        let store = FilesStore::new();
        let share = store.clone();
        assert!(!store.is_git_status_request_current("s1\u{0}/w", 1));
        assert_eq!(store.next_git_status_request_seq("s1\u{0}/w"), 1);
        assert_eq!(store.next_git_status_request_seq("s1\u{0}/w"), 2);
        assert!(store.is_git_status_request_current("s1\u{0}/w", 2));
        assert!(!store.is_git_status_request_current("s1\u{0}/w", 1));
        assert_eq!(store.next_git_status_request_seq("s1\u{0}/other"), 1);
        assert_eq!(store.next_git_status_request_seq("s10\u{0}/w"), 1);

        let status = GitStatusEntry {
            branch: "main".into(),
            entries: json!([]),
            ..Default::default()
        };
        store.set_session_git_status("s1", status.clone());
        store.set_session_root_git_status("s1", "/w", status.clone());
        assert_eq!(
            share.git_status_for_root("s1", "/w"),
            Some(status.clone())
        );
        assert_eq!(
            share.snapshot().gitStatusBySession.get("s1"),
            Some(&status)
        );

        store.clear_session_git_status("s1");
        assert_eq!(store.git_status_for_root("s1", "/w"), None);
        assert!(!store.is_git_status_request_current("s1\u{0}/w", 2));
        assert!(!store.is_git_status_request_current("s1\u{0}/other", 1));
        assert!(store.is_git_status_request_current("s10\u{0}/w", 1));
    }

    #[core::prelude::v1::test]
    fn file_tree_root_selection_and_scope_resolution() {
        let store = FilesStore::new();
        let roots = vec!["/a".to_string(), "/b".to_string()];
        assert_eq!(store.resolve_file_tree_root(None, &roots, "/cwd"), "/a");
        assert_eq!(
            store.resolve_file_tree_root(Some("w1"), &[], "/cwd"),
            "/cwd"
        );

        // Selecting an unavailable root, or selecting when workspaceId is null, is ignored.
        store.select_file_tree_root(Some("w1"), &roots, "/missing", "/cwd");
        store.select_file_tree_root(None, &roots, "/b", "/cwd");
        assert_eq!(
            store.resolve_file_tree_root(Some("w1"), &roots, "/cwd"),
            "/a"
        );

        store.select_file_tree_root(Some("w1"), &roots, "/b", "/cwd");
        assert_eq!(
            store.resolve_file_tree_root(Some("w1"), &roots, "/cwd"),
            "/b"
        );
        // Remembered root is ignored if it is not present in the current roots list.
        assert_eq!(
            store.resolve_file_tree_root(Some("w1"), &["/x".to_string()], "/cwd"),
            "/x"
        );
    }

    #[core::prelude::v1::test]
    fn file_tree_lifecycle_prunes_stale_children_and_invalidates_loads() {
        let store = FilesStore::new();
        assert!(!store.invalidate_session_file_tree("s1"));
        assert!(!store.has_file_tree_children("s1", "."));

        let seq = store.next_file_tree_seq("s1:.");
        assert_eq!(seq, 1);
        // Sequence keys are tracked even before any session tree state exists.
        assert!(!store.is_file_tree_seq_current("s1", "s1:.", seq));
        store.begin_file_tree_load("s1", ".");
        assert!(store.is_file_tree_loading("s1", "."));
        assert!(store.is_file_tree_seq_current("s1", "s1:.", seq));

        let entry = FsEntry {
            path: "/w/a.rs".into(),
            name: "a.rs".into(),
            ..Default::default()
        };
        store.commit_file_tree_children("s1", "s1:.", seq, ".", vec![entry.clone()]);
        assert!(store.has_file_tree_children("s1", "."));
        store.end_file_tree_load("s1", "s1:.", seq, ".");
        assert!(!store.is_file_tree_loading("s1", "."));

        store.set_file_tree_expanded("s1", ".", true);
        store.set_file_tree_expanded("s1", "src", true);
        store.begin_file_tree_load("s1", "src");
        let src_seq = store.next_file_tree_seq("s1:src");
        store.commit_file_tree_children("s1", "s1:src", src_seq, "src", vec![entry]);
        let pruned = store.prune_file_tree_for_refresh("s1");
        assert!(pruned.contains(&".".to_string()));
        assert!(pruned.contains(&"src".to_string()));
        assert!(store.has_file_tree_children("s1", "src"));

        store.set_file_tree_expanded("s1", "src", false);
        let pruned = store.prune_file_tree_for_refresh("s1");
        assert_eq!(pruned, vec![".".to_string()]);
        assert!(!store.has_file_tree_children("s1", "src"));
        assert!(store.has_file_tree_children("s1", "."));

        // Invalidate bumps all session keys and clears in-flight loading flags.
        store.begin_file_tree_load("s1", "dir");
        assert!(store.is_file_tree_loading("s1", "dir"));
        assert!(store.invalidate_session_file_tree("s1"));
        assert!(!store.is_file_tree_loading("s1", "dir"));
        assert!(!store.is_file_tree_seq_current("s1", "s1:.", seq));

        store.fail_file_tree_load("s1", "x");
        assert_eq!(store.file_tree_state("s1").failed.get("x"), Some(&true));

        store.clear_session_file_tree("s1");
        assert!(!store.invalidate_session_file_tree("s1"));
        // A later load starts seq numbering over because the session's keys were removed.
        assert_eq!(store.next_file_tree_seq("s1:."), 1);
    }

    #[core::prelude::v1::test]
    fn preview_targets_are_isolated_per_session() {
        let store = FilesStore::new();
        assert_eq!(store.file_preview_target_of("s1"), None);
        let target = FilePreviewRequest {
            path: "a.rs".into(),
            line: 3.0,
            ..Default::default()
        };
        store.set_file_preview_target("s1", Some(target.clone()));
        assert_eq!(store.file_preview_target_of("s1"), Some(target));
        store.set_file_preview_target("s1", None);
        assert_eq!(store.file_preview_target_of("s1"), None);

        store.set_file_preview_target(
            "s1",
            Some(FilePreviewRequest {
                path: "b.rs".into(),
                ..Default::default()
            }),
        );
        store.clear_session_file_tree("s1");
        assert_eq!(store.file_preview_target_of("s1"), None);
    }
}