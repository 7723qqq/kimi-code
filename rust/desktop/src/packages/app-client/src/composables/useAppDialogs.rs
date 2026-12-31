//! Port of `packages/app-client/src/composables/useAppDialogs.ts`.
//!
//! The TS composable manages Vue refs for every app dialog. Rust keeps the
//! pure decisions: overlay visibility, the sequence-guarded reopen logic, the
//! mobile settings tab whitelist, and the post-creation prompt outcome.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useAppDialogs.ts";
pub const TS_LINES: usize = 321;

pub const TS_FUNCTIONS: &[&str] = &["openAgentSettings", "openHostSettings", "useAppDialogs"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PendingWorkspaceSubmit", "type"),
    ("AppDialogsDeps", "type"),
    ("SettingsHighlightKey", "type"),
    ("openAgentSettings", "function"),
    ("openHostSettings", "function"),
    ("useAppDialogs", "function"),
];

pub const SETTINGS_TABS: &[&str] = &[
    "general", "providers", "archived", "agent", "mcp", "plugins", "hosts", "remoteControl",
    "browser", "worktrees", "account", "lab", "superagent", "advanced", "shortcuts",
];

pub const MOBILE_SETTINGS_TABS: &[&str] = &["providers", "plugins", "mcp"];

/// The dialog flags `anyOverlayOpen` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayFlags {
    pub open_dialog_count: u32,
    pub show_login: bool,
    pub show_add_workspace: bool,
    pub show_status_panel: bool,
    pub show_settings: bool,
    pub show_onboarding: bool,
    pub show_mobile_switcher: bool,
    pub show_mobile_settings: bool,
}

/// TS `anyOverlayOpen`.
pub fn any_overlay_open(flags: &OverlayFlags) -> bool {
    flags.open_dialog_count > 0
        || flags.show_login
        || flags.show_add_workspace
        || flags.show_status_panel
        || flags.show_settings
        || flags.show_onboarding
        || flags.show_mobile_switcher
        || flags.show_mobile_settings
}

/// Monotonic sequence guarding a deferred reopen: a newer request wins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialogOpenSequence {
    current: u64,
}

impl DialogOpenSequence {
    pub fn next(&mut self) -> u64 {
        self.current += 1;
        self.current
    }

    pub fn is_current(&self, seq: u64) -> bool {
        seq == self.current
    }
}

/// What `openAgentSettings` does when the target dialog is already open:
/// close now, then reopen on the next tick if still current.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReopenPlan {
    /// Not open: set the tab/highlight and open directly.
    OpenDirectly,
    /// Already open: close and schedule a guarded reopen.
    ReopenOnNextTick,
    /// The guard dropped the deferred reopen.
    ReopenDropped,
}

pub fn reopen_plan(already_open: bool, seq_current: bool) -> ReopenPlan {
    if !already_open {
        ReopenPlan::OpenDirectly
    } else if seq_current {
        ReopenPlan::ReopenOnNextTick
    } else {
        ReopenPlan::ReopenDropped
    }
}

/// The mobile initial tab for a settings section (undefined when not listed).
pub fn mobile_initial_tab(tab: &str) -> Option<&'static str> {
    MOBILE_SETTINGS_TABS.iter().copied().find(|candidate| *candidate == tab)
}

/// `showServerAuth`: required auth unless the client bypasses it.
pub fn show_server_auth(dangerous_bypass_auth: bool, auth_required: bool) -> bool {
    !dangerous_bypass_auth && auth_required
}

/// Onboarding decision once preferences are synced (`onboarded === false`).
pub fn onboarding_visible(synced: bool, onboarded: Option<bool>, decided: bool) -> Option<bool> {
    if !synced || decided {
        return None;
    }
    Some(onboarded == Some(false))
}

/// Result of the post-creation send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceCreationOutcome {
    /// No pending prompt, or no workspace: nothing more to do.
    Done,
    /// Trust or session state changed under us: restore the composer.
    RestoreComposer,
    /// The prompt was sent; restore only on rejection or a null non-concurrent session.
    Sent { restore: bool },
}

/// TS `completeWorkspaceCreation` after `ensureWorkspaceTrust` resolves.
pub fn workspace_creation_outcome(
    has_pending: bool,
    workspace_id: Option<&str>,
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    active_workspace_trust: Option<bool>,
    prompt_rejected: bool,
    started_session_id: Option<&str>,
    concurrent: bool,
) -> WorkspaceCreationOutcome {
    if !has_pending || workspace_id.is_none() {
        return WorkspaceCreationOutcome::Done;
    }
    let ws_id = workspace_id.unwrap();
    if active_session_id.is_some() || active_workspace_id != Some(ws_id) || active_workspace_trust != Some(true) {
        return WorkspaceCreationOutcome::RestoreComposer;
    }
    WorkspaceCreationOutcome::Sent {
        restore: prompt_rejected || (started_session_id.is_none() && !concurrent),
    }
}

/// `addWorkspace`: only continue the pending submit when the workspace was added.
pub fn proceed_after_workspace_added(added: bool) -> bool {
    added
}

pub trait AppDialogsHost {
    fn is_mobile(&self) -> bool;
    fn active_workspace_id(&self) -> Option<String>;
    fn active_session_id(&self) -> Option<String>;
    fn active_workspace_trust(&self) -> Option<bool>;
    fn has_quick_model_menu(&self) -> bool;
    fn open_quick_model_menu(&mut self, target_sid: Option<&str>);
    fn refresh_all_providers(&mut self);
    fn set_onboarded(&mut self, onboarded: bool);
    fn request_host_focus(&mut self, host_id: Option<&str>, add_if_empty: bool);
    fn add_workspace_by_path(&mut self, root: &str) -> bool;
    fn ensure_workspace_trust(&mut self, ws_id: &str);
    fn on_workspace_added(&mut self);
    fn restore_pending_composer(&mut self, prompt: &str, session_id: Option<&str>);
    fn before_pending_prompt_send(&mut self, prompt: &str);
    fn start_session_and_send_prompt(&mut self, ws_id: &str, prompt: &str) -> (Option<String>, bool, bool);
    fn check_auth(&mut self);
    fn load(&mut self);
    fn resolve_upgrade_region(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAppDialogsHost {
    pub mobile: bool,
    pub active_workspace: Option<String>,
    pub active_session: Option<String>,
    pub trust: Option<bool>,
    pub onboarded: bool,
}

impl AppDialogsHost for DesktopAppDialogsHost {
    fn is_mobile(&self) -> bool { self.mobile }
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone() }
    fn active_session_id(&self) -> Option<String> { self.active_session.clone() }
    fn active_workspace_trust(&self) -> Option<bool> { self.trust }
    fn has_quick_model_menu(&self) -> bool { false }
    fn open_quick_model_menu(&mut self, _target_sid: Option<&str>) {}
    fn refresh_all_providers(&mut self) {}
    fn set_onboarded(&mut self, onboarded: bool) {
        self.onboarded = onboarded;
        if onboarded {
            let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
            crate::apps::desktop::src::main::app::ui_state::mark_onboarded(&path);
        }
    }
    fn request_host_focus(&mut self, _host_id: Option<&str>, _add_if_empty: bool) {}
    fn add_workspace_by_path(&mut self, _root: &str) -> bool { false }
    fn ensure_workspace_trust(&mut self, _ws_id: &str) {}
    fn on_workspace_added(&mut self) {}
    fn restore_pending_composer(&mut self, _prompt: &str, _session_id: Option<&str>) {}
    fn before_pending_prompt_send(&mut self, _prompt: &str) {}
    fn start_session_and_send_prompt(&mut self, _ws_id: &str, _prompt: &str) -> (Option<String>, bool, bool) {
        (None, false, false)
    }
    fn check_auth(&mut self) {}
    fn load(&mut self) {}
    fn resolve_upgrade_region(&mut self) {}
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppDialogsState {
    pub show_onboarding: bool,
    pub show_mobile_switcher: bool,
    pub show_mobile_settings: bool,
    pub show_login: bool,
    pub show_add_workspace: bool,
    pub show_status_panel: bool,
    pub show_settings: bool,
    pub auth_required: bool,
    pub settings_initial_tab: Option<String>,
    pub mobile_settings_initial_tab: Option<String>,
    pub settings_highlight_key: Option<String>,
    pub config_saving: bool,
    pub add_workspace_error: Option<String>,
    pub pending_workspace_submit: Option<String>,
    pub open_seq: DialogOpenSequence,
}

impl AppDialogsState {
    pub fn open_agent_settings(&mut self, mobile: bool) {
        let _ = self.open_seq.next();
        if mobile {
            self.show_settings = false;
            self.mobile_settings_initial_tab = None;
            self.settings_highlight_key = Some("running-send-mode".to_string());
            self.show_mobile_settings = true;
        } else {
            self.show_mobile_settings = false;
            self.settings_initial_tab = Some("agent".to_string());
            self.settings_highlight_key = Some("running-send-mode".to_string());
            self.show_settings = true;
        }
    }

    pub fn open_host_settings(&mut self, host: &mut dyn AppDialogsHost, host_id: Option<&str>, add_if_empty: bool) {
        let _ = self.open_seq.next();
        self.show_mobile_settings = false;
        self.settings_highlight_key = None;
        host.request_host_focus(host_id, add_if_empty);
        self.settings_initial_tab = Some("hosts".to_string());
        self.show_settings = true;
    }

    pub fn complete_onboarding(&mut self, host: &mut dyn AppDialogsHost) {
        host.set_onboarded(true);
        self.show_onboarding = false;
    }

    pub fn handle_wizard_add_provider(&mut self, host: &mut dyn AppDialogsHost) {
        let _ = self.open_seq.next();
        self.complete_onboarding(host);
        self.settings_highlight_key = None;
        self.settings_initial_tab = Some("providers".to_string());
        self.show_settings = true;
    }

    pub fn open_model_picker(&self, host: &mut dyn AppDialogsHost, target_sid: Option<&str>) {
        if host.has_quick_model_menu() {
            host.open_quick_model_menu(target_sid);
        } else {
            host.refresh_all_providers();
        }
    }

    pub fn open_login(&mut self) {
        self.show_login = true;
    }

    pub fn open_add_workspace(&mut self) {
        self.show_add_workspace = true;
    }

    pub fn open_provider_settings(&mut self, mobile: bool) {
        let _ = self.open_seq.next();
        self.settings_highlight_key = None;
        if mobile {
            self.show_settings = false;
            self.mobile_settings_initial_tab = Some("providers".to_string());
            self.show_mobile_settings = true;
        } else {
            self.show_mobile_settings = false;
            self.settings_initial_tab = Some("providers".to_string());
            self.show_settings = true;
        }
    }

    pub fn open_archived_settings(&mut self) {
        let _ = self.open_seq.next();
        self.settings_highlight_key = None;
        self.settings_initial_tab = Some("archived".to_string());
        self.show_settings = true;
    }

    pub fn open_settings_tab(&mut self, tab: &str, mobile: bool) {
        let _ = self.open_seq.next();
        self.settings_highlight_key = None;
        self.settings_initial_tab = Some(tab.to_string());
        if mobile {
            self.show_settings = false;
            self.mobile_settings_initial_tab = mobile_initial_tab(tab).map(str::to_string);
            self.show_mobile_settings = true;
        } else {
            self.show_mobile_settings = false;
            self.show_settings = true;
        }
    }

    pub fn drop_pending_workspace_submit(&mut self, host: &mut dyn AppDialogsHost) {
        if let Some(pending) = self.pending_workspace_submit.take() {
            host.restore_pending_composer(&pending, None);
        }
    }

    pub fn complete_workspace_creation(&mut self, host: &mut dyn AppDialogsHost) -> bool {
        host.on_workspace_added();
        self.show_add_workspace = false;
        let Some(pending) = self.pending_workspace_submit.take() else {
            return true;
        };
        let Some(ws_id) = host.active_workspace_id() else {
            return true;
        };
        host.ensure_workspace_trust(&ws_id);
        let active_sid = host.active_session_id();
        let active_ws = host.active_workspace_id();
        let trust = host.active_workspace_trust();
        if active_sid.is_some() || active_ws.as_deref() != Some(ws_id.as_str()) || trust != Some(true) {
            host.restore_pending_composer(&pending, None);
            return true;
        }
        host.before_pending_prompt_send(&pending);
        let (started_sid, prompt_rejected, concurrent) = host.start_session_and_send_prompt(&ws_id, &pending);
        if matches!(
            workspace_creation_outcome(
                true,
                Some(&ws_id),
                active_sid.as_deref(),
                active_ws.as_deref(),
                trust,
                prompt_rejected,
                started_sid.as_deref(),
                concurrent,
            ),
            WorkspaceCreationOutcome::Sent { restore: true } | WorkspaceCreationOutcome::RestoreComposer
        ) {
            host.restore_pending_composer(&pending, started_sid.as_deref());
        }
        true
    }

    pub fn add_workspace(&mut self, host: &mut dyn AppDialogsHost, root: &str) -> bool {
        self.add_workspace_error = None;
        if !proceed_after_workspace_added(host.add_workspace_by_path(root)) {
            return false;
        }
        self.complete_workspace_creation(host)
    }

    pub fn handle_close_add_workspace(&mut self, host: &mut dyn AppDialogsHost) {
        self.drop_pending_workspace_submit(host);
        self.add_workspace_error = None;
        self.show_add_workspace = false;
    }

    pub fn handle_login_success(&mut self, host: &mut dyn AppDialogsHost) {
        self.show_login = false;
        host.check_auth();
        host.load();
        host.resolve_upgrade_region();
    }
}

pub fn use_app_dialogs() -> AppDialogsState {
    AppDialogsState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn any_overlay_open_reads_every_flag() {
        assert!(!any_overlay_open(&OverlayFlags::default()));
        for flag in [
            OverlayFlags { open_dialog_count: 1, ..Default::default() },
            OverlayFlags { show_login: true, ..Default::default() },
            OverlayFlags { show_add_workspace: true, ..Default::default() },
            OverlayFlags { show_status_panel: true, ..Default::default() },
            OverlayFlags { show_settings: true, ..Default::default() },
            OverlayFlags { show_onboarding: true, ..Default::default() },
            OverlayFlags { show_mobile_switcher: true, ..Default::default() },
            OverlayFlags { show_mobile_settings: true, ..Default::default() },
        ] {
            assert!(any_overlay_open(&flag));
        }
    }

    #[core::prelude::v1::test]
    fn sequence_guard_and_reopen_plan() {
        let mut seq = DialogOpenSequence::default();
        let first = seq.next();
        assert!(seq.is_current(first));
        let second = seq.next();
        assert!(!seq.is_current(first));
        assert!(seq.is_current(second));
        assert_eq!(reopen_plan(false, true), ReopenPlan::OpenDirectly);
        assert_eq!(reopen_plan(true, true), ReopenPlan::ReopenOnNextTick);
        assert_eq!(reopen_plan(true, false), ReopenPlan::ReopenDropped);
    }

    #[core::prelude::v1::test]
    fn mobile_tabs_and_auth_and_onboarding() {
        assert_eq!(mobile_initial_tab("providers"), Some("providers"));
        assert_eq!(mobile_initial_tab("mcp"), Some("mcp"));
        assert_eq!(mobile_initial_tab("agent"), None);
        assert!(show_server_auth(false, true));
        assert!(!show_server_auth(true, true));
        assert!(!show_server_auth(false, false));
        assert_eq!(onboarding_visible(false, Some(false), false), None);
        assert_eq!(onboarding_visible(true, Some(false), false), Some(true));
        assert_eq!(onboarding_visible(true, Some(false), true), None);
        assert_eq!(onboarding_visible(true, Some(true), false), Some(false));
        assert_eq!(onboarding_visible(true, None, false), Some(false));
    }

    #[core::prelude::v1::test]
    fn workspace_creation_outcomes() {
        assert_eq!(workspace_creation_outcome(false, Some("w1"), None, Some("w1"), Some(true), false, Some("s1"), false), WorkspaceCreationOutcome::Done);
        assert_eq!(workspace_creation_outcome(true, None, None, None, None, false, None, false), WorkspaceCreationOutcome::Done);
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), Some("s1"), Some("w1"), Some(true), false, Some("s2"), false),
            WorkspaceCreationOutcome::RestoreComposer
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w2"), Some(true), false, Some("s2"), false),
            WorkspaceCreationOutcome::RestoreComposer
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w1"), Some(false), false, Some("s2"), false),
            WorkspaceCreationOutcome::RestoreComposer
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w1"), Some(true), false, Some("s2"), false),
            WorkspaceCreationOutcome::Sent { restore: false }
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w1"), Some(true), true, Some("s2"), false),
            WorkspaceCreationOutcome::Sent { restore: true }
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w1"), Some(true), false, None, false),
            WorkspaceCreationOutcome::Sent { restore: true }
        );
        assert_eq!(
            workspace_creation_outcome(true, Some("w1"), None, Some("w1"), Some(true), false, None, true),
            WorkspaceCreationOutcome::Sent { restore: false }
        );
        assert!(!proceed_after_workspace_added(false));
        assert!(proceed_after_workspace_added(true));
    }
}
