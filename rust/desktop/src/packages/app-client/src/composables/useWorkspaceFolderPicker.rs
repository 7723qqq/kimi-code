//! Port of `packages/app-client/src/composables/useWorkspaceFolderPicker.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::mpsc::{channel, Receiver, Sender};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceFolderPicker.ts";
pub const TS_LINES: usize = 47;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceFolderPickerRequest {
    pub host_id: Option<String>,
    pub default_path: Option<String>,
    pub multiple: bool,
}

pub struct WorkspaceFolderPicker {
    pub request: Option<WorkspaceFolderPickerRequest>,
    resolver: Option<Sender<Vec<String>>>,
}

impl WorkspaceFolderPicker {
    pub fn new() -> Self {
        Self { request: None, resolver: None }
    }

    pub fn pick_workspace_folders(&mut self, options: Option<WorkspaceFolderPickerRequest>) -> Receiver<Vec<String>> {
        let req = options.unwrap_or(WorkspaceFolderPickerRequest {
            host_id: None,
            default_path: None,
            multiple: true,
        });
        self.request = Some(req);
        let (tx, rx) = channel();
        self.resolver = Some(tx);
        rx
    }

    pub fn pick_remote_workspace_dirs(&mut self, host_id: &str, default_path: &str) -> Receiver<Vec<String>> {
        self.pick_workspace_folders(Some(WorkspaceFolderPickerRequest {
            host_id: Some(host_id.to_string()),
            default_path: Some(default_path.to_string()),
            multiple: true,
        }))
    }

    pub fn complete_workspace_folder_picker(&mut self, paths: Vec<String>) {
        let resolver = self.resolver.take();
        self.request = None;
        if let Some(tx) = resolver {
            let _ = tx.send(paths);
        }
    }

    pub fn cancel_workspace_folder_picker(&mut self) {
        self.complete_workspace_folder_picker(Vec::new());
    }
}

impl Default for WorkspaceFolderPicker {
    fn default() -> Self { Self::new() }
}

pub fn pick_workspace_folders(options: Option<WorkspaceFolderPickerRequest>) -> (WorkspaceFolderPickerRequest, Receiver<Vec<String>>) {
    let req = options.unwrap_or(WorkspaceFolderPickerRequest { host_id: None, default_path: None, multiple: true });
    let (_tx, rx) = channel();
    (req, rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_request_and_resolves_paths() {
        let (req, _rx) = pick_workspace_folders(None);
        assert!(req.multiple);
        assert!(req.host_id.is_none());
        let mut picker = WorkspaceFolderPicker::new();
        let rx = picker.pick_remote_workspace_dirs("h", "/home");
        assert_eq!(picker.request.as_ref().unwrap().host_id.as_deref(), Some("h"));
        picker.complete_workspace_folder_picker(vec!["/a".into()]);
        assert!(picker.request.is_none());
        assert_eq!(rx.recv().unwrap(), vec!["/a".to_string()]);
        let rx2 = picker.pick_workspace_folders(None);
        picker.cancel_workspace_folder_picker();
        assert!(rx2.recv().unwrap().is_empty());
    }
}