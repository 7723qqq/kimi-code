//! Mirror of `packages/app-i18n/src/locales/en/shortcuts.ts` (locale data, 81 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/shortcuts.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "actions": {
    "nextPanelTab": {
      "label": "Next Panel Tab",
      "desc": "Switch to the next panel tab"
    },
    "previousPanelTab": {
      "label": "Previous Panel Tab",
      "desc": "Switch to the previous panel tab"
    },
    "summonApp": {
      "label": "Show App Window",
      "desc": "Bring the app window to the foreground from anywhere"
    },
    "captureScreenshot": {
      "label": "Screenshot",
      "desc": "Capture a screen region with a comment from anywhere"
    },
    "newSession": {
      "label": "New Session",
      "desc": "Start a new session in the current project"
    },
    "closeSessionView": {
      "label": "Close Page",
      "desc": "Close the current chat and go to the new-chat page; press again there to close the window"
    },
    "searchSessions": {
      "label": "Search Chats",
      "desc": "Open the session search dialog"
    },
    "archiveSession": {
      "label": "Complete Chat",
      "desc": "Mark the current chat as done right away (find it under Done)"
    },
    "toggleSideChat": {
      "label": "Toggle Side Chat",
      "desc": "Open or close the /btw side chat"
    },
    "toggleSidebar": {
      "label": "Toggle Sidebar",
      "desc": "Collapse or expand the session sidebar"
    },
    "toggleRightPanel": {
      "label": "Toggle Right Panel",
      "desc": "Show or hide the right panel"
    },
    "openFolder": {
      "label": "Open Folder",
      "desc": "Add a project folder with the native picker"
    },
    "openInDefaultApp": {
      "label": "Open in App",
      "desc": "Open the project in your default editor/terminal"
    },
    "openSettings": {
      "label": "Open Settings",
      "desc": "Show or hide the settings dialog"
    },
    "toggleTerminal": {
      "label": "Toggle Terminal",
      "desc": "Show or hide the bottom terminal panel"
    },
    "openDiffTab": {
      "label": "Open Changes",
      "desc": "Open or activate the project changes tab"
    },
    "toggleFilesPanel": {
      "label": "File Tree",
      "desc": "Open or activate the file tree tab; hide the right panel if already active"
    },
    "sidebarTabOpen": {
      "label": "Open Tab",
      "desc": "Switch to the Open list in the sidebar"
    },
    "sidebarTabDone": {
      "label": "Done Tab",
      "desc": "Switch to the Done list in the sidebar"
    },
    "sidebarTabWorkspaces": {
      "label": "Projects Tab",
      "desc": "Switch to the project directory in the sidebar"
    },
    "selectPrevSibling": {
      "label": "Previous Item",
      "desc": "Select the previous chat / project in the current tab"
    },
    "selectNextSibling": {
      "label": "Next Item",
      "desc": "Select the next chat / project in the current tab"
    },
    "navigateBack": {
      "label": "Back",
      "desc": "Go back to the previously viewed chat"
    },
    "navigateForward": {
      "label": "Forward",
      "desc": "Go forward to the next chat in your history"
    },
    "toggleDebugContext": {
      "label": "Toggle Debug Context",
      "desc": "Show or hide inline hidden model context in chat while debug mode is enabled"
    },
    "send": {
      "label": "Send Message",
      "desc": "Send the composer input"
    },
    "newline": {
      "label": "Newline",
      "desc": "Insert a newline in the composer"
    }
  },
  "searchPlaceholder": "Search shortcuts",
  "unassigned": "Unassigned",
  "unassign": "Unassign shortcut",
  "edit": "Edit shortcut",
  "reset": "Reset to default",
  "resetAll": "Reset all to defaults",
  "recording": "Press the new shortcut…",
  "invalid": "This key combination can’t be used as a shortcut",
  "notGlobal": "This key combination can’t be registered as a system-wide shortcut",
  "globalTaken": "This shortcut is already taken by the system or another app",
  "channelDisabled": "This build does not enable the system-wide screenshot shortcut",
  "reserved": "Reserved by the system menu",
  "reservedSteer": "Reserved for steer (Ctrl/Cmd+S)",
  "reservedFind": "Reserved for transcript find (Ctrl/Cmd+F)",
  "conflict": "Already used by “{action}”",
  "keys": {
    "shift": "Shift",
    "command": "Command",
    "option": "Option",
    "control": "Control",
    "enter": "Enter",
    "backspace": "Backspace",
    "tab": "Tab",
    "plus": "Plus",
    "arrowUp": "Up arrow",
    "arrowDown": "Down arrow",
    "arrowLeft": "Left arrow",
    "arrowRight": "Right arrow"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("actions.nextPanelTab.label", "Next Panel Tab"),
        ("actions.nextPanelTab.desc", "Switch to the next panel tab"),
        ("actions.previousPanelTab.label", "Previous Panel Tab"),
        ("actions.previousPanelTab.desc", "Switch to the previous panel tab"),
        ("actions.summonApp.label", "Show App Window"),
        ("actions.summonApp.desc", "Bring the app window to the foreground from anywhere"),
        ("actions.captureScreenshot.label", "Screenshot"),
        ("actions.captureScreenshot.desc", "Capture a screen region with a comment from anywhere"),
        ("actions.newSession.label", "New Session"),
        ("actions.newSession.desc", "Start a new session in the current project"),
        ("actions.closeSessionView.label", "Close Page"),
        ("actions.closeSessionView.desc", "Close the current chat and go to the new-chat page; press again there to close the window"),
        ("actions.searchSessions.label", "Search Chats"),
        ("actions.searchSessions.desc", "Open the session search dialog"),
        ("actions.archiveSession.label", "Complete Chat"),
        ("actions.archiveSession.desc", "Mark the current chat as done right away (find it under Done)"),
        ("actions.toggleSideChat.label", "Toggle Side Chat"),
        ("actions.toggleSideChat.desc", "Open or close the /btw side chat"),
        ("actions.toggleSidebar.label", "Toggle Sidebar"),
        ("actions.toggleSidebar.desc", "Collapse or expand the session sidebar"),
        ("actions.toggleRightPanel.label", "Toggle Right Panel"),
        ("actions.toggleRightPanel.desc", "Show or hide the right panel"),
        ("actions.openFolder.label", "Open Folder"),
        ("actions.openFolder.desc", "Add a project folder with the native picker"),
        ("actions.openInDefaultApp.label", "Open in App"),
        ("actions.openInDefaultApp.desc", "Open the project in your default editor/terminal"),
        ("actions.openSettings.label", "Open Settings"),
        ("actions.openSettings.desc", "Show or hide the settings dialog"),
        ("actions.toggleTerminal.label", "Toggle Terminal"),
        ("actions.toggleTerminal.desc", "Show or hide the bottom terminal panel"),
        ("actions.openDiffTab.label", "Open Changes"),
        ("actions.openDiffTab.desc", "Open or activate the project changes tab"),
        ("actions.toggleFilesPanel.label", "File Tree"),
        ("actions.toggleFilesPanel.desc", "Open or activate the file tree tab; hide the right panel if already active"),
        ("actions.sidebarTabOpen.label", "Open Tab"),
        ("actions.sidebarTabOpen.desc", "Switch to the Open list in the sidebar"),
        ("actions.sidebarTabDone.label", "Done Tab"),
        ("actions.sidebarTabDone.desc", "Switch to the Done list in the sidebar"),
        ("actions.sidebarTabWorkspaces.label", "Projects Tab"),
        ("actions.sidebarTabWorkspaces.desc", "Switch to the project directory in the sidebar"),
        ("actions.selectPrevSibling.label", "Previous Item"),
        ("actions.selectPrevSibling.desc", "Select the previous chat / project in the current tab"),
        ("actions.selectNextSibling.label", "Next Item"),
        ("actions.selectNextSibling.desc", "Select the next chat / project in the current tab"),
        ("actions.navigateBack.label", "Back"),
        ("actions.navigateBack.desc", "Go back to the previously viewed chat"),
        ("actions.navigateForward.label", "Forward"),
        ("actions.navigateForward.desc", "Go forward to the next chat in your history"),
        ("actions.toggleDebugContext.label", "Toggle Debug Context"),
        ("actions.toggleDebugContext.desc", "Show or hide inline hidden model context in chat while debug mode is enabled"),
        ("actions.send.label", "Send Message"),
        ("actions.send.desc", "Send the composer input"),
        ("actions.newline.label", "Newline"),
        ("actions.newline.desc", "Insert a newline in the composer"),
        ("searchPlaceholder", "Search shortcuts"),
        ("unassigned", "Unassigned"),
        ("unassign", "Unassign shortcut"),
        ("edit", "Edit shortcut"),
        ("reset", "Reset to default"),
        ("resetAll", "Reset all to defaults"),
        ("recording", "Press the new shortcut…"),
        ("invalid", "This key combination can’t be used as a shortcut"),
        ("notGlobal", "This key combination can’t be registered as a system-wide shortcut"),
        ("globalTaken", "This shortcut is already taken by the system or another app"),
        ("channelDisabled", "This build does not enable the system-wide screenshot shortcut"),
        ("reserved", "Reserved by the system menu"),
        ("reservedSteer", "Reserved for steer (Ctrl/Cmd+S)"),
        ("reservedFind", "Reserved for transcript find (Ctrl/Cmd+F)"),
        ("conflict", "Already used by “{action}”"),
        ("keys.shift", "Shift"),
        ("keys.command", "Command"),
        ("keys.option", "Option"),
        ("keys.control", "Control"),
        ("keys.enter", "Enter"),
        ("keys.backspace", "Backspace"),
        ("keys.tab", "Tab"),
        ("keys.plus", "Plus"),
        ("keys.arrowUp", "Up arrow"),
        ("keys.arrowDown", "Down arrow"),
        ("keys.arrowLeft", "Left arrow"),
        ("keys.arrowRight", "Right arrow"),
    ]
}
