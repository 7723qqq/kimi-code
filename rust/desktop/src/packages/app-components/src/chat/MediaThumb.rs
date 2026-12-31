//! Port of `packages/app-components/src/chat/MediaThumb.vue` (423 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/MediaThumb.vue";
pub const TS_LINES: usize = 423;

pub const TS_FUNCTIONS: &[&str] = &[
    "label",
    "accessibleLabel",
    "isLocalUrl",
    "previewMode",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub kind: String,
    pub name: String,
    pub url: String,
    pub thumbnailUrl: String,
    pub fileId: String,
    pub sessionId: String,
    pub uploading: bool,
    pub error: bool,
    pub ordinal: f64,
    pub mentionable: bool,
    pub mentionLabel: String,
    pub removable: bool,
    pub removeLabel: String,
    pub size: String,
    pub reorderable: bool,
    pub dragging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaThumbPreviewMode {
    Thumbnail,
    VideoRail,
    AuthMedia,
    Placeholder,
}

pub fn is_local_url(url: Option<&str>) -> bool {
    url.is_some_and(|u| u.starts_with("blob:") || u.starts_with("data:"))
}

pub fn media_thumb_el(kind: &str, name: Option<&str>, error: bool, th: Theme) -> Div {
    let icon_path = if error {
        "kimi/warning.svg"
    } else if kind == "video" {
        "kimi/play.svg"
    } else {
        "kimi/image.svg"
    };
    let icon_color = if error { th.danger } else { th.muted };
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if error { th.danger } else { th.line })
        .bg(th.sunken)
        .px(px(8.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .text_color(if error { th.danger } else { th.text })
        .child(svg().path(icon_path).size(px(13.)).text_color(icon_color))
        .child(div().min_w_0().truncate().child(label(kind, name)))
}

pub fn label(kind: &str, name: Option<&str>) -> String {
    if let Some(n) = name.filter(|s| !s.is_empty()) {
        return n.to_string();
    }
    if kind == "video" {
        tr_en("composer.attachmentVideo")
    } else {
        tr_en("composer.attachmentImage")
    }
}

pub fn accessible_label(kind: &str, name: Option<&str>, uploading: bool, error: bool) -> String {
    let base = label(kind, name);
    let status = if uploading {
        tr_en("composer.uploading")
    } else if error {
        tr_en("composer.uploadFailed")
    } else {
        String::new()
    };
    if status.is_empty() {
        base
    } else {
        format!("{base} {status}")
    }
}

pub fn preview_mode(
    kind: &str,
    url: Option<&str>,
    thumbnail_url: Option<&str>,
    thumb_failed: bool,
    file_id: Option<&str>,
) -> MediaThumbPreviewMode {
    if thumbnail_url.is_some_and(|s| !s.is_empty()) && !thumb_failed {
        return MediaThumbPreviewMode::Thumbnail;
    }
    let local = is_local_url(url);
    let has_file_id = file_id.is_some_and(|s| !s.is_empty());
    let has_url = url.is_some_and(|s| !s.is_empty());
    if kind == "video" && has_file_id && !local {
        return MediaThumbPreviewMode::VideoRail;
    }
    if (has_url && (kind == "image" || local)) || (kind == "image" && has_file_id) {
        return MediaThumbPreviewMode::AuthMedia;
    }
    MediaThumbPreviewMode::Placeholder
}

fn on_activate(detail: i64) -> bool {
    detail > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn chooses_preview_mode_and_builds_accessible_label() {
        assert!(is_local_url(Some("blob:abc")));
        assert!(is_local_url(Some("data:image/png;base64,xx")));
        assert!(!is_local_url(Some("https://example.com/a.png")));

        assert_eq!(
            preview_mode("video", None, Some("https://t"), false, Some("f1")),
            MediaThumbPreviewMode::Thumbnail
        );
        assert_eq!(
            preview_mode("video", None, Some("https://t"), true, Some("f1")),
            MediaThumbPreviewMode::VideoRail
        );
        assert_eq!(
            preview_mode("image", None, None, false, Some("f1")),
            MediaThumbPreviewMode::AuthMedia
        );
        assert_eq!(
            preview_mode("video", None, None, false, None),
            MediaThumbPreviewMode::Placeholder
        );
        assert_eq!(label("image", Some("shot.png")), "shot.png");
    }
}
