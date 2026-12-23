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
}
