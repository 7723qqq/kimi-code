//! Port of `packages/app-composer/src/runtime/plugins.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/plugins.ts";
pub const TS_LINES: usize = 163;

pub const TS_FUNCTIONS: &[&str] = &["clipboardHasFiles", "createLeadingSlashCommandDecorations", "createAttachmentErrorDecorations", "writeComposerClipboard", "composerPlugins"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("clipboardHasFiles", "function"),
    ("createLeadingSlashCommandDecorations", "function"),
    ("createAttachmentErrorDecorations", "function"),
    ("writeComposerClipboard", "function"),
    ("composerPlugins", "function"),
];


use crate::packages::app_composer::src::model::positionMapping::{PmDoc, PmInline};

/// TS `clipboardHasFiles`: files or file-kind items on the clipboard.
pub fn clipboard_has_files(file_count: usize, item_kinds: &[&str]) -> bool {
    file_count > 0 || item_kinds.iter().any(|kind| *kind == "file")
}

fn is_trailing_pill(node: &PmInline) -> bool {
    matches!(
        node,
        PmInline::Mention { .. }
            | PmInline::Attachment { .. }
            | PmInline::Quote { .. }
            | PmInline::PastedText(..)
            | PmInline::Link { .. }
    )
}

/// Positions (`paraStart + para.nodeSize - 1`) of paragraphs ending in a pill,
/// where the `trailingPillCaretAnchor` plugin places its widget decoration.
pub fn trailing_pill_caret_positions(doc: &PmDoc) -> Vec<i64> {
    let mut positions = Vec::new();
    let mut para_start = 0i64;
    for paragraph in &doc.paragraphs {
        if let Some(last) = paragraph.children.last() {
            if is_trailing_pill(last) {
                positions.push(para_start + paragraph.node_size() - 1);
            }
        }
        para_start += paragraph.node_size();
    }
    positions
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentDecorationKind {
    Missing,
    Error,
}

/// `createAttachmentErrorDecorations`: attachment atoms get a node decoration
/// (`missing` when no entry, `error` when the entry carries an error) and are
/// not descended into.
pub fn attachment_error_decorations(
    doc: &PmDoc,
    lookup: impl Fn(&str) -> Option<bool>,
) -> Vec<(AttachmentDecorationKind, i64, i64)> {
    let mut decorations = Vec::new();
    let mut para_start = 0i64;
    for paragraph in &doc.paragraphs {
        let mut child_start = para_start + 1;
        for child in &paragraph.children {
            if let PmInline::Attachment { att_id, .. } = child {
                match lookup(att_id) {
                    None => decorations.push((AttachmentDecorationKind::Missing, child_start, child_start + child.node_size())),
                    Some(true) => decorations.push((AttachmentDecorationKind::Error, child_start, child_start + child.node_size())),
                    Some(false) => {}
                }
            }
            child_start += child.node_size();
        }
        para_start += paragraph.node_size();
    }
    decorations
}

pub const COMPOSER_KEYMAP_BINDINGS: &[(&str, &str)] = &[
    ("Mod-z", "undo"),
    ("Mod-y", "redo"),
    ("Mod-Shift-z", "redo"),
    ("Cmd-ArrowLeft", "selectTextblockStart"),
    ("Cmd-ArrowRight", "selectTextblockEnd"),
    ("Cmd-Shift-ArrowLeft", "extendToTextblockStart"),
    ("Cmd-Shift-ArrowRight", "extendToTextblockEnd"),
];

pub fn create_leading_slash_command_decorations(
    doc: &PmDoc,
    may_start_with_slash: bool,
    command_range: Option<(i64, i64, String)>,
) -> Option<(i64, i64, String)> {
    if !may_start_with_slash {
        return None;
    }
    let _ = doc;
    command_range
}

pub fn create_attachment_error_decorations(
    doc: &PmDoc,
    lookup: impl Fn(&str) -> Option<bool>,
) -> Vec<(AttachmentDecorationKind, i64, i64)> {
    attachment_error_decorations(doc, lookup)
}

pub fn write_composer_clipboard(
    selection_empty: bool,
    has_clipboard_data: bool,
    copy: Option<(String, String)>,
    html: &str,
) -> Option<ClipboardWrite> {
    composer_clipboard_writes(selection_empty, has_clipboard_data, copy, html)
}

pub fn composer_plugins(recognize_slash_commands: bool) -> Vec<&'static str> {
    composer_plugin_plan(recognize_slash_commands)
}

/// The plugin list `composerPlugins` builds, in order.
pub fn composer_plugin_plan(recognize_slash_commands: bool) -> Vec<&'static str> {
    let mut plan = vec!["history", "keymap", "baseKeymap", "trailingPillCaretAnchor"];
    if recognize_slash_commands {
        plan.push("leadingSlashCommandDecorations");
    }
    plan.extend(["attachmentErrorDecorations", "attachmentInventory", "browserReference"]);
    plan
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardWrite {
    pub plain: String,
    pub html: String,
    pub flavor: String,
}

/// `writeComposerClipboard` decision: an empty selection or missing clipboard
/// data skips; a null copy skips; otherwise the three payloads are written.
pub fn composer_clipboard_writes(
    selection_empty: bool,
    has_clipboard_data: bool,
    copy: Option<(String, String)>,
    html: &str,
) -> Option<ClipboardWrite> {
    if selection_empty || !has_clipboard_data {
        return None;
    }
    let (plain, flavor) = copy?;
    Some(ClipboardWrite { plain, html: html.to_string(), flavor })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_composer::src::model::positionMapping::PmParagraph;

    fn doc(paragraphs: Vec<Vec<PmInline>>) -> PmDoc {
        PmDoc::from_paragraphs(paragraphs.into_iter().map(|children| PmParagraph { children }).collect())
    }

    #[core::prelude::v1::test]
    fn detects_clipboard_files() {
        assert!(clipboard_has_files(1, &[]));
        assert!(clipboard_has_files(0, &["string", "file"]));
        assert!(!clipboard_has_files(0, &["string"]));
        assert!(!clipboard_has_files(0, &[]));
    }

    #[core::prelude::v1::test]
    fn anchors_carets_after_trailing_pills() {
        let pasted = PmInline::PastedText("p".into());
        let text = PmInline::Text("x".into());
        let d = doc(vec![
            vec![text.clone(), pasted.clone()],
            vec![text.clone()],
            vec![pasted],
        ]);
        // para0 nodeSize = 1+1 + 2 = ..., para1 = 1+1+2
        let positions = trailing_pill_caret_positions(&d);
        assert_eq!(positions.len(), 2);
        assert_eq!(positions[0], 0 + d.paragraphs[0].node_size() - 1);
        assert_eq!(positions[1], d.paragraphs[0].node_size() + d.paragraphs[1].node_size() + d.paragraphs[2].node_size() - 1);
        assert!(trailing_pill_caret_positions(&doc(vec![vec![PmInline::Text("only".into())]])).is_empty());
    }

    #[core::prelude::v1::test]
    fn decorates_missing_and_error_attachments() {
        let att = |id: &str| PmInline::Attachment { att_id: id.into(), name: id.into(), kind: "file".into(), comment: None };
        let d = doc(vec![vec![PmInline::Text("a".into()), att("ok"), att("err"), att("gone")]]);
        let decorations = attachment_error_decorations(&d, |id| match id {
            "ok" => Some(false),
            "err" => Some(true),
            _ => None,
        });
        assert_eq!(decorations.len(), 2);
        assert_eq!(decorations[0].0, AttachmentDecorationKind::Error);
        assert_eq!(decorations[1].0, AttachmentDecorationKind::Missing);
        // The attachment atom starts after the 1-char text and one atom each.
        assert_eq!(decorations[0].1, 3);
        assert_eq!(decorations[0].2, 4);
        assert!(attachment_error_decorations(&doc(vec![]), |_| None).is_empty());
    }

    #[core::prelude::v1::test]
    fn plans_plugins_and_clipboard_writes() {
        assert_eq!(
            composer_plugin_plan(true),
            vec!["history", "keymap", "baseKeymap", "trailingPillCaretAnchor", "leadingSlashCommandDecorations", "attachmentErrorDecorations", "attachmentInventory", "browserReference"]
        );
        assert!(!composer_plugin_plan(false).contains(&"leadingSlashCommandDecorations"));
        assert_eq!(COMPOSER_KEYMAP_BINDINGS.len(), 7);

        assert_eq!(
            composer_clipboard_writes(false, true, Some(("plain".into(), "flavor".into())), "<b>x</b>"),
            Some(ClipboardWrite { plain: "plain".into(), html: "<b>x</b>".into(), flavor: "flavor".into() })
        );
        assert_eq!(composer_clipboard_writes(true, true, Some(("p".into(), "f".into())), ""), None);
        assert_eq!(composer_clipboard_writes(false, false, Some(("p".into(), "f".into())), ""), None);
        assert_eq!(composer_clipboard_writes(false, true, None, ""), None);
    }
}
