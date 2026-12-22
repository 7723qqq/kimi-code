//! Port of packages/transcript/src/model/attachment.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::AttachmentId;

pub const TS_SOURCE: &str = "packages/transcript/src/model/attachment.ts";
pub const TS_LINES: usize = 15;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AttachmentSource", "type"),
    ("TranscriptAttachment", "interface"),
];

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

#[cfg(test)]
mod tests {
    use super::{AttachmentSource, TranscriptAttachment};

    fn attachment(media_type: &str) -> TranscriptAttachment {
        TranscriptAttachment {
            attachment_id: "att_1".to_string(),
            media_type: media_type.to_string(),
            name: Some("photo.png".to_string()),
            size: Some(1024),
            source: Some(AttachmentSource::Url { url: "https://example.com/p.png".to_string() }),
            placeholder: Some("[image]".to_string()),
        }
    }

    #[core::prelude::v1::test]
    fn attachment_shape_holds_every_optional_field() {
        let att = attachment("image/png");
        assert_eq!(att.attachment_id, "att_1");
        assert_eq!(att.media_type, "image/png");
        assert_eq!(att.name.as_deref(), Some("photo.png"));
        assert_eq!(att.size, Some(1024));
        assert_eq!(att.placeholder.as_deref(), Some("[image]"));
    }

    #[core::prelude::v1::test]
    fn attachment_optionals_default_to_none() {
        let att = TranscriptAttachment {
            attachment_id: "att_2".to_string(),
            media_type: "application/octet-stream".to_string(),
            name: None,
            size: None,
            source: None,
            placeholder: None,
        };
        assert_eq!(att.name, None);
        assert_eq!(att.size, None);
        assert_eq!(att.source, None);
        assert_eq!(att.placeholder, None);
    }

    #[core::prelude::v1::test]
    fn attachment_source_variants_match_the_ts_union() {
        let url = AttachmentSource::Url { url: "https://example.com/a".to_string() };
        let file = AttachmentSource::File { file_id: "f1".to_string() };
        let session_media = AttachmentSource::SessionMedia { file_id: "f1".to_string() };

        assert_eq!(url, AttachmentSource::Url { url: "https://example.com/a".to_string() });
        assert_eq!(file, AttachmentSource::File { file_id: "f1".to_string() });
        assert_eq!(session_media, AttachmentSource::SessionMedia { file_id: "f1".to_string() });

        assert_ne!(file, session_media);
        assert_ne!(url, file);
    }

    #[core::prelude::v1::test]
    fn attachment_equality_is_structural() {
        assert_eq!(attachment("image/png"), attachment("image/png"));
        assert_ne!(attachment("image/png"), attachment("image/jpeg"));
    }
}