//! Ported from packages/app-core/src/client/collectTurnImages.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Map, Value};

fn attachment_to_media(attachment: &Map<String, Value>, kind: &str) -> Value {
    json!({
        "kind": kind,
        "url": attachment.get("url").cloned().unwrap_or(Value::Null),
        "name": attachment.get("name").cloned().unwrap_or(Value::Null),
        "mimeType": attachment.get("mediaType").cloned().unwrap_or(Value::Null),
        "bytes": attachment.get("size").cloned().unwrap_or(Value::Null),
        "fileId": attachment.get("fileId").cloned().unwrap_or(Value::Null),
        "sessionId": attachment.get("sessionId").cloned().unwrap_or(Value::Null),
    })
}

pub fn collectTurnImages(turns: &[Value]) -> Vec<Value> {
    let mut images = Vec::new();
    for turn in turns {
        if let Some(tools) = turn.get("tools").and_then(Value::as_array) {
            for tool in tools {
                if let Some(media) = tool.get("media") {
                    if media.get("kind").and_then(Value::as_str) == Some("image") {
                        images.push(media.clone());
                    }
                }
            }
        }
    }
    images
}

pub fn turnAttachmentToMedia(attachment: &Value) -> Option<Value> {
    let obj = attachment.as_object()?;
    let kind = obj.get("kind").and_then(Value::as_str)?;
    if kind != "image" && kind != "video" {
        return None;
    }
    Some(attachment_to_media(obj, kind))
}

pub fn collectTurnAttachmentImages<F>(turns: &[Value], hidden_keys: Option<F>) -> Vec<Value>
where
    F: Fn(&Value) -> std::collections::HashSet<String>,
{
    let mut images = Vec::new();
    for turn in turns {
        let hidden = hidden_keys.as_ref().map(|f| f(turn));
        if let Some(attachments) = turn.get("attachments").and_then(Value::as_array) {
            for attachment in attachments {
                if attachment.get("kind").and_then(Value::as_str) != Some("image") {
                    continue;
                }
                if let Some(set) = &hidden {
                    let sid = attachment
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let fid = attachment.get("fileId").and_then(Value::as_str).unwrap_or("");
                    if set.contains(&format!("{sid}:{fid}")) {
                        continue;
                    }
                }
                if let Some(media) = turnAttachmentToMedia(attachment) {
                    images.push(media);
                }
            }
        }
    }
    images
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::*;

    #[core::prelude::v1::test]
    fn collects_tool_images_and_filters_hidden_attachments() {
        let turns = vec![json!({
            "tools": [{"media": {"kind": "image", "url": "u1"}}, {"media": {"kind": "video"}}],
            "attachments": [
                {"kind": "image", "url": "u2", "name": "a.png", "mediaType": "image/png", "size": 12, "fileId": "f1", "sessionId": "s1"},
                {"kind": "image", "url": "u3", "fileId": "f2", "sessionId": "s1"}
            ]
        })];
        assert_eq!(collectTurnImages(&turns).len(), 1);
        let all = collectTurnAttachmentImages::<fn(&Value) -> std::collections::HashSet<String>>(&turns, None);
        assert_eq!(all.len(), 2);
        let mut hidden = std::collections::HashSet::new();
        hidden.insert("s1:f1".to_string());
        let filtered = collectTurnAttachmentImages(&turns, Some(move |_t: &Value| hidden.clone()));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0]["fileId"], "f2");
    }
}