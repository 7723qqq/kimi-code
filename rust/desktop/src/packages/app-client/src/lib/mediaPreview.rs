//! Pure geometry/formatting helpers from packages/app-client/src/lib/mediaPreview.ts.

pub const ARROW_BUTTON_WIDTH_PX: f64 = 75.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaDimensionSource {
    pub dimensions: Option<String>,
}

pub fn dims_from_media(media: &MediaDimensionSource) -> Option<(u32, u32)> {
    let raw = media.dimensions.as_deref()?;
    let (width_text, height_text) = raw.split_once('x')?;
    if width_text.is_empty() || height_text.is_empty() {
        return None;
    }
    if !width_text.bytes().all(|b| b.is_ascii_digit()) || !height_text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let width: u32 = width_text.parse().ok()?;
    let height: u32 = height_text.parse().ok()?;
    let sane = |value: u32| value > 0 && value <= 100_000;
    (sane(width) && sane(height)).then_some((width, height))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewPadding {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

fn parse_float_prefix(text: &str) -> Option<f64> {
    let trimmed = text.trim_start();
    let bytes = trimmed.as_bytes();
    let mut end = 0usize;
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    let mut digits = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        digits = true;
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            digits = true;
            end += 1;
        }
    }
    if !digits {
        return None;
    }
    if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
        let exponent_start = end;
        end += 1;
        if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
            end += 1;
        }
        let exponent_digits_start = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == exponent_digits_start {
            end = exponent_start;
        }
    }
    trimmed[..end].parse::<f64>().ok()
}

pub fn preview_padding(read: &dyn Fn(&str) -> String, show_arrows: bool) -> PreviewPadding {
    let px = |name: &str, fallback: f64| -> f64 {
        parse_float_prefix(&read(name))
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(fallback)
    };
    let side = px("--space-6", 24.0);
    let vertical = px("--space-8", 32.0) + side;
    let horizontal = if show_arrows {
        side.max(ARROW_BUTTON_WIDTH_PX + px("--space-2", 8.0))
    } else {
        side
    };
    PreviewPadding {
        top: vertical + px("--media-preview-top-inset", 0.0),
        bottom: vertical,
        left: horizontal,
        right: horizontal,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InnerRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub inner_rect: Option<InnerRect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibleArea {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

pub fn clip_thumb_bounds(bounds: ThumbBounds, visible: Option<VisibleArea>) -> Option<ThumbBounds> {
    let Some(inner) = bounds.inner_rect else {
        return Some(bounds);
    };
    let visible = visible?;
    let inner_left = bounds.x - inner.x;
    let inner_top = bounds.y - inner.y;
    let left = inner_left.max(visible.left);
    let top = inner_top.max(visible.top);
    let right = (inner_left + inner.w).min(visible.right);
    let bottom = (inner_top + inner.h).min(visible.bottom);
    if right <= left || bottom <= top {
        return None;
    }
    Some(ThumbBounds {
        inner_rect: Some(InnerRect {
            x: bounds.x - left,
            y: bounds.y - top,
            w: right - left,
            h: bottom - top,
        }),
        ..bounds
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_media_dimensions_strictly() {
        assert_eq!(dims_from_media(&MediaDimensionSource { dimensions: Some("800x600".to_string()) }), Some((800, 600)));
        assert_eq!(dims_from_media(&MediaDimensionSource { dimensions: Some("0x600".to_string()) }), None);
        assert_eq!(dims_from_media(&MediaDimensionSource { dimensions: Some("800x600px".to_string()) }), None);
        assert_eq!(dims_from_media(&MediaDimensionSource { dimensions: Some("100001x1".to_string()) }), None);
        assert_eq!(dims_from_media(&MediaDimensionSource { dimensions: None }), None);
    }

    #[core::prelude::v1::test]
    fn computes_preview_padding_from_css_vars() {
        let read = |name: &str| -> String {
            match name {
                "--space-6" => "20px".to_string(),
                "--space-8" => "30px".to_string(),
                "--space-2" => "10px".to_string(),
                "--media-preview-top-inset" => "5".to_string(),
                _ => String::new(),
            }
        };
        let padding = preview_padding(&read, true);
        assert_eq!(padding.left, 85.0);
        assert_eq!(padding.top, 55.0);
        assert_eq!(padding.bottom, 50.0);
        let padding = preview_padding(&|_| "bad".to_string(), false);
        assert_eq!(padding.left, 24.0);
        assert_eq!(padding.top, 56.0);
    }

    #[core::prelude::v1::test]
    fn clips_thumb_bounds_to_visible_area() {
        let bounds = ThumbBounds {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 50.0,
            inner_rect: Some(InnerRect { x: 5.0, y: 5.0, w: 100.0, h: 50.0 }),
        };
        let visible = VisibleArea { left: 15.0, top: 0.0, right: 1000.0, bottom: 60.0 };
        let clipped = clip_thumb_bounds(bounds, Some(visible)).unwrap();
        assert_eq!(clipped.inner_rect, Some(InnerRect { x: -5.0, y: 5.0, w: 90.0, h: 45.0 }));
        assert_eq!(clip_thumb_bounds(bounds, None), None);
        assert_eq!(
            clip_thumb_bounds(ThumbBounds { inner_rect: None, ..bounds }, None),
            Some(ThumbBounds { inner_rect: None, ..bounds })
        );
        let outside = VisibleArea { left: 500.0, top: 500.0, right: 600.0, bottom: 600.0 };
        assert_eq!(clip_thumb_bounds(bounds, Some(outside)), None);
    }
}