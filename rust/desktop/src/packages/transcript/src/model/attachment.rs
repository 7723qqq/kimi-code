//! Port of packages/transcript/src/model/attachment.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::AttachmentId;

pub const TS_SOURCE: &str = "packages/transcript/src/model/attachment.ts";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentSource {
    Url { url: String },
    File { file_id: String },
    SessionMedia { file_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptAttachment {
    pub attachment_id: AttachmentId,
    pub media_type: String,
    pub name: Option<String>,
    pub size: Option<i64>,
    pub source: Option<AttachmentSource>,
    pub placeholder: Option<String>,
}