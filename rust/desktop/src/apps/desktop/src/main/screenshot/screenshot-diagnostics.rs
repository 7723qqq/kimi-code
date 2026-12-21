//! Port of `apps/desktop/src/main/screenshot/screenshot-diagnostics.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-diagnostics.ts";
pub const TS_LINES: usize = 205;

pub const TS_FUNCTIONS: &[&str] = &["runScreenshotDiagnostics"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("runScreenshotDiagnostics", "function"),
];


#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DiagnosticsRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// TS `sameRect`: exact equality on all four fields.
pub fn same_rect(a: &DiagnosticsRect, b: &DiagnosticsRect) -> bool {
    a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
}

pub const EDGE_MARGIN: usize = 8;
pub const EDGE_CHANNEL_TOLERANCE: i32 = 3;
pub const EDGE_DIFFERENCE_LIMIT: f64 = 0.01;

/// TS `edgeDifference`: compares the outer 8px band of two RGBA bitmaps
/// (1 when sizes differ) and returns the fraction of changed pixels.
pub fn edge_difference(page: &[u8], page_size: (usize, usize), desktop: &[u8], desktop_size: (usize, usize)) -> f64 {
    let (width, height) = page_size;
    if width != desktop_size.0 || height != desktop_size.1 {
        return 1.0;
    }
    let mut compared = 0usize;
    let mut different = 0usize;
    for y in 0..height {
        for x in 0..width {
            if x >= EDGE_MARGIN && x < width.saturating_sub(EDGE_MARGIN) && y >= EDGE_MARGIN && y < height.saturating_sub(EDGE_MARGIN) {
                continue;
            }
            let offset = (y * width + x) * 4;
            if offset + 3 >= page.len() || offset + 3 >= desktop.len() {
                continue;
            }
            compared += 1;
            let changed = (0..3).any(|channel| {
                (page[offset + channel] as i32 - desktop[offset + channel] as i32).abs() > EDGE_CHANNEL_TOLERANCE
            });
            if changed {
                different += 1;
            }
        }
    }
    if compared == 0 {
        return 0.0;
    }
    different as f64 / compared as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(width: usize, height: usize, value: u8) -> Vec<u8> {
        vec![value; width * height * 4]
    }

    #[core::prelude::v1::test]
    fn compares_rects_exactly() {
        let a = DiagnosticsRect { x: 1.0, y: 2.0, width: 3.0, height: 4.0 };
        assert!(same_rect(&a, &a.clone()));
        assert!(!same_rect(&a, &DiagnosticsRect { height: 5.0, ..a }));
    }

    #[core::prelude::v1::test]
    fn detects_edge_differences_only_outside_the_margin() {
        let page = rgba(20, 20, 100);
        let mut desktop = page.clone();
        // Interior pixel change is ignored.
        desktop[(10 * 20 + 10) * 4] = 255;
        assert_eq!(edge_difference(&page, (20, 20), &desktop, (20, 20)), 0.0);
        // Edge pixel change is counted.
        desktop[(0 * 20 + 1) * 4] = 255;
        let ratio = edge_difference(&page, (20, 20), &desktop, (20, 20));
        assert!(ratio > 0.0 && ratio < EDGE_DIFFERENCE_LIMIT);
        // Size mismatch reports the maximum.
        assert_eq!(edge_difference(&page, (20, 20), &desktop, (19, 20)), 1.0);
        // A small tolerance keeps near-identical channels equal.
        let mut close = page.clone();
        close[0] = close[0].wrapping_add(2);
        assert_eq!(edge_difference(&page, (20, 20), &close, (20, 20)), 0.0);
    }
}
