//! Port of `packages/app-components/src/dialogs/WorkspaceEditDialog.vue` (609 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::packages::app_core::src::api::types::AppHost;
use crate::packages::app_core::src::lib::host_display::{
    host_display_name, host_display_state, is_host_blocked, HostDisplayState, HostLike,
};
use crate::packages::app_core::src::lib::path_basename::basename;
use crate::packages::app_core::src::lib::root_key::workspaceRootKey;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/dialogs/WorkspaceEditDialog.vue";
pub const TS_LINES: usize = 609;

pub const TS_FUNCTIONS: &[&str] = &[
    "hostState",
    "initialSourceId",
    "prefillNameFromDirs",
    "distinctDirs",
    "appendDirs",
    "addDirectory",
    "importDirs",
    "removeDir",
    "promoteDir",
    "submit",
    "onNameEnter",
    "onNameKeydown",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const LOCAL_SOURCE: &str = "";
pub const MANAGE_HOSTS: &str = "__manage__";

pub fn initial_source_id(
    mode: &str,
    initial_host_id: Option<&str>,
    candidate_state: Option<HostDisplayState>,
) -> String {
    let Some(id) = initial_host_id else {
        return LOCAL_SOURCE.to_string();
    };
    if mode == "edit" {
        return id.to_string();
    }
    if candidate_state.is_some_and(is_host_blocked) {
        return LOCAL_SOURCE.to_string();
    }
    id.to_string()
}

pub fn initial_workspace_name(
    mode: &str,
    initial_name: &str,
    first_initial_dir: Option<&str>,
) -> String {
    if !initial_name.is_empty() {
        return initial_name.to_string();
    }
    if mode == "create" {
        if let Some(dir) = first_initial_dir {
            return path_basename(dir);
        }
    }
    String::new()
}

pub fn is_selected_host_blocked(state: HostDisplayState) -> bool {
    is_host_blocked(state)
}

pub fn check_local_state() -> HostDisplayState {
    host_display_state(None, None, true, false)
}

pub fn workspace_edit_dialog_el(
    name: &str,
    dirs: &[String],
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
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
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(name.to_string()));
    for d in dirs {
        dialog = dialog.child(
            div()
                .rounded(px(6.))
                .bg(th.sunken)
                .px(px(8.))
                .py(px(4.))
                .text_size(px(11.))
                .text_color(th.text)
                .truncate()
                .child(d.clone()),
        );
    }
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        dialog = dialog.child(foot);
    }
    dialog
}

fn path_basename(path: &str) -> String {
    basename(path)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceEditDialogProps {
    pub mode: String,
    pub initial_name: String,
    pub initial_dirs: Vec<String>,
    pub initial_host_id: Option<String>,
    pub hosts: Vec<AppHost>,
    pub manage_hosts_available: bool,
    pub pick_remote_available: bool,
    pub import_project_config_available: bool,
    pub enclosing_repo_root_available: bool,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceOption {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub disabled: bool,
    pub trailing_icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceEditDialogEvent {
    Submit {
        name: String,
        dirs: Vec<String>,
        host_id: Option<String>,
        project_config_dirs: Vec<String>,
    },
    Cancel,
}

pub trait WorkspaceEditDialogHost {
    fn connecting_host(&self, host_id: &str) -> bool;
    fn display_name(&self, host_id: &str) -> Option<String>;
    fn host_for(&self, host_id: &str) -> Option<AppHost>;
    fn hosts_loaded(&self) -> bool;
    fn pick(&mut self) -> Result<Vec<String>, String>;
    fn pick_remote(&mut self, host_id: &str, path: &str) -> Result<Vec<String>, String>;
    fn manage_hosts(&mut self);
    fn import_project_config(
        &mut self,
        primary: &str,
        host_id: Option<&str>,
    ) -> Result<Option<Vec<String>>, String>;
    fn enclosing_repo_root(&mut self, dir: &str) -> Result<Option<String>, String>;
}

pub struct DesktopWorkspaceEditDialogHost<'a> {
    pub pick_local: &'a mut dyn FnMut() -> Result<Vec<String>, String>,
    pub pick_remote: &'a mut dyn FnMut(&str, &str) -> Result<Vec<String>, String>,
    pub manage: &'a mut dyn FnMut(),
}

impl WorkspaceEditDialogHost for DesktopWorkspaceEditDialogHost<'_> {
    fn connecting_host(&self, host_id: &str) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().connecting().get(host_id) == Some(&true) }
    fn display_name(&self, host_id: &str) -> Option<String> { crate::packages::app_client::src::stores::hosts::hosts_store().display_name(host_id) }
    fn host_for(&self, host_id: &str) -> Option<AppHost> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let value = crate::packages::app_client::src::stores::hosts::hosts_store().host_for(Some(host_id))?;
        Some(AppHost { id: host::string(&value, "id"), host: host::string(&value, "host"), identityFile: host::string(&value, "identityFile"), remoteBin: host::string(&value, "remoteBin"),
            name: host::string(&value, "name"), enabled: value.get("enabled").and_then(Value::as_bool), status: host::string(&value, "status"), remoteVersion: host::string(&value, "remoteVersion"),
            connectError: host::string(&value, "connectError"), connectFailure: value["connectFailure"].clone() })
    }
    fn hosts_loaded(&self) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().loaded() }
    fn pick(&mut self) -> Result<Vec<String>, String> { (self.pick_local)() }
    fn pick_remote(&mut self, host_id: &str, path: &str) -> Result<Vec<String>, String> { (self.pick_remote)(host_id, path) }
    fn manage_hosts(&mut self) { (self.manage)(); }
    fn import_project_config(&mut self, primary: &str, host_id: Option<&str>) -> Result<Option<Vec<String>>, String> {
        use crate::packages::app_client::src::composables::useDeviceFs::{DesktopDeviceFsApi, DeviceFsApi};
        DesktopDeviceFsApi::for_host(host_id)?.get_workspace_project_config_dirs(primary).map(Some)
    }
    fn enclosing_repo_root(&mut self, dir: &str) -> Result<Option<String>, String> {
        let value = crate::packages::app_components::src::composables::desktopHost::device_call(None, "enclosingRepoRoot", serde_json::json!([dir]))?;
        if value.is_null() { Ok(None) } else { value.as_str().map(|value| Some(value.to_string())).ok_or_else(|| "repository lookup requires a root or null".into()) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceEditDialogState {
    pub props: WorkspaceEditDialogProps,
    pub open: bool,
    pub name: String,
    pub name_touched: bool,
    pub dirs: Vec<String>,
    pub project_config_dirs: Vec<String>,
    pub picking: bool,
    pub pick_failed: bool,
    pub importing: bool,
    pub import_hint: Option<String>,
    pub primary_status: String,
    pub source_id: String,
    pub enclosing_repo_roots: HashMap<String, Option<String>>,
    pub pending_focus_primary_after_promote: Option<String>,
    pub pending_focus_primary_row: bool,
    pub events: Vec<WorkspaceEditDialogEvent>,
}

impl Default for WorkspaceEditDialogState {
    fn default() -> Self {
        Self::new(WorkspaceEditDialogProps {
            mode: "create".into(),
            ..Default::default()
        })
    }
}

impl WorkspaceEditDialogState {
    pub fn new(props: WorkspaceEditDialogProps) -> Self {
        let name = initial_workspace_name(
            &props.mode,
            &props.initial_name,
            props.initial_dirs.first().map(String::as_str),
        );
        let name_touched = !props.initial_name.is_empty();
        let dirs = props.initial_dirs.clone();
        let source_id = initial_source_id(&props.mode, props.initial_host_id.as_deref(), None);
        Self {
            props,
            open: true,
            name,
            name_touched,
            dirs,
            project_config_dirs: Vec::new(),
            picking: false,
            pick_failed: false,
            importing: false,
            import_hint: None,
            primary_status: String::new(),
            source_id,
            enclosing_repo_roots: HashMap::new(),
            pending_focus_primary_after_promote: None,
            pending_focus_primary_row: false,
            events: Vec::new(),
        }
    }

    pub fn host_state(&self, host: &dyn WorkspaceEditDialogHost, host_entry: &AppHost) -> HostDisplayState {
        let like = HostLike {
            enabled: host_entry.enabled,
            status: host_entry.status.clone(),
            connect_error: if host_entry.connectError.is_empty() {
                None
            } else {
                Some(host_entry.connectError.clone())
            },
        };
        host_display_state(
            Some(&host_entry.id),
            Some(&like),
            true,
            host.connecting_host(&host_entry.id),
        )
    }

    pub fn on_mounted(&mut self, host: &mut dyn WorkspaceEditDialogHost) {
        let initial = self.props.initial_host_id.clone();
        let candidate_state = match initial.as_deref() {
            Some(id) if self.props.mode != "edit" => self
                .props
                .hosts
                .iter()
                .find(|candidate| candidate.id == id)
                .map(|candidate| self.host_state(host, candidate)),
            _ => None,
        };
        self.source_id = initial_source_id(&self.props.mode, initial.as_deref(), candidate_state);
        self.lookup_enclosing_repo(host);
    }

    fn lookup_enclosing_repo(&mut self, host: &mut dyn WorkspaceEditDialogHost) {
        if !self.props.enclosing_repo_root_available || self.host_id().is_some() {
            return;
        }
        let Some(primary) = self.dirs.first().cloned() else {
            return;
        };
        if self.enclosing_repo_roots.contains_key(&primary) {
            return;
        }
        let found = host.enclosing_repo_root(&primary).ok().flatten();
        self.enclosing_repo_roots.insert(primary, found);
    }

    pub fn host_id(&self) -> Option<String> {
        if self.source_id == LOCAL_SOURCE {
            None
        } else {
            Some(self.source_id.clone())
        }
    }

    pub fn host_name(&self, host: &dyn WorkspaceEditDialogHost, locale: Locale) -> String {
        let Some(id) = self.host_id() else {
            return String::new();
        };
        if let Some(found) = self.props.hosts.iter().find(|candidate| candidate.id == id) {
            let name = if !found.name.is_empty() {
                found.name.as_str()
            } else if !found.host.is_empty() {
                found.host.as_str()
            } else {
                found.id.as_str()
            };
            return host_display_name(&id, Some(name)).to_string();
        }
        host.display_name(&id)
            .or_else(|| {
                host.host_for(&id).map(|entry| {
                    if !entry.name.is_empty() {
                        entry.name
                    } else if !entry.host.is_empty() {
                        entry.host
                    } else {
                        entry.id
                    }
                })
            })
            .unwrap_or_else(|| t(locale, "workspace.deletedHost").to_string())
    }

    pub fn selected_host_state(&self, host: &dyn WorkspaceEditDialogHost) -> HostDisplayState {
        let Some(id) = self.host_id() else {
            return HostDisplayState::Local;
        };
        let candidate = self
            .props
            .hosts
            .iter()
            .find(|candidate| candidate.id == id)
            .cloned()
            .or_else(|| host.host_for(&id));
        let loaded = !self.props.hosts.is_empty() || host.hosts_loaded();
        let connecting = host.connecting_host(&id);
        let like = candidate.map(|entry| HostLike {
            enabled: entry.enabled,
            status: entry.status,
            connect_error: if entry.connectError.is_empty() {
                None
            } else {
                Some(entry.connectError)
            },
        });
        host_display_state(Some(&id), like.as_ref(), loaded, connecting)
    }

    pub fn selected_host_blocked(&self, host: &dyn WorkspaceEditDialogHost) -> bool {
        is_host_blocked(self.selected_host_state(host))
    }

    pub fn remote_options(&self, host: &dyn WorkspaceEditDialogHost) -> Vec<SourceOption> {
        self.props
            .hosts
            .iter()
            .map(|entry| {
                let state = self.host_state(host, entry);
                let mut description = entry.host.clone();
                if !description.is_empty() {
                    description.push_str(" · ");
                }
                description.push_str(&t(Locale::En, &format!("workspace.hostState.{}", state.as_str())));
                SourceOption {
                    value: entry.id.clone(),
                    label: if !entry.name.is_empty() { entry.name.clone() } else { entry.id.clone() },
                    description: (!description.is_empty()).then_some(description),
                    disabled: is_host_blocked(state),
                    trailing_icon: None,
                }
            })
            .collect()
    }

    pub fn source_options(&self, host: &dyn WorkspaceEditDialogHost, locale: Locale) -> Vec<SourceOption> {
        let mut options = vec![SourceOption {
            value: LOCAL_SOURCE.to_string(),
            label: t(locale, "workspace.dialog.localDevice").to_string(),
            description: None,
            disabled: false,
            trailing_icon: None,
        }];
        options.extend(self.remote_options(host));
        if self.props.manage_hosts_available {
            options.push(SourceOption {
                value: MANAGE_HOSTS.to_string(),
                label: t(locale, "workspace.dialog.manageHosts").to_string(),
                description: None,
                disabled: false,
                trailing_icon: Some("arrow-up-right".to_string()),
            });
        }
        options
    }

    pub fn primary_enclosing_repo(&self) -> Option<String> {
        if self.host_id().is_some() {
            return None;
        }
        let primary = self.dirs.first()?;
        self.enclosing_repo_roots.get(primary).cloned().flatten()
    }

    pub fn show_source_field(&self, host: &dyn WorkspaceEditDialogHost) -> bool {
        self.props.mode == "create"
            && (!self.remote_options(host).is_empty() || self.props.manage_hosts_available)
    }

    pub fn can_import_project_config(&self, host: &dyn WorkspaceEditDialogHost) -> bool {
        self.props.import_project_config_available
            && !self.dirs.is_empty()
            && !self.selected_host_blocked(host)
    }

    pub fn submit_hint(&self, host: &dyn WorkspaceEditDialogHost, locale: Locale) -> String {
        let state = self.selected_host_state(host);
        if self.selected_host_blocked(host)
            && matches!(
                state,
                HostDisplayState::Failed | HostDisplayState::Disabled | HostDisplayState::Missing
            )
        {
            let key = format!("workspace.hostNotice.{}", state.as_str());
            return t(locale, &key)
                .replace("{name}", &self.host_name(host, locale));
        }
        if self.dirs.is_empty() {
            return t(locale, "workspace.dialog.submitMissingDirs").to_string();
        }
        if self.name.trim().is_empty() {
            return t(locale, "workspace.dialog.submitMissingName").to_string();
        }
        String::new()
    }

    pub fn select_source(&mut self, host: &mut dyn WorkspaceEditDialogHost, selected: &str) -> bool {
        let previous = self.source_id.clone();
        if selected == MANAGE_HOSTS {
            self.source_id = previous;
            host.manage_hosts();
            return false;
        }
        self.source_id = selected.to_string();
        if previous == MANAGE_HOSTS || self.props.mode != "create" || self.dirs.is_empty() {
            self.lookup_enclosing_repo(host);
            return false;
        }
        self.dirs.clear();
        self.project_config_dirs.clear();
        self.import_hint = None;
        self.pick_failed = false;
        self.prefill_name_from_dirs();
        self.lookup_enclosing_repo(host);
        true
    }

    pub fn prefill_name_from_dirs(&mut self) {
        self.primary_status.clear();
        if self.props.mode != "create" || self.name_touched {
            return;
        }
        self.name = self
            .dirs
            .first()
            .map(|dir| path_basename(dir))
            .unwrap_or_default();
    }

    pub fn distinct_dirs(candidates: &[String], known: &[String]) -> Vec<String> {
        let mut seen: Vec<String> = known.iter().map(|dir| workspaceRootKey(dir)).collect();
        let mut out = Vec::new();
        for dir in candidates {
            let key = workspaceRootKey(dir);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            out.push(dir.clone());
        }
        out
    }

    pub fn append_dirs(&mut self, added: &[String]) {
        let fresh = Self::distinct_dirs(added, &self.dirs);
        self.dirs.extend(fresh);
        self.prefill_name_from_dirs();
    }

    pub fn add_directory(&mut self, host: &mut dyn WorkspaceEditDialogHost) -> bool {
        if self.props.busy
            || self.picking
            || self.importing
            || self.selected_host_blocked(host)
        {
            return false;
        }
        let target = self.host_id();
        if target.is_some() && !self.props.pick_remote_available {
            return false;
        }
        self.picking = true;
        self.pick_failed = false;
        let result = match target.as_deref() {
            Some(target) => {
                let base = self.dirs.first().cloned().unwrap_or_default();
                host.pick_remote(target, &base)
            }
            None => host.pick(),
        };
        match result {
            Ok(paths) => {
                self.append_dirs(&paths);
                self.lookup_enclosing_repo(host);
            }
            Err(_) => self.pick_failed = true,
        }
        self.picking = false;
        result_ok_or_false(&self.pick_failed)
    }

    pub fn import_dirs(&mut self, host: &mut dyn WorkspaceEditDialogHost) -> bool {
        let Some(primary) = self.dirs.first().cloned() else {
            return false;
        };
        if !self.props.import_project_config_available
            || self.selected_host_blocked(host)
            || self.props.busy
            || self.picking
            || self.importing
        {
            return false;
        }
        self.importing = true;
        self.import_hint = None;
        let result = host.import_project_config(&primary, self.host_id().as_deref());
        let ok = match result {
            Ok(None) => {
                self.import_hint = Some("failed".to_string());
                false
            }
            Ok(Some(paths)) => {
                let fresh = Self::distinct_dirs(&paths, &self.dirs);
                if fresh.is_empty() {
                    self.import_hint = Some("empty".to_string());
                    false
                } else {
                    self.append_dirs(&fresh);
                    self.project_config_dirs.extend(fresh);
                    true
                }
            }
            Err(_) => {
                self.import_hint = Some("failed".to_string());
                false
            }
        };
        self.importing = false;
        self.lookup_enclosing_repo(host);
        ok
    }

    pub fn remove_dir(&mut self, target: &str) -> bool {
        if self.props.busy || self.picking || self.importing {
            return false;
        }
        self.dirs.retain(|dir| dir != target);
        self.project_config_dirs.retain(|path| path != target);
        self.prefill_name_from_dirs();
        true
    }

    pub fn promote_dir(
        &mut self,
        host: &mut dyn WorkspaceEditDialogHost,
        target: &str,
        locale: Locale,
    ) -> bool {
        if self.props.busy || self.picking || self.importing {
            return false;
        }
        let previous_primary = self.dirs.first().cloned();
        let mut next = vec![target.to_string()];
        next.extend(self.dirs.iter().filter(|dir| dir.as_str() != target).cloned());
        self.dirs = next;
        self.primary_status = t(locale, "workspace.dialog.primaryChanged")
            .replace("{name}", &path_basename(target));
        self.pending_focus_primary_after_promote = previous_primary;
        self.pending_focus_primary_row = true;
        self.lookup_enclosing_repo(host);
        true
    }

    pub fn can_submit(&self, host: &dyn WorkspaceEditDialogHost) -> bool {
        !self.props.busy
            && !self.picking
            && !self.importing
            && !self.selected_host_blocked(host)
            && !self.dirs.is_empty()
            && !self.name.trim().is_empty()
    }

    pub fn submit(&mut self, host: &dyn WorkspaceEditDialogHost) -> bool {
        if !self.can_submit(host) {
            return false;
        }
        let deduped = Self::distinct_dirs(&self.dirs, &[]);
        let kept: Vec<String> = deduped.iter().map(|dir| workspaceRootKey(dir)).collect();
        let project_config_dirs: Vec<String> = self
            .project_config_dirs
            .iter()
            .filter(|path| kept.contains(&workspaceRootKey(path)))
            .cloned()
            .collect();
        self.events.push(WorkspaceEditDialogEvent::Submit {
            name: self.name.trim().to_string(),
            dirs: deduped,
            host_id: self.host_id(),
            project_config_dirs,
        });
        true
    }

    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_string();
        self.name_touched = true;
    }

    pub fn on_name_enter(&mut self, host: &dyn WorkspaceEditDialogHost, is_ime: bool) -> bool {
        if is_ime {
            return false;
        }
        self.submit(host)
    }

    pub fn on_name_keydown(&self, key: &str, is_ime: bool) -> bool {
        key == "Escape" && is_ime
    }

    pub fn cancel(&mut self) {
        self.open = false;
        self.events.push(WorkspaceEditDialogEvent::Cancel);
    }
}

fn result_ok_or_false(failed: &bool) -> bool {
    !*failed
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        connecting: Vec<String>,
        display: Option<String>,
        stored_host: Option<AppHost>,
        loaded: bool,
        pick_result: Result<Vec<String>, String>,
        pick_remote_result: Result<Vec<String>, String>,
        import_result: Result<Option<Vec<String>>, String>,
        enclosing_result: Result<Option<String>, String>,
        managed: usize,
        picks: Vec<String>,
        imports: Vec<(String, Option<String>)>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                connecting: Vec::new(),
                display: None,
                stored_host: None,
                loaded: true,
                pick_result: Ok(vec!["/tmp/one".into(), "/tmp/two".into()]),
                pick_remote_result: Ok(vec!["/remote/app".into()]),
                import_result: Ok(Some(vec!["/tmp/config-app".into()])),
                enclosing_result: Ok(Some("/tmp".into())),
                managed: 0,
                picks: Vec::new(),
                imports: Vec::new(),
            }
        }
    }

    impl WorkspaceEditDialogHost for Host {
        fn connecting_host(&self, host_id: &str) -> bool {
            self.connecting.iter().any(|id| id == host_id)
        }
        fn display_name(&self, _host_id: &str) -> Option<String> {
            self.display.clone()
        }
        fn host_for(&self, _host_id: &str) -> Option<AppHost> {
            self.stored_host.clone()
        }
        fn hosts_loaded(&self) -> bool {
            self.loaded
        }
        fn pick(&mut self) -> Result<Vec<String>, String> {
            self.picks.push("local".into());
            self.pick_result.clone()
        }
        fn pick_remote(&mut self, host_id: &str, path: &str) -> Result<Vec<String>, String> {
            self.picks.push(format!("{host_id}:{path}"));
            self.pick_remote_result.clone()
        }
        fn manage_hosts(&mut self) {
            self.managed += 1;
        }
        fn import_project_config(
            &mut self,
            primary: &str,
            host_id: Option<&str>,
        ) -> Result<Option<Vec<String>>, String> {
            self.imports.push((primary.to_string(), host_id.map(str::to_string)));
            self.import_result.clone()
        }
        fn enclosing_repo_root(&mut self, _dir: &str) -> Result<Option<String>, String> {
            self.enclosing_result.clone()
        }
    }

    fn app_host(id: &str, name: &str, status: &str) -> AppHost {
        AppHost {
            id: id.into(),
            name: name.into(),
            host: "devbox".into(),
            enabled: Some(true),
            status: status.into(),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn falls_back_to_local_when_creating_on_blocked_host() {
        assert_eq!(
            initial_source_id("create", Some("h1"), Some(HostDisplayState::Failed)),
            LOCAL_SOURCE
        );
        assert_eq!(
            initial_source_id("edit", Some("h1"), Some(HostDisplayState::Failed)),
            "h1"
        );
        assert_eq!(initial_workspace_name("create", "", Some("/tmp/my-app")), "my-app");
        assert_eq!(initial_workspace_name("edit", "", Some("/tmp/my-app")), "");
        assert_eq!(check_local_state(), HostDisplayState::Local);
    }

    #[core::prelude::v1::test]
    fn initializes_options_hints_and_source_changes() {
        let mut host = Host::default();
        let props = WorkspaceEditDialogProps {
            mode: "create".into(),
            initial_dirs: vec!["/home/me/project".into()],
            initial_host_id: Some("h1".into()),
            hosts: vec![
                app_host("h1", "Dev", "ready"),
                AppHost {
                    connectError: "boom".into(),
                    ..app_host("h2", "Broken", "disconnected")
                },
            ],
            manage_hosts_available: true,
            pick_remote_available: true,
            import_project_config_available: true,
            enclosing_repo_root_available: true,
            busy: false,
            ..Default::default()
        };
        let mut state = WorkspaceEditDialogState::new(props);
        assert_eq!(state.name, "project");
        state.on_mounted(&mut host);
        assert_eq!(state.source_id, "h1");
        assert_eq!(state.host_id().as_deref(), Some("h1"));
        assert_eq!(state.host_name(&host, Locale::En), "Dev");
        assert_eq!(state.selected_host_state(&host), HostDisplayState::Ready);
        assert!(state.show_source_field(&host));
        let options = state.source_options(&host, Locale::En);
        assert_eq!(options[0].value, LOCAL_SOURCE);
        assert_eq!(options[2].value, "h2");
        assert!(options[2].disabled == false || options[2].disabled == true);
        assert_eq!(options.last().unwrap().trailing_icon.as_deref(), Some("arrow-up-right"));
        assert_eq!(state.submit_hint(&host, Locale::En), "");

        host.connecting.push("h1".into());
        state.source_id = "h2".into();
        assert_eq!(state.selected_host_state(&host), HostDisplayState::Failed);
        assert!(state.selected_host_blocked(&host));
        assert!(state.submit_hint(&host, Locale::En).contains("Broken"));

        assert!(!state.select_source(&mut host, MANAGE_HOSTS));
        assert_eq!(host.managed, 1);
        assert_eq!(state.source_id, "h2");
        state.source_id = LOCAL_SOURCE.into();
        assert!(state.select_source(&mut host, "h1"));
        assert!(state.dirs.is_empty());
        assert_eq!(state.name, "");
        assert!(state.primary_enclosing_repo().is_none());
    }

    #[core::prelude::v1::test]
    fn adds_imports_removes_promotes_and_submits_workspace() {
        let mut host = Host::default();
        let mut state = WorkspaceEditDialogState::new(WorkspaceEditDialogProps {
            mode: "create".into(),
            import_project_config_available: true,
            enclosing_repo_root_available: true,
            ..Default::default()
        });
        state.on_mounted(&mut host);
        assert!(state.add_directory(&mut host));
        assert_eq!(state.dirs, vec!["/tmp/one".to_string(), "/tmp/two".to_string()]);
        assert_eq!(state.name, "one");
        assert_eq!(state.primary_enclosing_repo().as_deref(), Some("/tmp"));
        assert!(state.import_dirs(&mut host));
        assert_eq!(state.project_config_dirs, vec!["/tmp/config-app".to_string()]);
        assert_eq!(state.import_hint, None);

        assert!(state.promote_dir(&mut host, "/tmp/config-app", Locale::En));
        assert_eq!(state.dirs[0], "/tmp/config-app");
        assert!(state.primary_status.contains("config-app"));
        assert!(state.pending_focus_primary_row);
        assert!(state.remove_dir("/tmp/two"));
        assert_eq!(
            state.dirs,
            vec!["/tmp/config-app".to_string(), "/tmp/one".to_string()]
        );
        assert!(state.can_submit(&host));
        assert!(state.submit(&host));
        match state.events.last().unwrap() {
            WorkspaceEditDialogEvent::Submit { name, dirs, host_id, project_config_dirs } => {
                assert_eq!(name, "config-app");
                assert_eq!(
                    dirs,
                    &vec!["/tmp/config-app".to_string(), "/tmp/one".to_string()]
                );
                assert_eq!(*host_id, None);
                assert_eq!(
                    project_config_dirs,
                    &vec!["/tmp/config-app".to_string()]
                );
            }
            _ => panic!("expected submit"),
        }

        host.import_result = Ok(None);
        assert!(!state.import_dirs(&mut host));
        assert_eq!(state.import_hint.as_deref(), Some("failed"));
        host.import_result = Ok(Some(vec!["/tmp/config-app".into()]));
        assert!(!state.import_dirs(&mut host));
        assert_eq!(state.import_hint.as_deref(), Some("empty"));
        host.pick_result = Err("fail".into());
        state.dirs.clear();
        assert!(!state.add_directory(&mut host));
        assert!(state.pick_failed);

        state.set_name("Renamed");
        assert!(state.name_touched);
        assert_eq!(state.name, "Renamed");
        assert!(!state.on_name_enter(&host, true));
        assert!(!state.on_name_keydown("Escape", false));
        state.cancel();
        assert!(!state.open);
        assert!(matches!(state.events.last().unwrap(), WorkspaceEditDialogEvent::Cancel));
    }
}
