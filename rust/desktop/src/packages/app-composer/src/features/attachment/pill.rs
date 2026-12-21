//! Port of `packages/app-composer/src/features/attachment/pill.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::mention::pill::truncate_mention_name;
use crate::packages::app_composer::src::features::quote::pill::{PillChildSpec, PillSpec};
use crate::packages::app_composer::src::model::wire_codec::quote_pill_label;
use crate::packages::app_composer::src::shared::icons::icon_svg;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/attachment/pill.ts";
pub const TS_LINES: usize = 49;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentAttrs {
    pub att_id: String,
    pub kind: String,
    pub name: String,
    pub comment: String,
}

pub fn attachment_icon_svg() -> String {
    icon_svg("attachment", "sm")
}

pub fn attachment_kind_icon_svg(kind: &str) -> String {
    if kind == "image" {
        icon_svg("image", "sm")
    } else if kind == "video" {
        icon_svg("video", "sm")
    } else {
        attachment_icon_svg()
    }
}

pub fn build_attachment_pill(attrs: &AttachmentAttrs) -> PillSpec {
    let mut datasets = BTreeMap::new();
    datasets.insert("attachmentId".to_string(), attrs.att_id.clone());
    datasets.insert("attachmentKind".to_string(), attrs.kind.clone());
    datasets.insert("attachmentName".to_string(), attrs.name.clone());
    let mut attributes = BTreeMap::new();
    if attrs.kind == "image" || attrs.kind == "video" {
        attributes.insert("tabindex".to_string(), "0".to_string());
        attributes.insert("aria-haspopup".to_string(), "true".to_string());
    }
    let mut icon_attributes = BTreeMap::new();
    icon_attributes.insert("aria-hidden".to_string(), "true".to_string());
    let mut children = vec![
        PillChildSpec {
            class_name: "attachment-pill-icon".to_string(),
            attributes: icon_attributes,
            inner_html: Some(attachment_kind_icon_svg(&attrs.kind)),
            text: None,
        },
        PillChildSpec {
            class_name: "attachment-pill-name".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(truncate_mention_name(&attrs.name)),
        },
    ];
    if !attrs.comment.is_empty() {
        datasets.insert("attachmentComment".to_string(), attrs.comment.clone());
        attributes.insert("aria-label".to_string(), format!("{}\n{}", attrs.name, attrs.comment));
        children.push(PillChildSpec {
            class_name: "quote-pill-comment".to_string(),
            attributes: BTreeMap::new(),
            inner_html: None,
            text: Some(quote_pill_label(&attrs.comment)),
        });
    }
    PillSpec {
        tag: "span",
        class_name: format!("attachment-pill attachment-{}", attrs.kind),
        datasets,
        attributes,
        children,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_media_and_regular_attachment_pills() {
        let image = build_attachment_pill(&AttachmentAttrs {
            att_id: "a1".into(),
            kind: "image".into(),
            name: "photo.png".into(),
            comment: "note".into(),
        });
        assert_eq!(image.class_name, "attachment-pill attachment-image");
        assert_eq!(image.datasets.get("attachmentId").unwrap(), "a1");
        assert_eq!(image.datasets.get("attachmentComment").unwrap(), "note");
        assert_eq!(image.attributes.get("tabindex").map(String::as_str), Some("0"));
        assert_eq!(image.attributes.get("aria-label").unwrap(), "photo.png\nnote");
        assert_eq!(image.children.len(), 3);
        assert_eq!(image.children[0].inner_html, Some(icon_svg("image", "sm")));
        let file = build_attachment_pill(&AttachmentAttrs { att_id: "a2".into(), kind: "file".into(), name: "a.rs".into(), comment: String::new() });
        assert!(!file.attributes.contains_key("tabindex"));
        assert_eq!(file.children.len(), 2);
        assert_eq!(attachment_kind_icon_svg("video"), icon_svg("video", "sm"));
        assert_eq!(attachment_kind_icon_svg("file"), attachment_icon_svg());
    }
}