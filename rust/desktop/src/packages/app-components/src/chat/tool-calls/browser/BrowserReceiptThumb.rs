//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptThumb.vue` (200 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserReceiptThumb.vue";
pub const TS_LINES: usize = 200;

pub const TS_FUNCTIONS: &[&str] = &["percent", "round4", "anchorPoint", "zoomFactor", "canvasTransform"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const RATIO_MIN: f64 = 0.6;
pub const RATIO_MAX: f64 = 2.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReceiptPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReceiptBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThumbGeometry {
    pub shown_ratio: f64,
    pub left_pct: String,
    pub top_pct: String,
    pub width_pct: String,
    pub height_pct: String,
    pub zoom: f64,
    pub anchor: ReceiptPoint,
}

pub fn percent(value: f64) -> String {
    let pct = (value * 10_000.0).round() / 100.0;
    format!("{pct}%")
}

pub fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

pub fn anchor_point(b: Option<ReceiptBox>, p: Option<ReceiptPoint>) -> ReceiptPoint {
    if let Some(bx) = b {
        ReceiptPoint { x: bx.x + bx.width / 2.0, y: bx.y + bx.height / 2.0 }
    } else {
        p.unwrap_or(ReceiptPoint { x: 0.5, y: 0.5 })
    }
}

pub fn zoom_factor(b: Option<ReceiptBox>, p: Option<ReceiptPoint>) -> f64 {
    if let Some(bx) = b {
        let span = bx.width.max(bx.height);
        if span <= 0.0 {
            return 1.0;
        }
        ((0.8 / span).clamp(1.0, 3.0) * 100.0).round() / 100.0
    } else if p.is_some() {
        2.0
    } else {
        1.0
    }
}

pub fn compute_geometry(
    width: f64,
    height: f64,
    b: Option<ReceiptBox>,
    p: Option<ReceiptPoint>,
) -> Option<ThumbGeometry> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let actual = width / height;
    let shown = actual.clamp(RATIO_MIN, RATIO_MAX);
    let across = 1.0_f64.min(actual / shown);
    let down = 1.0_f64.min(shown / actual);
    Some(ThumbGeometry {
        shown_ratio: round4(shown),
        left_pct: percent((1.0 - across) / 2.0),
        top_pct: percent((1.0 - down) / 2.0),
        width_pct: percent(across),
        height_pct: percent(down),
        zoom: zoom_factor(b, p),
        anchor: anchor_point(b, p),
    })
}

pub fn browser_receipt_thumb_el(caption: &str, geometry: Option<&ThumbGeometry>, th: Theme) -> Div {
    let mut thumb = div()
        .rounded(px(6.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(8.))
        .py(px(4.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.))
        .child(div().text_color(th.text).child(caption.to_string()));
    if let Some(g) = geometry {
        thumb = thumb.child(
            div()
                .text_color(th.faint)
                .child(format!("{:.2}×", g.zoom)),
        );
    }
    thumb
}

pub fn canvas_transform(zoom: f64, tx: f64, ty: f64) -> String {
    format!("translate({tx}px, {ty}px) scale({zoom})")
}

fn open(receipt_url: Option<&str>, label: &str) -> Option<(String, String)> {
    Some((receipt_url?.to_string(), label.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clamps_aspect_ratio_and_computes_box_zoom_and_anchor() {
        assert_eq!(compute_geometry(0.0, 100.0, None, None), None);
        let bx = ReceiptBox { x: 0.1, y: 0.2, width: 0.4, height: 0.2 };
        let g = compute_geometry(1000.0, 200.0, Some(bx), None).unwrap();
        assert_eq!(g.shown_ratio, RATIO_MAX);
        assert_eq!(g.zoom, 2.0);
        assert!((g.anchor.x - 0.3).abs() < 1e-9);
        assert!((g.anchor.y - 0.3).abs() < 1e-9);
        assert_eq!(zoom_factor(None, Some(ReceiptPoint { x: 0.2, y: 0.3 })), 2.0);
        assert_eq!(zoom_factor(None, None), 1.0);
    }
}
