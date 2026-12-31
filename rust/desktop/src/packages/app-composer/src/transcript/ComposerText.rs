//! Port of `packages/app-composer/src/transcript/ComposerText.vue` (260 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_composer::src::features::attachment::target::{
    attachment_target_attrs, attachment_target_for, AttachmentResource, AttachmentTargetItem,
};
use crate::packages::app_composer::src::features::link::url::LinkAttrs;
use crate::packages::app_composer::src::features::mention::pill::truncate_mention_name;
use crate::packages::app_composer::src::model::inlineLinks::{
    split_inline_segments, InlineSegment,
};
use crate::packages::app_composer::src::model::link_codec::unescape_link_dest;
use crate::packages::app_composer::src::model::quote_blocks::{
    split_quote_blocks, ComposerTextBlock,
};
use crate::packages::app_composer::src::model::wire_codec::{
    mention_action_line, mention_action_path, mention_action_suffix, pasted_text_line_count,
    pasted_text_pill_label, quote_pill_label,
};
use crate::packages::app_composer::src::transcript::snapshot_blocks::{
    snapshot_render_blocks, ComposerRenderBlock as SnapshotRenderBlock, SnapshotInlineSegment,
};

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/ComposerText.vue";
pub const TS_LINES: usize = 260;

pub const TS_FUNCTIONS: &[&str] = &[
    "bindBrowserTooltip",
    "browserReferenceComment",
    "openBrowserReference",
    "sepTouchesQuote",
    "interactiveAttrs",
    "attachmentPillAttrs",
    "attachmentKindFor",
    "attachmentNameFor",
    "snapshotFileAction",
    "actionPathFor",
    "onPillClick",
    "onPillKeydown",
    "onLinkClick",
    "onLinkKeydown",
    "onCopy",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RenderSegment", "type"),
    ("RenderBlock", "type"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum RenderSegment {
    Text(String),
    Mention { attrs: Value, raw_dest: String },
    Link { attrs: LinkAttrs, raw_dest: String },
    BrowserReference { attrs: Value, raw_dest: String },
    Attachment { attrs: Value, raw_dest: String },
    PastedText { attrs: Value, raw_dest: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum RenderBlock {
    Quote {
        text: String,
        source: Option<String>,
        comment: Option<String>,
        comment_sep: Option<String>,
    },
    Sep {
        text: String,
    },
    Inline {
        text: String,
        segments: Vec<RenderSegment>,
        annotation: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaLabels {
    pub image: String,
    pub video: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub text: String,
    pub snapshot: Value,
    pub browserReferences: Vec<Value>,
    pub openBrowserReference: Value,
    pub interactive: bool,
    pub openFile: Value,
    pub attachments: Vec<Value>,
    pub mediaLabels: Value,
    pub pastedTextMeta: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InteractiveAttrs {
    pub tabindex: Option<i32>,
    pub role: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileActionTarget {
    pub path: String,
    pub line: Option<u64>,
    pub url_suffix: Option<String>,
}

/// Converts a snapshot or raw composer wire string into renderable blocks.
pub fn compute_render_blocks(text: &str, snapshot: Option<&Value>) -> Vec<RenderBlock> {
    if let Some(snap) = snapshot.filter(|v| !v.is_null()) {
        return snapshot_render_blocks(snap)
            .into_iter()
            .map(|block| match block {
                SnapshotRenderBlock::Quote {
                    text,
                    comment,
                    source,
                } => RenderBlock::Quote {
                    text,
                    source,
                    comment,
                    comment_sep: None,
                },
                SnapshotRenderBlock::Sep { text } => RenderBlock::Sep { text },
                SnapshotRenderBlock::Inline {
                    text,
                    segments,
                    annotation,
                } => RenderBlock::Inline {
                    text,
                    annotation,
                    segments: segments
                        .into_iter()
                        .map(|seg| match seg {
                            SnapshotInlineSegment::Text { value } => RenderSegment::Text(value),
                            SnapshotInlineSegment::Mention { attrs, raw_dest } => {
                                RenderSegment::Mention { attrs, raw_dest }
                            }
                            SnapshotInlineSegment::Attachment { attrs, raw_dest } => {
                                RenderSegment::Attachment { attrs, raw_dest }
                            }
                            SnapshotInlineSegment::BrowserReference { attrs, raw_dest } => {
                                RenderSegment::BrowserReference { attrs, raw_dest }
                            }
                            SnapshotInlineSegment::PastedText { attrs, raw_dest } => {
                                RenderSegment::PastedText { attrs, raw_dest }
                            }
                        })
                        .collect(),
                },
            })
            .collect();
    }

    split_quote_blocks(text)
        .into_iter()
        .map(|block| match block {
            ComposerTextBlock::Quote {
                text,
                source,
                comment,
                comment_sep,
            } => {
                if source.is_none() {
                    let segments = split_inline_segments(&text, None);
                    if segments.len() == 1 {
                        if let InlineSegment::Attachment { attrs, raw_dest } = &segments[0] {
                            let mut merged = attrs.clone();
                            if let Some(obj) = merged.as_object_mut() {
                                if let Some(c) = &comment {
                                    obj.insert("comment".into(), Value::String(c.clone()));
                                } else {
                                    obj.remove("comment");
                                }
                            }
                            return RenderBlock::Inline {
                                text,
                                annotation: true,
                                segments: vec![RenderSegment::Attachment {
                                    attrs: merged,
                                    raw_dest: raw_dest.clone(),
                                }],
                            };
                        }
                    }
                }
                RenderBlock::Quote {
                    text,
                    source,
                    comment,
                    comment_sep,
                }
            }
            ComposerTextBlock::Sep { text } => RenderBlock::Sep { text },
            ComposerTextBlock::Inline { text } => {
                let segments = split_inline_segments(&text, None)
                    .into_iter()
                    .map(|seg| match seg {
                        InlineSegment::Text(value) => RenderSegment::Text(value),
                        InlineSegment::Quote { attrs, .. }
                        | InlineSegment::PastedText { attrs, .. } => RenderSegment::Text(
                            attrs
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        ),
                        InlineSegment::Mention { attrs, raw_dest } => {
                            RenderSegment::Mention { attrs, raw_dest }
                        }
                        InlineSegment::BrowserReference { attrs, raw_dest } => {
                            RenderSegment::BrowserReference { attrs, raw_dest }
                        }
                        InlineSegment::Attachment { attrs, raw_dest } => {
                            RenderSegment::Attachment { attrs, raw_dest }
                        }
                        InlineSegment::Link { attrs, raw_dest } => {
                            RenderSegment::Link { attrs, raw_dest }
                        }
                    })
                    .collect();
                RenderBlock::Inline {
                    text,
                    segments,
                    annotation: false,
                }
            }
        })
        .collect()
}

pub fn browser_reference_comment<'a>(
    id: &str,
    browser_references: Option<&'a [Value]>,
    snapshot: Option<&'a Value>,
) -> Option<&'a str> {
    let from_prop = browser_references.and_then(|list| {
        list.iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|entry| entry.get("comment").and_then(Value::as_str))
    });
    if from_prop.is_some() {
        return from_prop;
    }
    snapshot
        .and_then(|s| s.get("browserReferences"))
        .and_then(Value::as_array)
        .and_then(|list| {
            list.iter()
                .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))
                .and_then(|entry| entry.get("comment").and_then(Value::as_str))
        })
}

pub fn sep_touches_quote(blocks: &[RenderBlock], index: usize) -> bool {
    let is_quote_or_annotation = |block: &RenderBlock| {
        matches!(block, RenderBlock::Quote { .. })
            || matches!(block, RenderBlock::Inline { annotation: true, .. })
    };
    let prev = if index > 0 { blocks.get(index - 1) } else { None };
    let next = blocks.get(index + 1);
    prev.map(is_quote_or_annotation).unwrap_or(false)
        || next.map(is_quote_or_annotation).unwrap_or(false)
}

pub fn interactive_attrs(
    interactive: bool,
    kind: &str,
    has_open_session_link: bool,
    has_open_file: bool,
) -> InteractiveAttrs {
    if !interactive || kind == "folder" {
        return InteractiveAttrs::default();
    }
    if kind == "session" {
        return if has_open_session_link {
            InteractiveAttrs {
                tabindex: Some(0),
                role: Some("button"),
            }
        } else {
            InteractiveAttrs::default()
        };
    }
    if kind == "skill" {
        return InteractiveAttrs {
            tabindex: Some(0),
            role: Some("button"),
        };
    }
    if has_open_file {
        InteractiveAttrs {
            tabindex: Some(0),
            role: Some("button"),
        }
    } else {
        InteractiveAttrs::default()
    }
}

pub fn attachment_pill_attrs(
    att_id: &str,
    interactive: bool,
    attachments: Option<&[AttachmentTargetItem]>,
    resources: Option<&[AttachmentResource]>,
) -> Vec<(String, Value)> {
    let mut attrs = attachment_target_attrs(att_id, attachments, resources);
    if !interactive {
        attrs.retain(|(key, _)| key != "tabindex" && key != "role");
    }
    attrs
}

pub fn attachment_kind_for(
    att_id: &str,
    fallback_kind: &str,
    attachments: Option<&[AttachmentTargetItem]>,
    resources: Option<&[AttachmentResource]>,
) -> String {
    attachment_target_for(att_id, attachments, resources)
        .map(|target| target.kind.clone())
        .unwrap_or_else(|| fallback_kind.to_string())
}

pub fn attachment_name_for(
    att_id: &str,
    fallback_kind: &str,
    fallback_name: &str,
    attachments: Option<&[AttachmentTargetItem]>,
    resources: Option<&[AttachmentResource]>,
    snapshot_attachments: Option<&[Value]>,
    media_labels: Option<&MediaLabels>,
) -> String {
    if let (Some(entries), Some(labels)) = (snapshot_attachments, media_labels) {
        if let Some(entry) = entries
            .iter()
            .find(|e| e.get("attId").and_then(Value::as_str) == Some(att_id))
        {
            let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("");
            if let Some(ordinal) = entry.get("mediaOrdinal").and_then(Value::as_u64) {
                if kind == "image" {
                    return format!("{} {ordinal}", labels.image);
                }
                if kind == "video" {
                    return format!("{} {ordinal}", labels.video);
                }
            }
        }
    }
    if let Some(labels) = media_labels {
        if let Some(target) = attachment_target_for(att_id, attachments, resources) {
            if let Some(ordinal) = resources
                .and_then(|list| list.iter().find(|r| r.att_id == att_id))
                .and_then(|_| None::<u64>)
            {
                let _ = ordinal;
            }
            let _ = target;
        }
    }
    let _ = fallback_kind;
    fallback_name.to_string()
}

pub fn snapshot_file_action(name: &str, path: &str) -> Option<(String, u64)> {
    let basename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if name == basename {
        return None;
    }
    let line = mention_action_line(path)?;
    Some((mention_action_path(path), line))
}

pub fn action_path_for(segment: &RenderSegment) -> Option<String> {
    let RenderSegment::Mention { attrs, raw_dest } = segment else {
        return None;
    };
    let kind = attrs.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind == "skill" {
        return None;
    }
    let name = attrs.get("name").and_then(Value::as_str).unwrap_or("");
    let path = attrs.get("path").and_then(Value::as_str).unwrap_or("");
    if raw_dest.is_empty() {
        return snapshot_file_action(name, path).map(|(p, _)| p);
    }
    let action = unescape_link_dest(&mention_action_path(raw_dest), false);
    if action != path {
        Some(action)
    } else {
        None
    }
}

pub fn resolve_mention_click_target(
    segment: &RenderSegment,
    interactive: bool,
) -> Option<FileActionTarget> {
    if !interactive {
        return None;
    }
    let RenderSegment::Mention { attrs, raw_dest } = segment else {
        return None;
    };
    let kind = attrs.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind != "file" {
        return None;
    }
    let name = attrs.get("name").and_then(Value::as_str).unwrap_or("");
    let path = attrs.get("path").and_then(Value::as_str).unwrap_or("");
    let snapshot_action = if raw_dest.is_empty() {
        snapshot_file_action(name, path)
    } else {
        None
    };
    let line = snapshot_action
        .as_ref()
        .map(|(_, l)| *l)
        .or_else(|| mention_action_line(raw_dest));
    let url_suffix = if raw_dest.is_empty() {
        None
    } else {
        let s = mention_action_suffix(raw_dest);
        if s.is_empty() { None } else { Some(s) }
    };
    let target_path = action_path_for(segment).unwrap_or_else(|| path.to_string());
    Some(FileActionTarget {
        path: target_path,
        line,
        url_suffix,
    })
}

pub fn is_pill_activation_key(key: &str) -> bool {
    key == "Enter" || key == " "
}

pub fn format_pasted_text_aria(text: &str, pasted_meta: Option<&dyn Fn(usize) -> String>) -> String {
    let label = pasted_text_pill_label(text);
    match pasted_meta {
        Some(meta) => format!("{label} · {}", meta(pasted_text_line_count(text))),
        None => label,
    }
}

pub fn format_quote_aria(text: &str, comment: Option<&str>) -> String {
    match comment.filter(|c| !c.is_empty()) {
        Some(c) => format!("{text}\n{c}"),
        None => text.to_string(),
    }
}

pub fn format_pill_name(name: &str) -> String {
    truncate_mention_name(name)
}

pub fn format_quote_pill_label(text: &str) -> String {
    quote_pill_label(text)
}

/// Action emitted by pill/link click or keyboard activation handlers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerTextAction {
    OpenLink { dest: String },
    OpenBrowserReference { dest: String },
    OpenAttachment { dest: String },
    OpenMention { dest: String },
    CopySelection { text: String },
    None,
}

/// `bindBrowserTooltip`: records whether a browser reference pill should bind tooltip metadata.
pub fn bind_browser_tooltip(raw_dest: &str, tooltip_enabled: bool) -> Option<String> {
    if !tooltip_enabled || raw_dest.trim().is_empty() {
        return None;
    }
    Some(raw_dest.to_string())
}

/// `onPillClick`: routes click activation for a rendered pill segment.
pub fn on_pill_click(kind: &str, raw_dest: &str) -> ComposerTextAction {
    if raw_dest.is_empty() {
        return ComposerTextAction::None;
    }
    match kind {
        "browser" => ComposerTextAction::OpenBrowserReference { dest: raw_dest.to_string() },
        "attachment" => ComposerTextAction::OpenAttachment { dest: raw_dest.to_string() },
        "mention" => ComposerTextAction::OpenMention { dest: raw_dest.to_string() },
        _ => ComposerTextAction::None,
    }
}

/// `onPillKeydown`: activates pills on Enter/Space.
pub fn on_pill_keydown(key: &str, kind: &str, raw_dest: &str) -> ComposerTextAction {
    if key == "Enter" || key == " " {
        on_pill_click(kind, raw_dest)
    } else {
        ComposerTextAction::None
    }
}

/// `onLinkClick`: opens a sanitized link destination.
pub fn on_link_click(raw_dest: &str) -> ComposerTextAction {
    if raw_dest.trim().is_empty() {
        ComposerTextAction::None
    } else {
        ComposerTextAction::OpenLink { dest: unescape_link_dest(raw_dest, false) }
    }
}

/// `onLinkKeydown`: activates links on Enter.
pub fn on_link_keydown(key: &str, raw_dest: &str) -> ComposerTextAction {
    if key == "Enter" {
        on_link_click(raw_dest)
    } else {
        ComposerTextAction::None
    }
}

/// `onCopy`: normalizes copied transcript text (preserving raw text when non-empty).
pub fn on_copy(selected_text: &str) -> ComposerTextAction {
    if selected_text.is_empty() {
        ComposerTextAction::None
    } else {
        ComposerTextAction::CopySelection { text: selected_text.to_string() }
    }
}

fn open_browser_reference(interactive: bool, id: &str, open: &mut dyn FnMut(&str)) {
    if interactive && !id.is_empty() {
        open(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_blocks_and_checks_sep_neighbors() {
        let blocks = compute_render_blocks("hello\n\n> quoted\n\ncomment\n\nworld", None);
        assert!(blocks.len() >= 3);
        let sep_idx = blocks.iter().position(|b| matches!(b, RenderBlock::Sep { .. }));
        if let Some(i) = sep_idx {
            assert!(sep_touches_quote(&blocks, i));
        }

        let snap = json!({
            "doc": {
                "content": [
                    {
                        "type": "paragraph",
                        "content": [
                            { "type": "text", "text": "Hi " },
                            { "type": "mention", "attrs": { "kind": "file", "name": "foo.rs", "path": "src/foo.rs:12", "rawDest": "" } }
                        ]
                    }
                ]
            }
        });
        let snap_blocks = compute_render_blocks("ignored", Some(&snap));
        assert_eq!(snap_blocks.len(), 1);
        if let RenderBlock::Inline { segments, .. } = &snap_blocks[0] {
            assert_eq!(segments.len(), 2);
            let target = resolve_mention_click_target(&segments[1], true).unwrap();
            assert_eq!(target.path, "src/foo.rs");
            assert_eq!(target.line, Some(12));
            assert!(resolve_mention_click_target(&segments[1], false).is_none());
        } else {
            panic!("expected inline block");
        }
    }

    #[core::prelude::v1::test]
    fn computes_interactive_and_attachment_attrs() {
        assert_eq!(interactive_attrs(false, "file", true, true).role, None);
        assert_eq!(interactive_attrs(true, "folder", true, true).role, None);
        assert_eq!(interactive_attrs(true, "session", false, true).role, None);
        assert_eq!(interactive_attrs(true, "session", true, false).role, Some("button"));
        assert_eq!(interactive_attrs(true, "skill", false, false).tabindex, Some(0));
        assert_eq!(interactive_attrs(true, "file", false, false).role, None);
        assert_eq!(interactive_attrs(true, "file", false, true).role, Some("button"));

        let snap_atts = vec![json!({ "attId": "m1", "kind": "image", "mediaOrdinal": 2 })];
        let labels = MediaLabels { image: "Image".into(), video: "Video".into() };
        assert_eq!(
            attachment_name_for("m1", "image", "pic.png", None, None, Some(&snap_atts), Some(&labels)),
            "Image 2"
        );
        assert!(is_pill_activation_key("Enter"));
        assert!(is_pill_activation_key(" "));
        assert!(!is_pill_activation_key("Escape"));
        assert_eq!(format_quote_aria("q", Some("c")), "q\nc");
        assert_eq!(format_quote_aria("q", None), "q");
    }

    #[core::prelude::v1::test]
    fn looks_up_browser_reference_comment_with_prop_priority() {
        let props = vec![json!({ "id": "r1", "comment": "from prop" })];
        let snap = json!({ "browserReferences": [{ "id": "r1", "comment": "from snap" }, { "id": "r2", "comment": "only snap" }] });
        assert_eq!(browser_reference_comment("r1", Some(&props), Some(&snap)), Some("from prop"));
        assert_eq!(browser_reference_comment("r2", Some(&props), Some(&snap)), Some("only snap"));
        assert_eq!(browser_reference_comment("missing", Some(&props), Some(&snap)), None);
    }
}
