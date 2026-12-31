//! Port of `packages/app-components/src/lib/openInTarget.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn open_app_label(id: &str) -> &'static str {
    match id {
        "typora" => "Typora",
        "vscode" => "VS Code",
        "vscode-insiders" => "VS Code Insiders",
        "cursor" => "Cursor",
        "zed" => "Zed",
        "finder" => "Finder",
        "terminal" => "Terminal",
        "iterm" => "iTerm2",
        "ghostty" => "Ghostty",
        "warp" => "Warp",
        "kitty" => "kitty",
        "xcode" => "Xcode",
        "explorer" => "File Explorer",
        "windows-terminal" => "Terminal",
        "git-bash" => "Git Bash",
        "safari" => "Safari",
        "chrome" => "Chrome",
        "arc" => "Arc",
        "edge" => "Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "preview" => "Preview",
        _ => "打开方式",
    }
}

use crate::packages::app_core::src::lib::safe_storage::{
    safe_get_string, safe_remove, safe_set_string, StringStorage,
};
use crate::packages::app_core::src::lib::storage::STORAGE_KEY_OPEN_IN_DEFAULT_TARGET;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenInTarget {
    pub id: String,
    pub preferred: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenInTargetState {
    pub default_target: Option<String>,
}

impl OpenInTargetState {
    pub fn from_storage(storage: &dyn StringStorage) -> Self {
        Self { default_target: load_default_open_in_target(storage) }
    }

    pub fn save_default(&mut self, storage: &mut dyn StringStorage, app_id: &str) {
        if app_id.is_empty() {
            safe_remove(storage, STORAGE_KEY_OPEN_IN_DEFAULT_TARGET);
            self.default_target = None;
            return;
        }
        safe_set_string(storage, STORAGE_KEY_OPEN_IN_DEFAULT_TARGET, app_id);
        self.default_target = Some(app_id.to_string());
    }

    pub fn resolve(&self, available_ids: &[String], selected_id: Option<&str>) -> Option<String> {
        resolve_open_in_target(available_ids, selected_id)
    }

    pub fn resolve_preferred(
        &self,
        targets: &[OpenInTarget],
        session_id: Option<&str>,
    ) -> Option<String> {
        resolve_preferred_open_in_target(targets, session_id, self.default_target.as_deref())
    }
}

pub fn load_default_open_in_target(storage: &dyn StringStorage) -> Option<String> {
    safe_get_string(storage, STORAGE_KEY_OPEN_IN_DEFAULT_TARGET)
        .filter(|value| !value.is_empty())
}

pub fn save_default_open_in_target(storage: &mut dyn StringStorage, app_id: &str) {
    if app_id.is_empty() {
        safe_remove(storage, STORAGE_KEY_OPEN_IN_DEFAULT_TARGET);
    } else {
        safe_set_string(storage, STORAGE_KEY_OPEN_IN_DEFAULT_TARGET, app_id);
    }
}

pub fn resolve_open_in_target(available_ids: &[String], selected_id: Option<&str>) -> Option<String> {
    if let Some(selected) = selected_id {
        if available_ids.iter().any(|id| id == selected) {
            return Some(selected.to_string());
        }
    }
    available_ids.first().cloned()
}

pub fn resolve_preferred_open_in_target(
    targets: &[OpenInTarget],
    session_id: Option<&str>,
    default_id: Option<&str>,
) -> Option<String> {
    let ids: Vec<String> = targets.iter().map(|target| target.id.clone()).collect();
    if let Some(session) = session_id {
        if ids.iter().any(|id| id == session) {
            return Some(session.to_string());
        }
    }
    let preferred_ids: Vec<String> = targets
        .iter()
        .filter(|target| target.preferred)
        .map(|target| target.id.clone())
        .collect();
    if !preferred_ids.is_empty() {
        if let Some(default) = default_id {
            if preferred_ids.iter().any(|id| id == default) {
                return Some(default.to_string());
            }
        }
        return preferred_ids.first().cloned();
    }
    resolve_open_in_target(&ids, default_id)
}

pub fn use_default_open_in_target(current: Option<&str>) -> Option<String> {
    current.map(str::to_string)
}

#[cfg(test)]
mod open_in_target_state_tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem(HashMap<String, String>);
    impl StringStorage for Mem {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> { Ok(self.0.get(key).cloned()) }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> { self.0.insert(key.into(), value.into()); Ok(()) }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> { self.0.remove(key); Ok(()) }
    }

    #[core::prelude::v1::test]
    fn loads_saves_and_resolves_default_open_in_target() {
        let mut storage = Mem::default();
        let mut state = OpenInTargetState::from_storage(&storage);
        assert_eq!(state.default_target, None);
        state.save_default(&mut storage, "vscode");
        assert_eq!(state.default_target.as_deref(), Some("vscode"));
        assert_eq!(OpenInTargetState::from_storage(&storage).default_target.as_deref(), Some("vscode"));
        state.save_default(&mut storage, "");
        assert_eq!(OpenInTargetState::from_storage(&storage).default_target, None);

        let targets = vec![
            OpenInTarget { id: "finder".into(), preferred: false },
            OpenInTarget { id: "vscode".into(), preferred: true },
            OpenInTarget { id: "zed".into(), preferred: true },
        ];
        assert_eq!(resolve_preferred_open_in_target(&targets, Some("finder"), Some("vscode")).as_deref(), Some("finder"));
        assert_eq!(resolve_preferred_open_in_target(&targets, None, Some("zed")).as_deref(), Some("zed"));
        assert_eq!(resolve_preferred_open_in_target(&targets, None, Some("none")).as_deref(), Some("vscode"));
        assert_eq!(resolve_open_in_target(&["a".into(), "b".into()], Some("b")).as_deref(), Some("b"));
        assert_eq!(resolve_open_in_target(&["a".into()], Some("x")).as_deref(), Some("a"));
    }
}
