//! Port of `packages/app-composer/src/transcript/mentionTooltip.ts` (1350 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-composer/src/transcript/mentionTooltip.ts";
pub const TS_LINES: usize = 1350;

pub const TS_FUNCTIONS: &[&str] = &["buildMentionPathTooltip", "buildAttachmentTooltip", "buildAttachmentMediaPopover", "buildQuoteTooltip", "buildPastedTextTooltip", "buildMentionSkillTooltip", "startMentionTooltip"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("MentionTooltipSkillInfo", "interface"),
    ("AttachmentOpenTarget", "interface"),
    ("LinkCardMount", "interface"),
    ("MentionTooltipHost", "interface"),
    ("MediaUploadState", "type"),
    ("buildMentionPathTooltip", "function"),
    ("buildAttachmentTooltip", "function"),
    ("buildAttachmentMediaPopover", "function"),
    ("buildQuoteTooltip", "function"),
    ("buildPastedTextTooltip", "function"),
    ("buildMentionSkillTooltip", "function"),
    ("startMentionTooltip", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionTooltipSkillInfo {
    pub name: String,
    pub description: String,
    pub path: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentOpenTarget {
    pub url: String,
    pub fileId: String,
    pub name: String,
    pub mediaType: String,
    pub kind: String,
    pub sessionId: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkCardMount {
    pub container: Value,
    pub attrs: Value,
    pub editable: bool,
    pub initialMode: String,
    pub setEditing: Value,
    pub save: Value,
    pub remove: Value,
    pub close: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MentionTooltipHost {
    pub resolveSkill: Value,
    pub openPath: Value,
    pub openAttachment: Value,
    pub openSkillLabel: Value,
    pub copyPathLabel: Value,
    pub attachmentErrorLabel: Value,
    pub resolveAttachmentPreviewUrl: Value,
    pub mediaFullscreenLabel: Value,
    pub mediaPreviewStateLabel: Value,
    pub mediaUploadStateLabel: Value,
    pub copyQuoteLabel: Value,
    pub mountLinkCard: Value,
    pub viewPastedTextLabel: Value,
    pub openPastedText: Value,
    pub pastedTextStats: Value,
    pub copyCommentLabel: Value,
    pub quoteBlockLabel: Value,
    pub commentBlockLabel: Value,
    pub skillsLoaded: Value,
    pub probePath: Value,
    pub probeScope: Value,
}
pub type MediaUploadState = Value;
