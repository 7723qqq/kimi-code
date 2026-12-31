//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoPanel.vue` (175 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoPanel.vue";
pub const TS_LINES: usize = 175;
pub const FOLDER_LOADING_DELAY_MS: u64 = 150;

pub const TS_FUNCTIONS: &[&str] = &[
    "shouldShowFoldersImmediately",
    "shouldDelayFoldersLoading",
    "folderSignature",
    "shouldRefreshContext",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub sessionId: String,
    pub mode: String,
    pub ctxUsed: Option<f64>,
    pub ctxMax: Option<f64>,
    pub modelId: Option<String>,
    pub running: bool,
    pub hasMessages: bool,
    pub compactPhase: String,
    pub tabs: Vec<Value>,
    pub available: Vec<Value>,
}

pub fn should_show_folders_immediately(statuses: &[&str]) -> bool {
    statuses.iter().any(|s| *s == "ready" || *s == "error")
}

pub fn session_info_panel_el(sections: Vec<AnyElement>, th: Theme) -> Div {
    let mut panel = div()
        .rounded(px(16.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.));
    for sec in sections {
        panel = panel.child(sec);
    }
    panel
}

pub fn should_delay_folders_loading(statuses: &[&str]) -> bool {
    !should_show_folders_immediately(statuses) && statuses.iter().any(|s| *s == "loading")
}

pub fn folder_signature(folders: &[(&str, bool)]) -> String {
    let entries: Vec<Value> = folders.iter().map(|(path, primary)| json!([path, primary])).collect();
    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into())
}

pub fn should_refresh_context(
    session_id: &str,
    context_inspector_enabled: bool,
    prev_used: Option<f64>,
    used: Option<f64>,
    prev_max: Option<f64>,
    max: Option<f64>,
    prev_model: Option<&str>,
    model: Option<&str>,
    prev_running: bool,
    running: bool,
    prev_phase: &str,
    phase: &str,
) -> bool {
    if session_id.is_empty() || !context_inspector_enabled {
        return false;
    }
    let context_changed = used != prev_used || max != prev_max || model != prev_model;
    let settled = (prev_running && !running) || (prev_phase == "compacting" && phase != "compacting");
    context_changed || settled
}

pub fn can_compact_session(session_id: &str, has_messages: bool) -> bool {
    !session_id.is_empty() && has_messages
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionInfoPanelEvent {
    OpenPr(String),
    OpenDiff(String),
    ActivateTab(String),
    OpenLauncher(String),
    ShowTabs,
    Compact,
    Observe(String),
    Unobserve(String),
    ObserveContext(String),
    UnobserveContext(String),
    RefreshContext(String),
}

#[derive(Clone, Debug)]
pub struct SessionInfoPanelState {
    pub props: Props,
    pub context_inspector_enabled: bool,
    pub show_folders: bool,
    pub folder_loading_deadline: Option<f64>,
    pub folder_signature: String,
    pub observed_session: Option<String>,
    pub observed_context_session: Option<String>,
    pub events: Vec<SessionInfoPanelEvent>,
}

impl Default for SessionInfoPanelState {
    fn default() -> Self {
        Self {
            props: Props {
                hasMessages: true,
                compactPhase: "idle".into(),
                ..Props::default()
            },
            context_inspector_enabled: false,
            show_folders: false,
            folder_loading_deadline: None,
            folder_signature: "[]".into(),
            observed_session: None,
            observed_context_session: None,
            events: Vec::new(),
        }
    }
}

impl SessionInfoPanelState {
    pub fn sync_rows(&mut self, statuses: &[&str], now_ms: f64) -> bool {
        self.folder_loading_deadline = None;
        if should_show_folders_immediately(statuses) {
            self.show_folders = true;
        } else if should_delay_folders_loading(statuses) {
            self.folder_loading_deadline = Some(now_ms + FOLDER_LOADING_DELAY_MS as f64);
        } else {
            self.show_folders = false;
        }
        self.show_folders
    }

    pub fn tick_folders(&mut self, now_ms: f64) -> bool {
        if self
            .folder_loading_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.show_folders = true;
            self.folder_loading_deadline = None;
            return true;
        }
        false
    }

    pub fn sync_folders(&mut self, session_id: &str, folders: &[(&str, bool)]) {
        let signature = folder_signature(folders);
        let changed = self.folder_signature != signature || self.observed_session.as_deref() != Some(session_id);
        if !changed {
            return;
        }
        if let Some(prev) = self.observed_session.take() {
            self.events.push(SessionInfoPanelEvent::Unobserve(prev));
        }
        self.folder_signature = signature;
        self.observed_session = Some(session_id.to_string());
        self.events
            .push(SessionInfoPanelEvent::Observe(session_id.to_string()));
    }

    pub fn sync_context_observer(&mut self, session_id: &str, enabled: bool) {
        if let Some(prev) = self.observed_context_session.take() {
            self.events
                .push(SessionInfoPanelEvent::UnobserveContext(prev));
        }
        if session_id.is_empty() || !enabled {
            return;
        }
        self.observed_context_session = Some(session_id.to_string());
        self.events
            .push(SessionInfoPanelEvent::ObserveContext(session_id.to_string()));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_context_props(
        &mut self,
        enabled: bool,
        prev_used: Option<f64>,
        used: Option<f64>,
        prev_max: Option<f64>,
        max: Option<f64>,
        prev_model: Option<&str>,
        model: Option<&str>,
        prev_running: bool,
        running: bool,
        prev_phase: &str,
        phase: &str,
    ) -> bool {
        let refresh = should_refresh_context(
            &self.props.sessionId,
            enabled,
            prev_used,
            used,
            prev_max,
            max,
            prev_model,
            model,
            prev_running,
            running,
            prev_phase,
            phase,
        );
        if refresh {
            self.events
                .push(SessionInfoPanelEvent::RefreshContext(self.props.sessionId.clone()));
        }
        refresh
    }

    pub fn can_compact(&self) -> bool {
        can_compact_session(&self.props.sessionId, self.props.hasMessages)
    }

    pub fn compact(&mut self) -> bool {
        if !self.can_compact() {
            return false;
        }
        self.events.push(SessionInfoPanelEvent::Compact);
        true
    }

    pub fn open_pr(&mut self, url: &str) {
        self.events.push(SessionInfoPanelEvent::OpenPr(url.to_string()));
    }

    pub fn open_diff(&mut self, root: &str) {
        self.events
            .push(SessionInfoPanelEvent::OpenDiff(root.to_string()));
    }

    pub fn activate_tab(&mut self, id: &str) {
        self.events
            .push(SessionInfoPanelEvent::ActivateTab(id.to_string()));
    }

    pub fn open_launcher(&mut self, kind: &str) {
        self.events
            .push(SessionInfoPanelEvent::OpenLauncher(kind.to_string()));
    }

    pub fn show_tabs(&mut self) {
        self.events.push(SessionInfoPanelEvent::ShowTabs);
    }

    pub fn on_scope_dispose(&mut self) {
        self.folder_loading_deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_folder_loading_and_context_refresh_rules() {
        assert!(should_show_folders_immediately(&["loading", "ready"]));
        assert!(should_show_folders_immediately(&["error"]));
        assert!(!should_show_folders_immediately(&["loading"]));
        assert!(should_delay_folders_loading(&["loading"]));
        assert!(!should_delay_folders_loading(&["non-git"]));
        assert_eq!(folder_signature(&[("/a", true), ("/b", false)]), r#"[["/a",true],["/b",false]]"#);
        assert!(should_refresh_context("s1", true, Some(10.0), Some(20.0), None, None, None, None, false, false, "idle", "idle"));
        assert!(should_refresh_context("s1", true, Some(10.0), Some(10.0), None, None, None, None, true, false, "idle", "idle"));
        assert!(should_refresh_context("s1", true, Some(10.0), Some(10.0), None, None, None, None, false, false, "compacting", "idle"));
        assert!(!should_refresh_context("s1", false, Some(10.0), Some(20.0), None, None, None, None, true, false, "compacting", "idle"));
        assert!(!should_refresh_context("", true, Some(10.0), Some(20.0), None, None, None, None, true, false, "compacting", "idle"));
        assert!(can_compact_session("s1", true));
        assert!(!can_compact_session("", true));
    }
}
