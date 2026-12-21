//! Port of `packages/transcript/src/contract/promptContent.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::transcript::src::contract::mediaRef::{daemon_file_ref_from_pairing_part, MediaRefPart, PairingMediaKind};
use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/transcript/src/contract/promptContent.ts";
pub const TS_LINES: usize = 81;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptContentInputPart {
    pub r#type: String,
    pub text: Option<String>,
    pub meta: Option<Value>,
    pub image_url: Option<Value>,
    pub video_url: Option<Value>,
}

impl PromptContentInputPart {
    fn as_media_ref(&self) -> MediaRefPart {
        MediaRefPart { r#type: self.r#type.clone(), text: self.text.clone(), image_url: self.image_url.clone(), video_url: self.video_url.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptContentSource {
    Url { url: String, id: Option<String> },
    Base64 { media_type: String, data: String },
    SessionMedia { file_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptContentPart {
    Text { text: String },
    Image { source: PromptContentSource, name: Option<String> },
    Video { source: PromptContentSource, name: Option<String> },
}

fn field(value: Option<&Value>, key: &str) -> Option<String> {
    value.and_then(|v| v.get(key)).and_then(Value::as_str).map(str::to_string)
}

fn parse_data_url(url: &str) -> Option<PromptContentSource> {
    let rest = url.strip_prefix("data:")?;
    let (media_type, data) = rest.split_once(";base64,")?;
    Some(PromptContentSource::Base64 { media_type: media_type.to_string(), data: data.to_string() })
}

pub fn project_prompt_content_parts(content: &[PromptContentInputPart]) -> Vec<PromptContentPart> {
    let mut parts = Vec::new();
    for part in content {
        if let Some(daemon_ref) = daemon_file_ref_from_pairing_part(&part.as_media_ref()) {
            let is_image = matches!(daemon_ref.kind, PairingMediaKind::Image);
            let is_video = matches!(daemon_ref.kind, PairingMediaKind::Video);
            let source = PromptContentSource::SessionMedia { file_id: daemon_ref.r#ref.file_id };
            let name = if is_image { field(part.image_url.as_ref(), "name") } else if is_video { field(part.video_url.as_ref(), "name") } else { None };
            if is_image {
                parts.push(PromptContentPart::Image { source, name });
            } else if is_video {
                parts.push(PromptContentPart::Video { source, name });
            }
            continue;
        }
        if part.r#type == "text" {
            parts.push(PromptContentPart::Text { text: part.text.clone().unwrap_or_default() });
            continue;
        }
        if part.r#type == "image_url" {
            let url = field(part.image_url.as_ref(), "url").unwrap_or_default();
            let source = parse_data_url(&url).unwrap_or_else(|| PromptContentSource::Url { url: url.clone(), id: field(part.image_url.as_ref(), "id") });
            parts.push(PromptContentPart::Image { source, name: field(part.image_url.as_ref(), "name") });
            continue;
        }
        if part.r#type == "video_url" {
            let url = field(part.video_url.as_ref(), "url").unwrap_or_default();
            let source = parse_data_url(&url).unwrap_or_else(|| PromptContentSource::Url { url: url.clone(), id: field(part.video_url.as_ref(), "id") });
            parts.push(PromptContentPart::Video { source, name: field(part.video_url.as_ref(), "name") });
        }
    }
    parts
}

pub fn prompt_content_input_from_value(part: &Value) -> Option<PromptContentInputPart> {
    let obj: &Map<String, Value> = part.as_object()?;
    Some(PromptContentInputPart {
        r#type: obj.get("type")?.as_str()?.to_string(),
        text: obj.get("text").and_then(Value::as_str).map(str::to_string),
        meta: obj.get("meta").cloned(),
        image_url: obj.get("imageUrl").or_else(|| obj.get("image_url")).cloned(),
        video_url: obj.get("videoUrl").or_else(|| obj.get("video_url")).cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn projects_text_data_url_and_session_media_parts() {
        let parts = vec![
            PromptContentInputPart { r#type: "text".into(), text: Some("hi".into()), ..Default::default() },
            PromptContentInputPart { r#type: "image_url".into(), image_url: Some(json!({ "url": "data:image/png;base64,AAA", "name": "a.png" })), ..Default::default() },
            PromptContentInputPart { r#type: "video_url".into(), video_url: Some(json!({ "url": "https://x/v.mp4", "id": "v1" })), ..Default::default() },
            PromptContentInputPart { r#type: "image_url".into(), image_url: Some(json!({ "url": "kimi-file://f-123?x=1", "name": "pair.png" })), ..Default::default() },
            PromptContentInputPart { r#type: "audio".into(), ..Default::default() },
        ];
        let out = project_prompt_content_parts(&parts);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], PromptContentPart::Text { text: "hi".into() });
        assert_eq!(out[1], PromptContentPart::Image { source: PromptContentSource::Base64 { media_type: "image/png".into(), data: "AAA".into() }, name: Some("a.png".into()) });
        assert_eq!(out[2], PromptContentPart::Video { source: PromptContentSource::Url { url: "https://x/v.mp4".into(), id: Some("v1".into()) }, name: None });
        assert_eq!(out[3], PromptContentPart::Image { source: PromptContentSource::SessionMedia { file_id: "f-123".into() }, name: Some("pair.png".into()) });
        assert_eq!(project_prompt_content_parts(&[PromptContentInputPart { r#type: "text".into(), ..Default::default() }])[0], PromptContentPart::Text { text: String::new() });
    }
}