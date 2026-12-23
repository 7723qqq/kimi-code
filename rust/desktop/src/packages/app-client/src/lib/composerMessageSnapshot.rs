//! Port of `packages/app-client/src/lib/composerMessageSnapshot.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_client::src::client::attachments_to_content::PromptAttachment;
use crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry;
use crate::packages::app_composer::src::model::documentCodec::{text_to_doc, ComposerDocNode};
use crate::packages::app_composer::src::model::inlineLinks::parse_browser_reference_links;
use crate::packages::app_composer::src::model::snapshot::{
    create_composer_snapshot, merge_composer_snapshots, parse_composer_snapshot, ComposerBrowserInput,
    ComposerDocumentSnapshot, MergeRemaps,
};
use crate::packages::app_composer::src::model::wire_codec::serialize_browser_reference_attrs;

pub const TS_SOURCE: &str = "packages/app-client/src/lib/composerMessageSnapshot.ts";
pub const TS_LINES: usize = 88;

pub const TS_FUNCTIONS: &[&str] = &[
    "composerSnapshotFromMetadata",
    "mergePromptSnapshots",
    "prepareMergedPromptSnapshots",
    "rebindComposerSnapshotMedia",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("composerSnapshotFromMetadata", "function"),
    ("mergePromptSnapshots", "function"),
    ("prepareMergedPromptSnapshots", "function"),
    ("rebindComposerSnapshotMedia", "function"),
];

fn doc_node_to_json(node: &ComposerDocNode) -> Value {
    match node {
        ComposerDocNode::Doc { content } => json!({
            "type": "doc",
            "content": content.iter().map(doc_node_to_json).collect::<Vec<_>>(),
        }),
        ComposerDocNode::Paragraph { content } => {
            let children: Vec<Value> = content.iter().map(doc_node_to_json).collect();
            if children.is_empty() {
                json!({ "type": "paragraph" })
            } else {
                json!({ "type": "paragraph", "content": children })
            }
        }
        ComposerDocNode::Text(value) => json!({ "type": "text", "text": value }),
        ComposerDocNode::Mention { attrs, raw_dest } => {
            let mut attrs = attrs.clone();
            if let (Some(raw), Some(object)) = (raw_dest, attrs.as_object_mut()) {
                object.insert("rawDest".into(), json!(raw));
            }
            json!({ "type": "mention", "attrs": attrs })
        }
        ComposerDocNode::Attachment(attrs) => json!({ "type": "attachment", "attrs": attrs }),
        ComposerDocNode::Quote(attrs) => json!({ "type": "quote", "attrs": attrs }),
        ComposerDocNode::BrowserReference(attrs) => json!({ "type": "browser_reference", "attrs": attrs }),
        ComposerDocNode::PastedText(attrs) => json!({ "type": "pasted_text", "attrs": attrs }),
        ComposerDocNode::Link(attrs) => json!({ "type": "link", "attrs": attrs }),
    }
}

pub fn composer_snapshot_from_metadata(metadata: &Value) -> Option<ComposerDocumentSnapshot> {
    let entries = metadata.as_array()?;
    let mut snapshots: Vec<ComposerDocumentSnapshot> = Vec::new();
    let mut has_rich_snapshot = false;
    for entry in entries {
        let record = entry.as_object()?;
        if let Some(parsed) = record.get("kimi_code_composer").and_then(parse_composer_snapshot) {
            snapshots.push(parsed);
            has_rich_snapshot = true;
        } else if let Some(display_text) = record.get("display_text").and_then(Value::as_str) {
            let doc_json = doc_node_to_json(&text_to_doc(display_text));
            let doc = crate::packages::app_composer::src::model::snapshot::ComposerNodeJson::from_value(&doc_json)?;
            snapshots.push(ComposerDocumentSnapshot::new(doc, vec![], vec![], vec![], vec![]));
        } else {
            return None;
        }
    }
    if has_rich_snapshot {
        merge_composer_snapshots(&snapshots, None)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptSnapshotInput {
    pub text: String,
    pub attachments: Vec<PromptAttachment>,
    pub snapshot: Option<ComposerDocumentSnapshot>,
}

pub fn merge_prompt_snapshots(
    prompts: &[PromptSnapshotInput],
    mut on_remap: Option<&mut dyn FnMut(usize, &MergeRemaps)>,
) -> Option<ComposerDocumentSnapshot> {
    if !prompts.iter().any(|prompt| prompt.snapshot.is_some()) {
        return None;
    }
    let snapshots: Vec<ComposerDocumentSnapshot> = prompts
        .iter()
        .enumerate()
        .map(|(prompt_index, prompt)| {
            if let Some(snapshot) = &prompt.snapshot {
                return snapshot.clone();
            }
            let entries: Vec<AttachmentEntry> = prompt
                .attachments
                .iter()
                .enumerate()
                .map(|(index, attachment)| {
                    let att_id = format!("prompt{prompt_index}attachment{index}");
                    let key = format!(
                        "file:{}:{}",
                        attachment.session_id.as_deref().unwrap_or(""),
                        attachment.file_id
                    );
                    let mut entry = AttachmentEntry::new(
                        &att_id,
                        &key,
                        crate::packages::app_composer::src::features::attachment::entry::AttachmentKind::parse(&attachment.kind)
                            .unwrap_or(crate::packages::app_composer::src::features::attachment::entry::AttachmentKind::File),
                        attachment.name.as_deref().unwrap_or(&attachment.file_id),
                    );
                    entry.file_id = Some(attachment.file_id.clone());
                    entry.session_id = attachment.session_id.clone();
                    entry.media_type = attachment.media_type.clone();
                    entry.size = attachment.size;
                    entry
                })
                .collect();
            let order: Vec<String> = entries.iter().map(|entry| entry.att_id.clone()).collect();
            let doc_json = doc_node_to_json(&text_to_doc(&prompt.text));
            let doc = crate::packages::app_composer::src::model::snapshot::ComposerNodeJson::from_value(&doc_json)
                .expect("text_to_doc always produces a doc node");
            create_composer_snapshot(&doc, &entries, &order, None)
        })
        .collect();
    merge_composer_snapshots(&snapshots, on_remap)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreparedPromptSnapshots {
    pub snapshot: Option<ComposerDocumentSnapshot>,
    pub prompts: Vec<PromptSnapshotInput>,
}

pub fn prepare_merged_prompt_snapshots(prompts: &[PromptSnapshotInput]) -> PreparedPromptSnapshots {
    let remapped = std::cell::RefCell::new(prompts.to_vec());
    let mut remap_callback = |index: usize, maps: &MergeRemaps| {
        let prompt = &prompts[index];
        let mut text = String::new();
        let mut cursor = 0usize;
        for (start, end, attrs) in parse_browser_reference_links(&prompt.text) {
            text.push_str(&prompt.text[cursor..start]);
            let ref_id = attrs.get("refId").and_then(Value::as_str).unwrap_or("");
            let label = attrs.get("label").and_then(Value::as_str).unwrap_or("");
            let mapped = maps.references.get(ref_id).cloned().unwrap_or_else(|| ref_id.to_string());
            let mut next_attrs = crate::packages::app_composer::src::model::wire_codec::BrowserReferenceAttrs {
                refId: mapped,
                label: label.to_string(),
            };
            text.push_str(&serialize_browser_reference_attrs(&mut next_attrs));
            cursor = end;
        }
        text.push_str(&prompt.text[cursor..]);
        let attachments = prompt
            .attachments
            .iter()
            .enumerate()
            .map(|(attachment_index, attachment)| {
                let fallback = format!("prompt{index}attachment{attachment_index}");
                let original = attachment.client_id.clone().unwrap_or(fallback);
                let mapped = maps.attachments.get(&original).cloned();
                let mut next = attachment.clone();
                if let Some(mapped) = mapped {
                    next.client_id = Some(mapped);
                }
                next
            })
            .collect();
        let mut list = remapped.borrow_mut();
        list[index] = PromptSnapshotInput { text, attachments, snapshot: prompt.snapshot.clone() };
    };
    let snapshot = merge_prompt_snapshots(prompts, Some(&mut remap_callback));
    PreparedPromptSnapshots { snapshot, prompts: remapped.into_inner() }
}

pub fn rebind_composer_snapshot_media(
    snapshot: &ComposerDocumentSnapshot,
    media: &[crate::packages::app_core::src::client::types::TurnAttachment],
) -> ComposerDocumentSnapshot {
    let mut result = snapshot.clone();
    let entries: std::collections::HashMap<String, AttachmentEntry> = result
        .attachments
        .iter()
        .map(|entry| (entry.att_id.clone(), entry.clone()))
        .collect();
    let active: Vec<AttachmentEntry> = result
        .attachmentOrder
        .iter()
        .filter_map(|id| entries.get(id).cloned())
        .collect();
    let is_media = |entry: &AttachmentEntry| entry.kind.is_media();
    let original_media: Vec<AttachmentEntry> = active.into_iter().filter(is_media).collect();
    let current_media: Vec<&crate::packages::app_core::src::client::types::TurnAttachment> =
        media.iter().filter(|entry| entry.kind == "image" || entry.kind == "video").collect();
    if original_media.len() != current_media.len()
        || original_media
            .iter()
            .zip(current_media.iter())
            .any(|(entry, current)| entry.kind.as_str() != current.kind)
    {
        return result;
    }
    for (entry, current) in original_media.into_iter().zip(current_media) {
        if current.fileId.is_empty() {
            continue;
        }
        if let Some(target) = result.attachments.iter_mut().find(|candidate| candidate.att_id == entry.att_id) {
            target.file_id = Some(current.fileId.clone());
            target.session_id = if current.sessionId.is_empty() { None } else { Some(current.sessionId.clone()) };
            if !current.mediaType.is_empty() {
                target.media_type = Some(current.mediaType.clone());
            }
            if current.size.is_some() {
                target.size = current.size;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::TurnAttachment;
    use crate::packages::app_composer::src::features::attachment::entry::AttachmentKind;
    use crate::packages::app_composer::src::model::snapshot::ComposerNodeJson;

    fn snapshot_with_attachment() -> ComposerDocumentSnapshot {
        let doc = ComposerNodeJson {
            r#type: "doc".to_string(),
            attrs: Value::Null,
            content: json!([{ "type": "paragraph", "content": [
                { "type": "text", "text": "hi" },
                { "type": "browser_reference", "attrs": { "refId": "r1", "label": "Page" } }
            ] }]),
            text: String::new(),
        };
        let mut entry = AttachmentEntry::new("a1", "blob:a1", AttachmentKind::Image, "pic.png");
        entry.file_id = Some("f1".to_string());
        entry.session_id = Some("s1".to_string());
        entry.media_type = Some("image/png".to_string());
        entry.size = Some(10.0);
        let reference = crate::packages::app_core::src::browserReference::BrowserReference {
            id: "r1".to_string(),
            captureId: "c1".to_string(),
            comment: String::new(),
            includeScreenshot: true,
        };
        ComposerDocumentSnapshot::new(doc, vec![entry], vec!["a1".to_string()], vec![reference], vec![])
    }

    #[core::prelude::v1::test]
    fn reads_snapshots_from_metadata_arrays() {
        let snapshot = snapshot_with_attachment();
        let metadata = json!([
            { "kimi_code_composer": snapshot.to_json() },
            { "display_text": "second line" },
        ]);
        let merged = composer_snapshot_from_metadata(&metadata).unwrap();
        assert_eq!(merged.attachments.len(), 1);
        let paragraphs = merged.doc.content.as_array().unwrap();
        assert_eq!(paragraphs.len(), 3);
        assert_eq!(paragraphs[1], json!({ "type": "paragraph" }));
        assert_eq!(paragraphs[2]["content"][0]["text"], json!("second line"));

        assert!(composer_snapshot_from_metadata(&json!({})).is_none());
        assert!(composer_snapshot_from_metadata(&json!([{ "display_text": "x" }])).is_none());
        assert!(composer_snapshot_from_metadata(&json!([42])).is_none());
    }

    #[core::prelude::v1::test]
    fn merges_prompts_with_and_without_snapshots() {
        let prompt_with_snapshot = PromptSnapshotInput {
            text: "hello".to_string(),
            attachments: vec![],
            snapshot: Some(snapshot_with_attachment()),
        };
        let prompt_without = PromptSnapshotInput {
            text: "world".to_string(),
            attachments: vec![PromptAttachment {
                client_id: None,
                file_id: "f2".to_string(),
                kind: "file".to_string(),
                session_id: None,
                name: Some("b.txt".to_string()),
                media_type: None,
                size: None,
                media_ordinal: None,
            }],
            snapshot: None,
        };
        let merged = merge_prompt_snapshots(&[prompt_with_snapshot.clone(), prompt_without.clone()], None).unwrap();
        assert_eq!(merged.attachments.len(), 2);
        assert_eq!(merged.attachments[1].att_id, "prompt1attachment0");
        assert!(merge_prompt_snapshots(&[prompt_without], None).is_none());
    }

    #[core::prelude::v1::test]
    fn prepares_merged_prompts_with_remapped_references() {
        let wire = "[Page](kimi-code-composer://browser-references/r1) tail";
        let prompt = PromptSnapshotInput {
            text: wire.to_string(),
            attachments: vec![PromptAttachment {
                client_id: Some("a1".to_string()),
                file_id: "f1".to_string(),
                kind: "image".to_string(),
                session_id: None,
                name: None,
                media_type: None,
                size: None,
                media_ordinal: None,
            }],
            snapshot: Some(snapshot_with_attachment()),
        };
        let prepared = prepare_merged_prompt_snapshots(&[prompt.clone(), prompt]);
        assert!(prepared.snapshot.is_some());
        assert_eq!(prepared.prompts.len(), 2);
        assert!(prepared.prompts[1].text.contains("browser-references/r1m1"));
        assert_eq!(prepared.prompts[1].attachments[0].client_id.as_deref(), Some("a1m1"));
        assert_eq!(prepared.prompts[0].text, wire);
    }

    #[core::prelude::v1::test]
    fn rebinds_media_only_when_kinds_line_up() {
        let snapshot = snapshot_with_attachment();
        let media = vec![TurnAttachment {
            kind: "image".to_string(),
            url: "u".to_string(),
            fileId: "new-f".to_string(),
            sessionId: "new-s".to_string(),
            mediaType: "image/webp".to_string(),
            size: Some(42.0),
            ..Default::default()
        }];
        let rebound = rebind_composer_snapshot_media(&snapshot, &media);
        assert_eq!(rebound.attachments[0].file_id.as_deref(), Some("new-f"));
        assert_eq!(rebound.attachments[0].session_id.as_deref(), Some("new-s"));
        assert_eq!(rebound.attachments[0].media_type.as_deref(), Some("image/webp"));
        assert_eq!(rebound.attachments[0].size, Some(42.0));

        let mismatched = vec![TurnAttachment { kind: "video".to_string(), ..media[0].clone() }];
        assert_eq!(rebind_composer_snapshot_media(&snapshot, &mismatched), snapshot);
        let extra = vec![media[0].clone(), media[0].clone()];
        assert_eq!(rebind_composer_snapshot_media(&snapshot, &extra), snapshot);
    }
}
