//! Port of `packages/app-composer/src/runtime/contracts.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-composer/src/runtime/contracts.ts";
pub const TS_LINES: usize = 93;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ComposerEditorOptions", "interface"),
    ("ComposerEditorApi", "interface"),
];

use std::rc::Rc;
use crate::packages::app_composer::src::features::attachment::entry::{AttachmentEntry, AttachmentEntryPatch};
use crate::packages::app_composer::src::features::attachment::inventory::AttachmentInventoryState;
use crate::packages::app_composer::src::features::pasted_text::pill::PastedTextMeta;
use crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot;
use crate::packages::app_core::src::lib::slash_commands::SlashCommand;

pub type ComposerCallback = Rc<dyn Fn()>;
pub type ComposerTextCallback = Rc<dyn Fn(&str)>;
pub type ComposerTitleResolver = Rc<dyn Fn(&str) -> Option<String>>;

#[derive(Default)]
pub struct ComposerSessionLinks {
    pub enabled: Option<Rc<dyn Fn() -> bool>>,
    pub title: Option<ComposerTitleResolver>,
    pub load_title: Option<ComposerTitleResolver>,
}

#[derive(Default)]
pub struct ComposerAttachmentOptions {
    pub initial_entries: Vec<AttachmentEntry>,
    pub on_inventory_change: Option<Rc<dyn Fn(&AttachmentInventoryState)>>,
    pub get_entries: Option<Rc<dyn Fn() -> Vec<AttachmentEntry>>>,
    pub upsert_entry: Option<Rc<dyn Fn(AttachmentEntry)>>,
    pub patch_entry: Option<Rc<dyn Fn(&str, AttachmentEntryPatch)>>,
    pub reference_name: Option<Rc<dyn Fn(&AttachmentEntry) -> String>>,
    pub subscribe: Option<Rc<dyn Fn(ComposerCallback) -> Box<dyn Fn()>>>,
}

#[derive(Default)]
pub struct ComposerEditorOptions {
    pub initial_text: String,
    pub initial_snapshot: Option<ComposerDocumentSnapshot>,
    pub on_change: Option<ComposerTextCallback>,
    pub on_snapshot_change: Option<ComposerCallback>,
    pub on_browser_reference_open: Option<Rc<dyn Fn(&str, u64)>>,
    pub on_browser_references_change: Option<ComposerCallback>,
    pub handle_key_down: Option<Rc<dyn Fn(&str) -> bool>>,
    pub on_blur: Option<ComposerCallback>,
    pub on_work_mode_dismiss: Option<ComposerCallback>,
    pub on_composition_start: Option<ComposerCallback>,
    pub on_composition_end: Option<ComposerCallback>,
    pub pasted_text_meta: Option<PastedTextMeta>,
    pub resolve_link_title: Option<ComposerTitleResolver>,
    pub session_links: Option<ComposerSessionLinks>,
    pub recognize_slash_commands: Option<bool>,
    pub slash_commands: Vec<SlashCommand>,
    pub attachments: ComposerAttachmentOptions,
}

pub type ComposerEditorApi = crate::packages::app_composer::src::runtime::createEditor::DesktopComposerEditor;

/// A text range in the composer, used by every API method taking
/// `{ start, end }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

/// `insertAttachment(attrs, target?: number | { start, end })`: a bare number
/// targets a collapse at that offset, a range stays a range.
pub fn attachment_target_range(target: Option<AttachmentTarget>) -> Option<TextRange> {
    match target? {
        AttachmentTarget::Position(pos) => Some(TextRange { start: pos, end: pos }),
        AttachmentTarget::Range(range) => Some(range),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentTarget {
    Position(usize),
    Range(TextRange),
}

/// `insertAttachments` items carry an optional pos or range; range wins.
pub fn insertion_range(pos: Option<usize>, range: Option<TextRange>) -> Option<TextRange> {
    range.or_else(|| pos.map(|pos| TextRange { start: pos, end: pos }))
}

/// `setPlaceholder(text, opts)`: whitespace-only placeholders only apply when
/// explicitly allowed.
pub fn placeholder_applies(text: &str, allow_whitespace: bool) -> bool {
    !text.is_empty() && (allow_whitespace || !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_attachment_targets_and_placeholders() {
        assert_eq!(attachment_target_range(None), None);
        assert_eq!(attachment_target_range(Some(AttachmentTarget::Position(3))), Some(TextRange { start: 3, end: 3 }));
        assert_eq!(
            attachment_target_range(Some(AttachmentTarget::Range(TextRange { start: 1, end: 4 }))),
            Some(TextRange { start: 1, end: 4 })
        );
        assert_eq!(insertion_range(Some(2), None), Some(TextRange { start: 2, end: 2 }));
        assert_eq!(insertion_range(Some(2), Some(TextRange { start: 0, end: 5 })), Some(TextRange { start: 0, end: 5 }));
        assert_eq!(insertion_range(None, None), None);
        assert!(placeholder_applies("typing", false));
        assert!(!placeholder_applies("   ", false));
        assert!(placeholder_applies("   ", true));
        assert!(!placeholder_applies("", true));
    }
}
