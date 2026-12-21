use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use crate::packages::app_composer::src::features::attachment::entry::{
    ensure_attachment_media_ordinal, normalize_attachment_media_ordinals, AttachmentEntry, AttachmentKind,
    AttachmentRemoteSource,
};
use crate::packages::app_composer::src::runtime::editor_state_cache::on_stashed_state_dropped;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/composerAttachmentStore.ts";
pub const TS_LINES: usize = 279;

pub const MAX_INACTIVE_SOURCE_COUNT: usize = 20;
pub const MAX_INACTIVE_SOURCE_BYTES: f64 = 256.0 * 1024.0 * 1024.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentBlob {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub name: Option<String>,
}

impl AttachmentBlob {
    pub fn new(bytes: Vec<u8>, mime_type: &str) -> Self {
        Self { bytes, mime_type: mime_type.to_string(), name: None }
    }

    pub fn file(bytes: Vec<u8>, name: &str, mime_type: &str) -> Self {
        Self { bytes, mime_type: mime_type.to_string(), name: Some(name.to_string()) }
    }

    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    pub fn r#type(&self) -> &str {
        &self.mime_type
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

#[derive(Default)]
struct ObjectUrlState {
    next: u64,
    created: Vec<(String, usize)>,
    revoked: Vec<String>,
}

thread_local! {
    static OBJECT_URLS: RefCell<ObjectUrlState> = RefCell::new(ObjectUrlState::default());
}

pub fn create_object_url(blob: &AttachmentBlob) -> String {
    OBJECT_URLS.with(|cell| {
        let mut state = cell.borrow_mut();
        state.next += 1;
        let url = format!("blob:composer/{}", state.next);
        state.created.push((url.clone(), blob.size()));
        url
    })
}

pub fn revoke_object_url(url: &str) {
    OBJECT_URLS.with(|cell| {
        let mut state = cell.borrow_mut();
        if !state.revoked.iter().any(|item| item == url) {
            state.revoked.push(url.to_string());
        }
    });
}

pub fn object_url_revoked(url: &str) -> bool {
    OBJECT_URLS.with(|cell| cell.borrow().revoked.iter().any(|item| item == url))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbortSignalHandle {
    aborted: Rc<Cell<bool>>,
}

impl AbortSignalHandle {
    pub fn is_aborted(&self) -> bool {
        self.aborted.get()
    }
}

#[derive(Clone, Debug)]
pub struct UploadAbortController {
    aborted: Rc<Cell<bool>>,
}

impl UploadAbortController {
    pub fn new() -> Self {
        Self { aborted: Rc::new(Cell::new(false)) }
    }

    pub fn abort(&self) {
        self.aborted.set(true);
    }

    pub fn signal(&self) -> AbortSignalHandle {
        AbortSignalHandle { aborted: self.aborted.clone() }
    }
}

impl Default for UploadAbortController {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct BeginUpload {
    pub generation: u64,
    pub signal: AbortSignalHandle,
}

#[derive(Clone, Debug)]
struct StoredAttachmentAsset {
    entry: AttachmentEntry,
    source: Option<AttachmentBlob>,
    upload_abort: Option<UploadAbortController>,
    generation: u64,
}

pub type AttachmentStoreListener = Rc<dyn Fn(&[AttachmentEntry])>;

#[derive(Clone, Debug, PartialEq)]
pub enum Patch<T> {
    Keep,
    Set(T),
}

impl<T> Default for Patch<T> {
    fn default() -> Self {
        Self::Keep
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentPatch {
    pub kind: Patch<AttachmentKind>,
    pub name: Patch<String>,
    pub media_ordinal: Patch<Option<i64>>,
    pub size: Patch<Option<f64>>,
    pub media_type: Patch<Option<String>>,
    pub last_modified: Patch<Option<f64>>,
    pub path: Patch<Option<String>>,
    pub uploading: Patch<bool>,
    pub upload_progress: Patch<Option<f64>>,
    pub file_id: Patch<Option<String>>,
    pub session_id: Patch<Option<String>>,
    pub error: Patch<Option<String>>,
    pub preview_url: Patch<Option<String>>,
    pub thumbnail_url: Patch<Option<String>>,
    pub purpose: Patch<Option<String>>,
    pub browser_asset_id: Patch<Option<String>>,
    pub remote_source: Patch<Option<AttachmentRemoteSource>>,
}

fn apply_patch(entry: &mut AttachmentEntry, patch: &AttachmentPatch) {
    if let Patch::Set(value) = &patch.kind {
        entry.kind = value.clone();
    }
    if let Patch::Set(value) = &patch.name {
        entry.name = value.clone();
    }
    if let Patch::Set(value) = &patch.media_ordinal {
        entry.media_ordinal = value.clone();
    }
    if let Patch::Set(value) = &patch.size {
        entry.size = value.clone();
    }
    if let Patch::Set(value) = &patch.media_type {
        entry.media_type = value.clone();
    }
    if let Patch::Set(value) = &patch.last_modified {
        entry.last_modified = value.clone();
    }
    if let Patch::Set(value) = &patch.path {
        entry.path = value.clone();
    }
    if let Patch::Set(value) = &patch.uploading {
        entry.uploading = value.clone();
    }
    if let Patch::Set(value) = &patch.upload_progress {
        entry.upload_progress = value.clone();
    }
    if let Patch::Set(value) = &patch.file_id {
        entry.file_id = value.clone();
    }
    if let Patch::Set(value) = &patch.session_id {
        entry.session_id = value.clone();
    }
    if let Patch::Set(value) = &patch.error {
        entry.error = value.clone();
    }
    if let Patch::Set(value) = &patch.preview_url {
        entry.preview_url = value.clone();
    }
    if let Patch::Set(value) = &patch.thumbnail_url {
        entry.thumbnail_url = value.clone();
    }
    if let Patch::Set(value) = &patch.purpose {
        entry.purpose = value.clone();
    }
    if let Patch::Set(value) = &patch.browser_asset_id {
        entry.browser_asset_id = value.clone();
    }
    if let Patch::Set(value) = &patch.remote_source {
        entry.remote_source = value.clone();
    }
}

fn dispose_asset(asset: &StoredAttachmentAsset) {
    if let Some(controller) = &asset.upload_abort {
        controller.abort();
    }
    if let Some(preview_url) = &asset.entry.preview_url {
        revoke_object_url(preview_url);
    }
}

#[derive(Default)]
struct StoreState {
    assets_by_scope: Vec<(String, Vec<(String, StoredAttachmentAsset)>)>,
    listeners_by_scope: Vec<(String, Vec<AttachmentStoreListener>)>,
}

impl StoreState {
    fn scope_index(&self, scope: &str) -> Option<usize> {
        self.assets_by_scope.iter().position(|(name, _)| name == scope)
    }

    fn ensure_scope(&mut self, scope: &str) -> usize {
        match self.scope_index(scope) {
            Some(index) => index,
            None => {
                self.assets_by_scope.push((scope.to_string(), Vec::new()));
                self.assets_by_scope.len() - 1
            }
        }
    }

    fn asset(&self, scope: &str, att_id: &str) -> Option<&StoredAttachmentAsset> {
        let scope_index = self.scope_index(scope)?;
        self.assets_by_scope[scope_index]
            .1
            .iter()
            .find(|(id, _)| id == att_id)
            .map(|(_, asset)| asset)
    }

    fn asset_mut(&mut self, scope: &str, att_id: &str) -> Option<&mut StoredAttachmentAsset> {
        let scope_index = self.scope_index(scope)?;
        self.assets_by_scope[scope_index]
            .1
            .iter_mut()
            .find(|(id, _)| id == att_id)
            .map(|(_, asset)| asset)
    }

    fn set_asset(&mut self, scope: &str, att_id: &str, asset: StoredAttachmentAsset) {
        let scope_index = self.ensure_scope(scope);
        let list = &mut self.assets_by_scope[scope_index].1;
        if let Some((_, slot)) = list.iter_mut().find(|(id, _)| id == att_id) {
            *slot = asset;
        } else {
            list.push((att_id.to_string(), asset));
        }
    }
}

#[derive(Clone)]
pub struct ComposerAttachmentStore {
    state: Rc<RefCell<StoreState>>,
}

impl Default for ComposerAttachmentStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposerAttachmentStore {
    pub fn new() -> Self {
        Self { state: Rc::new(RefCell::new(StoreState::default())) }
    }

    fn emit(&self, scope: &str) {
        let entries = self.entries(scope);
        let listeners = {
            let state = self.state.borrow();
            state
                .listeners_by_scope
                .iter()
                .find(|(name, _)| name == scope)
                .map(|(_, listeners)| listeners.clone())
                .unwrap_or_default()
        };
        for listener in listeners {
            listener(&entries);
        }
    }

    pub fn entries(&self, scope: &str) -> Vec<AttachmentEntry> {
        let state = self.state.borrow();
        state
            .assets_by_scope
            .iter()
            .find(|(name, _)| name == scope)
            .map(|(_, assets)| assets.iter().map(|(_, asset)| asset.entry.clone()).collect())
            .unwrap_or_default()
    }

    pub fn entry(&self, scope: &str, att_id: &str) -> Option<AttachmentEntry> {
        self.state.borrow().asset(scope, att_id).map(|asset| asset.entry.clone())
    }

    pub fn source(&self, scope: &str, att_id: &str) -> Option<AttachmentBlob> {
        self.state.borrow().asset(scope, att_id).and_then(|asset| asset.source.clone())
    }

    pub fn restore(&self, scope: &str, mut read_draft: impl FnMut() -> Vec<AttachmentEntry>) {
        if self.entries(scope).is_empty() {
            let draft = read_draft();
            self.load(scope, &draft);
        }
    }

    pub fn load(&self, scope: &str, entries: &[AttachmentEntry]) {
        let normalized = normalize_attachment_media_ordinals(entries);
        let incoming: HashSet<&str> = normalized.iter().map(|entry| entry.att_id.as_str()).collect();
        {
            let mut state = self.state.borrow_mut();
            let scope_index = state.ensure_scope(scope);
            let list = &mut state.assets_by_scope[scope_index].1;
            list.retain(|(att_id, asset)| {
                if incoming.contains(att_id.as_str()) {
                    true
                } else {
                    dispose_asset(asset);
                    false
                }
            });
            for entry in &normalized {
                let mut current = list
                    .iter()
                    .find(|(id, _)| id == &entry.att_id)
                    .map(|(_, asset)| asset.clone());
                if let Some(existing) = &current {
                    if existing.entry.key != entry.key {
                        dispose_asset(existing);
                        current = None;
                    }
                }
                let next_entry = if entry.preview_url.is_none()
                    && current.as_ref().and_then(|asset| asset.entry.preview_url.clone()).is_some()
                {
                    let mut cloned = entry.clone();
                    cloned.preview_url = current.as_ref().and_then(|asset| asset.entry.preview_url.clone());
                    cloned
                } else {
                    entry.clone()
                };
                let remote = next_entry.remote_source.clone().or_else(|| {
                    current
                        .as_ref()
                        .filter(|asset| asset.entry.key == entry.key)
                        .and_then(|asset| asset.entry.remote_source.clone())
                });
                let mut final_entry = next_entry;
                final_entry.remote_source = remote;
                let asset = StoredAttachmentAsset {
                    entry: final_entry,
                    source: current.as_ref().and_then(|asset| asset.source.clone()),
                    upload_abort: current.as_ref().and_then(|asset| asset.upload_abort.clone()),
                    generation: current.as_ref().map(|asset| asset.generation).unwrap_or(0),
                };
                if let Some((_, slot)) = list.iter_mut().find(|(id, _)| id == &entry.att_id) {
                    *slot = asset;
                } else {
                    list.push((entry.att_id.clone(), asset));
                }
            }
        }
        self.emit(scope);
    }

    pub fn sync(&self, scope: &str, entries: &[AttachmentEntry]) {
        let normalized = normalize_attachment_media_ordinals(entries);
        {
            let mut state = self.state.borrow_mut();
            for entry in normalized {
                let current = state.asset(scope, &entry.att_id).cloned();
                let remote = entry.remote_source.clone().or_else(|| {
                    current
                        .as_ref()
                        .filter(|asset| asset.entry.key == entry.key)
                        .and_then(|asset| asset.entry.remote_source.clone())
                });
                let mut final_entry = entry.clone();
                final_entry.remote_source = remote;
                let asset = StoredAttachmentAsset {
                    entry: final_entry,
                    source: current.as_ref().and_then(|asset| asset.source.clone()),
                    upload_abort: current.as_ref().and_then(|asset| asset.upload_abort.clone()),
                    generation: current.as_ref().map(|asset| asset.generation).unwrap_or(0),
                };
                state.set_asset(scope, &entry.att_id, asset);
            }
        }
        self.emit(scope);
    }

    pub fn upsert(&self, scope: &str, entry: &AttachmentEntry, source: Option<AttachmentBlob>) {
        let current = self.state.borrow().asset(scope, &entry.att_id).cloned();
        let provisional = if entry.media_ordinal.is_none()
            && current.as_ref().and_then(|asset| asset.entry.media_ordinal).is_some()
        {
            let mut cloned = entry.clone();
            cloned.media_ordinal = current.as_ref().and_then(|asset| asset.entry.media_ordinal);
            cloned
        } else {
            entry.clone()
        };
        let existing_entries: Vec<AttachmentEntry> = {
            let state = self.state.borrow();
            state
                .assets_by_scope
                .iter()
                .find(|(name, _)| name == scope)
                .map(|(_, assets)| assets.iter().map(|(_, asset)| asset.entry.clone()).collect())
                .unwrap_or_default()
        };
        let normalized = ensure_attachment_media_ordinal(&provisional, &existing_entries);
        if let Some(existing) = &current {
            if let Some(preview_url) = &existing.entry.preview_url {
                if existing.entry.preview_url != normalized.preview_url {
                    revoke_object_url(preview_url);
                }
            }
        }
        let remote = normalized.remote_source.clone().or_else(|| {
            current
                .as_ref()
                .filter(|asset| asset.entry.key == entry.key)
                .and_then(|asset| asset.entry.remote_source.clone())
        });
        let mut final_entry = normalized;
        final_entry.remote_source = remote;
        let asset = StoredAttachmentAsset {
            entry: final_entry,
            source: source.or_else(|| current.as_ref().and_then(|asset| asset.source.clone())),
            upload_abort: current.as_ref().and_then(|asset| asset.upload_abort.clone()),
            generation: current.as_ref().map(|asset| asset.generation).unwrap_or(0),
        };
        self.state.borrow_mut().set_asset(scope, &entry.att_id, asset);
        self.emit(scope);
    }

    pub fn patch(&self, scope: &str, att_id: &str, patch: AttachmentPatch) -> Option<AttachmentEntry> {
        let result = {
            let mut state = self.state.borrow_mut();
            let asset = state.asset_mut(scope, att_id)?;
            if let Patch::Set(next_preview) = &patch.preview_url {
                if let Some(preview_url) = &asset.entry.preview_url {
                    if Some(preview_url.as_str()) != next_preview.as_deref() {
                        revoke_object_url(preview_url);
                    }
                }
            }
            apply_patch(&mut asset.entry, &patch);
            asset.entry.clone()
        };
        self.emit(scope);
        Some(result)
    }

    pub fn set_source(&self, scope: &str, att_id: &str, source: Option<AttachmentBlob>) {
        if let Some(asset) = self.state.borrow_mut().asset_mut(scope, att_id) {
            asset.source = source;
        }
    }

    pub fn remote_source(&self, scope: &str, att_id: &str) -> Option<AttachmentRemoteSource> {
        self.state
            .borrow()
            .asset(scope, att_id)
            .and_then(|asset| asset.entry.remote_source.clone())
    }

    pub fn set_remote_source(&self, scope: &str, att_id: &str, source: AttachmentRemoteSource) {
        let mut patch = AttachmentPatch::default();
        patch.remote_source = Patch::Set(Some(source));
        let _ = self.patch(scope, att_id, patch);
    }

    pub fn begin_upload(&self, scope: &str, att_id: &str) -> Option<BeginUpload> {
        let mut state = self.state.borrow_mut();
        let asset = state.asset_mut(scope, att_id)?;
        if let Some(controller) = &asset.upload_abort {
            controller.abort();
        }
        asset.generation += 1;
        let controller = UploadAbortController::new();
        let signal = controller.signal();
        asset.upload_abort = Some(controller);
        Some(BeginUpload { generation: asset.generation, signal })
    }

    pub fn upload_is_current(&self, scope: &str, att_id: &str, generation: u64) -> bool {
        let state = self.state.borrow();
        match state.asset(scope, att_id) {
            Some(asset) => {
                asset.generation == generation
                    && asset
                        .upload_abort
                        .as_ref()
                        .map(|controller| !controller.signal().is_aborted())
                        .unwrap_or(true)
            }
            None => false,
        }
    }

    pub fn upload_running(&self, scope: &str, att_id: &str) -> bool {
        self.state
            .borrow()
            .asset(scope, att_id)
            .and_then(|asset| asset.upload_abort.as_ref())
            .map(|controller| !controller.signal().is_aborted())
            .unwrap_or(false)
    }

    pub fn settle_upload(&self, scope: &str, att_id: &str, generation: u64) {
        if let Some(asset) = self.state.borrow_mut().asset_mut(scope, att_id) {
            if asset.generation != generation {
                return;
            }
            asset.upload_abort = None;
            if asset.entry.file_id.is_some() {
                asset.source = None;
            }
        }
    }

    pub fn abort_upload(&self, scope: &str, att_id: &str) {
        if let Some(asset) = self.state.borrow_mut().asset_mut(scope, att_id) {
            if let Some(controller) = &asset.upload_abort {
                controller.abort();
            }
            asset.upload_abort = None;
            asset.generation += 1;
        }
    }

    pub fn release_inactive_resources(
        &self,
        scope: &str,
        active_ids: &HashSet<String>,
        max_source_count: usize,
        max_source_bytes: f64,
    ) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let Some(scope_index) = state.scope_index(scope) else {
                return;
            };
            let mut changed = false;
            {
                let list = &mut state.assets_by_scope[scope_index].1;
                for (att_id, asset) in list.iter_mut() {
                    if active_ids.contains(att_id) || asset.entry.file_id.is_none() {
                        continue;
                    }
                    if let Some(preview_url) = asset.entry.preview_url.clone() {
                        revoke_object_url(&preview_url);
                        asset.entry.preview_url = None;
                        changed = true;
                    }
                    if asset.source.is_some() {
                        asset.source = None;
                        changed = true;
                    }
                }
            }
            let retained: Vec<String> = state.assets_by_scope[scope_index]
                .1
                .iter()
                .filter(|(att_id, asset)| {
                    !active_ids.contains(att_id)
                        && asset.entry.file_id.is_none()
                        && (asset.source.is_some()
                            || asset.entry.preview_url.is_some()
                            || asset.entry.thumbnail_url.is_some())
                })
                .map(|(att_id, _)| att_id.clone())
                .collect();
            let size_of = |asset: &StoredAttachmentAsset| -> f64 {
                asset
                    .source
                    .as_ref()
                    .map(|blob| blob.size() as f64)
                    .unwrap_or_else(|| asset.entry.size.unwrap_or(0.0))
            };
            let mut retained_bytes: f64 = retained
                .iter()
                .filter_map(|att_id| state.asset(scope, att_id))
                .map(size_of)
                .sum();
            let mut retained = retained;
            while retained.len() > max_source_count || retained_bytes > max_source_bytes {
                if retained.is_empty() {
                    break;
                }
                let oldest = retained.remove(0);
                let Some(asset) = state.asset_mut(scope, &oldest) else {
                    continue;
                };
                retained_bytes -= size_of(asset);
                if let Some(controller) = &asset.upload_abort {
                    controller.abort();
                }
                asset.upload_abort = None;
                asset.generation += 1;
                asset.source = None;
                if let Some(preview_url) = asset.entry.preview_url.clone() {
                    revoke_object_url(&preview_url);
                }
                asset.entry.preview_url = None;
                asset.entry.thumbnail_url = None;
                asset.entry.upload_progress = None;
                asset.entry.uploading = false;
                asset.entry.error = asset.entry.error.clone().or_else(|| Some("upload-interrupted".to_string()));
                changed = true;
            }
            changed
        };
        if changed {
            self.emit(scope);
        }
    }

    pub fn remove(&self, scope: &str, att_id: &str) {
        {
            let mut state = self.state.borrow_mut();
            let Some(scope_index) = state.scope_index(scope) else {
                return;
            };
            let list = &mut state.assets_by_scope[scope_index].1;
            let Some(index) = list.iter().position(|(id, _)| id == att_id) else {
                return;
            };
            dispose_asset(&list[index].1);
            list.remove(index);
            if list.is_empty() {
                state.assets_by_scope.remove(scope_index);
            }
        }
        self.emit(scope);
    }

    pub fn clear(&self, scope: &str) {
        {
            let mut state = self.state.borrow_mut();
            if let Some(scope_index) = state.scope_index(scope) {
                let (_, assets) = state.assets_by_scope.remove(scope_index);
                for (_, asset) in &assets {
                    dispose_asset(asset);
                }
            }
        }
        self.emit(scope);
    }

    pub fn subscribe(&self, scope: &str, listener: AttachmentStoreListener) -> Box<dyn Fn()> {
        {
            let mut state = self.state.borrow_mut();
            let existing = state.listeners_by_scope.iter().position(|(name, _)| name == scope);
            let scope_index = match existing {
                Some(index) => index,
                None => {
                    state.listeners_by_scope.push((scope.to_string(), Vec::new()));
                    state.listeners_by_scope.len() - 1
                }
            };
            let listeners = &mut state.listeners_by_scope[scope_index].1;
            if !listeners.iter().any(|item| Rc::ptr_eq(item, &listener)) {
                listeners.push(listener.clone());
            }
        }
        let entries = self.entries(scope);
        listener(&entries);
        let state = self.state.clone();
        let scope = scope.to_string();
        Box::new(move || {
            let mut state = state.borrow_mut();
            let Some(scope_index) = state.listeners_by_scope.iter().position(|(name, _)| name == &scope) else {
                return;
            };
            let listeners = &mut state.listeners_by_scope[scope_index].1;
            if let Some(index) = listeners.iter().position(|item| Rc::ptr_eq(item, &listener)) {
                listeners.remove(index);
            }
            if listeners.is_empty() {
                state.listeners_by_scope.remove(scope_index);
            }
        })
    }
}

thread_local! {
    static GLOBAL_COMPOSER_ATTACHMENT_STORE: ComposerAttachmentStore = {
        let store = ComposerAttachmentStore::new();
        let store_for_listener = store.clone();
        let _unsubscribe = on_stashed_state_dropped(Rc::new(move |session_id| {
            store_for_listener.clear(session_id);
        }));
        store
    };
}

pub fn composer_attachment_store() -> ComposerAttachmentStore {
    GLOBAL_COMPOSER_ATTACHMENT_STORE.with(|store| store.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(att_id: &str, key: &str) -> AttachmentEntry {
        let mut entry = AttachmentEntry::new(att_id, key, AttachmentKind::Image, "shot.png");
        entry.purpose = Some("browser-screenshot".to_string());
        entry
    }

    #[core::prelude::v1::test]
    fn load_sync_upsert_preserve_sources_and_revoke_preview_urls() {
        let store = ComposerAttachmentStore::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_listener = seen.clone();
        let listener: AttachmentStoreListener =
            Rc::new(move |entries| seen_listener.borrow_mut().push(entries.to_vec()));
        let unsubscribe = store.subscribe("s1", listener);
        let mut first = entry("a1", "k1");
        first.preview_url = Some("blob:old".to_string());
        store.load("s1", &[first.clone()]);
        store.set_source("s1", "a1", Some(AttachmentBlob::new(vec![1, 2, 3], "image/png")));
        let mut refreshed = first.clone();
        refreshed.preview_url = None;
        refreshed.name = "renamed.png".to_string();
        store.load("s1", &[refreshed]);
        assert_eq!(store.entry("s1", "a1").unwrap().preview_url.as_deref(), Some("blob:old"));
        assert_eq!(store.entry("s1", "a1").unwrap().name, "renamed.png");
        assert_eq!(store.source("s1", "a1").unwrap().bytes, vec![1, 2, 3]);
        let mut next = entry("a1", "k1");
        next.preview_url = Some("blob:new".to_string());
        store.upsert("s1", &next, None);
        assert!(object_url_revoked("blob:old"));
        assert_eq!(seen.borrow().len(), 4);
        unsubscribe();
        store.clear("s1");
        assert_eq!(seen.borrow().len(), 4);
    }

    #[core::prelude::v1::test]
    fn upload_generations_and_resource_release() {
        let store = ComposerAttachmentStore::new();
        let mut item = entry("a1", "k1");
        item.size = Some(100.0);
        item.preview_url = Some("blob:preview".to_string());
        item.uploading = true;
        store.upsert("s1", &item, Some(AttachmentBlob::new(vec![0; 100], "image/png")));
        let task = store.begin_upload("s1", "a1").unwrap();
        assert!(store.upload_is_current("s1", "a1", task.generation));
        assert!(store.upload_running("s1", "a1"));
        store.abort_upload("s1", "a1");
        assert!(task.signal.is_aborted());
        store.settle_upload("s1", "a1", task.generation);
        assert!(store.source("s1", "a1").is_some());
        store.release_inactive_resources("s1", &HashSet::new(), 20, 0.0);
        assert!(store.source("s1", "a1").is_none());
        let released = store.entry("s1", "a1").unwrap();
        assert!(released.preview_url.is_none());
        assert!(!released.uploading);
        assert_eq!(released.error.as_deref(), Some("upload-interrupted"));
        let mut second = item.clone();
        second.file_id = Some("f1".to_string());
        store.upsert("s1", &second, None);
        store.set_source("s1", "a1", Some(AttachmentBlob::new(vec![4], "image/png")));
        let upload = store.begin_upload("s1", "a1").unwrap();
        store.settle_upload("s1", "a1", upload.generation);
        assert!(store.source("s1", "a1").is_none());
        assert_eq!(store.entry("s1", "a1").unwrap().file_id.as_deref(), Some("f1"));
    }
}