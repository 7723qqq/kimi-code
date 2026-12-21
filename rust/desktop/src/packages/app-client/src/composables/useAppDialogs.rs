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
