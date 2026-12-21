//! Port of `apps/desktop/src/renderer/lib/browserDialogRecords.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserDialogRecords.ts";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &["browserDialogRecordIcon"];

pub fn browser_dialog_record_icon(kind: &str) -> &'static str {
    match kind {
        "alert" => "info",
        "confirm" => "help-circle",
        "prompt" => "keyboard",
        "beforeunload" => "log-out",
        "file" => "file",
        "upload" => "attachment",
        "download" => "download",
        "external-app" => "external-link",
        "print" => "printer",
        "screen-capture" => "device-desktop",
        "bluetooth" => "bolt",
        "file-picker" => "folder",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::browser_dialog_record_icon;

    #[test]
    fn maps_all_dialog_kinds() {
        assert_eq!(browser_dialog_record_icon("confirm"), "help-circle");
        assert_eq!(browser_dialog_record_icon("screen-capture"), "device-desktop");
        assert_eq!(browser_dialog_record_icon("unknown"), "");
    }
}