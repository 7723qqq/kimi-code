//! Port of `apps/desktop/src/renderer/lib/nativeWorkspacePicker.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/nativeWorkspacePicker.ts";
pub const TS_LINES: usize = 62;

pub trait DesktopOpenDialog {
    fn show_open_dialog(&mut self, options: Value) -> Result<Value, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickDirectoryResult {
    Picked(Vec<String>),
    Canceled,
    Error,
}

pub fn can_pick_workspace_directory(has_desktop_bridge: bool) -> bool {
    has_desktop_bridge
}

fn dialog_paths(result: &Value) -> Vec<String> {
    result
        .get("filePaths")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub fn pick_workspace_directory(bridge: Option<&mut dyn DesktopOpenDialog>, title: &str) -> PickDirectoryResult {
    let Some(bridge) = bridge else { return PickDirectoryResult::Error; };
    let options = json!({"title": title, "properties": ["openDirectory", "createDirectory", "multiSelections"]});
    match bridge.show_open_dialog(options) {
        Ok(result) => {
            let paths = dialog_paths(&result);
            if result.get("canceled").and_then(Value::as_bool).unwrap_or(false) || paths.is_empty() {
                PickDirectoryResult::Canceled
            } else {
                PickDirectoryResult::Picked(paths)
            }
        }
        Err(_) => PickDirectoryResult::Error,
    }
}

pub fn pick_native_file(bridge: &mut dyn DesktopOpenDialog, title: &str, default_path: Option<&str>) -> Result<Option<String>, String> {
    let options = json!({"title": title, "defaultPath": default_path, "properties": ["openFile", "showHiddenFiles"]});
    let result = bridge.show_open_dialog(options)?;
    if result.get("canceled").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(None);
    }
    Ok(dialog_paths(&result).into_iter().next())
}

pub fn pick_native_directory(bridge: &mut dyn DesktopOpenDialog, title: &str, default_path: Option<&str>) -> Result<Option<String>, String> {
    let options = json!({"title": title, "defaultPath": default_path, "properties": ["openDirectory", "showHiddenFiles"]});
    let result = bridge.show_open_dialog(options)?;
    if result.get("canceled").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(None);
    }
    Ok(dialog_paths(&result).into_iter().next())
}

pub fn pick_workspace_directory_with_fallback(
    has_desktop_bridge: bool,
    bridge: Option<&mut dyn DesktopOpenDialog>,
    title: &str,
    fallback: impl FnOnce() -> Vec<String>,
) -> Vec<String> {
    if can_pick_workspace_directory(has_desktop_bridge) {
        match pick_workspace_directory(bridge, title) {
            PickDirectoryResult::Picked(paths) => return paths,
            PickDirectoryResult::Canceled => return vec![],
            PickDirectoryResult::Error => {}
        }
    }
    fallback()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dialog { response: Result<Value, String>, calls: Vec<Value> }
    impl DesktopOpenDialog for Dialog {
        fn show_open_dialog(&mut self, options: Value) -> Result<Value, String> {
            self.calls.push(options);
            self.response.clone()
        }
    }

    #[core::prelude::v1::test]
    fn picks_and_falls_back() {
        let mut dialog = Dialog { response: Ok(json!({"canceled": false, "filePaths": ["/a", "/b"]})), calls: vec![] };
        assert_eq!(pick_workspace_directory(Some(&mut dialog), "Open"), PickDirectoryResult::Picked(vec!["/a".into(), "/b".into()]));
        assert_eq!(dialog.calls[0]["properties"], json!(["openDirectory", "createDirectory", "multiSelections"]));
        assert_eq!(pick_native_file(&mut dialog, "File", Some("/tmp")).unwrap(), Some("/a".into()));
        assert_eq!(dialog.calls[1]["defaultPath"], "/tmp");
        assert_eq!(pick_native_directory(&mut dialog, "Dir", None).unwrap(), Some("/a".into()));
        dialog.response = Ok(json!({"canceled": true, "filePaths": []}));
        assert_eq!(pick_workspace_directory_with_fallback(true, Some(&mut dialog), "Open", || vec!["fallback".into()]), Vec::<String>::new());
        assert_eq!(pick_workspace_directory_with_fallback(false, Some(&mut dialog), "Open", || vec!["fallback".into()]), vec!["fallback"]);
        dialog.response = Err("boom".into());
        assert_eq!(pick_workspace_directory(Some(&mut dialog), "Open"), PickDirectoryResult::Error);
        assert_eq!(pick_workspace_directory_with_fallback(true, Some(&mut dialog), "Open", || vec!["fb".into()]), vec!["fb"]);
        dialog.response = Ok(json!({"canceled": false, "filePaths": []}));
        assert_eq!(pick_workspace_directory(Some(&mut dialog), "Open"), PickDirectoryResult::Canceled);
    }
}