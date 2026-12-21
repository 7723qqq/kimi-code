use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use serde_json::{json, Value};

use crate::packages::app_client::src::lib::composerAttachmentStore::{
    create_object_url, AttachmentBlob, AttachmentPatch, ComposerAttachmentStore, Patch,
};
use crate::packages::app_composer::src::features::attachment::entry::{AttachmentKind, AttachmentRemoteSource};

pub const TS_SOURCE: &str = "packages/app-client/src/lib/browserScreenshotRecovery.ts";
pub const TS_LINES: usize = 92;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserScreenshotAsset {
    pub data: String,
    pub mime_type: String,
    pub name: String,
    pub size: f64,
}

pub fn atob(input: &str) -> Result<Vec<u8>, ()> {
    let mut cleaned: Vec<u8> = Vec::new();
    for ch in input.chars() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if (ch as u32) > 0x7f {
            return Err(());
        }
        cleaned.push(ch as u8);
    }
    if cleaned.len() % 4 == 1 {
        return Err(());
    }
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut bytes = Vec::with_capacity(cleaned.len() / 4 * 3);
    let mut index = 0;
    let mut finished = false;
    while index < cleaned.len() {
        let remaining = cleaned.len() - index;
        let chunk_len = remaining.min(4);
        let chunk = &cleaned[index..index + chunk_len];
        let mut padding = 0;
        while padding < chunk.len() && chunk[chunk.len() - 1 - padding] == b'=' {
            padding += 1;
        }
        if padding > 0 && (chunk_len != 4 || padding > 2) {
            return Err(());
        }
        if finished && chunk_len > 0 {
            return Err(());
        }
        if padding > 0 {
            finished = true;
        }
        let data_len = chunk_len - padding;
        let mut values = [0u8; 4];
        for i in 0..data_len {
            values[i] = value(chunk[i]).ok_or(())?;
        }
        if data_len == 0 {
            return Err(());
        }
        if data_len < 2 {
            return Err(());
        }
        bytes.push((values[0] << 2) | (values[1] >> 4));
        if data_len >= 3 {
            bytes.push(((values[1] & 0x0f) << 4) | (values[2] >> 2));
        }
        if data_len == 4 {
            bytes.push(((values[2] & 0x03) << 6) | values[3]);
        }
        if padding > 0 && data_len == 3 && padding != 1 {
            return Err(());
        }
        if padding > 0 && data_len == 2 && padding != 2 {
            return Err(());
        }
        index += chunk_len;
    }
    Ok(bytes)
}

pub fn browser_screenshot_file(asset: &BrowserScreenshotAsset) -> Result<AttachmentBlob, String> {
    if asset.mime_type != "image/png" || asset.data.encode_utf16().count() > 14 * 1024 * 1024 {
        return Err("Invalid browser screenshot".to_string());
    }
    let binary = atob(&asset.data).map_err(|_| "Invalid browser screenshot".to_string())?;
    if binary.len() as f64 != asset.size || binary.is_empty() || binary.len() > 10 * 1024 * 1024 {
        return Err("Invalid browser screenshot size".to_string());
    }
    Ok(AttachmentBlob::file(binary, &asset.name, &asset.mime_type))
}

pub type ReadAssetFn = Rc<dyn Fn(&str) -> Result<BrowserScreenshotAsset, String>>;
pub type ReadRemoteFn = Rc<dyn Fn(&AttachmentRemoteSource, &crate::packages::app_client::src::lib::composerAttachmentStore::AbortSignalHandle) -> Result<AttachmentBlob, String>>;
pub type PatchFn = Rc<dyn Fn(AttachmentPatch)>;
pub type UploadFn = Rc<dyn Fn(&AttachmentBlob, &str)>;

#[derive(Clone, Default)]
pub struct BrowserScreenshotSources {
    pub read_asset: Option<ReadAssetFn>,
    pub read_remote: Option<ReadRemoteFn>,
}

pub struct BrowserScreenshotRecoverOptions {
    pub scope: String,
    pub att_id: String,
    pub patch: PatchFn,
    pub upload: UploadFn,
    pub retry: bool,
    pub read_asset: Option<ReadAssetFn>,
    pub read_remote: Option<ReadRemoteFn>,
}

impl BrowserScreenshotRecoverOptions {
    pub fn new(scope: &str, att_id: &str, patch: PatchFn, upload: UploadFn) -> Self {
        Self {
            scope: scope.to_string(),
            att_id: att_id.to_string(),
            patch,
            upload,
            retry: false,
            read_asset: None,
            read_remote: None,
        }
    }

    pub fn with_sources(mut self, sources: BrowserScreenshotSources) -> Self {
        self.read_asset = sources.read_asset;
        self.read_remote = sources.read_remote;
        self
    }

    pub fn with_retry(mut self, retry: bool) -> Self {
        self.retry = retry;
        self
    }
}

pub struct BrowserScreenshotRecovery {
    store: ComposerAttachmentStore,
    attempted: RefCell<HashSet<String>>,
}

impl BrowserScreenshotRecovery {
    pub fn new(store: ComposerAttachmentStore) -> Self {
        Self { store, attempted: RefCell::new(HashSet::new()) }
    }

    pub fn reset_attempts(&self) {
        self.attempted.borrow_mut().clear();
    }

    fn can_recover_with_flags(&self, scope: &str, att_id: &str, has_remote: bool, has_asset: bool) -> bool {
        let Some(entry) = self.store.entry(scope, att_id) else {
            return false;
        };
        entry.purpose.as_deref() == Some("browser-screenshot")
            && entry.kind == AttachmentKind::Image
            && (self.store.source(scope, att_id).is_some()
                || (has_remote && self.store.remote_source(scope, att_id).is_some())
                || (has_asset && entry.browser_asset_id.is_some()))
    }

    pub fn can_recover(&self, scope: &str, att_id: &str, sources: &BrowserScreenshotSources) -> bool {
        self.can_recover_with_flags(scope, att_id, sources.read_remote.is_some(), sources.read_asset.is_some())
    }

    pub fn recover(&self, options: &BrowserScreenshotRecoverOptions) -> bool {
        let scope = options.scope.as_str();
        let att_id = options.att_id.as_str();
        let Some(entry) = self.store.entry(scope, att_id) else {
            return false;
        };
        if entry.purpose.as_deref() != Some("browser-screenshot")
            || entry.kind != AttachmentKind::Image
            || (entry.file_id.is_some() && (!options.retry || entry.error.is_none()))
            || self.store.upload_running(scope, att_id)
        {
            return false;
        }
        let existing = self.store.source(scope, att_id);
        if !self.can_recover_with_flags(scope, att_id, options.read_remote.is_some(), options.read_asset.is_some()) {
            return false;
        }
        let remote = self.store.remote_source(scope, att_id);
        let remote_json: Value = match &remote {
            Some(source) => json!({ "sessionId": source.session_id, "fileId": source.file_id }),
            None => Value::Null,
        };
        let attempt_key = serde_json::to_string(&json!([
            scope,
            att_id,
            entry.key,
            entry.browser_asset_id,
            remote_json
        ]))
        .unwrap_or_default();
        if !options.retry && self.attempted.borrow().contains(&attempt_key) {
            return false;
        }
        let Some(task) = self.store.begin_upload(scope, att_id) else {
            return false;
        };
        let is_current = || -> bool {
            if task.signal.is_aborted() || !self.store.upload_is_current(scope, att_id, task.generation) {
                return false;
            }
            match self.store.entry(scope, att_id) {
                Some(current) => current.key == entry.key && current.browser_asset_id == entry.browser_asset_id,
                None => false,
            }
        };
        let mut initial_patch = AttachmentPatch::default();
        initial_patch.uploading = Patch::Set(true);
        initial_patch.upload_progress = Patch::Set(None);
        initial_patch.error = Patch::Set(None);
        (options.patch)(initial_patch);
        let mut loaders: Vec<Box<dyn Fn() -> Result<AttachmentBlob, String>>> = Vec::new();
        if let (Some(remote_source), Some(read_remote)) = (&remote, &options.read_remote) {
            let read_remote = read_remote.clone();
            let remote_source = remote_source.clone();
            let signal = task.signal.clone();
            loaders.push(Box::new(move || read_remote(&remote_source, &signal)));
        }
        if let (Some(asset_id), Some(read_asset)) = (&entry.browser_asset_id, &options.read_asset) {
            let read_asset = read_asset.clone();
            let asset_id = asset_id.clone();
            loaders.push(Box::new(move || {
                let asset = read_asset(&asset_id)?;
                browser_screenshot_file(&asset)
            }));
        }
        let mut blob = existing;
        for load in &loaders {
            if blob.is_some() || !is_current() {
                break;
            }
            if let Ok(loaded) = load() {
                blob = Some(loaded);
            }
        }
        let succeeded = if let Some(blob) = blob {
            if !is_current() {
                false
            } else {
                self.store.set_source(scope, att_id, Some(blob.clone()));
                let preview_url = create_object_url(&blob);
                let mut ready_patch = AttachmentPatch::default();
                ready_patch.preview_url = Patch::Set(Some(preview_url));
                ready_patch.media_type = Patch::Set(Some(blob.r#type().to_string()));
                ready_patch.size = Patch::Set(Some(blob.size() as f64));
                ready_patch.file_id = Patch::Set(None);
                ready_patch.session_id = Patch::Set(None);
                (options.patch)(ready_patch);
                if !is_current() {
                    false
                } else {
                    (options.upload)(&blob, &entry.name);
                    self.attempted.borrow_mut().insert(attempt_key.clone());
                    true
                }
            }
        } else {
            if is_current() {
                self.attempted.borrow_mut().insert(attempt_key.clone());
                let mut interrupted = AttachmentPatch::default();
                interrupted.uploading = Patch::Set(false);
                interrupted.upload_progress = Patch::Set(None);
                interrupted.error = Patch::Set(Some("upload-interrupted".to_string()));
                (options.patch)(interrupted);
            }
            false
        };
        if is_current() {
            self.store.settle_upload(scope, att_id, task.generation);
        }
        succeeded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc as StdRc;

    fn screenshot_entry(store: &ComposerAttachmentStore) {
        let mut entry = AttachmentEntry::new("a1", "k1", AttachmentKind::Image, "shot.png");
        entry.purpose = Some("browser-screenshot".to_string());
        store.load("s1", &[entry]);
    }

    #[core::prelude::v1::test]
    fn browser_screenshot_file_validates_png_and_size() {
        let asset = BrowserScreenshotAsset {
            data: "aGVsbG8=".to_string(),
            mime_type: "image/png".to_string(),
            name: "shot.png".to_string(),
            size: 5.0,
        };
        let blob = browser_screenshot_file(&asset).unwrap();
        assert_eq!(blob.bytes, b"hello");
        assert_eq!(blob.r#type(), "image/png");
        assert_eq!(blob.name(), Some("shot.png"));
        let mut wrong = asset.clone();
        wrong.mime_type = "image/jpeg".to_string();
        assert_eq!(browser_screenshot_file(&wrong).unwrap_err(), "Invalid browser screenshot");
        let mut size = asset.clone();
        size.size = 4.0;
        assert_eq!(browser_screenshot_file(&size).unwrap_err(), "Invalid browser screenshot size");
    }

    #[core::prelude::v1::test]
    fn recover_uploads_source_and_retry_attempt_cache() {
        let store = ComposerAttachmentStore::new();
        screenshot_entry(&store);
        store.set_source("s1", "a1", Some(AttachmentBlob::new(vec![1, 2, 3], "image/png")));
        let patches: StdRc<StdRefCell<Vec<AttachmentPatch>>> = StdRc::new(StdRefCell::new(Vec::new()));
        let patch_log = patches.clone();
        let patch: PatchFn = StdRc::new(move |patch| {
            store_for_test_apply(&patch_log, &patch);
        });
        let uploads = StdRc::new(StdRefCell::new(Vec::new()));
        let upload_log = uploads.clone();
        let upload: UploadFn = StdRc::new(move |blob, name| {
            upload_log.borrow_mut().push((blob.size(), name.to_string()));
        });
        let store = ComposerAttachmentStore::new();
        screenshot_entry(&store);
        store.set_source("s1", "a1", Some(AttachmentBlob::new(vec![1, 2, 3], "image/png")));
        let recovery = BrowserScreenshotRecovery::new(store.clone());
        let options = BrowserScreenshotRecoverOptions::new("s1", "a1", patch, upload);
        assert!(recovery.recover(&options));
        assert_eq!(uploads.borrow().len(), 1);
        assert_eq!(uploads.borrow()[0], (3, "shot.png".to_string()));
        assert!(!recovery.recover(&options));
        assert!(recovery.recover(&BrowserScreenshotRecoverOptions::new(
            "s1",
            "a1",
            Rc::new(|_| {}),
            Rc::new(|_, _| {})
        ).with_retry(true)));
    }

    fn store_for_test_apply(log: &StdRc<StdRefCell<Vec<AttachmentPatch>>>, patch: &AttachmentPatch) {
        log.borrow_mut().push(patch.clone());
    }
}