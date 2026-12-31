//! Port of `packages/app-components/src/dialogs/AddWorkspaceDialog.vue` (960 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::errors::{
    FS_ALREADY_EXISTS_CODE, FS_PATH_NOT_FOUND_CODE, FS_PERMISSION_DENIED_CODE,
    FS_VALIDATION_FAILED_CODE,
};
use crate::packages::app_core::src::api::types::{FsBrowseEntry, FsBrowseResult};
use crate::packages::app_core::src::lib::path_basename::basename;
use crate::packages::app_core::src::lib::workspace_path_input::{
    is_windows_path, is_workspace_path_input, parse_workspace_path_input,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/AddWorkspaceDialog.vue";
pub const TS_LINES: usize = 960;

pub const TS_FUNCTIONS: &[&str] = &[
    "runSearch",
    "clearPathTimer",
    "resetSearch",
    "navigate",
    "isValidFolderName",
    "joinChildFolderPath",
    "mkdirErrorMessage",
    "resetCreateFolder",
    "toggleCreateFolder",
    "cancelCreateFolder",
    "onNewFolderInput",
    "submitCreateFolder",
    "onCreateEnter",
    "onCreateKeydown",
    "onCreateBarKeydown",
    "onPathFocus",
    "onPathInput",
    "openEntry",
    "goUp",
    "toggleSelect",
    "isSelected",
    "submitPrimary",
    "handlePathAdd",
    "onPathEnter",
    "onPathKeydown",
    "loadInitial",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SEARCH_DELAY_MS: u64 = 220;
pub const PATH_NAVIGATE_DELAY_MS: u64 = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathTarget {
    pub directory: String,
    pub prefix: String,
}

pub fn path_valid(raw: &str) -> bool {
    is_workspace_path_input(raw.trim())
}

pub fn add_workspace_dialog_el(
    current_path: &str,
    entries: &[FsBrowseEntry],
    selected_paths: &[String],
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
    let mut list = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.));
    for entry in entries {
        let selected = selected_paths.iter().any(|p| p == &entry.path);
        list = list.child(
            div()
                .rounded(px(6.))
                .bg(if selected { th.accent_soft } else { th.sunken })
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(entry.name.clone()),
        );
    }
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().text_size(px(12.)).text_color(th.muted).truncate().child(current_path.to_string()))
        .child(list);
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

pub fn is_searching(path_editing: bool, raw: &str, current_path: &str) -> bool {
    let trimmed = raw.trim();
    path_editing && !is_workspace_path_input(trimmed) && !trimmed.is_empty() && !current_path.is_empty()
}

pub fn path_target(raw: &str, current_path: &str) -> Option<PathTarget> {
    let trimmed = raw.trim();
    if !is_workspace_path_input(trimmed) {
        return None;
    }
    let parsed = parse_workspace_path_input(trimmed, current_path);
    let current_directory = trimmed.ends_with(parsed.separator.as_str());
    Some(PathTarget {
        directory: if current_directory { parsed.target } else { parsed.parent },
        prefix: if current_directory { String::new() } else { parsed.base },
    })
}

fn windows_reserved_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or("");
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || stem
            .strip_prefix("com")
            .or_else(|| stem.strip_prefix("lpt"))
            .is_some_and(|digit| digit.len() == 1 && matches!(digit.as_bytes()[0], b'1'..=b'9'))
}

pub fn is_valid_folder_name(name: &str, parent: &str) -> bool {
    if name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return false;
    }
    let win = is_windows_path(parent);
    for ch in name.chars() {
        let cp = ch as u32;
        if cp == 0 || (win && cp < 32) {
            return false;
        }
    }
    if win
        && (name.chars().any(|ch| matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
            || name.ends_with('.')
            || windows_reserved_name(name))
    {
        return false;
    }
    true
}

pub fn join_child_folder_path(parent: &str, name: &str) -> String {
    if is_windows_path(parent) {
        let sep = if parent.contains('\\') || !parent.contains('/') { '\\' } else { '/' };
        return if parent.ends_with('\\') || parent.ends_with('/') {
            format!("{parent}{name}")
        } else {
            format!("{parent}{sep}{name}")
        };
    }
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchHitInput {
    pub path: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsHomeResult {
    pub home: String,
    pub recent_roots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MkdirResult {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsMkdirError {
    Api(i64),
    Other(String),
}

pub trait AddWorkspaceDialogHost {
    fn browse_fs(&mut self, path: Option<&str>) -> Result<FsBrowseResult, String>;
    fn search_fs(&mut self, root: &str, query: &str) -> Result<Vec<SearchHitInput>, String>;
    fn get_fs_home(&mut self) -> Result<FsHomeResult, String>;
    fn mkdir_fs(&mut self, path: &str) -> Result<MkdirResult, FsMkdirError>;
    fn can_mkdir(&self) -> bool;
    fn host_name(&self, host_id: &str) -> Option<String>;
}

#[derive(Default)]
pub struct DesktopAddWorkspaceDialogHost {
    pub host_id: Option<String>,
    pub host_names: std::collections::HashMap<String, String>,
}

impl AddWorkspaceDialogHost for DesktopAddWorkspaceDialogHost {
    fn browse_fs(&mut self, path: Option<&str>) -> Result<FsBrowseResult, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::browse(&host::device_call(self.host_id.as_deref(), "browseFs", serde_json::json!([path]))?)
    }
    fn search_fs(&mut self, root: &str, query: &str) -> Result<Vec<SearchHitInput>, String> {
        use crate::packages::app_client::src::composables::useDeviceFs::{DesktopDeviceFsApi, search_fs};
        search_fs(&mut DesktopDeviceFsApi::for_host(self.host_id.as_deref())?, root, query, false)
            .map(|items| items.into_iter().map(|(path, label)| SearchHitInput { path, label }).collect())
    }
    fn get_fs_home(&mut self) -> Result<FsHomeResult, String> {
        use crate::packages::app_client::src::composables::useDeviceFs::{DesktopDeviceFsApi, DeviceFsApi};
        let value = DesktopDeviceFsApi::for_host(self.host_id.as_deref())?.get_fs_home()?;
        Ok(FsHomeResult { home: value.home, recent_roots: value.recent_roots })
    }
    fn mkdir_fs(&mut self, path: &str) -> Result<MkdirResult, FsMkdirError> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::device_call(self.host_id.as_deref(), "mkdirFs", serde_json::json!([path])).and_then(|value| {
            value.get("path").and_then(Value::as_str).map(|path| MkdirResult { path: path.into() }).ok_or_else(|| "mkdir response requires path".into())
        }).map_err(|error| host::api_code(&error).map(FsMkdirError::Api).unwrap_or_else(|| FsMkdirError::Other(error)))
    }
    fn can_mkdir(&self) -> bool { crate::packages::app_client::src::client::deps::get_device_api(self.host_id.as_deref()).is_ok() }
    fn host_name(&self, host_id: &str) -> Option<String> {
        crate::packages::app_client::src::stores::hosts::hosts_store().display_name(host_id).or_else(|| self.host_names.get(host_id).cloned())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddWorkspaceDialogProps {
    pub default_path: Option<String>,
    pub host_id: Option<String>,
    pub error: Option<String>,
    pub multiple: bool,
    pub embedded: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderOption {
    pub entry: FsBrowseEntry,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHitRow {
    pub path: String,
    pub name: String,
    pub rel: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AddWorkspaceDialogEvent {
    Add(String),
    AddMany(Vec<String>),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddWorkspaceDialogState {
    pub props: AddWorkspaceDialogProps,
    pub open: bool,
    pub loading: bool,
    pub browse_failed: bool,
    pub browse_error: String,
    pub current_path: String,
    pub parent_path: Option<String>,
    pub entries: Vec<FsBrowseEntry>,
    pub searching: bool,
    pub search_failed: bool,
    pub search_results: Vec<SearchHitRow>,
    pub navigation_token: u64,
    pub search_token: u64,
    pub search_timer_deadline: Option<f64>,
    pub path_timer_deadline: Option<f64>,
    pub create_open: bool,
    pub new_folder_name: String,
    pub create_error: String,
    pub creating_folder: bool,
    pub pending_focus_new_folder: bool,
    pub pending_focus_select_new_folder: bool,
    pub pending_focus_trigger: bool,
    pub path_input: String,
    pub path_editing: bool,
    pub active_path_index: isize,
    pub path_list_id: String,
    pub pending_scroll_active_path: bool,
    pub selected: Vec<String>,
    pub unmounted: bool,
    pub events: Vec<AddWorkspaceDialogEvent>,
}

impl Default for AddWorkspaceDialogState {
    fn default() -> Self {
        Self::new(AddWorkspaceDialogProps::default())
    }
}

impl AddWorkspaceDialogState {
    pub fn new(props: AddWorkspaceDialogProps) -> Self {
        Self {
            props,
            open: true,
            loading: false,
            browse_failed: false,
            browse_error: String::new(),
            current_path: String::new(),
            parent_path: None,
            entries: Vec::new(),
            searching: false,
            search_failed: false,
            search_results: Vec::new(),
            navigation_token: 0,
            search_token: 0,
            search_timer_deadline: None,
            path_timer_deadline: None,
            create_open: false,
            new_folder_name: String::new(),
            create_error: String::new(),
            creating_folder: false,
            pending_focus_new_folder: false,
            pending_focus_select_new_folder: false,
            pending_focus_trigger: false,
            path_input: String::new(),
            path_editing: false,
            active_path_index: -1,
            path_list_id: "path-list".to_string(),
            pending_scroll_active_path: false,
            selected: Vec::new(),
            unmounted: false,
            events: Vec::new(),
        }
    }

    pub fn is_remote(&self) -> bool {
        self.props.host_id.is_some()
    }

    pub fn host_name(&self, host: &dyn AddWorkspaceDialogHost) -> String {
        self.props
            .host_id
            .as_deref()
            .and_then(|id| host.host_name(id))
            .unwrap_or_default()
    }

    pub fn show_browser(&self) -> bool {
        !self.browse_failed
    }

    pub fn path_valid(&self) -> bool {
        path_valid(&self.path_input)
    }

    pub fn is_searching(&self) -> bool {
        is_searching(self.path_editing, &self.path_input, &self.current_path)
    }

    pub fn path_target(&self) -> Option<PathTarget> {
        path_target(&self.path_input, &self.current_path)
    }

    pub fn visible_entries(&self) -> Vec<FolderOption> {
        if self.is_searching() {
            return self
                .search_results
                .iter()
                .map(|hit| FolderOption {
                    entry: FsBrowseEntry {
                        name: hit.name.clone(),
                        path: hit.path.clone(),
                        isDir: true,
                    },
                    label: hit.rel.clone(),
                })
                .collect();
        }
        let target = self.path_target();
        let prefix = if self.path_editing {
            target
                .as_ref()
                .map(|target| target.prefix.to_lowercase())
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.entries
            .iter()
            .filter(|entry| {
                if !entry.isDir || (self.path_editing && target.is_none()) {
                    return false;
                }
                !self.path_editing || entry.name.to_lowercase().starts_with(&prefix)
            })
            .map(|entry| FolderOption {
                entry: entry.clone(),
                label: entry.name.clone(),
            })
            .collect()
    }

    pub fn active_path_option_id(&self) -> Option<String> {
        if self.path_editing && self.active_path_index >= 0 {
            Some(format!("{}-{}", self.path_list_id, self.active_path_index))
        } else {
            None
        }
    }

    pub fn can_open(&self) -> bool {
        !self.current_path.is_empty()
            && !self.loading
            && !self.creating_folder
            && (!self.path_editing || self.is_searching())
            && self.show_browser()
    }

    pub fn clear_path_timer(&mut self) {
        self.path_timer_deadline = None;
    }

    pub fn reset_search(&mut self) {
        self.search_token += 1;
        self.search_timer_deadline = None;
        self.searching = false;
        self.search_failed = false;
        self.search_results.clear();
    }

    pub fn run_search(
        &mut self,
        host: &mut dyn AddWorkspaceDialogHost,
        query: &str,
    ) -> bool {
        let root = self.current_path.clone();
        let q = query.trim().to_string();
        if root.is_empty() || q.is_empty() {
            return false;
        }
        self.search_token += 1;
        let token = self.search_token;
        self.searching = true;
        self.search_failed = false;
        let result = host.search_fs(&root, &q);
        if token != self.search_token {
            return false;
        }
        match result {
            Ok(hits) => {
                self.search_results = hits
                    .into_iter()
                    .map(|hit| SearchHitRow {
                        name: basename(&hit.path),
                        path: hit.path,
                        rel: hit.label,
                    })
                    .collect();
                self.searching = false;
                true
            }
            Err(_) => {
                self.search_failed = true;
                self.searching = false;
                false
            }
        }
    }

    pub fn navigate(
        &mut self,
        host: &mut dyn AddWorkspaceDialogHost,
        path: Option<&str>,
        keep_path_draft: bool,
        preserve_on_failure: bool,
    ) -> bool {
        self.navigation_token += 1;
        let token = self.navigation_token;
        self.clear_path_timer();
        self.reset_search();
        if !keep_path_draft {
            self.path_editing = false;
            self.active_path_index = -1;
        }
        self.loading = true;
        self.browse_failed = false;
        self.browse_error.clear();
        let result = host.browse_fs(path);
        if token != self.navigation_token {
            return false;
        }
        match result {
            Ok(result) => {
                if result.path.is_empty() {
                    if !preserve_on_failure {
                        self.browse_failed = true;
                    }
                    if token == self.navigation_token {
                        self.loading = false;
                    }
                    return false;
                }
                self.current_path = result.path.clone();
                self.parent_path = result
                    .parent
                    .as_str()
                    .filter(|parent| !parent.is_empty())
                    .map(str::to_string);
                self.entries = result.entries;
                if !keep_path_draft {
                    self.path_input = result.path;
                }
                self.reset_create_folder();
                self.loading = false;
                true
            }
            Err(error) => {
                if token != self.navigation_token || preserve_on_failure {
                    if token == self.navigation_token {
                        self.loading = false;
                    }
                    return false;
                }
                self.current_path.clear();
                self.parent_path = None;
                self.entries.clear();
                self.browse_failed = true;
                self.browse_error = if self.is_remote() { error } else { String::new() };
                if token == self.navigation_token {
                    self.loading = false;
                }
                false
            }
        }
    }

    fn mkdir_error_message(&self, error: &FsMkdirError, locale: Locale) -> String {
        if let FsMkdirError::Api(code) = error {
            if *code == FS_ALREADY_EXISTS_CODE {
                return t(locale, "workspace.newFolderExists").to_string();
            }
            if *code == FS_PERMISSION_DENIED_CODE {
                return t(locale, "workspace.newFolderPermissionDenied").to_string();
            }
            if *code == FS_PATH_NOT_FOUND_CODE {
                return t(locale, "workspace.newFolderParentNotFound").to_string();
            }
            if *code == FS_VALIDATION_FAILED_CODE {
                return t(locale, "workspace.newFolderInvalid").to_string();
            }
        }
        t(locale, "workspace.newFolderFailed").to_string()
    }

    pub fn reset_create_folder(&mut self) {
        self.create_open = false;
        self.new_folder_name.clear();
        self.create_error.clear();
    }

    pub fn toggle_create_folder(&mut self, host: &dyn AddWorkspaceDialogHost) -> bool {
        if self.loading || self.creating_folder || self.current_path.is_empty() || !host.can_mkdir()
        {
            return false;
        }
        if self.create_open {
            self.cancel_create_folder();
            return false;
        }
        self.create_open = true;
        self.new_folder_name.clear();
        self.create_error.clear();
        self.pending_focus_new_folder = true;
        true
    }

    pub fn cancel_create_folder(&mut self) -> bool {
        if self.creating_folder {
            return false;
        }
        self.reset_create_folder();
        self.pending_focus_trigger = true;
        true
    }

    pub fn on_new_folder_input(&mut self, value: &str) {
        self.new_folder_name = value.to_string();
        if !self.create_error.is_empty() {
            self.create_error.clear();
        }
    }

    pub fn submit_create_folder(
        &mut self,
        host: &mut dyn AddWorkspaceDialogHost,
        locale: Locale,
    ) -> bool {
        if self.creating_folder
            || self.loading
            || self.current_path.is_empty()
            || !host.can_mkdir()
        {
            return false;
        }
        let trimmed = self.new_folder_name.trim().to_string();
        if trimmed.is_empty() {
            self.create_error = t(locale, "workspace.newFolderEmpty").to_string();
            self.pending_focus_new_folder = true;
            return false;
        }
        if !is_valid_folder_name(&trimmed, &self.current_path) {
            self.create_error = t(locale, "workspace.newFolderInvalid").to_string();
            self.pending_focus_new_folder = true;
            self.pending_focus_select_new_folder = true;
            return false;
        }
        let parent_dir = self.current_path.clone();
        let target_path = join_child_folder_path(&parent_dir, &trimmed);
        self.creating_folder = true;
        self.create_error.clear();
        let result = host.mkdir_fs(&target_path);
        match result {
            Ok(created) => {
                if self.unmounted {
                    return false;
                }
                let dest = if created.path.is_empty() {
                    target_path
                } else {
                    created.path
                };
                let entered = self.navigate(host, Some(&dest), false, true);
                if !entered && !self.unmounted {
                    self.reset_create_folder();
                    self.navigate(host, Some(&parent_dir), false, false);
                }
                if !self.unmounted {
                    self.creating_folder = false;
                }
                entered
            }
            Err(error) => {
                if self.unmounted {
                    return false;
                }
                self.create_error = self.mkdir_error_message(&error, locale);
                self.pending_focus_new_folder = true;
                self.pending_focus_select_new_folder = true;
                self.creating_folder = false;
                false
            }
        }
    }

    pub fn on_create_enter(
        &mut self,
        host: &mut dyn AddWorkspaceDialogHost,
        locale: Locale,
        is_ime: bool,
    ) -> bool {
        if is_ime {
            return false;
        }
        self.submit_create_folder(host, locale)
    }

    pub fn on_create_keydown(&self, key: &str, is_ime: bool) -> bool {
        key == "Escape" && is_ime
    }

    pub fn on_create_bar_keydown(&mut self, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        self.cancel_create_folder();
        true
    }

    pub fn on_path_focus(&mut self) -> bool {
        if !self.path_editing {
            self.pending_focus_select_new_folder = false;
            return true;
        }
        false
    }

    pub fn on_path_input(&mut self, value: &str, now_ms: f64) {
        self.path_input = value.to_string();
        self.path_editing = true;
        self.active_path_index = -1;
        self.clear_path_timer();
        self.reset_search();
        let target = self.path_target();
        if target.is_none() {
            self.navigation_token += 1;
            self.loading = false;
            if self.is_searching() {
                let query = self.path_input.trim().to_string();
                self.search_timer_deadline = Some(now_ms + SEARCH_DELAY_MS as f64);
                let _ = query;
            }
            return;
        }
        self.path_timer_deadline = Some(now_ms + PATH_NAVIGATE_DELAY_MS as f64);
    }

    pub fn tick(&mut self, host: &mut dyn AddWorkspaceDialogHost, now_ms: f64) -> bool {
        let mut ran = false;
        if self
            .path_timer_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.path_timer_deadline = None;
            if let Some(target) = self.path_target() {
                self.navigate(host, Some(&target.directory), true, false);
                ran = true;
            }
        }
        if self
            .search_timer_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.search_timer_deadline = None;
            let query = self.path_input.trim().to_string();
            if !query.is_empty() {
                self.run_search(host, &query);
                ran = true;
            }
        }
        ran
    }

    pub fn open_entry(&mut self, host: &mut dyn AddWorkspaceDialogHost, entry: &FsBrowseEntry) -> bool {
        if !entry.isDir || self.creating_folder {
            return false;
        }
        self.navigate(host, Some(&entry.path), false, false)
    }

    pub fn go_up(&mut self, host: &mut dyn AddWorkspaceDialogHost) -> bool {
        let Some(parent) = self.parent_path.clone() else {
            return false;
        };
        if self.creating_folder {
            return false;
        }
        self.navigate(host, Some(&parent), false, false)
    }

    pub fn has_selection(&self) -> bool {
        self.props.multiple && !self.selected.is_empty()
    }

    pub fn show_primary_action(&self) -> bool {
        self.show_browser() || self.has_selection()
    }

    pub fn primary_disabled(&self) -> bool {
        if self.has_selection() {
            self.creating_folder
        } else {
            !self.can_open()
        }
    }

    pub fn primary_tooltip(&self) -> Option<String> {
        if self.has_selection() {
            None
        } else {
            Some(self.current_path.clone())
        }
    }

    pub fn primary_label(&self, locale: Locale) -> String {
        if !self.props.multiple {
            return t(locale, "workspace.openThisFolder").to_string();
        }
        if !self.selected.is_empty() {
            let count = self.selected.len();
            return t(locale, "workspace.addFolders")
                .replace("{n}", &count.to_string());
        }
        t(locale, "workspace.addCurrentFolder").to_string()
    }

    pub fn toggle_select(&mut self, path: &str) {
        if self.selected.iter().any(|item| item == path) {
            self.selected.retain(|item| item != path);
        } else {
            self.selected.push(path.to_string());
        }
    }

    pub fn is_selected(&self, path: &str) -> bool {
        self.selected.iter().any(|item| item == path)
    }

    pub fn submit_primary(&mut self) -> bool {
        if self.props.multiple {
            if !self.selected.is_empty() {
                if self.creating_folder {
                    return false;
                }
                self.events
                    .push(AddWorkspaceDialogEvent::AddMany(self.selected.clone()));
                return true;
            }
            if !self.can_open() {
                return false;
            }
            self.events
                .push(AddWorkspaceDialogEvent::AddMany(vec![self.current_path.clone()]));
            return true;
        }
        if !self.can_open() {
            return false;
        }
        self.events
            .push(AddWorkspaceDialogEvent::Add(self.current_path.clone()));
        true
    }

    pub fn handle_path_add(&mut self) {
        if !self.path_valid() || self.creating_folder {
            return;
        }
        self.clear_path_timer();
        self.path_editing = false;
        self.active_path_index = -1;
        let path = self.path_input.trim().to_string();
        if self.props.multiple {
            if !self.selected.iter().any(|item| item == &path) {
                self.selected.push(path);
            }
            self.path_input = self.current_path.clone();
            return;
        }
        self.events.push(AddWorkspaceDialogEvent::Add(path));
    }

    pub fn on_path_enter(&mut self, host: &mut dyn AddWorkspaceDialogHost, is_ime: bool) -> bool {
        if is_ime || self.creating_folder {
            return false;
        }
        if self.path_editing && self.active_path_index >= 0 {
            let entries = self.visible_entries();
            if let Some(option) = entries.get(self.active_path_index as usize) {
                if !self.loading {
                    self.open_entry(host, &option.entry);
                }
                return true;
            }
        }
        if self.path_valid() {
            self.handle_path_add();
            return true;
        }
        false
    }

    pub fn on_path_keydown(&mut self, is_ime: bool, key: &str) -> bool {
        if key == "Escape" && is_ime {
            return true;
        }
        if is_ime || !self.path_editing || (key != "ArrowDown" && key != "ArrowUp") {
            return false;
        }
        let count = self.visible_entries().len();
        if count == 0 {
            return false;
        }
        let offset: isize = if key == "ArrowDown" { 1 } else { -1 };
        self.active_path_index = if self.active_path_index < 0 {
            if offset > 0 {
                0
            } else {
                count as isize - 1
            }
        } else {
            (self.active_path_index + offset + count as isize) % count as isize
        };
        self.pending_scroll_active_path = true;
        true
    }

    pub fn load_initial(&mut self, host: &mut dyn AddWorkspaceDialogHost) {
        self.navigation_token += 1;
        self.clear_path_timer();
        self.loading = true;
        self.browse_failed = false;
        self.path_editing = false;
        self.active_path_index = -1;
        let initial_path = self
            .props
            .default_path
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        self.path_input = initial_path.clone();
        if !initial_path.is_empty() {
            self.navigate(host, Some(&initial_path), false, false);
            return;
        }
        if self.is_remote() {
            self.navigate(host, None, false, false);
            return;
        }
        match host.get_fs_home() {
            Ok(home) if !home.home.is_empty() => {
                self.navigate(host, Some(&home.home), false, false);
            }
            _ => {
                self.browse_failed = true;
                self.loading = false;
            }
        }
    }

    pub fn on_unmounted(&mut self) {
        self.unmounted = true;
        self.navigation_token += 1;
        self.search_token += 1;
        self.clear_path_timer();
        self.search_timer_deadline = None;
    }

    pub fn title(&self, host: &dyn AddWorkspaceDialogHost, locale: Locale) -> String {
        if self.is_remote() {
            let name = self.host_name(host);
            if name.is_empty() {
                t(locale, "workspace.remotePickerTitle").to_string()
            } else {
                t(locale, "workspace.remotePickerTitleWithHost").replace("{device}", &name)
            }
        } else {
            t(locale, "workspace.addTitle").to_string()
        }
    }

    pub fn close(&mut self) {
        self.events.push(AddWorkspaceDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        browse: Result<FsBrowseResult, String>,
        search: Result<Vec<SearchHitInput>, String>,
        home: Result<FsHomeResult, String>,
        mkdir: Result<MkdirResult, FsMkdirError>,
        mkdir_available: bool,
        host_name: Option<String>,
        browse_paths: Vec<Option<String>>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                browse: Ok(FsBrowseResult {
                    path: "/home/moon".into(),
                    parent: serde_json::json!("/home"),
                    entries: vec![
                        FsBrowseEntry { name: "docs".into(), path: "/home/moon/docs".into(), isDir: true },
                        FsBrowseEntry { name: "file.txt".into(), path: "/home/moon/file.txt".into(), isDir: false },
                    ],
                }),
                search: Ok(Vec::new()),
                home: Ok(FsHomeResult { home: "/home/moon".into(), recent_roots: Vec::new() }),
                mkdir: Ok(MkdirResult { path: String::new() }),
                mkdir_available: true,
                host_name: None,
                browse_paths: Vec::new(),
            }
        }
    }

    impl AddWorkspaceDialogHost for Host {
        fn browse_fs(&mut self, path: Option<&str>) -> Result<FsBrowseResult, String> {
            self.browse_paths.push(path.map(str::to_string));
            self.browse.clone()
        }
        fn search_fs(&mut self, _root: &str, _query: &str) -> Result<Vec<SearchHitInput>, String> {
            self.search.clone()
        }
        fn get_fs_home(&mut self) -> Result<FsHomeResult, String> {
            self.home.clone()
        }
        fn mkdir_fs(&mut self, _path: &str) -> Result<MkdirResult, FsMkdirError> {
            self.mkdir.clone()
        }
        fn can_mkdir(&self) -> bool {
            self.mkdir_available
        }
        fn host_name(&self, _host_id: &str) -> Option<String> {
            self.host_name.clone()
        }
    }

    #[core::prelude::v1::test]
    fn resolves_search_mode_and_path_target_split() {
        assert!(!is_searching(false, "foo", "/repo"));
        assert!(is_searching(true, "foo", "/repo"));
        assert!(!is_searching(true, "/repo/sub", "/repo"));
        assert!(path_valid("/repo/sub"));
        let target = path_target("/repo/sub/", "/repo").unwrap();
        assert_eq!(target.prefix, "");
        let target = path_target("/repo/su", "/repo").unwrap();
        assert_eq!(target.prefix, "su");
        assert_eq!(join_child_folder_path("/home/moon", "new"), "/home/moon/new");
        assert_eq!(join_child_folder_path("/", "new"), "/new");
        assert!(is_valid_folder_name("new folder", "/home/moon"));
        assert!(!is_valid_folder_name("CON", "C:\\repo"));
        assert!(is_valid_folder_name("CON", "/home/moon"));
        assert!(!is_valid_folder_name("bad:name", "C:\\repo"));
        assert!(is_valid_folder_name("bad:name", "/repo"));
    }

    #[core::prelude::v1::test]
    fn loads_initial_browses_navigates_and_handles_entries() {
        let mut host = Host::default();
        let mut state = AddWorkspaceDialogState::new(AddWorkspaceDialogProps::default());
        state.load_initial(&mut host);
        assert!(!state.loading);
        assert_eq!(state.current_path, "/home/moon");
        assert_eq!(state.parent_path.as_deref(), Some("/home"));
        assert_eq!(state.path_input, "/home/moon");
        assert_eq!(state.visible_entries().len(), 1);
        assert_eq!(state.visible_entries()[0].label, "docs");
        assert!(state.can_open());

        let entry = state.entries[0].clone();
        assert!(state.open_entry(&mut host, &entry));
        assert_eq!(host.browse_paths.last().unwrap().as_deref(), Some("/home/moon/docs"));
        assert!(state.go_up(&mut host));

        state.toggle_select("/a");
        assert!(state.is_selected("/a"));
        state.toggle_select("/a");
        assert!(!state.is_selected("/a"));

        let mut multiple = AddWorkspaceDialogState::new(AddWorkspaceDialogProps {
            multiple: true,
            ..Default::default()
        });
        multiple.load_initial(&mut host);
        multiple.toggle_select("/a");
        assert!(multiple.submit_primary());
        assert_eq!(multiple.events.last(), Some(&AddWorkspaceDialogEvent::AddMany(vec!["/a".into()])));
        assert!(multiple.primary_label(Locale::En).contains('1'));
        multiple.selected.clear();
        assert!(multiple.submit_primary());
        assert_eq!(
            multiple.events.last(),
            Some(&AddWorkspaceDialogEvent::AddMany(vec!["/home/moon".into()]))
        );
    }

    #[core::prelude::v1::test]
    fn searches_path_input_with_debounce_and_handles_path_enter() {
        let mut host = Host::default();
        host.search = Ok(vec![SearchHitInput { path: "/root/foo/bar".into(), label: "foo/bar".into() }]);
        let mut state = AddWorkspaceDialogState::new(AddWorkspaceDialogProps::default());
        state.load_initial(&mut host);
        state.on_path_input("foo", 1000.0);
        assert!(state.path_editing);
        assert!(state.is_searching());
        assert_eq!(state.search_timer_deadline, Some(1220.0));
        assert!(!state.tick(&mut host, 1200.0));
        assert!(state.tick(&mut host, 1220.0));
        assert_eq!(state.search_results.len(), 1);
        assert_eq!(state.search_results[0].name, "bar");
        assert_eq!(state.search_results[0].rel, "foo/bar");
        assert_eq!(state.visible_entries()[0].label, "foo/bar");
        assert!(state.on_path_keydown(false, "ArrowDown"));
        assert_eq!(state.active_path_index, 0);
        assert!(state.on_path_enter(&mut host, false));
        assert_eq!(host.browse_paths.last().unwrap().as_deref(), Some("/root/foo/bar"));

        state.on_path_input("/home/moon/next", 2000.0);
        assert_eq!(state.path_timer_deadline, Some(2160.0));
        state.tick(&mut host, 2160.0);
        assert_eq!(host.browse_paths.last().unwrap().as_deref(), Some("/home/moon"));
    }

    #[core::prelude::v1::test]
    fn creates_folders_with_validation_error_mapping_and_focus() {
        let mut host = Host::default();
        let mut state = AddWorkspaceDialogState::new(AddWorkspaceDialogProps::default());
        state.load_initial(&mut host);
        assert!(state.toggle_create_folder(&host));
        assert!(state.create_open);
        assert!(state.pending_focus_new_folder);
        assert!(!state.submit_create_folder(&mut host, Locale::En));
        assert_eq!(state.create_error, t(Locale::En, "workspace.newFolderEmpty"));

        state.on_new_folder_input("bad/name");
        assert!(!state.submit_create_folder(&mut host, Locale::En));
        assert_eq!(state.create_error, t(Locale::En, "workspace.newFolderInvalid"));
        assert!(state.pending_focus_select_new_folder);

        state.on_new_folder_input("newdir");
        host.mkdir = Err(FsMkdirError::Api(FS_ALREADY_EXISTS_CODE));
        assert!(!state.submit_create_folder(&mut host, Locale::En));
        assert_eq!(state.create_error, t(Locale::En, "workspace.newFolderExists"));
        assert!(!state.creating_folder);

        host.mkdir = Ok(MkdirResult { path: String::new() });
        host.browse = Ok(FsBrowseResult {
            path: "/home/moon/newdir".into(),
            parent: serde_json::json!("/home/moon"),
            entries: Vec::new(),
        });
        assert!(state.submit_create_folder(&mut host, Locale::En));
        assert_eq!(state.current_path, "/home/moon/newdir");
        assert!(!state.create_open);
        assert!(state.pending_focus_new_folder);
        state.cancel_create_folder();
        assert!(state.pending_focus_trigger);
        assert!(state.on_create_bar_keydown("Escape"));
        assert!(!state.on_create_enter(&mut host, Locale::En, true));
        state.on_unmounted();
        assert!(state.unmounted);
    }
}
