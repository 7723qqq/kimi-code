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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerEditorOptions {
    pub initialText: String,
    pub initialSnapshot: Value,
    pub onChange: Value,
    pub onSnapshotChange: Value,
    pub onBrowserReferenceOpen: Value,
    pub onBrowserReferencesChange: Value,
    pub handleKeyDown: Value,
    pub onBlur: Value,
    pub onWorkModeDismiss: Value,
    pub onCompositionStart: Value,
    pub onCompositionEnd: Value,
    pub pastedTextMeta: Value,
    pub resolveLinkTitle: Value,
    pub sessionLinks: Value,
    pub enabled: Value,
    pub title: Value,
    pub loadTitle: Value,
    pub recognizeSlashCommands: bool,
    pub slashCommands: Vec<Value>,
    pub attachments: Value,
    pub initialEntries: Vec<Value>,
    pub onInventoryChange: Value,
    pub getEntries: Value,
    pub upsertEntry: Value,
    pub patchEntry: Value,
    pub attId: String,
    pub patch: Value,
    pub referenceName: Value,
    pub subscribe: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerEditorApi {
    pub dom: Value,
    pub items: Value,
    pub attrs: Value,
    pub pos: f64,
    pub range: Value,
    pub reference: bool,
}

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
