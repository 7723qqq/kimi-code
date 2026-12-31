//! Port of `packages/app-client/src/composables/useAttachmentUpload.ts`.
//!
//! The TS composable wires DOM paste/drag events to the composer. Rust keeps
//! the pure logic: stored-draft validation, the size bucket, paste/drop run
//! grouping, pasted-blob renaming, the window drag-depth counter and the
//! deferred-draft adopt check.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::client::attachments_to_content::PromptAttachment;
use crate::packages::app_core::src::lib::storage::attachment_draft_storage_key;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useAttachmentUpload.ts";
pub const TS_LINES: usize = 351;

pub const TS_FUNCTIONS: &[&str] = &["useAttachmentUpload"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("AttachmentUploadDeps", "interface"), ("useAttachmentUpload", "function")];

pub const MAX_TRACKED_FILES: usize = 100;
const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistedAttachmentDraft {
    pub fileId: String,
    pub kind: String,
    pub name: String,
    pub mediaType: Option<String>,
    pub size: Option<f64>,
    pub sessionId: Option<String>,
}

impl PersistedAttachmentDraft {
    pub fn to_prompt_attachment(&self) -> PromptAttachment {
        PromptAttachment {
            client_id: None,
            file_id: self.fileId.clone(),
            kind: self.kind.clone(),
            session_id: self.sessionId.clone(),
            name: Some(self.name.clone()),
            media_type: self.mediaType.clone(),
            size: self.size,
            media_ordinal: None,
        }
    }
}

/// `readStoredDraft`: array entries with a non-empty string fileId and a
/// known kind; the name falls back to the kind. Empty results are null.
pub fn read_stored_draft(stored: &serde_json::Value) -> Option<Vec<PersistedAttachmentDraft>> {
    let entries = stored.as_array()?;
    if entries.is_empty() {
        return None;
    }
    let mut valid = Vec::new();
    for entry in entries {
        let Some(record) = entry.as_object() else {
            continue;
        };
        let Some(file_id) = record.get("fileId").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty()) else {
            continue;
        };
        let kind = record.get("kind").and_then(serde_json::Value::as_str).unwrap_or("");
        if !matches!(kind, "image" | "video" | "file") {
            continue;
        }
        let name = record
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(kind)
            .to_string();
        valid.push(PersistedAttachmentDraft {
            fileId: file_id.to_string(),
            kind: kind.to_string(),
            name,
            mediaType: record.get("mediaType").and_then(serde_json::Value::as_str).map(str::to_string),
            size: record.get("size").and_then(serde_json::Value::as_f64),
            sessionId: record.get("sessionId").and_then(serde_json::Value::as_str).map(str::to_string),
        });
    }
    if valid.is_empty() { None } else { Some(valid) }
}

/// Where a stored attachment draft lives (`kimi-web.attachment-draft.<scope>`).
pub fn draft_storage_key(session_id: &str) -> String {
    attachment_draft_storage_key(if session_id.is_empty() { None } else { Some(session_id) })
}

/// `attachmentSizeBucket` for telemetry.
pub fn attachment_size_bucket(size: f64) -> &'static str {
    if size < MB {
        "<1mb"
    } else if size < 10.0 * MB {
        "1-10mb"
    } else if size < 50.0 * MB {
        "10-50mb"
    } else {
        "50mb+"
    }
}

/// The telemetry payload for one accepted file.
pub fn attachment_added_payload(via: &str, file_type: &str, file_size: f64, files_len: usize) -> serde_json::Value {
    serde_json::json!({
        "via": via,
        "kind": attachment_kind(file_type),
        "size_bucket": attachment_size_bucket(file_size),
        "count": files_len.min(MAX_TRACKED_FILES),
    })
}

/// TS `attachmentKind`: model-supported images, then video, then file.
pub fn attachment_kind(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or("").trim().to_lowercase();
    if crate::packages::app_core::src::lib::media_mime::is_model_supported_image_mime(&base) {
        return "image";
    }
    if base.starts_with("video/") {
        return "video";
    }
    "file"
}

/// One pasted/dropped item, resolved by the caller's partition helpers.
#[derive(Clone, Debug, PartialEq)]
pub enum RoutedItem {
    Folder(String),
    File(String),
}

/// A run of consecutive files flushed together, with the coordinates taken
/// only for the first run (later runs lose `at`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemRuns {
    pub file_runs: Vec<Vec<String>>,
    pub folder_paths: Vec<String>,
}

/// `routeDroppedItems` / paste grouping: folders flush the pending file run.
pub fn group_items(items: &[RoutedItem], consumes_files: bool) -> ItemRuns {
    let mut runs = ItemRuns::default();
    let mut file_run: Vec<String> = Vec::new();
    for item in items {
        match item {
            RoutedItem::Folder(path) => {
                if !file_run.is_empty() {
                    runs.file_runs.push(std::mem::take(&mut file_run));
                }
                runs.folder_paths.push(path.clone());
            }
            RoutedItem::File(name) if consumes_files => file_run.push(name.clone()),
            RoutedItem::File(_) => {}
        }
    }
    if !file_run.is_empty() {
        runs.file_runs.push(file_run);
    }
    runs
}

/// `renamePastedBlobs`: extension-less nameless pastes get a timestamped name
/// using the subtype (or `png`).
pub fn rename_pasted_blob(name: &str, file_type: &str, resolved_path: Option<&str>, now_ms: u64) -> Option<String> {
    if name.contains('.') || resolved_path.is_some() {
        return None;
    }
    let ext = file_type.split('/').nth(1).filter(|ext| !ext.is_empty()).unwrap_or("png");
    Some(format!("paste-{now_ms}.{ext}"))
}

/// `windowDragDepth` counter for enter/leave pairs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowDragDepth {
    depth: u32,
    pub is_drag_over: bool,
}

impl WindowDragDepth {
    pub fn enter(&mut self) {
        self.depth += 1;
        self.is_drag_over = true;
    }

    pub fn leave(&mut self) -> bool {
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            self.is_drag_over = false;
        }
        self.is_drag_over
    }

    pub fn reset(&mut self) {
        self.depth = 0;
        self.is_drag_over = false;
    }

    pub fn depth(&self) -> u32 {
        self.depth
    }
}

/// `adoptStoredDrafts`: only the deferred session's drafts are adopted.
pub fn should_adopt_stored_drafts(deferred_sid: Option<&str>, current_session: Option<&str>) -> bool {
    deferred_sid == Some(current_session.unwrap_or(""))
}

/// `handleDrop` / window drop: whether the event is consumed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DropConsumption {
    pub prevent_default: bool,
    pub stop_propagation: bool,
}

/// `handleDrop` consumption: folders or consumable files prevent default
/// (and stop propagation for the element-targeted drop).
pub fn drop_consumption(folder_paths: usize, consumes_files: bool, window_level: bool) -> DropConsumption {
    let prevent_default = folder_paths > 0 || consumes_files;
    DropConsumption { prevent_default, stop_propagation: !window_level && prevent_default }
}

pub fn window_drag_has_files(item_kinds: &[&str]) -> bool {
    item_kinds.iter().any(|kind| *kind == "file")
}

pub fn drop_surface_hidden(visible: Option<bool>) -> bool {
    visible == Some(false)
}

pub fn reset_all_drag_over(depth: &mut WindowDragDepth) {
    depth.reset();
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentUploadFile {
    pub name: String,
    pub mime_type: String,
    pub size: f64,
    pub resolved_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentInputContext {
    pub source: String,
    pub client_x: Option<f64>,
    pub client_y: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentTrackedEvent {
    pub event: String,
    pub payload: serde_json::Value,
}

pub trait AttachmentUploadDeps {
    fn has_upload_image(&self) -> bool;
    fn session_id(&self) -> Option<String>;
    fn paste_target(&self) -> &'static str {
        "editor"
    }
    fn window_drop_enabled(&self) -> bool {
        true
    }
    fn drop_surface_visible(&self) -> bool {
        true
    }
    fn load_stored_draft(&self, key: &str) -> Option<serde_json::Value>;
    fn remove_stored_draft(&mut self, key: &str);
    fn adopt_file_attachment(&mut self, draft: &PersistedAttachmentDraft);
    fn adopt_media_attachment(&mut self, draft: &PersistedAttachmentDraft);
    fn supports_batch_insert(&self) -> bool {
        false
    }
    fn insert_folder_paths(&mut self, paths: &[String]);
    fn insert_file_attachment(&mut self, file: &AttachmentUploadFile, ctx: &AttachmentInputContext) -> bool;
    fn insert_file_attachments(
        &mut self,
        files: &[AttachmentUploadFile],
        ctx: &AttachmentInputContext,
    ) -> Vec<bool> {
        let mut results = Vec::with_capacity(files.len());
        let mut seam_taken = false;
        for file in files {
            let item_ctx = if seam_taken {
                AttachmentInputContext {
                    source: ctx.source.clone(),
                    client_x: None,
                    client_y: None,
                }
            } else {
                ctx.clone()
            };
            let ok = self.insert_file_attachment(file, &item_ctx);
            if ok {
                seam_taken = true;
            }
            results.push(ok);
        }
        results
    }
    fn track(&mut self, event: &str, payload: serde_json::Value);
    fn trigger_file_picker(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAttachmentUploadDeps {
    pub active_session: Option<String>,
    pub drafts: std::collections::BTreeMap<String, serde_json::Value>,
    pub picker_calls: u64,
}

impl AttachmentUploadDeps for DesktopAttachmentUploadDeps {
    fn has_upload_image(&self) -> bool { false }
    fn session_id(&self) -> Option<String> { self.active_session.clone() }
    fn load_stored_draft(&self, key: &str) -> Option<serde_json::Value> { self.drafts.get(key).cloned() }
    fn remove_stored_draft(&mut self, key: &str) { self.drafts.remove(key); }
    fn adopt_file_attachment(&mut self, _draft: &PersistedAttachmentDraft) {}
    fn adopt_media_attachment(&mut self, _draft: &PersistedAttachmentDraft) {}
    fn insert_folder_paths(&mut self, _paths: &[String]) {}
    fn insert_file_attachment(&mut self, _file: &AttachmentUploadFile, _ctx: &AttachmentInputContext) -> bool { false }
    fn track(&mut self, event: &str, payload: serde_json::Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
    fn trigger_file_picker(&mut self) { self.picker_calls += 1; }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentUploadController {
    pub drag_depth: WindowDragDepth,
    pub deferred_drafts: Option<(String, Vec<PersistedAttachmentDraft>)>,
    pub window_drop_registered: bool,
    pub mounted: bool,
}

impl AttachmentUploadController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_drag_over(&self) -> bool {
        self.drag_depth.is_drag_over
    }

    pub fn read_stored_draft(&self, deps: &dyn AttachmentUploadDeps, sid: &str) -> Option<Vec<PersistedAttachmentDraft>> {
        let key = draft_storage_key(sid);
        let stored = deps.load_stored_draft(&key)?;
        read_stored_draft(&stored)
    }

    pub fn adopt_drafts(&self, deps: &mut dyn AttachmentUploadDeps, drafts: &[PersistedAttachmentDraft]) {
        for att in drafts {
            if att.kind == "file" {
                deps.adopt_file_attachment(att);
            } else {
                deps.adopt_media_attachment(att);
            }
        }
    }

    pub fn hydrate_draft(&mut self, deps: &mut dyn AttachmentUploadDeps, sid: &str) {
        let Some(stored) = self.read_stored_draft(deps, sid) else {
            return;
        };
        self.deferred_drafts = Some((sid.to_string(), stored));
        deps.remove_stored_draft(&draft_storage_key(sid));
    }

    pub fn adopt_stored_drafts(&mut self, deps: &mut dyn AttachmentUploadDeps) {
        let Some((deferred_sid, drafts)) = self.deferred_drafts.take() else {
            return;
        };
        let current = deps.session_id();
        if !should_adopt_stored_drafts(Some(&deferred_sid), current.as_deref()) {
            return;
        }
        self.adopt_drafts(deps, &drafts);
    }

    pub fn route_files(
        &self,
        deps: &mut dyn AttachmentUploadDeps,
        files: &[AttachmentUploadFile],
        via: &str,
        source: &str,
        at: Option<(f64, f64)>,
    ) {
        if !deps.has_upload_image() || files.is_empty() {
            return;
        }
        let ctx = AttachmentInputContext {
            source: source.to_string(),
            client_x: at.map(|(x, _)| x),
            client_y: at.map(|(_, y)| y),
        };
        let accepted = deps.insert_file_attachments(files, &ctx);
        for (index, file) in files.iter().enumerate() {
            if accepted.get(index).copied() == Some(true) {
                deps.track(
                    "attachment_added",
                    attachment_added_payload(via, &file.mime_type, file.size, files.len()),
                );
            }
        }
    }

    pub fn open_file_picker(&self, deps: &mut dyn AttachmentUploadDeps) {
        deps.trigger_file_picker();
    }

    pub fn add_files(&self, deps: &mut dyn AttachmentUploadDeps, files: &[AttachmentUploadFile]) {
        self.route_files(deps, files, "screenshot", "screenshot", None);
    }

    pub fn handle_file_input_change(&self, deps: &mut dyn AttachmentUploadDeps, files: &[AttachmentUploadFile]) {
        self.route_files(deps, files, "click", "picker", None);
    }

    pub fn rename_pasted_blobs(&self, files: &[AttachmentUploadFile], now_ms: u64) -> Vec<AttachmentUploadFile> {
        files
            .iter()
            .map(|file| match rename_pasted_blob(&file.name, &file.mime_type, file.resolved_path.as_deref(), now_ms) {
                Some(new_name) => AttachmentUploadFile {
                    name: new_name,
                    ..file.clone()
                },
                None => file.clone(),
            })
            .collect()
    }

    pub fn handle_document_paste(
        &self,
        deps: &mut dyn AttachmentUploadDeps,
        items: &[(Option<String>, Option<AttachmentUploadFile>)],
        now_ms: u64,
    ) -> bool {
        let paste_target = deps.paste_target();
        if paste_target == "ignore" {
            return false;
        }
        let has_files = items.iter().any(|(_, f)| f.is_some());
        let has_folders = items.iter().any(|(folder, _)| folder.is_some());
        let consumes_files = has_files && deps.has_upload_image();
        let prevent_default = has_folders || consumes_files;
        let source = if paste_target == "editor" { "paste-editor" } else { "paste-composer" };
        let mut file_run: Vec<AttachmentUploadFile> = Vec::new();
        for (folder, file) in items {
            if let Some(path) = folder {
                if !file_run.is_empty() {
                    let renamed = self.rename_pasted_blobs(&file_run, now_ms);
                    self.route_files(deps, &renamed, "paste", source, None);
                    file_run.clear();
                }
                deps.insert_folder_paths(std::slice::from_ref(path));
            } else if let (true, Some(f)) = (consumes_files, file) {
                file_run.push(f.clone());
            }
        }
        if !file_run.is_empty() {
            let renamed = self.rename_pasted_blobs(&file_run, now_ms);
            self.route_files(deps, &renamed, "paste", source, None);
        }
        prevent_default
    }

    pub fn route_dropped_items(
        &self,
        deps: &mut dyn AttachmentUploadDeps,
        items: &[(Option<String>, Option<AttachmentUploadFile>)],
        at: (f64, f64),
        consumes_files: bool,
    ) {
        let mut file_run: Vec<AttachmentUploadFile> = Vec::new();
        let mut coords: Option<(f64, f64)> = Some(at);
        for (folder, file) in items {
            if let Some(path) = folder {
                if !file_run.is_empty() {
                    self.route_files(deps, &file_run, "drop", "drop", coords);
                    file_run.clear();
                }
                deps.insert_folder_paths(std::slice::from_ref(path));
                coords = None;
            } else if let (true, Some(f)) = (consumes_files, file) {
                file_run.push(f.clone());
            }
        }
        if !file_run.is_empty() {
            self.route_files(deps, &file_run, "drop", "drop", coords);
        }
    }

    pub fn handle_drag_over(&mut self, deps: &dyn AttachmentUploadDeps, item_kinds: &[&str]) -> DropConsumption {
        if !deps.has_upload_image() || !window_drag_has_files(item_kinds) {
            return DropConsumption::default();
        }
        self.drag_depth.is_drag_over = true;
        DropConsumption {
            prevent_default: true,
            stop_propagation: true,
        }
    }

    pub fn handle_drag_leave(&mut self) {
        self.drag_depth.is_drag_over = false;
    }

    pub fn handle_drop(
        &mut self,
        deps: &mut dyn AttachmentUploadDeps,
        items: &[(Option<String>, Option<AttachmentUploadFile>)],
        at: (f64, f64),
    ) -> DropConsumption {
        reset_all_drag_over(&mut self.drag_depth);
        let folder_count = items.iter().filter(|(f, _)| f.is_some()).count();
        let consumes_files = deps.has_upload_image();
        self.route_dropped_items(deps, items, at, consumes_files);
        drop_consumption(folder_count, consumes_files, false)
    }

    pub fn handle_window_drag_enter(&mut self, deps: &dyn AttachmentUploadDeps, item_kinds: &[&str]) -> bool {
        if drop_surface_hidden(Some(deps.drop_surface_visible()))
            || !deps.has_upload_image()
            || !window_drag_has_files(item_kinds)
        {
            return false;
        }
        self.drag_depth.enter();
        true
    }

    pub fn handle_window_drag_over(&self, deps: &dyn AttachmentUploadDeps, item_kinds: &[&str]) -> bool {
        !drop_surface_hidden(Some(deps.drop_surface_visible()))
            && deps.has_upload_image()
            && window_drag_has_files(item_kinds)
    }

    pub fn handle_window_drag_leave(&mut self, deps: &dyn AttachmentUploadDeps, item_kinds: &[&str]) {
        if !deps.has_upload_image() || !window_drag_has_files(item_kinds) {
            return;
        }
        self.drag_depth.leave();
    }

    pub fn handle_window_drop(
        &mut self,
        deps: &mut dyn AttachmentUploadDeps,
        items: &[(Option<String>, Option<AttachmentUploadFile>)],
        at: (f64, f64),
    ) -> DropConsumption {
        reset_all_drag_over(&mut self.drag_depth);
        if drop_surface_hidden(Some(deps.drop_surface_visible())) {
            return DropConsumption::default();
        }
        let folder_count = items.iter().filter(|(f, _)| f.is_some()).count();
        let consumes_files = deps.has_upload_image();
        self.route_dropped_items(deps, items, at, consumes_files);
        drop_consumption(folder_count, consumes_files, true)
    }

    pub fn reset_drag_over(&mut self) {
        self.drag_depth.reset();
    }

    pub fn mount(&mut self, deps: &mut dyn AttachmentUploadDeps) {
        self.mounted = true;
        self.window_drop_registered = deps.window_drop_enabled();
        let sid = deps.session_id().unwrap_or_default();
        self.hydrate_draft(deps, &sid);
    }

    pub fn unmount(&mut self) {
        self.mounted = false;
        self.window_drop_registered = false;
        self.drag_depth.reset();
    }
}

pub fn use_attachment_upload() -> AttachmentUploadController {
    AttachmentUploadController::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_stored_drafts() {
        assert_eq!(read_stored_draft(&json!([])), None);
        assert_eq!(read_stored_draft(&json!({})), None);
        let stored = json!([
            { "fileId": "f1", "kind": "image", "name": "", "size": 3, "sessionId": "s1" },
            { "fileId": "", "kind": "image" },
            { "fileId": "f2", "kind": "audio" },
            serde_json::Value::Null,
        ]);
        let valid = read_stored_draft(&stored).unwrap();
        assert_eq!(valid.len(), 1);
        assert_eq!(valid[0].name, "image");
        assert_eq!(valid[0].size, Some(3.0));
        assert_eq!(valid[0].sessionId.as_deref(), Some("s1"));
        let attachment = valid[0].to_prompt_attachment();
        assert_eq!(attachment.file_id, "f1");
        assert_eq!(draft_storage_key(""), "kimi-web.attachment-draft.__new__");
        assert_eq!(draft_storage_key("s1"), "kimi-web.attachment-draft.s1");
    }

    #[core::prelude::v1::test]
    fn buckets_sizes() {
        assert_eq!(attachment_size_bucket(0.0), "<1mb");
        assert_eq!(attachment_size_bucket(MB - 1.0), "<1mb");
        assert_eq!(attachment_size_bucket(MB), "1-10mb");
        assert_eq!(attachment_size_bucket(10.0 * MB - 1.0), "1-10mb");
        assert_eq!(attachment_size_bucket(10.0 * MB), "10-50mb");
        assert_eq!(attachment_size_bucket(50.0 * MB), "50mb+");
        let payload = attachment_added_payload("drop", "image/png", 2048.0, 150);
        assert_eq!(payload["count"], json!(100));
        assert_eq!(payload["size_bucket"], json!("<1mb"));
        assert_eq!(payload["kind"], json!("image"));
        assert_eq!(attachment_kind("video/mp4"), "video");
        assert_eq!(attachment_kind("application/pdf"), "file");
        assert_eq!(attachment_kind("IMAGE/WEBP; charset=binary"), "image");
    }

    #[core::prelude::v1::test]
    fn groups_items_into_runs() {
        let runs = group_items(
            &[
                RoutedItem::File("a".into()),
                RoutedItem::File("b".into()),
                RoutedItem::Folder("/dir".into()),
                RoutedItem::File("c".into()),
            ],
            true,
        );
        assert_eq!(runs.file_runs, vec![vec!["a".to_string(), "b".to_string()], vec!["c".to_string()]]);
        assert_eq!(runs.folder_paths, vec!["/dir".to_string()]);
        let no_files = group_items(&[RoutedItem::File("a".into())], false);
        assert!(no_files.file_runs.is_empty());
        assert!(group_items(&[], true).file_runs.is_empty());
    }

    #[core::prelude::v1::test]
    fn renames_blobs_and_tracks_drag_depth() {
        assert_eq!(rename_pasted_blob("image", "image/png", None, 1234), Some("paste-1234.png".to_string()));
        assert_eq!(rename_pasted_blob("image", "image/webp", None, 5), Some("paste-5.webp".to_string()));
        assert_eq!(rename_pasted_blob("image", "image", None, 5), Some("paste-5.png".to_string()));
        assert_eq!(rename_pasted_blob("photo.png", "image/png", None, 5), None);
        assert_eq!(rename_pasted_blob("image", "image/png", Some("/p"), 5), None);

        let mut depth = WindowDragDepth::default();
        depth.enter();
        depth.enter();
        assert_eq!(depth.depth(), 2);
        assert!(depth.leave());
        assert!(depth.is_drag_over);
        assert!(!depth.leave());
        assert!(!depth.is_drag_over);
        depth.enter();
        depth.reset();
        assert_eq!(depth.depth(), 0);
    }

    #[core::prelude::v1::test]
    fn decides_adoption_and_drop_consumption() {
        assert!(should_adopt_stored_drafts(Some("s1"), Some("s1")));
        assert!(should_adopt_stored_drafts(Some(""), None));
        assert!(!should_adopt_stored_drafts(Some("s1"), Some("s2")));
        assert!(!should_adopt_stored_drafts(None, Some("s1")));

        assert_eq!(drop_consumption(1, false, false), DropConsumption { prevent_default: true, stop_propagation: true });
        assert_eq!(drop_consumption(0, true, true), DropConsumption { prevent_default: true, stop_propagation: false });
        assert_eq!(drop_consumption(0, false, true), DropConsumption::default());
    }

    #[core::prelude::v1::test]
    fn checks_window_drag_files_drop_surface_and_resets_drag_over() {
        assert!(window_drag_has_files(&["text", "file"]));
        assert!(!window_drag_has_files(&["text", "string"]));
        assert!(drop_surface_hidden(Some(false)));
        assert!(!drop_surface_hidden(Some(true)));
        assert!(!drop_surface_hidden(None));
        let mut depth = WindowDragDepth::default();
        depth.enter();
        reset_all_drag_over(&mut depth);
        assert_eq!(depth.depth(), 0);
        assert!(!depth.is_drag_over);
    }
}
