//! Port of `packages/app-client/src/composables/useSessionToasts.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionToasts.ts";
pub const TS_LINES: usize = 250;

pub const TS_FUNCTIONS: &[&str] = &["useSessionToasts"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppActionToastInput {
    Archive { id: String, reopen: bool },
    Delete,
    Export { state: String },
    AdminBatch { direction: String, succeeded: usize, failed: usize },
    AttachmentOpen { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedToast {
    pub layout: &'static str,
    pub mode: &'static str,
    pub title: Option<String>,
    pub variant: Option<&'static str>,
    pub duration: Option<u64>,
    pub running: bool,
    pub body_keys: Vec<String>,
}

fn label(key: &str) -> String {
    key.to_string()
}

pub fn archive_toast_body_keys(
    reopen: bool,
    sidebar_tabs: bool,
    narrow_viewport: bool,
) -> Vec<String> {
    if sidebar_tabs {
        return vec![
            label(if reopen { "sidebar.reopenToastLead" } else { "sidebar.completeToastLead" }),
            label("sidebar.archiveToastUndo"),
        ];
    }
    if narrow_viewport {
        return vec![label("sidebar.archiveToastUndo")];
    }
    vec![
        label("sidebar.archiveToastUndo"),
        label("sidebar.archiveToastMid"),
        label("sidebar.archiveToastSettings"),
        label("sidebar.archiveToastTail"),
    ]
}

pub fn undo_batch_direction(direction: &str) -> &'static str {
    if direction == "archive" {
        "archive"
    } else {
        "restore"
    }
}

pub fn plan_action_toast(input: &AppActionToastInput, sidebar_tabs: bool, narrow: bool) -> PlannedToast {
    match input {
        AppActionToastInput::Archive { reopen, .. } => PlannedToast {
            layout: "bar",
            mode: "replace",
            title: None,
            variant: None,
            duration: None,
            running: false,
            body_keys: archive_toast_body_keys(*reopen, sidebar_tabs, narrow),
        },
        AppActionToastInput::AdminBatch { direction, succeeded, failed } => PlannedToast {
            layout: "bar",
            mode: "replace",
            title: Some(format!("{}{}", if direction == "archive" { "admin.batchDoneToast" } else { "admin.batchReopenedToast" }, if *failed > 0 { "admin.batchFailedSuffix" } else { "" })),
            variant: None,
            duration: None,
            running: false,
            body_keys: vec![format!("k={succeeded}"), "admin.undo".to_string()],
        },
        AppActionToastInput::Delete => PlannedToast {
            layout: "bar",
            mode: "replace",
            title: Some(label("sidebar.deleteToast")),
            variant: None,
            duration: None,
            running: false,
            body_keys: Vec::new(),
        },
        AppActionToastInput::AttachmentOpen { name } => PlannedToast {
            layout: "bar",
            mode: "replace",
            title: Some(format!("composer.attachmentOpenUnsupported:{name}")),
            variant: None,
            duration: Some(4000),
            running: false,
            body_keys: Vec::new(),
        },
        AppActionToastInput::Export { state } => PlannedToast {
            layout: "bar",
            mode: "replace",
            title: Some(label(if state == "running" { "commands.export.started" } else { "commands.export.done" })),
            variant: Some(if state == "done" { "success" } else { "info" }),
            duration: Some(if state == "running" { 60000 } else { 4000 }),
            running: state == "running",
            body_keys: Vec::new(),
        },
    }
}

#[derive(Default)]
pub struct ActionToastState {
    pub latest_key: u64,
    next_key: u64,
    export_in_flight: bool,
}

impl ActionToastState {
    pub fn show(&mut self, input: &AppActionToastInput, sidebar_tabs: bool, narrow: bool) -> (u64, PlannedToast) {
        self.next_key += 1;
        self.latest_key = self.next_key;
        (self.latest_key, plan_action_toast(input, sidebar_tabs, narrow))
    }

    pub fn on_dismiss(&mut self, key: u64) {
        if key == self.latest_key {
            self.latest_key = 0;
        }
    }

    pub fn begin_export(&mut self) -> Option<u64> {
        if self.export_in_flight {
            return None;
        }
        self.export_in_flight = true;
        self.next_key += 1;
        Some(self.next_key)
    }

    pub fn finish_export(&mut self) {
        self.export_in_flight = false;
    }

    /// `observeActionToastDismiss()` — returns whether the dismissed key matched the active toast.
    pub fn observe_action_toast_dismiss(&mut self, dismissed_key: u64) -> bool {
        let matched = dismissed_key == self.latest_key && dismissed_key != 0;
        if matched {
            self.latest_key = 0;
        }
        matched
    }

    /// `actionToastOptions(input, key)`.
    pub fn action_toast_options(
        &self,
        input: &AppActionToastInput,
        sidebar_tabs: bool,
        narrow: bool,
    ) -> PlannedToast {
        plan_action_toast(input, sidebar_tabs, narrow)
    }

    /// `showActionToastWithKey(input, key)`.
    pub fn show_action_toast_with_key(
        &mut self,
        input: &AppActionToastInput,
        key: u64,
        sidebar_tabs: bool,
        narrow: bool,
    ) -> PlannedToast {
        self.latest_key = key;
        if key > self.next_key {
            self.next_key = key;
        }
        plan_action_toast(input, sidebar_tabs, narrow)
    }

    /// `showActionToast(input)`.
    pub fn show_action_toast(
        &mut self,
        input: &AppActionToastInput,
        sidebar_tabs: bool,
        narrow: bool,
    ) -> (u64, PlannedToast) {
        self.show(input, sidebar_tabs, narrow)
    }

    /// `undoArchive(id, reopen, key)`.
    pub fn undo_archive(
        &mut self,
        id: &str,
        reopen: bool,
        key: u64,
        sidebar_tabs: bool,
        narrow: bool,
        archive: &mut dyn FnMut(&str) -> bool,
        still_visible: &dyn Fn(&str) -> bool,
        notify_destroyed: &mut dyn FnMut(&str),
        restore: &mut dyn FnMut(&str) -> bool,
        dismiss: &mut dyn FnMut(u64),
    ) -> Option<PlannedToast> {
        if reopen {
            archive(id);
            if still_visible(id) {
                return None;
            }
            notify_destroyed(id);
            if self.latest_key != key {
                return None;
            }
            let (_, planned) = self.show_action_toast(
                &AppActionToastInput::Archive { id: id.to_string(), reopen: false },
                sidebar_tabs,
                narrow,
            );
            return Some(planned);
        }
        if restore(id) {
            dismiss(key);
        }
        None
    }

    /// `undoAdminBatch(direction, ids, key)`.
    pub fn undo_admin_batch(
        &mut self,
        direction: &str,
        ids: &[String],
        key: u64,
        sidebar_tabs: bool,
        narrow: bool,
        run_batch: &mut dyn FnMut(&'static str, &[String]) -> Option<(usize, usize)>,
    ) -> Option<PlannedToast> {
        let next_dir = undo_batch_direction(direction);
        let (succeeded, failed) = run_batch(next_dir, ids)?;
        if self.latest_key != key {
            return None;
        }
        let (_, planned) = self.show_action_toast(
            &AppActionToastInput::AdminBatch {
                direction: next_dir.to_string(),
                succeeded,
                failed,
            },
            sidebar_tabs,
            narrow,
        );
        Some(planned)
    }

    /// `archiveSessionWithToast(id)`.
    pub fn archive_session_with_toast(
        &mut self,
        id: &str,
        sidebar_tabs: bool,
        narrow: bool,
        archive: &mut dyn FnMut(&str),
        still_visible: &dyn Fn(&str) -> bool,
        notify_destroyed: &mut dyn FnMut(&str),
    ) -> Option<(u64, PlannedToast)> {
        archive(id);
        if still_visible(id) {
            return None;
        }
        notify_destroyed(id);
        Some(self.show_action_toast(
            &AppActionToastInput::Archive { id: id.to_string(), reopen: false },
            sidebar_tabs,
            narrow,
        ))
    }

    /// `deleteWorktreeSessionWithToast(id, title, path, branch)`.
    pub fn delete_worktree_session_with_toast(
        &mut self,
        id: &str,
        confirmed: bool,
        directory_missing: bool,
        worktree_failed: bool,
        sidebar_tabs: bool,
        narrow: bool,
        on_failure: &mut dyn FnMut(&str),
        on_reload_worktrees: &mut dyn FnMut(),
    ) -> (bool, Option<(u64, PlannedToast)>) {
        if !confirmed {
            return (!directory_missing, None);
        }
        if worktree_failed {
            on_failure(id);
            on_reload_worktrees();
            return (true, None);
        }
        on_reload_worktrees();
        (true, Some(self.show_action_toast(&AppActionToastInput::Delete, sidebar_tabs, narrow)))
    }

    /// `deleteSessionWithToast(id)`.
    pub fn delete_session_with_toast(
        &mut self,
        id: &str,
        confirmed: bool,
        deleted: bool,
        sidebar_tabs: bool,
        narrow: bool,
    ) -> Option<(u64, PlannedToast)> {
        let _ = id;
        if !confirmed || !deleted {
            return None;
        }
        Some(self.show_action_toast(&AppActionToastInput::Delete, sidebar_tabs, narrow))
    }

    /// `restoreSessionWithToast(id)`.
    pub fn restore_session_with_toast(
        &mut self,
        id: &str,
        restored: bool,
        sidebar_tabs: bool,
        narrow: bool,
    ) -> Option<(u64, PlannedToast)> {
        if !restored {
            return None;
        }
        Some(self.show_action_toast(
            &AppActionToastInput::Archive { id: id.to_string(), reopen: true },
            sidebar_tabs,
            narrow,
        ))
    }

    /// `exportSessionWithToast(id)`.
    pub fn export_session_with_toast(
        &mut self,
        is_desktop: bool,
        sidebar_tabs: bool,
        narrow: bool,
        run_export: &mut dyn FnMut() -> bool,
    ) -> Option<(u64, PlannedToast)> {
        let key = self.begin_export()?;
        let ok = run_export();
        self.finish_export();
        if ok && !is_desktop {
            let planned = self.show_action_toast_with_key(
                &AppActionToastInput::Export { state: "done".to_string() },
                key,
                sidebar_tabs,
                narrow,
            );
            return Some((key, planned));
        }
        None
    }
}

pub fn create_session_toasts() -> ActionToastState {
    ActionToastState::default()
}

pub fn use_session_toasts() -> ActionToastState {
    create_session_toasts()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn plans_toast_options_for_each_input_kind() {
        let archive = plan_action_toast(&AppActionToastInput::Archive { id: "s1".into(), reopen: false }, true, false);
        assert_eq!(archive.layout, "bar");
        assert_eq!(archive.body_keys, vec!["sidebar.completeToastLead", "sidebar.archiveToastUndo"]);
        let narrow = plan_action_toast(&AppActionToastInput::Archive { id: "s1".into(), reopen: false }, false, true);
        assert_eq!(narrow.body_keys, vec!["sidebar.archiveToastUndo"]);
        let wide = plan_action_toast(&AppActionToastInput::Archive { id: "s1".into(), reopen: true }, false, false);
        assert_eq!(wide.body_keys.len(), 4);

        let batch = plan_action_toast(&AppActionToastInput::AdminBatch { direction: "archive".into(), succeeded: 3, failed: 1 }, false, false);
        assert_eq!(batch.title.as_deref(), Some("admin.batchDoneToastadmin.batchFailedSuffix"));
        let export_running = plan_action_toast(&AppActionToastInput::Export { state: "running".into() }, false, false);
        assert!(export_running.running);
        assert_eq!(export_running.duration, Some(60000));
        let export_done = plan_action_toast(&AppActionToastInput::Export { state: "done".into() }, false, false);
        assert_eq!(export_done.variant, Some("success"));
        assert_eq!(export_done.duration, Some(4000));
        let attach = plan_action_toast(&AppActionToastInput::AttachmentOpen { name: "a.pdf".into() }, false, false);
        assert_eq!(attach.title.as_deref(), Some("composer.attachmentOpenUnsupported:a.pdf"));
        let delete = plan_action_toast(&AppActionToastInput::Delete, false, false);
        assert_eq!(delete.title.as_deref(), Some("sidebar.deleteToast"));
        assert_eq!(undo_batch_direction("archive"), "archive");
        assert_eq!(undo_batch_direction("restore"), "restore");
    }

    #[core::prelude::v1::test]
    fn tracks_latest_toast_and_export_guard() {
        let mut state = ActionToastState::default();
        let (key, _) = state.show(&AppActionToastInput::Delete, false, false);
        assert_eq!(key, 1);
        assert_eq!(state.latest_key, 1);
        state.on_dismiss(999);
        assert_eq!(state.latest_key, 1);
        state.on_dismiss(1);
        assert_eq!(state.latest_key, 0);
        let Some(key) = state.begin_export() else { panic!("first export allowed") };
        assert!(state.begin_export().is_none());
        state.finish_export();
        assert!(state.begin_export().is_some());
        assert_eq!(key, 2);
    }
}
