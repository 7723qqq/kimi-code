//! Port of `packages/app-components/src/sidebar/useWorkspaceRename.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-components/src/sidebar/useWorkspaceRename.ts";
pub const TS_LINES: usize = 43;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceRenameState {
    pub renaming_id: Option<String>,
    pub rename_value: String,
    pub rename_original: String,
    pub input_focused: bool,
}

fn state() -> &'static Mutex<WorkspaceRenameState> {
    static STATE: OnceLock<Mutex<WorkspaceRenameState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(WorkspaceRenameState::default()))
}

pub fn start_rename_workspace(id: &str, name: &str) {
    let mut st = state().lock().unwrap();
    st.renaming_id = Some(id.to_string());
    st.rename_original = name.to_string();
    st.rename_value = name.to_string();
    st.input_focused = true;
}

pub fn update_rename_value(value: &str) {
    state().lock().unwrap().rename_value = value.to_string();
}

pub fn confirm_rename_workspace(rename: &impl Fn(&str, &str)) {
    let mut st = state().lock().unwrap();
    let id = st.renaming_id.clone();
    let name = st.rename_value.trim().to_string();
    if let Some(id) = id {
        if !name.is_empty() && name != st.rename_original {
            rename(&id, &name);
        }
    }
    st.renaming_id = None;
}

pub fn cancel_rename_workspace() {
    state().lock().unwrap().renaming_id = None;
}

pub fn workspace_rename_state() -> WorkspaceRenameState {
    state().lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[core::prelude::v1::test]
    fn starts_updates_confirms_and_cancels() {
        start_rename_workspace("w1", "Old");
        update_rename_value("  New  ");
        let calls = RefCell::new(Vec::<String>::new());
        confirm_rename_workspace(&|id, name| calls.borrow_mut().push(format!("{id}:{name}")));
        assert_eq!(&*calls.borrow(), &["w1:New"]);
        assert!(workspace_rename_state().renaming_id.is_none());
        start_rename_workspace("w1", "Same");
        confirm_rename_workspace(&|_, name| calls.borrow_mut().push(name.to_string()));
        assert_eq!(calls.borrow().len(), 1);
        start_rename_workspace("w2", "X");
        cancel_rename_workspace();
        assert!(workspace_rename_state().renaming_id.is_none());
    }
}