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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedImage {
    pub src: String,
    pub w: u32,
    pub h: u32,
    pub object_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideData {
    pub src: Option<String>,
    pub w: u32,
    pub h: u32,
    pub thumb_cropped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImagePreviewState {
    pub current_index: usize,
    pub cancelled: bool,
    pub done: bool,
    pub caption: String,
    pub resolved: Vec<Option<ResolvedImage>>,
    pub failed: std::collections::HashSet<usize>,
}

pub fn sane(value: u32) -> bool {
    value > 0 && value <= 100_000
}

pub fn load_dims(width: u32, height: u32, aborted: bool) -> Option<(u32, u32)> {
    if aborted || !sane(width) || !sane(height) {
        return None;
    }
    Some((width, height))
}

pub fn on_abort(state: &mut ImagePreviewState) {
    state.cancelled = true;
    revoke_all(state);
}

pub fn resolve_image(
    thumb_src: Option<&str>,
    thumb_dims: Option<(u32, u32)>,
    fallback_url: &str,
    dimensions: Option<String>,
    object_url: Option<String>,
    aborted: bool,
) -> Option<ResolvedImage> {
    if let (Some(src), Some((w, h))) = (thumb_src, thumb_dims) {
        if !src.is_empty() && sane(w) && sane(h) {
            return Some(ResolvedImage {
                src: src.to_string(),
                w,
                h,
                object_url: None,
            });
        }
    }
    let src = object_url.clone().unwrap_or_else(|| fallback_url.to_string());
    let dims = load_dims(
        thumb_dims.map(|d| d.0).unwrap_or(0),
        thumb_dims.map(|d| d.1).unwrap_or(0),
        aborted,
    )
    .or_else(|| dims_from_media(&MediaDimensionSource { dimensions }))?;
    Some(ResolvedImage {
        src,
        w: dims.0,
        h: dims.1,
        object_url,
    })
}

pub fn revoke_all(state: &mut ImagePreviewState) -> Vec<String> {
    let mut revoked = Vec::new();
    for slot in &mut state.resolved {
        if let Some(img) = slot.as_mut() {
            if let Some(url) = img.object_url.take() {
                revoked.push(url);
            }
        }
    }
    revoked
}

pub fn slide_data(
    resolved: Option<&ResolvedImage>,
    fallback_url: &str,
    has_file_id: bool,
    dimensions: Option<String>,
) -> SlideData {
    let (w, h) = resolved
        .map(|r| (r.w, r.h))
        .or_else(|| dims_from_media(&MediaDimensionSource { dimensions }))
        .unwrap_or((800, 600));
    let src = resolved
        .map(|r| r.src.clone())
        .or_else(|| if has_file_id { None } else { Some(fallback_url.to_string()) });
    SlideData {
        src,
        w,
        h,
        thumb_cropped: true,
    }
}

pub fn update_caption(state: &mut ImagePreviewState, path: Option<&str>, name: Option<&str>) {
    state.caption = path
        .filter(|s| !s.is_empty())
        .or_else(|| name.filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string();
}

pub fn visible_area(rect: VisibleArea, clips: &[(VisibleArea, bool, bool)], viewport: (f64, f64)) -> Option<VisibleArea> {
    let mut left = rect.left.max(0.0);
    let mut top = rect.top.max(0.0);
    let mut right = rect.right.min(viewport.0);
    let mut bottom = rect.bottom.min(viewport.1);
    for (box_rect, clip_x, clip_y) in clips {
        if *clip_x {
            left = left.max(box_rect.left);
            right = right.min(box_rect.right);
        }
        if *clip_y {
            top = top.max(box_rect.top);
            bottom = bottom.min(box_rect.bottom);
        }
    }
    (right > left && bottom > top).then_some(VisibleArea { left, top, right, bottom })
}

pub fn open_image_preview(count: usize, start_index: usize) -> Option<ImagePreviewState> {
    if count == 0 {
        return None;
    }
    Some(ImagePreviewState {
        current_index: start_index.min(count - 1),
        cancelled: false,
        done: false,
        caption: String::new(),
        resolved: vec![None; count],
        failed: std::collections::HashSet::new(),
    })
}