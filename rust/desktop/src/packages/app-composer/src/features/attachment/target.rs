#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentTargetItem {
    pub kind: String,
    pub url: String,
    pub file_id: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<serde_json::Number>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentResource {
    pub att_id: String,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
}

pub const MEDIA_INDEX_PREFIX: &str = "m";

fn positive_index(value: &str) -> Option<usize> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    value.parse::<usize>().ok().filter(|n| *n > 0)
}

pub fn attachment_target_for<'a>(
    att_id: &str,
    attachments: Option<&'a [AttachmentTargetItem]>,
    resources: Option<&[AttachmentResource]>,
) -> Option<&'a AttachmentTargetItem> {
    let attachments = attachments?;
    if let Some(resource) = resources.and_then(|list| list.iter().find(|entry| entry.att_id == att_id)) {
        let file_id = resource.file_id.as_deref()?;
        return attachments.iter().find(|attachment| {
            attachment.file_id.as_deref() == Some(file_id)
                && attachment.session_id == resource.session_id
        });
    }
    let (index, files_only) = if let Some(rest) = att_id.strip_prefix(MEDIA_INDEX_PREFIX) {
        if let Some(index) = positive_index(rest) {
            (index, false)
        } else {
            return None;
        }
    } else if let Some(index) = positive_index(att_id) {
        (index, true)
    } else {
        return None;
    };
    let mut position = 0usize;
    for attachment in attachments {
        let in_family = if files_only {
            attachment.kind == "file"
        } else {
            attachment.kind == "image" || attachment.kind == "video"
        };
        if !in_family {
            continue;
        }
        position += 1;
        if position == index {
            return Some(attachment);
        }
    }
    None
}

pub fn attachment_target_attrs(
    att_id: &str,
    attachments: Option<&[AttachmentTargetItem]>,
    resources: Option<&[AttachmentResource]>,
) -> Vec<(String, serde_json::Value)> {
    let Some(target) = attachment_target_for(att_id, attachments, resources) else {
        return Vec::new();
    };
    let openable = !target.url.is_empty();
    let mut attrs = vec![
        ("data-attachment-kind".to_string(), serde_json::Value::String(target.kind.clone())),
    ];
    if openable {
        attrs.push(("data-attachment-url".to_string(), serde_json::Value::String(target.url.clone())));
    }
    if let Some(file_id) = &target.file_id {
        attrs.push(("data-attachment-file-id".to_string(), serde_json::Value::String(file_id.clone())));
    }
    if let Some(media_type) = &target.media_type {
        attrs.push(("data-attachment-media-type".to_string(), serde_json::Value::String(media_type.clone())));
    }
    if let Some(size) = &target.size {
        attrs.push(("data-attachment-size".to_string(), serde_json::Value::Number(size.clone())));
    }
    if openable {
        if let Some(session_id) = &target.session_id {
            attrs.push(("data-attachment-session-id".to_string(), serde_json::Value::String(session_id.clone())));
        }
        attrs.push(("tabindex".to_string(), serde_json::Value::from(0)));
        attrs.push(("role".to_string(), serde_json::Value::String("button".to_string())));
    }
    attrs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, url: &str, file_id: Option<&str>) -> AttachmentTargetItem {
        AttachmentTargetItem {
            kind: kind.to_string(),
            url: url.to_string(),
            file_id: file_id.map(str::to_string),
            media_type: None,
            size: None,
            session_id: Some("s1".to_string()),
        }
    }

    #[core::prelude::v1::test]
    fn resolves_by_positional_family_index() {
        let list = vec![
            item("file", "u1", Some("f1")),
            item("image", "u2", Some("f2")),
            item("video", "u3", Some("f3")),
            item("file", "u4", Some("f4")),
        ];
        assert_eq!(attachment_target_for("2", Some(&list), None).unwrap().url, "u4");
        assert_eq!(attachment_target_for("m1", Some(&list), None).unwrap().url, "u2");
        assert_eq!(attachment_target_for("m2", Some(&list), None).unwrap().url, "u3");
        assert!(attachment_target_for("0", Some(&list), None).is_none());
        assert!(attachment_target_for("m0", Some(&list), None).is_none());
        assert!(attachment_target_for("m3", Some(&list), None).is_none());
        assert!(attachment_target_for("x", Some(&list), None).is_none());
        assert!(attachment_target_for("1", None, None).is_none());
    }

    #[core::prelude::v1::test]
    fn resolves_through_resource_file_id() {
        let list = vec![item("image", "u2", Some("f2"))];
        let resources = vec![AttachmentResource {
            att_id: "legacy".to_string(),
            file_id: Some("f2".to_string()),
            session_id: Some("s1".to_string()),
        }];
        assert_eq!(attachment_target_for("legacy", Some(&list), Some(&resources)).unwrap().url, "u2");
        let missing = vec![AttachmentResource {
            att_id: "legacy".to_string(),
            file_id: None,
            session_id: Some("s1".to_string()),
        }];
        assert!(attachment_target_for("legacy", Some(&list), Some(&missing)).is_none());
    }

    #[core::prelude::v1::test]
    fn builds_attrs_only_for_openable_targets() {
        let list = vec![item("file", "", Some("f1"))];
        let attrs = attachment_target_attrs("1", Some(&list), None);
        assert_eq!(attrs.len(), 2);
        assert_eq!(attrs[0].0, "data-attachment-kind");
        assert_eq!(attrs[1].0, "data-attachment-file-id");

        let open = vec![item("video", "https://v", Some("f3"))];
        let attrs = attachment_target_attrs("m1", Some(&open), None);
        assert!(attrs.iter().any(|(k, v)| k == "data-attachment-url" && v == "https://v"));
        assert!(attrs.iter().any(|(k, v)| k == "role" && v == "button"));
        assert!(attrs.iter().any(|(k, v)| k == "tabindex" && v == &serde_json::json!(0)));
    }
}