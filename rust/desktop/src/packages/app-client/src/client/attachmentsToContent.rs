//! Port of packages/app-client/src/client/attachmentsToContent.ts.

#[derive(Clone, Debug, PartialEq)]
pub struct PromptAttachment {
    pub client_id: Option<String>,
    pub file_id: String,
    pub kind: String,
    pub session_id: Option<String>,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<f64>,
    pub media_ordinal: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnAttachment {
    pub kind: String,
    pub url: String,
    pub file_id: String,
    pub session_id: Option<String>,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<f64>,
    pub media_ordinal: Option<i64>,
}

pub trait AttachmentUrlApi {
    fn get_file_url(&self, file_id: &str) -> String;
    fn get_session_media_url(&self, session_id: &str, file_id: &str) -> String;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAttachmentUrlApi {
    pub origin: String,
}

impl AttachmentUrlApi for DesktopAttachmentUrlApi {
    fn get_file_url(&self, file_id: &str) -> String {
        format!("{}/api/files/{file_id}", self.origin.trim_end_matches('/'))
    }
    fn get_session_media_url(&self, session_id: &str, file_id: &str) -> String {
        format!("{}/api/sessions/{session_id}/media/{file_id}", self.origin.trim_end_matches('/'))
    }
}

pub fn prompt_attachment_to_turn_attachment(
    api: &dyn AttachmentUrlApi,
    att: &PromptAttachment,
) -> TurnAttachment {
    let session_id = if att.kind == "file" {
        None
    } else {
        att.session_id.clone()
    };
    let url = match session_id.as_deref() {
        Some(session_id) => api.get_session_media_url(session_id, &att.file_id),
        None => api.get_file_url(&att.file_id),
    };
    TurnAttachment {
        kind: att.kind.clone(),
        url,
        file_id: att.file_id.clone(),
        session_id,
        name: att.name.clone(),
        media_type: att.media_type.clone(),
        size: att.size,
        media_ordinal: att.media_ordinal,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageSource {
    File { file_id: String },
    SessionMedia { file_id: String },
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MessageContentPart {
    Text { text: String },
    Image { source: MessageSource, name: Option<String> },
    Video { source: MessageSource, name: Option<String> },
    File { file_id: String, name: String, media_type: String, size: f64 },
    Other,
}

pub fn content_to_attachments(
    content: &[MessageContentPart],
    session_id: &str,
) -> Vec<PromptAttachment> {
    let mut attachments = Vec::new();
    for part in content {
        match part {
            MessageContentPart::File { file_id, name, media_type, size } => {
                attachments.push(PromptAttachment {
                    client_id: None,
                    file_id: file_id.clone(),
                    kind: "file".to_string(),
                    session_id: None,
                    name: Some(name.clone()),
                    media_type: Some(media_type.clone()),
                    size: Some(*size),
                    media_ordinal: None,
                });
            }
            MessageContentPart::Image { source, name }
            | MessageContentPart::Video { source, name } => {
                let part_kind = if matches!(part, MessageContentPart::Image { .. }) {
                    "image"
                } else {
                    "video"
                };
                match source {
                    MessageSource::File { file_id } => attachments.push(PromptAttachment {
                        client_id: None,
                        file_id: file_id.clone(),
                        kind: part_kind.to_string(),
                        session_id: None,
                        name: name.clone(),
                        media_type: None,
                        size: None,
                        media_ordinal: None,
                    }),
                    MessageSource::SessionMedia { file_id } => attachments.push(PromptAttachment {
                        client_id: None,
                        file_id: file_id.clone(),
                        kind: part_kind.to_string(),
                        session_id: Some(session_id.to_string()),
                        name: name.clone(),
                        media_type: None,
                        size: None,
                        media_ordinal: None,
                    }),
                    MessageSource::Other => {}
                }
            }
            MessageContentPart::Text { .. } | MessageContentPart::Other => {}
        }
    }
    attachments
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkillAttachmentSource {
    SessionMedia { file_id: String },
    File { file_id: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkillAttachmentContent {
    Text { text: String },
    Image { source: SkillAttachmentSource, name: Option<String> },
    Video { source: SkillAttachmentSource, name: Option<String> },
    File { file_id: String, name: String, media_type: String, size: f64 },
}

pub fn attachments_to_content(attachments: Option<&[PromptAttachment]>) -> Vec<SkillAttachmentContent> {
    let mut parts = Vec::new();
    for att in attachments.unwrap_or(&[]) {
        match att.kind.as_str() {
            "video" => {
                let source = match att.session_id.as_deref() {
                    Some(_) => SkillAttachmentSource::SessionMedia { file_id: att.file_id.clone() },
                    None => SkillAttachmentSource::File { file_id: att.file_id.clone() },
                };
                parts.push(SkillAttachmentContent::Video { source, name: att.name.clone() });
            }
            "file" => {
                let media_type = match att.media_type.as_deref() {
                    Some(value) if !value.is_empty() => value.to_string(),
                    _ => "application/octet-stream".to_string(),
                };
                parts.push(SkillAttachmentContent::File {
                    file_id: att.file_id.clone(),
                    name: att.name.clone().unwrap_or_default(),
                    media_type,
                    size: att.size.unwrap_or(0.0),
                });
            }
            _ => {
                let source = match att.session_id.as_deref() {
                    Some(_) => SkillAttachmentSource::SessionMedia { file_id: att.file_id.clone() },
                    None => SkillAttachmentSource::File { file_id: att.file_id.clone() },
                };
                parts.push(SkillAttachmentContent::Image { source, name: att.name.clone() });
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Api;

    impl AttachmentUrlApi for Api {
        fn get_file_url(&self, file_id: &str) -> String {
            format!("file://{file_id}")
        }
        fn get_session_media_url(&self, session_id: &str, file_id: &str) -> String {
            format!("session://{session_id}/{file_id}")
        }
    }

    fn att(kind: &str, session: Option<&str>) -> PromptAttachment {
        PromptAttachment {
            client_id: None,
            file_id: "f1".to_string(),
            kind: kind.to_string(),
            session_id: session.map(str::to_string),
            name: Some("n".to_string()),
            media_type: None,
            size: None,
            media_ordinal: None,
        }
    }

    #[core::prelude::v1::test]
    fn maps_prompt_attachments_to_turn_attachments() {
        let image = prompt_attachment_to_turn_attachment(&Api, &att("image", Some("s1")));
        assert_eq!(
            image,
            TurnAttachment {
                kind: "image".to_string(),
                url: "session://s1/f1".to_string(),
                file_id: "f1".to_string(),
                session_id: Some("s1".to_string()),
                name: Some("n".to_string()),
                media_type: None,
                size: None,
                media_ordinal: None,
            }
        );
        let file = prompt_attachment_to_turn_attachment(&Api, &att("file", Some("s1")));
        assert_eq!(file.session_id, None);
        assert_eq!(file.url, "file://f1");
    }

    #[core::prelude::v1::test]
    fn converts_message_content_parts_back_to_prompt_attachments() {
        let content = vec![
            MessageContentPart::Text { text: "hi".to_string() },
            MessageContentPart::File {
                file_id: "f1".to_string(),
                name: "a.txt".to_string(),
                media_type: "text/plain".to_string(),
                size: 12.0,
            },
            MessageContentPart::Image {
                source: MessageSource::SessionMedia { file_id: "m1".to_string() },
                name: None,
            },
            MessageContentPart::Video {
                source: MessageSource::File { file_id: "v1".to_string() },
                name: Some("clip".to_string()),
            },
            MessageContentPart::Image { source: MessageSource::Other, name: None },
        ];
        let attachments = content_to_attachments(&content, "s1");
        assert_eq!(attachments.len(), 3);
        assert_eq!(attachments[0].kind, "file");
        assert_eq!(attachments[1].session_id.as_deref(), Some("s1"));
        assert_eq!(attachments[2].kind, "video");
        assert_eq!(attachments[2].name.as_deref(), Some("clip"));
    }

    #[core::prelude::v1::test]
    fn converts_attachments_to_content_with_defaults() {
        let mut file = att("file", Some("ignored"));
        file.name = None;
        file.size = None;
        let video = att("video", Some("s1"));
        let image = att("image", None);
        let parts = attachments_to_content(Some(&[file, video, image]));
        assert_eq!(
            parts[0],
            SkillAttachmentContent::File {
                file_id: "f1".to_string(),
                name: String::new(),
                media_type: "application/octet-stream".to_string(),
                size: 0.0,
            }
        );
        assert_eq!(
            parts[1],
            SkillAttachmentContent::Video {
                source: SkillAttachmentSource::SessionMedia { file_id: "f1".to_string() },
                name: Some("n".to_string()),
            }
        );
        assert_eq!(
            parts[2],
            SkillAttachmentContent::Image {
                source: SkillAttachmentSource::File { file_id: "f1".to_string() },
                name: Some("n".to_string()),
            }
        );
        assert!(attachments_to_content(None).is_empty());
    }
}