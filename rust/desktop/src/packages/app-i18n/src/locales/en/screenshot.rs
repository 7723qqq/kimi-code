//! Mirror of `packages/app-i18n/src/locales/en/screenshot.ts` (locale data, 75 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/screenshot.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "overlay": {
    "windowTitle": "Screenshot",
    "writeComment": "Add comment",
    "close": "Cancel screenshot",
    "move": "Move selection",
    "comment": "Add what Kimi should focus on (optional)",
    "add": "Add to conversation",
    "addHint": "Enter to add · Shift+Enter for new line",
    "copy": "Copy",
    "save": "Save",
    "pin": "Pin",
    "reselectConfirm": "Right-click again to reselect. Current annotations will be deleted",
    "undo": "Undo",
    "redo": "Redo",
    "deleteSelected": "Delete selected annotations",
    "clearAnnotations": "Clear all annotations",
    "imageOnly": "This action outputs only the image. Click again to continue.",
    "failed": "Could not process the screenshot. Try again.",
    "select": "Select",
    "rect": "Rectangle",
    "ellipse": "Ellipse",
    "line": "Line",
    "arrow": "Arrow",
    "pen": "Pen",
    "text": "Text",
    "number": "Number",
    "mosaic": "Pixelate",
    "pixelSize": "Block size",
    "fill": "Fill",
    "width": "Width",
    "fontSize": "Font size"
  },
  "loupe": {
    "info": "Pixel information",
    "position": "Position",
    "copy": "Copy color",
    "copied": "Color copied",
    "copyHint": "Press C to copy",
    "switchHint": "Shift for RGBA/HEX"
  },
  "pin": {
    "windowTitle": "Pinned Screenshot",
    "imageDescription": "Pinned screenshot",
    "close": "Close"
  },
  "guidance": {
    "permissionTitle": "Allow screen recording",
    "captureTitle": "Restore screen access",
    "readyTitle": "Continue screenshot",
    "helpTitle": "Resolve capture issues",
    "permissionBefore": "In System Settings, allow",
    "requestBefore": "Allow",
    "permissionAfter": "to record your screen",
    "captureDescription": "Can't read your screen. Check again to continue",
    "restricted": "Screen recording is restricted by device policy. Contact your administrator",
    "settingsPath": "System Settings → Privacy & Security → Screen & System Audio Recording",
    "olderSettings": "Called Screen Recording on older macOS versions",
    "addApp": "Use + to add this App if it is missing from the list",
    "reveal": "Show App in Finder",
    "macRecovery": "If access is enabled, toggle the switch off and on. Save your work if macOS requires a restart.",
    "windowsRecovery": "Can't read your screen. Return to an unlocked desktop and retry",
    "windowsFallback": "Or press Win + Shift + S, then paste into the chat",
    "windowsHelp": "Secure desktops, protected content, or device policies may limit capture",
    "linuxRecovery": "Check the screen-sharing prompt and retry, or capture and paste with your system screenshot tool.",
    "checking": "Checking…",
    "ready": "Screen access enabled. You can continue your screenshot",
    "blocked": "Access is still unavailable. Enable the App in settings and try again",
    "unavailable": "Still can't read your screen. View details under Get help",
    "settingsFailed": "Can't open settings. Find the settings path under Get help",
    "actionFailed": "Action incomplete. Try again",
    "settings": "Open settings",
    "request": "Allow access",
    "check": "Check access",
    "retry": "Retry",
    "continue": "Continue screenshot",
    "close": "Close",
    "help": "Get help",
    "restart": "Restart App",
    "restartTitle": "Save your work before restarting",
    "restartDescription": "Restarting interrupts running tasks and terminals and cancels this screenshot",
    "restartConfirm": "Restart App",
    "back": "Back"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("overlay.windowTitle", "Screenshot"),
        ("overlay.writeComment", "Add comment"),
        ("overlay.close", "Cancel screenshot"),
        ("overlay.move", "Move selection"),
        ("overlay.comment", "Add what Kimi should focus on (optional)"),
        ("overlay.add", "Add to conversation"),
        ("overlay.addHint", "Enter to add · Shift+Enter for new line"),
        ("overlay.copy", "Copy"),
        ("overlay.save", "Save"),
        ("overlay.pin", "Pin"),
        ("overlay.reselectConfirm", "Right-click again to reselect. Current annotations will be deleted"),
        ("overlay.undo", "Undo"),
        ("overlay.redo", "Redo"),
        ("overlay.deleteSelected", "Delete selected annotations"),
        ("overlay.clearAnnotations", "Clear all annotations"),
        ("overlay.imageOnly", "This action outputs only the image. Click again to continue."),
        ("overlay.failed", "Could not process the screenshot. Try again."),
        ("overlay.select", "Select"),
        ("overlay.rect", "Rectangle"),
        ("overlay.ellipse", "Ellipse"),
        ("overlay.line", "Line"),
        ("overlay.arrow", "Arrow"),
        ("overlay.pen", "Pen"),
        ("overlay.text", "Text"),
        ("overlay.number", "Number"),
        ("overlay.mosaic", "Pixelate"),
        ("overlay.pixelSize", "Block size"),
        ("overlay.fill", "Fill"),
        ("overlay.width", "Width"),
        ("overlay.fontSize", "Font size"),
        ("loupe.info", "Pixel information"),
        ("loupe.position", "Position"),
        ("loupe.copy", "Copy color"),
        ("loupe.copied", "Color copied"),
        ("loupe.copyHint", "Press C to copy"),
        ("loupe.switchHint", "Shift for RGBA/HEX"),
        ("pin.windowTitle", "Pinned Screenshot"),
        ("pin.imageDescription", "Pinned screenshot"),
        ("pin.close", "Close"),
        ("guidance.permissionTitle", "Allow screen recording"),
        ("guidance.captureTitle", "Restore screen access"),
        ("guidance.readyTitle", "Continue screenshot"),
        ("guidance.helpTitle", "Resolve capture issues"),
        ("guidance.permissionBefore", "In System Settings, allow"),
        ("guidance.requestBefore", "Allow"),
        ("guidance.permissionAfter", "to record your screen"),
        ("guidance.captureDescription", "Can't read your screen. Check again to continue"),
        ("guidance.restricted", "Screen recording is restricted by device policy. Contact your administrator"),
        ("guidance.settingsPath", "System Settings → Privacy & Security → Screen & System Audio Recording"),
        ("guidance.olderSettings", "Called Screen Recording on older macOS versions"),
        ("guidance.addApp", "Use + to add this App if it is missing from the list"),
        ("guidance.reveal", "Show App in Finder"),
        ("guidance.macRecovery", "If access is enabled, toggle the switch off and on. Save your work if macOS requires a restart."),
        ("guidance.windowsRecovery", "Can't read your screen. Return to an unlocked desktop and retry"),
        ("guidance.windowsFallback", "Or press Win + Shift + S, then paste into the chat"),
        ("guidance.windowsHelp", "Secure desktops, protected content, or device policies may limit capture"),
        ("guidance.linuxRecovery", "Check the screen-sharing prompt and retry, or capture and paste with your system screenshot tool."),
        ("guidance.checking", "Checking…"),
        ("guidance.ready", "Screen access enabled. You can continue your screenshot"),
        ("guidance.blocked", "Access is still unavailable. Enable the App in settings and try again"),
        ("guidance.unavailable", "Still can't read your screen. View details under Get help"),
        ("guidance.settingsFailed", "Can't open settings. Find the settings path under Get help"),
        ("guidance.actionFailed", "Action incomplete. Try again"),
        ("guidance.settings", "Open settings"),
        ("guidance.request", "Allow access"),
        ("guidance.check", "Check access"),
        ("guidance.retry", "Retry"),
        ("guidance.continue", "Continue screenshot"),
        ("guidance.close", "Close"),
        ("guidance.help", "Get help"),
        ("guidance.restart", "Restart App"),
        ("guidance.restartTitle", "Save your work before restarting"),
        ("guidance.restartDescription", "Restarting interrupts running tasks and terminals and cancels this screenshot"),
        ("guidance.restartConfirm", "Restart App"),
        ("guidance.back", "Back"),
    ]
}

#[cfg(test)]
mod tests {
    use super::{locale_entries, locale_tree};

    #[core::prelude::v1::test]
    fn exposes_nested_and_flattened_locale_data() {
        let tree = locale_tree();
        assert!(tree.get("overlay").is_some());
        assert!(tree.get("loupe").is_some());
        assert!(tree.get("pin").is_some());
        assert!(tree.get("guidance").is_some());
        assert!(!locale_entries().is_empty());
        for (key, value) in locale_entries() {
            let mut node = &tree;
            for part in key.split('.') {
                node = node.get(part).expect("locale key exists");
            }
            assert_eq!(node.as_str(), Some(value));
        }
    }
}
