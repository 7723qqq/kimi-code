//! Port of `apps/desktop/src/renderer/screenshot/loupe.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::renderer::screenshot::types::Point;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/loupe.ts";
pub const TS_LINES: usize = 53;
pub const LOUPE_PIXELS: i64 = 17;
pub const LOUPE_ZOOM: i64 = 8;
pub const LOUPE_SIZE: i64 = LOUPE_PIXELS * LOUPE_ZOOM;
pub const LOUPE_PANEL_WIDTH: f64 = LOUPE_SIZE as f64;
pub const LOUPE_PANEL_HEIGHT: f64 = 216.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoupeSourceContext {
    pub source_size: Size,
    pub display_size: Size,
}

pub fn source_pixel(point: Point, context: &LoupeSourceContext) -> Point {
    let x = (point.x * context.source_size.width / context.display_size.width)
        .floor()
        .max(0.0)
        .min(context.source_size.width - 1.0);
    let y = (point.y * context.source_size.height / context.display_size.height)
        .floor()
        .max(0.0)
        .min(context.source_size.height - 1.0);
    Point { x, y }
}

pub fn loupe_scale(display_size: Size) -> f64 {
    1.0_f64
        .min((display_size.width - 24.0) / LOUPE_PANEL_WIDTH)
        .min((display_size.height - 24.0) / LOUPE_PANEL_HEIGHT)
}

pub fn loupe_position(point: Point, display_size: Size) -> Point {
    let margin = 12.0;
    let gap = 16.0;
    let scale = loupe_scale(display_size);
    let width = LOUPE_PANEL_WIDTH * scale;
    let height = LOUPE_PANEL_HEIGHT * scale;
    let right = point.x + gap;
    let bottom = point.y + gap;
    let x = if right + width <= display_size.width - margin { right } else { point.x - gap - width };
    let y = if bottom + height <= display_size.height - margin { bottom } else { point.y - gap - height };
    Point {
        x: margin.max((display_size.width - width - margin).min(x)),
        y: margin.max((display_size.height - height - margin).min(y)),
    }
}

pub fn rgb_hex(pixel: &[u8]) -> String {
    let mut out = String::from("#");
    for channel in pixel.iter().take(3) {
        out.push_str(&format!("{:02X}", channel));
    }
    out
}

pub fn rgba_color(pixel: &[u8]) -> String {
    let r = pixel.first().copied().unwrap_or(0);
    let g = pixel.get(1).copied().unwrap_or(0);
    let b = pixel.get(2).copied().unwrap_or(0);
    let a = pixel.get(3).copied().unwrap_or(255) as f64;
    let alpha = (a / 255.0 * 100.0).round() / 100.0;
    format!("rgba({r},{g},{b},{alpha})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_source_pixel_scale_and_position() {
        assert_eq!(LOUPE_PANEL_WIDTH, 136.0);
        let ctx = LoupeSourceContext { source_size: Size { width: 100.0, height: 50.0 }, display_size: Size { width: 200.0, height: 100.0 } };
        assert_eq!(source_pixel(Point { x: 201.0, y: -5.0 }, &ctx), Point { x: 99.0, y: 0.0 });
        assert_eq!(loupe_scale(Size { width: 1000.0, height: 1000.0 }), 1.0);
        assert!(loupe_scale(Size { width: 160.0, height: 100.0 }) < 1.0);
        let pos = loupe_position(Point { x: 50.0, y: 50.0 }, Size { width: 400.0, height: 300.0 });
        assert_eq!(pos, Point { x: 66.0, y: 66.0 });
        let flipped = loupe_position(Point { x: 390.0, y: 290.0 }, Size { width: 400.0, height: 300.0 });
        assert!(flipped.x < 390.0 && flipped.y < 290.0);
        assert_eq!(rgb_hex(&[0, 10, 255, 128]), "#000AFF");
        assert_eq!(rgba_color(&[1, 2, 3, 128]), "rgba(1,2,3,0.5)");
        assert_eq!(rgba_color(&[1, 2, 3]), "rgba(1,2,3,1)");
    }
}