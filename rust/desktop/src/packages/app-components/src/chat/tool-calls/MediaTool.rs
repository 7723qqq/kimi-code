//! Port of `packages/app-components/src/chat/tool-calls/MediaTool.vue` (177 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::{ToolCall, ToolMedia};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/MediaTool.vue";
pub const TS_LINES: usize = 177;

pub const TS_FUNCTIONS: &[&str] = &[
    "basename",
    "formatBytes",
    "mediaDetails",
    "mediaTitle",
    "isLocalUrl",
    "videoStaticTile",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or(path)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}

pub fn media_details(media: &ToolMedia) -> String {
    let mut parts = Vec::new();
    if !media.mimeType.is_empty() {
        parts.push(media.mimeType.clone());
    }
    if media.bytes > 0.0 {
        parts.push(format_bytes(media.bytes as u64));
    }
    if !media.dimensions.is_empty() {
        parts.push(media.dimensions.clone());
    }
    parts.join(" · ")
}

pub fn media_title(tool: &ToolCall) -> String {
    let media = &tool.media;
    let name = if !media.path.is_empty() {
        basename(&media.path)
    } else {
        tool.name.as_str()
    };
    let details = media_details(media);
    if details.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {details}")
    }
}

pub fn is_local_url(url: &str) -> bool {
    url.starts_with("blob:") || url.starts_with("data:")
}

pub fn video_static_tile(media: &ToolMedia) -> bool {
    media.kind == "video" && !media.fileId.is_empty() && !is_local_url(&media.url)
}

pub fn media_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let title = media_title(tool);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title));
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !tool.output.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

fn open_media_preview(kind: &str) -> bool {
    matches!(kind, "image" | "video")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_media_bytes_details_and_video_tile_flag() {
        assert_eq!(basename("a/b\\c.png"), "c.png");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MB");

        let mut media = ToolMedia::default();
        media.kind = "video".into();
        media.fileId = "f1".into();
        media.url = "https://example.com/v.mp4".into();
        assert!(video_static_tile(&media));
        media.url = "blob:123".into();
        assert!(!video_static_tile(&media));
    }
}
