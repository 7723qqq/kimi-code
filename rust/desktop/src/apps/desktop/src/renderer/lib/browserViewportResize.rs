//! Port of `apps/desktop/src/renderer/lib/browserViewportResize.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserViewportResize.ts";
pub const TS_LINES: usize = 15;

pub const TS_FUNCTIONS: &[&str] = &["resizedBrowserViewport", "browserViewportResizeRequest"];
pub const BROWSER_DEVICE_DIMENSION_MIN: f64 = 50.0;
pub const BROWSER_DEVICE_DIMENSION_MAX: f64 = 9_999.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserViewportStart {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserViewportDelta {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserViewportSize {
    pub width: f64,
    pub height: f64,
}

pub fn resized_browser_viewport(
    start: BrowserViewportStart,
    delta: BrowserViewportDelta,
    axis: &str,
    available: BrowserViewportSize,
) -> BrowserViewportSize {
    let scale = if start.scale == 0.0 { 1.0 } else { start.scale };
    let dimension = |value: f64, limit: f64| {
        let capped = value.min(limit / scale);
        capped
            .round()
            .max(BROWSER_DEVICE_DIMENSION_MIN)
            .min(BROWSER_DEVICE_DIMENSION_MAX)
    };
    BrowserViewportSize {
        width: if axis == "height" {
            start.width
        } else {
            dimension(start.width + delta.x * 2.0 / scale, available.width)
        },
        height: if axis == "width" {
            start.height
        } else {
            dimension(start.height + delta.y * 2.0 / scale, available.height)
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDeviceModeRequest {
    pub enabled: bool,
    pub profile_id: String,
    pub width: f64,
    pub height: f64,
    pub orientation: String,
    pub scale_mode: String,
    pub scale: Option<f64>,
}

pub fn browser_viewport_resize_request(
    scale_mode: &str,
    requested_scale: f64,
    width: f64,
    height: f64,
) -> BrowserDeviceModeRequest {
    let clamp = |v: f64| {
        v.round()
            .max(BROWSER_DEVICE_DIMENSION_MIN)
            .min(BROWSER_DEVICE_DIMENSION_MAX)
    };
    let w = clamp(width);
    let h = clamp(height);
    let orientation = if width <= height { "portrait" } else { "landscape" };
    if scale_mode == "fixed" {
        BrowserDeviceModeRequest {
            enabled: true,
            profile_id: "responsive".into(),
            width: w,
            height: h,
            orientation: orientation.into(),
            scale_mode: "fixed".into(),
            scale: Some(requested_scale),
        }
    } else {
        BrowserDeviceModeRequest {
            enabled: true,
            profile_id: "responsive".into(),
            width: w,
            height: h,
            orientation: orientation.into(),
            scale_mode: "fit".into(),
            scale: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        browser_viewport_resize_request, resized_browser_viewport, BrowserViewportDelta,
        BrowserViewportSize, BrowserViewportStart,
    };

    #[test]
    fn locks_axis_and_clamps() {
        let start = BrowserViewportStart { width: 400.0, height: 800.0, scale: 1.0 };
        let out = resized_browser_viewport(
            start,
            BrowserViewportDelta { x: 10.0, y: 10.0 },
            "width",
            BrowserViewportSize { width: 1000.0, height: 20.0 },
        );
        assert_eq!(out.width, 420.0);
        assert_eq!(out.height, 800.0);
    }

    #[test]
    fn builds_mode_request() {
        let req = browser_viewport_resize_request("fixed", 0.5, 300.0, 900.0);
        assert_eq!(req.scale_mode, "fixed");
        assert_eq!(req.scale, Some(0.5));
        assert_eq!(req.orientation, "portrait");
    }
}