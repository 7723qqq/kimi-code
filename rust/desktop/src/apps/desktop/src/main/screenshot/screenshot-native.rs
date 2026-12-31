//! Port of `apps/desktop/src/main/screenshot/screenshot-native.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-native.ts";
pub const TS_LINES: usize = 93;

pub const TS_FUNCTIONS: &[&str] = &["captureNativeScreenshotFrames", "configureScreenshotOverlay", "configurePinnedScreenshot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WindowsOverlayPlacement", "interface"),
    ("captureNativeScreenshotFrames", "function"),
    ("configureScreenshotOverlay", "function"),
    ("configurePinnedScreenshot", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeScreenshotFrame {
    pub displayId: String,
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowsOverlayPlacement {
    pub id: String,
    pub monitor: Value,
}

/// Pixel-space monitor rectangle reported by the native helper.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OverlayMonitorRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// TS `isPixelRect`: all four parts integers and a positive size.
pub fn is_pixel_rect(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let read = |key: &str| -> Option<i64> {
        let number = record.get(key)?.as_f64()?;
        if number.is_finite() && number.fract() == 0.0 {
            Some(number as i64)
        } else {
            None
        }
    };
    let (Some(x), Some(y), Some(width), Some(height)) = (read("x"), read("y"), read("width"), read("height")) else {
        return false;
    };
    let _ = (x, y);
    width > 0 && height > 0
}

/// TS `placementMonitor`: parses the helper's stdout and keeps a valid monitor rect.
pub fn placement_monitor(stdout: &str) -> Option<OverlayMonitorRect> {
    let parsed: Value = serde_json::from_str(stdout).ok()?;
    let monitor = parsed.get("monitor")?;
    if !is_pixel_rect(monitor) {
        return None;
    }
    Some(OverlayMonitorRect {
        x: monitor["x"].as_f64()? as i64,
        y: monitor["y"].as_f64()? as i64,
        width: monitor["width"].as_f64()? as i64,
        height: monitor["height"].as_f64()? as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_pixel_rects() {
        assert!(is_pixel_rect(&json!({ "x": 0, "y": -5, "width": 10, "height": 20 })));
        assert!(!is_pixel_rect(&json!({ "x": 0, "y": 0, "width": 0, "height": 20 })));
        assert!(!is_pixel_rect(&json!({ "x": 0, "y": 0, "width": 10.5, "height": 20 })));
        assert!(!is_pixel_rect(&json!({ "x": 0, "y": 0, "width": 10 })));
        assert!(!is_pixel_rect(&json!("nope")));
    }

    #[core::prelude::v1::test]
    fn reads_placement_monitor_from_stdout() {
        let stdout = json!({ "monitor": { "x": 1, "y": 2, "width": 3, "height": 4 }, "other": true }).to_string();
        assert_eq!(
            placement_monitor(&stdout),
            Some(OverlayMonitorRect { x: 1, y: 2, width: 3, height: 4 })
        );
        assert_eq!(placement_monitor(&json!({ "monitor": { "x": 1, "y": 2, "width": 0, "height": 4 } }).to_string()), None);
        assert_eq!(placement_monitor("not json"), None);
        assert_eq!(placement_monitor(&json!({ "id": "x" }).to_string()), None);
    }
}

pub fn native_directory(is_packaged: bool, resources_path: &str, app_path: &str, preview_dir: Option<&str>) -> String {
    if let Some(dir) = preview_dir.filter(|s| !s.is_empty()) {
        return dir.to_string();
    }
    if is_packaged {
        format!("{}/screenshot-window-list", resources_path.trim_end_matches(['/', '\\']))
    } else {
        format!("{}/native/screenshot-window-list/dist", app_path.trim_end_matches(['/', '\\']))
    }
}

pub fn windows_overlay_hwnd(handle_bytes: &[u8]) -> Option<String> {
    if handle_bytes.len() >= 8 {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&handle_bytes[..8]);
        Some(u64::from_le_bytes(buf).to_string())
    } else if handle_bytes.len() >= 4 {
        let mut buf = [0u8; 4];
        buf.copy_from_slice(&handle_bytes[..4]);
        Some(u32::from_le_bytes(buf).to_string())
    } else {
        None
    }
}

pub fn windows_overlay_executable(native_dir: &str) -> String {
    format!("{}/screenshot-window-list.exe", native_dir.trim_end_matches(['/', '\\']))
}

pub fn capture_native_screenshot_frames(mode: &str) -> Result<i32, &'static str> {
    if !cfg!(target_os = "macos") {
        return Err("native-capture-unsupported");
    }
    let idx = match mode {
        "default" => 0,
        "display-shadows" => 1,
        _ => 2,
    };
    Ok(idx)
}

pub fn window_native(native_dir: &str) -> String {
    format!("{}/screenshot-overlay.node", native_dir.trim_end_matches(['/', '\\']))
}

pub fn configure_screenshot_overlay(handle_bytes: &[u8], stdout: Option<&str>) -> Option<OverlayMonitorRect> {
    if cfg!(windows) {
        let _hwnd = windows_overlay_hwnd(handle_bytes)?;
        placement_monitor(stdout?)
    } else {
        None
    }
}

pub fn configure_pinned_screenshot(is_macos: bool) -> bool {
    is_macos
}
