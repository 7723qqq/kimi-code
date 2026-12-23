//! Port of apps/desktop/src/shared/action-ids.ts.

pub const APP_ACTION_IDS: &[&str] = &[
    "newSession",
    "closeSessionView",
    "searchSessions",
    "archiveSession",
    "toggleSideChat",
    "toggleSidebar",
    "toggleRightPanel",
    "openFolder",
    "openInDefaultApp",
    "openSettings",
    "toggleTerminal",
    "newTerminalTab",
    "openDiffTab",
    "toggleFilesPanel",
    "nextPanelTab",
    "previousPanelTab",
    "sidebarTabOpen",
    "sidebarTabDone",
    "sidebarTabWorkspaces",
    "selectPrevSibling",
    "selectNextSibling",
    "navigateBack",
    "navigateForward",
    "captureScreenshot",
    "toggleDebugContext",
];

pub const SHORTCUT_ACTION_IDS: &[&str] = &[
    "summonApp",
    "newSession",
    "closeSessionView",
    "searchSessions",
    "archiveSession",
    "toggleSideChat",
    "toggleSidebar",
    "toggleRightPanel",
    "openFolder",
    "openInDefaultApp",
    "openSettings",
    "toggleTerminal",
    "openDiffTab",
    "toggleFilesPanel",
    "nextPanelTab",
    "previousPanelTab",
    "sidebarTabOpen",
    "sidebarTabDone",
    "sidebarTabWorkspaces",
    "selectPrevSibling",
    "selectNextSibling",
    "navigateBack",
    "navigateForward",
    "captureScreenshot",
    "toggleDebugContext",
    "composer.send",
    "composer.newline",
];

pub const ACTION_INVOKED_IDS: &[&str] = &[
    "newSession",
    "closeSessionView",
    "searchSessions",
    "archiveSession",
    "toggleSideChat",
    "toggleSidebar",
    "toggleRightPanel",
    "openFolder",
    "openInDefaultApp",
    "openSettings",
    "toggleTerminal",
    "newTerminalTab",
    "openDiffTab",
    "toggleFilesPanel",
    "nextPanelTab",
    "previousPanelTab",
    "sidebarTabOpen",
    "sidebarTabDone",
    "sidebarTabWorkspaces",
    "selectPrevSibling",
    "selectNextSibling",
    "navigateBack",
    "navigateForward",
    "captureScreenshot",
    "toggleDebugContext",
    "select-all",
    "retry-connection",
    "open-feedback",
];

pub fn is_app_action_id(value: &str) -> bool {
    APP_ACTION_IDS.contains(&value)
}

pub fn is_shortcut_action_id(value: &str) -> bool {
    SHORTCUT_ACTION_IDS.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn recognizes_action_ids() {
        assert!(is_app_action_id("newSession"));
        assert!(!is_app_action_id("summonApp"));
        assert!(is_shortcut_action_id("summonApp"));
        assert!(is_shortcut_action_id("composer.send"));
        assert!(!is_shortcut_action_id("newTerminalTab"));
        assert_eq!(ACTION_INVOKED_IDS.len(), APP_ACTION_IDS.len() + 3);
        assert!(ACTION_INVOKED_IDS.contains(&"select-all"));
    }
}