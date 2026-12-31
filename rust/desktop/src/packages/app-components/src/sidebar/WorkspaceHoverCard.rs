//! Port of `packages/app-components/src/sidebar/WorkspaceHoverCard.vue` (134 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::workspace_folders::{workspaceFolders, WorkspaceFolder};
use crate::packages::app_core::src::lib::native_path::native_path;
use crate::packages::app_components::src::composables::useHostFailureText::{
    host_failure_label, Translator as HostFailureTranslator,
};
use crate::packages::app_core::src::client::types::WorkspaceView;
use crate::packages::app_core::src::lib::host_display::{host_display_state, HostDisplayState, HostLike};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/WorkspaceHoverCard.vue";
pub const TS_LINES: usize = 134;

pub const TS_FUNCTIONS: &[&str] = &["directories", "isRemote", "displayHostName", "displayPath"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub workspace_root: String,
    pub additional_dirs: Vec<String>,
    pub host_id: Option<String>,
    pub canOpen: bool,
}

pub fn directories(root: &str, additional_dirs: &[String]) -> Vec<WorkspaceFolder> {
    workspaceFolders(root, Some(additional_dirs))
}

pub fn is_remote(host_id: Option<&str>) -> bool {
    host_id.is_some_and(|id| !id.is_empty())
}

pub fn display_host_name<'a>(host_id: Option<&'a str>, host_state: &str, name: &'a str) -> &'a str {
    if host_id.is_none() || host_state == "missing" {
        ""
    } else {
        name
    }
}

pub fn display_path(path: &str) -> String {
    native_path(path)
}

pub fn workspace_hover_card_el(
    name: &str,
    root: &str,
    additional_dirs: &[String],
    host_name: &str,
    th: Theme,
) -> Div {
    let dirs = directories(root, additional_dirs);
    let mut card = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(name.to_string()));
    if !host_name.is_empty() {
        card = card.child(div().text_size(px(11.)).text_color(th.accent).child(host_name.to_string()));
    }
    for d in dirs {
        card = card.child(div().text_size(px(11.)).text_color(th.muted).truncate().child(display_path(&d.path)));
    }
    card
}


struct HostFailureText {
    locale: Locale,
}

impl HostFailureTranslator for HostFailureText {
    fn t(&self, key: &str, params: Option<&std::collections::HashMap<String, String>>) -> String {
        let mut text = t(self.locale, key).to_string();
        if let Some(params) = params {
            for (name, value) in params {
                text = text.replace(&format!("{{{name}}}"), value);
            }
        }
        text
    }
}

pub trait WorkspaceHoverCardHost {
    fn host_for(&self, host_id: Option<&str>) -> Option<HostLike>;
    fn host_display_name(&self, host_id: Option<&str>) -> String;
    fn hosts_loaded(&self) -> bool;
    fn connection_failure(&self, host_id: Option<&str>) -> Option<(String, Option<String>)>;
}

#[derive(Default)]
pub struct DesktopWorkspaceHoverCardHost;

impl WorkspaceHoverCardHost for DesktopWorkspaceHoverCardHost {
    fn host_for(&self, host_id: Option<&str>) -> Option<HostLike> {
        let value = crate::packages::app_client::src::stores::hosts::hosts_store().host_for(host_id)?;
        Some(HostLike { enabled: value.get("enabled").and_then(Value::as_bool), status: value.get("status").and_then(Value::as_str).unwrap_or_default().into(),
            connect_error: value.get("connectError").and_then(Value::as_str).filter(|error| !error.is_empty()).map(str::to_string) })
    }
    fn host_display_name(&self, host_id: Option<&str>) -> String {
        host_id.and_then(|id| crate::packages::app_client::src::stores::hosts::hosts_store().display_name(id)).unwrap_or_default()
    }
    fn hosts_loaded(&self) -> bool { crate::packages::app_client::src::stores::hosts::hosts_store().loaded() }
    fn connection_failure(&self, host_id: Option<&str>) -> Option<(String, Option<String>)> {
        let value = crate::packages::app_client::src::stores::hosts::hosts_store().host_for(host_id)?;
        let failure = value.get("connectFailure").and_then(Value::as_str).filter(|failure| !failure.is_empty())?.to_string();
        let version = value.get("remoteVersion").and_then(Value::as_str).filter(|version| !version.is_empty()).map(str::to_string);
        Some((failure, version))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceHoverCardEvent {
    OpenDirectory(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceHoverCardState {
    pub workspace: WorkspaceView,
    pub can_open: bool,
    pub locale: Locale,
    pub events: Vec<WorkspaceHoverCardEvent>,
}

impl WorkspaceHoverCardState {
    pub fn new(workspace: WorkspaceView, can_open: bool, locale: Locale) -> Self {
        Self { workspace, can_open, locale, events: Vec::new() }
    }

    pub fn sync_props(&mut self, workspace: WorkspaceView, can_open: bool) {
        self.workspace = workspace;
        self.can_open = can_open;
    }

    pub fn directories(&self) -> Vec<WorkspaceFolder> {
        workspaceFolders(&self.workspace.root, Some(&self.workspace.additionalDirs))
    }

    pub fn is_remote(&self) -> bool {
        !self.workspace.hostId.is_empty()
    }

    fn host_state(&self, host: &dyn WorkspaceHoverCardHost) -> HostDisplayState {
        let host_id = self.workspace.host_id();
        let host_like = host.host_for(host_id);
        host_display_state(host_id, host_like.as_ref(), host.hosts_loaded(), false)
    }

    pub fn host_state_name(&self, host: &dyn WorkspaceHoverCardHost) -> &'static str {
        self.host_state(host).as_str()
    }

    pub fn host_name(&self, host: &dyn WorkspaceHoverCardHost) -> String {
        if self.workspace.hostId.is_empty() || self.host_state(host) == HostDisplayState::Missing {
            return String::new();
        }
        host.host_display_name(self.workspace.host_id())
    }

    pub fn host_failure(&self, host: &dyn WorkspaceHoverCardHost) -> String {
        if self.host_state(host) != HostDisplayState::Failed {
            return String::new();
        }
        if let Some((failure, version)) = host.connection_failure(self.workspace.host_id()) {
            let translator = HostFailureText { locale: self.locale };
            let label = host_failure_label(&translator, Some(&failure), version.as_deref());
            if !label.is_empty() { return label; }
        }
        host.host_for(self.workspace.host_id()).and_then(|entry| entry.connect_error).map(|error| error.lines().next().unwrap_or_default().to_string()).unwrap_or_default()
    }

    pub fn open_directory(&mut self, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        self.events
            .push(WorkspaceHoverCardEvent::OpenDirectory(path.to_string()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_workspace_directories_and_remote_host_name() {
        let dirs = directories("/repo", &["/extra".into()]);
        assert_eq!(dirs.len(), 2);
        assert!(is_remote(Some("h1")));
        assert!(!is_remote(None));
        assert_eq!(display_host_name(Some("h1"), "missing", "Box"), "");
        assert_eq!(display_host_name(Some("h1"), "connected", "Box"), "Box");
    }
}
