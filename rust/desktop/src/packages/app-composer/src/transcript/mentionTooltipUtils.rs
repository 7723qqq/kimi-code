//! Port of packages/app-composer/src/transcript/mentionTooltipUtils.ts (pure helpers).

use crate::packages::app_core::src::lib::formatTokens::toFixed;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipHoverRect {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipAttachmentPill {
    pub att_id: String,
    pub kind: String,
    pub name: String,
    pub size: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooltipMention {
    pub kind: String,
    pub name: String,
    pub path: String,
}

fn inside(rect: &TooltipHoverRect, x: f64, y: f64, padding: f64) -> bool {
    x >= rect.left - padding
        && x <= rect.right + padding
        && y >= rect.top - padding
        && y <= rect.bottom + padding
}

pub fn is_point_in_tooltip_hover_region(
    x: f64,
    y: f64,
    anchor_rect: &TooltipHoverRect,
    bubble_rect: &TooltipHoverRect,
    anchor_slop: Option<f64>,
    bubble_slop: Option<f64>,
) -> bool {
    inside(anchor_rect, x, y, anchor_slop.unwrap_or(4.0))
        || inside(bubble_rect, x, y, bubble_slop.unwrap_or(6.0))
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn format_js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub fn format_attachment_size(size: f64) -> String {
    if size < 1024.0 {
        return format!("{} B", format_js_number(size));
    }
    if size < 1024.0 * 1024.0 {
        return format!("{} KB", js_round(size / 1024.0));
    }
    format!("{} MB", toFixed(size / (1024.0 * 1024.0), 1))
}

pub fn media_progress_ring_dash(progress: f64) -> String {
    let clamped = progress.clamp(0.0, 1.0);
    format!("{} 40.84", toFixed(clamped * 40.84, 1))
}

pub fn pill_mention_from_fields(
    mention_kind: Option<&str>,
    is_skill: bool,
    is_folder: bool,
    mention_name: Option<&str>,
    fallback_name: &str,
    mention_path: Option<&str>,
) -> TooltipMention {
    let kind = mention_kind
        .map(str::to_string)
        .unwrap_or_else(|| {
            if is_skill {
                "skill".to_string()
            } else if is_folder {
                "folder".to_string()
            } else {
                "file".to_string()
            }
        });
    let name = mention_name.unwrap_or(fallback_name).to_string();
    TooltipMention {
        kind,
        name,
        path: mention_path.unwrap_or("").to_string(),
    }
}

pub fn pill_attachment_from_fields(
    att_id: String,
    raw_kind: Option<&str>,
    name: String,
    raw_size: Option<&str>,
) -> TooltipAttachmentPill {
    let kind = match raw_kind {
        Some("folder") => "folder",
        Some("image") => "image",
        Some("video") => "video",
        _ => "file",
    }
    .to_string();
    let size = match raw_size {
        None => None,
        Some("") => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
            }
        }
    };
    TooltipAttachmentPill { att_id, kind, name, size }
}

pub fn pill_mention(
    mention_kind: Option<&str>,
    is_skill: bool,
    is_folder: bool,
    mention_name: Option<&str>,
    fallback_name: &str,
    mention_path: Option<&str>,
) -> TooltipMention {
    pill_mention_from_fields(
        mention_kind,
        is_skill,
        is_folder,
        mention_name,
        fallback_name,
        mention_path,
    )
}

pub fn pill_attachment(
    att_id: String,
    raw_kind: Option<&str>,
    name: String,
    raw_size: Option<&str>,
) -> TooltipAttachmentPill {
    pill_attachment_from_fields(att_id, raw_kind, name, raw_size)
}

pub fn owner_id(owner_key: usize, map: &mut std::collections::HashMap<usize, u64>, next_id: &mut u64) -> u64 {
    if let Some(&id) = map.get(&owner_key) {
        return id;
    }
    let id = *next_id;
    *next_id += 1;
    map.insert(owner_key, id);
    id
}

pub fn tooltip_pill_identity(
    is_attachment_pill: bool,
    owner: Option<&str>,
    att_id: &str,
    kind: &str,
    name: &str,
) -> Option<String> {
    if !is_attachment_pill {
        return None;
    }
    let owner = owner?;
    serde_json::to_string(&(owner, att_id, kind, name)).ok()
}

pub fn consume_selected_media_escape(
    has_selected: bool,
    in_editor: bool,
    mut dismiss_selection: impl FnMut() -> bool,
) -> bool {
    if !has_selected {
        return false;
    }
    if in_editor {
        let _ = dismiss_selection();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f64, top: f64, right: f64, bottom: f64) -> TooltipHoverRect {
        TooltipHoverRect { left, right, top, bottom }
    }

    #[core::prelude::v1::test]
    fn checks_hover_region_slops() {
        let anchor = rect(0.0, 0.0, 10.0, 10.0);
        let bubble = rect(20.0, 20.0, 30.0, 30.0);
        assert!(is_point_in_tooltip_hover_region(-4.0, 5.0, &anchor, &bubble, None, None));
        assert!(!is_point_in_tooltip_hover_region(-4.1, 5.0, &anchor, &bubble, None, None));
        assert!(is_point_in_tooltip_hover_region(36.0, 25.0, &anchor, &bubble, None, None));
        assert!(!is_point_in_tooltip_hover_region(36.1, 25.0, &anchor, &bubble, None, None));
    }

    #[core::prelude::v1::test]
    fn formats_sizes_and_progress_ring() {
        assert_eq!(format_attachment_size(512.0), "512 B");
        assert_eq!(format_attachment_size(1536.0), "2 KB");
        assert_eq!(format_attachment_size(1024.0 * 1024.0 * 1.25), "1.3 MB");
        assert_eq!(media_progress_ring_dash(0.0), "0.0 40.84");
        assert_eq!(media_progress_ring_dash(1.5), "40.8 40.84");
        assert_eq!(media_progress_ring_dash(-1.0), "0.0 40.84");
    }

    #[core::prelude::v1::test]
    fn parses_pill_fields_with_defaults() {
        let mention = pill_mention_from_fields(None, false, true, None, "src", None);
        assert_eq!(mention.kind, "folder");
        assert_eq!(mention.name, "src");
        let explicit = pill_mention_from_fields(Some("skill"), false, false, Some("x"), "fallback", Some("/p"));
        assert_eq!(explicit.kind, "skill");
        assert_eq!(explicit.path, "/p");

        let pill = pill_attachment_from_fields("a1".to_string(), Some("image"), "n".to_string(), Some("1024"));
        assert_eq!(pill.kind, "image");
        assert_eq!(pill.size, Some(1024.0));
        let default = pill_attachment_from_fields("a2".to_string(), Some("other"), "n".to_string(), Some(""));
        assert_eq!(default.kind, "file");
        assert_eq!(default.size, None);
        let invalid = pill_attachment_from_fields("a3".to_string(), None, "n".to_string(), Some("NaN"));
        assert_eq!(invalid.size, None);
    }
}