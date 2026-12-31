//! Port of `packages/app-client/src/lib/composerAttachments.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn trailing_mention(value: &str) -> Option<(usize, String)> {
    let mut at: Option<(usize, usize)> = None;
    for (idx, ch) in value.char_indices() {
        if ch == '@' || ch == '＠' {
            let before_ok = idx == 0
                || value[..idx].chars().last().map(|c| {
                    c.is_whitespace()
                        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
                        || ('\u{3040}'..='\u{30FF}').contains(&c)
                        || ('\u{31F0}'..='\u{31FF}').contains(&c)
                        || ('\u{3400}'..='\u{4DBF}').contains(&c)
                        || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                        || ('\u{F900}'..='\u{FAFF}').contains(&c)
                        || ('\u{1100}'..='\u{11FF}').contains(&c)
                        || ('\u{3130}'..='\u{318F}').contains(&c)
                        || ('\u{AC00}'..='\u{D7A3}').contains(&c)
                        || ('\u{20000}'..='\u{2A6DF}').contains(&c)
                        || ('\u{2A700}'..='\u{2B81F}').contains(&c)
                }).unwrap_or(false);
            if before_ok {
                at = Some((idx, ch.len_utf8()));
            }
        }
    }
    let (idx, clen) = at?;
    let tail = &value[idx + clen..];
    if tail.chars().any(|c| c.is_whitespace()) || tail.chars().count() > 64 {
        return None;
    }
    Some((idx, tail.to_string()))
}

pub fn local_file_suggest(root: &str, query: &str) -> Vec<String> {
    let root_path = Path::new(root);
    let q = query.to_lowercase();
    let mut hits: Vec<String> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root_path.to_path_buf(), 0)];
    let mut scanned: usize = 0;
    'scan: while let Some((dir, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        if scanned > 6000 || hits.len() > 4096 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            scanned += 1;
            if scanned > 6000 {
                break 'scan;
            }
            let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if is_symlink {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !matches!(name.as_str(), ".git" | "target" | "node_modules" | "dist" | ".turbo") {
                    stack.push((path, depth + 1));
                }
            } else if q.is_empty()
                || name.to_lowercase().contains(&q)
                || path.to_string_lossy().to_lowercase().contains(&q)
            {
                if let Ok(rel) = path.strip_prefix(root_path) {
                    hits.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    hits.sort_by_key(|h| (h.len(), h.clone()));
    hits.truncate(8);
    hits
}

pub const TS_SOURCE: &str = "packages/app-client/src/lib/composerAttachments.ts";
pub const TS_LINES: usize = 309;

use std::collections::{HashMap, HashSet};
use crate::packages::app_composer::src::features::attachment::entry::{
    attachment_key_for, new_att_id, next_attachment_media_ordinal, normalize_attachment_path,
    AttachmentEntry, AttachmentKind,
};
use crate::packages::app_core::src::lib::media_mime::is_model_supported_image_mime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentInputSource {
    Drop,
    Picker,
    PasteEditor,
    PasteComposer,
    Screenshot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileAttachmentPlan {
    pub att_id: String,
    pub entry: Option<AttachmentEntry>,
    pub start_upload: bool,
    pub reset_remote_identity: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileAttachmentArgs {
    pub name: String,
    pub size: f64,
    pub path: Option<String>,
    pub media_type: Option<String>,
    pub last_modified: Option<f64>,
    pub kind: Option<AttachmentKind>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderAttachmentPlan {
    pub att_id: String,
    pub name: String,
    pub entry: Option<AttachmentEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptAttachmentPayload {
    pub client_id: String,
    pub file_id: String,
    pub kind: AttachmentKind,
    pub session_id: Option<String>,
    pub name: String,
    pub media_type: Option<String>,
    pub size: Option<f64>,
    pub media_ordinal: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmitPayload {
    pub prompt_attachments: Vec<PromptAttachmentPayload>,
    pub file_att_ids: Vec<String>,
    pub media_att_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PillSubmitBlockers {
    pub uploading: bool,
    pub errored: bool,
    pub missing: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentEntryPatch {
    pub name: Option<String>,
    pub size: Option<Option<f64>>,
    pub media_type: Option<Option<String>>,
    pub last_modified: Option<Option<f64>>,
    pub path: Option<Option<String>>,
    pub uploading: Option<bool>,
    pub upload_progress: Option<Option<f64>>,
    pub file_id: Option<Option<String>>,
    pub session_id: Option<Option<String>>,
    pub error: Option<Option<String>>,
    pub preview_url: Option<Option<String>>,
    pub thumbnail_url: Option<Option<String>>,
    pub media_ordinal: Option<Option<i64>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnAttachmentLike {
    pub kind: String,
    pub url: String,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<f64>,
    pub media_ordinal: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnreferencedSeedFile {
    pub att: TurnAttachmentLike,
    pub ordinal: usize,
}

pub fn inserts_attachment_reference(
    kind: AttachmentKind,
    source: AttachmentInputSource,
    enabled: bool,
) -> bool {
    kind == AttachmentKind::File
        || (enabled
            && kind == AttachmentKind::Image
            && source == AttachmentInputSource::PasteEditor)
}

pub fn attachment_kind(mime: &str) -> AttachmentKind {
    let base = mime.split(';').next().unwrap_or("").trim().to_lowercase();
    if is_model_supported_image_mime(&base) {
        AttachmentKind::Image
    } else if base.starts_with("video/") {
        AttachmentKind::Video
    } else {
        AttachmentKind::File
    }
}

pub fn media_reorder_target_index(
    ordered_ids: &[String],
    media_ids: &[String],
    att_id: &str,
    to: usize,
) -> Option<usize> {
    let from = media_ids.iter().position(|id| id == att_id)?;
    let target_id = media_ids.get(to)?;
    if from == to {
        return None;
    }
    ordered_ids.iter().position(|id| id == target_id)
}

pub fn plan_file_attachment(
    entries: &[AttachmentEntry],
    args: &FileAttachmentArgs,
) -> FileAttachmentPlan {
    let kind = args.kind.unwrap_or(AttachmentKind::File);
    let path = args.path.as_deref().map(normalize_attachment_path);
    if let Some(ref p) = path {
        let key = attachment_key_for(kind, Some(p.as_str()), "");
        if let Some(existing) = entries
            .iter()
            .rev()
            .find(|entry| entry.key == key && entry.kind == kind)
        {
            let version_changed = existing.size.is_some_and(|s| s != args.size)
                || (existing.last_modified.is_some()
                    && args.last_modified.is_some()
                    && existing.last_modified != args.last_modified);
            if !(existing.uploading && version_changed) {
                return FileAttachmentPlan {
                    att_id: existing.att_id.clone(),
                    entry: None,
                    start_upload: !existing.uploading
                        && (version_changed
                            || existing.error.is_some()
                            || existing.file_id.is_none()),
                    reset_remote_identity: version_changed,
                };
            }
        }
    } else {
        let mut candidates: Vec<&AttachmentEntry> = entries
            .iter()
            .filter(|entry| {
                entry.kind == kind
                    && entry.path.is_none()
                    && entry.error.is_some()
                    && !entry.uploading
                    && entry.name == args.name
                    && (entry.size.is_none() || entry.size == Some(args.size))
            })
            .collect();
        if candidates.len() > 1 {
            if let Some(lm) = args.last_modified {
                let by_mtime: Vec<&AttachmentEntry> = candidates
                    .iter()
                    .copied()
                    .filter(|entry| entry.last_modified == Some(lm))
                    .collect();
                if by_mtime.len() == 1 {
                    candidates = by_mtime;
                }
            }
        }
        if candidates.len() == 1 {
            return FileAttachmentPlan {
                att_id: candidates[0].att_id.clone(),
                entry: None,
                start_upload: true,
                reset_remote_identity: false,
            };
        }
    }
    let att_id = new_att_id();
    let mut entry = AttachmentEntry::new(
        &att_id,
        &attachment_key_for(kind, path.as_deref(), &att_id),
        kind,
        &args.name,
    );
    entry.media_ordinal = if kind.is_media() {
        Some(next_attachment_media_ordinal(entries))
    } else {
        None
    };
    entry.size = Some(args.size);
    entry.media_type = args.media_type.clone();
    entry.last_modified = args.last_modified;
    entry.path = path;
    entry.ref_count = 1.0;
    entry.uploading = true;
    FileAttachmentPlan {
        att_id,
        entry: Some(entry),
        start_upload: true,
        reset_remote_identity: false,
    }
}

pub fn plan_folder_attachment(
    entries: &[AttachmentEntry],
    raw_path: &str,
) -> FolderAttachmentPlan {
    let path = normalize_attachment_path(raw_path);
    let base = path.rsplit('/').next().unwrap_or(raw_path);
    let name = if base.is_empty() {
        path.clone()
    } else {
        format!("{base}/")
    };
    let key = attachment_key_for(AttachmentKind::Folder, Some(&path), "");
    if let Some(existing) = entries.iter().find(|entry| entry.key == key) {
        return FolderAttachmentPlan {
            att_id: existing.att_id.clone(),
            name,
            entry: None,
        };
    }
    let att_id = new_att_id();
    let mut entry = AttachmentEntry::new(&att_id, &key, AttachmentKind::Folder, &name);
    entry.path = Some(path);
    entry.ref_count = 1.0;
    entry.uploading = false;
    FolderAttachmentPlan {
        att_id,
        name,
        entry: Some(entry),
    }
}

pub fn build_submit_payload(
    ordered_att_ids: &[String],
    entries: &[AttachmentEntry],
    session_id_filter: Option<Option<&str>>,
) -> SubmitPayload {
    let by_att_id: HashMap<&str, &AttachmentEntry> = entries
        .iter()
        .map(|entry| (entry.att_id.as_str(), entry))
        .collect();
    let mut prompt_attachments = Vec::new();
    let mut file_att_ids = Vec::new();
    let mut media_att_ids = Vec::new();
    for att_id in ordered_att_ids {
        let Some(entry) = by_att_id.get(att_id.as_str()).copied() else {
            continue;
        };
        if entry.kind == AttachmentKind::Folder {
            continue;
        }
        if entry.uploading || entry.error.is_some() {
            continue;
        }
        let Some(ref file_id) = entry.file_id else {
            continue;
        };
        if let Some(filter_sid) = session_id_filter {
            if let Some(ref entry_sid) = entry.session_id {
                if Some(entry_sid.as_str()) != filter_sid {
                    continue;
                }
            }
        }
        prompt_attachments.push(PromptAttachmentPayload {
            client_id: entry.att_id.clone(),
            file_id: file_id.clone(),
            kind: entry.kind,
            session_id: entry.session_id.clone(),
            name: entry.name.clone(),
            media_type: entry.media_type.clone(),
            size: entry.size,
            media_ordinal: entry.media_ordinal,
        });
        if entry.kind == AttachmentKind::File {
            file_att_ids.push(att_id.clone());
        } else {
            media_att_ids.push(att_id.clone());
        }
    }
    SubmitPayload {
        prompt_attachments,
        file_att_ids,
        media_att_ids,
    }
}

pub fn pill_submit_blockers(
    entries: &[AttachmentEntry],
    doc_att_ids: Option<&[String]>,
    session_id_filter: Option<Option<&str>>,
) -> PillSubmitBlockers {
    let mut uploading = false;
    let mut errored = false;
    for entry in entries {
        if entry.uploading {
            uploading = true;
        }
        if entry.error.is_some() {
            errored = true;
        }
        if let Some(filter_sid) = session_id_filter {
            if let Some(ref entry_sid) = entry.session_id {
                if Some(entry_sid.as_str()) != filter_sid {
                    errored = true;
                }
            }
        }
    }
    let missing = match doc_att_ids {
        Some(ids) => {
            let known: HashSet<&str> = entries.iter().map(|entry| entry.att_id.as_str()).collect();
            ids.iter().any(|att_id| !known.contains(att_id.as_str()))
        }
        None => false,
    };
    PillSubmitBlockers {
        uploading,
        errored,
        missing,
    }
}

pub fn apply_entry_patch(
    entries: &[AttachmentEntry],
    att_id: &str,
    patch: &AttachmentEntryPatch,
) -> Vec<AttachmentEntry> {
    entries
        .iter()
        .map(|entry| {
            if entry.att_id != att_id {
                return entry.clone();
            }
            let mut next = entry.clone();
            if let Some(ref name) = patch.name {
                next.name = name.clone();
            }
            if let Some(size) = patch.size {
                next.size = size;
            }
            if let Some(ref mt) = patch.media_type {
                next.media_type = mt.clone();
            }
            if let Some(lm) = patch.last_modified {
                next.last_modified = lm;
            }
            if let Some(ref p) = patch.path {
                next.path = p.clone();
            }
            if let Some(up) = patch.uploading {
                next.uploading = up;
            }
            if let Some(prog) = patch.upload_progress {
                next.upload_progress = prog;
            }
            if let Some(ref fid) = patch.file_id {
                next.file_id = fid.clone();
            }
            if let Some(ref sid) = patch.session_id {
                next.session_id = sid.clone();
            }
            if let Some(ref err) = patch.error {
                next.error = err.clone();
            }
            if let Some(ref purl) = patch.preview_url {
                next.preview_url = purl.clone();
            }
            if let Some(ref turl) = patch.thumbnail_url {
                next.thumbnail_url = turl.clone();
            }
            if let Some(ord) = patch.media_ordinal {
                next.media_ordinal = ord;
            }
            next
        })
        .collect()
}

pub fn merge_patched_draft_entries(
    persisted: &[AttachmentEntry],
    att_id: &str,
    patch: &AttachmentEntryPatch,
    store_entry: Option<&AttachmentEntry>,
) -> Vec<AttachmentEntry> {
    let mut next = apply_entry_patch(persisted, att_id, patch);
    if let Some(entry) = store_entry {
        if !next.iter().any(|item| item.att_id == att_id) {
            next.push(entry.clone());
        }
    }
    next
}

pub fn snapshot_attachment_entries(entries: &[AttachmentEntry]) -> Vec<AttachmentEntry> {
    entries
        .iter()
        .map(|entry| {
            let mut next = entry.clone();
            next.preview_url = None;
            next.upload_progress = None;
            next
        })
        .collect()
}

pub fn retain_attachments_for_departure(
    entries: &[AttachmentEntry],
    referenced_att_ids: &[String],
) -> Vec<AttachmentEntry> {
    let referenced: HashSet<&str> = referenced_att_ids.iter().map(String::as_str).collect();
    entries
        .iter()
        .filter(|entry| entry.kind.is_media() || referenced.contains(entry.att_id.as_str()))
        .cloned()
        .collect()
}

pub fn edit_refill_attachments(
    inline_attachments: Option<&[TurnAttachmentLike]>,
    attachments: Option<&[TurnAttachmentLike]>,
) -> Vec<TurnAttachmentLike> {
    if let Some(inline) = inline_attachments {
        inline.to_vec()
    } else {
        attachments.map(|a| a.to_vec()).unwrap_or_default()
    }
}

fn radix36(mut value: u32) -> String {
    if value == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();
    while value > 0 {
        buf.push(DIGITS[(value % 36) as usize] as char);
        value /= 36;
    }
    buf.into_iter().rev().collect()
}

fn refill_media_source_key(att_id: &str, url: &str) -> String {
    let mut hash: u32 = 2_166_136_261;
    let utf16: Vec<u16> = url.encode_utf16().collect();
    for unit in &utf16 {
        hash ^= u32::from(*unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    format!("url:{att_id}:{}:{}", utf16.len(), radix36(hash))
}

pub fn seed_entries_for_turn_attachments(atts: &[TurnAttachmentLike]) -> Vec<AttachmentEntry> {
    let mut entries = Vec::new();
    let mut file_ordinal: i64 = 0;
    let mut media_ordinal: i64 = 0;
    for att in atts {
        let is_media = att.kind == "image" || att.kind == "video";
        if !is_media && att.kind != "file" {
            continue;
        }
        let att_id = if is_media {
            media_ordinal += 1;
            format!("m{media_ordinal}")
        } else {
            file_ordinal += 1;
            file_ordinal.to_string()
        };
        let kind = if att.kind == "image" {
            AttachmentKind::Image
        } else if att.kind == "video" {
            AttachmentKind::Video
        } else {
            AttachmentKind::File
        };
        let name = att.name.clone().unwrap_or_else(|| att.kind.clone());
        match att.file_id {
            None => {
                if !is_media {
                    continue;
                }
                let mut entry = AttachmentEntry::new(
                    &att_id,
                    &refill_media_source_key(&att_id, &att.url),
                    kind,
                    &name,
                );
                entry.media_ordinal = Some(att.media_ordinal.unwrap_or(media_ordinal));
                entry.size = att.size;
                entry.media_type = att.media_type.clone();
                entry.ref_count = 1.0;
                entry.uploading = !att.url.is_empty();
                entry.error = att.url.is_empty().then(|| "upload-interrupted".to_string());
                entry.preview_url = (!att.url.is_empty()).then(|| att.url.clone());
                entries.push(entry);
            }
            Some(ref file_id) => {
                let key = match att.session_id {
                    Some(ref sid) => format!("blob:{sid}:{file_id}"),
                    None => format!("blob:{file_id}"),
                };
                let mut entry = AttachmentEntry::new(&att_id, &key, kind, &name);
                entry.media_ordinal = is_media.then(|| att.media_ordinal.unwrap_or(media_ordinal));
                entry.size = att.size;
                entry.media_type = att.media_type.clone();
                entry.ref_count = 1.0;
                entry.uploading = false;
                entry.file_id = Some(file_id.clone());
                entry.session_id = att.session_id.clone();
                entries.push(entry);
            }
        }
    }
    entries
}

pub fn unreferenced_seed_files(
    atts: &[TurnAttachmentLike],
    referenced_att_ids: &HashSet<String>,
) -> Vec<UnreferencedSeedFile> {
    let mut unreferenced = Vec::new();
    let mut ordinal = 0usize;
    for att in atts {
        if att.kind != "file" {
            continue;
        }
        ordinal += 1;
        if att.file_id.is_none() {
            continue;
        }
        if !referenced_att_ids.contains(&ordinal.to_string()) {
            unreferenced.push(UnreferencedSeedFile {
                att: att.clone(),
                ordinal,
            });
        }
    }
    unreferenced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_kinds_insertions_and_media_reorder() {
        assert_eq!(attachment_kind("IMAGE/PNG; charset=binary"), AttachmentKind::Image);
        assert_eq!(attachment_kind("video/mp4"), AttachmentKind::Video);
        assert_eq!(attachment_kind("application/pdf"), AttachmentKind::File);
        assert!(inserts_attachment_reference(AttachmentKind::File, AttachmentInputSource::Drop, false));
        assert!(!inserts_attachment_reference(AttachmentKind::Image, AttachmentInputSource::PasteEditor, false));
        assert!(inserts_attachment_reference(AttachmentKind::Image, AttachmentInputSource::PasteEditor, true));
        let ordered = vec!["f1".into(), "m1".into(), "m2".into()];
        let media = vec!["m1".into(), "m2".into()];
        assert_eq!(media_reorder_target_index(&ordered, &media, "m1", 1), Some(2));
        assert_eq!(media_reorder_target_index(&ordered, &media, "m1", 0), None);
    }

    #[core::prelude::v1::test]
    fn plans_files_folders_submit_payload_and_blockers() {
        let mut entries = Vec::new();
        let file_plan = plan_file_attachment(
            &entries,
            &FileAttachmentArgs {
                name: "a.txt".into(),
                size: 10.0,
                path: Some("dir/a.txt".into()),
                media_type: Some("text/plain".into()),
                last_modified: Some(1.0),
                kind: Some(AttachmentKind::File),
            },
        );
        assert!(file_plan.start_upload);
        let mut file_entry = file_plan.entry.unwrap();
        file_entry.uploading = false;
        file_entry.file_id = Some("fid-1".into());
        entries.push(file_entry);

        let folder_plan = plan_folder_attachment(&entries, "src/ui");
        assert_eq!(folder_plan.name, "ui/");
        entries.push(folder_plan.entry.unwrap());

        let payload = build_submit_payload(&[file_plan.att_id.clone()], &entries, Some(None));
        assert_eq!(payload.file_att_ids, vec![file_plan.att_id.clone()]);
        assert_eq!(payload.prompt_attachments.len(), 1);
        let blockers = pill_submit_blockers(&entries, Some(&["missing".into()]), None);
        assert!(blockers.missing && !blockers.uploading && !blockers.errored);
    }

    #[core::prelude::v1::test]
    fn seeds_turn_attachments_and_finds_unreferenced_files() {
        let atts = vec![
            TurnAttachmentLike {
                kind: "file".into(),
                file_id: Some("f1".into()),
                ..Default::default()
            },
            TurnAttachmentLike {
                kind: "image".into(),
                url: "".into(),
                ..Default::default()
            },
        ];
        let seeded = seed_entries_for_turn_attachments(&atts);
        assert_eq!(seeded.len(), 2);
        assert_eq!(seeded[0].att_id, "1");
        assert_eq!(seeded[1].att_id, "m1");
        assert_eq!(seeded[1].error.as_deref(), Some("upload-interrupted"));
        assert!(seeded[1].key.starts_with("url:m1:0:"));

        let refs = HashSet::new();
        let unref_files = unreferenced_seed_files(&atts, &refs);
        assert_eq!(unref_files.len(), 1);
        assert_eq!(unref_files[0].ordinal, 1);
    }
}
