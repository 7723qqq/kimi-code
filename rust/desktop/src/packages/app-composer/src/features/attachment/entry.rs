use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttachmentKind {
    File,
    Folder,
    Image,
    Video,
}

impl AttachmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "file" => Some(Self::File),
            "folder" => Some(Self::Folder),
            "image" => Some(Self::Image),
            "video" => Some(Self::Video),
            _ => None,
        }
    }

    pub fn is_media(self) -> bool {
        matches!(self, Self::Image | Self::Video)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentRemoteSource {
    pub session_id: String,
    pub file_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentEntry {
    pub att_id: String,
    pub key: String,
    pub kind: AttachmentKind,
    pub name: String,
    pub media_ordinal: Option<i64>,
    pub size: Option<f64>,
    pub media_type: Option<String>,
    pub last_modified: Option<f64>,
    pub path: Option<String>,
    pub ref_count: f64,
    pub uploading: bool,
    pub upload_progress: Option<f64>,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub error: Option<String>,
    pub preview_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub purpose: Option<String>,
    pub browser_asset_id: Option<String>,
    pub remote_source: Option<AttachmentRemoteSource>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachmentPatchField<T> {
    Keep,
    Set(T),
}

impl<T> Default for AttachmentPatchField<T> {
    fn default() -> Self { Self::Keep }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentEntryPatch {
    pub kind: AttachmentPatchField<AttachmentKind>,
    pub name: AttachmentPatchField<String>,
    pub media_ordinal: AttachmentPatchField<Option<i64>>,
    pub size: AttachmentPatchField<Option<f64>>,
    pub media_type: AttachmentPatchField<Option<String>>,
    pub last_modified: AttachmentPatchField<Option<f64>>,
    pub path: AttachmentPatchField<Option<String>>,
    pub uploading: AttachmentPatchField<bool>,
    pub upload_progress: AttachmentPatchField<Option<f64>>,
    pub file_id: AttachmentPatchField<Option<String>>,
    pub session_id: AttachmentPatchField<Option<String>>,
    pub error: AttachmentPatchField<Option<String>>,
    pub preview_url: AttachmentPatchField<Option<String>>,
    pub thumbnail_url: AttachmentPatchField<Option<String>>,
    pub purpose: AttachmentPatchField<Option<String>>,
    pub browser_asset_id: AttachmentPatchField<Option<String>>,
    pub remote_source: AttachmentPatchField<Option<AttachmentRemoteSource>>,
}

impl AttachmentEntryPatch {
    pub fn apply_to(&self, entry: &mut AttachmentEntry) {
        if let AttachmentPatchField::Set(value) = &self.kind { entry.kind = *value; }
        if let AttachmentPatchField::Set(value) = &self.name { entry.name = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.media_ordinal { entry.media_ordinal = *value; }
        if let AttachmentPatchField::Set(value) = &self.size { entry.size = *value; }
        if let AttachmentPatchField::Set(value) = &self.media_type { entry.media_type = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.last_modified { entry.last_modified = *value; }
        if let AttachmentPatchField::Set(value) = &self.path { entry.path = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.uploading { entry.uploading = *value; }
        if let AttachmentPatchField::Set(value) = &self.upload_progress { entry.upload_progress = *value; }
        if let AttachmentPatchField::Set(value) = &self.file_id { entry.file_id = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.session_id { entry.session_id = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.error { entry.error = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.preview_url { entry.preview_url = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.thumbnail_url { entry.thumbnail_url = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.purpose { entry.purpose = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.browser_asset_id { entry.browser_asset_id = value.clone(); }
        if let AttachmentPatchField::Set(value) = &self.remote_source { entry.remote_source = value.clone(); }
    }
}

impl AttachmentEntry {
    pub fn new(att_id: &str, key: &str, kind: AttachmentKind, name: &str) -> Self {
        Self {
            att_id: att_id.to_string(),
            key: key.to_string(),
            kind,
            name: name.to_string(),
            media_ordinal: None,
            size: None,
            media_type: None,
            last_modified: None,
            path: None,
            ref_count: 0.0,
            uploading: false,
            upload_progress: None,
            file_id: None,
            session_id: None,
            error: None,
            preview_url: None,
            thumbnail_url: None,
            purpose: None,
            browser_asset_id: None,
            remote_source: None,
        }
    }

    /// JSON form matching the TS `AttachmentEntry` shape (`serializableAttachmentEntry`
    /// output before `JSON.stringify`), omitting undefined fields.
    pub fn to_json(&self) -> serde_json::Value {
        let mut out = serde_json::Map::new();
        out.insert("attId".into(), serde_json::json!(self.att_id));
        out.insert("key".into(), serde_json::json!(self.key));
        out.insert("kind".into(), serde_json::json!(self.kind.as_str()));
        out.insert("name".into(), serde_json::json!(self.name));
        if let Some(value) = self.media_ordinal {
            out.insert("mediaOrdinal".into(), serde_json::json!(value));
        }
        if let Some(value) = self.size {
            out.insert("size".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.media_type {
            out.insert("mediaType".into(), serde_json::json!(value));
        }
        if let Some(value) = self.last_modified {
            out.insert("lastModified".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.path {
            out.insert("path".into(), serde_json::json!(value));
        }
        out.insert("refCount".into(), serde_json::json!(self.ref_count));
        out.insert("uploading".into(), serde_json::json!(self.uploading));
        if let Some(value) = self.upload_progress {
            out.insert("uploadProgress".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.file_id {
            out.insert("fileId".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.session_id {
            out.insert("sessionId".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.error {
            out.insert("error".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.preview_url {
            out.insert("previewUrl".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.thumbnail_url {
            out.insert("thumbnailUrl".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.purpose {
            out.insert("purpose".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.browser_asset_id {
            out.insert("browserAssetId".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.remote_source {
            out.insert(
                "remoteSource".into(),
                serde_json::json!({ "sessionId": value.session_id, "fileId": value.file_id }),
            );
        }
        serde_json::Value::Object(out)
    }
}

const THUMBNAIL_URL_MAX_LENGTH: usize = 512 * 1024;

pub fn parse_attachment_thumbnail_url(value: &serde_json::Value) -> Option<String> {
    let text = value.as_str()?;
    if text.encode_utf16().count() > THUMBNAIL_URL_MAX_LENGTH {
        return None;
    }
    if text.starts_with("data:image/jpeg;base64,")
        || text.starts_with("data:image/png;base64,")
        || text.starts_with("data:image/webp;base64,")
    {
        Some(text.to_string())
    } else {
        None
    }
}

fn valid_remote_id(value: &serde_json::Value) -> Option<String> {
    let text = value.as_str()?;
    let length = text.encode_utf16().count();
    if length == 0 || length > 1024 {
        return None;
    }
    if text == "." || text == ".." {
        return None;
    }
    if text.chars().any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\' | '\0')) {
        return None;
    }
    Some(text.to_string())
}

fn parse_remote_source(value: Option<&serde_json::Value>) -> Option<AttachmentRemoteSource> {
    let source = value?.as_object()?;
    let session_id = valid_remote_id(source.get("sessionId")?)?;
    let file_id = valid_remote_id(source.get("fileId")?)?;
    Some(AttachmentRemoteSource { session_id, file_id })
}

fn is_clipboard_att_id_ok(att_id: &str) -> bool {
    let length = att_id.len();
    (1..=64).contains(&length)
        && att_id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'z').contains(&b))
}

fn is_browser_asset_id_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }
    let first_ok = bytes[0].is_ascii_alphanumeric();
    first_ok
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

fn parse_attachment_entry(raw: &serde_json::Value, boundary: &str) -> Option<AttachmentEntry> {
    let entry = raw.as_object()?;
    let att_id = entry.get("attId")?.as_str()?.to_string();
    if boundary == "clipboard" && !is_clipboard_att_id_ok(&att_id) {
        return None;
    }
    let key = entry.get("key")?.as_str()?.to_string();
    let name = entry.get("name")?.as_str()?.to_string();
    let kind = AttachmentKind::parse(entry.get("kind")?.as_str()?)?;
    let uploading = entry.get("uploading").and_then(|v| v.as_bool()) == Some(true);
    let ordinal_value = match entry.get("mediaOrdinal") {
        Some(value) if !value.is_null() => Some(value),
        _ => entry.get("mentionOrdinal"),
    };
    let media_ordinal = ordinal_value.and_then(|value| value.as_f64()).and_then(|value| {
        if value.fract() == 0.0 && value > 0.0 {
            Some(value as i64)
        } else {
            None
        }
    });
    let error = match entry.get("error").and_then(|v| v.as_str()) {
        Some(error) => Some(error.to_string()),
        None if uploading => Some("upload-interrupted".to_string()),
        None => None,
    };
    let purpose = match entry.get("purpose").and_then(|v| v.as_str()) {
        Some("browser-screenshot") => Some("browser-screenshot".to_string()),
        _ => None,
    };
    let browser_asset_id = entry
        .get("browserAssetId")
        .and_then(|v| v.as_str())
        .filter(|value| is_browser_asset_id_ok(value))
        .map(str::to_string);
    Some(AttachmentEntry {
        att_id,
        key,
        kind,
        name,
        media_ordinal,
        size: entry.get("size").and_then(|v| v.as_f64()),
        media_type: entry.get("mediaType").and_then(|v| v.as_str()).map(str::to_string),
        last_modified: entry.get("lastModified").and_then(|v| v.as_f64()),
        path: entry.get("path").and_then(|v| v.as_str()).map(str::to_string),
        ref_count: if boundary == "draft" {
            entry.get("refCount").and_then(|v| v.as_f64()).unwrap_or(0.0)
        } else {
            0.0
        },
        uploading: false,
        upload_progress: None,
        file_id: entry.get("fileId").and_then(|v| v.as_str()).map(str::to_string),
        session_id: entry.get("sessionId").and_then(|v| v.as_str()).map(str::to_string),
        error,
        preview_url: None,
        thumbnail_url: entry.get("thumbnailUrl").and_then(parse_attachment_thumbnail_url),
        purpose,
        browser_asset_id,
        remote_source: parse_remote_source(entry.get("remoteSource")),
    })
}

pub fn parse_draft_attachment_entry(raw: &serde_json::Value) -> Option<AttachmentEntry> {
    parse_attachment_entry(raw, "draft")
}

pub fn parse_clipboard_attachment_entry(raw: &serde_json::Value) -> Option<AttachmentEntry> {
    parse_attachment_entry(raw, "clipboard")
}

static ATT_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn new_att_id() -> String {
    let counter = ATT_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_5A5A_1234_5678;
    let mut out = String::with_capacity(8);
    for _ in 0..8 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let digit = (state % 36) as u8;
        out.push(if digit < 10 { (b'0' + digit) as char } else { (b'a' + digit - 10) as char });
    }
    out
}

pub fn normalize_attachment_path(path: &str) -> String {
    let mut normalized = path.replace('\\', "/");
    let mut prefix = String::new();
    let bytes = normalized.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        prefix = normalized[..3].to_string();
        normalized = normalized[3..].to_string();
    } else if normalized.starts_with("//") {
        prefix = "//".to_string();
        normalized = normalized[2..].to_string();
    } else if normalized.starts_with('/') {
        prefix = "/".to_string();
        normalized = normalized[1..].to_string();
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            if let Some(last) = segments.last().copied() {
                if last != ".." {
                    segments.pop();
                } else if prefix.is_empty() {
                    segments.push("..");
                }
            } else if prefix.is_empty() {
                segments.push("..");
            }
            continue;
        }
        segments.push(segment);
    }
    format!("{}{}", prefix, segments.join("/"))
}

pub fn attachment_key_for(kind: AttachmentKind, path: Option<&str>, att_id: &str) -> String {
    let Some(path) = path.filter(|value| !value.is_empty()) else {
        return format!("blob:{}", att_id);
    };
    let normalized = normalize_attachment_path(path);
    if kind == AttachmentKind::Folder {
        format!("file://{}/", normalized)
    } else {
        format!("file://{}", normalized)
    }
}

pub fn serializable_attachment_entry(entry: &AttachmentEntry) -> AttachmentEntry {
    if entry.preview_url.is_none() && entry.upload_progress.is_none() {
        return entry.clone();
    }
    let mut copy = entry.clone();
    copy.preview_url = None;
    copy.upload_progress = None;
    copy
}

pub fn is_draft_entry_recoverable(entry: &AttachmentEntry, session_id: Option<&str>) -> bool {
    if entry.kind == AttachmentKind::Folder {
        return true;
    }
    if entry.uploading || entry.error.is_some() {
        return false;
    }
    if entry.file_id.is_none() {
        return false;
    }
    entry.session_id.is_none()
        || entry.session_id.as_deref() == session_id
        || session_id.is_none()
}

fn valid_media_ordinal(value: Option<i64>) -> bool {
    matches!(value, Some(v) if v > 0)
}

fn with_media_ordinal(entry: &AttachmentEntry, media_ordinal: i64) -> AttachmentEntry {
    let mut copy = entry.clone();
    copy.media_ordinal = Some(media_ordinal);
    copy
}

pub fn next_attachment_media_ordinal(entries: &[AttachmentEntry]) -> i64 {
    let mut highest = 0i64;
    for entry in entries {
        if entry.purpose.as_deref() != Some("browser-screenshot")
            && entry.kind.is_media()
        {
            if let Some(ordinal) = entry.media_ordinal.filter(|v| valid_media_ordinal(Some(*v))) {
                highest = highest.max(ordinal);
            }
        }
    }
    highest + 1
}

pub fn ensure_attachment_media_ordinal(entry: &AttachmentEntry, entries: &[AttachmentEntry]) -> AttachmentEntry {
    if !entry.kind.is_media() || entry.purpose.as_deref() == Some("browser-screenshot") {
        return entry.clone();
    }
    let occupied = entries.iter().any(|candidate| {
        candidate.att_id != entry.att_id
            && candidate.kind.is_media()
            && candidate.media_ordinal.is_some()
            && candidate.media_ordinal == entry.media_ordinal
    });
    if valid_media_ordinal(entry.media_ordinal) && !occupied {
        return entry.clone();
    }
    with_media_ordinal(entry, next_attachment_media_ordinal(entries))
}

pub fn reassign_attachment_media_ordinal(entry: &AttachmentEntry, entries: &[AttachmentEntry]) -> AttachmentEntry {
    if !entry.kind.is_media() || entry.purpose.as_deref() == Some("browser-screenshot") {
        return entry.clone();
    }
    with_media_ordinal(entry, next_attachment_media_ordinal(entries))
}

pub fn normalize_attachment_media_ordinals(entries: &[AttachmentEntry]) -> Vec<AttachmentEntry> {
    let mut reserved: HashMap<i64, String> = HashMap::new();
    let mut next: i64 = 1;
    for entry in entries {
        if !entry.kind.is_media() || entry.purpose.as_deref() == Some("browser-screenshot") {
            continue;
        }
        let Some(ordinal) = entry.media_ordinal.filter(|v| valid_media_ordinal(Some(*v))) else {
            continue;
        };
        reserved.entry(ordinal).or_insert_with(|| entry.att_id.clone());
        next = next.max(ordinal + 1);
    }
    entries
        .iter()
        .map(|entry| {
            if !entry.kind.is_media() || entry.purpose.as_deref() == Some("browser-screenshot") {
                return entry.clone();
            }
            if valid_media_ordinal(entry.media_ordinal)
                && entry
                    .media_ordinal
                    .and_then(|ordinal| reserved.get(&ordinal))
                    .map(|id| id == &entry.att_id)
                    .unwrap_or(false)
            {
                return entry.clone();
            }
            let media_ordinal = next;
            next += 1;
            with_media_ordinal(entry, media_ordinal)
        })
        .collect()
}

pub fn rebase_attachment_media_ordinals(entries: &[AttachmentEntry], ordered_ids: &[String]) -> Vec<AttachmentEntry> {
    let by_att_id: HashMap<&str, &AttachmentEntry> =
        entries.iter().map(|entry| (entry.att_id.as_str(), entry)).collect();
    let active_media_ids: Vec<&str> = ordered_ids
        .iter()
        .filter(|att_id| {
            by_att_id
                .get(att_id.as_str())
                .map(|entry| entry.purpose.as_deref() != Some("browser-screenshot") && entry.kind.is_media())
                .unwrap_or(false)
        })
        .map(String::as_str)
        .collect();
    let mut rebased: HashMap<&str, i64> = HashMap::new();
    for (index, att_id) in active_media_ids.iter().enumerate() {
        rebased.insert(*att_id, index as i64 + 1);
    }
    let mut reserved: HashSet<i64> = rebased.values().copied().collect();
    let mut next = active_media_ids.len() as i64 + 1;
    entries
        .iter()
        .map(|entry| {
            if !entry.kind.is_media() || entry.purpose.as_deref() == Some("browser-screenshot") {
                return entry.clone();
            }
            if let Some(ordinal) = rebased.get(entry.att_id.as_str()) {
                return with_media_ordinal(entry, *ordinal);
            }
            if let Some(existing) = entry.media_ordinal.filter(|v| valid_media_ordinal(Some(*v))) {
                if !reserved.contains(&existing) {
                    reserved.insert(existing);
                    return entry.clone();
                }
            }
            while reserved.contains(&next) {
                next += 1;
            }
            let media_ordinal = next;
            reserved.insert(media_ordinal);
            next += 1;
            with_media_ordinal(entry, media_ordinal)
        })
        .collect()
}

pub struct AttachmentReferenceLabels {
    pub image: String,
    pub video: String,
}

pub fn attachment_reference_name(entry: &AttachmentEntry, labels: &AttachmentReferenceLabels) -> String {
    if entry.purpose.as_deref() != Some("browser-screenshot") && entry.kind.is_media() {
        if let Some(ordinal) = entry.media_ordinal.filter(|v| valid_media_ordinal(Some(*v))) {
            let label = match entry.kind {
                AttachmentKind::Image => &labels.image,
                AttachmentKind::Video => &labels.video,
                _ => &entry.name,
            };
            return format!("{} {}", label, ordinal);
        }
    }
    entry.name.clone()
}

pub fn kind_source_for(
    entries: Option<&[AttachmentEntry]>,
) -> Option<impl Fn(&str) -> Option<AttachmentKind> + '_> {
    let entries = entries?;
    let by_att_id: HashMap<&str, AttachmentKind> =
        entries.iter().map(|entry| (entry.att_id.as_str(), entry.kind)).collect();
    Some(move |att_id: &str| by_att_id.get(att_id).copied())
}

fn is_media_kind(kind: AttachmentKind) -> bool {
    kind.is_media()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, kind: AttachmentKind, ordinal: Option<i64>) -> AttachmentEntry {
        let mut entry = AttachmentEntry::new(id, &format!("blob:{id}"), kind, id);
        entry.media_ordinal = ordinal;
        entry
    }

    #[core::prelude::v1::test]
    fn normalizes_attachment_paths_like_ts() {
        assert_eq!(normalize_attachment_path("C:\\repo\\a\\..\\b"), "C:/repo/b");
        assert_eq!(normalize_attachment_path("/a/./b/../c"), "/a/c");
        assert_eq!(normalize_attachment_path("//server/share/../x"), "//server/x");
        assert_eq!(normalize_attachment_path("rel/../../x"), "../x");
        assert_eq!(attachment_key_for(AttachmentKind::Folder, Some("C:\\repo"), "id"), "file://C:/repo/");
        assert_eq!(attachment_key_for(AttachmentKind::File, Some(""), "id"), "blob:id");
    }

    #[core::prelude::v1::test]
    fn parses_draft_and_clipboard_attachment_entries() {
        let raw = serde_json::json!({
            "attId": "abc123",
            "key": "blob:abc123",
            "kind": "image",
            "name": "shot.png",
            "mediaOrdinal": 2,
            "refCount": 3,
            "uploading": true,
            "fileId": "f1",
            "sessionId": "s1",
            "thumbnailUrl": "data:image/png;base64,AAAA",
            "purpose": "browser-screenshot",
            "browserAssetId": "asset-1",
            "remoteSource": { "sessionId": "s1", "fileId": "f1" },
            "previewUrl": "blob:drop-me"
        });
        let draft = parse_draft_attachment_entry(&raw).unwrap();
        assert_eq!(draft.kind, AttachmentKind::Image);
        assert_eq!(draft.media_ordinal, Some(2));
        assert_eq!(draft.ref_count, 3.0);
        assert!(!draft.uploading);
        assert_eq!(draft.error.as_deref(), Some("upload-interrupted"));
        assert_eq!(draft.thumbnail_url.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(draft.browser_asset_id.as_deref(), Some("asset-1"));
        assert_eq!(draft.remote_source.as_ref().unwrap().file_id, "f1");
        assert!(draft.preview_url.is_none());
        let mut with_preview = draft.clone();
        with_preview.preview_url = Some("blob:x".to_string());
        with_preview.upload_progress = Some(0.5);
        let stripped = serializable_attachment_entry(&with_preview);
        assert!(stripped.preview_url.is_none());
        assert!(stripped.upload_progress.is_none());
        assert_eq!(serializable_attachment_entry(&draft), draft);

        let bad_clipboard = parse_clipboard_attachment_entry(&serde_json::json!({
            "attId": "ABC", "key": "k", "kind": "file", "name": "n"
        }));
        assert!(bad_clipboard.is_none());
        let clipboard = parse_clipboard_attachment_entry(&serde_json::json!({
            "attId": "abc", "key": "k", "kind": "file", "name": "n", "refCount": 9
        }))
        .unwrap();
        assert_eq!(clipboard.ref_count, 0.0);
    }

    #[core::prelude::v1::test]
    fn assigns_and_rebases_media_ordinals() {
        let image = entry("i1", AttachmentKind::Image, None);
        let entries = vec![image.clone()];
        let ensured = ensure_attachment_media_ordinal(&image, &entries);
        assert_eq!(ensured.media_ordinal, Some(1));
        assert_eq!(next_attachment_media_ordinal(&entries), 1);

        let mut duplicated = entry("i2", AttachmentKind::Video, Some(1));
        let mut entries = vec![entry("i1", AttachmentKind::Image, Some(1))];
        duplicated.media_ordinal = Some(1);
        let reassigned = reassign_attachment_media_ordinal(&duplicated, &entries);
        assert_eq!(reassigned.media_ordinal, Some(2));
        entries.push(duplicated);
        let normalized = normalize_attachment_media_ordinals(&entries);
        assert_eq!(normalized[0].media_ordinal, Some(1));
        assert_eq!(normalized[1].media_ordinal, Some(2));

        let mut screenshot = entry("s1", AttachmentKind::Image, None);
        screenshot.purpose = Some("browser-screenshot".to_string());
        assert_eq!(ensure_attachment_media_ordinal(&screenshot, &[]).media_ordinal, None);

        let a = entry("a", AttachmentKind::Image, Some(5));
        let b = entry("b", AttachmentKind::Video, None);
        let c = entry("c", AttachmentKind::File, Some(1));
        let rebased = rebase_attachment_media_ordinals(
            &[a, b, c],
            &["b".to_string(), "c".to_string(), "a".to_string()],
        );
        assert_eq!(rebased[0].media_ordinal, Some(2));
        assert_eq!(rebased[1].media_ordinal, Some(1));
        assert_eq!(rebased[2].media_ordinal, Some(1));
        let labels = AttachmentReferenceLabels { image: "Image".to_string(), video: "Video".to_string() };
        assert_eq!(attachment_reference_name(&rebased[1], &labels), "Video 1");
    }

    #[core::prelude::v1::test]
    fn checks_draft_recoverability_and_generates_ids() {
        let mut file = entry("f", AttachmentKind::File, None);
        assert!(!is_draft_entry_recoverable(&file, Some("s1")));
        file.file_id = Some("f1".to_string());
        assert!(is_draft_entry_recoverable(&file, Some("s1")));
        file.session_id = Some("s2".to_string());
        assert!(!is_draft_entry_recoverable(&file, Some("s1")));
        assert!(is_draft_entry_recoverable(&file, None));
        file.error = Some("bad".to_string());
        assert!(!is_draft_entry_recoverable(&file, Some("s2")));
        let folder = entry("d", AttachmentKind::Folder, None);
        assert!(is_draft_entry_recoverable(&folder, Some("s1")));
        let id = new_att_id();
        assert_eq!(id.len(), 8);
        assert!(id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'z').contains(&b)));
    }
}